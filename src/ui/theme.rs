//! Lodestone's look: stone, gold frames and carved lettering. The values come
//! from the approved mockup.

use std::sync::Arc;

use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, FontTweak, Margin,
    Shadow, Stroke, TextStyle, Theme, Visuals, epaint::text::VariationCoords,
};

pub const fn hex(rgb: u32) -> Color32 {
    Color32::from_rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}

pub const TEXT: Color32 = hex(0xFBF6EA);
pub const SOFT_TEXT: Color32 = hex(0xD8D2C6);
pub const WEAK_TEXT: Color32 = hex(0xB9B3A8);
pub const GOLD: Color32 = hex(0xFFD98A);
/// The side away from the light.
pub const SHADED_GOLD: Color32 = hex(0xA9813F);
pub const BRIGHT_GOLD: Color32 = hex(0xFFE5AB);
pub const LINK: Color32 = hex(0xFFC95C);
pub const TITLE: Color32 = hex(0xFFD48A);
pub const HEADING: Color32 = hex(0xDBA775);
pub const CARVED: Color32 = hex(0xD9D3C2);
/// On gold.
pub const DARK_TEXT: Color32 = hex(0x241C0C);
pub const GOOD: Color32 = hex(0x7FD08A);
pub const WARN: Color32 = hex(0xFFB27A);
pub const ERROR: Color32 = hex(0xFF9D8F);

/// Around news and messages.
pub const FRAME: Color32 = hex(0xD9B26A);
pub const FRAME_HOVER: Color32 = hex(0xFFE0A0);
pub const INNER_FRAME: Color32 = hex(0x8A6A35);
pub const FIELD_STROKE: Color32 = hex(0x8C867C);
pub const FIXED_STROKE: Color32 = hex(0x4A463F);

/// Solid, so text on it stays readable on any wall.
pub const PLATE: Color32 = hex(0x17130D);
pub const PLATE_HOVER: Color32 = hex(0x2A2218);
pub const MENU: Color32 = hex(0x2B2722);
pub const CARD: Color32 = hex(0x1D1A17);
pub const NO_WALL: Color32 = hex(0x14130F);
pub const NOTICE: Color32 = hex(0x6B2A1C);
pub const RIDGE: Color32 = hex(0x5C554A);
pub const GROOVE: Color32 = hex(0x0F0D0B);
pub const COPPER: Color32 = hex(0xB57A55);

pub const HOVER: Color32 = Color32::from_rgba_premultiplied(24, 24, 24, 24);
pub const HAIRLINE: Color32 = Color32::from_rgba_premultiplied(28, 28, 28, 28);

const CABIN: &[u8] = include_bytes!("../../assets/fonts/Cabin.ttf");
const CINZEL: &[u8] = include_bytes!("../../assets/fonts/Cinzel.ttf");

pub fn regular(size: f32) -> FontId {
    FontId::proportional(size)
}

pub fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("semibold".into()))
}

pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}

/// Capitals as if cut in stone, for titles and Play.
pub fn carved(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("carved".into()))
}

/// Our fonts first, egui's own behind them for letters they don't have.
fn fonts() -> FontDefinitions {
    let mut fonts = FontDefinitions::default();
    let others = fonts.families[&FontFamily::Proportional].clone();
    for (name, file, weight) in [
        ("regular", CABIN, 400.0),
        ("semibold", CABIN, 600.0),
        ("bold", CABIN, 700.0),
        ("carved", CINZEL, 700.0),
    ] {
        let data = FontData::from_static(file).tweak(FontTweak {
            coords: VariationCoords::new([(b"wght", weight)]),
            ..Default::default()
        });
        fonts.font_data.insert(name.into(), Arc::new(data));
        let family = match name {
            "regular" => FontFamily::Proportional,
            _ => FontFamily::Name(name.into()),
        };
        let list = [vec![name.to_owned()], others.clone()].concat();
        fonts.families.insert(family, list);
    }
    fonts
}

