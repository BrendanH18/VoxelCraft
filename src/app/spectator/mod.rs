//! v1.14 Track 9: a spectator's own screen: Java 26.4.1's `SpectatorGui`
//! and menu ([`menu`], drawn with [`art`]), the wheel's flying speed, the
//! click that sees through an entity, and what such a view leaves out and
//! adds. The rules every player shares are in [`voxelcraft::spectating`]
//! and `commands/spectating.rs`.

pub(super) mod along;
mod art;
mod menu;
mod portals;
#[cfg(test)]
mod tests;

use std::time::Instant;

use glam::{DVec3, Vec3};
use serde_json::{Value, json};

use super::keys::Action;
use super::{Game, GameMode};
pub(in crate::app) use crate::render::SpectatorEffect as Effect;
use crate::render::ui::{Ui, WHITE};
use voxelcraft::camera::SeenPlayer;
use voxelcraft::commands::riding::Camera;
use voxelcraft::entity::holder::Uuid;
use voxelcraft::entity::targets::{Key, Watch};
use voxelcraft::entity::{Entities, MobKind, PlayerId};
use voxelcraft::session::PlayerSession;
use voxelcraft::simulation::interpolated_eye;
use voxelcraft::spectating::{self, Seen};
use voxelcraft::world::World;

pub(super) use menu::Bar;

impl Effect {
    /// `GameRenderer.checkEntityPostEffect`: how some mobs see.
    fn of(kind: MobKind) -> Option<Self> {
        match kind {
            MobKind::Creeper => Some(Self::Creeper),
            MobKind::Spider | MobKind::CaveSpider => Some(Self::Spider),
            MobKind::Enderman => Some(Self::Invert),
            _ => None,
        }
    }

    /// The post effect's id.
    pub fn id(self) -> &'static str {
        match self {
            Self::Creeper => "minecraft:creeper",
            Self::Spider => "minecraft:spider",
            Self::Invert => "minecraft:invert",
        }
    }
}

/// The keyboard player's spectator screen.
#[derive(Default)]
pub(super) struct Spectator {
    bar: Bar,
    /// `GameRenderer.effectActive`, the other way round: Toggle Spectator
    /// Shader Effects turned this view's effect off.
    plain: bool,
    /// The view that was for: another entity's eyes, or another
    /// perspective, start with their effect on.
    view: Option<(Camera, bool)>,
}

/// What one press on a spectator's hotbar does.
#[derive(Clone, Copy)]
pub(super) enum Press {
    /// A hotbar key.
    Slot(usize),
    /// Select On Hotbar.
    Action,
    /// The wheel, in slots to the right.
    Scroll(i32),
}

impl Press {
    /// The name of the player to go to, when a slot asks for one.
    fn on(self, bar: &mut Bar, around: menu::Around) -> Option<String> {
        match self {
            Self::Slot(slot) => bar.slot(slot, around),
            Self::Action => bar.action(around),
            Self::Scroll(by) => {
                bar.scroll(by, around);
                None
            }
        }
    }
}

/// `Minecraft.getCameraEntity` for `session`, when it isn't a player.
pub(super) fn watched(session: &PlayerSession, world: &World, entities: &Entities) -> Option<Key> {
    session.camera?.key(world, entities)
}

/// The effect over a first-person view through `session`'s camera.
pub(super) fn effect_of(session: &PlayerSession, world: &World, entities: &Entities) -> Option<Effect> {
    let Key::Mob(i) = watched(session, world, entities)? else { return None };
    Effect::of(entities.mobs[i].kind)
}

/// Whether a player is in this view at all: a spectator is invisible
/// (`ServerPlayer.updateInvisibilityStatus`) to all but other spectators
/// (`Entity.isInvisibleTo`).
pub(super) fn shows_to(player: &PlayerSession, viewer: GameMode) -> bool {
    player.mode != GameMode::Spectator || viewer == GameMode::Spectator
}

/// A LAN guest's own camera, as its state carries it: the eye height of
/// what it sees through and, for a player or an entity with a number, which.
pub(super) fn camera_json(session: &PlayerSession) -> Option<Value> {
    let eye = session.player.spectated_eye;
    Some(match session.camera? {
        Camera::Player(id) => {
            let seen = session.player.spectated_player;
            json!({"eye": eye, "player": id.0, "speed": seen.map(|s| s.speed),
                "use": seen.and_then(|s| s.using).map(|(item, ticks)| [u32::from(item.0), ticks])})
        }
        Camera::Entity(id) => json!({"eye": eye, "entity": id}),
        Camera::Holder(_) | Camera::Watch(_) => json!({"eye": eye}),
    })
}

