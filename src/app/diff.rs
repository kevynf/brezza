use rune::{
    Align, Color, El, GrowthSpec, Span, TextHighlight, TextStyle, Tx, col, el, icon, row, text,
};
use rune_kit::syntax::{Syntax, SyntaxTheme};
use rune_kit::{Button, ButtonVariant, Kit};
use unicode_segmentation::UnicodeSegmentation;

use crate::design::{diff_font, radius, size, space, syntax_theme};
use crate::fl;
use crate::git::protocol::{Command, FileSource};
use crate::model::{ChangeKind, DiffBody, DiffLine, FileDiff, Hunk, LineKind};
use crate::tab::{Dialog, OpenFile, RepoTab};

use super::chrome::{banner, change_counts, choice, choice_group, empty, loading};
use super::{
    GAP, State, SummaryLayout, active_file, edit, files, icon_button, lucide, menus, pane_header,
    working,
};

mod read;
mod viewport;

pub(super) use read::ReadOnly;
pub(super) use viewport::{Layout, Viewport};

pub(super) fn summary_height(tab: &RepoTab, file: &FileDiff) -> f32 {
    let (headers, lines) = match tab.summary_hunks(file) {
        Some(hunks) => (
            hunks.len(),
            hunks.iter().map(|h| h.lines.len()).sum::<usize>(),
        ),
        None => (
            1,
            file.stats()
                .map_or(0, |(added, removed)| (added + removed) as usize),
        ),
    };
    size::DIVIDER + headers as f32 * size::CONTROL + lines as f32 * size::LINE
}

pub(super) fn summary(
    tab: &RepoTab,
    file: &FileDiff,
    source: FileSource,
    layout: SummaryLayout<'_>,
) -> El {
    let kit = layout.kit;
    let mut panel = col()
        .w_full()
        .border_sides([size::DIVIDER, 0.0, 0.0, 0.0], kit.c.border_weak);
    let Some(hunks) = tab.file_hunks(file) else {
        return panel.child(match file.body {
            DiffBody::Binary => empty(fl!("binary-file"), kit),
            DiffBody::TooLarge => empty(fl!("file-too-large"), kit),
            _ => {
                let version = file.version;
                let path = file.path.clone();
                loading(kit)
                    .min_h(summary_height(tab, file))
                    .key(format!("pending:{version}"))
                    .on_mount(move |state: &mut State, tx| {
                        if let Some(tab) = state.tab_mut() {
                            tab.request_hunks(source, &path, version);
                        }
                        tx.live_only();
                    })
            }
        });
    };
    let syntax = syntax_theme(kit);
    let font = diff_font(kit);
    let advance = rune::text::measure("0", &[], font, None).0;
    let cell = rune::text::advance("0", font);
    for (index, hunk) in hunks.iter().enumerate() {
        let mut header = row()
            .w_full()
            .min_h(size::CONTROL)
            .items_center()
            .px(GAP)
            .fill(crate::design::hunk_background(kit))
            .child(
                text(format!(
                    "@@ -{},{} +{},{} @@",
                    hunk.old_start, hunk.old_len, hunk.new_start, hunk.new_len
                ))
                .font(diff_font(kit))
                .color(kit.c.text_muted)
                .grow(1.0),
            );
        if file.kind == ChangeKind::Modified
            && matches!(source, FileSource::Unstaged | FileSource::Staged)
        {
            let reverse = source == FileSource::Staged;
            let (glyph, label) = if reverse {
                (&lucide::MINUS, fl!("unstage-hunk"))
            } else {
                (&lucide::PLUS, fl!("stage-hunk"))
            };
            let version = file.version;
            header = header.child(
                icon_button(glyph, label)
                    .disabled(tab.busy())
                    .on_press(move |state: &mut State| {
                        if let Some(tab) = state.tab_mut().filter(|tab| !tab.busy())
                            && let Some(file) = summary_file(tab, source, version)
                            && let Some(hunk) =
                                tab.summary_hunks(file).and_then(|hunks| hunks.get(index))
                        {
                            let patch = crate::diff::hunk_patch(&file.path, hunk);
                            tab.run(Command::ApplyPatch { patch, reverse });
                        }
                    })
                    .build(kit)
                    .key(format!(
                        "summary-hunk-action:{source:?}:{}:{index}",
                        file.path
                    )),
            );
        }
        let gutter = Gutter::new(
            hunk.old_start
                .saturating_add(hunk.old_len.saturating_sub(1))
                .max(
                    hunk.new_start
                        .saturating_add(hunk.new_len.saturating_sub(1)),
                ) as usize,
            advance,
        );
        let mut lines = col().key(format!("summary-hunk-{index}")).w_full();
        let wrap = CharacterWrap {
            width: layout.width - 2.0 * size::DIVIDER - gutter.width(false) - space::M,
            cell,
            font,
        };
        if hunk.lines.len() <= 64 {
            lines = lines.children(
                hunk.lines
                    .iter()
                    .map(|line| wrapped_unified_line(line, gutter, wrap, &syntax, kit)),
            );
        } else {
            let hunks = hunks.clone();
            let look = kit.clone();
            lines = lines
                .growth(GrowthSpec::default())
                .virtual_rows(
                    hunk.lines.len(),
                    size::LINE,
                    |_: &State, row| row.to_string().into(),
                    move |_: &State, row| {
                        wrapped_unified_line(&hunks[index].lines[row], gutter, wrap, &syntax, &look)
                    },
                )
                .virtual_rows_version(())
                .virtual_overscan(0.25, 0.1);
        }
        panel = panel.child(header).child(lines);
    }
    panel
}

