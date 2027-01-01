use rune::{El, Icon, ScrollSpec, TextEdit, Tx, col, el, row, text, text_input};
use rune_kit::{Button, ButtonVariant, Checkbox, Dialog, Kit, ScrollBar, SegmentedControl};

use crate::design::{danger_button_kit, segmented_kit, size, space};
use crate::fl;
use crate::git::protocol::{Command, ResetMode};
use crate::lucide;
use crate::tab::{Dialog as RepoDialog, NameAction, PushTarget, RepoTab, UnsavedChoice};

use super::{GAP, State};

impl State {
    pub(super) fn repository_dialog(&mut self, dialog: RepoDialog) {
        if let Some(prior) = match &dialog {
            RepoDialog::Name { value, .. } => Some(value),
            RepoDialog::Stash { message, .. } => Some(message),
            _ => None,
        } {
            self.dialog_field = TextEdit::new(prior);
        }
        if let Some(tab) = self.tab_mut() {
            tab.dialog = Some(dialog);
        }
    }

    fn dismiss_repository_dialog(&mut self) {
        if let Some(tab) = self.tab_mut() {
            if matches!(tab.dialog, Some(RepoDialog::Unsaved { .. })) {
                tab.resolve_unsaved(UnsavedChoice::Cancel);
            } else {
                tab.dialog = None;
            }
        }
    }
}

pub(super) fn exit(root: El, state: &State, kit: &Kit) -> El {
    let discard = Button::new(fl!("discard-all-exit"))
        .variant(ButtonVariant::Submit)
        .icon(&lucide::TRASH_2)
        .on_press(|state: &mut State, tx: &mut Tx| state.finish_close(tx, false))
        .build(&danger_button_kit(kit))
        .key("close-discard");
    let save = Button::new(fl!("save-all-exit"))
        .variant(ButtonVariant::Submit)
        .icon(&lucide::FILE_CHECK)
        .on_press(|state: &mut State, tx: &mut Tx| state.finish_close(tx, true))
        .build(kit)
        .key("close-save");
    let content = unsaved_notice(state.dirty_count(), state.exit_error.as_deref(), kit);
    modal(
        root,
        Dialog::new("unsaved", fl!("unsaved-changes-title")).on_close(State::cancel_close),
        content,
        Some(actions(
            State::cancel_close,
            "close-cancel",
            [discard, save],
            kit,
        )),
        size::EXIT_DIALOG,
        kit,
    )
}

