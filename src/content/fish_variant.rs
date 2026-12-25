//! v1.14 Track 13: what Java 26.4's salmon and tropical fish look like
//! beyond their kind (`Salmon.Variant`, `TropicalFish.Variant`).
//!
//! A salmon is small, medium or large: its box and model are half, once or
//! one and a half times the size. A tropical fish has one of twelve
//! patterns, six on each of its two bodies (`TropicalFish.Base`), a body
//! colour and a pattern colour, any of the sixteen dyes.
//!
//! `finalizeSpawn` picks them for natural spawns, spawn eggs, `/summon` and
//! fresh buckets: salmon by weight (small 30, medium 50, large 15), and
//! tropical fish one of [`Tropical::COMMON`] nine times in ten, which the
//! rest of its group shares (`TropicalFishGroupData`), or a pattern and two
//! colours of its own.
//!
//! Fish saved before this track only have the old `variant` number.
//! [`Tropical::from_old`] gives each of its twelve looks one common variety
//! and an old salmon is medium (`Salmon.Variant.DEFAULT`).

use crate::color::DyeColor;

/// `Axolotl.Variant` in its saved numeric order.
pub(crate) const AXOLOTL_VARIANTS: [&str; 5] = ["lucy", "wild", "gold", "cyan", "blue"];

/// `Salmon.Variant`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum SalmonSize {
    Small = 0,
    #[default]
    Medium = 1,
    Large = 2,
}

impl SalmonSize {
    pub const ALL: [Self; 3] = [Self::Small, Self::Medium, Self::Large];
    /// `Salmon.finalizeSpawn`'s weights, in [`Self::ALL`]'s order.
    const WEIGHTS: [u32; 3] = [30, 50, 15];

    pub fn name(self) -> &'static str {
        ["small", "medium", "large"][self as usize]
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|v| v.name() == name)
    }

    /// `boundingBoxScale`, the model's scale too (`SalmonRenderer`'s three
    /// models).
    pub fn scale(self) -> f32 {
        [0.5, 1.0, 1.5][self as usize]
    }

    /// `Salmon.finalizeSpawn`'s `WeightedList`, from a roll in
    /// `0..`[`Self::TOTAL`].
    pub fn weighted(mut roll: u32) -> Self {
        for (size, weight) in Self::ALL.into_iter().zip(Self::WEIGHTS) {
            if roll < weight {
                return size;
            }
            roll -= weight;
        }
        Self::Large
    }

    pub const TOTAL: u32 = Self::WEIGHTS[0] + Self::WEIGHTS[1] + Self::WEIGHTS[2];
}

/// `TropicalFish.Pattern`, in Java's order: six on the small body
/// (`tropical_a`), then six on the large one (`tropical_b`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Pattern {
    #[default]
    Kob,
    Sunstreak,
    Snooper,
    Dasher,
    Brinely,
    Spotty,
    Flopper,
    Stripey,
    Glitter,
    Blockfish,
    Betty,
    Clayfish,
}

impl Pattern {
    pub const ALL: [Self; 12] = [
        Self::Kob,
        Self::Sunstreak,
        Self::Snooper,
        Self::Dasher,
        Self::Brinely,
        Self::Spotty,
        Self::Flopper,
        Self::Stripey,
        Self::Glitter,
        Self::Blockfish,
        Self::Betty,
        Self::Clayfish,
    ];

    pub fn name(self) -> &'static str {
        [
            "kob",
            "sunstreak",
            "snooper",
            "dasher",
            "brinely",
            "spotty",
            "flopper",
            "stripey",
            "glitter",
            "blockfish",
            "betty",
            "clayfish",
        ][self as usize]
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|v| v.name() == name)
    }

    /// `TropicalFish.Base.LARGE`.
    pub fn large(self) -> bool {
        self as u8 >= 6
    }

    /// Its place among its body's six patterns (`tropical_a_pattern_1` is 0).
    pub fn index(self) -> u8 {
        self as u8 % 6
    }

    /// `Pattern.getPackedId`: the body in the low byte, the place above it.
    fn packed_id(self) -> u32 {
        u32::from(self.large()) | u32::from(self.index()) << 8
    }

    /// `Pattern.byId`, `KOB` for an id that names none.
    fn by_packed_id(id: u32) -> Self {
        Self::ALL.into_iter().find(|v| v.packed_id() == id).unwrap_or_default()
    }
}

/// `TropicalFish.Variant`. The default (`DEFAULT_VARIANT`) is a white kob.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tropical {
    pub pattern: Pattern,
    pub base: DyeColor,
    pub pattern_color: DyeColor,
}

const fn fish(pattern: Pattern, base: DyeColor, pattern_color: DyeColor) -> Tropical {
    Tropical { pattern, base, pattern_color }
}

impl Tropical {
    /// `TropicalFish.COMMON_VARIANTS`.
    pub const COMMON: [Self; 22] = {
        use DyeColor::*;
        [
            fish(Pattern::Stripey, Orange, Gray),
            fish(Pattern::Flopper, Gray, Gray),
            fish(Pattern::Flopper, Gray, Blue),
            fish(Pattern::Clayfish, White, Gray),
            fish(Pattern::Sunstreak, Blue, Gray),
            fish(Pattern::Kob, Orange, White),
            fish(Pattern::Spotty, Pink, LightBlue),
            fish(Pattern::Blockfish, Purple, Yellow),
            fish(Pattern::Clayfish, White, Red),
            fish(Pattern::Spotty, White, Yellow),
            fish(Pattern::Glitter, White, Gray),
            fish(Pattern::Clayfish, White, Orange),
            fish(Pattern::Dasher, Cyan, Pink),
            fish(Pattern::Brinely, Lime, LightBlue),
            fish(Pattern::Betty, Red, White),
            fish(Pattern::Snooper, Gray, Red),
            fish(Pattern::Blockfish, Red, White),
            fish(Pattern::Flopper, White, Yellow),
            fish(Pattern::Kob, Red, White),
            fish(Pattern::Sunstreak, Gray, White),
            fish(Pattern::Dasher, Cyan, Yellow),
            fish(Pattern::Flopper, Yellow, Yellow),
        ]
    };

