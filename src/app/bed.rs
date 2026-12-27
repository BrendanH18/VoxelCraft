//! Beds: breaking both halves together, lying down in one, which also sets
//! the respawn point, and sleeping through the night.
//!
//! v1.14 Track 4: one path for the host, split-screen seats, LAN guests and
//! CLI agents follows Java 26.4.1's `AbstractBedBlock.useWithoutItem` and
//! `ServerPlayer.startSleepInBed` in their own order, and each level counts
//! its own sleepers ([`voxelcraft::simulation::sleep`]). The adapters say
//! only whose hand it was and where that player's messages show.

use glam::{DVec3, IVec3};

use crate::audio::sounds::Sound;
use crate::render::ui::Ui;
use crate::world::block::{Block, Facing};
use crate::world::colour_blocks::straw_bed;
use crate::world::custom_dimension::Clock;
#[cfg(test)]
use crate::world::terrain::Dimension;
use voxelcraft::commands::{Output, PlayedSound};
use voxelcraft::rules::GameMode;
use voxelcraft::session::PlayerSession;
use voxelcraft::session::stats::Custom;
use voxelcraft::simulation::sleep::{self, BedProblem};

use super::Game;
use super::lan::PlayerRef;

/// A whole bed: both halves in place.
#[derive(Clone, Copy)]
struct Bed {
    foot: IVec3,
    head: IVec3,
    /// From the foot to the head.
    facing: Facing,
    straw: bool,
}

impl Bed {
    /// Where its sleeper lies: `LivingEntity.setPosToBed` puts them at the
    /// head's centre, 0.125 above the bed's sleep height (the sleeping box
    /// then settles onto it).
    fn lie(self) -> DVec3 {
        // `StrawBedBlock.getSleepHeight`: the top of the foot's shape.
        let height = if self.straw { 4.0 / 16.0 } else { Block::BED_FOOT.height() };
        self.head.as_dvec3() + DVec3::new(0.5, height + 0.125, 0.5)
    }
}

