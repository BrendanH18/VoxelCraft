//! v1.14 Track 11: the atlas's run of textures for the monsters and bosses:
//! the slime, sulfur cube, silverfish, phantom, guardians, shulker and its
//! bullet, breeze, creaking, warden, wither and Ender Dragon. Each has the
//! size of its `LayerDefinition` and Java 26.4.1's path; the art is
//! `mob_skins`'.

use super::{DYE_NAMES, STRIDER_COLD_BABY, Tex};

/// The run's first texture.
pub const MONSTERS: Tex = STRIDER_COLD_BABY + 1;

// Counted from the run's start, not each from the last: a chain of every
// texture's number is deeper than the compiler follows.

pub const SLIME: Tex = MONSTERS;
/// `SulfurCubeModel`'s shell and body, then the small cube's.
pub const SULFUR_CUBE_OUTER: Tex = MONSTERS + 1;
pub const SULFUR_CUBE_INNER: Tex = MONSTERS + 2;
pub const SULFUR_CUBE_OUTER_SMALL: Tex = MONSTERS + 3;
pub const SULFUR_CUBE_INNER_SMALL: Tex = MONSTERS + 4;
pub const SILVERFISH: Tex = MONSTERS + 5;
pub const PHANTOM: Tex = MONSTERS + 6;
pub const PHANTOM_EYES: Tex = MONSTERS + 7;
pub const GUARDIAN: Tex = MONSTERS + 8;
pub const GUARDIAN_ELDER: Tex = MONSTERS + 9;
/// The undyed shulker, then the sixteen in `DyeColor` order.
pub const SHULKER: Tex = MONSTERS + 10;
pub const SHULKER_DYED: Tex = MONSTERS + 11;
/// The shulker's bullet.
pub const SHULKER_SPARK: Tex = MONSTERS + 27;
pub const BREEZE: Tex = MONSTERS + 28;
pub const BREEZE_EYES: Tex = MONSTERS + 29;
pub const BREEZE_WIND: Tex = MONSTERS + 30;
pub const CREAKING: Tex = MONSTERS + 31;
pub const CREAKING_EYES: Tex = MONSTERS + 32;
pub const WARDEN: Tex = MONSTERS + 33;
pub const WARDEN_BIOLUMINESCENT: Tex = MONSTERS + 34;
pub const WARDEN_HEART: Tex = MONSTERS + 35;
/// The two sets of pulsating spots.
pub const WARDEN_SPOTS: Tex = MONSTERS + 36;
pub const WITHER: Tex = MONSTERS + 38;
pub const WITHER_INVULNERABLE: Tex = MONSTERS + 39;
pub const WITHER_ARMOR: Tex = MONSTERS + 40;
pub const DRAGON: Tex = MONSTERS + 41;
pub const DRAGON_EYES: Tex = MONSTERS + 42;
/// The mask a dying dragon dissolves by: a texel goes when its alpha
/// passes what is left of the dragon.
pub const DRAGON_EXPLODING: Tex = MONSTERS + 43;

/// The run's last texture.
pub const MONSTERS_LAST: Tex = DRAGON_EXPLODING;

/// Whether `t` is one of the run's.
pub const fn is_monster(t: Tex) -> bool {
    t >= MONSTERS && t <= MONSTERS_LAST
}

/// The sizes of `SlimeModel`, `SilverfishModel` and `ShulkerBulletModel`
/// (64 × 32), `BreezeModel` (32 × 32, its wind 128 × 128), `WardenModel`
/// and `SulfurCubeModel`'s grown cube (128 × 128), `EnderDragonModel`
/// (256 × 256) and the rest (64 × 64).
pub(super) const fn size(t: Tex) -> [usize; 2] {
    match t {
        SLIME | SILVERFISH | SHULKER_SPARK => [64, 32],
        BREEZE | BREEZE_EYES => [32, 32],
        SULFUR_CUBE_OUTER | SULFUR_CUBE_INNER | BREEZE_WIND => [128, 128],
        t if t >= WARDEN && t < WITHER => [128, 128],
        t if t >= DRAGON => [256, 256],
        _ => [64, 64],
    }
}

/// Java's path of each.
pub(super) fn path(t: Tex) -> String {
    match t {
        SLIME => "slime/slime",
        SULFUR_CUBE_OUTER => "sulfur_cube/sulfur_cube_outer",
        SULFUR_CUBE_INNER => "sulfur_cube/sulfur_cube_inner",
        SULFUR_CUBE_OUTER_SMALL => "sulfur_cube/sulfur_cube_outer_small",
        SULFUR_CUBE_INNER_SMALL => "sulfur_cube/sulfur_cube_inner_small",
        SILVERFISH => "silverfish/silverfish",
        PHANTOM => "phantom/phantom",
        PHANTOM_EYES => "phantom/phantom_eyes",
        GUARDIAN => "guardian/guardian",
        GUARDIAN_ELDER => "guardian/guardian_elder",
        SHULKER => "shulker/shulker",
        t if (SHULKER_DYED..SHULKER_SPARK).contains(&t) => {
            return format!("shulker/shulker_{}", DYE_NAMES[usize::from(t - SHULKER_DYED)]);
        }
        SHULKER_SPARK => "shulker/spark",
        BREEZE => "breeze/breeze",
        BREEZE_EYES => "breeze/breeze_eyes",
        BREEZE_WIND => "breeze/breeze_wind",
        CREAKING => "creaking/creaking",
        CREAKING_EYES => "creaking/creaking_eyes",
        WARDEN => "warden/warden",
        WARDEN_BIOLUMINESCENT => "warden/warden_bioluminescent_layer",
        WARDEN_HEART => "warden/warden_heart",
        t if t == WARDEN_SPOTS => "warden/warden_pulsating_spots_1",
        t if t == WARDEN_SPOTS + 1 => "warden/warden_pulsating_spots_2",
        WITHER => "wither/wither",
        WITHER_INVULNERABLE => "wither/wither_invulnerable",
        WITHER_ARMOR => "wither/wither_armor",
        DRAGON => "enderdragon/dragon",
        DRAGON_EYES => "enderdragon/dragon_eyes",
        DRAGON_EXPLODING => "enderdragon/dragon_exploding",
        _ => unreachable!("unknown texture {t}"),
    }
    .into()
}

#[cfg(test)]
mod tests {
    use super::super::{java_path, size};
    use super::*;

    /// The run's names and sizes are the 26.4.1 client's
    /// (`tests/fixtures/java/26.4/monster_boss_sheets.txt`: names, widths
    /// and heights read from the archive, no pixels).
    #[test]
    fn monster_and_boss_sheets_match_the_archive_metadata() {
        let mut ours = (MONSTERS..=MONSTERS_LAST)
            .map(|t| {
                let [w, h] = size(t);
                format!("{} {w} {h}", java_path(t))
            })
            .collect::<Vec<_>>();
        ours.sort();
        let metadata = include_str!("../../../../tests/fixtures/java/26.4/monster_boss_sheets.txt");
        assert_eq!(ours, metadata.lines().collect::<Vec<_>>());
    }
}
