//! v1.8 Track 3: a resource pack's item definitions (`items/<id>.json`),
//! as Java 26.3's `ItemModelResolver` reads them for the stack, the place
//! it is drawn and whoever holds it.
//!
//! A definition is a tree (`ItemModel.Unbaked`): `model` leaves with their
//! `tints`, `condition`, `select` and `range_dispatch` over the item
//! properties ([`Cond`], [`Sel`], [`Num`]), `composite` (every model, as
//! layers), `empty` and a `transformation` on any of them. [`Items::shown`]
//! walks it for a stack in a [`View`] (the `ItemDisplayContext` and the
//! holder, set by each renderer with [`enter`]) against the [`Scene`] the
//! app keeps current (time, the local player's hands and what they use),
//! and gives the game's renderers one of four answers ([`Shown`]): the
//! game's own model, nothing, a flat sprite with its tint, or a mesh.

use std::cell::Cell;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, RwLock};

use glam::{Mat4, Quat, Vec3};
use serde_json::Value;

use super::{DisplayTransform, Files, LayerTint, Layers, MISSING, Resolved, Resolver, Rotation, bake, full_id};
use crate::content::item_display::{Display, Transform};
use crate::content::item_models::Mesh;
use crate::inventory::Stack;
use crate::item::{Dial, Item};
use crate::world::colour_blocks::banner::Quad;
use crate::world::terrain::Dimension;

// --------------------------------------------------------------------------
// Where a stack is drawn

/// `ItemDisplayContext`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum DisplayContext {
    None,
    ThirdPersonLeftHand,
    ThirdPersonRightHand,
    FirstPersonLeftHand,
    FirstPersonRightHand,
    Head,
    Gui,
    Ground,
    Fixed,
    OnShelf,
}

impl DisplayContext {
    pub const ALL: [DisplayContext; 10] = [
        DisplayContext::None,
        DisplayContext::ThirdPersonLeftHand,
        DisplayContext::ThirdPersonRightHand,
        DisplayContext::FirstPersonLeftHand,
        DisplayContext::FirstPersonRightHand,
        DisplayContext::Head,
        DisplayContext::Gui,
        DisplayContext::Ground,
        DisplayContext::Fixed,
        DisplayContext::OnShelf,
    ];

    /// Java's serialized name.
    pub const fn name(self) -> &'static str {
        match self {
            DisplayContext::None => "none",
            DisplayContext::ThirdPersonLeftHand => "thirdperson_lefthand",
            DisplayContext::ThirdPersonRightHand => "thirdperson_righthand",
            DisplayContext::FirstPersonLeftHand => "firstperson_lefthand",
            DisplayContext::FirstPersonRightHand => "firstperson_righthand",
            DisplayContext::Head => "head",
            DisplayContext::Gui => "gui",
            DisplayContext::Ground => "ground",
            DisplayContext::Fixed => "fixed",
            DisplayContext::OnShelf => "on_shelf",
        }
    }

    /// `ItemDisplayContext.leftHand`.
    pub const fn left_hand(self) -> bool {
        matches!(self, DisplayContext::ThirdPersonLeftHand | DisplayContext::FirstPersonLeftHand)
    }

    /// The hand context of the game's [`crate::content::item_display::Context`].
    pub const fn hand(first_person: bool, left: bool) -> DisplayContext {
        match (first_person, left) {
            (true, false) => DisplayContext::FirstPersonRightHand,
            (true, true) => DisplayContext::FirstPersonLeftHand,
            (false, false) => DisplayContext::ThirdPersonRightHand,
            (false, true) => DisplayContext::ThirdPersonLeftHand,
        }
    }
}

/// Who holds the stack (`ItemOwner`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Holder {
    /// Nobody (`owner == null`).
    None,
    /// Something that isn't alive: an item entity, an item frame, a shelf.
    Thing,
    /// The local player (`LocalPlayer`): what they select, carry and use
    /// comes from the [`Scene`].
    Player,
    /// Another living entity: [`View::using`] and [`View::left_handed`].
    Living,
}

/// Where and for whom a stack is drawn.
#[derive(Clone, Copy, Debug)]
pub struct View {
    pub context: DisplayContext,
    pub holder: Holder,
    /// The holder's position, facing and last death, when it isn't the
    /// local player's ([`Scene::dial`]).
    pub dial: Option<Dial>,
    /// A [`Holder::Living`] using this stack: ticks used and ticks left.
    pub using: Option<(u32, u32)>,
    /// A [`Holder::Living`] whose main arm is the left.
    pub left_handed: bool,
    /// The holder's entity type (`context_entity_type`), without namespace.
    pub entity: Option<&'static str>,
}

impl View {
    /// A slot: `GuiGraphics` draws with the local player as owner.
    pub const GUI: View = View::new(DisplayContext::Gui, Holder::Player);

    pub const fn new(context: DisplayContext, holder: Holder) -> View {
        View { context, holder, dial: None, using: None, left_handed: false, entity: None }
    }

    /// The same view from `dial`'s place.
    pub const fn at(mut self, dial: Dial) -> View {
        self.dial = Some(dial);
        self
    }

    /// The same view held by an entity of type `entity`.
    pub const fn of(mut self, entity: &'static str) -> View {
        self.entity = Some(entity);
        self
    }
}

thread_local! {
    static VIEW: Cell<View> = const { Cell::new(View::GUI) };
}

/// Restores the view it replaced when dropped.
pub struct ViewGuard(View);

impl Drop for ViewGuard {
    fn drop(&mut self) {
        VIEW.with(|v| v.set(self.0));
    }
}

/// Draws stacks in `view` on this thread until the guard drops (a slot,
/// [`View::GUI`], otherwise).
#[must_use]
pub fn enter(view: View) -> ViewGuard {
    ViewGuard(VIEW.with(|v| v.replace(view)))
}

/// The view stacks are drawn in on this thread.
pub fn view() -> View {
    VIEW.with(Cell::get)
}

/// An item in use (`LivingEntity.getUseItem`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Using {
    pub stack: Stack,
    /// Ticks it has been used for.
    pub used: u32,
    /// `getUseItemRemainingTicks`.
    pub remaining: u32,
}

/// What the item properties read of the world and the local player.
#[derive(Clone, Debug, Default)]
pub struct Scene {
    /// `Level.getGameTime`.
    pub tick: u64,
    /// The local player's place, facing, dimension and last death.
    pub dial: Option<Dial>,
    /// `EnvironmentAttributes.SUN_ANGLE` where the player is, in degrees.
    pub sun_angle: f32,
    /// `MoonPhase.index` (0 to 7).
    pub moon_phase: u8,
    /// `Inventory.getSelectedItem`.
    pub selected: Option<Stack>,
    pub offhand: Option<Stack>,
    /// `AbstractContainerMenu.getCarried`.
    pub carried: Option<Stack>,
    pub using: Option<Using>,
    /// The player's main arm is the left.
    pub left_handed: bool,
    /// `Minecraft.hasShiftDown`.
    pub shift: bool,
    /// The player has a bobber out (`Player.fishing`).
    pub fishing: bool,
    /// The player's team colour (`Entity.getTeamColor`), `0xRRGGBB`.
    pub team: Option<u32>,
    /// The tick rate manager is frozen (`!runsNormally`).
    pub frozen: bool,
    /// The key mappings held down, by Java name (`key.jump`).
    pub keys: Vec<&'static str>,
    /// Item cooldowns (`ItemCooldowns.getCooldownPercent`).
    pub cooldowns: Vec<(Item, f32)>,
}

static SCENE: RwLock<Option<Scene>> = RwLock::new(None);

/// Makes `scene` what item properties read from now on.
pub fn set_scene(scene: Scene) {
    if !ACTIVE.load(Ordering::Relaxed) {
        return;
    }
    *SCENE.write().unwrap_or_else(|e| e.into_inner()) = Some(scene);
}

fn scene() -> Scene {
    SCENE.read().unwrap_or_else(|e| e.into_inner()).clone().unwrap_or_default()
}

/// Whether any pack item definition is installed (so the renderers' every
/// stack costs one load when none is).
static ACTIVE: AtomicBool = AtomicBool::new(false);

pub(super) fn set_active(active: bool) {
    ACTIVE.store(active, Ordering::Relaxed);
}

/// Whether a pack took any item over (the app keeps the [`Scene`] current
/// only then).
pub fn items_active() -> bool {
    ACTIVE.load(Ordering::Relaxed)
}

// --------------------------------------------------------------------------
// Properties

fn strip_ns(s: &str) -> &str {
    s.strip_prefix("minecraft:").unwrap_or(s)
}

/// `ConditionalItemModelProperty`.
#[derive(Clone, Debug)]
enum Cond {
    CustomModelData(usize),
    UsingItem,
    Broken,
    Damaged,
    FishingRodCast,
    HasComponent {
        component: String,
        ignore_default: bool,
    },
    Selected,
    Carried,
    ExtendedView,
    KeybindDown(String),
    ViewEntity,
    Component {
        predicate: String,
        value: Value,
    },
    /// `bundle/has_selected_item` (the game draws an open bundle itself)
    /// and anything unknown: false.
    False,
}

/// `Time.TimeSource`.
#[derive(Clone, Copy, Debug)]
enum TimeSource {
    Random,
    Daytime,
    MoonPhase,
}