fn summary_file(tab: &RepoTab, source: FileSource, version: u64) -> Option<&FileDiff> {
    tab.summary_groups()
        .find(|(area, _)| *area == source)?
        .1
        .iter()
        .find(|file| file.version == version)
}

#[derive(Clone, Copy)]
pub(super) struct Gutter {
    number: f32,
    glyph: f32,
}

impl Gutter {
    pub(super) fn new(last_line: usize, advance: f32) -> Self {
        let digits = last_line.checked_ilog10().unwrap_or_default() + 1;
        Self {
            number: advance * digits.max(3) as f32,
            glyph: advance,
        }
    }

    pub(super) fn width(self, split: bool) -> f32 {
        space::L
            + self.number
            + 2.0 * space::M
            + self.glyph
            + if split { 0.0 } else { space::M + self.number }
    }

    pub(super) fn number(
        self,
        number: Option<usize>,
        leading: bool,
        kind: LineKind,
        height: f32,
        kit: &Kit,
    ) -> El {
        let ink = match kind {
            LineKind::Context => kit.c.text_faint,
            _ => kit.c.text_muted,
        };
        number
            .map_or_else(el, |n| {
                text(n.to_string())
                    .font(diff_font(kit))
                    .color(ink)
                    .align(Align::End)
                    .nowrap()
            })
            .w(self.number + if leading { space::L } else { space::M })
            .h(height)
            .a11y_hidden()
    }

    pub(super) fn sign(self, kind: LineKind, height: f32, kit: &Kit) -> El {
        let (sign, ink) = match kind {
            LineKind::Context => ("", kit.c.text_faint),
            LineKind::Added => ("+", kit.c.success.fg),
            LineKind::Removed => ("-", kit.c.danger.fg),
        };
        text(sign)
            .font(diff_font(kit))
            .color(ink)
            .w(self.glyph + 2.0 * space::M)
            .h(height)
            .pl(space::M)
            .a11y_hidden()
    }
}

pub(super) fn line_background(kind: LineKind, kit: &Kit) -> Color {
    match kind {
        LineKind::Context => kit.c.bg_base,
        _ => kit.on(kit.alpha(line_accent(kind, kit), 0.10), kit.c.bg_base),
    }
}

fn line_accent(kind: LineKind, kit: &Kit) -> Color {
    match kind {
        LineKind::Context => Color::TRANSPARENT,
        LineKind::Added => kit.c.success.icon,
        LineKind::Removed => kit.c.danger.icon,
    }
}

