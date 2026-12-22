//! Campfires and soul campfires (`CampfireBlock`, `CampfireBlockEntity`):
//! four cooking slots, lighting and dousing, damage and smoke signals over
//! hay bales.

use glam::{DVec3, IVec3};

use super::{Campfire, campfire, campfire_of};
use crate::inventory::{Stack, stack_from_str, stack_to_string};
use crate::item::Item;
use crate::world::{World, block::Block, overworld_blocks as ob};

/// Every `*_from_campfire_cooking` recipe takes 600 ticks (26.3 data).
pub const COOK_TICKS: u32 = 600;

/// The campfire recipe for `item`: its result and `cookingtime`. v1.7
/// Track 1: a data pack's `campfire_cooking` recipe comes first, and a
/// built-in one a pack replaced cooks nothing.
pub fn recipe(item: Item) -> Option<(Stack, u32)> {
    if let Some(a) = crate::datapack::active::active()
        && let Some(found) = a.recipes.cook(crate::datapack::recipes::Cooking::Campfire, item)
    {
        let c = found?;
        return Some((c.result?, c.time));
    }
    cooked(item).map(|out| (Stack::new(out, 1), COOK_TICKS))
}

/// Java's campfire cooking recipes: what each raw item becomes.
pub fn cooked(item: Item) -> Option<Item> {
    Some(match item {
        Item::RAW_BEEF => Item::STEAK,
        Item::RAW_PORKCHOP => Item::COOKED_PORKCHOP,
        Item::RAW_CHICKEN => Item::COOKED_CHICKEN,
        Item::RAW_MUTTON => Item::COOKED_MUTTON,
        Item::RAW_RABBIT => Item::COOKED_RABBIT,
        Item::COD => Item::COOKED_COD,
        Item::SALMON => Item::COOKED_SALMON,
        Item::POTATO => Item::BAKED_POTATO,
        i if i == Item::from_block(ob::KELP) => Item::DRIED_KELP,
        _ => return None,
    })
}

/// A campfire's four slots, their cooking progress and (v1.7 Track 1)
/// each slot's recipe time in ticks (`CookingTimes`, `CookingTotalTimes`).
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Slots {
    pub items: [Option<Stack>; 4],
    pub progress: [u32; 4],
    pub total: [u32; 4],
}

impl Default for Slots {
    fn default() -> Self {
        Self { items: [None; 4], progress: [0; 4], total: [COOK_TICKS; 4] }
    }
}

impl Slots {
    /// `stack/progress` per slot, with `/total` when the recipe time isn't
    /// the built-in 600 (older saves have none).
    fn serialize(&self) -> String {
        (0..4)
            .map(|i| match self.total[i] {
                COOK_TICKS => format!("{}/{}", stack_to_string(self.items[i]), self.progress[i]),
                t => format!("{}/{}/{t}", stack_to_string(self.items[i]), self.progress[i]),
            })
            .collect::<Vec<_>>()
            .join(";")
    }

    fn deserialize(text: &str) -> Option<Self> {
        let mut slots = Slots::default();
        let parts: Vec<&str> = text.split(';').collect();
        if parts.len() != 4 {
            return None;
        }
        for (i, part) in parts.into_iter().enumerate() {
            let (stack, rest) = part.split_once('/')?;
            let (progress, total) = match rest.split_once('/') {
                Some((p, t)) => (p, t.parse::<u32>().ok()?),
                None => (rest, COOK_TICKS),
            };
            slots.items[i] = stack_from_str(stack)?;
            slots.total[i] = total;
            slots.progress[i] = progress.parse::<u32>().ok()?.min(total.max(COOK_TICKS));
        }
        Some(slots)
    }

    pub fn is_empty(&self) -> bool {
        self.items.iter().all(Option::is_none)
    }
}

/// `CampfireBlock.isSmokeSource`: a hay bale (any axis) under the fire.
pub fn smoke_source(below: Block) -> bool {
    below.base() == Block::HAY_BALE
}

/// `CampfireBlock.canLight`: a dry campfire that isn't burning.
pub fn can_light(b: Block) -> bool {
    campfire_of(b).is_some_and(|c| !c.lit && !c.wet)
}

/// The three tag tests shared by flint and steel, fire charges and
/// dispensers. Candles and campfires have both LIT and WATERLOGGED,
/// candle cakes only LIT. The respective lighting routines still check
/// the actual state (including waterlogging) and perform the change.
pub(crate) fn accepts_igniter(b: Block) -> bool {
    in_flame_tags(b, true)
}