pub(super) fn render(root: El, state: &State, tab: &RepoTab, kit: &Kit) -> El {
    let Some(dialog) = &tab.dialog else {
        return root;
    };
    let (title, content, buttons) = match dialog {
        RepoDialog::Name { title, action, .. } => {
            let (label, glyph) = match action {
                NameAction::RenameBranch(_) => (fl!("rename"), &lucide::GIT_BRANCH),
                _ => (fl!("create"), &lucide::PLUS),
            };
            let press = Button::new(label)
                .icon(glyph)
                .disabled(state.dialog_field.text.trim().is_empty())
                .variant(ButtonVariant::Submit)
                .on_press(submit_name)
                .build(kit)
                .key("dialog-submit-name");
            (
                title.clone(),
                field(state, title.clone(), Some(submit_name), kit).autofocus(),
                vec![press],
            )
        }
        RepoDialog::Remote { remotes, target } => {
            let body = col().w_full().children(remotes.iter().map(|remote| {
                let cmd = match target {
                    PushTarget::Branch => Command::Push {
                        force: false,
                        set_upstream: Some(remote.clone()),
                    },
                    PushTarget::Tag(tag) => Command::PushTag {
                        tag: tag.clone(),
                        remote: Some(remote.clone()),
                    },
                };
                let label = remote.clone();
                Button::new(remote.clone())
                    .variant(ButtonVariant::Ghost)
                    .icon(&lucide::CLOUD)
                    .help(remote.clone())
                    .label_with(move |font, ink| {
                        text(label).font(font).color(ink).w_full().truncate()
                    })
                    .on_press(move |state: &mut State| run(state, cmd.clone()))
                    .build(kit)
                    .w_full()
                    .key(remote.clone())
            }));
            (fl!("choose-remote"), body, Vec::new())
        }
        RepoDialog::Autostash {
            command: cmd,
            autostash,
        } => {
            let checkbox = Checkbox::new(*autostash)
                .label(fl!("autostash"))
                .on_toggle(|state: &mut State| {
                    if let Some(RepoDialog::Autostash { autostash, .. }) =
                        state.tab_mut().and_then(|tab| tab.dialog.as_mut())
                    {
                        *autostash = !*autostash;
                    }
                })
                .build(kit)
                .key("autostash");
            let apply = command(
                fl!("continue"),
                &lucide::GIT_BRANCH,
                cmd.clone().with_autostash(*autostash),
                false,
                kit,
            )
            .key("dialog-autostash");
            (fl!("autostash-hint"), checkbox, vec![apply])
        }
        RepoDialog::Reset { id, summary, mode } => {
            let (selected, hint) = match mode {
                ResetMode::Soft => (0, fl!("reset-soft-hint")),
                ResetMode::Mixed => (1, fl!("reset-mixed-hint")),
                ResetMode::Hard => (2, fl!("reset-hard-hint")),
            };
            let choices = SegmentedControl::new(
                &[fl!("reset-soft"), fl!("reset-mixed"), fl!("reset-hard")],
                Some(selected),
            )
            .label(fl!("reset-to-here"))
            .width(None)
            .on_pick(|state: &mut State, index, _| {
                if let Some(RepoDialog::Reset { mode, .. }) =
                    state.tab_mut().and_then(|tab| tab.dialog.as_mut())
                {
                    *mode = [ResetMode::Soft, ResetMode::Mixed, ResetMode::Hard][index];
                }
            })
            .build(&segmented_kit(kit))
            .key("reset-mode");
            let hard = *mode == ResetMode::Hard;
            let mut body = col()
                .gap(GAP)
                .child(
                    row()
                        .items_center()
                        .gap(space::S)
                        .child(
                            text(id.to_hex_with_len(10).to_string())
                                .font(kit.ty.mono)
                                .color(kit.c.text_base),
                        )
                        .child(
                            text(summary.clone())
                                .min_w(0.0)
                                .font(kit.ty.ui)
                                .color(kit.c.text_base)
                                .truncate(),
                        ),
                )
                .child(choices)
                .child(text(hint).font(kit.ty.ui).color(kit.c.text_muted).wrap());
            if hard && tab.has_uncommitted_changes() {
                body = body.child(
                    text(fl!("reset-hard-warning"))
                        .color(kit.c.danger.fg)
                        .wrap(),
                );
            }
            let apply = command(
                fl!("reset"),
                &lucide::UNDO_2,
                Command::Reset {
                    to: *id,
                    mode: *mode,
                },
                hard,
                kit,
            )
            .key("dialog-reset");
            (fl!("reset-to-here"), body, vec![apply])
        }
        RepoDialog::Confirm {
            text,
            button: label,
            command: cmd,
            danger,
            ..
        } => (
            label.clone(),
            notice(text.clone(), kit),
            vec![
                command(label.clone(), command_icon(cmd), cmd.clone(), *danger, kit)
                    .key("dialog-confirm"),
            ],
        ),
        RepoDialog::Stash {
            include_untracked, ..
        } => {
            let checkbox = Checkbox::new(*include_untracked)
                .label(fl!("stash-untracked"))
                .on_toggle(|state: &mut State| {
                    if let Some(RepoDialog::Stash {
                        include_untracked, ..
                    }) = state.tab_mut().and_then(|tab| tab.dialog.as_mut())
                    {
                        *include_untracked = !*include_untracked;
                    }
                })
                .build(kit);
            let submit = Button::new(fl!("stash-push"))
                .variant(ButtonVariant::Submit)
                .icon(&lucide::ARCHIVE)
                .on_press(submit_stash)
                .build(kit)
                .key("dialog-stash");
            (
                fl!("stash-push"),
                col()
                    .gap(GAP)
                    .child(field(state, fl!("stash-message"), Some(submit_stash), kit).autofocus())
                    .child(checkbox),
                vec![submit],
            )
        }
        RepoDialog::Unsaved { paths, error } => {
            let discard = Button::new(fl!("discard"))
                .variant(ButtonVariant::Submit)
                .icon(&lucide::TRASH_2)
                .on_press(|state: &mut State| resolve_unsaved(state, UnsavedChoice::Discard))
                .build(&danger_button_kit(kit))
                .key("unsaved-discard");
            let save = Button::new(fl!("save"))
                .variant(ButtonVariant::Submit)
                .icon(&lucide::FILE_CHECK)
                .on_press(|state: &mut State| resolve_unsaved(state, UnsavedChoice::Save))
                .build(kit)
                .key("unsaved-save");
            (
                fl!("unsaved-changes-title"),
                unsaved_notice(paths.len(), error.as_deref(), kit),
                vec![discard, save],
            )
        }
        RepoDialog::Reload { path } => {
            let path = path.clone();
            let reload = Button::new(fl!("reload"))
                .variant(ButtonVariant::Submit)
                .icon(&lucide::REFRESH_CW)
                .on_press(move |state: &mut State| {
                    if let Some(tab) = state.tab_mut() {
                        tab.dialog = None;
                        if let Err(error) = tab.reload_file(&path) {
                            tab.error = Some(error);
                        }
                    }
                })
                .build(&danger_button_kit(kit))
                .key("dialog-reload");
            (
                fl!("file-changed-on-disk"),
                notice(fl!("confirm-reload"), kit),
                vec![reload],
            )
        }
    };
    modal(
        root,
        Dialog::new("repository", title).on_close(State::dismiss_repository_dialog),
        content,
        Some(actions(
            State::dismiss_repository_dialog,
            "dialog-cancel",
            buttons,
            kit,
        )),
        size::DIALOG,
        kit,
    )
}

