//! Actor-owned continuous brushing, used by desktop/controller/LAN/CLI.
use super::PlayerSession;
use super::events::{Fact, Trigger};
use super::hands::Hand;
use crate::{inventory::HOTBAR_SLOTS, item::Item, world::World};
/// One brush stroke (Java `BrushItem.onUseTick` at use ticks 5, 15, ...):
/// the targeted cell, its block before the stroke, and whether the stroke
/// finished extracting a suspicious block (level event 3008).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stroke {
    pub pos: glam::IVec3,
    pub block: crate::world::block::Block,
    pub completed: bool,
}
/// Java spawns `nextInt(7, 12)` dust particles per stroke; this is its mean.
const DUST_PARTICLES: usize = 9;
#[derive(Default)]
pub(super) struct State {
    slot: Option<usize>,
    off: bool,
    ticks: u32,
}
impl PlayerSession {
    /// `PLAYER_GENERATES_CONTAINER_LOOT` for the chest at `pos`, about to open.
    /// v1.10 Track 7: `unpackLootTable(player)`: a loot table the container
    /// (or both halves of a double chest) still has rolls now, with this
    /// player (holding `selected`) as `THIS_ENTITY` and their luck.
    pub fn unpack_loot(&mut self, world: &mut World, pos: glam::IVec3, selected: usize) {
        if !self.mode.can_interact()
            || world.chest(pos).is_none()
            || !world.may_unlock(pos, self.inventory.get(selected).as_ref(), false)
            || (world.get_block(pos).and_then(crate::world::double_chest::state).is_some() && !world.chest_opens(pos))
        {
            return;
        }
        let (first, second) = world.chest_halves(pos);
        for p in [Some(first), second].into_iter().flatten() {
            if world.has_container_loot(p) {
                self.generate_container_loot(world, p, selected);
            } else if let Some(id) = world.unpack_loot(p) {
                // Already populated bastion chests remember their first opener.
                self.record(Fact { id, ..Trigger::PlayerGeneratesContainerLoot.fact() });
            }
        }
    }

    /// One authorized player roll. Mining a shulker box also takes this
    /// path, without the lock and lid checks for opening a screen.
    pub(super) fn generate_container_loot(&mut self, world: &mut World, pos: glam::IVec3, selected: usize) {
        if !self.mode.can_interact() || !world.has_container_loot(pos) {
            return;
        }
        let this = self.loot_view(selected);
        let opener = crate::world::container_loot::Opener { this: &this, luck: self.luck() };
        if let Some(id) = world.unpack_container_loot(pos, Some(&opener)) {
            // The advancement reader uses bare names for the default namespace.
            let id = id.strip_prefix("minecraft:").unwrap_or(&id).to_owned();
            self.record(Fact { id, ..Trigger::PlayerGeneratesContainerLoot.fact() });
        }
    }

    pub fn brushing(&self) -> bool {
        self.brushing.slot.is_some()
    }
    /// The brushing slot, whether the off-hand's brush does it, and the
    /// ticks so far.
    pub(super) fn brush_use(&self) -> Option<(usize, bool, u32)> {
        self.brushing.slot.map(|slot| (slot, self.brushing.off, self.brushing.ticks))
    }
    pub fn start_brushing(&mut self, slot: usize, world: &World) -> bool {
        if self.brushing() {
            return true;
        }
        if slot >= HOTBAR_SLOTS || !self.mode.can_interact() || self.vitals.is_dead() || self.sleeping.is_some() {
            return false;
        }
        let Some((hand, _)) = self.hand_for_use(slot, world, |s| s.item == Item::BRUSH) else {
            return false;
        };
        self.brush_in_hand(slot, world, self.player.sneaking, hand == Hand::Off)
    }

    /// The click chain has already chosen the hand. Use its sneak state
    /// even when the player's next movement tick hasn't run yet.
    pub(super) fn brush_in_hand(&mut self, slot: usize, world: &World, sneaking: bool, off: bool) -> bool {
        if self.brushing() {
            return true;
        }
        if !self.can_brush(slot, world, sneaking) {
            return false;
        }
        self.brushing = State { slot: Some(slot), off, ticks: 0 };
        true
    }

