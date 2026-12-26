//! Projectile and area-effect-cloud save fields. Stacks go through the
//! ordinary item codec, including custom potion and fireworks components.

use super::*;
use crate::enchant::Enchantment;
use crate::entity::Arrow;
use crate::entity::lingering::Cloud;
use crate::entity::thrown::Kind;
use crate::entity::trident::Pickup;
use crate::inventory::components::Payload;
use crate::item::Item;
use crate::potion::Potion;

fn one(tag: &Compound, key: &str) -> Option<Stack> {
    tag.compound(key).and_then(stack_from_tag).map(|s| Stack { count: 1, ..s })
}

fn projectile_item(kind: Kind) -> Option<Item> {
    Some(match kind {
        Kind::Snowball => Item::SNOWBALL,
        Kind::Egg => Item::EGG,
        Kind::BlueEgg => crate::content::farm_variant::BLUE_EGG,
        Kind::BrownEgg => crate::content::farm_variant::BROWN_EGG,
        Kind::ExperienceBottle => Item::EXPERIENCE_BOTTLE,
        Kind::IceBall => crate::content::ice_ball::ICE_BALL,
        Kind::WindCharge | Kind::BreezeWindCharge | Kind::LlamaSpit => return None,
    })
}

fn cloud_tag(c: &Cloud, out: &mut Compound) {
    out.put("Age", Tag::Int(c.age as i32));
    out.put("WaitTime", Tag::Int(c.wait_time as i32));
    out.put("Duration", Tag::Int(c.duration));
    out.put("ReapplicationDelay", Tag::Int(c.reapplication_delay as i32));
    out.put("DurationOnUse", Tag::Int(c.duration_on_use));
    out.put("Radius", Tag::Float(c.radius));
    out.put("RadiusOnUse", Tag::Float(c.radius_on_use));
    out.put("RadiusPerTick", Tag::Float(c.radius_per_tick));
    let stack = c.own.unwrap_or_else(|| Stack::lingering_potion(c.potion));
    if let Some(contents) = stack_tag(&stack).compound("components").and_then(|t| t.get("minecraft:potion_contents")) {
        out.put("potion_contents", contents.clone());
    }
    out.put("potion_duration_scale", Tag::Float(c.duration_scale.unwrap_or_else(|| stack.potion_duration_scale())));
}

fn apply_cloud(c: &mut Cloud, old: &Compound, new: &Compound) {
    c.age = new.int("Age").unwrap_or(0).max(0) as u32;
    c.wait_time = new.int("WaitTime").unwrap_or(20).max(0) as u32;
    c.duration = new.int("Duration").unwrap_or(-1);
    c.reapplication_delay = new.int("ReapplicationDelay").unwrap_or(20).max(0) as u32;
    c.duration_on_use = new.int("DurationOnUse").unwrap_or(0);
    c.radius = float(new, "Radius", 3.).clamp(0., 32.);
    c.radius_on_use = float(new, "RadiusOnUse", 0.);
    c.radius_per_tick = float(new, "RadiusPerTick", 0.);
    if changed(old, new, "potion_duration_scale") {
        c.duration_scale = Some(float(new, "potion_duration_scale", 1.));
    }
    if changed(old, new, "potion_contents") {
        let mut stack = Compound::new();
        stack.put("id", Tag::string("minecraft:lingering_potion"));
        let mut components = Compound::new();
        if let Some(contents) = new.get("potion_contents") {
            components.put("minecraft:potion_contents", contents.clone());
        }
        stack.put("components", Tag::Compound(components));
        c.own = stack_from_tag(&stack);
        c.potion = c.own.and_then(|s| s.potion_contents()?.potion).unwrap_or(Potion::WATER);
    }
}

fn arrow_tag(a: &Arrow, out: &mut Compound) {
    out.put("item", Tag::Compound(stack_tag(&a.pickup_stack())));
    out.put("life", Tag::Short((a.age * 20.).round() as i16));
    out.put("shake", Tag::Byte(a.shake as u8 as i8));
    out.put("inGround", Tag::bool(a.stuck));
    out.put("pickup", Tag::Byte(if a.creative_only { 2 } else { i8::from(a.pickup) }));
    out.put("damage", Tag::Double(a.java_base.unwrap_or(2.)));
    out.put("crit", Tag::bool(a.critical));
    out.put("PierceLevel", Tag::Byte(a.enchants.level(Enchantment::Piercing) as i8));
    out.put("Fire", Tag::Short(a.fire as i16));
    if a.spectral {
        out.put("Duration", Tag::Int(a.spectral_duration as i32));
    }
}