fn visuals() -> Visuals {
    let mut v = Visuals::dark();
    v.override_text_color = None;
    v.window_corner_radius = CornerRadius::same(8);
    v.menu_corner_radius = CornerRadius::same(2);
    v.window_fill = MENU;
    v.window_stroke = Stroke::new(1.0, FIELD_STROKE);
    v.panel_fill = NO_WALL;
    v.popup_shadow = Shadow {
        offset: [0, 10],
        blur: 24,
        spread: 0,
        color: Color32::from_black_alpha(160),
    };
    for w in [
        &mut v.widgets.noninteractive,
        &mut v.widgets.inactive,
        &mut v.widgets.hovered,
        &mut v.widgets.active,
        &mut v.widgets.open,
    ] {
        w.corner_radius = CornerRadius::same(3);
        w.fg_stroke.color = TEXT;
        w.expansion = 0.0;
    }
    v.widgets.noninteractive.bg_stroke.color = HAIRLINE;
    // The scroll bar's handle.
    v.widgets.inactive.bg_fill = FIELD_STROKE;
    v.widgets.hovered.bg_fill = FRAME_HOVER;
    v.widgets.active.bg_fill = FRAME_HOVER;
    v.extreme_bg_color = Color32::from_black_alpha(110);
    v.weak_text_color = Some(WEAK_TEXT);
    v.selection.bg_fill = INNER_FRAME;
    v.selection.stroke = Stroke::new(1.0, TEXT);
    v.hyperlink_color = LINK;
    v.warn_fg_color = WARN;
    v.error_fg_color = ERROR;
    v
}

pub fn apply(ctx: &egui::Context) {
    ctx.set_fonts(fonts());
    ctx.set_theme(Theme::Dark);
    ctx.style_mut_of(Theme::Dark, |style| {
        style.visuals = visuals();
        for (text, size) in [
            (TextStyle::Body, 16.0),
            (TextStyle::Button, 16.0),
            (TextStyle::Small, 14.0),
            (TextStyle::Heading, 21.0),
        ] {
            style.text_styles.insert(text, regular(size));
        }
        style.spacing.button_padding = egui::vec2(14.0, 8.0);
        style.spacing.item_spacing = egui::vec2(8.0, 6.0);
        style.spacing.menu_margin = Margin::same(6);
        style.spacing.scroll = egui::style::ScrollStyle::solid();
        style.spacing.scroll.bar_width = 6.0;
        style.spacing.scroll.foreground_color = false;
        // Reading a button's text is enough; selecting it only gets in the way.
        style.interaction.selectable_labels = false;
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// By the rules of WCAG 2.
    fn contrast(a: Color32, b: Color32) -> f32 {
        let light = |color: Color32| {
            let [r, g, b, _] = egui::Rgba::from(color).to_array();
            0.2126 * r + 0.7152 * g + 0.0722 * b + 0.05
        };
        let (a, b) = (light(a), light(b));
        a.max(b) / a.min(b)
    }

    #[test]
    fn all_text_is_easy_to_read() {
        assert!((contrast(Color32::WHITE, Color32::BLACK) - 21.0).abs() < 0.01);
        let dark = [PLATE, PLATE_HOVER, MENU, CARD, NO_WALL, hex(0x1F1F1F)];
        let on_dark = [
            TEXT, SOFT_TEXT, WEAK_TEXT, GOLD, LINK, TITLE, HEADING, CARVED, GOOD, WARN, ERROR,
        ];
        let on_dark = dark
            .into_iter()
            .flat_map(|back| on_dark.map(|text| (text, back)));
        let others = [
            (DARK_TEXT, GOLD),
            (DARK_TEXT, BRIGHT_GOLD),
            (TEXT, NOTICE),
            (TEXT, FIXED_STROKE),
            (SOFT_TEXT, FIXED_STROKE),
        ];
        for (text, back) in on_dark.chain(others) {
            let found = contrast(text, back);
            assert!(found >= 4.5, "{text:?} on {back:?}: {found}");
        }
    }
}