    /// `BrushItem.useOn` needs a block. In air the other hand gets its turn.
    pub(super) fn can_brush(&self, slot: usize, world: &World, sneaking: bool) -> bool {
        self.block_target(world).is_some_and(|(pos, _)| !self.spawn_protects(pos))
            && !self.block_takes_use(slot, world, sneaking)
    }

    pub fn cancel_brushing(&mut self) {
        self.brushing = State::default();
    }
    /// Java BrushItem strokes at use ticks 5,15,...; block cooldown also
    /// prevents two players accelerating extraction. Returns the stroke.
    pub fn tick_brushing(&mut self, slot: usize, using: bool, world: &mut World) -> Option<Stroke> {
        let held = if self.brushing.off { self.inventory.offhand } else { self.inventory.get(slot) };
        if !using
            || self.brushing.slot != Some(slot)
            || held.is_none_or(|s| s.item != Item::BRUSH)
            || !self.mode.can_interact()
            || self.vitals.is_dead()
            || self.sleeping.is_some()
        {
            self.cancel_brushing();
            return None;
        }
        let Some((pos, face)) = self.block_target(world).filter(|(pos, _)| !self.spawn_protects(*pos)) else {
            self.cancel_brushing();
            return None;
        };
        self.brushing.ticks += 1;
        if self.brushing.ticks > 200 {
            self.cancel_brushing();
            return None;
        }
        if self.brushing.ticks % 10 != 5 {
            return None;
        }
        let block = world.get_block(pos).unwrap_or(crate::world::block::Block::AIR);
        // Dust off the brushed face for any block (`spawnDustParticles`).
        for _ in 0..DUST_PARTICLES {
            world.particles.push(crate::particles::Request::Hit { cell: pos, block, face });
        }
        let table = world.buried_table(pos);
        let completed = world.brush_block(pos, face);
        // `BrushableBlockEntity.unpackLootTable`, on the first stroke.
        if let Some(id) = table.filter(|_| world.buried_table(pos).is_none()) {
            self.record(Fact { id: id.into(), ..Trigger::PlayerGeneratesContainerLoot.fact() });
        }
        if completed && !self.mode.is_creative() {
            if self.brushing.off {
                self.inventory.swap_offhand(slot);
                self.inventory.wear(slot, 1);
                self.inventory.swap_offhand(slot);
            } else {
                self.inventory.wear(slot, 1);
            }
        }
        Some(Stroke { pos, block, completed })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        entity::{Entities, PlayerId},
        inventory::Stack,
        session::interact::{UseContext, Used},
        world::{
            archaeology::{SAND, Table},
            block::Block,
            chunk::ChunkData,
            terrain::Generator,
        },
    };
    use glam::{DVec3, IVec3};
    use std::sync::Arc;

