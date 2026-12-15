//! Orchestrates the store, the credential store and the adapters. The database lock is never
//! held while a request is in flight.

use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Instant;

use chrono::Utc;
use rusqlite::Connection;

use super::adapters::{list_models, Target};
use super::http::Http;
use super::secrets::{provider_account, validate_key, SecretStore};
use super::store;
use super::types::{
    DiscoveredModel, ModelDescriptor, ProviderAuth, ProviderConfig, ProviderError,
    ProviderErrorKind, ProviderInput, ProviderStatus,
};
use crate::AppError;

pub struct ProviderService {
    db: Arc<Mutex<Connection>>,
    http: Arc<dyn Http>,
    secrets: Arc<dyn SecretStore>,
}

impl ProviderService {
    pub fn new(
        db: Arc<Mutex<Connection>>,
        http: Arc<dyn Http>,
        secrets: Arc<dyn SecretStore>,
    ) -> Self {
        Self { db, http, secrets }
    }

    pub fn db(&self) -> Result<MutexGuard<'_, Connection>, AppError> {
        self.db
            .lock()
            .map_err(|_| AppError::Internal("database lock poisoned".into()))
    }

    /// Creates a provider and stores its key (if any) in the credential store.
    /// If the key can't be stored, the provider isn't created.
    pub fn create(
        &self,
        input: &ProviderInput,
        api_key: Option<&str>,
    ) -> Result<ProviderConfig, AppError> {
        let key = api_key
            .filter(|k| !k.trim().is_empty())
            .map(validate_key)
            .transpose()?;
        let id = uuid::Uuid::new_v4().to_string();
        let provider = store::insert_provider(&*self.db()?, &id, input, &Utc::now().to_rfc3339())?;
        let Some(key) = key else { return Ok(provider) };
        if let Err(err) = self.secrets.set(&provider_account(&id), &key) {
            let _ = store::delete_provider(&*self.db()?, &id);
            return Err(err);
        }
        store::set_has_key(&*self.db()?, &id, true)
    }

    pub fn set_key(&self, id: &str, api_key: &str) -> Result<ProviderConfig, AppError> {
        let key = validate_key(api_key)?;
        store::get_provider(&*self.db()?, id)?;
        self.secrets.set(&provider_account(id), &key)?;
        store::set_has_key(&*self.db()?, id, true)
    }

    pub fn remove_key(&self, id: &str) -> Result<ProviderConfig, AppError> {
        store::get_provider(&*self.db()?, id)?;
        self.secrets.delete(&provider_account(id))?;
        store::set_has_key(&*self.db()?, id, false)
    }

    pub fn delete(&self, id: &str) -> Result<(), AppError> {
        store::get_provider(&*self.db()?, id)?;
        self.secrets.delete(&provider_account(id))?;
        store::delete_provider(&*self.db()?, id)
    }

    fn key_for(&self, provider: &ProviderConfig) -> Result<Option<String>, ProviderError> {
        match provider.auth {
            ProviderAuth::None => Ok(None),
            ProviderAuth::ApiKey { .. } => {
                match self.secrets.get(&provider_account(&provider.id)) {
                    Ok(Some(key)) => Ok(Some(key)),
                    Ok(None) => Err(ProviderError::new(
                        ProviderErrorKind::Auth,
                        "The saved API key is missing from the credential store. Save it again.",
                    )),
                    Err(err) => Err(ProviderError::new(
                        ProviderErrorKind::Unknown,
                        err.to_string(),
                    )),
                }
            }
        }
    }

    pub fn http(&self) -> &dyn Http {
        self.http.as_ref()
    }

    /// The provider's configuration and key, for a chat request. Fails if it is turned off.
    pub fn chat_target(&self, id: &str) -> Result<(ProviderConfig, Option<String>), ProviderError> {
        let provider = store::get_provider(&*self.db().map_err(internal)?, id).map_err(internal)?;
        if !provider.enabled {
            return Err(ProviderError::new(
                ProviderErrorKind::InvalidRequest,
                format!("{} is turned off. Turn it on in Providers.", provider.name),
            ));
        }
        let key = self.key_for(&provider)?;
        Ok((provider, key))
    }

    fn discover(
        &self,
        id: &str,
        detailed: bool,
    ) -> Result<(Vec<DiscoveredModel>, u64), ProviderError> {
        let provider = store::get_provider(&*self.db().map_err(internal)?, id).map_err(internal)?;
        let key = self.key_for(&provider)?;
        let target = Target {
            protocol: provider.protocol,
            base_url: &provider.base_url,
            headers: &provider.headers,
            key: key.as_deref(),
        };
        let started = Instant::now();
        let models = list_models(self.http.as_ref(), &target, detailed)?;
        Ok((models, started.elapsed().as_millis() as u64))
    }

    /// Checks the endpoint and key by listing models. Writes nothing.
    pub fn test(&self, id: &str) -> Result<ProviderStatus, AppError> {
        store::get_provider(&*self.db()?, id)?;
        let checked_at = Utc::now().to_rfc3339();
        Ok(match self.discover(id, false) {
            Ok((models, latency_ms)) => ProviderStatus::Ok {
                checked_at,
                latency_ms,
                model_count: models.len(),
            },
            Err(error) => ProviderStatus::Error { checked_at, error },
        })
    }

    /// Lists the provider's models and stores them, keeping manual models and overrides.
    pub fn refresh(&self, id: &str) -> Result<Vec<ModelDescriptor>, AppError> {
        store::get_provider(&*self.db()?, id)?;
        let (models, _) = self
            .discover(id, true)
            .map_err(|e| AppError::Provider(e.message))?;
        let mut conn = self.db()?;
        store::apply_discovery(&mut conn, id, &models)?;
        store::list_models(&conn, Some(id))
    }
}

