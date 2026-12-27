//! v1.14 Track 7: what each player's view on this screen keeps between
//! ticks: the eased field of view, the nausea and portal warp, the messages
//! over the hotbar, the squash of an arriving stack and the totem spinning
//! up. The host has one, and so does every split-screen player, so nothing
//! one player does shows in another's view.

use super::Game;
use super::distortion::Distortion;
use crate::inventory::{Inventory, Stack};
use crate::render::hand::Hand;
use crate::render::ui::Ui;
use glam::{DVec3, Vec3};
use voxelcraft::camera::{CameraMode, FovModifier, fov_target, sleeping_view};
use voxelcraft::session::PlayerSession;
use voxelcraft::text::Text;

/// Java's client starts a player at the cooldown the server sends with a
/// new level (`Player.getDimensionChangingDelay`), so the portal it stands
/// in after a trip doesn't start its purple again.
const PORTAL_COOLDOWN: u8 = 10;

#[derive(Default)]
pub(super) struct View {
    /// The biome blend, rain fog and water vision follow the player when
    /// a different seat joining or leaving changes their slot.
    pub atmosphere: std::cell::RefCell<super::split::ViewAtmosphere>,
    /// Block-light flicker and the easing of this player's Wither bars.
    pub lightmap: voxelcraft::atmosphere::LightmapClock,
    flicker: Option<voxelcraft::enchant::JavaRandom>,
    /// The health changes and blink of a followed player travel with them.
    pub hearts: super::hearts::Hearts,
    pub fov: FovModifier,
    /// The field of view drawn last, for the locator bar over it.
    pub drawn_fov: std::cell::Cell<Option<f32>>,
    /// The eye this frame is drawn from.
    pub eye: std::cell::Cell<Option<super::screen_effects::Eye>>,
    pub distortion: Distortion,
    pub name: HeldName,
    pub bar: ActionBar,
    pub pops: Pops,
    pub activation: Option<Activation>,
    /// Client tick of this view's GUARDIAN_ELDER_EFFECT. The particle
    /// expires even if this player stops being followed for a while.
    elder_curse: Option<u64>,
    /// `totems_used` last tick, once there was one.
    totems: Option<u32>,
    portal_cooldown: u8,
}

/// The settings a view's tick reads.
#[derive(Clone, Copy)]
pub(super) struct Options {
    pub fov_effects: f32,
    /// Notification Time (`notificationDisplayTime`).
    pub notification_time: f64,
}

impl View {
    /// ClientPacketListener.handleGameEvent plays the sound at this
    /// player only. Never relay it to nearby players as a world sound.
    pub fn show_elder_curse(&mut self, tick: u64, audio: &mut crate::audio::Audio, at: glam::DVec3, sound: bool) {
        self.elder_curse = Some(tick);
        if sound {
            audio.local_only(|a| a.play_event(voxelcraft::event_cues::Cue::ElderGuardianCurse, Some(at), None));
        }
    }

    pub fn elder_curse_age(&self, tick: u64) -> Option<u32> {
        let age = tick.checked_sub(self.elder_curse?)?;
        (age < u64::from(crate::entity::model::CURSE_TICKS)).then_some(age as u32)
    }

    /// As for Java's block-light flicker, give each eye its own source.
    /// Opening a view must not consume gameplay's enchantment rolls.
    pub fn tick_lightmap(&mut self, darken: bool) {
        let random = self.flicker.get_or_insert_with(|| {
            let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
            voxelcraft::enchant::JavaRandom::new(now.map_or(0, |d| d.as_nanos() as i64))
        });
        self.lightmap.tick(|| random.next_float(), darken);
    }

    /// One client tick of the player `session` looking through this view
    /// (`Camera.tickFov`, `Hud.tick`, `ScreenEffectRenderer.tick`).
    /// `screen` is whether a screen covers the hotbar.
    pub fn tick(&mut self, session: &PlayerSession, selected: usize, first_person: bool, screen: bool, o: Options) {
        let using = session.item_in_use(selected).map(|(stack, ticks, _)| (stack.item, ticks));
        self.fov.tick(fov_target(&session.player, using, first_person, o.fov_effects));
        self.name.tick(session.inventory.get(selected), o.notification_time);
        self.bar.ticks = self.bar.ticks.saturating_sub(1);
        self.pops.tick(&session.inventory, screen);
        if let Some(a) = &mut self.activation {
            a.ticks -= 1;
            if a.ticks == 0 {
                self.activation = None;
            }
        }
        let used = session.vitals.totems_used;
        if self.totems.replace(used).is_some_and(|before| used > before) {
            // `ClientPacketListener.findTotem`.
            self.activation = Some(Activation::new(session.saved_by()));
        }
    }

