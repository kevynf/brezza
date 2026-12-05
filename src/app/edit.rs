use std::ops::Range;
use std::path::PathBuf;
use std::sync::Arc;

use rune::{El, GrowthSpec, Key, KeyEvent, Live, TextEdit, Tx, col, el, row, text, text_input};
use rune_kit::Kit;

use crate::design::{diff_font, size, syntax_theme};
use crate::fl;
use crate::model::{Hunk, LineKind};
use crate::tab::{EditState, OpenFile, RepoTab};

use super::diff::{Layout, emphasis, line_background, spans};
use super::{Page, State};

const BLOCK_LINES: usize = 16;
const INDENT_SPACES: usize = 4;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Side {
    Both,
    Old,
    New,
}

struct Block {
    range: Range<usize>,
    hunk: usize,
    old: Vec<usize>,
    new: Vec<usize>,
    changed: bool,
    first_line: usize,
    input: Option<TextEdit>,
}

impl Block {
    fn new(
        edit: &EditState,
        starts: &[usize],
        hunk: usize,
        old: &[usize],
        new: &[(usize, usize)],
        changed: bool,
    ) -> Self {
        let range = new
            .first()
            .zip(new.last())
            .and_then(|(&(_, first), &(_, last))| {
                let start = *starts.get(first - 1)?;
                let end = starts.get(last).map_or(edit.text.len(), |&next| next - 1);
                Some(start..end)
            });
        let input = range.as_ref().map(|range| input(&edit.text[range.clone()]));
        Self {
            range: range.unwrap_or_default(),
            hunk,
            old: old.to_vec(),
            new: new.iter().map(|&(index, _)| index).collect(),
            changed,
            first_line: new.first().map_or(0, |&(_, number)| number),
            input,
        }
    }
}

pub(super) struct Editor {
    repo: PathBuf,
    path: String,
    generation: u64,
    preview: Option<Arc<Vec<Hunk>>>,
    blocks: Vec<Block>,
    unified: Vec<(usize, Side)>,
    split_changes: Vec<usize>,
    unified_changes: Vec<usize>,
    old_last_line: usize,
    new_last_line: usize,
}

impl Editor {
    fn changes(&self, split: bool) -> &[usize] {
        if split {
            &self.split_changes
        } else {
            &self.unified_changes
        }
    }

    fn new(repo: PathBuf, path: String, edit: &mut EditState) -> Self {
        let mut starts = vec![0];
        starts.extend(edit.text.match_indices('\n').map(|(index, _)| index + 1));
        let mut editor = Self {
            repo,
            path,
            generation: edit.generation,
            preview: edit.preview.clone().filter(|_| edit.preview_current()),
            blocks: Vec::new(),
            unified: Vec::new(),
            split_changes: Vec::new(),
            unified_changes: Vec::new(),
            old_last_line: 0,
            new_last_line: starts.len() - usize::from(edit.text.ends_with('\n')),
        };
        if let Some(preview) = editor.preview.clone() {
            for (hunk_index, hunk) in preview.iter().enumerate() {
                editor.old_last_line = editor.old_last_line.max(
                    hunk.old_start
                        .saturating_add(hunk.old_len.saturating_sub(1))
                        as usize,
                );
                let mut offset = 0;
                for run in hunk
                    .lines
                    .chunk_by(|a, b| (a.kind == LineKind::Context) == (b.kind == LineKind::Context))
                {
                    let changed = run[0].kind != LineKind::Context;
                    let old = run
                        .iter()
                        .enumerate()
                        .filter_map(|(index, line)| line.old_no.map(|_| offset + index))
                        .collect::<Vec<_>>();
                    let new = run
                        .iter()
                        .enumerate()
                        .filter_map(|(index, line)| {
                            line.new_no.map(|number| (offset + index, number as usize))
                        })
                        .collect::<Vec<_>>();
                    let start = editor.blocks.len();
                    if changed {
                        editor.split_changes.push(start);
                        editor.unified_changes.push(editor.unified.len());
                    }
                    for index in (0..old.len().max(new.len())).step_by(BLOCK_LINES) {
                        editor.blocks.push(Block::new(
                            edit,
                            &starts,
                            hunk_index,
                            chunk(&old, index),
                            chunk(&new, index),
                            changed,
                        ));
                    }
                    let indices = start..editor.blocks.len();
                    if changed {
                        editor.unified.extend(indices.clone().filter_map(|index| {
                            (!editor.blocks[index].old.is_empty()).then_some((index, Side::Old))
                        }));
                    }
                    editor.unified.extend(indices.filter_map(|index| {
                        editor.blocks[index]
                            .input
                            .as_ref()
                            .map(|_| (index, Side::New))
                    }));
                    offset += run.len();
                }
            }
        }
        if editor.blocks.iter().all(|block| block.input.is_none()) {
            let lines = (1..=editor.new_last_line)
                .map(|number| (usize::MAX, number))
                .collect::<Vec<_>>();
            for new in lines.chunks(BLOCK_LINES) {
                editor.unified.push((editor.blocks.len(), Side::New));
                editor
                    .blocks
                    .push(Block::new(edit, &starts, 0, &[], new, false));
            }
        }
        let mut saved_inputs = std::mem::take(&mut edit.inputs);
        for block in &mut editor.blocks {
            let Some(fresh) = block.input.as_mut() else {
                continue;
            };
            if let Some(input) = saved_inputs.remove(&block.range)
                && fresh.text == input.text
            {
                *fresh = input;
                continue;
            }
            let mut candidates = saved_inputs.iter().filter(|(range, input)| {
                let caret = range.start + input.focus;
                range.start < block.range.end
                    && block.range.start < range.end
                    && (block.range.start..=block.range.end).contains(&caret)
            });
            if let Some((range, saved)) = candidates.next()
                && candidates.next().is_none()
                && let Some(input) = restore_input(saved, range, &block.range, &edit.text)
            {
                let range = range.clone();
                saved_inputs.remove(&range);
                *fresh = input;
            }
        }
        editor
    }

