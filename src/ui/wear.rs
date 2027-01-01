//! What use does to the Play button: dull patches, scratches, a rubbed edge
//! and thin cracks. All of it grows with the wear, from 0 for new to 1 for
//! old, and is always at the same places.

use std::f32::consts::{PI, TAU};
use std::sync::LazyLock;

use eframe::egui::epaint::Mesh;
use eframe::egui::{Color32, Painter, Pos2, Rect, Vec2, lerp, pos2, vec2};

use super::theme::{self, hex};

/// The size that the places below are for. Another face stretches them.
const FACE: Vec2 = vec2(238.0, 56.0);
/// How wide the light edge around the face is.
pub const RIM: f32 = 2.0;
/// The light side of a scratch or a crack.
const LIGHT: Color32 = hex(0xFFF3CF);

/// Brings the picture to the wear calmly, also after a jump.
pub struct Wearing {
    pub shown: f32,
}

impl Wearing {
    /// Returns whether it is still on its way. `dt` is in seconds.
    pub fn follow(&mut self, wear: f32, dt: f32) -> bool {
        /// In this time it covers about two thirds of what is left.
        const PACE: f32 = 0.28;
        self.shown = lerp(wear..=self.shown, (-dt / PACE).exp());
        if (self.shown - wear).abs() < 0.001 {
            self.shown = wear;
        }
        self.shown != wear
    }
}

/// A colour of the button, duller the more it is worn.
pub fn dull(color: Color32, wear: f32) -> Color32 {
    theme::mix(color, theme::now().play.dull, 0.27 * wear)
}

/// So much in the middle of `FACE` is free of cracks.
const FREE: f32 = 156.0;

/// How clear the wear can be: only faint when a text this wide reaches it.
pub fn strength(text: f32, face: f32) -> f32 {
    if text > FREE * face / FACE.x {
        0.35
    } else {
        1.0
    }
}

/// Over the face of the button, behind its text.
pub fn on_face(painter: &Painter, face: Rect, wear: f32, strength: f32) {
    if wear <= 0.0 {
        return;
    }
    let ink = Ink::new(painter, face);
    let dark = theme::now().play.crack;
    let mut mesh = Mesh::default();
    for patch in &PATCHES {
        ink.patch(&mut mesh, patch, wear * strength);
    }
    for (scratch, grown) in scratches(wear) {
        for (by, color) in [(vec2(0.3, 0.6), LIGHT), (Vec2::ZERO, dark)] {
            ink.ribbon(
                &mut mesh,
                scratch,
                by,
                color.gamma_multiply(0.23 * grown * strength),
            );
        }
    }
    for crack in cracks(wear) {
        for (by, color) in [
            (vec2(0.5, 0.7), LIGHT.gamma_multiply(0.3 * strength)),
            (Vec2::ZERO, dark.gamma_multiply(0.74 * strength)),
        ] {
            ink.ribbon(&mut mesh, &crack, by, color);
        }
    }
    painter.with_clip_rect(face).add(mesh);
}

/// Over the light edge around `face`, before the face is painted.
pub fn on_rim(painter: &Painter, face: Rect, wear: f32) {
    let ink = Ink::new(painter, face);
    let color = theme::now().play.rubbed.gamma_multiply(0.3 + 0.22 * wear);
    let mut mesh = Mesh::default();
    for spot in rubbed(wear) {
        ink.rub(&mut mesh, &spot, color);
    }
    if !mesh.is_empty() {
        painter.add(mesh);
    }
}

/// A point of a line, on a face of the size `FACE`.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Point {
    at: Pos2,
    wide: f32,
}

/// Always gives the same numbers, from 0 to 1.
struct Chance(u64);

impl Chance {
    fn next(&mut self) -> f32 {
        const LAST: u64 = 2_147_483_647;
        self.0 = self.0 * 16_807 % LAST;
        self.0 as f32 / LAST as f32
    }
}

/// How far something is that starts at one wear and is done at another.
fn part(wear: f32, from: f32, to: f32) -> f32 {
    let part = ((wear - from) / (to - from)).clamp(0.0, 1.0);
    part * part * (3.0 - 2.0 * part)
}

