use std::path::PathBuf;
use std::sync::OnceLock;

use rune::{
    App, AppHandle, AppSpec, CloseResponse, Cx, El, FileDialogOptions, Key, KeyEvent, Pixels,
    ScrollSpec, TextEdit, Tx, Waker, col, el, row, text,
};
use rune_kit::{Button, Kit, SplitPane};

use crate::design::{SUMMARY_MOTION, size, space};
use crate::git::protocol::FileSource;
use crate::git::worker::Wake;
use crate::model::{Conflict, FOLD_FILES, FileDiff};
use crate::settings::{Settings, Theme, storage, window::SavedWindow};
use crate::tab::{ListView, OpenFile, RepoTab, Selection};
use crate::{fl, i18n, lucide};

mod chrome;
mod dialogs;
mod diff;
mod edit;
mod files;
mod graph_view;
mod history;
mod menus;
mod refs;
mod tools;
mod working;

#[cfg(test)]
mod tests;

use chrome::{
    Tab, button, disclosure_icon, icon_button, pane, pane_header, row_action, tab_close,
    tab_content,
};

const WINDOW_SIZE: (f32, f32) = (1280.0, 800.0);
const GAP: f32 = crate::design::space::M;
const PADDING: f32 = crate::design::space::L;
const REPOSITORY_TABS: &str = "repository-tabs";
const FILE_TABS: &str = "file-tabs";

fn color_scheme(theme: Theme) -> rune::ColorScheme {
    match theme {
        Theme::System => rune::ColorScheme::System,
        Theme::Light => rune::ColorScheme::Light,
        Theme::Dark => rune::ColorScheme::Dark,
    }
}

#[derive(Default)]
struct State {
    app_handle: Option<AppHandle<State>>,
    #[cfg(windows)]
    window_icons: crate::window_icon::WindowIcons,
    start_path: Option<PathBuf>,
    wake: Option<Wake>,
    tabs: Vec<Page>,
    settings: Settings,
    settings_path: Option<PathBuf>,
    read_diff: Option<diff::ReadOnly>,
    editor: Option<edit::Editor>,
    diff_viewport: diff::Viewport,
    search: TextEdit,
    shown_history: Option<PathBuf>,
    revealed_repository_tab: Option<(usize, usize)>,
    revealed_file_tab: Option<(String, usize)>,
    dialog_field: TextEdit,
    commit_message: TextEdit,
    menu: Option<menus::Open>,
    file_action_menu: Option<menus::FileMenu>,
    tool_dialog: Option<tools::Panel>,
    palette: TextEdit,
    palette_selection: usize,
    clone_form: tools::CloneForm,
    title: String,
    files: files::FileList,
    now: f64,
    closing: bool,
    exit_error: Option<String>,
}

enum Page {
    Welcome,
    Repo(Box<RepoTab>),
    Job(tools::JobPage),
}

impl Page {
    fn repo(&self) -> Option<&RepoTab> {
        match self {
            Self::Repo(tab) => Some(tab),
            _ => None,
        }
    }

    fn repo_mut(&mut self) -> Option<&mut RepoTab> {
        match self {
            Self::Repo(tab) => Some(tab),
            _ => None,
        }
    }
}

impl State {
    fn init() -> Self {
        let (settings, settings_path) = storage::paths().map_or_else(
            || (Settings::default(), None),
            |(preview, legacy)| {
                let settings = storage::load(&preview, &legacy).unwrap_or_default();
                (settings, Some(preview))
            },
        );
        i18n::init(settings.language.as_deref());
        Self {
            settings,
            settings_path,
            start_path: std::env::args_os().nth(1).map(PathBuf::from),
            ..Self::default()
        }
    }

    fn setup(&mut self, waker: Waker) {
        let active = self.settings.active;
        let mut restored = 0;
        self.tabs = self
            .settings
            .repos
            .clone()
            .into_iter()
            .enumerate()
            .filter(|(_, path)| path.exists())
            .map(|(index, path)| {
                restored += usize::from(index < active);
                self.repository_page(waker.clone(), path)
            })
            .collect();
        if self.tabs.is_empty() {
            self.tabs.push(Page::Welcome);
        }
        self.wake = Some(waker);
        self.activate(restored.min(self.tabs.len() - 1));
        if let Some(path) = self.start_path.take() {
            self.open(path);
        }
    }

    fn open(&mut self, path: PathBuf) {
        if let Some(wake) = &self.wake {
            let path = std::path::absolute(&path).unwrap_or(path);
            let active = self.settings.active;
            let welcome = matches!(self.tabs.get(active), Some(Page::Welcome));
            let existing = self
                .tabs
                .iter()
                .position(|page| page.repo().is_some_and(|tab| tab.path == path));
            if let Some(index) = existing {
                if welcome {
                    self.tabs.remove(active);
                }
                self.activate(index - usize::from(welcome && active < index));
                if self.tab().is_some_and(RepoTab::unavailable) {
                    self.refresh_repository();
                }
            } else {
                let page = self.repository_page(wake.clone(), path.clone());
                self.open_page(page);
            }
            self.remember(path);
        }
    }

