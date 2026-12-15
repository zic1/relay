//! Git working-tree review through libgit2 (git2). libgit2 never runs hooks, `core.fsmonitor`
//! or external filters, so reading a repository can't execute anything it contains.
//!
//! Only a repository whose top folder *is* the workspace, with its Git data inside it, is
//! used: Relay never looks above or outside the folder the user opened. Paths are workspace
//! paths, validated by the scope; every operation is limited to the one file it names.

use std::path::Path;

use git2::{
    ApplyLocation, ApplyOptions, Delta, Diff, DiffOptions, ErrorCode, Index, Patch, Repository,
    RepositoryOpenFlags, RepositoryState, Status, StatusOptions,
};
use serde::Serialize;

use super::diff::{
    assign_ids, revert_hunk, trim_eol, DiffLine, FileDiff, Hunk, LineKind, MAX_DIFF_LINES,
};
use crate::workspace::fs_ops;
use crate::workspace::scope::{is_protected, Scope};
use crate::AppError;

/// Files bigger than this are treated as binary (not diffed line by line).
const MAX_DIFF_BYTES: i64 = 2 * 1024 * 1024;
/// Line counts in the file list are skipped beyond this many changed files.
const MAX_COUNTED_FILES: usize = 400;
/// The file list stops here.
const MAX_FILES: usize = 5_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum ChangeKind {
    Added,
    Modified,
    Deleted,
    Renamed,
    Typechange,
    Untracked,
    Conflicted,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChangedFile {
    pub path: String,
    pub kind: ChangeKind,
    pub additions: Option<u32>,
    pub deletions: Option<u32>,
    pub binary: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "state", rename_all = "kebab-case")]
pub enum RepoStatus {
    /// The workspace folder has no `.git` of its own.
    NotRepository,
    /// A repository Relay won't work with, and why.
    Unsupported { reason: String },
    #[serde(rename_all = "camelCase")]
    Ready {
        /// Branch name, or `None` when HEAD is detached.
        branch: Option<String>,
        /// Short id of the current commit; `None` before the first commit.
        head: Option<String>,
        /// A merge, rebase, cherry-pick... in progress.
        operation: Option<String>,
        staged: Vec<ChangedFile>,
        unstaged: Vec<ChangedFile>,
        truncated: bool,
    },
}

fn git_err(e: git2::Error) -> AppError {
    AppError::Internal(format!("Git: {}", e.message()))
}

/// Opens the repository at the workspace root, if there is one Relay may use.
pub fn open(scope: &Scope) -> Result<Result<Repository, RepoStatus>, AppError> {
    let root = scope.root();
    let repo = match Repository::open_ext(
        root,
        RepositoryOpenFlags::NO_SEARCH,
        std::iter::empty::<&std::ffi::OsStr>(),
    ) {
        Ok(r) => r,
        Err(e) if e.code() == ErrorCode::NotFound => return Ok(Err(RepoStatus::NotRepository)),
        Err(e) if e.code() == ErrorCode::Owner => {
            return Ok(Err(RepoStatus::Unsupported {
                reason: "Git doesn't trust this folder because another user owns it (see Git's safe.directory setting).".into(),
            }))
        }
        Err(e) => return Err(git_err(e)),
    };
    let unsupported = |reason: &str| {
        Ok(Err(RepoStatus::Unsupported {
            reason: reason.into(),
        }))
    };
    let Some(workdir) = repo.workdir() else {
        return unsupported("This is a bare repository: it has no working files to review.");
    };
    let same = |p: &Path| dunce::canonicalize(p).map(|c| c == root).unwrap_or(false);
    if !same(workdir) {
        return unsupported("The repository's working folder isn't this workspace.");
    }
    let inside = dunce::canonicalize(repo.path())
        .map(|g| g.starts_with(root))
        .unwrap_or(false);
    if !inside {
        return unsupported("This workspace's Git data is stored outside it (a worktree or submodule). Open the main repository folder to review changes.");
    }
    Ok(Ok(repo))
}

fn state_name(state: RepositoryState) -> Option<String> {
    let name = match state {
        RepositoryState::Clean => return None,
        RepositoryState::Merge => "merge",
        RepositoryState::Revert | RepositoryState::RevertSequence => "revert",
        RepositoryState::CherryPick | RepositoryState::CherryPickSequence => "cherry-pick",
        RepositoryState::Bisect => "bisect",
        RepositoryState::Rebase
        | RepositoryState::RebaseInteractive
        | RepositoryState::RebaseMerge => "rebase",
        RepositoryState::ApplyMailbox | RepositoryState::ApplyMailboxOrRebase => "am",
    };
    Some(name.into())
}

