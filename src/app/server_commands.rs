//! v1.4 Track 5: the running game behind [`voxelcraft::commands`]: what the
//! host, LAN guests and agents type runs on one view of the world, and its
//! effects reach each player's screen.

use crate::world::terrain::Dimension;
use glam::DVec3;
use serde_json::{Value, json};
use voxelcraft::agent::{Command, PermissionLevel};
use voxelcraft::commands::display::Titles;
use voxelcraft::commands::sound::NamedSound;
use voxelcraft::commands::{LevelRef, Output, PlayedSound, PlayerRef, Reply, Server, TitleChange};
use voxelcraft::entity::PlayerId;

use super::Game;
use super::dialogs::Incoming;
use super::dimension::Arrival;
use super::levels;
use crate::audio::SoundSource;
use crate::audio::sounds::Sound;
use crate::render::ui::Ui;

/// Something one LAN guest alone sees or hears, for its next snapshot.
pub(super) fn title_to_json(change: &TitleChange) -> Value {
    match change {
        TitleChange::Clear => json!(["clear"]),
        TitleChange::Reset => json!(["reset"]),
        // v1.8 Track 5: the text as a component, a plain one as a string.
        TitleChange::Title(text) => json!(["title", voxelcraft::text::to_json(text)]),
        TitleChange::Subtitle(text) => json!(["subtitle", voxelcraft::text::to_json(text)]),
        TitleChange::ActionBar(text) => json!(["actionbar", voxelcraft::text::to_json(text)]),
        TitleChange::Times([i, s, o]) => json!(["times", i, s, o]),
    }
}

fn title_from_json(v: &Value) -> Option<TitleChange> {
    let text = || voxelcraft::text::from_json(&v[1]);
    let time = |i: usize| v[i].as_i64().and_then(|t| i32::try_from(t).ok()).filter(|t| *t >= 0);
    Some(match v[0].as_str()? {
        "clear" => TitleChange::Clear,
        "reset" => TitleChange::Reset,
        "title" => TitleChange::Title(text()?),
        "subtitle" => TitleChange::Subtitle(text()?),
        "actionbar" => TitleChange::ActionBar(text()?),
        "times" => TitleChange::Times([time(1)?, time(2)?, time(3)?]),
        _ => return None,
    })
}

pub(super) fn sound_to_json(s: &PlayedSound) -> Value {
    json!(["sound", s.sound, s.source, s.pos.to_array(), s.volume, s.pitch])
}

fn sound_from_json(v: &Value) -> Option<PlayedSound> {
    let number = |v: &Value| v.as_f64().filter(|n| n.is_finite());
    let p = v[3].as_array().filter(|p| p.len() == 3)?;
    Some(PlayedSound {
        sound: v[1].as_str()?.to_string(),
        source: v[2].as_u64()? as usize,
        pos: glam::DVec3::new(number(&p[0])?, number(&p[1])?, number(&p[2])?),
        volume: number(&v[4])?.max(0.0) as f32,
        pitch: number(&v[5])?.clamp(0.0, 2.0) as f32,
    })
}

type Travel = (PlayerId, Dimension, DVec3);

/// A player in the game, lent to the commands.
fn lend<'a>(name: &str, bot: &'a mut super::agents::Bot) -> PlayerRef<'a> {
    PlayerRef { name: name.to_owned(), selected: bot.agent.selected, session: &mut bot.agent.session }
}

/// v1.5 Track 5: where a batch of commands' trips to other dimensions take
/// everyone.
#[derive(Debug, PartialEq)]
struct TravelPlan {
    to: Dimension,
    /// Where the host arrives.
    host: DVec3,
    /// The other players sent, and where each arrives.
    others: Vec<(PlayerId, DVec3)>,
    /// Some were sent to another dimension than the rest, and stay.
    dropped: bool,
}

/// The host's own trip, plus any players sharing it when levels can't
/// stay loaded. In that fallback the whole game goes to the host's
/// destination, or else the first player's.
/// The host arrives where it was sent, or else where the first other player
/// sent was; each other player sent arrives where it was sent, and the rest
/// stand beside the host ([`Game::relocate_agents`]). A player sent to a
/// third dimension in the same batch stays.
fn plan_travel(travels: Vec<Travel>, here: Dimension) -> Option<TravelPlan> {
    let &(_, to, _) = travels.iter().find(|t| t.0 == PlayerId::HOST).or(travels.first())?;
    if to == here {
        return None;
    }
    let (going, staying): (Vec<_>, Vec<_>) = travels.into_iter().partition(|t| t.1 == to);
    let host = going.iter().find(|t| t.0 == PlayerId::HOST).or(going.first())?.2;
    let others = going.into_iter().filter(|t| t.0 != PlayerId::HOST).map(|(id, _, pos)| (id, pos)).collect();
    Some(TravelPlan { to, host, others, dropped: !staying.is_empty() })
}

impl Game {
    /// Every player a command can name: the host, then the others in play.
    /// v1.11 Track 0: no host on a dedicated server. v1.12 Track 1: in
    /// every level (`PlayerList`), in [`Game::with_command_server`]'s order.
    pub(super) fn command_players(&self) -> Vec<String> {
        self.player_list().into_iter().map(|(_, name, _)| name).collect()
    }

    /// Runs `input` for a player (`None` the host) and keeps its effects
    /// for [`Game::apply_command_outputs`].
    pub(super) fn run_server_command(&mut self, player: Option<&str>, level: PermissionLevel, input: &str) -> Reply {
        self.with_command_server(player, |server, runner| server.run(runner, level, input))
            .unwrap_or_else(|| Reply { errors: vec!["player is not in the game".into()], ..Reply::default() })
    }