fn apply_arrow(a: &mut Arrow, old: &Compound, new: &Compound) {
    if changed(old, new, "item") {
        a.replace_pickup(one(new, "item"));
    }
    if changed(old, new, "pickup") {
        let pickup = new.int("pickup").unwrap_or(0);
        a.pickup = pickup == 1;
        a.creative_only = pickup == 2;
    }
    if changed(old, new, "life") {
        a.age = f32::from(new.int("life").unwrap_or(0) as i16) / 20.;
    }
    if changed(old, new, "shake") {
        a.shake = f32::from(new.int("shake").unwrap_or(0) as u8);
    }
    if changed(old, new, "inGround") {
        a.stuck = new.boolean("inGround").unwrap_or(false);
    }
    if changed(old, new, "damage") {
        a.java_base = Some(number(new, "damage", 2.));
    }
    if changed(old, new, "crit") {
        a.critical = new.boolean("crit").unwrap_or(false);
    }
    if changed(old, new, "PierceLevel") {
        a.enchants.set(Enchantment::Piercing, new.int("PierceLevel").unwrap_or(0).clamp(0, 15) as u8);
    }
    if changed(old, new, "Fire") {
        a.fire = new.int("Fire").unwrap_or(0).clamp(0, i16::MAX as i32) as u16;
    }
    if a.spectral && changed(old, new, "Duration") {
        a.spectral_duration = new.int("Duration").unwrap_or(200).max(0) as u32;
    }
    if changed(old, new, "Motion") && !changed(old, new, "Rotation") && a.vel != DVec3::ZERO {
        a.dir = a.vel.normalize_or_zero().as_vec3();
    }
}

pub(super) fn write(e: &Entities, key: Key, out: &mut Compound) {
    let mut item = |stack| {
        out.put("Item", Tag::Compound(stack_tag(&stack)));
    };
    match key {
        Key::Arrow(i) => arrow_tag(&e.arrows[i], out),
        Key::Trident(i) => {
            let t = &e.tridents[i];
            out.put("item", Tag::Compound(stack_tag(&t.stack)));
            out.put("pickup", Tag::Byte(t.pickup as i8));
            out.put("life", Tag::Short(t.life as i16));
            out.put("shake", Tag::Byte(t.shake as i8));
            out.put("inGround", Tag::bool(t.in_ground));
            out.put("DealtDamage", Tag::bool(t.dealt_damage));
            out.put("Fire", Tag::Short(t.fire as i16));
        }
        Key::Passing(Passing::Thrown(i)) => {
            let p = &e.thrown[i];
            if let Some(base) = projectile_item(p.kind) {
                item(p.own.unwrap_or_else(|| Stack::new(base, 1)));
            }
        }
        Key::Passing(Passing::Eye(i)) => item(e.eyes[i].shown()),
        Key::Passing(Passing::Pearl(i)) => item(e.pearls[i].shown()),
        Key::Passing(Passing::Potion(i)) => item(e.potions[i].shown()),
        Key::Passing(Passing::Rocket(i)) => {
            let r = &e.fireworks[i];
            out.put("FireworksItem", Tag::Compound(stack_tag(&r.shown())));
            out.put("Life", Tag::Int(r.life as i32));
            out.put("LifeTime", Tag::Int(r.lifetime as i32));
            out.put("ShotAtAngle", Tag::bool(r.shot_at_angle));
        }
        Key::Passing(Passing::Fireball(i)) => {
            let f = &e.fireballs[i];
            item(f.shown());
            out.put("acceleration_power", Tag::Double(f.acceleration.unwrap_or(0.1)));
            if f.large {
                out.put("ExplosionPower", Tag::Byte(f.power as i8));
            }
        }
        Key::Passing(Passing::DragonBall(i)) => {
            out.put("acceleration_power", Tag::Double(e.wild_dragons.fireballs[i].acceleration));
        }
        Key::Passing(Passing::Skull(i)) => {
            let s = &e.wither_skulls[i];
            out.put("acceleration_power", Tag::Double(s.acceleration));
            out.put("dangerous", Tag::bool(s.dangerous));
        }
        Key::Passing(Passing::Bullet(i)) => {
            let b = &e.shulker_bullets[i];
            if let Some(dir) = b.dir {
                out.put("Dir", Tag::Byte(dir as i8));
            }
            out.put("Steps", Tag::Int(b.steps));
            for (name, v) in ["TXD", "TYD", "TZD"].into_iter().zip(b.delta.to_array()) {
                out.put(name, Tag::Double(v));
            }
        }
        Key::Passing(Passing::Cloud(i)) => cloud_tag(&e.clouds[i], out),
        _ => {}
    }
}