fn base_options() -> DiffOptions {
    let mut o = DiffOptions::new();
    o.context_lines(3)
        .indent_heuristic(true)
        .max_size(MAX_DIFF_BYTES)
        .ignore_submodules(true);
    o
}

/// Working tree against the index (what isn't staged), untracked files included.
fn unstaged_diff<'r>(
    repo: &'r Repository,
    index: &Index,
    path: Option<&str>,
    reverse: bool,
) -> Result<Diff<'r>, AppError> {
    let mut o = base_options();
    o.include_untracked(true)
        .recurse_untracked_dirs(true)
        .show_untracked_content(true)
        .reverse(reverse);
    if let Some(p) = path {
        o.pathspec(p).disable_pathspec_match(true);
    }
    repo.diff_index_to_workdir(Some(index), Some(&mut o))
        .map_err(git_err)
}

/// The index against HEAD (what is staged). Before the first commit, against nothing.
fn staged_diff<'r>(
    repo: &'r Repository,
    index: &Index,
    path: Option<&str>,
    reverse: bool,
) -> Result<Diff<'r>, AppError> {
    let tree = head_tree(repo)?;
    let mut o = base_options();
    o.reverse(reverse);
    if let Some(p) = path {
        o.pathspec(p).disable_pathspec_match(true);
    }
    repo.diff_tree_to_index(tree.as_ref(), Some(index), Some(&mut o))
        .map_err(git_err)
}

fn head_tree(repo: &Repository) -> Result<Option<git2::Tree<'_>>, AppError> {
    match repo.head() {
        Ok(h) => Ok(Some(h.peel_to_tree().map_err(git_err)?)),
        Err(e) if matches!(e.code(), ErrorCode::UnbornBranch | ErrorCode::NotFound) => Ok(None),
        Err(e) => Err(git_err(e)),
    }
}

/// Line counts per path for one side, while there are few enough files.
fn counts(diff: &Diff<'_>) -> std::collections::HashMap<String, (u32, u32, bool)> {
    let mut out = std::collections::HashMap::new();
    if diff.deltas().len() > MAX_COUNTED_FILES {
        return out;
    }
    for (i, delta) in diff.deltas().enumerate() {
        let Some(path) = delta
            .new_file()
            .path()
            .or_else(|| delta.old_file().path())
            .and_then(Path::to_str)
        else {
            continue;
        };
        let patch = Patch::from_diff(diff, i).ok().flatten();
        let binary = patch.as_ref().is_none_or(|p| p.delta().flags().is_binary());
        let (adds, dels) = patch
            .and_then(|p| p.line_stats().ok())
            .map(|(_, a, d)| (a as u32, d as u32))
            .unwrap_or((0, 0));
        out.insert(path.replace('\\', "/"), (adds, dels, binary));
    }
    out
}

