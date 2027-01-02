//! The gods, and some others, whose banner can hang in Lodestone. `ui::gods`
//! paints them.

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

/// Where a banner is in the list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Group {
    Gods,
    Clans,
    Houses,
    Tribes,
}

impl Group {
    pub const ALL: [Group; 4] = [Group::Gods, Group::Clans, Group::Houses, Group::Tribes];

    pub fn name(self) -> &'static str {
        match self {
            Group::Gods => "Gods and other powers",
            Group::Clans => "Elven clans",
            Group::Houses => "Vampyre houses",
            Group::Tribes => "Goblin tribes",
        }
    }
}

/// Each with its name in the window, its file in `assets/gods`, and its colours.
macro_rules! gods {
    ($($group:ident {
        $($god:ident $name:literal $file:literal $symbol:literal $cloth:literal $wall:literal;)*
    })*) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
        #[serde(rename_all = "snake_case")]
        pub enum God {
            $($($god,)*)*
        }

        impl God {
            /// By group, in the order of their names.
            pub const ALL: &[God] = &[$($(God::$god,)*)*];

            pub fn group(self) -> Group {
                match self {
                    $($(God::$god => Group::$group,)*)*
                }
            }

            pub fn name(self) -> &'static str {
                match self {
                    $($(God::$god => $name,)*)*
                }
            }

            pub fn colors(self) -> Colors {
                let (symbol, cloth, wall) = match self {
                    $($(God::$god => ($symbol, $cloth, $wall),)*)*
                };
                Colors { symbol, cloth, wall }
            }

            #[cfg(test)]
            fn file(self) -> &'static str {
                match self {
                    $($(God::$god => $file,)*)*
                }
            }

            /// A WebP with a transparent background.
            pub fn symbol(self) -> &'static [u8] {
                match self {
                    $($(God::$god => include_bytes!(concat!("../assets/gods/", $file, ".webp")),)*)*
                }
            }
        }
    };
}

