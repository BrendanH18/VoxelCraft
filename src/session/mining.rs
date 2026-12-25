//! Actor-owned mining progress and block destruction; adapters present outcomes.
//!
//! Timing follows Java's client `MultiPlayerGameMode` start/continue split as
//! driven by `Minecraft.startAttack`/`continueAttack`: the first held tick
//! starts (and, in Creative or for an instant block, destroys) and then
//! continues in the same tick; later ticks continue. A destroy delay of five
//! ticks follows every Creative destruction and every completed timed
//! Survival destruction. Destruction itself follows the server's
//! `ServerPlayerGameMode.destroyBlock`.
use super::{PlayerSession, events::PlayerEvent};
use crate::{
    enchant::Enchantment,
    entity::{Entities, PlayerId},
    inventory::{HOTBAR_SLOTS, Stack},
    item::Item,
    mining,
    particles::Request,
    rules::GameRules,
    simulation::survival,
    world::{World, block::Block, overworld_blocks},
};
use glam::IVec3;

/// Java's `MultiPlayerGameMode.destroyDelay` after a Creative or completed timed destruction.
pub const DESTROY_DELAY_TICKS: u8 = 5;

/// Java `ServerPlayerGameMode.handleBlockBreakAction` accepts a stop-destroy
/// only when the server's own progress (`getDestroyProgress * (ticks + 1)`) reaches this.
pub const SERVER_DESTROY_TOLERANCE: f32 = 0.7;

#[derive(Default)]
pub(super) struct State {
    /// Java's `destroyBlockPos` and `destroyingItem`; the block state is not part of the key.
    target: Option<(IVec3, Option<Stack>)>,
    progress: f32,
    /// The attack input has been held since the last release (start already ran).
    held: bool,
    /// Remaining destroy-delay ticks; survives release like Java's field.
    delay: u8,
    /// Server `gameTicks - destroyProgressStart`: held ticks since the target started.
    age: u32,
    /// Server `hasDelayedDestroy`: a rejected stop-destroy's position and
    /// `delayedTickStart` (the server tick its destroying started).
    delayed: Option<(IVec3, u32)>,
    /// v1.0 R2: server `gameTicks`, counted once a tick by
    /// [`PlayerSession::tick_server_destroy`] from the player's arrival or
    /// respawn (a new `ServerPlayerGameMode`). Not saved, as in Java.
    game_ticks: u32,
    /// Server `destroyProgressStart`: `game_ticks` when the target started.
    start_tick: u32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Outcome {
    Hit {
        player: PlayerId,
        cell: IVec3,
        block: Block,
        progress: f32,
    },
    Broken {
        player: PlayerId,
        cell: IVec3,
        block: Block,
        tool_broken: Option<Item>,
    },
    TeleportedEgg {
        player: PlayerId,
        destination: Option<IVec3>,
    },
    DebugStick {
        player: PlayerId,
        feedback: super::debug_stick::Feedback,
    },
    /// A destroy-delay tick: the held input neither progresses nor destroys.
    Delayed {
        player: PlayerId,
        remaining: u8,
    },
}

/// Java's `ItemStack.isSameItemSameComponents`: item and components, not count.
fn same_item(a: Option<Stack>, b: Option<Stack>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(a), Some(b)) => Stack { count: 1, ..a } == Stack { count: 1, ..b },
        _ => false,
    }
}

impl PlayerSession {
    /// Releases the attack input (Java `stopDestroyBlock`): progress is lost,
    /// but a pending destroy delay is kept.
    pub fn cancel_mining(&mut self) {
        let State { delay, delayed, game_ticks, .. } = self.mining;
        self.mining = State { delay, delayed, game_ticks, ..State::default() };
    }

    /// v1.0 R2: a respawn's new `ServerPlayerGameMode`: no delayed destroy
    /// and the server's tick count from zero. The client's destroy delay
    /// (`MultiPlayerGameMode`) carries over.
    pub(super) fn reset_server_mining(&mut self) {
        self.mining = State { delay: self.mining.delay, ..State::default() };
    }

    /// Remaining destroy-delay ticks.
    pub fn mining_delay(&self) -> u8 {
        self.mining.delay
    }

    pub fn breaking(&self, world: &World) -> Option<(IVec3, f32)> {
        let (pos, _) = self.mining.target?;
        let present = world.get_block(pos).is_some_and(|b| b != Block::AIR);
        (present && self.mining.progress > 0.).then_some((pos, self.mining.progress.min(1.)))
    }