pub fn status(scope: &Scope) -> Result<RepoStatus, AppError> {
    let repo = match open(scope)? {
        Ok(r) => r,
        Err(status) => return Ok(status),
    };
    let (branch, head) = match repo.head() {
        Ok(h) => (
            h.is_branch()
                .then(|| h.shorthand().ok().map(str::to_string))
                .flatten(),
            h.target().map(|id| id.to_string()[..7].to_string()),
        ),
        Err(e) if matches!(e.code(), ErrorCode::UnbornBranch | ErrorCode::NotFound) => {
            // Before the first commit HEAD names a branch that doesn't exist yet.
            let name = repo.find_reference("HEAD").ok().and_then(|r| {
                r.symbolic_target()
                    .ok()
                    .flatten()
                    .map(|t| t.trim_start_matches("refs/heads/").to_string())
            });
            (name, None)
        }
        Err(e) => return Err(git_err(e)),
    };

    let mut opts = StatusOptions::new();
    opts.include_untracked(true)
        .recurse_untracked_dirs(true)
        .include_ignored(false)
        .exclude_submodules(true)
        .renames_head_to_index(false)
        .renames_index_to_workdir(false);
    let statuses = repo.statuses(Some(&mut opts)).map_err(git_err)?;
    let index = repo.index().map_err(git_err)?;
    let staged_counts = counts(&staged_diff(&repo, &index, None, false)?);
    let unstaged_counts = counts(&unstaged_diff(&repo, &index, None, false)?);

    let mut staged = Vec::new();
    let mut unstaged = Vec::new();
    let mut truncated = false;
    for entry in statuses.iter() {
        if staged.len() + unstaged.len() >= MAX_FILES {
            truncated = true;
            break;
        }
        let Ok(path) = entry.path() else { continue };
        let path = path.replace('\\', "/");
        if is_protected(&path) {
            continue;
        }
        let s = entry.status();
        let file =
            |kind: ChangeKind, counts: &std::collections::HashMap<String, (u32, u32, bool)>| {
                let c = counts.get(&path);
                ChangedFile {
                    path: path.clone(),
                    kind,
                    additions: c.map(|c| c.0),
                    deletions: c.map(|c| c.1),
                    binary: c.is_some_and(|c| c.2),
                }
            };
        if s.contains(Status::CONFLICTED) {
            unstaged.push(file(ChangeKind::Conflicted, &unstaged_counts));
            continue;
        }
        let index_kind = if s.contains(Status::INDEX_NEW) {
            Some(ChangeKind::Added)
        } else if s.contains(Status::INDEX_DELETED) {
            Some(ChangeKind::Deleted)
        } else if s.contains(Status::INDEX_RENAMED) {
            Some(ChangeKind::Renamed)
        } else if s.contains(Status::INDEX_TYPECHANGE) {
            Some(ChangeKind::Typechange)
        } else if s.contains(Status::INDEX_MODIFIED) {
            Some(ChangeKind::Modified)
        } else {
            None
        };
        let work_kind = if s.contains(Status::WT_NEW) {
            Some(ChangeKind::Untracked)
        } else if s.contains(Status::WT_DELETED) {
            Some(ChangeKind::Deleted)
        } else if s.contains(Status::WT_RENAMED) {
            Some(ChangeKind::Renamed)
        } else if s.contains(Status::WT_TYPECHANGE) {
            Some(ChangeKind::Typechange)
        } else if s.contains(Status::WT_MODIFIED) {
            Some(ChangeKind::Modified)
        } else {
            None
        };
        if let Some(k) = index_kind {
            staged.push(file(k, &staged_counts));
        }
        if let Some(k) = work_kind {
            unstaged.push(file(k, &unstaged_counts));
        }
    }
    let by_path = |a: &ChangedFile, b: &ChangedFile| a.path.cmp(&b.path);
    staged.sort_by(by_path);
    unstaged.sort_by(by_path);
    Ok(RepoStatus::Ready {
        branch,
        head,
        operation: state_name(repo.state()),
        staged,
        unstaged,
        truncated,
    })
}

fn require_repo(scope: &Scope) -> Result<Repository, AppError> {
    match open(scope)? {
        Ok(r) => Ok(r),
        Err(RepoStatus::Unsupported { reason }) => Err(AppError::InvalidInput(reason)),
        Err(_) => Err(AppError::NotFound(
            "This workspace isn't a Git repository.".into(),
        )),
    }
}

/// Validates a path the WebView sent: a workspace path, inside the scope, outside `.git`.
fn checked_path(scope: &Scope, path: &str) -> Result<String, AppError> {
    scope.resolve(path)?;
    if is_protected(path) {
        return Err(AppError::Protected(path.to_string()));
    }
    Ok(path.to_string())
}