/// Splash water only requires LIT. An igniter also needs WATERLOGGED
/// for the campfire and candle branches.
pub(in crate::world) fn in_flame_tags(b: Block, igniting: bool) -> bool {
    use crate::datapack::game_tags::{BlockTag, block_or};
    use crate::world::colour_blocks::candle;
    let cake = candle::decode_cake(b.0).is_some();
    block_or(BlockTag::CandleCakes, b, || cake)
        || ((!igniting || !cake)
            && (block_or(BlockTag::Campfires, b, || campfire_of(b).is_some())
                || block_or(BlockTag::Candles, b, || candle::decode(b.0).is_some())))
}

/// The lit, tagged states tested for smoke at a hive. A pack can
/// give this effect to other blocks that already carry a LIT state.
pub(crate) fn is_lit_campfire(b: Block) -> bool {
    use crate::datapack::game_tags::{BlockTag, block};
    match block(BlockTag::Campfires, b) {
        Some(true) => crate::world::colour_blocks::candle::is_lit(b) || b.base() == Block::LIT_FURNACE,
        Some(false) => false,
        None => campfire_of(b).is_some_and(|c| c.lit),
    }
}

/// v1.14 Track 8: whether `b` is a block whose block entity ticks on the
/// client to make particles: a campfire, a mob spawner, a trial spawner or
/// a vault.
pub(crate) fn client_ticks(b: Block) -> bool {
    use crate::world::trial;
    b == Block::SPAWNER || campfire_of(b).is_some() || trial::spawner(b).is_some() || trial::vault(b).is_some()
}

/// Fire damage a lit campfire deals to whoever stands in it (Java's
/// `fireDamage`: 1 for a campfire, 2 for a soul campfire).
pub fn damage(b: Block) -> Option<f32> {
    campfire_of(b).filter(|c| c.lit).map(|c| if c.soul { 2.0 } else { 1.0 })
}

/// The fire damage of the hottest lit campfire whose cell `player`'s body
/// overlaps (0 when none).
pub fn contact_damage(world: &World, player: &crate::player::Player) -> f32 {
    let (min, max) = player.collision_shape().aabb(player.pos);
    let (lo, hi) = (min.floor().as_ivec3(), (max - DVec3::splat(1e-6)).floor().as_ivec3());
    let mut best = 0.0f32;
    for y in lo.y..=hi.y {
        for z in lo.z..=hi.z {
            for x in lo.x..=hi.x {
                if let Some(d) = world.get_block(IVec3::new(x, y, z)).and_then(damage) {
                    best = best.max(d);
                }
            }
        }
    }
    best
}

impl World {
    /// The cooking slots of the campfire at `p`.
    pub fn campfire_slots(&self, p: IVec3) -> Option<&Slots> {
        self.utilities.campfires.get(&p)
    }

    /// `CampfireBlockEntity.placeFood`: `item` goes into the first free
    /// slot of the campfire at `p` if it has a campfire recipe. Returns
    /// whether it went in.
    pub fn campfire_place_food(&mut self, p: IVec3, item: Item) -> bool {
        let Some((_, time)) = recipe(item) else { return false };
        if !self.get_block(p).is_some_and(|b| campfire_of(b).is_some()) {
            return false;
        }
        let slots = self.utilities.campfires.entry(p).or_default();
        let Some(i) = slots.items.iter().position(Option::is_none) else { return false };
        slots.items[i] = Some(Stack::new(item, 1));
        slots.progress[i] = 0;
        slots.total[i] = time;
        true
    }

    /// Lights the campfire at `p` (flint and steel, fire charges).
    pub fn light_campfire(&mut self, p: IVec3) -> bool {
        match self.get_block(p).and_then(campfire_of) {
            Some(c) if !c.lit && !c.wet => self.set_block(p, campfire(Campfire { lit: true, ..c })),
            _ => false,
        }
    }

    /// `CampfireBlock.dowse` by a shovel: puts out the fire at `p`; the
    /// food stays on it.
    pub fn douse_campfire(&mut self, p: IVec3) -> bool {
        match self.get_block(p).and_then(campfire_of) {
            Some(c) if c.lit => {
                self.campfire_dowsed(p, c.signal);
                self.set_block(p, campfire(Campfire { lit: false, ..c }))
            }
            _ => false,
        }
    }

