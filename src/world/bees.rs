//! Bee nest/hive states, bounded occupant storage and survival transactions.
use super::{
    World,
    block::{Block, Facing, RenderKind},
    chunk::{CHUNK_SIZE, CHUNK_SIZE_I, ChunkData},
};
use crate::{
    entity::{Ctx, Entities, MobKind, MobWorld, PlayerId, bee::Occupant},
    inventory::Stack,
};
use glam::IVec3;
use serde_json::{Value, json};
pub const FIRST: u16 = 10844;
pub const LAST: u16 = FIRST + 48;
pub const NEST: Block = Block(FIRST);
pub const HIVE: Block = Block(FIRST + 24);
pub const HONEYCOMB_BLOCK: Block = Block(LAST);
pub mod t {
    pub const BASE: u16 = 3008;
    pub const NEST_SIDE: u16 = BASE;
    pub const HIVE_SIDE: u16 = BASE + 4;
    pub const COMB: u16 = BASE + 8;
    pub const END: u16 = BASE + 9;
}
pub const fn block(nest: bool, f: Facing, honey: u8) -> Block {
    Block(FIRST + if nest { 0 } else { 24 } + honey as u16 * 4 + f as u16)
}
pub fn hive(b: Block) -> Option<(bool, Facing, u8)> {
    let r = b.0.checked_sub(FIRST)?;
    if r >= 48 {
        return None;
    }
    Some((r < 24, Facing::ALL[(r % 4) as usize], ((r % 24) / 4) as u8))
}
pub const fn registry(id: u16) -> (&'static str, RenderKind, [u16; 6]) {
    if id == LAST {
        return ("honeycomb block", RenderKind::Opaque, [t::COMB; 6]);
    }
    let r = id - FIRST;
    let nest = r < 24;
    let side = if nest { t::NEST_SIDE } else { t::HIVE_SIDE };
    let top = side + 1;
    let front = side + 2 + ((r % 24) / 4 == 5) as u16;
    let mut tex = [side; 6];
    tex[2] = top;
    tex[3] = top;
    let face = match r % 4 {
        0 => 4,
        1 => 5,
        2 => 0,
        _ => 1,
    };
    tex[face] = front;
    (if nest { "bee nest" } else { "beehive" }, RenderKind::Opaque, tex)
}
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct HiveItem {
    pub bees: [Option<Occupant>; 3],
    pub honey: u8,
}

/// Block-only data. Honey and facing come from the placed state. The
/// remembered flower belongs to the hive, not to a Silk Touch item.
#[derive(Clone)]
pub(crate) struct HiveContents {
    pub bees: [Option<Occupant>; 3],
    pub flower: Option<[i32; 3]>,
}

impl HiveContents {
    pub(super) fn saved_bytes(&self) -> usize {
        self.bees.iter().flatten().map(|o| o.save().to_string().len()).sum::<usize>()
            + std::mem::size_of_val(&self.flower)
    }
}

impl HiveItem {
    /// Stacks are Copy throughout the engine. Immutable hive components are
    /// interned at acquisition/load, so ordinary stacks retain pointer-sized
    /// optional data instead of copying three bees on every inventory move.
    pub fn intern(self) -> &'static Self {
        static VALUES: std::sync::OnceLock<std::sync::Mutex<std::collections::BTreeMap<String, &'static HiveItem>>> =
            std::sync::OnceLock::new();
        let mut values = VALUES.get_or_init(Default::default).lock().unwrap();
        let key = self.to_hex();
        values.entry(key).or_insert_with_key(|key| {
            crate::interned::keep(3 * key.len());
            Box::leak(Box::new(self))
        })
    }

    pub fn save(&self) -> Value {
        json!({"honey":self.honey,"bees":self.bees.each_ref().map(|o|o.as_ref().map(Occupant::save))})
    }
    pub fn load(v: &Value) -> Option<Self> {
        let honey = v["honey"].as_u64()?.try_into().ok()?;
        if honey > 5 {
            return None;
        }
        let array = v["bees"].as_array()?;
        if array.len() != 3 {
            return None;
        }
        let mut bees = [None, None, None];
        for (i, v) in array.iter().enumerate() {
            if !v.is_null() {
                bees[i] = Some(Occupant::load(v)?);
            }
        }
        Some(Self { bees, honey })
    }
    pub fn to_hex(&self) -> String {
        serde_json::to_vec(&self.save()).unwrap().iter().map(|b| format!("{b:02x}")).collect()
    }
    pub fn from_hex(s: &str) -> Option<Self> {
        if s.len() > 131072 || !s.len().is_multiple_of(2) {
            return None;
        }
        let bytes = (0..s.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(s.get(i..i + 2)?, 16).ok())
            .collect::<Option<Vec<_>>>()?;
        Self::load(&serde_json::from_slice::<Value>(&bytes).ok()?)
    }
}
/// One ordered queue lets a region record take a hive's releases and
/// subsequent anger together, including when nothing was released.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum HiveEvent {
    Release(Occupant),
    Anger,
}

