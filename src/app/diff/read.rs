use std::cell::Cell;
use std::sync::Arc;

use rune::{El, GrowthSpec, Live, TextSelection, TextStyle, col, row, text};
use rune_kit::{Kit, syntax::SyntaxTheme};

use crate::app::State;
use crate::design::{diff_font, size, syntax_theme};
use crate::model::{DiffLine, Hunk, LineKind};
use crate::tab::OpenFile;

use super::{CharacterWrap, Layout, emphasis, line_background, spans, wrapped_unified_line};

pub(super) const SCROLL_KEY: &str = "read-diff-scroll";

#[derive(Clone, Copy)]
struct Line {
    hunk: usize,
    index: usize,
}

pub(in crate::app) struct ReadOnly {
    hunks: Arc<Vec<Hunk>>,
    unified: Vec<Line>,
    split: Vec<(Option<Line>, Option<Line>)>,
    unified_changes: Vec<usize>,
    split_changes: Vec<usize>,
    last_line: usize,
    widest: [Option<(usize, Line)>; 2],
    measured_width: Cell<Option<(u64, TextStyle, f32)>>,
}

impl ReadOnly {
    pub(in crate::app) fn sync(view: &mut Option<Self>, hunks: Option<&Arc<Vec<Hunk>>>) -> bool {
        let Some(hunks) = hunks else {
            return view.take().is_some();
        };
        if view
            .as_ref()
            .is_some_and(|view| Arc::ptr_eq(&view.hunks, hunks))
        {
            return false;
        }
        *view = Some(Self::new(hunks.clone()));
        true
    }

    fn new(hunks: Arc<Vec<Hunk>>) -> Self {
        let mut view = Self {
            hunks: hunks.clone(),
            unified: Vec::new(),
            split: Vec::new(),
            unified_changes: Vec::new(),
            split_changes: Vec::new(),
            last_line: 0,
            widest: [None; 2],
            measured_width: Cell::new(None),
        };
        let mut removed = Vec::new();
        let mut added = Vec::new();
        for (hunk, data) in hunks.iter().enumerate() {
            let mut start = 0;
            for run in data
                .lines
                .chunk_by(|a, b| (a.kind == LineKind::Context) == (b.kind == LineKind::Context))
            {
                let changed = run[0].kind != LineKind::Context;
                if changed {
                    view.unified_changes.push(view.unified.len());
                    view.split_changes.push(view.split.len());
                }
                for (offset, line) in run.iter().enumerate() {
                    let at = Line {
                        hunk,
                        index: start + offset,
                    };
                    view.unified.push(at);
                    view.last_line = view
                        .last_line
                        .max(line.old_no.max(line.new_no).unwrap_or_default() as usize);
                    let code = line.text.trim_end_matches('\r');
                    let mut columns = 0;
                    for b in code.bytes() {
                        columns += if b == b'\t' { 4 - columns % 4 } else { 1 };
                    }
                    let widest = &mut view.widest[usize::from(!code.is_ascii())];
                    if widest.is_none_or(|(count, _)| columns > count) {
                        *widest = Some((columns, at));
                    }
                    match line.kind {
                        LineKind::Context => view.split.push((Some(at), Some(at))),
                        LineKind::Removed => removed.push(at),
                        LineKind::Added => added.push(at),
                    }
                }
                view.split.extend(
                    (0..removed.len().max(added.len()))
                        .map(|i| (removed.get(i).copied(), added.get(i).copied())),
                );
                removed.clear();
                added.clear();
                start += run.len();
            }
        }
        view
    }

    fn line(&self, line: Line) -> &DiffLine {
        &self.hunks[line.hunk].lines[line.index]
    }

    pub(super) fn changes(&self, split: bool) -> &[usize] {
        if split {
            &self.split_changes
        } else {
            &self.unified_changes
        }
    }

    fn len(&self, split: bool) -> usize {
        if split {
            self.split.len()
        } else {
            self.unified.len()
        }
    }

    fn width(&self, font: TextStyle) -> f32 {
        let epoch = rune::text::font_epoch();
        if let Some((seen, measured_font, width)) = self.measured_width.get()
            && (seen, measured_font) == (epoch, font)
        {
            return width;
        }
        let width = self
            .widest
            .iter()
            .flatten()
            .map(|&(_, at)| {
                let code = self.line(at).text.trim_end_matches('\r');
                rune::text::measure(code, &[], font, None).0
            })
            .fold(0.0, f32::max);
        self.measured_width.set(Some((epoch, font, width)));
        width
    }

