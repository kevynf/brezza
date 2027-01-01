use std::collections::{BTreeSet, HashMap};

use rune::{Cursor, El, GrowthSpec, ScrollSpec, Tx, col, el, icon, row, text};
use rune_kit::{Kit, ScrollBar};

use crate::design;
use crate::fl;
use crate::git::protocol::{Command, FileSource};
use crate::model::{ChangeKind, FileDiff};
use crate::settings::{Settings, legacy};
use crate::tab::{Dialog, ListView, RepoTab, Selection};

use super::chrome::{
    PathTree, change_counts, choice, choice_group, empty, file_card, loading, nav_content,
    nav_disclosure, nav_folder, nav_heading,
};
use super::{
    State, SummaryLayout, Tab, conflict_label, diff, disclosure_icon, icon_button, lucide, menus,
    row_action, working,
};

struct Item {
    path: String,
    source: Option<FileSource>,
    kind: ChangeKind,
    stats: Option<(u32, u32)>,
}

impl Item {
    fn new(path: &str, source: Option<FileSource>, file: Option<&FileDiff>) -> Self {
        Self {
            path: path.to_owned(),
            source,
            kind: file.map_or(ChangeKind::Unchanged, |file| file.kind.clone()),
            stats: file.and_then(FileDiff::stats),
        }
    }
}

enum Entry {
    Group {
        source: Option<FileSource>,
        count: usize,
    },
    Directory {
        label: String,
        depth: usize,
    },
    File {
        label: String,
        item: Item,
        depth: usize,
    },
}

struct Row {
    key: String,
    entry: Entry,
}

#[derive(Default)]
pub(super) struct FileList {
    rows: Vec<Row>,
    key: Option<ListKey>,
    version: u64,
}

#[derive(PartialEq)]
struct ListKey {
    selection: Selection,
    revision: u64,
    all: bool,
    tree: bool,
}

struct Folds<'a> {
    closed: &'a mut BTreeSet<String>,
    legacy: Option<&'a mut BTreeSet<u64>>,
}

impl Folds<'_> {
    fn is_open(&mut self, key: &str, legacy_id: Option<u64>) -> bool {
        if let (Some(id), Some(legacy)) = (legacy_id, self.legacy.as_deref_mut())
            && legacy.remove(&id)
        {
            self.closed.insert(key.to_owned());
        }
        !self.closed.contains(key)
    }
}

impl FileList {
    pub(super) fn invalidate(&mut self) {
        self.key = None;
    }

    pub(super) fn refresh(&mut self, tab: &mut RepoTab, settings: &mut Settings) {
        if tab.view != ListView::Files {
            return;
        }
        if settings.all_files {
            tab.request_paths();
        }
        let key = ListKey {
            selection: tab.selection,
            revision: tab.file_list_revision,
            all: settings.all_files,
            tree: settings.file_tree,
        };
        if self.key.as_ref() == Some(&key) {
            return;
        }
        self.key = Some(key);
        self.rows.clear();
        self.version = self.version.wrapping_add(1);
        let mut folds = Folds {
            closed: settings.file_folds.entry(tab.path.clone()).or_default(),
            legacy: settings.legacy_file_folds.get_mut(&tab.path),
        };
        if settings.all_files {
            if let Some(paths) = tab.paths() {
                let mut changed = HashMap::new();
                for (_, files) in tab.summary_groups() {
                    for file in files {
                        changed.entry(file.path.as_str()).or_insert(file);
                    }
                }
                let mut items: Vec<_> = paths
                    .iter()
                    .map(|path| Item::new(path, None, changed.remove(path.as_str())))
                    .collect();
                if !changed.is_empty() {
                    items.extend(
                        changed
                            .into_iter()
                            .map(|(path, file)| Item::new(path, None, Some(file))),
                    );
                    items.sort_unstable_by(|a, b| a.path.cmp(&b.path));
                }
                self.add_group(
                    None,
                    "all",
                    items.into_iter(),
                    settings.file_tree,
                    &mut folds,
                );
            }
        } else {
            for (source, files) in tab.summary_groups() {
                let scope = match source {
                    FileSource::Commit(_) => "commit".to_owned(),
                    source => format!("{source:?}"),
                };
                self.add_group(
                    Some(source),
                    &scope,
                    files
                        .iter()
                        .map(|file| Item::new(&file.path, Some(source), Some(file))),
                    settings.file_tree,
                    &mut folds,
                );
            }
        }
        let empty_closed = folds.closed.is_empty();
        let empty_legacy = folds.legacy.is_some_and(|ids| ids.is_empty());
        if empty_closed {
            settings.file_folds.remove(&tab.path);
        }
        if empty_legacy {
            settings.legacy_file_folds.remove(&tab.path);
        }
    }

