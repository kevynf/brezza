use rune::{Color, HelpLook, Shadow};
use rune_kit::syntax::{Syntax, SyntaxTheme};
use rune_kit::{
    ButtonMetrics, DialogMetrics, Glyphs, IconButtonMetrics, Kit, MenuMetrics, PopupBackdrop,
    SegmentedMetrics, TextAreaMetrics,
};

use crate::lucide;

pub const SUMMARY_MOTION: rune::Spring = rune::tok::motion::SNAP_EXIT;

pub mod space {
    pub const XS: f32 = 2.0;
    pub const S: f32 = 4.0;
    pub const M: f32 = 8.0;
    pub const L: f32 = 12.0;
    pub const XL: f32 = 16.0;
    pub const XXL: f32 = 24.0;
}

pub mod size {
    pub const TOP_BAR: f32 = 44.0;
    pub const COMMIT_ROW: f32 = 51.2;
    pub const HEADER: f32 = CONTROL + 2.0 * super::space::S;
    pub const CONTROL: f32 = 28.0;
    pub const LINE: f32 = 20.0;
    pub const BADGE: f32 = 18.0;
    pub const BADGE_MIN_CAP: f32 = 80.0;
    pub const BADGE_MAX_CAP: f32 = 180.0;
    pub const BADGE_WIDTH_FRACTION: f32 = 0.28;
    pub const ICON: f32 = super::text::BODY;
    pub const SMALL_ICON: f32 = super::text::CAPTION;
    pub const GLYPH: f32 = 16.0;
    pub const TAB_MIN: f32 = 56.0;
    pub const TAB_MIN_CLOSE: f32 = 80.0;
    pub const TAB_MAX: f32 = 220.0;
    pub const BRANCH_MAX: f32 = 240.0;
    pub const MENU: f32 = 200.0;
    pub const TOOLTIP: f32 = 500.0;
    pub const LOGO: f32 = 64.0;
    pub const PAGE_ACTION: f32 = 200.0;
    pub const DIALOG: f32 = 360.0;
    pub const EXIT_DIALOG: f32 = DIALOG + 2.0 * super::space::XL;
    pub const PALETTE: f32 = 480.0;
    pub const PALETTE_LIST: f32 = 320.0;
    pub const BANNER_TEXT_MIN: f32 = CONTROL * 4.0;
    pub const BANNER_TEXT_MAX: f32 = CONTROL * 7.0;
    pub const SIDEBAR: f32 = SIDEBAR_MIN;
    pub const SIDEBAR_MIN: f32 = 160.0;
    pub const SIDEBAR_MAX: f32 = 480.0;
    pub const LIST: f32 = 460.0;
    pub const LIST_MIN: f32 = 320.0;
    pub const DIVIDER: f32 = 1.0;
    pub const LIST_MAX_FRACTION: f32 = 0.7;
    pub const RECENT_PATH_FRACTION: f32 = 0.55;
}
pub mod radius {
    pub const S: u8 = 1;
    pub const M: u8 = S * 2;
    pub const L: u8 = M + super::space::S as u8;
}
pub mod text {
    pub const CAPTION: f32 = 11.0;
    pub const BODY: f32 = 13.0;
    pub const BODY_LINE: f32 = BODY * 1.2;
}
pub mod font {
    pub const WEIGHT: f32 = 400.0;
    pub const SANS: &[&str] = &[
        "Noto Sans",
        "Noto Sans SC",
        "Segoe UI",
        "Microsoft YaHei UI",
        "PingFang SC",
    ];
    pub const MONO: &[&str] = &[
        "Noto Sans Mono",
        "Cascadia Mono",
        "Consolas",
        "Menlo",
        "Noto Sans SC",
        "Microsoft YaHei UI",
    ];
}

pub mod graph {
    pub const LANE: f32 = 16.0;
    pub const DARK: [u32; 8] = [
        0x60a5fa, 0xa78bfa, 0x34d399, 0xfb923c, 0xf472b6, 0x22d3ee, 0xfacc15, 0xf87171,
    ];
    pub const LIGHT: [u32; 8] = [
        0x2563eb, 0x7c3aed, 0x059669, 0xea580c, 0xdb2777, 0x0891b2, 0xca8a04, 0xdc2626,
    ];

