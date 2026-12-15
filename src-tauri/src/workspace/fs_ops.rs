//! File operations inside a workspace. Every function takes a [`Scope`] and
//! workspace-relative paths; nothing here accepts an absolute path from the caller.

use std::collections::HashSet;
use std::fs;
use std::io::Read;
use std::path::Path;

use chrono::{DateTime, Utc};
use serde::Serialize;
use sha2::{Digest, Sha256};

use super::scope::{is_protected, Scope};
use crate::AppError;

/// Files larger than this are not loaded into the viewer.
pub const MAX_TEXT_BYTES: u64 = 2 * 1024 * 1024;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileEntry {
    pub path: String,
    pub name: String,
    pub kind: &'static str,
    pub size_bytes: Option<u64>,
    pub modified_at: Option<String>,
    pub ignored: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileContent {
    pub path: String,
    pub text: Option<String>,
    pub encoding: &'static str,
    pub size_bytes: u64,
    pub sha256: String,
}

fn join_rel(dir: &str, name: &str) -> String {
    if dir.is_empty() {
        name.to_string()
    } else {
        format!("{dir}/{name}")
    }
}

fn guard_mutation(rel: &str) -> Result<(), AppError> {
    if is_protected(rel) {
        return Err(AppError::Protected(rel.to_string()));
    }
    Ok(())
}

pub fn list_dir(scope: &Scope, rel: &str) -> Result<Vec<FileEntry>, AppError> {
    let dir = scope.resolve(rel)?;
    if !dir.is_dir() {
        return Err(AppError::InvalidPath(format!("{rel}: not a directory")));
    }

    // Entries that survive .gitignore / .ignore rules; everything else is marked ignored.
    let visible: HashSet<_> = ignore::WalkBuilder::new(&dir)
        .max_depth(Some(1))
        .hidden(false)
        .git_global(false)
        .require_git(false)
        .build()
        .filter_map(Result::ok)
        .filter(|e| e.depth() == 1)
        .map(|e| e.into_path())
        .collect();

    let mut entries = Vec::new();
    for item in fs::read_dir(&dir)? {
        let item = item?;
        let name = item.file_name().to_string_lossy().into_owned();
        let meta = item.metadata()?; // does not follow symlinks
        let ft = meta.file_type();
        let kind = if ft.is_symlink() {
            "symlink"
        } else if ft.is_dir() {
            "directory"
        } else {
            "file"
        };
        entries.push(FileEntry {
            path: join_rel(rel, &name),
            ignored: name.eq_ignore_ascii_case(".git") || !visible.contains(&item.path()),
            size_bytes: ft.is_file().then_some(meta.len()),
            modified_at: meta
                .modified()
                .ok()
                .map(|t| DateTime::<Utc>::from(t).to_rfc3339()),
            name,
            kind,
        });
    }
    entries.sort_by(|a, b| {
        (a.kind != "directory", a.name.to_lowercase())
            .cmp(&(b.kind != "directory", b.name.to_lowercase()))
    });
    Ok(entries)
}

fn sha256_file(path: &Path) -> Result<String, AppError> {
    let mut file = fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex::encode(hasher.finalize()))
}

fn content_from_bytes(rel: &str, bytes: Vec<u8>) -> FileContent {
    let size_bytes = bytes.len() as u64;
    let sha256 = hex::encode(Sha256::digest(&bytes));
    let sniff = &bytes[..bytes.len().min(8000)];
    let (text, encoding) = if sniff.contains(&0) {
        (None, "binary")
    } else {
        match String::from_utf8(bytes) {
            Ok(s) => (Some(s), "utf-8"),
            Err(_) => (None, "binary"),
        }
    };
    FileContent {
        path: rel.to_string(),
        text,
        encoding,
        size_bytes,
        sha256,
    }
}

pub fn read_file(scope: &Scope, rel: &str) -> Result<FileContent, AppError> {
    let path = scope.resolve(rel)?;
    let meta = fs::metadata(&path)?;
    if !meta.is_file() {
        return Err(AppError::InvalidPath(format!("{rel}: not a file")));
    }
    if meta.len() > MAX_TEXT_BYTES {
        return Ok(FileContent {
            path: rel.to_string(),
            text: None,
            encoding: "too-large",
            size_bytes: meta.len(),
            sha256: sha256_file(&path)?,
        });
    }
    Ok(content_from_bytes(rel, fs::read(&path)?))
}

