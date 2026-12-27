//! Item frames, glow item frames, paintings and armor stands (Java 26.3's
//! `ItemFrame`, `GlowItemFrame`, `Painting` and `ArmorStand`): entities
//! placed from items, kept with the dimension's other entities and in
//! per-chunk storage, and saved under the level's `decor` property.
//!
//! Frames and paintings hang on the face of a block (`HangingEntity`): each
//! records the cell in front of the face (Java's `pos`) and the direction out
//! of the wall, and every 100 ticks checks that its wall still holds it
//! (`BlockAttachedEntity.tick`). Armor stands stand on the ground, fall when
//! nothing holds them up, and wear equipment. Command-created mannequins
//! share their movement and equipment, but take living-entity damage.
//! Sources and differences: `docs/verification/2026-10-25-v0.12-utilities.md`.

use crate::world::vibration::{EventSource, GameEvent};
use glam::{DVec3, IVec3, Quat, Vec3};

use super::flags::Flag;
use super::{
    Entities, ItemEntity,
    model::{EntityMesh, EntityVertex},
};
use crate::inventory::{Inventory, Stack, stack_from_str, stack_to_string};
use crate::item::{ArmorMaterial, ArmorPiece, Item};
use crate::physics::{self, BlockSource, Shape};
use crate::simulation::damage::{Cause, DamageTag, DamageType};
use crate::world::block::Block;

pub(crate) mod settings;
pub use settings::Settings;

/// What kind of decoration an entity is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Frame {
        glow: bool,
    },
    /// A painting of the variant at this index of [`PAINTINGS`].
    Painting(u8),
    Stand,
    /// A command-created avatar, with no corresponding item.
    Mannequin,
}

impl Kind {
    /// The item that places this decoration and that breaking it drops.
    pub fn item(self) -> Option<Item> {
        Some(match self {
            Kind::Frame { glow: false } => Item::ITEM_FRAME,
            Kind::Frame { glow: true } => Item::GLOW_ITEM_FRAME,
            Kind::Painting(_) => Item::PAINTING,
            Kind::Stand => Item::ARMOR_STAND,
            Kind::Mannequin => return None,
        })
    }

    pub fn from_item(item: Item) -> Option<Kind> {
        Some(match item {
            Item::ITEM_FRAME => Kind::Frame { glow: false },
            Item::GLOW_ITEM_FRAME => Kind::Frame { glow: true },
            Item::PAINTING => Kind::Painting(0),
            Item::ARMOR_STAND => Kind::Stand,
            _ => return None,
        })
    }
}

/// Java 26.3's painting variants (`data/minecraft/painting_variant`): name,
/// width and height in blocks, and whether the `placeable` tag lets a
/// painting item pick it. The art drawn for each is VoxelCraft's own.
pub const PAINTINGS: [(&str, u8, u8, bool); 51] = [
    ("alban", 1, 1, true),
    ("aztec", 1, 1, true),
    ("aztec2", 1, 1, true),
    ("backyard", 3, 4, true),
    ("baroque", 2, 2, true),
    ("bomb", 1, 1, true),
    ("bouquet", 3, 3, true),
    ("burning_skull", 4, 4, true),
    ("bust", 2, 2, true),
    ("cavebird", 3, 3, true),
    ("changing", 4, 2, true),
    ("cotan", 3, 3, true),
    ("courbet", 2, 1, true),
    ("creebet", 2, 1, true),
    ("dennis", 3, 3, true),
    ("donkey_kong", 4, 3, true),
    ("earth", 2, 2, false),
    ("endboss", 3, 3, true),
    ("fern", 3, 3, true),
    ("fighters", 4, 2, true),
    ("finding", 4, 2, true),
    ("fire", 2, 2, false),
    ("graham", 1, 2, true),
    ("humble", 2, 2, true),
    ("kebab", 1, 1, true),
    ("lowmist", 4, 2, true),
    ("match", 2, 2, true),
    ("meditative", 1, 1, true),
    ("orb", 4, 4, true),
    ("owlemons", 3, 3, true),
    ("passage", 4, 2, true),
    ("pigscene", 4, 4, true),
    ("plant", 1, 1, true),
    ("pointer", 4, 4, true),
    ("pond", 3, 4, true),
    ("pool", 2, 1, true),
    ("prairie_ride", 1, 2, true),
    ("sea", 2, 1, true),
    ("skeleton", 4, 3, true),
    ("skull_and_roses", 2, 2, true),
    ("stage", 2, 2, true),
    ("sunflowers", 3, 3, true),
    ("sunset", 2, 1, true),
    ("tides", 3, 3, true),
    ("unpacked", 4, 4, true),
    ("void", 2, 2, true),
    ("wanderer", 1, 2, true),
    ("wasteland", 1, 1, true),
    ("water", 2, 2, false),
    ("wind", 2, 2, false),
    ("wither", 2, 2, true),
];

/// `ItemFrame.NUM_ROTATIONS`.
pub const ROTATIONS: u8 = 8;
/// `BlockAttachedEntity.tick` checks its support every 100 ticks.
const CHECK_TICKS: u8 = 100;
/// `ArmorStand.hurtServer`: a second hit within 5 ticks breaks it.
const BREAK_WINDOW: u64 = 5;
/// The armor stand's size (`EntityType.ARMOR_STAND`: 0.5 x 1.975).
pub const STAND_SHAPE: Shape = Shape { half_width: 0.25, height: 1.975 };
/// Ticks an armor stand wobbles after a first hit (`ArmorStand.handleEntityEvent(32)`).
const WOBBLE_TICKS: u8 = 5;
/// v1.0 R15b: an armor stand's `MAX_HEALTH` (`LivingEntity` default 20).
pub const STAND_HEALTH: f32 = 20.0;

/// An item frame, painting or armor stand.
#[derive(Clone, Debug, PartialEq)]
pub struct Decor {
    /// v1.4 Track 5: command tags (`Entity.tags`), saved beside the record.
    pub tags: super::tags::Tags,
    pub map_data: super::flags::MapData,
    /// v1.6 Track 5: the score holder name (`getStringUUID`), given when a
    /// command first needs it ([`super::holder`]).
    pub uuid: super::holder::Uuid,
    pub kind: Kind,
    /// Hanging decorations: the cell in front of the face they hang on.
    pub cell: IVec3,
    /// Hanging decorations: out of the wall (frames any of six ways,
    /// paintings horizontal).
    pub facing: IVec3,
    /// Armor stands: the feet.
    pub pos: DVec3,
    pub previous_pos: DVec3,
    /// In blocks per game tick, like LivingEntity.travel.
    pub(super) vel: DVec3,
    options: Option<Box<Settings>>,
    /// v1.0 final F9: an armor stand's `fallDistance` (not saved), for
    /// powder snow.
    pub(super) fall_distance: f64,
    /// Armor stands: Java's yaw in degrees (0 faces south, +Z).
    pub yaw: f32,
    /// What an item frame holds, turned `rotation` eighths of a turn.
    pub item: Option<Stack>,
    pub rotation: u8,
    /// An armor stand's equipment, indexed by [`ArmorPiece`].
    pub armor: [Option<Stack>; 4],
    check: u8,
    last_hit: Option<u64>,
    /// Ticks of stand wobble or mannequin hurt flash. The latter lasts
    /// for the ten ticks in which only a harder hit can deal more damage.
    pub wobble: u8,
    /// A mannequin's last hit, before armor. Like its hurt time, not saved.
    last_hurt: f32,
    pub sky_light: f32,
    pub block_light: f32,
    /// v1.14 Track 19: a painting's own light, sky and block, in front of
    /// each block of it, from the viewer's left and the bottom
    /// (`PaintingRenderer`'s `lightCoordsPerBlock`; not saved).
    lights: Vec<[u8; 2]>,
    /// v1.0 second gap round R8b: an armor stand's ticks until it can use a
    /// portal again (`Entity.portalCooldown`), saved as Java's
    /// `PortalCooldown` (the record's `pc=` tail, written while it runs).
    pub portal_cooldown: u16,
    /// v1.0 R15b (AUT-01b): an armor stand's health (`LivingEntity`, 20)
    /// and `remainingFireTicks` (-1 fresh, burning above 0), both saved
    /// (Java's `Health` and `Fire`).
    pub health: f32,
    pub fire: i32,
}

/// The damage state needed for both live hits and the arrow pass's prediction.
/// A mannequin's equipment doesn't wear on impact (`LivingEntity.hurtArmor`).
#[derive(Clone, Copy, Debug)]
pub(super) struct MannequinHealth {
    pub health: f32,
    cooldown: u8,
    last_hurt: f32,
    points: u32,
    toughness: f32,
    enchantment_multiplier: f32,
}

impl MannequinHealth {
    fn new(d: &Decor, cause: Cause) -> Self {
        let worn = || d.armor.iter().flatten().filter_map(Stack::as_armor);
        Self {
            health: d.health,
            cooldown: d.wobble,
            last_hurt: d.last_hurt,
            points: worn().map(|(piece, material)| u32::from(material.defense(piece))).sum(),
            toughness: worn().map(|(_, material)| material.toughness()).sum(),
            enchantment_multiplier: crate::enchant::protect(1., &d.armor, cause),
        }
    }

    /// Java 26.4.1 `Mannequin` inherits `LivingEntity.hurtServer` through
    /// `Avatar`. Compare raw hits before armor and enchantment reductions.
    pub(super) fn hurt(&mut self, amount: f32, cause: Cause) -> Effect {
        let damage = if self.cooldown > 0 && !cause.is(DamageTag::BypassesCooldown) {
            if amount <= self.last_hurt {
                return Effect::Refused;
            }
            amount - self.last_hurt
        } else {
            self.cooldown = super::mob::COOLDOWN_HALF;
            amount
        };
        self.last_hurt = amount;
        let (amount, _) = crate::simulation::damage::after_armor(damage, cause, self.points, self.toughness);
        self.health -= amount * self.enchantment_multiplier;
        if self.health > 0. { Effect::HurtMannequin } else { Effect::Broken(Kind::Mannequin) }
    }
}