pub(super) fn emphasis<'a>(
    line: &'a DiffLine,
    offset: usize,
    kit: &Kit,
) -> impl Iterator<Item = TextHighlight> + 'a {
    let color = kit.on(
        kit.alpha(
            line_accent(line.kind, kit),
            if kit.dark { 0.28 } else { 0.25 },
        ),
        kit.c.bg_base,
    );
    emphasis_ranges(line).map(move |range| {
        TextHighlight::new(offset + range.start..offset + range.end, color)
            .pad(0.0)
            .vpad(space::XS)
            .radius(f32::from(radius::M))
    })
}

fn emphasis_ranges(line: &DiffLine) -> impl Iterator<Item = std::ops::Range<usize>> + '_ {
    let contents = line.text.trim_end_matches('\r');
    line.emphasis.iter().filter_map(move |range| {
        let end = range.end.min(contents.len());
        (range.start < end
            && contents.is_char_boundary(range.start)
            && contents.is_char_boundary(end))
        .then_some(range.start..end)
    })
}

pub(super) fn spans<'a>(
    line: &'a DiffLine,
    offset: usize,
    theme: &'a SyntaxTheme,
) -> impl Iterator<Item = Span> + 'a {
    use crate::model::Syntax as Token;
    let contents = line.text.trim_end_matches('\r');
    line.syntax.iter().filter_map(move |(range, kind)| {
        let syntax = match kind {
            Token::Comment => Syntax::Comment,
            Token::Function => Syntax::Function,
            Token::Keyword => Syntax::Keyword,
            Token::Literal => Syntax::Number,
            Token::String => Syntax::String,
            Token::Punctuation => Syntax::Punctuation,
        };
        let end = range.end.min(contents.len());
        (range.start < end
            && contents.is_char_boundary(range.start)
            && contents.is_char_boundary(end))
        .then(|| Span::new(offset + range.start, offset + end).color(theme.color(syntax)))
    })
}

#[derive(Clone, Copy)]
struct CharacterWrap {
    width: f32,
    cell: f32,
    font: TextStyle,
}

fn character_breaks(content: &str, wrap: CharacterWrap) -> Vec<usize> {
    let CharacterWrap { width, cell, font } = wrap;
    let width = width.max(cell);
    if content.bytes().all(|byte| (b' '..=b'~').contains(&byte)) {
        let columns = (width / cell).floor().max(1.0) as usize;
        return (columns..content.len()).step_by(columns).collect();
    }

    let mut breaks = Vec::new();
    let mut column = 0;
    let mut used = 0.0;
    for (at, cluster) in content.grapheme_indices(true) {
        let tab = cluster == "\t";
        let mut columns = if tab {
            4 - column % 4
        } else {
            cluster.chars().count()
        };
        let mut advance = if cluster.is_ascii() {
            columns as f32 * cell
        } else {
            rune::text::advance(cluster, font)
        };
        if used > 0.0 && used + advance > width {
            breaks.push(at);
            used = 0.0;
            column = 0;
            if tab {
                columns = 4;
                advance = columns as f32 * cell;
            }
        }
        used += advance;
        column += columns;
    }
    breaks
}

