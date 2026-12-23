//! v1.14 Track 13: the water mobs', boats' and cushions' textures in the mob
//! atlas, one run after the last of the rounds before ([`FIRST`]): their
//! numbers, Java's sizes and paths, and what each is to its mob. The art is
//! in `mob_skins`' `fish`, `squid`, `dolphin`, `axolotl`, `turtle`, `frog`,
//! `boats` and `cushion`.

use super::{Layer, Tex};
use crate::entity::MobKind;

// v1.14 Track 13: textures
/// The first texture of this run, spelled out: a longer chain of numbers
/// each one more than the last is past what the compiler follows.
pub const FIRST: Tex = 297;
const _: () = assert!(FIRST == super::STRIDER_COLD_BABY + 1);
pub const COD: Tex = FIRST;
pub const SALMON: Tex = COD + 1;
pub const PUFFERFISH: Tex = SALMON + 1;
/// `TropicalFishSmallModel`'s body, in white for its colour to tint.
pub const TROPICAL_A: Tex = PUFFERFISH + 1;
/// `TropicalFishLargeModel`'s.
pub const TROPICAL_B: Tex = TROPICAL_A + 1;
/// Six patterns for each body (`TropicalFish.Pattern`), tinted too.
pub const TROPICAL_A_PATTERN: Tex = TROPICAL_B + 1;
pub const TROPICAL_B_PATTERN: Tex = TROPICAL_A_PATTERN + 6;
pub const TADPOLE: Tex = TROPICAL_B_PATTERN + 6;
pub const SQUID: Tex = TADPOLE + 1;
pub const GLOW_SQUID: Tex = SQUID + 1;
pub const SQUID_BABY: Tex = GLOW_SQUID + 1;
pub const GLOW_SQUID_BABY: Tex = SQUID_BABY + 1;
pub const DOLPHIN: Tex = GLOW_SQUID_BABY + 1;
pub const DOLPHIN_BABY: Tex = DOLPHIN + 1;
/// Five colours (`Axolotl.Variant`: lucy, wild, gold, cyan, blue).
pub const AXOLOTL: Tex = DOLPHIN_BABY + 1;
pub const AXOLOTL_BABY: Tex = AXOLOTL + 5;
pub const TURTLE: Tex = AXOLOTL_BABY + 5;
pub const TURTLE_BABY: Tex = TURTLE + 1;
/// Temperate, cold and warm, the order of the game's own frog variants.
pub const FROG: Tex = TURTLE_BABY + 1;
/// One for each wood, in the order of `Item::BOATS`; the last bamboo's is
/// the raft's.
pub const BOAT: Tex = FROG + 3;
pub const CHEST_BOAT: Tex = BOAT + WOODS.len() as Tex;
/// One for each dye.
pub const CUSHION: Tex = CHEST_BOAT + WOODS.len() as Tex;
/// The last texture of this run.
pub const LAST: Tex = CUSHION + 15;
// end of Track 13

/// The boats' woods as Java's files spell them.
pub const WOODS: [&str; 11] =
    ["oak", "spruce", "birch", "jungle", "acacia", "dark_oak", "mangrove", "cherry", "pale_oak", "bamboo", "poplar"];
/// `Axolotl.Variant`'s names.
const AXOLOTLS: [&str; 5] = ["lucy", "wild", "gold", "cyan", "blue"];
const FROGS: [&str; 3] = ["temperate", "cold", "warm"];

/// Whether `t` is one of this run's.
pub const fn has(t: Tex) -> bool {
    t >= FIRST && t <= LAST
}

/// Each `LayerDefinition`'s size: the fish 32 × 32, the tadpole and the
/// baby turtle 16 × 16, the squids 64 × 32 (their young 32 × 32), the
/// dolphins, the axolotl and the cushions 64 × 64, the baby axolotl
/// 32 × 32, the turtle and the boats 128 × 64, the frog 48 × 48 and the
/// boats with a chest 128 × 128.
pub const fn size_of(t: Tex) -> [usize; 2] {
    if t < TADPOLE {
        [32, 32]
    } else if t == TADPOLE || t == TURTLE_BABY {
        [16, 16]
    } else if t <= GLOW_SQUID {
        [64, 32]
    } else if t <= GLOW_SQUID_BABY {
        [32, 32]
    } else if t < AXOLOTL_BABY {
        [64, 64]
    } else if t < TURTLE {
        [32, 32]
    } else if t == TURTLE {
        [128, 64]
    } else if t < BOAT {
        [48, 48]
    } else if t < CHEST_BOAT {
        [128, 64]
    } else if t < CUSHION {
        [128, 128]
    } else {
        [64, 64]
    }
}

