use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::ops::Range;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use rune::{Live, TextEdit};

use crate::git::protocol::{Command, FileSource, GitError, PullMode, Request, ResetMode, Response};
use crate::git::worker::Worker;
use crate::model::{
    CommitDetail, DiffBody, FileDiff, Head, History, Hunk, LAZY_LIMIT, MAX_FILE, Oid, RefInfo,
    WorkingTree, default_open,
};
use crate::settings::folds::{RepoFolds, SummaryArea};
use crate::worktree::{read_file, worktree_path, write_file};

const PREVIEW_DELAY: f64 = 0.18;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Selection {
    Working,
    Commit(Oid),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ListView {
    Commits,
    Files,
}

#[derive(Clone)]
pub enum Dialog {
    Name {
        title: String,
        value: String,
        action: NameAction,
    },
    Remote {
        remotes: Vec<String>,
        target: PushTarget,
    },
    Autostash {
        command: Command,
        autostash: bool,
    },
    Reset {
        id: Oid,
        summary: String,
        mode: ResetMode,
    },
    Confirm {
        text: String,
        button: String,
        danger: bool,
        command: Command,
    },
    Stash {
        message: String,
        include_untracked: bool,
    },
    Unsaved {
        paths: Vec<String>,
        error: Option<String>,
    },
    Reload {
        path: String,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnsavedChoice {
    Save,
    Discard,
    Cancel,
}

enum Pending {
    Select(Selection),
    FindCommit(Oid),
    RevealCommit(Oid),
    CloseFile(String),
}

struct PendingCommand {
    id: u64,
    clear: Option<Vec<String>>,
    commit_draft: Option<(String, bool)>,
}

enum CommandPolicy {
    None,
    SaveAll,
    SavePaths(Vec<String>),
    Clear(Vec<String>),
    SaveThenClear {
        save: Vec<String>,
        clear: Vec<String>,
    },
}

fn command_policy(command: &Command) -> CommandPolicy {
    match command {
        Command::Stage(paths) => CommandPolicy::SavePaths(paths.clone()),
        Command::Commit { .. } => CommandPolicy::SaveAll,
        Command::Discard(paths) | Command::DeleteUntracked(paths) => {
            CommandPolicy::Clear(paths.clone())
        }
        Command::Resolve {
            ours,
            theirs,
            remove,
            stage,
        } => {
            let mut clear = ours.clone();
            clear.extend(theirs.iter().cloned());
            clear.extend(remove.iter().cloned());
            CommandPolicy::SaveThenClear {
                save: stage.clone(),
                clear,
            }
        }
        Command::MergeTool(path) => CommandPolicy::SavePaths(vec![path.clone()]),
        Command::ApplyPatch { .. }
        | Command::Checkout(_)
        | Command::CheckoutDetached(_)
        | Command::TrackBranch { .. }
        | Command::Reset { .. }
        | Command::Merge { .. }
        | Command::Rebase { .. }
        | Command::CherryPick(_)
        | Command::Revert(_)
        | Command::Continue { .. }
        | Command::Skip(_)
        | Command::Abort(_)
        | Command::Pull(_)
        | Command::StashPush { .. }
        | Command::StashPop
        | Command::StashApply { .. }
        | Command::StashPopAt { .. } => CommandPolicy::SaveAll,
        _ => CommandPolicy::None,
    }
}

pub struct EditState {
    pub text: String,
    saved: u64,
    pub dirty: bool,
    crlf: bool,
    git_crlf: bool,
    pub generation: u64,
    preview_state: PreviewState,
    pub preview: Option<Arc<Vec<Hunk>>>,
    contextual: Option<Arc<Vec<Hunk>>>,
    disk: Option<DiskState>,
    pub disk_changed: bool,
    pub disk_changed_dismissed: bool,
    pub preview_error: Option<GitError>,
    pub(crate) inputs: HashMap<Range<usize>, TextEdit>,
    pub last_edit: f64,
}

#[derive(Clone, Copy)]
enum PreviewState {
    Current,
    Stale,
    Sent {
        id: u64,
        generation: u64,
        source: FileSource,
    },
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct DiskState {
    exists: bool,
    hash: u64,
}

impl DiskState {
    fn from_bytes(bytes: Option<&[u8]>) -> Self {
        match bytes {
            Some(bytes) => Self {
                exists: true,
                hash: hash_bytes(bytes),
            },
            None => Self {
                exists: false,
                hash: 0,
            },
        }
    }
}

impl EditState {
    fn new(text: String, hunks: Arc<Vec<Hunk>>) -> Self {
        let disk = DiskState::from_bytes(Some(text.as_bytes()));
        let (text, crlf) = normalize(text);
        let saved = hash_text(&text);
        Self {
            text,
            saved,
            dirty: false,
            crlf,
            git_crlf: hunks_crlf(&hunks),
            generation: 0,
            preview_state: PreviewState::Current,
            preview: Some(hunks),
            contextual: None,
            disk: Some(disk),
            disk_changed: false,
            disk_changed_dismissed: false,
            preview_error: None,
            inputs: HashMap::new(),
            last_edit: 0.0,
        }
    }

    fn load(&mut self, text: String, hunks: Arc<Vec<Hunk>>) {
        let disk = DiskState::from_bytes(Some(text.as_bytes()));
        let (text, crlf) = normalize(text);
        if self.text != text {
            self.text = text;
            self.generation += 1;
            self.inputs.clear();
        }
        self.saved = hash_text(&self.text);
        self.dirty = false;
        self.crlf = crlf;
        self.git_crlf = hunks_crlf(&hunks);
        self.disk = Some(disk);
        self.disk_changed = false;
        self.disk_changed_dismissed = false;
        self.preview_error = None;
        self.preview_state = PreviewState::Current;
        self.set_preview(hunks);
    }

    fn reload(&mut self, text: String) {
        let disk = DiskState::from_bytes(Some(text.as_bytes()));
        let (text, crlf) = normalize(text);
        self.text = text;
        self.saved = hash_text(&self.text);
        self.dirty = false;
        self.crlf = crlf;
        self.git_crlf = crlf;
        self.disk = Some(disk);
        self.disk_changed = false;
        self.disk_changed_dismissed = false;
        self.preview_error = None;
        self.preview_state = PreviewState::Stale;
        self.generation += 1;
        self.preview = None;
        self.inputs.clear();
        self.last_edit = 0.0;
    }

    fn invalidate_preview(&mut self) {
        self.preview_state = PreviewState::Stale;
    }

    pub fn touch(&mut self, now: f64) {
        self.dirty = hash_text(&self.text) != self.saved;
        self.generation += 1;
        if !matches!(self.preview_state, PreviewState::Sent { .. }) {
            self.preview_state = PreviewState::Stale;
        }
        self.last_edit = now;
    }

    pub fn set_saved(&mut self) {
        self.dirty = false;
        self.saved = hash_text(&self.text);
    }

    fn set_preview(&mut self, hunks: Arc<Vec<Hunk>>) {
        self.preview = Some(hunks);
        {
            self.contextual = None;
        }
    }
    pub fn current_hunks(&self) -> Option<&[Hunk]> {
        if !self.preview_current() {
            return None;
        }
        self.contextual.as_deref().map(Vec::as_slice)
    }
    pub fn preview_current(&self) -> bool {
        matches!(self.preview_state, PreviewState::Current)
    }

    pub fn output(&self) -> Cow<'_, str> {
        line_endings(&self.text, self.crlf)
    }

    pub fn preview_text(&self) -> Cow<'_, str> {
        line_endings(&self.text, self.git_crlf)
    }
}

fn hunks_crlf(hunks: &[Hunk]) -> bool {
    hunks
        .iter()
        .flat_map(|hunk| &hunk.lines)
        .any(|line| line.text.ends_with('\r'))
}

fn normalize(text: String) -> (String, bool) {
    if text.contains("\r\n") {
        (text.replace("\r\n", "\n"), true)
    } else {
        (text, false)
    }
}

fn line_endings(text: &str, crlf: bool) -> Cow<'_, str> {
    let normalized = if text.contains("\r\n") {
        Some(text.replace("\r\n", "\n"))
    } else {
        None
    };
    if crlf {
        Cow::Owned(normalized.as_deref().unwrap_or(text).replace('\n', "\r\n"))
    } else {
        normalized.map_or(Cow::Borrowed(text), Cow::Owned)
    }
}

fn hash_text(text: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    text.hash(&mut hasher);
    hasher.finish()
}

fn hash_bytes(bytes: &[u8]) -> u64 {
    let mut hasher = DefaultHasher::new();
    bytes.hash(&mut hasher);
    hasher.finish()
}

fn is_editable_source(source: FileSource) -> bool {
    matches!(
        source,
        FileSource::Conflicted | FileSource::Unstaged | FileSource::Untracked
    )
}

#[derive(Clone, Debug)]
pub enum NameAction {
    CreateBranch(Oid),
    CreateTag(Oid),
    RenameBranch(String),
}

#[derive(Clone, Debug)]
pub enum PushTarget {
    Branch,
    Tag(String),
}

pub struct OpenFile {
    pub path: String,
    pub source: FileSource,
    pub edit_source: FileSource,
    pub diff: Option<FileDiff>,
    pub edit: Option<EditState>,
    pub change: Option<usize>,
    pub jump: bool,
    pub contextual: Option<Arc<Vec<Hunk>>>,
    preferred_source: Option<FileSource>,
    pub(crate) diff_scroll: [Live<[f32; 2]>; 2],
    request: Option<u64>,
}

impl OpenFile {
    pub(crate) fn shows_editor(&self) -> bool {
        self.edit.is_some()
            && (self.preferred_source != Some(FileSource::Staged)
                || self.source != FileSource::Staged)
    }
}

pub struct RepoTab {
    pub path: PathBuf,
    pub name: String,
    worker: Worker,
    pub history: Option<Arc<History>>,
    pub working: Option<Arc<WorkingTree>>,
    pub refs_by_commit: HashMap<Oid, Vec<RefInfo>>,
    pub file_list_revision: u64,
    pub selection: Selection,
    pub detail: Option<CommitDetail>,
    detail_request: u64,
    pending: Vec<PendingCommand>,
    pub error: Option<GitError>,
    pub message: String,
    pub amend: bool,
    prefilled: Option<String>,
    pub filter: String,
    filtered: Option<(String, Vec<usize>)>,
    searched: String,
    search_match: Option<(Oid, usize)>,
    pub view: ListView,
    pub open_files: Vec<OpenFile>,
    pub active_file: Option<String>,
    pub(crate) folds: RepoFolds,
    pub(crate) overview_scroll: HashMap<Selection, Live<f32>>,
    pub(crate) history_scroll: Live<f32>,
    pub(crate) search_scroll: Live<f32>,
    pub scroll_to: Option<usize>,
    pub dialog: Option<Dialog>,
    unsaved: Option<Pending>,
    pub all_paths: Option<(Option<Oid>, Vec<String>)>,
    paths_requested: Option<Option<Oid>>,
    hunks: HashMap<u64, Arc<Vec<Hunk>>>,
    hunks_requested: HashSet<u64>,
    previews: HashSet<u64>,
    pub not_repo: bool,
}

impl RepoTab {
    pub(crate) fn open(
        wake: crate::git::worker::Wake,
        path: PathBuf,
        folds: RepoFolds,
        history_scroll: f32,
    ) -> Self {
        let mut worker = Worker::spawn(wake, path.clone());
        worker.send(Request::Refresh);
        Self {
            name: path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| path.display().to_string()),
            path,
            worker,
            history: None,
            working: None,
            refs_by_commit: HashMap::new(),
            file_list_revision: 0,
            selection: Selection::Working,
            detail: None,
            detail_request: 0,
            pending: Vec::new(),
            error: None,
            message: String::new(),
            amend: false,
            prefilled: None,
            filter: String::new(),
            filtered: None,
            searched: String::new(),
            search_match: None,
            view: ListView::Commits,
            open_files: Vec::new(),
            active_file: None,
            folds,
            overview_scroll: HashMap::from([(Selection::Working, Live::new(0.0))]),
            history_scroll: Live::new(history_scroll),
            search_scroll: Live::new(0.0),
            scroll_to: None,
            dialog: None,
            unsaved: None,
            all_paths: None,
            paths_requested: None,
            hunks: HashMap::new(),
            hunks_requested: HashSet::new(),
            previews: HashSet::new(),
            not_repo: false,
        }
    }

    pub fn poll(&mut self, now: f64) -> (bool, Option<Duration>) {
        let replies: Vec<_> = self.worker.poll().collect();
        let changed = !replies.is_empty();
        for reply in replies {
            let id = reply.id;
            let preview = self.previews.remove(&id);
            let pending = self
                .pending
                .iter()
                .position(|pending| pending.id == id)
                .map(|index| self.pending.remove(index));
            match reply.result {
                Ok(Response::History(history)) => self.set_history(history),
                Ok(Response::Working(working)) => self.set_working(working),
                Ok(Response::Commit(detail)) if id == self.detail_request => {
                    self.folds
                        .import_summary(SummaryArea::Commit, &detail.files);
                    self.detail = Some(*detail);
                    self.file_list_revision += 1;
                    self.prune_hunks();
                }
                Ok(Response::Commit(_)) => {}
                Ok(Response::File {
                    source,
                    diff,
                    text,
                    contextual,
                }) => {
                    self.apply_file(id, source, *diff, text, contextual);
                }
                Ok(Response::Preview {
                    source,
                    generation,
                    diff,
                    contextual,
                }) => self.apply_preview(id, source, generation, *diff, contextual),
                Ok(Response::Hunks { version, hunks }) => {
                    self.hunks_requested.remove(&version);
                    self.hunks.insert(version, hunks);
                }
                Ok(Response::Paths { commit, paths }) => {
                    self.all_paths = Some((commit, paths));
                    self.file_list_revision += 1;
                }
                Ok(Response::Done) => {
                    let Some(pending) = pending else {
                        continue;
                    };
                    if let Some(paths) = pending.clear {
                        self.clear_edits(&paths);
                    }
                    if let Some((message, amend)) = pending.commit_draft
                        && self.message == message
                        && self.amend == amend
                    {
                        self.message.clear();
                        self.amend = false;
                    }
                }
                Err(error) => self.fail(id, preview, error),
            }
        }
        (changed, self.schedule_previews(now))
    }

    fn apply_file(
        &mut self,
        id: u64,
        source: FileSource,
        diff: FileDiff,
        text: Option<String>,
        contextual: Arc<Vec<Hunk>>,
    ) {
        let hunks = match &diff.body {
            DiffBody::Text(hunks) => Some(hunks.clone()),
            _ => None,
        };
        let editable = self.editable_source(&diff.path);
        let Some(file) = self
            .open_files
            .iter_mut()
            .find(|file| file.path == diff.path && file.source == source)
        else {
            if let Some(file) = self
                .open_files
                .iter_mut()
                .find(|file| file.request == Some(id))
            {
                file.request = None;
            }
            return;
        };
        if file.request != Some(id) {
            return;
        }
        file.request = None;
        if file.diff.is_none() {
            file.change = None;
            file.jump = true;
        }
        let version_changed = file
            .diff
            .as_ref()
            .is_none_or(|previous| previous.version != diff.version);
        file.diff = Some(diff);
        {
            file.contextual = Some(contextual.clone());
        }
        if !is_editable_source(source) {
            if file.edit.as_ref().is_some_and(|edit| edit.dirty) {
                if let Some(editable) = editable
                    && file.edit_source != editable
                {
                    file.edit_source = editable;
                    if let Some(edit) = &mut file.edit {
                        edit.invalidate_preview();
                    }
                }
            } else {
                file.edit = None;
                file.edit_source = source;
            }
            return;
        }
        if file.edit.as_ref().is_some_and(|edit| edit.dirty) {
            if let Some(edit) = &mut file.edit {
                edit.disk_changed = match &text {
                    Some(text) => edit.disk != Some(DiskState::from_bytes(Some(text.as_bytes()))),
                    None => edit.disk.is_some(),
                };
                if !edit.disk_changed || version_changed {
                    edit.disk_changed_dismissed = false;
                }
            }
            if let Some(editable) = editable
                && file.edit_source != editable
            {
                file.edit_source = editable;
                if let Some(edit) = &mut file.edit {
                    edit.invalidate_preview();
                }
            }
            return;
        }
        match (text, hunks) {
            (Some(text), Some(hunks)) => {
                let edit = match file.edit.take() {
                    Some(mut edit) => {
                        edit.load(text, hunks);
                        edit
                    }
                    None => EditState::new(text, hunks),
                };
                let edit = EditState {
                    contextual: Some(contextual),
                    ..edit
                };
                file.edit = Some(edit);
                file.edit_source = source;
            }
            _ => {
                file.edit = None;
                file.edit_source = source;
            }
        }
    }

    fn apply_preview(
        &mut self,
        id: u64,
        source: FileSource,
        generation: u64,
        diff: FileDiff,
        contextual: Arc<Vec<Hunk>>,
    ) {
        let Some(file) = self.open_files.iter_mut().find(|file| {
            file.edit.as_ref().is_some_and(|edit| {
                matches!(edit.preview_state, PreviewState::Sent { id: sent, .. } if sent == id)
            })
        }) else {
            return;
        };
        let Some(edit) = &mut file.edit else {
            return;
        };
        let PreviewState::Sent {
            generation: sent,
            source: sent_source,
            ..
        } = edit.preview_state
        else {
            return;
        };
        edit.preview_state = PreviewState::Stale;
        if sent != generation || sent_source != source {
            return;
        }
        if file.path != diff.path || file.edit_source != source || !is_editable_source(source) {
            return;
        }
        if edit.generation != generation {
            return;
        }
        edit.preview_error = None;
        match diff.body {
            DiffBody::Text(hunks) => {
                edit.set_preview(hunks);
                {
                    edit.contextual = Some(contextual);
                }
                edit.preview_state = PreviewState::Current;
            }
            DiffBody::TooLarge => {
                edit.preview_state = PreviewState::Failed;
                edit.preview_error = Some(GitError::new(crate::fl!("file-too-large")));
            }
            DiffBody::Binary | DiffBody::Pending => {
                edit.preview_state = PreviewState::Failed;
            }
        }
    }

    fn fail(&mut self, id: u64, preview: bool, error: GitError) {
        for file in &mut self.open_files {
            let Some(edit) = &mut file.edit else {
                continue;
            };
            let PreviewState::Sent {
                id: sent,
                generation,
                source,
            } = edit.preview_state
            else {
                continue;
            };
            if sent != id {
                continue;
            }
            edit.preview_state = PreviewState::Stale;
            if edit.generation == generation && file.edit_source == source {
                edit.preview_state = PreviewState::Failed;
                edit.preview_error = Some(error);
            }
            return;
        }
        if preview {
            return;
        }
        if let Some(file) = self
            .open_files
            .iter_mut()
            .find(|file| file.request == Some(id))
        {
            file.request = None;
        }
        if error.missing_repository && self.history.is_none() {
            self.not_repo = true;
            self.pending.clear();
        } else {
            self.error = Some(error);
        }
    }

    fn schedule_previews(&mut self, now: f64) -> Option<Duration> {
        let mut next: Option<Duration> = None;
        let worker = &mut self.worker;
        for file in &mut self.open_files {
            let Some(edit) = &mut file.edit else {
                continue;
            };
            if !is_editable_source(file.edit_source) {
                continue;
            }
            match edit.preview_state {
                PreviewState::Sent { .. } | PreviewState::Failed => continue,
                PreviewState::Current if edit.preview.is_some() => continue,
                _ => {}
            }
            let wait = PREVIEW_DELAY - (now - edit.last_edit);
            if wait > 0.0 {
                let wait = Duration::from_secs_f64(wait);
                next = Some(next.map_or(wait, |previous| previous.min(wait)));
                continue;
            }
            let id = worker.send(Request::Preview {
                source: file.edit_source,
                path: file.path.clone(),
                text: edit.preview_text().into_owned(),
                generation: edit.generation,
            });
            edit.preview_state = PreviewState::Sent {
                id,
                generation: edit.generation,
                source: file.edit_source,
            };
            self.previews.insert(id);
        }
        next
    }

    fn set_history(&mut self, history: Arc<History>) {
        self.folds.import_refs(&history);
        self.refs_by_commit.clear();
        for r in &history.refs {
            self.refs_by_commit
                .entry(r.target)
                .or_default()
                .push(r.clone());
        }
        self.filtered = None;
        self.history = Some(history);
        self.prune_hunks();
    }

    fn set_working(&mut self, working: Arc<WorkingTree>) {
        for (area, files) in [
            (SummaryArea::Conflicted, working.conflicts.as_slice()),
            (SummaryArea::Unstaged, working.unstaged.as_slice()),
            (SummaryArea::Staged, working.staged.as_slice()),
            (SummaryArea::Untracked, working.untracked.as_slice()),
        ] {
            self.folds.import_summary(area, files);
        }
        if working.in_progress.is_some() {
            self.amend = false;
        }
        let prepared = working
            .in_progress
            .as_ref()
            .and_then(|op| op.message.clone());
        let was = self
            .working
            .as_ref()
            .is_some_and(|w| w.in_progress.is_some());
        match prepared {
            Some(message) => {
                if self.message.trim().is_empty()
                    && self.prefilled.as_deref() != Some(message.as_str())
                {
                    self.message = message.clone();
                    self.prefilled = Some(message);
                }
            }
            None if was && self.prefilled.as_deref() == Some(self.message.trim()) => {
                self.message.clear();
                self.prefilled = None;
            }
            None => {}
        }
        self.working = Some(working);
        if self.selection == Selection::Working {
            self.file_list_revision += 1;
        }
        self.prune_hunks();
        if self.paths_requested == Some(None) {
            self.paths_requested = None;
        }
        if self.selection == Selection::Working {
            let paths: Vec<String> = self.open_files.iter().map(|f| f.path.clone()).collect();
            for path in paths {
                self.load_file(&path);
            }
        }
    }

    pub fn busy(&self) -> bool {
        !self.pending.is_empty() || (self.history.is_none() && !self.not_repo)
    }

    pub fn cached_hunks(&self, version: u64) -> Option<&[Hunk]> {
        self.hunks.get(&version).map(|hunks| hunks.as_slice())
    }

    pub fn summary_groups(&self) -> impl Iterator<Item = (FileSource, &[FileDiff])> {
        let mut groups = [None; 4];
        match self.selection {
            Selection::Working => {
                if let Some(work) = &self.working {
                    groups = [
                        Some((FileSource::Conflicted, work.conflicts.as_slice())),
                        Some((FileSource::Unstaged, work.unstaged.as_slice())),
                        Some((FileSource::Staged, work.staged.as_slice())),
                        Some((FileSource::Untracked, work.untracked.as_slice())),
                    ];
                }
            }
            Selection::Commit(id) => {
                if let Some(detail) = &self.detail {
                    groups[0] = Some((FileSource::Commit(id), detail.files.as_slice()));
                }
            }
        }
        groups
            .into_iter()
            .flatten()
            .filter(|(_, files)| !files.is_empty())
    }

    pub fn summary_section_open(&self, source: FileSource, count: usize) -> bool {
        self.folds
            .sections
            .get(&SummaryArea::from(source))
            .copied()
            .unwrap_or(matches!(source, FileSource::Commit(_)) || count <= LAZY_LIMIT)
    }

    pub fn set_summary_section_open(&mut self, source: FileSource, open: bool) {
        self.folds.sections.insert(source.into(), open);
    }

    pub fn summary_file_open(&self, source: FileSource, file: &FileDiff, total: usize) -> bool {
        self.folds
            .files
            .get(&SummaryArea::from(source))
            .and_then(|files| files.get(&file.path))
            .copied()
            .unwrap_or_else(|| default_open(total, file.stats()))
    }

    pub fn set_summary_file_open(&mut self, source: FileSource, path: String, open: bool) {
        self.folds
            .files
            .entry(source.into())
            .or_default()
            .insert(path, open);
    }

    pub fn set_summary_folds(&mut self, open: bool) {
        for (source, files) in self
            .summary_groups()
            .map(|(source, files)| {
                (
                    source,
                    files
                        .iter()
                        .map(|file| file.path.clone())
                        .collect::<Vec<_>>(),
                )
            })
            .collect::<Vec<_>>()
        {
            self.folds
                .files
                .entry(source.into())
                .or_default()
                .extend(files.into_iter().map(|path| (path, open)));
        }
    }

    pub fn summary_hunks<'a>(&'a self, file: &'a FileDiff) -> Option<&'a [Hunk]> {
        self.file_hunks(file).map(|hunks| hunks.as_slice())
    }

    pub fn file_hunks<'a>(&'a self, file: &'a FileDiff) -> Option<&'a Arc<Vec<Hunk>>> {
        match &file.body {
            DiffBody::Text(hunks) => Some(hunks),
            DiffBody::Pending => self.hunks.get(&file.version),
            _ => None,
        }
    }

    pub(crate) fn missing_summary_hunks(&self) -> impl Iterator<Item = (FileSource, &FileDiff)> {
        let total = self.summary_groups().map(|(_, files)| files.len()).sum();
        self.summary_groups()
            .filter(|&(source, files)| self.summary_section_open(source, files.len()))
            .flat_map(|(source, files)| files.iter().map(move |file| (source, file)))
            .filter(move |&(source, file)| {
                matches!(file.body, DiffBody::Pending)
                    && !self.hunks.contains_key(&file.version)
                    && self.summary_file_open(source, file, total)
            })
    }

    pub fn request_summary_hunks(&mut self) {
        let requested: Vec<_> = self
            .missing_summary_hunks()
            .filter(|(_, file)| !self.hunks_requested.contains(&file.version))
            .map(|(source, file)| (source, file.clone()))
            .collect();
        for (source, file) in requested {
            self.hunks(source, &file);
        }
    }

    pub fn hunks(&mut self, source: FileSource, file: &FileDiff) -> Option<Arc<Vec<Hunk>>> {
        if let DiffBody::Text(hunks) = &file.body {
            return Some(hunks.clone());
        }
        if let Some(hunks) = self.hunks.get(&file.version) {
            return Some(hunks.clone());
        }
        if self.hunks_requested.insert(file.version) {
            self.worker.send(Request::Hunks {
                source,
                path: file.path.clone(),
                version: file.version,
            });
        }
        None
    }

    fn prune_hunks(&mut self) {
        let mut versions = HashSet::new();
        if let Some(working) = &self.working {
            versions.extend(
                working
                    .conflicts
                    .iter()
                    .chain(&working.unstaged)
                    .chain(&working.staged)
                    .chain(&working.untracked)
                    .map(|file| file.version),
            );
        }
        if let Some(detail) = &self.detail {
            versions.extend(detail.files.iter().map(|file| file.version));
        }
        self.hunks.retain(|version, _| versions.contains(version));
        self.hunks_requested
            .retain(|version| versions.contains(version));
    }

    pub fn refresh(&mut self) {
        for file in &mut self.open_files {
            if let Some(edit) = &mut file.edit
                && matches!(
                    edit.preview_state,
                    PreviewState::Sent { .. } | PreviewState::Failed
                )
            {
                edit.preview_state = PreviewState::Stale;
            }
        }
        self.worker.send(Request::Refresh);
    }

    pub fn open_error(&self) -> Option<&GitError> {
        self.error.as_ref().filter(|_| self.history.is_none())
    }

    pub fn unavailable(&self) -> bool {
        self.not_repo || self.open_error().is_some()
    }

    pub(crate) fn retry_open(&mut self, wake: crate::git::worker::Wake) {
        self.worker = Worker::spawn(wake, self.path.clone());
        self.not_repo = false;
        self.error = None;
        self.refresh();
    }

    pub fn pull(&mut self) {
        let mode = match &self.history {
            Some(history) if history.pull_configured => PullMode::Configured,
            _ => PullMode::FastForward,
        };
        self.run(Command::Pull(mode));
    }

    pub fn push(&mut self) {
        let Some(history) = &self.history else {
            return;
        };
        let branch = match &history.head {
            Head::Branch(name) => Some(name.clone()),
            _ => None,
        };
        let has_upstream = branch
            .as_deref()
            .is_some_and(|name| history.local(name).is_some_and(|r| r.upstream.is_some()));
        let remotes = history.remotes.clone();
        match branch {
            Some(_) if !has_upstream => match remotes.as_slice() {
                [] => self.run(Command::Push {
                    force: false,
                    set_upstream: None,
                }),
                [remote] => self.run(Command::Push {
                    force: false,
                    set_upstream: Some(remote.clone()),
                }),
                _ => {
                    self.dialog = Some(Dialog::Remote {
                        remotes,
                        target: PushTarget::Branch,
                    });
                }
            },
            _ => self.run(Command::Push {
                force: false,
                set_upstream: None,
            }),
        }
    }

    pub fn push_tag(&mut self, tag: &str) {
        let Some(history) = &self.history else {
            return;
        };
        let remotes = history.remotes.clone();
        match remotes.as_slice() {
            [] => self.run(Command::PushTag {
                remote: None,
                tag: tag.to_owned(),
            }),
            [remote] => self.run(Command::PushTag {
                remote: Some(remote.clone()),
                tag: tag.to_owned(),
            }),
            _ => {
                self.dialog = Some(Dialog::Remote {
                    remotes,
                    target: PushTarget::Tag(tag.to_owned()),
                });
            }
        }
    }

    pub fn integrate(&mut self, command: Command) {
        if self.has_uncommitted_changes() {
            self.dialog = Some(Dialog::Autostash {
                command,
                autostash: true,
            });
        } else {
            self.run(command);
        }
    }

    pub fn run(&mut self, command: Command) {
        let policy = command_policy(&command);
        let clear = match self.apply_policy(policy) {
            Ok(clear) => clear,
            Err(error) => {
                self.error = Some(error);
                return;
            }
        };
        let commit_draft =
            matches!(&command, Command::Commit { .. }).then(|| (self.message.clone(), self.amend));
        self.error = None;
        let id = self.worker.send(Request::Run(command));
        self.pending.push(PendingCommand {
            id,
            clear,
            commit_draft,
        });
    }

    fn apply_policy(&mut self, policy: CommandPolicy) -> Result<Option<Vec<String>>, GitError> {
        match policy {
            CommandPolicy::None => Ok(None),
            CommandPolicy::SaveAll => {
                self.save_dirty()?;
                Ok(None)
            }
            CommandPolicy::SavePaths(paths) => {
                self.save_dirty_paths(&paths)?;
                Ok(None)
            }
            CommandPolicy::Clear(paths) => Ok(Some(paths)),
            CommandPolicy::SaveThenClear { save, clear } => {
                self.save_dirty_paths(&save)?;
                Ok(Some(clear))
            }
        }
    }

    fn save_dirty_paths(&mut self, paths: &[String]) -> Result<(), GitError> {
        let dirty = self
            .dirty_paths()
            .into_iter()
            .filter(|path| paths.contains(path))
            .collect::<Vec<_>>();
        for path in dirty {
            self.save_file(&path, false)?;
        }
        Ok(())
    }

    fn clear_edits(&mut self, paths: &[String]) {
        for file in &mut self.open_files {
            if paths.contains(&file.path) && file.edit.as_ref().is_some_and(|edit| edit.dirty) {
                file.edit = None;
            }
        }
    }

    pub fn has_dirty(&self) -> bool {
        self.dirty_files().next().is_some()
    }

    pub fn has_uncommitted_changes(&self) -> bool {
        self.has_dirty()
            || self
                .working
                .as_ref()
                .is_some_and(|working| !working.is_clean())
    }

    pub fn dirty_count(&self) -> usize {
        self.dirty_files().count()
    }

    fn dirty_files(&self) -> impl Iterator<Item = &OpenFile> {
        self.open_files
            .iter()
            .filter(|file| file.edit.as_ref().is_some_and(|edit| edit.dirty))
    }

    fn dirty_paths(&self) -> Vec<String> {
        self.dirty_files().map(|file| file.path.clone()).collect()
    }

    pub fn save_dirty(&mut self) -> Result<(), GitError> {
        let paths = self.dirty_paths();
        for path in paths {
            self.save_file(&path, false)?;
        }
        Ok(())
    }

    pub fn save_file(&mut self, path: &str, overwrite: bool) -> Result<(), GitError> {
        let Some(index) = self.open_files.iter().position(|file| file.path == path) else {
            return Err(GitError::new(path.to_owned()));
        };
        let dirty = self.open_files[index]
            .edit
            .as_ref()
            .is_some_and(|edit| edit.dirty);
        if !dirty {
            return Ok(());
        }
        let root = self
            .working
            .as_ref()
            .map(|working| working.root.clone())
            .ok_or_else(|| GitError::new(path.to_owned()))?;
        let full = worktree_path(&root, path)?;
        let oversized = std::fs::metadata(&full).is_ok_and(|meta| meta.len() > MAX_FILE);
        let current = if oversized {
            None
        } else {
            read_file(&full).map_err(|error| GitError::new(format!("{path}: {error}")))?
        };
        let state = DiskState::from_bytes(current.as_deref());
        let Some(edit) = &mut self.open_files[index].edit else {
            return Ok(());
        };
        if edit.disk != Some(state) && !overwrite {
            edit.disk_changed = true;
            edit.disk_changed_dismissed = false;
            return Err(GitError::new(format!(
                "{path}: {}",
                crate::fl!("file-changed-on-disk")
            )));
        }
        let output = edit.output();
        let disk = DiskState::from_bytes(Some(output.as_bytes()));
        write_file(&full, output.as_bytes())
            .map_err(|error| GitError::new(format!("{path}: {error}")))?;
        edit.set_saved();
        edit.disk = Some(disk);
        edit.disk_changed = false;
        edit.disk_changed_dismissed = false;
        edit.preview_error = None;
        if matches!(edit.preview_state, PreviewState::Failed) {
            edit.preview_state = PreviewState::Stale;
        }
        self.open_files[index].request = None;
        self.worker.send(Request::Refresh);
        Ok(())
    }

    pub fn reload_file(&mut self, path: &str) -> Result<(), GitError> {
        let root = self
            .working
            .as_ref()
            .map(|working| working.root.clone())
            .ok_or_else(|| GitError::new(path.to_owned()))?;
        let full = worktree_path(&root, path)?;
        let size = std::fs::metadata(&full)
            .map_err(|error| GitError::new(format!("{path}: {error}")))?
            .len();
        if size > MAX_FILE {
            return Err(GitError::new(format!(
                "{path}: {}",
                crate::fl!("file-too-large")
            )));
        }
        let bytes =
            std::fs::read(&full).map_err(|error| GitError::new(format!("{path}: {error}")))?;
        if bytes.len() as u64 > MAX_FILE {
            return Err(GitError::new(format!(
                "{path}: {}",
                crate::fl!("file-too-large")
            )));
        }
        let text = String::from_utf8(bytes)
            .map_err(|_| GitError::new(format!("{path}: invalid UTF-8")))?;
        let Some(file) = self.open_files.iter_mut().find(|file| file.path == path) else {
            return Err(GitError::new(path.to_owned()));
        };
        let Some(edit) = &mut file.edit else {
            return Err(GitError::new(path.to_owned()));
        };
        edit.reload(text);
        file.request = None;
        self.worker.send(Request::Refresh);
        Ok(())
    }

    pub fn resolve_unsaved(&mut self, choice: UnsavedChoice) {
        let Some(Dialog::Unsaved { mut paths, .. }) = self.dialog.take() else {
            return;
        };
        if choice == UnsavedChoice::Save
            && let Err(error) = self.save_dirty_paths(&paths)
        {
            let dirty = self.dirty_paths();
            paths.retain(|path| dirty.contains(path));
            self.dialog = Some(Dialog::Unsaved {
                paths,
                error: Some(error.message),
            });
            return;
        }
        let pending = self.unsaved.take();
        if choice != UnsavedChoice::Cancel {
            match pending {
                Some(Pending::Select(selection)) => self.select_now(selection),
                Some(Pending::FindCommit(id)) => {
                    self.visible_commits();
                    let at = self.commit_indices().and_then(|indices| {
                        self.history.as_ref().and_then(|history| {
                            indices
                                .iter()
                                .position(|&index| history.commits[index].id == id)
                        })
                    });
                    self.select_now(Selection::Commit(id));
                    self.search_match = at.map(|at| (id, at));
                    self.scroll_to = at.map(|at| at + 1);
                }
                Some(Pending::RevealCommit(id)) => self.reveal_now(id),
                Some(Pending::CloseFile(path)) => self.close_now(&path),
                None => {}
            }
        }
    }

    pub fn select(&mut self, selection: Selection) {
        if self.selection != selection && !self.prompt_unsaved(Pending::Select(selection)) {
            self.select_now(selection);
        }
    }

    fn prompt_unsaved(&mut self, pending: Pending) -> bool {
        let paths = self.dirty_paths();
        if paths.is_empty() {
            return false;
        }
        self.unsaved = Some(pending);
        self.dialog = Some(Dialog::Unsaved { paths, error: None });
        true
    }

    fn select_now(&mut self, selection: Selection) {
        if self.selection != selection {
            self.open_files.clear();
            self.active_file = None;
        }
        self.selection = selection;
        self.overview_scroll
            .entry(selection)
            .or_insert_with(|| Live::new(0.0));
        if let Selection::Commit(id) = selection
            && self.detail.as_ref().is_none_or(|d| d.id != id)
        {
            self.detail = None;
            self.detail_request = self.worker.send(Request::Commit(id));
        }
    }

    fn source_for(&self, path: &str) -> FileSource {
        match self.selection {
            Selection::Commit(id) => FileSource::Commit(id),
            Selection::Working => {
                let w = self.working.as_deref();
                let has = |files: Option<&Vec<FileDiff>>| {
                    files.is_some_and(|files| files.iter().any(|f| f.path == path))
                };
                if has(w.map(|w| &w.conflicts)) {
                    FileSource::Conflicted
                } else if has(w.map(|w| &w.unstaged)) {
                    FileSource::Unstaged
                } else if has(w.map(|w| &w.staged)) {
                    FileSource::Staged
                } else if has(w.map(|w| &w.untracked)) {
                    FileSource::Untracked
                } else {
                    FileSource::Unstaged
                }
            }
        }
    }

    fn editable_source(&self, path: &str) -> Option<FileSource> {
        if self.selection != Selection::Working {
            return None;
        }
        let working = self.working.as_deref()?;
        if working.conflicts.iter().any(|file| file.path == path) {
            Some(FileSource::Conflicted)
        } else if working.untracked.iter().any(|file| file.path == path) {
            Some(FileSource::Untracked)
        } else if working
            .unstaged
            .iter()
            .chain(&working.staged)
            .any(|file| file.path == path)
        {
            Some(FileSource::Unstaged)
        } else {
            None
        }
    }

    fn load_file(&mut self, path: &str) {
        let source = self
            .open_files
            .iter()
            .find(|file| file.path == path)
            .and_then(|file| file.preferred_source)
            .filter(|source| {
                self.summary_groups().any(|(area, files)| {
                    area == *source && files.iter().any(|file| file.path == path)
                })
            })
            .unwrap_or_else(|| self.source_for(path));
        let editable = self.editable_source(path);
        let id = self.worker.send(Request::File {
            source,
            path: path.to_owned(),
        });
        if let Some(file) = self.open_files.iter_mut().find(|file| file.path == path) {
            if file.source != source {
                file.diff = None;
            }
            file.source = source;
            let dirty = file.edit.as_ref().is_some_and(|edit| edit.dirty);
            if !dirty && !is_editable_source(source) {
                file.edit = None;
                file.edit_source = source;
                file.request = Some(id);
                return;
            }
            let edit_source = if dirty {
                editable.unwrap_or(file.edit_source)
            } else {
                source
            };
            file.edit_source = edit_source;
            if dirty && let Some(edit) = &mut file.edit {
                edit.invalidate_preview();
            }
            file.request = Some(id);
        }
    }

    pub fn open_file_in(&mut self, path: &str, preferred_source: Option<FileSource>) {
        if let Some(file) = self.open_files.iter_mut().find(|file| file.path == path) {
            if file.preferred_source != preferred_source {
                file.preferred_source = preferred_source;
                self.load_file(path);
            }
        } else {
            let source = self.source_for(path);
            self.open_files.push(OpenFile {
                path: path.to_owned(),
                source,
                edit_source: source,
                diff: None,
                edit: None,
                change: None,
                jump: false,
                contextual: None,
                preferred_source,
                diff_scroll: std::array::from_fn(|_| Live::new([0.0, 0.0])),
                request: None,
            });
            self.load_file(path);
        }
        self.active_file = Some(path.to_owned());
    }

    pub fn request_paths(&mut self) {
        let commit = match self.selection {
            Selection::Working => None,
            Selection::Commit(id) => Some(id),
        };
        if self.paths_requested != Some(commit) {
            self.paths_requested = Some(commit);
            self.worker.send(Request::Paths(commit));
        }
    }

    pub fn paths(&self) -> Option<&[String]> {
        let commit = match self.selection {
            Selection::Working => None,
            Selection::Commit(id) => Some(id),
        };
        self.all_paths
            .as_ref()
            .filter(|(c, _)| *c == commit)
            .map(|(_, paths)| paths.as_slice())
    }

    pub fn close_file(&mut self, path: &str) {
        if self
            .open_files
            .iter()
            .find(|file| file.path == path)
            .and_then(|file| file.edit.as_ref())
            .is_some_and(|edit| edit.dirty)
        {
            self.unsaved = Some(Pending::CloseFile(path.to_owned()));
            self.dialog = Some(Dialog::Unsaved {
                paths: vec![path.to_owned()],
                error: None,
            });
            return;
        }
        self.close_now(path);
    }

    fn close_now(&mut self, path: &str) {
        self.open_files.retain(|f| f.path != path);
        if self.active_file.as_deref() == Some(path) {
            self.active_file = None;
        }
    }

    pub fn reveal(&mut self, id: Oid) {
        if self.selection != Selection::Commit(id) && self.prompt_unsaved(Pending::RevealCommit(id))
        {
            return;
        }
        self.reveal_now(id);
    }

    fn reveal_now(&mut self, id: Oid) {
        self.view = ListView::Commits;
        self.filter.clear();
        if self.selection != Selection::Commit(id) {
            self.select_now(Selection::Commit(id));
        }
        if let Some(history) = &self.history {
            self.scroll_to = history
                .commits
                .iter()
                .position(|c| c.id == id)
                .map(|i| i + 1);
        }
    }

    pub fn head_branch(&self) -> Option<&str> {
        match &self.history.as_ref()?.head {
            Head::Branch(name) => Some(name),
            _ => None,
        }
    }

    pub fn visible_commits(&mut self) -> Option<&[usize]> {
        let history = self.history.as_ref()?;
        let query = self.filter.trim().to_lowercase();
        if query.is_empty() {
            self.searched.clear();
            self.search_match = None;
            return None;
        }
        if query != self.searched {
            self.searched.clone_from(&query);
            self.search_match = None;
            self.scroll_to = Some(0);
        }
        if self.filtered.as_ref().is_none_or(|(q, _)| *q != query) {
            let hits: Vec<_> = history
                .commits
                .iter()
                .enumerate()
                .filter(|(_, c)| {
                    c.summary.to_lowercase().contains(&query)
                        || c.author.to_lowercase().contains(&query)
                        || c.id.to_string().starts_with(&query)
                })
                .map(|(i, _)| i)
                .collect();
            if let Some((id, previous)) = self.search_match {
                let at = hits
                    .iter()
                    .position(|&index| history.commits[index].id == id);
                self.search_match = at.map(|at| (id, at));
                if let Some(at) = at
                    && at != previous
                    && self.selection == Selection::Commit(id)
                {
                    self.scroll_to = Some(at + 1);
                }
            }
            self.filtered = Some((query, hits));
        }
        self.filtered.as_ref().map(|(_, hits)| hits.as_slice())
    }

    pub fn commit_indices(&self) -> Option<&[usize]> {
        if self.filter.trim().is_empty() {
            return None;
        }
        self.filtered
            .as_ref()
            .map(|(_, indices)| indices.as_slice())
    }

    pub fn match_position(&self) -> Option<(Option<usize>, usize)> {
        let count = self.commit_indices()?.len();
        Some((
            self.search_match
                .filter(|&(_, index)| index < count)
                .map(|(_, index)| index + 1),
            count,
        ))
    }

    pub fn next_match(&mut self, step: isize) {
        self.visible_commits();
        let Some(hits) = self.commit_indices() else {
            return;
        };
        if hits.is_empty() {
            return;
        }
        let len = hits.len() as isize;
        let at = self
            .search_match
            .map_or(if step < 0 { len - 1 } else { 0 }, |(_, at)| {
                (at as isize + step).rem_euclid(len)
            }) as usize;
        let Some(id) = self.history.as_ref().map(|h| h.commits[hits[at]].id) else {
            return;
        };
        let selection = Selection::Commit(id);
        if self.selection != selection && self.prompt_unsaved(Pending::FindCommit(id)) {
            return;
        }
        self.select_now(selection);
        self.search_match = Some((id, at));
        self.scroll_to = Some(at + 1);
    }
}
