use eframe::egui::{
    Color32, Context, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, FontTweak,
    Margin, Shadow, Stroke, Theme, Vec2, Visuals,
    epaint::text::VariationCoords,
    style::{ScrollStyle, TextCursorStyle, WidgetVisuals},
};
use egui_phosphor::Variant;

pub const BG: Color32 = Color32::from_rgb(2, 6, 23);
pub const SIDEBAR: Color32 = Color32::from_rgb(4, 10, 26);
pub const PANEL: Color32 = Color32::from_rgb(10, 17, 34);
pub const CARD: Color32 = Color32::from_rgb(15, 23, 42);
pub const CARD_HOVER: Color32 = Color32::from_rgb(19, 29, 52);
pub const CARD_SELECTED: Color32 = Color32::from_rgb(20, 33, 63);
pub const RAISED: Color32 = Color32::from_rgb(30, 41, 59);
pub const RAISED_HOVER: Color32 = Color32::from_rgb(42, 55, 77);
pub const LINE: Color32 = Color32::from_rgb(30, 41, 59);
pub const CONTROL_LINE: Color32 = Color32::from_rgb(100, 116, 139);
pub const TEXT: Color32 = Color32::from_rgb(248, 250, 252);
pub const TEXT_MID: Color32 = Color32::from_rgb(203, 213, 225);
pub const TEXT_MUTED: Color32 = Color32::from_rgb(148, 163, 184);
pub const FAVORITE: Color32 = Color32::from_rgb(251, 191, 36);
pub const SUCCESS: Color32 = Color32::from_rgb(52, 211, 153);
pub const DANGER: Color32 = Color32::from_rgb(220, 38, 38);
pub const DANGER_TEXT: Color32 = Color32::from_rgb(248, 113, 113);

pub const SIDEBAR_WIDTH: f32 = 240.0;
pub const DETAIL_WIDTH: f32 = 380.0;
pub const CARD_GAP: f32 = 20.0;
pub const RADIUS_BUTTON: u8 = 10;
pub const RADIUS_CARD: u8 = 14;

pub const TITLE: f32 = 30.0;
pub const HEADING: f32 = 16.0;
pub const BODY: f32 = 14.0;
pub const SMALL: f32 = 13.0;

pub struct Accent {
    pub code: &'static str,
    pub fill: Color32,
    pub line: Color32,
    pub icon: Color32,
}

const fn accent_of(code: &'static str, fill: u32, line: u32, icon: u32) -> Accent {
    const fn color(hex: u32) -> Color32 {
        Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
    }
    Accent {
        code,
        fill: color(fill),
        line: color(line),
        icon: color(icon),
    }
}

pub const ACCENTS: [Accent; 6] = [
    accent_of("blue", 0x2563EB, 0x3B82F6, 0x60A5FA),
    accent_of("green", 0x15803D, 0x22C55E, 0x4ADE80),
    accent_of("purple", 0x9333EA, 0xA855F7, 0xC084FC),
    accent_of("orange", 0xC2410C, 0xF97316, 0xFB923C),
    accent_of("cyan", 0x0E7490, 0x06B6D4, 0x22D3EE),
    accent_of("red", 0xDC2626, 0xEF4444, 0xF87171),
];

pub fn accent(code: &str) -> &'static Accent {
    ACCENTS
        .iter()
        .find(|accent| accent.code == code)
        .unwrap_or(&ACCENTS[0])
}

#[derive(Clone, Copy, PartialEq)]
pub enum Weight {
    Regular,
    Medium,
    Semibold,
    Bold,
    Icon,
    Filled,
}

pub fn font(size: f32, weight: Weight) -> FontId {
    let family = match weight {
        Weight::Regular => FontFamily::Proportional,
        Weight::Medium => FontFamily::Name("medium".into()),
        Weight::Semibold => FontFamily::Name("semibold".into()),
        Weight::Bold => FontFamily::Name("bold".into()),
        Weight::Icon => FontFamily::Name("icons".into()),
        Weight::Filled => FontFamily::Name("icons-fill".into()),
    };
    FontId::new(size, family)
}