    fn repository_page(&mut self, wake: Waker, path: PathBuf) -> Page {
        let folds = self.settings.repo_folds.remove(&path).unwrap_or_default();
        let history_scroll = self
            .settings
            .history_scroll
            .remove(&path)
            .filter(|offset| offset.is_finite() && *offset > 0.0)
            .unwrap_or_default();
        Page::Repo(Box::new(RepoTab::open(wake, path, folds, history_scroll)))
    }

    fn open_page(&mut self, page: Page) {
        let active = self.settings.active;
        if matches!(self.tabs.get(active), Some(Page::Welcome)) {
            self.tabs[active] = page;
            self.activate(active);
        } else {
            self.tabs.push(page);
            self.activate(self.tabs.len() - 1);
        }
    }

    fn remember(&mut self, path: PathBuf) {
        self.settings.recent.retain(|recent| recent != &path);
        self.settings.recent.insert(0, path);
        self.settings.recent.truncate(10);
    }

    fn new_tab(&mut self) {
        self.tabs.push(Page::Welcome);
        self.activate(self.tabs.len() - 1);
    }

    fn activate(&mut self, index: usize) {
        if let Some(editor) = self.editor.take()
            && let Some(tab) = self.tab_mut()
        {
            edit::remember_inputs(editor, tab);
        }
        self.settings.active = index;
        self.revealed_file_tab = None;
        self.read_diff = None;
        self.diff_viewport = diff::Viewport::default();
        self.menu = None;
        self.file_action_menu = None;
        self.files.invalidate();
        self.search = TextEdit::new(self.tab().map_or("", |tab| tab.filter.as_str()));
        self.commit_message = TextEdit::new(self.tab().map_or("", |tab| tab.message.as_str()));
    }

    fn tab(&self) -> Option<&RepoTab> {
        self.tabs.get(self.settings.active).and_then(Page::repo)
    }

    fn tab_mut(&mut self) -> Option<&mut RepoTab> {
        self.tabs
            .get_mut(self.settings.active)
            .and_then(Page::repo_mut)
    }

    fn pick_folder(tx: &mut Tx, title: String, accept: impl FnOnce(&mut State, PathBuf) + 'static) {
        tx.open_folder(
            FileDialogOptions {
                title,
                ..FileDialogOptions::default()
            },
            move |state, result, _| {
                if let Ok(Some(path)) = result {
                    accept(state, path);
                }
            },
        );
    }

    fn pick_repository(&mut self, tx: &mut Tx) {
        Self::pick_folder(tx, fl!("open-repository"), Self::open);
    }

    fn refresh_repository(&mut self) {
        let Some(wake) = self.wake.clone() else {
            return;
        };
        if let Some(tab) = self.tab_mut() {
            if tab.unavailable() {
                tab.retry_open(wake);
            } else {
                tab.refresh();
            }
        }
    }

    fn poll(&mut self, now: f64, tx: &mut Tx) -> bool {
        self.now = now;
        let mut changed = self.poll_job();
        for (index, page) in self.tabs.iter_mut().enumerate() {
            let Some(tab) = page.repo_mut() else { continue };
            let (ready, wait, hunks_loaded) = tab.poll(now);
            if hunks_loaded && index == self.settings.active && tab.active_file.is_none() {
                animate_summary(tab, tx);
            }
            changed |= ready;
            if let Some(wait) = wait {
                tx.wake_after(wait);
            }
        }
        if changed {
            menus::close_stale_context(self);
        }
        let title = match self.tabs.get(self.settings.active) {
            Some(Page::Repo(tab)) => format!("{} - brezza", tab.path.display()),
            Some(Page::Job(job)) => format!("{} - brezza", job.title),
            _ => "brezza".to_owned(),
        };
        if self.title != title {
            tx.set_title(title.clone());
            self.title = title;
        }
        let repository_tab = (self.settings.active, self.tabs.len());
        if self.revealed_repository_tab != Some(repository_tab) {
            self.revealed_repository_tab = Some(repository_tab);
            tx.scroll_into_view_in(REPOSITORY_TABS, format!("tab-{}", repository_tab.0));
        }
        let Some(tab) = self
            .tabs
            .get_mut(self.settings.active)
            .and_then(Page::repo_mut)
        else {
            self.shown_history = None;
            return changed;
        };
        let visible_file = tab
            .active_file
            .as_deref()
            .map(|path| (path, tab.open_files.len()));
        if visible_file
            != self
                .revealed_file_tab
                .as_ref()
                .map(|(path, count)| (path.as_str(), *count))
        {
            if let Some((path, _)) = visible_file {
                tx.scroll_into_view_in(FILE_TABS, format!("tab:{path}"));
            }
            self.revealed_file_tab = visible_file.map(|(path, count)| (path.to_owned(), count));
        }
        if self
            .file_action_menu
            .as_ref()
            .is_some_and(|menu| !menu.visible(tab))
        {
            self.file_action_menu = None;
            changed = true;
        }
        if tab.message != self.commit_message.text {
            self.commit_message = TextEdit::new(&tab.message);
        }
        if tab.filter != self.search.text {
            self.search = TextEdit::new(&tab.filter);
        }
        self.files.refresh(tab, &mut self.settings);
        tab.visible_commits();
        history::scroll_to(tab, &mut self.shown_history, tx);
        let active = active_file(tab);
        let pending = active.and_then(|file| {
            let diff = file.diff.as_ref()?;
            (matches!(diff.body, crate::model::DiffBody::Pending)
                && tab.cached_hunks(diff.version).is_none())
            .then(|| (file.source, diff.clone()))
        });
        if let Some((source, diff)) = pending {
            tab.request_hunks(source, &diff.path, diff.version);
        }
        let edit_changed = edit::sync(&mut self.editor, tab);
        let active = active_file(tab);
        let file = active
            .filter(|_| self.editor.is_none())
            .and_then(|file| file.diff.as_ref());
        let display_changed = diff::ReadOnly::sync(
            &mut self.read_diff,
            file.and_then(|file| tab.file_hunks(file)),
        );
        if display_changed || edit_changed {
            self.diff_viewport.reset_code_width();
        }
        let jumped = diff::reveal_first_change(self, tx);
        changed || edit_changed || display_changed || jumped
    }

