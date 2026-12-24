//! Command construction and Java save fields for the native entity lists
//! outside the mob registry. The command and `execute summon` share the
//! constructor. Selectors, `data` and initial NBT use the same codecs.

use glam::{DVec3, IVec3};

use super::carts::{state_from_tag, state_tag};
use super::entity_nbt::{changed, slots_tag, stack_from_tag, stack_tag};
use super::reader::Position;
use super::{LevelRef, Server, Source, Target};
use crate::color::DyeColor;
use crate::entity::Entities;
use crate::entity::decor::{self, Decor, Kind as DecorKind};
use crate::entity::dragon::{self, Dragon, Phase};
use crate::entity::minecart::{CartKind, Minecart};
use crate::entity::objects::Object;
use crate::entity::passing::Passing;
use crate::entity::targets::Key;
use crate::inventory::Stack;
use crate::nbt::{Compound, Tag};
use crate::world::block::Block;
use crate::world::end_blocks::Dir;
use crate::world::falling::FallingBlock;

mod projectiles;
mod references;

impl Server<'_> {
    pub(super) fn summon_object(
        &mut self,
        source: &Source,
        kind: Object,
        pos: Position,
        nbt: Option<&Compound>,
    ) -> Result<i32, String> {
        let level = self.source_level(source)?;
        let target = self.summon_object_at(level, kind, pos.resolve(&self.at(source)), nbt)?;
        self.say(format!("Summoned new {}", self.name(target)));
        Ok(1)
    }

    pub(super) fn summon_object_at(
        &mut self,
        level: usize,
        kind: Object,
        pos: DVec3,
        nbt: Option<&Compound>,
    ) -> Result<Target, String> {
        self.summonable_at(level, pos)?;
        let uuid = self.summon_uuid(level, nbt)?;
        // Validate mandatory payloads before appending to any list. An
        // empty item would otherwise be discarded on the first tick.
        let stack = match kind {
            Object::Item => nbt.and_then(|n| n.compound("Item")).and_then(stack_from_tag),
            Object::Spawner => nbt.and_then(|n| n.compound("item")).and_then(stack_from_tag),
            _ => None,
        };
        let state = if kind == Object::Falling { nbt.map(falling_state).transpose()? } else { None };
        let l = &mut self.levels[level];
        let key = l.entities.spawn_object(l.world, kind, pos, stack, state)?;
        if let Some(id) = uuid {
            *l.target_uuid_mut(key).expect("the new object") = id;
        }
        let target = Target::Entity(level, key);
        if let Some(nbt) = nbt {
            let old = self.entity_data(target);
            let mut new = old.clone();
            // Entity.load reads whole fields. In particular a supplied
            // stack replaces a constructor's stack, including components.
            for (key, value) in nbt.iter() {
                if key != "Pos" {
                    new.put(key, value.clone());
                }
            }
            self.set_entity_data(target, &old, &new)?;
        }
        Ok(target)
    }
}

fn number(c: &Compound, key: &str, fallback: f64) -> f64 {
    c.number(key).filter(|v| v.is_finite()).unwrap_or(fallback)
}

fn float(c: &Compound, key: &str, fallback: f32) -> f32 {
    c.number(key).map(|v| v as f32).filter(|v| v.is_finite()).unwrap_or(fallback)
}

fn block_pos(tag: &Tag) -> Option<IVec3> {
    if tag.collection_len()? != 3 {
        return None;
    }
    let part = |i| tag.collection_get(i)?.as_i32();
    Some(IVec3::new(part(0)?, part(1)?, part(2)?))
}

fn colour_name(colour: DyeColor) -> String {
    colour.adjective().replace(' ', "_")
}

pub(super) fn vehicle_tag(e: &Minecart, out: &mut Compound) {
    if let CartKind::Cushion { colour } = e.kind {
        out.put("color", Tag::string(colour_name(DyeColor::ALL[colour as usize])));
    }
    if e.slot_count() != 0 {
        out.put("Items", slots_tag(e.slots[..e.slot_count()].iter().copied().enumerate()));
    }
}

