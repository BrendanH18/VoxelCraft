//! Rules for the v0.6 Overworld plants: what holds them up, how they grow
//! on random ticks and with bone meal, what they drop and what a player
//! picks from them (Java's cave vines, kelp, sweet berries, cocoa, bamboo,
//! amethyst buds, coral and double plants).

use glam::IVec3;

use super::World;
use super::block::{Block, Facing};
use super::overworld_blocks as ob;
use crate::inventory::Stack;
use crate::item::Item;

/// A live coral plant or fan, with or without water.
pub(super) fn live_coral_plant(b: Block) -> bool {
    matches!(ob::coral_of(b.canonical()), Some((1 | 2, _, false)))
        || matches!(super::utilities::wall_fan_of(b), Some((_, false, _, _)))
}

/// A bamboo shoot or stalk of either age.
fn is_bamboo(b: Block) -> bool {
    matches!(ob::thick_bamboo(b.canonical()).0, 2022..=2025)
}

impl World {
    /// Re-checks the plants around a changed cell: hanging plants need what
    /// they hang from, wall plants their wall, double plants both halves.
    /// Kelp and cave vines turn into their stem form under more of
    /// themselves and back into a head at the end of the run.
    pub(super) fn update_overworld_plants(&mut self, p: IVec3) {
        // Waterlogged plants follow their dry originals' rules; `edit` keeps
        // their water through these changes and leaves it when they go.
        for q in [p, p - IVec3::Y, p + IVec3::Y, p + IVec3::X, p - IVec3::X, p + IVec3::Z, p - IVec3::Z] {
            let Some(b) = self.get_block(q).map(Block::canonical) else { continue };
            // v1.2 Track 8: vines follow `VineBlock.updateShape`
            // (`World::update_vines`); aged kelp and cave vine heads the
            // rules of their age-0 states.
            if super::vines::is_vine(b) {
                continue;
            }
            let b = super::plant_ages::plain(b);
            let b = if super::utilities::dripleaf_of(b).is_some() { ob::BIG_DRIPLEAF } else { b };
            // A turned stem or small dripleaf by the north one's (R6c).
            let b = super::model_states::dripleaf_original(b).unwrap_or(b);
            // A thin bamboo stalk lives by the thick one's rules.
            let b = ob::thick_bamboo(b);
            if !(ob::FIRST..=ob::LAST).contains(&b.0)
                && !super::biome_plants::owns(b.0)
                && ob::propagule_age(b).is_none()
                && ob::bud_facing(b).is_none()
                && super::gen5_blocks::spike_of(b).is_none()
                && super::gen5_blocks::shelf_of(b).is_none()
                && super::ice_blocks::icicle_of(b).is_none()
                && super::ice_blocks::crystal_of(b).is_none()
            {
                continue;
            }
            // v1.9 Track 2: `AbstractCrystalClusterBlock.updateShape`: an ice
            // crystal whose support goes breaks (with its drops).
            if let Some(false) = super::ice_blocks::crystal_of(b).and_then(|(dir, _)| {
                let behind = self.get_block(q - super::ice_blocks::DIRECTIONS[dir as usize])?;
                super::ice_blocks::crystal_supported(b, behind.canonical())
            }) {
                self.edit(q, Block::AIR, true);
                self.spill_block(q, b);
                self.post_destroyed(q, b);
                // v1.10 Track 5 (UX-02): `destroyBlock`'s level event 2001.
                self.destroy_effects(q, b);
                continue;
            }
            // Ceiling plants: the whole run below drops when unsupported.
            if let Some(false) = self
                .get_block(q + IVec3::Y)
                .and_then(|above| ob::hangs_from(b, super::plant_ages::plain(above.canonical())))
            {
                // Stalactites fall instead (`PointedDripstoneBlock.tick`).
                // v0.16 Track D: sulfur spikes are `SpeleothemBlock`s too.
                if matches!(ob::dripstone_of(b), Some((true, _)))
                    || matches!(super::gen5_blocks::spike_of(b), Some((true, _, _)))
                    || super::ice_blocks::icicle_of(b).is_some_and(|i| i.down)
                {
                    self.drop_stalactite(q);
                    continue;
                }
                let mut at = q;
                while let Some(h) = self
                    .get_block(at)
                    .map(|h| super::plant_ages::plain(h.canonical()))
                    .filter(|h| ob::hangs_from(*h, Block::STONE).is_some())
                {
                    self.edit(at, Block::AIR, true);
                    self.spill_block(at, h);
                    self.post_destroyed(at, h);
                    // v1.10 Track 5 (UX-02): `destroyBlock`'s level event 2001.
                    self.destroy_effects(at, h);
                    at -= IVec3::Y;
                }
                continue;
            }
            if let Some(wall) = ob::wall_of(b)
                && let Some(false) = self.get_block(q + wall.offset()).and_then(|w| ob::wall_ok(b, w.canonical()))
            {
                self.edit(q, Block::AIR, true);
                self.spill_block(q, b);
                self.post_destroyed(q, b);
                // v1.10 Track 5 (UX-02): `destroyBlock`'s level event 2001.
                self.destroy_effects(q, b);
                continue;
            }
            if let Some((lower, upper)) = ob::double_of(b) {
                let other = if upper { q - IVec3::Y } else { q + IVec3::Y };
                let partner = Block(if upper { lower.0 } else { lower.0 + 1 });
                if self.get_block(other).is_some_and(|o| o.canonical() != partner) {
                    self.edit(q, Block::AIR, true);
                    // v1.0 R15b (AUT-01b): `updateOrDestroy`'s `block_destroy`.
                    self.post_destroyed(q, b);
                    // v1.10 Track 5 (UX-02): `destroyBlock`'s level event 2001.
                    self.destroy_effects(q, b);
                    // Tall grass and large fern loot needs both halves
                    // (`location_check`), so an orphaned lower half drops nothing.
                    if !upper && !matches!(b, ob::LARGE_FERN | ob::DOUBLE_TALL_GRASS) {
                        self.spill_block(q, b);
                    }
                }
                continue;
            }
            if matches!(b, ob::SMALL_DRIPLEAF_TOP | ob::TALL_SEAGRASS_TOP)
                && self.get_block(q - IVec3::Y).is_some_and(|below| !b.can_stay_on(below))
            {
                self.edit(q, Block::AIR, true);
                continue;
            }
            // `DoublePlantBlock.updateShape` (R6c): a small dripleaf's lower
            // half goes with its upper one. Its loot needs shears, so the
            // orphan drops nothing.
            if b == ob::SMALL_DRIPLEAF
                && self
                    .get_block(q + IVec3::Y)
                    .is_some_and(|above| !matches!(super::model_states::small_dripleaf_of(above), Some((_, true, _))))
            {
                self.edit(q, Block::AIR, true);
                self.post_destroyed(q, b);
                // v1.10 Track 5 (UX-02): `destroyBlock`'s level event 2001.
                self.destroy_effects(q, b);
                continue;
            }
            self.fix_stem(q, b);
        }
    }

