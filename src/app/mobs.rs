//! Game-side glue for mobs: updating them, player melee, entity events and
//! the `--spawn` / `--wait` debug options.

use std::time::Instant;

use glam::{DVec3, IVec3};

use crate::audio::SoundSource;
use crate::audio::sounds::{Call, Sound, Voice};
use crate::entity::{self, BlastOrigin, Entities, EntityEvent, MobKind, MobSound, PlayerId, Target};
use crate::simulation::damage::Cause;
use voxelcraft::commands::SOUND_SOURCES;
use voxelcraft::commands::sound::NamedSound;

use super::Game;

pub(super) struct Mobs {
    pub entities: Entities,
    /// The current left-button hold started on a mob: don't break blocks
    /// until it's released.
    /// `--spawn` requests, applied once the world has loaded.
    pending: Vec<(MobKind, IVec3, Option<crate::entity::armor::Equipped>)>,
    /// `--spawn allay,x,y,z,item`: liked items by index into `pending`
    /// (main-hand items for other mobs).
    held: Vec<(usize, crate::item::Item)>,
    /// `--spawn kind,x,y,z,baby`: babies by index into `pending`.
    babies: Vec<usize>,
    /// R13b: `--spawn kind,x,y,z,captain`: captains by index into `pending`.
    captains: Vec<usize>,
    /// v1.0 gap Track 7e: `type[:profession[:level]]` of spawned villagers.
    villagers: Vec<(usize, String)>,
    /// v1.1 Track 3: `--spawn-effect` and `--spawn-trial`, by index.
    effects: Vec<(usize, voxelcraft::simulation::effects::Active)>,
    trial: Vec<(usize, crate::entity::armor::ArmorKind)>,
    /// v1.14 Track 11: `--spawn-dragon`.
    dragons: Vec<(DVec3, f32, u32)>,
    /// `--wait`: seconds to keep simulating before a `--screenshot`.
    wait: f64,
    wait_start: Option<Instant>,
    /// `--still-mobs` (see `Entities::still`).
    still: bool,
    /// v1.0 gap Track 8d: `--burning`.
    burning: bool,
    /// Sign text laid out once and redrawn from the cache each frame.
    pub sign_text: crate::render::signs::TextCache,
    /// v1.14 Track 19: the books over enchanting tables.
    pub table_books: crate::entity::model::TableBooks,
}

impl Mobs {
    pub fn new(seed: u64, spawn: Vec<(MobKind, IVec3, Option<crate::entity::armor::Equipped>)>, wait: f64) -> Self {
        Self {
            entities: Entities::new(seed),
            pending: spawn,
            held: Vec::new(),
            babies: Vec::new(),
            captains: Vec::new(),
            villagers: Vec::new(),
            effects: Vec::new(),
            trial: Vec::new(),
            dragons: Vec::new(),
            wait,
            wait_start: None,
            sign_text: Default::default(),
            table_books: Default::default(),
            still: false,
            burning: false,
        }
    }

    pub fn holding(self, held: Vec<(usize, crate::item::Item)>) -> Self {
        Self { held, ..self }
    }

    pub fn babies(self, babies: Vec<usize>) -> Self {
        Self { babies, ..self }
    }

    pub fn captains(self, captains: Vec<usize>) -> Self {
        Self { captains, ..self }
    }

    pub fn villagers(self, villagers: Vec<(usize, String)>) -> Self {
        Self { villagers, ..self }
    }

    /// v1.1 Track 3: `--spawn-effect` and `--spawn-trial`.
    pub fn dressed(
        self,
        effects: Vec<(usize, voxelcraft::simulation::effects::Active)>,
        trial: Vec<(usize, crate::entity::armor::ArmorKind)>,
    ) -> Self {
        Self { effects, trial, ..self }
    }

    pub fn dragons(self, dragons: Vec<(DVec3, f32, u32)>) -> Self {
        Self { dragons, ..self }
    }

    pub fn still(self, still: bool) -> Self {
        Self { still, ..self }
    }

    /// v1.0 gap Track 8d: `--burning`: still mobs hold still on fire.
    pub fn burning(self, burning: bool) -> Self {
        Self { burning, ..self }
    }

    /// Whether `--still-mobs` pins this capture's mobs.
    pub fn still_mobs(&self) -> bool {
        self.still
    }

    /// For `--screenshot`: true once `--wait` seconds have passed since the
    /// first call.
    pub fn waited(&mut self) -> bool {
        let start = *self.wait_start.get_or_insert_with(Instant::now);
        start.elapsed().as_secs_f64() >= self.wait
    }
}

/// v1.13 Track 6: what a blast does besides hurting.
#[derive(Clone, Copy)]
struct Breaks {
    /// Whether the source suppresses the blast sound.
    silent: bool,
    /// False: no block breaks (`ExplosionInteraction.NONE`).
    blocks: bool,
    origin: BlastOrigin,
    /// It sets fires whatever its cause.
    fire: bool,
    /// It posts the `explode` game event first.
    vibrates: bool,
}

impl Breaks {
    const ALL: Breaks =
        Breaks { blocks: true, origin: BlastOrigin::Ordinary, fire: false, vibrates: false, silent: false };
    /// [`Breaks::ALL`] of a blast in the level (`ServerExplosion.explode`).
    const EVENT: Breaks = Breaks { vibrates: true, ..Breaks::ALL };
}

impl Game {
    /// Game loot runs inside the world or entities' mutable tick, where
    /// lending them the command server would alias the same level. Share
    /// one read-only view after the tick functions have run.
    pub(super) fn share_loot_text(&mut self) {
        use voxelcraft::commands::parse::dimension_id;
        use voxelcraft::loot_data::lore::{GameText, Scope};
        let scope = voxelcraft::datapack::game_loot::text_scope();
        let enabled = self.lan.client.is_none() && scope != Scope::None;
        if !enabled && self.world.loot_text.is_none() && self.levels.iter().all(|l| l.world.loot_text.is_none()) {
            return;
        }
        let snapshot = enabled.then(|| {
            let mut players = Vec::new();
            if self.has_host() && self.credits.is_none() {
                let mut host = self.session.loot_view(self.body.actions.selected);
                host.holder = Some(self.lan.profile.clone());
                host.dimension = dimension_id(self.host_dimension_now()).into();
                players.push(host);
            }
            let first_guest = players.len();
            for (dimension, bots) in std::iter::once((self.dimension, &self.agents.players))
                .chain(self.levels.iter().map(|l| (l.dimension, &l.players)))
            {
                for (name, b) in bots.iter().filter(|(_, b)| b.active) {
                    let mut view = b.agent.session.loot_view(b.agent.selected);
                    view.holder = Some(name.clone());
                    view.dimension = dimension_id(dimension).into();
                    players.push(view);
                }
            }
            players[first_guest..].sort_by(|a, b| a.holder.cmp(&b.holder));
            let mut data =
                GameText::new(self.world.loot_text.as_deref(), &self.scoreboard, &self.command_storage, players);
            if scope == Scope::Entities {
                data.add_level(self.dimension, &self.mobs.entities);
                for l in &self.levels {
                    data.add_level(l.dimension, &l.entities);
                }
            }
            std::sync::Arc::new(data)
        });
        self.world.loot_text = snapshot.clone();
        self.mobs.entities.loot_text = snapshot.clone();
        for level in &mut self.levels {
            level.world.loot_text = snapshot.clone();
            level.entities.loot_text = snapshot.clone();
        }
    }

    /// Index of the living mob under the crosshair, if it's within reach and
    /// in front of the targeted block.
    pub(super) fn mob_target(&self) -> Option<usize> {
        self.session.mob_target_with(&self.world, &self.mobs.entities, self.body.actions.selected)
    }

    /// v1.13 Track 3: the F3 screen's line for a mod's mob under the
    /// crosshair: its name, id, base and health. Nothing for any other mob,
    /// so the screen is Java's without mods.
    pub(super) fn custom_mob_line(&self) -> Option<String> {
        let mobs = &self.mobs.entities.mobs;
        if mobs.iter().all(|m| m.custom().is_none()) {
            return None;
        }
        let m = &mobs[self.mob_target()?];
        let base = m.kind.name().replace(' ', "_");
        let missing = if m.custom_def().is_some() { "" } else { ", mod missing" };
        let (health, max) = (m.health, m.max_health());
        Some(format!("Mob: {} ({}, a {base}{missing}) {health:.1} / {max:.1}", m.shown_name(), m.custom_id()?))
    }

    /// The host's sprint state for an attack.
    pub(super) fn sprinting_for_attack(&self) -> bool {
        self.session.player.sprinting
    }

    pub(super) fn release_attack(&mut self) {
        self.body.attack_held = false;
    }

    /// Block breaking is suppressed while aiming at a mob, and for the rest
    /// of a click that started as an attack.
    pub(super) fn attacking(&self) -> bool {
        self.body.attack_held
            || self.session.targets_mob_or_end_fight(&self.world, &self.mobs.entities, self.body.actions.selected)
            || self.lan_player_target(&super::lan::PlayerRef::Host).is_some()
    }

    /// Applies `--spawn` requests (with the other `--place` edits).
    pub(super) fn spawn_pending_mobs(&mut self) {
        if self.mobs.still {
            self.mobs.entities.still = Some(self.session.player.eye());
            self.mobs.entities.still_burning = self.mobs.burning;
        }
        for (pos, yaw, death) in std::mem::take(&mut self.mobs.dragons) {
            self.mobs.entities.wild_dragons.spawn_for_capture(pos, yaw, death);
            // v1.14 Track 19: held still, it never looks for a crystal
            // (`checkCrystals`), so one in reach is healing it from the start.
            let e = &mut self.mobs.entities;
            let healer = e.crystals.list.iter().find(|c| c.pos.distance_squared(pos) < 32.0 * 32.0).map(|c| c.id);
            if let Some(w) = e.wild_dragons.dragons.last_mut() {
                w.dragon.healer = healer;
            }
        }
        let held = std::mem::take(&mut self.mobs.held);
        let babies = std::mem::take(&mut self.mobs.babies);
        let captains = std::mem::take(&mut self.mobs.captains);
        let villagers = std::mem::take(&mut self.mobs.villagers);
        let effects = std::mem::take(&mut self.mobs.effects);
        let trial = std::mem::take(&mut self.mobs.trial);
        for (i, (kind, mut pos, armor)) in std::mem::take(&mut self.mobs.pending).into_iter().enumerate() {
            if pos.y == i32::MIN {
                pos.y = self.world.generator.column(pos.x, pos.z).height + 1;
            }
            // v1.14 Track 11: a waiting trial spawner showing the mob, for
            // the capture scenes.
            if villagers.iter().any(|(at, spec)| *at == i && spec == "spawner") {
                self.world.set_block(pos, crate::world::trial::TRIAL_SPAWNER);
                self.world.override_trial_spawner_entity(pos, kind);
                continue;
            }
            self.mobs.entities.spawn(kind, pos.as_dvec3() + DVec3::new(0.5, 0.0, 0.5));
            // v0.18 Track 6: a pinned mob placed standing on a full block is
            // held from its first tick, before it can hop, swing or wander.
            if self.mobs.still
                && crate::physics::full_collision(&self.world, pos - IVec3::Y)
                && let Some(mob) = self.mobs.entities.mobs.last_mut()
            {
                mob.on_ground = true;
            }
            if let Some(equipped) = armor
                && let Some(mob) = self.mobs.entities.mobs.last_mut()
            {
                mob.equipment.wear_set(equipped.kind, equipped.glint);
            }
            if let Some(&(_, item)) = held.iter().find(|(at, _)| *at == i)
                && let Some(mob) = self.mobs.entities.mobs.last_mut()
            {
                let stack = crate::inventory::Stack::new(item, 1);
                match mob.allay.as_mut() {
                    Some(allay) => allay.liked = Some(stack),
                    // v1.0 second gap round R12d: an enderman carries a
                    // holdable block (`--spawn enderman,x,y,z,grass`).
                    None if mob.kind == entity::MobKind::Enderman && item.block().is_some() => {
                        mob.carried_block = item.block();
                    }
                    // v1.12 Track 3: a saddled mount for the capture scenes
                    // (`--spawn strider,x,y,z,saddle`).
                    None if item == crate::item::Item::SADDLE && mob.mount.is_some() => {
                        if let Some(mount) = mob.mount.as_mut() {
                            mount.slots[0] = Some(stack);
                        }
                    }
                    None => mob.equipment.set(crate::entity::equipment::Slot::MainHand, Some(stack)),
                }
            }
            // v1.1 Track 3: effects (an invisible glowing mob's outline)
            // and trial chamber armor with its trims, for the captures.
            if let Some(mob) = self.mobs.entities.mobs.last_mut() {
                for &(_, a) in effects.iter().filter(|(at, _)| *at == i) {
                    mob.effects.add(a.effect, a.amplifier, a.ticks);
                }
                for &(_, kind) in trial.iter().filter(|(at, _)| *at == i) {
                    crate::entity::trial::wear_trial_armor(mob, kind);
                }
            }
            // R13b: a captain wearing the ominous banner.
            if captains.contains(&i)
                && let Some(mob) = self.mobs.entities.mobs.last_mut()
            {
                crate::entity::raid::make_captain(mob);
            }
            // v1.0 gap Track 7e: a dressed villager for the outfit scenes.
            if let Some((_, spec)) = villagers.iter().find(|(at, _)| *at == i)
                && let Some(v) = self.mobs.entities.mobs.last_mut().and_then(|m| m.villager.as_mut())
            {
                let mut fields = spec.split(':');
                v.map_variant = fields.next().map(str::to_owned);
                if let Some(p) = fields.next() {
                    let p = entity::villager::Profession::ALL.into_iter().find(|j| j.name().eq_ignore_ascii_case(p));
                    v.set_profession(p.unwrap_or_default());
                }
                v.level = fields.next().and_then(|l| l.parse().ok()).unwrap_or(v.level).clamp(1, 5);
            }
            // R11b: a farm animal's climate variant for the capture scenes.
            if let Some((_, spec)) = villagers.iter().find(|(at, _)| *at == i)
                && let Some(v) = voxelcraft::content::farm_variant::FarmVariant::from_name(spec)
                && let Some(mob) = self.mobs.entities.mobs.last_mut()
            {
                mob.set_farm_variant(v);
            }
            // v1.5 Track 1: a wolf's coat, tame or angry, for the capture
            // scenes.
            if let Some((_, spec)) = villagers.iter().find(|(at, _)| *at == i)
                && let Some(mob) = self.mobs.entities.mobs.last_mut()
            {
                mob.pose_wolf_for_capture(spec);
            }
            // v1.1 Track 4: a rabbit's variant or the name Toast, for the
            // capture scenes.
            if let Some((_, spec)) = villagers.iter().find(|(at, _)| *at == i)
                && let Some(mob) = self.mobs.entities.mobs.last_mut().filter(|m| m.kind == entity::MobKind::Rabbit)
            {
                const NAMES: [&str; 6] = ["brown", "white", "black", "white_splotched", "gold", "salt"];
                if spec == "toast" {
                    mob.name = voxelcraft::inventory::StackName::new("Toast").unwrap_or_default();
                } else if spec == "evil" {
                    mob.set_rabbit_variant(99);
                } else if let Some(v) = NAMES.iter().position(|n| n == spec) {
                    mob.set_rabbit_variant(v as u8);
                }
            }
            // v1.2 Track 10: a zombie nautilus's variant (`warm` is the
            // coral one), for the capture scenes.
            if let Some((_, spec)) = villagers.iter().find(|(at, _)| *at == i)
                && let Some(mob) =
                    self.mobs.entities.mobs.last_mut().filter(|m| m.kind == entity::MobKind::ZombieNautilus)
                && let Some(mount) = mob.mount.as_mut()
            {
                mount.variant = u8::from(spec == "warm");
            }
            // v1.12 Track 4: a horse's, donkey's, mule's, undead horse's
            // or llama's look, for the capture scenes.
            if let Some((_, spec)) = villagers.iter().find(|(at, _)| *at == i)
                && let Some(mob) = self.mobs.entities.mobs.last_mut()
                && let Some(look) = entity::mounts::Look::parse(mob.kind, spec)
                && let Some(mount) = mob.mount.as_mut()
            {
                look.apply(mount);
            }
            // v1.14 Tracks 10 to 13: a golem's, witch's or illager's state, a
            // monster's or boss's look, a land or air mob's variant, state
            // and turn, or a water mob's look, for the capture scenes.
            if let Some((_, spec)) = villagers.iter().find(|(at, _)| *at == i) {
                let mob = self.mobs.entities.mobs.last_mut();
                if !mob.is_some_and(|m| m.pose_monster_for_capture(spec) || entity::aquatic::variant::dress(m, spec)) {
                    self.mobs.entities.wear_capture_look(spec);
                }
            }
            // R11c: a tame cat sitting or lying, for the capture scenes.
            if let Some((_, spec)) = villagers.iter().find(|(at, _)| *at == i)
                && matches!(spec.as_str(), "sitting" | "lying")
                && let Some(mob) = self.mobs.entities.mobs.last_mut()
            {
                mob.pose_cat_for_capture(spec == "lying");
            }
            // R11f: a parrot on the host's shoulder, for the capture scenes.
            // `--pose` holds the player in flight, which would let it go
            // (`handleShoulderEntities`), so the host stands instead.
            if villagers.iter().any(|(at, spec)| *at == i && spec == "shoulder") {
                let last = self.mobs.entities.mobs.len() - 1;
                self.session.shoulders.seat_parrot(&mut self.mobs.entities, last, PlayerId::HOST);
                if !self.session.mode.can_fly() {
                    self.session.player.flying = false;
                }
                continue;
            }
            // v1.0 gap Track 7b: a baby for the capture scenes' baby models.
            if babies.contains(&i)
                && let Some(mob) = self.mobs.entities.mobs.last_mut()
            {
                // Animals take their baby age from this on their first tick.
                mob.baby = true;
            }
        }
    }