/// What a guest whose view is through something without a number tells its
/// copies apart by, added to its [`camera_json`]: the kind and the place, as
/// this snapshot's own lists have them.
pub(super) fn point_out(snapshot: &mut Value, session: &PlayerSession, world: &World, entities: &Entities) {
    if let Some(camera @ (Camera::Holder(_) | Camera::Watch(_))) = session.camera
        && let Some(key) = camera.key(world, entities)
        && let Some(at) = spectating::placement(world, entities, key)
    {
        snapshot["self"]["camera"]["of"] = json!([spectating::kind(world, entities, key), at.pos.to_array()]);
    }
}

/// [`camera_json`] back, on the guest.
fn camera_from_json(v: &Value) -> Option<(Camera, Option<f64>)> {
    let id = |name: &str| v[name].as_u64().and_then(|n| u32::try_from(n).ok());
    let camera = match (v.is_object(), id("player"), id("entity")) {
        (false, ..) => return None,
        (_, Some(player), _) => Camera::Player(PlayerId(player)),
        (_, _, Some(entity)) => Camera::Entity(entity),
        // Something without a number: [`Game::find_seen_through`].
        _ => Camera::Holder(Uuid(1)),
    };
    let eye = v["eye"].as_f64().filter(|e| e.is_finite() && (0.0..=64.0).contains(e));
    Some((camera, eye))
}

/// The player it sees through, for the guest's field of view.
fn seen_player_from_json(v: &Value) -> Option<SeenPlayer> {
    let speed = v["speed"].as_f64().filter(|s| (0.0..=1024.0).contains(s))? as f32;
    let using = v["use"][0].as_u64().and_then(|n| u16::try_from(n).ok()).map(voxelcraft::item::Item);
    let ticks = v["use"][1].as_u64().and_then(|n| u32::try_from(n).ok());
    Some(SeenPlayer { speed, using: using.zip(ticks) })
}

impl Game {
    fn spectating(&self) -> bool {
        self.session.mode == GameMode::Spectator
    }

    /// `Minecraft.getCameraEntity`, if it isn't the player or another one.
    pub(super) fn camera_entity(&self) -> Option<Key> {
        watched(&self.session, &self.world, &self.mobs.entities)
    }

    /// Where the keyboard player sees from, `alpha` of the way through a
    /// tick, before the eye height eases.
    pub(super) fn view_eye(&self, alpha: f64) -> DVec3 {
        let own = &self.session.player;
        match self.watched_feet(&self.session, alpha) {
            Some(feet) => feet + DVec3::Y * own.eye_height(),
            None => interpolated_eye(self.previous_eye, own.eye(), alpha),
        }
    }

    /// The same of another player with a view here, from the feet.
    pub(super) fn view_feet(&self, agent: &voxelcraft::agent::Agent, alpha: f64) -> DVec3 {
        self.watched_feet(&agent.session, alpha)
            .unwrap_or_else(|| agent.previous_pos.lerp(agent.session.player.pos, alpha))
    }

    /// `Camera.alignWithEntity`: the feet of what `session` sees through,
    /// where its picture is drawn between the ticks. `None` while the view
    /// is the player's own, and until the tick after the click.
    fn watched_feet(&self, session: &PlayerSession, alpha: f64) -> Option<DVec3> {
        session.player.spectated_eye?;
        let entities = &self.mobs.entities;
        let (before, now) = match session.camera? {
            Camera::Player(id) if id == self.session.id => {
                return Some(self.rendered_eye - DVec3::Y * self.session.player.eye_height());
            }
            Camera::Player(id) => {
                let bot = self.agents.players.values().find(|b| b.id == id && b.active)?;
                (bot.agent.previous_pos, bot.agent.session.player.pos)
            }
            camera => {
                let key = camera.key(&self.world, entities)?;
                if let Key::Display(i) = key {
                    return Some(entities.displays.get(i)?.location(alpha).0);
                }
                (
                    spectating::place_before(&self.world, entities, key)?,
                    spectating::placement(&self.world, entities, key)?.pos,
                )
            }
        };
        Some(interpolated_eye(before, now, alpha))
    }

