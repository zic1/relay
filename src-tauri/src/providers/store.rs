//! SQLite persistence for providers, models and default models. Holds no secrets.

use std::collections::BTreeMap;

use rusqlite::{params, Connection, OptionalExtension, Row};

use super::secrets::provider_secret_ref;
use super::types::{
    CapabilitySource, DefaultModels, DiscoveredModel, ModelCapabilities, ModelDescriptor, ModelRef,
    Preset, Pricing, Protocol, ProviderAuth, ProviderConfig, ProviderInput,
};
use super::url::normalize_base_url;
use crate::exec::redact::{is_secret_name, redact_text};
use crate::AppError;

const DEFAULTS_KEY: &str = "models.defaults";
const MAX_NAME: usize = 80;
const MAX_HEADERS: usize = 20;
const MAX_MODEL_ID: usize = 200;

/// Header names that carry credentials. Keys belong in the credential store, so these are refused.
const AUTH_HEADERS: &[&str] = &[
    "authorization",
    "proxy-authorization",
    "x-api-key",
    "x-goog-api-key",
    "api-key",
    "cookie",
    "anthropic-version",
    "content-type",
    "host",
];

fn json_err(e: serde_json::Error) -> AppError {
    AppError::Internal(e.to_string())
}

/// Validates a provider form. Returns the cleaned values.
pub fn validate_input(input: &ProviderInput) -> Result<ProviderInput, AppError> {
    let name = input.name.trim();
    if name.is_empty() {
        return Err(AppError::InvalidInput("give the provider a name".into()));
    }
    if name.chars().count() > MAX_NAME {
        return Err(AppError::InvalidInput(format!(
            "the name can be at most {MAX_NAME} characters"
        )));
    }
    let base_url = normalize_base_url(&input.base_url)?;
    if input.headers.len() > MAX_HEADERS {
        return Err(AppError::InvalidInput(format!(
            "at most {MAX_HEADERS} extra headers"
        )));
    }
    let mut headers = BTreeMap::new();
    for (raw_name, raw_value) in &input.headers {
        let header = raw_name.trim();
        let value = raw_value.trim();
        if header.is_empty()
            || header.len() > 100
            || !header
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
        {
            return Err(AppError::InvalidInput(format!(
                "\"{}\" isn't a valid header name",
                redact_text(header)
            )));
        }
        if AUTH_HEADERS.contains(&header.to_ascii_lowercase().as_str()) || is_secret_name(header) {
            return Err(AppError::InvalidInput(format!(
                "the {header} header can't be set here; save keys with \"API key\" so they stay in the credential store"
            )));
        }
        if value.len() > 1000 || value.chars().any(|c| c.is_control()) {
            return Err(AppError::InvalidInput(format!(
                "the {header} header value isn't valid"
            )));
        }
        if redact_text(value) != value {
            return Err(AppError::InvalidInput(format!(
                "the {header} header looks like it contains a secret; save keys with \"API key\" instead"
            )));
        }
        headers.insert(header.to_string(), value.to_string());
    }
    Ok(ProviderInput {
        name: name.to_string(),
        preset: input.preset,
        protocol: input.protocol,
        base_url,
        headers,
    })
}

fn provider_from_row(row: &Row) -> rusqlite::Result<ProviderConfig> {
    let id: String = row.get("id")?;
    let preset: String = row.get("preset")?;
    let protocol: String = row.get("protocol")?;
    let headers: String = row.get("headers_json")?;
    let has_key: bool = row.get("has_key")?;
    Ok(ProviderConfig {
        auth: if has_key {
            ProviderAuth::ApiKey {
                secret_ref: provider_secret_ref(&id),
            }
        } else {
            ProviderAuth::None
        },
        id,
        name: row.get("name")?,
        preset: Preset::parse(&preset).unwrap_or(Preset::Custom),
        protocol: Protocol::parse(&protocol).unwrap_or(Protocol::OpenaiCompatible),
        base_url: row.get("base_url")?,
        headers: serde_json::from_str(&headers).unwrap_or_default(),
        enabled: row.get("enabled")?,
        created_at: row.get("created_at")?,
    })
}