pub(super) fn apply_vehicle(e: &mut Minecart, old: &Compound, new: &Compound) {
    if let CartKind::Cushion { colour } = &mut e.kind
        && changed(old, new, "color")
    {
        let name = new.string("color").unwrap_or("white");
        *colour = DyeColor::ALL.into_iter().position(|c| colour_name(c) == name).unwrap_or(0) as u8;
    }
    let count = e.slot_count();
    if count != 0 && changed(old, new, "Items") {
        e.slots.fill(None);
        for item in new.list("Items").unwrap_or_default().iter().filter_map(Tag::as_compound) {
            if let Some(i) = item.int("Slot").filter(|&i| (0..count as i32).contains(&i)) {
                e.slots[i as usize] = stack_from_tag(item);
            }
        }
    }
}

/// Validate the pair before either a summon or a data edit changes the world.
pub(super) fn falling_state(data: &Compound) -> Result<Block, String> {
    let block = match data.get("BlockState") {
        None => Block::SAND,
        Some(tag) => state_from_tag(tag).filter(|b| *b != Block::AIR).ok_or("Invalid falling block BlockState")?,
    };
    if let Some(tag) = data.get("TileEntityData") {
        let contents = tag.as_compound().ok_or("TileEntityData must be a compound")?;
        if !super::block_nbt::accepts_input(block) {
            return Err("This falling block cannot load TileEntityData".into());
        }
        super::block_nbt::check_input(block, contents)?;
    }
    Ok(block)
}

fn falling_tag(f: &FallingBlock, out: &mut Compound) {
    out.put("Motion", Tag::doubles((f.motion() / 20.).to_array()));
    out.put("PortalCooldown", Tag::Int(i32::from(f.portal_cooldown)));
    out.put("BlockState", state_tag(f.block));
    if let Some(data) = &f.block_data {
        out.put("TileEntityData", data.as_ref().clone());
    }
    out.put("Time", Tag::Int(f.time as i32));
    let s = f.settings();
    out.put("DropItem", Tag::bool(s.drop_item));
    out.put("CancelDrop", Tag::bool(s.cancel_drop));
    out.put("HurtEntities", Tag::bool(s.hurt_entities));
    out.put("FallHurtAmount", Tag::Float(s.amount));
    out.put("FallHurtMax", Tag::Int(s.max));
}

pub(super) fn apply_falling(f: &mut FallingBlock, old: &Compound, new: &Compound, block: Option<Block>) {
    if changed(old, new, "Time") {
        f.time = new.int("Time").unwrap_or(0).max(0) as u32;
    }
    if let Some(block) = block {
        f.block = block;
    }
    if changed(old, new, "TileEntityData") {
        f.block_data = new.get("TileEntityData").cloned().map(Into::into);
    }
    if ["BlockState", "DropItem", "CancelDrop", "HurtEntities", "FallHurtAmount", "FallHurtMax"]
        .iter()
        .any(|key| changed(old, new, key))
    {
        let mut s = f.settings();
        s.drop_item = new.boolean("DropItem").unwrap_or(true);
        s.cancel_drop = new.boolean("CancelDrop").unwrap_or(false);
        s.hurt_entities = new.boolean("HurtEntities").unwrap_or(f.block.is_anvil());
        s.amount = float(new, "FallHurtAmount", 0.);
        s.max = new.int("FallHurtMax").unwrap_or(40);
        f.settings = Some(s);
    }
}

const ARMOR: [&str; 4] = ["head", "chest", "legs", "feet"];
const HORIZONTAL: [IVec3; 4] = [IVec3::Z, IVec3::NEG_X, IVec3::NEG_Z, IVec3::X];

fn decor_tag(d: &Decor, out: &mut Compound) {
    d.settings().write(d.kind, out);
    if d.is_hanging() {
        out.put("block_pos", Tag::IntArray(d.cell.to_array().to_vec()));
    }
    match d.kind {
        DecorKind::Stand | DecorKind::Mannequin => {
            out.put("Health", Tag::Float(d.health));
            out.put("Fire", Tag::Short(d.fire as i16));
            let mut equipment = Compound::new();
            let hands = ["mainhand", "offhand"].into_iter().zip(d.settings().hands);
            for (key, stack) in ARMOR.into_iter().zip(d.armor).chain(hands) {
                if let Some(stack) = stack {
                    equipment.put(key, Tag::Compound(stack_tag(&stack)));
                }
            }
            out.put("equipment", Tag::Compound(equipment));
        }
        DecorKind::Frame { .. } => {
            out.put("Facing", Tag::Byte(Dir::from_offset(d.facing).unwrap_or(Dir::Down) as i8));
            out.put("ItemRotation", Tag::Byte(d.rotation as i8));
            if let Some(stack) = d.item {
                out.put("Item", Tag::Compound(stack_tag(&stack)));
            }
        }
        DecorKind::Painting(i) => {
            let facing = HORIZONTAL.iter().position(|v| *v == d.facing).unwrap_or(0);
            out.put("facing", Tag::Byte(facing as i8));
            out.put("variant", Tag::string(format!("minecraft:{}", decor::PAINTINGS[i as usize].0)));
        }
    }
}