/// `CompassAngleState.CompassTarget`.
#[derive(Clone, Copy, Debug)]
enum CompassTarget {
    None,
    Lodestone,
    Spawn,
    Recovery,
}

/// `RangeSelectItemModelProperty`.
#[derive(Clone, Debug)]
enum Num {
    CustomModelData(usize),
    BundleFullness,
    Damage { normalize: bool },
    Cooldown,
    Time { source: TimeSource, wobble: bool, state: usize },
    Compass { target: CompassTarget, wobble: bool, state: usize },
    CrossbowPull,
    UseCycle { period: f32 },
    UseDuration { remaining: bool },
    Count { normalize: bool },
    Zero,
}

/// `SelectItemModelProperty`.
#[derive(Clone, Debug)]
enum Sel {
    CustomModelData(usize),
    MainHand,
    ChargeType,
    TrimMaterial,
    BlockState(String),
    DisplayContext,
    LocalTime { pattern: String, offset_minutes: Option<i32> },
    ContextEntityType,
    ContextDimension,
    Component(String),
    Unknown,
}

/// `ItemTintSource`.
#[derive(Clone, Debug)]
enum Tint {
    Constant(u32),
    Dye {
        default: u32,
    },
    Grass {
        temperature: f32,
        downfall: f32,
    },
    Firework {
        default: u32,
    },
    Potion {
        default: u32,
    },
    Team {
        default: u32,
    },
    CustomModelData {
        index: usize,
        default: u32,
    },
    /// A source the game can't read: white.
    White,
}

/// `ExtraCodecs.RGB_COLOR_CODEC`: an int, or three floats.
fn rgb_of(v: Option<&Value>) -> Option<u32> {
    match v? {
        Value::Number(n) => Some(n.as_i64()? as u32 & 0xFF_FFFF),
        Value::Array(a) if a.len() == 3 => {
            let c = |i: usize| a[i].as_f64().map(|f| (f.clamp(0.0, 1.0) * 255.0).floor() as u32);
            Some(c(0)? << 16 | c(1)? << 8 | c(2)?)
        }
        _ => None,
    }
}

fn index_of(v: &Value) -> usize {
    v.get("index").and_then(Value::as_u64).unwrap_or(0) as usize
}

impl Tint {
    fn parse(v: &Value) -> Tint {
        let default = |fallback: u32| rgb_of(v.get("default")).unwrap_or(fallback);
        match v.get("type").and_then(Value::as_str).map(strip_ns).unwrap_or("") {
            "constant" => Tint::Constant(rgb_of(v.get("value")).unwrap_or(0xFF_FFFF)),
            "dye" => Tint::Dye { default: default(0xFF_FFFF) },
            "grass" => Tint::Grass {
                temperature: v.get("temperature").and_then(Value::as_f64).unwrap_or(0.5).clamp(0.0, 1.0) as f32,
                downfall: v.get("downfall").and_then(Value::as_f64).unwrap_or(1.0).clamp(0.0, 1.0) as f32,
            },
            "firework" => Tint::Firework { default: default(0x8A_8A8A) },
            "potion" => Tint::Potion { default: default(0x38_5DC6) },
            "team" => Tint::Team { default: default(0xFF_FFFF) },
            "custom_model_data" => Tint::CustomModelData { index: index_of(v), default: default(0xFF_FFFF) },
            _ => Tint::White,
        }
    }
}

/// `GrassColor.get(temperature, downfall)`: Java's default climate has the
/// colour every grass item is tinted (`0x7CBD6B`); another takes the
/// colour of the game's biome nearest that climate.
fn grass_colour(temperature: f32, downfall: f32) -> u32 {
    if temperature == 0.5 && downfall == 1.0 {
        return 0x7C_BD6B;
    }
    crate::world::biome_tint::grass_near(temperature, downfall)
}

// --------------------------------------------------------------------------
// Definitions

/// An item definition's tree (`ItemModel.Unbaked`). Each node's
/// `transformation` is applied to everything under it.
#[derive(Clone, Debug)]
enum Node {
    Model {
        leaf: usize,
        tints: Vec<Tint>,
        transform: Option<Mat4>,
    },
    Condition {
        property: Cond,
        on_true: Box<Node>,
        on_false: Box<Node>,
        transform: Option<Mat4>,
    },
    Select {
        property: Sel,
        cases: Vec<(Vec<Value>, Node)>,
        fallback: Option<Box<Node>>,
        transform: Option<Mat4>,
    },
    Range {
        property: Num,
        scale: f32,
        entries: Vec<(f32, Node)>,
        fallback: Option<Box<Node>>,
        transform: Option<Mat4>,
    },
    Composite {
        models: Vec<Node>,
        transform: Option<Mat4>,
    },
    Empty,
    /// A model type the game draws itself (`special`,
    /// `bundle/selected_item`): the stack keeps the game's own model.
    Own,
}

/// What a baked `model` leaf draws.
#[derive(Clone, Debug)]
enum Shape {
    /// `item/generated`: each layer's sprite, `layer0` first; layer `i`
    /// is tinted by tint `i`.
    Sprites(Vec<u16>),
    /// Elements: each quad with its `tintindex`.
    Quads(Vec<(Quad, i32)>),
}

/// A baked model with its display transforms by [`DisplayContext`].
#[derive(Clone, Debug)]
struct Leaf {
    shape: Shape,
    display: [Transform; 10],
    front_light: bool,
}

impl Leaf {
    /// The game's [`Display`] of the model drawn in `context`: a left
    /// hand's transform takes the hand's place, since the renderers
    /// mirror whatever that slot holds.
    fn display(&self, context: DisplayContext) -> Display {
        let at = |c: DisplayContext| self.display[c as usize];
        let (first, third) = match context {
            DisplayContext::FirstPersonLeftHand => {
                (at(DisplayContext::FirstPersonLeftHand), at(DisplayContext::ThirdPersonLeftHand))
            }
            DisplayContext::ThirdPersonLeftHand => {
                (at(DisplayContext::FirstPersonLeftHand), at(DisplayContext::ThirdPersonLeftHand))
            }
            // A stack worn on the head is drawn through the game's
            // third-person slot.
            DisplayContext::Head => (at(DisplayContext::FirstPersonRightHand), at(DisplayContext::Head)),
            _ => (at(DisplayContext::FirstPersonRightHand), at(DisplayContext::ThirdPersonRightHand)),
        };
        Display {
            gui: at(DisplayContext::Gui),
            ground: at(DisplayContext::Ground),
            fixed: at(DisplayContext::Fixed),
            first_person: first,
            third_person: third,
            on_shelf: at(DisplayContext::OnShelf),
            front_light: self.front_light,
        }
    }

    /// `ItemTransform.apply` for `context`, then `translate(-0.5)`.
    fn matrix(&self, context: DisplayContext) -> Mat4 {
        self.display[context as usize].matrix() * Mat4::from_translation(Vec3::splat(-0.5))
    }
}

/// One taken-over item definition.
#[derive(Clone, Debug)]
pub struct ItemDef {
    root: Node,
}

/// A needle's wobble (`NeedleDirectionHelper.Wobbler`).
#[derive(Clone, Copy, Debug, Default)]
struct Wobble {
    rotation: f32,
    delta: f32,
    last: Option<u64>,
}

impl Wobble {
    /// `standardWobbler(factor).update`, once per tick; with `wobble` off,
    /// `nonWobbler`: the target itself.
    fn update(&mut self, wobble: bool, factor: f32, tick: u64, target: impl FnOnce() -> f32) -> f32 {
        if !wobble {
            self.rotation = target();
        } else if self.last != Some(tick) {
            self.last = Some(tick);
            let toward = (target() - self.rotation + 0.5).rem_euclid(1.0) - 0.5;
            self.delta += toward * 0.1;
            self.delta *= factor;
            self.rotation = (self.rotation + self.delta).rem_euclid(1.0);
        }
        self.rotation
    }
}

/// Every taken-over item definition.
#[derive(Debug, Default)]
pub struct Items {
    /// By the game's item id.
    pub by_item: HashMap<u16, usize>,
    /// By Java id (`namespace:path`): the `item_model` component names one.
    pub by_id: HashMap<String, usize>,
    defs: Vec<ItemDef>,
    leaves: Vec<Leaf>,
    /// The needles of `time` and `compass` properties (a compass has two:
    /// toward its target, and spinning without one).
    wobbles: Vec<Mutex<Wobble>>,
    /// Pack sprites' opaque pixels by layer (rows of 16 bits), where a
    /// pack supplies the art: the edges a flat sprite is extruded along.
    pub masks: HashMap<u16, [u16; 16]>,
}

/// How a stack is drawn.
#[derive(Clone, Debug)]
pub enum Shown {
    /// No pack changes it (or its definition reaches a model type the
    /// game draws itself): the game's own model.
    Own,
    /// `minecraft:empty`, or a model without geometry: nothing.
    Nothing,
    /// One `item/generated` sprite, drawn as the game draws its flat items.
    Flat {
        layer: u16,
        tint: Option<[u8; 3]>,
        display: Display,
    },
    Mesh(Mesh),
}

/// [`Shown`] without its contents.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Own,
    Nothing,
    Flat,
    Mesh,
}