    /// This frame's hands: with the field of view they are drawn in, and the
    /// item spinning up, which shows with no hands at all but goes with the
    /// HUD (`hud`). `distortion` is the Distortion Effects option.
    pub fn hands(&self, hands: Option<Hand>, hud_fov: f32, alpha: f32, hud: bool, distortion: f32) -> Option<Hand> {
        let activation = self.activation.filter(|_| hud).map(|a| a.draw(alpha));
        if hands.is_none() && activation.is_none() {
            return None;
        }
        let hands = hands.unwrap_or_else(|| Hand { invisible: true, ..Default::default() });
        let warp = self.distortion.warp(alpha, distortion);
        Some(Hand { fov: Some(hud_fov.to_radians()), warp, activation, ..hands })
    }

    /// The first look at a player whose things another game sent
    /// (`initializeContents`): what it holds hasn't just arrived, and a
    /// totem it used before doesn't spin up.
    pub fn meet(&mut self) {
        self.pops.last = None;
        self.totems = None;
    }

    /// Discard particles and lighting from the previous level, including
    /// on the desktop where a portal transition can keep its distortion.
    pub fn reset_level_effects(&mut self) {
        self.elder_curse = None;
        self.lightmap = Default::default();
    }

    /// The player arrives in another level.
    pub fn arrive(&mut self) {
        self.atmosphere = Default::default();
        self.reset_level_effects();
        self.eye.set(None);
        self.drawn_fov.set(None);
        self.distortion.reset();
        self.portal_cooldown = PORTAL_COOLDOWN;
    }

    /// `Entity.setAsInsidePortal` for a player whose trips are counted
    /// elsewhere: whether the view shows the Nether portal it touches.
    pub fn touch_portal(&mut self, touching: bool) -> bool {
        if self.portal_cooldown > 0 {
            self.portal_cooldown = if touching { PORTAL_COOLDOWN } else { self.portal_cooldown - 1 };
            return false;
        }
        touching
    }
}

/// `Hud.extractSelectedItemName`: the held stack's name, for two seconds
/// after the selected stack becomes another item or gets another name.
#[derive(Default)]
pub(super) struct HeldName {
    last: Option<Stack>,
    title: Text,
    ticks: u32,
}

impl HeldName {
    fn tick(&mut self, held: Option<Stack>, notification_time: f64) {
        let Some(stack) = held else {
            *self = Self::default();
            return;
        };
        self.ticks = self.ticks.saturating_sub(1);
        if self.last == Some(stack) {
            return;
        }
        let title = super::item_title(&stack);
        if self.last.is_none_or(|last| last.item != stack.item) || self.title != title {
            self.ticks = (40.0 * notification_time) as u32;
        }
        (self.last, self.title) = (Some(stack), title);
    }

    /// Fully shown, for a capture of it.
    pub fn hold(&mut self) {
        self.ticks = 40;
    }

    /// The name in its rarity's colour and how opaque it is, while it shows.
    pub fn shown(&self) -> Option<(Text, f32)> {
        let stack = self.last.filter(|_| self.ticks > 0)?;
        Some((self.title.clone().in_color(stack.rarity().color()), (self.ticks as f32 / 10.0).min(1.0)))
    }
}

/// `Gui.setOverlayMessage`: the line above the hotbar's name, three seconds
/// long, its last second fading.
#[derive(Default)]
pub(super) struct ActionBar {
    text: Text,
    ticks: u32,
    /// "Now Playing" runs through the colours.
    animated: bool,
}

impl ActionBar {
    const TICKS: u32 = 60;

    pub fn show(&mut self, text: Text) {
        *self = Self { text, ticks: Self::TICKS, animated: false };
    }

    /// `setNowPlaying`.
    pub fn now_playing(&mut self, text: Text) {
        *self = Self { text, ticks: Self::TICKS, animated: true };
    }

    /// The line, faded or not, forgetting it.
    #[cfg(test)]
    pub fn take(&mut self) -> String {
        std::mem::take(self).text.to_string()
    }

