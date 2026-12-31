//! The colours and letters of both themes. `surface` paints their shapes.

use std::cell::Cell;
use std::sync::Arc;

use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, FontTweak, Margin,
    Shadow, Stroke, TextStyle, Visuals, epaint::text::VariationCoords,
};

use crate::preferences::Theme;

pub const fn hex(rgb: u32) -> Color32 {
    Color32::from_rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}

/// The colours of one theme.
pub struct Palette {
    pub text: Color32,
    pub soft_text: Color32,
    pub weak_text: Color32,
    pub gold: Color32,
    /// The side away from the light.
    pub shaded_gold: Color32,
    pub bright_gold: Color32,
    pub link: Color32,
    pub title: Color32,
    pub heading: Color32,
    pub carved: Color32,
    pub good: Color32,
    pub warn: Color32,
    pub error: Color32,
    /// Around news, messages and the parts of the window.
    pub frame: Color32,
    pub frame_hover: Color32,
    pub inner_frame: Color32,
    pub field_stroke: Color32,
    pub fixed_stroke: Color32,
    /// Solid, so text on it stays readable on any wall.
    pub plate: Color32,
    pub plate_hover: Color32,
    pub menu: Color32,
    pub card: Color32,
    /// Behind everything when there is no wall, with `plain_light` at the top.
    pub plain: Color32,
    pub plain_light: Color32,
    pub notice: Color32,
}

const RUNESCAPE: Palette = Palette {
    text: hex(0xF2EDE4),
    soft_text: hex(0xD0C8BA),
    weak_text: hex(0xA8A096),
    gold: hex(0xF0BE6E),
    shaded_gold: hex(0x8C6A34),
    bright_gold: hex(0xFFDFA0),
    link: hex(0xE9BE78),
    title: hex(0xF0BE79),
    heading: hex(0xE8B873),
    carved: hex(0xE8B873),
    good: hex(0x6CD04A),
    warn: hex(0xFFA95C),
    error: hex(0xFF8F7C),
    frame: hex(0x8F7443),
    frame_hover: hex(0xE2BC74),
    inner_frame: hex(0x5E4B2B),
    field_stroke: hex(0x7A6238),
    fixed_stroke: hex(0x40372A),
    plate: hex(0x1B1814),
    plate_hover: hex(0x2B251F),
    menu: hex(0x211D19),
    card: hex(0x15120F),
    plain: hex(0x14110E),
    plain_light: hex(0x2C251D),
    notice: hex(0x6B2A1C),
};

const OLD_SCHOOL: Palette = Palette {
    text: hex(0xCEC0A3),
    soft_text: hex(0xBBA57E),
    weak_text: hex(0xB09C7C),
    gold: hex(0xD6B26C),
    shaded_gold: hex(0x8A6C38),
    bright_gold: hex(0xE6C27A),
    link: hex(0xBBA57E),
    title: hex(0xDDC9A3),
    heading: hex(0xDDC9A3),
    carved: hex(0xDDC9A3),
    good: hex(0x86B46E),
    warn: hex(0xE0A35C),
    error: hex(0xE08672),
    frame: hex(0x6A5E4E),
    frame_hover: hex(0xC39A52),
    inner_frame: hex(0x383023),
    field_stroke: hex(0x6A5E4E),
    fixed_stroke: hex(0x383023),
    plate: hex(0x1E1812),
    plate_hover: hex(0x2A221A),
    menu: hex(0x1E1812),
    card: hex(0x14100C),
    plain: hex(0x0F0F14),
    plain_light: hex(0x24242F),
    notice: hex(0x6B2A1C),
};

/// On gold.
pub const DARK_TEXT: Color32 = hex(0x20160A);
pub const HOVER: Color32 = Color32::from_rgba_premultiplied(24, 24, 24, 24);
pub const HAIRLINE: Color32 = Color32::from_rgba_premultiplied(28, 28, 28, 28);

thread_local! {
    // Only the window draws. The tests draw many at once, each on its thread.
    static CURRENT: Cell<Theme> = const { Cell::new(Theme::RuneScape) };
}

pub fn current() -> Theme {
    CURRENT.get()
}

pub fn now() -> &'static Palette {
    match current() {
        Theme::RuneScape => &RUNESCAPE,
        Theme::OldSchool => &OLD_SCHOOL,
    }
}

const NOTO: &[u8] = include_bytes!("../../assets/fonts/NotoSans.ttf");
const CINZEL: &[u8] = include_bytes!("../../assets/fonts/Cinzel.ttf");
const PLAIN: &[u8] = include_bytes!("../../assets/fonts/RuneScape-Plain-12.ttf");
const BOLD: &[u8] = include_bytes!("../../assets/fonts/RuneScape-Bold-12.ttf");

