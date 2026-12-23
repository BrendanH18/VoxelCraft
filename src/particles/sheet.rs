//! v1.14 Track 8: where the newer particles' sprites sit in the sprite
//! array. A layer there is 32 pixels across; the older sprites fill one
//! each, and these share the layers they leave free, in cells of Java's
//! own sprite sizes. The art is `render::particle_sheet`'s.

/// A particle type's sprites (Java's `particles/<id>.json` list), in the
/// order they are drawn as the particle ages.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Set {
    /// `generic_7` to `generic_0`: a round puff shrinking to a speck.
    Generic,
    /// `glow`.
    Glow,
    /// `firefly`.
    Firefly,
    /// `damage`.
    Damage,
    /// `drip_hang`, `drip_fall` and `drip_land`.
    Drip,
    /// `copper_fire_flame`.
    CopperFlame,
    /// `vault_connection`.
    Vault,
    /// `trial_spawner_detection_0` to `_4`, then the ominous five.
    Detection,
    OminousDetection,
    /// `infested`.
    Infested,
    /// `raid_omen` and `trial_omen`.
    RaidOmen,
    TrialOmen,
    /// `spell_7` to `spell_0`.
    Spell,
    /// `splash_0` to `splash_3`.
    Splash,
    /// `big_smoke_0` to `big_smoke_11`; a campfire's puff keeps one.
    BigSmoke,
    /// `sculk_charge_0` to `_6`.
    SculkCharge,
    /// `ominous_spawning`.
    OminousSpawning,
    /// `sculk_charge_pop_0` to `_3`.
    SculkChargePop,
    /// `bubble_pop_0` to `_4`.
    BubblePop,
    /// `shriek`.
    Shriek,
    /// `vibration`.
    Vibration,
    /// `sonic_boom_0` to `_15`, in eight steps.
    SonicBoom,
    /// `flash`: a rocket's glow as it bursts.
    Flash,
    /// `spark_7` to `spark_0` (a rocket's) and `glitter_7` to `glitter_0`
    /// (an end rod's): a star going out.
    Spark,
    /// `nautilus`.
    Nautilus,
    /// `bubble_white`.
    WhiteBubble,
    /// `noxious_gas_0` to `_7`, in four steps.
    NoxiousGas,
    /// `geyser_plume` and `geyser_base` (its poof's too), in four each.
    GeyserPlume,
    GeyserBase,
}

/// Pixels across a layer of the sprite array.
pub const LAYER_SIZE: usize = 32;
/// The sheet's own layers, in the order the sets fill them.
pub const LAYERS: usize = 24;

/// Which layer of the sprite array sheet layer `i` is: the eight after the
/// last older sprite, then the ones the falling leaves leave free.
pub const fn array_layer(i: usize) -> usize {
    match i {
        0..=7 => 248 + i,
        8..=11 => 172 + i - 8,
        12..=15 => 188 + i - 12,
        16..=19 => 204 + i - 16,
        _ => 220 + i - 20,
    }
}

impl Set {
    pub const ALL: [Set; 29] = [
        Set::Generic,
        Set::Glow,
        Set::Firefly,
        Set::Damage,
        Set::Drip,
        Set::CopperFlame,
        Set::Vault,
        Set::Detection,
        Set::OminousDetection,
        Set::Infested,
        Set::RaidOmen,
        Set::TrialOmen,
        Set::Spell,
        Set::Splash,
        Set::BigSmoke,
        Set::SculkCharge,
        Set::OminousSpawning,
        Set::SculkChargePop,
        Set::BubblePop,
        Set::Shriek,
        Set::Vibration,
        Set::SonicBoom,
        Set::Flash,
        Set::Spark,
        Set::Nautilus,
        Set::WhiteBubble,
        Set::NoxiousGas,
        Set::GeyserPlume,
        Set::GeyserBase,
    ];