    fn rows(&self, split: bool) -> usize {
        if split {
            self.blocks.len()
        } else {
            self.unified.len()
        }
    }

    fn row(&self, split: bool, index: usize) -> (usize, Side) {
        if split {
            (index, Side::Both)
        } else {
            self.unified[index]
        }
    }
}

fn chunk<T>(items: &[T], start: usize) -> &[T] {
    &items[start.min(items.len())..(start + BLOCK_LINES).min(items.len())]
}

fn input(value: &str) -> TextEdit {
    let mut input = TextEdit::new(value);
    input.set_byte_order(true);
    input
}

fn restore_input(
    saved: &TextEdit,
    previous: &Range<usize>,
    current: &Range<usize>,
    text: &str,
) -> Option<TextEdit> {
    if text.get(previous.clone())? != saved.text {
        return None;
    }
    let overlap = previous.start.max(current.start)..previous.end.min(current.end);
    let before = text.get(current.start..overlap.start)?;
    let after = text.get(overlap.end..current.end)?;
    let trim_before = text.get(previous.start..overlap.start)?;
    let trim_after = text.get(overlap.end..previous.end)?;
    let project = |edit: &TextEdit| {
        let kept = edit
            .text
            .strip_prefix(trim_before)?
            .strip_suffix(trim_after)?;
        let caret = |at: usize| before.len() + at.saturating_sub(trim_before.len()).min(kept.len());
        Some((
            format!("{before}{kept}{after}"),
            caret(edit.anchor),
            caret(edit.focus),
        ))
    };

    let (_, anchor, focus) = project(saved)?;
    let (undos, redos) = saved.history_len();
    let mut history = saved.clone();
    let mut compatible = 0;
    for _ in 0..undos {
        history.undo();
        if project(&history).is_none() {
            history.redo();
            break;
        }
        compatible += 1;
    }
    let (oldest, start_anchor, start_focus) = project(&history)?;
    let mut restored = input(&oldest);
    restored.set_selection(start_anchor, start_focus);
    let mut redo_steps = 0;
    for step in 0..compatible + redos {
        history.redo();
        let Some((next, next_anchor, next_focus)) = project(&history) else {
            break;
        };
        if restored.text != next {
            restored.undo_group(|edit| {
                edit.set_selection(0, edit.text.len());
                edit.insert(&next);
                edit.set_selection(next_anchor, next_focus);
            });
            redo_steps += usize::from(step >= compatible);
        }
    }
    for _ in 0..redo_steps {
        restored.undo();
    }
    restored.set_selection(anchor, focus);
    (restored.text == text.get(current.clone())?).then_some(restored)
}

pub(super) fn remember_inputs(editor: Editor, tab: &mut RepoTab) {
    if editor.repo != tab.path {
        return;
    }
    let Some(edit) = tab
        .open_files
        .iter_mut()
        .find(|file| file.path == editor.path)
        .and_then(|file| file.edit.as_mut())
        .filter(|edit| edit.generation == editor.generation)
    else {
        return;
    };
    for Block { range, input, .. } in editor.blocks {
        if let Some(mut input) = input
            && (input.has_history()
                || input.anchor != input.text.len()
                || input.focus != input.text.len())
        {
            input.focused = false;
            input.cancel_composition();
            input.break_history_group();
            edit.inputs.insert(range, input);
        }
    }
}

