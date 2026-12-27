//! v0.16 Track C glue: the Wither's blasts, block breaking and wither
//! roses in the world, and its summoning from placed skulls.
use glam::{DVec3, IVec3};

use crate::audio::sounds::Sound;
use crate::world::block::Block;
use voxelcraft::entity::wither;
use voxelcraft::world::vibration::GameEvent;
use voxelcraft::world::wither_rose::WITHER_ROSE;

use super::Game;
use crate::render::ui::Ui;

/// The Wither's purple boss bar at `y` (`BossBarColor.PURPLE`).
pub(super) fn boss_bar_ui(ui: &mut Ui, progress: f32, sw: f32, y: f32) {
    const PURPLE: [f32; 4] = [0.66, 0.2, 0.86, 1.0];
    let (w, x) = (182.0, ((sw - 182.0) / 2.0).floor());
    let name = "Wither";
    ui.text(((sw - Ui::text_width(name)) / 2.0).floor(), y - 9.0, name, [1.0, 1.0, 1.0, 1.0]);
    ui.rect(x, y, w, 5.0, [0.0, 0.0, 0.0, 0.8]);
    ui.rect(x + 1.0, y + 1.0, w - 2.0, 3.0, [0.2, 0.06, 0.26, 0.9]);
    let fill = ((w - 2.0) * progress.clamp(0.0, 1.0)).round();
    if fill > 0.0 {
        ui.rect(x + 1.0, y + 1.0, fill, 3.0, PURPLE);
        ui.rect(x + 1.0, y + 1.0, fill, 1.0, [0.86, 0.6, 1.0, 1.0]);
    }
}

impl Game {
    /// `WitherSkullBlock.checkSpawn` for the skulls placed this tick.
    pub(super) fn finish_withers(&mut self) {
        let peaceful = self.difficulty == voxelcraft::simulation::difficulty::Difficulty::Peaceful;
        wither::finish_withers(&mut self.world, &mut self.mobs.entities, peaceful);
    }

    /// The Wither's charge-up blast or a skull's: a mob explosion
    /// (`ExplosionInteraction.MOB`) that spares the Wither, with a
    /// dangerous skull's 0.8 resistance cap.
    /// v1.0 gap Track 8e: `owner` is the Wither behind it (the blast's
    /// source, or the skull's owner), which TNT it sets off takes as its own.
    pub(super) fn wither_explode(
        &mut self,
        center: DVec3,
        power: f32,
        dangerous: bool,
        owner: Option<u32>,
        silent: bool,
    ) {
        let source = voxelcraft::rules::ExplosionSource::Mob;
        let blast = self.gamerules.explosion(source);
        let find = |world: &mut crate::world::World| {
            if blast.destroys_blocks { world.wither_exploded_cells(center, power, dangerous) } else { Vec::new() }
        };
        // v1.13 Track 5: a mod can refuse the whole blast.
        let by = owner.map(crate::entity::trident::Owner::Mob);
        if self.mods_refuse_blast(center, power, source, wither::BLAST_CAUSE.by(by), find) {
            return;
        }
        let source = self.mobs.entities.wither_blast_source(power, owner);
        self.world.emit_game_event(center, GameEvent::Explode, source.direct, None);
        let cells = find(&mut self.world);
        // v1.14 Track 8: a blast that leaves the blocks throws out as much.
        let reached = match cells.is_empty() {
            true => self.world.foresee(|w| w.wither_exploded_cells(center, power, dangerous).len()),
            false => cells.len(),
        };
        self.mobs.entities.particles.push(crate::particles::blast(center, power, reached));
        let mut events = Vec::new();
        self.mobs.entities.wither_blast_mobs_by(&self.world, center, power, blast.destroys_blocks, source, &mut events);
        let cause = wither::BLAST_CAUSE;
        // ServerExplosion reports the direct source, including a projectile
        // even when the Wither that fired it is no longer alive.
        let direct = if power == wither::SPAWN_POWER { "wither" } else { "wither skull" };
        // A player watching the credits isn't in the level (v1.0 gap Track 8e),
        // and nobody is in a background one (v1.0 final F11).
        if self.credits.is_none()
            && self.host_here()
            && let Some((damage, push)) = self.session.blast(&self.world, center, power)
        {
            let toward = Some(center - self.session.player.pos);
            if self.damage_player_from(self.difficulty.mob_damage(damage), cause, toward) > 0.0 {
                self.session.player.hurt_from(push);
            }
            self.session.player.vel += push;
            self.session.blown_by(direct);
        }
        if self.unattended || self.arrival.is_none() {
            for bot in self.agents.players.values_mut().filter(|b| b.active) {
                if let Some((damage, push)) = bot.agent.session.blast(&self.world, center, power) {
                    let damage = self.difficulty.mob_damage(damage);
                    bot.agent.hurt_blast(damage, cause, direct, center, push, &mut self.mobs.entities);
                }
            }
        }
        if blast.destroys_blocks {
            self.world.detonate(&cells, power, self.gamerules.bool("block_drops"), blast.drop_decay, false);
        }
        for (cell, short_fuse) in std::mem::take(&mut self.world.primed_tnt) {
            self.mobs.entities.prime_tnt(cell, short_fuse, by);
        }
        if !silent {
            self.audio.play(Sound::Explosion, Some(center), 1.0, (0.9, 1.05));
        }
        for e in events {
            if let voxelcraft::entity::EntityEvent::WitherRose { pos } = e {
                self.wither_rose(pos);
            }
        }
    }

