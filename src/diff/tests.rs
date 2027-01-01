use super::*;

fn hunks(old: &[u8], new: &[u8], context: u32) -> Arc<Vec<Hunk>> {
    let DiffBody::Text(hunks) = diff_blobs("a.txt", old, new, context, None) else {
        panic!()
    };
    hunks
}

#[test]
fn empty_text_binary_and_large_files_are_distinct() {
    assert!(hunks(b"", b"", CONTEXT).is_empty());
    assert_eq!(measure("a", b"", b"\n").stats(), Some((1, 0)));
    assert_eq!(measure("a", b"line\n", b"").stats(), Some((0, 1)));
    assert_eq!(measure("a", b"\0", b"text"), Stats::Binary);
    assert_eq!(
        measure("a", b"", &vec![b'a'; MAX_BYTES + 1]),
        Stats::TooLarge
    );
}

#[test]
fn patches_preserve_missing_final_newlines_on_each_side() {
    for (old, new, removed) in [("same", "same\n", true), ("same\n", "same", false)] {
        let changes = hunks(old.as_bytes(), new.as_bytes(), CONTEXT);
        assert_eq!(changes.len(), 1);
        let patch = hunk_patch("a.txt", &changes[0]);
        let marker = "\\ No newline at end of file\n";
        assert_eq!(patch.matches(marker).count(), 1);
        assert!(patch.contains(&format!(
            "{}same\n{marker}",
            if removed { '-' } else { '+' }
        )));
    }
}

#[test]
fn contextual_preview_matches_independent_patches() {
    let old = b"old\n1\n2\n3\n4\n5\n6\n7\n8\n9\nend\n";
    let new = b"start\nadded\n1\n2\n3\n4\n5\n6\n7\n8\n9\n";
    let full = hunks(old, new, FULL);
    let direct = hunks(old, new, CONTEXT);
    let patches = |h: &[Hunk]| h.iter().map(|v| hunk_patch("a.txt", v)).collect::<Vec<_>>();
    assert_eq!(direct.len(), 2);
    assert_eq!(patches(&contextual_hunks(&full)), patches(&direct));
    assert_eq!(measure("a.txt", old, new).stats(), Some((2, 2)));
}