    #[test]
    fn spectator_and_failed_opens_never_roll_and_the_first_opener_gets_each_trigger_once() {
        use crate::rules::GameMode;
        use crate::session::events::PlayerEvent;
        use crate::world::{block::Facing, double_chest as dc};

        let left = IVec3::new(8, 145, 8);
        let right = left + IVec3::X;
        let mut w = World::new_headless(Arc::new(Generator::new(42)), Default::default(), 2);
        w.load_test_column(glam::IVec2::ZERO, 0);
        for (p, ty, components) in [
            (
                left,
                dc::ChestType::Left,
                r#"chest[container_loot={loot_table:"minecraft:chests/simple_dungeon",seed:7}]"#,
            ),
            (
                right,
                dc::ChestType::Right,
                r#"chest[lock={items:"stick"},container_loot={loot_table:"minecraft:chests/bastion_treasure",seed:8}]"#,
            ),
        ] {
            w.set_block(p, dc::block(dc::ChestState { kind: dc::Kind::Plain, facing: Facing::North, ty, wet: false }));
            w.apply_item_components(p, &crate::agent::item_argument::parse(components).unwrap());
        }
        let mut s = PlayerSession::new(PlayerId::HOST, DVec3::new(6.5, 144., 8.5));
        let mut entities = Entities::new(42);
        let mut open = |s: &mut PlayerSession, w: &mut World| {
            let ctx = UseContext { sneaking: false, others: &[], spare_block: false };
            s.use_held(0, w, &mut entities, &ctx).unwrap().unwrap().used
        };
        s.set_mode(GameMode::Spectator);
        assert_eq!(open(&mut s, &mut w), Used::LootPending);
        s.unpack_loot(&mut w, left, 0);
        assert!(w.lock_sounds.is_empty() && s.events.is_empty());
        s.set_mode(GameMode::Survival);
        assert_eq!(open(&mut s, &mut w), Used::Locked { cell: left });
        assert_eq!(w.lock_sounds.len(), 1);
        s.inventory.slots[0] = Some(Stack::new(Item::STICK, 1));
        w.set_block(right + IVec3::Y, Block::STONE);
        assert!(!matches!(open(&mut s, &mut w), Used::Screen { .. }));
        assert!(w.has_container_loot(left) && w.has_container_loot(right));
        assert!(w.chest(left).unwrap().slots.iter().all(Option::is_none));
        w.set_block(right + IVec3::Y, Block::AIR);
        for _ in 0..2 {
            assert!(matches!(open(&mut s, &mut w), Used::Screen { cell, .. } if cell == left));
        }
        let ids: Vec<_> = s
            .events
            .iter()
            .filter_map(|e| match e {
                PlayerEvent::Trigger(f) if f.trigger == Trigger::PlayerGeneratesContainerLoot => Some(f.id.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(ids, ["chests/bastion_treasure", "chests/simple_dungeon"]);
        assert!(!w.has_container_loot(left) && !w.has_container_loot(right));
        assert!(w.chest(left).unwrap().slots.iter().any(Option::is_some));
        let before = w.chests_to_string();
        s.events.clear();
        s.inventory.slots[0] = None;
        s.set_mode(GameMode::Spectator);
        assert!(matches!(open(&mut s, &mut w), Used::Screen { cell, .. } if cell == left));
        assert!(s.events.is_empty(), "a spectator only views the screen");
        assert_eq!(w.chests_to_string(), before);
        assert_eq!(w.lock_sounds.len(), 1);
    }

    #[test]
    fn both_hands_use_ticks_five_through_ninety_five_and_wear_only_on_completion() {
        for off in [false, true] {
            let mut w = World::new_remote(Arc::new(Generator::new(42)), 2);
            w.receive_chunk(IVec3::new(0, 4, 0), Arc::new(ChunkData::Uniform(Block::AIR)));
            let at = IVec3::new(8, 145, 8);
            w.set_block(at - IVec3::Y, Block::STONE);
            w.set_block(at, SAND);
            w.set_archaeology_loot(at, Table::Cold, 42);
            let mut s = PlayerSession::new(PlayerId(1), DVec3::new(6.5, 144., 8.5));
            if off {
                s.inventory.offhand = Some(Stack::new(Item::BRUSH, 1));
            } else {
                s.inventory.slots[0] = Some(Stack::new(Item::BRUSH, 1));
            }
            let mut e = Entities::new(42);
            let used = s
                .use_held(0, &mut w, &mut e, &UseContext { sneaking: false, others: &[], spare_block: false })
                .unwrap()
                .unwrap();
            assert_eq!(used.used, Used::BrushStarted);
            for tick in 1..=95 {
                w.maps.game_ticks = tick;
                let stroke = s.tick_brushing(0, true, &mut w);
                assert_eq!(stroke.is_some(), tick % 10 == 5);
                if tick == 5 {
                    let dust = w.particles.drain().filter(|r| matches!(r, crate::particles::Request::Hit { .. }));
                    assert_eq!(dust.count(), DUST_PARTICLES, "each stroke dusts the brushed face");
                }
                if tick == 95 {
                    assert_eq!(stroke.map(|s| (s.pos, s.completed)), Some((at, true)));
                    assert!(w.particles.drain().any(|r| matches!(r, crate::particles::Request::Break { .. })));
                }
                if tick < 95 {
                    assert!(crate::world::archaeology::decode(w.get_block(at).unwrap()).is_some());
                }
            }
            assert_eq!(w.get_block(at), Some(Block::SAND));
            let held = if off { s.inventory.offhand } else { s.inventory.get(0) }.unwrap();
            assert_eq!(held.damage, 1);
            assert_eq!(w.drops.len(), 1);
            s.tick_brushing(0, false, &mut w);
            assert!(!s.brushing());
        }
    }
    #[test]
    fn cli_held_use_extracts_the_same_reward_without_food() {
        use crate::agent::{Agent, Command};
        let mut w = World::new_remote(Arc::new(Generator::new(42)), 2);
        w.receive_chunk(IVec3::new(0, 4, 0), Arc::new(ChunkData::Uniform(Block::AIR)));
        let at = IVec3::new(8, 145, 8);
        w.set_block(at - IVec3::Y, Block::STONE);
        w.set_block(IVec3::new(6, 143, 8), Block::STONE);
        w.set_block(at, SAND);
        w.set_archaeology_loot(at, Table::Cold, 42);
        let mut cli = Agent::new(DVec3::new(6.5, 144., 8.5));
        cli.session.inventory.slots[0] = Some(Stack::new(Item::BRUSH, 1));
        let mut e = Entities::new(42);
        cli.execute(Command::Eat, &mut w, &mut e, &[]).unwrap();
        for tick in 1..=95 {
            w.maps.game_ticks = tick;
            cli.tick(&mut w, &mut e);
        }
        assert_eq!(w.get_block(at), Some(Block::SAND));
        assert_eq!(cli.session.inventory.get(0).unwrap().damage, 1);
        assert_eq!(w.drops.len(), 1);
        assert_eq!(cli.session.vitals.hunger.food, 20.);
        cli.execute(Command::Run(Default::default(), 1, false), &mut w, &mut e, &[]).unwrap();
        assert!(!cli.session.brushing(), "a replacement movement/wait command releases the brush");
        assert!(!cli.session.using_item(), "cancelled brushing must not keep movement slowed");
    }
    #[test]
    fn spawn_protection_stops_a_held_brush_before_its_first_stroke() {
        let mut w = World::new_remote(Arc::new(Generator::new(42)), 2);
        w.receive_chunk(IVec3::new(0, 4, 0), Arc::new(ChunkData::Uniform(Block::AIR)));
        let at = IVec3::new(8, 145, 8);
        w.set_block(at - IVec3::Y, Block::STONE);
        w.set_block(at, SAND);
        w.set_archaeology_loot(at, Table::Cold, 42);
        let mut s = PlayerSession::new(PlayerId(1), DVec3::new(6.5, 144., 8.5));
        s.inventory.slots[0] = Some(Stack::new(Item::BRUSH, 1));
        s.protected_spawn = Some((at, 16));
        assert!(!s.start_brushing(0, &w));
        s.protected_spawn = None;
        assert!(s.start_brushing(0, &w));
        for _ in 0..4 {
            assert!(s.tick_brushing(0, true, &mut w).is_none());
        }
        s.protected_spawn = Some((at, 16));
        assert!(s.tick_brushing(0, true, &mut w).is_none());
        assert!(!s.brushing());
        assert!(w.buried_table(at).is_some());
        assert_eq!(w.get_block(at), Some(SAND));
        assert!(w.drops.is_empty());
    }

    #[test]
    fn brush_in_air_passes_to_offhand_shield() {
        let mut w = World::new_remote(Arc::new(Generator::new(42)), 2);
        w.receive_chunk(IVec3::new(0, 4, 0), Arc::new(ChunkData::Uniform(Block::AIR)));
        let mut s = PlayerSession::new(PlayerId(1), DVec3::new(6.5, 144., 8.5));
        s.inventory.slots[0] = Some(Stack::new(Item::BRUSH, 1));
        s.inventory.offhand = Some(Stack::new(Item::SHIELD, 1));
        assert!(!s.start_brushing(0, &w));
        assert!(s.start_blocking(0, &w));
        assert_eq!(s.shield_hand(0, &w), Some(crate::session::hands::Hand::Off));
    }
}