#[derive(Default)]
pub(crate) struct State {
    pub active: std::collections::BTreeSet<[i32; 3]>,
    pub hives: std::collections::BTreeMap<[i32; 3], HiveItem>,
    /// R11d: `BeehiveBlockEntity.savedFlowerPos` by hive: a flower an
    /// entering bee knew, which a released bee without one takes nine times
    /// in ten. Saved with the hives (not in the hive item, as in Java).
    pub flowers: std::collections::BTreeMap<[i32; 3], [i32; 3]>,
    pub(super) pending: Vec<(IVec3, HiveEvent)>,
    pub time: f64,
    pub night: Option<bool>,
}
/// The pinned overworld day timeline's discrete bees_stay_in_hive track.
pub fn rest_time(dimension: super::terrain::Dimension, ticks: u32) -> bool {
    dimension.gameplay().bees_stay_in_hive
        || (dimension.has_day_timeline() && (12542..23460).contains(&(ticks % 24000)))
}
impl World {
    /// Adapters with an authoritative clock supply it before entity updates.
    pub fn set_bee_clock(&mut self, dimension: super::terrain::Dimension, ticks: u32) {
        self.beehives.night = Some(rest_time(dimension, ticks));
        let night = dimension.has_day_timeline().then(|| super::eyeblossom::open_at(ticks));
        self.creaking_night = Some(dimension.gameplay().creaking_active || night == Some(true));
        self.eyeblossom_open = night.or(dimension.gameplay().eyeblossom_open);
    }
    pub fn beehives_to_string(&self) -> String {
        let values: Vec<_> = self.beehives.hives.iter().map(|(p, h)| json!([p, h.save()])).collect();
        let flowers: Vec<_> = self.beehives.flowers.iter().map(|(p, f)| json!([p, f])).collect();
        // Keep the save format. Each anger entry counts preceding releases
        // in this record, independent of releases in other chunks.
        let mut released = Vec::new();
        let mut angered = Vec::new();
        for (p, event) in &self.beehives.pending {
            match event {
                HiveEvent::Release(o) => released.push(json!([p.to_array(), o.save()])),
                HiveEvent::Anger => angered.push(json!([released.len(), p.to_array()])),
            }
        }
        json!({"hives":values,"released":released,"flowers":flowers,"angered":angered}).to_string()
    }
    pub fn load_beehives(&mut self, text: &str) {
        let Ok(value) = serde_json::from_str::<Value>(text) else {
            return;
        };
        self.beehives.pending.clear();
        let entries = value.as_array().or_else(|| value["hives"].as_array());
        if let Some(values) = entries {
            for v in values {
                if let (Ok(p), Some(h)) = (serde_json::from_value::<[i32; 3]>(v[0].clone()), HiveItem::load(&v[1])) {
                    self.beehives.hives.insert(p, h);
                }
            }
        }
        // Old region records included flowers from other chunks. Only
        // the hives in this record can own a flower from it.
        if let Some(values) = value["flowers"].as_array() {
            for v in values {
                if let (Ok(p), Ok(f)) =
                    (serde_json::from_value::<[i32; 3]>(v[0].clone()), serde_json::from_value::<[i32; 3]>(v[1].clone()))
                    && self.beehives.hives.contains_key(&p)
                {
                    self.beehives.flowers.insert(p, f);
                }
            }
        }
        let mut releases = value["released"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|v| {
                let p = serde_json::from_value(v[0].clone()).ok()?;
                Some((IVec3::from_array(p), HiveEvent::Release(Occupant::load(&v[1])?)))
            })
            .enumerate()
            .peekable();
        for v in value["angered"].as_array().into_iter().flatten() {
            let (Some(i), Ok(p)) = (v[0].as_u64(), serde_json::from_value(v[1].clone())) else { continue };
            while let Some((_, release)) = releases.next_if(|(n, _)| (*n as u64) < i) {
                self.beehives.pending.push(release);
            }
            self.beehives.pending.push((IVec3::from_array(p), HiveEvent::Anger));
        }
        self.beehives.pending.extend(releases.map(|(_, event)| event));
    }