    /// Kelp, cave vines, pale hanging moss and big dripleaf are a head with
    /// stem parts behind it.
    fn fix_stem(&mut self, q: IVec3, b: Block) {
        if b == ob::BIG_DRIPLEAF || b == ob::BIG_DRIPLEAF_STEM {
            self.fix_dripleaf(q);
            return;
        }
        // v1.2 Track 8: kelp and cave vines keep their heads' ages. A head
        // with more of its plant ahead becomes the body
        // (`GrowingPlantHeadBlock.updateShape`, cave vines keeping their
        // berries); a body with none ahead becomes a head of a random age
        // below 25 (`GrowingPlantBodyBlock.updateShape`'s
        // `getStateForPlacement(RandomSource)`).
        let kelp = super::plant_ages::is_kelp(b);
        if kelp || super::plant_ages::is_cave_vines(b) {
            use super::plant_ages::{Head, MAX_AGE, head, is_cave_vines, is_kelp};
            let Some(raw) = self.get_block(q).map(Block::canonical) else { return };
            let (same, grows): (fn(Block) -> bool, IVec3) =
                if kelp { (is_kelp, IVec3::Y) } else { (is_cave_vines, IVec3::NEG_Y) };
            let continues = self.get_block(q + grows).map(Block::canonical).is_some_and(same);
            match head(raw) {
                Some((kind, _)) if continues => {
                    self.edit(q, kind.body(), true);
                }
                None if !continues => {
                    let kind = if kelp {
                        Head::Kelp
                    } else {
                        Head::CaveVines { berries: super::plant_ages::has_berries(raw) }
                    };
                    let age = (self.roll() % u64::from(MAX_AGE)) as u8;
                    self.edit(q, kind.at(age), true);
                }
                _ => {}
            }
            return;
        }
        let (head, stem, grows) = match b {
            ob::PALE_HANGING_MOSS_TIP | ob::PALE_HANGING_MOSS => {
                (ob::PALE_HANGING_MOSS_TIP, ob::PALE_HANGING_MOSS, IVec3::NEG_Y)
            }
            _ => return,
        };
        let continues = self.get_block(q + grows).map(Block::canonical).is_some_and(|n| n == head || n == stem);
        let want = if continues { stem } else { head };
        if want != b {
            self.edit(q, want, true);
        }
    }

    /// v1.0 second gap round R6c: a big dripleaf with more dripleaf above
    /// becomes a stem with its facing and water
    /// (`BigDripleafBlock.updateShape`'s `withPropertiesOf`), and a stem
    /// with neither a stem nor a leaf above breaks with every stem below it
    /// (`BigDripleafStemBlock.canSurvive`, its tick's `destroyBlock`; each
    /// drops a big dripleaf unless blown up).
    fn fix_dripleaf(&mut self, q: IVec3) {
        use super::model_states::{dripleaf_stem, stem_of};
        use super::utilities::dripleaf_of;
        let Some(raw) = self.get_block(q) else { return };
        let Some(above) = self.get_block(q + IVec3::Y) else { return };
        let continues = dripleaf_of(above).is_some() || stem_of(above).is_some();
        if let Some((facing, _, wet)) = dripleaf_of(raw) {
            if continues {
                self.edit(q, dripleaf_stem(facing, wet), true);
            }
            return;
        }
        if continues {
            return;
        }
        let mut at = q;
        while let Some(stem) = self.get_block(at).filter(|b| stem_of(*b).is_some()) {
            self.edit(at, Block::AIR, true);
            self.spill_block(at, stem);
            self.post_destroyed(at, stem);
            // v1.10 Track 5 (UX-02): `destroyBlock`'s level event 2001.
            self.destroy_effects(at, stem);
            at -= IVec3::Y;
        }
    }

    /// `CoralPlantBlock.tryScheduleDieTick` (plants and fans): a live coral
    /// at `p` that holds no water and touches none dies 60-99 ticks later
    /// unless water reaches it first. Called when such a coral is written
    /// and when a neighbour's water goes.
    pub(super) fn schedule_coral_death(&mut self, p: IVec3) {
        if self.get_block(p).is_some_and(|b| live_coral_plant(b) && !self.coral_has_water(p, b)) {
            let delay = 60 + self.roll() % 40;
            self.schedule_redstone(p, delay, 0);
        }
    }

    /// `CoralPlantBlock.scanForWater`: its own water or water on any side.
    fn coral_has_water(&self, p: IVec3, b: Block) -> bool {
        b.is_waterlogged()
            || [IVec3::X, IVec3::NEG_X, IVec3::Y, IVec3::NEG_Y, IVec3::Z, IVec3::NEG_Z]
                .iter()
                .any(|&d| self.get_block(p + d).is_some_and(Block::holds_water))
    }

    /// `CoralPlantBlock.tick`: still without water, it becomes the dry dead coral.
    pub(super) fn coral_death_tick(&mut self, p: IVec3, b: Block) {
        if !self.coral_has_water(p, b) && self.wall_fan_death(p, b) {
            return;
        }
        if !self.coral_has_water(p, b)
            && let Some((kind, colour, false)) = ob::coral_of(b.canonical())
        {
            self.edit(p, ob::coral(kind, colour, true), true);
        }
    }