    fn save(&mut self) {
        if let Some(tab) = self.tab_mut()
            && let Some(path) = tab.active_file.clone()
            && active_file(tab)
                .is_some_and(|file| file.edit.as_ref().is_some_and(|edit| edit.dirty))
            && let Err(error) = tab.save_file(&path, false)
        {
            tab.error = Some(error);
        }
    }

    fn shortcuts_blocked(&self) -> bool {
        self.closing
            || self.tool_dialog.is_some()
            || self.menu.is_some()
            || self.file_action_menu.is_some()
            || self.tab().is_some_and(|tab| tab.dialog.is_some())
    }

    fn key_capture(&mut self, key: &KeyEvent, _: &mut Tx) -> bool {
        if !key.mods.primary() {
            return false;
        }
        match key.key {
            Key::Command('+' | '=') if !key.mods.alt => self.settings.step_zoom(1.0),
            Key::Command('-') if !key.mods.alt => self.settings.step_zoom(-1.0),
            Key::Command('0') if !key.mods.alt => self.settings.zoom = Some(1.0),
            Key::Enter => return !self.shortcuts_blocked() && self.commit(),
            _ => return false,
        }
        true
    }

    fn key(&mut self, key: &KeyEvent, tx: &mut Tx) -> bool {
        if self.shortcuts_blocked() {
            return false;
        }
        if key.is_command('s') {
            self.save();
        } else if key.is_command('p') {
            self.show_palette();
        } else if key.is_command('o') {
            self.pick_repository(tx);
        } else if key.is_command('t') {
            self.new_tab();
        } else if key.is_command('w') {
            if let Some(tab) = self.tab_mut()
                && let Some(path) = tab.active_file.clone()
            {
                tab.close_file(&path);
            } else {
                self.close_tab(self.settings.active);
            }
        } else if key.is_command('f') {
            let Some(tab) = self.tab_mut().filter(|tab| !tab.not_repo) else {
                return false;
            };
            tab.view = ListView::Commits;
            tx.focus_when_shown("commit-search", true);
        } else if key.key == Key::Function(7) && !key.mods.primary() && !key.mods.alt {
            return diff::change(self, tx, !key.mods.shift);
        } else if key.key == Key::Function(5) {
            self.refresh_repository();
        } else {
            return false;
        }
        true
    }

    fn save_settings(&mut self, _: &mut Tx) {
        let mut settings = self.settings.clone();
        settings.repo_folds.extend(
            self.tabs
                .iter()
                .filter_map(Page::repo)
                .filter(|tab| !tab.folds.is_empty())
                .map(|tab| (tab.path.clone(), tab.folds.clone())),
        );
        settings.history_scroll.extend(
            self.tabs
                .iter()
                .filter_map(Page::repo)
                .map(|tab| (tab.path.clone(), tab.history_scroll.get())),
        );
        settings.repos = self
            .tabs
            .iter()
            .filter_map(Page::repo)
            .map(|tab| tab.path.clone())
            .collect();
        settings.active = self
            .tabs
            .iter()
            .take(settings.active + 1)
            .filter_map(Page::repo)
            .count()
            .saturating_sub(1);
        if let Some(path) = &self.settings_path
            && let Err(error) = storage::save(path, &settings)
        {
            eprintln!("{error}");
        }
    }