// ---- Cracks ----

struct Crack {
    /// As long as it gets. The width is a factor, around 1.
    line: Vec<Point>,
    wide: f32,
    /// The wear at which it appears, and at which it is complete.
    from: f32,
    to: f32,
}

static CRACKS: LazyLock<Vec<Crack>> = LazyLock::new(|| {
    let crack = |seed, [a, b]: [(f32, f32); 2], wide, from, to| Crack {
        line: jagged(seed, pos2(a.0, a.1), pos2(b.0, b.1)),
        wide,
        from,
        to,
    };
    let first = crack(58, [(0.065, 1.02), (0.16, 0.2)], 1.35, 0.08, 1.0);
    // Halfway the first one.
    let lengths = lengths(&first.line);
    let middle = lengths.partition_point(|length| *length < 0.45);
    let fork = first.line[middle].at.to_vec2() / FACE;
    vec![
        first,
        crack(37, [(0.935, -0.02), (0.88, 0.62)], 1.3, 0.16, 0.95),
        crack(21, [(1.005, 0.72), (0.95, 0.58)], 1.0, 0.42, 0.8),
        crack(90, [(0.83, 1.02), (0.842, 0.74)], 1.05, 0.68, 1.0),
        crack(7, [(fork.x, fork.y), (0.07, 0.44)], 0.85, 0.72, 1.0),
    ]
});

/// A line that breaks at hard angles. `a` and `b` are in 0 to 1.
fn jagged(seed: u64, a: Pos2, b: Pos2) -> Vec<Point> {
    let mut chance = Chance(seed);
    let on_face = |p: Pos2| (p.to_vec2() * FACE).to_pos2();
    let mut points = vec![on_face(a), on_face(b)];
    let mut off = points[0].distance(points[1]) * 0.13;
    // Each time every part is broken in two, a little off the line.
    while off > 0.5 {
        let mut more = vec![points[0]];
        for pair in points.windows(2) {
            let along = pair[1] - pair[0];
            let length = along.length();
            if length > 3.0 {
                let at = 0.3 + chance.next() * 0.4;
                let aside = (chance.next() - 0.5) * 2.0 * off.min(length * 0.36);
                more.push(pair[0] + along * at + along.rot90() / length * aside);
            }
            more.push(pair[1]);
        }
        points = more;
        off *= 0.52;
    }
    let wide = |at| Point {
        at,
        wide: 0.5 + chance.next(),
    };
    points.into_iter().map(wide).collect()
}

/// For each point how far along the line it is, in 0 to 1.
fn lengths(line: &[Point]) -> Vec<f32> {
    let mut sum = 0.0;
    let steps = line.windows(2).map(|pair| {
        sum += pair[0].at.distance(pair[1].at);
        sum
    });
    let mut all: Vec<f32> = std::iter::once(0.0).chain(steps).collect();
    for length in &mut all {
        *length /= sum;
    }
    all
}

/// The cracks there are, each as long as it has become.
fn cracks(wear: f32) -> impl Iterator<Item = Vec<Point>> {
    CRACKS.iter().filter_map(move |crack| {
        let grown = ((wear - crack.from) / (crack.to - crack.from)).min(1.0);
        if grown <= 0.0 {
            return None;
        }
        let wide = crack.wide * (0.72 + 0.28 * grown);
        // Faster at first.
        Some(start_of(&crack.line, grown.powf(0.8), wide))
    })
}

/// The first part of a line, ending in a fine point.
fn start_of(line: &[Point], part: f32, wide: f32) -> Vec<Point> {
    let lengths = lengths(line);
    let mut points = vec![];
    for (n, (point, length)) in line.iter().zip(&lengths).enumerate() {
        if *length < part {
            points.push(Point {
                at: point.at,
                wide: wide * point.wide * (1.0 - length / part),
            });
            continue;
        }
        let (before, start) = (line[n - 1].at, lengths[n - 1]);
        let rest = (part - start) / (length - start);
        points.push(Point {
            at: before + (point.at - before) * rest,
            wide: 0.0,
        });
        break;
    }
    points
}