fn internal(err: AppError) -> ProviderError {
    ProviderError::new(ProviderErrorKind::Unknown, err.to_string())
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::super::http::{HttpRequest, HttpResponse};
    use super::super::secrets::MemoryStore;
    use super::super::types::{Preset, Protocol};
    use super::*;
    use crate::db::open_in_memory;

    struct Canned(u16, &'static str, Mutex<Vec<HttpRequest>>);

    impl Http for Canned {
        fn send(&self, request: &HttpRequest) -> Result<HttpResponse, ProviderError> {
            self.2.lock().unwrap().push(request.clone());
            Ok(HttpResponse {
                status: self.0,
                retry_after: None,
                body: self.1.to_string(),
            })
        }
    }

    fn service(
        status: u16,
        body: &'static str,
    ) -> (ProviderService, Arc<MemoryStore>, Arc<Canned>) {
        let db = Arc::new(Mutex::new(open_in_memory().unwrap()));
        let secrets = Arc::new(MemoryStore::default());
        let http = Arc::new(Canned(status, body, Mutex::new(Vec::new())));
        (
            ProviderService::new(db, http.clone(), secrets.clone()),
            secrets,
            http,
        )
    }

    fn openai() -> ProviderInput {
        ProviderInput {
            name: "OpenAI".into(),
            preset: Preset::Openai,
            protocol: Protocol::OpenaiCompatible,
            base_url: "https://api.openai.com/v1".into(),
            headers: BTreeMap::new(),
        }
    }

    const KEY: &str = "sk-test-0123456789abcdefghij";

    #[test]
    fn key_goes_to_the_credential_store_not_the_database() {
        let (svc, secrets, _) = service(200, r#"{"data":[]}"#);
        let p = svc.create(&openai(), Some(KEY)).unwrap();
        assert!(matches!(p.auth, ProviderAuth::ApiKey { .. }));
        assert_eq!(
            secrets.get(&provider_account(&p.id)).unwrap().as_deref(),
            Some(KEY)
        );

        let conn = svc.db().unwrap();
        let dump: String = conn
            .query_row(
                "SELECT group_concat(name || base_url || headers_json || has_key, '|') FROM providers",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert!(!dump.contains(KEY));
        let json = serde_json::to_string(&p).unwrap();
        assert!(
            !json.contains(KEY),
            "the config sent to the WebView has no key"
        );
    }

    #[test]
    fn remove_and_delete_clear_the_credential() {
        let (svc, secrets, _) = service(200, r#"{"data":[]}"#);
        let p = svc.create(&openai(), Some(KEY)).unwrap();
        let p = svc.remove_key(&p.id).unwrap();
        assert_eq!(p.auth, ProviderAuth::None);
        assert_eq!(secrets.get(&provider_account(&p.id)).unwrap(), None);
        svc.set_key(&p.id, KEY).unwrap();
        svc.delete(&p.id).unwrap();
        assert_eq!(secrets.get(&provider_account(&p.id)).unwrap(), None);
    }

    #[test]
    fn test_reports_success_and_failure_without_writing() {
        let (svc, _, http) = service(200, r#"{"data":[{"id":"gpt-4o"},{"id":"gpt-4.1"}]}"#);
        let p = svc.create(&openai(), Some(KEY)).unwrap();
        match svc.test(&p.id).unwrap() {
            ProviderStatus::Ok { model_count, .. } => assert_eq!(model_count, 2),
            other => panic!("{other:?}"),
        }
        assert!(store::list_models(&svc.db().unwrap(), None)
            .unwrap()
            .is_empty());
        let auth = http.2.lock().unwrap()[0]
            .headers
            .iter()
            .find(|(k, _)| k == "authorization")
            .cloned();
        assert_eq!(auth.map(|(_, v)| v), Some(format!("Bearer {KEY}")));

        let (svc, _, _) = service(401, r#"{"error":{"message":"bad key"}}"#);
        let p = svc.create(&openai(), Some(KEY)).unwrap();
        match svc.test(&p.id).unwrap() {
            ProviderStatus::Error { error, .. } => assert_eq!(error.kind, ProviderErrorKind::Auth),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn refresh_stores_models_and_reports_provider_errors() {
        let (svc, _, _) = service(200, r#"{"data":[{"id":"gpt-4o"}]}"#);
        let p = svc.create(&openai(), Some(KEY)).unwrap();
        let models = svc.refresh(&p.id).unwrap();
        assert_eq!(models.len(), 1);
        assert!(models[0].capabilities.tool_calling);

        let (svc, _, _) = service(500, "oops");
        let p = svc.create(&openai(), None).unwrap();
        assert!(matches!(svc.refresh(&p.id), Err(AppError::Provider(_))));
    }

    #[test]
    fn a_missing_keychain_entry_is_reported() {
        let (svc, secrets, http) = service(200, r#"{"data":[]}"#);
        let p = svc.create(&openai(), Some(KEY)).unwrap();
        secrets.delete(&provider_account(&p.id)).unwrap();
        match svc.test(&p.id).unwrap() {
            ProviderStatus::Error { error, .. } => assert_eq!(error.kind, ProviderErrorKind::Auth),
            other => panic!("{other:?}"),
        }
        assert!(http.2.lock().unwrap().is_empty());
    }
}