    /// The line and its colour `alpha` of the way through the tick.
    pub fn shown(&self, alpha: f32) -> Option<(&Text, [f32; 4])> {
        let t = self.ticks as f32 - alpha;
        let opacity = (t / 20.0).min(1.0);
        (self.ticks > 0 && opacity > 0.0).then(|| {
            let [r, g, b] = if self.animated { hsv(t / 50.0, 0.7, 0.6) } else { [1.0; 3] };
            (&self.text, [r, g, b, opacity])
        })
    }
}

/// `Mth.hsvToRgb`, for a hue of any size.
fn hsv(hue: f32, saturation: f32, value: f32) -> [f32; 3] {
    [5.0, 3.0, 1.0].map(|n: f32| {
        let k = (n + hue * 6.0).rem_euclid(6.0);
        value - value * saturation * k.min(4.0 - k).clamp(0.0, 1.0)
    })
}

/// `ItemStack.popTime` for the nine hotbar slots and the off-hand: a slot
/// that held nothing, or fewer, when more arrived squashes for five ticks
/// (`ClientPacketListener.handleContainerSetSlot`).
#[derive(Default)]
pub(super) struct Pops {
    last: Option<[u8; Self::SLOTS]>,
    /// Ticks each slot still squashes.
    pub ticks: [u8; Self::SLOTS],
}

impl Pops {
    const SLOTS: usize = 10;
    pub const OFFHAND: usize = 9;
    const TICKS: u8 = 5;

    /// Moves in an open screen are the player's own and pop nothing.
    fn tick(&mut self, inventory: &Inventory, screen: bool) {
        let now: [u8; Self::SLOTS] = std::array::from_fn(|i| {
            let stack = if i == Self::OFFHAND { inventory.offhand } else { inventory.get(i) };
            stack.map_or(0, |s| s.count)
        });
        for (i, ticks) in self.ticks.iter_mut().enumerate() {
            *ticks = ticks.saturating_sub(1);
            if !screen && self.last.is_some_and(|last| now[i] > last[i]) {
                *ticks = Self::TICKS;
            }
        }
        self.last = Some(now);
    }

    /// Halfway through `slot`'s squash, for a capture of it.
    pub fn hold(&mut self, slot: usize) {
        self.ticks[slot] = 3;
    }

    /// `Hud.extractSlot`: squashes what was drawn since `start`, the model of
    /// the stack in `slot` whose 16 pixels begin at (x, y).
    pub fn squash(&self, slot: usize, alpha: f32, ui: &mut Ui, start: usize, (x, y): (f32, f32)) {
        let pop = f32::from(self.ticks[slot]) - alpha;
        if pop <= 0.0 {
            return;
        }
        let squeeze = 1.0 + pop / 5.0;
        let (sx, sy) = (1.0 / squeeze, (squeeze + 1.0) / 2.0);
        let (cx, cy) = (x + 8.0, y + 12.0);
        ui.transform_since(start, |px, py| (cx + (px - cx) * sx, cy + (py - cy) * sy));
    }
}

/// `ScreenEffectRenderer.displayItemActivation`: an item spinning up over
/// the view for 40 ticks (a totem of undying, or whatever stack with
/// `death_protection` saved this player).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Activation {
    pub stack: Stack,
    pub ticks: u32,
    /// Where it swings out to, -1 to 1 across and up.
    pub off: [f32; 2],
}

impl Activation {
    pub const TICKS: u32 = 40;

    /// `stack` saved the player: a plain totem if it isn't known.
    fn new(stack: Option<Stack>) -> Self {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
        let mut rng = voxelcraft::entity::Rng::new(now.map_or(0, |d| d.as_nanos() as u64));
        let mut roll = || rng.next_f32() * 2.0 - 1.0;
        let stack = stack.unwrap_or_else(|| Stack::new(crate::item::Item::TOTEM_OF_UNDYING, 1));
        Self { stack, ticks: Self::TICKS, off: [roll(), roll()] }
    }

    /// How it is drawn `alpha` of the way through the tick.
    pub fn draw(&self, alpha: f32) -> crate::render::hand::Activation {
        crate::render::hand::Activation {
            stack: self.stack,
            progress: (((Self::TICKS - self.ticks) as f32 + alpha) / Self::TICKS as f32).min(1.0),
            off: self.off,
        }
    }
}