    /// Lend the real player list and levels to a sign, just as for chat.
    /// Guest effects wait until drive_lan has restored all the peers.
    pub(super) fn run_sign_click(&mut self, player: Option<&str>, defer: bool) {
        if self.lan.client.is_some() {
            return;
        }
        self.with_command_server(player, |server, runner| server.run_sign_click(runner));
        if !defer {
            self.apply_command_outputs();
        }
    }

    /// v1.5 Track 4: runs `f` on the commands' view of the game, as
    /// `player` (`None` the host), keeping its effects. `None` when that
    /// player isn't in the game.
    pub(super) fn with_command_server<R>(
        &mut self,
        player: Option<&str>,
        f: impl FnOnce(&mut Server, usize) -> R,
    ) -> Option<R> {
        self.settle_conversion_scores();
        // v1.11 Track 0: a dedicated server has no host among its players,
        // so no selector finds one.
        let no_host = !self.has_host();
        let day_time = self.day_ticks();
        // v1.13 Track 7: what a mod sees when a command calls it.
        let view = voxelcraft::commands::modded::any().then(|| self.mod_view());
        // Each new level occupies one stable slot until all borrowed
        // LevelRefs are returned. The slots start empty and only a
        // command targeting an unopened dimension creates a World.
        const SLOTS: usize = crate::world::custom_dimension::MAX_CUSTOM + Dimension::BUILTINS.len();
        let mut opened = [const { None }; SLOTS];
        let mut vacant = opened.iter_mut();
        let loader = self.runs_levels().then(|| levels::Loader::new(self));
        let mut open = |dimension: Dimension| {
            let loader = loader.as_ref()?;
            if Dimension::from_name(dimension.name()) != Some(dimension) {
                return None;
            }
            let slot = vacant.next()?;
            let loaded = slot.insert(Box::new(loader.open(
                &self.storage,
                &self.overworld_props,
                &self.agents.offline,
                &self.portal_arrivals,
                dimension,
            )));
            let level = &mut loaded.0;
            Some(LevelRef { dimension, world: &mut level.world, entities: &mut level.entities })
        };
        // v1.11 Track 2: its `max-players` and `function-permission-level`.
        let limits = self.server.as_ref().map(|s| {
            let config = &s.config;
            (config.max_players as usize, PermissionLevel::from_number(config.function_permission_level))
        });
        let mut players = Vec::new();
        // v1.12 Track 1: each player's level, and whether it is in it.
        let mut places = Vec::new();
        if !no_host {
            players.push(PlayerRef {
                name: self.lan.profile.clone(),
                selected: self.body.actions.selected,
                session: &mut self.session,
            });
            // A host watching the End credits has left its level
            // (`ServerPlayer.showEndCredits`).
            places.push((self.host_dimension.unwrap_or(self.dimension), self.credits.is_none()));
        }
        // v1.12 Track 1: every player in the game, wherever it is, as the
        // server's `PlayerList` holds them ([`Game::player_list`]' order):
        // the level swapped in's, every other level's (those `with_level`
        // holds aside too) and those between levels. Only one of the level
        // swapped in runs the command.
        let current = self.dimension;
        let mut others = Vec::new();
        for (name, bot) in self.agents.players.iter_mut().filter(|(_, b)| b.active) {
            others.push((lend(name, bot), (current, true), true));
        }
        let mut loaded = Vec::with_capacity(1 + self.levels.len() + self.across.held.len());
        loaded.push(LevelRef { dimension: current, world: &mut self.world, entities: &mut self.mobs.entities });
        for l in self.levels.iter_mut().chain(self.across.held.iter_mut()) {
            for (name, bot) in l.players.iter_mut().filter(|(_, b)| b.active) {
                others.push((lend(name, bot), (l.dimension, true), false));
            }
            loaded.push(LevelRef { dimension: l.dimension, world: &mut l.world, entities: &mut l.entities });
        }
        for t in self.player_trips.iter_mut().filter(|t| t.bot.active) {
            others.push((lend(&t.name, &mut t.bot), (t.to, false), false));
        }
        others.sort_by(|a, b| a.0.name.cmp(&b.0.name));
        let mut runner = None;
        for (p, place, here) in others {
            if here && player == Some(p.name.as_str()) {
                runner = Some(players.len());
            }
            players.push(p);
            places.push(place);
        }
        let runner = match (player, runner) {
            (Some(_), None) => {
                if let Some(view) = view {
                    self.mods.sent = view.sent;
                }
                return None;
            }
            (_, runner) => runner.unwrap_or(if no_host { voxelcraft::commands::SERVER_CALLER } else { 0 }),
        };
        loaded.sort_by_key(|l| levels::order(l.dimension));
        let mut server = Server::new(players, current, loaded, &self.gamerules, self.command_seed);
        server.open_level = Some(&mut open);
        server.player_levels = places;
        // v1.10 Track 1: the host's level, when the commands run in a
        // LAN guest's.
        server.host_dimension = self.host_dimension.filter(|_| !no_host);
        server.world_spawn_dimension = self.world_spawn_dimension;
        server.no_host = no_host;
        if let Some((max_players, function_level)) = limits {
            server.max_players = Some(max_players);
            server.function_level = function_level;
        } else if self.lan.host.is_some() {
            // Include the host, as the LAN advertisement does.
            server.max_players = Some(voxelcraft::lan::MAX_PLAYERS);
        }
        server.peaceful = self.difficulty == voxelcraft::simulation::difficulty::Difficulty::Peaceful;
        server.difficulty = Some(self.difficulty);
        server.hardcore = self.hardcore;
        // Save before reporting success, including inside /execute and
        // functions. A Hardcore command can succeed without changing Hard.
        let mut set_difficulty;
        if let Some(dedicated) = &mut self.server {
            set_difficulty = |now: voxelcraft::simulation::difficulty::Difficulty| {
                if now != self.difficulty {
                    if !dedicated.config.store_key("difficulty", now.name()) {
                        return Err("Unable to save difficulty to server.properties".into());
                    }
                    dedicated.config.difficulty = now;
                    self.difficulty = now;
                }
                Ok(())
            };
            server.set_difficulty = Some(&mut set_difficulty);
        }
        server.scoreboard = Some(&mut self.scoreboard);
        server.storage = Some(&mut self.command_storage);
        server.stopwatches = Some(&mut self.stopwatches);
        server.bossbars = Some(&mut self.boss_bars);
        server.functions = Some(&mut self.functions);
        server.packs = Some(&mut self.data_packs);
        // v1.7 Track 5: `/tick`.
        server.tick_rate = Some(&mut self.tick_rate);
        // v1.6 integration: what predicates, item modifiers and `/loot` read.
        server.loot.registries = Some(&self.loot_registries);
        // v1.8 Track 7: what `/dialog show` finds by id.
        server.dialogs = Some(&self.dialogs.registry);
        server.loot.day_time = Some(day_time);
        server.loot.weather = Some(voxelcraft::atmosphere::Weather {
            rain: self.weather.rain_level(),
            thunder: self.weather.thunder_level(),
        });
        server.loot.thundering = self.weather.is_thundering();
        // v1.13 Track 7.
        server.mods = self.mods.server.clone();
        server.mod_view = view;
        let result = f(&mut server, runner);
        if let Some((pos, angle)) = server.changed_spawn {
            self.world_spawn = pos;
            self.world_spawn_dimension = server.world_spawn_dimension;
            self.missing_world_spawn_dimension = None;
            self.world_spawn_angle = angle;
        }
        let view = server.mod_view.take();
        self.command_outputs.append(&mut server.outputs);
        // v1.12 Track 6: `log_admin_commands`: a dedicated server's console
        // is its log; the desktop game keeps none.
        let logged = std::mem::take(&mut server.logged);
        drop(server);
        for level in opened.into_iter().flatten() {
            self.add_level(*level);
        }
        if self.server.is_some() {
            for line in logged {
                self.console.push(line);
            }
        }
        self.command_seed =
            self.command_seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        // v1.13 Track 7: what the mods it called changed.
        if let Some(view) = view {
            self.take_mod_view(view);
        }
        self.apply_data_pack_reload();
        Some(result)
    }