pub(super) fn sync(editor: &mut Option<Editor>, tab: &mut RepoTab) -> bool {
    let active = tab.active_file.as_deref().and_then(|path| {
        tab.open_files
            .iter()
            .position(|file| file.path == path && file.shows_editor())
    });
    let Some(index) = active else {
        return editor.take().is_some_and(|editor| {
            remember_inputs(editor, tab);
            true
        });
    };
    let file = &tab.open_files[index];
    let edit = file.edit.as_ref().expect("active editable file");
    if let Some(existing) = editor.as_ref()
        && existing.repo == tab.path
        && existing.path == file.path
        && existing.generation == edit.generation
    {
        let same_preview = match (&existing.preview, &edit.preview) {
            (Some(old), Some(new)) => Arc::ptr_eq(old, new),
            (None, None) => true,
            _ => false,
        };
        if !edit.preview_current()
            || same_preview
            || existing
                .blocks
                .iter()
                .filter_map(|block| block.input.as_ref())
                .any(|input| input.focused)
        {
            return false;
        }
    }
    if let Some(existing) = editor.take() {
        remember_inputs(existing, tab);
    }
    let file = &mut tab.open_files[index];
    *editor = Some(Editor::new(
        tab.path.clone(),
        file.path.clone(),
        file.edit.as_mut().expect("active editable file"),
    ));
    true
}

fn apply(state: &mut State, index: usize) {
    let (Some(tab), Some(editor)) = (
        state
            .tabs
            .get_mut(state.settings.active)
            .and_then(Page::repo_mut),
        &mut state.editor,
    ) else {
        return;
    };
    if tab.active_file.as_deref() != Some(&editor.path) {
        return;
    }
    let Some(edit) = tab
        .open_files
        .iter_mut()
        .find(|file| file.path == editor.path)
        .and_then(|file| file.edit.as_mut())
    else {
        return;
    };
    let (_, remaining) = editor.blocks.split_at_mut(index);
    let Some((block, after)) = remaining.split_first_mut() else {
        return;
    };
    let Some(input) = &block.input else {
        return;
    };
    if edit.generation != editor.generation || edit.text[block.range.clone()] == input.text {
        return;
    }
    let old_len = block.range.len();
    let old_lines = edit.text[block.range.clone()]
        .bytes()
        .filter(|byte| *byte == b'\n')
        .count();
    let new_lines = input.text.bytes().filter(|byte| *byte == b'\n').count();
    let old_ends_with_newline = edit.text.ends_with('\n');
    edit.text.replace_range(block.range.clone(), &input.text);
    block.range.end = block.range.start + input.text.len();
    let offset = input.text.len() as isize - old_len as isize;
    let line_delta = new_lines as isize - old_lines as isize;
    let ending_delta = isize::from(old_ends_with_newline) - isize::from(edit.text.ends_with('\n'));
    editor.new_last_line = editor
        .new_last_line
        .saturating_add_signed(line_delta + ending_delta);
    for block in after {
        if block.input.is_none() {
            continue;
        }
        block.range.start = block.range.start.saturating_add_signed(offset);
        block.range.end = block.range.end.saturating_add_signed(offset);
        if block.first_line != 0 {
            block.first_line = block.first_line.saturating_add_signed(line_delta);
        }
    }
    edit.touch(state.now);
    editor.generation = edit.generation;
}

pub(super) fn change_rows(state: &State) -> Option<&[usize]> {
    state
        .editor
        .as_ref()
        .map(|editor| editor.changes(state.settings.diff_split))
}

fn field(state: &mut State, index: usize) -> &mut TextEdit {
    state.editor.as_mut().expect("rendered editor").blocks[index]
        .input
        .as_mut()
        .expect("rendered input")
}

fn field_key(index: usize) -> String {
    format!("edit-block-{index}")
}

