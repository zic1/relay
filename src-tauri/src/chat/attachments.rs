//! Reads the files a user attaches to a message, through the workspace scope.

use std::collections::HashSet;

use super::types::AttachmentInput;
use crate::workspace::fs_ops;
use crate::workspace::scope::Scope;
use crate::AppError;

pub const MAX_FILES: usize = 20;
pub const MAX_FILE_BYTES: u64 = 256 * 1024;
pub const MAX_TOTAL_BYTES: u64 = 1024 * 1024;

/// Reads each path (workspace-relative) as UTF-8 text. Paths outside the workspace, binary
/// files and files over the limits are refused with a message naming the file.
pub fn read(scope: &Scope, paths: &[String]) -> Result<Vec<AttachmentInput>, AppError> {
    let mut seen = HashSet::new();
    let paths: Vec<&String> = paths.iter().filter(|p| seen.insert(p.as_str())).collect();
    if paths.len() > MAX_FILES {
        return Err(AppError::InvalidInput(format!(
            "You can attach at most {MAX_FILES} files to one message."
        )));
    }
    let mut total = 0;
    let mut out = Vec::with_capacity(paths.len());
    for path in paths {
        let file = fs_ops::read_file(scope, path)?;
        if file.size_bytes > MAX_FILE_BYTES {
            return Err(AppError::InvalidInput(format!(
                "{path} is {} KB; attached files can be at most {} KB.",
                file.size_bytes / 1024,
                MAX_FILE_BYTES / 1024
            )));
        }
        let Some(text) = file.text else {
            return Err(AppError::InvalidInput(format!(
                "{path} isn't a text file, so it can't be attached."
            )));
        };
        total += file.size_bytes;
        if total > MAX_TOTAL_BYTES {
            return Err(AppError::InvalidInput(format!(
                "The attached files add up to more than {} KB. Attach fewer files.",
                MAX_TOTAL_BYTES / 1024
            )));
        }
        out.push(AttachmentInput {
            path: file.path,
            text,
            size_bytes: file.size_bytes,
            sha256: file.sha256,
        });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    fn setup() -> (tempfile::TempDir, Scope) {
        let ws = tempfile::tempdir().unwrap();
        fs::create_dir_all(ws.path().join("src")).unwrap();
        fs::write(ws.path().join("src/a.rs"), "fn a() {}").unwrap();
        fs::write(ws.path().join("bin.dat"), [0u8, 1, 2, 3]).unwrap();
        fs::write(
            ws.path().join("big.txt"),
            "x".repeat(MAX_FILE_BYTES as usize + 1),
        )
        .unwrap();
        let scope = Scope::new(ws.path()).unwrap();
        (ws, scope)
    }

    #[test]
    fn reads_text_files_once() {
        let (_ws, scope) = setup();
        let files = read(&scope, &["src/a.rs".into(), "src/a.rs".into()]).unwrap();
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].text, "fn a() {}");
        assert_eq!(files[0].size_bytes, 9);
    }

    #[test]
    fn refuses_binary_large_and_outside_files() {
        let (_ws, scope) = setup();
        assert!(matches!(
            read(&scope, &["bin.dat".into()]),
            Err(AppError::InvalidInput(_))
        ));
        assert!(matches!(
            read(&scope, &["big.txt".into()]),
            Err(AppError::InvalidInput(_))
        ));
        assert!(read(&scope, &["../outside.txt".into()]).is_err());
        assert!(read(&scope, &["missing.rs".into()]).is_err());
        let many: Vec<String> = (0..=MAX_FILES).map(|i| format!("f{i}")).collect();
        assert!(matches!(
            read(&scope, &many),
            Err(AppError::InvalidInput(_))
        ));
    }
}