    /// `entity.minecraft.tropical_fish.predefined.*`, [`Self::COMMON`]'s
    /// names in its order.
    const NAMES: [&str; 22] = [
        "Anemone",
        "Black Tang",
        "Blue Tang",
        "Butterflyfish",
        "Cichlid",
        "Clownfish",
        "Cotton Candy Betta",
        "Dottyback",
        "Emperor Red Snapper",
        "Goatfish",
        "Moorish Idol",
        "Ornate Butterflyfish",
        "Parrotfish",
        "Queen Angelfish",
        "Red Cichlid",
        "Red Lipped Blenny",
        "Red Snapper",
        "Threadfin",
        "Tomato Clownfish",
        "Triggerfish",
        "Yellowtail Parrotfish",
        "Yellow Tang",
    ];

    /// What its bucket's tooltip says (`Pattern.addToTooltip`): a common
    /// fish's own name, or the pattern and under it the colours.
    pub fn describe(self) -> Vec<String> {
        if let Some(i) = Self::COMMON.iter().position(|v| *v == self) {
            return vec![Self::NAMES[i].to_owned()];
        }
        let title = |s: &str| {
            let word = |w: &str| w[..1].to_uppercase() + &w[1..];
            s.split(' ').map(word).collect::<Vec<_>>().join(" ")
        };
        let mut colours = title(self.base.adjective());
        if self.base != self.pattern_color {
            colours = format!("{colours}, {}", title(self.pattern_color.adjective()));
        }
        vec![title(self.pattern.name()), colours]
    }

    /// The variety a tropical fish saved with only the old colour number is.
    pub fn from_old(variant: u8) -> Self {
        Self::COMMON[usize::from(variant) % Self::COMMON.len()]
    }

    /// Java's packed variant (`packVariant`), which `/data` and `/summon`
    /// read as the `Variant` integer.
    pub fn packed(self) -> i32 {
        (self.pattern.packed_id() | (self.base as u32) << 16 | (self.pattern_color as u32) << 24) as i32
    }

    /// Java's `Variant(int)`: an id past the dyes is white, a pattern that
    /// doesn't exist is a kob.
    pub fn from_packed(v: i32) -> Self {
        let v = v as u32;
        let dye = |v: u32| DyeColor::ALL.get((v & 0xFF) as usize).copied().unwrap_or_default();
        Self { pattern: Pattern::by_packed_id(v & 0xFFFF), base: dye(v >> 16), pattern_color: dye(v >> 24) }
    }

    /// The variant in twelve bits, for filled buckets and LAN: the pattern,
    /// the body colour and the pattern colour, four bits each.
    pub fn code(self) -> u16 {
        (self.pattern as u16) << 8 | (self.base as u16) << 4 | self.pattern_color as u16
    }

    pub fn from_code(code: u16) -> Option<Self> {
        let dye = |v: u16| DyeColor::ALL[usize::from(v & 15)];
        let pattern = *Pattern::ALL.get(usize::from(code >> 8))?;
        Some(Self { pattern, base: dye(code >> 4), pattern_color: dye(code) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `TropicalFish.Pattern`'s `base.id | index << 8` and `packVariant`.
    #[test]
    fn packed_variants_are_java_s() {
        let v = fish(Pattern::Clayfish, DyeColor::White, DyeColor::Orange);
        assert_eq!(v.packed(), 1 | 5 << 8 | 1 << 24);
        assert_eq!(fish(Pattern::Kob, DyeColor::White, DyeColor::White).packed(), 0);
        assert_eq!(fish(Pattern::Spotty, DyeColor::Pink, DyeColor::LightBlue).packed(), 5 << 8 | 6 << 16 | 3 << 24);
        assert_eq!(Tropical::from_packed(9 | 40 << 16), Tropical::default(), "nothing there: a white kob");
        for pattern in Pattern::ALL {
            assert_eq!(Pattern::from_name(pattern.name()), Some(pattern));
            for base in DyeColor::ALL {
                for pattern_color in DyeColor::ALL {
                    let v = Tropical { pattern, base, pattern_color };
                    assert_eq!(Tropical::from_packed(v.packed()), v);
                    assert_eq!(Tropical::from_code(v.code()), Some(v));
                }
            }
        }
        assert_eq!(Tropical::from_code(12 << 8), None);
        assert_eq!(Tropical::from_code(u16::MAX), None);
    }

    /// `Salmon.finalizeSpawn`: small 30, medium 50, large 15.
    #[test]
    fn salmon_sizes_come_by_java_s_weights() {
        let mut counts = [0; 3];
        for roll in 0..SalmonSize::TOTAL {
            counts[SalmonSize::weighted(roll) as usize] += 1;
        }
        assert_eq!(counts, [30, 50, 15]);
        assert_eq!(SalmonSize::ALL.map(SalmonSize::scale), [0.5, 1.0, 1.5]);
        assert_eq!(SalmonSize::from_name("large"), Some(SalmonSize::Large));
        assert_eq!(SalmonSize::from_name("huge"), None);
    }
}