pub(super) fn modal(
    root: El,
    dialog: Dialog,
    content: El,
    actions: Option<El>,
    content_width: f32,
    kit: &Kit,
) -> El {
    let mut layer = Vec::new();
    dialog
        .open(true)
        .fit()
        .width(content_width + 2.0 * space::XL)
        .close_button(false)
        .child(
            col()
                .shrink()
                .min_h(0.0)
                .child(
                    col()
                        .w_full()
                        .shrink()
                        .min_h(0.0)
                        .scroll(ScrollSpec {
                            stick_bottom: false,
                        })
                        .key("dialog-content")
                        .child(content.w_full().px(space::XL).pb(space::XL))
                        .scroll_bar(kit),
                )
                .children(actions),
        )
        .build(kit, &mut layer);
    root.children(layer)
}

pub(super) fn palette_modal(
    root: El,
    label: String,
    content: El,
    close: fn(&mut State),
    kit: &Kit,
) -> El {
    let panel = kit.elevate(
        col()
            .key("command-palette")
            .role("dialog")
            .label(label)
            .w_full()
            .max_w(size::PALETTE + 2.0 * space::XL)
            .shrink()
            .min_h(0.0)
            .radius(kit.radius.lg)
            .fill(kit.c.layer_01)
            .padding(space::XL)
            .child(content)
            .token_motion(kit.motion.overlay)
            .modal(true, close),
        &kit.elevation.overlay,
    );
    root.child(
        el().key("palette-scrim")
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .fill(kit.c.scrim)
            .token_motion(kit.motion.overlay)
            .a11y_hidden(),
    )
    .child(
        col()
            .key("palette-layer")
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .padding(space::XL)
            .center()
            .child(panel),
    )
}

pub(super) fn actions(
    cancel: impl Fn(&mut State) + 'static,
    cancel_key: &str,
    buttons: impl IntoIterator<Item = El>,
    kit: &Kit,
) -> El {
    row()
        .key("dialog-actions")
        .w_full()
        .px(space::XL)
        .py(space::L)
        .border_sides([size::DIVIDER, 0.0, 0.0, 0.0], kit.c.border_weak)
        .justify_end()
        .flex_wrap()
        .gap(space::M)
        .child(
            Button::new(fl!("cancel"))
                .variant(ButtonVariant::Ghost)
                .on_press(cancel)
                .build(kit)
                .key(cancel_key),
        )
        .children(buttons)
}

