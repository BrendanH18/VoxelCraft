//! v0.16 Track C glue: trial spawners and vaults tick with every player in
//! the world, and their Trial Omen conversions land on those players.
use voxelcraft::entity::trial::{TrialOutcome, TrialPlayer, TrialRules};
use voxelcraft::rules::GameMode;
use voxelcraft::session::PlayerSession;
use voxelcraft::simulation::effects::Effect;

use super::Game;

fn trial_player(s: &PlayerSession) -> TrialPlayer {
    TrialPlayer {
        id: s.id,
        pos: s.player.pos,
        eye: s.player.eye(),
        counts: !s.vitals.is_dead() && !matches!(s.mode, GameMode::Creative | GameMode::Spectator),
        // R8b: a vault counts Creative players too (and, as Java's level
        // player list, the dead).
        counts_for_vaults: s.mode != GameMode::Spectator,
        bad_omen: s.vitals.effects.get(Effect::BadOmen).map(|e| e.amplifier),
        trial_omen: s.vitals.effects.has(Effect::TrialOmen),
    }
}

/// `transformBadOmenIntoTrialOmen` on one player.
fn take_trial_omen(s: &mut PlayerSession, ticks: u32) {
    s.vitals.effects.remove(Effect::BadOmen);
    s.vitals.apply_effect(Effect::TrialOmen, 0, ticks);
}

impl Game {
    pub(super) fn tick_trial(&mut self) {
        let mut players = vec![trial_player(&self.session)];
        players.extend(self.agents.players.values().filter(|b| b.active).map(|b| trial_player(&b.agent.session)));
        // v1.0 final F11: nobody is in a background level but the LAN
        // guests playing there (v1.10 Track 1).
        if !self.host_here() {
            players.remove(0);
        }
        let rules = TrialRules {
            spawner_blocks: self.gamerules.bool("spawner_blocks_work"),
            spawn_mobs: self.gamerules.bool("spawn_monsters"),
            peaceful: self.difficulty == voxelcraft::simulation::difficulty::Difficulty::Peaceful,
        };
        for outcome in self.mobs.entities.tick_trial(&mut self.world, &players, rules) {
            match outcome {
                TrialOutcome::TrialOmen { player, ticks } => {
                    if player == self.session.id {
                        take_trial_omen(&mut self.session, ticks);
                    } else if let Some(bot) = self.agents.by_id_mut(player) {
                        take_trial_omen(&mut bot.agent.session, ticks);
                    }
                }
                TrialOutcome::VaultEject { pos, pitch } => {
                    let sound = crate::audio::Sound::Breeze(voxelcraft::entity::breeze::Cue::VaultEject);
                    self.audio.play(sound, Some(pos), 1.0, (pitch, pitch));
                }
            }
        }
        self.tick_cages();
    }

    /// The client tick of the mobs shown in spawners
    /// (`BaseSpawner.clientTick`), which turn while someone who is alive and
    /// no spectator is within 16 blocks (`Level.hasNearbyAlivePlayer`).
    pub(super) fn tick_cages(&mut self) {
        for p in std::mem::take(&mut self.mobs.entities.spawner_waits) {
            self.world.cage_waits(p);
        }
        let near = |s: &PlayerSession| (!s.vitals.is_dead() && s.mode != GameMode::Spectator).then_some(s.player.pos);
        let host = self.host_here().then(|| near(&self.session)).flatten();
        let others = self.agents.players.values().filter(|b| b.active).filter_map(|b| near(&b.agent.session));
        let players: Vec<glam::DVec3> = host.into_iter().chain(others).collect();
        self.world.tick_cages(|cage| players.iter().any(|p| p.distance_squared(cage) < 16.0 * 16.0));
    }
}

#[test]
fn a_vault_forwards_one_pitched_block_sound_per_reward() {
    use crate::audio::{Sound, SoundSource};
    use crate::inventory::Stack;
    use crate::world::block::Facing;
    use crate::world::trial::{TRIAL_KEY, VaultState, vault::VaultUse, vault_block};
    use glam::{DVec3, IVec2, IVec3};
    let (mut game, dir) = super::server::tests::open_test_server("vault-audio");
    game.world.load_test_column(IVec2::ZERO, 63);
    let cell = IVec3::new(8, 64, 8);
    game.world.set_block(cell, vault_block(Facing::North, VaultState::Active, false));
    assert_eq!(game.world.use_vault(cell, 0, Some(Stack::new(TRIAL_KEY, 1))), VaultUse::Unlocked { consumed: 1 });
    let n = game.world.trial_vault(cell).unwrap().total_ejections;
    game.audio.tap = Some(Vec::new());
    for _ in 0..(34 + n * 20) {
        game.world.maps.game_ticks += 1;
        game.tick_trial();
    }
    let sound = Sound::Breeze(voxelcraft::entity::breeze::Cue::VaultEject);
    let tapped = game.audio.tap.take().unwrap();
    let plays: Vec<_> = tapped.iter().filter(|p| p.0 == sound).collect();
    assert_eq!(plays.len(), n as usize);
    let center = cell.as_dvec3() + DVec3::splat(0.5);
    for (i, &&(_, pos, gain, (lo, hi), source, hurt)) in plays.iter().enumerate() {
        assert_eq!(hurt, None);
        assert_eq!((pos, gain, lo, source), (Some(center), 1.0, hi, SoundSource::Blocks));
        let expected = if n == 1 { 1.2 } else { 0.8 + 0.4 * i as f32 / (n - 1) as f32 };
        assert!((lo - expected).abs() < 1e-6);
    }
    drop(game);
    let _ = std::fs::remove_dir_all(dir);
}