    /// Older chunk writers copied every pending anger into every record
    /// containing a hive. Only replay events owned by this chunk.
    pub(super) fn load_beehive_record(&mut self, text: &str, pos: IVec3) {
        self.load_beehives(text);
        self.beehives.pending.retain(|(p, _)| super::chunk::chunk_of(*p) == pos);
    }
    /// v1.2 Track 6 (FOO-01b): `BeehiveBlock.onExplosionHit`: an explosion
    /// (a wind burst's `TRIGGER_BLOCK` included) that reaches the hive at
    /// `p` angers the bees around it once the bees it let out are out
    /// ([`World::tick_beehives`]).
    pub fn hive_hit_by_explosion(&mut self, p: IVec3) {
        self.beehives.pending.push((p, HiveEvent::Anger));
    }
    pub fn beehive(&self, p: IVec3) -> Option<&HiveItem> {
        self.beehives.hives.get(&p.to_array())
    }

    pub(crate) fn hive_contents(&self, p: IVec3) -> Option<HiveContents> {
        hive(self.get_block(p)?)?;
        Some(HiveContents {
            bees: self.beehive(p).map(|h| h.bees.clone()).unwrap_or_default(),
            flower: self.beehives.flowers.get(&p.to_array()).copied(),
        })
    }

    /// Loading is a replacement. No entry sounds, random flower draws
    /// or emergency releases of the previous occupants.
    pub(crate) fn load_hive(&mut self, p: IVec3, contents: HiveContents) {
        let Some((_, _, honey)) = self.get_block(p).and_then(hive) else { return };
        let key = p.to_array();
        self.beehives.hives.insert(key, HiveItem { honey, bees: contents.bees });
        if let Some(flower) = contents.flower {
            self.beehives.flowers.insert(key, flower);
        } else {
            self.beehives.flowers.remove(&key);
        }
    }

