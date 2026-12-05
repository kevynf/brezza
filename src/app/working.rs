use rune::{El, Key, col, row, text};
use rune_kit::{Button, ButtonVariant, Checkbox, Kit, TextArea};

use crate::design::{size, space};
use crate::fl;
use crate::git::protocol::Command;
use crate::git::protocol::FileSource;
use crate::model::{ChangeKind, FileDiff, InProgress, Operation, WorkingTree};
use crate::operation::{self as workflow, Resolution};
use crate::tab::{Dialog, RepoTab, Selection};

use super::chrome::{banner, empty, loading};
use super::menus::{self, Action};
use super::{GAP, State, SummaryLayout, button, file_group, lucide};

fn commit_ready(tab: &RepoTab) -> bool {
    tab.selection == Selection::Working
        && tab.active_file.is_none()
        && !tab.busy()
        && !tab.message.trim().is_empty()
        && tab.working.as_ref().is_some_and(|tree| {
            tree.in_progress.is_none() && (tab.amend || !tree.staged.is_empty())
        })
}

impl State {
    pub(super) fn commit(&mut self) -> bool {
        let Some(tab) = self.tab_mut().filter(|tab| commit_ready(tab)) else {
            return false;
        };
        let command = Command::Commit {
            message: tab.message.trim().to_owned(),
            amend: tab.amend,
        };
        tab.run(command);
        true
    }
}

pub(super) fn view(
    state: &State,
    tab: &RepoTab,
    layout: SummaryLayout<'_>,
    overlays: &mut Vec<El>,
) -> El {
    let kit = layout.kit;
    let Some(working) = &tab.working else {
        return loading(kit);
    };
    let mut body = col().w_full().pt(space::S + size::DIVIDER).gap(space::L);
    if let Some(op) = &working.in_progress {
        body = body.child(operation(tab, working, op, kit));
    }
    body = body.child(commit_box(state, tab, working, kit));
    if working.is_clean() {
        body = body.child(empty(fl!("no-changes"), kit));
    }
    for (section, label, files) in [
        (
            Section::Conflicts,
            fl!("conflicts"),
            working.conflicts.as_slice(),
        ),
        (
            Section::Unstaged,
            fl!("unstaged"),
            working.unstaged.as_slice(),
        ),
        (Section::Staged, fl!("staged"), working.staged.as_slice()),
        (
            Section::Untracked,
            fl!("untracked"),
            working.untracked.as_slice(),
        ),
    ] {
        if !files.is_empty() {
            body = body.child(group(state, tab, section, label, files, layout, overlays));
        }
    }
    body
}

fn commit_box(state: &State, tab: &RepoTab, working: &WorkingTree, kit: &Kit) -> El {
    let label = fl!("commit-message");
    let field = TextArea::new(&state.commit_message)
        .plain()
        .width(None)
        .label(label.clone())
        .placeholder(label)
        .on_edit(|state: &mut State| &mut state.commit_message)
        .on_change(|state: &mut State, _| sync_commit_message(state))
        .on_key(|_: &mut State, key, _| key.key == Key::Enter && key.mods.primary())
        .on_submit(|state: &mut State, _| {
            state.commit_message.insert("\n");
            sync_commit_message(state);
        })
        .build(kit)
        .key("commit-message")
        .radius(kit.radius.md)
        .border(size::DIVIDER, kit.c.border_strong)
        .fill(kit.c.layer_01)
        .focus_visible_within_ring(size::DIVIDER, 0.0, kit.c.border_focus);
    let amend_label = fl!("amend");
    let amend_font = kit.ty.ui.lh(size::CONTROL - space::S);
    let amend_width =
        rune::text::measure(&amend_label, &[], amend_font, None).0 + size::GLYPH + space::L;
    let amend = Checkbox::new(tab.amend && working.in_progress.is_none())
        .disabled(working.in_progress.is_some())
        .on_toggle(|state: &mut State| {
            if let Some(tab) = state.tab_mut() {
                tab.amend = !tab.amend;
            }
        })
        .build(kit)
        .key("amend")
        .label(amend_label.clone())
        .w_full()
        .max_w(amend_width)
        .child(
            text(amend_label)
                .font(amend_font)
                .color(kit.c.std_text)
                .shrink()
                .wrap_anywhere()
                .a11y_hidden(),
        );
    let ready = commit_ready(tab);
    let commit = Button::new(fl!("commit"))
        .variant(if ready {
            ButtonVariant::Submit
        } else {
            ButtonVariant::Neutral
        })
        .icon(kit.glyph.check)
        .shortcut("Ctrl+Enter")
        .disabled(!ready)
        .on_press(|state: &mut State| {
            state.commit();
        })
        .build(kit)
        .key("commit");
    col().w_full().gap(space::M).child(field).child(
        row()
            .w_full()
            .flex_wrap()
            .justify_end()
            .gaps(space::XS, GAP)
            .items_center()
            .child(
                row()
                    .w(0.0)
                    .min_w(size::TAB_MIN_CLOSE + size::CONTROL)
                    .grow(1.0)
                    .child(amend),
            )
            .child(commit),
    )
}