    /// v1.7 Track 1: runs `f` on the commands' view of the game as the
    /// server (advancement rewards name their player themselves).
    pub(super) fn run_as_server(&mut self, f: impl FnOnce(&mut Server)) {
        self.with_command_server(None, |server, _| f(server));
    }

    /// v1.6 Track 1: a reload `/reload` or `/datapack` asked for
    /// (`MinecraftServer.reloadResources`): the new selection loaded and
    /// installed, and every player's advancement progress read back over
    /// the new tree (`PlayerAdvancements.reload`). The world is kept.
    pub(super) fn apply_data_pack_reload(&mut self) {
        // v1.10 Track 1: a reload asked for in a background level (a
        // guest's command or reward) waits until `with_level` has put every
        // level back, so every player's progress is read back over the new
        // tree.
        if self.unattended || !self.data_packs.reload_pending() {
            return;
        }
        let previous = voxelcraft::datapack::PreviousIds::capture();
        let Some(resources) = self.data_packs.commit_reload() else { return };
        // v1.6 integration: the packs' functions replace the library, and
        // `#minecraft:load` runs again on the next tick.
        self.functions.replace_library(resources.functions);
        self.loot_registries = resources.loot;
        self.update_all_level_environments();
        self.dialogs.registry = resources.dialogs;
        self.toasts.forget_advancements();
        for toasts in self.split.toasts.values_mut() {
            toasts.forget_advancements();
        }
        self.recipe_book.packs_changed();
        previous.rebind(&mut self.session);
        for (_, bot) in self.every_bot_mut() {
            previous.rebind(&mut bot.agent.session);
        }
    }

    /// The host's inventory and outlines can change while the world is frozen.
    pub(super) fn sync_host_operator(&mut self) {
        // v1.6 Track 6: a LAN guest is an operator as its host says.
        self.session.operator = if self.lan.client.is_some() {
            self.lan.operator
        } else {
            self.host_level() >= PermissionLevel::Gamemasters
        };
        self.sync_operator_tab();
    }

    /// v1.5 Track 4: who is an operator (`PlayerList.isOp`: level 2 or
    /// more), for game master blocks and command block output.
    pub(super) fn sync_operators(&mut self) {
        self.sync_host_operator();
        // v1.10 Track 1: in every level.
        let operators: Vec<(String, bool)> = self
            .all_profiles()
            .into_iter()
            .map(|(name, _)| (name.clone(), self.player_level(name) >= PermissionLevel::Gamemasters))
            .collect();
        for (name, bot) in self.every_bot_mut() {
            if let Some((_, operator)) = operators.iter().find(|(n, _)| n == name) {
                bot.agent.session.operator = *operator;
            }
        }
    }

    /// v1.5 Track 4: the command blocks whose scheduled tick fired and the
    /// command block minecarts an activator rail set off, in every level
    /// (the host only).
    pub(super) fn run_command_blocks(&mut self) {
        if self.lan.client.is_some() {
            return;
        }
        let due = std::iter::once(&self.world)
            .chain(self.levels.iter().map(|l| &l.world))
            .any(|w| w.has_command_block_ticks() || w.has_structure_edges())
            || std::iter::once(&self.mobs.entities)
                .chain(self.levels.iter().map(|l| &l.entities))
                .any(|e| e.minecarts.iter().any(|c| c.command_due));
        if !due {
            return;
        }
        let clock = super::title::worlds::local_clock();
        self.with_command_server(None, |server, _| server.run_command_blocks(clock));
        self.apply_command_outputs();
    }