impl Decor {
    fn hurt_mannequin(&mut self, amount: f32, cause: Cause) -> Effect {
        let mut state = MannequinHealth::new(self, cause);
        let effect = state.hurt(amount, cause);
        self.health = state.health;
        self.wobble = state.cooldown;
        self.last_hurt = state.last_hurt;
        effect
    }

    fn refuses_hit(&self, creative: bool) -> bool {
        self.kind == Kind::Stand && self.map_data.has(Flag::Invisible)
            || !creative && self.map_data.has(Flag::Invulnerable)
    }

    /// v0.17 Track C2: an armour stand a dispenser sets in `cell`
    /// (`EntityType.spawn` without a vertical offset) facing `yaw`.
    pub fn dispensed_stand(cell: IVec3, yaw: f32) -> Self {
        let mut d = Decor::new(Kind::Stand, cell, IVec3::Y);
        d.yaw = yaw;
        d
    }

    pub(crate) fn new(kind: Kind, cell: IVec3, facing: IVec3) -> Self {
        let pos = cell.as_dvec3() + DVec3::new(0.5, 0.0, 0.5);
        Decor {
            tags: Default::default(),
            map_data: Default::default(),
            uuid: Default::default(),
            kind,
            cell,
            facing,
            pos,
            previous_pos: pos,
            vel: DVec3::ZERO,
            options: None,
            fall_distance: 0.0,
            yaw: 0.0,
            item: None,
            rotation: 0,
            armor: [None; 4],
            check: 0,
            last_hit: None,
            wobble: 0,
            last_hurt: 0.,
            sky_light: 1.0,
            block_light: 0.0,
            lights: Vec::new(),
            portal_cooldown: 0,
            health: STAND_HEALTH,
            fire: -1,
        }
    }

    /// v1.0 R15b: `Entity.isOnFire`.
    pub fn burning(&self) -> bool {
        self.fire > 0
    }

    /// LivingEntity.igniteForTicks scales the proposed duration by
    /// burning_time before Entity keeps the longer of the two burns.
    fn ignite_for_ticks(&mut self, ticks: i32) {
        let levels = crate::enchant::armor_levels(&self.armor, crate::enchant::Enchantment::FireProtection);
        let time = (1. - f64::from(0.15_f32) * f64::from(levels)).max(0.);
        self.fire = self.fire.max((f64::from(ticks) * time).ceil() as i32);
    }

    /// A structure's item frame at `cell`, facing `facing` out of the wall,
    /// holding `item` (`EndCityPieces.handleDataMarker("Elytra")`).
    pub(super) fn structure_frame(cell: IVec3, facing: IVec3, item: Stack) -> Self {
        let mut d = Decor::new(Kind::Frame { glow: false }, cell, facing);
        d.item = Some(item);
        d
    }

    pub fn is_hanging(&self) -> bool {
        matches!(self.kind, Kind::Frame { .. } | Kind::Painting(_))
    }

    /// ItemFrame.getVisualRotationYInDegrees in the game's +X yaw
    /// convention. The frame's centre is slightly behind its sprite.
    pub fn frame_dial(&self, level: crate::item::Dial) -> crate::item::Dial {
        let quarters = match self.facing {
            IVec3::Z | IVec3::Y => -1,
            IVec3::NEG_Z | IVec3::NEG_Y => 1,
            IVec3::X => 2,
            _ => 0,
        };
        let eighths = 2 * quarters + i32::from(self.rotation);
        let (lo, hi) = self.aabb();
        level.on_entity((lo + hi) * 0.5, eighths as f32 * std::f32::consts::FRAC_PI_4)
    }

    /// v1.14 Track 19: lights it for a view `alpha` of the way through the
    /// tick: at a frame's cell, before each block of a painting
    /// (`PaintingRenderer.extractRenderState`), at a stand's eyes, 1.7775
    /// up, a burning one's block light full (`getBlockLightLevel`).
    pub(super) fn settle_light(&mut self, light: impl Fn(DVec3) -> (f32, f32), alpha: f64) {
        let at = match self.kind {
            Kind::Stand | Kind::Mannequin => self.previous_pos.lerp(self.pos, alpha) + DVec3::Y * self.eye_height(),
            _ => self.cell.as_dvec3() + DVec3::splat(0.5),
        };
        (self.sky_light, self.block_light) = light(at);
        if self.burning() || self.map_data.has(Flag::HasVisualFire) {
            self.block_light = 1.0;
        }
        let Kind::Painting(v) = self.kind else { return };
        let (_, w, h, _) = PAINTINGS[v as usize % PAINTINGS.len()];
        let (min, max) = self.aabb();
        let (middle, right) = ((min + max) * 0.5, (-self.facing.as_dvec3()).cross(DVec3::Y));
        let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0) as u8;
        self.lights.clear();
        self.lights.extend((0..usize::from(w) * usize::from(h)).map(|i| {
            let (x, y) = ((i % usize::from(w)) as f64, (i / usize::from(w)) as f64);
            let off = right * (x + 0.5 - f64::from(w) / 2.0) + DVec3::Y * (y + 0.5 - f64::from(h) / 2.0);
            let (sky, block) = light(middle + off);
            [byte(sky), byte(block)]
        }));
    }

    /// Width and height of the hanging shape in blocks.
    fn size(&self) -> (f64, f64) {
        match self.kind {
            Kind::Painting(v) => {
                let (_, w, h, _) = PAINTINGS[v as usize % PAINTINGS.len()];
                (w as f64, h as f64)
            }
            _ => (0.75, 0.75),
        }
    }

    /// The bounding box (Java's `calculateBoundingBox`, and the pop box).
    pub fn aabb(&self) -> (DVec3, DVec3) {
        if !self.is_hanging() {
            return self.living_shape().aabb(self.pos);
        }
        let f = self.facing.as_dvec3();
        let mut centre = self.cell.as_dvec3() + DVec3::splat(0.5) - f * 0.46875;
        let (w, h) = self.size();
        let mut half = DVec3::splat(0.0);
        if let Kind::Painting(_) = self.kind {
            // `offsetForPaintingSize`: even sizes sit half a block over,
            // counterclockwise and up.
            let ccw = ccw(self.facing).as_dvec3();
            centre += ccw * offset(w) + DVec3::Y * offset(h);
            half += ccw.abs() * (w / 2.0) + DVec3::Y * (h / 2.0);
        } else {
            half = (DVec3::ONE - f.abs()) * (w / 2.0);
        }
        half += f.abs() * 0.03125;
        (centre - half, centre + half)
    }

    /// `HangingEntity.survives` (frames: `ItemFrame.survives`): nothing
    /// solid in the way, every block behind solid (or, on a side wall,
    /// a repeater or comparator), and no overlap with another
    /// decoration facing the same way (paintings: nor another painting).
    pub fn survives<W: BlockSource + ?Sized>(&self, world: &W, others: &[Decor]) -> bool {
        if !self.is_hanging() || self.settings().fixed {
            return true;
        }
        let (min, max) = self.aabb();
        if physics::box_overlaps_solid(world, min, max) {
            return false;
        }
        let back = self.facing.as_dvec3() * -0.5;
        let (lo, hi) = ((min + back + DVec3::splat(1e-7)).floor(), (max + back - DVec3::splat(1e-7)).floor());
        let frame = matches!(self.kind, Kind::Frame { .. });
        for y in lo.y as i32..=hi.y as i32 {
            for z in lo.z as i32..=hi.z as i32 {
                for x in lo.x as i32..=hi.x as i32 {
                    let Some(b) = world.block(IVec3::new(x, y, z)) else { return false };
                    let diode = self.facing.y == 0 && is_diode(b);
                    if !crate::world::solid::is_solid(b) && !diode {
                        return false;
                    }
                }
            }
        }
        // `canCoexist`: frames tolerate other kinds facing elsewhere.
        !others.iter().any(|o| {
            o.is_hanging()
                && !std::ptr::eq(o, self)
                && (o.facing == self.facing || (!frame && discriminant(o.kind) == discriminant(self.kind)))
                && overlaps(o.aabb(), (min, max))
        })
    }

    fn serialize(&self) -> String {
        self.serialize_with(true)
    }

    fn serialize_with(&self, save: bool) -> String {
        let (c, f) = (self.cell, self.facing);
        let mut record = match self.kind {
            Kind::Frame { glow } => format!(
                "F,{},{},{},{},{},{},{},{},{}",
                glow as u8,
                c.x,
                c.y,
                c.z,
                f.x,
                f.y,
                f.z,
                self.rotation,
                stack_to_string(self.item)
            ),
            Kind::Painting(v) => {
                format!("P,{},{},{},{},{},{}", c.x, c.y, c.z, f.x, f.z, PAINTINGS[v as usize % PAINTINGS.len()].0)
            }
            Kind::Stand | Kind::Mannequin => {
                let p = self.pos;
                let kind = if self.kind == Kind::Mannequin { "M" } else { "S" };
                let a = self.armor.map(stack_to_string);
                // v1.0 R15b: health and fire ticks appended (old records
                // have neither and load fresh), before R8b's cooldown tail.
                format!(
                    "{kind},{:.3},{:.3},{:.3},{},{},{},{},{},{},{}",
                    p.x, p.y, p.z, self.yaw, a[0], a[1], a[2], a[3], self.health, self.fire
                )
            }
        };
        if save {
            record.push_str(&super::portal_travel::cooldown_field(self.portal_cooldown));
        }
        if let Some(options) = &self.options {
            options.append(self.kind, &mut record);
        }
        let data = if save { self.map_data } else { self.map_data.visual() };
        record + &data.field()
    }

    pub(super) fn deserialize(text: &str) -> Option<Decor> {
        let mut f: Vec<&str> = text.split(',').collect();
        let uuid = super::flags::MapData::take_outline(&mut f);
        let data = super::flags::MapData::take_field(&mut f);
        let options = f.last().and_then(|s| s.strip_prefix("options="));
        if options.is_some() {
            f.pop();
        }
        let cooldown = super::portal_travel::take_cooldown_field(&mut f);
        let int = |i: usize| f.get(i).and_then(|s| s.parse::<i32>().ok());
        let ivec = |i: usize| Some(IVec3::new(int(i)?, int(i + 1)?, int(i + 2)?));
        let mut decor = match *f.first()? {
            "F" if f.len() == 10 => {
                let facing = ivec(5)?;
                if !is_unit(facing) {
                    return None;
                }
                let mut d = Decor::new(Kind::Frame { glow: int(1)? != 0 }, ivec(2)?, facing);
                d.rotation = (int(8)?.rem_euclid(ROTATIONS as i32)) as u8;
                d.item = stack_from_str(f[9])?;
                Some(d)
            }
            "P" if f.len() == 7 => {
                let facing = IVec3::new(int(4)?, 0, int(5)?);
                let v = PAINTINGS.iter().position(|p| p.0 == f[6])?;
                let cell = ivec(1)?;
                is_unit(facing).then(|| Decor::new(Kind::Painting(v as u8), cell, facing))
            }
            "S" | "M" if f.len() == 9 || f.len() == 11 => {
                let num = |i: usize| f.get(i).and_then(|s| s.parse::<f64>().ok()).filter(|v| v.is_finite());
                let pos = DVec3::new(num(1)?, num(2)?, num(3)?);
                let kind = if f[0] == "M" { Kind::Mannequin } else { Kind::Stand };
                let mut d = Decor::new(kind, pos.floor().as_ivec3(), IVec3::Y);
                (d.pos, d.previous_pos, d.yaw) = (pos, pos, num(4)? as f32);
                for i in 0..4 {
                    // An unreadable slot is lost on its own, not the whole stand.
                    d.armor[i] = stack_from_str(f[5 + i]).flatten();
                }
                if f.len() == 11 {
                    d.health = num(9).filter(|h| *h > 0.0).map_or(STAND_HEALTH, |h| (h as f32).min(STAND_HEALTH));
                    d.fire = int(10).unwrap_or(-1).clamp(i16::MIN as i32, i16::MAX as i32);
                }
                Some(d)
            }
            _ => None,
        }?;
        decor.options = options.and_then(|s| Settings::from_record(decor.kind, s));
        decor.map_data = data;
        decor.uuid = uuid;
        decor.portal_cooldown = cooldown.unwrap_or(0);
        Some(decor)
    }
}

