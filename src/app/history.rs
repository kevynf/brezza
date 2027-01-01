use std::path::PathBuf;

use rune::{
    Color, Cursor, El, GrowthSpec, Icon, Key, Live, Mods, ScrollSpec, Tx, col, icon, row, text,
    text_input,
};
use rune_kit::{Kit, ScrollBar};

use crate::design::{graph, radius, size, space};
use crate::fl;
use crate::git::protocol::{Command, FileSource, ResetMode};
use crate::model::{CommitSummary, FileDiff, Head, Oid, RefInfo, RefKind};
use crate::tab::{Dialog, ListView, NameAction, RepoTab, Selection};
use crate::time_fmt;

use super::chrome::{change_counts, loading};
use super::menus::{self, Action};
use super::{
    GAP, PADDING, State, SummaryLayout, Tab, file_group, graph_view, icon_button, pane_header,
    row_action,
};
use super::{lucide, refs};

const ROW_HEIGHT: f32 = size::COMMIT_ROW;
const MAX_BADGES: usize = 2;
const ROW_END_PADDING: f32 = space::L + space::XS;
const SCROLL_KEY: &str = "commit-scroll";

fn row_key(index: usize) -> String {
    format!("commit-{index}")
}

fn scroll_offset(tab: &RepoTab) -> &Live<f32> {
    if tab.commit_indices().is_some() {
        &tab.search_scroll
    } else {
        &tab.history_scroll
    }
}

pub(super) fn scroll_to(tab: &mut RepoTab, shown: &mut Option<PathBuf>, tx: &mut Tx) {
    if tab.view != ListView::Commits || tab.history.is_none() || tab.unavailable() {
        *shown = None;
        return;
    }
    let entering = shown.as_ref() != Some(&tab.path);
    if entering {
        *shown = Some(tab.path.clone());
    }
    if let Some(index) = tab.scroll_to.take() {
        tx.scroll_center_in_instant(SCROLL_KEY, row_key(index));
    } else if entering {
        tx.scroll_to_instant(SCROLL_KEY, 0.0, scroll_offset(tab).get());
    }
}

pub(super) fn header(state: &State, tab: &RepoTab, kit: &Kit) -> El {
    let active = tab.view;
    let tabs = row()
        .role("tablist")
        .items_center()
        .gap(space::XS)
        .children(
            [
                (fl!("commits"), ListView::Commits),
                (fl!("files"), ListView::Files),
            ]
            .into_iter()
            .map(|(label, view)| {
                let key = match view {
                    ListView::Commits => "view-commits",
                    ListView::Files => "view-files",
                };
                Tab::new(label, active == view).build(
                    key,
                    move |state| {
                        if let Some(tab) = state.tab_mut() {
                            tab.view = view;
                        }
                    },
                    kit,
                )
            }),
        );
    let bar = pane_header(kit).child(tabs);
    match active {
        ListView::Commits => {
            let mut controls = row()
                .grow(1.0)
                .min_w(0.0)
                .items_center()
                .gap(space::M)
                .child(search(state, kit));
            if let Some((position, total)) = tab.match_position() {
                let position = position.map_or_else(|| "–".to_owned(), |at| at.to_string());
                controls = controls.child(
                    text(format!("{position}/{total}"))
                        .font(kit.ty.mono)
                        .color(kit.c.text_faint),
                );
            }
            bar.gap(space::L)
                .pr(space::S + size::DIVIDER)
                .child(controls)
        }
        ListView::Files => bar
            .child(row().grow(1.0).min_w(0.0))
            .child(super::files::controls(state, kit)),
    }
}

fn update_filter(state: &mut State) {
    let filter = state.search.text.clone();
    if let Some(tab) = state.tab_mut() {
        if filter.trim().is_empty() && !tab.filter.trim().is_empty() {
            tab.scroll_to = Some(0);
        }
        tab.filter = filter;
    }
}

fn clear_search(state: &mut State) {
    state.search = rune::TextEdit::default();
    update_filter(state);
}

