//! One player's hands on the desktop host: attack, mine, use, eat and draw a
//! bow through the shared session, with sounds and the hand swing.
//!
//! An [`Actor`] borrows the acting player's own session, [`Body`] and hand
//! animation alongside the shared world, so the host, controller seats and
//! LAN peers run the same code without swapping state. What only the owning
//! adapter can do (screens, beds, popups, damage) comes back as [`Request`]s.
use glam::DVec3;
use voxelcraft::world::vibration::GameEvent as ItemUse;

use crate::audio::{Audio, SoundSource, building::Cue as BuildingCue, sounds::Sound};
use crate::entity::Entities;
use crate::item::Item;
use crate::world::World;
use crate::world::block::Block;
use voxelcraft::rules::GameRules;
use voxelcraft::session::{
    PlayerSession,
    interact::{UseContext, Used},
    ranged::Shot,
};

use super::gamepad::Body;
use super::hand::HandAnim;
use super::{ACTION_REPEAT, EAT_TIME, bucket, capitalize, items};

#[cfg(test)]
mod tests;

/// Something the acting player's adapter must handle.
#[derive(Debug, PartialEq)]
pub(super) enum Request {
    /// A message about this player's hands.
    Popup(String),
    /// v1.11 Track 2: an overlay (action bar) message, in red: Java's
    /// `sendSpawnProtectionMessage`.
    Overlay(String),
    /// A literal action bar message for this player alone.
    ActionBar(String),
    /// A screen, bed, vehicle store or merchant to open for this player.
    Open(Used),
    /// Damage from something consumed (a harming potion), as magic.
    MagicDamage(f32),
    /// An attack's extra knockback stopped this player's sprint (`setSprinting(false)`).
    StopSprint,
    /// v1.0 round 2 R1: a mace smash or Wind Burst, which pushes the other
    /// players around it too.
    Smash(voxelcraft::session::combat::Smash),
    /// v1.0 round 2 R1: a spear jab's reach, which stabs the other players
    /// along it when PvP is on.
    Stab(voxelcraft::session::combat::JabReach),
    /// v1.1 Track 3: a charging spear's reach this tick, whose contact
    /// stabs the other players along it when PvP is on.
    Charge(voxelcraft::session::combat::ChargeReach),
    /// v1.0 second gap round R3: this player's sword swept round a mob or
    /// vehicle's box (`doSweepAttack`), which reaches other players too
    /// when PvP is on: the box, the charge and the weapon.
    Sweep { target_box: (glam::DVec3, glam::DVec3), strength: f32, held: Option<voxelcraft::inventory::Stack> },
}

pub(super) struct Actor<'a> {
    pub session: &'a mut PlayerSession,
    pub body: &'a mut Body,
    pub hand: &'a mut HandAnim,
    pub world: &'a mut World,
    pub entities: &'a mut Entities,
    pub audio: &'a mut Audio,
    pub gamerules: &'a GameRules,
    /// Sneaking builds against containers and beds instead of using them.
    pub sneaking: bool,
    pub sprinting: bool,
    /// Other players' positions, which block placement.
    pub others: &'a [DVec3],
    pub requests: Vec<Request>,
    /// v1.11 Track 2: a dedicated server's spawn protection for this
    /// player (the spawn and radius), from [`Game::spawn_protection_for`].
    pub protected_spawn: Option<(glam::IVec3, u32)>,
}