    /// What the entities see of the players and the world this update.
    pub(super) fn entity_ctx(&self) -> entity::Ctx {
        let mut players = vec![Target {
            invulnerable: self.session.mode.invulnerable(),
            last_hurt: self.session.vitals.cooling_down(),
            difficulty: self.difficulty,
            spectator: self.session.mode == voxelcraft::rules::GameMode::Spectator,
            alive: !self.session.vitals.is_dead(),
            look: self.session.player.forward().as_dvec3(),
            yaw: self.session.player.yaw,
            left_handed: self.settings.left_handed,
            thorns: Target::thorns_of(&self.session.inventory.armor),
            held_enchants: self
                .session
                .inventory
                .get(self.body.actions.selected)
                .map_or(Default::default(), |s| s.active_enchants()),
            shape: self.session.player.collision_shape(),
            gold_armor: crate::entity::nether::wears_gold(&self.session.inventory.armor),
            held_item: self.held_item(),
            offhand_item: self.session.inventory.offhand.map(|s| s.item),
            on_ground: self.session.player.on_ground,
            health: self.session.vitals.health,
            effects: self.session.vitals.effects.mask(),
            armor_pieces: self.session.inventory.armor.iter().flatten().count() as u8,
            head: self.session.inventory.armor[0].and_then(|s| crate::world::skulls::kind_of_item(s.item)),
            gaze_disguise: Target::gaze_disguise_of(self.session.inventory.armor[0]),
            sneaking: self.session.player.sneaking,
            darkness_ticks: self
                .session
                .vitals
                .effects
                .get(voxelcraft::simulation::effects::Effect::Darkness)
                .map_or(0, |e| e.ticks),
            in_water: self.session.player.in_water,
            swimming: self.session.player.swimming,
            time_since_rest: self.session.vitals.time_since_rest,
            // R11c: `isSleeping` and `getSleepTimer()` (cats relax on it).
            sleeping: self.session.sleeping.is_some(),
            sleep_ticks: self.session.sleep_ticks(),
            flying: self.session.player.flying,
            in_powder_snow: self.session.player.in_powder_snow,
            sprinting: self.session.player.sprinting,
            blocking: self.session.blocking(),
            fall_flying: self.session.player.fall_flying,
            fall_distance: self.session.player.collision_context().fall_distance,
            // R11f: Riptide's spin lets shoulder parrots go.
            spin_attack: self.session.player.spin_attack,
            passenger: self.session.player.vehicle.is_some(),
            vel: self.session.player.vel,
            ..Target::new(
                PlayerId::HOST,
                self.session.player.pos,
                self.session.mode.targetable() && !self.session.vitals.is_dead(),
            )
        }];
        // v1.0 gap Track 8e: a player watching the End credits has left the
        // level (`ServerPlayer.showEndCredits`: `removePlayerImmediately`),
        // so no mob, projectile or spawn rule finds them.
        // v1.11 Track 0: nor is a dedicated server's absent host.
        if self.credits.is_some() || !self.host_here() {
            players.clear();
        }
        // Those already in the destination keep playing as the host
        // arrives. Only followers in the single-level fallback wait.
        players.extend(self.agents.targets());
        for p in &mut players {
            p.difficulty = self.difficulty;
            // v1.5 Track 2: teams decide friendly fire for projectiles.
            p.team = self.player_name(p.id).and_then(|name| self.scoreboard.team_key(&name));
        }
        let spawn_light = crate::simulation::lighting::SpawnLight::for_dimension(
            self.dimension,
            self.environment_day_tick(),
            self.weather.rain_level(),
            self.weather.thunder_level(),
        );
        let daylight = match self.dimension {
            crate::world::terrain::Dimension::Overworld => self.weather.dim(super::sky_state(self.day_time).daylight),
            crate::world::terrain::Dimension::Custom(_) if self.dimension.has_skylight() => {
                f32::from(15 - spawn_light.sky_darken) / 15.0
            }
            _ => 0.0,
        };
        entity::Ctx {
            spawn_light,
            players,
            daylight,
            raining: self.weather.is_raining() && self.dimension.can_have_weather(),
            spawning: self.gamerules.bool("spawn_mobs") && (self.host_here() || self.agents.targets().next().is_some()),
            dimension: self.dimension,
        }
    }

    /// v1.14 Track 4: `ServerLevel.tickCustomSpawners`' village siege, in
    /// the Overworld whether or not anyone is there.
    pub(super) fn tick_siege(&mut self, ctx: &entity::Ctx) {
        if self.dimension != crate::world::terrain::Dimension::Overworld || !self.gamerules.bool("spawn_mobs") {
            return;
        }
        let clock = self.day_ticks();
        let enemies = self.gamerules.bool("spawn_monsters")
            && self.difficulty != crate::simulation::difficulty::Difficulty::Peaceful;
        self.mobs.entities.siege_tick(&self.world, ctx, clock, enemies);
    }

    /// As for command UUID lookup, include players of other loaded levels
    /// (including those held aside by with_level), but no offline profiles,
    /// players between levels or host watching the credits.
    pub(super) fn entities_and_players(
        &mut self,
    ) -> (&mut Entities, impl Iterator<Item = (entity::holder::Uuid, PlayerId)> + '_) {
        let host = (self.has_host() && self.credits.is_none()).then_some(&self.session);
        let others = self.levels.iter().chain(&self.across.held);
        let guests = self
            .agents
            .players
            .values()
            .chain(others.flat_map(|l| l.players.values()))
            .filter(|b| b.active && !b.follows_host)
            .map(|b| &b.agent.session);
        let players = host.into_iter().chain(guests).map(|s| (s.profile_uuid, s.id));
        (&mut self.mobs.entities, players)
    }

    /// Drain after both player and entity hits, even on a frozen player
    /// tick. A world position lets the level's guests hear these too.
    pub(super) fn play_player_sounds(&mut self) {
        use voxelcraft::entity::PlayerSound;
        use voxelcraft::event_cues::Cue;
        use voxelcraft::simulation::damage::DamageEffects as E;

        for (pos, sound) in self.mobs.entities.take_player_sounds() {
            match sound {
                PlayerSound::Hurt { player, effects, lethal } => {
                    let cry = match effects {
                        E::Hurt | E::Thorns => Sound::Hurt,
                        E::Burning => Sound::Event(Cue::PlayerHurtOnFire),
                        E::Drowning => Sound::Event(Cue::PlayerHurtDrown),
                        E::Poking => Sound::Event(Cue::PlayerHurtSweetBerryBush),
                        E::Freezing => Sound::Event(Cue::PlayerHurtFreeze),
                    };
                    let local = self.local_sound_level(player) == Some(self.dimension);
                    self.audio.player_hurt(cry, pos, player, local, lethal);
                }
                PlayerSound::Event(cue) => self.audio.play_event(cue, Some(pos), Some(SoundSource::Players)),
            }
        }
    }

    /// MobEffectUtil.addEffectToPlayersAround selects who receives both
    /// Mining Fatigue and the elder's private game event. A potion with
    /// the same effect and duration doesn't carry that event.
    fn elder_guardian_curse(&mut self, player: PlayerId, silent: bool) {
        use voxelcraft::simulation::effects::Effect::MiningFatigue;
        let apply = |s: &mut voxelcraft::session::PlayerSession| {
            let held = s.vitals.effects.get(MiningFatigue);
            if !s.mode.is_survival() || held.is_some_and(|a| a.amplifier >= 2 && !a.ends_within(1199)) {
                return false;
            }
            s.vitals.apply_effect(MiningFatigue, 2, 6000);
            true
        };
        if player == PlayerId::HOST {
            if apply(&mut self.session) {
                self.view.show_elder_curse(self.client_ticks, &mut self.audio, self.session.player.pos, !silent);
            }
            return;
        }
        let local = self.followed_here().any(|(_, b)| b.id == player);
        let Some((name, bot)) = self.agents.players.iter_mut().find(|(_, b)| b.id == player) else { return };
        if !apply(&mut bot.agent.session) {
            return;
        }
        if local {
            bot.view.show_elder_curse(self.client_ticks, &mut self.audio, bot.agent.session.player.pos, !silent);
        }
        if bot.lan_guest
            && let Some(peer) = self.lan.peers.iter_mut().find(|p| p.profile_name() == Some(name.as_str()))
        {
            peer.elder_curse = Some((self.dimension, !silent));
        }
    }

    /// Resolve one LivingEntity.stabAttack in order. Only a mod veto
    /// cancels the facing pushes and dismount along with the damage.
    pub(super) fn mob_stab_player(&mut self, stab: entity::MobSpearHit) {
        use crate::entity::trident::Owner;
        let Some(Owner::Mob(attacker)) = stab.cause.by else { return };
        let mut agent = match stab.player {
            PlayerId::HOST => None,
            id => {
                let Some(bot) = self.agents.by_id_mut(id) else { return };
                Some(&mut bot.agent)
            }
        };
        let (victim, slot, creative) = match &mut agent {
            Some(a) => (&mut a.session, a.selected, a.creative),
            None => (&mut self.session, self.body.actions.selected, false),
        };
        let hits = victim.vitals.hits_landed();
        let shield = if let Some(amount) = stab.damage.map(|d| self.difficulty.mob_damage(d))
            && amount > 0.
            && !creative
            && !victim.mode.invulnerable()
            && !victim.vitals.is_dead()
        {
            let Some(shield) = victim.shield_mob_stab(slot, amount, stab.toward, stab.cause) else {
                self.mobs.entities.finish_player_stab(stab, None);
                return;
            };
            victim.shield_sounds(shield, &mut self.mobs.entities);
            shield
        } else {
            Default::default()
        };
        let victim = if let Some(a) = agent {
            if shield.left > 0. {
                // The shield was already resolved above.
                a.hurt_knocked_from(shield.left, stab.cause, &stab.hit(), None, &mut self.mobs.entities);
            }
            &mut a.session
        } else {
            if shield.broke {
                self.show_popup("Shield broke");
            }
            if shield.left > 0. && self.damage_player_armored(shield.left, stab.cause) > 0. {
                let entities = &mut self.mobs.entities;
                self.session.knocked_back(&stab.hit(), &mut || f64::from(entities.roll_range(0., 1.)));
            }
            &mut self.session
        };
        let entities = &mut self.mobs.entities;
        let landed = victim.vitals.hits_landed() != hits;
        entities.finish_player_stab(stab, Some(landed));
        // A fresh full block still credits the attacker, but hurtServer
        // returns false. Absorption and full Resistance return true.
        if landed || (shield.stopped() && !shield.silent_block) {
            entities.mob_hurt_player(stab.player, attacker);
            entities.note_player_mob_hurt_accepted(stab.player);
        }
        if stab.pushes[0].is_some() {
            victim.shoved(stab.pushes, &mut || f64::from(entities.roll_range(0., 1.)));
        }
        if stab.dismount
            && victim.player.vehicle.take().is_some()
            && let Some(pos) = entities.dismount(&self.world, stab.player)
        {
            // ServerPlayer.teleportTo keeps the motion from both pushes.
            let motion = victim.player.vel;
            victim.set_down(pos);
            victim.player.vel = motion;
        }
        if landed {
            victim.mob_stab_effects(attacker, stab.fire, slot, entities);
        }
    }

