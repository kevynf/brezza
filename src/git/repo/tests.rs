use super::*;
use crate::diff::hunk_patch;
use crate::git::{cli, protocol::Command};
use crate::worktree::{read_file, write_file};

const PATH: &str = "two edits.txt";
const BASE: &str = "one\n2\n3\n4\n5\n6\n7\n8\n9\nend\n";
const EDITED: &str = "first\n2\n3\n4\n5\n6\n7\n8\n9\nlast\n";

fn assert_contents(root: &Path, indexed: &str) {
    let repo = Repo::open(root).unwrap();
    let index = repo.repo.index().unwrap();
    let id = index.entry_by_path(PATH.as_bytes().as_bstr()).unwrap().id;
    assert_eq!(repo.repo.find_blob(id).unwrap().data, indexed.as_bytes());
    assert_eq!(
        read_file(&root.join(PATH)).unwrap().unwrap(),
        EDITED.as_bytes()
    );
}

fn modified_repo() -> tempfile::TempDir {
    let dir = cli::test_repository();
    let root = dir.path();
    write_file(&root.join(PATH), BASE.as_bytes()).unwrap();
    cli::run(root, &Command::Stage(vec![PATH.into()])).unwrap();
    cli::run(
        root,
        &Command::Commit {
            message: "base".into(),
            amend: false,
        },
    )
    .unwrap();
    write_file(&root.join(PATH), EDITED.as_bytes()).unwrap();
    dir
}

#[test]
fn stage_and_unstage_leave_edits_on_disk() {
    let dir = modified_repo();
    let root = dir.path();
    assert_contents(root, BASE);
    cli::run(root, &Command::Stage(vec![PATH.into()])).unwrap();
    assert_contents(root, EDITED);
    let tree = Repo::open(root).unwrap().working().unwrap();
    assert!(tree.unstaged.is_empty());
    assert_eq!(tree.staged[0].path, PATH);
    cli::run(root, &Command::Unstage(vec![PATH.into()])).unwrap();
    assert_contents(root, BASE);
    let tree = Repo::open(root).unwrap().working().unwrap();
    assert!(tree.staged.is_empty());
    assert_eq!(tree.unstaged[0].path, PATH);
}

#[test]
fn apply_and_reverse_one_of_two_hunks() {
    let dir = modified_repo();
    let root = dir.path();
    let tree = Repo::open(root).unwrap().working().unwrap();
    let DiffBody::Text(hunks) = &tree.unstaged[0].body else {
        panic!()
    };
    assert_eq!(hunks.len(), 2);
    let patch = hunk_patch(PATH, &hunks[0]);
    cli::run(
        root,
        &Command::ApplyPatch {
            patch: patch.clone(),
            reverse: false,
        },
    )
    .unwrap();
    assert_contents(root, &BASE.replace("one", "first"));
    let tree = Repo::open(root).unwrap().working().unwrap();
    assert_eq!(tree.staged[0].stats(), Some((1, 1)));
    assert_eq!(tree.unstaged[0].stats(), Some((1, 1)));
    cli::run(
        root,
        &Command::ApplyPatch {
            patch,
            reverse: true,
        },
    )
    .unwrap();
    assert_contents(root, BASE);
}