impl Game {
    /// `Camera.alignWithEntity` for any local view, given its eased eye
    /// height and look. A sleeper in first person looks along the bed.
    pub(super) fn camera_pose(
        &self,
        session: &PlayerSession,
        mode: CameraMode,
        eye: DVec3,
        look: Vec3,
    ) -> (DVec3, Vec3) {
        if let Some((lift, forward)) = sleeping_view(&session.player, mode.first_person()) {
            return (eye + lift, forward);
        }
        let distance = self.mobs.entities.camera_distance(session.player.vehicle, session.third_person_distance());
        mode.view_at(&self.world, eye, look, distance)
    }

    /// The view tick of the host and of every split-screen player, once
    /// each has had this tick's gameplay.
    pub(super) fn tick_views(&mut self) {
        let o = Options { fov_effects: self.settings.fov_effects, notification_time: self.settings.notification_time };
        let screen = self.inventory_open || self.menu.is_open();
        self.view.tick(&self.session, self.body.actions.selected, self.camera.first_person(), screen, o);
        self.for_viewed_levels(|game| game.tick_followed_views(o));
    }

    fn tick_followed_views(&mut self, o: Options) {
        let names: Vec<String> = self.followed_here().map(|(name, _)| name.clone()).collect();
        if self.unattended {
            self.tick_end_flash();
        }
        for name in names {
            let screen = self.pad_menu(&name).is_some();
            let Some(bot) = self.agents.players.get_mut(&name) else { continue };
            let a = &bot.agent;
            let darken = !self.mobs.entities.wither_bars(a.session.player.pos).is_empty();
            bot.view.tick_lightmap(darken);
            bot.view.hearts.tick(a.vitals.health, !a.vitals.is_dead(), std::time::Instant::now());
            bot.view.tick(&a.session, a.selected, bot.camera.first_person(), screen, o);
            // The host's own is part of its travel (`Game::portal_effect`).
            let touching = touches_nether_portal(&self.world, &a.session);
            let in_portal = bot.view.touch_portal(touching);
            let nausea = a.vitals.effects.get(voxelcraft::simulation::effects::Effect::Nausea).map(|e| e.ticks);
            bot.view.distortion.tick(nausea, in_portal);
        }
    }
}