/// One model a definition reaches for a stack, under the `transformation`s
/// above it.
struct Part<'a> {
    leaf: &'a Leaf,
    tints: &'a [Tint],
    local: Mat4,
}

struct Cx<'a> {
    items: &'a Items,
    stack: &'a Stack,
    view: View,
    scene: &'a Scene,
}

fn rgb_bytes(c: u32) -> [u8; 3] {
    [(c >> 16) as u8, (c >> 8) as u8, c as u8]
}

/// How far each later layer of a model is lifted off the one before, so
/// the game's depth test draws them in Java's order.
const LIFT: f32 = 1.0 / 2048.0;

impl Cx<'_> {
    /// The stack's use by its holder (`owner.getUseItem() == itemStack`).
    fn using(&self) -> Option<(u32, u32)> {
        match self.view.holder {
            Holder::Player => {
                self.scene.using.as_ref().filter(|u| u.stack == *self.stack).map(|u| (u.used, u.remaining))
            }
            Holder::Living => self.view.using,
            Holder::None | Holder::Thing => None,
        }
    }

    fn living(&self) -> bool {
        matches!(self.view.holder, Holder::Player | Holder::Living)
    }

    fn dial(&self) -> Option<Dial> {
        match self.view.holder {
            Holder::None => None,
            _ => self.view.dial.or(self.scene.dial),
        }
    }

    fn custom(&self) -> Option<&'static crate::inventory::extra::CustomModelData> {
        self.stack.extra.and_then(|e| e.get().custom_model_data.as_ref())
    }

    fn components(&self) -> serde_json::Map<String, Value> {
        crate::commands::stack_nbt::components_json(self.stack)
    }

    fn component(&self, name: &str) -> Option<Value> {
        self.components().remove(&format!("minecraft:{name}")).or_else(|| default_value(self.stack, name))
    }

    fn max_damage(&self) -> u16 {
        self.stack.durability().unwrap_or(0)
    }

    fn condition(&self, p: &Cond) -> bool {
        let stack = self.stack;
        match p {
            Cond::CustomModelData(i) => self.custom().and_then(|c| c.flags.get(*i)).copied().unwrap_or(false),
            Cond::UsingItem => self.using().is_some(),
            // `ItemStack.nextDamageWillBreak`.
            Cond::Broken => self.max_damage() > 0 && stack.damage >= self.max_damage() - 1,
            Cond::Damaged => self.max_damage() > 0 && stack.damage > 0,
            // `FishingHookRenderer.getHoldingArm`: the main hand's rod, else
            // the other hand's.
            Cond::FishingRodCast => {
                self.view.holder == Holder::Player && self.scene.fishing && {
                    let main_rod = self.scene.selected.is_some_and(|s| s.item == Item::FISHING_ROD);
                    if main_rod { self.scene.selected == Some(*stack) } else { self.scene.offhand == Some(*stack) }
                }
            }
            Cond::HasComponent { component, ignore_default } => {
                self.components().contains_key(&format!("minecraft:{component}"))
                    || (!ignore_default && default_component(stack, component))
            }
            Cond::Selected => self.view.holder == Holder::Player && self.scene.selected == Some(*stack),
            Cond::Carried => self.view.holder == Holder::Player && self.scene.carried == Some(*stack),
            Cond::ExtendedView => self.view.context == DisplayContext::Gui && self.scene.shift,
            Cond::KeybindDown(key) => self.scene.keys.iter().any(|k| k == key),
            // The camera is the local player's.
            Cond::ViewEntity => self.view.holder == Holder::Player,
            Cond::Component { predicate, value } => component_predicate(stack, predicate, value),
            Cond::False => false,
        }
    }

    fn number(&self, p: &Num) -> f32 {
        let stack = self.stack;
        match p {
            Num::CustomModelData(i) => self.custom().and_then(|c| c.floats.get(*i)).map_or(0.0, |b| f32::from_bits(*b)),
            Num::BundleFullness => {
                let f = crate::content::bundle::fullness(stack);
                f.numerator() as f32 / f.denominator().max(1) as f32
            }
            Num::Damage { normalize } => {
                let (damage, max) = (f32::from(stack.damage), f32::from(self.max_damage()));
                if *normalize { (damage / max).clamp(0.0, 1.0) } else { damage.clamp(0.0, max) }
            }
            Num::Cooldown => {
                if self.view.holder != Holder::Player {
                    return 0.0;
                }
                self.scene.cooldowns.iter().find(|(i, _)| *i == stack.item).map_or(0.0, |c| c.1)
            }
            Num::Time { source, wobble, state } => {
                if self.dial().is_none() {
                    return 0.0;
                }
                let target = || match source {
                    TimeSource::Random => crate::item::visual_random() as f32,
                    TimeSource::Daytime => self.scene.sun_angle / 360.0,
                    TimeSource::MoonPhase => f32::from(self.scene.moon_phase) / 8.0,
                };
                self.wobble(*state).update(*wobble, 0.9, self.scene.tick, target)
            }
            Num::Compass { target, wobble, state } => self.compass(*target, *wobble, *state),
            Num::CrossbowPull => {
                if !self.living() || stack.item == Item::CHARGED_CROSSBOW {
                    return 0.0;
                }
                let charge = crate::session::ranged::crossbow_charge_ticks(stack.enchants);
                // `UseDuration.useDuration`: the stack's whole use time
                // less what its holder has left of the item in use.
                let used = match self.using() {
                    Some((used, _)) => used,
                    None => charge + 3,
                };
                used as f32 / charge.max(1) as f32
            }
            Num::UseCycle { period } => self.using().map_or(0.0, |(_, remaining)| remaining as f32 % period),
            Num::UseDuration { remaining } => {
                self.using().map_or(0.0, |(used, left)| if *remaining { left as f32 } else { used as f32 })
            }
            Num::Count { normalize } => {
                let (count, max) = (f32::from(stack.count), f32::from(stack.max()));
                if *normalize { (count / max).clamp(0.0, 1.0) } else { count.clamp(0.0, max) }
            }
            Num::Zero => 0.0,
        }
    }

    fn wobble(&self, state: usize) -> std::sync::MutexGuard<'_, Wobble> {
        self.items.wobbles[state].lock().unwrap_or_else(|e| e.into_inner())
    }

    /// `CompassAngleState.calculate`.
    fn compass(&self, target: CompassTarget, wobble: bool, state: usize) -> f32 {
        let Some(dial) = self.dial() else { return 0.0 };
        let centre = |p: glam::IVec3| (f64::from(p.x) + 0.5, f64::from(p.z) + 0.5);
        let found = match target {
            CompassTarget::None => None,
            CompassTarget::Lodestone => {
                self.stack.lodestone.and_then(|l| l.target).filter(|t| t.1 == dial.dimension).map(|t| centre(t.0))
            }
            // `ClientLevel.getRespawnData`: the world spawn, in the Overworld.
            CompassTarget::Spawn => (dial.dimension == Dimension::Overworld).then_some((dial.spawn_x, dial.spawn_z)),
            CompassTarget::Recovery => {
                if !self.living() {
                    None
                } else {
                    dial.death.filter(|d| d.1 == dial.dimension).map(|d| centre(d.0))
                }
            }
        };
        let Some((tx, tz)) = found.filter(|&(tx, tz)| (tx - dial.x).powi(2) + (tz - dial.z).powi(2) >= 1.0e-5) else {
            // `getRandomlySpinningRotation` (the seed's fixed offset is left out).
            let spin = || crate::item::visual_random() as f32;
            return self.wobble(state + 1).update(wobble, 0.8, self.scene.tick, spin).rem_euclid(1.0);
        };
        let angle = ((tz - dial.z).atan2(tx - dial.x) / std::f64::consts::TAU) as f32;
        let yaw = (crate::knockback::java_yaw_degrees(dial.yaw) / 360.0).rem_euclid(1.0);
        let rotation = if self.view.holder == Holder::Player && !self.scene.frozen {
            angle + self.wobble(state).update(wobble, 0.8, self.scene.tick, || 0.5 - (yaw - 0.25))
        } else {
            0.5 - (yaw - 0.25 - angle)
        };
        rotation.rem_euclid(1.0)
    }

    /// A select property's value (`None`: no case matches, the fallback).
    fn selected(&self, p: &Sel) -> Option<Value> {
        let stack = self.stack;
        let text = |s: &str| Some(Value::String(s.to_string()));
        match p {
            Sel::CustomModelData(i) => self.custom().and_then(|c| c.strings.get(*i)).and_then(|s| text(s)),
            Sel::MainHand => match self.view.holder {
                Holder::Player => text(if self.scene.left_handed { "left" } else { "right" }),
                Holder::Living => text(if self.view.left_handed { "left" } else { "right" }),
                _ => None,
            },
            Sel::ChargeType => text(if stack.item != Item::CHARGED_CROSSBOW {
                "none"
            } else if stack.entity_data == crate::session::ranged::FIREWORK_BOLT {
                "rocket"
            } else {
                "arrow"
            }),
            Sel::TrimMaterial => stack.trim.and_then(|t| text(t.material.name())),
            Sel::BlockState(property) => self.component("block_state")?.get(property)?.as_str().and_then(text),
            Sel::DisplayContext => text(self.view.context.name()),
            Sel::LocalTime { pattern, offset_minutes } => local_time(pattern, *offset_minutes).map(Value::String),
            Sel::ContextEntityType => match self.view.holder {
                Holder::None => None,
                Holder::Player => text(self.view.entity.unwrap_or("player")),
                _ => self.view.entity.and_then(text),
            },
            Sel::ContextDimension => self.dial().and_then(|d| text(crate::datapack::bare(d.dimension.id()))),
            Sel::Component(id) => self.component(id),
            Sel::Unknown => None,
        }
    }

    fn tint(&self, t: &Tint) -> Option<[u8; 3]> {
        let stack = self.stack;
        Some(match t {
            Tint::White => return None,
            Tint::Constant(c) => rgb_bytes(*c),
            Tint::Dye { default } => crate::inventory::components::dyed_color(stack).unwrap_or(rgb_bytes(*default)),
            Tint::Grass { temperature, downfall } => rgb_bytes(grass_colour(*temperature, *downfall)),
            Tint::Firework { default } => match stack.payload.map(|p| p.get()) {
                Some(crate::inventory::components::Payload::Explosion(e)) if !e.colors.is_empty() => {
                    // `Firework.calculate`: the colours' average, a channel at a time.
                    let n = e.colors.len() as u32;
                    let sum = |shift: u32| e.colors.iter().map(|c| c >> shift & 0xFF).sum::<u32>() / n;
                    [sum(16) as u8, sum(8) as u8, sum(0) as u8]
                }
                _ => rgb_bytes(*default),
            },
            // `Potion.calculate`: `PotionContents.getColorOr`.
            Tint::Potion { default } => {
                let default = rgb_bytes(*default);
                stack.potion_contents().map_or(default, |c| match c.potion {
                    Some(p) if c.is_plain() => p.colour(),
                    _ => c.colour_or(default),
                })
            }
            Tint::Team { default } => {
                rgb_bytes(self.scene.team.filter(|_| self.view.holder == Holder::Player).unwrap_or(*default))
            }
            Tint::CustomModelData { index, default } => {
                rgb_bytes(self.custom().and_then(|c| c.colors.get(*index)).copied().unwrap_or(*default))
            }
        })
    }

    /// Collects the models `node` reaches; `false` when the game draws the
    /// stack itself.
    fn walk<'a>(&'a self, node: &'a Node, above: Mat4, out: &mut Vec<Part<'a>>) -> bool {
        let under = |t: &Option<Mat4>| t.map_or(above, |t| above * t);
        if out.len() >= MAX_PARTS {
            return true;
        }
        match node {
            Node::Empty => true,
            Node::Own => false,
            Node::Model { leaf, tints, transform } => {
                out.push(Part { leaf: &self.items.leaves[*leaf], tints, local: under(transform) });
                true
            }
            Node::Composite { models, transform } => {
                let m = under(transform);
                models.iter().all(|n| self.walk(n, m, out))
            }
            Node::Condition { property, on_true, on_false, transform } => {
                self.walk(if self.condition(property) { on_true } else { on_false }, under(transform), out)
            }
            Node::Select { property, cases, fallback, transform } => {
                let value = self.selected(property);
                let case = value.as_ref().and_then(|v| cases.iter().find(|(when, _)| when.iter().any(|w| same(w, v))));
                match (case, fallback) {
                    (Some((_, n)), _) => self.walk(n, under(transform), out),
                    (None, Some(f)) => self.walk(f, under(transform), out),
                    (None, None) => self.missing(under(transform), out),
                }
            }
            Node::Range { property, scale, entries, fallback, transform } => {
                let value = self.number(property) * scale;
                // `RangeSelectItemModel`: the last threshold at or under
                // the value; none, or no number at all, is the fallback.
                let entry = if value.is_nan() { None } else { entries.iter().rev().find(|(t, _)| *t <= value) };
                match (entry, fallback) {
                    (Some((_, n)), _) => self.walk(n, under(transform), out),
                    (None, Some(f)) => self.walk(f, under(transform), out),
                    (None, None) => self.missing(under(transform), out),
                }
            }
        }
    }

    /// Java's missing model, where a `select` or `range_dispatch` has no
    /// case and no fallback.
    fn missing<'a>(&'a self, local: Mat4, out: &mut Vec<Part<'a>>) -> bool {
        out.push(Part { leaf: &self.items.leaves[0], tints: &[], local });
        true
    }

    fn shown(&self, def: &ItemDef, wanted: Wanted) -> Shown {
        let mut parts = Vec::new();
        if !self.walk(&def.root, Mat4::IDENTITY, &mut parts) {
            return Shown::Own;
        }
        let context = self.view.context;
        // One untransformed sprite is the game's flat item.
        if let [part] = parts.as_slice()
            && let Shape::Sprites(layers) = &part.leaf.shape
            && let [layer] = layers.as_slice()
            && part.local == Mat4::IDENTITY
        {
            if wanted == Wanted::Kind {
                return Shown::Flat { layer: *layer, tint: None, display: crate::content::item_display::GENERATED };
            }
            let tint = part.tints.first().and_then(|t| self.tint(t));
            return Shown::Flat { layer: *layer, tint, display: part.leaf.display(context) };
        }
        let empty = |p: &Part| match &p.leaf.shape {
            Shape::Sprites(l) => l.is_empty(),
            Shape::Quads(q) => q.is_empty(),
        };
        let Some(first) = parts.iter().find(|p| !empty(p)) else { return Shown::Nothing };
        let display = first.leaf.display(context);
        if wanted == Wanted::Kind {
            return Shown::Mesh(Mesh { quads: Vec::new(), display });
        }
        // Every layer keeps its own display transform in Java; the mesh
        // has one, the first layer's, so the others' quads are moved by
        // what theirs differs by (mirrored for a left hand, as
        // `ItemTransform.apply` mirrors it).
        let base = first.leaf.matrix(context);
        let mirror = Mat4::from_scale(Vec3::new(-1.0, 1.0, 1.0));
        let centre = Mat4::from_translation(Vec3::splat(0.5));
        let mut quads = Vec::new();
        let mut lift = 0.0;
        for part in &parts {
            if quads.len() >= MAX_SHOWN {
                break;
            }
            let own = part.leaf.matrix(context);
            let mut m = part.local;
            if own != base {
                let between = base.inverse() * own;
                // Both end in `translate(-0.5)`, which the mirror goes inside of.
                let centred = centre * between * centre.inverse();
                let centred = if context.left_hand() { mirror * centred * mirror } else { centred };
                m = centre.inverse() * centred * centre * m;
            }
            let tints: Vec<Option<[u8; 3]>> = part.tints.iter().map(|t| self.tint(t)).collect();
            let colour = |index: i32| {
                let c = usize::try_from(index).ok().and_then(|i| tints.get(i).copied().flatten())?;
                Some([c[0], c[1], c[2], 255])
            };
            let place = |q: Quad, tint: Option<[u8; 4]>| Quad {
                corners: q.corners.map(|c| m.transform_point3(c)),
                normal: m.transform_vector3(q.normal).normalize_or_zero(),
                tint,
                ..q
            };
            match &part.leaf.shape {
                Shape::Quads(list) => quads.extend(list.iter().map(|(q, index)| place(*q, colour(*index)))),
                Shape::Sprites(layers) => {
                    for (i, layer) in layers.iter().enumerate() {
                        let mask = self.items.masks.get(layer);
                        sprite_quads(*layer, mask, lift, &mut |q| quads.push(place(q, colour(i as i32))));
                        lift += LIFT;
                    }
                }
            }
        }
        Shown::Mesh(Mesh { quads, display })
    }
}