fn unsaved_notice(count: usize, error: Option<&str>, kit: &Kit) -> El {
    col()
        .gap(GAP)
        .child(notice(fl!("unsaved-changes", count = count), kit))
        .children(error.map(|error| {
            text(error)
                .font(kit.ty.ui)
                .color(kit.c.danger.fg)
                .wrap_anywhere()
        }))
}

fn notice(label: String, kit: &Kit) -> El {
    text(label)
        .font(kit.ty.ui)
        .color(kit.c.text_base)
        .wrap_anywhere()
}

fn field(state: &State, label: String, submit: Option<fn(&mut State)>, kit: &Kit) -> El {
    input(&state.dialog_field, label, kit)
        .key("dialog-field")
        .on_edit(|state: &mut State| &mut state.dialog_field)
        .on_submit(move |state: &mut State, _| {
            if let Some(submit) = submit {
                submit(state);
            }
        })
}

pub(super) fn input(edit: &TextEdit, label: String, kit: &Kit) -> El {
    text_input(edit, kit.ty.ui)
        .single_line()
        .w_full()
        .h(size::CONTROL)
        .px(space::M)
        .py(space::S)
        .radius(kit.radius.sm)
        .border(size::DIVIDER, kit.c.border_strong)
        .fill(kit.c.bg_base)
        .color(kit.c.text_base)
        .caret(kit.c.text_base, kit.selection())
        .label(label.clone())
        .placeholder(label, kit.c.text_muted)
        .focus_visible_within_ring(size::DIVIDER, 0.0, kit.c.border_focus)
}

fn command(label: String, glyph: &'static Icon, cmd: Command, danger: bool, kit: &Kit) -> El {
    let button = Button::new(label)
        .variant(ButtonVariant::Submit)
        .icon(glyph)
        .on_press(move |state: &mut State| run(state, cmd.clone()));
    if danger {
        button.build(&danger_button_kit(kit))
    } else {
        button.build(kit)
    }
}

fn command_icon(command: &Command) -> &'static Icon {
    match command {
        Command::Discard(_) => &lucide::UNDO_2,
        Command::Abort(_) => &lucide::X,
        Command::Push { .. } => &lucide::ARROW_UP_FROM_LINE,
        Command::Resolve { .. } => &lucide::CIRCLE_ALERT,
        _ => &lucide::TRASH_2,
    }
}

fn run(state: &mut State, command: Command) {
    if let Some(tab) = state.tab_mut() {
        tab.dialog = None;
        tab.run(command);
    }
}

fn resolve_unsaved(state: &mut State, choice: UnsavedChoice) {
    if let Some(tab) = state.tab_mut() {
        tab.resolve_unsaved(choice);
    }
}

fn submit_name(state: &mut State) {
    let name = state.dialog_field.text.trim().to_owned();
    if name.is_empty() {
        return;
    }
    let Some(RepoDialog::Name { action, .. }) = state.tab().and_then(|tab| tab.dialog.as_ref())
    else {
        return;
    };
    let command = match action {
        NameAction::CreateBranch(at) => Command::CreateBranch { name, at: *at },
        NameAction::CreateTag(at) => Command::CreateTag { name, at: *at },
        NameAction::RenameBranch(from) => Command::RenameBranch {
            from: from.clone(),
            to: name,
        },
    };
    run(state, command);
}

fn submit_stash(state: &mut State) {
    let message = state.dialog_field.text.trim();
    let Some(RepoDialog::Stash {
        include_untracked, ..
    }) = state.tab().and_then(|tab| tab.dialog.as_ref())
    else {
        return;
    };
    run(
        state,
        Command::StashPush {
            message: (!message.is_empty()).then(|| message.to_owned()),
            include_untracked: *include_untracked,
        },
    );
}