pub fn list_providers(conn: &Connection) -> Result<Vec<ProviderConfig>, AppError> {
    let mut stmt = conn.prepare("SELECT * FROM providers ORDER BY created_at, name")?;
    let rows = stmt.query_map([], provider_from_row)?;
    Ok(rows.collect::<Result<_, _>>()?)
}

pub fn get_provider(conn: &Connection, id: &str) -> Result<ProviderConfig, AppError> {
    conn.query_row(
        "SELECT * FROM providers WHERE id = ?1",
        params![id],
        provider_from_row,
    )
    .optional()?
    .ok_or_else(|| AppError::NotFound(format!("provider {id}")))
}

pub fn insert_provider(
    conn: &Connection,
    id: &str,
    input: &ProviderInput,
    now: &str,
) -> Result<ProviderConfig, AppError> {
    let input = validate_input(input)?;
    conn.execute(
        "INSERT INTO providers (id, name, preset, protocol, base_url, headers_json, enabled, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, 1, ?7)",
        params![
            id,
            input.name,
            input.preset.as_str(),
            input.protocol.as_str(),
            input.base_url,
            serde_json::to_string(&input.headers).map_err(json_err)?,
            now
        ],
    )?;
    get_provider(conn, id)
}

pub fn update_provider(
    conn: &Connection,
    id: &str,
    input: &ProviderInput,
) -> Result<ProviderConfig, AppError> {
    let input = validate_input(input)?;
    let before = get_provider(conn, id)?;
    conn.execute(
        "UPDATE providers SET name = ?2, preset = ?3, protocol = ?4, base_url = ?5, headers_json = ?6 WHERE id = ?1",
        params![
            id,
            input.name,
            input.preset.as_str(),
            input.protocol.as_str(),
            input.base_url,
            serde_json::to_string(&input.headers).map_err(json_err)?
        ],
    )?;
    // Discovered models belong to the endpoint they came from; a different endpoint or
    // protocol starts over (manual models and user overrides are kept).
    if before.protocol != input.protocol || before.base_url != input.base_url {
        conn.execute(
            "DELETE FROM models WHERE provider_id = ?1 AND manual = 0 AND user_json IS NULL",
            params![id],
        )?;
        conn.execute(
            "UPDATE models SET discovered_json = NULL, discovered_source = NULL WHERE provider_id = ?1",
            params![id],
        )?;
    }
    get_provider(conn, id)
}

pub fn set_enabled(conn: &Connection, id: &str, enabled: bool) -> Result<ProviderConfig, AppError> {
    get_provider(conn, id)?;
    conn.execute(
        "UPDATE providers SET enabled = ?2 WHERE id = ?1",
        params![id, enabled],
    )?;
    get_provider(conn, id)
}

pub fn set_has_key(conn: &Connection, id: &str, has_key: bool) -> Result<ProviderConfig, AppError> {
    get_provider(conn, id)?;
    conn.execute(
        "UPDATE providers SET has_key = ?2 WHERE id = ?1",
        params![id, has_key],
    )?;
    get_provider(conn, id)
}

/// Deletes the provider and its models, and clears defaults that pointed at it.
pub fn delete_provider(conn: &Connection, id: &str) -> Result<(), AppError> {
    get_provider(conn, id)?;
    conn.execute("DELETE FROM providers WHERE id = ?1", params![id])?;
    let mut defaults = load_defaults(conn)?;
    let clear = |slot: &mut Option<ModelRef>| {
        if slot.as_ref().is_some_and(|r| r.provider_id == id) {
            *slot = None;
        }
    };
    clear(&mut defaults.chat);
    clear(&mut defaults.agent);
    clear(&mut defaults.utility);
    write_defaults(conn, &defaults)
}

// ── Models ───────────────────────────────────────────────────────────────────

