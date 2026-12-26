//! Local controller players for split-screen. Pressing Start on a gamepad
//! joins it as a player with its own view. Each controller drives an engine
//! `Agent` (the same session hosted agents use) through a profile named
//! Player2..Player8, so inventory and position are kept between sessions.
//!
//! Bedrock-style layout: left stick moves, right stick looks, A jumps (double
//! tap to fly in creative), RT mines and attacks, LT uses (place, eat, draw a
//! bow, buckets, doors, beds and containers), LB/RB cycle the hotbar, B drops
//! one item (hold for the stack), left stick click sprints, right stick click
//! toggles sneaking. X cycles camera perspective. Start opens a pause menu and Y the inventory (see
//! `pad_menu`); the world keeps running while a player is in a menu.
//!
//! Hands run on the controller player's own session, hand animation and
//! [`Body`] through `hands::Actor`, the same code as the mouse, so mining,
//! attacking and every right-click action behave identically. Screen clicks
//! run `screen::Screen` the same way; beds and respawn points use the named
//! player's own session. No player's state is swapped into the host's.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use gilrs::{Axis, Button, EventType, GamepadId, Gilrs};
use glam::{DVec3, IVec3, Vec2};

use super::actions::Actions;
use super::pad_menu::{Action, Menu, Nav, Tab};
use super::{Container, Game};
use crate::inventory::Stack;
use crate::player::MoveInput;
use crate::world::block::Block;
#[cfg(test)]
use voxelcraft::agent::Agent;
use voxelcraft::rules::GameMode;

pub(super) mod pad_books;
mod pad_screens;
mod pad_spectator;

/// Stick travel ignored around the centre, as a fraction of full tilt.
const DEADZONE: f32 = 0.15;
/// Full right-stick tilt turns this fast (radians per second).
const LOOK_RATE: f32 = 4.0;
/// Trigger travel that counts as pressed.
const TRIGGER: f32 = 0.3;
/// Menu cursor repeat while the left stick is held over.
const NAV_DELAY: Duration = Duration::from_millis(350);
const NAV_REPEAT: Duration = Duration::from_millis(120);
/// Holding B this long drops the rest of the stack.
const DROP_STACK_HOLD: Duration = Duration::from_millis(500);

/// One-shot actions pressed since the last gameplay tick.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Press {
    Jump,
    MineDown,
    MineUp,
    UseDown,
    UseUp,
    Next,
    Previous,
    DropOne,
    DropStack,
    Sprint,
    Sneak,
    Camera,
    SwapHands,
}

/// Held controls, sampled every frame.
#[derive(Default, Clone, Copy)]
struct Held {
    walk: Vec2,
    look: Vec2,
    jump: bool,
}

impl Held {
    /// Whether the player is doing something, not only a stick resting off
    /// its centre.
    fn any(&self) -> bool {
        self.jump || self.walk != Vec2::ZERO || deadzone(self.look) != Vec2::ZERO
    }
}

/// One player's hand and screen state: the host's own, each controller
/// seat's and each LAN peer's.
pub(super) struct Body {
    pub(super) actions: Actions,
    pub(super) action_cooldown: f64,
    pub(super) left_held: bool,
    pub(super) right_held: bool,
    /// Preserve mining clicks that begin and end between fixed game ticks.
    pub(super) mine_pressed: bool,
    /// The current click started as an attack, so it does not mine.
    pub(super) attack_held: bool,
    /// This click's off-hand use was a once-per-click item (bucket,
    /// snowball, egg, rod), so holding the button doesn't repeat it.
    pub(super) used_once: bool,
    /// The main hand's item answered this click, so off-hand food waits.
    pub(super) main_used: bool,
    pub(super) container: Container,
}

impl Default for Body {
    fn default() -> Self {
        Self {
            actions: Actions::default(),
            action_cooldown: 0.0,
            left_held: false,
            right_held: false,
            mine_pressed: false,
            attack_held: false,
            used_once: false,
            main_used: false,
            container: Container::Inventory,
        }
    }
}

impl Body {
    pub(super) fn container(&self) -> Container {
        self.container
    }
    /// The block this player is breaking and how far along (0..1).
    pub(super) fn breaking(&self) -> Option<(glam::IVec3, f32)> {
        self.actions.breaking
    }
    /// Lets go of both triggers (opening a screen, sleeping, dying).
    pub(super) fn let_go(&mut self) {
        self.left_held = false;
        self.right_held = false;
        self.mine_pressed = false;
        self.attack_held = false;
        self.actions.reset();
    }
}

/// One joined controller.
struct Seat {
    /// Agent profile this controller plays as.
    name: String,
    /// Identifies the same controller when it reconnects.
    uuid: [u8; 16],
    /// None while unplugged.
    id: Option<GamepadId>,
    held: Held,
    presses: Vec<Press>,
    /// v1.14 Track 9: this player's spectator menu.
    spectator: super::spectator::Bar,
    /// Last trigger states (RT, LT), for press and release edges.
    triggers: (bool, bool),
    /// v1.0 Track 9: RT and LT toggled on, with Attack/Destroy or Use
    /// Item/Place Block in Toggle mode; a screen lets them go.
    toggled: (bool, bool),
    /// When B went down, until the stack drops or it's released.
    drop_since: Option<Instant>,
    sneaking: bool,
    sprinting: bool,
    /// Open screen; gameplay input is ignored while it's up.
    menu: Option<Menu>,
    /// v1.5 Track 5: the desktop screens open in this player's view while
    /// `menu` is [`Menu::Screens`], and the menu they go back to.
    screens: super::gui::Stack<Game>,
    screens_back: Option<Menu>,
    /// v1.13 Track 4: a dialog to show in this player's view, or their
    /// dialog to close, on the next frame.
    dialog: Option<super::dialogs::Incoming>,
    /// Left-stick menu direction and when it next repeats.
    nav: Option<(Nav, Instant)>,
    body: Body,
    /// The lines of the sign side open in [`Menu::Sign`].
    sign_text: [String; 4],
    /// v1.0 second gap round R15: the pages and title of the book and
    /// quill open in [`Menu::Book`].
    book_pages: Vec<String>,
    book_title: String,
    /// v1.0 gap track 6b: the stack picked in the bundle under the screen
    /// cursor (the slot and its index), as the desktop wheel picks one
    /// (`BundleMouseActions`). Java 26.3 has no controller input; the
    /// right stick, which screens don't otherwise use, picks: down the next
    /// stack, up the previous, as the wheel's notches do.
    bundle: Option<(super::pad_menu::Slot, usize)>,
    /// The right stick's pick direction (down) and when it next repeats.
    pick: Option<(bool, Instant)>,
    /// v1.0 final track F1: the last A or Y press on a slot (whether it was
    /// Y, and when), for Java's double click, and the stack Y last moved
    /// (`lastQuickMoved`).
    last_click: Option<(super::hud::SlotRef, bool, Instant)>,
    last_quick: Option<crate::inventory::Stack>,
    /// v1.0 final track F1: a drag in progress: A (or X) held down with a
    /// stack on the cursor, and the slots the cursor has crossed.
    drag: Option<PadDrag>,
    /// v1.0 second gap round R5: when LT went down over a slot, until it
    /// throws one (released early) or the whole stack (held).
    throw_since: Option<Instant>,
}

/// v1.0 second gap round R5: the slot keys of Java's container screens on
/// a controller seat. Java 26.3 has no controller input, so these use the
/// buttons screens leave free: LT is the drop key (`THROW`; a tap throws
/// one, holding it half a second the whole stack, as B does in play), RT
/// the middle button (`CLONE`, and in creative its fill drag), R3 the
/// swap-hands key and View/Back the number key of the selected hotbar slot
/// (`SWAP`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum SlotKey {
    Throw { whole: bool },
    Clone,
    SwapOffhand,
    SwapHotbar,
}

/// The slot key a button presses on an open screen (LT is timed apart).
fn slot_key_for(button: Button) -> Option<SlotKey> {
    Some(match button {
        Button::RightTrigger2 => SlotKey::Clone,
        Button::RightThumb => SlotKey::SwapOffhand,
        Button::Select => SlotKey::SwapHotbar,
        _ => return None,
    })
}

/// A controller drag: the button's kind, the screen and the slots crossed.
#[derive(Clone, Debug)]
struct PadDrag {
    kind: crate::inventory::clicks::Drag,
    container: Container,
    slots: Vec<super::hud::SlotRef>,
}

/// What a seat asks of its agent for one tick.
struct TickInput {
    input: MoveInput,
    actions: Vec<Press>,
    /// A was pressed (respawns when dead, leaves a bed).
    jumped: bool,
}

impl Seat {
    fn new(name: String, uuid: [u8; 16], id: Option<GamepadId>) -> Self {
        Self {
            name,
            uuid,
            id,
            held: Held::default(),
            presses: Vec::new(),
            spectator: Default::default(),
            triggers: (false, false),
            toggled: (false, false),
            drop_since: None,
            sneaking: false,
            sprinting: false,
            menu: None,
            screens: Default::default(),
            screens_back: None,
            dialog: None,
            nav: None,
            body: Body::default(),
            sign_text: Default::default(),
            book_pages: Vec::new(),
            book_title: String::new(),
            bundle: None,
            pick: None,
            last_click: None,
            last_quick: None,
            drag: None,
            throw_since: None,
        }
    }

    /// Opens a screen, dropping held gameplay input.
    fn open(&mut self, menu: Menu) {
        self.menu = Some(menu);
        self.release_controls();
    }

    /// A displaced screen's held presses must not act on its replacement.
    fn forget_menu(&mut self) {
        self.menu = None;
        self.drag = None;
        self.last_click = None;
        self.last_quick = None;
        self.throw_since = None;
        self.release_controls();
        self.pick = None;
        self.bundle = None;
    }

    /// Opening a screen or disconnecting releases both physical presses
    /// and latched toggles. Reconnecting starts with neither held.
    fn release_controls(&mut self) {
        self.held = Held::default();
        self.presses.clear();
        self.nav = None;
        self.drop_since = None;
        self.toggled = (false, false);
        self.body.let_go();
    }

    /// v1.0 gap track 6b: a bundle pick from the right stick's vertical
    /// axis (`true` down, the wheel's next stack): one on a flick, then
    /// repeating like the menu moves.
    fn stick_pick(&mut self, y: f32, now: Instant) -> Option<bool> {
        let dir = (y.abs() >= 0.6).then_some(y < 0.0);
        match (dir, self.pick) {
            (None, _) => {
                self.pick = None;
                None
            }
            (Some(d), Some((held, at))) if d == held => {
                if now < at {
                    return None;
                }
                self.pick = Some((d, now + NAV_REPEAT));
                Some(d)
            }
            (Some(d), _) => {
                self.pick = Some((d, now + NAV_DELAY));
                Some(d)
            }
        }
    }

