//! The colours and letters of both themes, and what a god changes about the
//! colours. `surface` paints the shapes.

use std::cell::Cell;
use std::sync::Arc;

use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, FontTweak, Margin,
    Shadow, Stroke, TextStyle, Visuals, epaint::text::VariationCoords,
};

use crate::gods::{God, GodStyle};
use crate::preferences::{Preferences, Theme};

pub const fn hex(rgb: u32) -> Color32 {
    Color32::from_rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}

/// What the window looks like.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Skin {
    pub theme: Theme,
    pub god: Option<(God, GodStyle)>,
}

impl From<&Preferences> for Skin {
    fn from(prefs: &Preferences) -> Self {
        Self {
            theme: prefs.theme,
            god: prefs.god.map(|god| (god, prefs.god_style)),
        }
    }
}

#[cfg(test)]
impl From<Theme> for Skin {
    fn from(theme: Theme) -> Self {
        Self { theme, god: None }
    }
}

/// A button, from its top to its bottom, with its edge and its text.
#[derive(Clone, Copy)]
pub struct Face {
    pub top: Color32,
    pub bottom: Color32,
    pub edge: Color32,
    pub text: Color32,
}

const fn face(top: u32, bottom: u32, edge: u32, text: u32) -> Face {
    Face {
        top: hex(top),
        bottom: hex(bottom),
        edge: hex(edge),
        text: hex(text),
    }
}

/// The button to start a game.
#[derive(Clone, Copy)]
pub struct Play {
    pub face: Face,
    pub hot: Face,
    /// The thin line around it.
    pub outline: Color32,
    /// What a download still has to do.
    pub left: Color32,
    /// What use does to it: cracks, the rubbed edge, and the whole face.
    pub crack: Color32,
    pub rubbed: Color32,
    pub dull: Color32,
}

/// All colours of the window.
#[derive(Clone, Copy)]
pub struct Palette {
    pub text: Color32,
    pub soft_text: Color32,
    pub weak_text: Color32,
    pub gold: Color32,
    /// Also the text of what is chosen.
    pub bright_gold: Color32,
    pub link: Color32,
    pub title: Color32,
    pub heading: Color32,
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
    /// Behind tabs and titles, from top to bottom.
    pub bar: [Color32; 2],
    /// Behind the tab that is open.
    pub open_tab: Color32,
    /// Behind the arrow of a menu, from top to bottom.
    pub arrow: [Color32; 2],
    /// The needles at the stone in the top bar, and their side in the shade.
    pub needle: [Color32; 2],
    /// What most people click, or what is chosen.
    pub main: Face,
    pub main_hot: Face,
    pub other: Face,
    pub other_hot: Face,
    pub unavailable: Face,
    pub play: Play,
}

const RUNESCAPE: Palette = Palette {
    text: hex(0xF2EDE4),
    soft_text: hex(0xD0C8BA),
    weak_text: hex(0xA8A096),
    gold: hex(0xF0BE6E),
    bright_gold: hex(0xFFDFA0),
    link: hex(0xE9BE78),
    title: hex(0xF0BE79),
    heading: hex(0xE8B873),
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
    bar: [hex(0x36332D), hex(0x211F1B)],
    open_tab: hex(0x15120F),
    arrow: [hex(0x3A2C22), hex(0x211813)],
    needle: [hex(0xF0BE6E), hex(0x8C6A34)],
    main: face(0x6B4730, 0x38241A, 0xB4935A, 0xFFDFA0),
    main_hot: face(0x8A5E3C, 0x4A2F20, 0xF0C97F, 0xFFF3D8),
    other: face(0x35312B, 0x211E1A, 0x7A6238, 0xE9BE78),
    other_hot: face(0x46413A, 0x2C2823, 0xC9A766, 0xFFF3D8),
    unavailable: face(0x2A2620, 0x211E1A, 0x40372A, 0xD0C8BA),
    play: Play {
        face: face(0xF9D25F, 0xD8962A, 0xFFF0B0, 0x20160A),
        hot: face(0xFFE58A, 0xEDB23A, 0xFFF6CC, 0x20160A),
        outline: hex(0x5A3A0E),
        left: hex(0xA98A50),
        crack: hex(0x4A2C08),
        rubbed: hex(0x7D4808),
        dull: hex(0x8A7350),
    },
};

