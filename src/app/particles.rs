//! Client visual tick: consume shared gameplay requests and sample animation
//! ticks around the cameras. Views of one level share its particle pool.

use super::Game;
use crate::particles::Request;

impl Game {
    /// v1.0 second gap round R15 (ENV-01a): `BubbleColumnAmbientSoundHandler`:
    /// the tick the local player's box (shrunk 0.4 top and bottom) first
    /// meets a bubble column, not on its first tick or as a spectator, the
    /// column's inside sound plays at the player.
    fn bubble_column_entry_sound(&mut self) {
        use voxelcraft::env_cues::Cue;
        let player = &self.session.player;
        let (min, max) = player.collision_shape().aabb(player.pos);
        let (min, max) = (
            min + glam::DVec3::new(1.0e-6, 0.4 + 1.0e-6, 1.0e-6),
            max - glam::DVec3::new(1.0e-6, 0.4 + 1.0e-6, 1.0e-6),
        );
        let mut column = None;
        if min.y <= max.y {
            let (lo, hi) = (min.floor().as_ivec3(), max.floor().as_ivec3());
            'search: for y in lo.y..=hi.y {
                for z in lo.z..=hi.z {
                    for x in lo.x..=hi.x {
                        if let Some(b) = self
                            .world
                            .get_block(glam::IVec3::new(x, y, z))
                            .filter(|&b| crate::world::bubble::is_column(b))
                        {
                            column = Some(crate::world::bubble::drags(b));
                            break 'search;
                        }
                    }
                }
            }
        }
        let was = self.particles.in_bubble_column.replace(column.is_some());
        if let (Some(false), Some(down)) = (was, column)
            && self.session.mode != voxelcraft::rules::GameMode::Spectator
        {
            let cue = if down { Cue::WhirlpoolInside } else { Cue::BubbleUpwardsInside };
            self.audio.env(cue, Some(player.pos));
        }
    }

    /// v1.14 Track 19: the books over enchanting tables turn to the nearest
    /// player (`Level.getNearestPlayer`, which leaves out spectators).
    fn tick_table_books(&mut self) {
        // Like every block entity (`Level.tickBlockEntities`), not in a
        // frozen game.
        if !self.tick_rate.runs_normally() {
            return;
        }
        let agents = self.agents.players.values().filter(|b| b.active).map(|b| &b.agent.session);
        let seen = self.host_present().then_some(&self.session).into_iter().chain(agents);
        let seen = seen.filter(|s| s.mode != voxelcraft::rules::GameMode::Spectator).map(|s| s.player.pos);
        self.mobs.table_books.tick(&self.world, &seen.collect::<Vec<_>>());
    }

    pub(super) fn tick_particles(&mut self) {
        let setting = self.settings.particles;
        let host = self.host_present();
        self.particles.thundering = self.dimension.can_have_weather() && self.weather.is_thundering();
        self.particles.day_ticks = (self.day_time.rem_euclid(1.0) * voxelcraft::atmosphere::DAY_TICKS) as u32;
        self.particles.tick(&self.world, setting);
        // The host already checks for entry in tick_host_vitals. A LAN
        // client skips that tick and checks its own player here.
        if host && self.lan.client.is_some() {
            self.bubble_column_entry_sound();
        }
        self.tick_table_books();
        let mut centers = [self.session.player.pos; super::split::MAX_VIEWS];
        let mut markers = [None; super::split::MAX_VIEWS];
        if host {
            markers[0] = self.session.marker_block(self.body.actions.selected).map(|block| (self.session.id, block));
        }
        let mut count = usize::from(host);
        for (_, bot) in self.followed_here() {
            centers[count] = bot.agent.session.player.pos;
            markers[count] =
                bot.agent.session.marker_block(bot.agent.selected).map(|block| (bot.agent.session.id, block));
            count += 1;
        }
        let centers = &centers[..count];
        let visible = |request: &Request| {
            let (pos, radius) = match request {
                Request::Particle(p) => (p.pos, 128.0),
                Request::Break { cell, .. } | Request::Hit { cell, .. } => (cell.as_dvec3(), 128.0),
                // v1.0 gap Track 2h: level events' ordinary particles.
                Request::Composter { cell } | Request::Growth { cell, .. } => (cell.as_dvec3(), 32.0),
                Request::Burst(b) | Request::Tracking(b) => {
                    (b.pos, if b.forced || b.kind.overrides_limiter() { 128.0 } else { 32.0 })
                }
                // v1.2 Track 7: a gust emitter overrides the limiter, as an
                // explosion's does.
                Request::Explosion { pos, .. } | Request::GustEmitter { pos, .. } => (*pos, 128.0),
                // v0.16 Track B: `ClientLevel.createFireworks` adds the burst whatever the distance.
                Request::Firework { pos, .. } => (*pos, 256.0),
                Request::EyeBreak { pos } | Request::Honey { pos, .. } => (*pos, 48.0),
                // v1.0 gap Track 2g: an ordinary particle's 32 blocks.
                Request::Item { pos, .. } => (*pos, 32.0),
                // R11d: the sniffer's dig spray and a bee's falling nectar,
                // ordinary particles; R11f: a hop's sprint particle too.
                Request::Terrain { pos, .. } | Request::Nectar { pos } | Request::Sprint { pos, .. } => (*pos, 32.0),
                // v1.2 Track 5: a teleport's ordinary portal particles.
                Request::EntityTeleport { .. } | Request::BlockTeleport { .. } => (request.pos(), 32.0),
                // v1.12 Track 6: `/particle`'s block particles, ordinary but
                // for the block marker (`overrideLimiter`).
                Request::BlockOption { pos, kind, .. } => {
                    (*pos, if *kind == voxelcraft::particles::BlockOption::Marker { 128.0 } else { 32.0 })
                }
                // v1.14 Track 8.
                Request::Event { pos, event, .. } => (*pos, event.range()),
                Request::Blocks { pos, .. } => (*pos, 32.0),
            };
            centers.iter().any(|center| pos.distance_squared(*center) <= radius * radius)
        };
        let lan = self.lan.host.is_some() && self.lan.has_peers();
        while let Some(request) = self.world.particles.pop().or_else(|| self.mobs.entities.particles.pop()) {
            if lan && let Some(j) = request.to_json() {
                self.lan.effects.push((request.pos(), j));
            }
            if visible(&request) {
                // Honey requests already carry the sound to the receiving client.
                if let Request::Honey { pos, sound: true, .. } = request {
                    self.audio
                        .local_only(|audio| audio.play(crate::audio::Sound::HoneySlide, Some(pos), 1.0, (1.0, 1.0)));
                }
                self.particles.request(request, setting, &self.world);
            }
        }
        for (i, &center) in centers.iter().enumerate() {
            // Nearby views share animation sampling; separated views each
            // get a local sample without allocating a second particle pool.
            let ambient = !centers[..i].iter().any(|p| p.distance_squared(center) < 16.0 * 16.0);
            self.particles.animate_blocks_for(&self.world, center, setting, markers[i], ambient);
            if ambient {
                self.particles.rain(
                    &self.world,
                    center,
                    if self.dimension.has_sky() { self.weather.strength } else { 0.0 },
                    setting,
                    self.settings.enhanced_graphics,
                );
            }
        }
        // `Level.tickBlockEntities`: they rest while the game is frozen.
        let runs = self.tick_rate.runs_normally();
        if runs {
            // R16b: trial spawners' and vaults' client-tick hums.
            self.particles.trial_ambience(&self.world, centers);
        }
        // Each client samples these sounds around its own cameras.
        self.audio.local_only(|audio| {
            // `NetherPortalBlock.animateTick`: `PORTAL_AMBIENT` at volume 0.5,
            // pitch 0.8 to 1.2.
            for pos in std::mem::take(&mut self.particles.portal_sounds) {
                let ambient = crate::audio::sounds::Sound::Portal(crate::audio::sounds::PortalCue::Ambient);
                audio.play(ambient, Some(pos), 0.5, (0.8, 1.2));
            }
            // v1.0 gap track 6e: `DripstoneFallAndLandParticle`'s landing sound.
            for (pos, lava, volume) in std::mem::take(&mut self.particles.drip_sounds) {
                audio.play(crate::audio::Sound::DripstoneDrip(lava), Some(pos), volume, (1.0, 1.0));
            }
            // R16: blocks' other `animateTick` sounds, at Java's rolled volume and
            // pitch; poplar leaves' is R4's sound.
            for s in std::mem::take(&mut self.particles.block_sounds) {
                let pos = if s.at_listener { None } else { Some(s.pos) };
                if s.cue == voxelcraft::event_cues::Cue::PoplarLeavesAmbient {
                    let sound = crate::audio::sounds::Sound::Building(crate::audio::building::Cue::PoplarLeavesAmbient);
                    audio.play_in(crate::audio::SoundSource::Ambient, sound, pos, s.volume, (s.pitch, s.pitch));
                } else {
                    audio.play_event_with(s.cue, pos, None, s.volume, s.pitch);
                }
            }
            // v1.0 second gap round R15: bubble columns' upward and whirlpool ambience.
            for (pos, down) in std::mem::take(&mut self.particles.bubble_sounds) {
                use voxelcraft::env_cues::Cue;
                audio.env(if down { Cue::WhirlpoolAmbient } else { Cue::BubbleUpwardsAmbient }, Some(pos));
            }
            for pos in std::mem::take(&mut self.particles.gas_sounds) {
                let cue = voxelcraft::world::potent_sulfur::Cue::NoxiousGas;
                audio.play(crate::audio::Sound::Geyser(cue), Some(pos), 1.0, (1.0, 1.0));
            }
        });
        if runs {
            self.particles.block_entities(&self.world, centers, setting);
            self.particles.conduits(&self.world, &self.mobs.entities, centers, setting);
        }
        self.particles.entities(&self.world, &self.mobs.entities, centers, setting);
        // v1.14 Track 8: everyone's sprint dust; a guest's copy of another
        // player has no motion of its own, so theirs is how far they came.
        let spectator = voxelcraft::rules::GameMode::Spectator;
        if host && self.session.mode != spectator && !self.session.vitals.is_dead() {
            let player = &self.session.player;
            self.particles.player_motes(&self.world, player, player.vel / 20.0, setting);
            self.particles.stepping(&self.world, player, setting);
        }
        for bot in self.agents.players.values().filter(|b| b.active && !b.agent.session.vitals.is_dead()) {
            let player = &bot.agent.session.player;
            if bot.agent.session.mode != spectator
                && centers.iter().any(|p| p.distance_squared(player.pos) <= 32.0 * 32.0)
            {
                self.particles.player_motes(&self.world, player, player.pos - bot.agent.previous_pos, setting);
                // One of this screen's own views.
                if centers.contains(&player.pos) {
                    self.particles.stepping(&self.world, player, setting);
                }
            }
        }
        if host {
            self.particles.effects(self.session.player.pos, &self.session.vitals.effects, setting);
        }
        for bot in self.agents.players.values().filter(|b| b.active && !b.agent.session.vitals.is_dead()) {
            if centers.iter().any(|p| p.distance_squared(bot.agent.session.player.pos) <= 32.0 * 32.0) {
                self.particles.effects(bot.agent.session.player.pos, &bot.agent.session.vitals.effects, setting);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::server::tests::open_test_server;
    use glam::{DVec3, IVec2};
    use voxelcraft::particles::Event;
    use voxelcraft::simulation::damage::Cause;

    /// `ServerLevel.explode`: every blast tells how many cells it reached,
    /// as many whether or not it may break them.
    #[test]
    fn every_blast_tells_what_it_throws_out() {
        let (mut game, dir) = open_test_server("blast-particles");
        game.world.load_test_column(IVec2::ZERO, 60);
        let centre = DVec3::new(8.5, 75.5, 8.5);
        for griefing in ["true", "false"] {
            game.run_console_command(&format!("gamerule mob_griefing {griefing}"));
            for wither in [false, true] {
                game.mobs.entities.particles.drain().for_each(drop);
                if wither {
                    game.wither_explode(centre, 3.0, false, None, false);
                } else {
                    game.explode(centre, 3.0, Cause::CREEPER, false);
                }
                let asked: Vec<Request> = game.mobs.entities.particles.drain().collect();
                let thrown = asked.iter().find_map(|r| match r {
                    Request::Event { pos, event: Event::Blast, data } if *pos == centre => Some(data & 0xffff),
                    _ => None,
                });
                // A ball of air three to four blocks across each way.
                assert!(thrown.is_some_and(|cells| (150..600).contains(&cells)), "{griefing} {wither}: {thrown:?}");
                let large = asked.iter().any(|r| matches!(r, Request::Explosion { large: true, .. }));
                assert_eq!(large, griefing == "true", "`isSmall`");
            }
        }
        drop(game);
        let _ = std::fs::remove_dir_all(dir);
    }
}
