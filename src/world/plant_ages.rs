//! v1.2 Track 8 (FOO-02): the `age` of kelp and cave vine heads (Java
//! 26.3 `GrowingPlantHeadBlock.AGE`, `AGE_25`). A head below age 25
//! random-ticks; each growth step puts a head one age older ahead of it
//! (`getGrowIntoState`, `cycle(AGE)`), so a plant stops when its tip
//! reaches 25. Shears set a tip to 25 (`ShearsItem.useOn`,
//! `getMaxAgeState`), a placed or re-exposed head takes a random age
//! below 25 (`getStateForPlacement(RandomSource)`), and kelp's bone meal
//! grows one block at the next age (`performBonemeal`).
//!
//! Age 0 keeps the original states (kelp 1960, cave vines 1944 and, with
//! berries, 1945), so saved heads load as age 0. Ages 1–25 are new states
//! from Track 8's reservation:
//!
//! | Ids | Heads |
//! |---|---|
//! | 31396..=31420 | kelp, `KELP_AGED + age - 1` |
//! | 31421..=31445 | cave vines without berries, `CAVE_AGED + age - 1` |
//! | 31446..=31470 | cave vines with berries, `CAVE_AGED + 25 + age - 1` |
//!
//! Every aged state answers as its age-0 state for its properties, item,
//! drops, light and look ([`Block::alias`]). Weeping and twisting vines
//! already keep their ages (`nether_biome_blocks::Vine`).

use super::block::Block;
use super::overworld_blocks as ob;

/// Java's `GrowingPlantHeadBlock.MAX_AGE`.
pub const MAX_AGE: u8 = 25;
pub const FIRST: u16 = 31396;
/// Kelp heads of ages 1..=25.
pub const KELP_AGED: u16 = FIRST;
/// Cave vine heads of ages 1..=25 without berries, then with berries.
pub const CAVE_AGED: u16 = KELP_AGED + MAX_AGE as u16;
pub const LAST: u16 = CAVE_AGED + 2 * MAX_AGE as u16 - 1;
const _: () = assert!(LAST == 31470);

/// The two growing plants whose heads keep an age here.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Head {
    Kelp,
    CaveVines { berries: bool },
}

impl Head {
    /// The head of this kind at `age` (clamped to 25).
    pub const fn at(self, age: u8) -> Block {
        let age = if age > MAX_AGE { MAX_AGE } else { age };
        match (self, age) {
            (Head::Kelp, 0) => ob::KELP,
            (Head::Kelp, a) => Block(KELP_AGED + a as u16 - 1),
            (Head::CaveVines { berries: false }, 0) => ob::CAVE_VINES,
            (Head::CaveVines { berries: true }, 0) => ob::CAVE_VINES_LIT,
            (Head::CaveVines { berries }, a) => Block(CAVE_AGED + berries as u16 * MAX_AGE as u16 + a as u16 - 1),
        }
    }

    /// The body (`kelp_plant`, `cave_vines_plant`) a head becomes under
    /// more of itself; cave vines keep their berries
    /// (`updateBodyAfterConvertedFromHead`).
    pub const fn body(self) -> Block {
        match self {
            Head::Kelp => ob::KELP_PLANT,
            Head::CaveVines { berries: false } => ob::CAVE_VINES_PLANT,
            Head::CaveVines { berries: true } => ob::CAVE_VINES_PLANT_LIT,
        }
    }

    /// The way the plant grows.
    pub const fn grows(self) -> glam::IVec3 {
        match self {
            Head::Kelp => glam::IVec3::Y,
            Head::CaveVines { .. } => glam::IVec3::NEG_Y,
        }
    }

    /// `growPerTickProbability`: kelp 0.14, cave vines 0.1.
    pub const fn growth_chance(self) -> f64 {
        match self {
            Head::Kelp => 0.14,
            Head::CaveVines { .. } => 0.1,
        }
    }
}

/// One of the new aged states (ages 1..=25).
pub const fn owns(id: u16) -> bool {
    id >= FIRST && id <= LAST
}