fn tab_edit(input: &mut TextEdit, outdent: bool) {
    if input.is_composing() {
        return;
    }
    if !outdent {
        input.insert("\t");
        return;
    }
    input.undo_group(|input| {
        if !input.selected().is_empty() {
            input.insert("");
        }
        let caret = input.focus;
        let start = input.line_range(input.line_of_byte(caret)).start;
        let tail = &input.text.as_bytes()[start..];
        let prefix = &tail[..tail.len().min(INDENT_SPACES)];
        let length = if prefix.starts_with(b"\t") {
            1
        } else if prefix.iter().all(|&byte| byte == b' ') {
            prefix.len()
        } else {
            0
        };
        if length > 0 {
            input.set_selection(start, start + length);
            input.insert("");
            input.set_caret(caret.saturating_sub(length).max(start));
        }
    });
}

fn move_at_boundary(state: &mut State, index: usize, key: &KeyEvent, tx: &mut Tx) -> bool {
    if key.mods.primary() || key.mods.alt || key.mods.shift {
        return false;
    }
    let split = state.settings.diff_split;
    let wrap = state.settings.diff_wrap;
    let Some(editor) = &mut state.editor else {
        return false;
    };
    let Some(input) = &editor.blocks[index].input else {
        return false;
    };
    if input.anchor != input.focus || input.is_composing() {
        return false;
    }
    let (forward, column) = match key.key {
        Key::Left if input.focus == 0 => (false, None),
        Key::Right if input.focus == input.text.len() => (true, None),
        Key::Up if !wrap && input.line_of_byte(input.focus) == 0 => {
            (false, Some(input.text[..input.focus].chars().count()))
        }
        Key::Down if !wrap && !input.text[input.focus..].contains('\n') => (
            true,
            Some(
                input.text[..input.focus]
                    .rsplit('\n')
                    .next()
                    .unwrap_or_default()
                    .chars()
                    .count(),
            ),
        ),
        _ => return false,
    };
    let target = if forward {
        (index + 1..editor.blocks.len()).find(|&i| editor.blocks[i].input.is_some())
    } else {
        (0..index).rev().find(|&i| editor.blocks[i].input.is_some())
    };
    let Some(target) = target else {
        return false;
    };
    let input = editor.blocks[target]
        .input
        .as_mut()
        .expect("editable block");
    let position = match column {
        Some(column) => {
            let start = if forward {
                0
            } else {
                input.text.rfind('\n').map_or(0, |at| at + 1)
            };
            let line = input.text[start..].split('\n').next().unwrap_or_default();
            start
                + line
                    .char_indices()
                    .nth(column)
                    .map_or(line.len(), |(at, _)| at)
        }
        None if forward => 0,
        None => input.text.len(),
    };
    input.set_caret(position);
    let row = if split {
        target
    } else {
        editor
            .unified
            .iter()
            .position(|&row| row == (target, Side::New))
            .expect("editable row")
    };
    tx.scroll_into_view_in("edit-scroll", row.to_string());
    tx.focus_when_shown(field_key(target), false);
    true
}

