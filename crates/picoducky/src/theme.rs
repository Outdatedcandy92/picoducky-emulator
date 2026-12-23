//! macOS-flavoured look: Inter type, system accent blue, soft cards, light and
//! dark appearance following the OS.

use std::sync::Arc;

use egui::{
    Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Margin, Shadow, Stroke,
    TextStyle, Theme, Visuals,
};

/// Colours for one appearance.
#[derive(Clone, Copy)]
pub struct Pal {
    pub dark: bool,
    pub window: Color32,
    pub sidebar: Color32,
    pub card: Color32,
    pub card_border: Color32,
    pub control: Color32,
    pub control_hover: Color32,
    pub separator: Color32,
    pub text: Color32,
    pub text2: Color32,
    pub text3: Color32,
    pub accent: Color32,
    pub green: Color32,
    pub orange: Color32,
    pub red: Color32,
    pub board_bg: Color32,
}

pub const LIGHT: Pal = Pal {
    dark: false,
    window: Color32::from_rgb(0xF5, 0xF5, 0xF7),
    sidebar: Color32::from_rgb(0xEC, 0xEC, 0xEF),
    card: Color32::from_rgb(0xFF, 0xFF, 0xFF),
    card_border: Color32::from_rgb(0xDE, 0xDE, 0xE3),
    control: Color32::from_rgb(0xE9, 0xE9, 0xEE),
    control_hover: Color32::from_rgb(0xDD, 0xDD, 0xE3),
    separator: Color32::from_rgb(0xD8, 0xD8, 0xDD),
    text: Color32::from_rgb(0x1D, 0x1D, 0x1F),
    text2: Color32::from_rgb(0x6E, 0x6E, 0x73),
    text3: Color32::from_rgb(0xA1, 0xA1, 0xA6),
    accent: Color32::from_rgb(0x00, 0x7A, 0xFF),
    green: Color32::from_rgb(0x28, 0xB4, 0x4C),
    orange: Color32::from_rgb(0xF5, 0x8A, 0x07),
    red: Color32::from_rgb(0xE5, 0x39, 0x35),
    board_bg: Color32::from_rgb(0xF0, 0xF0, 0xF3),
};

pub const DARK: Pal = Pal {
    dark: true,
    window: Color32::from_rgb(0x1E, 0x1E, 0x20),
    sidebar: Color32::from_rgb(0x26, 0x26, 0x29),
    card: Color32::from_rgb(0x2C, 0x2C, 0x2F),
    card_border: Color32::from_rgb(0x3A, 0x3A, 0x3E),
    control: Color32::from_rgb(0x3A, 0x3A, 0x3D),
    control_hover: Color32::from_rgb(0x46, 0x46, 0x4A),
    separator: Color32::from_rgb(0x38, 0x38, 0x3B),
    text: Color32::from_rgb(0xF5, 0xF5, 0xF7),
    text2: Color32::from_rgb(0xA1, 0xA1, 0xA6),
    text3: Color32::from_rgb(0x6E, 0x6E, 0x73),
    accent: Color32::from_rgb(0x0A, 0x84, 0xFF),
    green: Color32::from_rgb(0x32, 0xD7, 0x4B),
    orange: Color32::from_rgb(0xFF, 0x9F, 0x0A),
    red: Color32::from_rgb(0xFF, 0x45, 0x3A),
    board_bg: Color32::from_rgb(0x24, 0x24, 0x27),
};

#[must_use]
pub fn pal(ctx: &egui::Context) -> Pal {
    if ctx.global_style().visuals.dark_mode {
        DARK
    } else {
        LIGHT
    }
}

pub fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("semibold".into()))
}