    /// v1.6 Track 2: `ServerFunctionManager.tick`, at the start of the
    /// server's tick: `#minecraft:load` after a load or `/reload`, then
    /// `#minecraft:tick`.
    pub(super) fn tick_functions(&mut self) {
        if self.lan.client.is_some() {
            return;
        }
        let lib = &self.functions.library;
        let due = self.functions.load_due() && !lib.tag(voxelcraft::commands::function::LOAD_TAG).is_empty()
            || !lib.tag(voxelcraft::commands::function::TICK_TAG).is_empty();
        if !due {
            return;
        }
        let spawn = self.world_spawn;
        self.with_command_server(None, |server, _| server.tick_functions(spawn));
        self.apply_command_outputs();
    }

    /// v1.6 Track 2: `/schedule`'s events due by the game time this tick
    /// reached (`ServerLevel.tickTime`'s `TimerQueue.tick`).
    pub(super) fn run_scheduled(&mut self) {
        if self.lan.client.is_some() || self.functions.schedule.is_empty() {
            return;
        }
        let now = self.world.maps.game_ticks as i64;
        if self.functions.schedule.events().first().is_none_or(|e| e.trigger_time > now) {
            return;
        }
        let spawn = self.world_spawn;
        self.with_command_server(None, |server, _| server.run_scheduled(now, spawn));
        self.apply_command_outputs();
    }

    /// The other half: what the commands just run do outside the world.
    pub(super) fn apply_command_outputs(&mut self) {
        let mut travels = Vec::new();
        // Split-screen views in one level share a play. Two levels may
        // have the same coordinates but different listeners.
        let mut played: Vec<(Dimension, PlayerId, PlayedSound)> = Vec::new();
        let mut outputs = std::mem::take(&mut self.command_outputs);
        // v1.12 Track 1: what waited for the top level goes first.
        if !self.unattended && !self.across.deferred.is_empty() {
            outputs.splice(0..0, std::mem::take(&mut self.across.deferred));
        }
        for output in outputs {
            // v1.12 Track 1: in a level swapped in, what reaches a screen
            // or a player of another level waits for the top level, where
            // every guest is among the peers and every level in place.
            if self.unattended && !self.applies_in_level(&output) {
                self.across.deferred.push(output);
                continue;
            }
            match output {
                Output::Chat(id, line) => self.send_chat_to(id, &line),
                Output::Broadcast(line) => self.broadcast_chat(&line),
                Output::ChatText(id, line) => self.send_chat_to(id, line),
                Output::BroadcastText(line) => self.broadcast_chat(line),
                Output::Title(id, change) => match self.screen_of(id) {
                    Screen::Here => self.titles.apply(change),
                    Screen::Guest(i) => self.lan.peers[i].show(title_to_json(&change)),
                    Screen::None => {}
                },
                Output::Sound(id, sound) => match self.sound_screen(id) {
                    (Screen::Here, level) => {
                        let last = played.iter_mut().find(|(d, ..)| *d == level);
                        if let Some((_, who, previous)) = &last
                            && *who != id
                            && *previous == sound
                        {
                            continue;
                        }
                        self.audio.set_level(level);
                        // The command's source can be an unattended level.
                        let muted = self.audio.suppress(false);
                        self.play_command_sound(&sound);
                        self.audio.suppress(muted);
                        self.audio.set_level(self.dimension);
                        if let Some(last) = last {
                            *last = (level, id, sound);
                        } else {
                            played.push((level, id, sound));
                        }
                    }
                    (Screen::Guest(i), _) => self.lan.peers[i].show(sound_to_json(&sound)),
                    (Screen::None, _) => {}
                },
                Output::StopSound(id, source, sound) => match self.sound_screen(id) {
                    (Screen::Here, level) => {
                        self.audio.set_level(level);
                        self.stop_command_sounds(source, sound.as_deref());
                        self.audio.set_level(self.dimension);
                    }
                    (Screen::Guest(i), _) => self.lan.peers[i].show(json!(["stopsound", source, sound])),
                    (Screen::None, _) => {}
                },
                // v1.8 Track 6: `/swing`. The game draws its own swing; a
                // `none` animation shows nothing.
                Output::Swing(_, _, voxelcraft::commands::swing::Animation::None, _) => {}
                Output::Swing(PlayerId::HOST, off, ..) => {
                    if off {
                        self.hand.swing_off();
                    } else {
                        self.hand.swing();
                    }
                }
                Output::Swing(id, off, ..) => {
                    if let Screen::Guest(i) = self.screen_of(id) {
                        self.lan.peers[i].show(json!(["swing", off]));
                    }
                    // What the others draw of the main hand's swing.
                    if !off && let Some(bot) = self.bot_anywhere_mut(id) {
                        bot.agent.swings += 1;
                    }
                }
                // v1.8 Track 7: `/dialog show` and `/dialog clear`.
                Output::Dialog(id, shown) => {
                    // v1.13 Track 13: whose answer it will be.
                    self.note_dialog(id, shown.as_ref());
                    match self.screen_of(id) {
                        // v1.13 Track 4: a controller player's in their own view.
                        Screen::Here if let Some(name) = self.seat_of(id) => {
                            let shown = shown.map_or(Incoming::Clear, |s| Incoming::Show(s.dialog));
                            self.pads.give_dialog(&name, shown);
                        }
                        Screen::Here => match shown {
                            Some(s) => self.show_dialog(s.dialog),
                            None => self.clear_dialog(),
                        },
                        Screen::Guest(i) => self.lan.peers[i].send_dialog(shown.map(|s| s.to_lan())),
                        Screen::None => {}
                    }
                }
                // v1.13 Track 13: a mod's menu, opened or closed.
                Output::Menu(id) => self.follow_mod_menu(id),
                Output::Explode(blast) => self.mod_blast(&blast),
                Output::SignCustom(name, key, payload) => self.received_custom_action(Some(&name), key, payload),
                Output::Moved(PlayerId::HOST) => self.previous_eye = self.session.player.eye(),
                Output::Moved(id) => {
                    if let Screen::Guest(i) = self.screen_of(id)
                        && let Some(player) = self.bot_anywhere(id).map(|b| &b.agent.session.player)
                    {
                        let (yaw, pitch) = (player.yaw, player.pitch);
                        self.lan.peers[i].turn(yaw, pitch);
                    }
                }
                Output::Travel(id, to, pos) => travels.push((id, to, pos)),
                Output::Mode(PlayerId::HOST, mode) => self.set_mode(mode),
                Output::Mode(id, mode) => {
                    if let Some(bot) = self.bot_anywhere_mut(id) {
                        bot.agent.set_mode(mode);
                    }
                }
                Output::Chime(PlayerId::HOST, volume) => self.audio.play(Sound::LevelUp, None, volume, (1.0, 1.0)),
                Output::Chime(id, volume) => {
                    if let Some(bot) = self.bot_anywhere_mut(id) {
                        bot.agent.heard_xp(Some(volume));
                    }
                }
                // The hit already queued its cry in the target's level.
                Output::Hurt(_, false) => {}
                Output::Hurt(PlayerId::HOST, true) => {
                    self.audio.play_event(voxelcraft::event_cues::Cue::PlayerDeath, None, None);
                    self.on_death();
                }
                // v1.12 Track 1: into the player's own level.
                Output::Hurt(id, true) => self.command_death(id),
                Output::SilentWorld(_, line) => {
                    if let Ok(c) = Command::parse(&line.0)
                        && world_only(&c)
                    {
                        let _ = self.host_command(c);
                    }
                }
                Output::World(id, line) => {
                    let parsed = Command::parse(&line.0);
                    // v1.12 Track 6: the changes Java tells the operators of.
                    let broadcast = parsed.as_ref().is_ok_and(broadcasts);
                    let result = parsed.and_then(|c| {
                        // v1.11 Track 0: a dedicated server's console has
                        // no player to act on (`permissions.requires.player`).
                        if !self.has_host() && !world_only(&c) {
                            return Err("A player is required to run this command here".into());
                        }
                        self.host_command(c)
                    });
                    // A dedicated server's own console always hears its
                    // feedback (`MinecraftServer.acceptsSuccess`).
                    let server = id == PlayerId::HOST && !self.has_host();
                    let told = server || self.gamerules.bool("send_command_feedback");
                    if broadcast && let Ok(message) = &result {
                        self.inform_operators(id, server, message);
                    }
                    if let Some(line) = super::console::console_line(result, told) {
                        self.tell(id, line);
                    }
                }
            }
        }
        self.command_travel(travels);
    }