/// Whether the player stands in a Nether portal it could go through.
pub(super) fn touches_nether_portal(world: &crate::world::World, s: &PlayerSession) -> bool {
    use crate::world::portal::PortalKind;
    use voxelcraft::entity::portal_travel::touched_portal;
    if !s.mode.uses_portals() || s.vitals.is_dead() || s.player.vehicle.is_some() {
        return false;
    }
    let (min, max) = s.player.collision_shape().aabb(s.player.pos);
    matches!(touched_portal(world, min, max), Some((PortalKind::Nether, _)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::item::Item;

    fn named(item: Item, count: u8) -> Option<Stack> {
        Some(Stack::new(item, count))
    }

    /// `Hud.tick`: another item or name starts the timer, more of the same
    /// doesn't, and an empty hand ends it.
    #[test]
    fn the_held_name_shows_when_the_stack_becomes_something_else() {
        let mut name = HeldName::default();
        name.tick(named(Item::STICK, 1), 1.0);
        assert_eq!(name.ticks, 40);
        for _ in 0..31 {
            name.tick(named(Item::STICK, 1), 1.0);
        }
        let (_, opacity) = name.shown().unwrap();
        assert!((opacity - 0.9).abs() < 1e-6, "the last ten ticks fade: {opacity}");
        name.tick(named(Item::STICK, 5), 1.0);
        assert_eq!(name.ticks, 8, "more sticks are still sticks");
        // The slot didn't change, but what is in it did.
        name.tick(named(Item::BREAD, 1), 2.5);
        assert_eq!((name.ticks, name.shown().unwrap().0.as_str()), (100, "Bread"));
        name.tick(None, 1.0);
        assert!(name.shown().is_none());
        name.tick(named(Item::BREAD, 1), 1.0);
        assert_eq!(name.ticks, 40, "back in the hand");
    }

    /// `extractOverlayMessage`: opaque for two seconds, then a second's fade.
    #[test]
    fn the_action_bar_lasts_three_seconds() {
        let mut bar = ActionBar::default();
        assert!(bar.shown(0.0).is_none());
        bar.show(Text::plain("Respawn point set"));
        assert_eq!(bar.shown(0.0).unwrap().1, [1.0; 4]);
        bar.ticks = 10;
        assert_eq!(bar.shown(0.0).unwrap().1[3], 0.5);
        assert!((bar.shown(0.5).unwrap().1[3] - 0.475).abs() < 1e-6);
        bar.ticks = 0;
        assert!(bar.shown(0.0).is_none());
        // `Mth.hsvToRgb(0, 0.7, 0.6)` is a dark red, a third on green.
        let near = |a: [f32; 3], b: [f32; 3]| a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-5);
        assert!(near(hsv(0.0, 0.7, 0.6), [0.6, 0.18, 0.18]));
        assert!(near(hsv(1.0 / 3.0, 0.7, 0.6), [0.18, 0.6, 0.18]));
        assert!(near(hsv(1.0 + 2.0 / 3.0, 0.7, 0.6), [0.18, 0.18, 0.6]));
        bar.now_playing(Text::plain("Now Playing: C418 - cat"));
        assert_ne!(bar.shown(0.0).unwrap().1[..3], [1.0; 3]);
    }

    /// `handleContainerSetSlot` pops a slot that was empty or held fewer.
    #[test]
    fn an_arriving_stack_pops_its_slot() {
        let mut inventory = Inventory::default();
        inventory.slots[2] = named(Item::STICK, 3);
        let mut pops = Pops::default();
        pops.tick(&inventory, false);
        assert_eq!(pops.ticks, [0; 10], "joining pops nothing");
        inventory.slots[2] = named(Item::STICK, 4);
        inventory.slots[5] = named(Item::BREAD, 1);
        inventory.offhand = named(Item::SHIELD, 1);
        pops.tick(&inventory, false);
        assert_eq!(pops.ticks, [0, 0, 5, 0, 0, 5, 0, 0, 0, 5]);
        inventory.slots[2] = named(Item::STICK, 1);
        pops.tick(&inventory, false);
        assert_eq!(pops.ticks, [0, 0, 4, 0, 0, 4, 0, 0, 0, 4], "using one pops nothing");
        inventory.slots[0] = named(Item::STICK, 1);
        pops.tick(&inventory, true);
        assert_eq!(pops.ticks[0], 0, "moved in a screen");
        // At its fullest: half as wide, half as tall again.
        pops.ticks[0] = 5;
        let mut ui = Ui::with_scale(400.0, 400.0, 1.0);
        ui.rect(100.0, 100.0, 16.0, 16.0, [1.0; 4]);
        pops.squash(0, 0.0, &mut ui, 0, (100.0, 100.0));
        let at = |v: &crate::render::ui::UiVertex| ((v.pos[0] + 1.0) * 200.0, (1.0 - v.pos[1]) * 200.0);
        let near = |a: (f32, f32), b: (f32, f32)| (a.0 - b.0).abs() < 1e-3 && (a.1 - b.1).abs() < 1e-3;
        assert!(near(at(&ui.verts[0]), (104.0, 94.0)), "{:?}", at(&ui.verts[0]));
        assert!(near(at(&ui.verts[2]), (112.0, 118.0)), "{:?}", at(&ui.verts[2]));
    }

    /// The portal a trip ends in stays clear until it is left.
    #[test]
    fn the_portal_arrived_in_shows_no_purple() {
        let mut view = View::default();
        assert!(view.touch_portal(true));
        view.arrive();
        for _ in 0..40 {
            assert!(!view.touch_portal(true));
        }
        for _ in 0..10 {
            assert!(!view.touch_portal(false));
        }
        assert!(view.touch_portal(true));
    }

    /// A totem used since the last tick spins up for 40 ticks; the count a
    /// view first sees doesn't.
    #[test]
    fn a_used_totem_spins_up_over_the_view() {
        let mut session = PlayerSession::new(voxelcraft::entity::PlayerId::HOST, glam::DVec3::ZERO);
        session.vitals.totems_used = 3;
        let o = Options { fov_effects: 1.0, notification_time: 1.0 };
        let mut view = View::default();
        view.tick(&session, 0, true, false, o);
        assert!(view.activation.is_none());
        session.vitals.totems_used = 4;
        view.tick(&session, 0, true, false, o);
        let shown = view.activation.unwrap();
        assert_eq!((shown.stack.item, shown.ticks), (Item::TOTEM_OF_UNDYING, 40));
        assert!(shown.off.iter().all(|v| (-1.0..=1.0).contains(v)));
        assert_eq!(shown.draw(0.0).progress, 0.0);
        for _ in 0..39 {
            view.tick(&session, 0, true, false, o);
        }
        assert_eq!(view.activation.unwrap().draw(1.0).progress, 1.0);
        view.tick(&session, 0, true, false, o);
        assert!(view.activation.is_none());
    }

    /// `ClientPacketListener.findTotem`: what spins up is the stack that
    /// saved the player, the main hand's before the off-hand's.
    #[test]
    fn whatever_saved_the_player_spins_up() {
        use voxelcraft::simulation::damage::Cause;
        let own = |text: &str| voxelcraft::agent::item_argument::parse(text).unwrap();
        let (stick, totem) = (own("stick[death_protection={}]"), Stack::new(Item::TOTEM_OF_UNDYING, 1));
        for (main, off, shown) in [
            (Some(stick), Some(totem), stick),
            (Some(Stack { count: 3, ..stick }), None, stick),
            (named(Item::BREAD, 1), Some(stick), stick),
            (Some(own("totem_of_undying[!death_protection]")), Some(stick), stick),
            (None, Some(totem), totem),
        ] {
            let mut agent = voxelcraft::agent::Agent::new(glam::DVec3::ZERO);
            (agent.session.inventory.slots[0], agent.session.inventory.offhand) = (main, off);
            let o = Options { fov_effects: 1.0, notification_time: 1.0 };
            let mut view = View::default();
            view.tick(&agent.session, 0, true, false, o);
            let mut entities = voxelcraft::entity::Entities::new(1);
            agent.hurt(100.0, Cause::mob("was slain by a zombie"), glam::DVec3::ZERO, &mut entities);
            assert!(!agent.session.vitals.is_dead());
            view.tick(&agent.session, 0, true, false, o);
            let spun = view.activation.expect("it spins").stack;
            assert_eq!(Stack { count: 1, ..spun }, shown, "{main:?} {off:?}");
        }
    }

    /// `AbstractClientPlayer.getFieldOfViewModifier` asks for `Items.BOW` and
    /// `isScoping` for `Items.SPYGLASS`: a stick with their animation is
    /// held up like them and zooms nothing.
    #[test]
    fn only_a_bow_and_a_spyglass_zoom() {
        let o = Options { fov_effects: 1.0, notification_time: 1.0 };
        for animation in ["bow", "spyglass"] {
            let text = format!("stick[consumable={{animation:\"{animation}\",consume_seconds:60}}]");
            let mut session = PlayerSession::new(voxelcraft::entity::PlayerId::HOST, glam::DVec3::ZERO);
            session.inventory.slots[0] = Some(voxelcraft::agent::item_argument::parse(&text).unwrap());
            let mut view = View::default();
            for _ in 0..30 {
                session.tick_consumption(0, true, &mut voxelcraft::entity::Entities::new(1)).unwrap();
                view.tick(&session, 0, true, false, o);
            }
            assert_eq!(view.fov.at(1.0), 1.0, "{animation}");
        }
    }

    /// The same for one that reached the hand in the tick it was used up.
    #[test]
    fn a_stack_that_came_to_hand_as_it_saved_the_player_spins_up() {
        let mut session = PlayerSession::new(voxelcraft::entity::PlayerId::HOST, glam::DVec3::ZERO);
        let o = Options { fov_effects: 1.0, notification_time: 1.0 };
        let mut view = View::default();
        let stick = Stack::new(Item::STICK, 1).with_own("death_protection", Some(&serde_json::json!({}))).unwrap();
        for stack in [stick, Stack::new(Item::TOTEM_OF_UNDYING, 1), stick] {
            session.vitals.respawn();
            view.tick(&session, 0, true, false, o);
            session.inventory.slots[0] = Some(stack);
            session.vitals.damage(100.0, "was slain by a zombie", false);
            assert!(session.totem_saves(0));
            assert_eq!(session.inventory.slots[0], None);
            view.tick(&session, 0, true, false, o);
            assert_eq!(view.activation.unwrap().stack, stack);
        }
    }
}