/// Whether [`Cx::shown`] builds the model or only says which kind it is.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Wanted {
    Kind,
    Model,
}

/// A flat sprite as `ItemModelGenerator` builds it: the whole sprite
/// facing south at z 8.5 and north at 7.5 (sixteenths), `lift` further
/// out, and with the sprite's opaque pixels (`mask`) a strip along every
/// edge between an opaque pixel and a clear one.
pub(crate) fn sprite_quads(layer: u16, mask: Option<&[u16; 16]>, lift: f32, quad: &mut dyn FnMut(Quad)) {
    let (front, back) = (8.5 / 16.0 + lift, 7.5 / 16.0 - lift);
    let p = |x: f32, y: f32, z: f32| Vec3::new(x / 16.0, 1.0 - y / 16.0, z);
    let full = [[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]];
    quad(Quad {
        corners: [p(0., 16., front), p(16., 16., front), p(16., 0., front), p(0., 0., front)],
        uv: full,
        layer,
        normal: Vec3::Z,
        tint: None,
    });
    quad(Quad {
        corners: [p(16., 16., back), p(0., 16., back), p(0., 0., back), p(16., 0., back)],
        uv: [full[1], full[0], full[3], full[2]],
        layer,
        normal: Vec3::NEG_Z,
        tint: None,
    });
    let Some(mask) = mask else { return };
    let solid = |x: i32, y: i32| (0..16).contains(&x) && (0..16).contains(&y) && mask[y as usize] >> x & 1 == 1;
    for y in 0..16 {
        for x in 0..16 {
            if !solid(x, y) {
                continue;
            }
            let uv = [[(x as f32 + 0.5) / 16.0, (y as f32 + 0.5) / 16.0]; 4];
            let (x0, y0, x1, y1) = (x as f32, y as f32, x as f32 + 1.0, y as f32 + 1.0);
            let mut side = |corners: [Vec3; 4], normal: Vec3| quad(Quad { corners, uv, layer, normal, tint: None });
            if !solid(x - 1, y) {
                side([p(x0, y0, back), p(x0, y1, back), p(x0, y1, front), p(x0, y0, front)], Vec3::NEG_X);
            }
            if !solid(x + 1, y) {
                side([p(x1, y0, front), p(x1, y1, front), p(x1, y1, back), p(x1, y0, back)], Vec3::X);
            }
            if !solid(x, y - 1) {
                side([p(x0, y0, front), p(x1, y0, front), p(x1, y0, back), p(x0, y0, back)], Vec3::Y);
            }
            if !solid(x, y + 1) {
                side([p(x0, y1, back), p(x1, y1, back), p(x1, y1, front), p(x0, y1, front)], Vec3::NEG_Y);
            }
        }
    }
}

