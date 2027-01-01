use super::*;
use crate::model::ChangeKind;

const PATH: &str = "file.txt";

fn editing() -> (tempfile::TempDir, RepoTab) {
    let dir = tempfile::tempdir().unwrap();
    let original = "initial\r\n";
    write_file(&dir.path().join(PATH), original.as_bytes()).unwrap();
    let (mut tab, _) = RepoTab::isolated(WorkingTree {
        root: dir.path().into(),
        ..Default::default()
    });
    tab.open_file_in(PATH, None);
    let mut edit = EditState::new(original.to_owned(), Arc::default());
    edit.text = "edited\n".into();
    edit.touch(1.0);
    tab.open_files[0].edit = Some(edit);
    (dir, tab)
}

#[test]
fn unsaved_close_cancels_discards_or_preserves_line_endings_on_save() {
    for choice in [UnsavedChoice::Discard, UnsavedChoice::Save] {
        let (dir, mut tab) = editing();
        tab.close_file(PATH);
        tab.resolve_unsaved(UnsavedChoice::Cancel);
        assert_eq!(tab.active_file.as_deref(), Some(PATH));
        assert!(tab.open_files[0].edit.as_ref().unwrap().dirty);
        tab.close_file(PATH);
        tab.resolve_unsaved(choice);
        assert!(tab.open_files.is_empty());
        assert!(tab.active_file.is_none());
        let expected = if choice == UnsavedChoice::Save {
            "edited\r\n"
        } else {
            "initial\r\n"
        };
        assert_eq!(
            read_file(&dir.path().join(PATH)).unwrap().unwrap(),
            expected.as_bytes()
        );
    }
}

#[test]
fn external_change_blocks_navigation_until_resolved() {
    let (dir, mut tab) = editing();
    let path = dir.path().join(PATH);
    write_file(&path, b"external").unwrap();
    let commit = Selection::Commit("0123456789012345678901234567890123456789".parse().unwrap());
    tab.select(commit);
    tab.resolve_unsaved(UnsavedChoice::Save);
    assert_eq!(tab.selection, Selection::Working);
    assert!(matches!(
        tab.dialog,
        Some(Dialog::Unsaved { error: Some(_), .. })
    ));
    let edit = tab.open_files[0].edit.as_ref().unwrap();
    assert!(edit.dirty && edit.disk_changed);
    assert_eq!(read_file(&path).unwrap().unwrap(), b"external");
    tab.resolve_unsaved(UnsavedChoice::Cancel);
    tab.save_file(PATH, true).unwrap();
    assert_eq!(read_file(&path).unwrap().unwrap(), b"edited\r\n");
    tab.select(commit);
    assert_eq!(tab.selection, commit);
}

#[test]
fn preview_rejects_outdated_edits_and_accepts_latest_reply() {
    let (_dir, mut tab) = editing();
    let source = FileSource::Unstaged;
    let reply = || FileDiff {
        path: PATH.into(),
        kind: ChangeKind::Modified,
        body: DiffBody::Text(Arc::default()),
        stats: None,
        conflict_markers: 0,
        version: 1,
    };
    let pending = |tab: &RepoTab| {
        let edit = tab.open_files[0].edit.as_ref().unwrap();
        let PreviewState::Sent { id, generation, .. } = edit.preview_state else {
            panic!()
        };
        (id, generation)
    };
    assert!(tab.schedule_previews(1.0).is_some());
    tab.schedule_previews(2.0);
    let (id, generation) = pending(&tab);
    let edit = tab.open_files[0].edit.as_mut().unwrap();
    edit.text.push('x');
    edit.touch(2.0);
    tab.apply_preview(id, source, generation, reply(), Arc::default());
    assert!(!tab.open_files[0].edit.as_ref().unwrap().preview_current());
    tab.schedule_previews(3.0);
    let (next, latest) = pending(&tab);
    assert_ne!(id, next);
    tab.apply_preview(id, source, generation, reply(), Arc::default());
    assert_eq!(pending(&tab), (next, latest));
    tab.apply_preview(next, source, latest, reply(), Arc::default());
    assert!(tab.open_files[0].edit.as_ref().unwrap().preview_current());
}
