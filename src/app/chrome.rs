use std::collections::BTreeMap;

use rune::{Color, Cursor, El, Icon, Key, col, icon, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, IconButton, IconButtonVariant, Kit, Loader};

use crate::design::{size, space};
use crate::fl;
use crate::lucide;
use crate::model::{DIVERGENCE_LIMIT, Upstream};

use super::State;

pub(super) struct PathTree<T> {
    pub children: BTreeMap<String, Self>,
    pub leaves: Vec<T>,
}

impl<T> Default for PathTree<T> {
    fn default() -> Self {
        Self {
            children: BTreeMap::new(),
            leaves: Vec::new(),
        }
    }
}

impl<T> PathTree<T> {
    pub fn directory(&mut self, directory: &str) -> &mut Self {
        let mut parent = self;
        for part in directory.split_terminator('/') {
            parent = parent.children.entry(part.to_owned()).or_default();
        }
        parent
    }
}

pub(super) fn button(
    label: impl Into<String>,
    action: impl Fn(&mut State) + 'static,
    kit: &Kit,
) -> El {
    Button::new(label.into())
        .variant(ButtonVariant::Ghost)
        .on_press(action)
        .build(kit)
}

pub(super) fn icon_button(glyph: &'static Icon, help: String) -> IconButton {
    IconButton::new(glyph)
        .variant(IconButtonVariant::Ghost)
        .help(help)
}

pub(super) fn loading(kit: &Kit) -> El {
    col().w_full().items_center().pt(space::XL).child(
        Loader::new()
            .size(size::ICON)
            .build(kit)
            .label(fl!("loading"))
            .key("pane-loading"),
    )
}

pub(super) fn empty(label: String, kit: &Kit) -> El {
    col()
        .w_full()
        .items_center()
        .py(space::XL)
        .child(text(label).font(kit.ty.ui).color(kit.c.text_faint).wrap())
}

pub(super) fn choice_group(label: String) -> El {
    row()
        .role("radiogroup")
        .label(label)
        .focus_group()
        .items_center()
        .gap(space::XS)
}

pub(super) fn choice(control: El, selected: bool) -> El {
    control.role("radio").focus_selected(selected)
}

pub(super) fn tab_close(
    kit: &Kit,
    help: String,
    shortcut: bool,
    close: impl Fn(&mut State) + 'static,
) -> El {
    let mut button = icon_button(kit.glyph.close, help)
        .variant(IconButtonVariant::GhostMuted)
        .control_size(ControlSize::Mini)
        .on_press(close);
    if shortcut {
        button = button.shortcut("Ctrl+W");
    }
    button.build(kit)
}

pub(super) fn banner(
    glyph: &'static Icon,
    label: String,
    actions: impl IntoIterator<Item = El>,
    kit: &Kit,
) -> El {
    let text_width = rune::text::measure(&label, &[], kit.ty.ui, None).0;
    let message_width = (text_width * 0.5 + size::ICON + space::S)
        .clamp(size::BANNER_TEXT_MIN, size::BANNER_TEXT_MAX);
    row()
        .w_full()
        .flex_wrap()
        .justify_end()
        .items_center()
        .gap(space::S)
        .px(space::M)
        .py(space::S)
        .radius(kit.radius.md)
        .border(size::DIVIDER, kit.c.border_strong)
        .fill(kit.c.surface_raised)
        .child(
            row()
                .items_center()
                .gap(space::S)
                .grow(1.0)
                .w(0.0)
                .min_w(message_width)
                .child(
                    icon(glyph, size::ICON)
                        .color(kit.c.warning.icon)
                        .a11y_hidden(),
                )
                .child(
                    text(label)
                        .font(kit.ty.ui)
                        .color(kit.c.text_base)
                        .grow(1.0)
                        .wrap_anywhere(),
                ),
        )
        .child(row().w_fit().items_center().gap(space::S).children(actions))
}

pub(super) struct Tab {
    pub label: String,
    pub selected: bool,
    pub glyph: Option<&'static Icon>,
    pub hint: Option<String>,
    pub close: Option<El>,
}