    /// The set's first sheet layer, its first cell there, its sprites and
    /// their size in pixels.
    const fn place(self) -> (usize, usize, usize, usize) {
        match self {
            Set::Generic => (0, 0, 8, 8),
            Set::Glow => (0, 8, 1, 8),
            Set::Firefly => (0, 9, 1, 8),
            Set::Damage => (0, 10, 1, 8),
            Set::Drip => (0, 11, 3, 8),
            Set::CopperFlame => (0, 14, 1, 8),
            Set::Vault => (0, 15, 1, 8),
            Set::Detection => (1, 0, 5, 8),
            Set::OminousDetection => (1, 5, 5, 8),
            Set::Infested => (1, 10, 1, 8),
            Set::RaidOmen => (1, 11, 1, 8),
            Set::TrialOmen => (1, 12, 1, 8),
            Set::Nautilus => (1, 13, 1, 8),
            Set::Spell => (2, 0, 8, 8),
            Set::Splash => (2, 8, 4, 8),
            Set::BigSmoke => (3, 0, 12, 16),
            Set::SculkCharge => (6, 0, 7, 16),
            Set::OminousSpawning => (7, 3, 1, 16),
            Set::SculkChargePop => (8, 0, 4, 16),
            Set::BubblePop => (9, 0, 5, 16),
            Set::Shriek => (10, 1, 1, 16),
            Set::Vibration => (10, 2, 1, 16),
            Set::Flash => (11, 0, 1, 32),
            Set::SonicBoom => (12, 0, 8, 32),
            Set::Spark => (20, 0, 8, 8),
            Set::WhiteBubble => (2, 12, 1, 8),
            Set::NoxiousGas => (21, 0, 4, 16),
            Set::GeyserPlume => (22, 0, 4, 16),
            Set::GeyserBase => (23, 0, 4, 16),
        }
    }

    pub const fn frames(self) -> usize {
        self.place().2
    }

    /// Pixels across one sprite.
    pub const fn size(self) -> usize {
        self.place().3
    }

    /// Sprite `n`'s layer of the sprite array and its top left pixel there.
    pub const fn cell(self, n: usize) -> (usize, usize, usize) {
        let (layer, first, frames, size) = self.place();
        let across = LAYER_SIZE / size;
        let at = first + if n < frames { n } else { frames - 1 };
        let each = across * across;
        (array_layer(layer + at / each), at % each % across * size, at % each / across * size)
    }

    /// `ParticleSet.get(age, lifetime)` (`setSpriteFromAge`): the sprite at
    /// `t` of its life.
    pub fn at(self, t: f32) -> usize {
        (t * (self.frames() - 1) as f32) as usize
    }

    /// Sprite `n`'s layer and UV rectangle, a hair inside the cell so its
    /// edge never takes a neighbour's pixel.
    pub fn uv(self, n: usize) -> (u16, [f32; 4]) {
        let (layer, x, y) = self.cell(n);
        let (size, edge) = (self.size() as f32, 0.01);
        let at = |v: f32| v / LAYER_SIZE as f32;
        let (x, y) = (x as f32, y as f32);
        (layer as u16, [at(x + edge), at(y + edge), at(x + size - edge), at(y + size - edge)])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// No two sprites share a pixel, and none lies on a layer an older
    /// sprite uses.
    #[test]
    fn sprites_never_overlap() {
        let mut taken = std::collections::HashSet::new();
        for set in Set::ALL {
            for n in 0..set.frames() {
                let (layer, x, y) = set.cell(n);
                assert!(x + set.size() <= LAYER_SIZE && y + set.size() <= LAYER_SIZE, "{set:?} {n}");
                assert!((0..LAYERS).any(|i| array_layer(i) == layer), "{set:?} {n}: layer {layer}");
                for py in (y..y + set.size()).step_by(8) {
                    for px in (x..x + set.size()).step_by(8) {
                        assert!(taken.insert((layer, px, py)), "{set:?} {n} overlaps at {layer} {px} {py}");
                    }
                }
            }
        }
        // The falling leaves' free slots, and the layers after the last
        // older sprite.
        for i in 0..LAYERS {
            let layer = array_layer(i);
            assert!(layer >= 248 || (160..224).contains(&layer), "{layer}");
            assert!(layer < 256);
        }
    }

    #[test]
    fn age_picks_the_sprite_as_java_does() {
        assert_eq!(Set::Generic.at(0.0), 0);
        assert_eq!(Set::Generic.at(1.0), 7);
        assert_eq!(Set::Generic.at(0.5), 3);
        assert_eq!(Set::Glow.at(0.9), 0);
    }
}
