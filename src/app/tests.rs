use super::*;
use crate::git::protocol::Response;
use crate::git::worker::Reply;
use crate::model::{
    ChangeKind, CommitDetail, DiffBody, DiffLine, Hunk, LAZY_LIMIT, LineKind, Signature,
    WorkingTree,
};
use rune::{Env, Runtime};
use std::sync::Arc;

const FRAME: f64 = 1.0 / 60.0;
const FIRST: &str = "detail:Unstaged:0.txt";
const SECOND: &str = "detail:Unstaged:1.txt";
const GROUP: &str = "summary-group:Unstaged";

#[test]
fn bulk_expand_mounts_and_requests_only_nearby_virtual_cards() {
    for count in [50, 51, 500] {
        let (mut tab, _) = RepoTab::isolated(WorkingTree {
            unstaged: (0..count).map(|i| file(i, DiffBody::Pending)).collect(),
            ..Default::default()
        });
        assert_eq!(
            tab.summary_section_open(FileSource::Unstaged, count),
            count <= LAZY_LIMIT
        );
        tab.set_summary_section_open(FileSource::Unstaged, false);
        let mut rt = runtime(tab);
        click(&mut rt, GROUP);
        for _ in 0..30 {
            rt.frame(FRAME);
        }
        assert!(rt.state.tab().unwrap().requested_hunks().is_empty());
        for (key, opening) in [
            ("expand-summary", true),
            ("collapse-summary", false),
            ("expand-summary", true),
        ] {
            transition(&mut rt, key, SECOND, opening);
            let mounted = rt
                .elements()
                .iter()
                .filter(|e| {
                    e.key
                        .as_deref()
                        .is_some_and(|k| k.starts_with("summary-card:"))
                })
                .count();
            assert!(mounted > 0 && mounted < count);
        }
        let tab = rt.state.tab().unwrap();
        assert!(tab.requested_hunks().contains(&0));
        let last = (count - 1) as u64;
        assert!(!tab.requested_hunks().contains(&last));
        rt.update(|_, tx| tx.scroll_to_bottom_instant("overview-scroll::Working"));
        for _ in 0..30 {
            rt.frame(FRAME);
        }
        assert!(
            rt.state.tab().unwrap().requested_hunks().contains(&last),
            "count {count}"
        );
        assert!(rt.find(&format!("detail:Unstaged:{last}.txt")).is_some());
    }
}

fn file(index: usize, body: DiffBody) -> FileDiff {
    FileDiff {
        path: format!("{index}.txt"),
        kind: ChangeKind::Modified,
        stats: Some((1, 0)),
        body,
        conflict_markers: 0,
        version: index as u64,
    }
}

fn lines(count: u32) -> Arc<Vec<Hunk>> {
    Arc::new(vec![Hunk {
        old_start: 0,
        old_len: 0,
        new_start: 1,
        new_len: count,
        lines: (1..=count)
            .map(|n| DiffLine {
                kind: LineKind::Added,
                text: format!("line {n}"),
                old_no: None,
                new_no: Some(n),
                syntax: Vec::new(),
                emphasis: Vec::new(),
                no_eol: false,
            })
            .collect(),
    }])
}

fn runtime(mut tab: RepoTab) -> Runtime<State> {
    tab.name = "sample".into();
    let state = State {
        tabs: vec![Page::Repo(Box::new(tab))],
        ..State::default()
    };
    let mut rt = Runtime::new(state, view, WINDOW_SIZE, Env::new(true, 1.0));
    rt.poll = Some(State::poll);
    rt.frame(0.0);
    rt.frame(FRAME);
    rt
}

fn click(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(FRAME);
}

fn y(rt: &Runtime<State>, key: &str) -> f32 {
    rt.presented(key)
        .unwrap_or_else(|| panic!("missing {key}"))
        .0[1]
}

fn transition(rt: &mut Runtime<State>, trigger: &str, below: &str, opening: bool) {
    let before = y(rt, below);
    let top = y(rt, trigger);
    click(rt, trigger);
    let mut samples = vec![y(rt, below)];
    for _ in 0..40 {
        rt.frame(FRAME);
        samples.push(y(rt, below));
    }
    let after = y(rt, below);
    assert!((y(rt, trigger) - top).abs() < 1.0);
    assert!(
        if opening {
            after > before
        } else {
            after < before
        },
        "{trigger}: {before} -> {after}"
    );
    assert!(
        samples
            .iter()
            .any(|p| *p > before.min(after) + 1.0 && *p < before.max(after) - 1.0),
        "{trigger}: {before} -> {samples:?}"
    );
}