    /// Which way `session`'s view looks: with the head of a mob it sees
    /// through, as that head is drawn.
    pub(super) fn view_look(&self, session: &PlayerSession, alpha: f32) -> Vec3 {
        let own = &session.player;
        let entities = &self.mobs.entities;
        let subject = watched(session, &self.world, entities)
            .filter(|k| matches!(k, Key::Mob(_) | Key::Display(_)) && own.spectated_eye.is_some());
        match subject.and_then(|key| spectating::view_rotation(&self.world, entities, key, alpha)) {
            Some(rotation) => super::debug::looking(rotation).as_vec3(),
            None => own.view_forward(alpha),
        }
    }

    /// The effect over the keyboard player's view now.
    pub(super) fn spectator_effect(&self) -> Option<Effect> {
        let shown = self.camera.first_person() && !self.spectator.plain;
        shown.then(|| effect_of(&self.session, &self.world, &self.mobs.entities)).flatten()
    }

    /// What this view leaves out: the entity whose eyes it is from
    /// (`LevelRenderer.extractVisibleEntities`), its shadow too.
    pub(super) fn hide_seen_through(&mut self) -> Option<Key> {
        let key = self.camera_entity().filter(|_| self.camera.first_person());
        self.mobs.entities.seen_through = key;
        key
    }

    /// Once a frame.
    pub(super) fn spectator_frame(&mut self) {
        let view = self.session.camera.map(|c| (c, self.camera.first_person()));
        if self.spectator.view != view {
            self.spectator.view = view;
            self.spectator.plain = false;
        }
        let now = Instant::now();
        if self.spectating() {
            self.spectator.bar.tick(now);
        } else {
            self.spectator.bar.close();
        }
        self.pad_spectator_frame(now);
    }

    /// A key a spectator answers in place of the usual one. True if this
    /// was one (`Minecraft.handleKeybinds`).
    pub(super) fn spectator_key(&mut self, action: Action, playing: bool) -> bool {
        // Toggle Spectator Shader Effects is anybody's, and does nothing
        // without an effect.
        if action == Action::SpectatorEffects {
            self.spectator.plain = !self.spectator.plain && self.spectator_effect().is_some();
            return true;
        }
        if !self.spectating() || !playing {
            return false;
        }
        match action {
            Action::SpectatorHotbar => self.spectator_press(Press::Action),
            // A spectator neither drops nor swaps, and has no hotbar for
            // Pick Block, which is on Select On Hotbar's button, to change.
            Action::Drop | Action::SwapHands | Action::PickBlock => {}
            _ => match action.hotbar() {
                Some(slot) => self.spectator_press(Press::Slot(slot)),
                None => return false,
            },
        }
        true
    }

    fn spectator_press(&mut self, press: Press) {
        let mut bar = std::mem::take(&mut self.spectator.bar);
        let to = self.press_spectator_bar(&mut bar, press);
        self.spectator.bar = bar;
        if let Some(name) = to {
            self.spectator_teleport(None, &name);
        }
    }

    /// `press` on a player's `bar`, and the player it goes to if it asks
    /// for that.
    pub(super) fn press_spectator_bar(&self, bar: &mut Bar, press: Press) -> Option<String> {
        let list = self.tab_entries();
        let around = menu::Around {
            list: &list,
            board: &self.scoreboard,
            pick: self.client_ticks as usize,
            now: Instant::now(),
        };
        press.on(bar, around)
    }

    /// `MouseHandler.onScroll` for a spectator, `notches` up: along the open
    /// menu, else the flying speed. False for anybody else.
    pub(super) fn spectator_wheel(&mut self, notches: f64) -> bool {
        if !self.spectating() {
            return false;
        }
        if self.spectator.bar.is_open() {
            self.spectator_press(Press::Scroll(-notches as i32));
            return true;
        }
        let speed = spectating::wheel_fly_speed(self.session.player.fly_speed, notches);
        if speed != self.session.player.fly_speed {
            self.session.player.fly_speed = speed;
            if self.lan.client.is_some() {
                self.lan_command(&format!("fly_speed {speed}"));
            }
        }
        true
    }

    /// The host's end of a guest's `fly_speed`.
    pub(super) fn guest_fly_speed(&mut self, name: &str, asked: &str) -> Result<(), String> {
        let speed = asked.trim().parse().ok().and_then(spectating::checked_fly_speed).ok_or("Bad flying speed")?;
        if let Some(bot) = self.agents.players.get_mut(name)
            && bot.agent.session.mode == GameMode::Spectator
        {
            bot.agent.session.player.fly_speed = speed;
        }
        Ok(())
    }

