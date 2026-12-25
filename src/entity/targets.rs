//! v1.4 Track 5: the loaded entities as command targets (`crate::commands`):
//! what Java's `Entity` answers about any entity (type, name, position,
//! rotation, box, tags) over the engine's separate lists, and the few things
//! commands do to one (move, kill, hurt).
//!
//! A [`Key`] names a place in a list, so it is good only while nothing takes
//! entities out: commands collect the entities they remove and
//! [`Entities::remove_targets`] takes them all out at the end. Only loaded
//! entities are listed, as Java's `ServerLevel.getAllEntities` lists them.
//! [`Entities::command_targets`] also lists the short-lived and world-owned
//! objects, separately from the spectator crosshair.

use glam::{DVec3, IVec3};

use super::passing::Passing;
use super::{Entities, Mob, MobKind, decor, tags::Tags, trident::Owner};
use crate::simulation::damage::Cause;
use crate::world::falling::FallingBlock;

/// One loaded entity, by its list and place.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
pub enum Key {
    Mob(usize),
    Item(usize),
    Orb(usize),
    Cart(usize),
    Decor(usize),
    Arrow(usize),
    Trident(usize),
    Tnt(usize),
    Crystal(usize),
    /// The End fight's dragon.
    Dragon,
    /// Short-lived effects, other projectiles, falling blocks and wild dragons.
    Passing(Passing),
    /// A block, item or text display, marker or interaction.
    Display(usize),
}

/// Where an entity is and how it looks.
#[derive(Clone, Copy, Debug)]
pub struct Placement {
    pub pos: DVec3,
    /// Java's yaw and pitch, in degrees.
    pub rotation: [f64; 2],
    pub aabb: (DVec3, DVec3),
    pub eye_height: f64,
}

pub(super) fn boxed(pos: DVec3, width: f64, height: f64) -> (DVec3, DVec3) {
    let half = DVec3::new(width / 2.0, 0.0, width / 2.0);
    (pos - half, pos + half + DVec3::Y * height)
}

pub(super) fn dragon_placement(d: &super::dragon::Dragon) -> Placement {
    let rotation = [f64::from(d.yaw), 0.0];
    Placement { pos: d.pos, rotation, aabb: boxed(d.pos, 16.0, 8.0), eye_height: 6.8 }
}

/// A Java id as its English name would read (`ender_pearl`: Ender Pearl).
pub fn title_case(id: &str) -> String {
    let mut out = String::new();
    for word in id.split(['_', ' ']).filter(|w| !w.is_empty()) {
        if !out.is_empty() {
            out.push(' ');
            if matches!(word, "a" | "and" | "of" | "on" | "the" | "o'") {
                out.push_str(word);
                continue;
            }
        }
        let mut letters = word.chars();
        out.extend(letters.next().into_iter().flat_map(char::to_uppercase));
        out.push_str(letters.as_str());
    }
    out
}

/// v1.14 Track 19: a cart's or a boat's name (`entity.minecraft.*`), which
/// ends in what it carries: "Minecart with Chest", "Oak Boat with Chest".
fn vehicle_name(id: &str) -> String {
    if id == "spawner_minecart" {
        return "Minecart with Monster Spawner".into();
    }
    if id == "tnt_minecart" {
        return "Minecart with TNT".into();
    }
    match (id.strip_suffix("_minecart"), id.contains("_chest_")) {
        (Some(carried), _) => format!("Minecart with {}", title_case(carried)),
        (None, true) => format!("{} with Chest", title_case(&id.replace("_chest", ""))),
        (None, false) => title_case(id),
    }
}

/// The identity of an entity that keeps no UUID, for something that
/// follows it across ticks (`/spectate`'s camera): a [`Key`] is a place in
/// a list, which moves when an earlier entity is taken out.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Watch {
    Arrow(u32),
    Trident(u32),
    Tnt(u32),
    /// An end crystal's own id.
    Crystal(u32),
    Dragon,
    /// A [`Passing`] entity's number.
    Passing(u32),
    /// The id of a dragon no fight owns.
    WildDragon(u32),
    /// On a LAN guest, whose copies are made anew with every snapshot: a
    /// place in this one's lists.
    Place(Key),
}