/// The letters of Old School are only sharp at this size, and twice it.
const PIXELS: f32 = 16.0;

/// Noto Sans is wide, and its small letters are tall for their size.
const NOTO_SCALE: f32 = 0.94;

fn fitting(size: f32) -> f32 {
    match current() {
        Theme::RuneScape => size * NOTO_SCALE,
        Theme::OldSchool => PIXELS,
    }
}

pub fn regular(size: f32) -> FontId {
    FontId::proportional(fitting(size))
}

pub fn semibold(size: f32) -> FontId {
    FontId::new(fitting(size), FontFamily::Name("semibold".into()))
}

pub fn bold(size: f32) -> FontId {
    FontId::new(fitting(size), FontFamily::Name("bold".into()))
}

/// For titles and Play: capitals as if cut in stone, or large letters.
pub fn carved(size: f32) -> FontId {
    let size = match current() {
        Theme::RuneScape => size,
        Theme::OldSchool => 2.0 * PIXELS,
    };
    FontId::new(size, FontFamily::Name("carved".into()))
}

/// The same, and then smaller and smaller ones for a text that doesn't fit.
pub fn carved_or_smaller(size: f32) -> impl Iterator<Item = FontId> {
    let sizes = match current() {
        Theme::RuneScape => (14..=size as u32).rev().map(|size| size as f32).collect(),
        Theme::OldSchool => vec![2.0 * PIXELS, PIXELS],
    };
    let carved = |size| FontId::new(size, FontFamily::Name("carved".into()));
    sizes.into_iter().map(carved)
}

/// The theme's fonts first, egui's own behind them for letters they don't have.
fn fonts() -> FontDefinitions {
    let mut fonts = FontDefinitions::default();
    let others = fonts.families[&FontFamily::Proportional].clone();
    let files = match current() {
        Theme::RuneScape => [
            ("regular", NOTO, Some(400.0)),
            ("semibold", NOTO, Some(600.0)),
            ("bold", NOTO, Some(700.0)),
            ("carved", CINZEL, Some(700.0)),
        ],
        Theme::OldSchool => [
            ("regular", PLAIN, None),
            ("semibold", BOLD, None),
            ("bold", BOLD, None),
            ("carved", BOLD, None),
        ],
    };
    for (name, file, weight) in files {
        let data = FontData::from_static(file).tweak(FontTweak {
            coords: VariationCoords::new(weight.map(|weight| (b"wght", weight))),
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
    let now = now();
    let mut v = Visuals::dark();
    v.override_text_color = None;
    v.window_corner_radius = CornerRadius::same(8);
    v.menu_corner_radius = CornerRadius::same(2);
    v.window_fill = now.menu;
    v.window_stroke = Stroke::new(1.0, now.field_stroke);
    v.panel_fill = now.plain;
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
        w.fg_stroke.color = now.text;
        w.expansion = 0.0;
    }
    v.widgets.noninteractive.bg_stroke.color = HAIRLINE;
    // The scroll bar's handle.
    v.widgets.inactive.bg_fill = now.field_stroke;
    v.widgets.hovered.bg_fill = now.frame_hover;
    v.widgets.active.bg_fill = now.frame_hover;
    v.extreme_bg_color = Color32::from_black_alpha(110);
    v.weak_text_color = Some(now.weak_text);
    v.selection.bg_fill = now.inner_frame;
    v.selection.stroke = Stroke::new(1.0, now.text);
    v.hyperlink_color = now.link;
    v.warn_fg_color = now.warn;
    v.error_fg_color = now.error;
    v
}

pub fn apply(ctx: &egui::Context, theme: Theme) {
    CURRENT.set(theme);
    ctx.set_fonts(fonts());
    ctx.set_theme(egui::Theme::Dark);
    ctx.style_mut_of(egui::Theme::Dark, |style| {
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
        for p in [RUNESCAPE, OLD_SCHOOL] {
            let dark = [
                p.plate,
                p.plate_hover,
                p.menu,
                p.card,
                p.plain,
                p.plain_light,
            ];
            let on_dark = [
                p.text,
                p.soft_text,
                p.weak_text,
                p.gold,
                p.bright_gold,
                p.link,
                p.title,
                p.heading,
                p.carved,
                p.good,
                p.warn,
                p.error,
            ];
            let on_dark = dark
                .into_iter()
                .flat_map(|back| on_dark.map(|text| (text, back)));
            let others = [(p.text, p.notice), (p.title, p.fixed_stroke)];
            for (text, back) in on_dark.chain(others) {
                let found = contrast(text, back);
                assert!(found >= 4.5, "{text:?} on {back:?}: {found}");
            }
        }
    }
}