    fn add_group(
        &mut self,
        source: Option<FileSource>,
        key: &str,
        items: impl ExactSizeIterator<Item = Item>,
        tree: bool,
        folds: &mut Folds<'_>,
    ) {
        self.rows.push(Row {
            key: key.to_owned(),
            entry: Entry::Group {
                source,
                count: items.len(),
            },
        });
        let legacy_id = folds.legacy.as_ref().map(|_| {
            legacy::file_group_id(match source {
                None => "all",
                Some(FileSource::Conflicted) => "conflicts",
                Some(FileSource::Unstaged) => "unstaged",
                Some(FileSource::Staged) => "staged",
                Some(FileSource::Untracked) => "untracked",
                Some(FileSource::Commit(_)) => "commit",
            })
        });
        if !folds.is_open(key, legacy_id) {
            return;
        }
        if !tree {
            self.rows.extend(items.map(|item| {
                let label = basename(&item.path).to_owned();
                file_row(key, label, item, 0)
            }));
            return;
        }
        let mut root = PathTree::default();
        for item in items {
            let directory = item.path.rsplit_once('/').map_or("", |(parent, _)| parent);
            root.directory(directory).leaves.push(item);
        }
        root.flatten(key, 0, folds, legacy_id, &mut self.rows);
    }
}

impl PathTree<Item> {
    fn flatten(
        self,
        key: &str,
        depth: usize,
        folds: &mut Folds<'_>,
        legacy_parent: Option<u64>,
        out: &mut Vec<Row>,
    ) {
        for (label, child) in self.children {
            let id = format!("{key}/{label}/");
            let legacy_id = legacy_parent.map(|parent| legacy::child(parent, label.as_str()));
            let open = folds.is_open(&id, legacy_id);
            out.push(Row {
                key: id.clone(),
                entry: Entry::Directory { label, depth },
            });
            if open {
                child.flatten(&id, depth + 1, folds, legacy_id, out);
            }
        }
        out.extend(self.leaves.into_iter().map(|item| {
            let label = basename(&item.path).to_owned();
            file_row(key, label, item, depth)
        }));
    }
}

fn file_row(scope: &str, label: String, item: Item, depth: usize) -> Row {
    Row {
        key: format!("{scope}/{}", item.path),
        entry: Entry::File { label, item, depth },
    }
}