/// The next arrow's, trident's, primed TNT's or passing entity's [`Watch`]
/// number. It is never saved and nothing in the simulation reads it.
pub(crate) fn next_watch() -> u32 {
    static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(1);
    NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

/// Command rotations are absolute. `Mob`'s drawn head is relative to
/// the body. A NoAI mob has no look tick to reconcile the two later.
fn face_mob(m: &mut Mob, yaw: f32, pitch: f32) {
    (m.yaw, m.body_yaw, m.head_yaw, m.head_pitch) = (yaw, yaw, 0.0, pitch);
    // A summon or teleport can arrive while the world is frozen.
    m.previous_pose[..3].copy_from_slice(&[yaw, 0.0, pitch]);
    m.look = Default::default();
    m.look.head = crate::knockback::java_yaw_degrees(yaw);
    m.look.pitch = -pitch.to_degrees();
}

impl Entities {
    /// What to follow `key`'s entity by, when it keeps no UUID; `falling` is
    /// the world's falling blocks.
    pub fn watch_of(&self, falling: &[FallingBlock], key: Key) -> Option<Watch> {
        Some(match key {
            Key::Arrow(i) => Watch::Arrow(self.arrows.get(i)?.watch),
            Key::Trident(i) => Watch::Trident(self.tridents.get(i)?.watch),
            Key::Tnt(i) => Watch::Tnt(self.tnt.get(i)?.watch),
            Key::Crystal(i) => Watch::Crystal(self.crystals.list.get(i)?.id),
            Key::Dragon => Watch::Dragon,
            Key::Passing(p) => match p {
                Passing::Dragon(_) => Watch::WildDragon(self.sight(falling, p)?.number),
                _ => {
                    let number = self.sight(falling, p)?.number;
                    if number == 0 {
                        return None;
                    }
                    Watch::Passing(number)
                }
            },
            Key::Mob(_) | Key::Item(_) | Key::Orb(_) | Key::Cart(_) | Key::Decor(_) | Key::Display(_) => return None,
        })
    }

    /// Where the watched entity is in its list now, while it is loaded.
    pub fn find_watch(&self, falling: &[FallingBlock], watch: Watch) -> Option<Key> {
        let numbered = |number: u32, dragon: bool| {
            let same = |&p: &Passing| matches!(p, Passing::Dragon(_)) == dragon;
            let known = |&p: &Passing| self.sight(falling, p).is_some_and(|s| s.number == number);
            self.passing(falling).filter(same).find(known).map(Key::Passing)
        };
        match watch {
            Watch::Arrow(w) => self.arrows.iter().position(|a| a.watch == w).map(Key::Arrow),
            Watch::Trident(w) => self.tridents.iter().position(|t| t.watch == w).map(Key::Trident),
            Watch::Tnt(w) => self.tnt.iter().position(|t| t.watch == w).map(Key::Tnt),
            Watch::Crystal(id) => self.crystals.list.iter().position(|c| c.id == id).map(Key::Crystal),
            Watch::Dragon => Some(Key::Dragon),
            Watch::Passing(number) => numbered(number, false),
            Watch::WildDragon(id) => numbered(id, true),
            Watch::Place(key) => Some(key),
        }
    }

    /// The long-lived entity lists, mobs first.
    pub fn targets(&self) -> impl Iterator<Item = Key> + '_ {
        (0..self.mobs.len()).map(Key::Mob).chain(self.other_targets())
    }

    /// A snapshot of the other list lengths, so the renderer can borrow
    /// its mesh while reading the corresponding entities.
    pub(super) fn other_targets(&self) -> impl Iterator<Item = Key> + use<> {
        let list = |n: usize, key: fn(usize) -> Key| (0..n).map(key);
        let dragon = self.fight.as_ref().is_some_and(|f| f.dragon.is_some());
        list(self.items.len(), Key::Item)
            .chain(list(self.orbs.len(), Key::Orb))
            .chain(list(self.minecarts.len(), Key::Cart))
            .chain(list(self.decor.len(), Key::Decor))
            .chain(list(self.displays.len(), Key::Display))
            .chain(list(self.arrows.len(), Key::Arrow))
            .chain(list(self.tridents.len(), Key::Trident))
            .chain(list(self.tnt.len(), Key::Tnt))
            .chain(list(self.crystals.list.len(), Key::Crystal))
            .chain(dragon.then_some(Key::Dragon))
    }

    /// [`Self::target_placement`] as Java's client has it, for what is drawn
    /// and picked there: a rearing polar bear's box and eyes rise with it
    /// (`PolarBear.getDefaultDimensions`), while the server's stay.
    pub fn seen_placement(&self, key: Key) -> Option<Placement> {
        let mut at = self.target_placement(key)?;
        if let Key::Mob(i) = key {
            let m = self.mobs.get(i)?;
            let seen = m.selection_shape();
            at.aabb = seen.aabb(m.pos);
            at.eye_height *= seen.height / m.shape().height;
        }
        Some(at)
    }

    /// Where the entity is; `None` once it is gone.
    pub fn target_placement(&self, key: Key) -> Option<Placement> {
        let level = |yaw: f32| [f64::from(crate::knockback::java_yaw_degrees(yaw)), 0.0];
        let arrow = |pos, dir: glam::Vec3| {
            let (yaw, pitch) = super::projectile::rotation_of(dir.as_dvec3());
            let rotation = [f64::from(yaw), f64::from(pitch)];
            Placement { pos, rotation, aabb: boxed(pos, 0.5, 0.5), eye_height: 0.13 }
        };
        Some(match key {
            Key::Mob(i) => {
                let m = self.mobs.get(i)?;
                let aabb = m.aabb();
                let pitch = -f64::from(m.head_pitch).to_degrees();
                let rotation = [level(m.yaw)[0], pitch];
                // v1.8 Track 6: `getEyeHeight`, the kind's own.
                Placement { pos: m.pos, rotation, aabb, eye_height: m.eye_height() }
            }
            Key::Item(i) => {
                let e = self.items.get(i)?;
                Placement { pos: e.pos, rotation: level(e.yaw), aabb: e.aabb(), eye_height: 0.2125 }
            }
            Key::Orb(i) => {
                let e = self.orbs.get(i)?;
                Placement { pos: e.pos, rotation: level(e.yaw), aabb: boxed(e.pos, 0.5, 0.5), eye_height: 0.425 }
            }
            Key::Cart(i) => {
                let e = self.minecarts.get(i)?;
                let aabb = e.aabb();
                Placement { pos: e.pos, rotation: level(e.yaw), aabb, eye_height: (aabb.1.y - aabb.0.y) * 0.85 }
            }
            Key::Decor(i) => {
                let e = self.decor.get(i)?;
                let aabb = e.aabb();
                let stand = !e.is_hanging();
                let pos = if stand { e.pos } else { (aabb.0 + aabb.1) * 0.5 };
                let yaw = if stand { e.yaw } else { (-e.facing.x as f32).atan2(e.facing.z as f32).to_degrees() };
                let eye_height = e.eye_height();
                Placement { pos, rotation: [f64::from(yaw), f64::from(e.settings().pitch)], aabb, eye_height }
            }
            Key::Arrow(i) => {
                let e = self.arrows.get(i)?;
                arrow(e.pos, e.dir)
            }
            Key::Trident(i) => {
                let e = self.tridents.get(i)?;
                arrow(e.pos, e.dir)
            }
            Key::Tnt(i) => {
                let e = self.tnt.get(i)?;
                Placement { pos: e.pos, rotation: [0.0; 2], aabb: boxed(e.pos, 0.98, 0.98), eye_height: 0.15 }
            }
            Key::Crystal(i) => {
                let e = self.crystals.list.get(i)?;
                Placement { pos: e.pos, rotation: [0.0; 2], aabb: e.aabb(), eye_height: 1.7 }
            }
            Key::Dragon => dragon_placement(self.fight.as_ref()?.dragon.as_ref()?),
            Key::Display(i) => self.displays.get(i)?.placement(),
            // The caller handles the world's falling blocks.
            Key::Passing(p) => self.sight(&[], p)?.at,
        })
    }

    /// `EntityType.getKey`'s path (`zombie`, `oak_boat`).
    pub fn target_type(&self, key: Key) -> String {
        let item = |i: crate::item::Item| {
            let id = crate::content::advanced_tooltip::java_id(&crate::inventory::Stack::new(i, 1));
            id.trim_start_matches("minecraft:").to_string()
        };
        match key {
            Key::Mob(i) => self.mobs.get(i).map(|m| super::draw_distance::java_name(m.kind)).unwrap_or_default(),
            Key::Item(_) => "item".into(),
            Key::Orb(_) => "experience_orb".into(),
            Key::Cart(i) => match self.minecarts.get(i).map(|c| c.kind) {
                Some(k) if k.cushion().is_some() => "cushion".into(),
                Some(super::minecart::CartKind::Spawner) => "spawner_minecart".into(),
                Some(k) => item(k.item()),
                None => String::new(),
            },
            Key::Decor(i) => match self.decor.get(i).map(|d| d.kind) {
                Some(decor::Kind::Frame { glow: true }) => "glow_item_frame",
                Some(decor::Kind::Frame { .. }) => "item_frame",
                Some(decor::Kind::Painting(_)) => "painting",
                Some(decor::Kind::Mannequin) => "mannequin",
                _ => "armor_stand",
            }
            .into(),
            Key::Arrow(i) => {
                if self.arrows.get(i).is_some_and(|a| a.spectral) { "spectral_arrow" } else { "arrow" }.into()
            }
            Key::Trident(_) => "trident".into(),
            Key::Tnt(_) => "tnt".into(),
            Key::Crystal(_) => "end_crystal".into(),
            Key::Dragon => "ender_dragon".into(),
            Key::Display(i) => self.displays.get(i).map(|e| e.kind().id().to_owned()).unwrap_or_default(),
            Key::Passing(Passing::Falling(_)) => "falling_block".into(),
            Key::Passing(p) => self.sight(&[], p).map_or_else(String::new, |s| s.kind.into()),
        }
    }

    /// `Entity.getName`: the custom name, else the type's (an item's own).
    pub fn target_name(&self, key: Key) -> String {
        if let Some(name) = self.target_map_data(key).and_then(|(data, _)| data.name.as_str()) {
            return name.to_owned();
        }
        match key {
            Key::Mob(i) => {
                let Some(m) = self.mobs.get(i) else { return String::new() };
                m.shown_name()
            }
            Key::Item(i) => self.items.get(i).map(|e| title_case(e.stack.display_name())).unwrap_or_default(),
            Key::Tnt(_) => "Primed TNT".into(),
            Key::Orb(_) => "Experience Orb".into(),
            Key::Passing(Passing::Eye(_)) => "Eye of Ender".into(),
            Key::Passing(Passing::Pearl(_)) => "Thrown Ender Pearl".into(),
            Key::Passing(Passing::Thrown(i)) => match self.thrown.get(i).map(|t| t.kind) {
                Some(k) if k.egg_variant().is_some() => "Thrown Egg".into(),
                Some(super::thrown::Kind::ExperienceBottle) => "Thrown Bottle o' Enchanting".into(),
                Some(super::thrown::Kind::BreezeWindCharge) => "Wind Charge".into(),
                _ => title_case(&self.target_type(key)),
            },
            Key::Cart(_) => vehicle_name(&self.target_type(key)),
            Key::Display(i) => self
                .displays
                .get(i)
                .and_then(|e| e.name.as_ref())
                .map_or_else(|| title_case(&self.target_type(key)), |t| t.as_str().to_owned()),
            _ => title_case(&self.target_type(key)),
        }
    }

    /// `Entity.isAlive`.
    pub fn target_alive(&self, key: Key) -> bool {
        match key {
            Key::Mob(i) => self.mobs.get(i).is_some_and(Mob::alive),
            Key::Dragon => self.fight.as_ref().and_then(|f| f.dragon.as_ref()).is_some_and(|d| d.health > 0.0),
            Key::Passing(Passing::Dragon(i)) => self.wild_dragons.dragons.get(i).is_some_and(|w| w.dragon.health > 0.0),
            _ => true,
        }
    }

    /// The entity's command tags. The world owns falling blocks' tags.
    pub fn target_tags(&self, key: Key) -> Option<Tags> {
        match key {
            Key::Mob(i) => self.mobs.get(i).map(|e| e.tags),
            Key::Item(i) => self.items.get(i).map(|e| e.tags),
            Key::Orb(i) => self.orbs.get(i).map(|e| e.tags),
            Key::Cart(i) => self.minecarts.get(i).map(|e| e.tags),
            Key::Decor(i) => self.decor.get(i).map(|e| e.tags),
            Key::Display(i) => self.displays.get(i).map(|e| e.tags),
            // v1.12 Track 6: the kinds v1.10 gave scores keep tags too.
            Key::Arrow(i) => self.arrows.get(i).map(|e| e.tags),
            Key::Trident(i) => self.tridents.get(i).map(|e| e.tags),
            Key::Tnt(i) => self.tnt.get(i).map(|e| e.tags),
            Key::Crystal(i) => self.crystals.list.get(i).map(|e| e.tags),
            Key::Dragon => self.fight.as_ref()?.dragon.as_ref().map(|d| d.tags),
            Key::Passing(Passing::Dragon(i)) => Some(self.wild_dragons.dragons.get(i)?.dragon.tags),
            Key::Passing(p) => Some(self.object_fields(p)?.0.tags),
        }
    }

    pub fn target_tags_mut(&mut self, key: Key) -> Option<&mut Tags> {
        match key {
            Key::Mob(i) => self.mobs.get_mut(i).map(|e| &mut e.tags),
            Key::Item(i) => self.items.get_mut(i).map(|e| &mut e.tags),
            Key::Orb(i) => self.orbs.get_mut(i).map(|e| &mut e.tags),
            Key::Cart(i) => self.minecarts.get_mut(i).map(|e| &mut e.tags),
            Key::Decor(i) => self.decor.get_mut(i).map(|e| &mut e.tags),
            Key::Display(i) => self.displays.get_mut(i).map(|e| &mut e.tags),
            Key::Arrow(i) => self.arrows.get_mut(i).map(|e| &mut e.tags),
            Key::Trident(i) => self.tridents.get_mut(i).map(|e| &mut e.tags),
            Key::Tnt(i) => self.tnt.get_mut(i).map(|e| &mut e.tags),
            Key::Crystal(i) => self.crystals.list.get_mut(i).map(|e| &mut e.tags),
            Key::Dragon => self.fight.as_mut()?.dragon.as_mut().map(|d| &mut d.tags),
            Key::Passing(Passing::Dragon(i)) => Some(&mut self.wild_dragons.dragons.get_mut(i)?.dragon.tags),
            Key::Passing(p) => Some(&mut self.object_fields_mut(p)?.0.tags),
        }
    }

    /// `/tp`'s move (`TeleportCommand.performTeleport`): off any vehicle, to
    /// `pos`, facing `rotation` when one is given; the fall stops.
    pub fn move_target(&mut self, key: Key, pos: DVec3, rotation: Option<[f64; 2]>) {
        let yaw = rotation.map(|[yaw, _]| super::portal_travel::yaw_of_java(yaw as f32));
        let pitch = rotation.map(|[_, pitch]| -(pitch as f32).to_radians());
        match key {
            Key::Mob(i) => {
                let Some(m) = self.mobs.get_mut(i) else { return };
                m.riding = None;
                (m.pos, m.previous_pos) = (pos, pos);
                m.vel.y = 0.0;
                if let (Some(yaw), Some(pitch)) = (yaw, pitch) {
                    face_mob(m, yaw, pitch);
                }
            }
            Key::Item(i) => {
                if let Some(e) = self.items.get_mut(i) {
                    (e.pos, e.previous_pos, e.vel.y) = (pos, pos, 0.0);
                    e.yaw = yaw.unwrap_or(e.yaw);
                }
            }
            Key::Orb(i) => {
                if let Some(e) = self.orbs.get_mut(i) {
                    (e.pos, e.previous_pos, e.vel.y) = (pos, pos, 0.0);
                    e.yaw = yaw.unwrap_or(e.yaw);
                }
            }
            Key::Cart(i) => {
                if let Some(e) = self.minecarts.get_mut(i) {
                    (e.pos, e.previous_pos, e.vel.y) = (pos, pos, 0.0);
                    e.yaw = yaw.unwrap_or(e.yaw);
                }
            }
            Key::Decor(i) => {
                if let Some(e) = self.decor.get_mut(i) {
                    let cell: IVec3 = pos.floor().as_ivec3();
                    e.pos = if e.is_hanging() { cell.as_dvec3() + DVec3::new(0.5, 0., 0.5) } else { pos };
                    (e.previous_pos, e.cell) = (e.pos, cell);
                    if let Some(rotation) = rotation {
                        self.rotate_target(key, rotation);
                    }
                }
            }
            Key::Arrow(i) => {
                if let Some(e) = self.arrows.get_mut(i) {
                    (e.pos, e.previous_pos) = (pos, pos);
                    if let Some(rot) = rotation {
                        e.set_rotation(rot);
                    }
                }
            }
            Key::Trident(i) => {
                if let Some(e) = self.tridents.get_mut(i) {
                    (e.pos, e.previous_pos) = (pos, pos);
                    if let Some(rot) = rotation {
                        e.set_rotation(rot);
                    }
                }
            }
            Key::Tnt(i) => {
                if let Some(e) = self.tnt.get_mut(i) {
                    (e.pos, e.previous_pos) = (pos, pos);
                }
            }
            Key::Crystal(i) => {
                if let Some(e) = self.crystals.list.get_mut(i) {
                    e.pos = pos;
                }
            }
            Key::Dragon => {
                if let Some(d) = self.fight.as_mut().and_then(|f| f.dragon.as_mut()) {
                    (d.pos, d.previous_pos) = (pos, pos);
                }
            }
            Key::Display(i) => {
                if let Some(e) = self.displays.get_mut(i) {
                    e.move_to(pos, rotation);
                }
            }
            Key::Passing(p) => {
                self.move_object(p, pos, rotation);
            }
        }
    }

    /// Turns the entity where it stands.
    pub fn rotate_target(&mut self, key: Key, rotation: [f64; 2]) {
        let yaw = super::portal_travel::yaw_of_java(rotation[0] as f32);
        match key {
            Key::Mob(i) => {
                if let Some(m) = self.mobs.get_mut(i) {
                    face_mob(m, yaw, -(rotation[1] as f32).to_radians());
                }
            }
            Key::Item(i) => self.items.get_mut(i).into_iter().for_each(|e| e.yaw = yaw),
            Key::Orb(i) => self.orbs.get_mut(i).into_iter().for_each(|e| e.yaw = yaw),
            Key::Cart(i) => self.minecarts.get_mut(i).into_iter().for_each(|e| e.yaw = yaw),
            Key::Display(i) => {
                if let Some(e) = self.displays.get_mut(i) {
                    e.move_to(e.pos, Some(rotation));
                }
            }
            Key::Arrow(i) => self.arrows.get_mut(i).into_iter().for_each(|e| e.set_rotation(rotation)),
            Key::Trident(i) => self.tridents.get_mut(i).into_iter().for_each(|e| e.set_rotation(rotation)),
            Key::Decor(i) => {
                if let Some(e) = self.decor.get_mut(i).filter(|e| !e.is_hanging()) {
                    e.yaw = rotation[0] as f32;
                    if e.kind == decor::Kind::Mannequin {
                        e.settings_mut().pitch = rotation[1] as f32;
                    }
                }
            }
            Key::Passing(Passing::Fangs(i)) => {
                if let Some(e) = self.fangs.get_mut(i) {
                    e.yaw = (rotation[0] as f32).to_radians();
                }
            }
            Key::Passing(Passing::Dragon(i)) => {
                if let Some(w) = self.wild_dragons.dragons.get_mut(i) {
                    let d = &mut w.dragon;
                    (d.yaw, d.previous_yaw) = (rotation[0] as f32, rotation[0] as f32);
                    d.place_parts();
                }
            }
            _ => {}
        }
    }

    /// `/kill` on a living entity (`LivingEntity.kill`: endless generic-kill
    /// damage, which nothing but death stops). `false` for an entity that
    /// is simply removed ([`Entities::remove_targets`]).
    pub fn kill_target(&mut self, key: Key) -> bool {
        match key {
            Key::Mob(i) => {
                let Some(m) = self.mobs.get_mut(i) else { return true };
                // `generic_kill` is `#bypasses_invulnerability`.
                m.undead_mount.protection = 0.0;
                m.note_kill(&self.mods, self.dimension);
                m.hit_cause = Some(Cause::GENERIC_KILL);
                let mut killed = m.damage_bypassing_wolf_armor(f32::MAX, None, &mut self.rng);
                m.hit_cause = None;
                if m.alive() {
                    m.health = 0.0;
                    m.dying = Some(0.0);
                    killed = true;
                }
                if killed {
                    self.drop_target_loot(i);
                }
                true
            }
            Key::Dragon => {
                if let Some(d) = self.fight.as_mut().and_then(|f| f.dragon.as_mut()) {
                    d.kill();
                }
                true
            }
            Key::Passing(Passing::Dragon(i)) => {
                if let Some(w) = self.wild_dragons.dragons.get_mut(i) {
                    w.dragon.kill();
                }
                true
            }
            _ => false,
        }
    }

    /// `/damage` on an entity: whether it took any (`Entity.hurtServer`).
    pub fn hurt_target(&mut self, key: Key, amount: f32, cause: Cause) -> bool {
        let Key::Mob(i) = key else { return false };
        let Some(m) = self.mobs.get_mut(i) else { return false };
        m.hit_cause = Some(cause);
        m.hurt_server_entry();
        m.meet_mods(&self.mods, self.dimension);
        m.end_hit();
        if m.turns_hit_away(amount, false) {
            m.hit_cause = None;
            return false;
        }
        if let Some(Owner::Player(player)) = cause.by {
            m.player_hit_by(player);
        }
        let before = (m.health, m.alive());
        let killed = m.damage(amount, None, &mut self.rng);
        m.hit_cause = None;
        let hurt = (m.health, m.alive()) != before;
        if killed {
            self.drop_target_loot(i);
        }
        hurt
    }

    /// What a mob a command just killed drops.
    fn drop_target_loot(&mut self, i: usize) {
        let m = &self.mobs[i];
        self.drop_loot_with_fire(m.kind, m.pos, 0, m.burning, m.player_hit_left > 0.0);
    }

    /// Takes the entities out of the level (`Entity.remove(KILLED)`): no
    /// drops of their own, but a chest cart's or boat's contents spill, with
    /// `entity_drops` on (v1.9 Track 6: Java 26.4's
    /// `ContainerEntity.chestVehicleRemoved`; 26.3 spilled them whatever the
    /// rule said).
    pub fn remove_targets(&mut self, mut keys: Vec<Key>) {
        keys.sort_unstable();
        keys.dedup();
        let mut removed = super::relations::RemovedMobs::default();
        // From the back, so earlier places stay good.
        for key in keys.into_iter().rev() {
            match key {
                // v1.13 Track 6: `/kill` lets a mob die, a mod may discard it.
                Key::Mob(i) => self.discard_mob(i, &mut removed),
                Key::Item(i) if i < self.items.len() => drop(self.items.remove(i)),
                Key::Orb(i) if i < self.orbs.len() => drop(self.orbs.remove(i)),
                Key::Cart(i) if i < self.minecarts.len() => {
                    let (cart, drops) = (self.minecarts.remove(i), self.entity_drops);
                    for stack in cart.slots.into_iter().flatten().filter(|_| drops) {
                        self.scatter(stack, cart.pos);
                    }
                    self.clear_cart(cart.id);
                }
                Key::Decor(i) if i < self.decor.len() => drop(self.decor.remove(i)),
                Key::Display(i) if i < self.displays.len() => drop(self.displays.remove(i)),
                Key::Arrow(i) if i < self.arrows.len() => drop(self.arrows.remove(i)),
                Key::Trident(i) if i < self.tridents.len() => drop(self.tridents.remove(i)),
                Key::Tnt(i) if i < self.tnt.len() => drop(self.tnt.remove(i)),
                Key::Crystal(i) => {
                    if let Some(id) = self.crystals.list.get(i).map(|c| c.id) {
                        self.crystals.discard(id);
                    }
                }
                Key::Passing(p) => self.remove_object(p),
                _ => {}
            }
        }
        removed.detach(self);
    }

    /// The mob a key names.
    pub fn target_mob(&mut self, key: Key) -> Option<&mut Mob> {
        match key {
            Key::Mob(i) => self.mobs.get_mut(i),
            _ => None,
        }
    }

    /// `EntityType`s a selector can name: every Java entity id the engine's
    /// tables list.
    pub fn knows_type(id: &str) -> bool {
        id == "player" || super::draw_distance::java_tracking_chunks(id).is_some() || MobKind::from_name(id).is_some()
    }
}

/// Every Java entity id the engine's tables list, sorted.
pub fn types() -> impl Iterator<Item = &'static str> {
    super::draw_distance::TRACKING.iter().map(|(id, _)| *id)
}