    pub(super) fn update_mobs(&mut self, dt: f64) {
        // Entities leave the level with their chunk and return when it loads.
        self.mobs.entities.sync_chunk_entities(&mut self.world);
        // Register new return gateways at age 0 before a traveller can
        // start their cooldown.
        for g in std::mem::take(&mut self.world.generated_gateways) {
            self.mobs.entities.gateways_mut().placed(g);
        }
        // v1.0 final Track F2: entities through portals, before they move.
        self.entity_portals();
        let (entities, players) = self.entities_and_players();
        entities.refresh_player_references(players);
        self.mobs.entities.tell_mods(true);
        self.mobs.entities.halloween = voxelcraft::special_dates::is_halloween();
        let phase = match self.dimension {
            crate::world::terrain::Dimension::Custom(_) => self.dimension.visual_moon_phase(self.day_count),
            _ => self.day_count.rem_euclid(8) as u8,
        };
        self.mobs.entities.moon_brightness = [1.0, 0.75, 0.5, 0.25, 0.0, 0.25, 0.5, 0.75][usize::from(phase)];
        self.mobs.entities.clock_time = self.day_ticks();
        // Natural spawning checks distance to the shared spawn only in its level.
        self.mobs.entities.world_spawn = (self.dimension == self.world_spawn_dimension).then_some(self.world_spawn);
        self.mobs.entities.trader_spawning =
            self.gamerules.bool("spawn_wandering_traders") && self.gamerules.bool("spawn_mobs");
        self.mobs.entities.phantom_spawning = self.gamerules.bool("spawn_phantoms");
        // v0.15 Track E: the `raids` and `spawn_patrols` rules.
        self.mobs.entities.raids.enabled = self.gamerules.bool("raids");
        self.mobs.entities.raids.patrols = self.gamerules.bool("spawn_patrols");
        self.mobs.entities.monster_spawning = self.gamerules.bool("spawn_monsters");
        self.mobs.entities.generation_spawning = self.gamerules.bool("spawn_mobs");
        self.mobs.entities.spawner_blocks = self.gamerules.bool("spawner_blocks_work");
        self.mobs.entities.villager_griefing = self.gamerules.bool("mob_griefing");
        self.mobs.entities.max_entity_cramming = self.gamerules.int("max_entity_cramming");
        self.mobs.entities.mob_loot = self.gamerules.bool("mob_drops");
        self.mobs.entities.neutral_forgive_dead_players = self.gamerules.bool("forgive_dead_players");
        self.mobs.entities.thundering = self.dimension.can_have_weather() && self.weather.thunder_level() > 0.9;
        self.mobs.entities.neutral_universal_anger = self.gamerules.bool("universal_anger");
        self.mobs.entities.village_time = self.day_time;
        self.mobs.entities.village_day = self.day_count;
        self.mobs.entities.game_time = self.world.maps.game_ticks.min(i64::MAX as u64) as i64;
        self.mobs.entities.dimension = self.dimension;
        self.mobs.entities.player_beds.clear();
        // v1.12 Track 1: not a host in another level's bed.
        self.mobs.entities.player_beds.extend(self.session.sleeping_bed().filter(|_| self.host_here()));
        // v1.14 Track 4: the beds of everyone else in this level.
        let others = self.agents.players.values().filter(|b| b.active);
        self.mobs.entities.player_beds.extend(others.filter_map(|b| b.agent.session.sleeping_bed()));
        // Trading screens claim a customer as they open. Rebuilding owners
        // from UI state here could undo a raid's or bell's cancellation.
        let attended = self.host_here();
        // Java keeps the hook while a rod is in either hand.
        let off_rod = self.session.inventory.offhand.is_some_and(|s| s.item == crate::item::Item::FISHING_ROD);
        if !(self.held_item() == Some(crate::item::Item::FISHING_ROD) || off_rod) || self.session.vitals.is_dead() {
            self.mobs.entities.drop_bobber(self.session.id);
        }
        if attended {
            super::seat_rider(
                &self.world,
                &self.mobs.entities,
                &mut self.session.player,
                crate::entity::PlayerId::HOST,
            );
        }
        for bot in self.agents.players.values_mut().filter(|b| b.active) {
            super::seat_rider(&self.world, &self.mobs.entities, &mut bot.agent.session.player, bot.agent.session.id);
        }
        if self.difficulty == crate::simulation::difficulty::Difficulty::Peaceful {
            self.mobs.entities.despawn_hostiles();
        }
        // `ThrownEnderpearl.tick` discards a dead owner's pearls.
        if self.gamerules.bool("ender_pearls_vanish_on_death") {
            let host_dead = self.session.vitals.is_dead();
            let agents = &self.agents;
            self.mobs.entities.discard_pearls_of_dead(|owner| {
                if owner == PlayerId::HOST {
                    host_dead
                } else {
                    agents.players.values().any(|b| b.id == owner && b.agent.session.vitals.is_dead())
                }
            });
        }
        // Fire, redstone and dispensers light TNT for no one (`TntBlock.prime`
        // with no source, `DispenseItemBehavior`'s `PrimedTnt(.., null)`).
        for (cell, short_fuse) in std::mem::take(&mut self.world.primed_tnt) {
            self.mobs.entities.prime_tnt(cell, short_fuse, None);
            self.audio.play_in(SoundSource::Blocks, Sound::Fuse, Some(cell.as_dvec3()), 1.0, (0.95, 1.05));
        }
        // v0.16 Track E: silverfish out of broken infested blocks.
        self.mobs.entities.release_silverfish(&mut self.world.released_silverfish);
        crate::entity::golem::finish_golems(&mut self.world, &mut self.mobs.entities);
        self.finish_withers();
        crate::entity::frog::finish_hatches(&mut self.world, &mut self.mobs.entities);
        for (cell, count) in std::mem::take(&mut self.world.hatched_turtles) {
            self.mobs.entities.hatch_turtles(cell, count);
        }
        let ctx = self.entity_ctx();
        let ticks = self.environment_day_tick();
        self.world.set_bee_clock(self.dimension, ticks);
        self.mobs.entities.tick_lightning(dt, &mut self.world, &ctx, self.weather.is_thundering());
        // Include player interactions and lightning conversions before AI
        // resolves team membership by UUID.
        self.mobs.entities.apply_conversion_scores(&mut self.scoreboard);
        let board = &self.scoreboard;
        self.mobs.entities.set_mob_teams(board.revision, || board.entity_teams());
        let mut smashed = Vec::new();
        let mut arrow_effects = crate::entity::ArrowEffectGate::default();
        // v1.2 Track 4 (GEN-04c): bullets take portals inside their tick.
        self.mobs.entities.nether_trips = self.gamerules.portal_allows_trip_from(self.dimension);
        // v1.8 Track 1: the players as a pack's mob loot tables see their
        // killer (`attacking_player`), only while a pack has such a table.
        if crate::entity::Entities::wants_loot_players() {
            let mut views: Vec<_> = ctx
                .players
                .iter()
                .filter(|t| t.id == PlayerId::HOST)
                .map(|_| {
                    let mut view = self.session.loot_view(self.body.actions.selected);
                    view.holder = Some(self.lan.profile.clone());
                    (PlayerId::HOST, view)
                })
                .collect();
            views.extend(self.agents.loot_views().filter(|(id, _)| ctx.players.iter().any(|t| t.id == *id)));
            self.mobs.entities.set_loot_players(views);
        }
        self.tick_siege(&ctx);
        let others = self.levels.iter().chain(&self.across.held).map(|l| (&l.entities, &l.world));
        let mut events =
            self.mobs.entities.update_world_with_levels(dt, &mut self.world, &ctx, self.difficulty, others);
        self.mobs.entities.apply_conversion_scores(&mut self.scoreboard);
        // v1.3 Track 2 (MOB-05c): `TradeWithPlayerGoal.stop` calls
        // `setTradingPlayer(null)`, closing the owning player's trade screen
        // (host, split-screen seat, or LAN guest) when the trader stops trading.
        // v1.11 integration: a guest's screen closes in a level the host
        // isn't in too, and on a dedicated server.
        let stopped: Vec<u64> = self
            .mobs
            .entities
            .mobs
            .iter()
            .filter_map(|m| m.villager.as_deref())
            .filter(|v| v.wandering && !v.trading)
            .map(|v| v.id)
            .collect();
        for id in stopped {
            if attended && self.inventory_open && self.body.container == super::Container::Trading(id) {
                self.toggle_inventory();
            }
            self.close_pad_trading(id);
            self.close_lan_trading(id);
        }
        self.bullet_portals();
        // v1.0 second gap round R11f: each player's shoulder parrots
        // (`entity::shoulder`): landings, the shoulder ambient and releases.
        for t in &ctx.players {
            let shoulders = if t.id == PlayerId::HOST {
                Some(&mut self.session.shoulders)
            } else {
                self.agents.by_id_mut(t.id).map(|b| &mut b.agent.session.shoulders)
            };
            if let Some(shoulders) = shoulders {
                self.mobs.entities.shoulder_pass(t, shoulders, &mut events);
            }
        }
        // v1.2 Track 7 (PLY-03d): `TamableAnimal.die`: a pet's death message
        // in its owner's chat under `show_death_messages`, finished with the
        // names of whoever it names, as a player's own.
        let pet_deaths = std::mem::take(&mut self.mobs.entities.pet_deaths);
        if !pet_deaths.is_empty() && self.gamerules.bool("show_death_messages") {
            let players = self.player_attackers();
            for d in pet_deaths {
                let mut death = d.death;
                if let (Some(text), Some(pending)) = (death.as_mut(), d.pending.as_ref()) {
                    pending.finish(text, |o| self.attacker(o, &players));
                }
                let line = voxelcraft::simulation::death_message::line(&d.name, death.as_deref());
                log::info!("{line}");
                // v1.3 Track 3 (PLY-03d): Java sends it to the owner alone
                // (host, split-screen seat, or the owning LAN peer).
                self.send_chat_to(d.owner, &line);
            }
        }
        // v1.0 second gap round R12c: the players a living attacker hit this
        // tick (`OwnerHurt` goes with the hit); a hit the hurt cooldown
        // accepts stamps their `lastHurtByMobTimestamp`.
        let mob_hurt: Vec<PlayerId> = events
            .iter()
            .filter_map(|e| match e {
                EntityEvent::OwnerHurt { player, .. } => Some(*player),
                _ => None,
            })
            .collect();
        // v1.2 Track 7: whether the last mob hit on each player landed
        // (`hurtServer` returned true), for the `AttackSound` after it; a
        // landed one turns into the sound itself, handled next.
        let mut hit_landed: Vec<(PlayerId, bool)> = Vec::new();
        let mut then: Option<EntityEvent> = None;
        let mut events = events.into_iter();
        while let Some(event) = then.take().or_else(|| events.next()) {
            match event {
                EntityEvent::AttackSound { target: voxelcraft::entity::nether::Foe::Player(player), sound, pos, .. } => {
                    if hit_landed.iter().any(|&(p, landed)| p == player && landed) {
                        then = Some(EntityEvent::Sound { sound, pos });
                    }
                }
                // Mob targets were resolved with their hits.
                EntityEvent::AttackSound { .. } => {}
                EntityEvent::ArrowEffectsStart { player } => arrow_effects.begin(player),
                EntityEvent::ArrowEffectsEnd => arrow_effects.end(),
                EntityEvent::ProjectileBlockHit { cell, pos, normal, arrow, burning, mob_owned, by, impact } => {
                    self.world.report_target_hit(cell, pos, normal, by);
                    if self.world.hit_redstone_target(cell, pos, normal, arrow)
                        && let Some(voxelcraft::entity::trident::Owner::Player(player)) = by
                    {
                        use voxelcraft::session::{events::Deed, stats::Custom};
                        self.mobs.entities.deeds.push(player, Deed::Stat(Custom::TargetHit));
                    }
                    self.world.touch_redstone_ore(cell);
                    if burning {
                        self.world.light_candle(cell);
                        self.burning_projectile_hit(cell, mob_owned, by);
                    }
                    // v0.16 Track A: `ChorusFlowerBlock.onProjectileHit`: a
                    // projectile that may break blocks breaks the flower.
                    // v1.0 R2: and `DecoratedPotBlock`'s, the pot; both need
                    // `mayInteract` (a mob's projectile `mob_griefing`) and
                    // `mayBreak` (an impact projectile and the rule).
                    if impact
                        && self.gamerules.bool("projectiles_can_break_blocks")
                        && (!mob_owned || self.gamerules.bool("mob_griefing"))
                    {
                        self.world.chorus_flower_shot(cell);
                        self.world.decorated_pot_shot(cell);
                    }
                }
                EntityEvent::PlayerStab(stab) => self.mob_stab_player(stab),
                EntityEvent::PlayerHit { player: PlayerId::HOST, damage, knockback, java, cause } => {
                    // Knockback only lands with damage, so hurt immunity
                    // also stops repeated shoves.
                    let toward = match java.and_then(|hit| hit.away()) {
                        Some(away) => Some(-away),
                        None => Some(-knockback.as_dvec3()),
                    };
                    // v1.0 second gap round R3: a mob's axe disables the
                    // shield that stops it (`Player.blockUsingItem`).
                    let disables = self.mobs.entities.hit_disables_shield(cause);
                    let hits = self.session.vitals.hits_landed();
                    let (accepted, blocked) =
                        self.damage_player_shielded(self.difficulty.mob_damage(damage), cause, toward, disables);
                    let landed = !blocked && self.session.vitals.hits_landed() != hits;
                    hit_landed.retain(|&(p, _)| p != PlayerId::HOST);
                    hit_landed.push((PlayerId::HOST, landed));
                    arrow_effects.record_hit(PlayerId::HOST, if self.session.vitals.is_dead() { 0. } else { accepted });
                    if accepted > 0. && mob_hurt.contains(&PlayerId::HOST) {
                        self.mobs.entities.note_player_mob_hurt_accepted(PlayerId::HOST);
                    }
                    // A hoglin's or zoglin's `blockedByItem` tosses the
                    // player all the same (`HoglinBase.throwTarget`).
                    if blocked
                        && self.mobs.entities.blocked_attacker_tosses(cause)
                        && let Some(hit) = java
                    {
                        let entities = &mut self.mobs.entities;
                        self.session.thrown_while_blocking(&hit, &mut || f64::from(entities.roll_range(0.0, 1.0)));
                    }
                    if accepted > 0. {
                        if let Some(hit) = java {
                            let entities = &mut self.mobs.entities;
                            self.session.knocked_back(&hit, &mut || f64::from(entities.roll_range(0.0, 1.0)));
                        } else if self.session.vitals.last_hit_fresh() {
                            // Only a full hit takes `hurtServer`'s push.
                            self.session.player.hurt_from(knockback.as_dvec3());
                            let resistance = self.session.knockback_resistance();
                            self.session.player.vel +=
                                crate::simulation::survival::knockback_taken(knockback.as_dvec3(), resistance);
                        }
                    }
                }
                EntityEvent::PlayerHit { player, damage, knockback, java, cause } => {
                    arrow_effects.record_hit(player, 0.);
                    hit_landed.retain(|&(p, _)| p != player);
                    if let Some(bot) = self.agents.by_id_mut(player) {
                        let damage = self.difficulty.mob_damage(damage);
                        let hits = bot.agent.session.vitals.hits_landed();
                        let accepted = match java {
                            Some(hit) => bot.agent.hurt_knocked(damage, cause, &hit, &mut self.mobs.entities),
                            None => bot.agent.hurt(damage, cause, knockback.as_dvec3(), &mut self.mobs.entities),
                        };
                        // A shield's block returns before the cooldown counts it.
                        hit_landed.push((player, bot.agent.session.vitals.hits_landed() != hits));
                        arrow_effects
                            .record_hit(player, if bot.agent.session.vitals.is_dead() { 0. } else { accepted });
                        if accepted > 0. && mob_hurt.contains(&player) {
                            self.mobs.entities.note_player_mob_hurt_accepted(player);
                        }
                    }
                }
                // v1.0 second gap round R12: `Entity.push` (the dragon's
                // wings), untouched by knockback resistance.
                EntityEvent::PlayerPushed { player, motion } => {
                    let add = motion * crate::knockback::TICK_RATE;
                    if player == PlayerId::HOST {
                        if !self.session.vitals.is_dead() {
                            self.session.player.vel += add;
                        }
                    } else if let Some(bot) = self.agents.by_id_mut(player) {
                        bot.agent.session.player.vel += add;
                    }
                }
                // v1.10 Track 5: a snowball's hit of 0 pushes only past the
                // hurt cooldown, with the hurt flash and the hurt sound
                // (`broadcastDamageEvent`, `playHurtSound`). v1.12 Track 7:
                // a raised shield facing it stops it with the block sound
                // (`applyItemBlocking`, `BlocksAttacks.onBlocked`).
                EntityEvent::PlayerShove { player, pushes, hurt } => {
                    use voxelcraft::session::{combat::ZeroHit, hands::ShieldHit};
                    let session = if player == PlayerId::HOST {
                        &mut self.session
                    } else if let Some(bot) = self.agents.by_id_mut(player) {
                        &mut bot.agent.session
                    } else {
                        continue;
                    };
                    let entities = &mut self.mobs.entities;
                    let mut jitter = || f64::from(entities.roll_range(0.0, 1.0));
                    match hurt {
                        Some(cause) => match session.zero_hit(cause, pushes, &mut jitter) {
                            ZeroHit::Landed => session.hurt_sound(cause, entities),
                            ZeroHit::Blocked => {
                                session.shield_sounds(ShieldHit { blocked: true, ..ShieldHit::default() }, entities);
                            }
                            ZeroHit::Refused => {}
                        },
                        None => session.shoved(pushes, &mut jitter),
                    }
                }
                EntityEvent::PlayerSonicBoom { player: PlayerId::HOST, damage, push, from } => {
                    // Sonic booms bypass ordinary shields. Custom blockers
                    // still check the direction and their own damage types.
                    let damage = self.difficulty.mob_damage(damage);
                    let toward = from - self.session.player.pos;
                    let slot = self.body.actions.selected;
                    self.session.expect_hit(Cause::SONIC_BOOM);
                    let shield = self.session.shield_intercept(slot, damage, toward);
                    self.session.shield_sounds(shield, &mut self.mobs.entities);
                    let damage = if shield.blocked { shield.left } else { damage };
                    if !shield.stopped() && self.damage_player(damage, Cause::SONIC_BOOM) > 0.0
                    {
                        let resistance = self.session.knockback_resistance();
                        self.session.player.vel += crate::simulation::survival::knockback_taken(
                            push.as_dvec3() * crate::knockback::TICK_RATE,
                            resistance,
                        );
                    }
                }
                EntityEvent::PlayerSonicBoom { player, damage, push, from } => {
                    if let Some(bot) = self.agents.by_id_mut(player) {
                        let damage = self.difficulty.mob_damage(damage);
                        bot.agent.hurt_sonic_boom(damage, push.as_dvec3(), from, &mut self.mobs.entities);
                    }
                }
                EntityEvent::PlayerLightning { player } => {
                    if player == PlayerId::HOST {
                        self.damage_player_armored(5., Cause::LIGHTNING);
                    } else if let Some(bot) = self.agents.by_id_mut(player) {
                        bot.agent.hurt(5., Cause::LIGHTNING, DVec3::ZERO, &mut self.mobs.entities);
                    }
                }
                // v1.2 Track 7 (PLY-03d): a crammed player.
                EntityEvent::PlayerCrammed { player } => {
                    if player == PlayerId::HOST {
                        self.damage_player_armored(6., Cause::CRAMMING);
                    } else if let Some(bot) = self.agents.by_id_mut(player) {
                        bot.agent.hurt(6., Cause::CRAMMING, DVec3::ZERO, &mut self.mobs.entities);
                    }
                }
                // v0.16 Track B: a held rocket pushes a gliding player.
                EntityEvent::RocketBoost { player } => {
                    if player == PlayerId::HOST {
                        self.session.player.rocket_boost();
                    } else if let Some(bot) = self.agents.by_id_mut(player) {
                        bot.agent.session.player.rocket_boost();
                    }
                }
                // v0.16 Track B: `fireworks` damage, never scaled by
                // difficulty, with the rocket's knockback toward it.
                EntityEvent::PlayerFirework { player, damage, from } => {
                    let push = |victim: DVec3| crate::knockback::Hit {
                        pushes: [Some(crate::knockback::Push::hurt(victim, from)), None],
                        punch: None,
                        throw: None,
                    };
                    if player == PlayerId::HOST {
                        let hit = push(self.session.player.pos);
                        let toward = from - self.session.player.pos;
                        if self.damage_player_from(damage, Cause::FIREWORKS, Some(toward)) > 0.0 {
                            let entities = &mut self.mobs.entities;
                            self.session.knocked_back(&hit, &mut || f64::from(entities.roll_range(0.0, 1.0)));
                        }
                    } else if let Some(bot) = self.agents.by_id_mut(player) {
                        let hit = push(bot.agent.session.player.pos);
                        bot.agent.hurt_knocked(damage, Cause::FIREWORKS, &hit, &mut self.mobs.entities);
                    }
                }
                // Its sounds and particles came from the entity pass.
                EntityEvent::FireworkBurst { .. } => {}
                EntityEvent::PlayerFall { player, damage } => {
                    // R11: the rider's own `causeFallDamage` (through
                    // `propagateFallToPassengers`): their Jump Boost raises
                    // `SAFE_FALL_DISTANCE` by a block a level, and
                    // `floor(d - 3 - n)` is `floor(d - 3) - n`.
                    if player == PlayerId::HOST {
                        let boost = self.session.vitals.effects.jump_boost() as f32;
                        let damage = (damage - boost).max(0.0);
                        if damage > 0.0 {
                            self.damage_player(damage, Cause::FALL);
                        }
                    } else if let Some(bot) = self.agents.by_id_mut(player) {
                        let boost = bot.agent.session.vitals.effects.jump_boost() as f32;
                        let damage = (damage - boost).max(0.0);
                        if damage > 0.0 {
                            bot.agent.hurt_fall(damage, &mut self.mobs.entities);
                        }
                    }
                }
                EntityEvent::PlayerBeam { player, physical, magic, guardian } => {
                    let physical = self.difficulty.mob_damage(physical);
                    // v1.0 final F8: `indirectMagic(guardian, guardian)` and
                    // `mobAttack(guardian)`, both naming the guardian.
                    let by = Some(crate::entity::trident::Owner::Mob(guardian));
                    if player == PlayerId::HOST {
                        // v1.0 gap Track 8d: `GuardianAttackGoal.tick`'s two
                        // hits, `indirectMagic` then the attack, which the
                        // hurt cooldown lets in only by its excess.
                        self.damage_player(magic, Cause::GUARDIAN_MAGIC.by(by));
                        self.damage_player_armored(physical, Cause::GUARDIAN_BEAM.by(by));
                    } else if let Some(bot) = self.agents.by_id_mut(player) {
                        bot.agent.hurt_beam(physical, magic, by, &mut self.mobs.entities);
                    }
                }
                // R18: the arrow that just hurt this player stays stuck in them.
                EntityEvent::ArrowStuck { player } => {
                    if arrow_effects.landed_on(player) {
                        if player == PlayerId::HOST {
                            self.session.player.stuck.add_arrow();
                        } else if let Some(bot) = self.agents.by_id_mut(player) {
                            bot.agent.session.player.stuck.add_arrow();
                        }
                    }
                }
                EntityEvent::BeeSting { uid, player, poison } => {
                    let source = self.mobs.entities.mobs.iter().find(|m| m.uid == uid).map(|m| m.pos);
                    let damage = self.difficulty.mob_damage(2.);
                    let applied = if player == PlayerId::HOST {
                        let toward = source.map(|p| p - self.session.player.pos);
                        let hit = self.damage_player_from(damage, Cause::BEE_STING, toward) > 0.;
                        if hit && poison > 0 {
                            self.session.vitals.apply_effect(crate::simulation::effects::Effect::Poison, 0, poison);
                        }
                        hit
                    } else if let Some(bot) = self.agents.by_id_mut(player) {
                        let toward = source.map(|p| p - bot.agent.session.player.pos);
                        bot.agent.session.expect_hit(Cause::BEE_STING);
                        let shield = toward.map(|d| bot.agent.session.shield_intercept(bot.agent.selected, damage, d));
                        if let Some(shield) = shield {
                            bot.agent.session.shield_sounds(shield, &mut self.mobs.entities);
                        }
                        let blocked = shield.is_some_and(|s| s.stopped());
                        let damage = shield.filter(|s| s.blocked).map_or(damage, |s| s.left);
                        let hit = !blocked
                            && bot.agent.hurt(damage, Cause::BEE_STING, DVec3::ZERO, &mut self.mobs.entities) > 0.;
                        if hit && poison > 0 {
                            bot.agent.session.vitals.apply_effect(
                                crate::simulation::effects::Effect::Poison,
                                0,
                                poison,
                            );
                        }
                        hit
                    } else {
                        false
                    };
                    // R18: a sting that hurt leaves its stinger
                    // (`setStingerCount(getStingerCount() + 1)`).
                    if applied {
                        if player == PlayerId::HOST {
                            self.session.player.stuck.add_stinger();
                        } else if let Some(bot) = self.agents.by_id_mut(player) {
                            bot.agent.session.player.stuck.add_stinger();
                        }
                    }
                    // `Bee.doHurtTarget`'s `BEE_STING` on a sting that hurt
                    // plays from the bee (R11d's `confirm_bee_sting`).
                    self.mobs.entities.confirm_bee_sting(uid, applied);
                }
                EntityEvent::PlayerSting { player, damage, cause, poison } => {
                    // Pufferfish contact (`mobAttack`) and guardian thorns both
                    // have a living, non-player cause, so difficulty scales them.
                    let damage = self.difficulty.mob_damage(damage);
                    // R16b: the pufferfish's sting that hurts sends Java's
                    // `PUFFER_FISH_STING` game event: the sting sound at the player.
                    let puffer = cause == Cause::PUFFERFISH;
                    if player == PlayerId::HOST {
                        if self.damage_player_armored(damage, cause) > 0.0 {
                            if poison > 0 {
                                self.session.vitals.apply_effect(crate::simulation::effects::Effect::Poison, 0, poison);
                            }
                            if puffer {
                                self.audio.play_event(voxelcraft::event_cues::Cue::PufferFishSting, None, None);
                            }
                        }
                    } else if let Some(bot) = self.agents.by_id_mut(player)
                        && bot.agent.hurt(damage, cause, DVec3::ZERO, &mut self.mobs.entities) > 0.0
                    {
                        if poison > 0 {
                            bot.agent.session.vitals.apply_effect(crate::simulation::effects::Effect::Poison, 0, poison);
                        }
                        if puffer {
                            let at = bot.agent.session.player.pos;
                            self.audio.play_event(voxelcraft::event_cues::Cue::PufferFishSting, Some(at), None);
                        }
                    }
                }
                EntityEvent::ElderGuardianCurse { player, silent } => self.elder_guardian_curse(player, silent),
                EntityEvent::PlayerEffect { player: PlayerId::HOST, effect, amplifier, ticks } => {
                    if arrow_effects.allows() && self.session.mode.is_survival() {
                        let damage = self.session.vitals.apply_effect(effect, amplifier, ticks);
                        if damage > 0.0 {
                            self.damage_player(damage, Cause::MAGIC);
                        }
                    }
                }
                EntityEvent::PlayerEffect { player, effect, amplifier, ticks } => {
                    if arrow_effects.allows()
                        && let Some(bot) = self.agents.by_id_mut(player)
                        && bot.agent.session.mode.is_survival()
                    {
                        let damage = bot.agent.session.vitals.apply_effect(effect, amplifier, ticks);
                        if damage > 0.0 {
                            bot.agent.hurt(damage, Cause::MAGIC, DVec3::ZERO, &mut self.mobs.entities);
                        }
                    }
                }
                EntityEvent::PlayerActive { player, active } => {
                    if !arrow_effects.allows() {
                        continue;
                    }
                    if player == PlayerId::HOST {
                        if self.session.mode.is_survival() {
                            let damage = self.session.vitals.give_effect(active).0;
                            if damage > 0.0 {
                                self.damage_player(damage, Cause::MAGIC);
                            }
                        }
                    } else if let Some(bot) = self.agents.by_id_mut(player)
                        && bot.agent.session.mode.is_survival()
                    {
                        let damage = bot.agent.session.vitals.give_effect(active).0;
                        if damage > 0.0 {
                            bot.agent.hurt(damage, Cause::MAGIC, DVec3::ZERO, &mut self.mobs.entities);
                        }
                    }
                }
                EntityEvent::AxolotlSupport { player, pos } => {
                    if player == PlayerId::HOST {
                        self.session.axolotl_support(pos);
                    } else if let Some(bot) = self.agents.by_id_mut(player) {
                        bot.agent.session.axolotl_support(pos);
                    }
                }
                EntityEvent::PotionSplashed { pos, colour, instant, silent } => {
                    use crate::particles::{Event, Request};
                    // v1.14 Track 8: level events 2002 and 2007.
                    let event = if instant { Event::InstantSplash } else { Event::Splash };
                    let [r, g, b] = colour.map(u32::from);
                    let cell = pos.floor().as_ivec3();
                    self.world.particles.push(Request::event(cell, event, r << 16 | g << 8 | b));
                    // `SPLASH_POTION_BREAK` plays in `NEUTRAL` (R16b: its own
                    // event, no longer the glass's break).
                    if !silent {
                        self.audio.play_event(voxelcraft::event_cues::Cue::SplashPotionBreak, Some(pos), None);
                    }
                }
                // R14: a water bottle's `douseFire` on the cells in front of
                // the face it hit, with each put-out's sound: fire's break
                // (level event 2001; v1.9 Track 6: Java 26.4's
                // `block.fire.extinguish`), the candle's
                // extinguish and level event 1009's fizz for a campfire.
                EntityEvent::SplashWater { cell, face, owner } => {
                    for (p, what) in self.world.splash_water_on_block(cell, face, owner) {
                        let at = Some(p.as_dvec3() + DVec3::splat(0.5));
                        let (sound, gain, pitch) = match what {
                            crate::world::Dowsed::Fire => {
                                (Sound::Building(crate::audio::building::Cue::FireExtinguish), 1.0, (0.8, 0.8))
                            }
                            crate::world::Dowsed::Candle => (Sound::Fuse, 0.3, (1.8, 2.0)),
                            crate::world::Dowsed::Campfire => (Sound::Fuse, 0.5, (2.0, 2.4)),
                        };
                        self.audio.play_in(SoundSource::Blocks, sound, at, gain, pitch);
                    }
                }
                // R14: `extinguishFire` for a burning player in a water
                // bottle's splash, with `GENERIC_EXTINGUISH_FIRE`.
                EntityEvent::PlayerDoused { player } => {
                    let vitals = if player == PlayerId::HOST {
                        Some((&mut self.session.vitals, self.session.player.pos))
                    } else {
                        self.agents.by_id_mut(player).map(|bot| (&mut bot.agent.session.vitals, bot.agent.session.player.pos))
                    };
                    if let Some((vitals, at)) = vitals
                        && vitals.burning()
                    {
                        vitals.extinguish();
                        self.audio.play_in(SoundSource::Players, Sound::Fuse, Some(at), 0.7, (1.2, 2.0));
                    }
                }
                EntityEvent::PlayerMagic { player: PlayerId::HOST, amount, cause } => {
                    if arrow_effects.allows() && self.session.mode.is_survival() {
                        if amount > 0.0 {
                            self.damage_player(amount, cause);
                        } else {
                            self.session.vitals.health =
                                (self.session.vitals.health - amount).min(self.session.vitals.max_health());
                        }
                    }
                }
                EntityEvent::PlayerMagic { player, amount, cause } => {
                    if arrow_effects.allows()
                        && let Some(bot) = self.agents.by_id_mut(player)
                        && bot.agent.session.mode.is_survival()
                    {
                        if amount > 0.0 {
                            bot.agent.hurt_magic_by(amount, cause, &mut self.mobs.entities);
                        } else {
                            bot.agent.session.vitals.health =
                                (bot.agent.session.vitals.health - amount).min(bot.agent.session.vitals.max_health());
                        }
                    }
                }
                EntityEvent::Explosion { center, power, cause, credit_player, silent } => {
                    self.explosion_event(center, power, cause, credit_player, silent)
                }
                EntityEvent::CartExplosion { center, power, spares_rails, cause, credit_player } => {
                    let origin = BlastOrigin::Cart { spares_rails };
                    self.explode_blocks(center, power, cause, credit_player, Breaks { origin, ..Breaks::EVENT });
                }
                EntityEvent::PortalTntExplosion { center, power, cause, credit_player, silent } => {
                    let breaks = Breaks { origin: BlastOrigin::PortalTnt, silent, ..Breaks::EVENT };
                    self.explode_blocks(center, power, cause, credit_player, breaks);
                }
                EntityEvent::WindBurst(burst) => self.wind_burst(&burst),
                // v0.16 Track C: the Wither's blasts, broken blocks and roses.
                EntityEvent::WitherBlast { center, power, dangerous, owner, silent } => {
                    self.wither_explode(center, power, dangerous, owner, silent)
                }
                EntityEvent::WitherBreak { min, max, pos, uid } => self.wither_break(min, max, pos, uid),
                EntityEvent::WitherRose { pos } => self.wither_rose(pos),
                // v1.0 final F11: its owner is in another level, and goes
                // there (`ThrownEnderpearl.onHit`).
                EntityEvent::PearlLanded { owner, pos } if !self.plays_here(owner) => {
                    self.pearl_owner_away(owner, pos);
                }
                EntityEvent::PearlLanded { owner, pos } => {
                    let mut burst = crate::particles::Burst::new(crate::particles::Kind::Portal, pos + DVec3::Y, 32);
                    burst.spread = DVec3::Y;
                    burst.velocity_spread = DVec3::new(1.0, 0.0, 1.0);
                    self.world.particles.push(crate::particles::Request::Burst(burst));
                    self.pearl_landed(owner, pos);
                }
                EntityEvent::Ignite { player: PlayerId::HOST, secs } => {
                    if self.session.mode.is_survival() {
                        self.session.vitals.ignite(secs);
                    }
                }
                EntityEvent::Ignite { player, secs } => {
                    if let Some(bot) = self.agents.by_id_mut(player)
                        && bot.agent.session.mode.is_survival()
                    {
                        bot.agent.session.vitals.ignite(secs);
                    }
                }
                EntityEvent::IgniteBlock { cell, mob_owned } => {
                    if !mob_owned || self.gamerules.bool("mob_griefing") {
                        self.world.ignite(cell);
                    }
                }
                EntityEvent::Fireball { .. }
                | EntityEvent::ChargedBlast { .. }
                | EntityEvent::MobArrow { .. }
                | EntityEvent::ThrowPotion { .. }
                | EntityEvent::ThrowTrident { .. }
                | EntityEvent::ThrowIceBall { .. }
                | EntityEvent::ShootWindCharge { .. } => {}
                EntityEvent::MobGrief { cell, block, drops, by } => {
                    // `destroyBlock(pos, true, ravager)` or the door goal's
                    // `removeBlock`, both under `mobGriefing`.
                    if self.gamerules.bool("mob_griefing") && self.world.get_block(cell) == Some(block) {
                        if drops {
                            self.world.spill_block(cell, block);
                        }
                        let removed = self.world.set_block(cell, crate::world::block::Block::AIR);
                        self.audio.block_break(block, cell);
                        // v1.0 R15b (AUT-01b): `destroyBlock`'s `block_destroy`
                        // from the ravager (`removeBlock` posts none).
                        if drops && removed {
                            self.world.particles.push(crate::particles::Request::Break { cell, block });
                            let source = crate::world::vibration::EventSource::mob(by);
                            let destroy = crate::world::vibration::GameEvent::BlockDestroy;
                            self.world.emit_block_event(cell, destroy, source, Some(block));
                        }
                    }
                }
                EntityEvent::DoorBroken { cell } => {
                    // v1.0 gap Track 2: `BreakDoorGoal.tick` at 240. The goal
                    // checked `mobGriefing` when it started, so it isn't checked
                    // again. `removeBlock` takes the cell silently; the door's
                    // other half loses its support and `destroyBlock`s with
                    // particles, its break sound and its loot (the door item from
                    // a lower half); then `levelEvent(1021)`.
                    use crate::world::block::{Block, Shaped};
                    let door = |b: Option<Block>| b.filter(|b| b.is_door());
                    if door(self.world.get_block(cell)).is_some() {
                        self.world.set_block(cell, Block::AIR);
                        for other in [cell + IVec3::Y, cell - IVec3::Y] {
                            let Some(block) = door(self.world.get_block(other)) else { continue };
                            if matches!(block.shaped(), Some(Shaped::Door { upper: false, .. })) {
                                self.world.spill_block(other, block);
                            }
                            self.world.set_block(other, Block::AIR);
                            self.world.particles.push(crate::particles::Request::Break { cell: other, block });
                            self.audio.block_break(block, other);
                            let none = crate::world::vibration::EventSource::NONE;
                            let destroy = crate::world::vibration::GameEvent::BlockDestroy;
                            self.world.emit_block_event(other, destroy, none, Some(block));
                        }
                    }
                    let sound = Sound::Illager(voxelcraft::entity::illager::Cue::DoorBreak);
                    let at = cell.as_dvec3() + DVec3::splat(0.5);
                    self.audio.play_in(SoundSource::Hostile, sound, Some(at), 2.0, (0.8, 1.2));
                }
                EntityEvent::TridentBrokeDripstone { cell, mob_owned } => {
                    // `Projectile.mayInteract` (a mob's needs `mobGriefing`,
                    // a player's the world border) and `mayBreak`.
                    let may = voxelcraft::world::utilities::dripstone::trident_may_break(
                        &self.world.border,
                        cell,
                        mob_owned,
                        self.gamerules.bool("projectiles_can_break_blocks"),
                        self.gamerules.bool("mob_griefing"),
                    );
                    if may && let Some(block) = self.world.trident_breaks_dripstone(cell) {
                        self.audio.block_break(block, cell);
                    }
                }
                // R11f: a shoulder parrot's call, in the player's category.
                EntityEvent::ShoulderSound { sound, pos } => match sound {
                    MobSound::EventWith(cue, volume, pitch) if volume > 0 => {
                        let (volume, pitch) = (f32::from(volume) / 1000.0, f32::from(pitch) / 1000.0);
                        self.audio.play_event_with(cue, Some(pos), Some(SoundSource::Players), volume, pitch);
                    }
                    MobSound::Ambient(kind) => {
                        let pitch = voice_pitch(kind, false) + (self.audio.spread(0.2) - 1.0);
                        let gain = 0.7 * mob_volume(kind, false);
                        let sound = Sound::Mob(voice(kind), Call::Ambient);
                        self.audio.play_in(SoundSource::Players, sound, Some(pos), gain, (pitch, pitch));
                    }
                    _ => {}
                },
                EntityEvent::Sound { sound, pos } => {
                    let (sound, gain) = match sound {
                        MobSound::Thunder => {
                            // R15b (ENV-03): `playLocalSound` at the bolt, at
                            // volume 10000 (`java_loudness`): heard everywhere,
                            // panned toward it.
                            self.audio.play_in(SoundSource::Weather, Sound::Thunder, Some(pos), 1., (0.8, 1.));
                            // v1.0 second gap round R15 (ENV-03): `LightningBolt.tick`'s
                            // separate impact at the bolt (volume 2, pitch 0.5–0.7).
                            self.audio.env(voxelcraft::env_cues::Cue::LightningImpact, Some(pos));
                            continue;
                        }
                        // R16c: the shooter's own arrow-hit ding, at their ears.
                        MobSound::Event(voxelcraft::event_cues::Cue::ArrowHitPlayer) => {
                            self.audio.play_event(voxelcraft::event_cues::Cue::ArrowHitPlayer, None, None);
                            continue;
                        }
                        // R16b: Java events at their own volume and pitch.
                        MobSound::Event(cue) => {
                            self.audio.play_event(cue, Some(pos), None);
                            continue;
                        }
                        // A volume of 0 is Java's empty event: nothing plays.
                        MobSound::EventWith(_, 0, _) => continue,
                        MobSound::EventFrom(cue, kind) => {
                            self.audio.play_event(cue, Some(pos), Some(voice(kind).source()));
                            continue;
                        }
                        MobSound::EventWith(cue, volume, pitch) => {
                            let (volume, pitch) = (f32::from(volume) / 1000.0, f32::from(pitch) / 1000.0);
                            self.audio.play_event_with(cue, Some(pos), None, volume, pitch);
                            continue;
                        }
                        // R16: the frog's own events (`ShootTongue`,
                        // `LongJumpToRandomPos`, `TryLaySpawnOnFluidNearLand`,
                        // `FrogspawnBlock`, `Tadpole.ageUp`); Java has no
                        // landing sound of its own (its steps play).
                        MobSound::FrogAction(action) => {
                            use voxelcraft::entity::frog::FrogSound as F;
                            use voxelcraft::event_cues::Cue as C;
                            let cue = match action {
                                F::Tongue => C::FrogTongue,
                                F::Eat => C::FrogEat,
                                F::Jump => C::FrogLongJump,
                                F::Land => continue,
                                F::Lay => C::FrogLaySpawn,
                                F::Hatch => C::FrogspawnHatch,
                                F::Grow => C::TadpoleGrowUp,
                            };
                            self.audio.play_event(cue, Some(pos), None);
                            continue;
                        }
                        MobSound::DecorBroken(kind) => {
                            let effect = voxelcraft::entity::decor::Effect::Broken(kind);
                            super::utilities::decor_feedback(&mut self.audio, pos, effect);
                            continue;
                        }
                        // R4: `Cushion.dropItem`: `CUSHION_BREAK` (1, 1) and
                        // ten of its wool's block particles, which the
                        // entity asks for (v1.14 Track 8).
                        MobSound::CushionBroken(_) => {
                            let cue = crate::audio::building::Cue::CushionBreak;
                            let source = crate::audio::SoundSource::Neutral;
                            self.audio.play_in(source, Sound::Building(cue), Some(pos), 1.0, (1.0, 1.0));
                            continue;
                        }
                        MobSound::Decor(effect) => {
                            super::utilities::decor_feedback(&mut self.audio, pos, effect);
                            continue;
                        }
                        MobSound::Allay(action) => (Sound::Allay(action), 0.8),
                        MobSound::Warden(cue) => (Sound::Warden(cue), warden_volume(cue)),
                        MobSound::Hurt(MobKind::Warden) => (Sound::Warden(voxelcraft::entity::warden::Cue::Hurt), 1.0),
                        MobSound::Death(MobKind::Warden) => {
                            (Sound::Warden(voxelcraft::entity::warden::Cue::Death), 1.0)
                        }
                        MobSound::Weapon(cue) => {
                            super::items::weapon_sound(&mut self.audio, cue, pos);
                            continue;
                        }
                        MobSound::Breeze(cue) => (Sound::Breeze(cue), 1.0),
                        // `levelEvent(1019)` plays at volume 2.
                        MobSound::Illager(cue @ voxelcraft::entity::illager::Cue::DoorAttack) => {
                            (Sound::Illager(cue), 2.0)
                        }
                        MobSound::Illager(cue) => (Sound::Illager(cue), 1.0),
                        MobSound::Raid(cue) => (Sound::Raid(cue), 1.0),
                        MobSound::Flight(cue) => (Sound::Flight(self.far_firework(cue, pos)), 1.0),
                        // `globalLevelEvent(1023)`: the whole dimension hears the Wither arrive.
                        MobSound::Wither(voxelcraft::entity::wither::Cue::Spawn) => {
                            let sound = Sound::Wither(voxelcraft::entity::wither::Cue::Spawn);
                            self.audio.play_in(SoundSource::Hostile, sound, None, 1.0, (1.0, 1.0));
                            continue;
                        }
                        MobSound::Wither(cue) => (Sound::Wither(cue), 1.0),
                        // R16: the shulker's own events (v0.16 Track A had
                        // the nearest shared sounds).
                        MobSound::Shulker(cue) => {
                            use voxelcraft::entity::shulker::Cue;
                            use voxelcraft::event_cues::Cue as C;
                            let cue = match cue {
                                Cue::Open => C::ShulkerOpen,
                                Cue::Close => C::ShulkerClose,
                                Cue::Shoot => C::ShulkerShoot,
                                Cue::Teleport => C::ShulkerTeleport,
                                Cue::BulletHit => C::ShulkerBulletHit,
                                Cue::BulletHurt => C::ShulkerBulletHurt,
                            };
                            self.audio.play_event(cue, Some(pos), None);
                            continue;
                        }
                        MobSound::SulfurCube(cue) => (Sound::SulfurCube(cue), 0.8),
                        // v1.0 gap Track 3b: `makeSound` at volume 1.
                        MobSound::Mount(cue) => (Sound::Mount(cue), 1.0),
                        MobSound::Lead(cue) => (Sound::Lead(cue), 1.0),
                        // v1.0 gap Track 2f: the fox's own sounds; its night
                        // screech plays at volume 2.
                        MobSound::Fox(cue) => {
                            use voxelcraft::entity::fox::Cue;
                            let ambient = 0.7 * mob_volume(MobKind::Fox, false);
                            let volume = match cue {
                                Cue::Sleep => ambient,
                                Cue::Screech => 2.0 * ambient,
                                _ => 1.0,
                            };
                            (Sound::Fox(cue), volume)
                        }
                        // v1.0 gap Track 2g: the launch at volume 1, the
                        // landing's step at 2.
                        // R16: `Goat.playStepSound`, volume 0.15, pitch 1.
                        MobSound::GoatStep => {
                            let sound = Sound::Goat(voxelcraft::entity::animals::long_jump::Cue::Step);
                            self.audio.play_in(SoundSource::Neutral, sound, Some(pos), 0.15, (1.0, 1.0));
                            continue;
                        }
                        MobSound::Goat(cue) => {
                            let landing = cue == voxelcraft::entity::animals::long_jump::Cue::Step;
                            (Sound::Goat(cue), if landing { 2.0 } else { 1.0 })
                        }
                        // v1.0 gap Track 2h: `makeSound` at the villager's
                        // volume, 1.
                        MobSound::VillagerWork(job) => (Sound::VillagerWork(job), 1.0),
                        // v1.0 gap Track 2h: the game's chewing stand-in for
                        // `PANDA_EAT` (Java's volume is 0.5 or 1).
                        // R16: `PANDA_EAT` at `0.5 + 0.5 × nextInt(2)`, `(r - r) × 0.2 + 1`.
                        MobSound::PandaEat => {
                            self.audio.play_event(voxelcraft::event_cues::Cue::PandaEat, Some(pos), None);
                            continue;
                        }
                        MobSound::CopperGolem(action, stage) => (Sound::CopperGolem(action, stage), 0.7),
                        MobSound::Hurt(MobKind::CopperGolem) => {
                            (Sound::CopperGolem(voxelcraft::entity::copper_golem::Sound::Hurt, 0), 0.9)
                        }
                        MobSound::Death(MobKind::CopperGolem) => {
                            (Sound::CopperGolem(voxelcraft::entity::copper_golem::Sound::Death, 0), 0.9)
                        }
                        MobSound::Sniffer(cue) => {
                            use voxelcraft::entity::sniffer::Cue;
                            (Sound::Sniffer(cue), if matches!(cue, Cue::EggCrack | Cue::EggHatch) { 0.7 } else { 1.0 })
                        }
                        // `emitDiggingParticles`: the block's hit sound at volume and pitch 0.5.
                        MobSound::SnifferDigHit(block) => {
                            // v0.18 Track 9: the block's own hit sound.
                            let hit = crate::audio::block_sounds::play(block, crate::audio::BlockCue::Hit);
                            if let Some((sound, ..)) = hit {
                                self.audio.play_in(SoundSource::Neutral, sound, Some(pos), 0.5, (0.5, 0.5));
                            }
                            continue;
                        }
                        MobSound::Bell => (Sound::Bell, 1.0),
                        // Procedural stand-ins for Java's `wandering_trader.disappeared`/`reappeared`.
                        // R16: `UseItemGoal.stop`'s finishing sound, 1,
                        // `0.9 + r × 0.2` (its drinking is the item's).
                        MobSound::TraderDrink(vanished) => {
                            use voxelcraft::event_cues::Cue as C;
                            let cue = if vanished { C::WanderingTraderDisappeared } else { C::WanderingTraderReappeared };
                            self.audio.play_event(cue, Some(pos), None);
                            continue;
                        }
                        // R16c: `AbstractBoat.getPaddleSound`'s own events (1,
                        // `0.8 + r × 0.4`; the water and wood steps stood in).
                        MobSound::BoatPaddle(water) => {
                            use voxelcraft::event_cues::Cue as C;
                            let cue = if water { C::BoatPaddleWater } else { C::BoatPaddleLand };
                            self.audio.play_event(cue, Some(pos), None);
                            continue;
                        }
                        MobSound::BoatSplash => {
                            let water = Sound::Break(crate::audio::sounds::Material::Water);
                            self.audio.play_in(SoundSource::Neutral, water, Some(pos), 1.0, (0.9, 1.1));
                            continue;
                        }
                        // v1.10 Track 5 (UX-02): an item's, projectile's,
                        // cart's or boat's.
                        MobSound::EntitySplash { ambient, volume, pitch } => {
                            let source = if ambient { SoundSource::Ambient } else { SoundSource::Neutral };
                            let (volume, pitch) = (f32::from(volume) / 1000.0, f32::from(pitch) / 1000.0);
                            let water = Sound::Break(crate::audio::sounds::Material::Water);
                            self.audio.play_in(source, water, Some(pos), volume, (pitch, pitch));
                            continue;
                        }
                        // v1.2 Track 7: a mob's `doWaterSplashEffect`.
                        MobSound::Splash { hostile, volume, pitch } => {
                            let source = if hostile { SoundSource::Hostile } else { SoundSource::Neutral };
                            let (volume, pitch) = (f32::from(volume) / 1000.0, f32::from(pitch) / 1000.0);
                            let water = Sound::Break(crate::audio::sounds::Material::Water);
                            self.audio.play_in(source, water, Some(pos), volume, (pitch, pitch));
                            continue;
                        }
                        MobSound::Fuse => (Sound::Fuse, 1.0),
                        // R16: `AbstractSkeleton.performRangedAttack` and the
                        // illusioner's: `SKELETON_SHOOT`, 1, `1 / (r × 0.4 + 0.8)`.
                        MobSound::Bow => {
                            self.audio.play_event(voxelcraft::event_cues::Cue::SkeletonShoot, Some(pos), None);
                            continue;
                        }
                        // v1.0 gap Track 8f: `makeSound(VILLAGER_NO)` at volume 1
                        // and the voice pitch, `(r - r) * 0.2 + 1` (1.5 for a child).
                        MobSound::VillagerNo(baby) => {
                            let pitch = if baby { (1.3, 1.7) } else { (0.8, 1.2) };
                            self.audio.play_in(SoundSource::Neutral, Sound::VillagerNo, Some(pos), 1.0, pitch);
                            continue;
                        }
                        // v1.0 final Track F4: mobs' own footsteps at their
                        // `playStepSound` volume and pitch 1.
                        // R16: every mob's, in the mob's own category.
                        MobSound::Step(kind, cue) => {
                            use voxelcraft::entity::mob_steps::StepCue as C;
                            let source = voice(kind).source();
                            // A fish's flop is `makeSound`: `getVoicePitch`.
                            let fish = matches!(
                                cue,
                                C::CodFlop
                                    | C::SalmonFlop
                                    | C::TropicalFishFlop
                                    | C::PufferfishFlop
                                    | C::TadpoleFlop
                                    | C::SlimeAttack
                            );
                            let pitch = if fish { self.audio.spread(0.2) } else { 1.0 };
                            self.audio.play_in(source, Sound::MobStep(cue), Some(pos), cue.volume(), (pitch, pitch));
                            continue;
                        }
                        // R16: `waterSwimSound`'s volume and `playSwimSound`'s
                        // pitch, 1 ± 0.4 (triangular).
                        MobSound::Swim(kind, cue, hundredths) => {
                            let source = voice(kind).source();
                            let pitch = self.audio.spread(0.4);
                            let volume = f32::from(hundredths) / 100.0;
                            self.audio.play_in(source, Sound::MobStep(cue), Some(pos), volume, (pitch, pitch));
                            continue;
                        }
                        // R16: `Entity.playStepSound`, the block's own step.
                        MobSound::BlockStep(kind, block) => {
                            self.audio.block_step(block, pos, voice(kind).source());
                            continue;
                        }
                        // R16: `AbstractHorse.playStepSound`: the horse's
                        // event at the block's volume (× 0.15) and pitch.
                        MobSound::HorseStep { baby, horse, gallop, block } => {
                            use voxelcraft::entity::mob_steps::StepCue as C;
                            let (name, volume, pitch) = crate::audio::block_sounds::sound_type(block)
                                .map_or(("STONE", 1.0, 1.0), |(n, t)| (n, t.volume, t.pitch));
                            // v1.9 Track 7: a pack's set of the block's sound
                            // set, and Java 26.4's `#sounds_wooden`.
                            let (volume, pitch) = crate::audio::block_sounds::pack_set(name)
                                .map_or((volume, pitch), |s| (s.volume, s.pitch));
                            let wood = voxelcraft::datapack::sound_sets::set_of_sound_type(name)
                                .is_some_and(voxelcraft::datapack::sound_sets::wooden);
                            if let Some(cue) = voxelcraft::entity::mob_steps::horse_step(baby, wood, gallop) {
                                let sound = Sound::MobStep(cue);
                                self.audio.play_in(SoundSource::Neutral, sound, Some(pos), volume * 0.15, (pitch, pitch));
                                if cue == C::HorseGallop && horse && self.audio.chance(0.1) {
                                    // R16c: `playGallopSound`'s baby breath for a foal.
                                    let breathe = if baby {
                                        Sound::Event(voxelcraft::event_cues::Cue::BabyHorseBreathe)
                                    } else {
                                        Sound::MobStep(C::HorseBreathe)
                                    };
                                    self.audio.play_in(SoundSource::Neutral, breathe, Some(pos), volume * 0.6, (pitch, pitch));
                                }
                            }
                            continue;
                        }
                        // v1.0 second gap round R3: attack, shield and equip sounds.
                        MobSound::Named(event) | MobSound::NamedNeutral(event) => {
                            // Everyone near enough hears it by name, as
                            // `/playsound` plays it.
                            let channel = if matches!(sound, MobSound::NamedNeutral(_)) { "neutral" } else { "player" };
                            let source = SOUND_SOURCES.iter().position(|s| *s == channel).unwrap_or(0);
                            let sound = NamedSound::new(event, source);
                            let _ = self.play_named_sound(None, Some((self.dimension, pos)), &sound);
                            continue;
                        }
                        MobSound::Combat(cue) => {
                            let sound = Sound::Combat(cue);
                            self.audio.play_in(sound.source(), sound, Some(pos), cue.volume(), cue.pitch());
                            continue;
                        }
                        MobSound::MobEquip(cue, hostile) => {
                            let source = if hostile { SoundSource::Hostile } else { SoundSource::Neutral };
                            self.audio.play_in(source, Sound::Combat(cue), Some(pos), cue.volume(), cue.pitch());
                            continue;
                        }
                        MobSound::BabyTurtle(death) => {
                            let call = if death { Call::Death } else { Call::Hurt };
                            (Sound::Mob(Voice::BabyTurtle, call), 0.9)
                        }
                        // R11b: the cow, pig and chicken sound variants.
                        MobSound::Farm(v, call) => {
                            use entity::animals::FarmVoice as F;
                            let voice = match v {
                                F::CowMoody => Voice::CowMoody,
                                F::PigBig => Voice::PigBig,
                                F::PigMini => Voice::PigMini,
                                F::ChickenPicky => Voice::ChickenPicky,
                                // R16b: wolves' and cats' variants play their own
                                // events (`MobSound::Event`), never this.
                                F::CatRoyal => Voice::Cat,
                                _ => Voice::Wolf,
                            };
                            let call = [Call::Ambient, Call::Hurt, Call::Death][usize::from(call.min(2))];
                            (Sound::Mob(voice, call), if call == Call::Ambient { 0.7 } else { 0.9 })
                        }
                        // R16: a slime's or magma cube's squish or jump.
                        MobSound::CubeHop(kind, size, landing) => {
                            if let Some((cue, volume, centre)) =
                                voxelcraft::entity::mob_steps::cube_hop(kind, size, landing)
                            {
                                let pitch = if landing {
                                    self.audio.spread(0.2) / 0.8
                                } else {
                                    self.audio.spread(0.2) * centre
                                };
                                let source = voice(kind).source();
                                self.audio.play_in(source, Sound::MobStep(cue), Some(pos), volume.min(1.0), (pitch, pitch));
                            }
                            continue;
                        }
                        // R16: a tiny cube's `hurt_small` and `death_small`.
                        MobSound::SmallCube(kind, cry) => {
                            let v = if kind == MobKind::MagmaCube { Voice::MagmaCubeSmall } else { Voice::SlimeSmall };
                            let call = if cry == voxelcraft::entity::Cry::Death { Call::Death } else { Call::Hurt };
                            let pitch = self.audio.spread(0.2);
                            self.audio.play_in(v.source(), Sound::Mob(v, call), Some(pos), 0.9 * 0.4, (pitch, pitch));
                            continue;
                        }
                        // R16: `getSoundVolume` and `getVoicePitch`
                        // (`(r - r) × 0.2 + 1`, a baby's + 0.5).
                        MobSound::KillerBunny { baby, cry } => {
                            if let Some(cry) = cry {
                                use voxelcraft::entity::Cry;
                                let call = match cry {
                                    Cry::Ambient => Call::Ambient,
                                    Cry::Hurt => Call::Hurt,
                                    Cry::Death => Call::Death,
                                };
                                let base = if call == Call::Ambient { 0.7 } else { 0.9 };
                                let v = if baby { baby_voice(MobKind::Rabbit) } else { voice(MobKind::Rabbit) };
                                let pitch = voice_pitch(MobKind::Rabbit, baby) + (self.audio.spread(0.2) - 1.0);
                                let gain = base * mob_volume(MobKind::Rabbit, baby);
                                self.audio.play_in(
                                    SoundSource::Hostile,
                                    Sound::Mob(v, call),
                                    Some(pos),
                                    gain,
                                    (pitch, pitch),
                                );
                            } else {
                                let cue = voxelcraft::event_cues::Cue::RabbitJump;
                                let p = self.audio.spread(0.2) * 0.8;
                                self.audio.play_in(
                                    SoundSource::Hostile,
                                    Sound::Event(cue),
                                    Some(pos),
                                    cue.volume(),
                                    (p, p),
                                );
                            }
                            continue;
                        }
                        MobSound::Ambient(kind) | MobSound::Hurt(kind) | MobSound::Death(kind) | MobSound::Baby(kind, _) => {
                            use voxelcraft::entity::Cry;
                            let (baby, cry) = match sound {
                                MobSound::Ambient(_) => (false, Cry::Ambient),
                                MobSound::Hurt(_) => (false, Cry::Hurt),
                                MobSound::Death(_) => (false, Cry::Death),
                                MobSound::Baby(_, cry) => (true, cry),
                                _ => unreachable!(),
                            };
                            let call = match cry {
                                Cry::Ambient => Call::Ambient,
                                Cry::Hurt => Call::Hurt,
                                Cry::Death => Call::Death,
                            };
                            let base = if call == Call::Ambient { 0.7 } else { 0.9 };
                            let v = if baby { baby_voice(kind) } else { voice(kind) };
                            let pitch = voice_pitch(kind, baby) + (self.audio.spread(0.2) - 1.0);
                            let gain = base * mob_volume(kind, baby);
                            let source = voice(kind).source();
                            // Giant inherits Monster's generic hit for both hurt and death.
                            let sound = if kind == MobKind::Giant { Sound::Hit } else { Sound::Mob(v, call) };
                            self.audio.play_in(source, sound, Some(pos), gain, (pitch, pitch));
                            continue;
                        }
                        MobSound::Scream => (Sound::Scream, 1.0),
                        MobSound::Teleport => (Sound::Teleport, 0.8),
                        MobSound::Fireball => (Sound::Fireball, 0.9),
                        MobSound::EyeDeath => (Sound::EyeDeath, 0.8),
                        MobSound::DragonFlap => (Sound::DragonFlap, 1.0),
                        MobSound::DragonGrowl => (Sound::DragonGrowl, 1.0),
                        MobSound::DragonRoar => {
                            self.audio.play_in(SoundSource::Hostile, Sound::DragonGrowl, Some(pos), 2.5, (0.8, 1.1));
                            continue;
                        }
                        // R16c: level event 1017, `ENDER_DRAGON_SHOOT` at 10 (the
                        // blaze's shot stood in).
                        MobSound::DragonShoot => {
                            self.audio.play_event(voxelcraft::event_cues::Cue::EnderDragonShoot, Some(pos), None);
                            continue;
                        }
                        // Java uses the generic explosion samples at a
                        // different pitch and in the hostile category.
                        MobSound::DragonFireballExplode => {
                            self.audio.play_in(SoundSource::Hostile, Sound::Explosion, Some(pos), 1.0, (0.9, 1.0));
                            continue;
                        }
                        // Java plays the death to the whole dimension.
                        MobSound::DragonDeath => {
                            self.audio.play(Sound::DragonDeath, None, 1.0, (1.0, 1.0));
                            continue;
                        }
                    };
                    self.audio.play_in(sound.source(), sound, Some(pos), gain, (0.9, 1.1));
                }
                // v1.1 Track 3: an arrow plays its own hit sound
                // (`AbstractArrow.soundEvent`, `entity.arrow.hit` or a
                // crossbow's `item.crossbow.hit`) as a sound event, on blocks
                // too; tridents, rockets, clouds and potions have their own.
                EntityEvent::MobShot { .. }
                | EntityEvent::EntityShot { .. }
                | EntityEvent::Shoot { .. }
                | EntityEvent::LingeringCloud { .. }
                | EntityEvent::MobHit { .. }
                | EntityEvent::MobStab(_)
                | EntityEvent::OwnerHurt { .. }
                | EntityEvent::DragonXp { .. }
                | EntityEvent::MobKilled { .. }
                | EntityEvent::LaidEgg { .. }
                | EntityEvent::Hatched { .. }
                | EntityEvent::ExperienceBurst { .. }
                | EntityEvent::DropEquipment { .. }
                | EntityEvent::ThrowItem { .. }
                | EntityEvent::ItemParticle { .. }
                // Applied by the entities within their tick.
                | EntityEvent::DragonStruck { .. }
                | EntityEvent::DragonHealed { .. }
                | EntityEvent::Vibration { .. }
                // v1.1 Track 6: taken by the entity pass, never returned.
                | EntityEvent::ProjectileLanded { .. } => {}
                EntityEvent::MobTrample { cell, fall, width, height } => {
                    let griefing = self.gamerules.bool("mob_griefing");
                    let none = crate::world::vibration::EventSource::NONE;
                    self.world.trample_farmland(cell, fall, width, height, griefing, none);
                }
                EntityEvent::AnimalBlock { cell, from, to, by } => {
                    let applied = self.world.animal_block_by(cell, from, to, by);
                    // R12e: an enderman's take or put the world refused (the
                    // cell changed first in this tick) is undone, as Java's
                    // synchronous `removeBlock` and `setBlockAndUpdate` never
                    // leave it carrying a block that stayed, or lose one.
                    if !applied && let Some(uid) = by {
                        self.mobs.entities.enderman_block_refused(uid, from, to);
                    }
                }
                EntityEvent::VillagerDoor { cell } => {
                    if self.world.get_block(cell).is_some_and(|b| {
                        matches!(b.shaped(), Some(crate::world::block::Shaped::Door { open: false, upper: false, .. }))
                    }) {
                        self.toggle_door(cell, glam::Vec3::ZERO);
                    }
                }
                EntityEvent::VillagerHarvest { cell, villager } => {
                    if let Some(block) = self.world.get_block(cell)
                        && let Some((crop, age)) = block.as_crop()
                        && age == crop.max_age()
                    {
                        // `HarvestFarmland`: `destroyBlock` (break particles
                        // and sound, the drops for the farmer to pick up);
                        // v1.0 gap Track 2g: the farmer replants from its seeds.
                        self.world.spill_block(cell, block);
                        self.world.set_block(cell, crate::world::block::Block::AIR);
                        self.world.particles.push(crate::particles::Request::Break { cell, block });
                        self.audio.block_break(block, cell);
                        // R15d (AUT-01b): `destroyBlock(…, body)`: from the farmer.
                        let source = crate::world::vibration::EventSource::mob(villager);
                        let destroy = crate::world::vibration::GameEvent::BlockDestroy;
                        self.world.emit_block_event(cell, destroy, source, Some(block));
                    }
                }
                EntityEvent::VillagerPlant { cell, block, villager } => {
                    if self.world.get_block(cell) == Some(crate::world::block::Block::AIR)
                        && self.world.get_block(cell - glam::IVec3::Y).is_some_and(|b| b.is_farmland())
                        && self.world.set_block(cell, block)
                    {
                        // `setBlockAndUpdate`, `block_place` (`Context.of(body,
                        // state)`, R15d: from the farmer), `item.crop.plant`.
                        let source = crate::world::vibration::EventSource::mob(villager);
                        let place = crate::world::vibration::GameEvent::BlockPlace;
                        self.world.emit_block_event(cell, place, source, Some(block));
                        self.audio.block_place(block, cell);
                    }
                }
                EntityEvent::VillagerBonemeal { cell } => {
                    // `BoneMealItem.growCrop` and level event 1505 (v1.0
                    // gap Track 2h: its particles and sound are the world's).
                    self.world.use_bone_meal(cell);
                }
                EntityEvent::VillagerCompost { cell, from, to } => self.world.villager_compost(cell, from, to),
                EntityEvent::RingBell { pos, mob } => {
                    self.world.ring_bell_by(pos, crate::world::vibration::EventSource::mob(mob));
                }
                EntityEvent::VillagerDoorClose { cell } => {
                    if self.world.get_block(cell).is_some_and(|b| {
                        matches!(b.shaped(), Some(crate::world::block::Shaped::Door { open: true, upper: false, .. }))
                    }) {
                        self.toggle_door(cell, glam::Vec3::ZERO);
                    }
                }
                EntityEvent::BreakBlock { cell } => smashed.push(cell),
                // v1.0 second gap round R12b: `ZombieAttackTurtleEggGoal`'s
                // `removeBlock` (no drops; its goal checked `mobGriefing`).
                EntityEvent::ZombieBrokeEgg { cell } => {
                    let egg = self.world.get_block(cell);
                    if egg.is_some_and(|b| crate::world::overworld_blocks::egg_stage(b).is_some()) {
                        self.world.set_block(cell, crate::world::block::Block::AIR);
                        // v1.14 Track 8: twenty puffs from its foot, not the
                        // egg's crumbs (`RemoveBlockGoal.tick`).
                        use crate::particles::{Burst, Kind, Request};
                        let foot = cell.as_dvec3() + glam::DVec3::new(0.5, 0.0, 0.5);
                        self.world.particles.push(Request::Burst(Burst::sent(
                            Kind::Poof,
                            foot,
                            20,
                            glam::DVec3::splat(0.02),
                            0.15,
                        )));
                        // R16c: `Zombie.playBreakSound`: `TURTLE_EGG_BREAK`
                        // (0.7, 0.9–1.1; the block's break stood in).
                        let at = cell.as_dvec3() + glam::DVec3::splat(0.5);
                        self.audio.play_event(voxelcraft::event_cues::Cue::TurtleEggBreak, Some(at), None);
                    }
                }
                // Level event 2008 (`LevelEventHandler`): one explosion particle.
                // v1.0 gap Track 2f: level event 2001 at a block that stays.
                EntityEvent::DestroyEffect { cell } => {
                    if let Some(block) = self.world.get_block(cell).filter(|&b| b != crate::world::block::Block::AIR) {
                        self.world.particles.push(crate::particles::Request::Break { cell, block });
                        self.audio.block_break(block, cell);
                    }
                }
                EntityEvent::DragonSmashed { cell } => {
                    let pos = cell.as_dvec3() + DVec3::splat(0.5);
                    self.world.particles.push(crate::particles::Request::Explosion { pos, large: false });
                }
                EntityEvent::Shove { player: PlayerId::HOST, velocity } => {
                    if self.session.mode.is_survival() && !self.session.vitals.is_dead() {
                        let push = crate::simulation::survival::knockback_taken(
                            velocity.as_dvec3(),
                            self.session.knockback_resistance(),
                        );
                        shove(&mut self.session.player.vel, push);
                    }
                }
                EntityEvent::Shove { player, velocity } => {
                    if let Some(bot) = self.agents.by_id_mut(player)
                        && bot.agent.session.mode.is_survival()
                    {
                        let push = crate::simulation::survival::knockback_taken(
                            velocity.as_dvec3(),
                            bot.agent.session.knockback_resistance(),
                        );
                        shove(&mut bot.agent.session.player.vel, push);
                    }
                }
                EntityEvent::BuildGateway { pos } => self.world.build_gateway(pos),
                // v1.0 final F11: the owner is in another level; the pearl
                // lands at the gateway's mouth.
                EntityEvent::PearlGateway { owner, pos, .. } if !self.plays_here(owner) => {
                    self.pearl_owner_away(owner, pos);
                }
                EntityEvent::PearlGateway { owner, cell, .. } => {
                    if owner == PlayerId::HOST {
                        if !self.session.vitals.is_dead() && self.session.sleeping.is_none() && self.enter_gateway(cell) {
                            // Java 26.4.1: ThrownEnderpearl.onHit teleports the
                            // owner as a non-passenger. Release the seat before
                            // the host can save while the destination loads.
                            self.session.stop_riding(&mut self.mobs.entities);
                        }
                    } else if let Some(name) =
                        self.agents.players.iter().find(|(_, bot)| bot.id == owner).map(|(name, _)| name.clone())
                    {
                        self.guest_gateway(&name, cell);
                    }
                }
                EntityEvent::DragonKilled { first } => {
                    self.world.open_exit_portal(first);
                    self.audio.play(Sound::PortalSpawn, None, 1.0, (1.0, 1.0));
                }
                // v0.16 Track G: End crystals and the dragon respawn ritual.
                EntityEvent::CrystalFire { cell } => {
                    self.world.crystal_fire(cell);
                }
                EntityEvent::ExitPortal { active } => self.world.set_exit_portal(active, false),
                EntityEvent::RespawnPillar { index } => self.respawn_pillar(index),
                EntityEvent::QuietBlast { center, power } => {
                    self.explode_blocks(center, power, Cause::END_CRYSTAL, false, Breaks { blocks: false, ..Breaks::EVENT });
                }
                // v1.9 Track 4: the sulfur cube's cold archetype.
                EntityEvent::FrostWalk { feet, level, by } => {
                    let entities = &self.mobs.entities;
                    let source = crate::world::vibration::EventSource::mob(by);
                    self.world.frost_walk_by(feet, level, |p| entities.cell_occupied(p), source);
                }
            }
        }
        if self.difficulty == crate::simulation::difficulty::Difficulty::Peaceful {
            self.mobs.entities.despawn_hostiles();
        }
        // All the blocks the dragon flew through this tick, in one edit.
        if self.gamerules.bool("mob_griefing") && !smashed.is_empty() {
            smashed.sort_unstable_by_key(|p| (p.x, p.y, p.z));
            smashed.dedup();
            self.world.break_blocks(&smashed);
        }
    }
}