fn basename(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

fn group_label(source: Option<FileSource>) -> String {
    match source {
        None => fl!("all-files"),
        Some(FileSource::Conflicted) => fl!("conflicts"),
        Some(FileSource::Unstaged) => fl!("unstaged"),
        Some(FileSource::Staged) => fl!("staged"),
        Some(FileSource::Untracked) => fl!("untracked"),
        Some(FileSource::Commit(_)) => fl!("changed-files"),
    }
}

fn file_item(
    body: El,
    path: String,
    source: Option<FileSource>,
    scope: &str,
    selected: bool,
    kit: &Kit,
) -> El {
    let open_path = path.clone();
    let key = if source == Some(FileSource::Staged) {
        format!("{scope}:staged:{path}")
    } else {
        format!("{scope}:{path}")
    };
    let item = kit.focus_ring(
        row_action(
            body.key(key)
                .w_full()
                .role("button")
                .label(path.clone())
                .help(path.clone())
                .checked(selected)
                .focusable(true)
                .cursor(Cursor::Pointer)
                .radius(kit.radius.md)
                .fill(if selected {
                    kit.c.info.bg
                } else {
                    rune::Color::TRANSPARENT
                })
                .hover_fill(if selected { kit.c.info.bg } else { kit.c.hover }),
            move |state: &mut State| {
                if let Some(tab) = state.tab_mut() {
                    tab.open_file_in(&open_path, source);
                }
            },
        ),
        design::size::DIVIDER,
        0.0,
    );
    file_context(item, path, source)
}

fn file_context(item: El, path: String, source: Option<FileSource>) -> El {
    menus::on_context(item, move |state| {
        let Some(tab) = state.tab() else {
            return Vec::new();
        };
        let merge_tool = tab.working.as_ref().is_some_and(|tree| tree.merge_tool);
        tab.summary_groups()
            .filter(|(area, _)| source.is_none_or(|source| source == *area))
            .filter_map(|(area, files)| {
                files
                    .iter()
                    .find(|file| file.path == path)
                    .map(|file| (file, area))
            })
            .flat_map(|(file, area)| working::file_actions(area, file, merge_tool))
            .collect()
    })
}

fn file_label(name: &str, detail: Option<&str>, kind: &ChangeKind, kit: &Kit) -> El {
    let (glyph, tint) = match kind {
        ChangeKind::Added => (&lucide::FILE_PLUS, kit.c.success.fg),
        ChangeKind::Deleted => (&lucide::FILE_MINUS, kit.c.danger.fg),
        ChangeKind::Modified | ChangeKind::Renamed(_) | ChangeKind::Copied(_) => {
            (&lucide::FILE_PEN, kit.c.warning.fg)
        }
        ChangeKind::Conflicted(_) => (&lucide::CIRCLE_ALERT, kit.c.danger.fg),
        ChangeKind::Untracked => (&lucide::FILE_QUESTION, kit.c.text_muted),
        ChangeKind::Unchanged => (&lucide::FILE, kit.c.icon_faint),
    };
    let mut label = row()
        .grow(1.0)
        .min_w(0.0)
        .items_center()
        .gap(design::space::S + design::space::XS)
        .child(icon(glyph, design::size::ICON).color(tint).a11y_hidden())
        .child(
            text(name)
                .font(kit.ty.ui)
                .color(kit.c.text_base)
                .min_w(0.0)
                .truncate(),
        );
    if let Some(detail) = detail {
        label = label.child(
            text(detail)
                .font(kit.ty.small)
                .color(kit.c.text_muted)
                .min_w(0.0)
                .truncate(),
        );
    }
    label
}

pub(super) fn diff_label(file: &FileDiff, kit: &Kit) -> El {
    let (folder, name) = file
        .path
        .rsplit_once('/')
        .map_or((None, file.path.as_str()), |(dir, name)| (Some(dir), name));
    let original = match &file.kind {
        ChangeKind::Renamed(original) | ChangeKind::Copied(original) => {
            Some(format!("← {original}"))
        }
        _ => None,
    };
    let mut label = file_label(name, original.as_deref().or(folder), &file.kind, kit);
    if let ChangeKind::Conflicted(conflict) = file.kind {
        label = label.child(
            text(conflict_label(conflict))
                .font(kit.ty.small)
                .color(kit.c.text_muted)
                .truncate(),
        );
        if file.conflict_markers > 0 {
            label = label.child(
                text(fl!("conflict-markers", count = file.conflict_markers))
                    .font(kit.ty.small)
                    .color(kit.c.text_muted)
                    .truncate(),
            );
        }
    }
    label
}

pub(super) fn detail_section(
    tab: &RepoTab,
    file: &FileDiff,
    source: FileSource,
    open: bool,
    render_diff: bool,
    layout: SummaryLayout<'_>,
    menu: Option<El>,
) -> El {
    let kit = layout.kit;
    let mut body = row()
        .min_h(design::size::HEADER)
        .items_center()
        .pl(design::space::M)
        .pr(design::space::S)
        .gap(design::space::S + design::space::XS)
        .child(disclosure_icon(open, kit))
        .child(diff_label(file, kit).grow(1.0));
    if let Some((added, removed)) = file.stats() {
        body = body.child(change_counts(added, removed, kit));
    }
    let path = file.path.clone();
    let key = format!("detail:{source:?}:{path}");
    let toggle = nav_disclosure(
        body.key(key.clone())
            .grow(1.0)
            .w(0.0)
            .min_w(design::size::TAB_MIN_CLOSE + design::size::CONTROL)
            .help(path.clone()),
        &file.path,
        open,
        move |state, open, tx| {
            if let Some(tab) = state.tab_mut() {
                tx.keep_on_screen(key.clone());
                tab.set_summary_file_open(source, path.clone(), open);
            }
        },
        kit,
    );
    let actions = row()
        .items_center()
        .pr(design::space::S)
        .children(action_buttons(tab, file, source, "", kit))
        .children(menu);
    let path = file.path.clone();
    let actions = actions.child(
        icon_button(&lucide::SQUARE_ARROW_OUT_UP_RIGHT, fl!("open-full-file"))
            .on_press(move |state: &mut State| {
                if let Some(tab) = state.tab_mut() {
                    tab.open_file_in(&path, Some(source));
                }
            })
            .build(kit)
            .key(format!("open-full-file:{source:?}:{}", file.path)),
    );
    let header = row()
        .w_full()
        .flex_wrap()
        .justify_end()
        .items_center()
        .child(file_context(toggle, file.path.clone(), Some(source)))
        .child(actions);
    let mut contents = col().w_full().child(header);
    if open {
        let body = if render_diff {
            diff::summary(tab, file, source, layout)
        } else {
            el().w_full().h(diff::summary_height(tab, file))
        };
        contents = contents.child(body);
    }
    file_card(contents, kit).key(format!("summary-card:{source:?}:{}", file.path))
}

pub(super) fn virtual_summary_cards(
    tab: &RepoTab,
    files: &[FileDiff],
    source: FileSource,
    total: usize,
    layout: SummaryLayout<'_>,
    file_menu: impl Fn(&RepoTab, &FileDiff, &Kit) -> Option<El> + 'static,
) -> El {
    let kit = layout.kit.clone();
    let width = layout.width;
    let viewport = layout.height;
    let count = files.len();
    let height = design::size::HEADER + 2.0 * design::size::DIVIDER + design::space::M;
    let first = tab
        .summary_first
        .get(&source)
        .copied()
        .unwrap_or(0)
        .min(count - 1);
    let mut end = first + 1;
    let mut remaining = 2.0 * viewport;
    while end < count && remaining > 0.0 {
        remaining -= height + summary_body_height(tab, source, &files[end], total);
        end += 1;
    }
    let bodies = first.saturating_sub(1)..end;
    let cards = bodies.start..first + 1 + (2.0 * viewport / height).ceil() as usize;
    col()
        .key(format!("summary-files:{source:?}"))
        .w_full()
        .growth(GrowthSpec::default())
        .virtual_rows(
            count,
            height,
            move |state: &State, index| {
                summary_file_at(state, source, index).map_or_else(
                    || index.to_string().into(),
                    |(_, file)| file.path.as_str().into(),
                )
            },
            move |state: &State, index| {
                summary_file_at(state, source, index).map_or_else(col, |(tab, file)| {
                    let gap = if index + 1 < count {
                        design::space::M
                    } else {
                        0.0
                    };
                    if !cards.contains(&index) {
                        return col().w_full().h(height - design::space::M + gap);
                    }
                    col()
                        .w_full()
                        .pb(gap)
                        .fold_glide(design::SUMMARY_MOTION)
                        .child(detail_section(
                            tab,
                            file,
                            source,
                            tab.summary_file_open(source, file, total),
                            bodies.contains(&index),
                            SummaryLayout {
                                kit: &kit,
                                width,
                                height: viewport,
                            },
                            file_menu(tab, file, &kit),
                        ))
                })
            },
        )
        .virtual_rows_version((&tab.path, source, tab.file_list_revision))
        .virtual_overscan(0.0, 0.0)
        .on_visible_rows(move |state: &mut State, range| {
            let Some(tab) = state.tab_mut() else {
                return false;
            };
            tab.summary_first.insert(source, range.start).unwrap_or(0) != range.start
        })
}

fn summary_body_height(tab: &RepoTab, source: FileSource, file: &FileDiff, total: usize) -> f32 {
    if !tab.summary_file_open(source, file, total) {
        return 0.0;
    }
    diff::summary_height(tab, file)
}

fn summary_file_at(
    state: &State,
    source: FileSource,
    index: usize,
) -> Option<(&RepoTab, &FileDiff)> {
    let tab = state.tab()?;
    let (_, files) = tab.summary_groups().find(|(area, _)| *area == source)?;
    Some((tab, files.get(index)?))
}

pub(super) fn action_buttons(
    tab: &RepoTab,
    file: &FileDiff,
    source: FileSource,
    prefix: &str,
    kit: &Kit,
) -> Vec<El> {
    if matches!(source, FileSource::Conflicted | FileSource::Commit(_)) {
        return Vec::new();
    }
    let mut buttons = Vec::new();
    for (help, action) in working::file_actions(source, file, false).into_iter().rev() {
        let (glyph, key) = match &action {
            menus::Action::Run(Command::Stage(_)) => (&lucide::PLUS, "file-action"),
            menus::Action::Run(Command::Unstage(_)) => (&lucide::MINUS, "file-action"),
            menus::Action::Dialog(Dialog::Confirm {
                command: Command::Discard(_),
                ..
            }) => (&lucide::UNDO_2, "discard-file"),
            menus::Action::Dialog(Dialog::Confirm {
                command: Command::DeleteUntracked(_),
                ..
            }) => (&lucide::TRASH_2, "delete-file"),
            _ => continue,
        };
        buttons.push(
            icon_button(glyph, help)
                .disabled(tab.busy())
                .on_press(move |state: &mut State, tx: &mut Tx| {
                    if state.tab().is_some_and(|tab| !tab.busy()) {
                        menus::execute(state, tx, action.clone());
                    }
                })
                .build(kit)
                .key(format!("{prefix}{key}:{source:?}:{}", file.path)),
        );
    }
    buttons
}

pub(super) fn controls(state: &State, kit: &Kit) -> El {
    let filter = [
        (false, fl!("show-changes"), "changed-files"),
        (true, fl!("show-all"), "all-files"),
    ]
    .into_iter()
    .map(|(all, label, key)| {
        Tab::new(label, state.settings.all_files == all)
            .build(
                key,
                move |state| {
                    state.settings.all_files = all;
                    state.files.invalidate();
                },
                kit,
            )
            .min_w(design::size::CONTROL)
    });
    let filters = row()
        .role("tablist")
        .items_center()
        .gap(design::space::XS)
        .children(filter);
    let mut layout = choice_group(fl!("file-list-layout"));
    for (tree, glyph, label, key) in [
        (false, &lucide::LIST, fl!("flat-list"), "flat-list"),
        (true, &lucide::LIST_TREE, fl!("tree-view"), "file-tree"),
    ] {
        let selected = state.settings.file_tree == tree;
        layout = layout.child(choice(
            icon_button(glyph, label)
                .pressed(selected)
                .on_press(move |state: &mut State| {
                    state.settings.file_tree = tree;
                    state.files.invalidate();
                })
                .build(kit)
                .key(key),
            selected,
        ));
    }
    row()
        .items_center()
        .gap(design::space::XS)
        .child(filters)
        .child(layout)
}

fn disclosure(element: El, key: &str, label: &str, open: bool, kit: &Kit) -> El {
    let key = key.to_owned();
    nav_disclosure(
        element,
        label,
        open,
        move |state, open, _| {
            let Some(path) = state.tab().map(|tab| tab.path.clone()) else {
                return;
            };
            if open {
                if let Some(folds) = state.settings.file_folds.get_mut(&path) {
                    folds.remove(&key);
                    if folds.is_empty() {
                        state.settings.file_folds.remove(&path);
                    }
                }
            } else {
                state
                    .settings
                    .file_folds
                    .entry(path)
                    .or_default()
                    .insert(key.clone());
            }
            state.files.invalidate();
        },
        kit,
    )
}

pub(super) fn view(state: &State, kit: &Kit) -> El {
    let root = col()
        .grow(1.0)
        .min_h(0.0)
        .px(design::space::S)
        .pt(design::space::S);
    if state.files.rows.is_empty() {
        let pending = state.tab().is_some_and(|tab| {
            (state.settings.all_files && tab.paths().is_none())
                || match tab.selection {
                    Selection::Working => tab.working.is_none(),
                    Selection::Commit(_) => tab.detail.is_none(),
                }
        });
        return root.child(if pending {
            loading(kit)
        } else {
            empty(fl!("no-changes"), kit)
        });
    }
    let look = kit.clone();
    root.child(
        col()
            .grow(1.0)
            .min_h(0.0)
            .scroll(ScrollSpec {
                stick_bottom: false,
            })
            .child(
                col()
                    .key("files-list")
                    .w_full()
                    .growth(GrowthSpec::default())
                    .virtual_rows(
                        state.files.rows.len(),
                        design::size::CONTROL,
                        |state: &State, index| state.files.rows[index].key.as_str().into(),
                        move |state: &State, index| {
                            let item = &state.files.rows[index];
                            let open = !state
                                .tab()
                                .and_then(|tab| state.settings.file_folds.get(&tab.path))
                                .is_some_and(|folds| folds.contains(&item.key));
                            match &item.entry {
                                Entry::Group { source, count } => {
                                    let label = group_label(*source);
                                    col().pt(design::space::M).child(disclosure(
                                        nav_heading(&label, *count, open, &look),
                                        &item.key,
                                        &label,
                                        open,
                                        &look,
                                    ))
                                }
                                Entry::Directory { label, depth } => disclosure(
                                    nav_folder(label, *depth, open, &look),
                                    &item.key,
                                    label,
                                    open,
                                    &look,
                                ),
                                Entry::File { label, item, depth } => {
                                    list_file(state, item, label, *depth, &look)
                                }
                            }
                        },
                    )
                    .virtual_rows_version(state.files.version),
            )
            .scroll_bar(kit),
    )
}

fn list_file(state: &State, item: &Item, label: &str, depth: usize, kit: &Kit) -> El {
    let selected = state
        .tab()
        .and_then(super::active_file)
        .is_some_and(|file| {
            file.path == item.path && item.source.is_none_or(|source| file.source == source)
        });
    let directory = (!state.settings.file_tree)
        .then(|| item.path.rsplit_once('/').map(|(parent, _)| parent))
        .flatten();
    let mut body = nav_content(depth)
        .child(el().w(design::size::SMALL_ICON).a11y_hidden())
        .child(file_label(label, directory, &item.kind, kit));
    if let Some((added, removed)) = item.stats {
        body = body.child(change_counts(added, removed, kit));
    }
    file_item(body, item.path.clone(), item.source, "list", selected, kit)
}