    fn close_requested(&mut self, tx: &mut Tx) -> CloseResponse {
        if self.dirty_count() > 0 {
            if !self.closing
                && !tx.window_visible()
                && let Some(handle) = &self.app_handle
            {
                handle.open();
            }
            self.closing = true;
            CloseResponse::Defer
        } else {
            CloseResponse::Close
        }
    }

    fn dirty_count(&self) -> usize {
        self.tabs
            .iter()
            .filter_map(Page::repo)
            .map(RepoTab::dirty_count)
            .sum()
    }

    fn close_tab(&mut self, index: usize) {
        if self.tabs.len() == 1 && matches!(self.tabs.first(), Some(Page::Welcome)) {
            return;
        }
        if index >= self.tabs.len() {
            return;
        }
        if let Some(tab) = self.tabs.get_mut(index).and_then(Page::repo_mut)
            && tab.has_dirty()
            && let Err(error) = tab.save_dirty()
        {
            tab.error = Some(error);
            self.activate(index);
            return;
        }
        if let Page::Repo(tab) = self.tabs.remove(index) {
            self.settings
                .history_scroll
                .insert(tab.path.clone(), tab.history_scroll.get());
            if !tab.folds.is_empty() {
                self.settings.repo_folds.insert(tab.path, tab.folds);
            }
        }
        if self.tabs.is_empty() {
            self.new_tab();
            return;
        }
        let active = self.settings.active;
        if index == active {
            self.activate(active.saturating_sub(1));
        } else if index < active {
            self.settings.active -= 1;
        }
    }

    fn finish_close(&mut self, tx: &mut Tx, save: bool) {
        if !self.closing {
            return;
        }
        if save
            && let Err(error) = self
                .tabs
                .iter_mut()
                .filter_map(Page::repo_mut)
                .try_for_each(RepoTab::save_dirty)
        {
            self.exit_error = Some(error.message);
            return;
        }
        self.cancel_close();
        tx.close_window();
    }

    fn cancel_close(&mut self) {
        self.closing = false;
        self.exit_error = None;
    }
}

fn active_file(tab: &RepoTab) -> Option<&OpenFile> {
    let path = tab.active_file.as_deref()?;
    tab.open_files.iter().find(|file| file.path == path)
}

#[derive(Clone, Copy)]
struct SummaryLayout<'a> {
    width: f32,
    height: f32,
    kit: &'a Kit,
}

fn file_group(
    tab: &RepoTab,
    title: String,
    files: &[FileDiff],
    source: FileSource,
    actions: impl IntoIterator<Item = El>,
    layout: SummaryLayout<'_>,
    file_menu: impl Fn(&RepoTab, &FileDiff, &Kit) -> Option<El> + 'static,
) -> El {
    let kit = layout.kit;
    let open = tab.summary_section_open(source, files.len());
    let key = format!("summary-group:{source:?}");
    let disclosure = chrome::nav_disclosure(
        row()
            .grow(1.0)
            .w(0.0)
            .min_w(size::TAB_MIN_CLOSE)
            .min_h(size::CONTROL)
            .items_center()
            .gap(space::S)
            .key(key.clone())
            .child(disclosure_icon(open, kit))
            .child(
                text(title.clone())
                    .font(kit.ty.ui)
                    .color(kit.c.text_muted)
                    .min_w(0.0)
                    .truncate(),
            )
            .child(
                text(files.len().to_string())
                    .font(kit.ty.mono)
                    .color(kit.c.text_faint),
            ),
        &title,
        open,
        move |state, target, tx| {
            if let Some(tab) = state.tab_mut() {
                tx.keep_on_screen(key.clone());
                tab.set_summary_section_open(source, target);
            }
        },
        kit,
    );
    let mut group = col()
        .key(format!("summary-section:{source:?}"))
        .w_full()
        .gap(space::M)
        .clip_soft(0.0)
        .child(
            row()
                .w_full()
                .flex_wrap()
                .justify_end()
                .px(space::S)
                .items_center()
                .gaps(space::XS, space::M)
                .child(disclosure)
                .child(
                    row()
                        .w_fit()
                        .shrink()
                        .min_w(0.0)
                        .items_center()
                        .justify_end()
                        .flex_wrap()
                        .gaps(space::XS, space::M)
                        .children(actions),
                ),
        );
    if open {
        let total = tab.summary_groups().map(|(_, files)| files.len()).sum();
        if files.len() > FOLD_FILES {
            return group.child(files::virtual_summary_cards(
                tab, files, source, total, layout, file_menu,
            ));
        }
        let mut cards = col()
            .key(format!("summary-files:{source:?}"))
            .w_full()
            .gap(space::M)
            .growth(rune::GrowthSpec::default());
        for file in files {
            cards = cards.child(
                files::detail_section(
                    tab,
                    file,
                    source,
                    tab.summary_file_open(source, file, total),
                    true,
                    layout,
                    file_menu(tab, file, kit),
                )
                .fold_glide(SUMMARY_MOTION),
            );
        }
        group = group.child(cards);
    }
    group
}