fn search(state: &State, kit: &Kit) -> El {
    let label = fl!("search-commits");
    let input = text_input(&state.search, kit.ty.ui)
        .single_line()
        .key("commit-search")
        .grow(1.0)
        .min_w(0.0)
        .py(space::S)
        .label(label.clone())
        .placeholder(label, kit.c.text_muted)
        .color(kit.c.text_base)
        .caret(kit.c.text_base, kit.selection())
        .on_edit(|state: &mut State| &mut state.search)
        .on_input_change(|state: &mut State, _| update_filter(state))
        .on_input_key(|state: &mut State, key, _| {
            match key.key {
                Key::Escape if !state.search.text.is_empty() => clear_search(state),
                Key::Enter
                    if key.mods
                        == (Mods {
                            shift: key.mods.shift,
                            ..Mods::default()
                        }) =>
                {
                    if let Some(tab) = state.tab_mut() {
                        tab.next_match(if key.mods.shift { -1 } else { 1 });
                    }
                }
                _ => return false,
            }
            true
        });
    let mut field = row()
        .grow(1.0)
        .min_w(0.0)
        .items_center()
        .gap(space::S)
        .px(space::M)
        .fill(kit.c.bg_deep)
        .radius(radius::M as f32)
        .border(size::DIVIDER, kit.c.border_weak)
        .child(
            icon(kit.glyph.search, size::ICON)
                .color(kit.c.text_faint)
                .a11y_hidden(),
        )
        .child(input);
    if !state.search.text.is_empty() {
        field = field.child(
            icon_button(kit.glyph.clear, fl!("clear-commit-search"))
                .on_press(|state: &mut State, tx: &mut Tx| {
                    clear_search(state);
                    tx.focus_when_shown("commit-search", true);
                })
                .build(kit)
                .key("clear-commit-search"),
        );
    }
    field.focus_visible_within_ring(size::DIVIDER, 0.0, kit.c.border_focus)
}

pub(super) fn view(tab: &RepoTab, list_width: f32, kit: &Kit) -> El {
    let mut frame = col()
        .key(tab.path.to_string_lossy())
        .min_h(0.0)
        .grow(1.0)
        .px(space::S)
        .pt(space::M - size::DIVIDER);
    let Some(history) = &tab.history else {
        return frame.child(loading(kit));
    };
    let count = tab
        .commit_indices()
        .map_or(history.commits.len(), <[usize]>::len);
    if count == 0 && !tab.filter.trim().is_empty() {
        frame = frame.child(
            text(fl!("no-matching-commits"))
                .font(kit.ty.ui)
                .color(kit.c.text_muted)
                .px(PADDING)
                .py(space::M),
        );
    }
    let text_width = list_width
        - 2.0 * (size::DIVIDER + space::S)
        - graph::width(history.lanes)
        - space::M
        - ROW_END_PADDING;
    let badge_width =
        (text_width * size::BADGE_WIDTH_FRACTION).clamp(size::BADGE_MIN_CAP, size::BADGE_MAX_CAP);
    let look = kit.clone();
    let offset = scroll_offset(tab).clone();
    frame.child(
        col()
            .key(SCROLL_KEY)
            .grow(1.0)
            .min_h(0.0)
            .scroll(ScrollSpec {
                stick_bottom: false,
            })
            .on_scroll_offset(move |at| {
                offset.set(at.offset[1]);
            })
            .child(
                col()
                    .key("commit-rows")
                    .w_full()
                    .growth(GrowthSpec::default())
                    .virtual_rows(
                        count + 1,
                        ROW_HEIGHT,
                        |_: &State, index| row_key(index).into(),
                        move |state: &State, index| {
                            state
                                .tab()
                                .map_or_else(col, |tab| commit_row(tab, index, badge_width, &look))
                        },
                    )
                    .virtual_rows_version(()),
            )
            .scroll_bar(kit),
    )
}