    /// `destroyBlocksTick` running out: every block in the box the Wither
    /// can destroy breaks with its drops, and level event 1022 plays.
    pub(super) fn wither_break(&mut self, min: IVec3, max: IVec3, pos: DVec3, uid: u32) {
        if !self.gamerules.bool("mob_griefing") {
            return;
        }
        let mut destroyed = false;
        for y in min.y..=max.y {
            for z in min.z..=max.z {
                for x in min.x..=max.x {
                    let cell = IVec3::new(x, y, z);
                    let Some(b) = self.world.get_block(cell).filter(|&b| wither::can_destroy(b)) else { continue };
                    if b.is_fluid() {
                        continue;
                    }
                    self.world.spill_block(cell, b);
                    if self.world.set_block(cell, Block::AIR) {
                        self.world.particles.push(crate::particles::Request::Break { cell, block: b });
                        // v1.0 R15b (AUT-01b): `Level.destroyBlock`'s
                        // `block_destroy` from the Wither.
                        let source = crate::world::vibration::EventSource::mob(uid);
                        let destroy = crate::world::vibration::GameEvent::BlockDestroy;
                        self.world.emit_block_event(cell, destroy, source, Some(b));
                        destroyed = true;
                    }
                }
            }
        }
        if destroyed {
            self.audio.play(Sound::Wither(wither::Cue::BreakBlocks), Some(pos), 1.0, (0.9, 1.1));
        }
    }

    /// `LivingEntity.createWitherRose`: a rose where the Wither's victim
    /// died, if the cell is air and can hold one under `mobGriefing`;
    /// otherwise a rose item.
    pub(super) fn wither_rose(&mut self, pos: DVec3) {
        let cell = pos.floor().as_ivec3();
        let placed = self.gamerules.bool("mob_griefing")
            && self.world.get_block(cell) == Some(Block::AIR)
            && self.world.get_block(cell - IVec3::Y).is_some_and(voxelcraft::world::wither_rose::supports)
            && self.world.set_block(cell, WITHER_ROSE);
        if !placed {
            self.mobs.entities.scatter(voxelcraft::inventory::Stack::new(WITHER_ROSE, 1), pos);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::server::tests::open_test_server;
    use voxelcraft::world::vibration::{EntityRef, EventSource};
    use voxelcraft::{entity::minecart::CartKind, inventory::Stack, item::Item};

    #[test]
    fn wither_blasts_distinguish_the_exploding_entity_from_the_damage_source() {
        let (mut game, dir) = open_test_server("wither-blast-events");
        game.world.load_test_column(glam::IVec2::ZERO, 60);
        let center = DVec3::new(8.5, 80.5, 8.5);
        let wall = IVec3::new(6, 80, 8);
        game.world.set_block(wall, Block::OBSIDIAN);
        game.world.set_entity_listeners(true);
        game.mobs.entities.entity_drops = false;
        game.mobs.entities.spawn_wither(center - DVec3::Y * wither::WITHER_EYE, 0.);
        let uid = game.mobs.entities.mobs.last().unwrap().uid;
        let boss = EventSource::mob(uid);
        let skull = EventSource::projectile(Some(EntityRef::Mob(uid)));
        let none = EventSource::NONE;
        for (power, owner, direct, cause) in [
            (wither::SPAWN_POWER, Some(uid), boss, boss),
            (wither::SKULL_POWER, Some(uid), skull, boss),
            (wither::SKULL_POWER, Some(uid + 1), none, none),
            (wither::SKULL_POWER, None, none, none),
        ] {
            let e = &mut game.mobs.entities;
            e.spawn_cart(CartKind::Rideable, center + DVec3::X);
            e.scatter(Stack::new(Item::STICK, 1), center);
            e.place_decor(&game.world, Item::ITEM_FRAME, wall, IVec3::X, 0., &[]).unwrap().unwrap();
            game.wither_explode(center, power, false, owner, false);
            game.mobs.entities.flush_sculk_events(&mut game.world);
            let events = game.world.take_entity_game_events();
            let posted: Vec<_> = events.iter().map(|e| (e.pos, e.event, e.source)).collect();
            let frame = DVec3::new(7.03125, 80.5, 8.5);
            assert_eq!(
                posted,
                [
                    (center, GameEvent::Explode, direct),
                    (center + DVec3::Y, GameEvent::EntityDamage, cause),
                    (center + DVec3::X, GameEvent::EntityDamage, cause),
                    (center + DVec3::X, GameEvent::EntityDie, none),
                    (frame, GameEvent::EntityDie, none),
                    (frame, GameEvent::BlockChange, cause),
                ]
            );
        }
        drop(game);
        let _ = std::fs::remove_dir_all(dir);
    }
}