    /// The menu's teleport for player `who` (`None`: this keyboard's), by a
    /// guest through its host.
    pub(super) fn spectator_teleport(&mut self, who: Option<&str>, name: &str) {
        if who.is_none() && self.lan.client.is_some() {
            self.lan_command(&format!("spectator_teleport {name}"));
            return;
        }
        self.with_command_server(who, |server, i| server.spectator_teleport(i, name));
        self.apply_command_outputs();
    }

    /// `Minecraft.startAttack` for a spectator, `who` as above: it sees
    /// through what its crosshair is on and does nothing else. `None` for
    /// any other player, whose attack goes on; else whether there was
    /// anything.
    pub(super) fn spectator_attack(&mut self, who: Option<&str>) -> Option<bool> {
        let session = match who {
            None => &self.session,
            Some(name) => &self.agents.players.get(name)?.agent.session,
        };
        if session.mode != GameMode::Spectator {
            return None;
        }
        // A guest's own click is its host's to answer.
        let ours = who.is_some() || self.lan.client.is_none();
        Some(ours && self.with_command_server(who, |server, i| server.spectator_click(i)).unwrap_or(false))
    }

    /// A spectator's use button, `who` as above: whether nothing is left
    /// for its hands, because a player or something out of reach is before
    /// what they would open or the click was a portal's ([`portals`]).
    pub(super) fn spectator_use(&mut self, who: Option<&str>) -> bool {
        let session = match who {
            None => &self.session,
            Some(name) => match self.agents.players.get(name) {
                Some(bot) => &bot.agent.session,
                None => return false,
            },
        };
        if session.mode != GameMode::Spectator {
            return false;
        }
        match self.spectator_sees(session, who) {
            Some(Seen::Player(()) | Seen::TooFar) => true,
            Some(Seen::Entity(_)) => false,
            None => self.spectator_click_portal(who),
        }
    }

    /// The entity or player `session`'s crosshair is on; `me` is `None`
    /// for the keyboard player.
    fn spectator_sees(&self, session: &PlayerSession, me: Option<&str>) -> Option<Seen<()>> {
        let host = (self.host_present() && me.is_some()).then_some(&self.session);
        let agents = self.agents.players.iter().filter(|(n, b)| b.active && Some(n.as_str()) != me);
        let others = host.into_iter().chain(agents.map(|(_, b)| &b.agent.session)).map(|s| ((), s));
        let selected =
            me.and_then(|n| self.agents.players.get(n)).map_or(self.body.actions.selected, |bot| bot.agent.selected);
        spectating::seen_with_light(&self.world, &self.mobs.entities, session, others, session.holds_light(selected))
    }

    /// An Interaction uses the ordinary entity name tag when pointed at.
    /// Avoid an extra pick on frames with no named box within reach.
    pub(super) fn pointed_interaction(&self, session: &PlayerSession, me: Option<&str>) -> Option<usize> {
        let eye = session.player.eye();
        if self.mobs.entities.displays.iter().any(|e| {
            if e.name.is_none() || e.interaction().is_none() {
                return false;
            }
            let (min, max) = e.placement().aabb;
            eye.distance_squared(eye.clamp(min, max)) <= session.entity_reach().powi(2)
        }) && let Some(Seen::Entity(Key::Display(i))) = self.spectator_sees(session, me)
        {
            return Some(i);
        }
        None
    }

    /// `Hud.canRenderCrosshairForSpectator`: only on something whose
    /// screen a spectator can open.
    pub(super) fn spectator_crosshair(&self, session: &PlayerSession, me: Option<&str>) -> bool {
        match self.spectator_sees(session, me) {
            Some(Seen::Entity(key)) => spectating::menu_vehicle(&self.mobs.entities, key).is_some(),
            Some(Seen::Player(()) | Seen::TooFar) => false,
            None => self.spectator_block(session),
        }
    }

    /// `GameRenderer.showAsInteractableInSpectatorMode`: a menu's block or a
    /// portal's.
    pub(super) fn spectator_block(&self, session: &PlayerSession) -> bool {
        session.spectator_opens(&self.world).is_some() || self.spectator_portal(session).is_some()
    }