    /// Menu moves from the left stick: one on a flick, then repeating.
    fn stick_nav(&mut self, stick: Vec2, now: Instant) -> Option<Nav> {
        let dir = if stick.length() < 0.6 {
            None
        } else if stick.x.abs() > stick.y.abs() {
            Some(if stick.x > 0.0 { Nav::Right } else { Nav::Left })
        } else {
            Some(if stick.y > 0.0 { Nav::Up } else { Nav::Down })
        };
        match (dir, self.nav) {
            (None, _) => {
                self.nav = None;
                None
            }
            (Some(d), Some((held, at))) if d == held => {
                if now < at {
                    return None;
                }
                self.nav = Some((d, now + NAV_REPEAT));
                Some(d)
            }
            (Some(d), _) => {
                self.nav = Some((d, now + NAV_DELAY));
                Some(d)
            }
        }
    }

    /// Trigger presses and releases since the last frame. Edges come from
    /// the triggers' own last state, so closing a screen with a trigger
    /// still down doesn't act again. `toggle` is the Attack and Use options'
    /// Toggle mode (`toggleAttack`, `toggleUse`): a pull then flips the
    /// trigger's held state as the mouse buttons' do, and a release does
    /// nothing; `using_item` is whether this player's item is in use.
    fn trigger_edges(&mut self, rt: bool, lt: bool, playing: bool, toggle: (bool, bool), using_item: bool) {
        use super::{ToggleAction, toggled_presses};
        let (was_rt, was_lt) = std::mem::replace(&mut self.triggers, (rt, lt));
        if !playing {
            return;
        }
        let press = |pressed: bool, attack: bool| match (attack, pressed) {
            (true, true) => Press::MineDown,
            (true, false) => Press::MineUp,
            (false, true) => Press::UseDown,
            (false, false) => Press::UseUp,
        };
        if rt != was_rt && toggle.0 {
            if rt {
                let edges = toggled_presses(ToggleAction::Attack, self.toggled.0, using_item);
                self.presses.extend(edges.into_iter().map(|(p, a)| press(p, a)));
                self.toggled.0 = !self.toggled.0;
            }
        } else if rt != was_rt {
            self.presses.push(press(rt, true));
        }
        if lt != was_lt && toggle.1 {
            if lt {
                let edges = toggled_presses(ToggleAction::Use, self.toggled.1, using_item);
                self.presses.extend(edges.into_iter().map(|(p, a)| press(p, a)));
                self.toggled.1 = !self.toggled.1;
            }
        } else if lt != was_lt {
            self.presses.push(press(lt, false));
        }
    }

    /// Consume this tick's presses into agent input. Sprint lasts until the
    /// player stops walking forward, like Java's sprint key.
    fn tick_input(&mut self) -> TickInput {
        let mut jumped = false;
        let mut actions = Vec::new();
        for press in self.presses.drain(..) {
            match press {
                Press::Sneak => self.sneaking = !self.sneaking,
                Press::Sprint => self.sprinting = true,
                // v1.0 round 2 R1: a double tap toggles flight in the
                // player's tick, as Java's `jumpTriggerTime` does.
                Press::Jump => jumped = true,
                other => actions.push(other),
            }
        }
        let walk = self.held.walk;
        self.sprinting &= walk.y > 0.5;
        TickInput {
            input: MoveInput {
                forward: walk.y as f64,
                right: walk.x as f64,
                // A tap between two ticks still reaches the tick (as the
                // desktop's `jump_pressed` does), so double taps toggle flight.
                jump: self.held.jump || jumped,
                descend: self.sneaking,
                sprint: self.sprinting,
                ..Default::default()
            },
            actions,
            jumped,
        }
    }
}

/// Radial deadzone, rescaled so motion starts smoothly at its edge.
fn deadzone(v: Vec2) -> Vec2 {
    let len = v.length();
    if len <= DEADZONE {
        return Vec2::ZERO;
    }
    v / len * ((len.min(1.0) - DEADZONE) / (1.0 - DEADZONE))
}

/// Right-stick turn for one frame. Squaring the tilt keeps small aiming
/// adjustments precise while full tilt still turns quickly.
fn look_delta(stick: Vec2, dt: f32, sensitivity: f32) -> Vec2 {
    let v = deadzone(stick);
    v * v.length() * LOOK_RATE * sensitivity * dt
}

#[derive(Default)]
pub(super) struct Pads {
    gilrs: Option<Gilrs>,
    seats: Vec<Seat>,
    /// Which profile each controller played last, so it gets it back.
    assigned: BTreeMap<[u8; 16], String>,
}

impl Pads {
    /// v1.13 Track 4: opens `menu` in seat `name`'s view.
    pub(super) fn show(&mut self, name: &str, menu: Menu) {
        if let Some(seat) = self.seats.iter_mut().find(|s| s.name == name) {
            seat.open(menu);
        }
    }

    /// v1.13 Track 13: the mod menu in seat `name`'s view.
    pub(super) fn mod_menu(&self, name: &str) -> Option<u32> {
        match self.seats.iter().find(|s| s.name == name)?.menu {
            Some(Menu::Items { tab: Tab::Mod(id), .. }) => Some(id),
            _ => None,
        }
    }

    /// Discard the previous screen's held input even when the next level
    /// has a container of the same kind at the same coordinates.
    pub(super) fn forget_menu(&mut self, name: &str) {
        if let Some(seat) = self.seats.iter_mut().find(|s| s.name == name) {
            seat.forget_menu();
        }
    }

    /// Controller input, if any (screenshot runs have none).
    pub fn new(gilrs: Option<Gilrs>) -> Self {
        Self { gilrs, ..Default::default() }
    }

    /// Opens controller input for the window's lifetime.
    pub fn open() -> Option<Gilrs> {
        Gilrs::new().map_err(|e| log::warn!("gamepads unavailable: {e}")).ok()
    }

    /// Whether a controller is plugged in. Its input comes from polling,
    /// not window events.
    pub fn connected(&self) -> bool {
        self.gilrs.as_ref().is_some_and(|g| g.gamepads().next().is_some())
    }

    /// Hands controller input back to the title screen.
    pub fn into_gilrs(self) -> Option<Gilrs> {
        self.gilrs
    }

    /// Saved with the world: `uuid=profile` pairs separated by `;`.
    pub fn serialize(&self) -> String {
        let hex = |u: &[u8; 16]| u.iter().map(|b| format!("{b:02x}")).collect::<String>();
        let assigned: Vec<String> = self.assigned.iter().map(|(u, n)| format!("{}={n}", hex(u))).collect();
        assigned.join(";")
    }

    /// Reads what [`Pads::serialize`] wrote, skipping anything malformed.
    pub fn restore(&mut self, assigned: &str) {
        for (uuid, name) in assigned.split(';').filter_map(|p| p.split_once('=')) {
            let bytes: Option<Vec<u8>> = (0..uuid.len())
                .step_by(2)
                .map(|i| uuid.get(i..i + 2).and_then(|h| u8::from_str_radix(h, 16).ok()))
                .collect();
            if let Some(Ok(uuid)) = bytes.map(<[u8; 16]>::try_from)
                && voxelcraft::control::valid_name(name)
            {
                self.assigned.insert(uuid, name.into());
            }
        }
    }

    /// Whether a local controller plays as this profile.
    pub fn seated(&self, name: &str) -> bool {
        self.seats.iter().any(|s| s.name == name)
    }

    /// The profiles local controllers play as.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.seats.iter().map(|s| s.name.as_str())
    }

    /// Whether a controller plays as `name` with no screen open.
    pub fn plays(&self, name: &str) -> bool {
        self.seats.iter().any(|s| s.name == name && s.menu.is_none())
    }
}

/// What a controller player's view shows of their hands and bed.
#[derive(Default)]
pub(super) struct PadView {
    pub breaking: Option<(IVec3, f32)>,
    /// Bite progress, 0..1.
    pub eating: f32,
    pub bow: Option<f32>,
}

/// Start and the face button that jumps skip the end credits, like Escape and Space.
fn skips_credits(button: Button) -> bool {
    matches!(button, Button::Start | Button::South | Button::East)
}

fn press_for(button: Button) -> Option<Press> {
    Some(match button {
        Button::South => Press::Jump,
        Button::RightTrigger => Press::Next,
        Button::LeftTrigger => Press::Previous,
        Button::East => Press::DropOne,
        Button::LeftThumb => Press::Sprint,
        Button::RightThumb => Press::Sneak,
        Button::West => Press::Camera,
        Button::DPadDown => Press::SwapHands,
        _ => return None,
    })
}

fn nav_for(button: Button) -> Option<Nav> {
    Some(match button {
        Button::DPadUp => Nav::Up,
        Button::DPadDown => Nav::Down,
        Button::DPadLeft => Nav::Left,
        Button::DPadRight => Nav::Right,
        Button::South => Nav::A,
        Button::East => Nav::B,
        Button::West => Nav::X,
        Button::North => Nav::Y,
        Button::LeftTrigger => Nav::Lb,
        Button::RightTrigger => Nav::Rb,
        Button::Start => Nav::Start,
        _ => return None,
    })
}

impl Pads {
    /// The chests controller players have open.
    pub(super) fn open_chests(&self) -> impl Iterator<Item = (&str, IVec3)> + '_ {
        self.seats.iter().filter_map(|s| match s.menu {
            Some(Menu::Items { tab: Tab::Chest(p) | Tab::EnderChest(p), .. }) => Some((s.name.as_str(), p)),
            _ => None,
        })
    }

    /// v1.0 Track 9: the vehicle stores the seats have open.
    pub(super) fn open_vehicles(&self) -> impl Iterator<Item = (&str, u32)> + '_ {
        self.seats.iter().filter_map(|s| match s.menu {
            Some(Menu::Items { tab: Tab::Vehicle(id), .. }) => Some((s.name.as_str(), id)),
            _ => None,
        })
    }
}
impl Game {
    /// A scripted trading screen uses the first controller seat.
    pub(super) fn open_pad_trading(&mut self, id: u64) -> bool {
        self.start_pad_trade(0, id)
    }

    fn start_pad_trade(&mut self, index: usize, id: u64) -> bool {
        let Some(seat) = self.pads.seats.get_mut(index) else { return false };
        let Some(bot) = self.agents.players.get_mut(&seat.name) else { return false };
        if seat.menu.is_some() || !bot.agent.session.begin_trade(&mut self.mobs.entities, id) {
            return false;
        }
        seat.open(Menu::items(Tab::Trading(id)));
        true
    }