    /// The players commands sent to another dimension
    /// (`TeleportCommand.performTeleport` with another `ServerLevel`).
    pub(super) fn command_travel(&mut self, travels: Vec<Travel>) {
        // Each player leaves from their own level. The host's trip and
        // the single-level fallback wait for the host's level.
        let mut together = Vec::new();
        for (id, to, pos) in travels {
            if self.travels_alone(id) {
                self.send_player_to(id, to, pos);
            // v1.12 Track 1: one in another level or between levels (from
            // the top level, as `apply_command_outputs` waits for it).
            } else if !self.command_trip_elsewhere(id, to, pos) {
                together.push((id, to, pos));
            }
        }
        if self.unattended {
            self.deferred_travels.extend(together);
            return;
        }
        let mut travels = std::mem::take(&mut self.deferred_travels);
        travels.extend(together);
        let Some(plan) = plan_travel(travels, self.dimension) else { return };
        if plan.dropped {
            self.console_error("players sent to two dimensions at once stay where they are");
        }
        self.command_arrivals = plan.others;
        if !self.switch_dimension(plan.to, Arrival::Command { pos: plan.host }) {
            self.command_arrivals.clear();
            self.console_error("the world couldn't be saved, so it stayed");
        }
    }

    fn console_error(&mut self, text: &str) {
        // v1.8 Track 5: red, as Java's failures are.
        self.console.push(voxelcraft::text::Text::colored(&format!("Error: {text}"), voxelcraft::text::RED));
    }

    /// Whose screen shows what happens to a player: controller seats share
    /// the host's, CLI agents have none.
    /// v1.12 Track 6: `CommandSourceStack.broadcastToAdmins` for the world
    /// commands the game runs here: `[Name: message]` in grey italics to
    /// every operator in play but the one who ran it (`server`: the
    /// dedicated server's console, which tells them all) while
    /// `send_command_feedback` is on, and to a dedicated server's console
    /// (its log) while `log_admin_commands` is, when a player ran it.
    fn inform_operators(&mut self, from: PlayerId, server: bool, message: &str) {
        use voxelcraft::text::{GRAY, Style, Text};
        let name = if server { "Server".to_string() } else { self.player_name(from).unwrap_or_default() };
        let style = Style::color(GRAY).with_italic(true);
        let told = Text::translate("[%s: %s]", &[Text::plain(name), Text::from(message)], &style);
        if self.gamerules.bool("send_command_feedback") {
            let host = (self.has_host() && self.session.operator).then_some(PlayerId::HOST);
            // v1.12 Track 1: the operators in every level.
            let all = self.all_profiles();
            let bots = all.into_iter().filter(|(_, b)| b.active && b.agent.session.operator).map(|(_, b)| b.id);
            let operators: Vec<PlayerId> = host.into_iter().chain(bots).filter(|&id| server || id != from).collect();
            for id in operators {
                self.tell(id, told.clone());
            }
        }
        if !server && self.server.is_some() && self.gamerules.bool("log_admin_commands") {
            self.console.push(told);
        }
    }