    pub fn width(lanes: u16) -> f32 {
        (f32::from(lanes) + 1.5) * LANE
    }
}
pub fn rgb(value: u32) -> Color {
    let channel = |shift| rune::color::srgb_decode(((value >> shift) & 255u32) as f32 / 255.0);
    Color {
        r: channel(16),
        g: channel(8),
        b: channel(0),
        a: 1.0,
    }
}

pub fn kit(dark: bool) -> Kit {
    let mut kit = Kit::neutral(dark);
    kit.glyph = Glyphs {
        check: &lucide::CHECK,
        check_small: &lucide::CHECK,
        chevron_down: &lucide::CHEVRON_DOWN,
        chevron_up: &lucide::CHEVRON_UP,
        caret_right: &lucide::CHEVRON_RIGHT,
        triangle_down: &lucide::CHEVRON_DOWN,
        triangle_right: &lucide::CHEVRON_RIGHT,
        close: &lucide::X,
        clear: &lucide::X,
        copy: &lucide::COPY,
        search: &lucide::SEARCH,
        lock: &lucide::LOCK,
        eye: &lucide::EYE,
        eye_off: &lucide::EYE_OFF,
        circle_x: &lucide::CIRCLE_X,
        dash: &lucide::MINUS,
    };
    kit.radius.xs = f32::from(radius::S);
    kit.radius.sm = f32::from(radius::M);
    kit.radius.md = f32::from(radius::M);
    kit.radius.lg = f32::from(radius::L);
    kit.radius.xl = f32::from(radius::L);
    let mut buttons = ButtonMetrics::kit(&kit);
    buttons.regular.height = size::CONTROL;
    buttons.regular.padding_x = space::M;
    buttons.regular.icon = size::ICON;
    kit.metrics.button = Some(buttons);
    let mut icons = IconButtonMetrics::kit(&kit);
    icons.regular.size = size::CONTROL;
    icons.regular.icon = size::ICON;
    icons.mini.size = size::GLYPH;
    icons.mini.icon = size::SMALL_ICON;
    kit.metrics.icon_button = Some(icons);
    kit.metrics.text_area = Some(TextAreaMetrics {
        style: kit.ty.ui.lh(text::BODY_LINE),
        padding: space::M,
    });
    kit.metrics.text_area_min_height = Some(0.0);
    kit.metrics.dialog = Some(DialogMetrics {
        radius: kit.radius.lg,
        padding: space::XL,
        title: Some(kit.ty.ui_medium),
        ..DialogMetrics::kit(&kit)
    });
    kit.metrics.menu = Some(MenuMetrics {
        padding: space::S,
        separator_above: space::XS,
        separator_below: space::XS,
        ..MenuMetrics::kit(&kit)
    });
    kit.popover_escape = true;
    let tone = |dark_value, light_value| rgb(if dark { dark_value } else { light_value });
    let c = &mut kit.c;
    c.page = tone(0x0d0d0f, 0xf4f4f5);
    c.bg_base = tone(0x151517, 0xffffff);
    c.bg_deep = tone(0x1c1c1f, 0xffffff);
    c.layer_01 = tone(0x1c1c1f, 0xf8f8f9);
    c.layer_02 = tone(0x333339, 0xdedee2);
    c.bg_button_neutral = tone(0x222226, 0xf1f1f3);
    c.surface_base = c.bg_base;
    c.surface_raised = c.layer_01;
    c.surface_float = tone(0x1f1f23, 0xffffff);
    c.border_base = tone(0x26262b, 0xe4e4e7);
    c.border_muted = c.border_base;
    c.border_weak = c.border_base;
    c.border_strong = tone(0x36363c, 0xd4d4d8);
    c.std_border = c.border_strong;
    c.text_base = tone(0xe4e4e7, 0x18181b);
    c.text_muted = tone(0x9a9aa3, 0x6b6b74);
    c.text_faint = tone(0x6b6b74, 0xa1a1aa);
    c.text_strong = tone(0xfafafa, 0x09090b);
    c.icon_base = c.text_base;
    c.icon_muted = c.text_muted;
    c.icon_faint = c.text_faint;
    c.bg_accent = tone(0x3b82f6, 0x2563eb);
    c.border_focus = c.bg_accent;
    c.text_accent = tone(0x93c5fd, 0x1d4ed8);
    c.icon_accent = c.text_accent;
    c.info.fg = c.text_accent;
    c.info.icon = c.bg_accent;
    c.info.bg = tone(0x182a4d, 0xdbeafe);
    c.success.fg = tone(0x4ade80, 0x15803d);
    c.success.icon = rgb(0x22c55e);
    c.danger.fg = tone(0xf87171, 0xb91c1c);
    c.danger.icon = rgb(0xef4444);
    c.warning.fg = tone(0xfbbf24, 0xb45309);
    c.warning.icon = c.warning.fg;
    c.warning.bg = tone(0x2e2410, 0xfef3c7);
    c.bg_icon_button_contrast = c.bg_accent;
    c.submit_fg = Color::WHITE;
    c.submit_icon = Color::WHITE;
    c.submit_highlight = Color::TRANSPARENT;
    c.hover = tone(0x2a2a2f, 0xe8e8eb);
    c.pressed = c.layer_02;
    kit.metrics.popup_backdrop = Some(PopupBackdrop::tinted(0.0, c.surface_float));
    let outline = Shadow {
        spread: size::DIVIDER,
        color: c.border_strong,
        inset: true,
        ..Shadow::default()
    };
    let elevation = &mut kit.elevation;
    elevation.overlay = vec![outline];
    elevation.floating = vec![outline];
    elevation.raised.clear();
    elevation.md.clear();
    elevation.button_neutral.clear();
    elevation.button_contrast.clear();
    elevation.elements.clear();
    elevation.switch_off.clear();
    elevation.switch_on.clear();
    elevation.knob.clear();
    kit
}