    /// Random-tick growth for this module's plants. Returns whether `b`
    /// belongs here.
    pub(super) fn tick_overworld_flora(&mut self, p: IVec3, b: Block) -> bool {
        // v1.2 Track 8: kelp and cave vine heads of every age.
        if let Some((kind, age)) = super::plant_ages::head(b.canonical()) {
            self.tick_growing_head(p, kind, age);
            return true;
        }
        let b = ob::thick_bamboo(b.canonical());
        match b.0 {
            2160..=2163 => {
                self.edit(p, ob::hanging_propagule(ob::propagule_age(b).unwrap() + 1), true);
            }
            // Sweet berry bushes age 20% of ticks in light 9 or more in the cell above.
            2058..=2060 => {
                if self.roll().is_multiple_of(5) && self.lit_enough(p + IVec3::Y) {
                    let grown = ob::berry_bush(ob::berry_age(b).unwrap() + 1);
                    self.edit(p, grown, true);
                    // v1.0 Track 9: `SweetBerryBushBlock.randomTick`.
                    self.emit_block_event(
                        p,
                        crate::world::vibration::GameEvent::BlockChange,
                        crate::world::vibration::EventSource::NONE,
                        Some(grown),
                    );
                }
            }
            // Cocoa ripens one tick in five.
            2062..=2069 => {
                if self.one_in(5) {
                    let (age, wall) = ob::cocoa_of(b).unwrap();
                    self.edit(p, ob::cocoa(age + 1, wall), true);
                }
            }
            // Bamboo shoots and stalks grow up one in three ticks, to 12-16 tall.
            2022..=2025 => {
                if self.one_in(3) && self.get_block(p + IVec3::Y) == Some(Block::AIR) && self.lit_enough(p + IVec3::Y) {
                    let height =
                        (0..16).take_while(|&d| self.get_block(p - IVec3::Y * d).is_some_and(is_bamboo)).count();
                    if height < 12 + (self.roll() % 5) as usize {
                        self.grow_bamboo(p);
                    }
                }
            }
            // Budding amethyst (Java `BuddingAmethystBlock.randomTick`): one
            // tick in five, a random one of the six faces starts a small bud
            // facing out of it or grows the bud already facing that way.
            1925 => {
                if self.one_in(5) {
                    const FACES: [IVec3; 6] = [IVec3::NEG_Y, IVec3::Y, IVec3::NEG_Z, IVec3::Z, IVec3::NEG_X, IVec3::X];
                    let face = FACES[(self.roll() % 6) as usize];
                    let q = p + face;
                    match self.get_block(q) {
                        Some(Block::AIR) | Some(Block::WATER) => {
                            self.edit(q, ob::amethyst_bud_facing(0, face), true);
                        }
                        // A wet bud grows too; `edit` keeps its water.
                        Some(bud)
                            if let Some((size, facing)) = ob::bud_facing(bud.canonical())
                                && size < 3
                                && facing == face =>
                        {
                            self.edit(q, ob::amethyst_bud_facing(size + 1, face), true);
                        }
                        _ => {}
                    }
                }
            }
            // Live coral blocks away from water die. Plants and fans use
            // Java's scheduled tick instead (`schedule_coral_death`).
            1980..=1984 => {
                let wet = b.is_waterlogged()
                    || [IVec3::X, IVec3::NEG_X, IVec3::Y, IVec3::NEG_Y, IVec3::Z, IVec3::NEG_Z]
                        .iter()
                        .any(|&d| self.get_block(p + d).is_some_and(Block::holds_water));
                if !wet {
                    let (kind, colour, _) = ob::coral_of(b).unwrap();
                    self.edit(p, ob::coral(kind, colour, true), true);
                }
            }
            // Mycelium is a `SpreadingSnowyBlock` like grass (snowy too,
            // v1.2 Track 8).
            1903 | 31472 => self.tick_spreader(p, ob::MYCELIUM),
            // Java: three random-tick stages, always progressing in the
            // narrow pre-dawn window (21600..22560), otherwise 1/500.
            1976..=1979 | 2150..=2157 => {
                let sand = self.get_block(p - IVec3::Y).is_some_and(|b| b == Block::SAND || b == Block::RED_SAND);
                if sand && (self.turtle_hatching_time() || self.one_in(500)) {
                    let count = ob::egg_count(b).unwrap();
                    let stage = ob::egg_stage(b).unwrap();
                    // v1.0 Track 9: `TurtleEggBlock.randomTick` posts
                    // `block_destroy` on hatching, else `block_change`.
                    // R16c: `TURTLE_EGG_HATCH` or `TURTLE_EGG_CRACK` (0.7, 0.9–1.1).
                    let cue = if stage == 2 {
                        crate::event_cues::Cue::TurtleEggHatch
                    } else {
                        crate::event_cues::Cue::TurtleEggCrack
                    };
                    self.block_cue_sound(p, cue);
                    if stage == 2 {
                        self.edit(p, Block::AIR, true);
                        self.hatched_turtles.push((p, count));
                        self.emit_block_event(
                            p,
                            crate::world::vibration::GameEvent::BlockDestroy,
                            crate::world::vibration::EventSource::NONE,
                            Some(b),
                        );
                    } else {
                        self.edit(p, ob::turtle_eggs_stage(count, stage + 1), true);
                        self.emit_block_event(
                            p,
                            crate::world::vibration::GameEvent::BlockChange,
                            crate::world::vibration::EventSource::NONE,
                            Some(b),
                        );
                    }
                }
            }
            _ => return (ob::FIRST..=ob::LAST).contains(&b.0),
        }
        true
    }

    /// Java `getRawBrightness(p, 0) >= 9`, as bamboo and sweet berries test
    /// the cell above them.
    pub(super) fn lit_enough(&mut self, p: IVec3) -> bool {
        self.growth_light(p, false) >= 9
    }

    /// Adds one stalk on top of the bamboo at `p` (v1.0 gap track 6c:
    /// Java's rules, with the stalks' `age`). A shoot
    /// (`BambooSaplingBlock.growBamboo`) puts a thin stalk with small leaves
    /// above itself and becomes a bare thin stalk under it (its
    /// `updateShape`). A stalk (`BambooStalkBlock.growBamboo`) puts one with
    /// small leaves above a bare stalk, or with large ones above a leafy
    /// stalk, which then has small leaves and the stalk under it none; the
    /// new stalk is thick (`age=1`) above a thick one or once the stalk is
    /// three tall, so a grown shoot's lowest three stay thin.
    fn grow_bamboo(&mut self, p: IVec3) {
        let top = p + IVec3::Y;
        let Some(here) = self.get_block(p).map(|b| b.canonical()) else { return };
        if here == ob::BAMBOO_SAPLING {
            self.edit(top, ob::bamboo(0, 1), true);
            self.edit(p, ob::bamboo(0, 0), true);
            return;
        }
        let stalk = |b: Option<Block>| b.map(Block::canonical).and_then(ob::bamboo_stalk);
        let (below, two_below) = (stalk(self.get_block(p - IVec3::Y)), stalk(self.get_block(p - IVec3::Y * 2)));
        let leaves = match below {
            Some((age, l)) if l != 0 => {
                if let Some((two_age, _)) = two_below {
                    self.edit(p - IVec3::Y, ob::bamboo(age, 1), true);
                    self.edit(p - IVec3::Y * 2, ob::bamboo(two_age, 0), true);
                }
                2
            }
            _ => 1,
        };
        let age = if stalk(Some(here)).is_some_and(|(a, _)| a == 1) || two_below.is_some() { 1 } else { 0 };
        self.edit(top, ob::bamboo(age, leaves), true);
    }

