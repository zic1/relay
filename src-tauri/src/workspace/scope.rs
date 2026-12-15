//! Path scoping: every filesystem operation goes through a [`Scope`].
//!
//! The WebView only ever sends *workspace-relative* paths with `/` separators.
//! A path is accepted only if, after resolving symlinks, it stays inside the
//! canonical workspace root. Relative segments such as `..`, absolute paths,
//! drive prefixes and Windows alternate data streams (`file:stream`) are rejected
//! before touching the disk.

use std::ffi::OsString;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use crate::AppError;

#[derive(Debug, Clone)]
pub struct Scope {
    root: PathBuf,
}

impl Scope {
    /// `root` must be an existing directory. It is canonicalized once here.
    pub fn new(root: &Path) -> Result<Self, AppError> {
        let root = dunce::canonicalize(root)?;
        if !root.is_dir() {
            return Err(AppError::InvalidPath(
                "workspace root is not a directory".into(),
            ));
        }
        Ok(Self { root })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Resolves `rel` following symlinks all the way, for operations that read or
    /// write *content* (list, read, write). The path does not need to exist yet;
    /// its deepest existing ancestor must resolve inside the root.
    pub fn resolve(&self, rel: &str) -> Result<PathBuf, AppError> {
        let segments = parse_relative(rel)?;
        let joined = segments.iter().fold(self.root.clone(), |p, s| p.join(s));
        self.resolve_existing_prefix(&joined, rel)
    }

    /// Resolves `rel` without following a symlink in its *final* component, for
    /// operations on the entry itself (create, rename, delete). The parent is fully
    /// resolved and must be inside the root. `rel` must not be the root.
    pub fn resolve_entry(&self, rel: &str) -> Result<PathBuf, AppError> {
        let mut segments = parse_relative(rel)?;
        let Some(name) = segments.pop() else {
            return Err(AppError::InvalidPath(
                "the workspace root itself cannot be changed".into(),
            ));
        };
        let parent = segments.iter().fold(self.root.clone(), |p, s| p.join(s));
        let parent = self.resolve_existing_prefix(&parent, rel)?;
        Ok(parent.join(name))
    }

    /// Converts an absolute path inside the root to a workspace path (`a/b/c`).
    pub fn to_relative(&self, abs: &Path) -> Option<String> {
        let rel = abs.strip_prefix(&self.root).ok()?;
        let parts: Vec<String> = rel
            .components()
            .map(|c| c.as_os_str().to_string_lossy().into_owned())
            .collect();
        Some(parts.join("/"))
    }

    fn resolve_existing_prefix(&self, path: &Path, rel: &str) -> Result<PathBuf, AppError> {
        let mut existing = path.to_path_buf();
        let mut missing: Vec<OsString> = Vec::new();
        loop {
            match std::fs::symlink_metadata(&existing) {
                Ok(_) => break,
                Err(e) if e.kind() == ErrorKind::NotFound => {
                    let name = existing.file_name().map(|n| n.to_os_string());
                    match (name, existing.parent()) {
                        (Some(name), Some(parent)) => {
                            missing.push(name);
                            existing = parent.to_path_buf();
                        }
                        _ => return Err(AppError::OutOfScope(rel.to_string())),
                    }
                }
                Err(e) => return Err(e.into()),
            }
        }
        let canonical = dunce::canonicalize(&existing)?;
        if !canonical.starts_with(&self.root) {
            return Err(AppError::OutOfScope(rel.to_string()));
        }
        Ok(missing.into_iter().rev().fold(canonical, |p, s| p.join(s)))
    }
}

/// Splits a workspace path into validated segments. `""` means the root.
fn parse_relative(rel: &str) -> Result<Vec<String>, AppError> {
    if rel.is_empty() {
        return Ok(Vec::new());
    }
    let invalid = |why: &str| AppError::InvalidPath(format!("{rel}: {why}"));
    if rel.starts_with('/') {
        return Err(invalid("must be relative to the workspace"));
    }
    rel.split('/')
        .map(|seg| {
            if seg.is_empty() || seg == "." || seg == ".." {
                return Err(invalid("empty, '.' or '..' segments are not allowed"));
            }
            if seg.contains('\0') || seg.contains('\\') {
                return Err(invalid("contains a forbidden character"));
            }
            if cfg!(windows) && seg.contains(':') {
                // Drive prefixes ("C:") and alternate data streams ("a.txt:x").
                return Err(invalid("':' is not allowed"));
            }
            Ok(seg.to_string())
        })
        .collect()
}

/// Paths the app refuses to modify regardless of scope.
pub fn is_protected(rel: &str) -> bool {
    rel.split('/').any(|seg| seg.eq_ignore_ascii_case(".git"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn setup() -> (tempfile::TempDir, tempfile::TempDir, Scope) {
        let ws = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        fs::create_dir_all(ws.path().join("src/nested")).unwrap();
        fs::write(ws.path().join("src/main.rs"), "fn main() {}").unwrap();
        fs::write(outside.path().join("secret.txt"), "secret").unwrap();
        let scope = Scope::new(ws.path()).unwrap();
        (ws, outside, scope)
    }

    #[test]
    fn resolves_paths_inside_root() {
        let (_ws, _o, scope) = setup();
        let p = scope.resolve("src/main.rs").unwrap();
        assert!(p.starts_with(scope.root()));
        assert_eq!(scope.to_relative(&p).unwrap(), "src/main.rs");
        assert_eq!(scope.resolve("").unwrap(), scope.root());
    }

    #[test]
    fn allows_not_yet_existing_paths_inside_root() {
        let (_ws, _o, scope) = setup();
        let p = scope.resolve("src/new/deeper/file.ts").unwrap();
        assert!(p.starts_with(scope.root()));
    }

    #[test]
    fn rejects_traversal_and_absolute_paths() {
        let (_ws, _o, scope) = setup();
        for bad in [
            "..",
            "../x",
            "src/../../x",
            "/etc/passwd",
            "src//main.rs",
            "./src",
            "src\\..\\..\\x",
        ] {
            assert!(scope.resolve(bad).is_err(), "accepted {bad}");
        }
    }

    #[cfg(windows)]
    #[test]
    fn rejects_drive_prefixes_and_streams() {
        let (_ws, _o, scope) = setup();
        for bad in ["C:/Windows", "C:", "src/main.rs:hidden"] {
            assert!(scope.resolve(bad).is_err(), "accepted {bad}");
        }
    }

    #[test]
    fn rejects_root_as_entry() {
        let (_ws, _o, scope) = setup();
        assert!(scope.resolve_entry("").is_err());
        assert!(scope.resolve_entry("src").is_ok());
    }

    #[test]
    fn protected_paths() {
        assert!(is_protected(".git/config"));
        assert!(is_protected("sub/.GIT"));
        assert!(!is_protected("src/.gitignore"));
    }

    /// Symlinks need elevated rights or developer mode on Windows; skip if unavailable.
    #[test]
    fn rejects_symlink_escaping_root() {
        let (ws, outside, scope) = setup();
        let link = ws.path().join("escape");
        #[cfg(unix)]
        let made = std::os::unix::fs::symlink(outside.path(), &link).is_ok();
        #[cfg(windows)]
        let made = std::os::windows::fs::symlink_dir(outside.path(), &link).is_ok();
        if !made {
            eprintln!("symlinks unavailable; skipping");
            return;
        }
        assert!(matches!(
            scope.resolve("escape/secret.txt"),
            Err(AppError::OutOfScope(_))
        ));
        assert!(matches!(
            scope.resolve("escape"),
            Err(AppError::OutOfScope(_))
        ));
        // The link itself can still be removed or renamed as an entry.
        assert!(scope.resolve_entry("escape").is_ok());
    }
}