/// Whether a case's `when` value is the property's: ids with or without
/// `minecraft:`, numbers by value.
fn same(when: &Value, value: &Value) -> bool {
    match (when, value) {
        (Value::String(a), Value::String(b)) => strip_ns(a) == strip_ns(b),
        (Value::Number(a), Value::Number(b)) => a.as_f64() == b.as_f64(),
        (Value::Bool(a), Value::Number(b)) | (Value::Number(b), Value::Bool(a)) => {
            b.as_f64() == Some(f64::from(u8::from(*a)))
        }
        (Value::Array(a), Value::Array(b)) => a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same(a, b)),
        (Value::Object(a), Value::Object(b)) => {
            let key = |m: &serde_json::Map<String, Value>, k: &str| {
                m.iter().find(|(name, _)| strip_ns(name) == strip_ns(k)).map(|(_, v)| v.clone())
            };
            a.len() == b.len() && a.iter().all(|(k, v)| key(b, k).is_some_and(|w| same(v, &w)))
        }
        _ => when == value,
    }
}

/// Whether Java's `item` has `component` by default (the components every
/// item has, and those the game can tell from the item).
fn default_component(stack: &Stack, component: &str) -> bool {
    let item = stack.item;
    match component {
        "max_stack_size"
        | "lore"
        | "enchantments"
        | "repair_cost"
        | "attribute_modifiers"
        | "rarity"
        | "break_sound"
        | "tooltip_display"
        | "swing_animation"
        | "use_effects"
        | "item_name"
        | "item_model" => true,
        "damage" | "max_damage" => item.durability().is_some(),
        "block_state" => !stack.removes(component) && item == Item::from_block(crate::world::block::Block::LIGHT),
        "bundle_contents" => crate::content::bundle::is_bundle(item),
        "stored_enchantments" => item == Item::ENCHANTED_BOOK,
        "potion_contents" => {
            item.as_potion().is_some()
                || item.as_splash_potion().is_some()
                || item == Item::LINGERING_POTION
                || item == Item::TIPPED_ARROW
        }
        "charged_projectiles" => item == Item::CROSSBOW || item == Item::CHARGED_CROSSBOW,
        _ => false,
    }
}

/// A component's default value on `stack`'s item, where the game knows it.
fn default_value(stack: &Stack, component: &str) -> Option<Value> {
    match component {
        "block_state" if default_component(stack, component) => Some(serde_json::json!({"level": "15"})),
        "damage" => stack.durability().map(|_| Value::from(0)),
        "max_damage" => stack.durability().map(Value::from),
        "max_stack_size" => Some(Value::from(stack.max())),
        "repair_cost" => Some(Value::from(0)),
        _ => None,
    }
}

/// `MinMaxBounds.Ints`: a number, or `{min, max}`.
fn in_bounds(bounds: Option<&Value>, n: i64) -> bool {
    match bounds {
        None | Some(Value::Null) => true,
        Some(Value::Number(v)) => v.as_i64() == Some(n),
        Some(Value::Object(o)) => {
            o.get("min").and_then(Value::as_i64).is_none_or(|min| n >= min)
                && o.get("max").and_then(Value::as_i64).is_none_or(|max| n <= max)
        }
        Some(_) => false,
    }
}

/// The `component` condition's predicates the game can test
/// (`DataComponentPredicates`): `damage`, `enchantments`,
/// `stored_enchantments` and `trim`. Any other is false.
fn component_predicate(stack: &Stack, predicate: &str, value: &Value) -> bool {
    let ids = |v: Option<&Value>| -> Option<Vec<String>> {
        match v? {
            Value::String(s) => Some(vec![strip_ns(s).to_string()]),
            Value::Array(a) => a.iter().map(|s| s.as_str().map(|s| strip_ns(s).to_string())).collect(),
            _ => None,
        }
    };
    match predicate {
        "damage" => {
            let max = stack.durability().map(i64::from);
            let Some(max) = max else { return false };
            let damage = i64::from(stack.damage);
            in_bounds(value.get("damage"), damage) && in_bounds(value.get("durability"), max - damage)
        }
        "enchantments" | "stored_enchantments" => {
            let book = stack.item == Item::ENCHANTED_BOOK;
            if book != (predicate == "stored_enchantments") {
                // The other component is empty: only an empty list passes.
                return value.as_array().is_some_and(Vec::is_empty);
            }
            let has: Vec<(String, i64)> = stack
                .enchants
                .iter()
                .map(|(e, level)| (crate::commands::entity_nbt::enchantment_id(e), i64::from(level)))
                .collect();
            value.as_array().is_some_and(|list| {
                list.iter().all(|p| {
                    let wanted = ids(p.get("enchantments"));
                    if wanted.as_ref().is_some_and(|w| w.iter().any(|id| id.starts_with('#'))) {
                        return false;
                    }
                    has.iter().any(|(id, level)| {
                        wanted.as_ref().is_none_or(|w| w.contains(id)) && in_bounds(p.get("levels"), *level)
                    })
                })
            })
        }
        "trim" => {
            let Some(trim) = stack.trim else { return false };
            let pass = |key: &str, name: &str| ids(value.get(key)).is_none_or(|w| w.iter().any(|id| id == name));
            pass("material", trim.material.name()) && pass("pattern", trim.pattern.name())
        }
        _ => false,
    }
}

/// The `local_time` property for the patterns the game formats: the
/// `yyyy`, `MM`, `dd`, `HH`, `mm` and `ss` fields with literal text
/// between them, in UTC or the fixed offset the definition names.
fn local_time(pattern: &str, offset_minutes: Option<i32>) -> Option<String> {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok()?.as_secs() as i64;
    Some(format_time(pattern, now + i64::from(offset_minutes.unwrap_or(0)) * 60))
}

/// [`local_time`] for the second `seconds` since 1970.
fn format_time(pattern: &str, seconds: i64) -> String {
    let (days, of_day) = (seconds.div_euclid(86_400), seconds.rem_euclid(86_400));
    // Days to a civil date (Howard Hinnant's `civil_from_days`).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    let mut out = String::new();
    let chars: Vec<char> = pattern.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let run = chars[i..].iter().take_while(|&&d| d == c).count();
        let field = match c {
            'y' => Some(year),
            'M' => Some(month),
            'd' => Some(day),
            'H' => Some(of_day / 3600),
            'm' => Some(of_day / 60 % 60),
            's' => Some(of_day % 60),
            _ => None,
        };
        match field {
            Some(v) if c == 'y' && run == 2 => out.push_str(&format!("{:02}", v.rem_euclid(100))),
            Some(v) => out.push_str(&format!("{v:0run$}")),
            None if c == '\'' => {
                // A quoted literal.
                let end = chars[i + 1..].iter().position(|&d| d == '\'').map_or(chars.len(), |e| i + 1 + e);
                out.extend(&chars[i + 1..end.min(chars.len())]);
                i = end + 1;
                continue;
            }
            None => out.extend(std::iter::repeat_n(c, run)),
        }
        i += run;
    }
    out
}

/// Whether [`format_time`] formats `pattern` as Java's `SimpleDateFormat` would.
fn formats(pattern: &str) -> bool {
    let mut quoted = false;
    pattern.chars().all(|c| {
        if c == '\'' {
            quoted = !quoted;
        }
        quoted || !c.is_ascii_alphabetic() || "yMdHms".contains(c)
    })
}

/// A `time_zone` the game can apply: `UTC`, `GMT`, or either with a fixed
/// `±hh[:mm]` offset.
fn zone_offset(zone: &str) -> Option<i32> {
    let rest = zone.strip_prefix("UTC").or_else(|| zone.strip_prefix("GMT")).or_else(|| zone.strip_prefix('Z'))?;
    if rest.is_empty() {
        return Some(0);
    }
    let (sign, digits) = match rest.split_at(1) {
        ("+", d) => (1, d),
        ("-", d) => (-1, d),
        _ => return None,
    };
    let (h, m) = digits.split_once(':').unwrap_or((digits, "0"));
    Some(sign * (h.parse::<i32>().ok()? * 60 + m.parse::<i32>().ok()?))
}

// --------------------------------------------------------------------------
// Baking

/// A rotation at unit length; one with no length (a pack may write four
/// zeros) is no rotation.
fn unit(q: Quat) -> Quat {
    let len = q.length();
    if len.is_finite() && len > 0.0 { q / len } else { Quat::IDENTITY }
}