/// Java's path of each, under `textures/entity/`.
pub fn path_of(t: Tex) -> String {
    let i = |first: Tex| usize::from(t - first);
    match t {
        COD => "fish/cod".into(),
        SALMON => "fish/salmon".into(),
        PUFFERFISH => "fish/pufferfish".into(),
        TROPICAL_A => "fish/tropical_a".into(),
        TROPICAL_B => "fish/tropical_b".into(),
        t if t < TROPICAL_B_PATTERN => format!("fish/tropical_a_pattern_{}", i(TROPICAL_A_PATTERN) + 1),
        t if t < TADPOLE => format!("fish/tropical_b_pattern_{}", i(TROPICAL_B_PATTERN) + 1),
        TADPOLE => "tadpole/tadpole".into(),
        SQUID => "squid/squid".into(),
        GLOW_SQUID => "squid/glow_squid".into(),
        SQUID_BABY => "squid/squid_baby".into(),
        GLOW_SQUID_BABY => "squid/glow_squid_baby".into(),
        DOLPHIN => "dolphin/dolphin".into(),
        DOLPHIN_BABY => "dolphin/dolphin_baby".into(),
        t if t < AXOLOTL_BABY => format!("axolotl/axolotl_{}", AXOLOTLS[i(AXOLOTL)]),
        t if t < TURTLE => format!("axolotl/axolotl_{}_baby", AXOLOTLS[i(AXOLOTL_BABY)]),
        TURTLE => "turtle/turtle".into(),
        TURTLE_BABY => "turtle/turtle_baby".into(),
        t if t < BOAT => format!("frog/frog_{}", FROGS[i(FROG)]),
        t if t < CHEST_BOAT => format!("boat/{}", WOODS[i(BOAT)]),
        t if t < CUSHION => format!("chest_boat/{}", WOODS[i(CHEST_BOAT)]),
        t => format!("cushion/{}_cushion", super::DYE_NAMES[usize::from(t - CUSHION)]),
    }
}

/// What each is to its mob. A tropical fish's pattern is part of its coat,
/// painted over it like a horse's markings.
pub fn layer_of(t: Tex) -> Layer {
    if (TROPICAL_A_PATTERN..TADPOLE).contains(&t) {
        return Layer::Marking { baby: false };
    }
    let baby =
        matches!(t, SQUID_BABY | GLOW_SQUID_BABY | DOLPHIN_BABY | TURTLE_BABY) || (AXOLOTL_BABY..TURTLE).contains(&t);
    Layer::Coat { baby }
}

/// The coat of `kind` and its baby's, for the kinds this run draws. A mod's
/// own tropical fish has the small body (`mob_skins::fish`), the one its
/// texture is laid out for.
pub fn coat_of(kind: MobKind) -> Option<(Tex, Option<Tex>)> {
    use MobKind as K;
    Some(match kind {
        K::Cod => (COD, None),
        K::Salmon => (SALMON, None),
        K::TropicalFish => (TROPICAL_A, None),
        K::Pufferfish => (PUFFERFISH, None),
        K::Tadpole => (TADPOLE, None),
        K::Squid => (SQUID, Some(SQUID_BABY)),
        K::GlowSquid => (GLOW_SQUID, Some(GLOW_SQUID_BABY)),
        K::Dolphin => (DOLPHIN, Some(DOLPHIN_BABY)),
        K::Axolotl => (AXOLOTL, Some(AXOLOTL_BABY)),
        K::Turtle => (TURTLE, Some(TURTLE_BABY)),
        K::Frog => (FROG, None),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::super::*;
    use super::*;

    /// Java 26.4.1's file names and sizes
    /// (`tests/fixtures/java/26.4/water_boat_sheets.txt`).
    #[test]
    fn water_and_boat_sheets_match_the_archive_metadata() {
        let mut ours = (FIRST..=LAST)
            .map(|t| {
                let [w, h] = size(t);
                format!("{} {w} {h}", java_path(t))
            })
            .collect::<Vec<_>>();
        ours.sort();
        let metadata = include_str!("../../../../tests/fixtures/java/26.4/water_boat_sheets.txt");
        assert_eq!(ours, metadata.lines().collect::<Vec<_>>());
    }

    /// Every net lies in its texture, and one that runs off its side (the
    /// salmon's right fin, the tropical fish's tail) comes in at the other.
    #[test]
    fn wrapped_nets_stay_in_their_texture() {
        use crate::entity::model::mob_skins as art;
        let mut wrapped = 0;
        for (t, bones) in art::water_rigs() {
            let [w, h] = size(t).map(|v| v as i32);
            for c in bones.iter().flat_map(|b| b.boxes) {
                let tex = c.tex.expect("a textured box");
                for (_, [x, y], _) in texels(c, &tex) {
                    assert!((0..h).contains(&y), "{}: {tex:?} row {y}", java_path(t));
                    if tex.wrap > 0 {
                        assert_eq!(i32::from(tex.wrap), w, "{}: {tex:?}", java_path(t));
                        assert!((-w..2 * w).contains(&x), "{}: {tex:?} column {x}", java_path(t));
                        wrapped += i32::from(!(0..w).contains(&x));
                    } else {
                        assert!((0..w).contains(&x), "{}: {tex:?} column {x}", java_path(t));
                    }
                }
            }
        }
        assert!(wrapped > 0, "nothing wraps");
    }
}