/// What using a bed came to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BedUse {
    /// Half a bed, or a player who can't lie down: no answer at all.
    Nothing,
    /// `BedRule.destroyOnUse`: it blew up, or fell apart if it was straw.
    Destroyed(Option<&'static str>),
    /// A rule can refuse sleep silently or supply its own overlay.
    Denied(Option<&'static str>),
    /// `kickVillagerOutOfBed`: the villager in it got up.
    TurnedOut,
    Refused(BedProblem),
    /// The player lies in it; the message is for a night that can't pass.
    LayDown(Option<&'static str>),
}

impl BedUse {
    /// The overlay message on the player's screen.
    fn overlay(self) -> Option<&'static str> {
        match self {
            Self::Refused(problem) => Some(problem.message()),
            Self::LayDown(note) | Self::Denied(note) | Self::Destroyed(note) => note,
            Self::Nothing | Self::TurnedOut => None,
        }
    }
}

impl Game {
    /// Bed explosions use the same two-cell removal helper as mining, but
    /// `BedBlock.useWithoutItem` removes both halves without drops.
    pub(super) fn break_bed_partner(&mut self, pos: IVec3, half: Block) {
        self.world.break_bed_partner(pos, half, false);
    }

    /// The host right-clicks the bed at `pos`.
    pub(super) fn use_bed(&mut self, pos: IVec3) {
        let used = self.use_bed_as(&PlayerRef::Host, pos);
        if let Some(message) = used.overlay() {
            self.show_popup(message);
        }
        if !matches!(used, BedUse::LayDown(_)) {
            return;
        }
        self.keys.clear();
        self.body.left_held = false;
        self.body.right_held = false;
        self.body.actions.reset();
        self.session.cancel_mining();
        self.session.cancel_consumption();
        // Java plays no sound for lying down (R16 removed the stand-in).
    }

    /// `AbstractBedBlock.useWithoutItem`: `who` uses the bed at `pos`. It is
    /// destroyed if its rule says so, before testing occupancy. A reachable
    /// and unobstructed bed can set spawn even if sleep is refused.
    fn use_bed_as(&mut self, who: &PlayerRef, pos: IVec3) -> BedUse {
        let Some(bed) = self.bed_at(pos) else { return BedUse::Nothing };
        if self.player(who).is_none_or(|s| s.mode == GameMode::Spectator) {
            return BedUse::Nothing;
        }
        let rule = self.dimension.bed_rule(bed.straw);
        if rule.destroy_on_use {
            self.destroy_bed_on_use(bed.head);
            return BedUse::Destroyed(rule.error_message.as_deref());
        }
        if self.mobs.entities.turn_out_of_bed(&self.world, bed.head) {
            return BedUse::TurnedOut;
        }
        if self.level_sessions().any(|s| s.sleeping_bed() == Some(bed.head)) {
            return BedUse::Refused(BedProblem::Occupied);
        }
        let Some(s) = self.player(who).filter(|s| s.sleeping.is_none() && !s.vitals.is_dead()) else {
            return BedUse::Nothing;
        };
        if !sleep::bed_in_range(s.player.pos, bed.head, bed.foot) {
            return BedUse::Refused(BedProblem::TooFarAway);
        }
        if sleep::bed_obstructed(&self.world, bed.head, bed.foot) {
            return BedUse::Refused(BedProblem::Obstructed);
        }
        let (id, creative) = (s.id, s.mode.is_creative());
        let dark = self.dark_enough_to_sleep();
        if rule.can_set_spawn(dark) {
            self.set_bed_spawn(who, bed.foot);
        }
        if !rule.can_sleep(dark) {
            return BedUse::Denied(rule.error_message.as_deref());
        }
        if !creative && self.mobs.entities.monsters_prevent_rest(id, sleep::monster_box(bed.head)) {
            return BedUse::Refused(BedProblem::NotSafe);
        }
        let at = bed.lie();
        let session = match who {
            PlayerRef::Host => &mut self.session,
            PlayerRef::Agent(name) => {
                let Some(bot) = self.agents.players.get_mut(name) else { return BedUse::Nothing };
                bot.agent.previous_pos = at;
                bot.agent.remaining = 0;
                &mut bot.agent.session
            }
        };
        // `LivingEntity.startSleeping` leaves a vehicle first.
        if session.player.vehicle.is_some() {
            session.stop_riding(&mut self.mobs.entities);
        }
        session.begin_sleep(Some((bed.head, bed.facing)), at);
        session.stats.award(sleep_stat(bed.straw));
        // `BedBlock.destroyOnLeave` is empty. Only `StrawBedBlock`
        // removes its halves, and only when its own rule asks for it.
        if bed.straw && rule.destroy_on_leave {
            self.world.straw_sleepers_mut().push((bed.head, at));
        }
        let impossible = self.gamerules.int("players_sleeping_percentage") > 100;
        BedUse::LayDown(impossible.then_some(sleep::NOT_POSSIBLE))
    }

    /// The whole bed with a half at `pos`: `useWithoutItem` does nothing
    /// when the other half is missing.
    fn bed_at(&self, pos: IVec3) -> Option<Bed> {
        if let Some((foot, head, facing)) = self.straw_bed_halves(pos) {
            return Some(Bed { foot, head, facing, straw: true });
        }
        let half = self.world.get_block(pos).filter(|b| b.is_bed())?;
        let partner = self.world.bed_partner(pos, half)?;
        let (foot, head) = if half.is_bed_head() { (partner, pos) } else { (pos, partner) };
        let (head, facing) = crate::world::dismount::bed_orientation(foot, head)?;
        Some(Bed { foot, head, facing, straw: false })
    }

    /// `ServerPlayer.setRespawnPosition` from a bed: it keeps the player's
    /// look every time (v1.0 R2) and tells them when the bed is another one,
    /// in chat (`sendSystemMessage`).
    fn set_bed_spawn(&mut self, who: &PlayerRef, foot: IVec3) {
        let session = match who {
            PlayerRef::Host => &mut self.session,
            PlayerRef::Agent(name) => match self.agents.players.get_mut(name) {
                Some(bot) => &mut bot.agent.session,
                None => return,
            },
        };
        if session.set_spawn_bed(self.dimension, foot) {
            self.tell_spawn_set(who);
        }
    }

    /// `ServerPlayer.setRespawnPosition`'s line for a bed or a respawn
    /// anchor, in the player's own chat.
    pub(super) fn tell_spawn_set(&mut self, who: &PlayerRef) {
        match who {
            PlayerRef::Agent(name) if self.pad_view(name).is_none() => {
                // Guests are away from the peer list while their inputs run
                // (`drive_lan`), so the line goes out with the commands' own.
                let Some(id) = self.agents.players.get(name).map(|b| b.agent.session.id) else { return };
                self.command_outputs.push(Output::Chat(id, sleep::SPAWN_SET.into()));
            }
            _ => self.chat_line(sleep::SPAWN_SET),
        }
    }

    /// An agent's `sleep`: uses the bed it's looking at, by the same rules
    /// as everyone. Anything but lying down is an error with Java's words.
    pub(super) fn agent_sleep(&mut self, name: &str) -> Result<(), String> {
        let agent = &self.agents.players[name].agent;
        let pos = agent.action_block(&self.world, "bed")?;
        if !self.world.get_block(pos).is_some_and(|b| b.is_bed() || is_straw(Some(b))) {
            return Err("not looking at a bed".into());
        }
        match self.use_bed_as(&PlayerRef::Agent(name.to_owned()), pos) {
            BedUse::LayDown(_) => Ok(()),
            BedUse::Refused(problem) => Err(problem.message().into()),
            BedUse::Destroyed(note) => Err(note.unwrap_or("the bed was destroyed").into()),
            BedUse::Denied(note) => Err(note.unwrap_or("you can't sleep in this bed").into()),
            BedUse::TurnedOut => Err("a villager was asleep in this bed and has got up".into()),
            BedUse::Nothing => Err("you can't lie down in this bed".into()),
        }
    }

    /// Agent `name` (a controller seat or LAN guest) uses the bed at `pos`.
    /// Returns whether they lay down and the overlay message for their
    /// screen.
    pub(super) fn agent_use_bed(&mut self, name: &str, pos: IVec3) -> (bool, Option<String>) {
        let used = self.use_bed_as(&PlayerRef::Agent(name.to_owned()), pos);
        (matches!(used, BedUse::LayDown(_)), used.overlay().map(Into::into))
    }

    /// Foot, head and foot-to-head facing of the whole straw bed at `pos`;
    /// `None` for anything else, a straw bed missing its other half
    /// included (`useWithoutItem` does nothing then).
    pub(super) fn straw_bed_halves(&self, pos: IVec3) -> Option<(IVec3, IVec3, Facing)> {
        let (facing, head) = straw_bed::decode(self.world.get_block(pos)?.0)?;
        let foot = if head { pos - facing.offset() } else { pos };
        let whole = self.world.get_block(foot) == Some(straw_bed::half(facing, false))
            && self.world.get_block(foot + facing.offset()) == Some(straw_bed::half(facing, true));
        whole.then_some((foot, foot + facing.offset(), facing))
    }

    /// `StrawBedBlock.destroyBed`: the head goes (its foot follows without
    /// a drop) with the straw bed's leaving sound.
    pub(super) fn destroy_straw_bed(&mut self, head: IVec3) {
        if self.world.get_block(head).and_then(|b| straw_bed::decode(b.0)).is_some_and(|(_, h)| h) {
            self.world.set_block(head, Block::AIR);
            // R4: `STRAW_BED_BREAK_LEAVE`, the straw coming apart.
            let cue = crate::audio::building::Cue::StrawBedBreakLeave;
            let at = Some(head.as_dvec3() + DVec3::splat(0.5));
            self.audio.play_in(crate::audio::SoundSource::Blocks, Sound::Building(cue), at, 1.0, (1.0, 1.0));
        }
    }

    /// `destroy_on_leave`: a straw bed nobody lies in any more falls apart.
    fn release_straw_beds(&mut self) {
        if self.world.straw_sleepers_mut().is_empty() {
            return;
        }
        let sleepers: Vec<DVec3> =
            self.level_sessions().filter(|s| s.sleeping.is_some()).map(|s| s.player.pos).collect();
        let world = &mut self.world;
        let mut left = Vec::new();
        world.straw_sleepers_mut().retain(|&(head, at)| {
            let occupied = sleepers.iter().any(|p| p.distance(at) < 0.5);
            if !occupied {
                left.push(head);
            }
            occupied
        });
        for head in left {
            self.destroy_straw_bed(head);
        }
    }

    /// The host if they are in the level swapped in (not watching the End
    /// credits, which take a player out of it), and the players with them.
    fn level_sessions(&self) -> impl Iterator<Item = &PlayerSession> {
        let host = self.host_present().then_some(&self.session);
        host.into_iter().chain(self.agents.players.values().filter(|b| b.active).map(|b| &b.agent.session))
    }

    /// [`Game::level_sessions`], to change, with the level's world.
    pub(super) fn level_sessions_mut(&mut self) -> (impl Iterator<Item = &mut PlayerSession>, &crate::world::World) {
        let host = self.host_present().then_some(&mut self.session);
        let others = self.agents.players.values_mut().filter(|b| b.active).map(|b| &mut b.agent.session);
        (host.into_iter().chain(others), &self.world)
    }

    /// The tick of the day, 0 to 23999.
    fn day_tick(&self) -> u32 {
        (self.day_time.rem_euclid(1.0) * 24_000.0).round() as u32 % 24_000
    }

    /// The game stores a clock as a day fraction. Reconstruct the same
    /// whole tick for a custom level's beds, mobs and daylight detectors,
    /// including fractions that round a little below a timeline keyframe.
    /// Keep the old floor for existing levels' light and mob updates.
    pub(super) fn environment_day_tick(&self) -> u32 {
        if self.dimension.builtin_code().is_some() {
            (self.day_time.rem_euclid(1.0) * 24_000.0).floor() as u32
        } else {
            self.day_tick()
        }
    }

    /// The `when_dark` condition for either rule (`Level.isDarkOutside`).
    fn dark_enough_to_sleep(&self) -> bool {
        sleep::is_dark(self.dimension, self.day_tick(), self.weather.rain_level(), self.weather.thunder_level())
    }

    /// Whether a level nobody is in still has a straw bed to break: its
    /// sleeper left the game or the level.
    pub(super) fn straw_bed_waits(&mut self) -> bool {
        !self.world.straw_sleepers_mut().is_empty()
    }

    /// The sleep part of `ServerLevel.tick` for the level swapped in, then
    /// of its players' `Player.tick`. Java runs both even while `/tick
    /// freeze` holds the rest of the world still.
    pub(super) fn update_sleep(&mut self) {
        // Anyone who woke since the last tick (a jump, a hit, a command)
        // stands up beside their bed first, as `LivingEntity.stopSleeping`
        // does, before an empty straw bed breaks.
        let (sessions, world) = self.level_sessions_mut();
        sessions.for_each(|s| s.settle_wake(world));
        let percentage = self.gamerules.int("players_sleeping_percentage");
        let mut status = self.sleepers.get(&self.dimension).copied().unwrap_or_default();
        let mut deep = 0;
        let host = self.host_present().then_some(&self.session);
        // Java counts every player of the level but its spectators; a dead
        // one leaves it. An unplugged controller can't reach a bed, so it
        // doesn't hold up the night (this game's own rule).
        let others = self.agents.players.iter().filter(|(name, b)| b.active && !self.unplugged(name));
        let counted = host
            .into_iter()
            .chain(others.map(|(_, b)| &b.agent.session))
            .filter(|s| s.mode != GameMode::Spectator && !s.vitals.is_dead());
        let changed = status.update(counted.map(|s| {
            deep += u32::from(s.sleep_ticks() >= sleep::SLEEP_TICKS);
            s.sleeping.is_some()
        }));
        if changed
            && self.tells_sleepers()
            && let Some(line) = status.announcement(percentage)
        {
            self.tell_level(&line);
        }
        if status.enough_sleeping(percentage) && status.enough_deep_sleeping(percentage, deep) {
            status.remove_all_sleepers();
            self.pass_the_night();
        }
        self.sleepers.insert(self.dimension, status);
        // `Player.tick`: another tick in bed, and up again once it's light
        // out, the bed is gone, or the player can't lie there any more.
        let dark = self.dark_enough_to_sleep();
        let dimension = self.dimension;
        let (sessions, world) = self.level_sessions_mut();
        for s in sessions {
            s.tick_sleep();
            let bed = s.sleeping_bed().and_then(|head| world.get_block(head));
            let gone = bed.is_some_and(|b| !crate::world::dismount::is_sleep_head(b));
            let denied = !dimension.bed_rule(is_straw(bed)).can_sleep(dark);
            if s.sleeping.is_some() && (denied || gone || s.mode == GameMode::Spectator || s.vitals.is_dead()) {
                s.wake(world);
            }
        }
        self.release_straw_beds();
    }

    /// Enough of the level's players sleep deeply: the Overworld's clock
    /// goes to its next `WAKE_UP_FROM_SLEEP` marker (tick 0 of the next
    /// day, unless it stands at one: `moveToTimeMarker`) under
    /// `advance_time`, everyone in bed gets up (`wakeUpAllPlayers`), and
    /// under `advance_weather` the rain stops.
    fn pass_the_night(&mut self) {
        let moves = self.gamerules.bool("advance_time") && self.dimension.default_clock() == Some(Clock::Overworld);
        if moves && self.day_tick() != 0 {
            self.day_time = 0.0;
            self.day_count = self.day_count.saturating_add(1);
            self.update_all_level_environments();
        }
        let gift_chance = self.dimension.cat_gift_chance(self.day_tick());
        if gift_chance > 0.0 {
            let woken: Vec<_> = self.level_sessions().filter(|s| s.sleeping.is_some()).map(|s| s.id).collect();
            for id in woken {
                self.mobs.entities.cat_wake_with_chance(id, gift_chance);
            }
        }
        let (sessions, world) = self.level_sessions_mut();
        sessions.filter(|s| s.sleeping.is_some()).for_each(|s| s.wake(world));
        if self.gamerules.bool("advance_weather") && self.dimension.can_have_weather() && self.weather.is_raining() {
            self.weather.reset_cycle();
        }
    }

    /// `ServerPlayer.disconnect` for everyone still in the world as it
    /// closes: whoever lies in a bed gets up before the last save, which
    /// also breaks a straw bed.
    pub(super) fn get_everyone_up(&mut self) {
        self.get_level_up();
        for i in 0..self.levels.len() {
            self.with_level(i, Self::get_level_up);
        }
    }

    fn get_level_up(&mut self) {
        let (sessions, world) = self.level_sessions_mut();
        sessions.for_each(|s| s.wake(world));
        self.release_straw_beds();
    }

    /// Whether to tell a level who is asleep: Java doesn't in a world with
    /// nobody else to wait for (`isSingleplayer` and not published). Here
    /// split-screen players and agents are company too.
    fn tells_sleepers(&self) -> bool {
        self.server.is_some() || self.lan.host.is_some() || self.online_bots().next().is_some()
    }

    /// An overlay message for every player of the level swapped in.
    fn tell_level(&mut self, line: &str) {
        if self.host_present() {
            self.show_popup(line);
        }
        for (name, bot) in self.agents.players.iter_mut().filter(|(_, b)| b.active) {
            if self.pads.seated(name) {
                bot.view.bar.show(voxelcraft::text::Text::plain(line));
            } else {
                self.lan.show_overlay(name, line);
            }
        }
    }

    /// Java 26.4.1 `PlayerList.respawn` sends a private sound packet at
    /// the integer coordinates of the saved block after a death. Check
    /// the block itself as the last charge and a forced spawn on an
    /// anchor both play it. Failed spawns clear the location.
    pub(super) fn anchor_respawn_sound(&self, session: &PlayerSession) -> Option<PlayedSound> {
        let (pos, _) = session.respawn_ground(self.dimension)?;
        crate::world::utilities::anchor_charges(self.world.get_block(pos)?)?;
        let cue = voxelcraft::event_cues::Cue::RespawnAnchorDeplete;
        Some(PlayedSound {
            sound: cue.event().into(),
            source: Sound::Event(cue).source().index(),
            pos: pos.as_dvec3(),
            volume: cue.volume(),
            pitch: 1.0,
        })
    }

    /// Local views share speakers. With listeners at their new bodies,
    /// play on this computer alone, outside the level's LAN tap.
    pub(super) fn local_respawn_sound(&mut self, who: &PlayerRef) {
        if let Some(session) = self.player(who)
            && let Some(sound) = self.anchor_respawn_sound(session)
            && self.local_sound_level(session.id) == Some(self.dimension)
        {
            self.play_command_sound(&sound);
        }
    }

    /// A death in the selected destination. A missing block can still send
    /// the player to a different level. In that case return `None` before
    /// looking for the world spawn on the wrong terrain.
    pub(super) fn respawn_point_of(&mut self, who: &PlayerRef) -> Option<(DVec3, f32, bool)> {
        let session = match who {
            PlayerRef::Host => Some(&mut self.session),
            PlayerRef::Agent(name) => self.agents.players.get_mut(name).map(|b| &mut b.agent.session),
        }?;
        if session.respawn_dimension(self.world_spawn_dimension) != self.dimension {
            return None;
        }
        if let Some((cell, r)) = session.respawn_ground(self.dimension) {
            self.world.load_ground_now(cell, r);
        }
        let own = session.resolve_spawn(&mut self.world, true);
        if let Some(at) = own.position {
            return Some((at, own.yaw, false));
        }
        if self.world_spawn_dimension != self.dimension {
            return None;
        }
        let mode = session.mode;
        let yaw = session.prepare_spawn_angle(self.world_spawn_angle);
        Some((self.world_spawn_point(mode), yaw, own.missing_bed))
    }

    pub(super) fn world_spawn_rotation(&self) -> (f32, f32) {
        let [yaw, pitch] = self.world_spawn_angle;
        voxelcraft::agent::command::from_java_rotation(f64::from(yaw), f64::from(pitch))
    }

    /// `Level.getWorldBorderAdjustedRespawnData` uses the centre's
    /// MOTION_BLOCKING height when a border has moved past the spawn.
    /// Keep the saved location intact for when the border expands again.
    pub(super) fn adjusted_world_spawn(&mut self) -> IVec3 {
        if self.world.border.contains_block(self.world_spawn) {
            return self.world_spawn;
        }
        let (x, z) = self.world.border.center();
        let (x, z) = (x.floor() as i32, z.floor() as i32);
        self.world.load_ground_now(IVec3::new(x, 0, z), 0);
        let y = self.world.weather_surface(x, z).map_or(self.world.min_y(), |height| height + 1);
        IVec3::new(x, y, z)
    }

    /// The world spawn for a player in `mode`, found as Java's
    /// `PlayerSpawnFinder` does within the `respawn_radius` rule, on ground
    /// that is loaded here if it isn't. In a world whose default is
    /// Spectator it is the very block.
    pub(super) fn world_spawn_point(&mut self, mode: GameMode) -> DVec3 {
        let cell = self.adjusted_world_spawn();
        self.world_spawn_from(mode, cell, false)
    }

    /// `PrepareSpawnTask` starts a new player at the stored location.
    pub(super) fn first_spawn(&mut self, mode: GameMode, scripted: bool) -> DVec3 {
        self.world_spawn_from(mode, self.world_spawn, scripted)
    }

    fn world_spawn_from(&mut self, mode: GameMode, cell: IVec3, scripted: bool) -> DVec3 {
        if let Some(at) = self.debug_arrival(mode) {
            return at;
        }
        if self.default_mode == GameMode::Spectator {
            return cell.as_dvec3() + DVec3::new(0.5, 0.0, 0.5);
        }
        let offset = (!scripted).then(|| {
            let nanos =
                std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos();
            (nanos >> 4) as u32
        });
        let radius = self.gamerules.int("respawn_radius");
        self.world.find_player_spawn(cell, radius, offset, self.default_mode == GameMode::Adventure)
    }

    /// `PrepareSpawnTask`: the host of a world that has no place saved for
    /// them starts where `PlayerSpawnFinder` finds room, once a bonus chest
    /// stands. A scripted run looks in the spawn's own column first, so that
    /// its pictures are of the same place each time.
    pub(super) fn stand_new_host(&mut self, scripted: bool) {
        let mode = self.session.mode;
        let at = self.first_spawn(mode, scripted);
        self.session.player.pos = at;
        (self.session.player.yaw, self.session.player.pitch) = self.world_spawn_rotation();
        self.session.vitals.arrive_at(at.y);
        self.previous_eye = self.session.player.eye();
        self.rendered_eye = self.previous_eye;
    }
}

/// `AbstractBedBlock.getSleepStat`.
fn sleep_stat(straw: bool) -> Custom {
    if straw { Custom::SleepInStrawBed } else { Custom::SleepInBed }
}

/// `Hud.extractSleepOverlay` over a player's view.
pub(super) fn sleep_ui(ui: &mut Ui, session: &PlayerSession) {
    let Some(colour) = sleep::overlay_colour(session.sleep_ticks(), u32::from(session.waking)) else { return };
    let (sw, sh) = ui.size();
    ui.rect(0.0, 0.0, sw, sh, colour);
}

pub(super) fn is_straw(b: Option<Block>) -> bool {
    b.is_some_and(|b| straw_bed::decode(b.0).is_some())
}

#[cfg(test)]
mod tests;