    /// v1.12 Track 1: a world command's line for one player. In a level
    /// swapped in, while the guests' packets run, the guests aren't among
    /// the peers, so it waits for the top level as other chat does.
    fn tell(&mut self, id: PlayerId, line: voxelcraft::text::Text) {
        if self.unattended {
            self.across.deferred.push(Output::ChatText(id, line));
        } else {
            self.send_chat_to(id, line);
        }
    }

    /// v1.13 Track 4: the controller player `id` is, at this computer.
    fn seat_of(&self, id: PlayerId) -> Option<String> {
        let (_, name) = self.spot_of(id).filter(|_| id != PlayerId::HOST)?;
        self.pads.seated(name).then(|| name.to_owned())
    }

    fn screen_of(&self, id: PlayerId) -> Screen {
        if id == PlayerId::HOST {
            return Screen::Here;
        }
        // v1.12 Track 1: a LAN guest's in any level.
        let Some((spot, name)) = self.spot_of(id) else { return Screen::None };
        if !matches!(spot, super::across_levels::Spot::Trip(_)) && self.pads.seated(name) {
            return Screen::Here;
        }
        self.lan.peers.iter().position(|p| p.profile_name() == Some(name)).map_or(Screen::None, Screen::Guest)
    }

    /// The local ear for a targeted sound may be in a background level.
    /// A LAN guest still gets the event through their own connection.
    fn sound_screen(&self, id: PlayerId) -> (Screen, Dimension) {
        if let Some(level) = self.local_sound_level(id) {
            return (Screen::Here, level);
        }
        match self.screen_of(id) {
            Screen::Guest(i) => (Screen::Guest(i), self.dimension),
            _ => (Screen::None, self.dimension),
        }
    }

    /// `/playsound` on this computer alone. v1.13 Track 4: of any event the
    /// game or a loaded resource pack has; others are silent, as an unknown
    /// event is in Java.
    pub(super) fn play_command_sound(&mut self, s: &PlayedSound) {
        let source = SoundSource::ALL.get(s.source).copied().unwrap_or(SoundSource::Master);
        self.audio.play_named(source, &s.sound, Some(s.pos), s.volume, s.pitch);
    }

    /// v1.13 Track 4: plays a sound event by name for one player or for
    /// everyone (`None`), at a place in a level or where each of them is
    /// (`None`), and returns how many heard it
    /// ([`voxelcraft::commands::Server::play_named`]). It works in every
    /// level, for the host, split-screen players and LAN guests.
    pub(super) fn play_named_sound(
        &mut self,
        player: Option<PlayerId>,
        at: Option<(Dimension, DVec3)>,
        sound: &NamedSound,
    ) -> Result<usize, String> {
        if self.lan.client.is_some() {
            return Err("only the server plays sounds for players".into());
        }
        let heard = self.with_command_server(None, |server, _| server.play_named(player, at, sound));
        self.apply_command_outputs();
        heard.unwrap_or(Ok(0))
    }

    /// v1.13 Track 4: `/stopsound` for one player or everyone (`None`).
    #[allow(dead_code)] // The mod host's.
    pub(super) fn stop_named_sound(&mut self, player: Option<PlayerId>, source: Option<usize>, event: Option<&str>) {
        if self.lan.client.is_none() {
            self.with_command_server(None, |server, _| server.stop_named(player, source, event));
            self.apply_command_outputs();
        }
    }

    /// v1.7 Track 6: `/stopsound` on this computer: the sounds of a
    /// category ([`voxelcraft::commands::SOUND_SOURCES`]' place) and of a
    /// sound event, or all of them; v1.8 Track 6: the music track too.
    fn stop_command_sounds(&mut self, source: Option<usize>, sound: Option<&str>) {
        let source = source.map(|s| SoundSource::ALL.get(s).copied().unwrap_or(SoundSource::Master));
        // v1.8 Track 6: the music stream is the music category's.
        let music = source.is_none_or(|s| s == SoundSource::Music);
        let Some(id) = sound else {
            self.audio.stop(source, None);
            if music {
                self.audio.stop_music(None);
            }
            return;
        };
        if music {
            self.audio.stop_music(Some(id.strip_prefix("minecraft:").unwrap_or(id)));
        }
        self.audio.stop_named(source, id);
    }

    /// What the host showed or played this guest alone.
    pub(super) fn apply_shown(&mut self, list: &Value) {
        for v in list.as_array().into_iter().flatten().take(64) {
            if v[0] == "sound" {
                if let Some(sound) = sound_from_json(v) {
                    self.play_command_sound(&sound);
                }
            } else if v[0] == "stopsound" {
                let source = v[1].as_u64().map(|s| s as usize);
                self.stop_command_sounds(source, v[2].as_str());
            } else if v[0] == "swing" {
                // v1.8 Track 6: `/swing` on this guest.
                if v[1] == true {
                    self.hand.swing_off();
                } else {
                    self.hand.swing();
                }
            } else if v[0] == "credits" {
                // v1.10 Track 1: this guest left the End through its exit
                // portal for the first time.
                self.begin_guest_credits();
            } else if v[0] == "look" {
                if let (Some(yaw), Some(pitch)) = (v[1].as_f64(), v[2].as_f64()) {
                    self.session.player.yaw = yaw as f32;
                    self.session.player.pitch = (pitch as f32).clamp(-1.55, 1.55);
                }
            } else if v[0] == "nowplaying" {
                // Level event 1010 near this guest, in its own language.
                if let Some(song) = v[1].as_u64() {
                    self.view.bar.now_playing(voxelcraft::text::Text::plain(super::now_playing(song as usize)));
                }
            } else if let Some(change) = title_from_json(v) {
                self.titles.apply(change);
            }
        }
    }
}

enum Screen {
    /// This computer's.
    Here,
    /// A LAN guest's, by its place among the peers.
    Guest(usize),
    None,
}