/// Raises `vel` to at least `push` along its direction, so a shove that
/// repeats every tick doesn't build up.
fn shove(vel: &mut DVec3, push: DVec3) {
    let len = push.length();
    if len > 0.0 {
        let along = vel.dot(push / len);
        if along < len {
            *vel += push / len * (len - along);
        }
    }
}

/// Relative loudness of the warden's calls: Java plays most at volume 5
/// (10 for listening, steps and attacks, 3 for roars and booms); the mixer's
/// gain stays within 1 and the distance falloff does the rest.
fn warden_volume(cue: voxelcraft::entity::warden::Cue) -> f32 {
    use voxelcraft::entity::warden::Cue;
    match cue {
        Cue::Heartbeat | Cue::TendrilClicks => 0.8,
        _ => 1.0,
    }
}

/// `getSoundVolume` (v1.0 second gap round R16: every override): the
/// voices' gain, at most 1 (Java's louder mobs carry farther instead,
/// [`Sound::java_range`]); samples stay normalized like the other voices.
fn mob_volume(kind: MobKind, baby: bool) -> f32 {
    use MobKind as K;
    match kind {
        K::Bat => 0.1,
        K::Allay | K::Squid | K::GlowSquid | K::Cow | K::Mooshroom | K::Bee | K::Wolf => 0.4,
        // `AbstractCubeMob`: 0.4 × size (a small cube's).
        K::Slime | K::MagmaCube => 0.4,
        K::Horse
        | K::Donkey
        | K::Mule
        | K::SkeletonHorse
        | K::ZombieHorse
        | K::Llama
        | K::TraderLlama
        | K::Camel
        | K::CamelHusk => 0.8,
        K::HappyGhast if baby => 1.0,
        _ => 1.0,
    }
}

