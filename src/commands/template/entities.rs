//! Additional entity fields for structure files. Positions live in the
//! template's local coordinates. Identity and riders stay in the world.
use glam::{DVec3, IVec3};

use super::{EntityInfo, Mirror, Rotation, Server, Target, TemplateCmd, transform};
use crate::color::DyeColor;
use crate::commands::block_nbt::CommandBlocks;
use crate::commands::carts;
use crate::commands::entity_nbt::{motion_of, stack_from_tag, stack_tag};
use crate::entity::custom::{Summoned, full_id};
use crate::entity::decor::{Decor, Kind, PAINTINGS};
use crate::entity::minecart::{CartKind, Minecart};
use crate::entity::targets::Key;
use crate::entity::tnt::PrimedTnt;
use crate::entity::trident::{Pickup, Trident};
use crate::entity::{Arrow, Entities, Rng, XpOrb};
use crate::inventory::Stack;
use crate::item::Item;
use crate::nbt::{Compound, Tag};

const FACES: [IVec3; 6] = [IVec3::NEG_Y, IVec3::Y, IVec3::NEG_Z, IVec3::Z, IVec3::NEG_X, IVec3::X];
const WALLS: [IVec3; 4] = [IVec3::Z, IVec3::NEG_X, IVec3::NEG_Z, IVec3::X];
const ARMOR: [&str; 4] = ["head", "chest", "legs", "feet"];

fn color_name(color: DyeColor) -> String {
    color.adjective().replace(' ', "_")
}

fn read_cell(data: &Compound, key: &str) -> Option<IVec3> {
    let Tag::IntArray(v) = data.get(key)? else { return None };
    let p = IVec3::from_array(v.as_slice().try_into().ok()?);
    (p.as_i64vec3().abs().max_element() <= 30_000_000).then_some(p)
}

fn save_cart(c: &Minecart, out: &mut Compound) {
    if c.kind.is_minecart() {
        out.put("FlippedRotation", Tag::bool(c.flipped));
    }
    if matches!(c.kind, CartKind::Chest | CartKind::Hopper | CartKind::Boat { chest: true, .. }) {
        let items = c.slots.iter().enumerate().filter_map(|(i, s)| {
            let mut entry = stack_tag(s.as_ref()?);
            entry.put("Slot", Tag::Byte(i as i8));
            Some(Tag::Compound(entry))
        });
        out.put("Items", Tag::List(items.collect()));
    }
    match c.kind {
        CartKind::Cushion { colour } => {
            out.put("color", Tag::String(color_name(DyeColor::ALL[usize::from(colour)])));
        }
        CartKind::Furnace => {
            out.put("Fuel", Tag::Short(c.fuel as i16));
            out.put("PushX", Tag::Double(c.push.x));
            out.put("PushZ", Tag::Double(c.push.z));
        }
        CartKind::Hopper => {
            out.put("Enabled", Tag::bool(!c.disabled));
        }
        CartKind::Tnt => {
            out.put("fuse", Tag::Int(c.fuse.map_or(-1, i32::from)));
        }
        CartKind::CommandBlock => {
            let mut fields = serde_json::Map::new();
            c.command_block.save(&mut fields);
            CommandBlocks::write_fields(out, fields);
        }
        _ => {}
    }
}

fn load_cart(c: &mut Minecart, data: &Compound) {
    c.flipped = data.boolean("FlippedRotation").unwrap_or(false);
    let capacity = match c.kind {
        CartKind::Chest | CartKind::Boat { chest: true, .. } => 27,
        CartKind::Hopper => 5,
        _ => 0,
    };
    for entry in data.list("Items").unwrap_or_default().iter().filter_map(Tag::as_compound) {
        if let Some(slot) = entry.int("Slot").and_then(|n| c.slots[..capacity].get_mut(n as usize)) {
            *slot = stack_from_tag(entry);
        }
    }
    match c.kind {
        CartKind::Furnace => {
            let force = |key| data.number(key).filter(|v| v.is_finite() && v.abs() <= 10.0).unwrap_or(0.0);
            c.fuel = data.int("Fuel").unwrap_or(0).clamp(0, 32_000) as u16;
            c.push = DVec3::new(force("PushX"), 0., force("PushZ"));
        }
        CartKind::Hopper => c.disabled = !data.boolean("Enabled").unwrap_or(true),
        CartKind::Tnt => c.fuse = data.int("fuse").and_then(|n| u16::try_from(n).ok()),
        CartKind::CommandBlock => {
            c.command_block = crate::world::command_block::Base::load(&CommandBlocks::read_fields(data))
        }
        _ => {}
    }
}