    pub(super) fn same_hive_contents(&self, a: IVec3, b: IVec3) -> bool {
        let (left, right) = (self.beehive(a), self.beehive(b));
        if left.is_none() && right.is_none() {
            return true;
        }
        // Java has an ordered list. A bee leaving can leave a hole in
        // our array, and its old position and identity aren't hive data.
        fn occupants(hive: Option<&HiveItem>) -> impl Iterator<Item = &Occupant> {
            hive.into_iter().flat_map(|h| h.bees.iter().flatten())
        }
        self.beehives.flowers.get(&a.to_array()) == self.beehives.flowers.get(&b.to_array())
            && (left == right || occupants(left).map(Occupant::hive_tag).eq(occupants(right).map(Occupant::hive_tag)))
    }
    pub(in crate::world) fn unload_beehives(&mut self, pos: IVec3) {
        self.beehives.active.retain(|p| super::chunk::chunk_of(IVec3::from_array(*p)) != pos);
    }
    pub(in crate::world) fn register_beehives(&mut self, pos: IVec3, data: &ChunkData, modified: bool) {
        let any = match data {
            ChunkData::Uniform(b) => hive(*b).is_some(),
            ChunkData::Bytes(_) => false,
            ChunkData::Paletted { palette, len, .. } => palette[..*len as usize].iter().any(|&b| hive(b).is_some()),
            ChunkData::Dense(v) => v.iter().any(|&b| hive(b).is_some()),
        };
        if !any {
            return;
        }
        for y in 0..CHUNK_SIZE {
            for z in 0..CHUNK_SIZE {
                for x in 0..CHUNK_SIZE {
                    let b = data.get(x, y, z);
                    if let Some((nest, _, honey)) = hive(b) {
                        let p = pos * CHUNK_SIZE_I + IVec3::new(x as i32, y as i32, z as i32);
                        self.beehives.active.insert(p.to_array());
                        self.beehives.hives.entry(p.to_array()).or_insert_with(|| {
                            let mut h = HiveItem { honey, ..Default::default() };
                            if nest && !modified {
                                let mut n = super::noise::hash3(p.x, p.y, p.z, self.generator.seed);
                                let count = 2 + (n % 2) as usize;
                                for slot in h.bees.iter_mut().take(count) {
                                    let ticks = (super::noise::splitmix64(&mut n) % 599) as u32;
                                    *slot = Some(Occupant::natural(ticks));
                                }
                            }
                            h
                        });
                    }
                }
            }
        }
    }
    pub(in crate::world) fn track_beehives(&mut self, p: IVec3, old: Block, new: Block, side_effects: bool) {
        if let Some((nest, ..)) = hive(old)
            && hive(new).is_none_or(|h| h.0 != nest)
        {
            self.beehives.active.remove(&p.to_array());
            self.beehives.flowers.remove(&p.to_array());
            if let Some(h) = self.beehives.hives.remove(&p.to_array())
                && side_effects
                && !self.blast_suppresses_bee_release
            {
                self.beehives.pending.extend(h.bees.into_iter().flatten().map(|b| (p, HiveEvent::Release(b))));
            }
        }
        if let Some((_, _, honey)) = hive(new) {
            self.beehives.active.insert(p.to_array());
            self.beehives.hives.entry(p.to_array()).or_default().honey = honey;
        }
    }
    pub fn restore_hive_item(&mut self, p: IVec3, item: Option<&'static HiveItem>) {
        if let Some(h) = item
            && let Some((nest, f, _)) = self.get_block(p).and_then(hive)
        {
            self.set_block(p, block(nest, f, h.honey));
            self.beehives.hives.insert(p.to_array(), h.clone());
        }
    }
    pub(super) fn populate_bee_nest(&mut self, p: IVec3) {
        let count = 2 + (self.roll() % 2) as usize;
        let mut h = HiveItem::default();
        for slot in h.bees.iter_mut().take(count) {
            *slot = Some(Occupant::natural((self.roll() % 599) as u32));
        }
        self.beehives.hives.insert(p.to_array(), h);
    }
    pub fn bee_enter(&mut self, p: IVec3, bee: Occupant) -> bool {
        if self.get_block(p).and_then(hive).is_none() {
            return false;
        }
        // R11d: `addOccupant` keeps the bee's flower when the hive has none,
        // or one time in two.
        let flower = bee.mob().and_then(|m| m.bee.and_then(|s| s.flower));
        let full = self.beehives.hives.get(&p.to_array()).is_some_and(|h| h.bees.iter().all(Option::is_some));
        if let Some(f) = flower
            && !full
            && (!self.beehives.flowers.contains_key(&p.to_array()) || self.roll().is_multiple_of(2))
        {
            self.beehives.flowers.insert(p.to_array(), f);
        }
        let h = self.beehives.hives.entry(p.to_array()).or_default();
        if let Some(slot) = h.bees.iter_mut().find(|o| o.is_none()) {
            *slot = Some(bee);
            // R16b: `addOccupant`'s `BEEHIVE_ENTER`, at the block's corner.
            self.cue_sound(p.as_dvec3(), crate::event_cues::Cue::BeehiveEnter);
            true
        } else {
            false
        }
    }
    /// `BeehiveBlockEntity.releaseOccupant`; the released bee's index.
    /// R11d: `deliver` for `HONEY_DELIVERED` (the bee's nectar becomes the
    /// hive's honey); `EMERGENCY` and `BEE_RELEASED` keep its nectar.
    fn release_bee(
        &mut self,
        entities: &mut Entities,
        p: IVec3,
        o: Occupant,
        emergency: bool,
        deliver: bool,
    ) -> Option<usize> {
        // v1.8 Track 2: `Occupant.createEntity` makes nothing of a type a
        // pack took out of `#beehive_inhabitors`: the occupant is lost.
        if crate::datapack::game_tags::entity(crate::datapack::game_tags::EntityTag::BeehiveInhabitors, MobKind::Bee)
            == Some(false)
        {
            return None;
        }
        let f = self.get_block(p).and_then(hive).map_or(Facing::South, |(_, f, _)| f);
        let mut restored = o.mob()?;
        // Occupant.updateBeeAge skips locked bees. The love timer below
        // still counts down for them.
        let age = if restored.age_locked {
            restored.age
        } else if restored.age < 0 {
            restored.age.saturating_add(o.ticks.min(i32::MAX as u32) as i32).min(0)
        } else {
            (restored.age - o.ticks.min(i32::MAX as u32) as i32).max(0)
        };
        let scale = if age < 0 { 0.5 } else { 1. };
        let blocked = self.bee_exit_blocked(p + f.offset());
        let dist = if emergency && blocked { 0. } else { 0.55 + 0.35 * scale };
        let at = p.as_dvec3() + glam::DVec3::new(0.5, 0.5 - 0.3 * scale, 0.5) + f.offset().as_dvec3() * dist;
        entities.spawn(MobKind::Bee, at);
        let uid = entities.mobs.last().unwrap().uid;
        restored.uid = uid;
        // A native copy or an old save can still contain fields that
        // BeehiveBlockEntity discards again when creating the bee.
        restored.uuid = Default::default();
        restored.equipment = Default::default();
        restored.can_pick_up_loot = false;
        restored.pos = at;
        restored.previous_pos = at;
        restored.age = age;
        restored.baby = age < 0;
        restored.persistent = true;
        if let Some(a) = &mut restored.animal {
            a.love = (a.love - o.ticks as f32 / 20.).max(0.);
            a.courtship = 0.;
            a.partner = None;
        }
        *entities.mobs.last_mut().unwrap() = restored;
        // R16b: `releaseOccupant`'s `BEEHIVE_EXIT`.
        self.cue_sound(p.as_dvec3() + glam::DVec3::splat(0.5), crate::event_cues::Cue::BeehiveExit);
        // v1.0 Track 9: `BeehiveBlockEntity.releaseOccupant` posts
        // `block_change` from the released bee.
        let hive = self.get_block(p);
        self.emit_block_event(
            p,
            crate::world::vibration::GameEvent::BlockChange,
            crate::world::vibration::EventSource::mob(uid),
            hive,
        );
        let s = entities.mobs.last_mut().unwrap().bee.as_mut().unwrap();
        s.hive = Some(p.to_array());
        s.nectar = o.nectar && !deliver;
        s.crops = 0;
        s.since_pollination = 0;
        s.pollination = 0;
        s.anger = 0;
        s.target = None;
        s.angry_mob = None;
        // R11d: `CannotEnterHiveTicks` isn't kept (`IGNORED_BEE_TAGS`);
        // `emptyAllLivingFromHive` sets 400 only for a smoked hive's bees
        // near the player.
        s.cannot_enter = 0;
        // `savedFlowerPos`: nine times in ten to a bee without a flower.
        if s.flower.is_none()
            && let Some(f) = self.beehives.flowers.get(&p.to_array()).copied()
            && (self.roll() % 1000) < 900
        {
            entities.mobs.last_mut().unwrap().bee.as_mut().unwrap().flower = Some(f);
        }
        Some(entities.mobs.len() - 1)
    }