/// An aged kelp head (always holding water, as kelp does).
pub const fn is_aged_kelp(id: u16) -> bool {
    id >= KELP_AGED && id < CAVE_AGED
}

/// A kelp or cave vine head and its age; `None` for every other block
/// (bodies included).
pub const fn head(b: Block) -> Option<(Head, u8)> {
    match b.0 {
        1960 => Some((Head::Kelp, 0)),
        1944 => Some((Head::CaveVines { berries: false }, 0)),
        1945 => Some((Head::CaveVines { berries: true }, 0)),
        id if is_aged_kelp(id) => Some((Head::Kelp, (id - KELP_AGED + 1) as u8)),
        id if owns(id) => {
            let i = id - CAVE_AGED;
            Some((Head::CaveVines { berries: i >= MAX_AGE as u16 }, (i % MAX_AGE as u16 + 1) as u8))
        }
        _ => None,
    }
}

/// The age-0 state an aged head answers as (`None` for other blocks).
pub const fn original(id: u16) -> Option<Block> {
    if !owns(id) {
        return None;
    }
    match head(Block(id)) {
        Some((kind, _)) => Some(kind.at(0)),
        None => None,
    }
}

/// [`original`], or the block itself.
pub const fn plain(b: Block) -> Block {
    match original(b.0) {
        Some(o) => o,
        None => b,
    }
}

/// Any kelp: a head of any age or the body.
pub const fn is_kelp(b: Block) -> bool {
    b.0 == ob::KELP_PLANT.0 || matches!(head(b), Some((Head::Kelp, _)))
}

/// Any cave vines: a head of any age or the body, with or without berries.
pub const fn is_cave_vines(b: Block) -> bool {
    matches!(b.0, 1946 | 1947) || matches!(head(b), Some((Head::CaveVines { .. }, _)))
}

/// Cave vines with glow berries (`CaveVines.hasGlowBerries`).
pub const fn has_berries(b: Block) -> bool {
    b.0 == ob::CAVE_VINES_PLANT_LIT.0 || matches!(head(b), Some((Head::CaveVines { berries: true }, _)))
}

/// The same cave vine part with `berries` set as given (age kept); `None`
/// for other blocks.
pub const fn with_berries(b: Block, berries: bool) -> Option<Block> {
    match b.0 {
        1946 | 1947 => Some(if berries { ob::CAVE_VINES_PLANT_LIT } else { ob::CAVE_VINES_PLANT }),
        _ => match head(b) {
            Some((Head::CaveVines { .. }, age)) => Some(Head::CaveVines { berries }.at(age)),
            _ => None,
        },
    }
}

/// Java's `isRandomlyTicking`: a head below the maximum age.
pub const fn ticks(b: Block) -> bool {
    matches!(head(b), Some((_, age)) if age < MAX_AGE)
}

/// `getStateForPlacement(RandomSource)`: a head of a random age below 25
/// (`nextInt(25)`), keeping a cave vine's berries.
pub const fn placed(b: Block, roll: u64) -> Block {
    match head(b) {
        Some((kind, _)) => kind.at((roll % MAX_AGE as u64) as u8),
        None => b,
    }
}

/// `canGrowInto`: kelp into water (`Blocks.WATER`, any level), cave
/// vines into air.
fn can_grow_into(kind: Head, b: Option<Block>) -> bool {
    match kind {
        Head::Kelp => b.is_some_and(|b| b.is_water() && !super::bubble::is_column(b)),
        Head::CaveVines { .. } => b == Some(Block::AIR),
    }
}

impl super::World {
    /// `GrowingPlantHeadBlock.randomTick` for the head `kind` of `age` at
    /// `p`: below age 25, with the plant's chance, a head one age older
    /// grows into the cell ahead (`cycle(AGE)`; a new cave vine head bears
    /// berries 11% of the time), and this head becomes the body.
    pub(super) fn tick_growing_head(&mut self, p: glam::IVec3, kind: Head, age: u8) {
        if age >= MAX_AGE || !self.chance_f64(kind.growth_chance()) {
            return;
        }
        let next = p + kind.grows();
        if !can_grow_into(kind, self.get_block(next)) {
            return;
        }
        let grown = match kind {
            Head::Kelp => Head::Kelp.at(age + 1),
            Head::CaveVines { .. } => Head::CaveVines { berries: self.next_float() < 0.11 }.at(age + 1),
        };
        self.edit(next, grown, true);
        self.edit(p, kind.body(), true);
    }