#[test]
fn returning_from_file_tab_restores_the_summary_and_its_motion() {
    let (mut tab, _) = RepoTab::isolated(WorkingTree {
        unstaged: vec![file(0, DiffBody::Text(lines(3))), file(1, DiffBody::Binary)],
        ..Default::default()
    });
    tab.open_file_in("0.txt", None);
    let mut rt = runtime(tab);
    assert!(rt.find(GROUP).is_none());
    click(&mut rt, "file-summary");
    for _ in 0..30 {
        rt.frame(FRAME);
    }
    transition(&mut rt, FIRST, SECOND, false);
    rt.set_system_reduced_motion(true);
    rt.frame(FRAME);
    click(&mut rt, FIRST);
    let immediate = y(&rt, SECOND);
    for _ in 0..30 {
        rt.frame(FRAME);
    }
    assert!((y(&rt, SECOND) - immediate).abs() < 1.0);
}

#[test]
fn first_and_repeated_card_and_group_toggles_animate() {
    let (mut tab, _) = RepoTab::isolated(WorkingTree {
        unstaged: vec![file(0, DiffBody::Text(lines(3))), file(1, DiffBody::Binary)],
        staged: vec![file(2, DiffBody::Binary)],
        ..Default::default()
    });
    tab.set_summary_file_open(FileSource::Unstaged, "0.txt".into(), false);
    let mut rt = runtime(tab);
    for _ in 0..2 {
        transition(&mut rt, FIRST, SECOND, true);
        transition(&mut rt, FIRST, SECOND, false);
        transition(&mut rt, GROUP, "summary-group:Staged", false);
        transition(&mut rt, GROUP, "summary-group:Staged", true);
    }
    click(&mut rt, FIRST);
    rt.frame(FRAME);
    click(&mut rt, FIRST);
    for _ in 0..40 {
        rt.frame(FRAME);
    }
    assert!(!rt.state.tab().unwrap().summary_file_open(
        FileSource::Unstaged,
        &file(0, DiffBody::Pending),
        3
    ));
}

#[test]
fn bulk_actions_preserve_closed_groups_only_when_collapsing() {
    let (mut tab, _) = RepoTab::isolated(WorkingTree {
        unstaged: vec![file(0, DiffBody::Binary)],
        staged: vec![file(1, DiffBody::Binary)],
        ..Default::default()
    });
    tab.set_summary_section_open(FileSource::Staged, false);
    let mut rt = runtime(tab);
    click(&mut rt, "collapse-summary");
    let tab = rt.state.tab().unwrap();
    assert!(tab.summary_section_open(FileSource::Unstaged, 1));
    assert!(!tab.summary_section_open(FileSource::Staged, 1));
    for (source, files) in tab.summary_groups() {
        assert!(!tab.summary_file_open(source, &files[0], 2));
    }
    click(&mut rt, "expand-summary");
    let tab = rt.state.tab().unwrap();
    for (source, files) in tab.summary_groups() {
        assert!(tab.summary_section_open(source, 1));
        assert!(tab.summary_file_open(source, &files[0], 2));
    }
}

#[test]
fn first_virtual_card_animates_when_its_diff_arrives() {
    let (mut tab, replies) = RepoTab::isolated(WorkingTree {
        unstaged: (0..500).map(|i| file(i, DiffBody::Pending)).collect(),
        ..Default::default()
    });
    tab.set_summary_section_open(FileSource::Unstaged, true);
    let mut rt = runtime(tab);
    let top = y(&rt, FIRST);
    let before = y(&rt, SECOND);
    click(&mut rt, FIRST);
    assert_eq!(rt.state.tab().unwrap().requested_hunks().len(), 1);
    replies
        .send(Reply {
            id: 1,
            result: Ok(Response::Hunks {
                version: 0,
                hunks: lines(9),
            }),
        })
        .unwrap();
    let mut positions = Vec::new();
    for _ in 0..40 {
        rt.frame(FRAME);
        assert!((y(&rt, FIRST) - top).abs() < 1.0);
        positions.push(y(&rt, SECOND));
    }
    let after = y(&rt, SECOND);
    assert!(
        positions
            .windows(2)
            .filter(|pair| pair[1] - pair[0] > 1.0)
            .count()
            >= 2
            && after > before,
        "{before} -> {positions:?}"
    );
    transition(&mut rt, FIRST, SECOND, false);
    transition(&mut rt, FIRST, SECOND, true);
    assert!(rt.state.tab().unwrap().requested_hunks().is_empty());
}