fn save_decor(d: &Decor, out: &mut Compound) {
    if d.is_hanging() {
        out.put("block_pos", Tag::IntArray(d.cell.to_array().into()));
    }
    let facing = |sides: &[IVec3]| Tag::Byte(sides.iter().position(|&face| face == d.facing).unwrap_or_default() as i8);
    match d.kind {
        Kind::Frame { .. } => {
            out.put("Facing", facing(&FACES));
            if let Some(item) = &d.item {
                out.put("Item", Tag::Compound(stack_tag(item)));
            }
            out.put("ItemRotation", Tag::Byte(d.rotation as i8));
        }
        Kind::Painting(i) => {
            out.put("facing", facing(&WALLS));
            out.put("variant", Tag::String(full_id(PAINTINGS[usize::from(i)].0)));
        }
        Kind::Stand => {
            out.put("Health", Tag::Float(d.health));
            out.put("Fire", Tag::Short(d.fire as i16));
            let mut equipment = Compound::new();
            for (name, s) in ARMOR.into_iter().zip(&d.armor) {
                if let Some(stack) = s {
                    equipment.put(name, Tag::Compound(stack_tag(stack)));
                }
            }
            if !equipment.is_empty() {
                out.put("equipment", Tag::Compound(equipment));
            }
        }
    }
}

fn decor(id: &str, at: DVec3, data: &Compound, cmd: &TemplateCmd) -> Option<Decor> {
    let (kind, faces, key) = match id {
        "armor_stand" => {
            let mut stand = Decor::dispensed_stand(at.floor().as_ivec3(), 0.0);
            stand.pos = at;
            stand.previous_pos = at;
            if let Some(health) = data.number("Health").filter(|n| n.is_finite()) {
                stand.health = health.clamp(0., 20.) as f32;
            }
            stand.fire = data.int("Fire").unwrap_or(-1) as i16 as i32;
            if let Some(equipment) = data.compound("equipment") {
                for (name, slot) in ARMOR.into_iter().zip(&mut stand.armor) {
                    *slot = equipment.compound(name).and_then(stack_from_tag);
                }
            }
            return Some(stand);
        }
        "painting" => {
            let variant = data.string("variant").map(crate::datapack::bare)?;
            let i = PAINTINGS.iter().position(|p| p.0 == variant)?;
            (Kind::Painting(i as u8), WALLS.as_slice(), "facing")
        }
        "glow_item_frame" | "item_frame" => (Kind::Frame { glow: id == "glow_item_frame" }, FACES.as_slice(), "Facing"),
        _ => return None,
    };
    let mut cell = at.floor().as_ivec3();
    // A painting's geometric centre may lie in a different block. Keep a
    // file's optional anchor local even when a caller did not transform it.
    if let Some(anchor) = read_cell(data, "block_pos").filter(|p| (p.as_dvec3() - at).abs().max_element() <= 4.0) {
        cell = anchor;
    }
    let facing = *faces.get(data.int(key).unwrap_or(0) as usize)?;
    // HangingEntity.rotate changes the direction used by mirror.
    let turned = transform(facing, Mirror::None, cmd.rotation);
    let mut d = Decor::new(kind, cell, transform(turned, cmd.mirror, Rotation::None));
    if matches!(kind, Kind::Frame { .. }) {
        d.item = data.compound("Item").and_then(stack_from_tag).map(|s| Stack { count: 1, ..s });
        d.rotation = data.int("ItemRotation").unwrap_or(0).rem_euclid(8) as u8;
    }
    Some(d)
}

