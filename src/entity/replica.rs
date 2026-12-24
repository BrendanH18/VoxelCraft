//! What LAN clients draw of the host's non-mob entities: projectiles, fishing bobbers,
//! eyes of ender, fireballs, experience orbs, primed TNT and the dragon fight.
//! Each is a position pair (latest and one tick earlier) plus what its model needs.
use super::{Entities, XpOrb, bobber::Bobber, eye::EnderEye, fireball::Fireball, pearl::Pearl};
use super::{PlayerId, objects::Identity, potion::ThrownPotion, thrown, tnt::PrimedTnt};
use crate::inventory::{Stack, stack_from_str, stack_to_string};
use glam::DVec3;
use serde_json::{Value, json};

fn pair(pos: DVec3, previous: DVec3) -> [f64; 6] {
    [pos.x, pos.y, pos.z, previous.x, previous.y, previous.z]
}
/// v1.14 Track 19: [`pair`], and a seventh number, its age in ticks, for one
/// so new that it isn't drawn close to the camera yet.
fn aged(pos: DVec3, previous: DVec3, ticks: u32) -> Vec<f64> {
    let mut v = pair(pos, previous).to_vec();
    if ticks < 2 {
        v.push(f64::from(ticks));
    }
    v
}
/// The age [`aged`] sent, or that of one old enough to be drawn.
fn age(v: &Value) -> u32 {
    v.as_u64().or(v.as_f64().map(|a| a as u64)).map_or(2, |a| a.min(u64::from(u32::MAX)) as u32)
}
pub(super) fn unpair(v: &Value) -> Option<(DVec3, DVec3)> {
    let a = v.as_array()?;
    let f = |i: usize| a.get(i).and_then(Value::as_f64);
    let pos = DVec3::new(f(0)?, f(1)?, f(2)?);
    let previous = DVec3::new(f(3)?, f(4)?, f(5)?);
    (pos.is_finite() && previous.is_finite()).then_some((pos, previous))
}

/// The longest stack a guest is sent to draw one in the air.
const MAX_STACK_TEXT: usize = 4096;
/// `[place, stack]` for each of a list with a stack of its own.
fn own_stacks(list: impl Iterator<Item = Option<Stack>>) -> Option<Vec<(usize, String)>> {
    let texts = list.enumerate().filter_map(|(i, own)| Some((i, stack_to_string(Some(own?)))));
    let sent: Vec<_> = texts.filter(|(_, text)| text.len() <= MAX_STACK_TEXT).collect();
    (!sent.is_empty()).then_some(sent)
}
/// What [`own_stacks`] sent.
fn sent_stacks(v: &Value) -> impl Iterator<Item = (usize, Stack)> {
    v.as_array().into_iter().flatten().take(256).filter_map(|v| {
        let place = usize::try_from(v[0].as_u64()?).ok()?;
        let text = v[1].as_str().filter(|t| t.len() <= MAX_STACK_TEXT)?;
        Some((place, stack_from_str(text).flatten()?))
    })
}