fn wrapped_unified_line(
    line: &DiffLine,
    gutter: Gutter,
    wrap: CharacterWrap,
    syntax: &SyntaxTheme,
    kit: &Kit,
) -> El {
    let content = line.text.trim_end_matches('\r');
    let breaks = character_breaks(content, wrap);
    let mut spans: Vec<_> = spans(line, 0, syntax).collect();
    let highlights = emphasis(line, 0, kit).map(|mut highlight| {
        highlight.start += breaks.partition_point(|&at| at <= highlight.start as usize) as u32;
        highlight.end += breaks.partition_point(|&at| at < highlight.end as usize) as u32;
        highlight
    });
    let code = if content.is_empty() {
        text("\n").max_h(size::LINE)
    } else if breaks.is_empty() {
        text(content)
    } else {
        let mut display = String::with_capacity(content.len() + breaks.len());
        let mut start = 0;
        for &end in &breaks {
            display.push_str(&content[start..end]);
            display.push('\n');
            start = end;
        }
        display.push_str(&content[start..]);
        for span in &mut spans {
            span.start += breaks.partition_point(|&at| at <= span.start as usize) as u32;
            span.end += breaks.partition_point(|&at| at < span.end as usize) as u32;
        }
        breaks
            .iter()
            .enumerate()
            .fold(text(display).label(content), |code, (index, &at)| {
                code.uncopied(at + index..at + index + 1)
            })
    };
    let code = code
        .grow(1.0)
        .min_w(0.0)
        .font(wrap.font)
        .color(kit.c.text_base)
        .nowrap()
        .selectable(true)
        .selection_color(kit.selection())
        .text_byte_order(true)
        .spans(spans)
        .text_highlights(highlights);
    let marks = row()
        .mr(space::S)
        .child(gutter.number(
            line.old_no.map(|n| n as usize),
            true,
            line.kind,
            size::LINE,
            kit,
        ))
        .child(gutter.number(
            line.new_no.map(|n| n as usize),
            false,
            line.kind,
            size::LINE,
            kit,
        ))
        .child(
            gutter
                .sign(line.kind, size::LINE, kit)
                .w(gutter.glyph + 2.0 * space::M - space::S),
        );
    let marks = if line.kind == LineKind::Context {
        marks
    } else {
        marks.fill(crate::design::diff_gutter(line_accent(line.kind, kit), kit))
    };
    row()
        .w_full()
        .items_stretch()
        .min_h(size::LINE)
        .pr(space::M)
        .fill(line_background(line.kind, kit))
        .child(marks)
        .child(code)
}

fn read_changes(state: &State) -> Option<&[usize]> {
    state.tab().and_then(active_file)?;
    state
        .read_diff
        .as_ref()
        .map(|diff| diff.changes(state.settings.diff_split))
}

fn change_count(state: &State) -> usize {
    edit::change_rows(state)
        .or_else(|| read_changes(state))
        .map_or(0, <[usize]>::len)
}

fn jump_to_change(state: &mut State, tx: &mut Tx, index: usize) {
    if let Some(&row) = edit::change_rows(state).and_then(|rows| rows.get(index)) {
        tx.scroll_center_in_instant("edit-scroll", row.to_string());
    } else if let Some(&row) = read_changes(state).and_then(|rows| rows.get(index)) {
        tx.scroll_center_in_instant(read::SCROLL_KEY, row.to_string());
    }
}

pub(super) fn reveal_first_change(state: &mut State, tx: &mut Tx) -> bool {
    if change_count(state) == 0 {
        return false;
    }
    let pending = state
        .tab_mut()
        .and_then(active_file_mut)
        .is_some_and(|file| {
            if std::mem::take(&mut file.jump) {
                file.change = Some(0);
                true
            } else {
                false
            }
        });
    if pending {
        jump_to_change(state, tx, 0);
    }
    pending
}

pub(super) fn change(state: &mut State, tx: &mut Tx, forward: bool) -> bool {
    let count = change_count(state);
    let Some(file) = state
        .tab_mut()
        .and_then(active_file_mut)
        .filter(|_| count > 0)
    else {
        return false;
    };
    let at = file.change.unwrap_or_default().min(count - 1);
    let next = if forward {
        (at + 1) % count
    } else {
        (at + count - 1) % count
    };
    file.jump = false;
    file.change = Some(next);
    jump_to_change(state, tx, next);
    true
}

fn active_file_mut(tab: &mut RepoTab) -> Option<&mut OpenFile> {
    let path = tab.active_file.as_deref()?;
    tab.open_files.iter_mut().find(|file| file.path == path)
}