fn select_commit(tab: &mut RepoTab, files: Vec<FileDiff>) -> FileSource {
    let id = "0123456789012345678901234567890123456789".parse().unwrap();
    let author = Signature {
        name: "User".into(),
        email: "user@example.org".into(),
        time: jiff::Timestamp::UNIX_EPOCH,
    };
    tab.select(Selection::Commit(id));
    tab.detail = Some(CommitDetail {
        id,
        parents: vec![],
        author: author.clone(),
        committer: author,
        message: "Initial".into(),
        files,
    });
    FileSource::Commit(id)
}

fn middle_of_commit(line_count: u32) -> (Runtime<State>, FileSource, usize) {
    let (mut tab, _) = RepoTab::isolated(WorkingTree::default());
    let mut long = lines(line_count);
    for line in Arc::make_mut(&mut long)[0].lines.iter_mut().step_by(5) {
        line.text = "wrapped content ".repeat(10);
    }
    let source = select_commit(
        &mut tab,
        (0..539)
            .map(|i| file(i, DiffBody::Text(long.clone())))
            .collect(),
    );
    let mut rt = runtime(tab);
    click(&mut rt, "collapse-summary");
    let scroll = format!("overview-scroll::{:?}", rt.state.tab().unwrap().selection);
    rt.update(|_, tx| tx.scroll_to_instant(scroll, 0.0, 12200.0));
    for _ in 0..40 {
        rt.frame(FRAME);
    }
    let first = rt.state.tab().unwrap().summary_first[&source];
    assert!((250..280).contains(&first));
    (rt, source, first)
}

#[test]
fn opening_above_a_long_diff_keeps_the_next_header_until_it_leaves_the_view() {
    let (mut rt, source, first) = middle_of_commit(280);
    let key = |i| format!("detail:{source:?}:{i}.txt");
    let lower = key(first + 7);
    let upper = key(first + 6);
    click(&mut rt, &lower);
    for _ in 0..40 {
        rt.frame(FRAME);
    }
    let top = y(&rt, &upper);
    let mut previous = y(&rt, &lower);
    click(&mut rt, &upper);
    assert!((previous..WINDOW_SIZE.1).contains(&y(&rt, &lower)));
    for _ in 0..5 {
        rt.frame(FRAME);
        assert!((y(&rt, &upper) - top).abs() < 1.0);
        let current = y(&rt, &lower);
        assert!((previous..WINDOW_SIZE.1).contains(&current));
        previous = current;
    }
}

#[test]
fn repeated_bulk_folds_preserve_the_middle_header() {
    let (mut rt, source, first) = middle_of_commit(112);
    let key = |i| format!("detail:{source:?}:{i}.txt");
    let top = y(&rt, &key(first));
    let folded = y(&rt, &key(first + 1));
    for _ in 0..2 {
        for (trigger, opening) in [("expand-summary", true), ("collapse-summary", false)] {
            click(&mut rt, trigger);
            if opening {
                assert!((folded..WINDOW_SIZE.1).contains(&y(&rt, &key(first + 1))));
            }
            let mut positions = Vec::new();
            for frame in 1..=40 {
                rt.frame(FRAME);
                assert!((y(&rt, &key(first)) - top).abs() < 1.0);
                let neighbor = rt.presented(&key(first + 1)).map(|(rect, _)| rect[1]);
                if frame >= 30 {
                    if opening {
                        assert!(neighbor.is_none_or(|y| y >= WINDOW_SIZE.1));
                    } else {
                        assert!(neighbor.is_some_and(|y| (y - folded).abs() < 1.0));
                    }
                }
                if let Some(y) = neighbor
                    && (folded + 1.0..WINDOW_SIZE.1).contains(&y)
                {
                    positions.push(y);
                }
            }
            positions.dedup_by(|a, b| (*a - *b).abs() < 1.0);
            assert!(positions.len() >= 3, "{trigger} {positions:?}");
            assert!(
                positions
                    .windows(2)
                    .all(|p| if opening { p[1] >= p[0] } else { p[1] <= p[0] }),
                "{trigger} {positions:?}"
            );
            if opening {
                click(&mut rt, trigger);
                for _ in 0..20 {
                    rt.frame(FRAME);
                    assert!((y(&rt, &key(first)) - top).abs() < 1.0);
                    assert!(
                        rt.presented(&key(first + 1))
                            .is_none_or(|(rect, _)| rect[1] >= WINDOW_SIZE.1)
                    );
                }
            } else {
                assert!((y(&rt, &key(first + 1)) - folded).abs() < 1.0);
            }
        }
    }
}