    /// v1.3 (MOB-05c): closes any split-screen seat's trading screen for
    /// merchant `id` when `TradeWithPlayerGoal.stop` ends trading.
    pub(super) fn close_pad_trading(&mut self, id: u64) {
        let mut names = Vec::new();
        for seat in &mut self.pads.seats {
            if self.agents.players.contains_key(&seat.name)
                && matches!(seat.menu, Some(Menu::Items { tab: Tab::Trading(other), .. }) if other == id)
            {
                seat.menu = None;
                names.push(seat.name.clone());
            }
        }
        for name in names {
            self.close_pad_menu(&name);
        }
    }
    /// Drain controller events every frame: join, hot-plug, presses and
    /// right-stick look (applied per frame, like the mouse).
    pub(super) fn poll_pads(&mut self, dt: f32, paused: bool) {
        let Some(gilrs) = self.pads.gilrs.as_mut() else {
            return;
        };
        // Poll the hardware once. A seat can be riding or using an item
        // in a different level, or temporarily in none while travelling.
        let player = |name: &str| {
            self.agents
                .players
                .get(name)
                .map(|b| (b, &self.mobs.entities))
                .or_else(|| self.levels.iter().find_map(|l| l.players.get(name).map(|b| (b, &l.entities))))
        };
        let mut joins = Vec::new();
        let mut popups = Vec::new();
        let mut navs = Vec::new();
        let mut drag_ends = Vec::new();
        let mut slot_keys = Vec::new();
        let mut picks = Vec::new();
        let mut host_navs = Vec::new();
        let mut closing = Vec::new();
        let mut pad_screens = Vec::new();
        let mut skip_credits = false;
        let mut pad_skips = Vec::new();
        // v1.13 Track 10: for the mods' keys.
        let mut mod_buttons = Vec::new();
        while let Some(event) = gilrs.next_event() {
            self.frame_limit.input();
            let seat = self.pads.seats.iter_mut().find(|s| s.id == Some(event.id));
            if self.credits.is_some() && seat.is_none() {
                // An unassigned controller can skip the host's credits.
                skip_credits |= matches!(event.event, EventType::ButtonPressed(button, _) if skips_credits(button));
                if matches!(event.event, EventType::ButtonPressed(..) | EventType::ButtonReleased(..)) {
                    continue;
                }
            }
            if let Some(seat) = &seat {
                // A release still ends a held mod key during a trip.
                if let EventType::ButtonPressed(button, _) = event.event
                    && player(&seat.name).is_none()
                {
                    if skips_credits(button) {
                        pad_skips.push(seat.name.clone());
                    }
                    continue;
                }
                match event.event {
                    EventType::ButtonPressed(b, _) => mod_buttons.push((seat.name.clone(), b, seat.menu.is_none())),
                    EventType::ButtonReleased(b, _) => mod_buttons.push((seat.name.clone(), b, false)),
                    EventType::Disconnected => {
                        let all = [Button::DPadUp, Button::DPadLeft, Button::DPadRight];
                        mod_buttons.extend(all.map(|b| (seat.name.clone(), b, false)));
                    }
                    _ => {}
                }
            }
            match (event.event, seat) {
                (EventType::ButtonPressed(Button::Start, _), None) => joins.push(event.id),
                // A controller that hasn't joined drives the host's open menus.
                (EventType::ButtonPressed(button, _), None) if self.menu.is_open() || self.death.is_open() => {
                    host_navs.extend(super::gui::Nav::from_pad(button));
                }
                // v1.0 second gap round R5: the slot keys on an open screen.
                (EventType::ButtonPressed(Button::LeftTrigger2, _), Some(seat)) if seat.menu.is_some() => {
                    seat.throw_since = Some(Instant::now());
                }
                (EventType::ButtonReleased(Button::LeftTrigger2, _), Some(seat)) if seat.throw_since.is_some() => {
                    seat.throw_since = None;
                    slot_keys.push((seat.name.clone(), SlotKey::Throw { whole: false }));
                }
                (EventType::ButtonPressed(button, _), Some(seat))
                    if seat.menu.is_some()
                        && let Some(key) = slot_key_for(button) =>
                {
                    slot_keys.push((seat.name.clone(), key));
                }
                (EventType::ButtonReleased(Button::RightTrigger2, _), Some(seat))
                    if seat.drag.as_ref().is_some_and(|d| d.kind == crate::inventory::clicks::Drag::Clone) =>
                {
                    drag_ends.push(seat.name.clone());
                }
                (EventType::ButtonPressed(button, _), Some(seat)) => match button {
                    _ if seat.menu.is_some() => navs.extend(nav_for(button).map(|n| (seat.name.clone(), n))),
                    Button::Start => seat.open(Menu::Pause { choice: 0 }),
                    // v1.5 Track 5: the Advancements key (L) of a controller
                    // player; Java has no controller binding.
                    Button::Select => pad_screens.push(seat.name.clone()),
                    // v1.0 second gap round R15: riding, the inventory
                    // button opens the vehicle's store (Java's `OPEN_INVENTORY`).
                    Button::North => {
                        let store = player(&seat.name)
                            .and_then(|(b, entities)| entities.ridden_store(b.agent.session.player.vehicle));
                        let tab = store.map_or(Tab::Inventory, Tab::Vehicle);
                        seat.open(Menu::items(tab));
                    }
                    Button::East => {
                        seat.drop_since = Some(Instant::now());
                        seat.presses.push(Press::DropOne);
                    }
                    _ => seat.presses.extend(press_for(button)),
                },
                (EventType::ButtonReleased(Button::East, _), Some(seat)) => seat.drop_since = None,
                (EventType::ButtonReleased(Button::South | Button::West, _), Some(seat))
                    if seat.drag.as_ref().is_some_and(|d| d.kind != crate::inventory::clicks::Drag::Clone) =>
                {
                    drag_ends.push(seat.name.clone());
                }
                (EventType::Connected, None) => {
                    let uuid = gilrs.gamepad(event.id).uuid();
                    if let Some(seat) = self.pads.seats.iter_mut().find(|s| s.id.is_none() && s.uuid == uuid) {
                        seat.id = Some(event.id);
                        popups.push(format!("{}'s controller reconnected", seat.name));
                    } else {
                        popups.push("Controller connected: press Start to join".into());
                    }
                }
                (EventType::Disconnected, Some(seat)) => {
                    seat.id = None;
                    seat.release_controls();
                    seat.triggers = (false, false);
                    closing.push((seat.name.clone(), seat.menu.take().is_some()));
                    popups.push(format!("{}'s controller disconnected", seat.name));
                }
                _ => {}
            }
        }
        let now = Instant::now();
        let toggle = (self.settings.toggle_attack, self.settings.toggle_use);
        for seat in &mut self.pads.seats {
            let Some(id) = seat.id else { continue };
            let pad = gilrs.gamepad(id);
            let trigger = |b: Button| pad.button_data(b).is_some_and(|d| d.value() > TRIGGER);
            let here = player(&seat.name);
            let using = here.is_some_and(|(b, _)| b.agent.session.using_item());
            seat.trigger_edges(
                trigger(Button::RightTrigger2),
                trigger(Button::LeftTrigger2),
                here.is_some() && seat.menu.is_none(),
                toggle,
                using,
            );
            if here.is_none() {
                seat.held = Held::default();
                continue;
            }
            if seat.menu.is_some() {
                if seat.throw_since.is_some_and(|t| now - t >= DROP_STACK_HOLD) {
                    seat.throw_since = None;
                    slot_keys.push((seat.name.clone(), SlotKey::Throw { whole: true }));
                }
                let stick = Vec2::new(pad.value(Axis::LeftStickX), pad.value(Axis::LeftStickY));
                navs.extend(seat.stick_nav(stick, now).map(|n| (seat.name.clone(), n)));
                picks.extend(seat.stick_pick(pad.value(Axis::RightStickY), now).map(|d| (seat.name.clone(), d)));
                continue;
            }
            if seat.drop_since.is_some_and(|t| now - t >= DROP_STACK_HOLD) {
                seat.drop_since = None;
                seat.presses.push(Press::DropStack);
            }
            seat.held = Held {
                walk: deadzone(Vec2::new(pad.value(Axis::LeftStickX), pad.value(Axis::LeftStickY))),
                look: Vec2::new(pad.value(Axis::RightStickX), pad.value(Axis::RightStickY)),
                jump: pad.is_pressed(Button::South),
            };
            // What is held still sends no events.
            if seat.held.any() || seat.triggers != (false, false) {
                self.frame_limit.input();
            }
        }
        if !paused {
            self.turn_pads(dt);
        }
        if skip_credits {
            self.skip_credits();
        }
        for name in pad_skips {
            self.skip_pad_credits(&name);
        }
        for (name, button, down) in mod_buttons {
            self.mod_pad_button(&name, button, down);
        }
        for id in joins {
            match self.join_pad(Some(id)) {
                Ok(name) => popups.push(format!("{name} joined")),
                Err(e) => popups.push(e),
            }
        }
        for (name, menu) in closing {
            self.with_player_level(&name, |g| {
                if let Some(bot) = g.agents.players.get_mut(&name) {
                    bot.agent.session.cancel_consumption();
                    bot.agent.session.cancel_mining();
                }
                if menu {
                    g.close_pad_menu(&name);
                    g.pads.forget_menu(&name);
                }
            });
        }
        for name in pad_screens {
            self.with_player_level(&name, |g| g.open_pad_screen(&name, super::pad_menu::PadScreen::Advancements));
        }
        for (name, nav) in navs {
            if self.pad_nav(&name, nav) {
                popups.push(format!("{name} left the game"));
            }
        }
        for (name, key) in slot_keys {
            self.pad_slot_key(&name, key);
        }
        for name in drag_ends {
            self.pad_drag_end(&name);
        }
        for (name, down) in picks {
            self.with_player_level(&name, |g| g.pad_pick(&name, down));
        }
        for nav in host_navs {
            if let Some(action) = self.menu_nav(nav) {
                self.menu_action = Some(action);
            }
        }
        if let Some(text) = popups.last() {
            self.show_popup(text);
        }
    }

    /// Turn against this rider's boat. This runs every frame, so borrow the
    /// player and entities in place without a world swap for each stick.
    fn turn_pads(&mut self, dt: f32) {
        for seat in self.pads.seats.iter().filter(|s| s.menu.is_none()) {
            let Some((bot, entities)) =
                self.agents.players.get_mut(&seat.name).map(|b| (b, &self.mobs.entities)).or_else(|| {
                    self.levels.iter_mut().find_map(|l| l.players.get_mut(&seat.name).map(|b| (b, &l.entities)))
                })
            else {
                continue;
            };
            if !bot.agent.session.vitals.is_dead() {
                let d = look_delta(seat.held.look, dt, self.settings.sensitivity);
                bot.agent.session.player.look(d.x, -d.y);
                entities.clamp_boat_rider(&mut bot.agent.session.player, bot.id);
            }
        }
    }

    /// Seat a controller as the first free local profile and give it a view.
    fn join_pad(&mut self, id: Option<GamepadId>) -> Result<String, String> {
        let uuid = self.pads.gilrs.as_ref().zip(id).map_or([0; 16], |(g, id)| g.gamepad(id).uuid());
        self.seat_pad(id, uuid)
    }