fn conflict_label(conflict: Conflict) -> String {
    match conflict {
        Conflict::BothModified => fl!("conflict-both-modified"),
        Conflict::BothAdded => fl!("conflict-both-added"),
        Conflict::AddedByUs => fl!("conflict-added-by-us"),
        Conflict::AddedByThem => fl!("conflict-added-by-them"),
        Conflict::DeletedByUs => fl!("conflict-deleted-by-us"),
        Conflict::DeletedByThem => fl!("conflict-deleted-by-them"),
        Conflict::BothDeleted => fl!("conflict-both-deleted"),
    }
}

fn repository_tabs(state: &State, cx: &Cx<State>, kit: &Kit) -> El {
    let close_kit = crate::design::tab_close_kit(kit);
    let mut tabs = row().items_center().gap(space::XS).role("tablist");
    for (index, page) in state.tabs.iter().enumerate() {
        let selected = state.settings.active == index;
        let (label, glyph, hint, key) = match page {
            Page::Welcome => (
                fl!("new-tab"),
                &lucide::HOUSE,
                None,
                if selected {
                    "welcome-tab".to_owned()
                } else {
                    format!("welcome-tab-{index}")
                },
            ),
            Page::Repo(tab) => (
                tab.name.clone(),
                &lucide::FOLDER_GIT_2,
                Some(tab.path.display().to_string()),
                format!("view-repo-tab-{index}"),
            ),
            Page::Job(job) => (
                job.title.clone(),
                &lucide::FOLDER_GIT_2,
                Some(job.hint.clone()),
                format!("view-job-tab-{index}"),
            ),
        };
        let close = (!(state.tabs.len() == 1 && matches!(page, Page::Welcome))).then(|| {
            let shortcut = selected && page.repo().is_none_or(|tab| tab.active_file.is_none());
            tab_close(&close_kit, fl!("close-tab"), shortcut, move |state| {
                state.close_tab(index);
            })
            .key(format!("close-repo-tab-{index}"))
        });
        tabs = tabs.child(
            Tab {
                label,
                selected,
                glyph: Some(glyph),
                hint,
                close,
            }
            .build(key, move |state| state.activate(index), kit)
            .key(format!("tab-{index}")),
        );
    }
    let width = cx
        .layout_size("repository-tab-strip")
        .map(|[width, _]| (width - size::CONTROL - space::M - space::S).max(0.0));
    let min_width = if state.tabs.len() == 1 && matches!(state.tabs[0], Page::Welcome) {
        size::TAB_MIN
    } else {
        size::TAB_MIN_CLOSE
    };
    row()
        .key("repository-tab-strip")
        .items_center()
        .grow(1.0)
        .min_w(0.0)
        .gap(space::M + space::S)
        .child(
            col()
                .key(REPOSITORY_TABS)
                .shrink()
                .min_w(0.0)
                .scroll_x()
                .child(tab_content(tabs, state.tabs.len(), min_width, width)),
        )
        .child(
            icon_button(&lucide::PLUS, fl!("new-tab"))
                .shortcut("Ctrl+T")
                .on_press(State::new_tab)
                .build(kit)
                .key("new-tab"),
        )
}

fn view(state: &State, cx: &mut Cx<State>) -> El {
    cx.zoom(state.settings.zoom());
    cx.press_on_return();
    let dark = match state.settings.theme {
        Theme::System => cx.system_dark(),
        Theme::Light => false,
        Theme::Dark => true,
    };
    #[cfg(windows)]
    state.window_icons.set_dark(dark);
    let kit = crate::design::kit(dark);
    cx.help_look(crate::design::help_look(&kit));
    let mut overlays = Vec::new();
    let top = tools::toolbar(state, repository_tabs(state, cx, &kit), &kit, &mut overlays);
    let mut root = col().w_full().h_full().fill(kit.c.page).child(top);
    let height = cx.window_size().1;
    if let Some(tab) = state.tab() {
        if tab.unavailable() {
            root = root.child(page_surface(unavailable_repo(tab, height, &kit), &kit));
        } else {
            root = root.child(repository_workspace(state, tab, cx, &kit, &mut overlays));
        }
        if let Some(error) = &tab.error
            && tab.open_error().is_none()
        {
            root = root.child(tools::error(error, &kit));
        }
        root = menus::render(root, state, &kit);
        root = dialogs::render(root, state, tab, &kit);
    } else if let Some(Page::Job(job)) = state.tabs.get(state.settings.active) {
        let content = centered_page(height).child(tools::job_view(job, &kit));
        root = root.child(page_surface(document(content, &kit), &kit));
    } else {
        root = root.child(page_surface(welcome(state, height, &kit), &kit));
    }
    root = tools::render(root.children(overlays), state, &kit);
    if state.closing {
        root = dialogs::exit(root, state, &kit);
    }
    root
}