pub fn tab_close_kit(kit: &Kit) -> Kit {
    let mut close = kit.clone();
    close.c.icon_muted = kit.c.text_faint;
    close
}

pub fn popup_kit(kit: &Kit) -> Kit {
    let mut popup = kit.clone();
    popup.radius.md = kit.radius.lg;
    popup
}

pub fn help_look(kit: &Kit) -> HelpLook {
    HelpLook::system(kit.dark)
        .fill(kit.c.surface_float)
        .ink(kit.c.text_base)
        .ring(size::DIVIDER, kit.c.border_strong)
        .radius(kit.radius.lg)
        .padding(space::M, space::S)
        .font(kit.ty.ui)
        .max_width(Some(size::TOOLTIP))
        .gap(space::S)
}

pub fn segmented_kit(kit: &Kit) -> Kit {
    let mut segments = kit.clone();
    segments.c.layer_01 = Color::TRANSPARENT;
    segments.c.border_base = Color::TRANSPARENT;
    segments.c.border_strong = Color::TRANSPARENT;
    segments.c.bg_base = kit.c.layer_02;
    segments.c.text_muted = kit.c.text_base;
    segments.metrics.segmented = Some(SegmentedMetrics {
        height: size::CONTROL,
        padding_x: space::M,
        radius: kit.radius.md,
        inset: 0.0,
        gap: space::XS,
    });
    segments
}

pub fn danger_button_kit(kit: &Kit) -> Kit {
    let mut danger = kit.clone();
    danger.c.bg_icon_button_contrast = rgb(if kit.dark { 0xb91c1c } else { 0xdc2626 });
    danger
}

pub fn hunk_background(kit: &Kit) -> Color {
    rgb(if kit.dark { 0x161c2a } else { 0xf3f8ff })
}

pub fn syntax_theme(kit: &Kit) -> SyntaxTheme {
    let colors = if kit.dark {
        [0x6b6b74, 0x7dd3fc, 0xc4b5fd, 0xfdba74, 0x86efac, 0x9a9aa3]
    } else {
        [0xa1a1aa, 0x0369a1, 0x7c3aed, 0xc2410c, 0x15803d, 0x71717a]
    };
    [
        Syntax::Comment,
        Syntax::Function,
        Syntax::Keyword,
        Syntax::Number,
        Syntax::String,
        Syntax::Punctuation,
    ]
    .into_iter()
    .zip(colors)
    .fold(SyntaxTheme::from_kit(kit), |theme, (token, color)| {
        theme.with(token, rgb(color))
    })
}

pub fn diff_font(kit: &Kit) -> rune::TextStyle {
    rune::TextStyle {
        size: text::BODY,
        ..kit.ty.mono
    }
    .lh(size::LINE)
}

pub fn diff_gutter(accent: Color, kit: &Kit) -> Color {
    let [r, g, b, a] = rune::color::over(accent.premul_srgb(0.19), kit.c.bg_base.premul_srgb(1.0));
    Color {
        r: rune::color::srgb_decode(r),
        g: rune::color::srgb_decode(g),
        b: rune::color::srgb_decode(b),
        a,
    }
}