    /// The input device ID lasts one session. The saved UUID selects
    /// the profile even if the controllers reconnect in a different order.
    pub(super) fn seat_pad(&mut self, id: Option<GamepadId>, uuid: [u8; 16]) -> Result<String, String> {
        if self.split.follow.len() >= super::split::MAX_VIEWS - 1 {
            return Err("Split-screen is full".into());
        }
        let free = |n: &String| {
            !((self.has_host() && *n == self.lan.profile)
                || self.pads.seated(n)
                || self.lan_owns(n)
                || self.online_bots().any(|(name, _)| name == n))
        };
        // A controller gets the profile it played last, if that's free.
        let name = self
            .pads
            .assigned
            .get(&uuid)
            .filter(|n| uuid != [0; 16] && free(n))
            .cloned()
            .or_else(|| (2..=8).map(|n| format!("Player{n}")).find(free))
            .ok_or("No free player profile")?;
        self.resume_profile(&name)?;
        if !self.agents.players.contains_key(&name) {
            let yaw = self.session.player.yaw;
            self.insert_new_player(&name, self.default_mode).agent.session.player.yaw = yaw;
        }
        self.join_local_player(&name);
        if !self.split.follow.contains(&name) {
            self.split.follow.push(name.clone());
        }
        self.pads.seats.push(Seat::new(name.clone(), uuid, id));
        if uuid != [0; 16] {
            self.pads.assigned.insert(uuid, name.clone());
        }
        self.sync_listeners();
        Ok(name)
    }

    /// A free standing spot next to the host, or the host's own (players
    /// don't collide, but a shared spot puts the camera inside the host).
    /// v1.14 Track 3: for everyone the game stands beside the host, joining
    /// or following it to another level. All but a new controller player
    /// used to be put two blocks east of it, whatever was there: in a tunnel
    /// that is inside the rock, where they now smother. A host in the air
    /// flies, which nobody new does: they start on the ground or in the
    /// water under it, or over the void and lava at the world spawn.
    pub(super) fn beside_host(&mut self, mode: GameMode) -> DVec3 {
        use voxelcraft::{physics, player::SHAPE, world::hazards};
        let host = self.session.player.pos;
        let world = &self.world;
        let block = |p: DVec3| world.block_or_void(p.floor().as_ivec3());
        let free = |p: DVec3, shape| !physics::overlaps_solid(world, p, shape);
        let safe = |p: DVec3| {
            let (min, max) = SHAPE.aabb(p - DVec3::Y * 0.5);
            let under = p - DVec3::Y;
            ![p, under].iter().any(|&p| block(p).is_some_and(|b| b.is_lava() || b.is_fire()))
                && hazards::touching(world, min, max) == hazards::Contact::default()
                && !hazards::hot_floor(world, under.floor().as_ivec3())
        };
        let stands = |p: &DVec3| {
            let solid = |up: f64| block(*p + DVec3::Y * up).map(|b| b.is_solid());
            (solid(0.0), solid(1.0), solid(-1.0)) == (Some(false), Some(false), Some(true))
                && free(*p, SHAPE)
                && safe(*p)
        };
        let beside = [(1, 0), (-1, 0), (0, 1), (0, -1), (1, 1), (-1, -1), (1, -1), (-1, 1)]
            .into_iter()
            .map(|(x, z)| host + DVec3::new(x as f64, 0.0, z as f64))
            .find(stands);
        if let Some(at) = beside {
            return at;
        }
        // A host may crawl. One in the rock itself, spectating, is no place
        // for a body: then it is the first room above.
        if !free(host, physics::Shape::new(SHAPE.half_width, 0.6)) {
            let above = (host.y.floor() as i32..world.max_y()).map(|y| host.with_y(f64::from(y))).find(stands);
            return above.unwrap_or(host);
        }
        // Where the host stands, swims or climbs nobody falls.
        let lava = |p: DVec3| block(p).is_some_and(|b| b.is_lava());
        let holds = |p: DVec3| block(p).is_none_or(|b| b.is_solid() || b.holds_water() || b.is_climbable());
        if mode == GameMode::Spectator || (holds(host) || holds(host - DVec3::Y)) && !lava(host) {
            return host;
        }
        let ends = |p: DVec3| {
            block(p).is_none_or(|b| b.holds_water() || b.is_climbable() || b.is_lava())
                || block(p - DVec3::Y).is_none_or(|b| b.is_solid())
        };
        let landing = (world.min_y()..=host.y.floor() as i32)
            .rev()
            .map(|y| DVec3::new(host.x.floor() + 0.5, f64::from(y), host.z.floor() + 0.5))
            .find(|&p| ends(p))
            .filter(|&p| free(p, SHAPE) && safe(p));
        match landing {
            Some(at) => at,
            None if self.dimension == self.world_spawn_dimension => self.world_spawn_point(mode),
            None => host,
        }
    }

    /// Free the seat and its view. The profile stays saved for next time.
    pub(super) fn leave_pad(&mut self, name: &str) {
        self.pads.seats.retain(|s| s.name != name);
        self.split.follow.retain(|n| n != name);
        self.leave_local_player(name);
        self.sync_listeners();
    }

    /// The last controller's button goes down or up in the next tick:
    /// `attack`, or else `use`.
    #[cfg(test)]
    pub(super) fn press_pad(&mut self, attack: bool, pressed: bool) {
        let press = match (attack, pressed) {
            (true, true) => Press::MineDown,
            (true, false) => Press::MineUp,
            (false, true) => Press::UseDown,
            (false, false) => Press::UseUp,
        };
        self.pads.seats.last_mut().unwrap().presses.push(press);
    }

    /// Its hotbar buttons, RB for the slot to the right.
    #[cfg(test)]
    pub(super) fn press_pad_hotbar(&mut self, right: bool) {
        let press = if right { Press::Next } else { Press::Previous };
        self.pads.seats.last_mut().unwrap().presses.push(press);
    }

    #[cfg(test)]
    pub(super) fn press_pad_drop(&mut self) {
        self.pads.seats.last_mut().unwrap().presses.push(Press::DropOne);
    }

    /// `--pad-player`: seat an unplugged controller player holding a copy
    /// of the host's inventory, with a screen open.
    pub(super) fn virtual_pad(&mut self, screen: &str) {
        let Ok(name) = self.join_pad(None) else { return };
        let inventory = self.session.inventory.clone();
        if let Some(bot) = self.agents.players.get_mut(&name) {
            bot.agent.session.inventory = inventory;
            // v1.5 Track 5: and the host's advancements, statistics and
            // `--toast` toasts, for captures of their screens.
            bot.agent.session.advancements = self.session.advancements.clone();
            bot.agent.session.stats = self.session.stats.clone();
            self.split.toasts.insert(name.clone(), self.toasts.copy_advancements());
        }
        let seat = self.pads.seats.last_mut().unwrap();
        match screen {
            "pause" => seat.open(Menu::Pause { choice: 0 }),
            // v1.5 Track 5: from the pause menu, as a player opens them.
            "advancements" | "statistics" => {
                seat.open(Menu::Pause { choice: 0 });
                let screen = if screen == "advancements" {
                    super::pad_menu::PadScreen::Advancements
                } else {
                    super::pad_menu::PadScreen::Statistics
                };
                self.with_player_level(&name, |g| g.open_pad_screen(&name, screen));
            }
            "inventory" => seat.open(Menu::items(Tab::Inventory)),
            "crafting" => seat.open(Menu::items(Tab::Crafting)),
            // v0.18 Track 4: the first creative tab, Building Blocks.
            "palette" => {
                if let Some(c) = self.pad_catalogue(&name) {
                    self.pads.show(&name, Menu::items(Tab::Palette(c.default_tab() as u8)));
                }
            }
            _ => {}
        }
    }

    /// v1.0 gap track 6b: controller player `name`'s bundle pick, while
    /// the bundle it was made in is under their cursor and still holds it
    /// (`onStopHovering` otherwise).
    pub(super) fn pad_bundle_pick(&self, name: &str) -> Option<usize> {
        let seat = self.pads.seats.iter().find(|s| s.name == name)?;
        let (slot, i) = seat.bundle?;
        let Some(Menu::Items { tab, .. }) = seat.menu else { return None };
        let menu = seat.menu?;
        (menu.slot(self.pad_lists(name, tab)) == Some(slot)).then_some(())?;
        let stack = self.pad_slot_stack(name, tab, slot)?;
        (voxelcraft::content::bundle::is_bundle(stack.item) && i < stack.bundle_contents().len()).then_some(i)
    }

    /// v1.0 gap track 6b: the right stick over a bundle that shows stacks
    /// moves controller player `name`'s pick, as a wheel notch does
    /// (`ScrollWheelHandler.getNextScrollWheelSelection`).
    fn pad_pick(&mut self, name: &str, down: bool) {
        let Some(i) = self.pads.seats.iter().position(|s| s.name == name) else { return };
        let Some(menu @ Menu::Items { tab, .. }) = self.pads.seats[i].menu else { return };
        let Some(slot) = menu.slot(self.pad_lists(name, tab)) else { return };
        let Some(stack) =
            self.pad_slot_stack(name, tab, slot).filter(|s| voxelcraft::content::bundle::is_bundle(s.item))
        else {
            return;
        };
        let limit = voxelcraft::content::bundle::shown_count(stack.bundle_contents().len());
        let current = self.pad_bundle_pick(name);
        let next = voxelcraft::content::bundle::next_selection(if down { -1.0 } else { 1.0 }, current, limit);
        self.pads.seats[i].bundle = next.map(|n| (slot, n));
    }

    /// One menu press. Returns whether the player left the game.
    pub(super) fn pad_nav(&mut self, name: &str, nav: Nav) -> bool {
        let left = self.with_player_level(name, |g| g.pad_nav_here(name, nav)).unwrap_or(false);
        self.apply_admin_outputs();
        self.flush_deferred_commands();
        left
    }