pub(super) fn capture(server: &Server<'_>, level: usize, key: Key, origin: IVec3, pos: DVec3) -> Option<EntityInfo> {
    let all = &*server.levels[level].entities;
    let mut out = server.entity_data(Target::Entity(level, key));
    let mut block_pos = pos.floor().as_ivec3();
    let mut id = full_id(&all.target_type(key));
    let motion = |v: DVec3| Tag::doubles((v / 20.).to_array());
    match key {
        Key::Mob(i) => {
            if let Some(custom) = all.mobs[i].custom_id() {
                id = custom.to_owned();
            }
        }
        Key::Item(_) | Key::Orb(_) | Key::Display(_) => {}
        Key::Cart(i) => save_cart(&all.minecarts[i], &mut out),
        Key::Decor(i) => {
            let decoration = &all.decor[i];
            if matches!(decoration.kind, Kind::Painting(_)) {
                block_pos = decoration.cell.wrapping_sub(origin);
            }
            save_decor(decoration, &mut out);
        }
        Key::Tnt(i) => {
            let t = &all.tnt[i];
            out.put("fuse", Tag::Short((t.fuse * 20.).round() as i16));
            out.put("Motion", motion(t.vel));
        }
        Key::Crystal(i) => {
            let c = &all.crystals.list[i];
            out.put("ShowBottom", Tag::bool(c.show_bottom));
            out.put("Invulnerable", Tag::bool(c.invulnerable));
            if let Some(p) = c.beam {
                out.put("beam_target", Tag::IntArray(p.to_array().into()));
            }
        }
        Key::Arrow(i) => {
            let a = &all.arrows[i];
            out.put("item", Tag::Compound(stack_tag(&a.pickup_stack())));
            out.put("pickup", Tag::Byte(i8::from(a.pickup)));
            out.put("crit", Tag::bool(a.critical));
            out.put("inGround", Tag::bool(a.is_stuck()));
            out.put("shake", Tag::Byte(a.shake.round() as i8));
            out.put("damage", Tag::Double(a.java_base.unwrap_or(2.0)));
            out.put("Motion", motion(a.velocity()));
        }
        Key::Trident(i) => {
            let t = &all.tridents[i];
            out.put("item", Tag::Compound(stack_tag(&t.stack)));
            out.put("pickup", Tag::Byte(t.pickup as i8));
            out.put("inGround", Tag::bool(t.in_ground));
            out.put("shake", Tag::Byte(t.shake as i8));
            out.put("Fire", Tag::Short(t.fire as i16));
            out.put("Motion", Tag::doubles(t.vel.to_array()));
        }
        // A dragon belongs to one End fight. Short-lived client visuals
        // have no saved entity in the level.
        Key::Dragon | Key::Passing(_) => return None,
    }
    out.put("id", Tag::String(id));
    Some(EntityInfo { pos, block_pos, nbt: out })
}

fn vehicle(id: &str, data: &Compound) -> Option<CartKind> {
    if let Some(k) = carts::from_id(id) {
        return Some(k);
    }
    if id == "cushion" {
        let color = data.string("color").unwrap_or("white");
        let colour = DyeColor::ALL.into_iter().find(|c| color_name(*c) == color)? as u8;
        return Some(CartKind::Cushion { colour });
    }
    if !(id.ends_with("_boat") || id.ends_with("_raft")) {
        return None;
    }
    CartKind::from_item(crate::crafting::book::java_item(id)?).filter(|kind| kind.boat().is_some())
}