/// `Transformation.EXTENDED_CODEC`: sixteen floats (a matrix), or
/// `translation`, `left_rotation`, `scale` and `right_rotation`.
fn parse_transformation(v: Option<&Value>) -> Option<Mat4> {
    let v = v?;
    let floats = |v: &Value, n: usize| -> Option<Vec<f32>> {
        let a = v.as_array().filter(|a| a.len() == n)?;
        a.iter().map(|f| f.as_f64().map(|f| f as f32)).collect()
    };
    if let Some(m) = floats(v, 16) {
        // `ExtraCodecs.MATRIX4F`: row by row.
        return Some(Mat4::from_cols_array(&m.try_into().ok()?).transpose());
    }
    let vec = |k: &str, default: Vec3| v.get(k).and_then(|v| floats(v, 3)).map_or(default, |f| Vec3::from_slice(&f));
    let quat = |k: &str| match v.get(k) {
        Some(q) if q.is_array() => floats(q, 4).map_or(Quat::IDENTITY, |f| Quat::from_xyzw(f[0], f[1], f[2], f[3])),
        Some(q) => {
            let axis = q.get("axis").and_then(|a| floats(a, 3)).map(|f| Vec3::from_slice(&f));
            let angle = q.get("angle").and_then(Value::as_f64).unwrap_or(0.0) as f32;
            axis.and_then(Vec3::try_normalize).map_or(Quat::IDENTITY, |a| Quat::from_axis_angle(a, angle))
        }
        None => Quat::IDENTITY,
    };
    v.is_object().then(|| {
        Mat4::from_translation(vec("translation", Vec3::ZERO))
            * Mat4::from_quat(unit(quat("left_rotation")))
            * Mat4::from_scale(vec("scale", Vec3::ONE))
            * Mat4::from_quat(unit(quat("right_rotation")))
    })
}

/// The models an item definition's `minecraft:model` leaves name.
fn leaf_ids(v: &Value, out: &mut Vec<String>) {
    match v {
        Value::Object(o) => {
            if o.get("type").and_then(Value::as_str).map(strip_ns) == Some("model")
                && let Some(m) = o.get("model").and_then(Value::as_str)
            {
                out.push(full_id(m));
            }
            o.values().for_each(|c| leaf_ids(c, out));
        }
        Value::Array(a) => a.iter().for_each(|c| leaf_ids(c, out)),
        _ => {}
    }
}

fn game_transform(d: DisplayTransform) -> Transform {
    Transform::scaled(d.rotation, d.translation, d.scale)
}

/// Java's missing model (`MissingBlockModel`): a whole block of the
/// missing texture, with no display transforms.
fn missing_leaf() -> Leaf {
    let mut quads = Vec::new();
    for face in 0..6 {
        let (corners, normal) = crate::world::colour_blocks::banner::box_face(Vec3::ZERO, Vec3::ONE, face, true);
        let uv = corners.map(|p| crate::mesh::face_uv(face, p.to_array()));
        quads.push((Quad { corners, uv, layer: MISSING, normal, tint: None }, -1));
    }
    Leaf { shape: Shape::Quads(quads), display: [Transform::new([0.0; 3], [0.0; 3], 1.0); 10], front_light: false }
}

/// Builds the items: parses definitions, bakes each leaf's model once.
struct ItemBaker {
    items: Items,
    leaves: HashMap<String, usize>,
    /// How many quads the leaves hold.
    quads: usize,
    warnings: Vec<String>,
}

impl ItemBaker {
    fn node<F: Files + ?Sized>(
        &mut self,
        v: &Value,
        resolver: &mut Resolver<F>,
        layers: &mut Layers,
        files: &F,
        name: &str,
    ) -> Node {
        let ty = v.get("type").and_then(Value::as_str).map(strip_ns).unwrap_or("");
        let transform = parse_transformation(v.get("transformation"));
        let property = v.get("property").and_then(Value::as_str).map(strip_ns).unwrap_or("");
        macro_rules! child {
            ($v:expr) => {
                self.node($v, resolver, layers, files, name)
            };
        }
        match ty {
            "model" => {
                let Some(id) = v.get("model").and_then(Value::as_str).map(full_id) else { return Node::Own };
                let leaf = self.leaf(&id, resolver, layers, files);
                let tints = v.get("tints").and_then(Value::as_array).into_iter().flatten().map(Tint::parse).collect();
                Node::Model { leaf, tints, transform }
            }
            "condition" => {
                let property = self.cond(property, v, name);
                let on_true = Box::new(child!(&v["on_true"]));
                let on_false = Box::new(child!(&v["on_false"]));
                Node::Condition { property, on_true, on_false, transform }
            }
            "select" => {
                let property = self.sel(property, v, name);
                let mut cases = Vec::new();
                for c in v.get("cases").and_then(Value::as_array).into_iter().flatten() {
                    let when = match &c["when"] {
                        Value::Array(a) => a.clone(),
                        Value::Null => Vec::new(),
                        other => vec![other.clone()],
                    };
                    let n = child!(&c["model"]);
                    cases.push((when, n));
                }
                let fallback = v.get("fallback").map(|f| Box::new(child!(f)));
                Node::Select { property, cases, fallback, transform }
            }
            "range_dispatch" => {
                let property = self.num(property, v, name);
                let mut entries = Vec::new();
                for e in v.get("entries").and_then(Value::as_array).into_iter().flatten() {
                    let t = e.get("threshold").and_then(Value::as_f64).unwrap_or(0.0) as f32;
                    let n = child!(&e["model"]);
                    entries.push((t, n));
                }
                // A stable sort: equal thresholds keep the file's order.
                entries.sort_by(|a, b| a.0.total_cmp(&b.0));
                let fallback = v.get("fallback").map(|f| Box::new(child!(f)));
                Node::Range {
                    property,
                    scale: v.get("scale").and_then(Value::as_f64).unwrap_or(1.0) as f32,
                    entries,
                    fallback,
                    transform,
                }
            }
            "composite" => {
                let mut models = Vec::new();
                for m in v.get("models").and_then(Value::as_array).into_iter().flatten() {
                    models.push(child!(m));
                }
                Node::Composite { models, transform }
            }
            "empty" => Node::Empty,
            _ => Node::Own,
        }
    }

    fn state(&mut self, count: usize) -> usize {
        let at = self.items.wobbles.len();
        self.items.wobbles.extend((0..count).map(|_| Mutex::new(Wobble::default())));
        at
    }

    fn cond(&mut self, property: &str, v: &Value, name: &str) -> Cond {
        match property {
            "custom_model_data" => Cond::CustomModelData(index_of(v)),
            "using_item" => Cond::UsingItem,
            "broken" => Cond::Broken,
            "damaged" => Cond::Damaged,
            "fishing_rod/cast" => Cond::FishingRodCast,
            "has_component" => Cond::HasComponent {
                component: strip_ns(v.get("component").and_then(Value::as_str).unwrap_or("")).to_string(),
                ignore_default: v.get("ignore_default").and_then(Value::as_bool).unwrap_or(false),
            },
            "selected" => Cond::Selected,
            "carried" => Cond::Carried,
            "extended_view" => Cond::ExtendedView,
            "keybind_down" => Cond::KeybindDown(v.get("keybind").and_then(Value::as_str).unwrap_or("").to_string()),
            "view_entity" => Cond::ViewEntity,
            "component" => {
                let predicate = strip_ns(v.get("predicate").and_then(Value::as_str).unwrap_or("")).to_string();
                if !matches!(predicate.as_str(), "damage" | "enchantments" | "stored_enchantments" | "trim") {
                    self.warnings.push(format!("item {name}: the {predicate} component predicate is never true"));
                }
                Cond::Component { predicate, value: v.get("value").cloned().unwrap_or(Value::Null) }
            }
            "bundle/has_selected_item" => Cond::False,
            other => {
                self.warnings.push(format!("item {name}: unknown condition property {other}"));
                Cond::False
            }
        }
    }

    fn num(&mut self, property: &str, v: &Value, name: &str) -> Num {
        let flag = |k: &str, default: bool| v.get(k).and_then(Value::as_bool).unwrap_or(default);
        match property {
            "custom_model_data" => Num::CustomModelData(index_of(v)),
            "bundle/fullness" => Num::BundleFullness,
            "damage" => Num::Damage { normalize: flag("normalize", true) },
            "cooldown" => Num::Cooldown,
            "time" => Num::Time {
                source: match v.get("source").and_then(Value::as_str) {
                    Some("daytime") => TimeSource::Daytime,
                    Some("moon_phase") => TimeSource::MoonPhase,
                    _ => TimeSource::Random,
                },
                wobble: flag("wobble", true),
                state: self.state(1),
            },
            "compass" => Num::Compass {
                target: match v.get("target").and_then(Value::as_str) {
                    Some("lodestone") => CompassTarget::Lodestone,
                    Some("spawn") => CompassTarget::Spawn,
                    Some("recovery") => CompassTarget::Recovery,
                    _ => CompassTarget::None,
                },
                wobble: flag("wobble", true),
                state: self.state(2),
            },
            "crossbow/pull" => Num::CrossbowPull,
            "use_cycle" => Num::UseCycle {
                period: v.get("period").and_then(Value::as_f64).unwrap_or(1.0).max(f64::EPSILON) as f32,
            },
            "use_duration" => Num::UseDuration { remaining: flag("remaining", false) },
            "count" => Num::Count { normalize: flag("normalize", true) },
            other => {
                self.warnings.push(format!("item {name}: unknown numeric property {other}"));
                Num::Zero
            }
        }
    }