    /// Validate and advance one fixed tick of held attack input against a
    /// raycast the engine computes. Call once per tick while held and
    /// [`PlayerSession::cancel_mining`] on release.
    pub fn tick_mining(
        &mut self,
        slot: usize,
        world: &mut World,
        entities: &mut Entities,
        rules: &GameRules,
    ) -> Result<Outcome, &'static str> {
        self.tick_mining_with_sneak(slot, world, entities, rules, self.player.sneaking)
    }

    /// A button press can precede this tick's movement. Use the current
    /// secondary action key for a debug stick's selection direction.
    pub fn tick_mining_with_sneak(
        &mut self,
        slot: usize,
        world: &mut World,
        entities: &mut Entities,
        rules: &GameRules,
        sneaking: bool,
    ) -> Result<Outcome, &'static str> {
        if !(self.mode.can_build() || self.mode == crate::rules::GameMode::Adventure)
            || self.vitals.is_dead()
            || self.sleeping.is_some()
        {
            return Err("player cannot mine now");
        }
        // v1.0 R15b: `startAttack` (which starts breaking) refuses while
        // steering a boat; a break already under way continues.
        if self.player.hands_busy && !self.mining.held {
            return Err("hands are busy steering");
        }
        if slot >= HOTBAR_SLOTS {
            return Err("selected slot out of range");
        }
        let feet = self.player.pos.floor().as_ivec3();
        if !self.player.pos.is_finite()
            || !self.player.yaw.is_finite()
            || !self.player.pitch.is_finite()
            || !world.is_loaded(feet)
            || !world.is_loaded(feet - IVec3::Y)
        {
            return Err("player terrain or view is unavailable");
        }
        let held = self.inventory.get(slot);
        if held.is_some_and(|s| s.count == 0 || s.count > s.max()) {
            return Err("invalid held stack");
        }
        if self.interaction_pick(world, entities, slot) != super::interact::InteractionPick::Clear {
            self.cancel_mining();
            return Err("an interaction is in front of the block");
        }
        // Held input survives a missed ray or adapter error. Re-aiming is a
        // continue, not a new press; a changed target starts at zero.
        let started = !std::mem::replace(&mut self.mining.held, true);
        let (pos, face) = if held.is_some_and(|s| s.item == crate::item::Item::SCAFFOLDING) {
            world
                .raycast_scaffolding(self.player.eye(), self.player.forward().as_dvec3(), self.block_reach())
                .map(|h| (h.cell, h.normal))
        } else if held.is_some_and(|s| s.item == Item::DEBUG_STICK) && self.debug_stick_occluded(world, entities, slot)
        {
            None
        } else {
            self.block_target_with(world, slot)
        }
        .ok_or("no block in reach")?;
        // v1.7 Track 5 (DEF-03): `mayInteract`: nothing outside the world
        // border breaks (`startDestroyBlock`).
        if !world.border.contains_block(pos) {
            return Err("that block is outside the world border");
        }
        if self.spawn_protects(pos) {
            self.cancel_mining();
            return Err("that block is under spawn protection");
        }
        let block = world.get_block(pos).ok_or("target is unloaded")?;
        // v1.1 Track 5: `blockActionRestricted`: an Adventure player breaks
        // only what the main hand's `can_break` names
        // (`MultiPlayerGameMode.startDestroyBlock`/`continueDestroyBlock`).
        if !self.may_break_block_at(world, pos, held) {
            return Err("this game mode cannot break that block");
        }
        let creative = self.mode.is_creative();
        // Java `Item.canDestroyBlock`: tools without `can_destroy_blocks_in_creative`.
        // The debug stick gets the same press/repeat timing as a break,
        // but intercepts the actual destruction below.
        if creative && held.is_some_and(|s| s.item != Item::DEBUG_STICK && !mining::stack_destroys_in_creative(&s)) {
            return Err("held item cannot break blocks in Creative");
        }
        if started {
            // `startDestroyBlock`, then `continueDestroyBlock` in the same tick.
            if creative {
                let out = self.destroy((pos, block), slot, world, entities, rules, sneaking);
                self.mining.delay = DESTROY_DELAY_TICKS - 1;
                return Ok(out);
            }
            if let Some(out) = self.start(pos, block, held, slot, world, entities, rules) {
                return Ok(out);
            }
        } else if self.mining.delay == 0 && !creative && !self.same_target(pos, held) {
            // A changed position or item restarts without progress this tick.
            return Ok(match self.start(pos, block, held, slot, world, entities, rules) {
                Some(out) => out,
                None => Outcome::Hit { player: self.id, cell: pos, block, progress: 0. },
            });
        }
        if self.mining.delay > 0 {
            self.mining.delay -= 1;
            return Ok(Outcome::Delayed { player: self.id, remaining: self.mining.delay });
        }
        if creative {
            self.mining.delay = DESTROY_DELAY_TICKS;
            return Ok(self.destroy((pos, block), slot, world, entities, rules, sneaking));
        }
        let digger = mining::Digger {
            held,
            helmet: self.inventory.armor[0].map_or(Default::default(), |s| s.enchants),
            eyes_in_water: self.player.head_in_water(world),
            on_ground: self.player.on_ground || self.player.flying,
            attrs: self.dig_attributes(held),
        };
        let effects = &self.vitals.effects;
        let rate = mining::dig_progress_with(block, digger, effects.dig_speed_factor(), effects.mining_factor());
        self.mining.progress += rate;
        let age = self.mining.age;
        self.mining.age += 1;
        if self.mining.progress < 1. {
            world.particles.push(Request::Hit { cell: pos, block, face });
            return Ok(Outcome::Hit { player: self.id, cell: pos, block, progress: self.mining.progress });
        }
        self.mining.progress = 0.;
        self.mining.delay = DESTROY_DELAY_TICKS;
        if rate * ((age + 1) as f32) < SERVER_DESTROY_TOLERANCE {
            // The server disagrees (the rate fell since the start): the block
            // stays, and the server destroys it once its own progress reaches 1.
            if self.mining.delayed.is_none() {
                self.mining.delayed = Some((pos, self.mining.start_tick));
            }
            self.mining.target = None;
            return Ok(Outcome::Hit { player: self.id, cell: pos, block, progress: 0. });
        }
        Ok(self.destroy((pos, block), slot, world, entities, rules, sneaking))
    }

    /// v1.0 R2: server `ServerPlayerGameMode.tick`, once every tick whatever
    /// the attack input, after the tick's mining action (the client's
    /// packets come first): count `gameTicks`, then destroy a block whose
    /// stop-destroy was rejected once its progress reaches one:
    /// `getDestroyProgress * (gameTicks - delayedTickStart + 1)`, the ticks
    /// since the destroying started (v1.9 Track 6: Java 26.4's fix; 26.3
    /// passed `delayedTickStart` itself, so a destroy started late enough in
    /// the session finished on the next tick and an early one waited for a
    /// faster rate). `slot` is the selected hotbar slot (Java's main hand).
    /// Adapters call it once a tick for every player.
    pub fn tick_server_destroy(
        &mut self,
        slot: usize,
        world: &mut World,
        entities: &mut Entities,
        rules: &GameRules,
    ) -> Option<Outcome> {
        self.mining.game_ticks = self.mining.game_ticks.wrapping_add(1);
        let (pos, start) = self.mining.delayed?;
        let block = world.get_block(pos);
        if block.is_some_and(|b| b == Block::AIR) || self.spawn_protects(pos) {
            self.mining.delayed = None;
            return None;
        }
        // An unloaded block (Java would load it) and a player who can't act
        // now keep the destroy waiting.
        let block = block?;
        if self.vitals.is_dead() || slot >= HOTBAR_SLOTS {
            return None;
        }
        let held = self.inventory.get(slot);
        // v1.1 Track 5: `ServerPlayerGameMode.destroyBlock`'s
        // `blockActionRestricted`.
        if !self.may_break_block_at(world, pos, held) {
            return None;
        }
        let digger = mining::Digger {
            held,
            helmet: self.inventory.armor[0].map_or(Default::default(), |s| s.enchants),
            eyes_in_water: self.player.head_in_water(world),
            on_ground: self.player.on_ground || self.player.flying,
            attrs: self.dig_attributes(held),
        };
        let effects = &self.vitals.effects;
        let rate = mining::dig_progress_with(block, digger, effects.dig_speed_factor(), effects.mining_factor());
        let elapsed = self.mining.game_ticks.wrapping_sub(start);
        if rate * (elapsed as f32 + 1.) < 1. {
            return None;
        }
        self.mining.delayed = None;
        Some(self.destroy((pos, block), slot, world, entities, rules, self.player.sneaking))
    }

    /// Whether a rejected stop-destroy is waiting for the server's progress.
    pub fn delayed_destroy(&self) -> Option<IVec3> {
        self.mining.delayed.map(|(pos, _)| pos)
    }

    fn same_target(&self, pos: IVec3, held: Option<Stack>) -> bool {
        self.mining.target.is_some_and(|(p, item)| p == pos && same_item(item, held))
    }

    /// Survival `startDestroyBlock`: attack the block, then destroy an
    /// instant block (no delay) or begin tracking a timed one at zero.
    #[allow(clippy::too_many_arguments)]
    fn start(
        &mut self,
        pos: IVec3,
        block: Block,
        held: Option<Stack>,
        slot: usize,
        world: &mut World,
        entities: &mut Entities,
        rules: &GameRules,
    ) -> Option<Outcome> {
        if block == Block::DRAGON_EGG
            && let Some(destination) = world.teleport_egg(pos)
        {
            self.mining.target = None;
            self.mining.progress = 0.;
            return Some(Outcome::TeleportedEgg { player: self.id, destination: Some(destination) });
        }
        world.strike_redstone_ore(pos);
        let block = world.get_block(pos).unwrap_or(block);
        let digger = mining::Digger {
            held,
            helmet: self.inventory.armor[0].map_or(Default::default(), |s| s.enchants),
            eyes_in_water: self.player.head_in_water(world),
            on_ground: self.player.on_ground || self.player.flying,
            attrs: self.dig_attributes(held),
        };
        let effects = &self.vitals.effects;
        if mining::dig_progress_with(block, digger, effects.dig_speed_factor(), effects.mining_factor()) >= 1. {
            self.mining.target = None;
            self.mining.progress = 0.;
            return Some(self.destroy((pos, block), slot, world, entities, rules, self.player.sneaking));
        }
        self.mining.target = Some((pos, held));
        self.mining.progress = 0.;
        self.mining.age = 0;
        self.mining.start_tick = self.mining.game_ticks;
        None
    }

    /// Server `destroyBlock`: partner removal, removal, Survival wear and,
    /// with the correct tool, `playerDestroy` drops, XP and exhaustion.
    fn destroy(
        &mut self,
        (pos, block): (IVec3, Block),
        slot: usize,
        world: &mut World,
        entities: &mut Entities,
        rules: &GameRules,
        sneaking: bool,
    ) -> Outcome {
        let held = self.inventory.get(slot);
        // `DebugStickItem.canDestroyBlock` always returns false, even in
        // Survival or after changing tools during a delayed destroy.
        if held.is_some_and(|s| s.item == Item::DEBUG_STICK) {
            self.mining.target = None;
            self.mining.progress = 0.;
            let feedback = self.debug_stick(slot, world, pos, super::debug_stick::Action::Select, sneaking);
            return Outcome::DebugStick { player: self.id, feedback };
        }
        // v1.13 Track 5: a mod can refuse it before anything has changed. The
        // block stays, as when the server disagrees with the digging.
        if self.refuses_break(pos, block, held) {
            self.mining.target = None;
            self.mining.progress = 0.;
            self.mining.delay = DESTROY_DELAY_TICKS;
            return Outcome::Hit { player: self.id, cell: pos, block, progress: 0. };
        }
        let survival = self.mode.is_survival();
        let drops = survival && rules.bool("block_drops");
        let harvest = mining::harvests(block, held.as_ref());
        let tool = held.map_or(Default::default(), |s| s.active_enchants());
        let melts = survival
            && (block == Block::ICE || crate::world::frosted_ice::owns(block.0))
            && !tool.has(Enchantment::SilkTouch)
            && !world.generator.dimension.water_evaporates()
            && world.get_block(pos - IVec3::Y).is_some_and(crate::content::mining::ice_support);
        // `playerWillDestroy`: doors without the correct tool (or in Creative)
        // and Creative double plants remove their lower half without a drop.
        let below = pos - IVec3::Y;
        let lower = world.get_block(below);
        let door_lower = lower.filter(|b| block.is_door_upper() && b.is_door() && !b.is_door_upper());
        let plant_lower = overworld_blocks::double_of(block)
            .or_else(|| crate::world::sniffer_plants::double(block))
            .filter(|&(base, upper)| upper && lower == Some(base))
            .map(|(base, _)| base);
        let silent_lower = (door_lower.is_some() && (!survival || !harvest)) || (plant_lower.is_some() && !survival);
        // `preventDropFromBottomPart` removes the lower half first with flags 35
        // (suppress drops); only that removal's neighbor updates are silent.
        if silent_lower {
            world.set_tile_drops(false);
            world.set_block(below, Block::AIR);
        }
        // `AbstractBedBlock.playerWillDestroy`: a Creative player breaking a
        // straw bed's foot takes its head away first, without a drop.
        if !survival && let Some(head) = crate::world::colour_blocks::straw_bed::head_of(world, pos) {
            world.set_tile_drops(false);
            world.set_block(head, Block::AIR);
        }
        // Neighbor drops use the same gamerule.
        world.set_tile_drops(rules.bool("block_drops"));
        if held.is_some_and(|s| s.item == Item::SHEARS) && crate::world::gadgets::is_tripwire(block) {
            world.disarm_tripwire(pos);
            // `TripWireBlock.playerWillDestroy`: shears post `shear` first.
            world.emit_block_event(
                pos,
                crate::world::vibration::GameEvent::Shear,
                crate::world::vibration::EventSource::player(self.id, self.player.sneaking),
                None,
            );
        }
        // `Block.playerWillDestroy`: the vibration names the broken block.
        world.emit_game_event(
            pos.as_dvec3() + glam::DVec3::splat(0.5),
            crate::world::vibration::GameEvent::BlockDestroy,
            crate::world::vibration::EventSource::player(self.id, self.player.sneaking),
            Some(block),
        );
        // `BeehiveBlock.playerDestroy`: only Silk Touch leaves the bees inside.
        if harvest && !self.mode.is_creative() && crate::world::bees::hive(block).is_some() {
            let silk = held.is_some_and(|s| s.active_enchants().has(crate::enchant::Enchantment::SilkTouch));
            let inside = world.beehive(pos).filter(|_| silk).map_or(0, |h| h.bees.iter().flatten().count());
            let mut fact = super::events::Trigger::BeeNestDestroyed.fact();
            (fact.at, fact.item, fact.count) = (Some((pos, block)), held, inside as u32);
            self.record(fact);
        }
        let hive_handled = world.mine_beehive(
            entities,
            pos,
            block,
            held,
            self.id,
            self.player.collision_shape().aabb(self.player.pos),
            drops && harvest,
        );
        let statue_handled = world.mine_copper_golem_statue(pos, drops && harvest);
        // ShulkerBoxBlock.playerWillDestroy: a player rolls the box before
        // its contents are copied to the drop. Creative tests isEmpty first
        // (no opener). Non-player removal still keeps an unrolled table.
        if crate::world::shulker_box::owns(block.0) && world.has_container_loot(pos) {
            if self.mode.is_creative() {
                world.read_chest(pos);
            } else {
                self.generate_container_loot(world, pos, slot);
            }
        }
        world.set_block(pos, if melts { Block::WATER } else { Block::AIR });
        // v0.16 Track B: `ShulkerBoxBlock.playerWillDestroy` drops a Creative
        // player's box when it holds something.
        if self.mode.is_creative() {
            world.creative_shulker_box_drop(pos, block);
        }
        if melts {
            world.particles.push(Request::Break { cell: pos, block });
        }
        if crate::entity::nether::guarded_by_piglins(block) {
            entities.piglins_notice(self.id, self.player.pos, false, world);
        }
        if let Some(lower) = door_lower
            && world.get_block(below) == Some(lower)
        {
            world.set_block(below, Block::AIR);
            if drops {
                world.spill_with_item(below, lower, held);
            }
        }
        if drops && harvest && !hive_handled && !statue_handled {
            world.spill_mined_by(
                pos,
                block,
                crate::datapack::game_loot::Break {
                    tool: held,
                    breaker: Some(self.player.pos),
                    player: Some(self.id),
                    ..Default::default()
                },
            );
            entities.drop_mined_xp(block, pos, tool);
            // v0.16 Track E: `InfestedBlock.spawnAfterBreak` (Survival,
            // `blockDrops`, no Silk Touch).
            if crate::world::infested::releases(block, tool) {
                world.released_silverfish.push(pos);
            }
        }
        if block.is_bed() {
            world.break_bed_partner(pos, block, drops);
        }
        let tool_broken = if survival {
            // v1.4: `ItemStack.mineBlock` counts anything with the `tool`
            // component; `Block.playerDestroy` counts the block.
            let wear = held.as_ref().and_then(mining::block_wear);
            if let Some(s) = held.filter(|_| wear.is_some()) {
                self.record(PlayerEvent::Used(s.item));
            }
            if harvest {
                self.record(PlayerEvent::Mined(block));
                self.vitals.hunger.exhaust(survival::EXHAUST_MINE);
            }
            held.filter(|_| block.hardness() > 0. && self.inventory.wear(slot, wear.unwrap_or(0))).map(|s| s.item)
        } else {
            None
        };
        self.tell_broken(pos, block, held);
        Outcome::Broken { player: self.id, cell: pos, block, tool_broken }
    }
}