/// Writes `text` atomically.
///
/// `expected_sha256` is the hash the caller last read: `None` means "create a new file"
/// (fails if one exists); `Some` fails with `Conflict` if the file changed or vanished.
pub fn write_file(
    scope: &Scope,
    rel: &str,
    text: &str,
    expected_sha256: Option<&str>,
) -> Result<FileContent, AppError> {
    guard_mutation(rel)?;
    let path = scope.resolve(rel)?;
    if path == scope.root() {
        return Err(AppError::InvalidPath(
            "cannot write to the workspace root".into(),
        ));
    }
    match (path.symlink_metadata(), expected_sha256) {
        (Ok(meta), _) if meta.is_dir() => {
            return Err(AppError::InvalidPath(format!("{rel}: is a directory")));
        }
        (Ok(_), None) => return Err(AppError::AlreadyExists(rel.to_string())),
        (Ok(_), Some(expected)) => {
            if sha256_file(&path)? != expected {
                return Err(AppError::Conflict(format!(
                    "{rel} changed on disk since it was opened"
                )));
            }
        }
        (Err(_), Some(_)) => {
            return Err(AppError::Conflict(format!(
                "{rel} was deleted since it was opened"
            )));
        }
        (Err(_), None) => {}
    }

    let parent = path
        .parent()
        .ok_or_else(|| AppError::InvalidPath(rel.to_string()))?;
    if !parent.is_dir() {
        return Err(AppError::NotFound(format!("parent folder of {rel}")));
    }
    let file_name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let tmp = parent.join(format!(
        ".{file_name}.relay-{}.tmp",
        uuid::Uuid::new_v4().simple()
    ));
    fs::write(&tmp, text.as_bytes())?;
    if let Err(err) = fs::rename(&tmp, &path) {
        let _ = fs::remove_file(&tmp);
        return Err(err.into());
    }
    Ok(content_from_bytes(rel, text.as_bytes().to_vec()))
}

/// Replaces (or creates) a file with `bytes`, atomically, without a conflict check. Only for
/// callers that checked the current content themselves (undo of a review discard).
pub fn write_bytes(scope: &Scope, rel: &str, bytes: &[u8]) -> Result<(), AppError> {
    guard_mutation(rel)?;
    let path = scope.resolve(rel)?;
    if path == scope.root() || path.is_dir() {
        return Err(AppError::InvalidPath(format!("{rel}: not a file")));
    }
    let parent = path
        .parent()
        .ok_or_else(|| AppError::InvalidPath(rel.to_string()))?;
    fs::create_dir_all(parent)?;
    let file_name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let tmp = parent.join(format!(
        ".{file_name}.relay-{}.tmp",
        uuid::Uuid::new_v4().simple()
    ));
    fs::write(&tmp, bytes)?;
    if let Err(err) = fs::rename(&tmp, &path) {
        let _ = fs::remove_file(&tmp);
        return Err(err.into());
    }
    Ok(())
}

pub fn create_dir(scope: &Scope, rel: &str) -> Result<(), AppError> {
    guard_mutation(rel)?;
    let path = scope.resolve_entry(rel)?;
    fs::create_dir(&path)?;
    Ok(())
}

pub fn rename(scope: &Scope, from: &str, to: &str) -> Result<(), AppError> {
    guard_mutation(from)?;
    guard_mutation(to)?;
    let src = scope.resolve_entry(from)?;
    let dst = scope.resolve_entry(to)?;
    src.symlink_metadata()
        .map_err(|_| AppError::NotFound(from.to_string()))?;
    // Allow a pure case change on case-insensitive filesystems (a.txt â†’ A.txt).
    let case_only = src
        .to_string_lossy()
        .eq_ignore_ascii_case(&dst.to_string_lossy());
    if dst.symlink_metadata().is_ok() && !case_only {
        return Err(AppError::AlreadyExists(to.to_string()));
    }
    fs::rename(&src, &dst)?;
    Ok(())
}