    fn pad_nav_here(&mut self, name: &str, nav: Nav) -> bool {
        let Some(i) = self.pads.seats.iter().position(|s| s.name == name) else { return false };
        if self.refresh_pad_palette(i) && matches!(nav, Nav::A | Nav::X | Nav::Y) {
            return false;
        }
        let Some(mut menu) = self.pads.seats[i].menu else { return false };
        let tab = match menu {
            Menu::Items { tab, .. } => tab,
            Menu::Screens => return self.pad_screen_nav(name, nav),
            Menu::Pause { .. }
            | Menu::Sign { .. }
            | Menu::Rename { .. }
            | Menu::Book { .. }
            | Menu::Death { .. }
            | Menu::Keys { .. } => Tab::Inventory,
        };
        // Moving off the bundle drops the pick (`onStopHovering`).
        if self.pad_bundle_pick(name).is_none() {
            self.pads.seats[i].bundle = None;
        }
        let action = menu.press(nav, self.pad_lists(name, tab));
        if matches!(nav, Nav::Up | Nav::Down | Nav::Left | Nav::Right) && self.pads.seats[i].drag.is_some() {
            self.pad_drag_over(i, name, menu.slot(self.pad_lists(name, tab)));
        }
        if action == Action::Leave {
            self.leave_pad(name);
            return true;
        }
        if let Action::Open(screen) = action {
            self.open_pad_screen(name, screen);
            return false;
        }
        // v1.0 R17: the death screen's buttons, once 20 client ticks have
        // run since it (or its confirmation) opened.
        if let (Action::Death(button), Menu::Death { opened, confirm, .. }) = (action, menu) {
            if !super::death::live_since(opened, self.client_ticks) {
                return false;
            }
            match button {
                // v1.2 Track 5 (PLY-03c): the screen stays up while the
                // respawn waits for the bed's ground, as Java's death screen
                // stays until the server's respawn arrives.
                super::pad_menu::DeathButton::Respawn => {
                    if self.respawn_pad(i) {
                        self.pads.seats[i].menu = None;
                    }
                }
                // Hardcore and the confirmation leave at once.
                super::pad_menu::DeathButton::TitleScreen if confirm || self.hardcore => {
                    self.leave_pad(name);
                    return true;
                }
                super::pad_menu::DeathButton::TitleScreen => {
                    self.pads.seats[i].menu = Some(Menu::Death { choice: 0, opened: self.client_ticks, confirm: true });
                }
            }
            return false;
        }
        if self.apply_menu(i, name, &mut menu, action) {
            self.pads.seats[i].menu = Some(menu);
        } else {
            self.pads.seats[i].menu = None;
            self.close_pad_menu(name);
        }
        false
    }

    /// The lines a controller player is writing on a sign.
    pub(super) fn pad_sign_text(&self, name: &str) -> Option<&[String; 4]> {
        self.pads.seats.iter().find(|s| s.name == name).map(|s| &s.sign_text)
    }

    /// A controller player's sign editor typed or erased a character on
    /// `line`, within the sign's width (`SignEditScreen`'s limit).
    pub(super) fn pad_sign_type(&mut self, seat: usize, line: usize, hanging: bool, typed: Option<char>) {
        let text = &mut self.pads.seats[seat].sign_text[line];
        match typed {
            Some(c) => {
                let mut longer = text.clone();
                longer.push(c);
                let max = if hanging { 60 } else { 90 };
                if voxelcraft::world::wood::entities::allowed(c)
                    && longer.chars().count() <= voxelcraft::world::wood::entities::MAX_LINE_CHARS
                    && voxelcraft::font::width(&longer) <= max
                {
                    *text = longer;
                }
            }
            None => {
                text.pop();
            }
        }
    }

    /// Done: the lines go to the sign through the shared session rule.
    pub(super) fn pad_sign_done(&mut self, seat: usize, name: &str, cell: IVec3, front: bool) {
        let lines = self.pads.seats[seat].sign_text.clone();
        if let Some(bot) = self.agents.players.get_mut(name)
            && let Err(e) = bot.agent.session.edit_sign(&mut self.world, cell, front, lines)
        {
            log::info!("{name}'s sign edit at {cell} not applied: {e}");
        }
    }

    /// The open screen for drawing, even between a permission change and
    /// the next controller tick.
    pub(super) fn pad_menu(&self, name: &str) -> Option<Menu> {
        let menu = self.pads.seats.iter().find(|s| s.name == name)?.menu?;
        Some(self.visible_pad_menu(name, menu))
    }

    /// Persist the visible tab even without input. A press aimed at the
    /// hidden tab must not pick a stack from the new one.
    fn refresh_pad_palette(&mut self, i: usize) -> bool {
        let seat = &self.pads.seats[i];
        let Some(menu) = seat.menu else { return false };
        let visible = self.visible_pad_menu(&seat.name, menu);
        if visible == menu {
            return false;
        }
        let seat = &mut self.pads.seats[i];
        seat.forget_menu();
        seat.menu = Some(visible);
        true
    }

    /// Hands, bed and messages of a controller player, for their view.
    pub(super) fn pad_view(&self, name: &str) -> Option<PadView> {
        let seat = self.pads.seats.iter().find(|s| s.name == name)?;
        let a = &seat.body.actions;
        let session = &self.agents.players.get(name)?.agent.session;
        Some(PadView {
            breaking: a.breaking,
            eating: (a.eat_timer / super::EAT_TIME) as f32,
            bow: session.draw_power(a.selected),
        })
    }

    /// Controller player `name`'s enchanting, anvil or smithing input slots.
    pub(super) fn pad_work(&self, name: &str) -> super::enchanting::WorkSlots {
        self.agents.players.get(name).map_or([None; 3], |b| b.agent.session.work)
    }

    /// Feed one gameplay tick of controller input to each seated player:
    /// movement to their agent, and button presses and held triggers to
    /// their own hands (`hands::Actor`). Runs before the agents tick.
    pub(super) fn drive_pads(&mut self, dt: f64) {
        for i in 0..self.pads.seats.len() {
            // Only the owning level consumes the presses, even when the
            // host's level runs first. Travellers have no input target.
            if !self.agents.players.get(&self.pads.seats[i].name).is_some_and(|b| b.active && !b.follows_host) {
                continue;
            }
            self.refresh_pad_palette(i);
            let tick = self.pads.seats[i].tick_input();
            let name = self.pads.seats[i].name.clone();
            // v1.2 Track 5 (PLY-03c): a respawn waiting for its bed's ground.
            if self.agents.players.get(&name).is_some_and(|b| b.screen_respawn) && self.respawn_pad(i) {
                self.pads.seats[i].menu = None;
            }
            let Some(bot) = self.agents.players.get_mut(&name) else { continue };
            let agent = &mut bot.agent;
            agent.hold(MoveInput::default(), false, false);
            if let Some(menu) = self.pads.seats[i].menu {
                agent.session.cancel_consumption();
                agent.session.cancel_mining();
                // Screens close on death, and containers when they're gone or out of reach.
                let tab_gone = |tab: Tab| {
                    agent.session.vitals.is_dead()
                        || !tab.container().still_valid(&agent.session, &self.world, &self.mobs.entities)
                };
                let gone = match menu {
                    Menu::Items { tab, .. } => tab_gone(tab),
                    Menu::Rename { pos, .. } => tab_gone(Tab::Anvil(pos)),
                    Menu::Sign { cell, front, .. } => {
                        !self.world.editing_sign(agent.session.id, cell, front)
                            || !agent.session.can_keep_editing_sign(cell)
                    }
                    Menu::Pause { .. } => false,
                    // v1.5 Track 5: the death screen takes their place.
                    Menu::Screens | Menu::Keys { .. } => agent.session.vitals.is_dead(),
                    Menu::Book { .. } => false,
                    // v1.0 R17: the death screen goes once they're alive.
                    Menu::Death { .. } => !agent.session.vitals.is_dead(),
                };
                // v1.0 second gap round R15: a book menu closes with its book.
                let gone = gone || self.pad_book_gone(i, menu);
                if gone {
                    self.pads.seats[i].menu = None;
                    self.close_pad_menu(&name);
                }
                continue;
            }
            if agent.session.vitals.is_dead() {
                // v1.0 R17: Java's death screen, which A answers once its
                // 20-tick delay has run (`pad_nav`).
                self.pads.seats[i].open(Menu::Death { choice: 0, opened: self.client_ticks, confirm: false });
                continue;
            }
            if agent.session.sleeping.is_some() {
                // Jumping gets up; being hurt wakes you (Agent::hurt).
                if tick.jumped {
                    agent.session.sleeping = None;
                }
                continue;
            }
            let mut presses = Vec::new();
            let spectates = agent.session.mode == super::GameMode::Spectator;
            for action in tick.actions {
                match action {
                    Press::Camera => bot.camera.cycle(),
                    Press::Next | Press::Previous if spectates => presses.push(action),
                    Press::Next => agent.selected = (agent.selected + 1) % 9,
                    Press::Previous => agent.selected = (agent.selected + 8) % 9,
                    other => presses.push(other),
                }
            }
            agent.hold(tick.input, false, false);
            // v1.0 Track 9: a controller seat is a local player too.
            agent.session.player.auto_jump = self.settings.auto_jump;
            agent.session.player.sprint_window = self.settings.sprint_window;
            let mut body = std::mem::take(&mut self.pads.seats[i].body);
            let fighter = super::lan::PlayerRef::Agent(name.clone());
            let mut requests = Vec::new();
            for press in presses {
                if spectates && self.pad_spectates(i, press) {
                    continue;
                }
                let done = match press {
                    Press::MineDown => {
                        let (slot, sprint, interact) = self.agent_attack_context(&name);
                        let hit = interact && self.attack_lan_player(&fighter, slot, sprint);
                        self.agent_hands(&name, &mut body, |h| h.attack_button(true, hit))
                    }
                    Press::MineUp => self.agent_hands(&name, &mut body, |h| h.attack_button(false, false)),
                    Press::UseDown => self.agent_hands(&name, &mut body, |h| h.use_button(true)),
                    Press::UseUp => self.agent_hands(&name, &mut body, |h| h.use_button(false)),
                    Press::SwapHands => self.agent_hands(&name, &mut body, |h| {
                        h.swap_hands();
                    }),
                    Press::DropOne | Press::DropStack => {
                        self.drop_agent_selected(&name, &mut body, press == Press::DropStack);
                        None
                    }
                    _ => None,
                };
                requests.extend(done.map(|(_, r)| r).unwrap_or_default());
            }
            let aiming = self.agent_aiming_at_target(&name, &body);
            if let Some((_, r)) = self.agent_hands(&name, &mut body, |h| h.act(true, dt, aiming)) {
                requests.extend(r);
            }
            // A spectator action or a clickable sign can teleport the
            // player in the middle of these presses.
            if !self.agents.players.contains_key(&name) {
                continue;
            }
            self.pads.seats[i].body = body;
            for request in requests {
                self.pad_request(i, request);
            }
        }
    }