fn page_surface(content: El, kit: &Kit) -> El {
    col()
        .grow(1.0)
        .min_h(0.0)
        .px(space::M)
        .pb(space::M)
        .child(pane(kit).child(content))
}

fn centered_page(height: f32) -> El {
    col()
        .w_full()
        .items_center()
        .gap(space::XL)
        .pt((height - size::TOP_BAR) * 0.3)
}

fn unavailable_repo(tab: &RepoTab, height: f32, kit: &Kit) -> El {
    let path = tab.path.display().to_string();
    let error = tab.open_error();
    let (title, label, glyph, action, key) = if error.is_some() {
        (
            fl!("repository-open-failed"),
            fl!("retry-open-repository"),
            &lucide::REFRESH_CW,
            State::refresh_repository as fn(&mut State),
            "retry-open-repository",
        )
    } else {
        (
            fl!("not-a-repository"),
            fl!("init-here"),
            &lucide::FOLDER_GIT_2,
            State::init_here as fn(&mut State),
            "init-here",
        )
    };
    let details = col()
        .w_full()
        .items_center()
        .gap(space::S)
        .child(text(title).font(kit.ty.ui_medium).color(kit.c.text_base))
        .child(
            text(path.clone())
                .font(kit.ty.small)
                .color(kit.c.text_muted)
                .truncate()
                .help_when_truncated(path),
        )
        .children(error.map(|error| {
            text(error.message.clone())
                .key("repository-open-error")
                .font(kit.ty.ui)
                .color(kit.c.danger.fg)
                .wrap_anywhere()
                .selectable(true)
        }));
    let body = centered_page(height)
        .max_w(size::PALETTE)
        .child(brand(size::LOGO, kit))
        .child(
            Button::new(label)
                .variant(rune_kit::ButtonVariant::Submit)
                .icon(glyph)
                .on_press(action)
                .build(kit)
                .w(size::PAGE_ACTION)
                .key(key),
        )
        .child(details);
    document(body, kit)
}

fn repository_workspace(
    state: &State,
    tab: &RepoTab,
    cx: &Cx<State>,
    kit: &Kit,
    overlays: &mut Vec<El>,
) -> El {
    let inset = if state.settings.sidebar {
        space::M + size::DIVIDER
    } else {
        2.0 * space::M
    };
    let whole = (cx.window_size().0 - inset).max(size::LIST_MIN);
    let side = if state.settings.sidebar {
        let max =
            size::SIDEBAR_MAX.min((whole - size::LIST_MIN - size::MENU).max(size::SIDEBAR_MIN));
        state.settings.sidebar_width.clamp(size::SIDEBAR_MIN, max)
    } else {
        0.0
    };
    let room = (whole - side - space::M).max(size::LIST_MIN);
    let list_max = (room * size::LIST_MAX_FRACTION).max(size::LIST_MIN);
    let list_width = state.settings.list_width.clamp(size::LIST_MIN, list_max);
    let detail_width = room - list_width;
    let mut content = pane(kit).child(file_tabs(tab, cx, kit));
    if let Some(file) = active_file(tab) {
        content = content.child(diff::toolbar(state, tab, file, detail_width, kit, overlays));
    }
    let details = if tab.active_file.is_some() {
        diff::view(state, kit)
    } else {
        overview(
            state,
            tab,
            SummaryLayout {
                width: detail_width - 2.0 * PADDING,
                height: cx.window_size().1,
                kit,
            },
            overlays,
        )
    };
    let list = pane(kit)
        .child(history::header(state, tab, kit))
        .child(match tab.view {
            ListView::Commits => history::view(tab, list_width, kit),
            ListView::Files => files::view(state, kit),
        });
    let detail_split = SplitPane::horizontal(list_width / room, list, content.child(details))
        .key("list-split")
        .divider_width(space::M)
        .divider_color(kit.c.page)
        .label(fl!("resize-list"))
        .tab_stop(true)
        .min_sizes(size::LIST_MIN, room - list_max)
        .on_change(move |state: &mut State, ratio| state.settings.list_width = ratio * room)
        .build(kit);
    let workspace = col().grow(1.0).min_h(0.0).pb(space::M).pr(space::M);
    if state.settings.sidebar {
        workspace.child(
            SplitPane::horizontal(side / whole, refs::view(tab, kit), detail_split)
                .key("sidebar-split")
                .divider_width(size::DIVIDER)
                .divider_color(kit.c.page)
                .label(fl!("resize-sidebar"))
                .tab_stop(true)
                .min_sizes(
                    size::SIDEBAR_MIN,
                    (whole - size::SIDEBAR_MAX).max(size::LIST_MIN + size::MENU),
                )
                .on_change(move |state: &mut State, ratio| {
                    state.settings.sidebar_width = ratio * whole
                })
                .build(kit),
        )
    } else {
        workspace.pl(space::M).child(detail_split)
    }
}