    /// Bone meal on one of this module's blocks (`None`: not ours).
    pub(super) fn overworld_bone_meal(&mut self, p: IVec3, b: Block) -> Option<bool> {
        // v1.2 Track 8: kelp and cave vines by their ages.
        if let Some(used) = self.growing_plant_bone_meal(p, b.canonical()) {
            return Some(used);
        }
        let (real, b) = (b, ob::thick_bamboo(b.canonical()));
        // A big dripleaf facing or tilted any way grows like the plain one.
        let b = if super::utilities::dripleaf_of(b).is_some() { ob::BIG_DRIPLEAF } else { b };
        // A turned stem or small dripleaf grows as the north one (R6c).
        let b = super::model_states::dripleaf_original(b).unwrap_or(b);
        Some(match b.0 {
            2011 if self.get_block(p - IVec3::Y) == Some(Block::AIR) => {
                self.edit(p - IVec3::Y, ob::hanging_propagule(0), true);
                true
            }
            2011 => false,
            2160..=2163 => {
                self.edit(p, ob::hanging_propagule(ob::propagule_age(b).unwrap() + 1), true);
                true
            }
            2164 => false,
            // Azaleas grow `TreeGrower.AZALEA`'s tree 45% of the time
            // (v1.0 second gap round R7c: Java's `azalea_tree` feature).
            1940 | 1941 => self.azalea_bone_meal(p),
            // Moss spreads over nearby stone and dirt, with plants on top.
            1907 => {
                for _ in 0..24 {
                    let r = self.roll();
                    let q = p + IVec3::new((r % 7) as i32 - 3, (r / 7 % 3) as i32 - 1, (r / 21 % 7) as i32 - 3);
                    let Some(g) = self.get_block(q) else { continue };
                    let mossable =
                        matches!(g, Block::STONE | Block::DIRT | Block::GRASS | Block::DEEPSLATE | Block::TUFF)
                            || g == Block::GRANITE
                            || g == Block::DIORITE
                            || g == Block::ANDESITE;
                    if mossable && self.get_block(q + IVec3::Y) == Some(Block::AIR) {
                        self.edit(q, ob::MOSS_BLOCK, true);
                        let roll = self.roll() % 10;
                        if roll < 3 {
                            let plant = [ob::MOSS_CARPET, Block::TALL_GRASS, ob::AZALEA][(roll % 3) as usize];
                            self.edit(q + IVec3::Y, plant, true);
                        }
                    }
                }
                true
            }
            // Seagrass becomes tall seagrass if there is water above.
            1962 => {
                if self.get_block(p + IVec3::Y) == Some(Block::WATER) {
                    self.edit(p, ob::TALL_SEAGRASS, true);
                    self.edit(p + IVec3::Y, ob::TALL_SEAGRASS_TOP, true);
                    true
                } else {
                    false
                }
            }
            // Sea pickles on coral spread more pickles around them.
            // Dry pickles are dead (`SeaPickleBlock.isDead`) and don't grow.
            1965..=1968 => {
                if let Some(n) = ob::pickle_count(b).filter(|&n| n < 4 && real.is_waterlogged()) {
                    self.edit(p, ob::sea_pickles(n + 1), true);
                    true
                } else {
                    false
                }
            }
            2058..=2060 => {
                self.edit(p, ob::berry_bush(ob::berry_age(b).unwrap() + 1), true);
                true
            }
            2061 => false,
            2062..=2069 => {
                let (age, wall) = ob::cocoa_of(b).unwrap();
                self.edit(p, ob::cocoa(age + 1, wall), true);
                true
            }
            2070..=2073 => false,
            2022..=2025 => {
                let mut top = p;
                while self.get_block(top + IVec3::Y).is_some_and(is_bamboo) {
                    top += IVec3::Y;
                }
                if self.get_block(top + IVec3::Y) == Some(Block::AIR) {
                    self.grow_bamboo(top);
                    true
                } else {
                    false
                }
            }
            // Small dripleaf grows into a big one; big dripleaf grows taller
            // (v1.0 second gap round R6c: Java's heights, facing and water).
            1952 | 1953 => {
                let Some((facing, upper, _)) = super::model_states::small_dripleaf_of(real) else { return Some(false) };
                let base = if upper { p - IVec3::Y } else { p };
                self.grow_small_dripleaf(base, facing);
                true
            }
            1950 => {
                let Some((facing, _, _)) = super::utilities::dripleaf_of(real) else { return Some(false) };
                if self.dripleaf_room(p + IVec3::Y) {
                    self.grow_dripleaf(p, p, facing);
                    true
                } else {
                    false
                }
            }
            1951 => {
                // `BigDripleafStemBlock.performBonemeal`: the leaf at the
                // top of the stem grows, facing as this stem.
                let Some((facing, _)) = super::model_states::stem_of(real) else { return Some(false) };
                let mut head = p + IVec3::Y;
                while self.get_block(head).is_some_and(|n| super::model_states::stem_of(n).is_some()) {
                    head += IVec3::Y;
                }
                if self.get_block(head).is_some_and(|n| super::utilities::dripleaf_of(n).is_some())
                    && self.dripleaf_room(head + IVec3::Y)
                {
                    self.grow_dripleaf(head, head, facing);
                    true
                } else {
                    false
                }
            }
            // Flowers that grow tall drop a copy of themselves.
            2041..=2048 => {
                let (lower, _) = ob::double_of(b).unwrap();
                // `TallFlowerBlock.performBonemeal`'s `popResource` (v1.0 R2).
                self.pop_resource(p, Stack::new(lower, 1));
                true
            }
            2029 => {
                self.pop_resource(p, Stack::new(ob::PINK_PETALS, 1));
                true
            }
            // Saplings (2014..=2017) use the shared `apply_bone_meal` arm,
            // including Java's 2x2 bone-meal target check.
            _ => return None,
        })
    }