fn discriminant(k: Kind) -> u8 {
    match k {
        Kind::Frame { .. } => 0,
        Kind::Painting(_) => 1,
        Kind::Stand => 2,
        Kind::Mannequin => 3,
    }
}

fn is_unit(v: IVec3) -> bool {
    v.abs().element_sum() == 1
}

fn overlaps(a: (DVec3, DVec3), b: (DVec3, DVec3)) -> bool {
    a.0.cmplt(b.1).all() && a.1.cmpgt(b.0).all()
}

/// `Direction.getCounterClockWise` about the vertical axis.
fn ccw(f: IVec3) -> IVec3 {
    IVec3::new(f.z, 0, -f.x)
}

/// `Painting.offsetForPaintingSize`.
fn offset(size: f64) -> f64 {
    if size as i32 % 2 == 0 { 0.5 } else { 0.0 }
}

/// `DiodeBlock.isDiode`: repeaters and comparators.
fn is_diode(b: Block) -> bool {
    use crate::world::redstone_blocks::{Component, component};
    matches!(component(b), Some(Component::Repeater { .. } | Component::Comparator { .. }))
}

/// The armor stand slot a stack goes to (`getEquipmentSlotForItem`): armor
/// its piece, the elytra the chest (v1.14 Track 19), a carved pumpkin or a
/// head the head; `None` for anything else (the hands, which item-placed
/// stands don't show).
pub fn stand_slot(stack: &Stack) -> Option<ArmorPiece> {
    stack.wear_slot_of("armor_stand")
}

/// `ArmorStand.getClickedSlot`: the slot whose height band `y` (above the
/// feet) falls in, among the filled ones.
fn clicked_slot_at(armor: &[Option<Stack>; 4], y: f64, small: bool) -> Option<ArmorPiece> {
    let has = |p: ArmorPiece| armor[p as usize].is_some();
    let feet = if small { 0.1..0.9 } else { 0.1..0.55 };
    let chest = if small { 1.2..1.9 } else { 0.9..1.6 };
    let legs = if small { 0.4..1.4 } else { 0.4..1.2 };
    if feet.contains(&y) && has(ArmorPiece::Boots) {
        Some(ArmorPiece::Boots)
    } else if chest.contains(&y) && has(ArmorPiece::Chestplate) {
        Some(ArmorPiece::Chestplate)
    } else if legs.contains(&y) && has(ArmorPiece::Leggings) {
        Some(ArmorPiece::Leggings)
    } else if y >= 1.6 && has(ArmorPiece::Helmet) {
        Some(ArmorPiece::Helmet)
    } else {
        None
    }
}

/// What a use or hit on a decoration did, for adapters' sounds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    Placed(Kind),
    /// An item went into a frame (`ITEM_FRAME_ADD_ITEM`; a glow frame's own).
    ItemAdded {
        glow: bool,
    },
    ItemRotated {
        glow: bool,
    },
    ItemRemoved {
        glow: bool,
    },
    Broken(Kind),
    /// A first hit on an armor stand.
    Wobbled,
    HurtMannequin,
    /// An armor stand took or gave a piece; the item it now wears there
    /// (v1.0 second gap round R16: its equip sound).
    Equipped(Option<Item>),
    /// The decoration took the click but nothing happened (Java's `FAIL`).
    Refused,
}

impl Effect {
    /// Direct and sweeping hits use the same vibration rules. A weaker
    /// hit during a mannequin's cooldown produces no damage event.
    pub(crate) fn damage_event(self) -> Option<GameEvent> {
        match self {
            Self::Broken(_) => Some(GameEvent::EntityDie),
            Self::ItemRemoved { .. } => Some(GameEvent::BlockChange),
            Self::Wobbled | Self::HurtMannequin => Some(GameEvent::EntityDamage),
            _ => None,
        }
    }
}