impl Tab {
    pub fn new(label: String, selected: bool) -> Self {
        Self {
            label,
            selected,
            glyph: None,
            hint: None,
            close: None,
        }
    }

    pub fn build(
        self,
        key: impl Into<String>,
        activate: impl Fn(&mut State) + Clone + 'static,
        kit: &Kit,
    ) -> El {
        let closable = self.close.is_some();
        let ink = if self.selected {
            kit.c.text_strong
        } else {
            kit.c.text_base
        };
        let fill = if self.selected {
            kit.c.layer_02
        } else {
            Color::TRANSPARENT
        };
        let hover = if self.selected { fill } else { kit.c.hover };
        let label = row()
            .key(key)
            .h(size::CONTROL)
            .grow(1.0)
            .shrink()
            .min_w(0.0)
            .pl(space::M)
            .pr(if closable { space::S } else { space::M })
            .items_center()
            .gap(space::S)
            .radius(kit.radius.md)
            .role("tab")
            .label(self.label.clone())
            .checked(self.selected)
            .focusable(true)
            .cursor(Cursor::Pointer);
        let mut label = if closable {
            label.justify_start()
        } else {
            label.justify_center()
        };
        if let Some(hint) = self.hint {
            label = label.help(hint);
        }
        if let Some(glyph) = self.glyph {
            label = label.child(icon(glyph, size::ICON).color(ink).a11y_hidden());
        }
        let label = label.child(text(self.label).color(ink).font(kit.ty.ui).truncate());
        let mut frame = row()
            .h(size::CONTROL)
            .shrink()
            .min_w(if closable {
                size::TAB_MIN_CLOSE
            } else {
                size::TAB_MIN
            })
            .max_w(size::TAB_MAX)
            .items_center()
            .radius(kit.radius.md)
            .fill(fill)
            .hover_fill(hover)
            .child(kit.focus_ring(row_action(label, activate), size::DIVIDER, 0.0));
        if let Some(close) = self.close {
            frame = frame.hover_group().pr(space::M).child(if self.selected {
                close
            } else {
                close.group_opacity(0.0, 1.0)
            });
        }
        frame
    }
}

pub(super) fn tab_content(tabs: El, count: usize, min_width: f32, width: Option<f32>) -> El {
    if let Some(width) = width {
        let minimum = count as f32 * min_width + count.saturating_sub(1) as f32 * space::XS;
        tabs.max_w(width.max(minimum))
    } else {
        tabs
    }
}

pub(super) fn pane_header(kit: &Kit) -> El {
    row()
        .w_full()
        .h(size::HEADER)
        .items_center()
        .px(space::S)
        .gap(space::XS)
        .border_sides([0.0, 0.0, size::DIVIDER, 0.0], kit.c.border_weak)
}

pub(super) fn bar_separator(kit: &Kit) -> El {
    col()
        .w(size::DIVIDER)
        .h(size::GLYPH)
        .fill(kit.c.border_weak)
        .a11y_hidden()
}

pub(super) fn row_action(row: El, action: impl Fn(&mut State) + Clone + 'static) -> El {
    row.on_press(action.clone()).on_key(move |state, key, _| {
        if key.key == Key::Enter && key.mods == rune::Mods::default() {
            action(state);
            true
        } else {
            false
        }
    })
}

fn card(kit: &Kit, radius: f32) -> El {
    col()
        .w_full()
        .radius(radius)
        .border(size::DIVIDER, kit.c.border_weak)
        .clip_rounded(radius)
}

pub(super) fn surface(kit: &Kit) -> El {
    card(kit, kit.radius.lg)
}

pub(super) fn file_card(contents: El, kit: &Kit) -> El {
    col()
        .w_full()
        .radius(kit.radius.md)
        .border(size::DIVIDER, kit.c.border_weak)
        .padding(size::DIVIDER)
        .child(contents.clip_rounded((kit.radius.md - size::DIVIDER).max(0.0)))
}