fn commit_row(tab: &RepoTab, index: usize, badge_width: f32, kit: &Kit) -> El {
    let Some(history) = &tab.history else {
        return row();
    };
    let offset = history.graph.len().saturating_sub(history.commits.len());
    let filtered = tab.commit_indices();
    let (commit, graph) = if let Some(index) = index.checked_sub(1) {
        let at = filtered
            .and_then(|indices| indices.get(index))
            .copied()
            .unwrap_or(index);
        (history.commits.get(at), Some(at + offset))
    } else {
        (None, (offset == 1).then_some(0))
    };
    let selection = commit.map_or(Selection::Working, |commit| Selection::Commit(commit.id));
    let selected = tab.selection == selection;
    let background = if selected {
        kit.c.info.bg
    } else {
        kit.c.bg_base
    };
    let (summary, lines) = commit.map_or_else(
        || working_lines(tab, kit),
        |commit| commit_lines(tab, commit, &history.head, badge_width, kit),
    );
    let body = row()
        .w_full()
        .h(ROW_HEIGHT - space::S)
        .gap(space::M)
        .items_center()
        .pr(ROW_END_PADDING)
        .radius(kit.radius.md)
        .fill(background)
        .hover_fill(if selected { background } else { kit.c.hover })
        .role("button")
        .checked(selected)
        .focusable(true)
        .cursor(Cursor::Pointer)
        .label(summary)
        .child(graph_view::cell(
            history,
            graph,
            ROW_HEIGHT,
            filtered.is_none(),
            kit,
        ))
        .child(lines);
    let mut element = kit.focus_ring(
        row_action(body, move |state: &mut State| {
            if let Some(tab) = state.tab_mut() {
                tab.select(selection);
            }
        }),
        size::DIVIDER,
        0.0,
    );
    if let Some(commit) = commit {
        let id = commit.id;
        element = menus::on_context(element, move |state| {
            let Some(tab) = state.tab().filter(|tab| tab.view == ListView::Commits) else {
                return Vec::new();
            };
            let Some(commit) = tab
                .history
                .as_ref()
                .and_then(|history| history.commits.iter().find(|commit| commit.id == id))
            else {
                return Vec::new();
            };
            commit_menu(id, &commit.summary, tab.head_branch().is_some())
        });
    }
    col().w_full().h(ROW_HEIGHT).py(space::XS).child(element)
}

fn row_lines(summary: &str, strong: bool, trailing: El, meta: El, kit: &Kit) -> El {
    col()
        .grow(1.0)
        .min_w(0.0)
        .gap(space::XS)
        .child(
            row()
                .h(size::BADGE)
                .items_center()
                .gap(space::S)
                .child(
                    text(summary)
                        .font(if strong { kit.ty.ui_medium } else { kit.ty.ui })
                        .color(kit.c.text_base)
                        .grow(1.0)
                        .min_w(0.0)
                        .truncate(),
                )
                .child(trailing),
        )
        .child(meta)
}

fn caption(label: impl rune::IntoTextStr, kit: &Kit) -> El {
    text(label)
        .font(kit.ty.small)
        .color(kit.c.text_muted)
        .truncate()
}

fn working_lines(tab: &RepoTab, kit: &Kit) -> (String, El) {
    let tree = tab.working.as_deref();
    let title = match tree {
        Some(tree) if tree.is_clean() => fl!("no-changes"),
        Some(_) => fl!("uncommitted-changes"),
        None => fl!("commit-changes"),
    };
    let counts = row().items_center().gap(space::S + space::XS).children([
        counter(
            &lucide::FILE_CHECK,
            tree.map_or(0, |tree| tree.staged.len()),
            kit.c.success.fg,
            fl!("staged"),
            kit,
        ),
        counter(
            &lucide::FILE_PEN,
            tree.map_or(0, |tree| tree.unstaged.len()),
            kit.c.warning.fg,
            fl!("unstaged"),
            kit,
        ),
        counter(
            &lucide::FILE_QUESTION,
            tree.map_or(0, |tree| tree.untracked.len()),
            kit.c.text_muted,
            fl!("untracked"),
            kit,
        ),
    ]);
    let lines = row_lines(
        &title,
        true,
        counts,
        caption(fl!("commit-changes"), kit),
        kit,
    );
    (title, lines)
}