    /// Opens what a controller player's hands requested, or shows their message.
    fn pad_request(&mut self, i: usize, request: super::hands::Request) {
        use super::hands::Request;
        use voxelcraft::session::interact::Used;
        let name = self.pads.seats[i].name.clone();
        match request {
            Request::Popup(text) | Request::Overlay(text) | Request::ActionBar(text) => self.pad_message(&name, text),
            Request::StopSprint => self.stop_sprint(&name),
            Request::Smash(smash) => {
                if let Some(id) = self.agents.players.get(&name).map(|b| b.id) {
                    self.smash_players(id, &smash);
                }
            }
            Request::Stab(reach) => {
                if let Some(id) = self.agents.players.get(&name).map(|b| b.id) {
                    self.stab_players(id, &reach);
                }
            }
            Request::Charge(reach) => self.charge_players(&super::lan::PlayerRef::Agent(name), &reach),
            Request::Sweep { target_box, strength, held } => {
                self.sweep_lan_players(&super::lan::PlayerRef::Agent(name), target_box, strength, held);
            }
            Request::Open(Used::OpenVehicle(id)) => self.pads.seats[i].open(Menu::items(Tab::Vehicle(id))),
            Request::Open(Used::OpenMerchant(id)) => {
                self.start_pad_trade(i, id);
            }
            Request::Open(Used::Screen { cell, .. } | Used::Bed { cell }) => self.pad_use_block(i, cell),
            // v1.1 Track 5: "… is locked!" over their own hotbar.
            Request::Open(Used::Locked { cell }) => {
                self.pad_message(&name, format!("{} is locked!", super::hud::locked_name(&self.world, cell)));
            }
            Request::Open(Used::EditSign { cell, front }) => {
                let Some((sign, entity)) = self.world.sign_at(cell) else { return };
                let seat = &mut self.pads.seats[i];
                // Lines wider than the sign (written by an agent, or before
                // the v0.18 font) stay whole; only typing is limited, as in
                // Java's editor.
                seat.sign_text = entity.side(front).lines.clone();
                seat.open(Menu::Sign { cell, front, hanging: sign.hanging(), line: 0, key: (0, 0), shift: false });
            }
            Request::Open(Used::Utility {
                effect: voxelcraft::world::utilities::interact::Effect::EnderChest,
                cell,
            }) => {
                self.pads.seats[i].open(Menu::items(Tab::EnderChest(cell)));
            }
            Request::Open(Used::Utility {
                effect: voxelcraft::world::utilities::interact::Effect::AnchorSpawn,
                ..
            }) => self.tell_spawn_set(&super::lan::PlayerRef::Agent(name)),
            // v1.0 second gap round R15 (AUT-04c): lecterns and books.
            Request::Open(Used::Lectern { cell }) => self.pad_open_lectern(i, cell),
            Request::Open(Used::OpenBook { slot }) => self.pad_open_book(i, slot),
            Request::Open(Used::EditJigsaw { cell }) => self.open_pad_jigsaw(&name, cell),
            // v1.6 Track 6: Java's command block edit screen in their view.
            Request::Open(Used::EditCommandBlock { cell }) => {
                self.open_pad_command_edit(&name, super::command_block_edit::Edited::Block(cell));
            }
            Request::Open(Used::EditStructureBlock { cell }) => self.open_pad_structure(&name, cell),
            Request::Open(Used::Placed(voxelcraft::session::placement::Outcome::Placed { cell, block, .. }))
                if block.is_structure_block() =>
            {
                self.world.structure_author(cell, &name);
            }
            Request::Open(Used::EditCommandCart(id)) => {
                self.open_pad_command_edit(&name, super::command_block_edit::Edited::Cart(id));
            }
            Request::Open(_) => {}
            Request::MagicDamage(amount) => {
                if let Some(bot) = self.agents.players.get_mut(&name) {
                    bot.agent.hurt_magic(amount, &mut self.mobs.entities);
                }
            }
        }
    }

    /// Java's `setSprinting(false)` for the controller or agent `name`: clears a
    /// controller's sprint latch and the agent's held sprint input.
    pub(super) fn stop_sprint(&mut self, name: &str) {
        if let Some(seat) = self.pads.seats.iter_mut().find(|s| s.name == name) {
            seat.sprinting = false;
        }
        if let Some(bot) = self.agents.players.get_mut(name) {
            bot.agent.stop_sprint();
        }
    }

    /// Runs `f` on agent `name`'s own hands (session, hand animation and
    /// `body`), returning its result and what it requested.
    pub(super) fn agent_hands<R>(
        &mut self,
        name: &str,
        body: &mut Body,
        f: impl FnOnce(&mut super::hands::Actor) -> R,
    ) -> Option<(R, Vec<super::hands::Request>)> {
        let bot = self.agents.players.get(name)?;
        let session = &bot.agent.session;
        // The pad or LAN packet can change sneak and click together,
        // before the next movement tick has set the player's pose.
        let stick = session.holds_debug_stick(bot.agent.selected);
        let operator = self.connected_level(name, bot.lan_guest) >= voxelcraft::agent::PermissionLevel::Gamemasters;
        let sneaking = if stick { bot.agent.movement_input().descend } else { session.player.sneaking };
        let sprinting = session.player.sprinting;
        let id = bot.id;
        // v1.11 Track 0: a dedicated server's absent host is in nobody's way.
        // v1.12 Track 1: nor is a host in another level.
        let host = self.host_present().then_some(self.session.player.pos);
        let others: Vec<glam::DVec3> = host
            .into_iter()
            .chain(self.agents.players.values().filter(|b| b.active && b.id != id).map(|b| b.agent.session.player.pos))
            .collect();
        body.actions.select(bot.agent.selected);
        // v1.11 Track 2: a dedicated server's spawn protection.
        let protected_spawn = self.spawn_protection_for_connection(name, !bot.lan_guest && !self.pads.seated(name));
        let cover = self.interaction_cover(session, bot.agent.selected);
        let bot = self.agents.players.get_mut(name)?;
        bot.agent.session.operator = operator;
        bot.agent.session.protected_spawn = protected_spawn;
        let (result, requests) = self.mobs.entities.with_interaction_cover(cover, |entities| {
            let mut actor = super::hands::Actor {
                session: &mut bot.agent.session,
                body: &mut *body,
                hand: &mut bot.hand,
                world: &mut self.world,
                entities,
                audio: &mut self.audio,
                gamerules: &self.gamerules,
                sneaking,
                sprinting,
                others: &others,
                requests: Vec::new(),
            };
            let result = f(&mut actor);
            (result, actor.requests)
        });
        bot.agent.selected = body.actions.selected;
        bot.agent.creative = bot.agent.session.mode.is_creative();
        if bot.agent.session.has_sign_click() {
            let defer = bot.lan_guest;
            self.run_sign_click(Some(name), defer);
        }
        for request in &requests {
            if let super::hands::Request::Open(used) = request {
                self.resolve_book_use(Some(name), *used);
            }
        }
        Some((result, requests))
    }

    /// Runs `f` on agent `name`'s open screen: their session with the given
    /// container and crafting grid. Returns its result and requests.
    /// v0.18 Track 5: recipes a controller player's open recipe book lists
    /// lose their highlight, as the book shows them (`RecipeButton.init`).
    pub(super) fn pad_recipe_books_seen(&mut self) {
        let names: Vec<String> = self
            .pads
            .seats
            .iter()
            .filter(|s| matches!(s.menu, Some(Menu::Items { tab: Tab::Crafting, .. })))
            .map(|s| s.name.clone())
            .collect();
        for name in names {
            self.with_player_level(&name, |g| {
                let bot = g.agents.players.get_mut(&name).unwrap();
                if bot.agent.session.recipe_book.highlighted_count() > 0 {
                    for (id, ..) in bot.agent.book_entries(&g.world) {
                        bot.agent.session.recipe_book.mark_seen(id);
                    }
                }
            });
        }
    }

    pub(super) fn agent_screen<R>(
        &mut self,
        name: &str,
        container: &mut Container,
        f: impl FnOnce(&mut super::screen::Screen) -> R,
    ) -> Option<(R, Vec<super::screen::Request>)> {
        let bot = self.agents.players.get_mut(name)?;
        if !bot.agent.session.mode.can_interact() {
            return None;
        }
        let mut screen = super::screen::Screen {
            session: &mut bot.agent.session,
            container,
            craft: &mut bot.agent.grid,
            world: &mut self.world,
            entities: &mut self.mobs.entities,
            audio: &mut self.audio,
            requests: Vec::new(),
            limited_crafting: self.gamerules.bool("limited_crafting"),
        };
        let result = f(&mut screen);
        // v1.1 Track 5 (BLD-02a): a hand edit ends the book's recipe hint.
        screen.craft.forget_stale_hint();
        let requests = std::mem::take(&mut screen.requests);
        Some((result, requests))
    }

    /// v1.0 final track F1: a second A on the same slot within Java's
    /// 250 ms with a stack held collects matching items (`PICKUP_ALL`); a
    /// second Y moves every matching stack of that section (the shift
    /// double-click). Returns whether the press was a double click.
    pub(super) fn pad_double_click(
        &mut self,
        seat: usize,
        name: &str,
        container: Container,
        slot: super::hud::SlotRef,
        quick: bool,
    ) -> bool {
        let now = Instant::now();
        let last = self.pads.seats[seat].last_click.replace((slot, quick, now));
        let double = last.is_some_and(|(s, q, t)| s == slot && q == quick && now - t < Duration::from_millis(250));
        let held = self.agents.players.get(name).and_then(|b| b.agent.session.inventory.cursor);
        let mut container = container;
        if double && super::clicks::real_slot(slot) && (quick || held.is_some()) {
            self.pads.seats[seat].last_click = None;
            let last_quick = self.pads.seats[seat].last_quick;
            self.agent_screen(name, &mut container, |s| {
                if quick {
                    if let Some(last) = last_quick {
                        s.move_all(slot, last);
                    }
                } else {
                    s.pickup_all(slot, false);
                }
            });
            self.pads.seats[seat].body.container = container;
            return true;
        }
        if quick {
            self.pads.seats[seat].last_quick =
                self.agent_screen(name, &mut container, |s| s.stack_at(slot)).and_then(|(s, _)| s);
        }
        false
    }

    /// v1.0 final track F1: A (left drag, `Drag::Even`) or X (right drag,
    /// one each) pressed with a stack held over a slot starts a drag; the
    /// click waits for the release, as the mouse's does. Returns whether a
    /// drag started.
    pub(super) fn pad_begin_drag(
        &mut self,
        seat: usize,
        name: &str,
        container: Container,
        slot: super::hud::SlotRef,
        right: bool,
    ) -> bool {
        let held = self.agents.players.get(name).and_then(|b| b.agent.session.inventory.cursor);
        if held.is_none() || !super::clicks::real_slot(slot) {
            return false;
        }
        let kind = if right { crate::inventory::clicks::Drag::One } else { crate::inventory::clicks::Drag::Even };
        self.pads.seats[seat].drag = Some(PadDrag { kind, container, slots: vec![slot] });
        true
    }

    /// v1.0 second gap round R5: a slot key ([`SlotKey`]) over the slot
    /// under a controller player's cursor, through the same screen
    /// transactions as the keyboard's Q, F, number keys and middle button.
    pub(super) fn pad_slot_key(&mut self, name: &str, key: SlotKey) {
        self.with_player_level(name, |g| g.pad_slot_key_here(name, key));
    }