impl Entities {
    /// Everything within `radius` of `center` a client should see, beyond mobs, items,
    /// arrows and vehicles (which have their own snapshots).
    pub fn replica_extras(&self, center: DVec3, radius: f64) -> Value {
        let near = |p: DVec3| p.distance_squared(center) < radius * radius;
        let with_flags = |data: super::flags::MapData, uuid, mut row: Value| {
            data.write_look(uuid, &mut row);
            row
        };
        const MAX: usize = 128;
        let mut extras = json!({
            "pearls": self.pearls.iter().filter(|p| near(p.pos)).take(MAX).map(|p| p.identity.with_look(aged(p.pos, p.previous_pos, p.ticks()).into())).collect::<Vec<_>>(),
            // v1.0 gap Track 8d: which of those burn (Java's flame on them).
            "pearls_fire": self.pearls.iter().filter(|p| near(p.pos)).take(MAX).enumerate().filter(|(_, p)| p.burning()).map(|(i, _)| i).collect::<Vec<_>>(),
            "potion_clouds": self.clouds.iter().filter(|c|near(c.pos)).take(MAX).map(|c| c.identity.with_look(c.for_guests())).collect::<Vec<_>>(),
            "potions": self.potions.iter().filter(|p| near(p.pos)).take(MAX)
                .map(|p| p.identity.with_look(json!({"at": pair(p.pos, p.previous_pos), "potion": p.potion.0,"lingering":p.lingering,"age":p.ticks(),"fire":p.burning(),"colour":super::brew::for_guests(p.own)}))).collect::<Vec<_>>(),
            "tridents": self.tridents.iter().filter(|t| near(t.pos)).take(MAX)
                .map(|t| json!({"at": pair(t.pos, t.previous_pos), "dir": t.dir.to_array(), "foil": t.foil(), "stuck": t.in_ground, "fire": t.burning()})).collect::<Vec<_>>(),
            "thrown": self.thrown.iter().filter(|t| near(t.pos)).take(MAX)
                .map(|t| t.identity.with_look(json!({"at": pair(t.pos, t.previous_pos), "kind": t.kind as u8, "age": t.ticks(), "fire": t.burning()}))).collect::<Vec<_>>(),
            "bobbers": self.bobbers.iter().filter(|b| near(b.pos)).take(MAX)
                .map(|b| json!({"at": pair(b.pos, b.previous_pos), "owner": b.owner.0, "biting": b.biting, "fire": b.burning()})).collect::<Vec<_>>(),
            "eyes": self.eyes.iter().filter(|e| near(e.pos)).take(MAX).map(|e| e.identity.with_look(aged(e.pos, e.previous_pos, e.ticks()).into())).collect::<Vec<_>>(),
            "shulker_bullets": self.shulker_bullets.iter().filter(|b| near(b.pos)).take(MAX).map(|b| b.identity.with_look(json!(pair(b.pos, b.previous_pos)))).collect::<Vec<_>>(),
            "fireballs": self.fireballs.iter().filter(|f| near(f.pos)).take(MAX)
                .map(|f| f.identity.with_look(json!({"at": pair(f.pos, f.previous_pos), "large": f.is_large()}))).collect::<Vec<_>>(),
            // v1.14 Track 10: the evoker's fangs.
            "fangs": self.fangs.iter().filter(|f| near(f.pos)).filter_map(super::illager::Fang::look).take(MAX).collect::<Vec<_>>(),
            "orbs": self.orbs.iter().filter(|o| near(o.pos)).take(MAX)
                .map(|o| with_flags(o.map_data, o.uuid, json!({"at": pair(o.pos, o.previous_pos), "value": o.value, "count": o.count, "phase": o.phase, "age": o.age}))).collect::<Vec<_>>(),
            "tnt": self.tnt.iter().filter(|t| near(t.pos)).take(MAX)
                .map(|t| with_flags(t.map_data, t.uuid, json!({"at": pair(t.pos, t.previous_pos), "fuse": t.fuse, "block": crate::mods::content::saved::block_text(t.block)}))).collect::<Vec<_>>(),
            "lightning": self.lightning.iter().filter(|b| near(b.pos)).take(MAX).map(|b| b.identity.with_look(json!([b.pos.to_array(),b.seed,b.life]))).collect::<Vec<_>>(),
            "fight": self.fight.as_ref().map(|f| f.replica_json()),
            // v0.16 Track B: firework rockets in flight.
            "fireworks": self.fireworks_near(center, radius),
            // v0.16 Track C: the Wither's skulls.
            "wither_skulls": self.wither_skulls.iter().filter(|k| near(k.pos)).take(MAX)
                .map(|k| k.identity.with_look(json!({"at": pair(k.pos, k.previous_pos), "dangerous": k.dangerous}))).collect::<Vec<_>>(),
            // v0.16 Track G: End crystals (beams reach far, so all of them).
            "end_crystals": self.crystals.replica_json(),
            // v1.0 Track 7: Ender Dragons no fight owns.
            "ender_dragons": self.wild_dragons.replica_json(),
        });
        // v1.14 Track 19: which way a llama's spit points, a tick ago and now.
        for (i, t) in self.thrown.iter().filter(|t| near(t.pos)).take(MAX).enumerate() {
            if let Some(turn) = t.turn {
                extras["thrown"][i]["turn"] = json!(turn);
            }
        }
        // And which way a trident in flight pointed a tick ago.
        for (i, t) in self.tridents.iter().filter(|t| near(t.pos)).take(MAX).enumerate() {
            t.map_data.write_look(t.uuid, &mut extras["tridents"][i]);
            if !t.in_ground && t.previous_dir != glam::Vec3::ZERO {
                extras["tridents"][i]["turned"] = json!(t.previous_dir.to_array());
            }
        }
        // v1.14 Track 19: the stacks of those that are more than their item
        // (a resource pack may model them), by their place in their list.
        let stacks = json!({
            "pearls": own_stacks(self.pearls.iter().filter(|p| near(p.pos)).take(MAX).map(|p| p.own)),
            "potions": own_stacks(self.potions.iter().filter(|p| near(p.pos)).take(MAX).map(|p| p.own)),
            "thrown": own_stacks(self.thrown.iter().filter(|t| near(t.pos)).take(MAX).map(|t| t.own)),
            "eyes": own_stacks(self.eyes.iter().filter(|e| near(e.pos)).take(MAX).map(|e| e.own)),
            "fireballs": own_stacks(self.fireballs.iter().filter(|f| near(f.pos)).take(MAX).map(|f| f.own)),
            "fireworks": own_stacks(
                self.fireworks.iter().filter(|r| r.attached.is_none() && near(r.pos)).take(256).map(|r| r.own),
            ),
        });
        if stacks.as_object().is_some_and(|s| s.values().any(|l| !l.is_null())) {
            extras["stacks"] = stacks;
        }
        // v1.14 Track 19: armor stands still rocking from a hit.
        let rocking = self.decor.iter().filter(|d| d.wobble > 0 && near(d.pos)).take(MAX);
        let rocking = rocking.map(|d| json!([d.pos.x, d.pos.y, d.pos.z, d.wobble])).collect::<Vec<_>>();
        if !rocking.is_empty() {
            extras["stand_hits"] = rocking.into();
        }
        if !self.knots.is_empty() {
            // Older guests require exactly three numbers per knot. A
            // tied knot's body is already sent with the lead.
            let mut cells = Vec::new();
            let mut looks = Vec::new();
            let visible = self
                .knots
                .iter()
                .filter(|k| (!k.tied || k.identity.map_data.visual() != Default::default()) && near(k.cell.as_dvec3()));
            for k in visible.take(MAX) {
                if k.identity.map_data.visual() != Default::default() {
                    let at = if k.tied { json!({"tied": k.cell.to_array()}) } else { json!({"index": cells.len()}) };
                    looks.push(k.identity.with_look(at));
                }
                if !k.tied {
                    cells.push(k.cell.to_array());
                }
            }
            extras["knots"] = json!(cells);
            if !looks.is_empty() {
                extras["knot_looks"] = Value::Array(looks);
            }
        }
        if !self.item_spawners.is_empty() {
            let near = self.item_spawners.iter().filter(|s| near(s.pos)).take(MAX);
            extras["item_spawners"] = Value::Array(
                near.filter_map(|s| {
                    let item = stack_to_string(s.item);
                    (item.len() <= MAX_STACK_TEXT).then(|| s.identity.with_look(json!([s.pos.to_array(), s.age, item])))
                })
                .collect(),
            );
        }
        self.display_snapshot(&mut extras, center, radius);
        extras
    }