/// `getVoicePitch`'s centre: 1, a baby's 1.5 (a baby zombie villager's 2);
/// the happy ghast's is always 1, a bat's 0.95 of the usual.
fn voice_pitch(kind: MobKind, baby: bool) -> f32 {
    match kind {
        MobKind::HappyGhast => 1.0,
        MobKind::Bat => 0.95,
        MobKind::ZombieVillager if baby => 2.0,
        _ if baby => 1.5,
        _ => 1.0,
    }
}

/// R16: a baby's voice: its own sound set where Java has one
/// (`PigSoundVariant.babySounds` and the like), else the adult's.
fn baby_voice(kind: MobKind) -> Voice {
    match kind {
        MobKind::Pig => Voice::BabyPig,
        MobKind::Chicken => Voice::BabyChicken,
        MobKind::Wolf => Voice::BabyWolf,
        MobKind::Cat => Voice::BabyCat,
        MobKind::Horse => Voice::BabyHorse,
        MobKind::Nautilus => Voice::BabyNautilus,
        MobKind::PolarBear => Voice::BabyPolarBear,
        MobKind::Turtle => Voice::BabyTurtle,
        kind => voice(kind),
    }
}

/// v0.16 Track C: `NOTE_BLOCK_IMITATE_*`, the sound a note block plays with
/// a mob head on it: the mob's own ambient call (the dragon's growl).
pub(super) fn head_note(i: crate::world::gadgets::Instrument) -> Option<Sound> {
    use crate::world::gadgets::Instrument as I;
    let kind = match i {
        I::Zombie => MobKind::Zombie,
        I::Skeleton => MobKind::Skeleton,
        I::Creeper => MobKind::Creeper,
        I::WitherSkeleton => MobKind::WitherSkeleton,
        I::Piglin => MobKind::Piglin,
        I::Dragon => return Some(Sound::DragonGrowl),
        _ => return None,
    };
    Some(Sound::Mob(voice(kind), Call::Ambient))
}