    fn pad_slot_key_here(&mut self, name: &str, key: SlotKey) {
        let Some(seat) = self.pads.seats.iter().position(|s| s.name == name) else { return };
        if self.refresh_pad_palette(seat) {
            return;
        }
        let Some(menu @ Menu::Items { tab, .. }) = self.pads.seats[seat].menu else { return };
        let Some(cursor) = menu.slot(self.pad_lists(name, tab)) else { return };
        let Some(slot) = self.pad_slot_ref(name, tab, cursor) else { return };
        let Some(bot) = self.agents.players.get(name) else { return };
        let (held, selected) = (bot.agent.session.inventory.cursor, bot.agent.selected);
        let creative = bot.agent.session.mode.is_creative();
        let mut container = tab.container();
        match key {
            SlotKey::Throw { whole } => {
                self.agent_screen(name, &mut container, |s| s.throw_slot(slot, whole));
            }
            SlotKey::SwapOffhand => {
                self.agent_screen(name, &mut container, |s| s.swap_slot(slot, None));
            }
            SlotKey::SwapHotbar => {
                self.agent_screen(name, &mut container, |s| s.swap_slot(slot, Some(selected)));
            }
            // `CLONE` (`hasInfiniteMaterials`): a full stack onto an empty
            // cursor; with a stack held, the middle button's fill drag.
            SlotKey::Clone if !creative => return,
            SlotKey::Clone if held.is_some() => {
                if super::clicks::real_slot(slot) {
                    let kind = crate::inventory::clicks::Drag::Clone;
                    self.pads.seats[seat].drag = Some(PadDrag { kind, container, slots: vec![slot] });
                }
                return;
            }
            // v1.13 Track 4: a button reports it.
            SlotKey::Clone if matches!(container, Container::Mod(_)) => {
                self.agent_screen(name, &mut container, |s| s.clone_slot(slot));
            }
            SlotKey::Clone => {
                let stack = self.pad_slot_stack(name, tab, cursor);
                if let Some(bot) = self.agents.players.get_mut(name) {
                    voxelcraft::creative::clone(&mut bot.agent.session.inventory.cursor, stack);
                }
            }
        }
        self.pads.seats[seat].body.container = container;
        self.audio.ui_click();
    }

    /// The cursor moved onto `slot` during a drag: it joins if it can.
    fn pad_drag_over(&mut self, seat: usize, name: &str, slot: Option<super::pad_menu::Slot>) {
        let Some(super::pad_menu::Slot::Ref(slot)) = slot else { return };
        let Some(drag) = self.pads.seats[seat].drag.clone() else { return };
        if drag.slots.contains(&slot) || !super::clicks::real_slot(slot) {
            return;
        }
        let mut container = drag.container;
        let taken = drag.slots.len();
        let ok = self
            .agent_screen(name, &mut container, |s| s.drag_accepts(slot, drag.kind, taken))
            .is_some_and(|(ok, _)| ok);
        if ok && let Some(d) = &mut self.pads.seats[seat].drag {
            d.slots.push(slot);
        }
    }

    /// The drag's button came up: one slot is an ordinary click, more share
    /// the held stack out (`QUICK_CRAFT`).
    fn pad_drag_end(&mut self, name: &str) {
        self.with_player_level(name, |g| g.pad_drag_end_here(name));
    }

    fn pad_drag_end_here(&mut self, name: &str) {
        let Some(seat) = self.pads.seats.iter().position(|s| s.name == name) else { return };
        let Some(drag) = self.pads.seats[seat].drag.take() else { return };
        if self.pads.seats[seat].menu.is_none() {
            return;
        }
        let right = drag.kind == crate::inventory::clicks::Drag::One;
        if let [only] = drag.slots[..] {
            self.pad_click(seat, name, drag.container, only, false, right);
        } else {
            let mut container = drag.container;
            self.agent_screen(name, &mut container, |s| s.drag(&drag.slots, drag.kind));
            self.pads.seats[seat].body.container = container;
        }
        self.audio.ui_click();
    }

    /// A controller player's click (or quick move) on a slot of `container`.
    pub(super) fn pad_click(
        &mut self,
        seat: usize,
        name: &str,
        container: Container,
        slot: super::hud::SlotRef,
        quick: bool,
        right: bool,
    ) {
        // Controller crafting uses recipe slots, so their screens have no grid of their own.
        let mut container = container;
        // v1.0 gap track 6b: the bundle pick under the cursor goes with the
        // click, as the desktop's wheel pick does; anything but putting a
        // stack in clears it.
        let selected = self.pad_bundle_pick(name);
        let done = self.agent_screen(name, &mut container, |s| {
            if quick {
                s.quick_move_with(slot, right);
                None
            } else {
                s.click_slot_selected(slot, right, selected)
            }
        });
        if !done.as_ref().and_then(|(click, _)| *click).is_some_and(voxelcraft::content::bundle::Click::keeps_selection)
        {
            self.pads.seats[seat].bundle = None;
        }
        self.pads.seats[seat].body.container = container;
        for request in done.map(|(_, r)| r).unwrap_or_default() {
            match request {
                super::screen::Request::Close => {
                    self.pads.seats[seat].menu = None;
                    self.close_pad_menu(name);
                }
            }
        }
    }

    /// Selected slot, sprint state and whether agent `name` may attack now.
    pub(super) fn agent_attack_context(&self, name: &str) -> (usize, bool, bool) {
        let Some(bot) = self.agents.players.get(name) else { return (0, false, false) };
        let s = &bot.agent.session;
        let sprint = s.player.sprinting;
        (bot.agent.selected, sprint, s.mode.can_interact())
    }

    /// Whether a mob, fight part or player is under agent `name`'s crosshair,
    /// which suppresses mining (the click-started-as-attack flag is in `body`).
    pub(super) fn agent_aiming_at_target(&self, name: &str, body: &Body) -> bool {
        let Some(bot) = self.agents.players.get(name) else { return false };
        let s = &bot.agent.session;
        body.attack_held
            || s.mob_target_with(&self.world, &self.mobs.entities, bot.agent.selected).is_some()
            || {
                let (eye, dir) = (s.player.eye(), s.player.forward().as_dvec3());
                let block = s.block_target_with(&self.world, bot.agent.selected).and_then(|(b, _)| {
                    crate::physics::ray_aabb(eye, dir, b.as_dvec3(), b.as_dvec3() + glam::DVec3::ONE)
                });
                let reach = block.map_or(s.entity_reach(), |d| d.min(s.entity_reach()));
                self.mobs.entities.fight_raycast(eye, dir, reach).is_some()
            }
            || self.lan_player_target(&super::lan::PlayerRef::Agent(name.to_string())).is_some()
    }

    /// Drops one item or the whole selected stack for agent `name`.
    pub(super) fn drop_agent_selected(&mut self, name: &str, body: &mut Body, whole_stack: bool) {
        let Some(bot) = self.agents.players.get_mut(name) else { return };
        let slot = bot.agent.selected;
        let s = &mut bot.agent.session;
        // `Minecraft.handleKeybinds`: a spectator drops nothing.
        if !s.mode.can_interact() {
            return;
        }
        let Some(stack) = s.inventory.slots[slot] else { return };
        let count = if whole_stack { stack.count } else { 1 };
        if s.refuses_drop(Stack { count, ..stack }) {
            return;
        }
        s.inventory.slots[slot] = (stack.count > count).then_some(Stack { count: stack.count - count, ..stack });
        body.actions.reset();
        s.cancel_mining();
        s.cancel_consumption();
        voxelcraft::session::storage::toss(s, &mut self.mobs.entities, Stack { count, ..stack });
    }

    /// LT on a container or bed: the controller player's own screen opens,
    /// or they lie down.
    fn pad_use_block(&mut self, i: usize, pos: IVec3) {
        let Some(block) = self.world.get_block(pos) else { return };
        let seat = &mut self.pads.seats[i];
        if block == Block::CRAFTING_TABLE {
            seat.open(Menu::items(Tab::Crafting));
        } else if crate::world::chest::is_chest(block) {
            seat.open(Menu::items(Tab::Chest(pos)));
        } else if crate::world::furnace::is_furnace(block) {
            seat.open(Menu::items(Tab::Furnace(pos)));
        } else if block.is_brewing_stand() {
            seat.open(Menu::items(Tab::Brewing(pos)));
        } else if block == Block::ENCHANTING_TABLE {
            seat.open(Menu::items(Tab::Enchanting(pos)));
        } else if block.is_anvil() {
            seat.open(Menu::items(Tab::Anvil(pos)));
        } else if block.base() == Block::GRINDSTONE {
            seat.open(Menu::items(Tab::Grindstone(pos)));
        } else if block == Block::SMITHING_TABLE {
            seat.open(Menu::items(Tab::Smithing(pos)));
        } else if block.base() == Block::STONECUTTER {
            seat.open(Menu::items(Tab::Stonecutter(pos)));
        } else if block.base() == Block::LOOM {
            seat.open(Menu::items(Tab::Loom(pos)));
        } else if block.base() == Block::CARTOGRAPHY_TABLE {
            seat.open(Menu::items(Tab::Cartography(pos)));
        } else if block == crate::world::beacon::BEACON {
            seat.open(Menu::items(Tab::Beacon(pos)));
            let name = seat.name.clone();
            if let Some(bot) = self.agents.players.get_mut(&name) {
                super::beacon::init_choice(&mut bot.agent.session, &self.world, pos);
            }
        } else if block.is_bed() || super::bed::is_straw(Some(block)) {
            self.pad_sleep(i, pos);
        }
    }

    /// Lies controller player `i` down in the bed at `pos`, if the rules
    /// everyone shares allow it ([`Game::agent_use_bed`]).
    fn pad_sleep(&mut self, i: usize, pos: IVec3) {
        let name = self.pads.seats[i].name.clone();
        let (slept, message) = self.agent_use_bed(&name, pos);
        let seat = &mut self.pads.seats[i];
        if slept {
            seat.body.let_go();
        }
        if let Some(message) = message {
            self.pad_message(&name, message);
        }
    }

    /// Whether this profile's controller is unplugged: it can't reach a
    /// bed (or leave), so it doesn't hold up the night.
    pub(super) fn unplugged(&self, name: &str) -> bool {
        self.pads.seats.iter().any(|s| s.name == name && s.id.is_none())
    }

    /// A: back to life at their bed (if it's still there) or the world spawn,
    /// through [`Game::respawn_from_screen`]; Spectate World in Hardcore.
    /// Returns whether they're back: a respawn waiting for the bed's ground
    /// is asked again each tick (`drive_pads`).
    fn respawn_pad(&mut self, i: usize) -> bool {
        let name = self.pads.seats[i].name.clone();
        let Some(missing) = self.respawn_from_screen(&name) else { return false };
        if missing {
            self.pad_message(&name, super::dimension::NO_RESPAWN_BLOCK.into());
        }
        let seat = &mut self.pads.seats[i];
        seat.sneaking = false;
        seat.body = Body::default();
        true
    }
}