fn brand(width: f32, kit: &Kit) -> El {
    static LIGHT: OnceLock<Option<Pixels>> = OnceLock::new();
    static DARK: OnceLock<Option<Pixels>> = OnceLock::new();
    let (cache, svg) = if kit.dark {
        (
            &DARK,
            include_bytes!("../assets/brezza-mark-white.svg").as_slice(),
        )
    } else {
        (
            &LIGHT,
            include_bytes!("../assets/brezza-mark-black.svg").as_slice(),
        )
    };
    let mark = el().size(width, width).a11y_hidden();
    if let Some(pixels) = cache.get_or_init(|| {
        rune::image::svg_rgba(svg, (2.0 * size::LOGO) as u32)
            .ok()
            .map(|(w, h, bytes)| Pixels::from_rgba(w, h, bytes))
    }) {
        mark.pixels(pixels)
    } else {
        mark
    }
}

fn welcome(state: &State, height: f32, kit: &Kit) -> El {
    let mut body = centered_page(height)
        .max_w(size::PALETTE)
        .child(brand(size::LOGO, kit))
        .child(tools::welcome_actions(kit));
    if !state.settings.recent.is_empty() {
        let mut recent = col().w(size::DIALOG).child(
            row()
                .w_full()
                .items_center()
                .gap(GAP)
                .child(
                    text(fl!("recent-repositories"))
                        .font(kit.ty.ui_medium)
                        .color(kit.c.text_muted)
                        .grow(1.0),
                )
                .child(
                    icon_button(&lucide::TRASH_2, fl!("clear-recent"))
                        .on_press(|state: &mut State| state.settings.recent.clear())
                        .build(kit)
                        .key("clear-recent"),
                ),
        );
        for (index, path) in state.settings.recent.iter().enumerate() {
            let directory = path.clone();
            let full = path.display().to_string();
            let label = path
                .file_name()
                .map_or_else(|| full.clone(), |name| name.to_string_lossy().into_owned());
            let gap = space::S + space::XS;
            let available = size::DIALOG - 2.0 * (space::M + gap) - size::ICON;
            let path_width = rune::text::measure(&full, &[], kit.ty.ui, None)
                .0
                .min(available * size::RECENT_PATH_FRACTION);
            let item = row()
                .w_full()
                .px(space::M)
                .gap(gap)
                .min_h(size::CONTROL)
                .items_center()
                .radius(kit.radius.md)
                .hover_fill(kit.c.hover)
                .key(format!("recent-{index}"))
                .role("button")
                .label(full.clone())
                .focusable(true)
                .cursor(rune::Cursor::Pointer)
                .child(
                    rune::icon(&lucide::FOLDER_GIT_2, size::ICON)
                        .color(kit.c.icon_faint)
                        .a11y_hidden(),
                )
                .child(
                    text(label)
                        .font(kit.ty.ui)
                        .color(kit.c.text_base)
                        .max_w(available - path_width)
                        .truncate()
                        .help_when_truncated(full.clone()),
                )
                .child(
                    text(full.clone())
                        .font(kit.ty.ui)
                        .color(kit.c.text_muted)
                        .grow(1.0)
                        .min_w(0.0)
                        .truncate()
                        .help_when_truncated(full),
                );
            recent = recent.child(kit.focus_ring(
                row_action(item, move |state: &mut State| state.open(directory.clone())),
                size::DIVIDER,
                0.0,
            ));
        }
        body = body.child(recent);
    }
    document(body, kit)
}

fn document(content: El, kit: &Kit) -> El {
    use rune_kit::ScrollBar;

    document_scroll(content).scroll_bar(kit)
}

fn animate_summary(tab: &RepoTab, tx: &mut Tx) {
    tx.animated();
    if tab.overview_scroll[&tab.selection].get() <= 0.0 {
        tx.keep_on_screen("overview-content");
    } else if let Some((source, file)) = tab.summary_groups().find_map(|(source, files)| {
        let first = *tab.summary_first.get(&source)?;
        (first > 0).then_some((source, files.get(first)?))
    }) {
        tx.keep_on_screen(format!("detail:{source:?}:{}", file.path));
    }
}

fn overview(state: &State, tab: &RepoTab, layout: SummaryLayout<'_>, overlays: &mut Vec<El>) -> El {
    use rune_kit::ScrollBar;

    let (content, ready) = match tab.selection {
        Selection::Working => (
            working::view(state, tab, layout, overlays),
            tab.working.is_some(),
        ),
        Selection::Commit(_) => (history::details(tab, layout), tab.detail.is_some()),
    };
    if !ready {
        return document(content, layout.kit);
    }
    let key = format!("overview-scroll:{}:{:?}", tab.path.display(), tab.selection);
    let saved = tab.overview_scroll[&tab.selection].clone();
    let y = saved.get();
    document_scroll(content.key("overview-content"))
        .scroll_anchor()
        .key(key.clone())
        .token_motion(SUMMARY_MOTION)
        .on_mount(move |_: &mut State, tx| {
            if y > 0.0 {
                tx.scroll_to_instant(key.clone(), 0.0, y);
            }
            tx.live_only();
        })
        .on_scroll_offset(move |at| {
            saved.set(at.offset[1]);
        })
        .scroll_bar(layout.kit)
}

