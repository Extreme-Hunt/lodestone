//! The gods whose banner can hang in Lodestone. `ui::gods` paints them.

use serde::{Deserialize, Serialize};

/// How much of the window follows the god. Saved under the names that these had
/// before.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum GodStyle {
    /// The cloth, the wall, the ornament and what is chosen.
    #[default]
    #[serde(rename = "banner")]
    Subtle,
    /// Also bars, frames, titles and Play.
    #[serde(rename = "temple")]
    Full,
}

/// What the wall behind the window is made of.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GodWall {
    Smooth,
    #[default]
    Stone,
    Rough,
}

impl GodWall {
    pub const ALL: [GodWall; 3] = [GodWall::Smooth, GodWall::Stone, GodWall::Rough];

    pub fn name(self) -> &'static str {
        match self {
            GodWall::Smooth => "Smooth wall",
            GodWall::Stone => "Stone wall",
            GodWall::Rough => "Rough wall",
        }
    }
}

/// Red, green and blue, as in `0xRRGGBB`.
pub struct Colors {
    /// What stands out most in the symbol.
    pub symbol: u32,
    pub cloth: u32,
    pub wall: u32,
}

/// Each with its name in the window, its file in `assets/gods`, and its colours.
macro_rules! gods {
    ($($god:ident $name:literal $file:literal $symbol:literal $cloth:literal $wall:literal;)*) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
        #[serde(rename_all = "snake_case")]
        pub enum God {
            $($god,)*
        }

        impl God {
            /// In the order of their names.
            pub const ALL: &[God] = &[$(God::$god,)*];

            pub fn name(self) -> &'static str {
                match self {
                    $(God::$god => $name,)*
                }
            }

            pub fn colors(self) -> Colors {
                let (symbol, cloth, wall) = match self {
                    $(God::$god => ($symbol, $cloth, $wall),)*
                };
                Colors { symbol, cloth, wall }
            }

            /// A WebP with a transparent background.
            pub fn symbol(self) -> &'static [u8] {
                match self {
                    $(God::$god => include_bytes!(concat!("../assets/gods/", $file, ".webp")),)*
                }
            }
        }
    };
}

gods! {
    Amascut "Amascut" "amascut" 0x5C8E32 0x7E425C 0x58743C;
    ApmekenOsrs "Apmeken (OSRS)" "apmeken_osrs" 0xA48B45 0xBE7E44 0x8C6C3A;
    ApmekenRs3 "Apmeken (RS3)" "apmeken_rs3" 0x8E9196 0xBE7E44 0x8C6C3A;
    Armadyl "Armadyl" "armadyl" 0x4C90BC 0x729667 0x3F969A;
    Bandos "Bandos" "bandos" 0xAE9F65 0x647E8F 0x566829;
    Bik "Bik" "bik" 0x8CB85A 0x7E6446 0x5C7C4E;
    Brassica "Brassica" "brassica" 0xA27948 0x8EAA5C 0x786A40;
    Breach "Breach" "breach" 0xA4A6AF 0x4E505E 0x383E68;
    CrondisOsrs "Crondis (OSRS)" "crondis_osrs" 0xAF954D 0x488A68 0x427464;
    CrondisRs3 "Crondis (RS3)" "crondis_rs3" 0x919499 0x488A68 0x427464;
    Elidinis "Elidinis" "elidinis" 0x42819B 0xC4AA7A 0x42828C;
    Ful "Ful" "ful" 0xD97038 0x706462 0x964A34;
    Godless "Godless" "godless" 0xAF642A 0xBC9A3A 0x96783C;
    Guthix "Guthix" "guthix" 0x289771 0x708652 0x427C4A;
    HetOsrs "Het (OSRS)" "het_osrs" 0xB29545 0xAC4E3A 0x94623E;
    HetRs3 "Het (RS3)" "het_rs3" 0x8F9297 0xAC4E3A 0x94623E;
    Icthlarin "Icthlarin" "icthlarin" 0xAB933E 0x525484 0x545488;
    Jas "Jas" "jas" 0xAD9D85 0x705878 0x766080;
    KreathTakla "Kreath Takla" "kreath_takla" 0x3A3B44 0xC4C4CA 0x30686A;
    Mah "Mah" "mah" 0x9C71C7 0x524662 0x8C4A32;
    MarimboOsrs "Marimbo (OSRS)" "marimbo_osrs" 0x98675A 0x4E8242 0x5E7A36;
    MarimboRs3 "Marimbo (RS3)" "marimbo_rs3" 0x9E9332 0x4E8242 0x5E7A36;
    MenaphitePantheon "Menaphite Pantheon" "menaphite_pantheon" 0xAE7E53 0x3A8C8C 0xA8824E;
    Ralos "Ralos" "ralos" 0x9B97C9 0xCE9248 0xA07842;
    Ranul "Ranul" "ranul" 0xBD554E 0x4A5282 0x4E547C;
    Saradomin "Saradomin" "saradomin" 0xC4A823 0x26789F 0x3B9A9D;
    ScabarasOsrs "Scabaras (OSRS)" "scabaras_osrs" 0xA99048 0x7C688E 0x7A6470;
    ScabarasRs3 "Scabaras (RS3)" "scabaras_rs3" 0x90949A 0x7C688E 0x7A6470;
    Seren "Seren" "seren" 0x6EB2C0 0x54AABA 0x5096A0;
    Sliske "Sliske" "sliske" 0x69B751 0x806662 0x706046;
    Tumeken "Tumeken" "tumeken" 0xCC9842 0xCC9842 0x9E763E;
    Tuska "Tuska" "tuska" 0x238967 0x966244 0x4A7A6C;
    V "V" "v" 0xA77431 0x4E6A86 0x5C7084;
    Wen "Wen" "wen" 0x64ACC2 0x4E628C 0x4E78A0;
    Xeric "Xeric" "xeric" 0x6D8D51 0x70625C 0x546E48;
    Zamorak "Zamorak" "zamorak" 0xCD4A34 0x913E32 0x9C5A3E;
    ZarosOsrs "Zaros (OSRS)" "zaros_osrs" 0x8E5CB2 0x786B89 0x583365;
    ZarosRs3 "Zaros (RS3)" "zaros_rs3" 0x9658BE 0x786B89 0x583365;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn they_are_in_the_order_of_their_names() {
        assert_eq!(God::ALL.len(), 38);
        let names: Vec<_> = God::ALL.iter().map(|god| god.name()).collect();
        let mut sorted = names.clone();
        sorted.sort_unstable();
        assert_eq!(names, sorted);
    }

    #[test]
    fn every_symbol_can_be_read_and_is_another_one() {
        let mut seen = std::collections::HashSet::new();
        for god in God::ALL {
            let symbol = image::load_from_memory(god.symbol()).unwrap();
            assert!(symbol.color().has_alpha(), "{god:?}");
            let side = symbol.width().max(symbol.height());
            assert_eq!(side, 320, "{god:?}");
            assert!(seen.insert(god.symbol()), "{god:?}");
        }
    }
}