    /// `CampfireBlock.dowse`'s puff of smoke.
    fn campfire_dowsed(&mut self, p: IVec3, signal: bool) {
        use crate::particles::{Event, Request};
        self.particles.push(Request::event(p, Event::CampfireDowse, u32::from(signal)));
    }

    /// One tick of every campfire in a block-ticking chunk: lit ones cook
    /// (`cookTick`), unlit ones let their progress cool by two
    /// (`cooldownTick`); cooked food drops at the fire. Their smoke is each
    /// client's (`particles::blocks`).
    pub(super) fn tick_campfires(&mut self) {
        if self.utilities.campfires.is_empty() {
            return;
        }
        let mut done = Vec::new();
        let mut finished = Vec::new();
        let positions: Vec<IVec3> = self.utilities.campfires.keys().copied().collect();
        for p in positions {
            if !self.activity.contains(p, true) {
                continue;
            }
            // A cell whose chunk hasn't streamed in keeps its food.
            let Some(b) = self.get_block(p) else { continue };
            let Some(c) = campfire_of(b) else {
                self.utilities.campfires.remove(&p);
                continue;
            };
            let Some(slots) = self.utilities.campfires.get_mut(&p) else { continue };
            for i in 0..4 {
                let Some(stack) = slots.items[i] else { continue };
                if c.lit {
                    slots.progress[i] += 1;
                    if slots.progress[i] >= slots.total[i] {
                        slots.items[i] = None;
                        slots.progress[i] = 0;
                        // `cookTick`: the recipe's result, or the food itself
                        // when its recipe is gone.
                        let out = recipe(stack.item).map_or(stack, |(out, _)| out);
                        done.push((p, out));
                        finished.push((p, b));
                    }
                } else {
                    slots.progress[i] = slots.progress[i].saturating_sub(2).min(slots.total[i]);
                }
            }
            if slots.is_empty() {
                self.utilities.campfires.remove(&p);
            }
        }
        self.drops.extend(done);
        // v1.0 Track 9: `CampfireBlockEntity.cookTick` posts `block_change`
        // for each food it finishes.
        for (p, b) in finished {
            self.emit_block_event(
                p,
                crate::world::vibration::GameEvent::BlockChange,
                crate::world::vibration::EventSource::NONE,
                Some(b),
            );
        }
    }

