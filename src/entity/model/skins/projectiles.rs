//! v1.14, after its tracks: the textures of the projectiles Java draws from
//! a sheet of their own, one run after the water mobs' ([`super::water`]).
//! The art, and what draws with it, is in `mob_skins`' `projectiles`. (The
//! wither's skulls and the shulkers' bullets have theirs in the monsters'
//! run.)

use super::Tex;

/// The first texture of this run, spelled out as the water mobs' is.
pub const FIRST: Tex = 536;
const _: () = assert!(FIRST == super::water::LAST + 1);
/// The dragon's fireball, one picture that faces the camera.
pub const DRAGON_FIREBALL: Tex = FIRST;
/// `WindChargeModel`'s sheet, a player's and a breeze's alike.
pub const WIND_CHARGE: Tex = DRAGON_FIREBALL + 1;
/// The last texture of this run.
pub const LAST: Tex = WIND_CHARGE;

/// Whether `t` is one of this run's.
pub const fn has(t: Tex) -> bool {
    t >= FIRST && t <= LAST
}

pub const fn size_of(t: Tex) -> [usize; 2] {
    if t == DRAGON_FIREBALL { [16, 16] } else { [64, 32] }
}

/// Java's path of each, under `textures/entity/`.
pub fn path_of(t: Tex) -> String {
    if t == DRAGON_FIREBALL { "enderdragon/dragon_fireball" } else { "projectiles/wind_charge" }.into()
}

#[cfg(test)]
mod tests {
    use super::super::*;
    use super::*;

    /// Java 26.4.1's file names and sizes
    /// (`tests/fixtures/java/26.4.1/projectile_sheets.txt`).
    #[test]
    fn projectile_sheets_match_the_archive_metadata() {
        let ours: Vec<_> = (FIRST..=LAST)
            .map(|t| {
                let [w, h] = size(t);
                format!("{} {w} {h}", java_path(t))
            })
            .collect();
        let metadata = include_str!("../../../../tests/fixtures/java/26.4.1/projectile_sheets.txt");
        assert_eq!(ours, metadata.lines().collect::<Vec<_>>());
    }
}