    /// R11d: `emptyAllLivingFromHive(player, ..)`'s bees within 4 blocks of
    /// the player: a smoked (`isSedated`) hive's stay out for 400 ticks,
    /// others take the player as their target.
    fn bees_near_player(&self, entities: &mut Entities, released: &[usize], player: PlayerId, sedated: bool) {
        let Some(at) = entities.player_spot(player) else { return };
        for &i in released {
            let m = &mut entities.mobs[i];
            if m.pos.distance_squared(at) > 16.0 {
                continue;
            }
            if sedated {
                if let Some(s) = &mut m.bee {
                    s.cannot_enter = 400;
                }
            } else {
                m.set_bee_target_player(player);
            }
        }
    }
    pub fn tick_beehives(&mut self, entities: &mut Entities, dt: f64, ctx: &Ctx) {
        for (p, event) in std::mem::take(&mut self.beehives.pending) {
            match event {
                HiveEvent::Release(o) => {
                    self.release_bee(entities, p, o, true, false);
                }
                HiveEvent::Anger => entities.anger_bees_around(p, None),
            }
        }
        self.beehives.time += dt;
        let ticks = (self.beehives.time * 20.).floor() as u32;
        self.beehives.time -= ticks as f64 / 20.;
        if ticks == 0 {
            return;
        }
        let keys: Vec<_> =
            self.beehives.active.iter().copied().filter(|p| self.entity_ticking(IVec3::from_array(*p))).collect();
        for key in keys {
            let p = IVec3::from_array(key);
            let Some((nest, f, mut honey)) = self.get_block(p).and_then(hive) else {
                continue;
            };
            let blocked = self.bee_exit_blocked(p + f.offset());
            // R11d: fire beside a face empties the hive at once
            // (`BeehiveBlock.updateShape`); fire elsewhere in the 3x3x3
            // cube only when the hive changes (`BeehiveBlockEntity
            // .setChanged`'s `isFireNearby`).
            let face_fire = super::block::Facing::ALL
                .iter()
                .map(|d| d.offset())
                .chain([IVec3::Y, -IVec3::Y])
                .any(|d| self.get_block(p + d).is_some_and(|b| b.fire_age().is_some()));
            // R18: `BEES_STAY_IN_HIVE` follows the rain level, not `isRaining`.
            let rest = self.bees_stay_for_rain() || self.bee_night(ctx.daylight);
            let mut h = self.beehives.hives.remove(&key).unwrap();
            let mut changed = false;
            for slot in &mut h.bees {
                let Some(o) = slot.as_mut() else {
                    continue;
                };
                // `BeeData.tick`: `ticksInHive++ > minTicksInHive`.
                o.ticks = o.ticks.saturating_add(ticks);
                let min = if o.nectar { 2400 } else { 600 };
                if face_fire || (!rest && !blocked && o.ticks > min + 1) {
                    let o = slot.take().unwrap();
                    if o.nectar && !face_fire && honey < 5 {
                        honey = (honey + if self.one_in(100) { 2 } else { 1 }).min(5);
                    }
                    self.release_bee(entities, p, o, face_fire, !face_fire);
                    changed = true;
                }
            }
            if changed && !face_fire && crate::entity::bee::near_fire(self, p) {
                for o in h.bees.iter_mut().filter_map(Option::take) {
                    self.release_bee(entities, p, o, true, false);
                }
            }
            h.honey = honey;
            // R16b: `serverTick`'s `BEEHIVE_WORK`, one tick in 200 while bees
            // are inside.
            if h.bees.iter().any(Option::is_some) && (0..ticks).any(|_| self.roll() % 1000 < 5) {
                self.cue_sound(p.as_dvec3() + glam::DVec3::new(0.5, 0.0, 0.5), crate::event_cues::Cue::BeehiveWork);
            }
            self.beehives.hives.insert(key, h);
            if self.get_block(p) != Some(block(nest, f, honey)) {
                self.set_block(p, block(nest, f, honey));
            }
        }
    }
    /// Campfire smoke: five cells below, stopped by a full collision face;
    /// a campfire directly below that blocking cell can still smoke through.
    fn bee_collision(&self, p: IVec3) -> super::shape::Boxes {
        let get = |q| self.get_block(q).unwrap_or(Block::STONE);
        super::shape::collision_or_cube(get(p), |f| get(p + f.offset()), get(p - IVec3::Y), super::shape::Above::NONE)
    }
    fn bee_exit_blocked(&self, p: IVec3) -> bool {
        !self.bee_collision(p).is_empty()
    }
    pub fn hive_smoked(&self, p: IVec3) -> bool {
        for dy in 1..=5 {
            let q = p - IVec3::Y * dy;
            let Some(b) = self.get_block(q) else {
                return false;
            };
            if super::utilities::campfire::is_lit_campfire(b) {
                return true;
            }
            if self
                .bee_collision(q)
                .as_slice()
                .iter()
                .any(|b| b.min[0] < 10 && b.max[0] > 6 && b.min[2] < 10 && b.max[2] > 6)
            {
                return self.get_block(q - IVec3::Y).is_some_and(super::utilities::campfire::is_lit_campfire);
            }
        }
        false
    }
    pub fn drop_honeycomb(&mut self, p: IVec3) {
        let state = self.get_block(p);
        self.drop_honeycomb_by(p, state, None, None);
    }

