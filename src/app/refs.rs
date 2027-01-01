use rune::{Color, Cursor, El, Icon, ScrollSpec, col, el, icon, text};
use rune_kit::{Kit, ScrollBar};

use crate::design::{size, space};
use crate::fl;
use crate::git::protocol::Command;
use crate::model::{History, RefInfo, RefKind, StashInfo};
use crate::tab::{Dialog, NameAction, RepoTab, Selection};
use crate::time_fmt;

use super::chrome::{PathTree, divergence, nav_content, nav_disclosure, nav_folder, nav_heading};
use super::lucide;
use super::menus::{self, Action};
use super::{State, row_action};

pub(super) fn glyph(kind: RefKind) -> &'static Icon {
    match kind {
        RefKind::Local => &lucide::GIT_BRANCH,
        RefKind::Remote => &lucide::CLOUD,
        RefKind::Tag => &lucide::TAG,
    }
}

pub(super) fn view(tab: &RepoTab, kit: &Kit) -> El {
    let mut refs = col().w_full();
    if let Some(history) = &tab.history {
        for (kind, label) in [
            (RefKind::Local, fl!("branches")),
            (RefKind::Remote, fl!("remotes")),
            (RefKind::Tag, fl!("tags")),
        ] {
            let matching = history
                .refs
                .iter()
                .filter(|reference| reference.kind == kind);
            let key = format!("ref-{kind:?}");
            let open = fold_open(tab, &key, kind != RefKind::Tag);
            let mut group = section(&label, matching.clone().count(), &key, open, kit);
            if open {
                let mut tree = PathTree::default();
                for reference in matching {
                    let (directory, label) = reference
                        .name
                        .rsplit_once('/')
                        .unwrap_or(("", &reference.name));
                    tree.directory(directory).leaves.push((label, reference));
                }
                group = tree_rows(group, tree, tab, history, &key, 0, kit);
            }
            refs = refs.child(group);
        }
        let key = "refs-stashes";
        let open = fold_open(tab, key, false);
        let mut group = section(&fl!("stashes"), history.stashes.len(), key, open, kit);
        if open {
            for (index, stash) in history.stashes.iter().enumerate() {
                group = group.child(stash_row(index, stash, tab.selection, kit));
            }
        }
        refs = refs.child(group);
    }
    col()
        .grow(1.0)
        .min_h(0.0)
        .min_w(0.0)
        .fill(kit.c.page)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .px(space::M)
        .child(refs)
        .scroll_bar(kit)
}

fn fold_open(tab: &RepoTab, key: &str, default_open: bool) -> bool {
    tab.folds.refs.get(key).copied().unwrap_or(default_open)
}

fn section(label: &str, count: usize, key: &str, open: bool, kit: &Kit) -> El {
    col().w_full().pt(space::M).child(fold_row(
        nav_heading(label, count, open, kit),
        label,
        key.to_owned(),
        open,
        kit,
    ))
}

fn fold_row(body: El, label: &str, key: String, open: bool, kit: &Kit) -> El {
    nav_disclosure(
        body.key(key.clone()),
        label,
        open,
        move |state, open, _| {
            if let Some(tab) = state.tab_mut() {
                tab.folds.refs.insert(key.clone(), open);
            }
        },
        kit,
    )
}

fn tree_rows(
    mut rows: El,
    tree: PathTree<(&str, &RefInfo)>,
    tab: &RepoTab,
    history: &History,
    parent: &str,
    depth: usize,
    kit: &Kit,
) -> El {
    for (label, child) in tree.children {
        let key = format!("{parent}/{label}");
        let open = fold_open(tab, &key, true);
        rows = rows.child(fold_row(
            nav_folder(&label, depth, open, kit),
            &label,
            key.clone(),
            open,
            kit,
        ));
        if open {
            rows = tree_rows(rows, child, tab, history, &key, depth + 1, kit);
        }
    }
    for (label, reference) in tree.leaves {
        rows = rows.child(reference_row(reference, history, label, depth, kit));
    }
    rows
}