pub(super) fn view(state: &State, kit: &Kit) -> El {
    let Some((tab, file)) = state
        .tab()
        .and_then(|tab| active_file(tab).map(|file| (tab, file)))
    else {
        return loading(kit);
    };
    let Some(diff) = &file.diff else {
        return loading(kit);
    };
    let split = state.settings.diff_split;
    let body = if let Some(editor) = &state.editor {
        edit::view(state, file, editor, kit)
    } else {
        match diff.body {
            DiffBody::Binary => empty(fl!("binary-file"), kit),
            DiffBody::TooLarge => empty(fl!("file-too-large"), kit),
            _ => state.read_diff.as_ref().map_or_else(
                || loading(kit),
                |diff| read::view(state, diff, file, split, kit),
            ),
        }
    };
    col()
        .key(tab.path.to_string_lossy())
        .grow(1.0)
        .min_h(0.0)
        .child(file_banners(file, kit))
        .child(body.key(format!("{split}:{}", file.path)))
}

pub(super) fn toolbar(
    state: &State,
    tab: &RepoTab,
    file: &OpenFile,
    width: f32,
    kit: &Kit,
    overlays: &mut Vec<El>,
) -> El {
    let bar = pane_header(kit)
        .py(space::S)
        .mt(space::S + size::DIVIDER)
        .gaps(space::XS, space::XS)
        .h_fit()
        .min_h(size::HEADER)
        .flex_wrap()
        .justify_end()
        .key("full-file-toolbar");
    let Some(diff) = &file.diff else {
        return bar.child(
            text(&file.path)
                .grow(1.0)
                .min_w(0.0)
                .font(kit.ty.ui)
                .color(kit.c.text_muted)
                .truncate(),
        );
    };
    let mut navigation = row().items_center().gap(space::XS);
    let count = change_count(state);
    let dirty = file.edit.as_ref().is_some_and(|edit| edit.dirty);
    let has_navigation = count > 0 || dirty;
    let text_diff =
        state.editor.is_some() || matches!(diff.body, DiffBody::Text(_) | DiffBody::Pending);
    let conflicts = file.source == FileSource::Conflicted;
    let hunks = patch_hunks(tab, file);
    let file_buttons = files::action_buttons(tab, diff, file.source, "full-", kit);
    let show_menu = conflicts || hunks.is_some();
    let action_count = file_buttons.len() + usize::from(show_menu);
    let action_gap = if action_count > 0 && (text_diff || has_navigation) {
        space::M
    } else {
        0.0
    };
    let position = (count > 0).then(|| {
        let at = file.change.unwrap_or_default().min(count - 1) + 1;
        format!("{at}/{count}")
    });
    let buttons_width =
        |count: usize| count as f32 * size::CONTROL + count.saturating_sub(1) as f32 * space::XS;
    let navigation_width = buttons_width(2 * usize::from(count > 0) + usize::from(dirty))
        + position.as_ref().map_or(0.0, |position| {
            rune::text::measure(position, &[], kit.ty.mono, None).0 + space::XS
        });
    let pair_width = if text_diff { buttons_width(2) } else { 0.0 };
    let actions_width = buttons_width(action_count) + action_gap;
    let identity_width = width
        - 2.0 * space::S
        - [navigation_width, pair_width, pair_width, actions_width]
            .into_iter()
            .filter(|width| *width > 0.0)
            .map(|width| width + space::XS)
            .sum::<f32>();
    let identity = (identity_width >= size::TAB_MIN).then(|| {
        let mut label = files::diff_label(diff, kit);
        if file.edit.is_some() && file.edit_source != file.source {
            let note = fl!("editing-working-tree");
            label = label.child(
                text(note.clone())
                    .font(kit.ty.small)
                    .color(kit.c.text_muted)
                    .help(note)
                    .truncate(),
            );
        }
        let stats = diff.stats().filter(|_| diff.kind != ChangeKind::Unchanged);
        row()
            .grow(1.0)
            .w(0.0)
            .min_w(0.0)
            .items_center()
            .gap(space::M)
            .clip_soft(0.0)
            .child(label.grow(1.0).w(0.0).min_w(0.0).clip_soft(0.0))
            .children(stats.and_then(|(added, removed)| {
                let counts_width = [format!("+{added}"), format!("−{removed}")]
                    .iter()
                    .map(|value| rune::text::measure(value, &[], kit.ty.mono, None).0)
                    .sum::<f32>()
                    + space::S;
                (identity_width >= size::TAB_MIN + counts_width + space::M)
                    .then(|| change_counts(added, removed, kit))
            }))
            .help(file.path.clone())
    });
    if let Some(position) = position {
        navigation = navigation.child(
            text(position)
                .key("change-position")
                .font(kit.ty.mono)
                .color(kit.c.text_muted),
        );
        for (forward, glyph, help, shortcut, key) in [
            (
                false,
                kit.glyph.chevron_up,
                fl!("previous-change"),
                "Shift+F7",
                "previous-change",
            ),
            (
                true,
                kit.glyph.chevron_down,
                fl!("next-change"),
                "F7",
                "next-change",
            ),
        ] {
            navigation = navigation.child(
                icon_button(glyph, help)
                    .shortcut(shortcut)
                    .on_press(move |state: &mut State, tx: &mut Tx| {
                        change(state, tx, forward);
                    })
                    .build(kit)
                    .key(key),
            );
        }
    }
    if dirty {
        navigation = navigation.child(
            icon_button(&lucide::FILE_CHECK, fl!("save"))
                .on_press(State::save)
                .build(kit)
                .key("save-file"),
        );
    }
    let mut wrap_controls = choice_group(fl!("diff-line-display"));
    let mut layout_controls = choice_group(fl!("diff-layout"));
    if text_diff {
        for (wrap, glyph, help, key) in [
            (
                false,
                &lucide::MOVE_HORIZONTAL,
                fl!("scroll-lines"),
                "scroll-lines",
            ),
            (true, &lucide::WRAP_TEXT, fl!("wrap-lines"), "wrap-lines"),
        ] {
            let selected = wrap == state.settings.diff_wrap;
            wrap_controls = wrap_controls.child(choice(
                icon_button(glyph, help)
                    .pressed(selected)
                    .on_press(move |state: &mut State| state.settings.diff_wrap = wrap)
                    .build(kit)
                    .key(key),
                selected,
            ));
        }
        for (split, glyph, help, key) in [
            (
                false,
                &lucide::ROWS_3,
                fl!("diff-unified"),
                "layout-unified",
            ),
            (true, &lucide::COLUMNS_2, fl!("diff-split"), "layout-split"),
        ] {
            let selected = split == state.settings.diff_split;
            layout_controls = layout_controls.child(choice(
                icon_button(glyph, help)
                    .pressed(selected)
                    .on_press(move |state: &mut State| state.settings.diff_split = split)
                    .build(kit)
                    .key(key),
                selected,
            ));
        }
    }
    let mut file_controls = row()
        .items_center()
        .gap(space::XS)
        .ml(action_gap)
        .children(file_buttons);
    if show_menu {
        let target = menus::FileMenu::Full(file.source, file.path.clone());
        file_controls = file_controls.child(menus::file_menu(
            target.is_open(state),
            target,
            if conflicts {
                fl!("conflict-actions")
            } else {
                fl!("file-change-actions")
            },
            tab.busy(),
            kit,
            overlays,
            || {
                if conflicts {
                    working::file_actions(
                        file.source,
                        diff,
                        tab.working.as_ref().is_some_and(|tree| tree.merge_tool),
                    )
                } else {
                    hunk_actions(hunks.unwrap_or_default(), file.source)
                }
            },
        ));
    }
    bar.children(identity)
        .children(has_navigation.then_some(navigation))
        .children(text_diff.then_some(wrap_controls))
        .children(text_diff.then_some(layout_controls))
        .children((action_count > 0).then_some(file_controls))
}

