use std::rc::Rc;

use rune::{El, PointerPress, Tx, el};
use rune_kit::{Kit, Menu, MenuItem, Placement, context_menu};

use crate::design::size;
use crate::fl;
use crate::git::protocol::{Command, FileSource};
use crate::tab::{Dialog, RepoTab, Selection};

use super::{State, active_file, icon_button, lucide};

#[derive(Clone)]
pub(super) enum Action {
    Run(Command),
    Integrate(Command),
    Dialog(Dialog),
    PushTag(String),
    Copy(String),
    PatchHunk(usize),
    Separator,
}

type Entries = Vec<(String, Action)>;

#[derive(Clone, PartialEq, Eq)]
pub(super) enum FileMenu {
    Full(FileSource, String),
    Conflict(String),
}

impl FileMenu {
    pub(super) fn is_open(&self, state: &State) -> bool {
        state.file_action_menu.as_ref() == Some(self)
    }

    pub(super) fn visible(&self, tab: &RepoTab) -> bool {
        match self {
            Self::Full(source, path) => active_file(tab).is_some_and(|file| {
                &file.path == path
                    && file.source == *source
                    && file.diff.is_some()
                    && (*source == FileSource::Conflicted
                        || super::diff::patch_hunks(tab, file).is_some())
            }),
            Self::Conflict(path) => {
                tab.active_file.is_none()
                    && tab.selection == Selection::Working
                    && tab.working.as_ref().is_some_and(|tree| {
                        tab.summary_section_open(FileSource::Conflicted, tree.conflicts.len())
                            && tree.conflicts.iter().any(|file| &file.path == path)
                    })
            }
        }
    }
}

pub(super) fn file_menu(
    open: bool,
    target: FileMenu,
    label: String,
    disabled: bool,
    kit: &Kit,
    overlays: &mut Vec<El>,
    entries: impl FnOnce() -> Entries,
) -> El {
    let (key, trigger_key) = match &target {
        FileMenu::Full(..) => ("full-file-action-menu".into(), "full-file-actions".into()),
        FileMenu::Conflict(path) => (
            format!("summary-conflict-menu:{path}"),
            format!("summary-conflict-actions:{path}"),
        ),
    };
    let trigger_target = target.clone();
    let trigger = icon_button(&lucide::ELLIPSIS_VERTICAL, label)
        .expanded(open)
        .disabled(disabled)
        .on_press(move |state: &mut State| {
            state.file_action_menu = (state.file_action_menu.as_ref() != Some(&trigger_target))
                .then(|| trigger_target.clone());
        })
        .build(kit)
        .key(trigger_key);
    let close_target = target.clone();
    let mut menu = Menu::new(key)
        .trigger(trigger)
        .open(open)
        .min_width(size::MENU)
        .placement(Placement::BottomEnd)
        .on_close(move |state: &mut State| {
            if state.file_action_menu.as_ref() == Some(&close_target) {
                state.file_action_menu = None;
            }
        });
    if open {
        for (index, (label, action)) in entries().into_iter().enumerate() {
            if matches!(action, Action::Separator) {
                menu = menu.separator();
                continue;
            }
            let target = target.clone();
            menu = menu.item(
                MenuItem::new(label)
                    .key(format!("file-menu-{index}"))
                    .on_select_tx(move |state: &mut State, tx| {
                        if state.file_action_menu.as_ref() == Some(&target) {
                            state.file_action_menu = None;
                            if state
                                .tab()
                                .is_some_and(|tab| !tab.busy() && target.visible(tab))
                            {
                                execute(state, tx, action.clone());
                            }
                        }
                    }),
            );
        }
    }
    if open {
        menu.build(&crate::design::popup_kit(kit), overlays)
    } else {
        menu.build(kit, overlays)
    }
}

type ResolveEntries = dyn Fn(&State) -> Entries;

pub(super) struct Open {
    point: PointerPress,
    resolve: Rc<ResolveEntries>,
}

pub(super) fn on_context(element: El, entries: impl Fn(&State) -> Entries + Clone + 'static) -> El {
    element.on_secondary_press(move |state: &mut State, point, _| {
        if !entries(state).is_empty() {
            state.menu = Some(Open {
                point,
                resolve: Rc::new(entries.clone()),
            });
        }
    })
}

pub(super) fn close_stale_context(state: &mut State) {
    if state
        .menu
        .as_ref()
        .is_some_and(|open| (open.resolve)(state).is_empty())
    {
        state.menu = None;
    }
}

pub(super) fn render(root: El, state: &State, kit: &Kit) -> El {
    let Some(open) = &state.menu else {
        return root;
    };
    let mut layer = Vec::new();
    let mut menu = context_menu("repository-menu", el().a11y_hidden(), Some(open.point))
        .min_width(size::MENU)
        .on_close(|state: &mut State| state.menu = None);
    for (label, action) in (open.resolve)(state) {
        if matches!(action, Action::Separator) {
            menu = menu.separator();
            continue;
        }
        let resolve = open.resolve.clone();
        let key = format!("action:{label}");
        menu = menu.item(MenuItem::new(label.clone()).key(key).on_select_tx(
            move |state: &mut State, tx| {
                if state
                    .menu
                    .as_ref()
                    .is_none_or(|open| !Rc::ptr_eq(&open.resolve, &resolve))
                {
                    return;
                }
                state.menu = None;
                if let Some((_, action)) =
                    resolve(state).into_iter().find(|(name, _)| *name == label)
                {
                    execute(state, tx, action);
                }
            },
        ));
    }
    let anchor = menu.build(&crate::design::popup_kit(kit), &mut layer);
    root.child(anchor).children(layer)
}

pub(super) fn execute(state: &mut State, tx: &mut Tx, action: Action) {
    match action {
        Action::Copy(value) => tx.copy(value),
        Action::Dialog(dialog) => state.repository_dialog(dialog),
        Action::PatchHunk(index) => super::diff::apply_hunk(state, index),
        action => {
            if let Some(tab) = state.tab_mut() {
                match action {
                    Action::Run(command) => tab.run(command),
                    Action::Integrate(command) => tab.integrate(command),
                    Action::PushTag(tag) => tab.push_tag(&tag),
                    Action::Copy(_)
                    | Action::Dialog(_)
                    | Action::PatchHunk(_)
                    | Action::Separator => {}
                }
            }
        }
    }
}

pub(super) fn separator() -> (String, Action) {
    (String::new(), Action::Separator)
}

pub(super) fn confirm(label: String, text: String, command: Command) -> (String, Action) {
    (
        label.clone(),
        Action::Dialog(Dialog::Confirm {
            text,
            button: label,
            danger: true,
            command,
        }),
    )
}

pub(super) fn integration(target: &str) -> [(String, Action); 3] {
    let merge = |no_ff| {
        Action::Integrate(Command::Merge {
            target: target.to_owned(),
            no_ff,
            autostash: false,
        })
    };
    [
        (fl!("merge-into-current"), merge(false)),
        (fl!("merge-no-fast-forward"), merge(true)),
        (
            fl!("rebase-onto"),
            Action::Integrate(Command::Rebase {
                target: target.to_owned(),
                autostash: false,
            }),
        ),
    ]
}