fn view_block(
    index: usize,
    side: Side,
    editor: &Editor,
    layout: Layout,
    scroll_offset: &Live<[f32; 2]>,
    kit: &Kit,
) -> El {
    let block = &editor.blocks[index];
    let hunk = editor
        .preview
        .as_ref()
        .and_then(|hunks| hunks.get(block.hunk));
    let left_lines = block
        .old
        .iter()
        .filter(|_| side != Side::New)
        .map(|&i| &hunk.expect("old diff lines").lines[i])
        .collect::<Vec<_>>();
    let input = block.input.as_ref().filter(|_| side != Side::Old);
    let right_lines = input.map_or_else(Vec::new, |input| input.text.split('\n').collect());
    let left_heights: Vec<_> = left_lines
        .iter()
        .map(|line| layout.line_height(line.text.trim_end_matches('\r'), kit))
        .collect();
    let right_heights: Vec<_> = right_lines
        .iter()
        .map(|line| layout.line_height(line, kit))
        .collect();
    let theme = syntax_theme(kit);
    let gutter = layout.gutter;
    let new_kind = if block.changed {
        LineKind::Added
    } else {
        LineKind::Context
    };
    let empty = kit.alpha(kit.c.text_base, 0.03);
    let mut left = col().min_w(0.0).fill(empty);
    for (index, line) in left_lines.iter().enumerate() {
        let height = left_heights[index].max(right_heights.get(index).copied().unwrap_or_default());
        let mut line_row = row()
            .w_full()
            .min_h(height)
            .fill(line_background(line.kind, kit))
            .child(gutter.number(
                line.old_no.map(|number| number as usize),
                true,
                line.kind,
                height,
                kit,
            ));
        if !layout.split {
            line_row = line_row.child(gutter.number(None, false, line.kind, height, kit));
        }
        line_row = line_row.child(gutter.sign(line.kind, height, kit));
        let code = text(line.text.trim_end_matches('\r'))
            .font(diff_font(kit))
            .color(kit.c.text_base)
            .spans(spans(line, 0, &theme).collect::<Vec<_>>())
            .text_highlights(emphasis(line, 0, kit))
            .selectable(true);
        left = left.child(line_row.child(layout.code_slot(code, scroll_offset)));
    }
    let mut right = col().min_w(0.0).fill(empty);
    if let Some(input) = input {
        let block_number = index + 1;
        let mut field = text_input(input, diff_font(kit))
            .key(field_key(index))
            .label(fl!("edit-file-block", block = block_number))
            .min_h(size::LINE)
            .color(kit.c.text_base)
            .caret(kit.c.text_base, kit.selection())
            .on_edit(move |state: &mut State| field(state, index))
            .on_input_change(move |state: &mut State, _| apply(state, index))
            .on_input_key(move |state, key, tx| {
                if key.key == Key::Tab
                    && key.mods
                        == (rune::Mods {
                            shift: key.mods.shift,
                            ..rune::Mods::default()
                        })
                {
                    tab_edit(field(state, index), key.mods.shift);
                    apply(state, index);
                    return true;
                }
                (key.key == Key::Enter && key.mods.primary())
                    || move_at_boundary(state, index, key, tx)
            })
            .on_submit(move |state: &mut State, _| {
                field(state, index).insert("\n");
                apply(state, index);
            });
        let mut numbers = col().items_start();
        let mut syntax = Vec::new();
        let mut highlights = Vec::new();
        let mut start = 0;
        for (offset, line) in right_lines.iter().enumerate() {
            let line_h = right_heights[offset];
            let shared_h = line_h.max(left_heights.get(offset).copied().unwrap_or_default());
            let original = block
                .new
                .get(offset)
                .and_then(|&index| hunk?.lines.get(index));
            let mut marks = row().h(shared_h);
            if !layout.split {
                let old_number = original
                    .and_then(|line| line.old_no)
                    .map(|number| number as usize);
                marks = marks.child(gutter.number(old_number, true, new_kind, shared_h, kit));
            }
            numbers = numbers.child(
                marks
                    .child(gutter.number(
                        Some(block.first_line + offset),
                        layout.split,
                        new_kind,
                        shared_h,
                        kit,
                    ))
                    .child(gutter.sign(new_kind, shared_h, kit)),
            );
            if let Some(original) = original.filter(|old| old.text.trim_end_matches('\r') == *line)
            {
                syntax.extend(spans(original, start, &theme));
                highlights.extend(emphasis(original, start, kit));
            }
            if shared_h > line_h {
                let anchor = start + line.char_indices().last().map_or(0, |(index, _)| index);
                field = field.line_widget(anchor, shared_h - line_h, el().a11y_hidden());
            }
            start += line.len() + 1;
        }
        let pane = row()
            .w_full()
            .items_start()
            .fill(line_background(new_kind, kit));
        right = right.child(pane.child(numbers).child(layout.code_slot(
            field.spans(syntax).text_highlights(highlights),
            scroll_offset,
        )));
    }
    if layout.split {
        layout.panes(left, right)
    } else if side == Side::Old {
        left.w_full()
    } else {
        right.w_full()
    }
}

pub(super) fn view(state: &State, file: &OpenFile, editor: &Editor, kit: &Kit) -> El {
    let split = state.settings.diff_split;
    let viewport = &state.diff_viewport;
    let offset = viewport.offset();
    let look = kit.clone();
    let estimate = size::LINE * BLOCK_LINES as f32;
    let layout = viewport.layout(
        editor.old_last_line.max(editor.new_last_line),
        split,
        state.settings.diff_wrap,
        kit,
    );
    let contents = col()
        .key("blocks")
        .w_full()
        .growth(GrowthSpec::default())
        .virtual_rows(
            editor.rows(split),
            estimate,
            |_: &State, index| index.to_string().into(),
            move |state: &State, index| {
                state
                    .editor
                    .as_ref()
                    .filter(|editor| index < editor.rows(split))
                    .map_or_else(col, |editor| {
                        let (block, side) = editor.row(split, index);
                        layout.pin_gutters(view_block(block, side, editor, layout, &offset, &look))
                    })
            },
        )
        .virtual_rows_version(split)
        .virtual_overscan(0.5, 0.25);
    viewport.scroll(
        "edit-scroll",
        contents,
        layout,
        None,
        &file.diff_scroll[usize::from(split)],
        kit,
    )
}