    fn row(&self, index: usize, view: RowView<'_>) -> El {
        let RowView { layout, kit, .. } = view;
        if layout.split {
            let (old, new) = self.split[index];
            let old = old.map(|i| self.line(i));
            let new = new.map(|i| self.line(i));
            let height = [old, new]
                .into_iter()
                .flatten()
                .map(|line| layout.line_height(line.text.trim_end_matches('\r'), kit))
                .fold(size::LINE, f32::max);
            let pane = |line: Option<&DiffLine>, old: bool| {
                line.map_or_else(|| col().h(height), |line| view.line(line, old, height))
            };
            layout.panes(pane(old, true), pane(new, false))
        } else {
            let line = self.line(self.unified[index]);
            if let Some(wrap) = view.character_wrap {
                wrapped_unified_line(line, layout.gutter, wrap, view.syntax, kit)
            } else {
                view.line(line, true, size::LINE)
            }
        }
    }
}

struct RowView<'a> {
    layout: Layout,
    offset: &'a Live<[f32; 2]>,
    syntax: &'a SyntaxTheme,
    kit: &'a Kit,
    character_wrap: Option<CharacterWrap>,
}

impl RowView<'_> {
    fn line(&self, line: &DiffLine, old: bool, height: f32) -> El {
        let kit = self.kit;
        let gutter = self.layout.gutter;
        let number = if old { line.old_no } else { line.new_no };
        let mut marks = row().w_full().min_h(height);
        marks =
            marks.child(gutter.number(number.map(|n| n as usize), true, line.kind, height, kit));
        if !self.layout.split {
            marks = marks.child(gutter.number(
                line.new_no.map(|n| n as usize),
                false,
                line.kind,
                height,
                kit,
            ));
        }
        let content = line.text.trim_end_matches('\r');
        let code = text(if content.is_empty() { "\n" } else { content })
            .font(diff_font(kit))
            .color(kit.c.text_base)
            .selectable(true)
            .selection_color(kit.selection())
            .text_byte_order(true)
            .spans(spans(line, 0, self.syntax).collect::<Vec<_>>())
            .text_highlights(emphasis(line, 0, kit));
        let code = if content.is_empty() {
            code.max_h(size::LINE)
        } else {
            code
        };
        marks
            .fill(line_background(line.kind, kit))
            .child(gutter.sign(line.kind, height, kit))
            .child(self.layout.code_slot(code, self.offset))
    }
}

fn copy_split(selection: &TextSelection) -> Option<String> {
    let mut copied = String::new();
    let mut previous_row = None;
    for piece in selection.texts().iter().filter(|piece| piece.is_selected()) {
        let (row, _) = piece.path().split_once('/')?;
        if let Some(previous) = previous_row {
            copied.push(if previous == row { '\t' } else { '\n' });
        }
        copied.push_str(piece.text().trim_end_matches('\n'));
        previous_row = Some(row);
    }
    Some(copied)
}

pub(super) fn view(
    state: &State,
    file: &ReadOnly,
    opened: &OpenFile,
    split: bool,
    kit: &Kit,
) -> El {
    let wrap = state.settings.diff_wrap;
    let viewport = &state.diff_viewport;
    let layout = viewport.layout(file.last_line, split, wrap, kit);
    let character_wrap = layout.unified_wrap_width().map(|width| {
        let font = diff_font(kit);
        CharacterWrap {
            width,
            cell: rune::text::advance("0", font),
            font,
        }
    });
    let syntax = syntax_theme(kit);
    let look = kit.clone();
    let offset = viewport.offset();
    let count = file.len(split);
    let version = Arc::as_ptr(&file.hunks) as usize;
    let contents = col()
        .key("lines")
        .w_full()
        .growth(GrowthSpec::default())
        .selection_group(true)
        .virtual_rows(
            count,
            size::LINE,
            |_: &State, index| index.to_string().into(),
            move |state: &State, index| {
                state
                    .read_diff
                    .as_ref()
                    .filter(|file| index < file.len(split))
                    .map_or_else(col, |file| {
                        layout.pin_gutters(file.row(
                            index,
                            RowView {
                                layout,
                                offset: &offset,
                                syntax: &syntax,
                                kit: &look,
                                character_wrap,
                            },
                        ))
                    })
            },
        )
        .virtual_rows_version((version, split))
        .virtual_overscan(0.5, 0.25);
    let contents = if split {
        contents.selection_copy(copy_split)
    } else {
        contents
    };
    let width = if wrap {
        0.0
    } else {
        file.width(diff_font(kit))
    };
    viewport.scroll(
        SCROLL_KEY,
        contents,
        layout,
        Some(width),
        &opened.diff_scroll[usize::from(split)],
        kit,
    )
}
