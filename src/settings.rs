use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

pub(crate) mod folds;
pub(crate) mod legacy;
pub(crate) mod window;

const MIN_ZOOM: f32 = 0.2;
const MAX_ZOOM: f32 = 5.0;

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Settings {
    pub repos: Vec<PathBuf>,
    pub active: usize,
    pub recent: Vec<PathBuf>,
    pub language: Option<String>,
    pub sidebar: bool,
    pub sidebar_width: f32,
    pub list_width: f32,
    pub theme: Theme,
    pub zoom: Option<f32>,
    pub all_files: bool,
    pub file_tree: bool,
    pub file_folds: BTreeMap<PathBuf, BTreeSet<String>>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub legacy_file_folds: BTreeMap<PathBuf, BTreeSet<u64>>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub repo_folds: BTreeMap<PathBuf, folds::RepoFolds>,
    pub legacy_repo_folds_imported: bool,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub history_scroll: BTreeMap<PathBuf, f32>,
    pub legacy_history_scroll_imported: bool,
    pub diff_wrap: bool,
    pub diff_split: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub window: Option<window::SavedWindow>,
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Theme {
    #[default]
    System,
    Light,
    Dark,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            repos: Vec::new(),
            active: 0,
            recent: Vec::new(),
            language: None,
            sidebar: true,
            sidebar_width: crate::design::size::SIDEBAR,
            list_width: crate::design::size::LIST,
            theme: Theme::System,
            zoom: None,
            all_files: false,
            file_tree: false,
            file_folds: BTreeMap::new(),
            legacy_file_folds: BTreeMap::new(),
            repo_folds: BTreeMap::new(),
            legacy_repo_folds_imported: false,
            history_scroll: BTreeMap::new(),
            legacy_history_scroll_imported: false,
            diff_wrap: false,
            diff_split: false,
            window: None,
        }
    }
}

impl Settings {
    pub fn zoom(&self) -> f32 {
        self.zoom
            .filter(|zoom| zoom.is_finite() && *zoom > 0.0)
            .unwrap_or(1.0)
            .clamp(MIN_ZOOM, MAX_ZOOM)
    }

    pub fn step_zoom(&mut self, steps: f32) {
        let next = (self.zoom() * 10.0 + steps).round() / 10.0;
        self.zoom = Some(next.clamp(MIN_ZOOM, MAX_ZOOM));
    }
}

pub(crate) mod storage {
    use std::collections::HashMap;
    use std::path::{Path, PathBuf};

    use super::Settings;

    const SETTINGS_KEY: &str = "app";

    pub(crate) fn paths() -> Option<(PathBuf, PathBuf)> {
        let legacy = if let Some(path) = std::env::var_os("BREZZA_STORAGE") {
            PathBuf::from(path)
        } else {
            roaming_data()?.join("brezza").join("data").join("app.ron")
        };
        let preview = legacy.with_extension("rune.ron");
        Some((preview, legacy))
    }

    pub(crate) fn load(preview: &Path, legacy_path: &Path) -> Option<Settings> {
        let settings = entries(preview)
            .and_then(|entries| ron::from_str::<Settings>(entries.get(SETTINGS_KEY)?).ok());
        let Some(mut settings) = settings else {
            return load_legacy(legacy_path);
        };
        let legacy = if !settings.legacy_repo_folds_imported
            || !settings.legacy_history_scroll_imported
            || settings.zoom.is_none()
        {
            entries(legacy_path)
        } else {
            None
        };
        let memory = legacy
            .as_ref()
            .and_then(|entries| entries.get("egui"))
            .map(String::as_str);
        if settings.zoom.is_none() {
            settings.zoom = Some(memory.and_then(super::legacy::zoom_factor).unwrap_or(1.0));
        }
        if !settings.legacy_repo_folds_imported || !settings.legacy_history_scroll_imported {
            if let Some(entries) = legacy.as_ref()
                && let Some(original) = entries
                    .get(SETTINGS_KEY)
                    .and_then(|data| ron::from_str::<Settings>(data).ok())
                && let Some(repo) = original
                    .repos
                    .get(original.active)
                    .or(original.repos.last())
                && let Some(memory) = memory
            {
                super::legacy::import_repo_view(memory, repo, &mut settings);
            }
            settings.legacy_repo_folds_imported = true;
            settings.legacy_history_scroll_imported = true;
        }
        Some(settings)
    }

    fn load_legacy(path: &Path) -> Option<Settings> {
        let entries = entries(path)?;
        let settings = entries
            .get(SETTINGS_KEY)
            .and_then(|data| ron::from_str(data).ok());
        let memory = entries.get("egui").map(String::as_str);
        let window = entries.get("window").map(String::as_str);
        if settings.is_none() && memory.is_none() && window.is_none() {
            return None;
        }
        let mut settings = settings.unwrap_or_default();
        super::legacy::apply(memory, window, &mut settings);
        Some(settings)
    }

    fn entries(path: &Path) -> Option<HashMap<String, String>> {
        let serialized = std::fs::read_to_string(path).ok()?;
        ron::from_str(&serialized).ok()
    }

    pub(crate) fn save(path: &Path, settings: &Settings) -> Result<(), String> {
        let data = ron::to_string(settings).map_err(|err| err.to_string())?;
        let entries = HashMap::from([(SETTINGS_KEY, data)]);
        let serialized = ron::to_string(&entries).map_err(|err| err.to_string())?;
        if let Some(parent) = path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
        {
            std::fs::create_dir_all(parent).map_err(|err| err.to_string())?;
        }
        crate::worktree::write_file(path, serialized.as_bytes()).map_err(|err| err.to_string())
    }

    #[cfg(windows)]
    fn roaming_data() -> Option<PathBuf> {
        use std::ffi::OsString;
        use std::os::windows::ffi::OsStringExt;
        use std::ptr::null_mut;

        use windows_sys::Win32::System::Com::CoTaskMemFree;
        use windows_sys::Win32::UI::Shell::{
            FOLDERID_RoamingAppData, KF_FLAG_DONT_VERIFY, SHGetKnownFolderPath,
        };

        let mut path = null_mut();
        unsafe {
            let result = SHGetKnownFolderPath(
                &FOLDERID_RoamingAppData,
                KF_FLAG_DONT_VERIFY as u32,
                0,
                &mut path,
            );
            let directory = if result >= 0 && !path.is_null() {
                let mut len = 0;
                while *path.add(len) != 0 {
                    len += 1;
                }
                let value = OsString::from_wide(std::slice::from_raw_parts(path, len));
                Some(value.into())
            } else {
                None
            };
            CoTaskMemFree(path.cast());
            directory
        }
    }

    #[cfg(not(windows))]
    fn roaming_data() -> Option<PathBuf> {
        None
    }
}