    /// v1.14 Track 8: where the loaded blocks with a client tick are
    /// ([`client_ticks`]), lit or not.
    pub fn client_ticking(&self) -> impl Iterator<Item = IVec3> + '_ {
        self.utilities.fires.iter().copied()
    }

    /// v1.14 Track 8: where the food cooking over the campfire at `p` lies
    /// (`CampfireBlockEntity.particleTick`): 5/16 out and as far aside,
    /// slot by slot round from the way it faces.
    pub fn cooking_spots(&self, p: IVec3) -> [Option<DVec3>; 4] {
        let (Some(slots), Some(fire)) = (self.campfire_slots(p), self.get_block(p).and_then(campfire_of)) else {
            return [None; 4];
        };
        std::array::from_fn(|slot| {
            slots.items[slot]?;
            // Java's direction `slot` quarter turns clockwise of FACING,
            // and the one clockwise of that.
            let turned = |turns: usize| (0..turns % 4).fold(fire.facing.offset(), |d, _| IVec3::new(-d.z, 0, d.x));
            let offset = (turned(slot + 1) - turned(slot)).as_dvec3() * 0.3125;
            Some(p.as_dvec3() + DVec3::splat(0.5) + offset)
        })
    }

    /// Indexes the blocks of a chunk being loaded that have a client tick
    /// ([`client_ticks`]), for their particles.
    pub(in crate::world) fn register_campfires(&mut self, cpos: IVec3, data: &crate::world::chunk::ChunkData) {
        use crate::world::chunk::{CHUNK_SIZE, ChunkData};
        let may_hold = match data {
            ChunkData::Uniform(b) => client_ticks(*b),
            // Of these only a spawner's id fits a byte.
            ChunkData::Bytes(cells) => cells.contains(&(Block::SPAWNER.0 as u8)),
            ChunkData::Paletted { palette, len, .. } => palette[..*len as usize].iter().any(|&b| client_ticks(b)),
            ChunkData::Dense(_) => true,
        };
        if !may_hold {
            return;
        }
        let base = cpos * CHUNK_SIZE as i32;
        for y in 0..CHUNK_SIZE {
            for z in 0..CHUNK_SIZE {
                for x in 0..CHUNK_SIZE {
                    if client_ticks(data.get(x, y, z)) {
                        self.utilities.fires.insert(base + IVec3::new(x as i32, y as i32, z as i32));
                    }
                }
            }
        }
    }

    /// Drops the client tick index of a chunk leaving memory.
    pub(in crate::world) fn forget_campfires(&mut self, cpos: IVec3) {
        self.utilities.fires.retain(|p| crate::world::chunk::chunk_of(*p) != cpos);
    }

    /// A campfire changed: a wet campfire goes out (`placeLiquid` dowses
    /// it), and one that is gone spills its food.
    pub(super) fn track_campfire(&mut self, p: IVec3, old: Block, new: Block, side_effects: bool) {
        if client_ticks(new) {
            self.utilities.fires.insert(p);
        } else if client_ticks(old) {
            self.utilities.fires.remove(&p);
        }
        if let Some(previous) = campfire_of(old)
            && campfire_of(new).is_none_or(|next| next.soul != previous.soul)
            && let Some(slots) = self.utilities.campfires.remove(&p)
            && side_effects
        {
            // `Containers.dropContents`, which no rule gates (v1.0 R2).
            self.drops.extend(slots.items.into_iter().flatten().map(|s| (p, s)));
        }
        if let Some(c) = campfire_of(new)
            && c.lit
            && c.wet
        {
            self.edit_exact(p, campfire(Campfire { lit: false, ..c }), true);
            // `placeLiquid` dowses one that was burning; one placed in water
            // never lit.
            if side_effects && campfire_of(old).is_some_and(|previous| previous.lit) {
                self.campfire_dowsed(p, c.signal);
            }
        }
    }

    /// `CampfireBlock.updateShape` from below: a hay bale makes it a signal fire.
    pub(super) fn update_campfire_signal(&mut self, p: IVec3) {
        let Some(c) = self.get_block(p).and_then(campfire_of) else { return };
        let signal = self.get_block(p - IVec3::Y).is_some_and(smoke_source);
        if signal != c.signal {
            self.edit_exact(p, campfire(Campfire { signal, ..c }), true);
        }
    }

    pub(super) fn campfires_to_string(&self) -> String {
        self.utilities
            .campfires
            .iter()
            .map(|(p, s)| format!("c{},{},{}={}", p.x, p.y, p.z, s.serialize()))
            .collect::<Vec<_>>()
            .join("|")
    }

    pub(super) fn load_campfire(&mut self, pos: IVec3, text: &str) {
        if let Some(slots) = Slots::deserialize(text)
            && !slots.is_empty()
        {
            self.utilities.campfires.insert(pos, slots);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// v1.7 Track 1: a slot's recipe time (`CookingTotalTimes`) is saved
    /// when it isn't the built-in 600; older saves read as 600.
    #[test]
    fn slots_save_each_recipe_time() {
        let mut s = Slots::default();
        s.items[0] = Some(Stack::new(Item::STICK, 1));
        s.progress[0] = 30;
        s.total[0] = 40;
        s.items[2] = Some(Stack::new(Item::DIAMOND, 1));
        s.progress[2] = 599;
        let text = s.serialize();
        assert!(text.contains("/30/40") && !text.contains("/599/"), "{text}");
        assert_eq!(Slots::deserialize(&text), Some(s));
        let old = text.replace("/30/40", "/30");
        let back = Slots::deserialize(&old).unwrap();
        assert_eq!((back.progress[0], back.total[0]), (30, COOK_TICKS));
        assert_eq!(Slots::deserialize("x"), None);
    }

    /// Placing food sets the slot's time from its recipe.
    #[test]
    fn placed_food_takes_its_recipe_time() {
        use std::sync::Arc;
        let mut w = World::new_headless(Arc::new(crate::world::terrain::Generator::new(5)), Default::default(), 2);
        for y in w.generator.dimension.chunk_rows() {
            w.insert_chunk(IVec3::new(0, y, 0), Arc::new(crate::world::chunk::ChunkData::Uniform(Block::AIR)), false);
        }
        let p = IVec3::new(3, 110, 3);
        w.set_block(p, super::super::CAMPFIRE);
        assert!(w.campfire_place_food(p, Item::RAW_BEEF));
        assert!(!w.campfire_place_food(p, Item::STICK));
        let slots = w.campfire_slots(p).unwrap();
        assert_eq!((slots.items[0].map(|s| s.item), slots.total[0]), (Some(Item::RAW_BEEF), COOK_TICKS));
    }
}