/// `Hud.extractTitle` and `extractOverlayMessage`. v1.8 Track 5: each
/// with its styles.
pub(super) fn draw(titles: &Titles, ui: &mut Ui, partial: f32) {
    let (w, h) = ui.size();
    let mut line = |text: &voxelcraft::text::Text, x: f32, y: f32, k: f32, alpha: f32| {
        if alpha > 0.0 && !text.is_empty() {
            ui.styled_with(x - Ui::styled_width(text) * k / 2.0, y, text, [1.0, 1.0, 1.0, alpha], true, k);
        }
    };
    let alpha = titles.title_alpha(partial);
    line(&titles.title, w / 2.0, h / 2.0 - 40.0, 4.0, alpha);
    line(&titles.subtitle, w / 2.0, h / 2.0 + 10.0, 2.0, alpha);
    line(&titles.action_bar, w / 2.0, h - 72.0, 1.0, titles.action_bar_alpha(partial));
}

/// v1.11 Track 0: the console commands that change only the world, which a
/// dedicated server's console runs without a host to act on.
/// v1.12 Track 6: the world commands whose feedback Java broadcasts to the
/// operators (`sendSuccess(…, true)`); queries (`/time query`, `/seed`, a
/// game rule's value) and help answer the caller alone.
fn broadcasts(command: &Command) -> bool {
    matches!(
        command,
        Command::Time(_)
            | Command::TimeAdd(_)
            | Command::Weather(..)
            | Command::Difficulty(_)
            | Command::GameRule { value: Some(_), .. }
            | Command::SetWorldSpawn(_)
            | Command::SetBlock(..)
            | Command::SetBlockDestroy(..)
            | Command::SetBlockKeep(..)
            | Command::DefaultGameMode(_)
    )
}

fn world_only(command: &Command) -> bool {
    matches!(
        command,
        Command::Help
            | Command::Catalog(_)
            | Command::Players
            | Command::Time(_)
            | Command::TimeAdd(_)
            | Command::TimeQuery(_)
            | Command::Weather(..)
            | Command::Difficulty(_)
            | Command::GameRule { .. }
            | Command::Seed
            | Command::SetWorldSpawn(_)
            | Command::SetBlock(..)
            | Command::SetBlockDestroy(..)
            | Command::SetBlockKeep(..)
            | Command::DefaultGameMode(_)
    )
}