fn voice(kind: MobKind) -> Voice {
    match kind {
        MobKind::Pig => Voice::Pig,
        MobKind::Cow | MobKind::Mooshroom => Voice::Cow,
        MobKind::Bat => Voice::Bat,
        MobKind::Frog => Voice::Frog,
        MobKind::PolarBear => Voice::PolarBear,
        MobKind::Panda => Voice::Panda,
        MobKind::Armadillo => Voice::Armadillo,
        MobKind::Ocelot => Voice::Ocelot,
        MobKind::Sniffer => Voice::Sniffer,
        // The warden's own calls are `Sound::Warden`; this voice is unused.
        MobKind::Warden => Voice::Creaking,
        MobKind::Breeze => Voice::Breeze,
        MobKind::Endermite => Voice::Endermite,
        MobKind::Vindicator => Voice::Vindicator,
        MobKind::Evoker => Voice::Evoker,
        MobKind::Vex => Voice::Vex,
        MobKind::Ravager => Voice::Ravager,
        MobKind::Illusioner => Voice::Illusioner,
        MobKind::HappyGhast => Voice::HappyGhast,
        MobKind::Nautilus => Voice::Nautilus,
        MobKind::ZombieNautilus => Voice::ZombieNautilus,
        MobKind::CamelHusk => Voice::CamelHusk,
        MobKind::Parched => Voice::Parched,
        MobKind::Wither => Voice::Wither,
        MobKind::Shulker => Voice::Shulker,
        MobKind::SulfurCube => Voice::SulfurCube,
        MobKind::Allay => Voice::Allay,
        MobKind::CopperGolem => Voice::Skeleton,
        MobKind::Creaking => Voice::Creaking,
        MobKind::Tadpole => Voice::Tadpole,
        MobKind::Sheep => Voice::Sheep,
        MobKind::Chicken => Voice::Chicken,
        // Giant uses just the hostile category, with no zombie calls.
        MobKind::Zombie | MobKind::Giant => Voice::Zombie,
        MobKind::Husk => Voice::Husk,
        MobKind::Drowned => Voice::Drowned,
        MobKind::ZombieVillager => Voice::ZombieVillager,
        MobKind::Phantom => Voice::Phantom,
        MobKind::Skeleton => Voice::Skeleton,
        MobKind::Stray => Voice::Stray,
        MobKind::Frostbite => Voice::Frostbite,
        MobKind::Bogged => Voice::Bogged,
        MobKind::WitherSkeleton => Voice::WitherSkeleton,
        MobKind::Creeper => Voice::Creeper,
        MobKind::Spider | MobKind::CaveSpider => Voice::Spider,
        MobKind::ZombifiedPiglin => Voice::ZombifiedPiglin,
        MobKind::Enderman => Voice::Enderman,
        MobKind::Blaze => Voice::Blaze,
        MobKind::Silverfish => Voice::Silverfish,
        MobKind::Slime => Voice::Slime,
        MobKind::MagmaCube => Voice::MagmaCube,
        MobKind::Ghast => Voice::Ghast,
        MobKind::Witch => Voice::Witch,
        MobKind::Villager => Voice::Villager,
        MobKind::WanderingTrader => Voice::WanderingTrader,
        // `TraderLlama` extends `Llama`.
        MobKind::TraderLlama | MobKind::Llama => Voice::Llama,
        MobKind::Camel => Voice::Camel,
        MobKind::Horse => Voice::Horse,
        MobKind::SkeletonHorse => Voice::SkeletonHorse,
        MobKind::ZombieHorse => Voice::ZombieHorse,
        MobKind::Donkey => Voice::Donkey,
        MobKind::Mule => Voice::Mule,
        MobKind::IronGolem => Voice::IronGolem,
        MobKind::SnowGolem => Voice::SnowGolem,
        MobKind::Piglin => Voice::Piglin,
        MobKind::PiglinBrute => Voice::PiglinBrute,
        MobKind::Hoglin => Voice::Hoglin,
        MobKind::Zoglin => Voice::Zoglin,
        MobKind::Strider => Voice::Strider,
        MobKind::Cod => Voice::Fish,
        MobKind::Salmon => Voice::Salmon,
        MobKind::TropicalFish => Voice::TropicalFish,
        MobKind::Pufferfish => Voice::Pufferfish,
        MobKind::Turtle => Voice::Turtle,
        MobKind::Squid => Voice::Squid,
        MobKind::GlowSquid => Voice::GlowSquid,
        MobKind::Dolphin => Voice::Dolphin,
        MobKind::Axolotl => Voice::Axolotl,
        MobKind::Guardian => Voice::Guardian,
        MobKind::ElderGuardian => Voice::ElderGuardian,
        MobKind::Cat => Voice::Cat,
        MobKind::Pillager => Voice::Pillager,
        MobKind::Wolf => Voice::Wolf,
        MobKind::Fox => Voice::Fox,
        MobKind::Parrot => Voice::Parrot,
        MobKind::Bee => Voice::Bee,
        MobKind::Rabbit => Voice::Rabbit,
        MobKind::Goat => Voice::Goat,
    }
}

