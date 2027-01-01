use std::path::{Component, Path, PathBuf};

use rune::{El, Key, ScrollSpec, TextEdit, Tx, col, icon, row, text};
use rune_kit::{
    Button, ButtonVariant, Dialog, Kit, Loader, Menu, MenuItem, Placement, Popover, PopoverMetrics,
    ScrollBar,
};

use crate::design::{size, space};
use crate::fl;
use crate::git::cli;
use crate::git::protocol::{Command, GitError, PullMode, Recovery};
use crate::git::worker::Job;
use crate::i18n;
use crate::model::{Head, RefKind};
use crate::settings::Theme;
use crate::tab::{Dialog as RepoDialog, RepoTab};

use super::chrome::{choice, choice_group, divergence};
use super::{GAP, Page, State, button, dialogs, icon_button, lucide};

#[derive(Clone, Copy)]
pub(super) enum Panel {
    Palette,
    Settings,
    Clone,
    Stash,
}

#[derive(Default)]
pub(super) struct CloneForm {
    url: TextEdit,
    name: TextEdit,
    parent: Option<PathBuf>,
    name_edited: bool,
}

pub(super) struct JobPage {
    pub title: String,
    pub hint: String,
    path: PathBuf,
    job: Option<Job<()>>,
    error: Option<GitError>,
}

#[derive(Clone)]
enum Action {
    Open,
    Clone,
    Init,
    Refresh,
    ToggleSidebar,
    Pull,
    Push,
    Settings,
    Stash,
    StashForm,
    Run(Command),
    Language(&'static str),
}

impl State {
    fn dismiss_tool_dialog(&mut self) {
        self.tool_dialog = None;
    }

    pub(super) fn show_palette(&mut self) {
        self.tool_dialog = Some(Panel::Palette);
        self.palette = TextEdit::default();
        self.palette_selection = 0;
    }

    fn start_job(&mut self, path: PathBuf, url: Option<String>, replace: bool) {
        let Some(wake) = self.wake.clone() else {
            return;
        };
        let path = std::path::absolute(&path).unwrap_or(path);
        if let Some(index) = self.tabs.iter().position(
            |page| matches!(page, Page::Job(job) if job.path == path && job.job.is_some()),
        ) {
            self.tool_dialog = None;
            self.activate(index);
            return;
        }
        let name = path
            .file_name()
            .map_or_else(|| path.to_string_lossy(), |name| name.to_string_lossy());
        let title = if url.is_some() {
            fl!("cloning", name = name.as_ref())
        } else {
            fl!("initializing", name = name.as_ref())
        };
        let hint = url.clone().unwrap_or_else(|| path.display().to_string());
        let target = path.clone();
        let job = Job::spawn(wake, move || match url {
            Some(url) => cli::clone(&url, &target),
            None => cli::init(&target),
        });
        let page = Page::Job(JobPage {
            title,
            hint,
            path,
            job: Some(job),
            error: None,
        });
        self.tool_dialog = None;
        if replace {
            let index = self.settings.active;
            self.tabs[index] = page;
            self.activate(index);
        } else {
            self.open_page(page);
        }
    }

    pub(super) fn init_here(&mut self) {
        if let Some(path) = self.tab().map(|tab| tab.path.clone()) {
            self.start_job(path, None, true);
        }
    }

    pub(super) fn poll_job(&mut self) -> bool {
        let Some(wake) = self.wake.clone() else {
            return false;
        };
        let mut changed = false;
        for index in 0..self.tabs.len() {
            let Page::Job(job) = &mut self.tabs[index] else {
                continue;
            };
            let Some(result) = job.job.as_ref().and_then(Job::poll) else {
                continue;
            };
            changed = true;
            match result {
                Ok(()) => {
                    let path = job.path.clone();
                    self.tabs[index] = self.repository_page(wake.clone(), path.clone());
                    self.remember(path);
                    if index == self.settings.active {
                        self.activate(index);
                    }
                }
                Err(error) => {
                    job.job = None;
                    job.error = Some(error);
                }
            }
        }
        changed
    }