impl Actor<'_> {
    fn held(&self) -> Option<Item> {
        self.session.inventory.get(self.body.actions.selected).map(|s| s.item)
    }

    fn popup(&mut self, text: String) {
        self.requests.push(Request::Popup(text));
    }

    /// v1.11 Track 2: the block under the crosshair when spawn protection
    /// keeps this player from breaking or using it
    /// (`isUnderSpawnProtection`); with `tell`, Java's overlay message
    /// (`build.spawn_protection`).
    fn spawn_protected(&mut self, tell: bool) -> bool {
        let Some((spawn, radius)) = self.protected_spawn else { return false };
        let Some((cell, _)) = self.session.block_target_with(self.world, self.body.actions.selected) else {
            return false;
        };
        if !super::server_lists::under_spawn_protection(cell, spawn, radius, true, true, false) {
            return false;
        }
        if tell {
            self.requests
                .push(Request::Overlay(format!("{}, {}, {} is under spawn protection", cell.x, cell.y, cell.z)));
        }
        true
    }

    fn tool_broke(&mut self, item: Item) {
        self.popup(format!("{} broke", capitalize(item.name())));
        let eye = self.session.player.eye();
        // `LivingEntity.onEquippedItemBroken`: the item's break sound at the
        // player, `PLAYERS`, 0.8, `0.8 + r × 0.4` (R16: its own event).
        let at = self.session.player.pos;
        self.audio.play_event(voxelcraft::event_cues::Cue::ItemBreak, Some(at), None);
        // v1.0 gap Track 2g: `breakItem`'s five item particles.
        let forward = self.session.player.forward().as_dvec3();
        let seed = eye.x.to_bits() ^ eye.z.to_bits().rotate_left(21) ^ u64::from(item.0);
        for p in crate::particles::living_item_particles(item, eye, forward, 5, seed) {
            self.world.particles.push(p);
        }
    }

    /// v1.0 gap Track 2g: `Consumable.emitParticlesAndSounds`' item particles
    /// for food (drinks have none).
    fn eating_particles(&mut self, item: Item, count: u32, seed: u64) {
        let eye = self.session.player.eye();
        let forward = self.session.player.forward().as_dvec3();
        for p in crate::particles::living_item_particles(item, eye, forward, count, seed ^ eye.x.to_bits()) {
            self.world.particles.push(p);
        }
    }

    /// Attack/mine button pressed or released. `hit_player` is whether the
    /// press already struck another player (LAN PvP), which the host resolves.
    pub fn attack_button(&mut self, pressed: bool, hit_player: bool) {
        if !self.session.mode.can_interact() {
            return;
        }
        self.body.left_held = pressed;
        if pressed {
            self.hand.swing();
        }
        if !pressed {
            self.body.actions.breaking = None;
            self.session.cancel_mining();
            self.body.attack_held = false;
        } else if hit_player || self.attack() {
            self.body.attack_held = true;
            self.body.actions.breaking = None;
            self.session.cancel_mining();
        } else if self.spawn_protected(true) {
            // `handleBlockBreakAction`'s START_DESTROY_BLOCK under spawn
            // protection: no hit, no mining.
            self.session.cancel_mining();
        } else {
            // Creative debug selection goes straight to canDestroyBlock.
            // In particular, selecting a note block doesn't play it.
            if !(self.session.mode.is_creative() && self.held() == Some(Item::DEBUG_STICK))
                && let Some((p, _)) = self.session.block_target_with(self.world, self.body.actions.selected)
            {
                // `NoteBlock.attack`: the striking player is the event source.
                let source =
                    crate::world::vibration::EventSource::player(self.session.id, self.session.player.sneaking);
                if self.world.strike_note_by(p, source) {
                    self.session.stats.award(voxelcraft::session::stats::Custom::PlayNoteblock);
                }
            }
            self.body.mine_pressed = true;
        }
    }

    /// Melee through the shared session transaction. Returns whether something was hit.
    fn attack(&mut self) -> bool {
        use voxelcraft::session::combat::Outcome;
        let slot = self.body.actions.selected;
        let spear = self.held().is_some_and(voxelcraft::weapons::is_spear);
        let result = self.session.attack_in(slot, self.world, self.entities, self.sprinting);
        // v1.13 Track 5: an attack a mod refused isn't one on the block behind.
        if result.is_err_and(|e| e == voxelcraft::session::mod_events::REFUSED) {
            return true;
        }
        if let Ok(Outcome::Jab { tool_broken, attack, hit, lunge, from, reach, .. }) = result {
            super::items::weapon_sound(self.audio, attack, from);
            if let Some(hit) = hit {
                super::items::weapon_sound(self.audio, hit, from);
            }
            // v1.0 round 2 R1: the jab stabs the other players along it too.
            if let Some(reach) = reach {
                self.requests.push(Request::Stab(reach));
            }
            if let Some(level) = lunge {
                super::items::weapon_sound(self.audio, voxelcraft::weapons::Cue::lunge(level), from);
            }
            if let Some(item) = tool_broken {
                self.tool_broke(item);
            }
            return true;
        }
        // A spear never starts mining (`Minecraft.continueAttack` skips piercing weapons).
        if spear
            || self.session.interaction_pick(self.world, self.entities, slot)
                == voxelcraft::session::interact::InteractionPick::Blocked
        {
            return true;
        }
        let Ok(Outcome::Hit { tool_broken, sprint_cancelled, smash, sweep_box, strength, .. }) = result else {
            return false;
        };
        if let Some(target_box) = sweep_box {
            self.requests.push(Request::Sweep { target_box, strength, held: self.session.inventory.get(slot) });
        }
        if let Some(smash) = smash {
            super::items::weapon_sound(self.audio, smash.cue, smash.at);
            if let Some(center) = smash.wind_burst {
                if smash.cue != voxelcraft::weapons::Cue::WindBurst {
                    super::items::weapon_sound(self.audio, voxelcraft::weapons::Cue::WindBurst, center);
                }
                voxelcraft::weapons::mace::wind_burst_blocks(self.world, center);
            }
            self.requests.push(Request::Smash(smash));
        }
        if sprint_cancelled {
            self.requests.push(Request::StopSprint);
        }
        if let Some(item) = tool_broken {
            self.tool_broke(item);
        }
        true
    }

    /// Use button pressed or released.
    pub fn use_button(&mut self, pressed: bool) {
        if !self.session.mode.can_interact() {
            if pressed {
                self.guarded_use(true);
            }
            return;
        }
        self.body.right_held = pressed;
        self.body.used_once = false;
        self.body.main_used = false;
        // v1.13 Track 5: a mod can refuse the click before anything answers
        // it; a held button asks again when it repeats.
        if !pressed {
            self.session.end_click();
        } else if self.click_refused() {
            self.body.action_cooldown = ACTION_REPEAT;
            return;
        }
        if pressed
            && (self.session.interaction_target_with(self.world, self.entities, self.body.actions.selected).is_some()
                || !self.equip_held() && !self.start_draw())
        {
            self.hand.swing();
            // v1.11 Track 2: `handleUseItemOn` under spawn protection: the
            // block isn't used or built on. The client's `useItem` follows,
            // so the off-hand bow, spyglass and shield below still work.
            let mut did = self.guarded_use(true);
            // v1.0 final track F1: a bow or crossbow in the off-hand draws
            // when the main hand's use passed.
            if !did
                && let Some(shot) =
                    self.session.start_offhand_draw(self.body.actions.selected, self.world, self.entities)
            {
                self.hand.item_used(true);
                self.present_shot(shot);
                did = true;
            }
            // A click nothing answered raises a spyglass (`SpyglassItem.use`)
            // or a shield held in either hand.
            // v1.2 Track 7 (UX-03c): raising a spyglass or shield is
            // `useItem` succeeding too: that hand dips (`itemUsed`).
            let held = self.session.inventory.get(self.body.actions.selected).map(|s| s.item);
            if !did && self.session.start_scoping(self.body.actions.selected) {
                let main = held == Some(Item::SPYGLASS);
                self.hand.item_used(!main);
                // `SpyglassItem.use`: `player.playSound(SPYGLASS_USE, 1, 1)`.
                let at = self.session.player.pos;
                self.audio.play_event(voxelcraft::event_cues::Cue::SpyglassUse, Some(at), None);
                self.session.use_vibration(self.entities, ItemUse::ItemInteractStart);
            } else if !did
                && self.session.consumable_in_hands(self.body.actions.selected).is_none()
                && self.session.start_blocking(self.body.actions.selected)
            {
                let main = self.session.shield_hand(self.body.actions.selected)
                    == Some(voxelcraft::session::hands::Hand::Main);
                self.hand.item_used(!main);
                // v1.0 Track 9: raising a shield is `startUsingItem`.
                self.session.use_vibration(self.entities, ItemUse::ItemInteractStart);
            }
            self.keep_still(did);
            self.body.action_cooldown = ACTION_REPEAT;
        } else if !pressed {
            if self.session.stop_scoping() {
                let at = self.session.player.pos;
                self.audio.play_event(voxelcraft::event_cues::Cue::SpyglassStopUsing, Some(at), None);
                self.session.use_vibration(self.entities, ItemUse::ItemInteractFinish);
            }
            // v1.0 Track 9: lowering a shield is `stopUsingItem`.
            if self.session.shield_raised() {
                self.session.use_vibration(self.entities, ItemUse::ItemInteractFinish);
            }
            self.session.stop_blocking();
            self.session.cancel_consumption();
            self.body.actions.eat_timer = 0.0;
            if let Some(shot) = self.session.release_draw(self.body.actions.selected, self.world, self.entities) {
                self.present_shot(shot);
            }
        }
    }

    /// v1.14 Track 7: a click that starts using an item doesn't swing the
    /// arm: `Item.use` answers `CONSUME`. A bundle's `SUCCESS` does. One that
    /// nothing answered (`did`) is a meal's, which starts in [`Self::eat`].
    fn keep_still(&mut self, did: bool) {
        use voxelcraft::content::item_use::UseAnimation;
        let slot = self.body.actions.selected;
        let using = self.session.using(slot);
        if using.is_some_and(|u| u.animation != UseAnimation::Bundle)
            || !did && self.session.held_up_by_use(slot, self.world, self.sneaking)
        {
            self.hand.take_back_swing();
        }
    }

    /// Held buttons for one fixed tick: mining, repeated placing, eating and
    /// drawing a bow. `aiming_at_target` is whether a mob, fight part or
    /// player is under the crosshair, which suppresses mining.
    pub fn act(&mut self, acting: bool, dt: f64, aiming_at_target: bool) {
        let mine_pressed = std::mem::take(&mut self.body.mine_pressed);
        self.body.action_cooldown -= dt;
        if acting && (self.body.left_held || mine_pressed) {
            // Shared session timing, including Java's destroy delay, in every mode.
            if self.body.attack_held || aiming_at_target {
                self.session.cancel_mining();
                self.body.actions.breaking = None;
            } else {
                self.mine(dt);
            }
            if self.body.actions.breaking.is_some() || self.session.mining_delay() > 0 {
                self.hand.swing();
            }
        } else if acting
            && self.body.action_cooldown <= 0.0
            && self.body.right_held
            && !self.session.drawing()
            && !self.session.shield_raised()
            && !self.session.scoping()
            && !self.session.consuming()
            && !self.session.brushing()
            && !self.session.bundle_in_use()
            // Buckets, snowballs, eggs and rods act once per click, in either hand.
            && !self.held().is_some_and(once_per_click)
            && !self.body.used_once
        {
            // v1.0 second gap round R5: an off-hand use swings that hand
            // instead ([`HandAnim::swing_off`]).
            self.hand.swing();
            let did = self.guarded_use(false);
            self.keep_still(did);
            self.body.action_cooldown = ACTION_REPEAT;
        }
        if !self.body.left_held {
            self.body.actions.breaking = None;
            self.session.cancel_mining();
        }
        if let Some(stroke) =
            self.session.tick_brushing(self.body.actions.selected, acting && self.body.right_held, self.world)
        {
            brush_sound(self.audio, stroke);
        }
        // v1.0 gap track 6: held use throws a bundle's contents out.
        if let Some(out) =
            self.session.tick_bundle_use(self.body.actions.selected, acting && self.body.right_held, self.entities)
        {
            bundle_thrown(self.hand, self.audio, out);
        }
        self.session.tick_blocking(self.body.actions.selected, acting && self.body.right_held);
        self.session.tick_scoping(self.body.actions.selected, acting && self.body.right_held);
        self.session.tick_tooting(self.body.actions.selected, acting && self.body.right_held);
        self.eat(acting);
        if let Some(shot) = self.session.tick_draw(self.body.actions.selected, acting, self.world, self.entities) {
            self.present_shot(shot);
        }
        if let Some(reach) = self.session.take_charge_reach() {
            self.requests.push(Request::Charge(reach));
        }
    }

    /// v1.0 R2: the server's delayed destroy (`ServerPlayerGameMode.tick`),
    /// once a tick whether or not attack is held; a destroy it completes
    /// sounds and wears the tool like any other.
    pub fn server_destroy(&mut self) {
        use voxelcraft::session::mining::Outcome;
        let slot = self.body.actions.selected;
        match self.session.tick_server_destroy(slot, self.world, self.entities, self.gamerules) {
            Some(Outcome::Broken { cell, block, tool_broken, .. }) => {
                self.audio.block_break(block, cell);
                if let Some(item) = tool_broken {
                    self.tool_broke(item);
                }
            }
            Some(Outcome::DebugStick { feedback, .. }) => self.debug_feedback(feedback),
            _ => {}
        }
    }

    fn debug_feedback(&mut self, feedback: voxelcraft::session::debug_stick::Feedback) {
        if let Some(message) = feedback.message() {
            self.requests.push(Request::ActionBar(message));
        }
    }

    fn mine(&mut self, dt: f64) {
        use voxelcraft::session::mining::Outcome;
        // v1.11 Track 2: held attack moving onto a protected block starts
        // nothing there.
        if self.spawn_protected(false) {
            self.session.cancel_mining();
            self.body.actions.breaking = None;
            return;
        }
        let slot = self.body.actions.selected;
        match self.session.tick_mining_with_sneak(slot, self.world, self.entities, self.gamerules, self.sneaking) {
            Ok(Outcome::Hit { cell, block, .. }) => self.audio.block_hit(block, cell, dt),
            Ok(Outcome::DebugStick { feedback, .. }) => self.debug_feedback(feedback),
            Ok(Outcome::Broken { cell, block, tool_broken, .. }) => {
                self.audio.block_break(block, cell);
                if let Some(item) = tool_broken {
                    self.tool_broke(item);
                }
            }
            // `DragonEggBlock.teleport`: level event 2015 is particles only.
            Ok(Outcome::TeleportedEgg { .. }) => {}
            // The session's destroy delay replaces the former adapter repeat cooldowns.
            Ok(Outcome::Delayed { .. }) => {}
            Err(_) => {}
        }
        self.body.actions.breaking = self.session.breaking(self.world);
    }

    /// The random teleport of something eaten, or of a stack that saved the
    /// player's life.
    pub(super) fn finish_teleport(&mut self) {
        let Some(from) = self.session.finish_teleport(self.world, self.entities) else { return };
        // `TeleportRandomlyConsumeEffect`: `CHORUS_FRUIT_TELEPORT` where the
        // player landed, `PLAYERS`, 1, 1 (v1.2 Track 5, UX-02: not where
        // they left), and its two particle events.
        let to = self.session.player.pos;
        self.audio.play_event(voxelcraft::event_cues::Cue::ChorusFruitTeleport, Some(to), None);
        let shape = self.session.player.collision_shape();
        for effect in voxelcraft::content::chorus::teleport_effects(from, to, shape) {
            self.world.particles.push(effect);
        }
    }

    /// Held use advances the shared fixed-tick consumption clock.
    fn eat(&mut self, acting: bool) {
        let slot = self.body.actions.selected;
        // Java uses the off-hand only when the main hand's use passes: a
        // click that placed a block doesn't also eat off-hand food.
        let off_allowed =
            !self.body.main_used || self.session.consuming() || self.session.consumption_duration(slot).is_ok();
        // v1.14 Track 6: as the stack's own `consumable` has it, or the item.
        let meal = if off_allowed { self.session.meal_in_hands(slot) } else { None };
        let targeted = self
            .session
            .block_target_with(self.world, self.body.actions.selected)
            .and_then(|(pos, _)| self.world.get_block(pos));
        // Right-clicking a composter fills it instead, as in Java. A statue
        // consumes block use before food or drink, except when sneaking.
        // Looking at a statue during an existing bite does not interrupt it.
        let composting = !self.sneaking && targeted.is_some_and(|b| crate::world::composter::level(b).is_some());
        // v1.9 Track 6: a water potion aimed at dirt makes mud instead.
        let mudding = !self.session.consuming() && self.session.water_potion_makes_mud(slot, self.world);
        // v1.0 R15b (ENV-01b): riders use the statue too.
        let statue_use = !self.session.consuming()
            && !self.sneaking
            && targeted.and_then(crate::world::copper_golem_statue::decode).is_some();
        let interaction = acting
            && self.body.right_held
            && meal.is_some()
            && !self.session.consuming()
            && self.session.interaction_target_with(self.world, self.entities, self.body.actions.selected).is_some();
        let using = acting
            && self.body.right_held
            && !interaction
            && !statue_use
            && !mudding
            && meal.is_some_and(|m| m.drink || !composting);
        if !using {
            self.session.cancel_consumption();
            self.body.actions.eat_timer = 0.0;
            return;
        }
        let before = self.session.consumption_elapsed();
        let result = self.session.tick_consumption_either(self.body.actions.selected, using, self.entities);
        let Ok(step) = result else {
            self.session.cancel_consumption();
            self.body.actions.eat_timer = 0.0;
            return;
        };
        // v1.3 Track 3 (UX-03c): `Minecraft.startUseItem` calls `itemUsed`
        // when eating or drinking starts, dipping that hand.
        if before == 0.0 && (step.progress > 0.0 || step.completed.is_some()) {
            self.hand.item_used(self.session.consuming_offhand());
        }
        // This field is presentation only; progress belongs to the session.
        self.body.actions.eat_timer = f64::from(step.progress) * EAT_TIME;
        // v1.0 gap Track 2h: on Java's rhythm (`shouldEmitParticlesAndSounds`).
        if step.effects {
            // `Consumable.emitParticlesAndSounds`: the item's consume sound
            // at the player (honey's own; R16: eating and drinking their own
            // events), drinking at 0.5 and 0.9 to 1.
            let at = self.session.player.pos;
            use voxelcraft::content::consumption::MealSound;
            match step.meal.map_or(MealSound::None, |m| m.sound) {
                MealSound::Honey => self.audio.play(Sound::HoneyDrink, Some(at), 0.5, (0.9, 1.0)),
                MealSound::Drink => {
                    self.audio.play_event(voxelcraft::event_cues::Cue::GenericDrink, Some(at), None);
                }
                MealSound::Eat => self.audio.play_event(voxelcraft::event_cues::Cue::GenericEat, Some(at), None),
                MealSound::Named(event) => self.entities.named_sound(event, at),
                MealSound::None => {}
            }
            if let Some(meal) = step.meal.filter(|m| m.crumbs) {
                self.eating_particles(meal.item, 5, before.to_bits());
            }
        }
        if let Some(consumed) = step.completed {
            if step.meal.is_some_and(|m| m.crumbs) {
                self.eating_particles(consumed.item, 16, before.to_bits() ^ 0x16);
            }
            // v0.16 Track A: chorus fruit teleports.
            self.finish_teleport();
            self.requests.push(Request::MagicDamage(consumed.magic_damage));
        }
    }

    /// Right-click with armor puts it on (swapping out the worn piece),
    /// unless aimed at a container. Returns whether it did.
    fn equip_held(&mut self) -> bool {
        let slot = self.body.actions.selected;
        if self.session.block_takes_use(slot, self.world, self.sneaking) {
            return false;
        }
        // v1.0 second gap round R3: the equip sound (`Equippable.equipSound`,
        // the elytra's too) plays from the slot change, as `onEquipItem`
        // plays it for every way into the slot (`PlayerSession::equip_sounds`).
        self.session.equip_held(slot, self.world, self.entities)
    }

    /// v1.13 Track 5: whether a mod refuses this press of the use button.
    /// Under spawn protection only an entity can be clicked.
    fn click_refused(&mut self) -> bool {
        if !self.session.mods.is_on() {
            return false;
        }
        let spare = self.spawn_protected(false);
        self.session.click_refused(self.body.actions.selected, self.world, self.entities, spare)
    }

    fn start_draw(&mut self) -> bool {
        let shot = self.session.start_draw(self.body.actions.selected, self.world, self.entities);
        // v1.2 Track 7 (UX-03c): drawing (or loosing a charged crossbow) is
        // `useItem` succeeding, so the hand dips (`itemUsed`).
        if shot.is_some() {
            self.hand.item_used(false);
        }
        shot.inspect(|s| self.present_shot(*s)).is_some()
    }

    fn present_shot(&mut self, shot: Shot) {
        items::shot_sound(self.audio, shot.ranged);
        if let Some(item) = shot.tool_broken {
            self.tool_broke(item);
        }
    }

    /// v1.11 Track 2: a use under spawn protection. A mob in front of the
    /// protected block can still be used (Java's `handleInteract` has no
    /// spawn check), but nothing falls through to the block or the held
    /// item when it doesn't take the click.
    fn guarded_use(&mut self, tell: bool) -> bool {
        let mob = if self.session.mode.can_interact() {
            self.session.mob_target_with(self.world, self.entities, self.body.actions.selected).is_some()
                || self.session.interaction_target_with(self.world, self.entities, self.body.actions.selected).is_some()
        } else {
            let nobody = std::iter::empty::<((), &PlayerSession)>();
            voxelcraft::spectating::seen(self.world, self.entities, self.session, nobody).is_some()
        };
        if !self.spawn_protected(tell && !mob) {
            return self.use_held(false);
        }
        mob && self.use_held(true)
    }

    /// The shared right-click chain, with its sounds; screens and beds are
    /// requested. With `spare_block`, only an entity can take the use.
    fn use_held(&mut self, spare_block: bool) -> bool {
        let ctx = UseContext { sneaking: self.sneaking, others: self.others, spare_block };
        let slot = self.body.actions.selected;
        let off = self.session.inventory.offhand.map(|s| s.item);
        let before = (self.session.inventory.get(slot), self.session.inventory.offhand);
        let Ok(Some(done)) = self.session.use_held(slot, self.world, self.entities, &ctx) else { return false };
        if matches!(done.used, Used::Interaction { response: false }) {
            self.hand.take_back_swing();
        }
        if done.off_hand && off.is_some_and(once_per_click) {
            self.body.used_once = true;
        }
        self.body.main_used |= !done.off_hand;
        // v1.0 second gap round R5: `swing(InteractionHand.OFF_HAND)`.
        if done.off_hand {
            self.hand.swing_off();
        }
        // v1.2 Track 7 (UX-03c): `itemUsed`'s dip of the hand that used it.
        let (before, after) = if done.off_hand {
            (before.1, self.session.inventory.offhand)
        } else {
            (before.0, self.session.inventory.get(slot))
        };
        if done.used.dips_hand(before, after, self.session.mode.is_creative()) {
            self.hand.item_used(done.off_hand);
        }
        if let Some(item) = done.tool_broken {
            self.tool_broke(item);
        }
        let centre = |cell: glam::IVec3| cell.as_dvec3() + DVec3::splat(0.5);
        use voxelcraft::event_cues::Cue as EventCue;
        // Thrown items' sounds play at the player's feet (`player.getX()…`).
        let feet = self.session.player.pos;
        let cushion = |id: u32| self.entities.cart(id).is_some_and(|c| c.kind.cushion().is_some());
        let sat_on_cushion = matches!(done.used, Used::Mounted(id) if cushion(id));
        let audio = &mut *self.audio;
        match done.used {
            Used::DebugStick { feedback, .. } => self.debug_feedback(feedback),
            Used::LootPending => {
                let text = voxelcraft::resource_pack::lang::text(
                    "container.spectatorCantOpen",
                    "Unable to open. Loot not generated yet.",
                );
                self.requests.push(Request::Overlay(text.into_owned()));
            }
            Used::OpenVehicle(_)
            | Used::OpenMerchant(_)
            | Used::Screen { .. }
            | Used::Bed { .. }
            | Used::EditSign { .. }
            | Used::Lectern { .. }
            | Used::EditJigsaw { .. }
            | Used::EditCommandBlock { .. }
            | Used::EditStructureBlock { .. }
            | Used::EditCommandCart(_)
            | Used::OpenBook { .. }
            | Used::LecternBook { .. }
            | Used::Locked { .. } => {
                self.requests.push(Request::Open(done.used));
            }
            // R4: dyes, ink sacs and glow ink sacs on signs (`SignApplicator`:
            // `DYE_USE`, `INK_SAC_USE`, `GLOW_INK_SAC_USE`, `BLOCKS`, 1, 1).
            Used::SignInked { cell, item } => {
                let cue = if item == Item::INK_SAC {
                    BuildingCue::InkSacUse
                } else if item == Item::GLOW_INK_SAC {
                    BuildingCue::GlowInkSacUse
                } else {
                    BuildingCue::DyeUse
                };
                audio.play_in(SoundSource::Blocks, Sound::Building(cue), Some(centre(cell)), 1.0, (1.0, 1.0))
            }
            Used::SignUsed { cell, waxed, hanging } => {
                if waxed {
                    let cue = if hanging {
                        BuildingCue::HangingSignWaxedInteractFail
                    } else {
                        BuildingCue::SignWaxedInteractFail
                    };
                    audio.play_in(SoundSource::Blocks, Sound::Building(cue), Some(centre(cell)), 1.0, (1.0, 1.0));
                }
            }
            // R4: shelves (`ShelfBlock.useItemOn`, `BLOCKS`, 1, 1) and chiseled
            // bookshelves (`ChiseledBookShelfBlock.addBook`/`removeBook`).
            Used::Shelf { cell, used } => {
                use crate::world::wood::ShelfUse;
                let cue = match used {
                    ShelfUse::Placed => BuildingCue::ShelfPlaceItem,
                    ShelfUse::Swapped { took: true } => BuildingCue::ShelfTakeItem,
                    ShelfUse::Swapped { took: false } => BuildingCue::ShelfSingleSwap,
                    ShelfUse::Hotbar => BuildingCue::ShelfMultiSwap,
                    ShelfUse::BookIn { enchanted: false } => BuildingCue::BookshelfInsert,
                    ShelfUse::BookIn { enchanted: true } => BuildingCue::BookshelfInsertEnchanted,
                    ShelfUse::BookOut { enchanted: false } => BuildingCue::BookshelfPickup,
                    ShelfUse::BookOut { enchanted: true } => BuildingCue::BookshelfPickupEnchanted,
                    ShelfUse::Nothing => return true,
                };
                audio.play_in(SoundSource::Blocks, Sound::Building(cue), Some(centre(cell)), 1.0, (1.0, 1.0));
            }
            Used::Bucket(effect) => bucket::feedback(audio, effect, self.session.player.pos),
            // R16: each throw's own event at Java's 0.5 and
            // `0.4 / (r × 0.4 + 0.8)`, in its item's category, at the player.
            Used::PearlThrown { .. } => audio.play_event(EventCue::EnderPearlThrow, Some(feet), None),
            Used::Rod { broke: false, .. } => audio.play_event(EventCue::FishingBobberThrow, Some(feet), None),
            Used::ProjectileThrown { item, .. } => {
                let cue = match item {
                    Item::EGG
                    | voxelcraft::content::farm_variant::BLUE_EGG
                    | voxelcraft::content::farm_variant::BROWN_EGG => EventCue::EggThrow,
                    Item::EXPERIENCE_BOTTLE => EventCue::ExperienceBottleThrow,
                    voxelcraft::content::ice_ball::ICE_BALL => EventCue::IceBallThrow,
                    _ => EventCue::SnowballThrow,
                };
                audio.play_event(cue, Some(feet), None)
            }
            Used::PotionThrown { lingering, .. } => {
                let cue = if lingering { EventCue::LingeringPotionThrow } else { EventCue::SplashPotionThrow };
                audio.play_event(cue, Some(feet), None)
            }
            Used::HornPlayed { instrument, from } => super::items::horn_sound(audio, instrument, from),
            Used::WindChargeThrown { from } => {
                // `WindChargeItem.use`: 0.5, `0.4 / (r × 0.4 + 0.8)`, at the player.
                let _ = from;
                let cue = Sound::Breeze(voxelcraft::entity::breeze::Cue::Throw);
                let pitch = voxelcraft::event_cues::Pitch::Throw.roll(audio.uniform(), 0.0);
                audio.play_in(SoundSource::Neutral, cue, Some(feet), 0.5, (pitch, pitch))
            }
            Used::Vault { cell, unlocked, rewarded, sound } => {
                use voxelcraft::entity::breeze::Cue;
                let cue = if unlocked {
                    Cue::VaultInsert
                } else if rewarded {
                    Cue::VaultReject
                } else {
                    Cue::VaultFail
                };
                if sound {
                    audio.play_in(SoundSource::Blocks, Sound::Breeze(cue), Some(centre(cell)), 1.0, (0.9, 1.1));
                }
            }
            Used::EyeReleased { from } => items::eye_thrown_sound(audio, from),
            Used::EyeInserted { cell, opened } => items::frame_filled_sounds(audio, cell, opened),
            // `DragonEggBlock.teleport` plays no sound.
            Used::EggTeleported { .. } => {}
            // R16: berries' own pick sounds; a beehive's shearing, or its
            // honey bottled (`BOTTLE_FILL` at the player, `BLOCKS`).
            Used::Harvested { cell } => {
                let block = self.world.get_block(cell).unwrap_or(Block::AIR);
                if crate::world::bees::hive(block).is_some() {
                    let shears =
                        self.session.inventory.get(self.body.actions.selected).map(|s| s.item) == Some(Item::SHEARS);
                    if shears {
                        audio.play_event(EventCue::BeehiveShear, Some(centre(cell)), None);
                    } else {
                        audio.play_event(EventCue::BottleFill, Some(feet), Some(SoundSource::Blocks));
                    }
                } else {
                    let cave = crate::world::plant_ages::is_cave_vines(block);
                    let cue = if cave { EventCue::CaveVinesPickBerries } else { EventCue::SweetBerryBushPickBerries };
                    audio.play_event(cue, Some(centre(cell)), None);
                }
            }
            Used::Door { cell, open: Some(open) } => {
                // R4: copper doors and trapdoors have their own events
                // (`BlockSetType.COPPER`); the rest keep the shared door sound.
                let event = self.world.get_block(cell).and_then(|b| crate::world::redstone::door_sound_event(b, open));
                match BuildingCue::ALL.into_iter().find(|c| Some(c.event()) == event) {
                    Some(cue) => {
                        audio.play_in(SoundSource::Blocks, Sound::Building(cue), Some(centre(cell)), 1.0, (0.9, 1.0))
                    }
                    // R16: every other set's own door, trapdoor and gate events.
                    None => match event.and_then(EventCue::from_event) {
                        Some(cue) => audio.play_event(cue, Some(centre(cell)), None),
                        None => audio.play(Sound::Door(open), Some(centre(cell)), 1.0, (0.9, 1.0)),
                    },
                }
            }
            // `TntBlock.prime`: `TNT_PRIMED` at the new entity, `BLOCKS`, 1, 1.
            Used::TntPrimed { cell } => audio.play_event(EventCue::TntPrimed, Some(centre(cell)), None),
            // v1.0 gap Track 8f: a fire charge's `FIRECHARGE_USE` (the
            // blaze's shot, `mob/ghast/fireball4` in Java's sound set), pitch
            // `(r - r) * 0.2 + 1`.
            // R16: `FIRECHARGE_USE` or `FLINTANDSTEEL_USE` (a new portal
            // plays nothing of its own).
            Used::Ignited { cell, charge: true, .. } => {
                audio.play_event(EventCue::FireChargeUse, Some(centre(cell)), None)
            }
            Used::Ignited { cell, charge: false, .. } => {
                audio.play_event(EventCue::FlintAndSteelUse, Some(centre(cell)), None)
            }
            Used::Stripped { cell } => audio.play_event(EventCue::AxeStrip, Some(centre(cell)), None),
            // R16b: `item.shovel.flatten`.
            Used::Path { cell } => audio.play_event(EventCue::ShovelFlatten, Some(centre(cell)), None),
            Used::CompassLocked { cell } => audio.play_event(EventCue::LodestoneCompassLock, Some(centre(cell)), None),
            // R4: level event 3003 (`HONEYCOMB_WAX_ON`) and `AxeItem`'s
            // `AXE_WAX_OFF` or `AXE_SCRAPE` (`BLOCKS`, 1, 1).
            Used::Waxed { cell } => audio.play_in(
                SoundSource::Blocks,
                Sound::Building(BuildingCue::HoneycombWaxOn),
                Some(centre(cell)),
                1.0,
                (1.0, 1.0),
            ),
            Used::Scraped { cell, wax_off } => {
                let cue = if wax_off { BuildingCue::AxeWaxOff } else { BuildingCue::AxeScrape };
                audio.play_in(SoundSource::Blocks, Sound::Building(cue), Some(centre(cell)), 1.0, (1.0, 1.0))
            }
            Used::Statue { .. } | Used::BrushStarted | Used::BundleStarted => {}
            // R4: `CANDLE_EXTINGUISH` (`AbstractCandleBlock.extinguish`, 1, 1)
            // and `CAKE_ADD_CANDLE` (`CakeBlock.useItemOn`, 1, 1).
            Used::CandleExtinguished { cell } => audio.play_in(
                SoundSource::Blocks,
                Sound::Building(BuildingCue::CandleExtinguish),
                Some(centre(cell)),
                1.0,
                (1.0, 1.0),
            ),
            Used::CandlePlacedOnCake { cell } => audio.play_in(
                SoundSource::Blocks,
                Sound::Building(BuildingCue::CakeAddCandle),
                Some(centre(cell)),
                1.0,
                (1.0, 1.0),
            ),
            // R4: `CUSHION_PLACE` (0.75, 0.8) and `CUSHION_SIT` (1, 1).
            Used::CushionPlaced { at } => audio.play_in(
                SoundSource::Blocks,
                Sound::Building(BuildingCue::CushionPlace),
                Some(at),
                0.75,
                (0.8, 0.8),
            ),
            Used::Mounted(_) if sat_on_cushion => {
                let at = self.session.player.pos;
                audio.play_in(SoundSource::Neutral, Sound::Building(BuildingCue::CushionSit), Some(at), 1.0, (1.0, 1.0))
            }
            Used::Tilled { cell } => audio.play_event(EventCue::HoeTill, Some(centre(cell)), None),
            // v1.9 Track 6: `PotionItem.useOn`'s `GENERIC_SPLASH` and
            // `BOTTLE_EMPTY`, both `BLOCKS`, 1, 1 at the block.
            Used::Mudded { cell } => {
                let splash = Sound::Break(crate::audio::sounds::Material::Water);
                audio.play_in(SoundSource::Blocks, splash, Some(centre(cell)), 1.0, (1.0, 1.0));
                audio.play_event(EventCue::BottleEmpty, Some(centre(cell)), None);
            }
            Used::Carved { cell } => audio.play_event(EventCue::PumpkinCarve, Some(centre(cell)), None),
            // v1.1 Track 4: `GROWING_PLANT_CROP` (`BLOCKS`, 1, 1).
            Used::Cropped { cell } => audio.play_event(EventCue::GrowingPlantCrop, Some(centre(cell)), None),
            // v1.0 gap Track 2h: level event 1505's sound is the world's.
            Used::BoneMeal { .. } => {}
            Used::Utility { cell, effect } => {
                super::utilities::feedback(audio, cell, effect);
                self.requests.push(Request::Open(done.used));
            }
            // Existing decorations send their own sounds through the entity
            // update, which knows whether the interacted entity is Silent.
            Used::Decor { at, effect: effect @ crate::entity::decor::Effect::Placed(_) } => {
                super::utilities::decor_feedback(audio, at, effect);
            }
            // `EndCrystalItem` plays no sound (only `ENTITY_PLACE`).
            Used::CrystalPlaced { .. } => {}
            Used::Placed(placement) => {
                use voxelcraft::session::placement::{Kind, Outcome};
                match placement {
                    Outcome::Placed { cell, block, kind, .. } => {
                        audio.block_place(if kind == Kind::Bed { Block::WOOL } else { block }, cell);
                        if block.is_structure_block() {
                            self.requests.push(Request::Open(done.used));
                        }
                        // `SignBlock.setPlacedBy`: the placer edits the front.
                        if crate::world::wood::signs::sign(block).is_some() {
                            self.requests.push(Request::Open(Used::EditSign { cell, front: true }));
                        }
                    }
                    // `BucketItem.emptyContents`' `FIRE_EXTINGUISH`, 0.5,
                    // `2.6 + (r - r) × 0.8`.
                    Outcome::WaterEvaporated { cell, .. } => {
                        let pitch = 2.6 + (audio.spread(0.8) - 1.0);
                        let sound = Sound::Building(BuildingCue::FireExtinguish);
                        audio.play_in(SoundSource::Blocks, sound, Some(centre(cell)), 0.5, (pitch, pitch));
                    }
                }
            }
            // R7c (GEN-06): `EmptyMapItem.use` plays the cartography table's
            // take sound at the player, `PLAYERS`, 1, 1.
            Used::MapCreated => {
                audio.play_event(EventCue::CartographyTableTakeResult, Some(feet), Some(SoundSource::Players));
            }
            _ => {}
        }
        true
    }

    /// Swap-item-with-offhand: the selected stack and the off-hand trade places.
    pub fn swap_hands(&mut self) -> bool {
        let swapped = self.session.swap_hands(self.body.actions.selected);
        if swapped {
            self.body.actions.eat_timer = 0.0;
            // Java plays no sound for swapping hands.
        }
        swapped
    }
}