pub fn install(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    fonts.font_data.insert(
        "inter".into(),
        Arc::new(FontData::from_static(include_bytes!(
            "../assets/Inter-400.ttf"
        ))),
    );
    fonts.font_data.insert(
        "inter-semibold".into(),
        Arc::new(FontData::from_static(include_bytes!(
            "../assets/Inter-600.ttf"
        ))),
    );
    fonts.font_data.insert(
        "mono".into(),
        Arc::new(FontData::from_static(include_bytes!(
            "../assets/JetBrainsMono-400.ttf"
        ))),
    );
    let fallbacks: Vec<String> = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    let mut prop = vec!["inter".to_string()];
    prop.extend(fallbacks.iter().cloned());
    fonts.families.insert(FontFamily::Proportional, prop);
    let mut semi = vec!["inter-semibold".to_string()];
    semi.extend(fallbacks.iter().cloned());
    fonts
        .families
        .insert(FontFamily::Name("semibold".into()), semi);
    let mut mono = vec!["mono".to_string()];
    mono.extend(
        fonts
            .families
            .get(&FontFamily::Monospace)
            .cloned()
            .unwrap_or_default(),
    );
    fonts.families.insert(FontFamily::Monospace, mono);
    ctx.set_fonts(fonts);

    for (theme, p) in [(Theme::Light, LIGHT), (Theme::Dark, DARK)] {
        ctx.style_mut_of(theme, |style| {
            style.visuals = visuals(&p);
            style.text_styles = [
                (TextStyle::Small, FontId::proportional(11.0)),
                (TextStyle::Body, FontId::proportional(13.0)),
                (TextStyle::Button, FontId::proportional(13.0)),
                (TextStyle::Heading, semibold(17.0)),
                (TextStyle::Monospace, FontId::monospace(12.5)),
            ]
            .into();
            let sp = &mut style.spacing;
            sp.item_spacing = egui::vec2(8.0, 6.0);
            sp.button_padding = egui::vec2(10.0, 4.0);
            sp.interact_size.y = 26.0;
            sp.window_margin = Margin::same(16);
            sp.menu_margin = Margin::same(6);
            style.interaction.selectable_labels = false;
        });
    }
    ctx.set_theme(match std::env::var("PICODUCKY_THEME").as_deref() {
        Ok("light") => egui::ThemePreference::Light,
        Ok("dark") => egui::ThemePreference::Dark,
        _ => egui::ThemePreference::System,
    });
}

fn visuals(p: &Pal) -> Visuals {
    let mut v = if p.dark {
        Visuals::dark()
    } else {
        Visuals::light()
    };
    v.panel_fill = p.window;
    v.window_fill = p.card;
    v.window_stroke = Stroke::new(1.0, p.card_border);
    v.window_corner_radius = CornerRadius::same(12);
    v.window_shadow = Shadow {
        offset: [0, 10],
        blur: 30,
        spread: 0,
        color: Color32::from_black_alpha(if p.dark { 120 } else { 45 }),
    };
    v.popup_shadow = Shadow {
        offset: [0, 4],
        blur: 14,
        spread: 0,
        color: Color32::from_black_alpha(if p.dark { 100 } else { 35 }),
    };
    v.menu_corner_radius = CornerRadius::same(8);
    v.extreme_bg_color = if p.dark {
        Color32::from_rgb(0x1A, 0x1A, 0x1C)
    } else {
        Color32::WHITE
    };
    v.faint_bg_color = p.sidebar;
    v.code_bg_color = p.control;
    v.override_text_color = None;
    v.hyperlink_color = p.accent;
    v.selection.bg_fill = p.accent;
    v.selection.stroke = Stroke::new(1.0, Color32::WHITE);
    v.warn_fg_color = p.orange;
    v.error_fg_color = p.red;
    let r = CornerRadius::same(7);
    let w = &mut v.widgets;
    w.noninteractive.bg_fill = p.card;
    w.noninteractive.weak_bg_fill = p.card;
    w.noninteractive.bg_stroke = Stroke::new(1.0, p.separator);
    w.noninteractive.fg_stroke = Stroke::new(1.0, p.text);
    w.noninteractive.corner_radius = r;
    for (wv, fill) in [
        (&mut w.inactive, p.control),
        (&mut w.hovered, p.control_hover),
        (&mut w.active, p.control_hover),
        (&mut w.open, p.control),
    ] {
        wv.bg_fill = fill;
        wv.weak_bg_fill = fill;
        wv.bg_stroke = Stroke::NONE;
        wv.fg_stroke = Stroke::new(1.0, p.text);
        wv.corner_radius = r;
        wv.expansion = 0.0;
    }
    w.active.bg_stroke = Stroke::new(1.0, p.accent);
    v
}
