//! How the cloth of a banner comes down: its movement, and the roll that it
//! comes from.

use std::f32::consts::PI;

use eframe::egui::epaint::{Mesh, Vertex, WHITE_UV};
use eframe::egui::{Color32, Rect, Shape, TextureHandle, TextureId, lerp, pos2};

use super::theme::mix;

/// Half of how thick the roll is with all of the cloth on it.
const RADIUS: f32 = 20.0;
/// What is left of that at the end.
const THINNEST: f32 = 0.3;
/// How light the stripe on the roll is. Text can be in front of it.
pub const SHINE: u8 = 36;

/// Where the cloth is, from 0 for rolled up to 1 for hanging.
pub struct Unrolling {
    pub shown: f32,
    /// In a second.
    speed: f32,
    downloads: bool,
    /// Every download starts with a banner that is up, also a short one.
    rolls_up: bool,
}

impl Unrolling {
    pub const HANGS: Self = Self::at(None);
    /// For a new banner, which then drops.
    pub const ROLLED_UP: Self = Self {
        shown: 0.0,
        ..Self::HANGS
    };

    /// Where it ends up with this download, or without one.
    pub const fn at(download: Option<f32>) -> Self {
        Self {
            shown: match download {
                Some(part) => part,
                None => 1.0,
            },
            speed: 0.0,
            downloads: download.is_some(),
            rolls_up: false,
        }
    }

    /// Rolls up and then follows a download, or hangs without one. A spring
    /// without bounce, and exact: the same at any frame rate. Returns whether it
    /// still moves. `dt` is in seconds.
    pub fn follow(&mut self, download: Option<f32>, dt: f32) -> bool {
        /// Near enough to the top to come down again.
        const UP: f32 = 0.03;
        self.rolls_up |= download.is_some() && !self.downloads;
        self.downloads = download.is_some();
        self.rolls_up &= self.shown > UP;
        let (goal, pull) = match download {
            _ if self.rolls_up => (0.0, 12.0),
            // Calmer, because a download comes in jumps.
            Some(part) => (part, 3.0),
            None => (1.0, 6.0),
        };
        let before = self.shown;
        let away = before - goal;
        let push = self.speed + pull * away;
        let left = (-pull * dt).exp();
        self.shown = (goal + (away + push * dt) * left).clamp(0.0, 1.0);
        self.speed = (self.speed - pull * push * dt) * left;
        if before <= goal {
            self.shown = self.shown.min(goal);
        }
        let is_there = (self.shown - goal).abs() < 0.0005 && self.speed.abs() < 0.005;
        if is_there {
            (self.shown, self.speed) = (goal, 0.0);
        }
        self.rolls_up || !is_there
    }
}

/// The roll in front of the cloth.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Roll {
    /// The height of its middle, where the cloth ends.
    pub y: f32,
    radius: f32,
}

impl Roll {
    /// `None` when the cloth hangs: then the roll is below the panel.
    pub fn new(panel: Rect, shown: f32) -> Option<Self> {
        // So that it is all gone at the end.
        let way = panel.height() + 2.0 * RADIUS * THINNEST;
        (shown < 1.0).then(|| Self {
            y: panel.top() + way * shown,
            radius: RADIUS * lerp(THINNEST..=1.0, (1.0 - shown).sqrt()),
        })
    }

    /// Which part of the cloth is at `turn` on the roll, in points from its
    /// top: 0 is the top of the roll, half a turn on is its bottom. The cloth
    /// leaves it at the back, and winds from there along the bottom and up the
    /// front.
    fn cloth_at(self, panel: Rect, turn: f32) -> f32 {
        self.y - panel.top() + self.radius * (1.5 * PI - turn)
    }

    /// `color` is that of the cloth.
    pub fn shape(self, panel: Rect, cloth: Option<&TextureHandle>, color: Color32) -> Shape {
        const ROWS: u32 = 14;
        let mut mesh = Mesh::with_texture(cloth.map_or(TextureId::default(), TextureHandle::id));
        for row in 0..=ROWS {
            let turn = PI * row as f32 / ROWS as f32;
            let y = self.y - self.radius * turn.cos();
            // The light comes from above.
            let light = (turn + 0.55).sin().max(0.0);
            let color = mix(Color32::BLACK, color, 0.24 + 0.76 * light);
            let color = match cloth {
                Some(_) => color,
                None => mix(color, Color32::BLACK, 0.55),
            };
            let part = (self.cloth_at(panel, turn) / panel.height()).min(1.0);
            for (x, u) in [(panel.left(), 0.0), (panel.right(), 1.0)] {
                mesh.vertices.push(Vertex {
                    pos: pos2(x, y),
                    uv: match cloth {
                        Some(_) => pos2(u, part),
                        None => WHITE_UV,
                    },
                    color,
                });
            }
        }
        strips(&mut mesh);
        Shape::mesh(mesh)
    }

    /// A soft stripe of light along the roll.
    pub fn shine(self, panel: Rect) -> Shape {
        let mut mesh = Mesh::default();
        for (turn, color) in [
            (0.14, Color32::TRANSPARENT),
            (0.34, Color32::from_white_alpha(SHINE)),
            (0.58, Color32::TRANSPARENT),
        ] {
            let y = self.y - self.radius * (PI * turn).cos();
            mesh.colored_vertex(pos2(panel.left(), y), color);
            mesh.colored_vertex(pos2(panel.right(), y), color);
        }
        strips(&mut mesh);
        Shape::mesh(mesh)
    }