fn hunk_actions(hunks: &[Hunk], source: FileSource) -> Vec<(String, menus::Action)> {
    hunks
        .iter()
        .enumerate()
        .map(|(index, hunk)| {
            let line = hunk.new_start;
            let label = if source == FileSource::Staged {
                fl!("unstage-hunk-at", line = line)
            } else {
                fl!("stage-hunk-at", line = line)
            };
            (label, menus::Action::PatchHunk(index))
        })
        .collect()
}

fn file_banners(file: &OpenFile, kit: &Kit) -> El {
    let Some(edit) = &file.edit else {
        return col();
    };
    let disk_warning = edit.disk_changed && !edit.disk_changed_dismissed;
    if !disk_warning && edit.preview_error.is_none() {
        return col();
    }
    let mut banners = col().w_full().px(space::L).py(space::M).gap(space::S);
    if disk_warning {
        let path = file.path.clone();
        let overwrite_path = path.clone();
        let dismiss_path = path.clone();
        let dirty = edit.dirty;
        let overwrite = dirty.then(|| {
            Button::new(fl!("overwrite"))
                .variant(ButtonVariant::Submit)
                .on_press(move |state: &mut State| {
                    if let Some(tab) = state.tab_mut()
                        && let Err(error) = tab.save_file(&overwrite_path, true)
                    {
                        tab.error = Some(error);
                    }
                })
                .build(kit)
                .key("overwrite-file")
        });
        let reload = Button::new(fl!("reload"))
            .variant(if dirty {
                ButtonVariant::Neutral
            } else {
                ButtonVariant::Submit
            })
            .on_press(move |state: &mut State| {
                if dirty {
                    state.repository_dialog(Dialog::Reload { path: path.clone() });
                } else if let Some(tab) = state.tab_mut()
                    && let Err(error) = tab.reload_file(&path)
                {
                    tab.error = Some(error);
                }
            })
            .build(kit)
            .key("reload-file");
        let dismiss = icon_button(kit.glyph.close, fl!("dismiss"))
            .on_press(move |state: &mut State| {
                if let Some(edit) = state
                    .tab_mut()
                    .and_then(active_file_mut)
                    .filter(|file| file.path == dismiss_path)
                    .and_then(|file| file.edit.as_mut())
                {
                    edit.disk_changed_dismissed = true;
                }
            })
            .build(kit)
            .key("dismiss-disk-change");
        banners = banners.child(
            banner(
                &lucide::CIRCLE_ALERT,
                fl!("file-changed-on-disk"),
                overwrite.into_iter().chain([reload, dismiss]),
                kit,
            )
            .key("disk-change-banner"),
        );
    }
    if let Some(error) = &edit.preview_error {
        banners = banners.child(
            row()
                .w_full()
                .items_center()
                .gap(space::S)
                .child(
                    icon(&lucide::CIRCLE_ALERT, size::ICON)
                        .color(kit.c.danger.fg)
                        .a11y_hidden(),
                )
                .child(
                    text(fl!("preview-error", message = error.message.as_str()))
                        .font(kit.ty.small)
                        .color(kit.c.danger.fg)
                        .wrap(),
                ),
        );
    }
    banners
}