    /// Bone meal on kelp or cave vines (`None` for other blocks). Cave
    /// vines without berries take them, keeping a head's age
    /// (`CaveVinesBlock`, `CaveVinesPlantBlock.performBonemeal`). Kelp's
    /// head (found from its body, `GrowingPlantBodyBlock.getHeadPos`)
    /// grows one block into the water ahead at the next age, at most 25
    /// (`GrowingPlantHeadBlock.performBonemeal`); not where there is no
    /// water ahead (`isValidBonemealTarget`).
    pub(super) fn growing_plant_bone_meal(&mut self, p: glam::IVec3, b: Block) -> Option<bool> {
        if is_cave_vines(b) {
            if has_berries(b) {
                return Some(false);
            }
            let ripe = with_berries(b, true)?;
            self.edit_flags(p, ripe, super::redstone_order::flags::UPDATE_CLIENTS);
            return Some(true);
        }
        if !is_kelp(b) {
            return None;
        }
        let mut top = p;
        while self.get_block(top).map(Block::canonical) == Some(ob::KELP_PLANT) {
            top += glam::IVec3::Y;
        }
        let Some((kind, age)) = self.get_block(top).and_then(|t| head(t.canonical())) else { return Some(false) };
        let ahead = top + kind.grows();
        if !can_grow_into(kind, self.get_block(ahead)) || !self.contains_y(ahead.y) {
            return Some(false);
        }
        self.edit(ahead, kind.at((age + 1).min(MAX_AGE)), true);
        self.edit(top, kind.body(), true);
        Some(true)
    }

    /// True with probability `p` (`nextDouble() < p`).
    fn chance_f64(&mut self, p: f64) -> bool {
        ((self.roll() >> 11) as f64 / (1u64 << 53) as f64) < p
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_age_round_trips_and_age_zero_is_the_original() {
        let kinds = [Head::Kelp, Head::CaveVines { berries: false }, Head::CaveVines { berries: true }];
        let mut seen = std::collections::HashSet::new();
        for kind in kinds {
            for age in 0..=MAX_AGE {
                let b = kind.at(age);
                assert_eq!(head(b), Some((kind, age)));
                assert!(seen.insert(b));
                if age > 0 {
                    assert!(owns(b.0));
                    assert_eq!(original(b.0), Some(kind.at(0)));
                }
            }
        }
        assert_eq!(Head::Kelp.at(0), ob::KELP);
        assert_eq!(Head::CaveVines { berries: true }.at(0), ob::CAVE_VINES_LIT);
        assert_eq!(Head::Kelp.at(200), Head::Kelp.at(MAX_AGE));
        assert_eq!((FIRST..=LAST).count(), 75);
        assert!(is_aged_kelp(Head::Kelp.at(25).0) && !is_aged_kelp(Head::CaveVines { berries: false }.at(1).0));
        assert!(!ticks(Head::Kelp.at(25)) && ticks(Head::Kelp.at(24)) && ticks(ob::KELP));
        assert!(!ticks(ob::KELP_PLANT) && is_kelp(ob::KELP_PLANT) && is_cave_vines(ob::CAVE_VINES_PLANT_LIT));
        assert_eq!(
            with_berries(Head::CaveVines { berries: false }.at(7), true),
            Some(Head::CaveVines { berries: true }.at(7))
        );
        assert_eq!(placed(Head::Kelp.at(25), 24), Head::Kelp.at(24));
        assert!(has_berries(Head::CaveVines { berries: true }.at(3)) && !has_berries(Head::Kelp.at(3)));
    }
}