pub(super) fn change_counts(added: u32, removed: u32, kit: &Kit) -> El {
    row()
        .items_center()
        .gap(space::S)
        .child(
            text(format!("+{added}"))
                .font(kit.ty.mono)
                .color(kit.c.success.fg),
        )
        .child(
            text(format!("−{removed}"))
                .font(kit.ty.mono)
                .color(kit.c.danger.fg),
        )
}

pub(super) fn pane(kit: &Kit) -> El {
    surface(kit)
        .grow(1.0)
        .min_w(0.0)
        .min_h(0.0)
        .fill(kit.c.bg_base)
}

pub(super) fn disclosure_icon(open: bool, kit: &Kit) -> El {
    let glyph = if open {
        kit.glyph.chevron_down
    } else {
        &lucide::CHEVRON_RIGHT
    };
    icon(glyph, size::SMALL_ICON)
        .color(kit.c.icon_faint)
        .a11y_hidden()
}

pub(super) fn nav_content(depth: usize) -> El {
    row()
        .w_full()
        .h(size::CONTROL)
        .min_w(0.0)
        .items_center()
        .pl(space::M + depth as f32 * space::XL)
        .pr(space::M)
        .gap(space::S + space::XS)
}

pub(super) fn nav_heading(label: &str, count: usize, open: bool, kit: &Kit) -> El {
    nav_content(0)
        .child(disclosure_icon(open, kit))
        .child(
            text(label)
                .font(kit.ty.ui_medium)
                .color(kit.c.text_muted)
                .truncate(),
        )
        .child(
            text(count.to_string())
                .font(kit.ty.mono)
                .color(kit.c.text_faint),
        )
}

pub(super) fn nav_folder(label: &str, depth: usize, open: bool, kit: &Kit) -> El {
    let folder = if open {
        &lucide::FOLDER_OPEN
    } else {
        &lucide::FOLDER
    };
    nav_content(depth)
        .child(disclosure_icon(open, kit))
        .child(
            icon(folder, size::ICON)
                .color(kit.c.icon_faint)
                .a11y_hidden(),
        )
        .child(
            text(label)
                .font(kit.ty.ui)
                .color(kit.c.text_base)
                .truncate(),
        )
}

pub(super) fn nav_disclosure(
    element: El,
    label: &str,
    open: bool,
    set_open: impl Fn(&mut State, bool) + Clone + 'static,
    kit: &Kit,
) -> El {
    let press = set_open.clone();
    kit.focus_ring(
        element
            .radius(kit.radius.md)
            .role("button")
            .label(label)
            .expanded(open)
            .focusable(true)
            .hover_fill(kit.c.hover)
            .cursor(Cursor::Pointer)
            .on_press(move |state: &mut State| press(state, !open))
            .on_key(move |state: &mut State, event, _| {
                if event.mods != rune::Mods::default() {
                    return false;
                }
                let target = match event.key {
                    Key::Enter => !open,
                    Key::Left => false,
                    Key::Right => true,
                    _ => return false,
                };
                set_open(state, target);
                true
            }),
        size::DIVIDER,
        0.0,
    )
}

pub(super) fn divergence(upstream: &Upstream, kit: &Kit) -> Option<El> {
    let (counts, font) = match (upstream.ahead, upstream.behind) {
        (Some(ahead), Some(behind)) => (
            [(ahead, '↑'), (behind, '↓')]
                .into_iter()
                .filter(|(count, _)| *count > 0)
                .map(|(count, direction)| {
                    if count >= DIVERGENCE_LIMIT {
                        format!("{direction}{}+", DIVERGENCE_LIMIT - 1)
                    } else {
                        format!("{direction}{count}")
                    }
                })
                .collect::<Vec<_>>()
                .join(" "),
            kit.ty.mono,
        ),
        _ => (fl!("upstream-gone"), kit.ty.small),
    };
    (!counts.is_empty()).then(|| {
        text(counts)
            .font(font)
            .color(kit.c.text_faint)
            .truncate()
            .help(upstream.name.clone())
    })
}