impl Game {
    /// A wind burst ([`voxelcraft::entity::wind::wind_burst`]) over every
    /// player in this world: wind charges, and the shared entry point the
    /// mace's Wind Burst can call.
    pub(super) fn wind_burst(&mut self, burst: &voxelcraft::entity::wind::WindBurst) {
        // A player watching the credits isn't in the level (v1.0 gap Track 8e).
        // v1.12 Track 1: nor is a host in another level, whose arrival
        // doesn't hold back the LAN guests of this one.
        let mut sessions: Vec<&mut voxelcraft::session::PlayerSession> =
            if self.credits.is_none() && self.host_here() { vec![&mut self.session] } else { Vec::new() };
        sessions.extend(
            self.agents.players.values_mut().filter(|b| b.active && !b.follows_host).map(|b| &mut b.agent.session),
        );
        voxelcraft::entity::wind::wind_burst(&mut self.world, &mut self.mobs.entities, &mut sessions, burst);
        if burst.silent {
            return;
        }
        // R16c: a breeze's charge (`BreezeWindCharge.explode`) and the Wind
        // Charged effect's burst (`WindChargedMobEffect`) play
        // `BREEZE_WIND_CHARGE_BURST`; a player's charge its own.
        let breeze = burst.knockback == voxelcraft::entity::wind::BREEZE_KNOCKBACK && !burst.resets_fall;
        let sound = if breeze {
            Sound::Event(voxelcraft::event_cues::Cue::BreezeWindBurst)
        } else {
            Sound::Breeze(voxelcraft::entity::breeze::Cue::Burst)
        };
        self.audio.play_in(SoundSource::Neutral, sound, Some(burst.center), 1.0, (0.9, 1.1));
    }