fn model_from_row(row: &Row) -> rusqlite::Result<ModelDescriptor> {
    let discovered: Option<String> = row.get("discovered_json")?;
    let discovered: Option<ModelCapabilities> =
        discovered.and_then(|s| serde_json::from_str(&s).ok());
    let discovered_source: Option<String> = row.get("discovered_source")?;
    let user: Option<String> = row.get("user_json")?;
    let user: Option<ModelCapabilities> = user.and_then(|s| serde_json::from_str(&s).ok());
    let pricing: Option<String> = row.get("pricing_json")?;
    let (capabilities, capability_source) = match (user, discovered) {
        (Some(u), _) => (u, CapabilitySource::User),
        (None, Some(d)) => (
            d,
            discovered_source
                .as_deref()
                .map(CapabilitySource::parse)
                .unwrap_or(CapabilitySource::Unknown),
        ),
        (None, None) => (ModelCapabilities::default(), CapabilitySource::Unknown),
    };
    Ok(ModelDescriptor {
        provider_id: row.get("provider_id")?,
        model_id: row.get("model_id")?,
        display_name: row.get("display_name")?,
        capabilities,
        capability_source,
        detected: discovered,
        pricing: pricing.and_then(|s| serde_json::from_str::<Pricing>(&s).ok()),
        manual: row.get("manual")?,
    })
}

pub fn list_models(
    conn: &Connection,
    provider_id: Option<&str>,
) -> Result<Vec<ModelDescriptor>, AppError> {
    let mut stmt = conn.prepare(
        "SELECT * FROM models WHERE (?1 IS NULL OR provider_id = ?1) ORDER BY provider_id, display_name COLLATE NOCASE, model_id",
    )?;
    let rows = stmt.query_map(params![provider_id], model_from_row)?;
    Ok(rows.collect::<Result<_, _>>()?)
}

pub fn get_model(
    conn: &Connection,
    provider_id: &str,
    model_id: &str,
) -> Result<ModelDescriptor, AppError> {
    conn.query_row(
        "SELECT * FROM models WHERE provider_id = ?1 AND model_id = ?2",
        params![provider_id, model_id],
        model_from_row,
    )
    .optional()?
    .ok_or_else(|| AppError::NotFound(format!("model {model_id}")))
}

/// Replaces the provider's discovered models with a fresh listing. Manual models and user
/// overrides are kept; discovered models the provider no longer lists are removed.
pub fn apply_discovery(
    conn: &mut Connection,
    provider_id: &str,
    models: &[DiscoveredModel],
) -> Result<(), AppError> {
    get_provider(conn, provider_id)?;
    let tx = conn.transaction()?;
    tx.execute(
        "CREATE TEMP TABLE IF NOT EXISTS seen_models (model_id TEXT PRIMARY KEY)",
        [],
    )?;
    tx.execute("DELETE FROM seen_models", [])?;
    for m in models {
        let caps = serde_json::to_string(&m.capabilities).map_err(json_err)?;
        let pricing = m
            .pricing
            .map(|p| serde_json::to_string(&p))
            .transpose()
            .map_err(json_err)?;
        tx.execute(
            "INSERT INTO models (provider_id, model_id, display_name, discovered_json, discovered_source, pricing_json, manual)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, 0)
             ON CONFLICT (provider_id, model_id) DO UPDATE SET
               display_name = CASE WHEN models.manual = 1 THEN models.display_name ELSE excluded.display_name END,
               discovered_json = excluded.discovered_json,
               discovered_source = excluded.discovered_source,
               pricing_json = excluded.pricing_json",
            params![provider_id, m.model_id, m.display_name, caps, m.source.as_str(), pricing],
        )?;
        tx.execute(
            "INSERT OR IGNORE INTO seen_models (model_id) VALUES (?1)",
            params![m.model_id],
        )?;
    }
    tx.execute(
        "DELETE FROM models WHERE provider_id = ?1 AND manual = 0 AND model_id NOT IN (SELECT model_id FROM seen_models)",
        params![provider_id],
    )?;
    tx.execute(
        "UPDATE models SET discovered_json = NULL, discovered_source = NULL, pricing_json = NULL
         WHERE provider_id = ?1 AND manual = 1 AND model_id NOT IN (SELECT model_id FROM seen_models)",
        params![provider_id],
    )?;
    tx.execute("DELETE FROM seen_models", [])?;
    tx.commit()?;
    Ok(())
}