impl Entities {
    /// The nearest decoration the ray hits within `reach`, with the distance.
    pub fn decor_ray(&self, eye: DVec3, dir: DVec3, reach: f64) -> Option<(usize, f64)> {
        let dir = dir.normalize_or_zero();
        if dir == DVec3::ZERO {
            return None;
        }
        self.decor
            .iter()
            .enumerate()
            .filter(|(_, d)| !d.settings().marker)
            .filter_map(|(i, d)| {
                let (min, max) = d.aabb();
                physics::ray_aabb(eye, dir, min, max).filter(|t| *t <= reach).map(|t| (i, t))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
    }

    /// `HangingEntityItem.useOn` and `ArmorStandItem.useOn`: places the
    /// decoration `item` makes against the face `normal` of `pos`. `players`
    /// are the feet of every player (they block armor stands). `None` when
    /// `item` places nothing; `Some(None)` when it can't go there.
    #[allow(clippy::too_many_arguments)]
    pub fn place_decor<W: BlockSource + ?Sized>(
        &mut self,
        world: &W,
        item: Item,
        pos: IVec3,
        normal: IVec3,
        player_yaw: f32,
        players: &[DVec3],
    ) -> Option<Option<Effect>> {
        let kind = Kind::from_item(item)?;
        if !is_unit(normal) {
            return Some(None);
        }
        if kind == Kind::Stand {
            if normal == IVec3::NEG_Y {
                return Some(None);
            }
            // `BlockPlaceContext`: a replaceable block clicked is replaced.
            let cell = if world.block(pos).is_some_and(Block::is_replaceable) { pos } else { pos + normal };
            let feet = cell.as_dvec3() + DVec3::new(0.5, 0.0, 0.5);
            let (min, max) = STAND_SHAPE.aabb(feet);
            let player = crate::player::SHAPE;
            let crowded = players.iter().any(|&p| overlaps(player.aabb(p), (min, max)))
                || self.mobs.iter().any(|m| m.alive() && overlaps(m.aabb(), (min, max)))
                || self.decor.iter().any(|d| overlaps(d.aabb(), (min, max)));
            if physics::box_overlaps_solid(world, min, max) || crowded {
                return Some(None);
            }
            let mut d = Decor::new(Kind::Stand, cell, IVec3::Y);
            // `Mth.floor((wrapDegrees(rotation - 180) + 22.5) / 45) * 45`.
            let wrapped = (player_yaw - 180.0 + 180.0).rem_euclid(360.0) - 180.0;
            d.yaw = ((wrapped + 22.5) / 45.0).floor() * 45.0;
            self.decor.push(d);
            return Some(Some(Effect::Placed(kind)));
        }
        // Paintings hang only on walls (`HangingEntity.setDirection`).
        if matches!(kind, Kind::Painting(_)) && normal.y != 0 {
            return Some(None);
        }
        let cell = pos + normal;
        if let Kind::Painting(_) = kind {
            // `Painting.create`: of the placeable variants that survive
            // here, the largest by area, chosen at random.
            let fits: Vec<(u8, u32)> = PAINTINGS
                .iter()
                .enumerate()
                .filter(|(_, p)| p.3)
                .map(|(i, p)| (i as u8, p.1 as u32 * p.2 as u32))
                .filter(|&(i, _)| Decor::new(Kind::Painting(i), cell, normal).survives(world, &self.decor))
                .collect();
            let Some(best) = fits.iter().map(|f| f.1).max() else { return Some(None) };
            let choices: Vec<u8> = fits.iter().filter(|f| f.1 == best).map(|f| f.0).collect();
            let v = choices[self.rng.next_int(choices.len() as u32) as usize];
            self.decor.push(Decor::new(Kind::Painting(v), cell, normal));
            return Some(Some(Effect::Placed(Kind::Painting(v))));
        }
        let d = Decor::new(kind, cell, normal);
        if !d.survives(world, &self.decor) {
            return Some(None);
        }
        self.decor.push(d);
        Some(Some(Effect::Placed(kind)))
    }

    /// Right-clicking a decoration (`ItemFrame.interact`,
    /// `ArmorStand.interactAt`) with the stack in `slot`. `None` when the
    /// ray hits none or the click passes.
    pub fn use_decor(
        &mut self,
        eye: DVec3,
        dir: DVec3,
        reach: f64,
        inventory: &mut Inventory,
        slot: usize,
        creative: bool,
    ) -> Option<(DVec3, Effect)> {
        let (i, t) = self.decor_ray(eye, dir, reach)?;
        let at = eye + dir.normalize_or_zero() * t;
        let held = inventory.get(slot);
        let d = &mut self.decor[i];
        let result = match d.kind {
            Kind::Frame { .. } if d.settings().fixed => Some((at, Effect::Refused)),
            Kind::Frame { glow } if d.item.is_some() => {
                d.rotation = (d.rotation + 1) % ROTATIONS;
                Some((at, Effect::ItemRotated { glow }))
            }
            Kind::Frame { glow } => {
                let stack = held?;
                d.item = Some(Stack { count: 1, ..stack });
                if !creative {
                    inventory.take_one(slot);
                }
                Some((at, Effect::ItemAdded { glow }))
            }
            Kind::Painting(_) | Kind::Mannequin => None,
            Kind::Stand => {
                // EquipmentSlot.filterFlag maps the hands to 0 and 5,
                // and the armor slots from feet (1) to head (4).
                let y = (at.y - d.pos.y) * if d.settings().small { 2. } else { 1. };
                let piece = match held {
                    Some(s) => stand_slot(&s),
                    None => clicked_slot_at(&d.armor, y, d.settings().small),
                };
                let disabled = d.settings().disabled_slots;
                let (target, bit) = if let Some(piece) = piece {
                    (&mut d.armor[piece as usize], 4 - piece as usize)
                } else if d.settings().show_arms {
                    let off = held.is_none() && d.settings().hands[0].is_none() && d.settings().hands[1].is_some();
                    (&mut d.settings_mut().hands[usize::from(off)], if off { 5 } else { 0 })
                } else if held.is_some() {
                    return Some((at, Effect::Refused));
                } else {
                    return None;
                };
                let worn = *target;
                if held.is_none() && worn.is_none() {
                    return None;
                }
                let mask = 1 << bit;
                let restriction = if worn.is_some() { 8 } else { 16 };
                if disabled & (mask | (mask << restriction)) != 0 {
                    return Some((at, Effect::Refused));
                }
                // `ArmorStand.swapItem`.
                match held {
                    Some(s) if creative && worn.is_none() => *target = Some(Stack { count: 1, ..s }),
                    Some(s) if s.count > 1 => {
                        if worn.is_some() {
                            return Some((at, Effect::Refused));
                        }
                        *target = Some(Stack { count: 1, ..s });
                        inventory.take_one(slot);
                    }
                    _ => {
                        *target = held;
                        inventory.slots[slot] = worn;
                    }
                }
                Some((at, Effect::Equipped(target.map(|s| s.item))))
            }
        }?;
        if !d.map_data.has(Flag::Silent) {
            self.pending_sounds.push(super::EntityEvent::Sound { sound: super::MobSound::Decor(result.1), pos: at });
        }
        Some(result)
    }

    /// Punching the decoration under the crosshair (`ItemFrame.hurtServer`,
    /// `HangingEntity`'s break, `ArmorStand.hurtServer`). Creative players
    /// break without drops.
    pub fn hurt_decor(&mut self, eye: DVec3, dir: DVec3, reach: f64, creative: bool) -> Option<(DVec3, Effect)> {
        self.hurt_decor_by(eye, dir, reach, creative, 1.)
    }

    pub(crate) fn hurt_decor_by(
        &mut self,
        eye: DVec3,
        dir: DVec3,
        reach: f64,
        creative: bool,
        damage: f32,
    ) -> Option<(DVec3, Effect)> {
        let (i, t) = self.decor_ray(eye, dir, reach)?;
        if self.decor[i].refuses_hit(creative) {
            return None;
        }
        let at = eye + dir.normalize_or_zero() * t;
        Some(self.hurt_decor_at(i, at, creative, damage))
    }

    /// v1.0 second gap round R3: `Player.doSweepAttack` on armor stands
    /// (living entities that aren't markers): each stand whose box meets `target_box` grown by
    /// (1, 0.25, 1), within three blocks of the attacker's feet `origin`,
    /// takes the swept player hit as `ArmorStand.hurtServer` does: it
    /// wobbles, or breaks on a second hit within five ticks or from a
    /// creative player. Returns each stand's position and what the hit did.
    pub fn sweep_stands(&mut self, target_box: (DVec3, DVec3), origin: DVec3, creative: bool) -> Vec<(DVec3, Effect)> {
        use crate::knockback::{SWEEP_RANGE_SQR, in_sweep_box};
        let mut swept: Vec<usize> = (0..self.decor.len())
            .filter(|&i| {
                let d = &self.decor[i];
                !d.is_hanging() && !d.settings().marker && !d.refuses_hit(creative)
                    && in_sweep_box(target_box, d.aabb())
                    && d.pos.distance_squared(origin) < SWEEP_RANGE_SQR
                    // The struck stand itself isn't swept (`nearby != entity`).
                    && d.aabb() != target_box
            })
            .collect();
        // Breaking removes stands, so the later ones go first.
        swept.reverse();
        swept.into_iter().map(|i| self.hurt_decor_at(i, self.decor[i].pos, creative, 1.)).collect()
    }

    /// Player sweeps around a mob, another player or a nonliving target.
    pub fn sweep_stands_by(&mut self, target_box: (DVec3, DVec3), origin: DVec3, creative: bool, source: EventSource) {
        for (at, effect) in self.sweep_stands(target_box, origin, creative) {
            if let Some(event) = effect.damage_event() {
                self.sculk.post(at, event, source, None);
            }
        }
    }

    /// [`Entities::hurt_decor`] on decoration `i`, struck at `at`.
    fn hurt_decor_at(&mut self, i: usize, at: DVec3, creative: bool, damage: f32) -> (DVec3, Effect) {
        let effect = self.damage_decor(i, creative, damage, Cause::PLAYER_ATTACK);
        if effect != Effect::Refused && !self.decor[i].map_data.has(Flag::Silent) {
            self.pending_sounds.push(super::EntityEvent::Sound { sound: super::MobSound::Decor(effect), pos: at });
        }
        if matches!(effect, Effect::Broken(_)) {
            self.decor.swap_remove(i);
        }
        (at, effect)
    }

    /// The command runner defers actual removal until all selected list
    /// indices are finished. Ordinary attacks remove it immediately above.
    pub(super) fn damage_decor(&mut self, i: usize, creative: bool, damage: f32, cause: Cause) -> Effect {
        let now = self.decor_clock;
        // v1.0 R2: an armor stand pops its item and equipment
        // (`Block.popResource`, `block_drops`); frames and paintings follow
        // `entity_drops`.
        let d = &mut self.decor[i];
        let blast = cause.is(DamageTag::IsExplosion);
        let bypass = cause.is(DamageTag::BypassesInvulnerability);
        if bypass && d.kind == Kind::Stand {
            // ArmorStand.hurtServer kills even invisible marker stands
            // without dropping the stand or its equipment.
            return Effect::Broken(d.kind);
        }
        if !bypass && (d.refuses_hit(creative) || d.settings().marker || d.settings().fixed && !creative) {
            return Effect::Refused;
        }
        let drop_self = match d.kind {
            // LivingEntity.dropEquipment is empty. Only armor stands
            // explicitly pop their equipment when broken.
            Kind::Mannequin => return d.hurt_mannequin(damage, cause),
            Kind::Frame { glow } if d.item.is_some() && !d.settings().fixed && !blast => {
                self.pop_frame(i, !creative && self.entity_drops);
                return Effect::ItemRemoved { glow };
            }
            Kind::Stand if blast => false,
            Kind::Stand => {
                let ignites = cause.is(DamageTag::IgnitesArmorStands);
                if ignites && d.fire <= 0 {
                    d.ignite_for_ticks(100);
                    return Effect::Wobbled;
                }
                if ignites || cause.is(DamageTag::BurnsArmorStands) && d.health > 0.5 {
                    d.health -= if ignites { 0.15 } else { 4. };
                    if d.health > 0.5 {
                        return Effect::Wobbled;
                    }
                    false
                } else if cause.is(DamageTag::AlwaysKillsArmorStands) {
                    true
                } else {
                    if !cause.is(DamageTag::CanBreakArmorStand) {
                        return Effect::Refused;
                    }
                    if !creative && d.last_hit.is_none_or(|last| now.saturating_sub(last) > BREAK_WINDOW) {
                        d.last_hit = Some(now);
                        d.wobble = WOBBLE_TICKS;
                        return Effect::Wobbled;
                    }
                    true
                }
            }
            _ => true,
        };
        let kind = d.kind;
        // `ArmorStand.showBreakingParticles`: oak from two thirds up it.
        if kind == Kind::Stand && drop_self {
            let shape = d.living_shape();
            let (width, height) = (shape.half_width * 2., shape.height);
            self.particles.push(crate::particles::Request::Blocks {
                pos: d.pos + DVec3::Y * height * 2.0 / 3.0,
                block: Block::PLANKS,
                count: 10,
                spread: DVec3::new(width, height, width) / 4.0,
                speed: 0.05,
            });
        }
        // Fire and blast damage use brokenByAnything even when the
        // source is credited to a creative player.
        if !creative || !drop_self {
            self.release_decor(i, drop_self);
        }
        Effect::Broken(kind)
    }

    /// Damage outside the player and command adapters. The caller removes
    /// broken entries once it is safe to change the decoration indices.
    fn hit_decor_from(&mut self, i: usize, damage: f32, cause: Cause, source: EventSource) -> Effect {
        let health = self.decor[i].health;
        let effect = self.apply_decor_hit(i, damage, cause);
        if effect == Effect::Wobbled && cause.is(DamageTag::IsFire) && self.decor[i].health == health {
            return effect;
        }
        if let Some(event) = effect.damage_event() {
            self.post_decor_event(i, event, source);
        }
        effect
    }

    fn apply_decor_hit(&mut self, i: usize, damage: f32, cause: Cause) -> Effect {
        let effect = self.damage_decor(i, cause.creative_player, damage, cause);
        if effect == Effect::Broken(Kind::Stand) && !self.decor[i].map_data.has(Flag::Silent) {
            let sound = super::MobSound::DecorBroken(Kind::Stand);
            self.pending_sounds.push(super::EntityEvent::Sound { sound, pos: self.decor[i].pos });
        }
        effect
    }

    fn pop_frame(&mut self, i: usize, drops: bool) {
        let d = &mut self.decor[i];
        if let Some(stack) = d.item.take()
            && drops
            && (d.settings().drop_chance >= 1. || self.rng.next_f32() < d.settings().drop_chance)
        {
            self.items.push(ItemEntity::new(stack, drop_spot(d), DVec3::ZERO, 0.5, &mut self.rng));
        }
    }

    /// Vehicles, cushions and decorations for arrows to hit this tick.
    pub(super) fn arrow_targets(&self) -> Vec<super::projectile::ArrowTarget> {
        use super::projectile::{ArrowTarget, MannequinHits, Struck};
        // `BlockAttachedEntity` and `ArmorStand` refuse a mob's damage without
        // mobGriefing; a framed item still pops out first (`ItemFrame.hurtServer`).
        let carts = self.minecarts.iter().map(|c| {
            let (min, max) = c.aabb();
            let mob_proof = c.kind.cushion().is_some() && !self.villager_griefing;
            ArrowTarget {
                struck: Struck::Cart(c.id),
                key: c.id as u64,
                riders: [c.rider, c.second_rider],
                min,
                max,
                mob_proof,
                mannequin: None,
            }
        });
        let decor = self.decor.iter().enumerate().filter(|(_, d)| !d.settings().marker).map(|(i, d)| {
            let (min, max) = d.aabb();
            let framed = matches!(d.kind, Kind::Frame { .. }) && d.item.is_some();
            // Decorations have no ids: a hanging one is known by its cell and
            // facing, a stand by its position to a sixteenth.
            let at = if d.is_hanging() { d.cell } else { (d.pos * 16.0).floor().as_ivec3() };
            let key = 1 << 63
                | (at.x as u16 as u64) << 40
                | (at.y as u16 as u64) << 24
                | (at.z as u16 as u64) << 8
                | (d.facing.x + 1 + 3 * (d.facing.y + 1) + 9 * (d.facing.z + 1)) as u64;
            ArrowTarget {
                struck: Struck::Decor(i),
                key,
                riders: [None; 2],
                min,
                max,
                mob_proof: !framed && d.kind != Kind::Mannequin && !self.villager_griefing,
                mannequin: (d.kind == Kind::Mannequin).then(|| MannequinHits {
                    invulnerable: d.map_data.has(Flag::Invulnerable),
                    state: MannequinHealth::new(d, Cause::ARROW).into(),
                }),
            }
        });
        carts.chain(decor).collect()
    }

    /// Applies this tick's arrow hits on vehicles, cushions and decorations.
    /// A decoration hit by an arrow: a framed item pops out
    /// (`ItemFrame.hurtServer`), an empty frame or a painting breaks
    /// (`HangingEntity.hurtServer`), and an armor stand breaks at once
    /// (`ALWAYS_KILLS_ARMOR_STANDS`), dropping itself and what it wears.
    /// A creative player's arrow leaves no drops.
    pub(super) fn apply_entity_shots(&mut self, events: &mut [super::EntityEvent], ctx: &super::Ctx) {
        use super::projectile::{ProjectileHit, Struck};
        let mut decor = Vec::new();
        for e in events {
            let super::EntityEvent::EntityShot { struck, damage, projectile, owner, .. } = *e else {
                continue;
            };
            let player = super::saved_projectiles::player_of(owner);
            // v1.0 Track 9: the hit's game events name the shooter.
            let source = player.map_or(EventSource::NONE, |id| EventSource::player(id, false));
            match struck {
                Struck::Cart(id) => {
                    let creative =
                        player.is_some_and(|id| ctx.players.iter().any(|p| p.id == id && p.alive && !p.targetable));
                    let cause = match projectile {
                        ProjectileHit::Arrow { .. } => Cause::ARROW,
                        ProjectileHit::SmallFireball if owner.is_none() => Cause::UNATTRIBUTED_FIREBALL,
                        ProjectileHit::SmallFireball => Cause::BLAZE_FIREBALL,
                    };
                    let cause = Cause { by: owner, creative_player: creative, ..cause };
                    if let Some(blast) = self.shoot_cart(id, damage, cause, Some(projectile)) {
                        // Dispatch at the shot's position in this update's
                        // event stream, even if carts have already ticked.
                        *e = blast;
                    }
                }
                Struck::Decor(i) => decor.push((i, damage, projectile.burning(), player, source)),
            }
        }
        // Highest index first, so `swap_remove` never moves one still to come.
        decor.sort_by_key(|hit| std::cmp::Reverse(hit.0));
        for hits in decor.chunk_by(|a, b| a.0 == b.0) {
            let i = hits[0].0;
            let Some(d) = self.decor.get(i) else { continue };
            if d.settings().fixed || d.settings().marker {
                continue;
            }
            for &(_, damage, burning, owner, source) in hits {
                let cause = super::projectile::arrow_cause(owner, ctx);
                match self.hit_decor_from(i, damage, cause, source) {
                    Effect::Broken(_) => {
                        self.decor.swap_remove(i);
                        break;
                    }
                    Effect::ItemRemoved { .. } => break,
                    Effect::HurtMannequin if burning => self.decor[i].ignite_for_ticks(100),
                    _ => {}
                }
            }
        }
    }

    /// `ArmorStand.brokenByPlayer` and `brokenByAnything` both use
    /// `Block.popResource` (block_drops). Only hanging entities use entity_drops.
    fn release_decor(&mut self, i: usize, drop_self: bool) {
        let d = &self.decor[i];
        if d.kind == Kind::Stand && self.block_drops {
            let cell = d.pos.floor().as_ivec3();
            if drop_self {
                let stand = Stack { name: d.map_data.name, ..Stack::new(Item::ARMOR_STAND, 1) };
                self.items.push(super::item::block_drop(stand, cell, &mut self.rng));
            }
            for &stack in d.settings().hands.iter().chain(d.armor.iter().rev()).flatten() {
                if !stack.active_enchants().has(crate::enchant::Enchantment::VanishingCurse) {
                    self.items.push(super::item::block_drop(stack, cell + IVec3::Y, &mut self.rng));
                }
            }
        } else if d.is_hanging() && self.entity_drops {
            if let Some(item) = d.kind.item() {
                self.items.push(ItemEntity::new(Stack::new(item, 1), drop_spot(d), DVec3::ZERO, 0.5, &mut self.rng));
            }
            self.pop_frame(i, true);
        }
    }

    /// One tick of every decoration in a ticking chunk. Defer removals
    /// until all hanging entities have checked the same set of neighbours.
    pub(super) fn tick_decor<W: super::MobWorld + ?Sized>(&mut self, world: &W) {
        self.decor_clock += 1;
        let mut gone = Vec::new();
        let solids = if self.decor.iter().any(|d| !d.is_hanging()) { self.collidable_boxes() } else { Vec::new() };
        for i in 0..self.decor.len() {
            let d = &mut self.decor[i];
            d.previous_pos = d.pos;
            let at = if d.is_hanging() { d.cell } else { d.pos.floor().as_ivec3() };
            if !world.entity_ticking(at) {
                continue;
            }
            let probe = if d.is_hanging() { d.cell.as_dvec3() + DVec3::splat(0.5) } else { d.pos + DVec3::Y };
            d.sky_light = super::sky_light(world, probe);
            d.block_light = world.block_light(probe.floor().as_ivec3()) as f32 / 15.0;
            if d.is_hanging() {
                d.portal_cooldown = d.portal_cooldown.saturating_sub(1);
                d.check += 1;
                if d.check >= CHECK_TICKS {
                    d.check = 0;
                    if !self.decor[i].survives(world, &self.decor) {
                        gone.push(i);
                    }
                }
                continue;
            }
            // Entity.baseTick burns before LivingEntity counts the cooldown
            // down. A stand turns this one point into four in hurtServer.
            let shape = d.living_shape();
            if d.fire > 0 {
                let burn = d.fire % 20 == 0 && !physics::touches_block(world, d.pos, shape, Block::is_lava);
                d.fire -= 1;
                if burn && self.decor_hazard(i, 1., Cause::ON_FIRE) {
                    gone.push(i);
                    continue;
                }
            }
            let d = &mut self.decor[i];
            d.wobble = d.wobble.saturating_sub(1);
            // LivingEntity.travel: gravity 0.08 and drag 0.98 a tick.
            let still = d.settings().immovable
                || d.settings().marker
                || d.kind == Kind::Stand && d.map_data.has(Flag::NoGravity);
            let mut vel = if still { DVec3::ZERO } else { d.vel };
            if !still && !d.map_data.has(Flag::NoGravity) {
                vel.y = (vel.y - 0.08) * 0.98;
            }
            let boots = d.armor[ArmorPiece::Boots as usize]
                .is_some_and(|s| s.item.as_armor() == Some((ArmorPiece::Boots, ArmorMaterial::Leather)));
            let context = Some(physics::CollisionContext::entity(d.pos.y, d.fall_distance, boots));
            let start = d.pos;
            let mut delta = vel;
            let (min, max) = shape.aabb(start);
            if let Some(stuck) = physics::stuck_multiplier(world, min, max, Some(at)) {
                delta *= stuck;
                vel = DVec3::ZERO;
                d.fall_distance = 0.;
            }
            let hit = physics::move_box_with(world, &mut d.pos, &mut vel, delta, shape, context, &solids);
            let drag = if hit.on_ground { 0.6 * 0.91 } else { 0.91 };
            d.vel = vel * DVec3::new(drag, 1., drag);
            let touched = super::projectile::touched_blocks(world, start, d.pos, shape.half_width, shape.height);
            d.fall_distance += (start.y - d.pos.y).max(0.);
            if d.fall_distance > 0. {
                if touched.water || world.block(d.pos.floor().as_ivec3()).is_some_and(Block::is_climbable) {
                    d.fall_distance = 0.;
                } else if touched.lava && physics::touches_block(world, start, shape, Block::is_lava) {
                    d.fall_distance *= 0.5;
                }
            }
            if let Some(slide) = physics::honey_slide(world, d.pos, shape, hit.on_ground, d.vel) {
                d.vel = slide;
                d.fall_distance = 0.;
                super::honey_effects(&mut self.rng, &mut self.particles, d.pos);
            }
            if physics::below_world(world, d.pos) {
                self.post_decor_event(i, GameEvent::EntityDie, EventSource::NONE);
                gone.push(i);
                continue;
            }
            if hit.on_ground {
                d.vel.y = 0.;
                let distance = std::mem::take(&mut d.fall_distance);
                if distance > 0. && self.land_decor(i, world, distance) {
                    gone.push(i);
                    continue;
                }
            }
            if self.decor_block_effects(i, world, shape, touched) {
                gone.push(i);
            }
        }
        for i in gone.into_iter().rev() {
            if self.decor[i].is_hanging() {
                if matches!(self.decor[i].kind, Kind::Frame { .. }) {
                    self.post_decor_event(i, GameEvent::BlockChange, EventSource::NONE);
                }
                self.release_decor(i, true);
            }
            self.decor.swap_remove(i);
        }
    }

    fn decor_hazard(&mut self, i: usize, damage: f32, cause: Cause) -> bool {
        matches!(self.hit_decor_from(i, damage, cause, EventSource::NONE), Effect::Broken(_))
    }

    /// LivingEntity.causeFallDamage plays a landing sound even for an
    /// armor stand, whose hurtServer then ignores the fall itself.
    fn land_decor<W: BlockSource + ?Sized>(&mut self, i: usize, world: &W, distance: f64) -> bool {
        use super::MobSound;
        use crate::datapack::game_tags::{EntityTag, entity_id};
        let d = &self.decor[i];
        let below = world.block(super::item::below_pos(d.pos));
        let Some(landing) = super::mob::hazards::landing(below) else { return false };
        // move_box_with stops the feet EPS above the surface. Count the
        // whole descent to the face before rounding Java's fall damage.
        let fallen = landing.fallen(distance + physics::EPS);
        let damage = crate::simulation::survival::scaled_fall_damage(fallen, landing.modifier);
        let id = if d.kind == Kind::Stand { "armor_stand" } else { "mannequin" };
        if damage <= 0. || entity_id(EntityTag::FallDamageImmune, id) == Some(true) {
            return false;
        }
        if !d.map_data.has(Flag::Silent) {
            let sound = if d.kind == Kind::Stand {
                MobSound::Event(crate::event_cues::Cue::ArmorStandFall)
            } else if damage > 4. {
                MobSound::NamedNeutral("entity.generic.big_fall")
            } else {
                MobSound::NamedNeutral("entity.generic.small_fall")
            };
            self.pending_sounds.push(super::EntityEvent::Sound { sound, pos: d.pos });
        }
        d.kind == Kind::Mannequin && self.decor_hazard(i, damage, landing.cause)
    }

    /// CampfireBlock hurts on contact. BaseFireBlock and LavaFluid
    /// ignite before their own hits, then water or rain puts the fire out.
    fn decor_block_effects<W: super::MobWorld + ?Sized>(
        &mut self,
        i: usize,
        world: &W,
        shape: Shape,
        touched: super::projectile::Touched,
    ) -> bool {
        let pos = self.decor[i].pos;
        let (min, max) = shape.aabb(pos);
        let campfire = crate::world::hazards::touching(world, min, max).campfire;
        if campfire > 0. && self.decor_hazard(i, campfire, Cause::CAMPFIRE) {
            return true;
        }
        if touched.fire {
            let d = &mut self.decor[i];
            if d.fire < 0 {
                d.fire += 1;
            }
            if d.fire >= 0 {
                d.ignite_for_ticks(160);
            }
            if self.decor_hazard(i, if touched.soul_fire { 2. } else { 1. }, Cause::IN_FIRE) {
                return true;
            }
        }
        if touched.lava {
            self.decor[i].ignite_for_ticks(300);
            let hit = self.hit_decor_from(i, 4., Cause::LAVA, EventSource::NONE);
            if hit != Effect::Refused && !self.decor[i].map_data.has(Flag::Silent) {
                let sound = super::MobSound::Event(crate::event_cues::Cue::GenericBurn);
                self.pending_sounds.push(super::EntityEvent::Sound { sound, pos });
            }
            if matches!(hit, Effect::Broken(_)) {
                return true;
            }
        }
        if touched.water || super::projectile::in_rain(world, pos, shape.height) {
            self.decor[i].fire = self.decor[i].fire.min(0);
        }
        false
    }

    /// The mob-griefing check in ArmorStand and BlockAttachedEntity
    /// doesn't apply to a mannequin, or to popping an item out of a frame.
    pub(super) fn mob_hurt_decor(&mut self, i: usize, damage: f32, source: EventSource) {
        let Some(d) = self.decor.get(i) else { return };
        let framed = matches!(d.kind, Kind::Frame { .. }) && d.item.is_some();
        if !self.villager_griefing && !framed && d.kind != Kind::Mannequin {
            return;
        }
        let cause = Cause::new(DamageType::Spear, "was speared");
        if matches!(self.hit_decor_from(i, damage, cause, source), Effect::Broken(_)) {
            self.decor.swap_remove(i);
        }
    }

    /// v1.0 Track 9: queues `event` at decoration `i`.
    fn post_decor_event(&mut self, i: usize, event: GameEvent, source: EventSource) {
        let pos = self.decor[i].pos;
        self.sculk.post(pos, event, source, None);
    }

    /// v1.0 final F7: a moving block reached hanging decoration `i`:
    /// `BlockAttachedEntity.move` kills it (`entity_die`) and drops its
    /// item, a frame's held item with it (`dropItem`, which posts a
    /// frame's `block_change`).
    pub(super) fn piston_break_decor(&mut self, i: usize) {
        if self.decor[i].settings().fixed {
            return;
        }
        let drops = self.entity_drops;
        self.post_decor_event(i, GameEvent::EntityDie, EventSource::NONE);
        // v1.0 final F9: `dropItem`'s break sound: a frame's always
        // (`ItemFrame.dropItem`), a painting's only under `doEntityDrops`
        // (`Painting.dropItem`).
        let kind = self.decor[i].kind;
        let frame = matches!(kind, Kind::Frame { .. });
        if (frame || drops) && !self.decor[i].map_data.has(Flag::Silent) {
            let pos = self.decor[i].pos;
            self.pending_sounds.push(super::EntityEvent::Sound { sound: super::MobSound::DecorBroken(kind), pos });
        }
        if frame {
            self.post_decor_event(i, GameEvent::BlockChange, EventSource::NONE);
        }
        self.release_decor(i, true);
        self.decor.swap_remove(i);
    }

    /// ServerExplosion.hurtEntities checks range at the feet and pushes
    /// from the eyes. Only a mannequin needs the expensive exposure rays:
    /// any blast damage breaks a vulnerable stand or hanging decoration.
    pub(super) fn blast_decor<W: BlockSource + ?Sized>(
        &mut self,
        world: &W,
        center: DVec3,
        power: f32,
        breaks_blocks: bool,
        source: EventSource,
    ) {
        let reach = f64::from(power) * 2.;
        for i in (0..self.decor.len()).rev() {
            let d = &self.decor[i];
            let mannequin = d.kind == Kind::Mannequin;
            if !mannequin && !(breaks_blocks || self.villager_griefing) {
                continue;
            }
            let (min, max) = d.aabb();
            let pos = if d.is_hanging() { (min + max) * 0.5 } else { d.pos };
            let distance = pos.distance(center);
            if distance > reach {
                continue;
            }
            let exposure = if mannequin { crate::world::explosion::seen_percent(world, center, min, max) } else { 1. };
            let Some((damage, impact)) = super::explosion_damage(power, distance, exposure) else { continue };
            if mannequin && !d.settings().immovable {
                let eye = d.pos + DVec3::Y * d.eye_height();
                let protection = crate::enchant::armor_levels(&d.armor, crate::enchant::Enchantment::BlastProtection);
                let resistance = (0.15 * f64::from(protection)).min(1.);
                self.decor[i].vel += (eye - center).normalize_or_zero() * (impact * (1. - resistance));
            }
            let effect = self.apply_decor_hit(i, damage, Cause::EXPLOSION);
            if let Effect::Broken(kind) = effect {
                // Java 26.4.1: kill/die name the decoration itself. It has
                // no EntityRef here. A warden ignores stands and dying
                // living entities, even for actuallyHurt's preceding event.
                let target = EventSource { untargetable: !self.decor[i].is_hanging(), ..EventSource::NONE };
                if mannequin {
                    self.sculk.post(pos, GameEvent::EntityDamage, target, None);
                }
                self.sculk.post(pos, GameEvent::EntityDie, target, None);
                if matches!(kind, Kind::Frame { .. }) {
                    // ItemFrame.dropItem posts even with entity_drops off.
                    self.sculk.post(pos, GameEvent::BlockChange, source, None);
                }
                self.decor.swap_remove(i);
            } else if effect == Effect::HurtMannequin {
                // A surviving mannequin also posts its own damage.
                self.sculk.post(pos, GameEvent::EntityDamage, EventSource::NONE, None);
            }
        }
    }

    /// Every item frame's comparator output (`ItemFrame.getAnalogOutput`:
    /// 0 empty, else the rotation plus one), by its cell and facing.
    pub fn frame_signals(&self) -> impl Iterator<Item = ((IVec3, IVec3), u8)> + '_ {
        self.decor.iter().filter(|d| matches!(d.kind, Kind::Frame { .. })).map(|d| {
            let signal = if d.item.is_some() { d.rotation % 8 + 1 } else { 0 };
            ((d.cell, d.facing), signal)
        })
    }

    /// Falling stalactites that landed this tick hurt the mobs in their cells.
    pub fn stalactite_hits(&mut self, hits: &[(IVec3, f32)]) {
        self.falling_block_hits(hits, crate::simulation::damage::Cause::FALLING_STALACTITE);
    }

    /// v1.0 R15b: falling blocks that landed this tick hurt the mobs in
    /// their cells with `cause` (`FallingBlockEntity.causeFallDamage`'s
    /// `falling_anvil` or `falling_stalactite`): worn armor, protection and
    /// a head item's quarter (`#damages_helmet`) see it.
    pub fn falling_block_hits(&mut self, hits: &[(IVec3, f32)], cause: crate::simulation::damage::Cause) {
        for &(cell, damage) in hits {
            let cell_box = (cell.as_dvec3(), cell.as_dvec3() + DVec3::ONE);
            for m in &mut self.mobs {
                if overlaps(m.aabb(), cell_box) {
                    m.hit_cause = Some(cause);
                    m.damage(damage, None, &mut self.rng);
                    m.hit_cause = None;
                }
            }
        }
    }

    /// Decorations for the level file, those in unloaded chunks included.
    pub fn decor_to_string(&self) -> String {
        let stored = self.storage.chunks();
        let all = self.decor.iter().chain(stored.iter().flat_map(|c| &c.decor));
        all.map(Decor::serialize).collect::<Vec<_>>().join(";")
    }

    /// Restores [`Entities::decor_to_string`]; malformed entries are skipped.
    pub fn load_decor(&mut self, text: &str) {
        self.decor.extend(text.split(';').filter(|s| !s.is_empty()).filter_map(Decor::deserialize));
    }

    /// Up to `max` loaded decorations within `radius` of `pos`, in the
    /// [`Entities::decor_to_string`] format, for a LAN snapshot.
    pub fn decor_near(&self, pos: DVec3, radius: f64, max: usize) -> String {
        let near = self.decor.iter().filter(|d| d.pos.distance_squared(pos) < radius * radius).take(max);
        near.map(|d| d.map_data.for_guest(d.uuid, d.serialize_with(false))).collect::<Vec<_>>().join(";")
    }

    /// A LAN client's copy of the host's decorations near it: replaces the
    /// list, keeping each armor stand's last position for smooth motion.
    pub fn replace_decor(&mut self, text: &str) {
        let previous: Vec<(IVec3, DVec3, u8)> =
            self.decor.iter().filter(|d| !d.is_hanging()).map(|d| (d.cell, d.pos, d.wobble)).collect();
        self.decor.clear();
        self.load_decor(text);
        for d in self.decor.iter_mut().filter(|d| !d.is_hanging()) {
            if let Some(&(_, pos, wobble)) = previous.iter().find(|(cell, ..)| *cell == d.cell) {
                d.previous_pos = pos;
                d.wobble = wobble;
            }
        }
    }
}

/// Java's `spawnAtLocation` for a hanging entity: a little out from the wall.
fn drop_spot(d: &Decor) -> DVec3 {
    let (min, max) = d.aabb();
    (min + max) * 0.5 + d.facing.as_dvec3() * 0.15
}

/// Every framed item for the renderer's free-standing block models: its
/// centre, orientation (model +Z out of the wall), stack, and sky and
/// block light (a glow frame's item is fully lit), and its frame for
/// the entity outline.
/// Only frames [`build`] draws for this view count, so an item never
/// floats where its frame's backing isn't drawn (Java renders the item as
/// part of the frame entity), nor in the frame the view is `through`.
pub fn framed_items<'a>(
    decor: &'a [Decor],
    through: Option<super::targets::Key>,
    camera: DVec3,
    view: &'a super::draw_distance::DrawDistance,
) -> impl Iterator<Item = (DVec3, Quat, Stack, f32, f32, &'a Decor)> + 'a {
    let shown = decor.iter().enumerate().filter(move |&(i, _)| through != Some(super::targets::Key::Decor(i)));
    shown.filter_map(move |(_, d)| {
        let stack = d.item?;
        let Kind::Frame { glow } = d.kind else { return None };
        if !drawn(d, camera, view, 1.0) {
            return None;
        }
        let f = d.facing.as_vec3();
        let inset = if d.map_data.has(Flag::Invisible) { 0.5 } else { 0.4375 };
        let centre = d.cell.as_dvec3() + DVec3::splat(0.5) - d.facing.as_dvec3() * inset;
        // The icon's front (+Z) turns to face out of the wall, then the
        // item turns about that axis by its rotation.
        let face = wall_rotation(d.facing);
        let spin = Quat::from_axis_angle(f, -(d.rotation as f32) * std::f32::consts::FRAC_PI_4);
        let light = if glow { (1.0, 1.0) } else { (d.sky_light, d.block_light) };
        Some((centre, spin * face, stack, light.0, light.1, d))
    })
}

/// Every frame holding a filled map: the map id, the frame's cell and the
/// way it faces (for [`crate::world::maps::MapStorage::sync_frames`]).
pub fn framed_maps(decor: &[Decor]) -> Vec<(u32, IVec3, IVec3)> {
    decor
        .iter()
        .filter(|d| matches!(d.kind, Kind::Frame { .. }))
        .filter_map(|d| {
            let stack = d.item?;
            let id = stack.map_id.filter(|_| crate::world::maps::has_map_id(&stack))?;
            Some((id, d.cell, d.facing))
        })
        .collect()
}

/// The map a frame shows, when it holds a filled map whose data exists
/// (Java's `ItemFrameRenderState.mapId`).
fn framed_map<'m>(d: &Decor, maps: &'m crate::world::maps::MapStorage) -> Option<&'m crate::world::maps::MapData> {
    let stack = d.item?;
    if !crate::world::maps::has_map_id(&stack) {
        return None;
    }
    maps.maps.get(&stack.map_id?)
}