/// Buckets, snowballs, eggs and rods act once per click, not again while
/// the button is held.
/// Java `BrushItem.onUseTick` plays the brushed block's brush sound each
/// stroke (`BrushableBlock.getBrushSound`, else `BRUSH_GENERIC`; `BLOCKS`,
/// volume and pitch 1), and level event 3008 its completed sound
/// (`PLAYERS`, volume and pitch 1) as the find comes free.
pub(super) fn brush_sound(audio: &mut Audio, stroke: voxelcraft::session::Stroke) {
    use crate::audio::horns::BrushCue;
    let at = Some(stroke.pos.as_dvec3() + DVec3::splat(0.5));
    let gravel = voxelcraft::world::archaeology::decode(stroke.block).map(|(gravel, _)| gravel);
    let cue = match gravel {
        Some(true) => BrushCue::Gravel,
        Some(false) => BrushCue::Sand,
        None => BrushCue::Generic,
    };
    audio.play_in(SoundSource::Blocks, Sound::Brush(cue), at, 1.0, (1.0, 1.0));
    if stroke.completed {
        let done = if gravel == Some(true) { BrushCue::GravelComplete } else { BrushCue::SandComplete };
        audio.play_in(SoundSource::Players, Sound::Brush(done), at, 1.0, (1.0, 1.0));
    }
}

fn once_per_click(i: Item) -> bool {
    (i != Item::GLASS_BOTTLE && voxelcraft::survival_items::bucket::handles(i))
        || matches!(i, Item::SNOWBALL | Item::FISHING_ROD | voxelcraft::content::ice_ball::ICE_BALL)
        || voxelcraft::content::farm_variant::is_egg(i)
}

/// v1.0 gap track 6: a stack thrown out of a bundle in use. `Player.drop`
/// swings the main hand; `removeOneItemFromBundle` plays the remove sound
/// at the player and `dropContent` the drop-contents sound at the player's
/// block.
pub(super) fn bundle_thrown(hand: &mut HandAnim, audio: &mut Audio, out: voxelcraft::session::bundles::Emptied) {
    use voxelcraft::content::bundle::Cue;
    hand.swing();
    items::bundle_sound(audio, Cue::RemoveOne, Some(out.at));
    let block = out.at.floor() + DVec3::splat(0.5);
    items::bundle_sound(audio, Cue::DropContents, Some(block));
}