fn validate_model_id(model_id: &str) -> Result<String, AppError> {
    let id = model_id.trim();
    if id.is_empty() {
        return Err(AppError::InvalidInput(
            "enter the model id the provider uses".into(),
        ));
    }
    if id.len() > MAX_MODEL_ID || id.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(AppError::InvalidInput(
            "the model id can't contain spaces".into(),
        ));
    }
    Ok(id.to_string())
}

fn validate_caps(caps: &ModelCapabilities) -> Result<(), AppError> {
    for n in [caps.context_window, caps.max_output_tokens]
        .into_iter()
        .flatten()
    {
        if n == 0 || n > 100_000_000 {
            return Err(AppError::InvalidInput(
                "token limits must be between 1 and 100,000,000".into(),
            ));
        }
    }
    Ok(())
}

/// Registers a model the provider doesn't list (or that the user wants to describe by hand).
pub fn add_manual_model(
    conn: &Connection,
    provider_id: &str,
    model_id: &str,
    display_name: &str,
    capabilities: &ModelCapabilities,
) -> Result<ModelDescriptor, AppError> {
    get_provider(conn, provider_id)?;
    let model_id = validate_model_id(model_id)?;
    validate_caps(capabilities)?;
    let display_name = match display_name.trim() {
        "" => model_id.clone(),
        name if name.chars().count() > MAX_NAME => {
            return Err(AppError::InvalidInput(format!(
                "the display name can be at most {MAX_NAME} characters"
            )))
        }
        name => name.to_string(),
    };
    let exists: bool = conn
        .query_row(
            "SELECT 1 FROM models WHERE provider_id = ?1 AND model_id = ?2",
            params![provider_id, model_id],
            |_| Ok(true),
        )
        .optional()?
        .unwrap_or(false);
    if exists {
        return Err(AppError::AlreadyExists(format!(
            "{model_id} is already in this provider's list"
        )));
    }
    conn.execute(
        "INSERT INTO models (provider_id, model_id, display_name, user_json, manual) VALUES (?1, ?2, ?3, ?4, 1)",
        params![provider_id, model_id, display_name, serde_json::to_string(capabilities).map_err(json_err)?],
    )?;
    get_model(conn, provider_id, &model_id)
}

/// Sets or (with `None`) clears the user's capability override.
pub fn set_model_capabilities(
    conn: &Connection,
    provider_id: &str,
    model_id: &str,
    capabilities: Option<&ModelCapabilities>,
) -> Result<ModelDescriptor, AppError> {
    let model = get_model(conn, provider_id, model_id)?;
    if capabilities.is_none() && model.manual && model.detected.is_none() {
        return Err(AppError::InvalidInput(
            "a manually added model needs its capabilities".into(),
        ));
    }
    if let Some(caps) = capabilities {
        validate_caps(caps)?;
    }
    let json = capabilities
        .map(serde_json::to_string)
        .transpose()
        .map_err(json_err)?;
    conn.execute(
        "UPDATE models SET user_json = ?3 WHERE provider_id = ?1 AND model_id = ?2",
        params![provider_id, model_id, json],
    )?;
    get_model(conn, provider_id, model_id)
}

/// Only manually added models can be removed; discovered ones come back on refresh.
pub fn delete_manual_model(
    conn: &Connection,
    provider_id: &str,
    model_id: &str,
) -> Result<(), AppError> {
    let model = get_model(conn, provider_id, model_id)?;
    if !model.manual {
        return Err(AppError::InvalidInput(
            "models the provider lists can't be removed, only overridden".into(),
        ));
    }
    conn.execute(
        "DELETE FROM models WHERE provider_id = ?1 AND model_id = ?2",
        params![provider_id, model_id],
    )?;
    Ok(())
}

// ── Defaults ─────────────────────────────────────────────────────────────────

pub fn load_defaults(conn: &Connection) -> Result<DefaultModels, AppError> {
    let raw: Option<String> = conn
        .query_row(
            "SELECT value FROM settings WHERE key = ?1",
            params![DEFAULTS_KEY],
            |r| r.get(0),
        )
        .optional()?;
    Ok(raw
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default())
}

fn write_defaults(conn: &Connection, defaults: &DefaultModels) -> Result<(), AppError> {
    let json = serde_json::to_string(defaults).map_err(json_err)?;
    conn.execute(
        "INSERT INTO settings (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![DEFAULTS_KEY, json],
    )?;
    Ok(())
}