    fn sel(&mut self, property: &str, v: &Value, name: &str) -> Sel {
        let text = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or("").to_string();
        match property {
            "custom_model_data" => Sel::CustomModelData(index_of(v)),
            "main_hand" => Sel::MainHand,
            "charge_type" => Sel::ChargeType,
            "trim_material" => Sel::TrimMaterial,
            "block_state" => Sel::BlockState(text("block_state_property")),
            "display_context" => Sel::DisplayContext,
            "local_time" => {
                let pattern = text("pattern");
                let zone = v.get("time_zone").and_then(Value::as_str);
                let offset = zone.map(zone_offset);
                if !formats(&pattern) || offset == Some(None) {
                    self.warnings.push(format!("item {name}: local_time {pattern:?} takes its fallback"));
                    return Sel::Unknown;
                }
                Sel::LocalTime { pattern, offset_minutes: offset.flatten() }
            }
            "context_entity_type" => Sel::ContextEntityType,
            "context_dimension" => Sel::ContextDimension,
            "component" => Sel::Component(strip_ns(&text("component")).to_string()),
            other => {
                self.warnings.push(format!("item {name}: unknown select property {other}"));
                Sel::Unknown
            }
        }
    }

    /// Bakes model `id` once: Java's missing model when it doesn't resolve.
    fn leaf<F: Files + ?Sized>(
        &mut self,
        id: &str,
        resolver: &mut Resolver<F>,
        layers: &mut Layers,
        files: &F,
    ) -> usize {
        if let Some(&i) = self.leaves.get(id) {
            return i;
        }
        let i = match resolver.resolve(id) {
            None => 0,
            Some(_) if self.quads >= MAX_QUADS => {
                self.warnings.push(format!("item model {id}: left out, since the item models before it are too large"));
                0
            }
            Some(model) => {
                let shape = if model.has_elements() {
                    Shape::Quads(item_quads(&model, layers, files))
                } else if model.generated {
                    // `ItemModelGenerator.LAYERS`: `layer0` to `layer4`, until one is missing.
                    let mut sprites = Vec::new();
                    for name in ["layer0", "layer1", "layer2", "layer3", "layer4"] {
                        let Some(sprite) = model.texture(name) else { break };
                        let (layer, _, _owns_art) = layers.get(files, sprite, LayerTint::None, None);
                        // A fallback can be shared by many unresolved sprites.
                        // Its extrusion must come from the art actually shown.
                        #[cfg(feature = "client")]
                        if _owns_art && let Some(images) = layers.frames(sprite) {
                            self.items.masks.entry(layer).or_insert_with(|| {
                                let mut mask = [0u16; 16];
                                for image in images {
                                    for (row, bits) in mask.iter_mut().zip(image_mask(image)) {
                                        *row |= bits;
                                    }
                                }
                                mask
                            });
                        }
                        sprites.push(layer);
                    }
                    Shape::Sprites(sprites)
                } else {
                    Shape::Quads(Vec::new())
                };
                if let Shape::Quads(quads) = &shape {
                    self.quads += quads.len();
                }
                self.items.leaves.push(Leaf { shape, display: display_of(&model), front_light: model.front_light });
                self.items.leaves.len() - 1
            }
        };
        self.leaves.insert(id.to_string(), i);
        i
    }
}

/// A pack sprite's opaque pixels (alpha at least half, as the game's own
/// sprites are extruded), on the 16 × 16 grid the sides are cut on: the
/// image may be 32 × 32 (v1.8 Track 4's high-resolution art).
#[cfg(feature = "client")]
fn image_mask(image: &super::super::textures::Image) -> [u16; 16] {
    std::array::from_fn(|y| {
        (0..16).fold(0u16, |row, x| {
            let at = (y * image.h / 16) * image.w + x * image.w / 16;
            let solid = image.px.get(at).is_some_and(|p| p[3] >= 128);
            row | u16::from(solid) << x
        })
    })
}

/// A model's display transform for every context (`ItemTransforms`).
fn display_of(model: &Resolved) -> [Transform; 10] {
    DisplayContext::ALL.map(|c| match c {
        DisplayContext::None => Transform::new([0.0; 3], [0.0; 3], 1.0),
        c => game_transform(model.transform(c.name())),
    })
}

fn item_quads<F: Files + ?Sized>(model: &Resolved, layers: &mut Layers, files: &F) -> Vec<(Quad, i32)> {
    bake(model, Rotation::default())
        .into_iter()
        .map(|q| {
            let normal = (q.pos[1] - q.pos[0]).cross(q.pos[2] - q.pos[0]).normalize_or_zero();
            let quad = Quad {
                corners: q.pos,
                uv: q.uv,
                layer: layers.get(files, &q.texture.0, LayerTint::None, None).0,
                normal,
                tint: None,
            };
            (quad, q.tint)
        })
        .collect()
}

/// v1.13 Track 8: the quads all item models keep together, and those one
/// stack is drawn with. Java has no limit; a pack comes nowhere near.
const MAX_QUADS: usize = 1 << 20;
const MAX_SHOWN: usize = 1 << 15;
/// The models one stack is put together from.
const MAX_PARTS: usize = 256;

/// The definition of a mod's item that has no file in `items/`: the model
/// under its name in `models/item/`, or for a block what its blockstates
/// file shows by default (`shown`). Without either the game draws the item
/// from its own definition.
fn mod_definition<F: Files + ?Sized>(
    id: &str,
    resolver: &mut Resolver<F>,
    shown: &HashMap<&'static str, String>,
) -> Option<Value> {
    let (ns, path) = super::split_id(id);
    let named = format!("{ns}:item/{path}");
    let model = if resolver.resolve(&named).is_some() { named } else { shown.get(id)?.clone() };
    Some(serde_json::json!({"model": {"type": "minecraft:model", "model": model}}))
}

/// Parses and bakes every item definition a pack supplies or changes.
/// `shown` is the model of each mod block a blockstates file shapes.
pub(super) fn bake_items<F: Files + ?Sized>(
    files: &F,
    resolver: &mut Resolver<F>,
    layers: &mut Layers,
    shown: &HashMap<&'static str, String>,
    warnings: &mut Vec<String>,
) -> Items {
    let mut baker = ItemBaker { items: Items::default(), leaves: HashMap::new(), quads: 0, warnings: Vec::new() };
    baker.items.leaves.push(missing_leaf());
    let registry = crate::java_registry::registry_names();
    let mut ids: Vec<String> = super::vanilla().items.keys().map(|k| format!("minecraft:{k}")).collect();
    ids.extend(files.item_ids());
    // v1.13 Track 8: the mods' items, which may have only a model.
    let mods: HashMap<&str, Item> = match files.has_mods() {
        true => crate::mods::content::item_ids().collect(),
        false => HashMap::new(),
    };
    ids.extend(mods.keys().map(|id| id.to_string()));
    ids.sort();
    ids.dedup();
    for id in ids {
        let (ns, path) = super::split_id(&id);
        let found = files.json(ns, &format!("items/{path}.json")).or_else(|| {
            mods.contains_key(id.as_str()).then(|| mod_definition(&id, resolver, shown)).flatten().map(|v| (v, true))
        });
        let Some((def, def_from_pack)) = found else { continue };
        let mut models = Vec::new();
        leaf_ids(&def["model"], &mut models);
        let from_pack = def_from_pack || models.iter().any(|m| resolver.resolve(m).is_some_and(|r| r.from_pack));
        if !from_pack {
            continue;
        }
        let root = baker.node(&def["model"], resolver, layers, files, &id);
        baker.items.defs.push(ItemDef { root });
        let index = baker.items.defs.len() - 1;
        baker.items.by_id.insert(id.clone(), index);
        if ns == "minecraft" {
            let english = registry["items"][path].as_str().or_else(|| registry["blocks"][path].as_str());
            if let Some(item) = crate::java_registry::item(path, english.unwrap_or("")) {
                baker.items.by_item.entry(item.0).or_insert(index);
            }
        } else if let Some(item) = mods.get(id.as_str()) {
            baker.items.by_item.insert(item.0, index);
        }
    }
    if baker.items.defs.is_empty() {
        return Items::default();
    }
    warnings.append(&mut baker.warnings);
    baker.items
}

impl Items {
    /// Whether no item is taken over.
    pub fn is_empty(&self) -> bool {
        self.defs.is_empty()
    }

    /// The definition `stack` is drawn from: its `item_model` component's,
    /// else its item's (Java's id of it: every potion is `potion`, a loaded
    /// crossbow `crossbow`).
    fn def(&self, stack: &Stack) -> Option<&ItemDef> {
        if let Some(id) = stack.extra.and_then(|e| e.get().item_model.as_deref()) {
            // A definition no pack supplies or changes: the game's own
            // model of the stack's item.
            return self.by_id.get(id).map(|&i| &self.defs[i]);
        }
        if let Some(&i) = self.by_item.get(&stack.item.0) {
            return Some(&self.defs[i]);
        }
        let item = stack.item;
        let family = if item == Item::CHARGED_CROSSBOW {
            "minecraft:crossbow"
        } else if item.as_potion().is_some() {
            "minecraft:potion"
        } else if item.as_splash_potion().is_some() {
            "minecraft:splash_potion"
        } else {
            return None;
        };
        self.by_id.get(family).map(|&i| &self.defs[i])
    }