/// Whether `view` draws `d` from `camera` (v1.0 Track 2): tracked within
/// 10 chunks, not hidden by the fog, and within its type's render distance.
pub(super) fn drawn(d: &Decor, camera: DVec3, view: &super::draw_distance::DrawDistance, alpha: f64) -> bool {
    use super::draw_distance::box_size;
    let pos = if d.is_hanging() { d.cell.as_dvec3() + DVec3::splat(0.5) } else { d.previous_pos.lerp(d.pos, alpha) };
    let rel = (pos - camera).as_vec3();
    view.tracked(pos, if d.kind == Kind::Mannequin { 32 } else { 10 })
        && !view.fogged(rel, 2.0)
        && match d.kind {
            Kind::Frame { .. } => view.renders(pos - camera, 16.0),
            Kind::Stand => view.within(pos - camera, box_size(0.5, 1.975, 0.5) * 4.0 * 64.0),
            Kind::Mannequin => {
                let shape = d.living_shape();
                view.renders(pos - camera, box_size(shape.half_width * 2., shape.height, shape.half_width * 2.))
            }
            Kind::Painting(v) => {
                let (_, w, h, _) = PAINTINGS[v as usize % PAINTINGS.len()];
                view.renders(pos - camera, box_size(f64::from(w), f64::from(h), 1.0 / 16.0))
            }
        }
}