/// Make a fresh entity before merging the common fields. Never transfer
/// ownership, player data or an original UUID from the template.
pub(super) fn spawn(entities: &mut Entities, at: DVec3, id: &str, data: &Compound, cmd: &TemplateCmd) -> Option<Key> {
    if !at.is_finite() || at.abs().max_element() >= 30_000_000.0 {
        return None;
    }
    if let Some(kind) = crate::entity::display::Kind::from_id(id) {
        return Some(entities.spawn_display(kind, at));
    }
    if let Some(mob) = Summoned::from_id(id) {
        entities.spawn(mob.kind, at);
        entities.mobs.last_mut()?.unfinalize();
        if let Some(def) = mob.custom {
            entities.dress_last(def);
        }
        return Some(Key::Mob(entities.mobs.len() - 1));
    }
    let id = crate::datapack::bare(id);
    if let Some(kind) = vehicle(id, data) {
        entities.spawn_cart(kind, at);
        load_cart(entities.minecarts.last_mut()?, data);
        return Some(Key::Cart(entities.minecarts.len() - 1));
    }
    if let Some(d) = decor(id, at, data, cmd) {
        entities.decor.push(d);
        return Some(Key::Decor(entities.decor.len() - 1));
    }
    let vel = || motion_of(data) * 20.;
    let shake = || data.int("shake").unwrap_or(0).clamp(0, 7) as u8;
    match id {
        "item" => {
            let stack = stack_from_tag(data.compound("Item")?)?;
            entities.pop_item_at(stack, at);
            Some(Key::Item(entities.items.len() - 1))
        }
        "experience_orb" => {
            let id = entities.fresh_orb_id();
            let mut orb = XpOrb::new(1, at, &mut Rng::new(u64::from(id)));
            orb.id = id;
            entities.orbs.push(orb);
            Some(Key::Orb(entities.orbs.len() - 1))
        }
        "end_crystal" => {
            let beam = read_cell(data, "beam_target");
            entities.crystals.spawn(
                at,
                beam,
                data.boolean("ShowBottom").unwrap_or(true),
                data.boolean("Invulnerable").unwrap_or(false),
            );
            Some(Key::Crystal(entities.crystals.list.len() - 1))
        }
        "tnt" => {
            let ticks = data.int("fuse").unwrap_or(80).clamp(0, i32::from(i16::MAX));
            entities.tnt.push(PrimedTnt::new(at, vel(), ticks as f32 / 20.));
            Some(Key::Tnt(entities.tnt.len() - 1))
        }
        "arrow" | "spectral_arrow" => {
            let mut a = Arrow::dispensed(at, vel());
            a.pickup = data.int("pickup") == Some(1);
            a.critical = data.boolean("crit").unwrap_or(false);
            if let Some(stack) = data
                .compound("item")
                .and_then(stack_from_tag)
                .filter(|s| matches!(s.item, Item::ARROW | Item::SPECTRAL_ARROW | Item::TIPPED_ARROW))
            {
                a.fill(&stack);
            }
            a.spectral = id == "spectral_arrow";
            a.java_base = data.number("damage").filter(|n| n.is_finite() && *n >= 0.);
            if data.boolean("inGround") == Some(true) {
                a.set_stuck(shake());
            }
            entities.arrows.push(a);
            Some(Key::Arrow(entities.arrows.len() - 1))
        }
        "trident" => {
            let pickup = match data.int("pickup") {
                Some(1) => Pickup::Allowed,
                Some(2) => Pickup::CreativeOnly,
                _ => Pickup::Disallowed,
            };
            let stack = data
                .compound("item")
                .and_then(stack_from_tag)
                .filter(|s| s.item == crate::weapons::TRIDENT)
                .unwrap_or_else(|| Stack::new(crate::weapons::TRIDENT, 1));
            let mut t = Trident::new(stack, at, motion_of(data), None, pickup);
            t.in_ground = data.boolean("inGround").unwrap_or(false);
            t.shake = shake();
            t.fire = data.int("Fire").unwrap_or(0).clamp(0, i32::from(i16::MAX)) as u16;
            entities.tridents.push(t);
            Some(Key::Trident(entities.tridents.len() - 1))
        }
        _ => None,
    }
}
