use std::collections::BTreeMap;
use std::hash::{BuildHasher, Hash, Hasher};
use std::path::{Path, PathBuf};

use ahash::RandomState;
use serde::{Deserialize, de::DeserializeOwned};

use crate::design::size;
use crate::model::RefKind;

use super::folds::{RepoFolds, SummaryArea};
use super::window::SavedWindow;
use super::{Settings, Theme};

#[derive(Hash)]
enum Toggle {
    Tree,
    All,
    Wrap,
    Split,
}

#[derive(Deserialize)]
struct Memory {
    #[serde(default)]
    options: Options,
    #[serde(default)]
    data: Widgets,
}

#[derive(Default, Deserialize)]
struct Options {
    #[serde(default)]
    theme_preference: Theme,
    #[serde(default)]
    zoom_factor: f64,
}

impl Options {
    fn zoom(&self) -> Option<f64> {
        (self.zoom_factor.is_finite() && self.zoom_factor > 0.0).then_some(self.zoom_factor)
    }
}

#[derive(Default, Deserialize)]
struct Widgets(Vec<(u64, Record)>);

#[derive(Deserialize)]
struct Record {
    type_id: TypeId,
    ron: String,
}

#[derive(Deserialize)]
struct TypeId(u64);

#[derive(Deserialize)]
struct Panel {
    outer_rect: Rect,
}

#[derive(Deserialize)]
struct Rect {
    min: Point,
    max: Point,
}

#[derive(Deserialize)]
struct Point {
    x: f32,
}

#[derive(Deserialize)]
struct Fold {
    open: bool,
}

#[derive(Deserialize)]
struct Scroll {
    offset: VerticalPoint,
}

#[derive(Deserialize)]
struct VerticalPoint {
    y: f32,
}

#[derive(Deserialize)]
struct WindowSettings {
    normal_geometry: WindowGeometry,
    #[serde(default)]
    maximized: bool,
    #[serde(default)]
    fullscreen: bool,
}

#[derive(Deserialize)]
struct WindowGeometry {
    outer_position_pixels: Option<WindowPoint>,
    scale_factor: f64,
    inner_size_points: WindowPoint,
}

#[derive(Deserialize)]
struct WindowPoint {
    x: f64,
    y: f64,
}

impl Widgets {
    fn get<T: DeserializeOwned>(&self, id: u64) -> Option<T> {
        self.0.iter().find_map(|(key, record)| {
            if key ^ record.type_id.0 == id {
                ron::from_str(&record.ron).ok()
            } else {
                None
            }
        })
    }

    fn panel_width(&self, id: u64) -> Option<f32> {
        let panel = self.get::<Panel>(id)?;
        let width = panel.outer_rect.max.x - panel.outer_rect.min.x;
        (width.is_finite() && width > 0.0).then_some(width)
    }

    fn folds(&self) -> impl Iterator<Item = (u64, bool)> + '_ {
        self.0.iter().filter_map(|(key, record)| {
            let fold = ron::from_str::<Fold>(&record.ron).ok()?;
            Some((key ^ record.type_id.0, fold.open))
        })
    }
}

fn root() -> u64 {
    RandomState::with_seeds(1, 2, 3, 4)
        .hash_one((u64::MAX, "__top_ui"))
        .max(1)
}

fn salt(source: impl Hash) -> u64 {
    RandomState::with_seeds(5, 6, 7, 8).hash_one(&source).max(1)
}

pub(crate) fn child(parent: u64, source: impl Hash) -> u64 {
    let mut hasher = RandomState::with_seeds(1, 2, 3, 4).build_hasher();
    hasher.write_u64(parent);
    hasher.write_u64(salt(source));
    hasher.finish().max(1)
}

fn anonymous_ui(parent: u64) -> u64 {
    child(parent, salt("child"))
}

fn workspace() -> u64 {
    anonymous_ui(anonymous_ui(root()))
}

fn list_scope() -> u64 {
    let workspace = workspace();
    let commit_panel = child(workspace, "commit-list");
    let panel_content = anonymous_ui(child(workspace, salt(commit_panel)));
    let card = anonymous_ui(panel_content);
    anonymous_ui(card)
}

pub(crate) fn file_group_id(group: &str) -> u64 {
    let scroll_content = anonymous_ui(list_scope());
    let content_margin = anonymous_ui(scroll_content);
    child(content_margin, ("files", group))
}

fn sidebar_scope() -> u64 {
    let root = root();
    let panel = child(root, "sidebar");
    let panel_content = anonymous_ui(child(root, salt(panel)));
    let scroll_content = anonymous_ui(panel_content);
    let content_margin = anonymous_ui(scroll_content);
    anonymous_ui(content_margin)
}

pub(super) fn ref_group_id(kind: RefKind) -> u64 {
    child(sidebar_scope(), ("section", kind as u8))
}

pub(super) fn stash_group_id() -> u64 {
    child(sidebar_scope(), ("section", "stashes"))
}