/// Moves the entry to the OS trash / Recycle Bin rather than deleting it permanently.
pub fn delete_to_trash(scope: &Scope, rel: &str) -> Result<(), AppError> {
    guard_mutation(rel)?;
    let path = scope.resolve_entry(rel)?;
    path.symlink_metadata()
        .map_err(|_| AppError::NotFound(rel.to_string()))?;
    trash::delete(&path)
        .map_err(|e| AppError::Io(format!("could not move {rel} to the trash: {e}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup() -> (tempfile::TempDir, Scope) {
        let ws = tempfile::tempdir().unwrap();
        fs::create_dir_all(ws.path().join("src")).unwrap();
        fs::create_dir_all(ws.path().join(".git")).unwrap();
        fs::write(ws.path().join("src/a.txt"), "hello").unwrap();
        fs::write(ws.path().join(".gitignore"), "build/\n").unwrap();
        fs::create_dir_all(ws.path().join("build")).unwrap();
        let scope = Scope::new(ws.path()).unwrap();
        (ws, scope)
    }

    #[test]
    fn lists_with_ignore_flags_and_dirs_first() {
        let (_ws, scope) = setup();
        let entries = list_dir(&scope, "").unwrap();
        let names: Vec<_> = entries
            .iter()
            .map(|e| (e.name.as_str(), e.ignored))
            .collect();
        assert_eq!(
            names,
            vec![
                (".git", true),
                ("build", true),
                ("src", false),
                (".gitignore", false)
            ]
        );
        assert_eq!(list_dir(&scope, "src").unwrap()[0].path, "src/a.txt");
    }

    #[test]
    fn write_detects_conflicts_and_creates_atomically() {
        let (_ws, scope) = setup();
        let original = read_file(&scope, "src/a.txt").unwrap();
        assert_eq!(original.text.as_deref(), Some("hello"));

        assert!(matches!(
            write_file(&scope, "src/a.txt", "x", None),
            Err(AppError::AlreadyExists(_))
        ));
        assert!(matches!(
            write_file(&scope, "src/a.txt", "x", Some("deadbeef")),
            Err(AppError::Conflict(_))
        ));

        let updated = write_file(&scope, "src/a.txt", "world", Some(&original.sha256)).unwrap();
        assert_eq!(
            read_file(&scope, "src/a.txt").unwrap().sha256,
            updated.sha256
        );

        write_file(&scope, "src/new.txt", "new", None).unwrap();
        let leftovers: Vec<_> = list_dir(&scope, "src")
            .unwrap()
            .into_iter()
            .filter(|e| e.name.ends_with(".tmp"))
            .collect();
        assert!(leftovers.is_empty());
    }

    #[test]
    fn refuses_to_touch_git_dir() {
        let (_ws, scope) = setup();
        assert!(matches!(
            write_file(&scope, ".git/config", "x", None),
            Err(AppError::Protected(_))
        ));
        assert!(matches!(
            delete_to_trash(&scope, ".git"),
            Err(AppError::Protected(_))
        ));
        assert!(matches!(
            rename(&scope, "src", ".git/src"),
            Err(AppError::Protected(_))
        ));
    }

    #[test]
    fn detects_binary() {
        let (ws, scope) = setup();
        fs::write(ws.path().join("bin.dat"), [0u8, 1, 2, 3]).unwrap();
        let c = read_file(&scope, "bin.dat").unwrap();
        assert_eq!(c.encoding, "binary");
        assert!(c.text.is_none());
    }

    #[test]
    fn rename_and_create_dir() {
        let (_ws, scope) = setup();
        create_dir(&scope, "src/sub").unwrap();
        assert!(matches!(
            create_dir(&scope, "src/sub"),
            Err(AppError::AlreadyExists(_))
        ));
        rename(&scope, "src/a.txt", "src/sub/b.txt").unwrap();
        assert!(read_file(&scope, "src/sub/b.txt").is_ok());
        assert!(matches!(
            rename(&scope, "src/missing", "src/x"),
            Err(AppError::NotFound(_))
        ));
    }
}