    /// Right-click harvesting: ripe sweet berries and glow berries come off
    /// the plant, which stays. Returns whether anything was picked.
    pub fn harvest(&mut self, p: IVec3) -> bool {
        self.harvest_by(p, None)
    }

    /// [`World::harvest`] by the entity `by` (v1.8 Track 1: the
    /// `harvest/…` tables' interacting entity). A pack's
    /// `harvest/sweet_berry_bush` or `harvest/cave_vine` replaces the
    /// berries.
    pub fn harvest_by(&mut self, p: IVec3, by: Option<&crate::loot_data::EntityView>) -> bool {
        let Some(b) = self.get_block(p) else { return false };
        match b.0 {
            2060 | 2061 => {
                // `popResource` (v1.0 R2): only with `block_drops`.
                match self.pack_block_interact("minecraft:harvest/sweet_berry_bush", p, b, None, by) {
                    Some(stacks) => stacks.into_iter().for_each(|s| self.pop_resource(p, s)),
                    None => {
                        let n = 1 + self.roll() % 2 + (b.0 == 2061) as u64;
                        self.pop_resource(p, Stack::new(Item::SWEET_BERRIES, n as u8));
                    }
                }
                self.edit(p, ob::berry_bush(1), true);
                true
            }
            // `CaveVines.use`: the berries come off; a head keeps its age
            // (v1.2 Track 8).
            _ if super::plant_ages::has_berries(b) => {
                match self.pack_block_interact("minecraft:harvest/cave_vine", p, b, None, by) {
                    Some(stacks) => stacks.into_iter().for_each(|s| self.pop_resource(p, s)),
                    None => self.pop_resource(p, Stack::new(Item::GLOW_BERRIES, 1)),
                }
                self.edit(p, super::plant_ages::with_berries(b, false).unwrap_or(b), true);
                true
            }
            _ => false,
        }
    }

    /// Extra drops of this module's blocks (fruit, shards, pickles,
    /// saplings from the new leaves). Pushes onto `out`.
    pub(super) fn overworld_drops(&mut self, b: Block, fortune: u64, pickaxe: bool, out: &mut Vec<Stack>) {
        match b.0 {
            1910 | 2516..=2522 => out.push(Stack::new(Item::SNOWBALL, ob::snow_layers(b).unwrap_or(1))),
            // Clusters: 4 shards with a pickaxe, times Java's ore bonus with
            // fortune; 2 with anything else.
            1929 | 1933 | 2403 | 2407 | 2411 | 2415 if !pickaxe => out.push(Stack::new(Item::AMETHYST_SHARD, 2)),
            1929 | 1933 | 2403 | 2407 | 2411 | 2415 => {
                let times = 1 + (self.roll() % (fortune + 2)).saturating_sub(1);
                out.push(Stack::new(Item::AMETHYST_SHARD, (4 * times).min(64) as u8));
            }
            1945 | 1947 => out.push(Stack::new(Item::GLOW_BERRIES, 1)),
            1965..=1968 => out.push(Stack::new(ob::SEA_PICKLE, ob::pickle_count(b).unwrap())),
            1973 => {
                let n = (2 + self.roll() % 2 + self.up_to(fortune)).min(5);
                out.push(Stack::new(Item::PRISMARINE_CRYSTALS, n as u8));
            }
            // Ripe bushes: 1-2 berries at age 2, 2-3 at age 3, plus 0..=fortune.
            2060 | 2061 => {
                let n = 1 + self.roll() % 2 + (b.0 == 2061) as u64 + self.up_to(fortune);
                out.push(Stack::new(Item::SWEET_BERRIES, n as u8));
            }
            2062..=2073 => {
                let (age, _) = ob::cocoa_of(b).unwrap();
                let n = if age == 2 { 3 } else { 1 };
                out.push(Stack::new(Item::COCOA_BEANS, n as u8));
            }
            2074 | 2075 => {
                // 0-2 mushrooms (Java: uniform -6..2, floored at 0).
                let n = (self.roll() % 9).saturating_sub(6);
                if n > 0 {
                    let mushroom = if b.0 == 2074 { Block::RED_MUSHROOM } else { Block::BROWN_MUSHROOM };
                    out.push(Stack::new(mushroom, n as u8));
                }
            }
            1942 | 1943 => {
                if self.one_in([20, 16, 12, 10][fortune.min(3) as usize]) {
                    out.push(Stack::new(if b.0 == 1943 { ob::FLOWERING_AZALEA } else { ob::AZALEA }, 1));
                }
            }
            // Mangrove leaves drop no propagules in Java (they grow under leaves).
            2010 | 2012 | 2013 => {
                let f = fortune.min(3) as usize;
                if self.one_in([20, 16, 12, 10][f])
                    && let Some(wood) = b.wood()
                {
                    out.push(Stack::new(wood.sapling(), 1));
                }
                if b.0 == 2010 && self.one_in([200, 180, 160, 120][f]) {
                    out.push(Stack::new(Item::APPLE, 1));
                }
            }
            1962..=1964 | 2049..=2052 if self.one_in(8) && b.0 >= 2049 => out.push(Stack::new(Item::WHEAT_SEEDS, 1)),
            _ => {}
        }
    }

    /// `BigDripleafBlock.canGrowInto`: inside the world and air, water or a
    /// small dripleaf.
    fn dripleaf_room(&self, p: IVec3) -> bool {
        self.contains_y(p.y)
            && self.get_block(p).is_some_and(|b| {
                b == Block::AIR || b == Block::WATER || super::model_states::small_dripleaf_of(b).is_some()
            })
    }