    /// `GameRenderer.shouldRenderBlockOutline` for a spectator: on a block
    /// its click does something to. The view through another player goes by
    /// that player's `Abilities.mayBuild`, which stays true in a client's
    /// picture of anybody else, and any other entity's has no outline.
    pub(super) fn spectator_outline(&self, session: &PlayerSession, me: Option<&str>) -> bool {
        let aims = match session.camera {
            None => self.spectator_block(session),
            Some(camera) => matches!(camera, Camera::Player(_)),
        };
        aims && self.spectator_sees(session, me).is_none()
    }

    /// `Hud.getPlayerVehicleWithHealth`: what `session` rides, or whoever
    /// its view is through.
    pub(super) fn view_vehicle(&self, session: &PlayerSession) -> Option<u32> {
        let rider = match session.camera {
            None => session,
            Some(Camera::Player(id)) if id == self.session.id => &self.session,
            Some(Camera::Player(id)) => &self.agents.players.values().find(|b| b.id == id && b.active)?.agent.session,
            Some(_) => return None,
        };
        rider.player.vehicle
    }

    /// The keyboard player's menu, over the hotbar's place.
    pub(super) fn spectator_bar(&self) -> &Bar {
        &self.spectator.bar
    }

    /// `SpectatorGui.extractRenderState`, with this game's hotbar at
    /// `(x, y)`; `keys` writes each slot's key on it.
    pub(super) fn spectator_bar_ui(&self, ui: &mut Ui, bar: &Bar, (x, y): (f32, f32), keys: bool, now: Instant) {
        let list = self.tab_entries();
        let Some(shown) = bar.shown(&list, now) else { return };
        let alpha = shown.alpha;
        let white = [WHITE[0], WHITE[1], WHITE[2], alpha];
        let top = (y + 22.0 * (1.0 - alpha)).floor();
        super::hud::spectator_strip(ui, x, top, shown.selected, alpha);
        for (slot, item) in shown.items.iter().enumerate() {
            let Some(item) = item else { continue };
            let left = x + 3.0 + slot as f32 * 20.0;
            art::draw(ui, (left, top + 3.0), item.icon, item.enabled, alpha, |name| {
                let own = !self.agents.players.contains_key(name) && name == self.lan.profile;
                self.skin_of((!own).then_some(name))
            });
            if item.enabled && keys {
                let key = self.settings.keys.get(Action::hotbar_key(slot)).display();
                ui.text(left + 17.0 - Ui::text_width(&key), top + 12.0, &key, white);
            }
        }
        let width = Ui::styled_width(&shown.action);
        let (tx, ty) = (((ui.size().0 - width) / 2.0).floor(), y - 13.0);
        let behind = self.settings.background_opacity(0.0) * alpha;
        if behind > 0.0 {
            ui.rect(tx - 2.0, ty - 2.0, width + 4.0, 13.0, [0.0, 0.0, 0.0, behind]);
        }
        ui.styled(tx, ty, &shown.action, white);
    }

    /// [`point_out`]'s entity, once the snapshot's lists are this guest's:
    /// its view leaves that one out and moves with it.
    pub(super) fn find_seen_through(&mut self, v: &Value) {
        let place = |i: usize| v["of"][1][i].as_f64().filter(|n| n.is_finite());
        if let (Some(kind), Some(x), Some(y), Some(z)) = (v["of"][0].as_str(), place(0), place(1), place(2))
            && self.session.camera.is_some()
            && let Some(key) = spectating::copy_of(&self.world, &self.mobs.entities, kind, DVec3::new(x, y, z))
        {
            self.session.camera = Some(Camera::Watch(Watch::Place(key)));
        }
    }

    /// A LAN guest takes from its host what it sees through: the host
    /// moves and turns it with that entity (`ServerPlayer.tick`).
    pub(super) fn receive_camera(&mut self, own: &mut PlayerSession, v: &Value) {
        let taken = camera_from_json(v);
        own.camera = taken.map(|t| t.0);
        if let Some((_, eye)) = taken {
            own.player.keep_view(&self.session.player);
            own.player.spectated_eye = eye;
            own.player.spectated_player = seen_player_from_json(v);
            own.player.spectated_from = Some([self.session.player.yaw, self.session.player.pitch]);
        }
        // The wheel is this side's: a snapshot from before it turned
        // mustn't turn it back.
        if own.mode == self.session.mode {
            own.player.fly_speed = self.session.player.fly_speed;
        }
    }
}