fn sync_commit_message(state: &mut State) {
    let message = state.commit_message.text.clone();
    if let Some(tab) = state.tab_mut() {
        tab.message = message;
    }
}

#[derive(Clone, Copy)]
enum Section {
    Conflicts,
    Unstaged,
    Staged,
    Untracked,
}

fn group(
    state: &State,
    tab: &RepoTab,
    section: Section,
    title: String,
    files: &[FileDiff],
    layout: SummaryLayout<'_>,
    overlays: &mut Vec<El>,
) -> El {
    let kit = layout.kit;
    let busy = tab.busy();
    let paths: Vec<String> = files.iter().map(|file| file.path.clone()).collect();
    let count = paths.len();
    let actions = match section {
        Section::Conflicts => resolutions()
            .into_iter()
            .map(|(label, resolution)| {
                let action = resolution_action(files, resolution);
                button(
                    label,
                    move |state| run_resolution(state, action.clone()),
                    kit,
                )
                .key(format!("resolve-{resolution:?}"))
            })
            .collect(),
        Section::Unstaged => vec![
            confirm(
                fl!("discard-all"),
                fl!("confirm-discard", count = count),
                Command::Discard(paths.clone()),
            )
            .icon(&lucide::UNDO_2)
            .build(kit),
            index_button(fl!("stage-all"), Command::Stage(paths), busy, kit),
        ],
        Section::Staged => vec![index_button(
            fl!("unstage-all"),
            Command::Unstage(files.iter().flat_map(unstage_paths).collect()),
            busy,
            kit,
        )],
        Section::Untracked => vec![
            confirm(
                fl!("delete-all"),
                fl!("confirm-delete", count = count),
                Command::DeleteUntracked(paths.clone()),
            )
            .icon(&lucide::TRASH_2)
            .build(kit),
            index_button(fl!("stage-all"), Command::Stage(paths), busy, kit),
        ],
    };
    let source = match section {
        Section::Conflicts => FileSource::Conflicted,
        Section::Unstaged => FileSource::Unstaged,
        Section::Staged => FileSource::Staged,
        Section::Untracked => FileSource::Untracked,
    };
    let open_menu = match &state.file_action_menu {
        Some(menus::FileMenu::Conflict(path)) if source == FileSource::Conflicted => files
            .iter()
            .find(|file| &file.path == path)
            .filter(|_| tab.summary_section_open(source, files.len()))
            .map(|file| {
                let menu = menus::file_menu(
                    true,
                    menus::FileMenu::Conflict(path.clone()),
                    fl!("conflict-actions"),
                    busy,
                    kit,
                    overlays,
                    || {
                        file_actions(
                            source,
                            file,
                            tab.working.as_ref().is_some_and(|tree| tree.merge_tool),
                        )
                    },
                );
                (path.clone(), menu)
            }),
        _ => None,
    };
    file_group(
        tab,
        title,
        files,
        source,
        actions,
        layout,
        move |tab, file, kit| {
            (source == FileSource::Conflicted).then(|| {
                if let Some((_, menu)) = open_menu.as_ref().filter(|(path, _)| path == &file.path) {
                    return menu.clone();
                }
                menus::file_menu(
                    false,
                    menus::FileMenu::Conflict(file.path.clone()),
                    fl!("conflict-actions"),
                    tab.busy(),
                    kit,
                    &mut Vec::new(),
                    Vec::new,
                )
            })
        },
    )
}

fn index_button(label: String, command: Command, busy: bool, kit: &Kit) -> El {
    let glyph = if matches!(command, Command::Unstage(_)) {
        &lucide::MINUS
    } else {
        &lucide::PLUS
    };
    Button::new(label)
        .variant(ButtonVariant::Ghost)
        .icon(glyph)
        .disabled(busy)
        .on_press(move |state: &mut State| {
            if let Some(tab) = state.tab_mut().filter(|tab| !tab.busy()) {
                tab.run(command.clone());
            }
        })
        .build(kit)
}

fn resolutions() -> [(String, Resolution); 3] {
    [
        (fl!("use-ours"), Resolution::Ours),
        (fl!("use-theirs"), Resolution::Theirs),
        (fl!("mark-resolved"), Resolution::Mark),
    ]
}

fn resolution_action(files: &[FileDiff], resolution: Resolution) -> Action {
    workflow::resolve_dialog(files, resolution).map_or_else(
        || Action::Run(workflow::resolve(files, resolution)),
        Action::Dialog,
    )
}

