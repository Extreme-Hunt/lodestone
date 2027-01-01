//! The graphics cards of this computer, and which of them games use.

use eframe::wgpu;
use serde::{Deserialize, Serialize};

use crate::platform;

/// What a card is good for. Saved instead of its name, which changes with a
/// driver or a new card.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Fast,
    /// Part of the processor.
    Economical,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Card {
    pub name: String,
    pub kind: Kind,
}

/// NVIDIA's driver in a sandbox, which must be as new as that of the system.
#[derive(Debug, Clone, PartialEq)]
pub enum Driver {
    Fits { version: String },
    Missing { command: String },
}

/// What is known about the graphics of this computer.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Found {
    pub cards: Vec<Card>,
    /// Only in a sandbox with an NVIDIA card.
    pub driver: Option<Driver>,
    /// The system can start a program on either kind of card.
    pub can_choose: bool,
    /// There is an NVIDIA card, and the desktop uses Wayland.
    pub needs_fix: bool,
}

impl Found {
    pub fn card(&self, kind: Kind) -> Option<&Card> {
        self.cards.iter().find(|card| card.kind == kind)
    }
}

/// How a game starts.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Graphics {
    /// As the system chooses.
    #[default]
    Any,
    Card(Kind),
    /// Jagex's own advice for RuneScape with NVIDIA on Wayland. Where it isn't
    /// needed, the chosen card counts.
    NvidiaFix(Option<Kind>),
}

/// Takes a moment: a card may have to wake up.
pub fn look() -> Found {
    let mut about = wgpu::InstanceDescriptor::new_without_display_handle();
    // OpenGL would name the same cards again.
    about.backends = wgpu::Backends::PRIMARY;
    let all = wgpu::Instance::new(about).enumerate_adapters(wgpu::Backends::PRIMARY);
    let all = pollster::block_on(all);
    let infos: Vec<_> = all.iter().map(|adapter| adapter.get_info()).collect();
    let all = infos.iter().map(|i| (i.name.as_str(), i.device_type));
    platform::graphics(cards(all))
}

fn cards<'a>(all: impl Iterator<Item = (&'a str, wgpu::DeviceType)>) -> Vec<Card> {
    let mut cards: Vec<Card> = vec![];
    for (name, kind) in all {
        let kind = match kind {
            wgpu::DeviceType::DiscreteGpu => Kind::Fast,
            wgpu::DeviceType::IntegratedGpu => Kind::Economical,
            // The processor itself, or the card of a virtual computer.
            _ => continue,
        };
        let card = Card {
            name: short_name(name),
            kind,
        };
        if !cards.contains(&card) {
            cards.push(card);
        }
    }
    cards
}

/// Drivers add their own name and version to that of the card.
pub fn short_name(name: &str) -> String {
    let name = name.replace("(R)", "").replace("(TM)", "");
    let name = name.split(" (").next().unwrap_or_default();
    let name = name.split("/PCIe").next().unwrap_or_default();
    let words = name.split_whitespace().skip_while(|word| *word == "Mesa");
    words.collect::<Vec<_>>().join(" ")
}

/// Whether this is the processor, which draws when there is no driver.
pub fn is_no_card(name: &str) -> bool {
    let name = name.to_lowercase();
    ["llvmpipe", "softpipe", "gdi generic", "basic render"]
        .iter()
        .any(|slow| name.contains(slow))
}

#[cfg(test)]
mod tests {
    use wgpu::DeviceType::{Cpu, DiscreteGpu, IntegratedGpu, VirtualGpu};

    use super::*;

    #[test]
    fn every_card_is_named_once_and_the_processor_is_none() {
        let found = cards(
            [
                ("NVIDIA GeForce RTX 4060", DiscreteGpu),
                ("Intel(R) UHD Graphics 630 (CFL GT2)", IntegratedGpu),
                ("Intel(R) UHD Graphics 630", IntegratedGpu),
                ("llvmpipe (LLVM 21.1.0, 256 bits)", Cpu),
                ("Microsoft Basic Render Driver", Cpu),
                ("Virtio-GPU Venus", VirtualGpu),
            ]
            .into_iter(),
        );
        let card = |name: &str, kind| Card {
            name: name.into(),
            kind,
        };
        assert_eq!(
            found,
            [
                card("NVIDIA GeForce RTX 4060", Kind::Fast),
                card("Intel UHD Graphics 630", Kind::Economical),
            ]
        );
    }

    #[test]
    fn a_name_is_only_that_of_the_card() {
        for (long, short) in [
            (
                "NVIDIA GeForce RTX 4060/PCIe/SSE2",
                "NVIDIA GeForce RTX 4060",
            ),
            (
                "AMD Radeon RX 7800 XT (radeonsi, navi32, LLVM 21, DRM 3.61)",
                "AMD Radeon RX 7800 XT",
            ),
            (
                "Mesa Intel(R) Iris(R) Xe Graphics (TGL GT2)",
                "Intel Iris Xe Graphics",
            ),
            ("AMD Radeon(TM) Graphics", "AMD Radeon Graphics"),
            ("", ""),
        ] {
            assert_eq!(short_name(long), short);
        }
    }

    #[test]
    fn a_game_without_a_card_is_recognised() {
        for name in [
            "llvmpipe (LLVM 21)",
            "GDI Generic",
            "Microsoft Basic Render Driver",
        ] {
            assert!(is_no_card(name), "{name}");
        }
        assert!(!is_no_card("NVIDIA GeForce RTX 4060/PCIe/SSE2"));
    }
}