#[cfg(test)]
mod sound_tests;
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands_and_block_loot_share_the_clock_and_reloaded_enchantments() {
        use crate::app::server::tests::{open_test_server, start_test_server};
        use std::fs;
        use voxelcraft::datapack::repository::new_pack_mcmeta;
        use voxelcraft::enchant::Enchantment::{Mending, SilkTouch};
        use voxelcraft::world::block::Block;

        if !crate::app::isolated_pack_test() {
            return;
        }
        let (mut game, dir) = open_test_server("loot-environment");
        assert_eq!(game.world.loot_day_time, Some(game.day_ticks()));
        let pack = game.data_packs.dir().unwrap().join("test");
        let write = |name: &str, data: &str| {
            let file = pack.join(name);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, data).unwrap();
        };
        write("pack.mcmeta", &new_pack_mcmeta("loot environment"));
        write(
            "data/demo/predicate/moon.json",
            r#"{"type":"environment_attribute_check","attribute":"visual/moon_phase","value":"third_quarter"}"#,
        );
        write("data/demo/predicate/storm.json", r#"{"type":"weather_check","thundering":true}"#);
        write(
            "data/minecraft/loot_table/blocks/dirt.json",
            r##"{"type":"block","pools":[{"rolls":1,"condition":"demo:moon","entries":[
              {"type":"item","name":"book","modifier":{"type":"enchant_randomly","options":"#demo:gift"}}
            ]}]}"##,
        );
        let gift = "data/demo/tags/enchantment/gift.json";
        write(gift, r#"{"values":["mending"]}"#);
        assert_eq!(game.run_console_command("reload"), ["Reloading!"]);
        let check = |game: &mut Game, expected| {
            assert_eq!(game.world.loot_day_time, Some(game.day_ticks()));
            let reply = game.run_console_command("execute if predicate demo:moon");
            let items = game.world.pack_block_drops(game.world_spawn, Block::DIRT, Default::default()).unwrap();
            if let Some(enchantment) = expected {
                assert_eq!(reply, ["Test passed"]);
                assert_eq!(items.len(), 1);
                assert_eq!(items[0].enchants.level(enchantment), 1);
            } else {
                assert_eq!(reply, ["Test failed"]);
                assert!(items.is_empty());
            }
        };
        game.run_console_command("tick freeze");
        game.run_console_command("time set 6000");
        game.run_console_command("time add 24000");
        assert_eq!(game.day_ticks(), 30_000);
        check(&mut game, None);
        // A command opens the Nether and uses it before any player
        // gets a tick there. A new level must inherit the current day.
        assert!(game.level_index(Dimension::Nether).is_none());
        game.run_console_command("execute in the_nether run forceload add 0 0");
        let i = game.level_index(Dimension::Nether).unwrap();
        assert_eq!(game.levels[i].world.loot_day_time, Some(30_000));
        game.run_console_command("time add 24000");
        assert_eq!(game.levels[i].world.loot_day_time, Some(54_000));
        game.levels[i].world.loot_day_time = None;
        game.weather.strength = 0.75;
        game.weather.thundering = true;
        game.weather.thunder = 1.;
        game.tick();
        assert_eq!(game.world.rain_level, 0.75);
        assert!(game.world.raining);
        assert_eq!(game.levels[i].world.loot_day_time, Some(54_000));
        assert!(!game.levels[i].world.raining);
        assert_eq!(game.levels[i].world.rain_level, 0.0);
        assert_eq!(game.run_console_command("execute if predicate demo:storm"), ["Test failed"]);
        game.weather.strength = 1.;
        game.tick();
        assert_eq!(game.run_console_command("execute if predicate demo:storm"), ["Test passed"]);
        assert_eq!(game.run_console_command("execute in the_nether if predicate demo:storm"), ["Test failed"]);
        check(&mut game, Some(Mending));
        write(gift, r#"{"values":["silk_touch"]}"#);
        assert_eq!(game.run_console_command("reload"), ["Reloading!"]);
        check(&mut game, Some(SilkTouch));
        assert!(game.stop_server());
        drop(game);
        let mut game = start_test_server(&dir);
        check(&mut game, Some(SilkTouch));
        // An extreme saved day count must saturate identically in both views.
        game.day_count = i64::MAX;
        game.update_level_environment();
        assert_eq!(game.world.loot_day_time, Some(i64::MAX));
        assert_eq!(game.with_command_server(None, |s, _| s.loot.day_time), Some(Some(i64::MAX)));
        drop(game);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn desktop_chat_hears_only_the_lines_enabled_when_they_were_sent() {
        use crate::app::server::tests::open_test_server;
        use voxelcraft::commands::function::FunctionLibrary;

        let (mut game, dir) = open_test_server("desktop-rule-feedback");
        game.server = None;
        game.lan.profile = "Host".into();
        game.console.echo = false;
        game.set_allow_commands(true);
        let body = "gamerule send_command_feedback true\nreturn run gamerule random_tick_speed";
        game.functions.replace_library(FunctionLibrary::from_sources([("test:enable".into(), body.into())], []));
        game.console.clear_lines();
        game.execute_line("/gamerule random_tick_speed 11");
        game.execute_line("/gamerule send_command_feedback false");
        assert!(!game.gamerules.bool("send_command_feedback"));
        game.execute_line("/execute store result storage test value int 1 run function test:enable");
        assert!(game.gamerules.bool("send_command_feedback"));
        assert_eq!(game.command_storage.get("minecraft:test").int("value"), Some(11));
        let lines = game.console.lines.iter().map(|line| line.as_str()).collect::<Vec<_>>();
        assert_eq!(lines, ["Set random_tick_speed to 11", "Function test:enable returned 11"]);
        drop(game);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_functions_gamerule_change_and_return_survive_a_restart() {
        use crate::app::server::tests::{open_test_server, start_test_server};
        use voxelcraft::commands::function::FunctionLibrary;

        let (mut game, dir) = open_test_server("function-rule-result");
        // The deferred time change must also apply without a second
        // source of feedback on the console.
        let body = "gamerule random_tick_speed 17\ntime set 6000\nreturn run gamerule random_tick_speed";
        game.functions.replace_library(FunctionLibrary::from_sources([("test:rule".into(), body.into())], []));
        game.console.clear_lines();
        assert!(game.server_console_line("execute store result storage test value int 1 run function test:rule"));
        let lines = game.console.lines.iter().map(|line| line.as_str()).collect::<Vec<_>>();
        assert_eq!(lines, ["Running function test:rule", "Function test:rule returned 17"]);
        assert_eq!(game.gamerules.int("random_tick_speed"), 17);
        assert!((game.day_time - 0.25).abs() < 1e-9);
        assert!(game.stop_server());
        drop(game);

        let mut game = start_test_server(&dir);
        assert_eq!(
            game.run_console_command("data get storage test value"),
            ["Storage minecraft:test has the following contents: 17"]
        );
        game.run_console_command("execute store result storage test again int 1 run gamerule random_tick_speed");
        assert_eq!(game.command_storage.get("minecraft:test").int("again"), Some(17));
        drop(game);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn what_a_guest_is_shown_survives_the_snapshot() {
        let changes = [
            TitleChange::Clear,
            TitleChange::Reset,
            TitleChange::Title("Hi".into()),
            TitleChange::Subtitle("there".into()),
            TitleChange::ActionBar("now".into()),
            TitleChange::Times([1, 2, 3]),
        ];
        for change in changes {
            assert_eq!(title_from_json(&title_to_json(&change)), Some(change));
        }
        let pos = glam::DVec3::new(1.5, 2.0, -3.0);
        let sound = PlayedSound { sound: "block.bell.use".into(), source: 4, pos, volume: 0.5, pitch: 2.0 };
        assert_eq!(sound_from_json(&sound_to_json(&sound)), Some(sound));
        assert_eq!(title_from_json(&json!(["times", -1, 0, 0])), None);
        assert_eq!(sound_from_json(&json!(["sound", "a", 0, [0, 1], 1, 1])), None);
    }

    #[test]
    fn a_trip_by_command_takes_everyone_where_the_players_were_sent() {
        use Dimension::{End, Nether, Overworld};
        let (bo, cy) = (PlayerId(1), PlayerId(2));
        let at = |x: f64| DVec3::new(x, 70.0, 0.0);
        // A guest alone: the host goes where the guest was sent.
        let plan = plan_travel(vec![(bo, Nether, at(5.0))], Overworld).unwrap();
        assert_eq!(plan, TravelPlan { to: Nether, host: at(5.0), others: vec![(bo, at(5.0))], dropped: false });
        // The host and a guest: each where it was sent.
        let plan = plan_travel(vec![(bo, End, at(1.0)), (PlayerId::HOST, End, at(2.0))], Overworld).unwrap();
        assert_eq!((plan.host, plan.others), (at(2.0), vec![(bo, at(1.0))]));
        // The host's destination wins; a player sent elsewhere stays.
        let plan =
            plan_travel(vec![(bo, End, at(1.0)), (cy, Nether, at(3.0)), (PlayerId::HOST, Nether, at(4.0))], Overworld)
                .unwrap();
        assert_eq!(plan, TravelPlan { to: Nether, host: at(4.0), others: vec![(cy, at(3.0))], dropped: true });
        assert_eq!(plan_travel(Vec::new(), Overworld), None);
        assert_eq!(plan_travel(vec![(bo, Overworld, at(0.0))], Overworld), None, "already there");
    }
}