/// The hunks of the single file in `diff`. `reversed` diffs have their sides swapped back,
/// so hunk ids match the forward diff the user saw.
fn file_diff(diff: &Diff<'_>, path: &str, reversed: bool) -> Result<FileDiff, AppError> {
    let mut out = FileDiff {
        path: path.to_string(),
        ..FileDiff::default()
    };
    let Some(delta) = diff.deltas().next() else {
        return Ok(out);
    };
    if delta.flags().is_binary() {
        out.binary = true;
        return Ok(out);
    }
    let Some(patch) = Patch::from_diff(diff, 0).map_err(git_err)? else {
        out.binary = true;
        return Ok(out);
    };
    // Whether a file is binary is only known once its content was loaded.
    if patch.delta().flags().is_binary() {
        out.binary = true;
        return Ok(out);
    }
    let mut sides = Vec::new();
    let mut total = 0usize;
    for h in 0..patch.num_hunks() {
        let (hunk, n) = patch.hunk(h).map_err(git_err)?;
        let mut lines = Vec::with_capacity(n);
        let mut old_side = Vec::new();
        let mut new_side = Vec::new();
        for l in 0..n {
            let line = patch.line_in_hunk(h, l).map_err(git_err)?;
            let content = trim_eol(line.content());
            let kind = match (line.origin(), reversed) {
                (' ', _) => LineKind::Context,
                ('+', false) | ('-', true) => LineKind::Add,
                ('-', false) | ('+', true) => LineKind::Delete,
                // '=', '>', '<': "no newline at end of file" markers.
                _ => {
                    if let Some(last) = lines.last_mut() {
                        let last: &mut DiffLine = last;
                        last.no_newline = true;
                    }
                    continue;
                }
            };
            match kind {
                LineKind::Context => {
                    old_side.push(content.to_vec());
                    new_side.push(content.to_vec());
                }
                LineKind::Delete => {
                    old_side.push(content.to_vec());
                    out.deletions += 1;
                }
                LineKind::Add => {
                    new_side.push(content.to_vec());
                    out.additions += 1;
                }
            }
            let (old_no, new_no) = if reversed {
                (line.new_lineno(), line.old_lineno())
            } else {
                (line.old_lineno(), line.new_lineno())
            };
            lines.push(DiffLine {
                kind,
                old_no,
                new_no,
                text: String::from_utf8_lossy(content).into_owned(),
                no_newline: false,
                raw: content.to_vec(),
            });
        }
        total += lines.len();
        if total > MAX_DIFF_LINES {
            out.too_large = true;
            out.hunks.clear();
            return Ok(out);
        }
        let (os, ol, ns, nl) = if reversed {
            (
                hunk.new_start(),
                hunk.new_lines(),
                hunk.old_start(),
                hunk.old_lines(),
            )
        } else {
            (
                hunk.old_start(),
                hunk.old_lines(),
                hunk.new_start(),
                hunk.new_lines(),
            )
        };
        out.hunks.push(Hunk {
            id: String::new(),
            header: format!("@@ -{os},{ol} +{ns},{nl} @@"),
            old_start: os,
            old_lines: ol,
            new_start: ns,
            new_lines: nl,
            lines,
        });
        sides.push((old_side, new_side));
    }
    assign_ids(&mut out.hunks, &sides);
    Ok(out)
}

/// The diff of one file: staged (index against HEAD) or not (working tree against index).
pub fn diff(scope: &Scope, path: &str, staged: bool) -> Result<FileDiff, AppError> {
    let path = checked_path(scope, path)?;
    let repo = require_repo(scope)?;
    let index = repo.index().map_err(git_err)?;
    let d = if staged {
        staged_diff(&repo, &index, Some(&path), false)?
    } else {
        unstaged_diff(&repo, &index, Some(&path), false)?
    };
    file_diff(&d, &path, false)
}

/// Applies only the hunk `hunk_id` of `diff` at `location`. The diff must be the one whose
/// "old" side is what `location` holds now (reversed diffs for unstage and discard).
fn apply_hunk(
    repo: &Repository,
    diff: &Diff<'_>,
    path: &str,
    hunk_id: &str,
    reversed: bool,
    location: ApplyLocation,
) -> Result<(), AppError> {
    let shown = file_diff(diff, path, reversed)?;
    let Some(target) = shown.hunks.iter().find(|h| h.id == hunk_id) else {
        return Err(AppError::Conflict(
            "This change is no longer there; the file changed. Refreshed.".into(),
        ));
    };
    // In the diff being applied, the sides are as libgit2 computed them.
    let want = if reversed {
        (
            target.new_start,
            target.new_lines,
            target.old_start,
            target.old_lines,
        )
    } else {
        (
            target.old_start,
            target.old_lines,
            target.new_start,
            target.new_lines,
        )
    };
    let mut matched = 0;
    let mut opts = ApplyOptions::new();
    opts.hunk_callback(|h| {
        let ok =
            h.is_some_and(|h| (h.old_start(), h.old_lines(), h.new_start(), h.new_lines()) == want);
        if ok {
            matched += 1;
        }
        ok
    });
    repo.apply(diff, location, Some(&mut opts))
        .map_err(git_err)?;
    drop(opts);
    if matched != 1 {
        return Err(AppError::Conflict(
            "Relay couldn't apply just that change. Refreshed.".into(),
        ));
    }
    Ok(())
}

fn refuse_conflicted(repo: &Repository, path: &str) -> Result<(), AppError> {
    let s = repo.status_file(Path::new(path)).unwrap_or(Status::CURRENT);
    if s.contains(Status::CONFLICTED) {
        return Err(AppError::InvalidInput(
            "This file has merge conflicts. Resolve them in the file, then stage the whole file."
                .into(),
        ));
    }
    Ok(())
}