    /// What it throws on the cloth above it and on the panel below it.
    pub fn shadow(self, panel: Rect) -> Shape {
        let (top, bottom) = (self.y - self.radius, self.y + self.radius);
        let mut mesh = Mesh::default();
        let dark = Color32::from_black_alpha;
        for (y, color) in [
            (top - 7.0, dark(0)),
            (top, dark(120)),
            (bottom, dark(150)),
            (bottom + 16.0, dark(0)),
        ] {
            mesh.colored_vertex(pos2(panel.left(), y), color);
            mesh.colored_vertex(pos2(panel.right(), y), color);
        }
        strips(&mut mesh);
        Shape::mesh(mesh)
    }
}

/// Fills the space between rows of two corners each.
pub fn strips(mesh: &mut Mesh) {
    for first in (2..mesh.vertices.len() as u32).step_by(2).map(|n| n - 2) {
        mesh.add_triangle(first, first + 1, first + 2);
        mesh.add_triangle(first + 1, first + 3, first + 2);
    }
}

#[cfg(test)]
mod tests {
    use eframe::egui::vec2;

    use super::*;

    #[test]
    fn the_cloth_is_never_ahead_of_the_download_or_back() {
        // Jumps, creeps, hangs, and jumps to its end.
        let download = |second: f32| match second {
            ..0.5 => 0.0,
            0.5..2.0 => 0.3,
            2.0..6.0 => 0.3 + 0.02 * (second - 2.0).floor(),
            6.0..20.0 => 0.42,
            _ => 1.0,
        };
        for frames in [30.0, 144.0] {
            let mut cloth = Unrolling::ROLLED_UP;
            let mut before = 0.0;
            for frame in 0..(24.0 * frames) as usize {
                let second = frame as f32 / frames;
                cloth.follow(Some(download(second)), 1.0 / frames);
                assert!(cloth.shown <= download(second), "{second}");
                assert!(cloth.shown >= before, "{second}");
                assert!(cloth.shown - before < 2.0 / frames, "a jump at {second}");
                before = cloth.shown;
                if second > 19.0 && second < 20.0 {
                    assert_eq!(cloth.shown, 0.42);
                }
            }
            assert_eq!(cloth.shown, 1.0);
        }
    }

    #[test]
    fn it_moves_the_same_at_any_frame_rate() {
        let after = |frames: usize| {
            let mut cloth = Unrolling::HANGS;
            for (download, seconds) in [(Some(0.2), 1.5), (Some(0.6), 1.0), (None, 0.25)] {
                let count = (frames as f32 * seconds) as usize;
                for _ in 0..count {
                    cloth.follow(download, seconds / count as f32);
                }
            }
            cloth.shown
        };
        // It can only turn round at a frame.
        assert!((after(32) - after(144)).abs() < 0.01);
    }

    #[test]
    fn a_download_first_rolls_the_banner_up() {
        // Nothing yet, half of it, and done at once.
        for part in [0.0, 0.5, 1.0] {
            let mut cloth = Unrolling::HANGS;
            let mut frames = 0;
            let mut before = 1.0;
            while cloth.shown > 0.03 {
                assert!(cloth.follow(Some(part), 1.0 / 60.0), "{part}");
                assert!(cloth.shown < before);
                before = cloth.shown;
                frames += 1;
            }
            assert!((15..40).contains(&frames), "{part}: {frames}");
            while cloth.follow(Some(part), 1.0 / 60.0) {}
            assert_eq!(cloth.shown, part);
        }
    }

    #[test]
    fn a_banner_drops_in_about_a_second() {
        let mut cloth = Unrolling::ROLLED_UP;
        let mut frames = 1;
        while cloth.follow(None, 1.0 / 60.0) {
            frames += 1;
        }
        assert_eq!(cloth.shown, 1.0);
        assert!((60..120).contains(&frames), "{frames}");
        assert!(!cloth.follow(None, 1.0 / 60.0));
    }

    #[test]
    fn the_front_of_the_roll_turns_down_as_far_as_it_comes_down() {
        let panel = Rect::from_min_size(pos2(900.0, 80.0), vec2(310.0, 770.0));
        for shown in [0.0, 0.3, 0.7, 0.98] {
            let (one, two) = (
                Roll::new(panel, shown).unwrap(),
                Roll::new(panel, shown + 0.001).unwrap(),
            );
            // Where the cloth leaves the roll, it is the part that belongs there.
            assert!((one.cloth_at(panel, 1.5 * PI) - (one.y - panel.top())).abs() < 0.01);
            // What is in the middle of the front is lower a moment later. Near
            // the end a bit less, because the roll gets thinner so fast.
            let seen = one.cloth_at(panel, 0.5 * PI);
            let turn = 1.5 * PI - (seen - (two.y - panel.top())) / two.radius;
            let turned = (turn - 0.5 * PI) * two.radius;
            let down = two.y - one.y;
            assert!(
                down > 0.0 && turned > 0.5 * down,
                "{shown}: {turned}, {down}"
            );
            assert!(two.radius < one.radius);
        }
        assert_eq!(Roll::new(panel, 1.0), None);
        let last = Roll::new(panel, 0.9999).unwrap();
        assert!(last.y - last.radius > panel.bottom() - 1.0);
    }
}
