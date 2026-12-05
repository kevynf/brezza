use rune::text::RichLayoutOptions;
use rune::{El, Live, ScrollSpec, col, row};
use rune_kit::{Kit, ScrollBar, ScrollBarStyle};

use crate::design::{diff_font, size, space};

use super::Gutter;
use crate::app::State;

pub(in crate::app) struct Viewport {
    width: f32,
    code_width: f32,
    offset: Live<[f32; 2]>,
}

impl Default for Viewport {
    fn default() -> Self {
        Self {
            width: 0.0,
            code_width: 0.0,
            offset: Live::new([0.0, 0.0]),
        }
    }
}

impl Viewport {
    pub(in crate::app) fn reset_code_width(&mut self) {
        self.code_width = 0.0;
    }

    pub(in crate::app) fn layout(
        &self,
        last_line: usize,
        split: bool,
        wrap: bool,
        kit: &Kit,
    ) -> Layout {
        Layout {
            width: self.width,
            gutter: Gutter::new(
                last_line,
                rune::text::measure("0", &[], diff_font(kit), None).0,
            ),
            split,
            wrap,
        }
    }

    pub(in crate::app) fn offset(&self) -> Live<[f32; 2]> {
        self.offset.clone()
    }

    pub(in crate::app) fn scroll(
        &self,
        key: &'static str,
        contents: El,
        layout: Layout,
        widest: Option<f32>,
        saved: &Live<[f32; 2]>,
        kit: &Kit,
    ) -> El {
        let [x, y] = saved.get();
        let saved = saved.clone();
        let offset = self.offset.clone();
        let scroll = col()
            .key(key)
            .grow(1.0)
            .min_h(0.0)
            .on_layout_tx(|state: &mut State, rect, tx| {
                let view = &mut state.diff_viewport;
                if (view.width - rect[2]).abs() > 0.5 {
                    view.width = rect[2];
                } else {
                    tx.live_only();
                }
            })
            .scroll(ScrollSpec {
                stick_bottom: false,
            })
            .on_mount(move |_: &mut State, tx| {
                if x > 0.0 || y > 0.0 {
                    tx.scroll_to_instant(key, if layout.wrap { 0.0 } else { x }, y);
                }
                tx.live_only();
            })
            .on_scroll_offset(move |at| {
                let [x, y] = at.offset;
                saved.set([x, y]);
                offset.set([-x, 0.0]);
            });
        let style = ScrollBarStyle::from_kit(kit);
        let scroll = if layout.wrap {
            scroll.child(contents).scroll_bar_styled(style)
        } else {
            let minimum = if widest.is_none() { x } else { 0.0 };
            let overflow = (self.code_width.max(widest.unwrap_or_default()) - layout.code_width())
                .max(minimum);
            scroll
                .scroll_xy()
                .child(contents.min_w(layout.width + overflow))
                .scroll_bars_xy_styled(style, style.horizontal())
        };
        let divider = layout.split.then(|| {
            row()
                .key("diff-divider")
                .absolute(0.0, 0.0)
                .w_full()
                .h_full()
                .justify_center()
                .a11y_hidden()
                .child(col().w(size::DIVIDER).h_full().fill(kit.c.border_weak))
        });
        col()
            .grow(1.0)
            .min_h(0.0)
            .pt(if layout.split { 0.0 } else { space::S })
            .children(divider)
            .child(scroll)
    }
}

#[derive(Clone, Copy)]
pub(in crate::app) struct Layout {
    width: f32,
    pub(in crate::app) split: bool,
    wrap: bool,
    pub(in crate::app) gutter: Gutter,
}

impl Layout {
    fn code_width(self) -> f32 {
        let pane = if self.split {
            (self.width - space::M) * 0.5
        } else {
            self.width
        };
        (pane - self.gutter.width(self.split) - space::M).max(1.0)
    }

    pub(super) fn unified_wrap_width(self) -> Option<f32> {
        (self.wrap && !self.split && self.width > 0.0).then(|| self.code_width())
    }

    pub(in crate::app) fn line_height(self, code: &str, kit: &Kit) -> f32 {
        if !self.wrap || self.width <= 0.0 {
            return size::LINE;
        }
        rune::text::measure_with(
            code,
            &[],
            diff_font(kit),
            Some(self.code_width()),
            RichLayoutOptions::default()
                .wrap_anywhere()
                .byte_order(true),
        )
        .1
        .max(size::LINE)
    }

    pub(in crate::app) fn code_slot(self, code: El, offset: &Live<[f32; 2]>) -> El {
        let slot = col().grow(1.0).min_w(0.0).pr(space::M);
        if self.wrap {
            return slot.child(code.wrap_anywhere().w_full().min_w(0.0));
        }
        let width = self.code_width();
        slot.child(col().w_full().items_start().clip_soft(0.0).child(
            code.nowrap().min_w(width).live_offset(offset).on_layout_tx(
                move |state: &mut State, rect, tx| {
                    let view = &mut state.diff_viewport;
                    if rect[2] > view.code_width.max(width) + 0.5 {
                        view.code_width = rect[2];
                    } else {
                        tx.live_only();
                    }
                },
            ),
        ))
    }

    pub(in crate::app) fn pin_gutters(self, row: El) -> El {
        if self.wrap || self.width <= 0.0 {
            row
        } else {
            row.w(self.width).sticky_left(0.0)
        }
    }

    pub(in crate::app) fn panes(self, left: El, right: El) -> El {
        row()
            .w_full()
            .items_stretch()
            .child(left.w(0.0).min_w(0.0).grow(1.0))
            .gap(space::M)
            .child(right.w(0.0).min_w(0.0).grow(1.0))
    }
}
