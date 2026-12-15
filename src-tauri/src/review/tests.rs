//! Change review against real repositories in temporary folders (never the user's project).

use std::fs;
use std::path::Path;

use git2::{Repository, Signature};

use super::git::{self, ChangeKind, RepoStatus};
use super::{DiscardResult, ReviewService};
use crate::workspace::scope::Scope;
use crate::AppError;

/// 20 numbered lines, so edits at lines 2 and 18 make two separate hunks.
fn lines(changed: &[(usize, &str)]) -> String {
    (1..=20)
        .map(|i| {
            changed
                .iter()
                .find(|(n, _)| *n == i)
                .map_or(format!("line {i}\n"), |(_, t)| format!("{t}\n"))
        })
        .collect()
}

fn commit_all(repo: &Repository, message: &str) {
    let mut index = repo.index().unwrap();
    index
        .add_all(["*"].iter(), git2::IndexAddOption::DEFAULT, None)
        .unwrap();
    index.write().unwrap();
    let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
    let sig = Signature::now("Test", "test@example.invalid").unwrap();
    let parent = repo.head().ok().and_then(|h| h.peel_to_commit().ok());
    let parents: Vec<&git2::Commit> = parent.iter().collect();
    repo.commit(Some("HEAD"), &sig, &sig, message, &tree, &parents)
        .unwrap();
}

struct Fixture {
    _dir: tempfile::TempDir,
    root: std::path::PathBuf,
    scope: Scope,
    repo: Repository,
}

impl Fixture {
    /// A repository with `a.txt` (20 lines) committed.
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(dir.path()).unwrap();
        let repo = Repository::init(&root).unwrap();
        // Independent of the machine's global Git settings.
        repo.config()
            .unwrap()
            .set_bool("core.autocrlf", false)
            .unwrap();
        fs::write(root.join("a.txt"), lines(&[])).unwrap();
        commit_all(&repo, "first");
        let scope = Scope::new(&root).unwrap();
        Self {
            _dir: dir,
            root,
            scope,
            repo,
        }
    }

    fn write(&self, rel: &str, text: &str) {
        fs::write(self.root.join(rel), text).unwrap();
    }

    fn read(&self, rel: &str) -> String {
        fs::read_to_string(self.root.join(rel)).unwrap()
    }

    fn ready(&self) -> (Vec<git::ChangedFile>, Vec<git::ChangedFile>) {
        match git::status(&self.scope).unwrap() {
            RepoStatus::Ready {
                staged, unstaged, ..
            } => (staged, unstaged),
            other => panic!("not ready: {other:?}"),
        }
    }

    /// The content Git has staged for `rel`.
    fn staged_text(&self, rel: &str) -> String {
        let mut index = self.repo.index().unwrap();
        index.read(true).unwrap();
        let entry = index.get_path(Path::new(rel), 0).unwrap();
        let blob = self.repo.find_blob(entry.id).unwrap();
        String::from_utf8(blob.content().to_vec()).unwrap()
    }
}

#[test]
fn a_plain_folder_or_a_subfolder_of_a_repo_is_not_a_repository() {
    let dir = tempfile::tempdir().unwrap();
    let scope = Scope::new(dir.path()).unwrap();
    assert!(matches!(
        git::status(&scope).unwrap(),
        RepoStatus::NotRepository
    ));

    // Relay never looks above the workspace for a repository.
    let f = Fixture::new();
    fs::create_dir(f.root.join("sub")).unwrap();
    let sub = Scope::new(&f.root.join("sub")).unwrap();
    assert!(matches!(
        git::status(&sub).unwrap(),
        RepoStatus::NotRepository
    ));
}

#[test]
fn status_lists_staged_unstaged_and_untracked_with_counts() {
    let f = Fixture::new();
    f.write("a.txt", &lines(&[(2, "two"), (18, "eighteen")]));
    f.write("new.txt", "hello\nworld\n");
    f.write("staged.txt", "s\n");
    git::stage(&f.scope, "staged.txt", None).unwrap();

    let RepoStatus::Ready {
        branch,
        head,
        operation,
        ..
    } = git::status(&f.scope).unwrap()
    else {
        panic!()
    };
    assert!(branch.is_some());
    assert_eq!(head.map(|h| h.len()), Some(7));
    assert_eq!(operation, None);

    let (staged, unstaged) = f.ready();
    assert_eq!(staged.len(), 1);
    assert_eq!(
        (staged[0].path.as_str(), staged[0].kind),
        ("staged.txt", ChangeKind::Added)
    );
    let a = unstaged.iter().find(|c| c.path == "a.txt").unwrap();
    assert_eq!(
        (a.kind, a.additions, a.deletions),
        (ChangeKind::Modified, Some(2), Some(2))
    );
    let n = unstaged.iter().find(|c| c.path == "new.txt").unwrap();
    assert_eq!((n.kind, n.additions), (ChangeKind::Untracked, Some(2)));
}