    /// Stems from `from` up to `top_stem`, then the leaf above it, all facing
    /// `facing`, each holding the water of its cell
    /// (`BigDripleafStemBlock.place`, `BigDripleafBlock.place`). The leaf
    /// goes first, so the stems find it.
    fn grow_dripleaf(&mut self, from: IVec3, top_stem: IVec3, facing: Facing) {
        use super::utilities::{Tilt, big_dripleaf};
        let wet = |w: &Self, at: IVec3| w.get_block(at).is_some_and(super::waterlog::holds_source);
        let head_wet = wet(self, top_stem + IVec3::Y);
        self.edit_exact(top_stem + IVec3::Y, big_dripleaf(facing, Tilt::None, head_wet), true);
        let mut at = top_stem;
        while at.y >= from.y {
            let w = wet(self, at);
            self.edit_exact(at, super::model_states::dripleaf_stem(facing, w), true);
            at -= IVec3::Y;
        }
    }

    /// `SmallDripleafBlock.performBonemeal`: the upper half gives way to its
    /// cell's water, then `BigDripleafBlock.placeWithRandomHeight` grows a
    /// dripleaf 2-5 tall (as far as there is room) from the lower half,
    /// facing as the small one.
    fn grow_small_dripleaf(&mut self, base: IVec3, facing: Facing) {
        use super::utilities::{Tilt, big_dripleaf};
        let above = base + IVec3::Y;
        if self.get_block(above).and_then(super::model_states::small_dripleaf_of).is_some() {
            let water = self.get_block(above).is_some_and(super::waterlog::holds_source);
            self.edit_exact(above, if water { Block::WATER } else { Block::AIR }, true);
        }
        let desired = 2 + (self.roll() % 4) as i32;
        let mut height = 0;
        while height < desired && self.dripleaf_room(base + IVec3::Y * height) {
            height += 1;
        }
        if height == 0 {
            return;
        }
        let leaf = base + IVec3::Y * (height - 1);
        if height == 1 {
            let wet = self.get_block(leaf).is_some_and(super::waterlog::holds_source);
            self.edit_exact(leaf, big_dripleaf(facing, Tilt::None, wet), true);
        } else {
            self.grow_dripleaf(base, leaf - IVec3::Y, facing);
        }
    }

    /// Whether a block placed into `at` against `normal` stays: hanging
    /// plants need a ceiling, wall plants a wall, waterlogged plants water.
    pub fn overworld_placement_ok(&self, at: IVec3, block: Block) -> Option<bool> {
        let block = block.canonical();
        // v1.2 Track 8: `VineBlock.canSurvive`, a face keeping its support.
        if let Some(mask) = super::vines::faces(block) {
            return Some(super::vines::survives(mask, &|o| self.get_block(at + o)));
        }
        // A turned small dripleaf places as the north one (R6c).
        let block = super::model_states::dripleaf_original(block).unwrap_or(block);
        if !(ob::FIRST..=ob::LAST).contains(&block.0) && ob::bud_facing(block).is_none() {
            return None;
        }
        // Kelp and seagrass need a water source (`KelpBlock`/`SeagrassBlock`
        // `getStateForPlacement`); sea pickles and coral may stand dry.
        if ob::waterlogged(block.0) && self.get_block(at) != Some(Block::WATER) {
            return Some(false);
        }
        if let Some(above) = self.get_block(at + IVec3::Y)
            && let Some(ok) = ob::hangs_from(block, above)
        {
            return Some(ok);
        }
        if let Some(wall) = ob::wall_of(block) {
            return Some(self.get_block(at + wall.offset()).and_then(|w| ob::wall_ok(block, w)).unwrap_or(false));
        }
        // `DoublePlantBlock.getStateForPlacement` (the small dripleaf's
        // too): room for the upper half.
        if matches!(ob::double_of(block), Some((_, false))) || block == ob::TALL_SEAGRASS || block == ob::SMALL_DRIPLEAF
        {
            let room = self.get_block(at + IVec3::Y).is_some_and(|b| b.is_replaceable() && b != Block::LAVA);
            if !room {
                return Some(false);
            }
        }
        None
    }