    /// Before a save: End crystal hits still queued for the next tick are
    /// resolved now, as Java resolves them at once (`EndCrystal.hurtServer`),
    /// so a save never keeps a hit crystal whole. Their blasts go off here
    /// and may hit more crystals, so this repeats (each pass removes one).
    pub(super) fn settle_crystal_hits(&mut self) {
        while self.mobs.entities.crystals.hits_pending() {
            let ctx = self.entity_ctx();
            let mut events = Vec::new();
            self.mobs.entities.settle_crystal_hits(&ctx, &mut events);
            for event in events {
                match event {
                    EntityEvent::Explosion { center, power, cause, credit_player, silent } => {
                        self.explosion_event(center, power, cause, credit_player, silent)
                    }
                    EntityEvent::ExitPortal { active } => self.world.set_exit_portal(active, false),
                    _ => {}
                }
            }
            // What the blasts broke drops now, before the save is written.
            self.spawn_world_drops();
            self.mobs.entities.release_silverfish(&mut self.world.released_silverfish);
        }
    }

    /// v1.0 gap Track 8b: a burning projectile's `onProjectileHit` on a
    /// campfire (`CampfireBlock`: lit unless waterlogged) or TNT
    /// (`TntBlock`: primed and removed while `tnt_explodes`), if it may
    /// interact there (`Projectile.mayInteract`: a mob's only with
    /// `mob_griefing`). v1.0 gap Track 8e: the TNT's owner is the
    /// projectile's owner, `by` (`TntBlock.onProjectileHit`).
    fn burning_projectile_hit(&mut self, cell: IVec3, mob_owned: bool, by: Option<crate::entity::trident::Owner>) {
        if mob_owned && !self.gamerules.bool("mob_griefing") {
            return;
        }
        if self.world.light_campfire(cell) {
            return;
        }
        use crate::world::block::Block;
        if self.world.get_block(cell) == Some(Block::TNT) && self.world.rules.tnt_explodes {
            self.world.set_block(cell, Block::AIR);
            self.mobs.entities.prime_tnt(cell, false, by);
            self.audio.play_in(SoundSource::Blocks, Sound::Fuse, Some(cell.as_dvec3()), 1.0, (0.95, 1.05));
        }
    }

    /// An entity's [`EntityEvent::Explosion`]: `ServerExplosion.explode`
    /// posts `explode` at its centre, then the blast.
    fn explosion_event(&mut self, center: DVec3, power: f32, cause: Cause, credit_player: bool, silent: bool) {
        self.explode_blocks(center, power, cause, credit_player, Breaks { silent, ..Breaks::EVENT });
    }

    /// Blows a hole in the world and hurts everything around `center`.
    /// `cause` completes the death message, as for [`Game::damage_player`].
    pub(super) fn explode(&mut self, center: DVec3, power: f32, cause: Cause, credit_player: bool) {
        self.explode_blocks(center, power, cause, credit_player, Breaks::ALL);
    }

    /// v1.13 Track 6: a mod's blast in the level swapped in
    /// ([`Game::mod_blast`]): [`Game::explosion_event`], which may set fires
    /// or leave the blocks.
    pub(super) fn explode_for_mod(&mut self, blast: &voxelcraft::commands::Blast, cause: Cause, credit_player: bool) {
        let breaks = Breaks { blocks: blast.breaks_blocks, fire: blast.fire, ..Breaks::EVENT };
        self.explode_blocks(blast.pos, blast.power, cause, credit_player, breaks);
    }

    /// [`Game::explode`] with the blocks the blast spares: a primed TNT
    /// minecart's leaves rails and the blocks under them
    /// (`MinecartTNT.getBlockExplosionResistance`, `shouldBlockExplode`),
    /// TNT that came through a portal its Nether portal blocks (R8b).
    fn explode_blocks(&mut self, center: DVec3, power: f32, cause: Cause, credit_player: bool, breaks: Breaks) {
        // `ServerLevel.explode`: the interaction decides whether blocks break
        // and whether their drops decay.
        let mut blast = self.gamerules.explosion(voxelcraft::rules::ExplosionSource::of(cause));
        blast.destroys_blocks &= breaks.blocks;
        // TNT never sets fires, whoever lit it (its text may name a ghast).
        let fire = breaks.fire || !cause.tnt && self.gamerules.explosion_fire(cause.text);
        let find = |world: &mut crate::world::World, wanted: bool| match (wanted, breaks.origin) {
            (false, _) => Vec::new(),
            (true, BlastOrigin::Cart { spares_rails: true }) => world.rail_sparing_exploded_cells(center, power),
            (true, BlastOrigin::PortalTnt) => world.portal_sparing_exploded_cells(center, power),
            (true, _) => world.exploded_cells(center, power),
        };
        // v1.13 Track 5: a mod can refuse the whole blast.
        let source = voxelcraft::rules::ExplosionSource::of(cause);
        if self.mods_refuse_blast(center, power, source, cause, |w| find(w, blast.destroys_blocks)) {
            return;
        }
        if breaks.vibrates {
            self.world.emit_game_event(
                center,
                crate::world::vibration::GameEvent::Explode,
                crate::world::vibration::EventSource::NONE,
                None,
            );
        }
        // `ServerExplosion.explode`: find the cells, hurt entities while the
        // walls about to go still shield them, then break the blocks and set
        // the fires, which a blast that leaves the blocks has too.
        let cells = find(&mut self.world, blast.destroys_blocks || fire);
        // v1.14 Track 8: a blast that leaves the blocks throws out as much.
        let reached = match cells.is_empty() {
            true => self.world.foresee(|w| find(w, true).len()),
            false => cells.len(),
        };
        self.mobs.entities.particles.push(crate::particles::blast(center, power, reached));
        // v1.0 gap Track 8f: whoever was behind the blast (TNT's owner, a
        // ghast) is the attacker of every mob and player it hurts.
        let flags = (credit_player, blast.destroys_blocks);
        self.mobs.entities.explode_from(&self.world, center, power, flags, cause, breaks.origin);
        let direct = breaks.origin.direct_cart().unwrap_or("explosion");
        let blamed = match cause.by {
            Some(crate::entity::trident::Owner::Mob(uid)) => Some(uid),
            _ => None,
        };
        // The host is absent while watching the credits or in another level.
        if self.credits.is_none()
            && self.host_here()
            && let Some((damage, push)) = self.session.blast(&self.world, center, power)
        {
            let toward = Some(center - self.session.player.pos);
            if self.damage_player_from(self.difficulty.mob_damage(damage), cause, toward) > 0.0 {
                self.session.player.hurt_from(push);
                if let Some(uid) = blamed {
                    self.mobs.entities.mob_hurt_player(crate::entity::PlayerId::HOST, uid);
                    self.mobs.entities.note_player_mob_hurt_accepted(crate::entity::PlayerId::HOST);
                }
            }
            self.session.player.vel += push;
            self.session.blown_by(direct);
        }
        for bot in self.agents.players.values_mut().filter(|b| b.active && !b.follows_host) {
            if let Some((damage, push)) = bot.agent.session.blast(&self.world, center, power) {
                let damage = self.difficulty.mob_damage(damage);
                let taken = bot.agent.hurt_blast(damage, cause, direct, center, push, &mut self.mobs.entities);
                if taken > 0.0
                    && let Some(uid) = blamed
                {
                    self.mobs.entities.mob_hurt_player(bot.id, uid);
                    self.mobs.entities.note_player_mob_hurt_accepted(bot.id);
                }
            }
        }
        if blast.destroys_blocks {
            let drops = self.gamerules.bool("block_drops");
            // R4: beds and respawn anchors blow up with no source entity
            // (`level.explode(null, ...)`), which snow's loot needs.
            // v1.3 Track 3 (FOO-01b): `BeehiveBlock.getDrops` releases bees
            // only for TNT, creeper, Wither skull, Wither and TNT minecart
            // blasts (Wither and Wither skulls go through `wither.rs`).
            if cause.kind == voxelcraft::simulation::damage::Cause::BAD_RESPAWN_POINT.kind {
                self.world.detonate_sourceless(&cells, power, drops, blast.drop_decay, fire);
            } else {
                let releases_bees = cause.tnt || cause.text == Cause::CREEPER.text;
                self.world.detonate_with_bee_release(&cells, power, drops, blast.drop_decay, fire, releases_bees);
            }
        } else if fire {
            self.world.set_blast_fires(&cells);
        }
        // TNT caught in the blast goes off soon after, lit by whoever was
        // behind it (`TntBlock.wasExploded`: `explosion.getIndirectSourceEntity()`,
        // v1.0 gap Track 8e).
        for (cell, short_fuse) in std::mem::take(&mut self.world.primed_tnt) {
            self.mobs.entities.prime_tnt(cell, short_fuse, breaks.origin.indirect_source(cause));
        }
        if !breaks.silent {
            self.audio.play(Sound::Explosion, Some(center), 1.0, (0.9, 1.05));
        }
    }

    /// v0.16 Track G: `SUMMONING_PILLARS` rebuilds pillar `index`: its top
    /// cleared, a power 5 blast with no source at the cap (breaking
    /// blocks), the spike rebuilt, and a new invulnerable crystal beaming
    /// at (0, 128, 0).
    fn respawn_pillar(&mut self, index: usize) {
        let Some(p) = self.world.generator.end().and_then(|e| e.pillars().get(index).copied()) else { return };
        self.world.clear_spike_top(&p);
        let center = DVec3::new(f64::from(p.x) + 0.5, f64::from(p.top), f64::from(p.z) + 0.5);
        let power = crate::entity::dragon::PILLAR_BLAST;
        self.explode_blocks(center, power, Cause::EXPLOSION, false, Breaks::EVENT);
        self.world.build_spike(&p);
        let beam = Some(crate::entity::dragon::RESPAWN_BEAM);
        self.mobs.entities.crystals.spawn(p.crystal(), beam, true, true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::server::tests::open_test_server;
    use crate::entity::{minecart::CartKind, trident::Owner};
    use crate::world::block::Block;

    #[test]
    fn rocket_hands_follow_each_players_live_arm_setting_and_inventory() {
        use voxelcraft::{agent::Agent, content::fireworks::FIREWORK_ROCKET, inventory::Stack};
        let (mut game, dir) = open_test_server("rocket-hands");
        game.server = None;
        let stack = Stack::new(FIREWORK_ROCKET, 2);
        game.session.player.yaw = 1.25;
        game.session.inventory.offhand = Some(stack);
        game.agents.insert("Guest".into(), Agent::new(game.session.player.pos));
        let guest = game.agents.players.get_mut("Guest").unwrap();
        guest.active = true;
        guest.agent.session.player.yaw = 2.5;
        guest.agent.session.inventory.slots[guest.agent.selected] = Some(stack);
        for left in [true, false] {
            game.settings.left_handed = left;
            game.agents.players.get_mut("Guest").unwrap().look.1 = !left;
            let ctx = game.entity_ctx();
            let [host, guest] = &ctx.players[..] else { panic!("expected host and guest") };
            assert_eq!((host.left_handed, host.yaw, host.offhand_item), (left, 1.25, Some(stack.item)));
            assert_eq!((guest.left_handed, guest.yaw, guest.held_item), (!left, 2.5, Some(stack.item)));
        }
        drop(game);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_flame_arrow_blasts_a_tnt_cart_and_checks_the_track_during_the_hit_update() {
        for primed in [false, true] {
            let (mut game, dir) = open_test_server("cart-arrow-blast");
            game.server = None;
            game.world.load_test_column(glam::IVec2::ZERO, 60);
            let rail = IVec3::new(8, 75, 8);
            game.world.set_block(rail - IVec3::Y, Block::STONE);
            game.world.set_block(rail, Block::RAIL);
            game.session.set_mode(voxelcraft::rules::GameMode::Survival);
            let entities = &mut game.mobs.entities;
            let id = entities.place_cart(&game.world, CartKind::Tnt, rail).unwrap();
            entities.cart_mut(id).unwrap().fuse = primed.then_some(40);
            entities.tick_minecarts(&mut game.world, &[]);
            let at = entities.cart(id).unwrap().pos;
            game.session.player.pos = at + DVec3::Z * 6.;
            let mut arrow = entity::Arrow::shot(at + DVec3::new(-1.25, 0.35, 0.), DVec3::X, 1., true);
            arrow.enchants.set(voxelcraft::enchant::Enchantment::Flame, 1);
            arrow.owner = Some(PlayerId(17));
            entities.arrows.push(arrow);
            game.update_mobs(0.05);
            assert!(game.mobs.entities.cart(id).is_none());
            assert_eq!(game.session.vitals.kill_credit(), Some(Owner::Player(PlayerId(17))));
            assert_eq!(game.world.get_block(rail).is_some_and(Block::is_rail), primed);
            drop(game);
            let _ = std::fs::remove_dir_all(dir);
        }
    }

    #[test]
    fn tnt_cart_blast_credits_damage_but_does_not_own_the_tnt_block_it_lights() {
        let (mut game, dir) = open_test_server("cart-blast-credit");
        game.server = None;
        game.world.load_test_column(glam::IVec2::ZERO, 60);
        let center = DVec3::new(8.5, 75., 8.5);
        game.session.set_mode(voxelcraft::rules::GameMode::Survival);
        game.session.player.pos = center + DVec3::X * 6.;
        let by = Some(Owner::Player(PlayerId(17)));
        let entities = &mut game.mobs.entities;
        let id = entities.spawn_cart(CartKind::Tnt, center);
        entities.explode_by(&game.world, center + DVec3::Z * 4., 2., (true, true), by);
        entities.cart_mut(id).unwrap().fuse = Some(0);
        game.world.set_block(center.floor().as_ivec3() - IVec3::Z, Block::TNT);
        entities.tick_minecarts(&mut game.world, &[]);
        game.update_mobs(0.05);
        assert_eq!(game.session.vitals.kill_credit(), by);
        assert_eq!(game.mobs.entities.tnt.len(), 1);
        assert_eq!(game.mobs.entities.tnt[0].owner, None);
        drop(game);
        let _ = std::fs::remove_dir_all(dir);
    }
}