/// Camera-relative triangles for every decoration Java would draw at
/// `view`'s distances (v1.0 Track 2; see [`drawn`]). All three types are
/// tracked within 10 chunks (`EntityTypes`). Item frames render within `16 * 64 * viewScale`
/// blocks (`ItemFrame.shouldRenderAtSqrDistance`), armor stands within
/// `4 * size * 64` without the view scale (`ArmorStand`), and paintings
/// by their box like any entity.
pub(super) fn build(
    decor: &[Decor],
    maps: &crate::world::maps::MapStorage,
    camera: DVec3,
    forward: Vec3,
    view: &super::draw_distance::DrawDistance,
    alpha: f64,
    out: &mut EntityMesh,
) {
    for d in decor {
        if !drawn(d, camera, view, alpha) {
            continue;
        }
        let pos =
            if d.is_hanging() { d.cell.as_dvec3() + DVec3::splat(0.5) } else { d.previous_pos.lerp(d.pos, alpha) };
        let rel = (pos - camera).as_vec3();
        let light = [(d.sky_light.clamp(0.0, 1.0) * 255.0) as u8, 0, 0, 0];
        let torch = (d.block_light.clamp(0.0, 1.0) * 255.0) as u8;
        let mark = out.glow_start().in_color(out.outline_of(d.uuid));
        match d.kind {
            Kind::Frame { glow } => build_frame(d, framed_map(d, maps), rel, glow, (light, torch), out),
            Kind::Painting(v) => build_painting(d, camera, v, (light, torch), out),
            Kind::Mannequin => d.build_mannequin(pos, camera, forward, out),
            Kind::Stand => {
                let since = f32::from(WOBBLE_TICKS - d.wobble.min(WOBBLE_TICKS)) + alpha as f32;
                super::model::decorations::armor_stand(rel, d, since, (light, torch), out);
            }
        }
        out.glow_end(mark, d.map_data.has(Flag::Glowing));
    }
}

