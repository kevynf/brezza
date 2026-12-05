use crate::fl;
use crate::git::protocol::Command;
use crate::model::{ChangeKind, FileDiff, InProgress, Operation};
use crate::tab::{Dialog, RepoTab};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Resolution {
    Ours,
    Theirs,
    Mark,
}

pub(crate) fn operation_text(op: &InProgress, conflicts: usize) -> String {
    let label = match op.operation {
        Operation::Merge => op.target.as_deref().map_or_else(
            || fl!("operation-merging"),
            |name| fl!("operation-merge", name = name),
        ),
        Operation::Rebase => op.step.map_or_else(
            || fl!("operation-rebasing"),
            |(step, total)| fl!("operation-rebase-step", step = step, total = total),
        ),
        Operation::CherryPick => op.commit.map_or_else(
            || fl!("operation-cherry-picking"),
            |id| fl!("operation-cherry-pick", commit = short(id)),
        ),
        Operation::Revert => op.commit.map_or_else(
            || fl!("operation-reverting"),
            |id| fl!("operation-revert", commit = short(id)),
        ),
        Operation::Bisect => fl!("operation-bisect"),
        Operation::ApplyMailbox => op.step.map_or_else(
            || fl!("operation-apply"),
            |(step, total)| fl!("operation-apply-step", step = step, total = total),
        ),
    };
    if conflicts == 0 {
        label
    } else {
        fl!("operation-conflicts", operation = label, count = conflicts)
    }
}

pub(crate) fn commit_path(op: &InProgress) -> bool {
    matches!(
        op.operation,
        Operation::Merge | Operation::CherryPick | Operation::Revert
    ) && !op.sequence
}

pub(crate) fn can_skip(op: &InProgress) -> bool {
    matches!(op.operation, Operation::Rebase | Operation::ApplyMailbox) || op.sequence
}

pub(crate) fn continue_message(tab: &RepoTab, op: &InProgress) -> Option<String> {
    let typed = tab.message.trim();
    if typed.is_empty() {
        op.message.clone()
    } else {
        Some(typed.to_owned())
    }
}

fn short(id: crate::model::Oid) -> String {
    id.to_hex_with_len(8).to_string()
}

pub(crate) fn resolve(files: &[FileDiff], resolution: Resolution) -> Command {
    let mut ours = Vec::new();
    let mut theirs = Vec::new();
    let mut remove = Vec::new();
    let mut stage = Vec::new();
    for file in files {
        let conflict = match &file.kind {
            ChangeKind::Conflicted(conflict) => Some(*conflict),
            _ => None,
        };
        match resolution {
            Resolution::Mark => stage.push(file.path.clone()),
            Resolution::Ours if conflict.is_some_and(|c| !c.ours()) => {
                remove.push(file.path.clone())
            }
            Resolution::Theirs if conflict.is_some_and(|c| !c.theirs()) => {
                remove.push(file.path.clone())
            }
            Resolution::Ours => ours.push(file.path.clone()),
            Resolution::Theirs => theirs.push(file.path.clone()),
        }
    }
    Command::Resolve {
        ours,
        theirs,
        remove,
        stage,
    }
}

pub(crate) fn resolve_dialog(files: &[FileDiff], resolution: Resolution) -> Option<Dialog> {
    if resolution != Resolution::Mark {
        return None;
    }
    let markers = files
        .iter()
        .filter(|file| file.conflict_markers > 0)
        .count();
    (markers > 0).then(|| Dialog::Confirm {
        text: fl!("confirm-resolved", count = markers),
        button: fl!("mark-resolved"),
        danger: false,
        command: resolve(files, resolution),
    })
}