gods! {
    Gods {
        Amascut "Amascut" "amascut" 0x5C8E32 0x7E425C 0x58743C;
        ApmekenOsrs "Apmeken (OSRS)" "apmeken_osrs" 0xA48B45 0xBE7E44 0x8C6C3A;
        ApmekenRs3 "Apmeken (RS3)" "apmeken_rs3" 0x8E9196 0xBE7E44 0x8C6C3A;
        Armadyl "Armadyl" "armadyl" 0x4C90BC 0x729667 0x3F969A;
        Bandos "Bandos" "bandos" 0xAE9F65 0x647E8F 0x566829;
        Bik "Bik" "bik" 0x8CB85A 0x7E6446 0x5C7C4E;
        Birman "Birman" "birman" 0x728EA7 0x2C3A68 0x2C4674;
        Brassica "Brassica" "brassica" 0xA27948 0x8EAA5C 0x786A40;
        Breach "Breach" "breach" 0xA4A6AF 0x4E505E 0x383E68;
        CrondisOsrs "Crondis (OSRS)" "crondis_osrs" 0xAF954D 0x488A68 0x427464;
        CrondisRs3 "Crondis (RS3)" "crondis_rs3" 0x919499 0x488A68 0x427464;
        Death "Death" "death" 0xACA799 0x363842 0x464C60;
        Dragonkin "Dragonkin" "dragonkin" 0xA28748 0x603830 0x5C524A;
        DragonkinAughra "Dragonkin (Aughra)" "dragonkin_aughra" 0x9D8B5C 0x56448C 0x7C2C56;
        DragonkinDactyl "Dragonkin (Dactyl)" "dragonkin_dactyl" 0x656E8C 0x346A5A 0x68344E;
        DragonkinNecrosyrtes "Dragonkin (Necrosyrtes)" "dragonkin_necrosyrtes" 0x915C3D 0x324088 0x887E42;
        DragonkinNodon "Dragonkin (Nodon)" "dragonkin_nodon" 0x8F3035 0x48423C 0x80663E;
        DragonkinStar "Dragonkin (star)" "dragonkin_star" 0xA28748 0x603830 0x5C524A;
        Elidinis "Elidinis" "elidinis" 0x42819B 0xC4AA7A 0x42828C;
        Ful "Ful" "ful" 0xD97038 0x706462 0x964A34;
        GaraDul "Gara-Dul" "gara_dul" 0x546678 0x3E6846 0x3E643E;
        Godless "Godless" "godless" 0xAF642A 0xBC9A3A 0x96783C;
        Guthix "Guthix" "guthix" 0x289771 0x708652 0x427C4A;
        HamOsrs "H.A.M. (OSRS)" "ham_osrs" 0xC04A38 0x8E3C62 0x6E4830;
        HamRs3 "H.A.M. (RS3)" "ham_rs3" 0xB05A6C 0x68145A 0x6E4830;
        Hanalan "Hanalan" "hanalan" 0xB06F34 0x963A2E 0x804A2E;
        HetOsrs "Het (OSRS)" "het_osrs" 0xB29545 0xAC4E3A 0x94623E;
        HetRs3 "Het (RS3)" "het_rs3" 0x8F9297 0xAC4E3A 0x94623E;
        Icthlarin "Icthlarin" "icthlarin" 0xAB933E 0x525484 0x545488;
        Jas "Jas" "jas" 0xAD9D85 0x705878 0x766080;
        KaramjanGods "Karamjan gods" "karamjan_gods" 0x7B7A70 0x46704A 0x3E643E;
        Kharazi "Kharazi" "kharazi" 0x92754F 0x7E3C30 0x3E643E;
        KreathTakla "Kreath Takla" "kreath_takla" 0x3A3B44 0xC4C4CA 0x30686A;
        Loarnab "Loarnab" "loarnab" 0x537556 0x5C4A70 0x385E4C;
        LowernielDrakan "Lowerniel Drakan" "lowerniel_drakan" 0xC43C34 0xB0A6A2 0x682C30;
        Mah "Mah" "mah" 0x9C71C7 0x524662 0x8C4A32;
        MarimboOsrs "Marimbo (OSRS)" "marimbo_osrs" 0x98675A 0x4E8242 0x5E7A36;
        MarimboRs3 "Marimbo (RS3)" "marimbo_rs3" 0x9E9332 0x4E8242 0x5E7A36;
        MenaphitePantheon "Menaphite Pantheon" "menaphite_pantheon" 0xAE7E53 0x3A8C8C 0xA8824E;
        QueenOfAshes "Queen of Ashes" "queen_of_ashes" 0xC8643A 0x423236 0x783E2C;
        Raharni "Raharni" "raharni" 0x94734D 0x3E3E54 0x3E643E;
        Ralos "Ralos" "ralos" 0x9B97C9 0xCE9248 0xA07842;
        Ranul "Ranul" "ranul" 0xBD554E 0x4A5282 0x4E547C;
        Saradomin "Saradomin" "saradomin" 0xC4A823 0x26789F 0x3B9A9D;
        ScabarasOsrs "Scabaras (OSRS)" "scabaras_osrs" 0xA99048 0x7C688E 0x7A6470;
        ScabarasRs3 "Scabaras (RS3)" "scabaras_rs3" 0x90949A 0x7C688E 0x7A6470;
        Seren "Seren" "seren" 0x6EB2C0 0x54AABA 0x5096A0;
        Shaika "Shaika" "shaika" 0x8C7650 0x2A5260 0x3E643E;
        Skargaroth "Skargaroth" "skargaroth" 0x69796C 0x68503E 0x546046;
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
    Clans {
        Amlodd "Amlodd" "amlodd" 0x7289BE 0x2C3454 0x3C787C;
        CadarnOsrs "Cadarn (OSRS)" "cadarn_osrs" 0x71AAB1 0x346040 0x3C787C;
        CadarnRs3 "Cadarn (RS3)" "cadarn_rs3" 0x689468 0x346040 0x3C787C;
        Crwys "Crwys" "crwys" 0xC0D34F 0x68502C 0x3C787C;
        Cywir "Cywir" "cywir" 0x10989D 0x524842 0x3C787C;
        Hefin "Hefin" "hefin" 0xAA443D 0xB0A492 0x3C787C;
        Iorwerth "Iorwerth" "iorwerth" 0x62AEB4 0x743432 0x3C787C;
        Ithell "Ithell" "ithell" 0xC4C8CC 0x687C8C 0x3C787C;
        Meilyr "Meilyr" "meilyr" 0x5BB282 0x283C52 0x3C787C;
        Trahaearn "Trahaearn" "trahaearn" 0xCAADAD 0x683252 0x3C787C;
    }
    Houses {
        Alzeph "Alzeph" "alzeph" 0x9E7C42 0x703E28 0x682C30;
        Drakan "Drakan" "drakan" 0xA07D3F 0x702228 0x682C30;
        Ghrazi "Ghrazi" "ghrazi" 0x9F7C3F 0x54223A 0x682C30;
        Jovkai "Jovkai" "jovkai" 0x9E7B3E 0x5C325C 0x682C30;
        Myrmel "Myrmel" "myrmel" 0xA07D3F 0x2E3A5C 0x682C30;
        Pyrah "Pyrah" "pyrah" 0x9D7B3E 0x464E34 0x682C30;
        Shadum "Shadum" "shadum" 0xA17F44 0x38343E 0x682C30;
        Vitur "Vitur" "vitur" 0x9C783B 0x285054 0x682C30;
    }
    Tribes {
        Dorgeshuun "Dorgeshuun" "dorgeshuun" 0xA8A085 0x48545C 0x605C3E;
        Drogokishuun "Drogokishuun" "drogokishuun" 0xAAA287 0x5C3E28 0x605C3E;
        Ekeleshuun "Ekeleshuun" "ekeleshuun" 0xABA287 0x2C4A90 0x605C3E;
        Garagorshuun "Garagorshuun" "garagorshuun" 0xAAA186 0x386834 0x605C3E;
        Horogothgar "Horogothgar" "horogothgar" 0xACA388 0x5C3680 0x605C3E;
        Huzamogaarb "Huzamogaarb" "huzamogaarb" 0xA59C81 0x2E2C32 0x605C3E;
        Idithuun "Idithuun" "idithuun" 0xAAA186 0xB05C7E 0x605C3E;
        Narogoshuun "Narogoshuun" "narogoshuun" 0xA69D83 0xB86222 0x605C3E;
        Rekeshuun "Rekeshuun" "rekeshuun" 0xA9A085 0x248080 0x605C3E;
        Saragorgak "Saragorgak" "saragorgak" 0x4A4B47 0xC4C0B8 0x605C3E;
        Thorobshuun "Thorobshuun" "thorobshuun" 0xA69E83 0x8A2622 0x605C3E;
        Yurkolgokh "Yurkolgokh" "yurkolgokh" 0x4C4D49 0xC4A632 0x605C3E;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn they_are_in_the_order_of_their_names() {
        let counts = Group::ALL.map(|group| {
            let all = God::ALL.iter().filter(|god| god.group() == group);
            let names: Vec<_> = all.map(|god| god.name()).collect();
            assert!(names.is_sorted(), "{group:?}");
            names.len()
        });
        assert_eq!(counts, [58, 10, 8, 12]);
        let names: std::collections::HashSet<_> = God::ALL.iter().map(|god| god.name()).collect();
        assert_eq!(names.len(), God::ALL.len(), "two with one name");
    }

    /// Another name in the settings file would make users lose their choice.
    #[test]
    fn they_are_saved_under_the_name_of_their_file() {
        for god in God::ALL {
            let saved = serde_json::to_value(god).unwrap();
            assert_eq!(saved, god.file().replace('-', "_"));
        }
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