pub(super) fn patch_hunks<'a>(tab: &'a RepoTab, file: &'a OpenFile) -> Option<&'a [Hunk]> {
    let diff = file.diff.as_ref()?;
    if diff.kind != ChangeKind::Modified {
        return None;
    }
    match file.source {
        FileSource::Staged => file.contextual.as_deref().map(Vec::as_slice),
        FileSource::Unstaged => match &file.edit {
            Some(edit) => edit.current_hunks(),
            None => tab.cached_hunks(diff.version),
        },
        _ => None,
    }
    .filter(|hunks| !hunks.is_empty())
}

pub(super) fn apply_hunk(state: &mut State, index: usize) {
    let (path, patch, reverse, dirty) = {
        let Some(tab) = state.tab().filter(|tab| !tab.busy()) else {
            return;
        };
        let Some(file) = active_file(tab) else {
            return;
        };
        let Some(hunk) = patch_hunks(tab, file).and_then(|hunks| hunks.get(index)) else {
            return;
        };
        (
            file.path.clone(),
            crate::diff::hunk_patch(&file.path, hunk),
            file.source == FileSource::Staged,
            file.edit.as_ref().is_some_and(|edit| edit.dirty),
        )
    };
    let Some(tab) = state.tab_mut() else {
        return;
    };
    if !reverse
        && dirty
        && let Err(error) = tab.save_file(&path, false)
    {
        tab.error = Some(error);
        return;
    }
    tab.run(Command::ApplyPatch { patch, reverse });
}