fn ref_item(
    content: El,
    label: &str,
    selected: bool,
    action: impl Fn(&mut State) + Clone + 'static,
    kit: &Kit,
) -> El {
    let item = content
        .role("button")
        .label(label)
        .checked(selected)
        .focusable(true)
        .cursor(Cursor::Pointer)
        .radius(kit.radius.md)
        .fill(if selected {
            kit.c.info.bg
        } else {
            Color::TRANSPARENT
        })
        .hover_fill(if selected { kit.c.info.bg } else { kit.c.hover });
    kit.focus_ring(row_action(item, action), size::DIVIDER, 0.0)
}

fn ref_content(label: &str, glyph: &'static Icon, depth: usize, active: bool, kit: &Kit) -> El {
    nav_content(depth)
        .child(el().w(size::SMALL_ICON).a11y_hidden())
        .child(
            icon(glyph, size::ICON)
                .color(if active {
                    kit.c.icon_accent
                } else {
                    kit.c.icon_faint
                })
                .a11y_hidden(),
        )
        .child(
            text(label)
                .font(if active { kit.ty.ui_medium } else { kit.ty.ui })
                .color(kit.c.text_base)
                .grow(1.0)
                .min_w(0.0)
                .truncate(),
        )
}

fn reference_row(
    reference: &RefInfo,
    history: &History,
    label: &str,
    depth: usize,
    kit: &Kit,
) -> El {
    let id = reference.target;
    let checkout = checkout(reference, history);
    let active = reference.kind == RefKind::Local
        && matches!(&history.head, crate::model::Head::Branch(name) if name == &reference.name);
    let mut content = ref_content(label, glyph(reference.kind), depth, active, kit);
    if let Some(counts) = reference
        .upstream
        .as_ref()
        .and_then(|upstream| divergence(upstream, kit))
    {
        content = content.child(counts);
    }
    let mut item = ref_item(
        content,
        &reference.name,
        false,
        move |state| {
            if let Some(tab) = state.tab_mut() {
                tab.reveal(id);
            }
        },
        kit,
    )
    .key(format!("ref:{:?}:{}", reference.kind, reference.name))
    .help(reference.name.clone());
    if let Some(upstream) = &reference.upstream {
        item = item.role_description(upstream.name.clone());
    }
    if reference.kind != RefKind::Tag {
        item = item.on_double_press(move |state: &mut super::State| {
            if let Some(tab) = state.tab_mut() {
                tab.run(checkout.clone());
            }
        });
    }
    let name = reference.name.clone();
    let kind = reference.kind;
    menus::on_context(item, move |state| {
        let Some(tab) = state.tab() else {
            return Vec::new();
        };
        let Some(history) = &tab.history else {
            return Vec::new();
        };
        let Some(reference) = history
            .refs
            .iter()
            .find(|reference| reference.kind == kind && reference.name == name)
        else {
            return Vec::new();
        };
        reference_menu(reference, history, tab.head_branch())
    })
}

fn checkout(reference: &RefInfo, history: &History) -> Command {
    match history
        .remote_branch(&reference.name)
        .filter(|_| reference.kind == RefKind::Remote)
    {
        Some((_, branch)) if history.local(branch).is_some() => {
            Command::Checkout(branch.to_owned())
        }
        Some((remote, branch)) => Command::TrackBranch {
            branch: branch.to_owned(),
            remote: remote.to_owned(),
        },
        None => Command::Checkout(reference.name.clone()),
    }
}