    /// Prepares placing one of this module's blocks at `at`: the upper half
    /// of a double plant goes on top first, so the lower half finds it.
    pub fn before_overworld_place(&mut self, at: IVec3, block: Block) {
        if let Some((lower, false)) = super::sniffer_plants::double(block) {
            self.edit(at + IVec3::Y, super::sniffer_plants::partner(lower), true);
        }
        if let Some((lower, false)) = ob::double_of(block.canonical()) {
            self.edit(at + IVec3::Y, Block(lower.0 + 1), true);
        }
        if block == ob::TALL_SEAGRASS {
            self.edit(at + IVec3::Y, ob::TALL_SEAGRASS_TOP, true);
        }
        // `SmallDripleafBlock.setPlacedBy` (R6c): the upper half, facing as
        // the lower one, holding its own cell's water.
        if let Some((facing, false, _)) = super::model_states::small_dripleaf_of(block) {
            self.edit(at + IVec3::Y, super::model_states::small_dripleaf(facing, true, false), true);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::chunk::ChunkData;
    use crate::world::terrain::Generator;
    use std::sync::Arc;

    fn world() -> World {
        let mut w = World::new_headless(Arc::new(Generator::new(5)), Default::default(), 2);
        for y in w.generator.dimension.chunk_rows() {
            w.insert_chunk(IVec3::new(0, y, 0), Arc::new(ChunkData::Uniform(Block::AIR)), false);
        }
        w
    }

    #[test]
    fn hanging_plants_drop_with_their_ceiling() {
        let mut w = world();
        let top = IVec3::new(5, 100, 5);
        w.set_block(top, Block::STONE);
        w.set_block(top - IVec3::Y, ob::CAVE_VINES_PLANT);
        w.set_block(top - IVec3::Y * 2, ob::CAVE_VINES_LIT);
        w.set_block(top, Block::AIR);
        assert_eq!(w.get_block(top - IVec3::Y), Some(Block::AIR));
        assert_eq!(w.get_block(top - IVec3::Y * 2), Some(Block::AIR));
        assert!(w.drops.iter().any(|(_, s)| s.item == Item::GLOW_BERRIES));
    }

    #[test]
    fn breaking_kelp_leaves_water_and_double_plants_go_together() {
        let mut w = world();
        let at = IVec3::new(3, 60, 3);
        w.set_block(at - IVec3::Y, Block::SAND);
        w.set_block(at, ob::KELP);
        w.set_block(at, Block::AIR);
        assert_eq!(w.get_block(at), Some(Block::WATER));

        let flower = IVec3::new(8, 70, 8);
        w.set_block(flower - IVec3::Y, Block::GRASS);
        w.before_overworld_place(flower, ob::SUNFLOWER);
        w.set_block(flower, ob::SUNFLOWER);
        assert_eq!(w.get_block(flower + IVec3::Y), Some(Block(ob::SUNFLOWER.0 + 1)));
        w.set_block(flower + IVec3::Y, Block::AIR);
        assert_eq!(w.get_block(flower), Some(Block::AIR), "the lower half goes with the upper");
    }

    /// v1.0 second gap round R6c: dripleaves keep their facing as Java
    /// places and grows them: a small dripleaf brings its upper half
    /// (`setPlacedBy`) and goes with it; bone meal grows it into a big
    /// dripleaf 2-5 tall facing the same way (`placeWithRandomHeight`); a
    /// big dripleaf placed on one faces as it and turns it into a stem
    /// (`withPropertiesOf`); bone meal on a stem grows its leaf; breaking
    /// the leaf breaks every stem under it (`BigDripleafStemBlock.canSurvive`),
    /// each dropping a big dripleaf; generation reads Java's facings.
    #[test]
    fn dripleaves_place_grow_and_break_keeping_their_facing() {
        use crate::world::model_states::{dripleaf_stem, small_dripleaf, stem_of};
        use crate::world::utilities::{Tilt, big_dripleaf, dripleaf_of};
        let mut w = world();
        let at = IVec3::new(4, 70, 4);
        let cell = |w: &World, dy: i32| w.get_block(at + IVec3::Y * dy).unwrap();
        w.set_block(at - IVec3::Y, Block::CLAY);
        let lower = small_dripleaf(Facing::East, false, false);
        assert_ne!(w.overworld_placement_ok(at, lower), Some(false));
        w.before_overworld_place(at, lower);
        w.set_block(at, lower);
        assert_eq!(cell(&w, 1), small_dripleaf(Facing::East, true, false), "the upper half");
        w.set_block(at + IVec3::Y, Block::AIR);
        assert_eq!(cell(&w, 0), Block::AIR, "the lower half goes with the upper");
        // No room for the upper half: no placing.
        w.set_block(at + IVec3::Y, Block::STONE);
        assert_eq!(w.overworld_placement_ok(at, lower), Some(false));
        w.set_block(at + IVec3::Y, Block::AIR);

        w.before_overworld_place(at, lower);
        w.set_block(at, lower);
        assert!(w.apply_bone_meal(at + IVec3::Y));
        let height = (0..7).take_while(|&dy| cell(&w, dy) != Block::AIR).count() as i32;
        assert!((2..=5).contains(&height), "{height}");
        for dy in 0..height - 1 {
            assert_eq!(stem_of(cell(&w, dy)), Some((Facing::East, false)), "stem {dy}");
        }
        assert_eq!(dripleaf_of(cell(&w, height - 1)), Some((Facing::East, Tilt::None, false)));

        // A big dripleaf placed on the leaf faces as it, whichever way the
        // player looks; the leaf under it becomes a stem.
        let top = at + IVec3::Y * height;
        let get = |c: IVec3| w.get_block(c);
        let placed =
            crate::world::utilities::placed(ob::BIG_DRIPLEAF, top, Facing::North, glam::Vec3::NEG_Z, false, get);
        assert_eq!(placed, Some(big_dripleaf(Facing::East, Tilt::None, false)));
        w.set_block(top, placed.unwrap());
        assert_eq!(cell(&w, height - 1), dripleaf_stem(Facing::East, false));
        // Bone meal on the lowest stem grows the leaf at the top.
        assert!(w.apply_bone_meal(at));
        assert_eq!(cell(&w, height), dripleaf_stem(Facing::East, false));
        assert_eq!(dripleaf_of(cell(&w, height + 1)), Some((Facing::East, Tilt::None, false)));

        // Breaking the leaf breaks the stems, each dropping a big dripleaf.
        w.drops.clear();
        w.set_block(at + IVec3::Y * (height + 1), Block::AIR);
        for dy in 0..=height {
            assert_eq!(cell(&w, dy), Block::AIR, "{dy}");
        }
        let leaves: u32 = w
            .drops
            .iter()
            .filter(|(_, s)| s.item == Item::from_block(ob::BIG_DRIPLEAF))
            .map(|(_, s)| s.count as u32)
            .sum();
        assert_eq!(leaves, height as u32 + 1);

        // Generation keeps Java's facings (`CaveFeatures.makeDripleaf`).
        let state = |v: serde_json::Value| crate::world::java_feature::state(&v);
        assert_eq!(
            state(
                serde_json::json!({"id": "small_dripleaf", "properties": {"facing": "south", "half": "upper", "waterlogged": "true"}})
            ),
            Some(small_dripleaf(Facing::South, true, true))
        );
        assert_eq!(
            state(
                serde_json::json!({"id": "big_dripleaf_stem", "properties": {"facing": "west", "waterlogged": "false"}})
            ),
            Some(dripleaf_stem(Facing::West, false))
        );
        assert_eq!(
            state(serde_json::json!({"id": "big_dripleaf", "properties": {"facing": "east", "tilt": "none"}})),
            Some(big_dripleaf(Facing::East, Tilt::None, false))
        );
        assert_eq!(state(serde_json::json!("small_dripleaf")), Some(ob::SMALL_DRIPLEAF));
        assert_eq!(
            crate::world::java_feature::upper_half(small_dripleaf(Facing::West, false, true)),
            Some(small_dripleaf(Facing::West, true, false))
        );
    }

    /// v1.0 gap track 6c: bamboo grows by Java's `growBamboo`: a shoot
    /// becomes a bare thin stalk under a thin one with small leaves, the
    /// stalk is thin up to three tall and thick above, the top two carry
    /// large leaves over one with small, the rest none, and a thin stalk follows the rules
    /// of the thick one (it survives on its kind and drops bamboo).
    #[test]
    fn bamboo_grows_thin_then_thick_with_javas_leaves() {
        let mut w = world();
        let at = IVec3::new(6, 70, 6);
        w.set_block(at - IVec3::Y, Block::GRASS);
        w.set_block(at, ob::BAMBOO_SAPLING);
        let stalk = |w: &World, dy: i32| w.get_block(at + IVec3::Y * dy).and_then(ob::bamboo_stalk);
        w.grow_bamboo(at);
        assert_eq!((stalk(&w, 0), stalk(&w, 1)), (Some((0, 0)), Some((0, 1))));
        w.grow_bamboo(at + IVec3::Y);
        assert_eq!(stalk(&w, 2), Some((0, 1)), "still thin: nothing two below the top");
        w.grow_bamboo(at + IVec3::Y * 2);
        assert_eq!(stalk(&w, 3), Some((1, 2)), "thick once three tall");
        assert_eq!((stalk(&w, 2), stalk(&w, 1), stalk(&w, 0)), (Some((0, 1)), Some((0, 1)), Some((0, 0))));
        w.grow_bamboo(at + IVec3::Y * 3);
        let column: Vec<_> = (0..5).map(|dy| stalk(&w, dy).unwrap()).collect();
        assert_eq!(column, [(0, 0), (0, 0), (0, 1), (1, 2), (1, 2)]);
        w.grow_bamboo(at + IVec3::Y * 4);
        let column: Vec<_> = (0..6).map(|dy| stalk(&w, dy).unwrap()).collect();
        assert_eq!(column, [(0, 0), (0, 0), (0, 0), (1, 1), (1, 2), (1, 2)]);
        // A thin stalk survives on the stalk below and breaks into bamboo
        // when it loses its ground, as the thick one does.
        w.set_block(at - IVec3::Y, Block::AIR);
        assert_eq!(w.get_block(at), Some(Block::AIR));
        assert!(w.drops.iter().any(|(_, s)| s.item == Item::from_block(ob::BAMBOO)));
    }

    /// v1.0 gap track 6c: `BambooStalkBlock.getStateForPlacement`.
    #[test]
    fn placed_bamboo_takes_its_neighbours_thickness() {
        let air = Block::AIR;
        assert_eq!(ob::bamboo_placed(Block::GRASS, air), ob::BAMBOO_SAPLING);
        assert_eq!(ob::bamboo_placed(ob::BAMBOO_SAPLING, air), ob::THIN_BAMBOO);
        assert_eq!(ob::bamboo_placed(ob::THIN_BAMBOO_SMALL_LEAVES, air), ob::THIN_BAMBOO);
        assert_eq!(ob::bamboo_placed(ob::BAMBOO_LARGE_LEAVES, air), ob::BAMBOO);
        assert_eq!(ob::bamboo_placed(Block::GRASS, ob::BAMBOO), ob::BAMBOO);
        assert_eq!(ob::thick_bamboo(ob::THIN_BAMBOO_LARGE_LEAVES), ob::BAMBOO_LARGE_LEAVES);
        assert_eq!(ob::THIN_BAMBOO.base(), ob::BAMBOO);
        assert_eq!(ob::THIN_BAMBOO.name(), "bamboo");
    }

    #[test]
    fn berries_ripen_and_are_picked() {
        let mut w = world();
        let at = IVec3::new(4, 70, 4);
        w.set_block(at - IVec3::Y, Block::GRASS);
        w.set_block(at, ob::berry_bush(2));
        assert!(w.harvest(at));
        assert_eq!(w.get_block(at), Some(ob::berry_bush(1)));
        assert!(w.drops.iter().any(|(_, s)| s.item == Item::SWEET_BERRIES));
        assert!(w.overworld_bone_meal(at, ob::berry_bush(1)).unwrap());
        assert_eq!(w.get_block(at), Some(ob::berry_bush(2)));
    }

    #[test]
    fn vines_fall_without_their_wall() {
        let mut w = world();
        let wall = IVec3::new(6, 80, 6);
        w.set_block(wall, Block::STONE);
        let vine = wall + IVec3::Z;
        w.set_block(vine, ob::vine(Facing::North));
        assert_eq!(w.overworld_placement_ok(vine, ob::vine(Facing::North)), Some(true));
        w.set_block(wall, Block::AIR);
        assert_eq!(w.get_block(vine), Some(Block::AIR));
    }
    /// v1.0 second gap round R7c (GEN-02c): Java's vine `up` face. A vine
    /// placed on a block's underside hangs under it, holds while the block
    /// is there, drops as a vine and is climbable, and falls when it goes.
    #[test]
    fn ceiling_vines_hang_under_their_block_and_fall_without_it() {
        let mut w = world();
        let roof = IVec3::new(6, 80, 6);
        w.set_block(roof, Block::STONE);
        let vine = roof - IVec3::Y;
        let placed = ob::placed(ob::VINE, IVec3::NEG_Y).unwrap();
        assert_eq!(placed, ob::CEILING_VINE);
        assert_eq!(w.overworld_placement_ok(vine, placed), Some(true));
        assert_eq!(w.overworld_placement_ok(vine + IVec3::X * 3, placed), Some(false), "no ceiling");
        w.set_block(vine, placed);
        assert_eq!(w.get_block(vine), Some(ob::CEILING_VINE));
        assert!(ob::is_vine(placed) && ob::vine_wall(placed).is_none());
        assert!(placed.is_climbable() && placed.is_replaceable());
        assert_eq!(placed.name(), "vines");
        assert_eq!(placed.base(), ob::VINE);
        assert_eq!(ob::boxes(placed).map(|b| (b[0].min, b[0].max)), Some(([0, 15, 0], [16, 16, 16])));
        w.set_block(roof, Block::AIR);
        assert_eq!(w.get_block(vine), Some(Block::AIR));
    }
    #[test]
    fn turtle_eggs_crack_twice_then_hatch_all_babies_before_dawn() {
        let mut w = world();
        let p = IVec3::new(6, 80, 6);
        w.set_block(p - IVec3::Y * 2, Block::STONE);
        w.set_block(p - IVec3::Y, Block::SAND);
        w.set_block(p, ob::turtle_eggs(4));
        w.set_redstone_daylight(0.92, 11, 0.0);
        for stage in 1..=2 {
            w.random_tick(p);
            assert_eq!(ob::egg_stage(w.get_block(p).unwrap()), Some(stage));
            assert_eq!(ob::egg_count(w.get_block(p).unwrap()), Some(4));
        }
        w.random_tick(p);
        assert_eq!(w.get_block(p), Some(Block::AIR));
        assert_eq!(w.hatched_turtles, vec![(p, 4)]);
        w.set_block(p - IVec3::Y, Block::DIRT);
        w.set_block(p, ob::TURTLE_EGG);
        for _ in 0..100 {
            w.random_tick(p);
        }
        assert_eq!(w.get_block(p), Some(ob::TURTLE_EGG));
    }
}