const OLD_SCHOOL: Palette = Palette {
    text: hex(0xCEC0A3),
    soft_text: hex(0xBBA57E),
    weak_text: hex(0xB09C7C),
    gold: hex(0xD6B26C),
    bright_gold: hex(0xE6C27A),
    link: hex(0xBBA57E),
    title: hex(0xDDC9A3),
    heading: hex(0xDDC9A3),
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
    bar: [hex(0x14100C), hex(0x1E1812)],
    open_tab: hex(0x30281E),
    // Not painted in this theme.
    arrow: [hex(0x1E1812); 2],
    needle: [hex(0xD6B26C), hex(0x8A6C38)],
    main: face(0x30281E, 0x30281E, 0xC39A52, 0xDDC9A3),
    main_hot: face(0x3E3828, 0x3E3828, 0xC39A52, 0xDDC9A3),
    other: face(0x14100C, 0x14100C, 0x6A5E4E, 0xBBA57E),
    other_hot: face(0x2A221A, 0x2A221A, 0xC39A52, 0xDDC9A3),
    unavailable: face(0x1E1812, 0x1E1812, 0x383023, 0xBBA57E),
    play: Play {
        face: face(0x30281E, 0x30281E, 0xC39A52, 0xDDC9A3),
        hot: face(0x3E3828, 0x3E3828, 0xC39A52, 0xDDC9A3),
        left: hex(0x14100C),
        // It never wears here.
        ..RUNESCAPE.play
    },
};

/// What a text needs, by the rules of WCAG 2.
const READABLE: f32 = 4.5;
/// How light text on the cloth of a banner is at least.
const ON_CLOTH: f32 = 0.7;