/// Saves the defaults after checking each model exists; the agent model must be able to call tools.
pub fn save_defaults(
    conn: &Connection,
    defaults: &DefaultModels,
) -> Result<DefaultModels, AppError> {
    for (slot, model_ref) in [
        ("chat", &defaults.chat),
        ("agent", &defaults.agent),
        ("utility", &defaults.utility),
    ] {
        let Some(r) = model_ref else { continue };
        let model = get_model(conn, &r.provider_id, &r.model_id).map_err(|_| {
            AppError::InvalidInput(format!("the {slot} model {} isn't registered", r.model_id))
        })?;
        if slot == "agent" && !model.capabilities.tool_calling {
            return Err(AppError::InvalidInput(format!(
                "{} can't call tools, so it can't run the agent",
                model.display_name
            )));
        }
    }
    write_defaults(conn, defaults)?;
    load_defaults(conn)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::open_in_memory;

    fn input(name: &str, base: &str) -> ProviderInput {
        ProviderInput {
            name: name.into(),
            preset: Preset::Openai,
            protocol: Protocol::OpenaiCompatible,
            base_url: base.into(),
            headers: BTreeMap::new(),
        }
    }

    fn discovered(id: &str, tools: bool) -> DiscoveredModel {
        DiscoveredModel {
            model_id: id.into(),
            display_name: id.to_uppercase(),
            capabilities: ModelCapabilities {
                tool_calling: tools,
                ..Default::default()
            },
            source: CapabilitySource::Builtin,
            pricing: None,
        }
    }

    #[test]
    fn creates_lists_and_updates_providers() {
        let conn = open_in_memory().unwrap();
        let p = insert_provider(
            &conn,
            "p1",
            &input("  OpenAI ", "https://api.openai.com/v1/"),
            "2026-01-01",
        )
        .unwrap();
        assert_eq!(p.name, "OpenAI");
        assert_eq!(p.base_url, "https://api.openai.com/v1");
        assert_eq!(p.auth, ProviderAuth::None);
        assert!(p.enabled);
        let p = set_has_key(&conn, "p1", true).unwrap();
        assert_eq!(
            p.auth,
            ProviderAuth::ApiKey {
                secret_ref: "relay/provider/p1".into()
            }
        );
        let p = update_provider(&conn, "p1", &input("Work", "https://api.openai.com/v1")).unwrap();
        assert_eq!(p.name, "Work");
        assert!(!set_enabled(&conn, "p1", false).unwrap().enabled);
        assert_eq!(list_providers(&conn).unwrap().len(), 1);
        assert!(matches!(
            get_provider(&conn, "nope"),
            Err(AppError::NotFound(_))
        ));
    }

    #[test]
    fn refuses_secret_headers_and_bad_names() {
        let conn = open_in_memory().unwrap();
        for (k, v) in [
            ("Authorization", "Bearer abc"),
            ("x-api-key", "abc"),
            ("X-Custom-Token", "abc"),
            ("X-Title", "sk-ant-api03-abcdefghijklmnopqrstuvwxyz"),
            ("bad header", "x"),
        ] {
            let mut i = input("A", "https://x.test");
            i.headers.insert(k.into(), v.into());
            assert!(insert_provider(&conn, "p", &i, "now").is_err(), "{k}");
        }
        let mut ok = input("A", "https://openrouter.ai/api/v1");
        ok.headers
            .insert("HTTP-Referer".into(), "https://relay.example".into());
        ok.headers.insert("X-Title".into(), "Relay".into());
        assert_eq!(
            insert_provider(&conn, "p", &ok, "now")
                .unwrap()
                .headers
                .len(),
            2
        );
        assert!(insert_provider(&conn, "q", &input("", "https://x.test"), "now").is_err());
    }

    #[test]
    fn discovery_merges_with_overrides_and_manual_models() {
        let mut conn = open_in_memory().unwrap();
        insert_provider(&conn, "p", &input("A", "https://x.test/v1"), "now").unwrap();
        apply_discovery(
            &mut conn,
            "p",
            &[discovered("a", false), discovered("b", true)],
        )
        .unwrap();
        let manual_caps = ModelCapabilities {
            tool_calling: true,
            context_window: Some(8192),
            ..Default::default()
        };
        add_manual_model(&conn, "p", "custom-1", "", &manual_caps).unwrap();
        // Override "a" to say it can call tools.
        let a = set_model_capabilities(&conn, "p", "a", Some(&manual_caps)).unwrap();
        assert_eq!(a.capability_source, CapabilitySource::User);
        assert!(a.capabilities.tool_calling);
        assert!(!a.detected.unwrap().tool_calling);

        // Next listing drops "b" and still has "a".
        apply_discovery(&mut conn, "p", &[discovered("a", false)]).unwrap();
        let ids: Vec<String> = list_models(&conn, Some("p"))
            .unwrap()
            .into_iter()
            .map(|m| m.model_id)
            .collect();
        assert_eq!(ids, ["a", "custom-1"]);
        assert!(
            get_model(&conn, "p", "a")
                .unwrap()
                .capabilities
                .tool_calling,
            "override survives refresh"
        );

        // Clearing the override falls back to what was discovered.
        let a = set_model_capabilities(&conn, "p", "a", None).unwrap();
        assert_eq!(a.capability_source, CapabilitySource::Builtin);
        assert!(!a.capabilities.tool_calling);

        // Manual models keep their own capabilities and can be removed; discovered ones can't.
        assert!(set_model_capabilities(&conn, "p", "custom-1", None).is_err());
        assert!(delete_manual_model(&conn, "p", "a").is_err());
        delete_manual_model(&conn, "p", "custom-1").unwrap();
        assert!(add_manual_model(&conn, "p", "has space", "", &manual_caps).is_err());
    }

    #[test]
    fn changing_endpoint_drops_discovered_models() {
        let mut conn = open_in_memory().unwrap();
        insert_provider(&conn, "p", &input("A", "https://x.test/v1"), "now").unwrap();
        apply_discovery(&mut conn, "p", &[discovered("a", false)]).unwrap();
        add_manual_model(&conn, "p", "m", "", &ModelCapabilities::default()).unwrap();
        update_provider(&conn, "p", &input("A", "https://y.test/v1")).unwrap();
        let ids: Vec<String> = list_models(&conn, Some("p"))
            .unwrap()
            .into_iter()
            .map(|m| m.model_id)
            .collect();
        assert_eq!(ids, ["m"]);
    }

    #[test]
    fn defaults_are_validated_and_cleared_with_their_provider() {
        let mut conn = open_in_memory().unwrap();
        insert_provider(&conn, "p", &input("A", "https://x.test/v1"), "now").unwrap();
        apply_discovery(
            &mut conn,
            "p",
            &[discovered("chatty", false), discovered("tooly", true)],
        )
        .unwrap();
        let r = |id: &str| {
            Some(ModelRef {
                provider_id: "p".into(),
                model_id: id.into(),
            })
        };

        let bad_agent = DefaultModels {
            agent: r("chatty"),
            ..Default::default()
        };
        assert!(save_defaults(&conn, &bad_agent).is_err());
        let missing = DefaultModels {
            chat: r("ghost"),
            ..Default::default()
        };
        assert!(save_defaults(&conn, &missing).is_err());

        let good = DefaultModels {
            chat: r("chatty"),
            agent: r("tooly"),
            utility: r("chatty"),
        };
        assert_eq!(save_defaults(&conn, &good).unwrap(), good);
        assert_eq!(load_defaults(&conn).unwrap(), good);

        delete_provider(&conn, "p").unwrap();
        assert_eq!(load_defaults(&conn).unwrap(), DefaultModels::default());
        assert!(
            list_models(&conn, None).unwrap().is_empty(),
            "models cascade with their provider"
        );
    }

    #[test]
    fn the_database_never_holds_a_key() {
        // The schema has no column a key could be written to; has_key is a flag.
        let conn = open_in_memory().unwrap();
        let cols: Vec<String> = conn
            .prepare("SELECT name FROM pragma_table_info('providers')")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert!(
            cols.iter()
                .all(|c| !c.contains("secret") && c != "api_key" && c != "key"),
            "{cols:?}"
        );
    }
}