    /// `BeehiveBlock.dropHoneycomb` for the full hive `state`, sheared with
    /// `tool` by `by` (a dispenser has none): v1.8 Track 1, a pack's
    /// `harvest/beehive` replaces the three honeycombs.
    pub fn drop_honeycomb_by(
        &mut self,
        p: IVec3,
        state: Option<Block>,
        tool: Option<Stack>,
        by: Option<&crate::loot_data::EntityView>,
    ) {
        if let Some(state) = state
            && let Some(stacks) = self.pack_block_interact("minecraft:harvest/beehive", p, state, tool, by)
        {
            for stack in stacks {
                self.pop_resource(p, stack);
            }
            return;
        }
        if self.tile_drops {
            self.drops.push((p, Stack::new(crate::item::Item::HONEYCOMB, 3)));
        }
    }
    pub fn harvest_beehive(
        &mut self,
        entities: &mut Entities,
        p: IVec3,
        player: PlayerId,
        player_box: (glam::DVec3, glam::DVec3),
    ) -> bool {
        let Some((nest, f, 5)) = self.get_block(p).and_then(hive) else {
            return false;
        };
        let smoked = self.hive_smoked(p);
        if !smoked {
            // R11d: `useItemOn` angers the bees around first, then empties the
            // hive for the player (`EMERGENCY`).
            let mut h = self.beehives.hives.remove(&p.to_array()).unwrap_or_default();
            if h.bees.iter().any(Option::is_some) {
                entities.anger_bees(p, player, player_box);
            }
            let mut released = Vec::new();
            for o in h.bees.iter_mut().filter_map(Option::take) {
                released.extend(self.release_bee(entities, p, o, true, false));
            }
            self.bees_near_player(entities, &released, player, false);
            self.beehives.hives.insert(p.to_array(), h);
        }
        self.set_block(p, block(nest, f, 0));
        true
    }
    /// v0.17 Track C2: `BeehiveBlockEntity.emptyAllLivingFromHive` with
    /// no player and `BEE_RELEASED`, for a dispenser's shears or glass
    /// bottle: nobody is blamed. R11d: as in Java, the bees stay in while
    /// `BEES_STAY_IN_HIVE` holds (night or rain) or the hive's front is
    /// blocked, and keep their nectar.
    pub fn release_hive_bees(&mut self, entities: &mut Entities, p: IVec3) {
        let front = self.get_block(p).and_then(hive).map(|(_, f, _)| p + f.offset());
        let stay = self.beehives.night.unwrap_or(false) || self.bees_stay_for_rain();
        if stay || front.is_none_or(|f| self.bee_exit_blocked(f)) {
            return;
        }
        let mut h = self.beehives.hives.remove(&p.to_array()).unwrap_or_default();
        for o in h.bees.iter_mut().filter_map(Option::take) {
            self.release_bee(entities, p, o, false, false);
        }
        self.beehives.hives.insert(p.to_array(), h);
    }
    #[allow(clippy::too_many_arguments)]
    pub fn mine_beehive(
        &mut self,
        entities: &mut Entities,
        p: IVec3,
        b: Block,
        held: Option<Stack>,
        player: PlayerId,
        player_box: (glam::DVec3, glam::DVec3),
        drops: bool,
    ) -> bool {
        let Some((nest, _, honey)) = hive(b) else {
            return false;
        };
        let mut h = self.beehives.hives.remove(&p.to_array()).unwrap_or_default();
        h.honey = honey;
        let silk = held.is_some_and(|s| s.active_enchants().has(crate::enchant::Enchantment::SilkTouch));
        if silk {
            if drops {
                let mut s = Stack::new(if nest { NEST } else { HIVE }, 1);
                s.hive = Some(h.intern());
                self.drops.push((p, s));
            }
        } else {
            // R11d: `playerDestroy` empties the hive for the player (a smoked
            // one's bees near it stay out for 400 ticks), then angers the
            // bees around, the released ones included.
            let sedated = self.hive_smoked(p);
            let mut released = Vec::new();
            for o in h.bees.into_iter().flatten() {
                released.extend(self.release_bee(entities, p, o, true, false));
            }
            self.bees_near_player(entities, &released, player, sedated);
            entities.anger_bees(p, player, player_box);
            if drops && !nest {
                self.drops.push((p, Stack::new(HIVE, 1)));
            }
        }
        true
    }
    pub fn bee_grow_crop(&mut self, p: IVec3) -> bool {
        use crate::datapack::game_tags::{BlockTag, block};
        let Some(b) = self.get_block(p) else {
            return false;
        };
        // `BeeGrowCropGoal` still needs a block with a supported growth step.
        if block(BlockTag::BeeGrowables, b) == Some(false) {
            return false;
        }
        let next = if let Some(age) = super::sniffer_plants::torch_age(b) {
            Some(if age == 0 { Block(b.0 + 1) } else { super::sniffer_plants::TORCHFLOWER })
        } else if let Some((crop, age)) = b.as_crop() {
            (age < crop.max_age()).then(|| Block::crop(crop, age + 1))
        } else if let Some((f, age, None)) = super::crops::stem(b) {
            (age < 7).then(|| super::crops::stem_block(f, age + 1))
        } else if let Some(age) = super::overworld_blocks::berry_age(b) {
            (age < 3).then(|| super::overworld_blocks::berry_bush(age + 1))
        } else {
            None
        };
        let grown = if matches!(b.name(), "cave vines" | "cave vines plant") && b.emission() == 0 {
            self.apply_bone_meal(p)
        } else {
            next.is_some_and(|b| self.set_block(p, b))
        };
        // v1.0 gap Track 2h: `BeeGrowCropGoal`'s level event 2011.
        if grown {
            self.particles.push(crate::particles::Request::Growth { cell: p, count: 15, bone_meal: false });
        }
        grown
    }
}