// ---- Scratches ----

const SCRATCHES: usize = 13;

static ALL_SCRATCHES: LazyLock<Vec<[Point; 3]>> = LazyLock::new(|| {
    let mut chance = Chance(77);
    let mut all = vec![];
    while all.len() < SCRATCHES {
        let x = chance.next() * FACE.x;
        let y = 5.0 + chance.next() * (FACE.y - 10.0);
        // Not behind the text.
        if x > 62.0 && x < 166.0 {
            continue;
        }
        let long = 7.0 + chance.next() * 15.0;
        let along = Vec2::angled(-0.35 + chance.next() * 0.25) * long;
        let point = |part, wide| Point {
            at: pos2(x, y) + along * part,
            wide,
        };
        all.push([point(0.0, 0.0), point(0.5, 0.6), point(1.0, 0.0)]);
    }
    all
});

/// One after another, each with how clear it is.
fn scratches(wear: f32) -> impl Iterator<Item = (&'static [Point; 3], f32)> {
    let each = ALL_SCRATCHES.iter().enumerate().map(move |(n, scratch)| {
        let from = 0.04 + n as f32 * 0.066;
        (scratch, part(wear, from, from + 0.16))
    });
    each.filter(|(_, grown)| *grown > 0.0)
}

// ---- Dull patches ----

struct Patch {
    /// In 0 to 1.
    center: Pos2,
    half: Vec2,
    is_light: bool,
    /// When it is old.
    strength: f32,
}

const fn patch(x: f32, y: f32, half: Vec2, is_light: bool, strength: f32) -> Patch {
    Patch {
        center: pos2(x, y),
        half,
        is_light,
        strength,
    }
}

const PATCHES: [Patch; 6] = [
    patch(0.0, 1.0, vec2(96.0, 46.0), false, 0.36),
    patch(1.0, 0.0, vec2(90.0, 44.0), false, 0.32),
    patch(1.0, 1.0, vec2(50.0, 26.0), false, 0.2),
    patch(0.0, 0.0, vec2(46.0, 22.0), false, 0.17),
    patch(0.7, 1.0, vec2(56.0, 20.0), false, 0.17),
    // Where most clicks are, it shines a little.
    patch(0.5, 0.42, vec2(94.0, 26.0), true, 0.15),
];

// ---- The edge ----

#[derive(Clone, Copy)]
enum Side {
    Top,
    Bottom,
    Left,
    Right,
}

struct Spot {
    side: Side,
    /// Along the side, in 0 to 1.
    from: f32,
    to: f32,
    deep: f32,
}

/// A spot, and the wear at which it appears. Those at a corner grow from there.
const SPOTS: [(Spot, f32); 8] = [
    spot(Side::Bottom, 0.0, 0.2, 2.8, 0.0),
    spot(Side::Top, 0.82, 1.0, 2.8, 0.06),
    spot(Side::Left, 0.6, 1.0, 2.6, 0.15),
    spot(Side::Right, 0.0, 0.42, 2.6, 0.3),
    spot(Side::Top, 0.14, 0.24, 1.8, 0.45),
    spot(Side::Bottom, 0.62, 0.75, 2.0, 0.5),
    spot(Side::Right, 0.86, 1.0, 2.0, 0.65),
    spot(Side::Left, 0.0, 0.16, 1.8, 0.7),
];

const fn spot(side: Side, from: f32, to: f32, deep: f32, wear: f32) -> (Spot, f32) {
    let spot = Spot {
        side,
        from,
        to,
        deep,
    };
    (spot, wear)
}

/// A rubbed spot: points along a side, each with how deep it goes.
struct Rubbed {
    side: Side,
    /// Along the side in 0 to 1, and in points from the outside.
    line: Vec<(f32, f32)>,
}

