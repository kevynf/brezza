use super::*;

#[test]
fn worktree_paths_reject_escapes_and_missing_parents() {
    let root = tempfile::tempdir().unwrap();
    for path in [
        "",
        "../other",
        "sub/../../other",
        "missing/file",
        root.path().to_str().unwrap(),
    ] {
        assert!(worktree_path(root.path(), path).is_err(), "{path}");
    }
    let path = worktree_path(root.path(), "空 格.txt").unwrap();
    assert_eq!(read_file(&path).unwrap(), None);
    write_file(&path, b"original").unwrap();
    write_file(&path, b"new").unwrap();
    assert_eq!(read_file(&path).unwrap().unwrap(), b"new");
    assert_eq!(std::fs::read_dir(root.path()).unwrap().count(), 1);
}

#[test]
fn failed_replacement_preserves_destination_and_cleans_temporary_file() {
    let root = tempfile::tempdir().unwrap();
    let folder = root.path().join("folder");
    std::fs::create_dir(&folder).unwrap();
    assert!(write_file(&folder, b"data").is_err());
    assert!(folder.is_dir());
    assert_eq!(std::fs::read_dir(root.path()).unwrap().count(), 1);
}