    /// How `stack` is drawn in `view` (`ItemModelResolver.updateForTopItem`).
    pub fn shown(&self, stack: &Stack, view: View, scene: &Scene) -> Shown {
        match self.def(stack) {
            Some(def) => Cx { items: self, stack, view, scene }.shown(def, Wanted::Model),
            None => Shown::Own,
        }
    }

    /// [`Items::shown`]'s kind, without building the model.
    pub fn kind(&self, stack: &Stack, view: View, scene: &Scene) -> Kind {
        let Some(def) = self.def(stack) else { return Kind::Own };
        match (Cx { items: self, stack, view, scene }).shown(def, Wanted::Kind) {
            Shown::Own => Kind::Own,
            Shown::Nothing => Kind::Nothing,
            Shown::Flat { .. } => Kind::Flat,
            Shown::Mesh(_) => Kind::Mesh,
        }
    }
}

// --------------------------------------------------------------------------
// The installed items, for the game's renderers

/// How the installed packs draw `stack` in this thread's [`view`].
pub fn item_shown(stack: &Stack) -> Shown {
    if !ACTIVE.load(Ordering::Relaxed) {
        return Shown::Own;
    }
    let Some(baked) = super::installed() else { return Shown::Own };
    baked.items.shown(stack, view(), &scene())
}

/// [`item_shown`]'s kind.
pub fn item_kind(stack: &Stack) -> Kind {
    if !ACTIVE.load(Ordering::Relaxed) {
        return Kind::Own;
    }
    let Some(baked) = super::installed() else { return Kind::Own };
    baked.items.kind(stack, view(), &scene())
}

/// The mesh a pack draws `stack` with ([`crate::content::item_models::mesh`]):
/// its 3D model, or no quads at all for a stack it draws as nothing.
pub fn item_mesh_for(stack: &Stack) -> Option<Mesh> {
    match item_shown(stack) {
        Shown::Mesh(m) => Some(m),
        Shown::Nothing => Some(Mesh { quads: Vec::new(), display: crate::content::item_display::GENERATED }),
        Shown::Own | Shown::Flat { .. } => None,
    }
}

/// The flat sprite a pack draws `stack` as, with its tint
/// ([`crate::item::stack_flat_layer`]).
pub fn item_flat(stack: &Stack) -> Option<(u16, Option<[u8; 3]>)> {
    match item_shown(stack) {
        Shown::Flat { layer, tint, .. } => Some((layer, tint)),
        _ => None,
    }
}

/// The display transforms of the model a pack draws `stack` with
/// ([`crate::content::item_display::of`]). A transform is a plain value
/// and stays valid after the baked models are replaced.
pub fn item_display_for(stack: &Stack) -> Option<Display> {
    match item_shown(stack) {
        Shown::Flat { display, .. } => Some(display),
        Shown::Mesh(m) => Some(m.display),
        Shown::Own | Shown::Nothing => None,
    }
}

/// A pack sprite's opaque pixels, for the layer a flat item is extruded
/// from (`None`: the game's own art's).
pub fn sprite_mask(layer: u16) -> Option<[u16; 16]> {
    if !ACTIVE.load(Ordering::Relaxed) {
        return None;
    }
    super::installed()?.items.masks.get(&layer).copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn light_models_read_the_default_or_edited_block_state() {
        let items = Items::default();
        let scene = Scene::default();
        let view = View::new(DisplayContext::Gui, Holder::None);
        for (input, level, edited) in [
            ("light", Some("15"), false),
            (r#"light[block_state={level:"2"}]"#, Some("2"), true),
            ("light[!block_state]", None, false),
        ] {
            let stack = crate::agent::item_argument::parse(input).unwrap();
            let cx = Cx { items: &items, stack: &stack, view, scene: &scene };
            assert_eq!(cx.selected(&Sel::BlockState("level".into())), level.map(Value::from));
            let has =
                |ignore_default| cx.condition(&Cond::HasComponent { component: "block_state".into(), ignore_default });
            assert_eq!((has(false), has(true)), (level.is_some(), edited));
        }
    }

    #[cfg(feature = "client")]
    #[test]
    fn exhausted_sprite_layers_do_not_replace_the_missing_icons_mask() {
        use crate::resource_pack::models::{TEX2_END, tests::MemoryPack};
        use crate::resource_pack::textures::{Image, encode_png};
        let mut pack = MemoryPack::default().with(
            "demo/models/item/fruit.json",
            serde_json::json!({"parent":"item/generated","textures":{"layer0":"demo:item/red"}}),
        );
        let paint = Image { w: 16, h: 16, px: vec![[255, 0, 0, 255]; 256] };
        pack.0.insert("demo/textures/item/red.png".into(), encode_png(&paint));
        for (next, expected) in [(TEX2_END - 1, 1), (TEX2_END, 0)] {
            let mut layers = Layers::new(false);
            layers.next = next;
            let mut baker =
                ItemBaker { items: Items::default(), leaves: HashMap::new(), quads: 0, warnings: Vec::new() };
            baker.leaf("demo:item/fruit", &mut Resolver::new(&pack), &mut layers, &pack);
            assert_eq!(baker.items.masks.len(), expected);
            assert!(!baker.items.masks.contains_key(&MISSING));
        }
    }

    /// v1.8 integration: a 32 × 32 pack sprite (Track 4) gives the same
    /// 16 × 16 side mask as the 16 × 16 sprite it doubles.
    #[cfg(feature = "client")]
    #[test]
    fn a_high_resolution_sprites_mask_is_cut_on_the_16_grid() {
        use crate::resource_pack::textures::Image;
        // Opaque on the left half of the top row and all of column 15.
        let solid = |x: usize, y: usize| (y == 0 && x < 8) || x == 15;
        let image = |size: usize| Image {
            w: size,
            h: size,
            px: (0..size * size)
                .map(|i| if solid(i % size * 16 / size, i / size * 16 / size) { [255; 4] } else { [0; 4] })
                .collect(),
        };
        let small = image_mask(&image(16));
        assert_eq!(small[0], 0x80FF);
        assert_eq!(small[1], 0x8000);
        assert_eq!(image_mask(&image(32)), small);
    }

    #[test]
    fn a_rotation_with_no_length_is_no_rotation() {
        assert_eq!(unit(Quat::from_xyzw(0.0, 0.0, 0.0, 0.0)), Quat::IDENTITY);
        assert!(unit(Quat::from_xyzw(0.0, 0.0, 0.0, 2.0)).abs_diff_eq(Quat::IDENTITY, 1e-6));
    }

    #[test]
    fn dates_format_as_simple_date_format_does() {
        // 2026-12-25 13:05:09 UTC.
        let t = 1_798_203_909;
        assert_eq!(format_time("MM-dd", t), "12-25");
        assert_eq!(format_time("yyyy-MM-dd'T'HH:mm:ss", t), "2026-12-25T13:05:09");
        assert_eq!(format_time("d/M/yy", t), "25/12/26");
        assert!(formats("MM-dd") && formats("yyyy 'at' HH") && !formats("EEE") && !formats("hh a"));
        assert_eq!(zone_offset("UTC"), Some(0));
        assert_eq!(zone_offset("GMT+2"), Some(120));
        assert_eq!(zone_offset("UTC-03:30"), Some(-210));
        assert_eq!(zone_offset("Europe/Stockholm"), None);
    }

    #[test]
    fn a_needle_wobbles_once_a_tick() {
        let mut w = Wobble::default();
        // A quarter turn ahead: `(0.25 * 0.1) * 0.8`.
        let a = w.update(true, 0.8, 1, || 0.25);
        assert!((a - 0.02).abs() < 1e-6, "{a}");
        assert_eq!(w.update(true, 0.8, 1, || 0.9), a, "one step a tick");
        let b = w.update(true, 0.8, 2, || 0.25);
        assert!(b > a && b < 0.25, "{b}");
        // Half a turn away is the wrap's far side: it turns back through 0.
        let back = Wobble::default().update(true, 0.8, 1, || 0.5);
        assert!((back - 0.96).abs() < 1e-6, "{back}");
        assert_eq!(Wobble::default().update(false, 0.8, 1, || 0.25), 0.25);
    }

    #[test]
    fn transformations_read_both_forms() {
        let m = parse_transformation(Some(&serde_json::json!({"translation": [1, 2, 3], "scale": [2, 2, 2]}))).unwrap();
        assert_eq!(m.transform_point3(Vec3::ONE), Vec3::new(3.0, 4.0, 5.0));
        let rows = serde_json::json!([1, 0, 0, 5, 0, 1, 0, 6, 0, 0, 1, 7, 0, 0, 0, 1]);
        assert_eq!(parse_transformation(Some(&rows)).unwrap().transform_point3(Vec3::ZERO), Vec3::new(5.0, 6.0, 7.0));
        assert!(parse_transformation(None).is_none());
    }
}