#[test]
fn large_commit_keeps_first_and_cached_bulk_toggles_animated() {
    let (mut tab, replies) = RepoTab::isolated(WorkingTree::default());
    let files = (0..539)
        .map(|i| {
            let mut entry = file(i, DiffBody::Pending);
            entry.stats = Some((
                if i == 0 {
                    25
                } else if i < 8 {
                    32
                } else {
                    230
                },
                0,
            ));
            entry
        })
        .collect();
    let source = select_commit(&mut tab, files);
    let mut rt = runtime(tab);
    let first = format!("detail:{source:?}:0.txt");
    let second = format!("detail:{source:?}:1.txt");
    let before = y(&rt, &second);
    click(&mut rt, &first);
    replies
        .send(Reply {
            id: 2,
            result: Ok(Response::Hunks {
                version: 0,
                hunks: lines(25),
            }),
        })
        .unwrap();
    let positions: Vec<_> = (0..35)
        .map(|_| {
            rt.frame(FRAME);
            y(&rt, &second)
        })
        .collect();
    let delta = y(&rt, &second) - before;
    assert!(
        positions
            .iter()
            .any(|&v| (0.2..0.8).contains(&((v - before) / delta)))
    );
    transition(&mut rt, &first, &second, false);
    for _ in 0..2 {
        transition(&mut rt, "expand-summary", &second, true);
        let tab = rt.state.tab().unwrap();
        assert!(!tab.requested_hunks().contains(&8));
        for &version in tab.requested_hunks() {
            replies
                .send(Reply {
                    id: version + 2,
                    result: Ok(Response::Hunks {
                        version,
                        hunks: lines(32),
                    }),
                })
                .unwrap();
        }
        rt.frame(FRAME);
        transition(&mut rt, "collapse-summary", &second, false);
    }
}

#[test]
fn late_hunks_do_not_reopen_a_card_or_replace_the_scroll_view() {
    let (tab, replies) = RepoTab::isolated(WorkingTree {
        unstaged: (0..30).map(|i| file(i, DiffBody::Pending)).collect(),
        ..Default::default()
    });
    tab.overview_scroll[&Selection::Working].set(240.0);
    let mut rt = runtime(tab);
    let key = "detail:Unstaged:9.txt";
    let top = y(&rt, key);
    click(&mut rt, key);
    assert!(rt.find("overview-scroll::Working").is_some());
    assert!((y(&rt, key) - top).abs() < 1.0);
    click(&mut rt, key);
    replies
        .send(Reply {
            id: 1,
            result: Ok(Response::Hunks {
                version: 9,
                hunks: lines(4),
            }),
        })
        .unwrap();
    rt.update(|_, tx| tx.request_poll());
    for _ in 0..40 {
        rt.frame(FRAME);
    }
    assert!((y(&rt, key) - top).abs() < 1.0);
    let tab = rt.state.tab().unwrap();
    assert!(tab.cached_hunks(9).is_some());
    assert!(!tab.summary_file_open(
        FileSource::Unstaged,
        &tab.working.as_ref().unwrap().unstaged[9],
        30
    ));
}

#[test]
fn committed_files_animate_with_short_and_virtual_diffs() {
    for n in [64, 65] {
        let (mut tab, _) = RepoTab::isolated(WorkingTree::default());
        let source = select_commit(
            &mut tab,
            vec![file(0, DiffBody::Text(lines(n))), file(1, DiffBody::Binary)],
        );
        tab.set_summary_file_open(source, "0.txt".into(), false);
        let mut rt = runtime(tab);
        let key = |i| format!("detail:{source:?}:{i}.txt");
        transition(&mut rt, &key(0), &key(1), true);
        transition(&mut rt, &key(0), &key(1), false);
    }
}

#[test]
fn wrapped_summary_selection_excludes_line_numbers_and_soft_breaks() {
    let mut hunks = lines(86);
    let content = "let message = '你好'; ".repeat(8);
    Arc::make_mut(&mut hunks)[0].lines[0].text = content.clone();
    let (mut tab, _) = RepoTab::isolated(WorkingTree::default());
    select_commit(&mut tab, vec![file(0, DiffBody::Text(hunks))]);
    let mut rt = runtime(tab);
    click(&mut rt, "expand-summary");
    for _ in 0..40 {
        rt.frame(FRAME);
    }
    let [x, y, width, height] = rt
        .elements()
        .into_iter()
        .find(|element| element.label.as_deref() == Some(content.as_str()))
        .unwrap()
        .rect;
    assert!(height > size::LINE);
    let start = y + size::LINE / 2.0;
    let end = y + height - size::LINE / 2.0;
    rt.pointer_move(x + 1.0, start);
    rt.pointer_down(x + 1.0, start);
    rt.frame(FRAME);
    rt.pointer_move(x + width - 1.0, end);
    rt.frame(FRAME);
    rt.pointer_up(x + width - 1.0, end);
    rt.frame(FRAME);
    assert_eq!(rt.selected_text().as_deref(), Some(content.as_str()));
}