type Light = ([u8; 4], u8);

/// The rotation taking model +Z (out of the wall) to `facing`, keeping
/// model +Y up on walls.
fn wall_rotation(facing: IVec3) -> Quat {
    match (facing.x, facing.y, facing.z) {
        (_, 1, _) => Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2),
        (_, -1, _) => Quat::from_rotation_x(std::f32::consts::FRAC_PI_2),
        _ => Quat::from_rotation_y((facing.x as f32).atan2(facing.z as f32)),
    }
}

fn build_frame(
    d: &Decor,
    map: Option<&crate::world::maps::MapData>,
    rel: Vec3,
    glow: bool,
    light: Light,
    out: &mut EntityMesh,
) {
    let rot = wall_rotation(d.facing);
    if !d.map_data.has(Flag::Invisible) {
        super::model::decorations::frame(rel, rot, (glow, map.is_some()), light, out);
    }
    if let Some(map) = map {
        // `getLightCoords(isGlowFrame, 15728850, ..)`: a glow frame's map
        // is as bright as it gets.
        let light = if glow { ([255, 0, 0, 255], 255) } else { light };
        // Model space: pixels, the wall at z = -8, the cell centre at 0.
        let inset = if d.map_data.has(Flag::Invisible) { Vec3::Z } else { Vec3::ZERO };
        build_framed_map(map, d.rotation, &|p: Vec3| rel + rot * ((p - inset) / 16.0), light, out);
    }
}