fn run_resolution(state: &mut State, action: Action) {
    match action {
        Action::Dialog(dialog) => state.repository_dialog(dialog),
        Action::Run(command) => {
            if let Some(tab) = state.tab_mut() {
                tab.run(command);
            }
        }
        _ => {}
    }
}

fn unstage_paths(file: &FileDiff) -> impl Iterator<Item = String> {
    let original = match &file.kind {
        ChangeKind::Renamed(path) => Some(path.clone()),
        _ => None,
    };
    std::iter::once(file.path.clone()).chain(original)
}

pub(super) fn file_actions(
    source: FileSource,
    file: &FileDiff,
    merge_tool: bool,
) -> Vec<(String, Action)> {
    let paths = vec![file.path.clone()];
    match source {
        FileSource::Conflicted => {
            let mut actions: Vec<_> = resolutions()
                .into_iter()
                .map(|(label, resolution)| {
                    (
                        label,
                        resolution_action(std::slice::from_ref(file), resolution),
                    )
                })
                .collect();
            if merge_tool {
                actions.push(menus::separator());
                actions.push((
                    fl!("open-merge-tool"),
                    Action::Run(Command::MergeTool(file.path.clone())),
                ));
            }
            actions
        }
        FileSource::Unstaged if file.kind != ChangeKind::Unchanged => vec![
            (fl!("stage"), Action::Run(Command::Stage(paths.clone()))),
            menus::confirm(
                fl!("discard"),
                fl!("confirm-discard", count = 1),
                Command::Discard(paths),
            ),
        ],
        FileSource::Staged => vec![(
            fl!("unstage"),
            Action::Run(Command::Unstage(unstage_paths(file).collect())),
        )],
        FileSource::Untracked => vec![
            (fl!("stage"), Action::Run(Command::Stage(paths.clone()))),
            menus::confirm(
                fl!("delete"),
                fl!("confirm-delete", count = 1),
                Command::DeleteUntracked(paths),
            ),
        ],
        FileSource::Unstaged | FileSource::Commit(_) => Vec::new(),
    }
}

fn run_button(label: String, command: Command) -> Button {
    Button::new(label)
        .variant(ButtonVariant::Ghost)
        .on_press(move |state: &mut State| {
            if let Some(tab) = state.tab_mut() {
                tab.run(command.clone());
            }
        })
}

fn confirm(label: String, text: String, command: Command) -> Button {
    Button::new(label.clone())
        .variant(ButtonVariant::Ghost)
        .on_press(move |state: &mut State| {
            if state.tab().is_some_and(|tab| !tab.busy()) {
                state.repository_dialog(Dialog::Confirm {
                    text: text.clone(),
                    button: label.clone(),
                    danger: true,
                    command: command.clone(),
                });
            }
        })
}

fn operation(tab: &RepoTab, tree: &WorkingTree, operation: &InProgress, kit: &Kit) -> El {
    let kind = operation.operation;
    let status = workflow::operation_text(operation, tree.conflicts.len());
    let glyph = match kind {
        Operation::Merge => &lucide::GIT_MERGE,
        Operation::Rebase => &lucide::GIT_BRANCH,
        Operation::CherryPick => &lucide::GIT_COMMIT_HORIZONTAL,
        Operation::Revert => &lucide::UNDO_2,
        Operation::Bisect => &lucide::SEARCH,
        Operation::ApplyMailbox => &lucide::MAIL,
    };
    let busy = tab.busy();
    if kind == Operation::Bisect {
        let end = run_button(fl!("end-bisect"), Command::Abort(kind))
            .disabled(busy)
            .build(kit)
            .key("operation-end-bisect");
        return banner(glyph, status, [end], kit).key("operation-banner");
    }
    let message = workflow::continue_message(tab, operation);
    let ready =
        tree.conflicts.is_empty() && (message.is_some() || !workflow::commit_path(operation));
    let sequence = operation.sequence;
    let proceed = Button::new(fl!("continue"))
        .variant(if ready && !busy {
            ButtonVariant::Submit
        } else {
            ButtonVariant::Neutral
        })
        .disabled(!ready || busy)
        .on_press(move |state: &mut State| {
            if let Some(tab) = state.tab_mut() {
                tab.run(Command::Continue {
                    operation: kind,
                    sequence,
                    message: message.clone().unwrap_or_default(),
                });
            }
        })
        .build(kit)
        .key("operation-continue");
    let skip = workflow::can_skip(operation).then(|| {
        run_button(fl!("skip"), Command::Skip(kind))
            .variant(ButtonVariant::Neutral)
            .disabled(busy)
            .build(kit)
            .key("operation-skip")
    });
    let abort = confirm(fl!("abort"), fl!("confirm-abort"), Command::Abort(kind))
        .disabled(busy)
        .build(kit)
        .key("operation-abort");
    banner(
        glyph,
        status,
        [abort].into_iter().chain(skip).chain([proceed]),
        kit,
    )
    .key("operation-banner")
}