fn apply_decor(d: &mut Decor, old: &Compound, new: &Compound) {
    let kind = d.kind;
    if !matches!(kind, DecorKind::Painting(_)) {
        d.settings_mut().read(kind, new);
    }
    if d.is_hanging()
        && changed(old, new, "block_pos")
        && let Some(cell) = new.get("block_pos").and_then(block_pos)
        && cell.as_dvec3().distance_squared(d.cell.as_dvec3()) < 256.
    {
        d.cell = cell;
        d.pos = cell.as_dvec3() + DVec3::new(0.5, 0., 0.5);
        d.previous_pos = d.pos;
    }
    match d.kind {
        DecorKind::Stand | DecorKind::Mannequin => {
            if changed(old, new, "Health") {
                d.health = float(new, "Health", decor::STAND_HEALTH).clamp(0., decor::STAND_HEALTH);
            }
            if changed(old, new, "Fire") {
                d.fire = new.int("Fire").unwrap_or(-1) as i16 as i32;
            }
            if changed(old, new, "equipment") {
                let read = |k: &str| new.compound("equipment").and_then(|e| e.compound(k)).and_then(stack_from_tag);
                d.armor = ARMOR.map(read);
                d.settings_mut().hands = ["mainhand", "offhand"].map(read);
            }
        }
        DecorKind::Frame { .. } => {
            if changed(old, new, "Facing") {
                d.facing = Dir::ALL[new.int("Facing").unwrap_or(0).rem_euclid(6) as usize].offset();
            }
            if changed(old, new, "ItemRotation") {
                d.rotation = new.int("ItemRotation").unwrap_or(0).rem_euclid(i32::from(decor::ROTATIONS)) as u8;
            }
            if changed(old, new, "Item") {
                d.item = new.compound("Item").and_then(stack_from_tag).map(|s| Stack { count: 1, ..s });
            }
        }
        DecorKind::Painting(_) => {
            if changed(old, new, "facing") {
                d.facing = HORIZONTAL[new.int("facing").unwrap_or(0).rem_euclid(4) as usize];
            }
            if changed(old, new, "variant") {
                let id = new.string("variant").unwrap_or_default();
                let path = id.strip_prefix("minecraft:").unwrap_or(id);
                let i = decor::PAINTINGS.iter().position(|p| p.0 == path).unwrap_or(0);
                d.kind = DecorKind::Painting(i as u8);
            }
        }
    }
}

// The game's saved phase order predates Java's Takeoff at index 4.
const PHASES: [Phase; 11] = [
    Phase::HoldingPattern,
    Phase::Strafe(crate::entity::PlayerId::HOST),
    Phase::LandingApproach,
    Phase::Landing,
    Phase::Takeoff,
    Phase::SittingFlaming,
    Phase::SittingScanning,
    Phase::SittingAttacking,
    Phase::Charging,
    Phase::Dying,
    Phase::Hovering,
];

fn dragon_tag(d: &Dragon, out: &mut Compound) {
    let index = PHASES.iter().position(|p| std::mem::discriminant(p) == std::mem::discriminant(&d.phase)).unwrap_or(0);
    out.put("DragonPhase", Tag::Int(index as i32));
    out.put("Health", Tag::Float(d.health));
}

fn apply_dragon(d: &mut Dragon, old: &Compound, new: &Compound) {
    if changed(old, new, "DragonPhase") {
        let index = new.int("DragonPhase").unwrap_or(0) as usize;
        d.set_phase(PHASES.get(index).copied().unwrap_or(Phase::HoldingPattern));
    }
    if changed(old, new, "Health") {
        d.health = float(new, "Health", dragon::MAX_HEALTH).clamp(0., dragon::MAX_HEALTH);
    }
}