pub fn install_fonts(ctx: &Context) {
    let mut fonts = FontDefinitions::empty();
    for (variant, name) in [(Variant::Regular, "icons"), (Variant::Fill, "icons-fill")] {
        fonts
            .font_data
            .insert(name.into(), variant.font_data().into());
        fonts
            .families
            .insert(FontFamily::Name(name.into()), vec![name.into()]);
    }
    let inter = include_bytes!("../../assets/Inter.ttf");
    for (name, weight) in [
        ("regular", 400.0),
        ("medium", 500.0),
        ("semibold", 600.0),
        ("bold", 700.0),
    ] {
        let data = FontData::from_static(inter).tweak(FontTweak {
            coords: VariationCoords::new([(b"wght", weight)]),
            ..FontTweak::default()
        });
        fonts.font_data.insert(name.into(), data.into());
        fonts
            .families
            .insert(FontFamily::Name(name.into()), vec![name.into()]);
    }
    for family in [FontFamily::Proportional, FontFamily::Monospace] {
        fonts.families.insert(family, vec!["regular".into()]);
    }
    ctx.set_fonts(fonts);
}

pub fn apply(ctx: &Context, accent: &Accent, reduce_motion: bool) {
    ctx.set_theme(Theme::Dark);
    let mut visuals = Visuals::dark();
    visuals.panel_fill = BG;
    visuals.window_fill = CARD;
    visuals.window_stroke = Stroke::new(1.0, RAISED_HOVER);
    visuals.window_corner_radius = CornerRadius::same(RADIUS_CARD);
    visuals.menu_corner_radius = CornerRadius::same(RADIUS_BUTTON);
    visuals.extreme_bg_color = BG;
    visuals.faint_bg_color = CARD;
    visuals.override_text_color = None;
    visuals.weak_text_color = Some(TEXT_MUTED);
    visuals.hyperlink_color = accent.icon;
    visuals.selection.bg_fill = accent.fill;
    visuals.selection.stroke = Stroke::new(2.0, accent.line);
    visuals.text_cursor = TextCursorStyle {
        stroke: Stroke::new(2.0, accent.icon),
        blink: false,
        ..TextCursorStyle::default()
    };
    visuals.popup_shadow = Shadow {
        offset: [0, 8],
        blur: 24,
        spread: 0,
        color: Color32::from_black_alpha(120),
    };
    visuals.window_shadow = visuals.popup_shadow;
    let widget = |fill: Color32, text: Color32| WidgetVisuals {
        bg_fill: fill,
        weak_bg_fill: fill,
        bg_stroke: Stroke::NONE,
        corner_radius: CornerRadius::same(8),
        fg_stroke: Stroke::new(1.0, text),
        expansion: 0.0,
    };
    visuals.widgets.noninteractive = WidgetVisuals {
        bg_stroke: Stroke::new(1.0, LINE),
        ..widget(CARD, TEXT_MID)
    };
    visuals.widgets.inactive = widget(RAISED, TEXT_MID);
    visuals.widgets.hovered = widget(RAISED_HOVER, TEXT);
    visuals.widgets.active = widget(RAISED_HOVER, TEXT);
    visuals.widgets.open = widget(RAISED_HOVER, TEXT);
    ctx.set_visuals(visuals);
    ctx.all_styles_mut(|style| {
        style.animation_time = if reduce_motion { 0.0 } else { 0.1 };
        style.override_font_id = Some(font(BODY, Weight::Regular));
        style.interaction.selectable_labels = false;
        style.spacing.item_spacing = Vec2::new(8.0, 8.0);
        style.spacing.button_padding = Vec2::new(12.0, 7.0);
        style.spacing.menu_margin = Margin::same(6);
        style.spacing.interact_size.y = 32.0;
        style.spacing.scroll = ScrollStyle {
            floating: true,
            ..ScrollStyle::floating()
        };
    });
}

pub fn tag_color(tag: &str) -> Color32 {
    let hash = tag.encode_utf16().fold(0i32, |hash, unit| {
        i32::from(unit).wrapping_add(hash.wrapping_shl(5).wrapping_sub(hash))
    });
    let hue = (hash % 360).unsigned_abs() as f32 / 60.0;
    let (saturation, lightness) = (0.7, 0.62);
    let chroma = (1.0 - f32::abs(2.0 * lightness - 1.0)) * saturation;
    let second = chroma * (1.0 - (hue % 2.0 - 1.0).abs());
    let (r, g, b) = match hue as u32 {
        0 => (chroma, second, 0.0),
        1 => (second, chroma, 0.0),
        2 => (0.0, chroma, second),
        3 => (0.0, second, chroma),
        4 => (second, 0.0, chroma),
        _ => (chroma, 0.0, second),
    };
    let base = lightness - chroma / 2.0;
    let channel = |value: f32| ((value + base) * 255.0).round() as u8;
    Color32::from_rgb(channel(r), channel(g), channel(b))
}