fn rubbed(wear: f32) -> impl Iterator<Item = Rubbed> {
    SPOTS
        .iter()
        .enumerate()
        .filter_map(move |(n, (spot, from))| {
            const STEPS: usize = 16;
            let grown = part(wear, *from, from + 0.45);
            if grown <= 0.0 {
                return None;
            }
            let start = if spot.from == 0.0 {
                0.0
            } else if spot.to == 1.0 {
                1.0
            } else {
                (spot.from + spot.to) / 2.0
            };
            let (from, to) = (lerp(start..=spot.from, grown), lerp(start..=spot.to, grown));
            let mut chance = Chance(140 + n as u64 * 77);
            let point = |step| {
                let part = step as f32 / STEPS as f32;
                let round = (PI * part).sin().max(0.0).powf(0.6);
                let deep = spot.deep * grown * round * (0.55 + chance.next() * 0.6);
                (lerp(from..=to, part), deep)
            };
            Some(Rubbed {
                side: spot.side,
                line: (0..=STEPS).map(point).collect(),
            })
        })
}

// ---- Painting ----

/// Paints with soft edges. egui only does that for simple shapes, and these
/// are thinner than a pixel in places.
struct Ink {
    face: Rect,
    /// The size of a pixel.
    pixel: f32,
}

impl Ink {
    fn new(painter: &Painter, face: Rect) -> Self {
        Self {
            face,
            pixel: 1.0 / painter.pixels_per_point(),
        }
    }

    fn place(&self, at: Pos2) -> Pos2 {
        self.face.min + at.to_vec2() * self.face.size() / FACE
    }

    fn ribbon(&self, mesh: &mut Mesh, line: &[Point], by: Vec2, color: Color32) {
        let rows = line.iter().enumerate().map(|(n, point)| {
            let (before, after) = (line[n.saturating_sub(1)], line[(n + 1).min(line.len() - 1)]);
            let aside = (after.at - before.at).normalized().rot90();
            // Also the finest end can just be seen.
            let wide = point.wide + 0.1;
            let (solid, soft) = (
                (wide - self.pixel).max(0.0) / 2.0,
                (wide + self.pixel) / 2.0,
            );
            // Thinner than a pixel: paler instead.
            let color = color.gamma_multiply((wide / (solid + soft)).min(1.0));
            let at = self.place(point.at) + by;
            [
                (at - aside * soft, Color32::TRANSPARENT),
                (at - aside * solid, color),
                (at + aside * solid, color),
                (at + aside * soft, Color32::TRANSPARENT),
            ]
        });
        add_rows(mesh, rows);
    }

    fn rub(&self, mesh: &mut Mesh, spot: &Rubbed, color: Color32) {
        let rim = self.face.expand(RIM);
        let rows = spot.line.iter().map(|&(along, deep)| {
            let soft = self.pixel / 2.0;
            let color = color.gamma_multiply((deep / self.pixel).min(1.0));
            let at = |deep: f32| match spot.side {
                Side::Top => pos2(lerp(rim.x_range(), along), rim.top() + deep),
                Side::Bottom => pos2(lerp(rim.x_range(), along), rim.bottom() - deep),
                Side::Left => pos2(rim.left() + deep, lerp(rim.y_range(), along)),
                Side::Right => pos2(rim.right() - deep, lerp(rim.y_range(), along)),
            };
            [
                (at(0.0), color),
                (at((deep - soft).max(0.0)), color),
                (at(deep + soft), Color32::TRANSPARENT),
            ]
        });
        add_rows(mesh, rows);
    }

    fn patch(&self, mesh: &mut Mesh, patch: &Patch, wear: f32) {
        const STEPS: u32 = 32;
        let first = mesh.vertices.len() as u32;
        let center = (patch.center.to_vec2() * FACE).to_pos2();
        let color = if patch.is_light {
            LIGHT
        } else {
            theme::now().play.crack
        };
        let color = color.gamma_multiply(patch.strength * wear);
        mesh.colored_vertex(self.place(center), color);
        for n in 0..STEPS {
            let out = Vec2::angled(TAU * n as f32 / STEPS as f32) * patch.half;
            mesh.colored_vertex(self.place(center + out), Color32::TRANSPARENT);
            mesh.add_triangle(first, first + 1 + n, first + 1 + (n + 1) % STEPS);
        }
    }
}