#[test]
fn stage_and_unstage_one_hunk_leaves_the_other() {
    let f = Fixture::new();
    f.write("a.txt", &lines(&[(2, "two"), (18, "eighteen")]));
    let d = git::diff(&f.scope, "a.txt", false).unwrap();
    assert_eq!(d.hunks.len(), 2);
    let first = d.hunks[0].id.clone();

    git::stage(&f.scope, "a.txt", Some(&first)).unwrap();
    assert_eq!(f.staged_text("a.txt"), lines(&[(2, "two")]));
    let staged = git::diff(&f.scope, "a.txt", true).unwrap();
    let unstaged = git::diff(&f.scope, "a.txt", false).unwrap();
    assert_eq!(staged.hunks.len(), 1);
    assert_eq!(unstaged.hunks.len(), 1);
    assert!(unstaged.hunks[0].lines.iter().any(|l| l.text == "eighteen"));
    // The working file itself is never touched by staging.
    assert_eq!(f.read("a.txt"), lines(&[(2, "two"), (18, "eighteen")]));

    // The staged hunk has the same id it had while unstaged: content, not position.
    assert_eq!(staged.hunks[0].id, first);
    git::unstage(&f.scope, "a.txt", Some(&first)).unwrap();
    assert_eq!(f.staged_text("a.txt"), lines(&[]));
    assert_eq!(git::diff(&f.scope, "a.txt", false).unwrap().hunks.len(), 2);
}

#[test]
fn a_stale_hunk_id_changes_nothing() {
    let f = Fixture::new();
    f.write("a.txt", &lines(&[(2, "two")]));
    let id = git::diff(&f.scope, "a.txt", false).unwrap().hunks[0]
        .id
        .clone();
    f.write("a.txt", &lines(&[(2, "TWO")]));
    let err = git::stage(&f.scope, "a.txt", Some(&id)).unwrap_err();
    assert!(matches!(err, AppError::Conflict(_)), "{err:?}");
    assert_eq!(f.staged_text("a.txt"), lines(&[]));
    assert!(matches!(
        git::stage(&f.scope, "a.txt", Some("nope")),
        Err(AppError::Conflict(_))
    ));
}

#[test]
fn discard_one_hunk_keeps_the_rest_and_undo_restores_it() {
    let f = Fixture::new();
    let review = ReviewService::new();
    let edited = lines(&[(2, "two"), (18, "eighteen")]);
    f.write("a.txt", &edited);
    let second = git::diff(&f.scope, "a.txt", false).unwrap().hunks[1]
        .id
        .clone();

    let DiscardResult::Restored { undo_id } = review
        .discard("ws", &f.scope, "a.txt", Some(&second))
        .unwrap()
    else {
        panic!("tracked files are restored, not trashed")
    };
    assert_eq!(f.read("a.txt"), lines(&[(2, "two")]));

    // Undo is refused for another workspace, then puts the hunk back.
    assert!(review.undo_discard("other", &f.scope, &undo_id).is_err());
    assert_eq!(
        review.undo_discard("ws", &f.scope, &undo_id).unwrap(),
        "a.txt"
    );
    assert_eq!(f.read("a.txt"), edited);
    assert!(matches!(
        review.undo_discard("ws", &f.scope, &undo_id),
        Err(AppError::NotFound(_))
    ));
}

#[test]
fn undo_refuses_when_the_file_changed_after_the_discard() {
    let f = Fixture::new();
    let review = ReviewService::new();
    f.write("a.txt", &lines(&[(2, "two")]));
    let DiscardResult::Restored { undo_id } =
        review.discard("ws", &f.scope, "a.txt", None).unwrap()
    else {
        panic!()
    };
    assert_eq!(f.read("a.txt"), lines(&[]));
    f.write("a.txt", "something else\n");
    assert!(matches!(
        review.undo_discard("ws", &f.scope, &undo_id),
        Err(AppError::Conflict(_))
    ));
    assert_eq!(f.read("a.txt"), "something else\n");
}

#[test]
fn whole_file_stage_unstage_and_discard_including_deletions() {
    let f = Fixture::new();
    let review = ReviewService::new();
    fs::remove_file(f.root.join("a.txt")).unwrap();
    assert_eq!(f.ready().1[0].kind, ChangeKind::Deleted);

    git::stage(&f.scope, "a.txt", None).unwrap();
    let (staged, unstaged) = f.ready();
    assert_eq!((staged[0].kind, unstaged.len()), (ChangeKind::Deleted, 0));
    git::unstage(&f.scope, "a.txt", None).unwrap();
    assert_eq!(f.ready().0.len(), 0);

    // Discarding the deletion brings the file back.
    review.discard("ws", &f.scope, "a.txt", None).unwrap();
    assert_eq!(f.read("a.txt"), lines(&[]));
    let (staged, unstaged) = f.ready();
    assert!(staged.is_empty() && unstaged.is_empty());
}