/// How light a colour is, from 0 to 1.
fn lightness(color: Color32) -> f32 {
    let [r, g, b, _] = egui::Rgba::from(color).to_array();
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

pub fn contrast(a: Color32, b: Color32) -> f32 {
    let (a, b) = (lightness(a) + 0.05, lightness(b) + 0.05);
    a.max(b) / a.min(b)
}

/// So much of the way from one colour to the other.
pub fn mix(from: Color32, to: Color32, part: f32) -> Color32 {
    from.lerp_to_gamma(to, part)
}

/// The first colour on the way to another one that is good enough.
fn towards(from: Color32, to: Color32, is_enough: impl Fn(Color32) -> bool) -> Color32 {
    let steps = (0..=50).map(|n| mix(from, to, n as f32 / 50.0));
    let mut steps = steps.skip_while(|color| !is_enough(*color));
    steps.next().unwrap_or(to)
}

fn lifted(color: Color32, lightest: f32) -> Color32 {
    towards(color, Color32::WHITE, |color| lightness(color) >= lightest)
}

/// The colour of the cloth where text is on it.
pub fn calm_cloth(cloth: Color32) -> Color32 {
    let darkest = (ON_CLOTH + 0.05) / READABLE - 0.05;
    towards(cloth, Color32::BLACK, |color| lightness(color) <= darkest)
}

fn palette(skin: Skin) -> Palette {
    const WHITE: Color32 = Color32::WHITE;
    const BLACK: Color32 = Color32::BLACK;
    let theme = match skin.theme {
        Theme::RuneScape => RUNESCAPE,
        Theme::OldSchool => OLD_SCHOOL,
    };
    let Some((god, style)) = skin.god else {
        return theme;
    };
    let is_flat = skin.theme == Theme::OldSchool;
    let colors = god.colors();
    let (symbol, cloth, wall) = (hex(colors.symbol), hex(colors.cloth), hex(colors.wall));
    let readable = |back: Color32, text: Color32| {
        towards(back, BLACK, |back| contrast(back, text) >= READABLE)
    };
    let light = lifted(symbol, 0.6);
    // In Old School a button is one colour. What is chosen has light text, also
    // under the mouse.
    let button = |dark: f32, edge: f32, text: Color32| {
        let top = readable(mix(cloth, BLACK, dark), light);
        Face {
            top,
            bottom: if is_flat { top } else { mix(top, BLACK, 0.45) },
            edge: mix(symbol, WHITE, edge),
            text,
        }
    };
    let needle = lifted(symbol, 0.3);
    let banner = Palette {
        bright_gold: light,
        needle: [needle, mix(needle, BLACK, 0.42)],
        main: button(0.4, 0.2, light),
        main_hot: button(0.25, 0.45, lifted(symbol, 0.8)),
        ..theme
    };
    if style == GodStyle::Banner {
        return banner;
    }

    let title = lifted(symbol, 0.42);
    // Metal: frames, and Play in the RuneScape theme.
    let metal = lifted(symbol, 0.26);
    let frame = mix(metal, BLACK, 0.4);
    let plate = mix(wall, hex(0x0E0C0A), 0.86);
    let (mut bar, open_tab) = if is_flat {
        let bar = [mix(wall, BLACK, 0.84), mix(wall, BLACK, 0.74)];
        (bar, mix(wall, BLACK, 0.66))
    } else {
        let bar = [mix(wall, BLACK, 0.64), mix(wall, BLACK, 0.82)];
        (bar, mix(plate, BLACK, 0.25))
    };
    bar = bar.map(|back| readable(back, needle));
    let edge = mix(metal, BLACK, 0.5);
    let other = |top: f32, bottom: f32, edge, text| Face {
        top: mix(plate, WHITE, top),
        bottom: mix(plate, WHITE, if is_flat { top } else { bottom }),
        edge,
        text,
    };
    let quiet = theme.unavailable.text;
    // Its rows get lighter under the mouse.
    let menu = towards(mix(plate, WHITE, 0.03), BLACK, |menu| {
        let row = menu.blend(HOVER);
        let texts = [theme.weak_text, theme.good, theme.warn, needle];
        texts.iter().all(|text| contrast(*text, row) >= READABLE)
    });
    let play = if is_flat {
        Play {
            // Also under the quieter text of when it is unavailable.
            face: Face {
                top: readable(banner.main.top, quiet),
                bottom: readable(banner.main.bottom, quiet),
                ..banner.main
            },
            hot: banner.main_hot,
            ..theme.play
        }
    } else {
        let face = |top: f32, bottom: f32, edge: f32| Face {
            top: mix(metal, WHITE, top),
            bottom: mix(metal, WHITE, bottom),
            edge: mix(metal, WHITE, edge),
            text: DARK_TEXT,
        };
        Play {
            face: face(0.12, 0.0, 0.6),
            hot: face(0.28, 0.1, 0.75),
            outline: mix(metal, BLACK, 0.66),
            left: mix(metal, hex(0x8C867C), 0.6),
            crack: mix(metal, BLACK, 0.76),
            rubbed: mix(metal, BLACK, 0.55),
            dull: mix(metal, hex(0x87827A), 0.6),
        }
    };
    Palette {
        gold: needle,
        link: title,
        title,
        heading: title,
        frame,
        frame_hover: mix(metal, WHITE, 0.25),
        inner_frame: mix(metal, BLACK, 0.68),
        field_stroke: edge,
        fixed_stroke: mix(metal, BLACK, 0.78),
        plate,
        plate_hover: mix(plate, WHITE, 0.07),
        menu,
        card: mix(plate, BLACK, 0.25),
        plain: mix(wall, BLACK, 0.9),
        plain_light: mix(wall, BLACK, 0.74),
        bar,
        open_tab,
        arrow: [mix(cloth, BLACK, 0.7), mix(cloth, BLACK, 0.84)],
        other: other(0.1, 0.02, edge, if is_flat { quiet } else { title }),
        other_hot: other(0.17, 0.07, mix(metal, WHITE, 0.1), theme.other_hot.text),
        unavailable: other(0.05, 0.02, mix(metal, BLACK, 0.74), quiet),
        play,
        ..banner
    }
}

/// On gold.
pub const DARK_TEXT: Color32 = hex(0x20160A);
pub const HOVER: Color32 = Color32::from_rgba_premultiplied(24, 24, 24, 24);
pub const HAIRLINE: Color32 = Color32::from_rgba_premultiplied(28, 28, 28, 28);

thread_local! {
    // Only the window draws. The tests draw many at once, each on its thread.
    static CURRENT: Cell<Theme> = const { Cell::new(Theme::RuneScape) };
    static COLORS: Cell<Palette> = const { Cell::new(RUNESCAPE) };
}

pub fn current() -> Theme {
    CURRENT.get()
}

pub fn now() -> Palette {
    COLORS.get()
}

/// Draws with text that can be read on the cloth of a banner.
pub fn on_cloth<R>(draw: impl FnOnce() -> R) -> R {
    let before = now();
    let light = |color| lifted(color, ON_CLOTH);
    COLORS.set(Palette {
        text: light(before.text),
        soft_text: light(before.soft_text),
        weak_text: light(before.weak_text),
        gold: light(before.gold),
        link: light(before.link),
        title: light(before.title),
        heading: light(before.heading),
        good: light(before.good),
        warn: light(before.warn),
        error: light(before.error),
        // Behind what the mouse is on.
        fixed_stroke: Color32::from_black_alpha(110),
        ..before
    });
    let drawn = draw();
    COLORS.set(before);
    drawn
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

/// Also loads the letters, which takes a moment.
pub fn apply(ctx: &egui::Context, skin: impl Into<Skin>) {
    let skin = skin.into();
    CURRENT.set(skin.theme);
    ctx.set_fonts(fonts());
    recolor(ctx, skin);
}

/// For when only the god changes.
pub fn recolor(ctx: &egui::Context, skin: impl Into<Skin>) {
    COLORS.set(palette(skin.into()));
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

    fn all_skins() -> Vec<Skin> {
        let mut all = vec![];
        for theme in [Theme::RuneScape, Theme::OldSchool] {
            all.push(Skin::from(theme));
            for god in God::ALL {
                for style in [GodStyle::Banner, GodStyle::Temple] {
                    let god = Some((*god, style));
                    all.push(Skin { theme, god });
                }
            }
        }
        all
    }

    #[test]
    fn all_text_is_easy_to_read() {
        assert!((contrast(Color32::WHITE, Color32::BLACK) - 21.0).abs() < 0.01);
        for skin in all_skins() {
            let p = palette(skin);
            let dark = [
                p.plate,
                p.plate_hover,
                p.menu,
                p.card,
                p.plain,
                p.plain_light,
                p.bar[0],
                p.bar[1],
                p.open_tab,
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
                p.good,
                p.warn,
                p.error,
            ];
            let on_dark = dark
                .into_iter()
                .flat_map(|back| on_dark.map(|text| (text, back)));
            let faces = [
                p.main,
                p.main_hot,
                p.other,
                p.other_hot,
                p.unavailable,
                p.play.face,
                p.play.hot,
            ];
            let on_faces = faces
                .into_iter()
                .flat_map(|face| [(face.text, face.top), (face.text, face.bottom)]);
            let others = [
                (p.text, p.notice),
                (p.title, p.fixed_stroke),
                (p.bright_gold, p.main.top),
                // Where the text is.
                (p.bright_gold, mix(p.main_hot.top, p.main_hot.bottom, 0.3)),
                (p.soft_text, p.other.top),
                (p.play.face.text, p.play.left),
            ];
            // Only the Old School theme keeps the colours of Play when it is unavailable.
            let unavailable = [p.play.face.top, p.play.left]
                .into_iter()
                .filter(|_| skin.theme == Theme::OldSchool)
                .map(|back| (p.soft_text, back));
            // A row of a menu under the mouse.
            let row = p.menu.blend(HOVER);
            let in_menu = [p.text, p.soft_text, p.weak_text, p.gold, p.good, p.warn];
            let in_menu = in_menu.map(|text| (text, row));
            let others = others.into_iter().chain(unavailable).chain(in_menu);
            for (text, back) in on_dark.chain(on_faces).chain(others) {
                let found = contrast(text, back);
                assert!(found >= READABLE, "{skin:?}: {text:?} on {back:?}: {found}");
            }
        }
    }

    #[test]
    fn a_play_button_that_is_old_is_still_easy_to_read() {
        for skin in all_skins() {
            COLORS.set(palette(skin));
            if skin.theme == Theme::OldSchool {
                continue;
            }
            let play = now().play;
            for color in [play.face.top, play.face.bottom, play.left] {
                let old = super::super::wear::dull(color, 1.0);
                let found = contrast(play.face.text, old);
                assert!(found >= READABLE, "{skin:?}: {old:?}: {found}");
            }
        }
    }

    #[test]
    fn text_on_the_cloth_is_easy_to_read() {
        for skin in all_skins() {
            let Some((god, _)) = skin.god else { continue };
            COLORS.set(palette(skin));
            // The picture of the cloth only makes this darker.
            let cloth = calm_cloth(hex(god.colors().cloth));
            let texts = on_cloth(|| {
                let p = now();
                [
                    p.text,
                    p.soft_text,
                    p.gold,
                    p.link,
                    p.heading,
                    p.good,
                    p.warn,
                    p.error,
                ]
            });
            // Nine tenths of the picture is darker than this.
            let light = mix(Color32::BLACK, cloth, 0.7);
            let roll = light.blend(Color32::from_white_alpha(super::super::banner::SHINE));
            for (text, back) in texts
                .into_iter()
                .flat_map(|text| [(text, cloth), (text, roll)])
            {
                let found = contrast(text, back);
                assert!(found >= READABLE, "{skin:?}: {text:?} on {back:?}: {found}");
            }
        }
    }
}