/// Joins each row of points to the next one.
fn add_rows<const N: usize>(mesh: &mut Mesh, rows: impl Iterator<Item = [(Pos2, Color32); N]>) {
    for (n, row) in rows.enumerate() {
        let first = mesh.vertices.len() as u32;
        for (at, color) in row {
            mesh.colored_vertex(at, color);
        }
        if n == 0 {
            continue;
        }
        let before = first - N as u32;
        for side in 0..N as u32 - 1 {
            mesh.add_triangle(before + side, before + side + 1, first + side);
            mesh.add_triangle(before + side + 1, first + side + 1, first + side);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Everything that can be seen, as numbers.
    fn picture(wear: f32) -> (Vec<Vec<Point>>, usize, usize) {
        (
            cracks(wear).collect(),
            scratches(wear).count(),
            rubbed(wear).count(),
        )
    }

    #[test]
    fn nothing_is_worn_when_new_and_cracks_come_one_by_one() {
        assert_eq!(picture(0.0), (vec![], 0, 0));
        // The fifth is a side of the first.
        for (wear, count) in [(1.0 / 3.0, 2), (2.0 / 3.0, 3), (1.0, 5)] {
            assert_eq!(cracks(wear).count(), count, "{wear}");
        }
        assert_eq!(picture(1.0), picture(1.0));
    }

    #[test]
    fn no_crack_runs_behind_the_text() {
        let lines = cracks(1.0).chain(scratches(1.0).map(|(line, _)| line.to_vec()));
        for point in lines.flatten() {
            let from_middle = (point.at.x - FACE.x / 2.0).abs();
            // "Play" is less wide.
            assert!(from_middle > 34.0, "{point:?}");
        }
        for point in cracks(1.0).flatten() {
            let from_middle = (point.at.x - FACE.x / 2.0).abs();
            assert!(from_middle > FREE / 2.0, "{point:?}");
        }
        // Behind a longer text they are only faint.
        assert_eq!(strength(FREE - 1.0, FACE.x), 1.0);
        assert!(strength(FREE + 1.0, FACE.x) < 0.4);
        assert!(strength(FREE - 1.0, FACE.x / 2.0) < 0.4);
    }

    #[test]
    fn cracks_only_grow_and_a_click_changes_little() {
        let length =
            |line: &Vec<Point>| -> f32 { line.windows(2).map(|p| p[0].at.distance(p[1].at)).sum() };
        // What a click does when it wears slowly.
        let mut before: Vec<f32> = vec![];
        for clicks in 1..=300 {
            let now: Vec<f32> = cracks(clicks as f32 / 300.0).map(|l| length(&l)).collect();
            assert!(now.len() >= before.len());
            for (n, now) in now.iter().enumerate() {
                let before = before.get(n).copied().unwrap_or(0.0);
                let more = now - before;
                assert!((0.0..1.5).contains(&more), "crack {n}, {clicks}: {more}");
            }
            before = now;
        }
    }

    #[test]
    fn every_change_ends_soon_without_going_back() {
        for frames in [30.0, 144.0] {
            for (from, to) in [(0.0, 1.0), (1.0, 0.0), (0.33, 0.34)] {
                let mut wearing = Wearing { shown: from };
                let (mut before, mut seconds) = (from, 0.0);
                while wearing.follow(to, 1.0 / frames) {
                    assert!((wearing.shown - to).abs() < (before - to).abs());
                    before = wearing.shown;
                    seconds += 1.0 / frames;
                }
                assert_eq!(wearing.shown, to);
                assert!(seconds < 2.1, "{from} to {to}: {seconds}");
            }
        }
        // As far at every frame rate.
        let after_half_a_second = |frames: usize| {
            let mut wearing = Wearing { shown: 0.0 };
            for _ in 0..frames {
                wearing.follow(1.0, 0.5 / frames as f32);
            }
            wearing.shown
        };
        let difference = after_half_a_second(15) - after_half_a_second(72);
        assert!(difference.abs() < 0.001, "{difference}");
    }
}