fn document_scroll(content: El) -> El {
    col()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .px(PADDING)
        .py(space::M)
        .items_center()
        .child(content)
}

fn file_tabs(tab: &RepoTab, cx: &Cx<State>, kit: &Kit) -> El {
    let close_kit = crate::design::tab_close_kit(kit);
    let summary = Tab::new(fl!("summary"), tab.active_file.is_none()).build(
        "file-summary",
        |state| {
            if let Some(tab) = state.tab_mut() {
                tab.active_file = None;
            }
        },
        kit,
    );
    let mut tabs = row().items_center().gap(space::XS);
    for file in &tab.open_files {
        let path = file.path.clone();
        let close_path = path.clone();
        let selected = tab.active_file.as_deref() == Some(path.as_str());
        let dirty = file.edit.as_ref().is_some_and(|edit| edit.dirty);
        let label = PathBuf::from(&path)
            .file_name()
            .map_or_else(|| path.clone(), |name| name.to_string_lossy().into_owned());
        let label = if dirty { format!("{label} •") } else { label };
        let close = tab_close(&close_kit, fl!("close-tab"), selected, move |state| {
            if let Some(tab) = state.tab_mut() {
                tab.close_file(&close_path);
            }
        })
        .key(format!("close-file-{}", file.path));
        tabs = tabs.child(
            Tab {
                label,
                selected,
                glyph: Some(&lucide::FILE),
                hint: Some(path.clone()),
                close: Some(close),
            }
            .build(
                format!("view-file:{}", file.path),
                move |state| {
                    if let Some(tab) = state.tab_mut() {
                        tab.active_file = Some(path.clone());
                    }
                },
                kit,
            )
            .key(format!("tab:{}", file.path)),
        );
    }
    let mut bar = pane_header(kit).child(
        row()
            .role("tablist")
            .grow(1.0)
            .min_w(0.0)
            .items_center()
            .gap(space::M)
            .child(summary)
            .child(
                col()
                    .key(FILE_TABS)
                    .grow(1.0)
                    .min_w(0.0)
                    .scroll_x()
                    .child(tab_content(
                        tabs,
                        tab.open_files.len(),
                        size::TAB_MIN_CLOSE,
                        cx.layout_size(FILE_TABS).map(|[width, _]| width),
                    )),
            ),
    );
    if tab.active_file.is_none() && tab.summary_groups().next().is_some() {
        for (open, glyph, label, key) in [
            (
                true,
                &lucide::UNFOLD_VERTICAL,
                fl!("expand-all"),
                "expand-summary",
            ),
            (
                false,
                &lucide::FOLD_VERTICAL,
                fl!("collapse-all"),
                "collapse-summary",
            ),
        ] {
            bar = bar.child(
                icon_button(glyph, label)
                    .on_press(move |state: &mut State, tx: &mut Tx| {
                        if let Some(tab) = state.tab_mut() {
                            animate_summary(tab, tx);
                            tab.set_summary_folds(open);
                        }
                    })
                    .build(kit)
                    .key(key),
            );
        }
    }
    bar
}

pub fn run() {
    let mut state = State::init();
    #[cfg(not(windows))]
    let scheme = color_scheme(state.settings.theme);
    let window = state.settings.window;
    let app = App::new(AppSpec {
        setup: Some(State::setup),
        poll: Some(State::poll),
        on_key: Some(State::key),
        families: (
            "Segoe UI, Microsoft YaHei UI",
            "Cascadia Mono, Consolas, Microsoft YaHei UI",
        ),
        ..AppSpec::new("brezza", WINDOW_SIZE, State::default, view)
    });
    #[cfg(windows)]
    let handle = app.handle();
    state.app_handle = Some(app.handle());
    let app = app
        .init(move || state)
        .on_key_capture(State::key_capture)
        .on_placement(|state, placement, _| {
            state.settings.window = SavedWindow::observe(state.settings.window, placement);
            false
        })
        .on_close_request(State::close_requested)
        .on_close(State::save_settings);
    #[cfg(not(windows))]
    let app = app.color_scheme(scheme);
    #[cfg(windows)]
    let app = app
        .on_window(move |window| {
            crate::window_icon::set_taskbar_icon(window);
            let window = window.clone();
            handle.update(move |state, tx| {
                state.window_icons.attach(window);
                tx.set_color_scheme(color_scheme(state.settings.theme));
            });
        })
        .on_frame_drawn(|rt| rt.state.window_icons.sync());
    if let Some(window) = window {
        window.restore(app).run();
    } else {
        app.run();
    }
}