/// Stages the whole file, or one hunk of it.
pub fn stage(scope: &Scope, path: &str, hunk_id: Option<&str>) -> Result<(), AppError> {
    let path = checked_path(scope, path)?;
    let repo = require_repo(scope)?;
    let mut index = repo.index().map_err(git_err)?;
    match hunk_id {
        None => {
            if scope.resolve(&path)?.exists() {
                index.add_path(Path::new(&path)).map_err(git_err)?;
            } else {
                index.remove_path(Path::new(&path)).map_err(git_err)?;
            }
            index.write().map_err(git_err)?;
        }
        Some(id) => {
            refuse_conflicted(&repo, &path)?;
            let d = unstaged_diff(&repo, &index, Some(&path), false)?;
            if d.deltas()
                .next()
                .is_some_and(|d| d.status() == Delta::Untracked)
            {
                // A new file is one hunk: staging it adds the file.
                if !file_diff(&d, &path, false)?
                    .hunks
                    .iter()
                    .any(|h| h.id == id)
                {
                    return Err(AppError::Conflict(
                        "This change is no longer there; the file changed. Refreshed.".into(),
                    ));
                }
                index.add_path(Path::new(&path)).map_err(git_err)?;
                index.write().map_err(git_err)?;
                return Ok(());
            }
            apply_hunk(&repo, &d, &path, id, false, ApplyLocation::Index)?;
        }
    }
    Ok(())
}

/// Unstages the whole file, or one hunk of it. The working tree isn't touched.
pub fn unstage(scope: &Scope, path: &str, hunk_id: Option<&str>) -> Result<(), AppError> {
    let path = checked_path(scope, path)?;
    let repo = require_repo(scope)?;
    match hunk_id {
        None => match repo.head() {
            Ok(head) => {
                let commit = head.peel_to_commit().map_err(git_err)?;
                repo.reset_default(Some(commit.as_object()), [path.as_str()])
                    .map_err(git_err)?;
            }
            Err(e) if matches!(e.code(), ErrorCode::UnbornBranch | ErrorCode::NotFound) => {
                let mut index = repo.index().map_err(git_err)?;
                index.remove_path(Path::new(&path)).map_err(git_err)?;
                index.write().map_err(git_err)?;
            }
            Err(e) => return Err(git_err(e)),
        },
        Some(id) => {
            let index = repo.index().map_err(git_err)?;
            let d = staged_diff(&repo, &index, Some(&path), true)?;
            apply_hunk(&repo, &d, &path, id, true, ApplyLocation::Index)?;
        }
    }
    Ok(())
}

/// Whether discarding `path` would delete an untracked file (rather than restore a version).
pub fn is_untracked(scope: &Scope, path: &str) -> Result<bool, AppError> {
    let path = checked_path(scope, path)?;
    let repo = require_repo(scope)?;
    let s = repo.status_file(Path::new(&path)).map_err(git_err)?;
    Ok(s.contains(Status::WT_NEW))
}

/// Puts the file (or one hunk of it) back to its staged version. The caller keeps a backup.
pub fn discard_tracked(scope: &Scope, path: &str, hunk_id: Option<&str>) -> Result<(), AppError> {
    let path = checked_path(scope, path)?;
    let repo = require_repo(scope)?;
    refuse_conflicted(&repo, &path)?;
    let mut index = repo.index().map_err(git_err)?;
    match hunk_id {
        None => {
            let mut co = git2::build::CheckoutBuilder::new();
            co.force()
                .path(&path)
                .disable_pathspec_match(true)
                .recreate_missing(true)
                .update_index(false);
            repo.checkout_index(Some(&mut index), Some(&mut co))
                .map_err(git_err)?;
        }
        Some(id) => {
            // Done on the file's own bytes rather than by libgit2, which would re-check out
            // the whole file and could change every line ending (core.autocrlf).
            let d = unstaged_diff(&repo, &index, Some(&path), false)?;
            if d.deltas()
                .next()
                .is_some_and(|d| d.status() == Delta::Untracked)
            {
                return Err(AppError::InvalidInput(
                    "This file isn't tracked by Git yet; discard the whole file instead.".into(),
                ));
            }
            let shown = file_diff(&d, &path, false)?;
            let stale = || {
                AppError::Conflict(
                    "This change is no longer there; the file changed. Refreshed.".into(),
                )
            };
            let hunk = shown.hunks.iter().find(|h| h.id == id).ok_or_else(stale)?;
            let current = std::fs::read(scope.resolve(&path)?)?;
            let reverted = revert_hunk(&current, hunk).ok_or_else(stale)?;
            fs_ops::write_bytes(scope, &path, &reverted)?;
        }
    }
    Ok(())
}