fn counter(glyph: &'static Icon, count: usize, tint: Color, help: String, kit: &Kit) -> El {
    let (tint, ink) = if count == 0 {
        (kit.c.text_faint, kit.c.text_faint)
    } else {
        (tint, kit.c.text_muted)
    };
    row()
        .items_center()
        .gap(space::XS)
        .help(help.clone())
        .label(format!("{help} {count}"))
        .child(icon(glyph, size::ICON).color(tint).a11y_hidden())
        .child(text(count.to_string()).font(kit.ty.mono).color(ink))
}

fn commit_lines(
    tab: &RepoTab,
    commit: &CommitSummary,
    head: &Head,
    badge_width: f32,
    kit: &Kit,
) -> (String, El) {
    let refs = tab
        .refs_by_commit
        .get(&commit.id)
        .map_or(&[][..], Vec::as_slice);
    let current = refs.iter().find(|reference| {
        reference.kind == RefKind::Local
            && matches!(head, Head::Branch(name) if *name == reference.name)
    });
    let mut ordered = current.into_iter().chain(
        refs.iter()
            .filter(|reference| current.is_none_or(|head| !std::ptr::eq(head, *reference))),
    );
    let mut badges = row().items_center().gap(space::M).min_w(0.0);
    let shown: [_; MAX_BADGES] = std::array::from_fn(|_| ordered.next());
    let hidden = refs.len().saturating_sub(MAX_BADGES);
    if hidden > 0 {
        let names = ordered
            .map(|reference| reference.name.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        badges = badges.child(badge(
            format!("+{hidden}"),
            None,
            kit.c.bg_button_neutral,
            kit.c.text_muted,
            names,
            kit,
        ));
    }
    for reference in shown.into_iter().rev().flatten() {
        badges = badges.child(ref_badge(
            reference,
            current.is_some_and(|head| std::ptr::eq(head, reference)),
            badge_width,
            kit,
        ));
    }
    let meta = row()
        .gap(GAP)
        .items_center()
        .child(caption(commit.author.clone(), kit).grow(1.0).min_w(0.0))
        .child(caption(time_fmt::short(commit.time), kit));
    let lines = row_lines(
        &commit.summary,
        current.is_some() || *head == Head::Detached(commit.id),
        badges,
        meta,
        kit,
    );
    (commit.summary.clone(), lines)
}

fn badge(
    label: String,
    glyph: Option<&'static Icon>,
    fill: Color,
    ink: Color,
    help: String,
    kit: &Kit,
) -> El {
    let mut badge = row()
        .h(size::BADGE)
        .min_w(0.0)
        .px(space::S + space::XS)
        .gap(space::XS)
        .items_center()
        .fill(fill)
        .radius(kit.radius.xs)
        .help(help);
    if let Some(glyph) = glyph {
        badge = badge.child(icon(glyph, size::SMALL_ICON).color(ink).a11y_hidden());
    }
    badge.child(
        text(label)
            .font(kit.ty.small)
            .color(ink)
            .min_w(0.0)
            .truncate(),
    )
}

fn ref_badge(reference: &RefInfo, head: bool, max_width: f32, kit: &Kit) -> El {
    let (fill, ink) = match reference.kind {
        RefKind::Local if head => (kit.c.bg_accent, kit.c.submit_fg),
        RefKind::Local => (kit.c.info.bg, kit.c.info.fg),
        RefKind::Remote => (kit.c.bg_button_neutral, kit.c.text_muted),
        RefKind::Tag => (kit.c.warning.bg, kit.c.warning.fg),
    };
    badge(
        reference.name.clone(),
        Some(refs::glyph(reference.kind)),
        fill,
        ink,
        reference.name.clone(),
        kit,
    )
    .max_w(max_width)
}

fn commit_menu(id: Oid, summary: &str, attached: bool) -> Vec<(String, Action)> {
    let mut actions = vec![
        (
            fl!("checkout-commit"),
            Action::Run(Command::CheckoutDetached(id)),
        ),
        (
            fl!("create-branch"),
            Action::Dialog(Dialog::Name {
                title: fl!("branch-name"),
                value: String::new(),
                action: NameAction::CreateBranch(id),
            }),
        ),
        (
            fl!("create-tag"),
            Action::Dialog(Dialog::Name {
                title: fl!("tag-name"),
                value: String::new(),
                action: NameAction::CreateTag(id),
            }),
        ),
    ];
    if attached {
        actions.push(menus::separator());
        actions.extend(menus::integration(&id.to_string()));
    }
    actions.extend([
        menus::separator(),
        (fl!("cherry-pick"), Action::Run(Command::CherryPick(id))),
        (fl!("revert"), Action::Run(Command::Revert(id))),
        (
            fl!("reset-to-here"),
            Action::Dialog(Dialog::Reset {
                id,
                summary: summary.to_owned(),
                mode: ResetMode::Mixed,
            }),
        ),
        menus::separator(),
        (fl!("copy-hash"), Action::Copy(id.to_string())),
    ]);
    actions
}

fn meta_field(label: String, value: El, label_width: f32, kit: &Kit) -> El {
    row()
        .w_full()
        .gap(GAP)
        .child(
            row().w(label_width).justify_end().child(
                text(label)
                    .font(kit.ty.ui)
                    .color(kit.c.text_muted)
                    .truncate(),
            ),
        )
        .child(value.grow(1.0).min_w(0.0))
}

fn meta_value(value: String, monospace: bool, kit: &Kit) -> El {
    text(value)
        .font(if monospace { kit.ty.mono } else { kit.ty.ui })
        .color(kit.c.text_base)
        .selectable(true)
        .wrap_anywhere()
}

fn parent_link(id: Oid, kit: &Kit) -> El {
    let label = id.to_hex_with_len(10).to_string();
    let link = text(label.clone())
        .font(kit.ty.mono)
        .color(kit.c.text_accent)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .role("link")
        .label(label)
        .key(format!("parent-{id}"))
        .help(id.to_string());
    kit.focus_ring(
        row_action(link, move |state| {
            if let Some(tab) = state.tab_mut() {
                tab.reveal(id);
            }
        }),
        size::DIVIDER,
        0.0,
    )
}

pub(super) fn details(tab: &RepoTab, layout: SummaryLayout<'_>) -> El {
    let kit = layout.kit;
    let Some(detail) = &tab.detail else {
        return loading(kit);
    };
    let mut fields = vec![
        (
            fl!("commit-hash"),
            meta_value(detail.id.to_string(), true, kit),
        ),
        (
            fl!("author"),
            meta_value(
                format!("{} <{}>", detail.author.name, detail.author.email),
                false,
                kit,
            ),
        ),
        (
            fl!("date"),
            meta_value(time_fmt::full(detail.author.time), false, kit),
        ),
    ];
    if detail.committer.name != detail.author.name {
        fields.push((
            fl!("committer"),
            meta_value(
                format!("{} <{}>", detail.committer.name, detail.committer.email),
                false,
                kit,
            ),
        ));
    }
    if !detail.parents.is_empty() {
        fields.push((
            fl!("parents"),
            row()
                .flex_wrap()
                .gap(GAP)
                .children(detail.parents.iter().map(|&id| parent_link(id, kit))),
        ));
    }
    let label_width = fields
        .iter()
        .map(|(label, _)| rune::text::measure(label, &[], kit.ty.ui, None).0)
        .fold(0.0, f32::max)
        .ceil();
    let meta = col().w_full().gap(space::S).children(
        fields
            .into_iter()
            .map(|(label, value)| meta_field(label, value, label_width, kit)),
    );
    let body = col().w_full().gap(GAP).child(meta).child(
        text(detail.message.trim_end())
            .font(kit.ty.mono)
            .color(kit.c.text_base)
            .wrap_anywhere()
            .selectable(true),
    );
    let (added, removed) = detail
        .files
        .iter()
        .filter_map(FileDiff::stats)
        .fold((0, 0), |(a, r), (added, removed)| (a + added, r + removed));
    let totals = change_counts(added, removed, kit);
    body.child(file_group(
        tab,
        fl!("changed-files"),
        &detail.files,
        FileSource::Commit(detail.id),
        [totals],
        layout,
        |_, _, _| None,
    ))
}