#[cfg(test)]
mod beside_tests;
#[cfg(test)]
mod seat_tests;
#[cfg(test)]
mod tests {
    use super::*;

    fn seat() -> Seat {
        Seat::new("Player2".into(), [0; 16], None)
    }

    #[test]
    fn leaving_a_controller_and_then_the_cli_preserves_one_profile_and_ride() {
        use crate::entity::minecart::CartKind;
        use crate::inventory::Stack;
        use crate::item::Item;
        use std::io::{BufReader, Write};
        use std::net::TcpStream;
        use std::time::{Duration, Instant};
        use voxelcraft::control::{Host, VERSION, read_response};
        let (mut game, dir) = crate::app::server::tests::open_test_server("departure-controller");
        game.server = None;
        let name = game.join_pad(None).unwrap();
        let bot = game.agents.players.get_mut(&name).unwrap();
        let id = bot.id;
        let cart = game.mobs.entities.spawn_cart(CartKind::Rideable, bot.agent.session.player.pos);
        game.mobs.entities.cart_mut(cart).unwrap().rider = Some(id);
        bot.agent.session.player.vehicle = Some(cart);
        bot.agent.session.inventory.cursor = Some(Stack::new(Item::COAL, 5));
        bot.agent.session.work[0] = Some(Stack::new(Item::IRON_INGOT, 3));
        let host = Host::bind("127.0.0.1:0".parse().unwrap(), None).unwrap();
        let mut stream = BufReader::new(TcpStream::connect(host.address).unwrap());
        stream.get_ref().set_read_timeout(Some(Duration::from_secs(10))).unwrap();
        game.agents.host = Some(host);
        let mut request = |game: &mut Game, command: &str| {
            let line = serde_json::json!({"player":name,"version":VERSION,"command":command});
            writeln!(stream.get_mut(), "{line}").unwrap();
            let deadline = Instant::now() + Duration::from_secs(10);
            while game.agents.host.as_ref().unwrap().requests.is_empty() {
                assert!(Instant::now() < deadline, "CLI request arrived");
                std::thread::sleep(Duration::from_millis(2));
            }
            game.poll_agents();
            let reply = read_response(&mut stream).unwrap().unwrap();
            serde_json::from_str::<serde_json::Value>(&reply).unwrap()["ok"].as_bool().unwrap()
        };
        assert!(!request(&mut game, "leave"), "the controller still owns the profile");
        assert_eq!(game.mobs.entities.claim_rider(id), Some(cart));
        game.leave_pad(&name);
        assert!(game.mobs.entities.cart(cart).is_none());
        for n in 0..8 {
            let other = format!("Other{n}");
            game.agents.insert(other.clone(), Agent::new(game.session.player.pos));
            game.agents.players.get_mut(&other).unwrap().active = true;
        }
        assert!(!request(&mut game, "players"), "no room for another CLI player");
        assert!(game.mobs.entities.cart(cart).is_none(), "a refused login keeps the ride parked");
        game.agents.players.retain(|n, _| n == &name);
        assert!(request(&mut game, "players"));
        assert_eq!(game.agents.players[&name].agent.session.player.vehicle, Some(cart));
        assert!(request(&mut game, "leave"));
        assert!(game.mobs.entities.cart(cart).is_none());
        assert_eq!(game.join_pad(None).unwrap(), name);
        let s = &game.agents.players[&name].agent.session;
        assert_eq!((s.id, s.player.vehicle), (id, Some(cart)));
        assert_eq!(game.mobs.entities.minecarts.len(), 1);
        assert!(s.inventory.cursor.is_none() && s.work.iter().all(Option::is_none));
        let count = |item| {
            s.inventory.slots.iter().flatten().filter(|s| s.item == item).map(|s| u16::from(s.count)).sum::<u16>()
        };
        assert_eq!((count(Item::COAL), count(Item::IRON_INGOT)), (5, 3));
        drop(game);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn deadzone_ignores_drift_and_reaches_full_tilt() {
        assert_eq!(deadzone(Vec2::new(0.1, -0.1)), Vec2::ZERO);
        assert!((deadzone(Vec2::new(0.0, 1.0)).y - 1.0).abs() < 1e-6);
        // Just past the edge starts near zero instead of jumping to 0.15.
        assert!(deadzone(Vec2::new(0.16, 0.0)).x < 0.02);
        // Diagonals beyond the unit circle are clamped.
        assert!(deadzone(Vec2::new(1.0, 1.0)).length() <= 1.0 + 1e-6);
    }

    /// A stick held still keeps its player from counting as away, and one
    /// that drifts doesn't.
    #[test]
    fn a_held_stick_is_input_and_drift_is_not() {
        assert!(!Held { look: Vec2::new(0.1, -0.1), ..Default::default() }.any());
        assert!(Held { look: Vec2::new(0.0, 1.0), ..Default::default() }.any());
        assert!(Held { walk: deadzone(Vec2::new(1.0, 0.0)), ..Default::default() }.any());
        assert!(Held { jump: true, ..Default::default() }.any());
    }

    #[test]
    fn look_is_finer_near_the_centre() {
        let half = look_delta(Vec2::new(0.5, 0.0), 1.0, 1.0).x;
        let full = look_delta(Vec2::new(1.0, 0.0), 1.0, 1.0).x;
        assert!((full - LOOK_RATE).abs() < 1e-5);
        assert!(half < full / 4.0, "{half} vs {full}");
    }

    #[test]
    fn sprint_lasts_until_forward_is_released_and_sneak_toggles() {
        let mut s = seat();
        s.held.walk = Vec2::new(0.0, 1.0);
        s.presses.extend([Press::Sprint, Press::Sneak]);
        let t = s.tick_input();
        assert!(t.input.sprint && t.input.descend);
        assert!(s.tick_input().input.sprint);
        s.held.walk = Vec2::ZERO;
        assert!(!s.tick_input().input.sprint);
        s.held.walk = Vec2::new(0.0, 1.0);
        assert!(!s.tick_input().input.sprint, "sprint needs a new click");
        s.presses.push(Press::Sneak);
        assert!(!s.tick_input().input.descend);
    }

    #[test]
    fn triggers_press_and_release_once_and_not_after_a_screen() {
        let mut s = seat();
        let hold = (false, false);
        s.trigger_edges(true, false, true, hold, false);
        s.trigger_edges(true, true, true, hold, false);
        s.trigger_edges(false, true, true, hold, false);
        assert_eq!(s.tick_input().actions, vec![Press::MineDown, Press::UseDown, Press::MineUp]);
        // LT released and pressed again behind a screen: nothing on return.
        s.trigger_edges(false, false, false, hold, false);
        s.trigger_edges(false, true, false, hold, false);
        s.trigger_edges(false, true, true, hold, false);
        assert!(s.tick_input().actions.is_empty());
    }

    /// v1.0 Track 9: with Attack and Use in Toggle mode, a pull flips the
    /// trigger's held state and a release does nothing; a screen lets go.
    #[test]
    fn toggled_triggers_flip_on_each_pull() {
        let mut s = seat();
        let toggle = (true, true);
        s.trigger_edges(true, false, true, toggle, false);
        s.trigger_edges(false, false, true, toggle, false);
        assert_eq!(s.tick_input().actions, vec![Press::MineDown], "held after the release");
        s.trigger_edges(true, false, true, toggle, false);
        assert_eq!(s.tick_input().actions, vec![Press::MineDown, Press::MineUp], "a click, then off");
        s.trigger_edges(false, true, true, toggle, false);
        s.trigger_edges(false, false, true, toggle, true);
        s.trigger_edges(false, true, true, toggle, true);
        assert_eq!(s.tick_input().actions, vec![Press::UseDown, Press::UseUp], "a drawn bow is released");
        s.trigger_edges(false, false, true, toggle, false);
        s.trigger_edges(false, true, true, toggle, false);
        s.open(Menu::Pause { choice: 0 });
        assert_eq!(s.toggled, (false, false));
    }

    #[test]
    fn a_disconnected_controller_releases_its_toggles_without_a_menu() {
        let mut s = seat();
        for attack in [false, true] {
            s.trigger_edges(attack, !attack, true, (true, true), false);
            s.trigger_edges(false, false, true, (true, true), false);
            assert_ne!(s.toggled, (false, false));
            s.release_controls();
            assert!(s.tick_input().actions.is_empty());
            assert_eq!(s.toggled, (false, false));
        }
    }

    #[test]
    fn controller_profiles_survive_saving() {
        let mut pads = Pads::default();
        let uuid = [0xab; 16];
        pads.assigned.insert(uuid, "Player3".into());
        let mut restored = Pads::default();
        restored.restore(&pads.serialize());
        assert_eq!(restored.assigned.get(&uuid).map(String::as_str), Some("Player3"));
        // Garbage is skipped rather than failing the load.
        restored.restore("zz=Player2;abcd=Player5;=;");
        assert_eq!(restored.assigned.len(), 1);
    }

    #[test]
    fn start_and_the_face_buttons_skip_the_credits() {
        assert!(skips_credits(Button::Start) && skips_credits(Button::South) && skips_credits(Button::East));
        assert!(!skips_credits(Button::LeftTrigger) && !skips_credits(Button::DPadUp));
    }

    #[test]
    fn stick_menu_moves_once_then_repeats() {
        let mut s = seat();
        let t = Instant::now();
        let right = Vec2::new(0.9, 0.1);
        assert_eq!(s.stick_nav(right, t), Some(Nav::Right));
        assert_eq!(s.stick_nav(right, t + Duration::from_millis(200)), None);
        assert_eq!(s.stick_nav(right, t + NAV_DELAY), Some(Nav::Right));
        assert_eq!(s.stick_nav(right, t + NAV_DELAY + Duration::from_millis(50)), None);
        assert_eq!(s.stick_nav(right, t + NAV_DELAY + NAV_REPEAT), Some(Nav::Right));
        assert_eq!(s.stick_nav(Vec2::ZERO, t + NAV_DELAY * 2), None);
        assert_eq!(s.stick_nav(Vec2::new(0.0, -0.8), t + NAV_DELAY * 2), Some(Nav::Down));
    }

    #[test]
    fn the_right_stick_picks_bundle_stacks_once_then_repeats() {
        // v1.0 gap track 6b: down (negative y) picks the next stack.
        let mut s = seat();
        let t = Instant::now();
        assert_eq!(s.stick_pick(-0.9, t), Some(true));
        assert_eq!(s.stick_pick(-0.9, t + Duration::from_millis(100)), None);
        assert_eq!(s.stick_pick(-0.9, t + NAV_DELAY), Some(true));
        assert_eq!(s.stick_pick(0.1, t + NAV_DELAY), None);
        assert_eq!(s.stick_pick(0.8, t + NAV_DELAY), Some(false));
    }
}