#[test]
fn unstage_works_before_the_first_commit() {
    let dir = tempfile::tempdir().unwrap();
    let root = dunce::canonicalize(dir.path()).unwrap();
    Repository::init(&root).unwrap();
    fs::write(root.join("x.txt"), "x\n").unwrap();
    let scope = Scope::new(&root).unwrap();
    git::stage(&scope, "x.txt", None).unwrap();
    let RepoStatus::Ready {
        staged,
        head,
        branch,
        ..
    } = git::status(&scope).unwrap()
    else {
        panic!()
    };
    assert_eq!((staged.len(), head), (1, None));
    assert!(branch.is_some(), "the unborn branch is still named");
    assert_eq!(git::diff(&scope, "x.txt", true).unwrap().hunks.len(), 1);
    git::unstage(&scope, "x.txt", None).unwrap();
    let RepoStatus::Ready {
        staged, unstaged, ..
    } = git::status(&scope).unwrap()
    else {
        panic!()
    };
    assert_eq!((staged.len(), unstaged[0].kind), (0, ChangeKind::Untracked));
}

#[test]
fn paths_outside_the_workspace_or_in_git_are_refused() {
    let f = Fixture::new();
    assert!(matches!(
        git::stage(&f.scope, ".git/config", None),
        Err(AppError::Protected(_))
    ));
    assert!(git::diff(&f.scope, "../x", false).is_err());
    assert!(git::stage(&f.scope, "/etc/passwd", None).is_err());
    assert!(ReviewService::new()
        .discard("ws", &f.scope, ".git/HEAD", None)
        .is_err());
}

#[test]
fn hunks_of_untracked_files_cannot_be_discarded_one_by_one() {
    let f = Fixture::new();
    f.write("new.txt", "a\n");
    let id = git::diff(&f.scope, "new.txt", false).unwrap().hunks[0]
        .id
        .clone();
    let err = ReviewService::new()
        .discard("ws", &f.scope, "new.txt", Some(&id))
        .unwrap_err();
    assert!(matches!(err, AppError::InvalidInput(_)));
    assert_eq!(f.read("new.txt"), "a\n");
    // Staging one is fine.
    git::stage(&f.scope, "new.txt", Some(&id)).unwrap();
    assert_eq!(f.staged_text("new.txt"), "a\n");
}

#[test]
fn binary_files_have_no_hunks() {
    let f = Fixture::new();
    fs::write(f.root.join("b.bin"), [0u8, 1, 2, 0, 255]).unwrap();
    let d = git::diff(&f.scope, "b.bin", false).unwrap();
    assert!(d.binary);
    assert!(d.hunks.is_empty());
}

#[test]
fn discarding_a_hunk_keeps_line_endings_whatever_autocrlf_says() {
    for autocrlf in [false, true] {
        let f = Fixture::new();
        f.repo
            .config()
            .unwrap()
            .set_bool("core.autocrlf", autocrlf)
            .unwrap();
        let review = ReviewService::new();
        // Only the discarded hunk's lines may change. Without autocrlf a CRLF copy of an LF
        // file differs on every line (one hunk, rightly restored whole), so it is only
        // checked with autocrlf on.
        let endings: &[&str] = if autocrlf { &["\r\n", "\n"] } else { &["\n"] };
        for &eol in endings {
            let edited = lines(&[(2, "two"), (18, "eighteen")]).replace('\n', eol);
            f.write("a.txt", &edited);
            let d = git::diff(&f.scope, "a.txt", false).unwrap();
            let second = d
                .hunks
                .iter()
                .find(|h| h.lines.iter().any(|l| l.text == "eighteen"))
                .unwrap()
                .id
                .clone();
            review
                .discard("ws", &f.scope, "a.txt", Some(&second))
                .unwrap();
            assert_eq!(
                f.read("a.txt"),
                lines(&[(2, "two")]).replace('\n', eol),
                "autocrlf={autocrlf} eol={eol:?}"
            );
        }
    }
}

#[test]
fn a_linked_worktree_whose_git_data_is_elsewhere_is_unsupported() {
    let f = Fixture::new();
    let other = tempfile::tempdir().unwrap();
    let wt_path = dunce::canonicalize(other.path()).unwrap().join("wt");
    f.repo.worktree("wt", &wt_path, None).unwrap();
    let scope = Scope::new(&wt_path).unwrap();
    assert!(matches!(
        git::status(&scope).unwrap(),
        RepoStatus::Unsupported { .. }
    ));
    // Actions refuse too, rather than reaching into the main repository.
    assert!(git::stage(&scope, "a.txt", None).is_err());
}