    fn apply_tool(&mut self, action: Action, tx: &mut Tx) {
        self.tool_dialog = None;
        match action {
            Action::Open => self.pick_repository(tx),
            Action::Clone => {
                self.clone_form = CloneForm::default();
                self.tool_dialog = Some(Panel::Clone);
            }
            Action::Init => {
                Self::pick_folder(tx, fl!("new-repository"), |state, path| {
                    state.start_job(path, None, false)
                });
            }
            Action::Refresh => self.refresh_repository(),
            Action::ToggleSidebar => self.settings.sidebar = !self.settings.sidebar,
            Action::Settings => self.tool_dialog = Some(Panel::Settings),
            Action::Stash => self.tool_dialog = Some(Panel::Stash),
            Action::StashForm => self.repository_dialog(RepoDialog::Stash {
                message: String::new(),
                include_untracked: true,
            }),
            Action::Pull => {
                if let Some(tab) = self.tab_mut() {
                    tab.pull();
                }
            }
            Action::Push => {
                if let Some(tab) = self.tab_mut() {
                    tab.push();
                }
            }
            Action::Run(command) => {
                if let Some(tab) = self.tab_mut() {
                    tab.run(command);
                }
            }
            Action::Language(language) => {
                self.settings.language = Some(language.to_owned());
                i18n::set(language);
                self.files.invalidate();
            }
        }
    }
}

fn tool_button(label: String, action: Action, kit: &Kit) -> El {
    Button::new(label)
        .variant(ButtonVariant::Ghost)
        .on_press(move |state: &mut State, tx: &mut Tx| state.apply_tool(action.clone(), tx))
        .build(kit)
}

pub(super) fn welcome_actions(kit: &Kit) -> El {
    col()
        .items_center()
        .gap(space::M)
        .child(
            Button::new(fl!("open-repository"))
                .variant(ButtonVariant::Submit)
                .icon(&lucide::FOLDER_OPEN)
                .on_press(State::pick_repository)
                .build(kit)
                .w(size::PAGE_ACTION)
                .key("open-repository"),
        )
        .child(
            col().gap(space::S).children(
                [
                    ("clone-repository", fl!("clone-repository"), Action::Clone),
                    ("new-repository", fl!("new-repository"), Action::Init),
                ]
                .into_iter()
                .map(|(key, label, action)| {
                    Button::new(label)
                        .on_press(move |state: &mut State, tx: &mut Tx| {
                            state.apply_tool(action.clone(), tx)
                        })
                        .build(kit)
                        .w(size::PAGE_ACTION)
                        .key(key)
                }),
            ),
        )
}

pub(super) fn toolbar(state: &State, tabs: El, kit: &Kit, overlays: &mut Vec<El>) -> El {
    let mut bar = row()
        .key("main-toolbar")
        .w_full()
        .h(size::TOP_BAR)
        .items_center()
        .gap(space::M)
        .px(space::M)
        .child(
            icon_button(
                &lucide::PANEL_LEFT,
                if state.settings.sidebar {
                    fl!("hide-sidebar")
                } else {
                    fl!("show-sidebar")
                },
            )
            .on_press(|state: &mut State, tx: &mut Tx| state.apply_tool(Action::ToggleSidebar, tx))
            .build(kit)
            .key("toggle-sidebar")
            .mr(space::S),
        )
        .child(tabs);
    if let Some(tab) = state.tab().filter(|tab| !tab.unavailable()) {
        if let Some(head) = head_button(tab, kit) {
            bar = bar.child(head.mr(space::M));
        }
        let busy = tab.busy();
        if busy {
            bar = bar.child(
                Loader::new()
                    .size(size::GLYPH)
                    .build(kit)
                    .label(fl!("loading")),
            );
        }
        let mut sync = row().items_center().gap(space::S);
        for (glyph, label, action, key) in [
            (
                &lucide::REFRESH_CW,
                fl!("fetch"),
                Action::Run(Command::Fetch),
                "fetch",
            ),
            (
                &lucide::ARROW_DOWN_TO_LINE,
                fl!("pull"),
                Action::Pull,
                "pull",
            ),
            (
                &lucide::ARROW_UP_FROM_LINE,
                fl!("push"),
                Action::Push,
                "push",
            ),
        ] {
            sync = sync.child(
                icon_button(glyph, label)
                    .disabled(busy)
                    .on_press(move |state: &mut State, tx: &mut Tx| {
                        state.apply_tool(action.clone(), tx)
                    })
                    .build(kit)
                    .key(key),
            );
        }
        bar = bar
            .child(sync)
            .child(stash_menu(state, busy, kit, overlays).mx(space::S));
    }
    let settings_open = matches!(state.tool_dialog, Some(Panel::Settings));
    let settings_button = icon_button(&lucide::SETTINGS, fl!("settings"))
        .expanded(settings_open)
        .on_press(|state: &mut State, tx: &mut Tx| state.apply_tool(Action::Settings, tx))
        .build(kit)
        .key("settings");
    let mut popup = Popover::new("settings-popover")
        .open(settings_open)
        .label(fl!("settings"))
        .placement(Placement::BottomEnd)
        .padding(space::S)
        .trigger(settings_button)
        .on_close(State::dismiss_tool_dialog);
    if settings_open {
        popup = popup.child(settings(state, kit));
    }
    let mut popup_kit = crate::design::popup_kit(kit);
    popup_kit.metrics.popover = Some(PopoverMetrics {
        min_width: 0.0,
        ..PopoverMetrics::kit(&popup_kit)
    });
    bar.child(popup.build(&popup_kit, overlays))
}

fn head_button(tab: &RepoTab, kit: &Kit) -> Option<El> {
    let history = tab.history.as_ref()?;
    let (glyph, name, id, upstream) = match &history.head {
        Head::Branch(name) => {
            let reference = history.local(name)?;
            (
                &lucide::GIT_BRANCH,
                name.clone(),
                reference.target,
                reference.upstream.as_ref(),
            )
        }
        Head::Detached(id) => (
            &lucide::GIT_COMMIT_HORIZONTAL,
            id.to_hex_with_len(8).to_string(),
            *id,
            None,
        ),
        Head::Unborn => return None,
    };
    let font = kit.ty.ui;
    let mut head = row().items_center().gap(space::M);
    if let Some(counts) = upstream.and_then(|upstream| divergence(upstream, kit)) {
        head = head.child(counts);
    }
    Some(
        head.child(
            Button::new(name.clone())
                .variant(ButtonVariant::Ghost)
                .icon(glyph)
                .help(name.clone())
                .label_with(move |_, ink| text(name).font(font).color(ink).truncate())
                .on_press(move |state: &mut State| {
                    if let Some(tab) = state.tab_mut() {
                        tab.reveal(id);
                    }
                })
                .build(kit)
                .key("head-branch")
                .gap(space::S)
                .max_w(size::BRANCH_MAX),
        ),
    )
}

fn stash_menu(state: &State, busy: bool, kit: &Kit, overlays: &mut Vec<El>) -> El {
    let open = matches!(state.tool_dialog, Some(Panel::Stash));
    let trigger = icon_button(&lucide::ARCHIVE, fl!("stash"))
        .disabled(busy)
        .expanded(open)
        .on_press(|state: &mut State, tx: &mut Tx| state.apply_tool(Action::Stash, tx))
        .build(kit)
        .key("stash");
    let mut menu = Menu::new("stash-menu")
        .trigger(trigger)
        .open(open)
        .min_width(size::MENU)
        .placement(Placement::BottomEnd)
        .on_close(State::dismiss_tool_dialog);
    for (label, key, action) in [
        (
            fl!("stash-push"),
            "stash-push-quick",
            Action::Run(Command::StashPush {
                message: None,
                include_untracked: true,
            }),
        ),
        (
            fl!("stash-push-custom"),
            "stash-push-custom",
            Action::StashForm,
        ),
        (
            fl!("stash-pop"),
            "stash-pop",
            Action::Run(Command::StashPop),
        ),
    ] {
        menu = menu.item(MenuItem::new(label).key(key).on_select_tx(
            move |state: &mut State, tx| {
                state.apply_tool(action.clone(), tx);
            },
        ));
    }
    menu.build(&crate::design::popup_kit(kit), overlays)
}

pub(super) fn job_view(job: &JobPage, kit: &Kit) -> El {
    let gap = if job.error.is_some() {
        space::XL
    } else {
        space::M
    };
    let mut body = col().w_full().items_center().gap(gap).key("job-page");
    if job.job.is_some() {
        body = body.child(
            Loader::new()
                .size(size::GLYPH)
                .build(kit)
                .label(job.title.clone()),
        );
    }
    body = body.child(
        text(job.title.clone())
            .font(kit.ty.ui_medium)
            .color(kit.c.text_muted)
            .wrap(),
    );
    if let Some(error) = &job.error {
        body.child(
            text(error.message.clone())
                .key("job-error")
                .font(kit.ty.ui)
                .color(kit.c.danger.fg)
                .wrap_anywhere()
                .selectable(true),
        )
        .child(
            Button::new(fl!("dismiss"))
                .on_press(|state: &mut State| {
                    if let Some(Page::Job(job)) = state.tabs.get_mut(state.settings.active) {
                        job.error = None;
                    }
                })
                .build(kit)
                .key("dismiss-job"),
        )
    } else {
        body.child(
            text(job.hint.clone())
                .font(kit.ty.small)
                .color(kit.c.text_muted)
                .truncate()
                .help(job.hint.clone()),
        )
    }
}

pub(super) fn render(root: El, state: &State, kit: &Kit) -> El {
    let Some(panel) = state.tool_dialog else {
        return root;
    };
    match panel {
        Panel::Palette => dialogs::palette_modal(
            root,
            fl!("type-command"),
            palette(state, kit),
            State::dismiss_tool_dialog,
            kit,
        ),
        Panel::Clone => {
            let (form, submit) = clone_form(state, kit);
            let actions =
                dialogs::actions(State::dismiss_tool_dialog, "clone-cancel", [submit], kit);
            dialogs::modal(
                root,
                Dialog::new("tools", fl!("clone-title")).on_close(State::dismiss_tool_dialog),
                form,
                Some(actions),
                size::DIALOG,
                kit,
            )
        }
        Panel::Settings | Panel::Stash => root,
    }
}

fn palette_entries(state: &State) -> Vec<(String, Action)> {
    let mut items = vec![
        (fl!("open-repository"), Action::Open),
        (fl!("clone-repository"), Action::Clone),
        (fl!("new-repository"), Action::Init),
        (fl!("toggle-sidebar"), Action::ToggleSidebar),
    ];
    if let Some(tab) = state.tab() {
        items.push((fl!("refresh"), Action::Refresh));
        if !tab.not_repo && !tab.busy() {
            items.extend([
                (fl!("fetch"), Action::Run(Command::Fetch)),
                (fl!("pull"), Action::Pull),
                (fl!("push"), Action::Push),
                (
                    fl!("stash-push"),
                    Action::Run(Command::StashPush {
                        message: None,
                        include_untracked: true,
                    }),
                ),
                (fl!("stash-pop"), Action::Run(Command::StashPop)),
            ]);
        }
        if !tab.not_repo
            && let Some(history) = &tab.history
            && !tab.busy()
        {
            for reference in history
                .refs
                .iter()
                .filter(|reference| reference.kind == RefKind::Local)
            {
                items.push((
                    format!("{}: {}", fl!("checkout"), reference.name),
                    Action::Run(Command::Checkout(reference.name.clone())),
                ));
            }
        }
    }
    for (locale, name) in i18n::LANGUAGES {
        items.push((
            format!("{}: {name}", fl!("language")),
            Action::Language(locale),
        ));
    }
    items.push((fl!("settings"), Action::Settings));
    if state.tab().is_some_and(|tab| !tab.not_repo && !tab.busy()) {
        items.push((fl!("stash"), Action::Stash));
    }
    let query = state.palette.text.to_lowercase();
    items.retain(|(label, _)| label.to_lowercase().contains(&query));
    items
}

fn palette(state: &State, kit: &Kit) -> El {
    let search = dialogs::input(&state.palette, fl!("type-command"), kit)
        .key("palette-search")
        .autofocus()
        .on_edit(|state: &mut State| &mut state.palette)
        .on_input_change(|state: &mut State, tx| {
            let count = palette_entries(state).len();
            state.palette_selection = state.palette_selection.min(count.saturating_sub(1));
            if count > 0 {
                tx.scroll_into_view(format!("palette-{}", state.palette_selection));
            }
        })
        .on_input_key(|state: &mut State, key, tx| {
            if key.mods != Default::default()
                || !matches!(key.key, Key::Down | Key::Up | Key::Enter)
            {
                return false;
            }
            let items = palette_entries(state);
            let last = items.len().saturating_sub(1);
            state.palette_selection = state.palette_selection.min(last);
            match key.key {
                Key::Down => {
                    state.palette_selection = (state.palette_selection + 1).min(last);
                }
                Key::Up => {
                    state.palette_selection = state.palette_selection.saturating_sub(1);
                }
                Key::Enter => {
                    if let Some((_, action)) = items.get(state.palette_selection).cloned() {
                        state.apply_tool(action, tx);
                    }
                    return true;
                }
                _ => return false,
            }
            if !items.is_empty() {
                tx.scroll_into_view(format!("palette-{}", state.palette_selection));
            }
            true
        });
    let entries = palette_entries(state);
    let body = col()
        .w_full()
        .shrink()
        .min_h(0.0)
        .gap(space::S)
        .on_key_preview(|state: &mut State, key, tx| {
            if !key.is_command('p') {
                return false;
            }
            state.show_palette();
            tx.focus_when_shown("palette-search", true);
            tx.scroll_into_view("palette-0");
            true
        })
        .child(search);
    if entries.is_empty() {
        return body;
    }
    let list_height = (entries.len() as f32 * size::CONTROL).min(size::PALETTE_LIST);
    let selected = state.palette_selection.min(entries.len() - 1);
    let list = col().children(
        entries
            .into_iter()
            .enumerate()
            .map(|(index, (label, action))| {
                Button::new(label.clone())
                    .variant(ButtonVariant::Ghost)
                    .pressed(index == selected)
                    .label_with(move |font, ink| {
                        text(label).font(font).color(ink).w_full().truncate()
                    })
                    .on_press(move |state: &mut State, tx: &mut Tx| {
                        state.apply_tool(action.clone(), tx)
                    })
                    .build(kit)
                    .key(format!("palette-{index}"))
            }),
    );
    body.child(
        col()
            .key("palette-results")
            .h(list_height)
            .shrink()
            .min_h(0.0)
            .w_full()
            .scroll(ScrollSpec {
                stick_bottom: false,
            })
            .child(list)
            .scroll_bar(kit),
    )
}

fn settings(state: &State, kit: &Kit) -> El {
    let mut themes = choice_group(fl!("theme")).w_full().equal_columns(3);
    for (theme, glyph, label, key) in [
        (
            Theme::System,
            &lucide::MONITOR,
            fl!("theme-system"),
            "theme-system",
        ),
        (
            Theme::Light,
            &lucide::SUN,
            fl!("theme-light"),
            "theme-light",
        ),
        (Theme::Dark, &lucide::MOON, fl!("theme-dark"), "theme-dark"),
    ] {
        let selected = state.settings.theme == theme;
        themes = themes.child(choice(
            icon_button(glyph, label)
                .pressed(selected)
                .on_press(move |state: &mut State, tx: &mut Tx| {
                    state.settings.theme = theme;
                    tx.set_color_scheme(super::color_scheme(theme));
                })
                .build(kit)
                .w_full()
                .key(key),
            selected,
        ));
    }
    let current = i18n::current();
    let languages = choice_group(fl!("language"))
        .equal_columns(i18n::LANGUAGES.len())
        .children(i18n::LANGUAGES.into_iter().map(|(language, name)| {
            let selected = current == language;
            choice(
                Button::new(name)
                    .variant(ButtonVariant::Ghost)
                    .pressed(selected)
                    .on_press(move |state: &mut State, tx: &mut Tx| {
                        state.apply_tool(Action::Language(language), tx);
                        state.tool_dialog = Some(Panel::Settings);
                    })
                    .build(kit)
                    .w_full()
                    .key(format!("language-{language}")),
                selected,
            )
        }));
    let heading = |label| {
        row()
            .h(size::CONTROL)
            .items_center()
            .px(space::M)
            .child(text(label).font(kit.ty.ui_medium).color(kit.c.text_muted))
    };
    col()
        .child(heading(fl!("theme")))
        .child(themes)
        .child(
            col()
                .w_full()
                .h(size::DIVIDER)
                .my((space::M - size::DIVIDER) * 0.5)
                .fill(kit.c.border_weak)
                .a11y_hidden(),
        )
        .child(heading(fl!("language")))
        .child(languages)
}

impl CloneForm {
    fn target(&self) -> Option<PathBuf> {
        let name = Path::new(self.name.text.trim());
        let mut components = name.components();
        if !matches!(components.next(), Some(Component::Normal(_))) || components.next().is_some() {
            return None;
        }
        self.parent.as_ref().map(|parent| parent.join(name))
    }
}

fn clone_form(state: &State, kit: &Kit) -> (El, El) {
    let form = &state.clone_form;
    let target = form.target();
    let problem = if form.url.text.trim().is_empty() {
        Some(fl!("clone-url-required"))
    } else if target
        .as_deref()
        .is_some_and(crate::worktree::exists_non_empty)
    {
        Some(fl!("clone-target-exists"))
    } else {
        None
    };
    let url = dialogs::input(&form.url, fl!("clone-url"), kit)
        .key("clone-url")
        .autofocus()
        .on_edit(|state: &mut State| &mut state.clone_form.url)
        .on_input_change(|state: &mut State, _| {
            if !state.clone_form.name_edited {
                let name = crate::worktree::url_name(&state.clone_form.url.text);
                state.clone_form.name = TextEdit::new(name);
            }
        });
    let name = dialogs::input(&form.name, fl!("clone-name"), kit)
        .key("clone-name")
        .on_edit(|state: &mut State| &mut state.clone_form.name)
        .on_input_change(|state: &mut State, _| state.clone_form.name_edited = true);
    let choose = Button::new(fl!("choose-folder"))
        .icon(&lucide::FOLDER_OPEN)
        .on_press(|_: &mut State, tx: &mut Tx| {
            State::pick_folder(tx, fl!("choose-folder"), |state, path| {
                if matches!(state.tool_dialog, Some(Panel::Clone)) {
                    state.clone_form.parent = Some(path);
                }
            });
        })
        .build(kit)
        .key("clone-parent");
    let start = Button::new(fl!("clone"))
        .variant(ButtonVariant::Submit)
        .icon(&lucide::CLOUD)
        .disabled(problem.is_some() || target.is_none())
        .on_press(|state: &mut State| {
            let url = state.clone_form.url.text.trim().to_owned();
            if let Some(path) = state
                .clone_form
                .target()
                .filter(|path| !crate::worktree::exists_non_empty(path))
                && !url.is_empty()
            {
                state.start_job(path, Some(url), false);
            }
        })
        .build(kit)
        .key("clone-start");
    let caption = |label: String| text(label).font(kit.ty.small).color(kit.c.text_muted);
    let mut folder = row().w_full().items_center().gap(GAP).child(choose);
    if let Some(parent) = &form.parent {
        let path = parent.display().to_string();
        folder = folder.child(
            caption(path.clone())
                .grow(1.0)
                .min_w(0.0)
                .key("clone-parent-path")
                .truncate()
                .help(path),
        );
    }
    let field = |label, control| col().gap(space::S).child(caption(label)).child(control);
    let mut body = col()
        .gap(space::L)
        .child(field(fl!("clone-url"), url))
        .child(field(fl!("clone-parent"), folder))
        .child(field(fl!("clone-name"), name));
    if let Some(problem) = problem {
        body = body.child(
            text(problem)
                .font(kit.ty.small)
                .color(kit.c.danger.fg)
                .wrap(),
        );
    }
    (body, start)
}

pub(super) fn error(error: &GitError, kit: &Kit) -> El {
    let message = text(error.message.clone())
        .key("git-error-message")
        .font(kit.ty.ui)
        .color(kit.c.text_base)
        .selectable(true)
        .max_lines(1)
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .help_when_truncated(error.message.clone())
        .help_above();
    let mut body = row()
        .key("git-error")
        .w_full()
        .min_h(size::HEADER)
        .items_center()
        .gap(GAP)
        .px(space::M)
        .child(
            icon(&lucide::CIRCLE_ALERT, size::ICON)
                .color(kit.c.danger.icon)
                .a11y_hidden(),
        )
        .child(message);
    for recovery in &error.recovery {
        match recovery {
            Recovery::ForcePush { set_upstream } => {
                body = body.child(
                    recover(
                        fl!("force-push"),
                        fl!("confirm-force-push"),
                        Command::Push {
                            force: true,
                            set_upstream: set_upstream.clone(),
                        },
                        kit,
                    )
                    .key("error-force-push"),
                );
            }
            Recovery::ForceDeleteBranch(name) => {
                body = body.child(
                    recover(
                        fl!("force-delete-branch"),
                        fl!("confirm-force-delete", name = name.as_str()),
                        Command::DeleteBranch {
                            name: name.clone(),
                            force: true,
                        },
                        kit,
                    )
                    .key("error-force-delete"),
                );
            }
            Recovery::PullMerge => {
                body = body.child(
                    tool_button(
                        fl!("pull-merge"),
                        Action::Run(Command::Pull(PullMode::Merge)),
                        kit,
                    )
                    .key("error-pull-merge"),
                )
            }
            Recovery::PullRebase => {
                body = body.child(
                    tool_button(
                        fl!("pull-rebase"),
                        Action::Run(Command::Pull(PullMode::Rebase)),
                        kit,
                    )
                    .key("error-pull-rebase"),
                )
            }
        }
    }
    body.child(
        icon_button(kit.glyph.close, fl!("dismiss"))
            .on_press(|state: &mut State| {
                if let Some(tab) = state.tab_mut() {
                    tab.error = None;
                }
            })
            .build(kit)
            .key("dismiss-error"),
    )
}

fn recover(label: String, summary: String, command: Command, kit: &Kit) -> El {
    button(
        label.clone(),
        move |state| {
            state.repository_dialog(RepoDialog::Confirm {
                text: summary.clone(),
                button: label.clone(),
                danger: true,
                command: command.clone(),
            })
        },
        kit,
    )
}