pub(super) fn object_tag(level: &LevelRef, key: Key, out: &mut Compound) {
    let e = &*level.entities;
    match key {
        Key::Tnt(i) => {
            let t = &e.tnt[i];
            out.put("fuse", Tag::Short((t.fuse * 20.).round() as i16));
            out.put("block_state", state_tag(t.block));
            out.put("explosion_power", Tag::Float(t.power));
        }
        Key::Crystal(i) => {
            let c = &e.crystals.list[i];
            out.put("ShowBottom", Tag::bool(c.show_bottom));
            out.put("Invulnerable", Tag::bool(c.invulnerable));
            if let Some(p) = c.beam {
                out.put("beam_target", Tag::IntArray(p.to_array().to_vec()));
            }
        }
        Key::Decor(i) => decor_tag(&e.decor[i], out),
        Key::Passing(Passing::Falling(i)) => falling_tag(&level.world.falling_blocks()[i], out),
        Key::Passing(Passing::Fangs(i)) => {
            out.put("Warmup", Tag::Int(e.fangs[i].warmup));
        }
        Key::Passing(Passing::Bolt(i)) => {
            out.put("Silent", Tag::bool(e.lightning[i].silent));
        }
        Key::Passing(Passing::Spawner(i)) => {
            let s = &e.item_spawners[i];
            out.put("item", Tag::Compound(stack_tag(&s.item)));
            out.put("spawn_item_after_ticks", Tag::Long(i64::from(s.lifetime)));
        }
        Key::Passing(Passing::Dragon(i)) => dragon_tag(&e.wild_dragons.dragons[i].dragon, out),
        Key::Dragon => {
            if let Some(d) = e.fight.as_ref().and_then(|f| f.dragon.as_ref()) {
                dragon_tag(d, out);
            }
        }
        _ => projectiles::write(e, key, out),
    }
}

pub(super) fn apply_object(e: &mut Entities, key: Key, old: &Compound, new: &Compound) {
    match key {
        Key::Tnt(i) => {
            let t = &mut e.tnt[i];
            if changed(old, new, "fuse") {
                t.fuse = f32::from(new.int("fuse").unwrap_or(80) as i16) / 20.;
            }
            if changed(old, new, "block_state") {
                t.block = new.get("block_state").and_then(state_from_tag).unwrap_or(Block::TNT);
            }
            if changed(old, new, "explosion_power") {
                t.power = float(new, "explosion_power", crate::entity::tnt::POWER).clamp(0., 128.);
            }
        }
        Key::Crystal(i) => {
            let c = &mut e.crystals.list[i];
            if changed(old, new, "ShowBottom") {
                c.show_bottom = new.boolean("ShowBottom").unwrap_or(true);
            }
            if changed(old, new, "Invulnerable") {
                c.invulnerable = new.boolean("Invulnerable").unwrap_or(false);
            }
            if changed(old, new, "beam_target") {
                c.beam = new.get("beam_target").and_then(block_pos);
            }
        }
        Key::Decor(i) => apply_decor(&mut e.decor[i], old, new),
        Key::Passing(Passing::Fangs(i)) if changed(old, new, "Warmup") => {
            e.fangs[i].warmup = new.int("Warmup").unwrap_or(0);
        }
        Key::Passing(Passing::Bolt(i)) if changed(old, new, "Silent") => {
            e.lightning[i].silent = new.boolean("Silent").unwrap_or(false);
        }
        Key::Passing(Passing::Spawner(i)) => {
            let s = &mut e.item_spawners[i];
            if changed(old, new, "item")
                && let Some(stack) = new.compound("item").and_then(stack_from_tag)
            {
                s.item = stack;
            }
            if changed(old, new, "spawn_item_after_ticks") {
                s.age = 0;
                s.lifetime =
                    new.get("spawn_item_after_ticks").and_then(Tag::as_i64).unwrap_or(0).clamp(0, i64::from(i32::MAX))
                        as u32;
            }
        }
        Key::Passing(Passing::Dragon(i)) => apply_dragon(&mut e.wild_dragons.dragons[i].dragon, old, new),
        Key::Dragon => {
            if let Some(d) = e.fight.as_mut().and_then(|f| f.dragon.as_mut()) {
                apply_dragon(d, old, new);
            }
        }
        _ => projectiles::apply(e, key, old, new),
    }
}
