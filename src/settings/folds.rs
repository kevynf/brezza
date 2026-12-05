use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::git::protocol::FileSource;
use crate::model::{FileDiff, History, RefKind};

use super::legacy;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Deserialize, Serialize)]
pub(crate) enum SummaryArea {
    Conflicted,
    Unstaged,
    Staged,
    Untracked,
    Commit,
}

impl From<FileSource> for SummaryArea {
    fn from(source: FileSource) -> Self {
        match source {
            FileSource::Conflicted => Self::Conflicted,
            FileSource::Unstaged => Self::Unstaged,
            FileSource::Staged => Self::Staged,
            FileSource::Untracked => Self::Untracked,
            FileSource::Commit(_) => Self::Commit,
        }
    }
}

#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(default)]
pub(crate) struct RepoFolds {
    pub refs: BTreeMap<String, bool>,
    pub sections: BTreeMap<SummaryArea, bool>,
    pub files: BTreeMap<SummaryArea, BTreeMap<String, bool>>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub legacy: BTreeMap<u64, bool>,
}

impl RepoFolds {
    pub fn is_empty(&self) -> bool {
        self.refs.is_empty()
            && self.sections.is_empty()
            && self.files.is_empty()
            && self.legacy.is_empty()
    }

    pub fn import_refs(&mut self, history: &History) {
        if self.legacy.is_empty() {
            return;
        }
        let stash_id = legacy::stash_group_id();
        if let Some(open) = self.legacy.remove(&stash_id) {
            self.refs.entry("refs-stashes".to_owned()).or_insert(open);
        }
        for kind in [RefKind::Local, RefKind::Remote, RefKind::Tag] {
            let group_id = legacy::ref_group_id(kind);
            let group = format!("ref-{kind:?}");
            if let Some(open) = self.legacy.remove(&group_id) {
                self.refs.entry(group.clone()).or_insert(open);
            }
            for reference in history
                .refs
                .iter()
                .filter(|reference| reference.kind == kind)
            {
                let Some((directory, _)) = reference.name.rsplit_once('/') else {
                    continue;
                };
                let mut id = group_id;
                let mut key = group.clone();
                for folder in directory.split('/') {
                    key.push('/');
                    key.push_str(folder);
                    id = legacy::child(id, folder);
                    if let Some(open) = self.legacy.remove(&id) {
                        self.refs.entry(key.clone()).or_insert(open);
                    }
                }
            }
        }
    }

    pub fn import_summary(&mut self, area: SummaryArea, files: &[FileDiff]) {
        if self.legacy.is_empty() {
            return;
        }
        if let Some(open) = self.legacy.remove(&legacy::summary_group_id(area)) {
            self.sections.entry(area).or_insert(open);
        }
        for file in files {
            if let Some(open) = self
                .legacy
                .remove(&legacy::summary_file_id(area, &file.path))
            {
                self.files
                    .entry(area)
                    .or_default()
                    .entry(file.path.clone())
                    .or_insert(open);
            }
        }
    }
}