fn reference_menu(
    reference: &RefInfo,
    history: &History,
    head: Option<&str>,
) -> Vec<(String, Action)> {
    let remote = history.remote_branch(&reference.name);
    let is_head = reference.kind == RefKind::Local && head == Some(reference.name.as_str());
    let name = &reference.name;
    let mut actions = Vec::new();
    if reference.kind != RefKind::Tag {
        actions.push((fl!("checkout"), Action::Run(checkout(reference, history))));
    }
    let value = if reference.kind == RefKind::Remote {
        remote.map_or_else(String::new, |(_, branch)| branch.to_owned())
    } else {
        String::new()
    };
    actions.push((
        fl!("create-branch"),
        Action::Dialog(Dialog::Name {
            title: fl!("branch-name"),
            value,
            action: NameAction::CreateBranch(reference.target),
        }),
    ));
    if reference.kind == RefKind::Local {
        actions.push((
            fl!("rename-branch"),
            Action::Dialog(Dialog::Name {
                title: fl!("rename-branch-title"),
                value: name.clone(),
                action: NameAction::RenameBranch(name.clone()),
            }),
        ));
        if reference.upstream.is_some() {
            actions.push((
                fl!("unset-upstream"),
                Action::Run(Command::UnsetUpstream(name.clone())),
            ));
        }
    }
    if reference.kind == RefKind::Remote
        && let Some((remote, branch)) = remote
        && head.is_some()
    {
        actions.push((
            fl!("set-upstream"),
            Action::Run(Command::SetUpstream {
                remote: remote.to_owned(),
                branch: branch.to_owned(),
            }),
        ));
    }
    if reference.kind != RefKind::Tag && head.is_some() && !is_head {
        actions.push(menus::separator());
        actions.extend(menus::integration(name));
    }
    if reference.kind == RefKind::Local && !is_head {
        actions.push(menus::separator());
        actions.push(menus::confirm(
            fl!("delete-branch"),
            fl!("confirm-delete-branch", name = name.as_str()),
            Command::DeleteBranch {
                name: name.clone(),
                force: false,
            },
        ));
    }
    if reference.kind == RefKind::Tag {
        actions.push(menus::separator());
        actions.push(menus::confirm(
            fl!("delete-tag"),
            fl!("confirm-delete-tag", name = name.as_str()),
            Command::DeleteTag(name.clone()),
        ));
        actions.push((fl!("push-tag"), Action::PushTag(name.clone())));
    }
    if reference.kind == RefKind::Remote
        && let Some((remote, branch)) = remote
    {
        actions.push(menus::separator());
        actions.push(menus::confirm(
            fl!("delete-remote-branch"),
            fl!("confirm-delete-remote", remote = remote, branch = branch),
            Command::DeleteRemoteBranch {
                remote: remote.to_owned(),
                branch: branch.to_owned(),
            },
        ));
    }
    actions.push(menus::separator());
    actions.push((fl!("copy-name"), Action::Copy(name.clone())));
    actions
}

fn stash_row(index: usize, stash: &StashInfo, selection: Selection, kit: &Kit) -> El {
    let id = stash.id;
    menus::on_context(
        ref_item(
            ref_content(stash.summary(), &lucide::ARCHIVE, 0, false, kit).child(
                text(time_fmt::short(stash.time))
                    .font(kit.ty.small)
                    .color(kit.c.text_muted),
            ),
            stash.summary(),
            selection == Selection::Commit(id),
            move |state| {
                if let Some(tab) = state.tab_mut() {
                    tab.reveal(id);
                }
            },
            kit,
        )
        .key(id.to_string())
        .help(stash.message.clone()),
        move |state| {
            let Some(history) = state.tab().and_then(|tab| tab.history.as_ref()) else {
                return Vec::new();
            };
            let stashes = &history.stashes;
            let Some(index) = stashes
                .get(index)
                .filter(|stash| stash.id == id)
                .map(|_| index)
                .or_else(|| stashes.iter().position(|stash| stash.id == id))
            else {
                return Vec::new();
            };
            vec![
                (
                    fl!("stash-apply"),
                    Action::Run(Command::StashApply { index, id }),
                ),
                (
                    fl!("stash-pop"),
                    Action::Run(Command::StashPopAt { index, id }),
                ),
                menus::separator(),
                menus::confirm(
                    fl!("stash-drop"),
                    fl!("confirm-stash-drop"),
                    Command::StashDrop { index, id },
                ),
                menus::separator(),
                (fl!("copy-hash"), Action::Copy(id.to_string())),
            ]
        },
    )
}