pub(super) fn apply(e: &mut Entities, key: Key, old: &Compound, new: &Compound) {
    let has = |key| changed(old, new, key);
    let accel = || number(new, "acceleration_power", 0.1).clamp(-10., 10.);
    match key {
        Key::Arrow(i) => apply_arrow(&mut e.arrows[i], old, new),
        Key::Trident(i) => {
            let t = &mut e.tridents[i];
            if has("item") {
                t.stack = one(new, "item").unwrap_or_else(|| Stack::new(crate::weapons::TRIDENT, 1));
            }
            t.pickup = Pickup::from_id(new.int("pickup").unwrap_or(0) as u64);
            t.life = new.int("life").unwrap_or(0).max(0) as u32;
            t.shake = new.int("shake").unwrap_or(0) as u8;
            t.in_ground = new.boolean("inGround").unwrap_or(false);
            t.dealt_damage = new.boolean("DealtDamage").unwrap_or(false);
            t.fire = new.int("Fire").unwrap_or(0).clamp(0, i16::MAX as i32) as u16;
            if has("Motion") && !has("Rotation") && t.vel != DVec3::ZERO {
                t.dir = t.vel.normalize_or_zero().as_vec3();
            }
        }
        Key::Passing(Passing::Thrown(i)) if has("Item") => {
            let p = &mut e.thrown[i];
            if projectile_item(p.kind).is_some() {
                p.own = one(new, "Item");
                if p.kind.egg_variant().is_some() {
                    p.kind = p
                        .own
                        .and_then(|s| Kind::from_item(s.item))
                        .filter(|k| k.egg_variant().is_some())
                        .unwrap_or(Kind::Egg);
                }
            }
        }
        Key::Passing(Passing::Eye(i)) if has("Item") => e.eyes[i].own = one(new, "Item"),
        Key::Passing(Passing::Pearl(i)) if has("Item") => e.pearls[i].own = one(new, "Item"),
        Key::Passing(Passing::Potion(i)) if has("Item") => {
            let p = &mut e.potions[i];
            p.own = one(new, "Item");
            p.potion = p.own.and_then(|s| s.potion_contents()?.potion).unwrap_or(Potion::WATER);
        }
        Key::Passing(Passing::Rocket(i)) => {
            let r = &mut e.fireworks[i];
            if has("FireworksItem") {
                r.own = one(new, "FireworksItem");
                r.fireworks = r.own.and_then(|s| s.payload).filter(|p| matches!(p.get(), Payload::Fireworks(_)));
            }
            r.life = new.int("Life").unwrap_or(0).max(0) as u32;
            r.lifetime = new.int("LifeTime").unwrap_or(0).max(0) as u32;
            r.shot_at_angle = new.boolean("ShotAtAngle").unwrap_or(false);
        }
        Key::Passing(Passing::Fireball(i)) => {
            let f = &mut e.fireballs[i];
            if has("Item") {
                f.own = one(new, "Item");
            }
            if has("acceleration_power") {
                f.acceleration = Some(accel());
            }
            if f.large && has("ExplosionPower") {
                f.power = new.int("ExplosionPower").unwrap_or(1).clamp(0, 127) as u8;
            }
        }
        Key::Passing(Passing::DragonBall(i)) if has("acceleration_power") => {
            e.wild_dragons.fireballs[i].acceleration = accel();
        }
        Key::Passing(Passing::Skull(i)) => {
            let s = &mut e.wither_skulls[i];
            s.acceleration = accel();
            s.dangerous = new.boolean("dangerous").unwrap_or(false);
        }
        Key::Passing(Passing::Bullet(i)) => {
            let b = &mut e.shulker_bullets[i];
            b.steps = new.int("Steps").unwrap_or(0);
            b.dir = new.int("Dir").map(|n| Dir::ALL[n.rem_euclid(6) as usize]);
            b.delta = DVec3::from_array(["TXD", "TYD", "TZD"].map(|k| number(new, k, 0.).clamp(-10., 10.)));
        }
        Key::Passing(Passing::Cloud(i)) => apply_cloud(&mut e.clouds[i], old, new),
        _ => {}
    }
}