pub(super) fn sapling_flower(b: Block) -> bool {
    crate::entity::bee::flower(b) || matches!(b.name(), "closed eyeblossom" | "golden dandelion")
}

/// BeehiveDecorator: one SOUTH-facing nest beside a log at the first leaf
/// layer minus one (at least the second log), with an unobstructed exit.
pub fn decorate_tree(biome: super::terrain::Biome, tree: &[(IVec3, Block)], seed: u64) -> Option<(IVec3, Block)> {
    use super::terrain::Biome;
    if !tree.iter().any(|(_, b)| matches!(*b, Block::LOG | Block::BIRCH_LOG | Block::CHERRY_LOG | Block::MANGROVE_LOG))
    {
        return None;
    }
    let chance = match biome {
        Biome::Meadow => 1.,
        Biome::CherryGrove => 0.05,
        Biome::MangroveSwamp => 0.01,
        Biome::Plains | Biome::SunflowerPlains => 0.05,
        Biome::FlowerForest => 0.02,
        Biome::Forest | Biome::BirchForest | Biome::OldGrowthBirchForest => 0.002,
        _ => return None,
    };
    decorate_tree_with_chance(tree, seed, chance)
}

pub(super) fn decorate_tree_with_chance(tree: &[(IVec3, Block)], seed: u64, chance: f32) -> Option<(IVec3, Block)> {
    let mut rng = seed;
    let roll = (super::noise::splitmix64(&mut rng) >> 40) as f32 / (1u64 << 24) as f32;
    if roll >= chance {
        return None;
    }
    let bottom = tree.iter().filter(|(_, b)| b.is_log()).map(|(p, _)| p.y).min()?;
    let top = tree.iter().filter(|(_, b)| b.is_log()).map(|(p, _)| p.y).max()?;
    let y = tree
        .iter()
        .filter(|(_, b)| b.is_leaves())
        .map(|(p, _)| p.y)
        .min()
        .map_or_else(|| (bottom + 1 + (rng % 3) as i32).min(top), |y| (y - 1).max(bottom + 1));
    let mut candidates: Vec<_> = tree
        .iter()
        .filter(|(p, b)| p.y == y && b.is_log())
        .flat_map(|(p, _)| [IVec3::X, IVec3::NEG_X, IVec3::Z].map(|d| *p + d))
        .collect();
    for i in (1..candidates.len()).rev() {
        let j = (super::noise::splitmix64(&mut rng) % (i as u64 + 1)) as usize;
        candidates.swap(i, j);
    }
    candidates
        .into_iter()
        .find(|p| !tree.iter().any(|(q, _)| *q == *p || *q == *p + IVec3::Z))
        .map(|p| (p, block(true, Facing::South, 0)))
}

#[cfg(test)]
mod tests;