pub(super) fn summary_group_id(area: SummaryArea) -> u64 {
    if area == SummaryArea::Commit {
        child(u64::MAX, "summary-commit")
    } else {
        child(u64::MAX, ("summary-area", area))
    }
}

pub(super) fn summary_file_id(area: SummaryArea, path: &str) -> u64 {
    child(
        u64::MAX,
        (
            "diff-section",
            path,
            (area != SummaryArea::Commit).then_some(area),
        ),
    )
}

fn attach_repo_folds(data: &Widgets, path: &Path, repositories: &mut BTreeMap<PathBuf, RepoFolds>) {
    let mut folds = data.folds().peekable();
    if folds.peek().is_some() {
        let repo = repositories.entry(path.to_owned()).or_default();
        for (id, open) in folds {
            repo.legacy.entry(id).or_insert(open);
        }
    }
}

fn attach_history_scroll(data: &Widgets, path: &Path, settings: &mut Settings) {
    let list = list_scope();
    let table = child(list, salt("commits"));
    let scroll = child(list, salt(child(table, "__scroll_area")));
    if let Some(Scroll { offset }) = data.get(scroll)
        && offset.y.is_finite()
        && offset.y > 0.0
    {
        settings
            .history_scroll
            .entry(path.to_owned())
            .or_insert(offset.y);
    }
}

pub(super) fn import_repo_view(serialized: &str, path: &Path, settings: &mut Settings) {
    if let Ok(memory) = ron::from_str::<Memory>(serialized) {
        if !settings.legacy_repo_folds_imported {
            attach_repo_folds(&memory.data, path, &mut settings.repo_folds);
        }
        if !settings.legacy_history_scroll_imported {
            attach_history_scroll(&memory.data, path, settings);
        }
    }
}

fn parse_window(serialized: &str, zoom: f64) -> Option<SavedWindow> {
    let saved: WindowSettings = ron::from_str(serialized).ok()?;
    let geometry = saved.normal_geometry;
    let scale = geometry.scale_factor;
    if !scale.is_finite() || scale <= 0.0 {
        return None;
    }
    let physical_scale = scale * zoom;
    let width = (geometry.inner_size_points.x * physical_scale).round();
    let height = (geometry.inner_size_points.y * physical_scale).round();
    let valid = 1.0..=f64::from(i32::MAX);
    if !valid.contains(&width) || !valid.contains(&height) {
        return None;
    }
    Some(SavedWindow {
        position: geometry
            .outer_position_pixels
            .filter(|p| p.x.is_finite() && p.y.is_finite())
            .map(|p| (p.x.round() as i32, p.y.round() as i32)),
        content_size: (width as u32, height as u32),
        scale,
        maximized: saved.maximized,
        full_screen: saved.fullscreen,
    })
}

pub(super) fn zoom_factor(serialized: &str) -> Option<f32> {
    ron::from_str::<Memory>(serialized)
        .ok()?
        .options
        .zoom()
        .map(|zoom| zoom as f32)
}

pub(super) fn apply(serialized: Option<&str>, window: Option<&str>, settings: &mut Settings) {
    settings.legacy_repo_folds_imported = true;
    settings.legacy_history_scroll_imported = true;
    let memory = serialized.and_then(|data| ron::from_str::<Memory>(data).ok());
    let zoom = memory
        .as_ref()
        .and_then(|memory| memory.options.zoom())
        .unwrap_or(1.0);
    settings.zoom = Some(zoom as f32);
    if settings.window.is_none() {
        settings.window = window.and_then(|data| parse_window(data, zoom));
    }
    let Some(memory) = memory else {
        return;
    };
    settings.theme = memory.options.theme_preference;
    for (toggle, value) in [
        (Toggle::Tree, &mut settings.file_tree),
        (Toggle::All, &mut settings.all_files),
        (Toggle::Wrap, &mut settings.diff_wrap),
        (Toggle::Split, &mut settings.diff_split),
    ] {
        if let Some(saved) = memory.data.get(child(u64::MAX, ("toggle", toggle))) {
            *value = saved;
        }
    }
    if let Some(width) = memory.data.panel_width(child(root(), "sidebar")) {
        settings.sidebar_width = width.clamp(size::SIDEBAR_MIN, size::SIDEBAR_MAX);
    }
    if let Some(width) = memory.data.panel_width(child(workspace(), "commit-list")) {
        settings.list_width = width.max(size::LIST_MIN);
    }
    if let Some(path) = settings
        .repos
        .get(settings.active)
        .or(settings.repos.last())
        .cloned()
    {
        let folds: std::collections::BTreeSet<_> = memory
            .data
            .folds()
            .filter_map(|(id, open)| (!open).then_some(id))
            .collect();
        if !folds.is_empty() {
            settings.legacy_file_folds.insert(path.clone(), folds);
        }
        attach_repo_folds(&memory.data, &path, &mut settings.repo_folds);
        attach_history_scroll(&memory.data, &path, settings);
    }
}