/// `ItemFrameRenderer` with a map: the 128-pixel image scaled to the whole
/// block (1/128 per pixel), 0.4375 from the cell centre toward the wall
/// less a pixel (1.125 model pixels off the wall, in front of the frame's
/// back), turned by the frame's rotation in quarter turns, with only the
/// markers `showOnItemFrame` allows. Light follows the frame (a glow frame
/// shows it fully lit).
fn build_framed_map(
    map: &crate::world::maps::MapData,
    rotation: u8,
    xf: &impl Fn(Vec3) -> Vec3,
    light: Light,
    out: &mut EntityMesh,
) {
    use crate::world::maps::{hidden_on_frames, rgba};
    const DEPTH: f32 = -8.0 + 16.0 * (0.5 - 0.4375 + 1.0 / 128.0);
    // Map pixels to model pixels: x right, y up, then quarter turns
    // clockwise as the viewer sees them.
    let turns = rotation % 4;
    let point = |px: f32, py: f32, z: f32| {
        let (mut x, mut y) = ((px - 64.0) / 8.0, (64.0 - py) / 8.0);
        for _ in 0..turns {
            (x, y) = (y, -x);
        }
        Vec3::new(x, y, z)
    };
    // Java draws maps with the text render type: no face shading (a tile
    // shaded as if facing up is drawn at full brightness).
    let n = Vec3::Y;
    let mut rect = |x: f32, y: f32, w: f32, h: f32, c: [u8; 3], z: f32| {
        let quad = [point(x, y + h, z), point(x + w, y + h, z), point(x + w, y, z), point(x, y, z)];
        push_tile(out, xf, n, quad, c, light);
    };
    // Same-colour runs, one quad each; colour 0 is transparent.
    for y in 0..128 {
        let mut x = 0;
        while x < 128 {
            let c = map.colors[y * 128 + x];
            let begin = x;
            x += 1;
            while x < 128 && map.colors[y * 128 + x] == c {
                x += 1;
            }
            if c / 4 != 0 {
                let [r, g, b, _] = rgba(c);
                rect(begin as f32, y as f32, (x - begin) as f32, 1.0, [r, g, b], DEPTH);
            }
        }
    }
    for d in &map.decorations {
        if hidden_on_frames(&d.kind) {
            continue;
        }
        let Some((x, y, rot, _)) = map.decoration_view(d) else { continue };
        // An 8 by 8 pixel marker (Java's scale 4 sprite), turned by its
        // sixteenth; original glyphs: a green arrow for frames, a red cross
        // for treasure, a coloured diamond for other targets.
        let angle = (f32::from(rot) * 22.5).to_radians();
        let glyph = |dx: f32, dy: f32| {
            let (s, c) = angle.sin_cos();
            point(x + dx * c - dy * s, y + dx * s + dy * c, DEPTH + 0.02)
        };
        // R15c (AUT-04c): a banner's marker in its dye's colour.
        let banner = crate::world::maps::banner_decoration_colour(&d.kind);
        let colour = match d.kind.as_str() {
            _ if banner.is_some() => crate::color::DyeColor::ALL[banner.unwrap_or(0) as usize].rgb(),
            "frame" => [60, 180, 60],
            k if k.contains("treasure") || k == "target_x" || k == "red_x" => [190, 40, 40],
            k if k.contains("monument") => [60, 170, 170],
            k if k.contains("mansion") => [110, 80, 50],
            _ => [230, 210, 120],
        };
        let quad = if banner.is_some() {
            // Upright (every banner marker is turned 180°): a cloth.
            let at = |dx: f32, dy: f32| point(x + dx, y + dy, DEPTH + 0.02);
            [at(-2.5, -4.0), at(2.5, -4.0), at(2.5, 4.0), at(-2.5, 4.0)]
        } else if d.kind == "frame" {
            // An arrow pointing the way the frame faces (south at zero).
            [glyph(-3.0, -3.0), glyph(0.0, -1.5), glyph(3.0, -3.0), glyph(0.0, 4.0)]
        } else {
            [glyph(0.0, -4.0), glyph(4.0, 0.0), glyph(0.0, 4.0), glyph(-4.0, 0.0)]
        };
        push_tile(out, xf, n, quad, colour, light);
    }
    // v1.1 Track 1 (AUT-04c): the markers' names over every marker
    // (`MapRenderer.render` submits them in a later order): white, on Java's
    // half-black text background, which is the map's pixels under it drawn
    // again at half brightness (blank pixels show the wall behind, which this
    // can't darken).
    for d in &map.decorations {
        let Some(name) = d.name.as_str() else { continue };
        if hidden_on_frames(&d.kind) {
            continue;
        }
        let Some((x, y, _, _)) = map.decoration_view(d) else { continue };
        let Some(layout) = crate::world::maps::NameLayout::new(name, x, y) else { continue };
        let [x0, y0, x1, y1] = layout.background();
        let (x0, y0, x1, y1) = (x0.max(0.0), y0.max(0.0), x1.min(128.0), y1.min(128.0));
        let mut py = y0.floor();
        while py < y1 {
            let mut px = x0.floor();
            while px < x1 {
                let c = map.colors[py as usize * 128 + px as usize];
                if c / 4 != 0 {
                    let (ax, ay, bx, by) = (px.max(x0), py.max(y0), (px + 1.0).min(x1), (py + 1.0).min(y1));
                    let [r, g, b, _] = rgba(c);
                    let quad = [
                        point(ax, by, DEPTH + 0.03),
                        point(bx, by, DEPTH + 0.03),
                        point(bx, ay, DEPTH + 0.03),
                        point(ax, ay, DEPTH + 0.03),
                    ];
                    push_tile(out, xf, n, quad, [r, g, b].map(|v| v / 2), light);
                }
                px += 1.0;
            }
            py += 1.0;
        }
        for [gx, gy, gw, gh] in layout.glyphs(name) {
            let z = DEPTH + 0.04;
            let quad = [point(gx, gy + gh, z), point(gx + gw, gy + gh, z), point(gx + gw, gy, z), point(gx, gy, z)];
            push_tile(out, xf, n, quad, [255, 255, 255], light);
        }
    }
}

fn build_painting(d: &Decor, camera: DVec3, v: u8, light: Light, out: &mut EntityMesh) {
    let variant = v as usize % PAINTINGS.len();
    let (_, w, h, _) = PAINTINGS[variant];
    let (min, max) = d.aabb();
    let rel = ((min + max) * 0.5 - camera).as_vec3();
    let size = (usize::from(w), usize::from(h));
    let lights = |x: usize, y: usize| d.lights.get(y * size.0 + x).copied().unwrap_or([light.0[0], light.1]);
    super::model::decorations::painting(rel, d.facing.as_vec3(), variant as u8, size, lights, out);
}

/// One flat tile with normal `n` through four corners (in pixels).
fn push_tile(out: &mut EntityMesh, xf: &impl Fn(Vec3) -> Vec3, n: Vec3, quad: [Vec3; 4], c: [u8; 3], light: Light) {
    let shade = 0.8 * n.x * n.x + 0.68 * n.z * n.z + if n.y > 0.0 { 1.0 } else { 0.55 } * n.y * n.y;
    let mut l = light.0;
    l[1] = (shade * 255.0) as u8;
    for i in [0, 1, 2, 0, 2, 3] {
        let p = quad[i];
        out.push(EntityVertex {
            pos: xf(p).to_array(),
            uv: [p.x + p.z, p.y],
            color: [c[0], c[1], c[2], 10],
            light: l,
            torch: [light.1, 0, 0, 0],
        });
    }
}

#[cfg(test)]
#[path = "decor_tests.rs"]
mod tests;