    /// Replaces this client's copies with the host's latest [`Entities::replica_extras`].
    pub fn apply_replica_extras(&mut self, v: &Value) {
        self.apply_display_snapshot(v);
        let list = |key: &str| v[key].as_array().map(|a| a.iter().take(128).collect::<Vec<_>>()).unwrap_or_default();
        let knot_at = |v: &Value| {
            let n = |i: usize| i32::try_from(v.get(i)?.as_i64()?).ok();
            Some(super::objects::Knot::new(glam::IVec3::new(n(0)?, n(1)?, n(2)?)))
        };
        self.knots = list("knots").into_iter().filter_map(knot_at).collect();
        for look in list("knot_looks") {
            if let Some(index) = look["index"].as_u64().and_then(|n| usize::try_from(n).ok()) {
                if let Some(k) = self.knots.get_mut(index) {
                    k.identity = Identity::from_look(look);
                }
            } else if self.knots.len() < 128
                && let Some(mut k) = knot_at(&look["tied"])
            {
                k.identity = Identity::from_look(look);
                k.tied = true;
                self.knots.push(k);
            }
        }
        self.item_spawners = list("item_spawners")
            .into_iter()
            .filter_map(|v| {
                let item = v[2].as_str().filter(|s| s.len() <= MAX_STACK_TEXT)?;
                Some(super::trial::ItemSpawner {
                    pos: super::saved_projectiles::read_v3(&v[0])?,
                    item: stack_from_str(item)?,
                    age: v[1].as_u64()?.min(i32::MAX as u64) as u32,
                    lifetime: 0,
                    identity: Identity::from_look(v),
                    portal_cooldown: 0,
                })
            })
            .collect();
        self.lightning = list("lightning")
            .into_iter()
            .filter_map(|v| {
                let a = v[0].as_array()?;
                let p = DVec3::new(a.first()?.as_f64()?, a.get(1)?.as_f64()?, a.get(2)?.as_f64()?);
                p.is_finite().then(|| {
                    let mut bolt = super::lightning::Bolt::replica(
                        p,
                        v[1].as_u64().unwrap_or(0),
                        v[2].as_i64().unwrap_or(-1).clamp(-20, 2) as i32,
                    );
                    bolt.identity = Identity::from_look(v);
                    bolt
                })
            })
            .collect();
        self.decor.iter_mut().for_each(|d| d.wobble = 0);
        for hit in list("stand_hits") {
            let n = |i: usize| hit.get(i).and_then(Value::as_f64);
            let (Some(x), Some(y), Some(z), Some(left)) = (n(0), n(1), n(2), n(3)) else { continue };
            let at = DVec3::new(x, y, z);
            if let Some(d) = self.decor.iter_mut().find(|d| !d.is_hanging() && d.pos.distance_squared(at) < 0.01) {
                d.wobble = left.clamp(0.0, 5.0) as u8;
            }
        }
        self.pearls = list("pearls")
            .into_iter()
            .filter_map(|v| {
                let (p, q) = unpair(v)?;
                let mut pearl = Pearl::replica(p, q);
                pearl.identity = Identity::from_look(v);
                pearl.set_ticks(age(&v[6]));
                Some(pearl)
            })
            .collect();
        for i in list("pearls_fire").into_iter().filter_map(Value::as_u64) {
            if let Some(p) = self.pearls.get_mut(i as usize) {
                p.set_burning(true);
            }
        }
        self.replace_fireworks(&v["fireworks"]);
        self.clouds = list("potion_clouds")
            .into_iter()
            .filter_map(|v| {
                let mut c = super::lingering::Cloud::load(v)?;
                c.identity = Identity::from_look(v);
                Some(c)
            })
            .collect();
        self.potions = list("potions")
            .into_iter()
            .filter_map(|e| {
                let (p, q) = unpair(&e["at"])?;
                // Untrusted host data: only registered potions index the table.
                let index = e["potion"].as_u64().filter(|&i| (i as usize) < crate::potion::Potion::COUNT)?;
                let potion = crate::potion::Potion(index as u8);
                let mut thrown = ThrownPotion::replica(potion, p, q);
                thrown.identity = Identity::from_look(e);
                thrown.lingering = e["lingering"] == true;
                thrown.own = super::brew::from_host(&e["colour"]);
                thrown.set_burning(e["fire"] == true);
                thrown.set_ticks(age(&e["age"]));
                Some(thrown)
            })
            .collect();
        self.tridents = list("tridents")
            .into_iter()
            .filter_map(|e| {
                let (p, q) = unpair(&e["at"])?;
                let way = |d: &Value| {
                    let f = |i: usize| d.get(i).and_then(Value::as_f64).map(|v| v as f32);
                    Some(glam::Vec3::new(f(0)?, f(1)?, f(2)?))
                };
                let dir = way(&e["dir"])?;
                let mut t = super::trident::Trident::replica(p, q, dir.normalize_or(glam::Vec3::Z), e["foil"] == true);
                t.map_data = super::flags::MapData::read(e);
                t.uuid = super::holder::saved(e);
                t.in_ground = e["stuck"] == true;
                t.previous_dir = way(&e["turned"]).map(|d| d.normalize_or_zero()).unwrap_or_default();
                t.fire = if e["fire"] == true { 1 } else { 0 };
                Some(t)
            })
            .collect();
        self.thrown = list("thrown")
            .into_iter()
            .filter_map(|e| {
                let (p, q) = unpair(&e["at"])?;
                let kind = match e["kind"].as_u64()? {
                    0 => thrown::Kind::Snowball,
                    1 => thrown::Kind::Egg,
                    3 => thrown::Kind::WindCharge,
                    4 => thrown::Kind::BreezeWindCharge,
                    5 => thrown::Kind::ExperienceBottle,
                    6 => thrown::Kind::BlueEgg,
                    7 => thrown::Kind::BrownEgg,
                    8 => thrown::Kind::IceBall,
                    _ => thrown::Kind::LlamaSpit,
                };
                let mut t = thrown::Thrown::replica(kind, p, q);
                t.identity = Identity::from_look(e);
                t.set_burning(e["fire"] == true);
                t.set_ticks(age(&e["age"]));
                let degrees = |v: &Value| Some(v.as_f64()? as f32).filter(|v| v.abs() <= 1e6);
                let way = |v: &Value| Some((degrees(&v[0])?, degrees(&v[1])?));
                t.turn = way(&e["turn"][0]).zip(way(&e["turn"][1])).map(|(was, now)| [was, now]);
                Some(t)
            })
            .collect();
        self.bobbers = list("bobbers")
            .into_iter()
            .filter_map(|e| {
                let (p, q) = unpair(&e["at"])?;
                let owner = PlayerId(u32::try_from(e["owner"].as_u64()?).ok()?);
                let mut b = Bobber::replica(owner, p, q, e["biting"] == true);
                b.set_burning(e["fire"] == true);
                Some(b)
            })
            .collect();
        self.eyes = list("eyes")
            .into_iter()
            .filter_map(|v| {
                let (p, q) = unpair(v)?;
                let mut eye = EnderEye::replica(p, q);
                eye.identity = Identity::from_look(v);
                eye.set_ticks(age(&v[6]));
                Some(eye)
            })
            .collect();
        self.wither_skulls = list("wither_skulls")
            .into_iter()
            .filter_map(|e| {
                let (p, q) = unpair(&e["at"])?;
                let mut skull = super::wither::Skull::replica(p, q, e["dangerous"] == true);
                skull.identity = Identity::from_look(e);
                Some(skull)
            })
            .collect();
        self.shulker_bullets = list("shulker_bullets")
            .into_iter()
            .filter_map(|e| {
                let (p, q) = unpair(e)?;
                let mut bullet = super::shulker::Bullet::replica(p, q);
                bullet.identity = Identity::from_look(e);
                Some(bullet)
            })
            .collect();
        self.fireballs = list("fireballs")
            .into_iter()
            .filter_map(|e| {
                let (p, q) = unpair(&e["at"])?;
                let mut f = Fireball::replica(p, q, e["large"] == true);
                f.identity = Identity::from_look(e);
                Some(f)
            })
            .collect();
        self.fangs = list("fangs").into_iter().filter_map(super::illager::Fang::from_look).collect();
        self.orbs = list("orbs")
            .into_iter()
            .filter_map(|e| {
                let (pos, previous_pos) = unpair(&e["at"])?;
                let age = e["age"].as_f64().unwrap_or(0.0) as f32;
                Some(XpOrb {
                    map_data: super::flags::MapData::read(e),
                    tags: Default::default(),
                    uuid: super::holder::saved(e),
                    portal_cooldown: 0,
                    value: e["value"].as_u64()?.min(2477) as u32,
                    count: e["count"].as_u64().unwrap_or(1).clamp(1, 64) as u32,
                    pos,
                    previous_pos,
                    vel: DVec3::ZERO,
                    age,
                    phase: e["phase"].as_f64().unwrap_or(0.0) as f32,
                    health: super::orb::HEALTH,
                    fall_distance: 0.0,
                    yaw: 0.0,
                    id: 0,
                    // v1.14 Track 19: its shimmer runs on `tickCount`.
                    ticks: (age * 20.0).round() as u32,
                })
            })
            .collect();
        self.tnt = list("tnt")
            .into_iter()
            .filter_map(|e| {
                let (p, q) = unpair(&e["at"])?;
                let mut t = PrimedTnt::replica(p, q, e["fuse"].as_f64()? as f32);
                if let Some(block) = e["block"].as_str().and_then(crate::mods::content::saved::block_from_text) {
                    t.block = block;
                }
                t.map_data = super::flags::MapData::read(e);
                t.uuid = super::holder::saved(e);
                Some(t)
            })
            .collect();
        let stacks = &v["stacks"];
        for (i, own) in sent_stacks(&stacks["fireballs"]) {
            self.fireballs.get_mut(i).into_iter().for_each(|f| f.own = Some(own));
        }
        for (i, own) in sent_stacks(&stacks["pearls"]) {
            self.pearls.get_mut(i).into_iter().for_each(|p| p.own = Some(own));
        }
        for (i, own) in sent_stacks(&stacks["potions"]) {
            self.potions.get_mut(i).into_iter().for_each(|p| p.own = Some(own));
        }
        for (i, own) in sent_stacks(&stacks["thrown"]) {
            self.thrown.get_mut(i).into_iter().for_each(|t| t.own = Some(own));
        }
        for (i, own) in sent_stacks(&stacks["eyes"]) {
            self.eyes.get_mut(i).into_iter().for_each(|e| e.own = Some(own));
        }
        for (i, own) in sent_stacks(&stacks["fireworks"]) {
            self.fireworks.get_mut(i).into_iter().for_each(|r| r.own = Some(own));
        }
        self.crystals.apply_replica(&v["end_crystals"]);
        match (&mut self.fight, &v["fight"]) {
            (_, Value::Null) => self.fight = None,
            (Some(f), fight) => f.apply_replica(fight),
            (None, fight) => self.fight = super::dragon::Fight::replica(fight),
        }
        self.wild_dragons.apply_replica(&v["ender_dragons"]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entity::MobKind;

    #[test]
    fn extras_round_trip_every_drawn_entity() {
        let mut host = Entities::new(1);
        host.tnt.push(PrimedTnt::new(DVec3::new(1.0, 2.0, 3.0), DVec3::ZERO, 2.5));
        host.thrown.push(thrown::Thrown::replica(thrown::Kind::LlamaSpit, DVec3::X, DVec3::ZERO));
        host.pearls.push(Pearl::replica(DVec3::Y, DVec3::ZERO));
        host.fireballs.push(Fireball::replica(DVec3::Z, DVec3::ZERO, true));
        host.fireballs[0].own = Some(Stack::new(crate::item::Item::DIAMOND, 1));
        host.tnt[0].block = crate::world::block::Block::GLOWSTONE;
        host.eyes.push(EnderEye::replica(DVec3::ONE, DVec3::ZERO));
        host.spawn_xp(DVec3::new(2.0, 0.0, 0.0), 7);
        host.spawn(MobKind::Cow, DVec3::ZERO);
        let snapshot = host.replica_extras(DVec3::ZERO, 64.0);
        let mut client = Entities::new(2);
        client.apply_replica_extras(&snapshot);
        assert_eq!(client.tnt.len(), 1);
        assert_eq!(client.tnt[0].fuse, 2.5);
        assert_eq!(client.tnt[0].block, host.tnt[0].block);
        assert_eq!(client.fireballs[0].shown(), host.fireballs[0].shown());
        assert_eq!(client.thrown[0].kind, thrown::Kind::LlamaSpit);
        assert_eq!((client.pearls.len(), client.fireballs.len(), client.eyes.len()), (1, 1, 1));
        assert!(client.fireballs[0].is_large());
        let xp = |e: &Entities| e.orbs.iter().map(|o| o.value * o.count).sum::<u32>();
        assert_eq!(xp(&client), xp(&host));
        // Far away: not sent.
        assert!(host.replica_extras(DVec3::splat(1000.0), 64.0)["tnt"].as_array().unwrap().is_empty());
    }

    /// v1.14 Track 10: guests see the fangs that bite them, as far risen as
    /// the host's and in the light they stand in; one still waiting to rise
    /// isn't sent, and a host's odd numbers are kept in range.
    #[test]
    fn guests_see_an_evoker_s_fangs() {
        use super::super::illager::{FANG_LIFE, Fang};
        let mut host = Entities::new(1);
        let mut biting = Fang::new(DVec3::new(3.0, 1.0, -2.0), 0.7, -1, 5);
        (biting.life, biting.light) = (9, (0.2, 0.6));
        host.fangs = vec![Fang::new(DVec3::X, 0.0, 4, 5), biting];
        let mut client = Entities::new(2);
        let sent = serde_json::from_str(&host.replica_extras(DVec3::ZERO, 64.0).to_string()).unwrap();
        client.apply_replica_extras(&sent);
        let [seen] = &client.fangs[..] else { panic!("one fang, not {:?}", client.fangs) };
        assert_eq!((seen.pos, seen.life), (DVec3::new(3.0, 1.0, -2.0), 9));
        assert!(
            (seen.yaw - 0.7).abs() < 1e-6 && (seen.light.0 - 0.2).abs() < 1e-6 && (seen.light.1 - 0.6).abs() < 1e-6
        );
        assert_eq!(seen.progress(0.5), host.fangs[1].progress(0.5));
        client.apply_replica_extras(&json!({"fangs": [[[0, 0, 0], 0, 1e9 as i64, [7, -7]], [[0, 0], 0, 5], "x"]}));
        let [odd] = &client.fangs[..] else { panic!("one fang, not {:?}", client.fangs) };
        assert_eq!((odd.life, odd.light), (FANG_LIFE, (1.0, 0.0)));
        // They go with the host's.
        client.apply_replica_extras(&Entities::new(1).replica_extras(DVec3::ZERO, 64.0));
        assert!(client.fangs.is_empty());
    }

    /// v1.14 Track 6: a thrown potion and a cloud whose contents have a
    /// colour of their own look the same to a guest.
    #[test]
    fn potions_keep_their_own_colour_for_guests() {
        let give = |s: &str| crate::agent::item_argument::parse(s).unwrap();
        let own = give("lingering_potion[potion_contents={custom_color:16711935,custom_effects:[{id:\"glowing\"}]}]");
        let mut host = Entities::new(1);
        host.throw_potion_stack(crate::entity::PlayerId::HOST, &own, DVec3::Y, DVec3::X, DVec3::ZERO);
        let plain = give("splash_potion[potion_contents={potion:\"healing\"}]");
        host.throw_potion_stack(crate::entity::PlayerId::HOST, &plain, DVec3::Y, DVec3::X, DVec3::ZERO);
        let mut cloud = crate::entity::lingering::Cloud::new(DVec3::ZERO, crate::potion::Potion::WATER, None);
        cloud.own = crate::entity::brew::own(&own);
        host.clouds.push(cloud);
        let colours = |e: &Entities| (e.potions[0].colour(), e.potions[1].colour(), e.clouds[0].colour());
        assert_eq!((colours(&host).0, colours(&host).2), ([255, 0, 255], [255, 0, 255]));
        let extras = host.replica_extras(DVec3::ZERO, 64.0);
        assert!(!extras.to_string().contains("glowing"), "only the colour goes out");
        let mut client = Entities::new(2);
        client.apply_replica_extras(&extras);
        assert_eq!(colours(&client), colours(&host));
    }

    /// The host sends `kind as u8`; each thrown kind comes back as itself.
    #[test]
    fn every_thrown_kind_round_trips() {
        use thrown::Kind as K;
        let kinds = [
            K::Snowball,
            K::Egg,
            K::LlamaSpit,
            K::WindCharge,
            K::BreezeWindCharge,
            K::ExperienceBottle,
            K::BlueEgg,
            K::BrownEgg,
        ];
        let mut host = Entities::new(1);
        for (i, &kind) in kinds.iter().enumerate() {
            assert_eq!(kind as usize, i, "declaration order is the LAN index");
            host.thrown.push(thrown::Thrown::replica(kind, DVec3::X * i as f64, DVec3::ZERO));
        }
        let mut client = Entities::new(2);
        client.apply_replica_extras(&host.replica_extras(DVec3::ZERO, 64.0));
        assert_eq!(client.thrown.iter().map(|t| t.kind).collect::<Vec<_>>(), kinds);
    }
}
