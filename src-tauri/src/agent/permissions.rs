//! Decides what happens to an engine permission request (`permission.asked`). Pure: no I/O
//! beyond resolving paths in the workspace scope.

use serde_json::Value;

use super::types::{FileChange, PermissionRequest};
use crate::workspace::scope::{is_protected, Scope};

#[derive(Debug)]
pub enum Verdict {
    /// Ask the user.
    Ask(PermissionRequest),
    /// Reject without asking; the reason is sent back to the agent and logged.
    Reject { reason: String, detail: String },
}

fn strings(v: Option<&Value>) -> Vec<String> {
    v.and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

/// Turns a path the engine sent (relative to the workspace, or absolute) into a workspace
/// path, or `None` if it isn't inside the workspace.
pub fn workspace_path(scope: &Scope, path: &str) -> Option<String> {
    let normalized = path.replace('\\', "/");
    let rel = if std::path::Path::new(path).is_absolute() || normalized.starts_with('/') {
        let root = scope.root().to_string_lossy().replace('\\', "/");
        let root = root
            .trim_start_matches("//?/")
            .trim_end_matches('/')
            .to_string();
        let lower = normalized.to_lowercase();
        let prefix = format!("{}/", root.to_lowercase());
        if !lower.starts_with(&prefix) {
            return None;
        }
        normalized[prefix.len()..].to_string()
    } else {
        normalized.trim_start_matches("./").to_string()
    };
    // Resolving also catches `..` and symlinks that lead outside.
    let abs = scope.resolve(&rel).ok()?;
    scope.to_relative(&abs)
}

pub fn classify(data: &Value, scope: &Scope) -> Verdict {
    let id = data
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let session_id = data
        .get("sessionID")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let action = data
        .get("action")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let resources = strings(data.get("resources"));

    match action {
        "edit" => {
            let mut files = Vec::new();
            let listed = data.pointer("/metadata/files").and_then(Value::as_array).cloned().unwrap_or_default();
            let entries: Vec<(String, Value)> = if listed.is_empty() {
                resources.iter().map(|r| (r.clone(), Value::Null)).collect()
            } else {
                listed.into_iter().map(|f| (f.get("file").and_then(Value::as_str).unwrap_or_default().to_string(), f)).collect()
            };
            if entries.is_empty() {
                return Verdict::Reject { reason: "Relay couldn't tell which files this edit changes.".into(), detail: "Edit with no files".into() };
            }
            for (path, meta) in entries {
                let Some(rel) = workspace_path(scope, &path) else {
                    return Verdict::Reject {
                        reason: format!("{path} is outside the workspace. Relay only lets the agent change files inside it."),
                        detail: format!("Edit outside the workspace: {path}"),
                    };
                };
                if is_protected(&rel) {
                    return Verdict::Reject {
                        reason: format!("{rel} is inside .git, which Relay never lets the agent change."),
                        detail: format!("Edit inside .git: {rel}"),
                    };
                }
                let num = |k: &str| meta.get(k).and_then(Value::as_u64).unwrap_or(0) as u32;
                files.push(FileChange {
                    path: rel,
                    status: meta.get("status").and_then(Value::as_str).unwrap_or("modified").to_string(),
                    patch: meta.get("patch").and_then(Value::as_str).unwrap_or_default().to_string(),
                    additions: num("additions"),
                    deletions: num("deletions"),
                });
            }
            Verdict::Ask(PermissionRequest::Edit { id, session_id, files })
        }
        // Reading is allowed by rule except for secret-looking files; those arrive here.
        "read" => Verdict::Ask(PermissionRequest::Read {
            id,
            session_id,
            paths: resources,
            reason: "This file usually holds secrets such as API keys or passwords.".into(),
        }),
        "external_directory" => Verdict::Ask(PermissionRequest::Read {
            id,
            session_id,
            paths: resources,
            reason: "This is outside the workspace. If you allow it, the agent can read files there for the rest of this request.".into(),
        }),
        "webfetch" | "websearch" => Verdict::Ask(PermissionRequest::Web {
            id,
            session_id,
            action: if action == "webfetch" { "Open a web page".into() } else { "Search the web".into() },
            targets: resources,
        }),
        // Denied by rule; if one still arrives, refuse it here too.
        "shell" | "execute" | "question" => Verdict::Reject {
            reason: "Relay runs commands itself. Use the run_command tool.".into(),
            detail: format!("Engine {action} refused: {}", resources.join(" ")),
        },
        _ => Verdict::Ask(PermissionRequest::Other { id, session_id, action: action.to_string(), targets: resources }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn scope() -> (tempfile::TempDir, Scope) {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("src")).unwrap();
        let scope = Scope::new(dir.path()).unwrap();
        (dir, scope)
    }

    #[test]
    fn edits_inside_ask_with_the_diff() {
        let (_d, scope) = scope();
        let data = json!({
            "id": "per_1", "sessionID": "ses_1", "action": "edit", "resources": ["src/a.rs"],
            "metadata": { "files": [{ "file": "src/a.rs", "patch": "+x\n", "status": "added", "additions": 1, "deletions": 0 }] }
        });
        match classify(&data, &scope) {
            Verdict::Ask(PermissionRequest::Edit { files, id, .. }) => {
                assert_eq!(id, "per_1");
                assert_eq!(files[0].path, "src/a.rs");
                assert_eq!(files[0].patch, "+x\n");
                assert_eq!(files[0].additions, 1);
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn edits_outside_or_in_git_are_rejected() {
        let (_d, scope) = scope();
        for path in ["../escape.txt", ".git/config", "C:/Windows/win.ini"] {
            let data =
                json!({ "id": "p", "sessionID": "s", "action": "edit", "resources": [path] });
            assert!(
                matches!(classify(&data, &scope), Verdict::Reject { .. }),
                "{path}"
            );
        }
        let abs = scope
            .root()
            .join("src")
            .join("b.rs")
            .to_string_lossy()
            .to_string();
        let data = json!({ "id": "p", "sessionID": "s", "action": "edit", "resources": [abs] });
        match classify(&data, &scope) {
            Verdict::Ask(PermissionRequest::Edit { files, .. }) => {
                assert_eq!(files[0].path, "src/b.rs")
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn other_actions() {
        let (_d, scope) = scope();
        let web = json!({ "id": "p", "sessionID": "s", "action": "webfetch", "resources": ["https://x.test"] });
        assert!(matches!(
            classify(&web, &scope),
            Verdict::Ask(PermissionRequest::Web { .. })
        ));
        let shell =
            json!({ "id": "p", "sessionID": "s", "action": "shell", "resources": ["rm -rf /"] });
        assert!(matches!(classify(&shell, &scope), Verdict::Reject { .. }));
        let odd = json!({ "id": "p", "sessionID": "s", "action": "opencode_worktree_create", "resources": ["x"] });
        assert!(matches!(
            classify(&odd, &scope),
            Verdict::Ask(PermissionRequest::Other { .. })
        ));
    }
}
