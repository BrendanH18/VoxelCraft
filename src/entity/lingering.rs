//! Lingering potion components and Java AreaEffectCloud's bounded lifetime.
use super::{Ctx, Entities, EntityEvent, Mob, MobKind, PlayerId, Rng};
use crate::{
    inventory::Stack,
    item::Item,
    potion::Potion,
    simulation::effects::{Active, Effect},
};
use glam::DVec3;
use serde_json::{Value, json};

impl MobKind {
    /// `LivingEntity.canBeAffected`. v1.9 Track 3: Java 26.4 made it
    /// final and reads one `#immune_to_*` tag per effect, each checked on
    /// its own; the 26.3 subclass refusals (spiders, nautiluses, the
    /// wither skeleton, the wither, the parched) are tag members now.
    pub fn accepts_potion_effect(self, e: Effect) -> bool {
        use crate::datapack::game_tags::{EntityTag, entity};
        let (tag, built_in) = match e {
            Effect::Infested => (EntityTag::ImmuneToInfested, self == Self::Silverfish),
            Effect::Freezing => (EntityTag::ImmuneToFreezing, self.immune_to_freezing_built_in()),
            Effect::Oozing => (EntityTag::ImmuneToOozing, self == Self::Slime),
            Effect::Regeneration => (EntityTag::ImmuneToRegeneration, self.undead()),
            Effect::Poison => (
                EntityTag::ImmuneToPoison,
                self.undead() || super::nautilus::is_nautilus(self) || matches!(self, Self::Spider | Self::CaveSpider),
            ),
            Effect::Wither => (EntityTag::ImmuneToWither, matches!(self, Self::Wither | Self::WitherSkeleton)),
            Effect::Weakness => (EntityTag::ImmuneToWeakness, self == Self::Parched),
            _ => return true,
        };
        !entity(tag, self).unwrap_or(built_in)
    }

    /// Java 26.4's `#immune_to_freezing` as built in: polar bears, snow
    /// golems and `#undead`.
    pub fn immune_to_freezing_built_in(self) -> bool {
        matches!(self, Self::PolarBear | Self::SnowGolem) || self.undead()
    }

    /// `#immune_to_freezing`: a pack's, else [`Self::immune_to_freezing_built_in`].
    pub fn immune_to_freezing(self) -> bool {
        use crate::datapack::game_tags::{EntityTag, entity};
        entity(EntityTag::ImmuneToFreezing, self).unwrap_or_else(|| self.immune_to_freezing_built_in())
    }
}
impl Stack {
    pub fn lingering_potion(p: Potion) -> Self {
        let mut s = Self::new(Item::LINGERING_POTION, 1);
        s.entity_data = u32::from(p.0) + 1;
        s
    }
    pub fn lingering_contents(self) -> Option<Potion> {
        if self.item != Item::LINGERING_POTION {
            return None;
        }
        self.entity_data.checked_sub(1).filter(|i| *i < Potion::COUNT as u32).map(|i| Potion(i as u8))
    }
}
#[derive(Clone, Debug)]
pub struct Cloud {
    pub identity: super::objects::Identity,
    pub pos: DVec3,
    pub potion: Potion,
    /// v1.14 Track 6: the stack that left it, where it held more than
    /// `potion` ([`super::brew`]).
    pub own: Option<Stack>,
    pub owner: Option<PlayerId>,
    pub radius: f32,
    pub age: u32,
    /// The cloud's own lifetime and changes per tick and per victim.
    /// Thrown lingering potions override the entity type's defaults.
    pub wait_time: u32,
    pub duration: i32,
    pub reapplication_delay: u32,
    pub duration_on_use: i32,
    pub radius_on_use: f32,
    pub radius_per_tick: f32,
    pub duration_scale: Option<f32>,
    clock: f64,
    victims: Vec<(u64, u32)>,
    /// v1.0 second gap round R8b: ticks until it can use a portal again
    /// (`Entity.portalCooldown`), saved as Java's `PortalCooldown`.
    pub portal_cooldown: u16,
}
/// v1.1 Track 3: one entity a cloud's pass may dose.
#[derive(Clone, Copy)]
enum Victim {
    Player(usize),
    Mob(usize),
    Dragon(usize),
}
/// A dragon's dose key (its body, or a dragon no fight owns by its id).
fn dragon_key(hit: super::dragon::Hit) -> u64 {
    let key = match hit {
        super::dragon::Hit::Wild(id, _) => u64::from(id),
        _ => u64::from(u32::MAX),
    };
    (2u64 << 32) | key
}
/// v1.1 Track 3: the chunk section holding `pos` (`SectionPos.blockToSectionCoord`
/// of its block).
pub(super) fn section_of(pos: DVec3) -> glam::IVec3 {
    pos.floor().as_ivec3() >> 4
}
/// v1.1 Track 3: where an entity in section `s` that entered it at `stamp`
/// comes in `getEntitiesOfClass`: `EntitySectionStorage.forEachAccessibleNonEmptySection`
/// walks the section columns by x, and within one by `SectionPos.asLong`
/// order (z, then y, each as its packed unsigned bits); each section's list
/// (`ClassInstanceMultiMap`) holds its entities in the order they entered.
fn order_key(s: glam::IVec3, stamp: u64) -> (i32, u32, u32, u64) {
    (s.x, (s.z as u32) & 0x3F_FFFF, (s.y as u32) & 0xF_FFFF, stamp)
}
fn mob_section_order(m: &Mob) -> (i32, u32, u32, u64) {
    order_key(section_of(m.pos), m.section.1)
}
fn section_order(stamps: &[(u64, glam::IVec3, u64)], key: u64, pos: DVec3) -> (i32, u32, u32, u64) {
    let stamp = stamps.iter().find(|&&(k, _, _)| k == key).map_or(u64::MAX, |&(_, _, t)| t);
    order_key(section_of(pos), stamp)
}
impl Cloud {
    /// Mob and dragon dose keys contain ids assigned by the source
    /// level. Only player ids still name the same targets after travel.
    pub(super) fn forget_local_victims(&mut self) {
        self.victims.retain(|&(key, _)| key <= u64::from(u32::MAX));
    }

    pub fn new(pos: DVec3, potion: Potion, owner: Option<PlayerId>) -> Self {
        Self {
            pos,
            potion,
            own: None,
            owner,
            radius: 3.,
            age: 0,
            clock: 0.,
            victims: Vec::new(),
            portal_cooldown: 0,
            identity: Default::default(),
            wait_time: 10,
            duration: 600,
            reapplication_delay: 20,
            duration_on_use: 0,
            radius_on_use: -0.5,
            radius_per_tick: -3. / 600.,
            duration_scale: None,
        }
    }

    pub(super) fn summoned(pos: DVec3) -> Self {
        Self {
            wait_time: 20,
            duration: -1,
            radius_on_use: 0.,
            radius_per_tick: 0.,
            duration_scale: Some(1.),
            ..Self::new(pos, Potion::WATER, None)
        }
    }
    /// v1.0 second gap round R8b: its box (`AreaEffectCloud.getDimensions`:
    /// `scalable(radius * 2, 0.5)`), for the portal step.
    pub fn aabb(&self) -> (DVec3, DVec3) {
        let r = f64::from(self.radius);
        (self.pos - DVec3::new(r, 0.0, r), self.pos + DVec3::new(r, 0.5, r))
    }
    fn contains(&self, pos: DVec3, min: DVec3, max: DVec3) -> bool {
        min.y < self.pos.y + 0.5
            && max.y > self.pos.y
            && pos.with_y(0.).distance_squared(self.pos.with_y(0.)) <= f64::from(self.radius).powi(2)
    }
    /// `forEachEffect` with the lingering potion's `potion_duration_scale`,
    /// a quarter unless the stack had its own.
    fn effects(&self) -> impl Iterator<Item = Active> + use<> {
        let scale = self.duration_scale.unwrap_or_else(|| super::brew::scale(self.own, 0.25));
        super::brew::effects(self.own, Some(self.potion)).map(move |a| a.scaled(scale))
    }
    /// The colour of its motes.
    pub fn colour(&self) -> [u8; 3] {
        super::brew::colour(self.own).unwrap_or_else(|| self.potion.colour())
    }
    fn dose(&mut self, key: u64) -> bool {
        if self.victims.iter().any(|&(id, until)| id == key && until > self.age) {
            return false;
        }
        self.victims.push((key, self.age.saturating_add(self.reapplication_delay)));
        self.radius = (self.radius + self.radius_on_use).min(32.);
        if self.duration != -1 {
            self.duration = self.duration.saturating_add(self.duration_on_use).max(0);
        }
        true
    }
    #[allow(clippy::too_many_arguments)]
    pub(super) fn tick(
        &mut self,
        dt: f64,
        c: &Ctx,
        mobs: &mut [Mob],
        boss: &super::dragon::Boxes,
        stamps: &[(u64, glam::IVec3, u64)],
        rng: &mut Rng,
        events: &mut Vec<EntityEvent>,
    ) -> bool {
        self.clock += dt;
        while self.clock >= 0.05 - 1e-9 {
            self.clock -= 0.05;
            self.age = self.age.saturating_add(1);
            if self.duration != -1 && i64::from(self.age) - i64::from(self.wait_time) >= i64::from(self.duration) {
                return false;
            }
            if self.age < self.wait_time {
                continue;
            }
            self.radius = (self.radius + self.radius_per_tick).min(32.);
            if self.radius_per_tick != 0. && self.radius < 0.5 {
                return false;
            }
            if !self.age.is_multiple_of(5) {
                continue;
            }
            self.victims.retain(|&(_, until)| until > self.age);
            if self.effects().next().is_none() {
                self.victims.clear();
                continue;
            }
            // v1.1 Track 3: one `getEntitiesOfClass(LivingEntity)` list in
            // Java's order ([`section_order`]): players, mobs and dragons
            // together, so a radius that runs out partway through stops at
            // the same entity.
            let mut order: Vec<((i32, u32, u32, u64), Victim)> = Vec::new();
            for (i, t) in c.players.iter().enumerate().filter(|(_, t)| t.alive && !t.spectator) {
                order.push((section_order(stamps, u64::from(t.id.0), t.pos), Victim::Player(i)));
            }
            for (i, m) in mobs.iter().enumerate().filter(|(_, m)| m.alive()) {
                order.push((mob_section_order(m), Victim::Mob(i)));
            }
            for (i, &(hit, feet)) in boss.dragons.iter().enumerate() {
                order.push((section_order(stamps, dragon_key(hit), feet), Victim::Dragon(i)));
            }
            order.sort_by_key(|&(key, _)| key);
            for (_, victim) in order {
                match victim {
                    Victim::Player(i) => self.dose_player(&c.players[i], events),
                    Victim::Mob(i) => self.dose_mob(&mut mobs[i], rng, events),
                    Victim::Dragon(i) => self.dose_dragon(boss.dragons[i], events),
                }
                if self.duration == 0 || self.radius_on_use != 0. && self.radius < 0.5 {
                    return false;
                }
            }
        }
        true
    }
    /// A player in reach and not dosed within its delay takes the effects
    /// (the instant ones as `PlayerMagic`).
    fn dose_player(&mut self, t: &super::Target, events: &mut Vec<EntityEvent>) {
        let (min, max) = t.shape.aabb(t.pos);
        if !self.contains(t.pos, min, max) || !self.dose(u64::from(t.id.0)) {
            return;
        }
        for active in self.effects() {
            let Active { effect, amplifier, .. } = active;
            if effect.is_instant() {
                let base = if effect == Effect::InstantDamage { 3. } else { -2. };
                events.push(EntityEvent::PlayerMagic {
                    // v1.0 gap Track 8g: `indirectMagic(cloud, owner)`.
                    cause: crate::simulation::damage::Cause::potion_magic(
                        self.owner.map(super::trident::Owner::Player),
                        true,
                    ),
                    player: t.id,
                    amount: base * (1u32 << amplifier.min(20)) as f32,
                });
            } else {
                events.push(EntityEvent::potion_effect(t.id, active));
            }
        }
    }
    /// A mob that can take one of the effects, in reach and not dosed
    /// within its delay, takes them.
    fn dose_mob(&mut self, m: &mut Mob, rng: &mut Rng, events: &mut Vec<EntityEvent>) {
        if !self.effects().any(|a| m.kind.accepts_potion_effect(a.effect)) {
            return;
        }
        let (min, max) = m.aabb();
        if !self.contains(m.pos, min, max) || !self.dose((1u64 << 32) | u64::from(m.uid)) {
            return;
        }
        let undead = m.kind.inverted_healing();
        for active in self.effects() {
            let Active { effect, amplifier: amp, ticks, .. } = active;
            if !m.kind.accepts_potion_effect(effect) {
                continue;
            }
            if !effect.is_instant() {
                m.effects.add_instance(active);
                if effect == Effect::Weakness {
                    m.weakness_left = m.weakness_left.max(ticks as f32 / 20.);
                }
                continue;
            }
            let harms = (effect == Effect::InstantDamage) != undead;
            let amount = (if harms { 3. } else { 2. }) * (1u32 << amp.min(20)) as f32;
            if harms {
                // R13b: `indirectMagic(cloud, owner)`'s source entity.
                if let Some(owner) = self.owner {
                    m.player_hit_by(owner);
                }
                m.expect_hit("indirect_magic", self.owner.map(super::trident::Owner::Player));
                // Magic bypasses wolf armor (`BYPASSES_WOLF_ARMOR`).
                let killed = m.damage_bypassing_wolf_armor(
                    if m.kind == MobKind::Witch { amount * 0.15 } else { amount },
                    None,
                    rng,
                );
                events.push(EntityEvent::MobShot {
                    kind: m.kind,
                    pos: m.pos,
                    killed,
                    burning: m.burning,
                    player_kill: self.owner.is_some(),
                    owner: self.owner,
                });
            } else {
                m.health = (m.health + amount).min(m.max_health());
            }
        }
    }
    /// v1.0 gap Track 4c: a dragon, a `LivingEntity` whose feet must stand
    /// within the radius. Only the instant effects reach one
    /// (`EnderDragon.addEffect` refuses the rest), and only a player's
    /// cloud takes its health.
    fn dose_dragon(&mut self, (hit, feet): (super::dragon::Hit, DVec3), events: &mut Vec<EntityEvent>) {
        if !self.effects().any(|a| a.effect.is_instant()) {
            return;
        }
        let (min, max) = super::dragon::WILD_SHAPE.aabb(feet);
        if !self.contains(feet, min, max) || !self.dose(dragon_key(hit)) {
            return;
        }
        for Active { effect, amplifier: amp, .. } in self.effects() {
            let amount = (1u32 << amp.min(20)) as f32;
            match effect {
                Effect::InstantDamage => {
                    let blow = super::dragon::Blow::projectile(3. * amount, self.owner.is_some()).of("indirect_magic");
                    events.push(EntityEvent::DragonStruck { hit, blow, by: self.owner });
                }
                Effect::InstantHealth => events.push(EntityEvent::DragonHealed { hit, amount: 2. * amount }),
                _ => {}
            }
        }
    }
    pub fn save(&self) -> Value {
        let mut v = self.appearance();
        v["owner"] = self.owner.map(|p| p.0).into();
        v["clock"] = self.clock.into();
        v["victims"] = json!(self.victims);
        v["portal_cooldown"] = self.portal_cooldown.into();
        super::brew::save(self.own, &mut v);
        if self.identity != Default::default() {
            v["identity"] = self.identity.save();
        }
        v["duration"] = self.duration.into();
        v["reapplication_delay"] = self.reapplication_delay.into();
        v["duration_on_use"] = self.duration_on_use.into();
        v["radius_on_use"] = self.radius_on_use.into();
        v["radius_per_tick"] = self.radius_per_tick.into();
        v["duration_scale"] = self.duration_scale.into();
        v
    }
    fn appearance(&self) -> Value {
        json!({"pos": self.pos.to_array(), "potion": self.potion.0, "radius": self.radius,
            "age": self.age, "wait_time": self.wait_time})
    }

    /// The reapplication timer and its victim IDs stay on the host.
    pub(super) fn for_guests(&self) -> Value {
        let mut v = self.appearance();
        v["colour"] = json!(super::brew::for_guests(self.own));
        v
    }

    pub fn load(v: &Value) -> Option<Self> {
        let pos = v["pos"].as_array().filter(|a| a.len() == 3)?;
        let pos = DVec3::new(pos[0].as_f64()?, pos[1].as_f64()?, pos[2].as_f64()?);
        if !pos.is_finite() {
            return None;
        }
        let p = v["potion"].as_u64().filter(|i| *i < Potion::COUNT as u64)?;
        let mut s =
            Self::new(pos, Potion(p as u8), v["owner"].as_u64().and_then(|i| u32::try_from(i).ok()).map(PlayerId));
        s.own = super::brew::load(v).or_else(|| super::brew::from_host(&v["colour"]));
        s.identity = super::objects::Identity::load(&v["identity"]);
        s.radius = v["radius"].as_f64().filter(|x| (0.0..=32.).contains(x))? as f32;
        s.age = v["age"].as_u64()?.min(i32::MAX as u64) as u32;
        let int = |k: &str, default| v[k].as_i64().and_then(|i| i32::try_from(i).ok()).unwrap_or(default);
        s.wait_time = int("wait_time", 10).max(0) as u32;
        s.duration = int("duration", 600);
        s.reapplication_delay = int("reapplication_delay", 20).max(0) as u32;
        s.duration_on_use = int("duration_on_use", 0);
        s.radius_on_use = super::saved_projectiles::read_f32(v, "radius_on_use", -0.5);
        s.radius_per_tick = super::saved_projectiles::read_f32(v, "radius_per_tick", -3. / 600.);
        s.duration_scale = v["duration_scale"].as_f64().map(|f| f as f32).filter(|f| f.is_finite());
        s.portal_cooldown = super::portal_travel::saved_cooldown(&v["portal_cooldown"]);
        s.clock = v["clock"].as_f64().filter(|x| x.is_finite() && (0.0..0.05).contains(x)).unwrap_or(0.);
        if let Some(a) = v["victims"].as_array() {
            s.victims = a
                .iter()
                .take(4096)
                .filter_map(|p| {
                    Some((
                        p[0].as_u64()?,
                        p[1].as_u64()?.min(u64::from(s.age.saturating_add(s.reapplication_delay))) as u32,
                    ))
                })
                .collect();
        }
        Some(s)
    }
}
impl Entities {
    /// v1.1 Track 3: Java keeps each entity in its chunk section's list
    /// (`EntitySection`'s `ClassInstanceMultiMap`), appended when it enters
    /// the section (spawned, loaded or moved in) and taken out when it
    /// leaves. Each update stamps the players (whose moves Java takes from
    /// their packets before the entities tick), then the mobs and the
    /// dragons, that are new to their section, so the stamps order each
    /// section's list for the clouds ([`Cloud::tick`]).
    pub(super) fn stamp_sections(&mut self, ctx: &Ctx, boss: &super::dragon::Boxes) {
        let mut clock = self.section_clock;
        let old = std::mem::take(&mut self.section_stamps);
        let mut stamp = |key: u64, pos: DVec3, out: &mut Vec<(u64, glam::IVec3, u64)>| {
            let s = section_of(pos);
            let t = match old.iter().find(|&&(k, _, _)| k == key) {
                Some(&(_, at, t)) if at == s => t,
                _ => {
                    clock += 1;
                    clock
                }
            };
            out.push((key, s, t));
        };
        let mut stamps = Vec::with_capacity(old.len());
        for t in &ctx.players {
            stamp(u64::from(t.id.0), t.pos, &mut stamps);
        }
        for &(hit, feet) in &boss.dragons {
            stamp(dragon_key(hit), feet, &mut stamps);
        }
        for m in &mut self.mobs {
            let s = section_of(m.pos);
            if m.section.1 == 0 || m.section.0 != s {
                clock += 1;
                m.section = (s, clock);
            }
        }
        self.section_stamps = stamps;
        self.section_clock = clock;
    }
    pub fn collect_dragon_breath(&mut self, pos: DVec3, shape: crate::physics::Shape) -> bool {
        let (min, max) = shape.aabb(pos);
        let min = min - DVec3::splat(2.);
        let max = max + DVec3::splat(2.);
        // The fight's breath, then that of dragons no fight owns (v1.0 Track 7).
        let fight = self.fight.iter_mut().flat_map(|f| f.clouds.iter_mut());
        let Some(c) = fight.chain(self.wild_dragons.clouds.iter_mut()).find(|c| {
            c.pos.y < max.y
                && c.pos.y + 0.5 > min.y
                && c.pos.x - f64::from(c.radius) < max.x
                && c.pos.x + f64::from(c.radius) > min.x
                && c.pos.z - f64::from(c.radius) < max.z
                && c.pos.z + f64::from(c.radius) > min.z
        }) else {
            return false;
        };
        c.radius = (c.radius - 0.5).max(0.);
        true
    }
    pub(super) fn cloud_json(&self) -> String {
        let v: Vec<_> = self
            .clouds
            .iter()
            .chain(self.storage.chunks().into_iter().flat_map(|c| &c.clouds))
            .map(Cloud::save)
            .collect();
        serde_json::to_string(&v).unwrap()
    }
    pub(super) fn load_cloud_json(&mut self, text: &str) {
        if let Ok(Value::Array(a)) = serde_json::from_str(text) {
            self.clouds = a.iter().take(4096).filter_map(Cloud::load).collect();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        crafting::Grid,
        entity::Target,
        world::brewing::{BrewingStand, brew_stack},
    };
    fn context() -> Ctx {
        Ctx::overworld(vec![Target::new(PlayerId(7), DVec3::ZERO, true)], 0.)
    }
    #[test]
    fn lingering_brewing_and_eight_arrow_crafting_preserve_every_registered_potion() {
        for p in Potion::all() {
            let s = brew_stack(Stack::new(Item::splash_potion(p), 1), Item::DRAGON_BREATH).unwrap();
            assert_eq!(s.lingering_contents(), Some(p));
            let saved = crate::inventory::stack_to_string(Some(s));
            assert_eq!(crate::inventory::stack_from_str(&saved), Some(Some(s)));
            let mut g = Grid::new(3);
            g.cells = [Some(Stack::new(Item::ARROW, 1)); 9];
            g.cells[4] = Some(s);
            assert_eq!(g.result(), Some(Stack::tipped_arrow(p, 8)));
            g.consume();
            assert!(g.cells.iter().all(Option::is_none));
        }
        let awkward = Potion::from_id("awkward").unwrap();
        assert_eq!(
            brew_stack(Stack::new(Item::potion(awkward), 1), Item::PHANTOM_MEMBRANE).unwrap().item.as_potion(),
            Potion::from_id("slow_falling")
        );
    }
    #[test]
    fn breath_brewing_returns_a_bottle_and_saves_in_progress_contents() {
        let mut s = BrewingStand::default();
        s.bottles[0] = Some(Stack::new(Item::splash_potion(Potion::from_id("poison").unwrap()), 1));
        s.ingredient = Some(Stack::new(Item::DRAGON_BREATH, 1));
        s.fuel = Some(Stack::new(Item::BLAZE_POWDER, 1));
        assert_eq!(s.tick(0.05), 0, "the start tick brews nothing");
        s = BrewingStand::deserialize(&s.serialize()).unwrap();
        for _ in 0..400 {
            s.tick(0.05);
        }
        assert_eq!(s.ingredient.unwrap().item, Item::GLASS_BOTTLE);
        assert_eq!(s.bottles[0].unwrap().lingering_contents(), Potion::from_id("poison"));
    }
    #[test]
    fn cloud_dose_history_and_owner_remain_on_the_host() {
        let mut cloud = Cloud::new(DVec3::ZERO, Potion::from_id("poison").unwrap(), Some(PlayerId(42)));
        cloud.portal_cooldown = 27;
        cloud.clock = 0.02;
        cloud.victims = vec![((1 << 32) | 37, 10), (7, 15)];
        let save = cloud.save();
        assert_eq!(Cloud::load(&save).unwrap().save(), save);
        let row = cloud.for_guests();
        for field in ["owner", "victims", "clock", "portal_cooldown", "identity"] {
            assert!(row.get(field).is_none(), "{field}");
        }
        let guest = Cloud::load(&row).unwrap();
        assert_eq!(guest.potion, cloud.potion);
        assert!(guest.victims.is_empty() && guest.owner.is_none());
        assert_eq!(guest.portal_cooldown, 0);
    }

    #[test]
    fn cloud_wait_radius_duration_cooldown_and_reload_match_reference() {
        let p = Potion::from_id("poison").unwrap();
        let mut c = Cloud::new(DVec3::ZERO, p, Some(PlayerId(7)));
        let mut ev = Vec::new();
        let ctx = context();
        let mut rng = Rng::new(1);
        for _ in 0..9 {
            assert!(c.tick(0.05, &ctx, &mut [], &Default::default(), &[], &mut rng, &mut ev));
        }
        assert!(ev.is_empty());
        assert!(c.tick(0.05, &ctx, &mut [], &Default::default(), &[], &mut rng, &mut ev));
        assert!(ev.iter().any(|e| matches!(e, EntityEvent::PlayerEffect { ticks: 225, .. })));
        assert!((c.radius - 2.495).abs() < 1e-5);
        c = Cloud::load(&c.save()).unwrap();
        ev.clear();
        for _ in 0..19 {
            c.tick(0.05, &ctx, &mut [], &Default::default(), &[], &mut rng, &mut ev);
        }
        assert!(ev.is_empty());
        c.tick(0.05, &ctx, &mut [], &Default::default(), &[], &mut rng, &mut ev);
        assert!(!ev.is_empty());
        let mut e = Entities::new(3);
        e.clouds.push(c);
        let mut props = Default::default();
        e.save_props(&mut props);
        let mut copy = Entities::new(4);
        copy.load_props(&props);
        assert_eq!(copy.clouds[0].potion, p);
        assert_eq!(copy.clouds[0].age, e.clouds[0].age);
    }
    #[test]
    fn existing_dragon_clouds_are_a_survival_breath_source() {
        let mut e = Entities::new(5);
        let mut fight = super::super::dragon::Fight::new(&crate::world::end::EndGen::new(7));
        fight.clouds.push(super::super::dragon::BreathCloud::new(DVec3::ZERO, 3., 0., 200, 3.));
        e.fight = Some(fight);
        assert!(!e.collect_dragon_breath(DVec3::X * 20., crate::player::SHAPE));
        assert!(e.collect_dragon_breath(DVec3::ZERO, crate::player::SHAPE));
        assert_eq!(e.fight.as_ref().unwrap().clouds[0].radius, 2.5);
    }
    #[test]
    fn the_last_glass_bottle_becomes_dragons_breath_in_the_hand_that_used_it() {
        use crate::{
            agent::{Agent, Command},
            entity::dragon::{BreathCloud, Fight},
            world::{World, block::Block, chunk::ChunkData, end::EndGen, terrain::Generator},
        };
        use std::sync::Arc;

        let mut world = World::new_remote(Arc::new(Generator::new(7)), 2);
        world.receive_chunk(glam::IVec3::new(0, 4, 0), Arc::new(ChunkData::Uniform(Block::AIR)));
        let pos = DVec3::new(4.5, 145., 4.5);
        let mut e = Entities::new(7);
        let mut fight = Fight::new(&EndGen::new(7));
        fight.clouds.push(BreathCloud::new(pos, 3., 0., 200, 3.));
        e.fight = Some(fight);
        let breath = Stack::new(Item::DRAGON_BREATH, 1);
        for off in [false, true] {
            let mut agent = Agent::new(pos);
            agent.selected = 4;
            agent.inventory.slots[1] = Some(breath);
            agent.inventory.slots[4] = Some(Stack::new(Item::GLASS_BOTTLE, 1));
            if off {
                agent.inventory.swap_offhand(4);
            }
            agent.execute(Command::Place, &mut world, &mut e, &[]).unwrap();
            assert_eq!(agent.inventory.get(4), (!off).then_some(breath));
            assert_eq!(agent.inventory.offhand, off.then_some(breath));
            assert_eq!(agent.inventory.get(1), Some(breath), "do not merge away the last bottle");
        }
        assert_eq!(e.fight.as_ref().unwrap().clouds[0].radius, 2.);

        // BottleItem.use checks the cloud before a water source. A spare
        // bottle stays in hand and Creative only gains the result once.
        world.set_block(glam::IVec3::new(6, 146, 4), Block::WATER);
        let mut agent = Agent::new(pos);
        agent.inventory.slots[0] = Some(Stack::new(Item::GLASS_BOTTLE, 2));
        agent.execute(Command::Place, &mut world, &mut e, &[]).unwrap();
        assert_eq!(agent.inventory.get(0), Some(Stack::new(Item::GLASS_BOTTLE, 1)));
        assert_eq!(agent.inventory.get(1), Some(breath));
        agent.set_mode(crate::rules::GameMode::Creative);
        let before = agent.inventory.serialize();
        agent.execute(Command::Place, &mut world, &mut e, &[]).unwrap();
        assert_eq!(agent.inventory.serialize(), before);
        assert_eq!(e.fight.as_ref().unwrap().clouds[0].radius, 1.);
    }

    #[test]
    fn stacked_offhand_bottles_use_the_real_inventory_for_breath_and_water() {
        use crate::{agent::Command, rules::GameMode};

        let bottles = Stack::new(Item::GLASS_BOTTLE, 2);
        let full = Some(Stack::new(Item::STICK, 64));
        for result in [Item::DRAGON_BREATH, Item::potion(Potion::WATER)] {
            for mode in [GameMode::Survival, GameMode::Creative] {
                let (mut world, mut e, mut agent) = bottle_scene(result == Item::DRAGON_BREATH);
                agent.set_mode(mode);
                agent.inventory.slots.fill(full);
                agent.inventory.slots[4] = None;
                agent.inventory.offhand = Some(bottles);
                agent.execute(Command::Place, &mut world, &mut e, &[]).unwrap();
                let filled = Stack::new(result, 1);
                let left = if mode.is_creative() { bottles } else { Stack::new(Item::GLASS_BOTTLE, 1) };
                assert_eq!(agent.inventory.get(4), Some(filled));
                assert_eq!(agent.inventory.offhand, Some(left));
                assert!(e.items.is_empty());

                // Move the result away so a selected water bottle won't start a drink.
                // The last bottle replaces itself, even in a full inventory.
                agent.inventory.slots[0] = Some(filled);
                agent.inventory.slots[4] = full;
                agent.execute(Command::Place, &mut world, &mut e, &[]).unwrap();
                assert_eq!(agent.inventory.get(0), Some(filled));
                assert_eq!(agent.inventory.get(4), full);
                assert_eq!(agent.inventory.offhand, Some(if mode.is_creative() { bottles } else { filled }));
                assert!(e.items.is_empty());

                // With two new bottles and no space, only Survival drops one result.
                agent.inventory.slots[0] = full;
                agent.inventory.offhand = Some(bottles);
                agent.execute(Command::Place, &mut world, &mut e, &[]).unwrap();
                assert!(agent.inventory.slots.iter().all(|slot| *slot == full));
                assert_eq!(agent.inventory.offhand, Some(left));
                assert!(e.items.iter().map(|d| d.stack).eq(mode.is_survival().then_some(filled)));
                if result == Item::DRAGON_BREATH {
                    assert_eq!(e.fight.as_ref().unwrap().clouds[0].radius, 1.5);
                }
            }
        }
    }

    #[test]
    fn breath_in_either_other_hand_merges_first_and_prevents_creative_duplicates() {
        use crate::{agent::Command, rules::GameMode};

        let bottles = Stack::new(Item::GLASS_BOTTLE, 2);
        let breath = Stack::new(Item::DRAGON_BREATH, 1);
        for off in [false, true] {
            for mode in [GameMode::Survival, GameMode::Creative] {
                let (mut world, mut e, mut agent) = bottle_scene(true);
                agent.set_mode(mode);
                agent.inventory.slots[4] = Some(bottles);
                agent.inventory.offhand = Some(breath);
                if off {
                    agent.inventory.swap_offhand(4);
                }
                // Survival must merge into the opposite hand before the grid.
                // In Creative only that hand holds a match and the grid has room.
                agent.inventory.slots[0] = mode.is_survival().then_some(breath);
                let before = agent.inventory.serialize();
                for use_number in 1..=2 {
                    agent.execute(Command::Place, &mut world, &mut e, &[]).unwrap();
                    if mode.is_creative() {
                        assert_eq!(agent.inventory.serialize(), before);
                    } else {
                        let used = if use_number == 1 { Stack::new(Item::GLASS_BOTTLE, 1) } else { breath };
                        let other = Stack::new(Item::DRAGON_BREATH, 2);
                        assert_eq!(agent.inventory.get(4), Some(if off { other } else { used }));
                        assert_eq!(agent.inventory.offhand, Some(if off { used } else { other }));
                        assert_eq!(agent.inventory.get(0), Some(breath));
                        assert_eq!(agent.inventory.slots.iter().flatten().count(), 2);
                    }
                    assert!(e.items.is_empty());
                }
                assert_eq!(e.fight.as_ref().unwrap().clouds[0].radius, 2.);
            }
        }
    }

    fn bottle_scene(breath: bool) -> (crate::world::World, Entities, crate::agent::Agent) {
        use crate::{
            entity::dragon::{BreathCloud, Fight},
            world::{World, block::Block, chunk::ChunkData, end::EndGen, terrain::Generator},
        };
        use std::sync::Arc;

        let mut world = World::new_remote(Arc::new(Generator::new(7)), 2);
        world.receive_chunk(glam::IVec3::new(0, 4, 0), Arc::new(ChunkData::Uniform(Block::AIR)));
        world.set_block(glam::IVec3::new(6, 146, 4), Block::WATER);
        let pos = DVec3::new(4.5, 145., 4.5);
        let mut e = Entities::new(7);
        if breath {
            let mut fight = Fight::new(&EndGen::new(7));
            fight.clouds.push(BreathCloud::new(pos, 3., 0., 200, 3.));
            e.fight = Some(fight);
        }
        let mut agent = crate::agent::Agent::new(pos);
        agent.selected = 4;
        (world, e, agent)
    }

    #[test]
    fn immune_mobs_do_not_use_up_a_poison_cloud() {
        let mut c = Cloud::new(DVec3::ZERO, Potion::from_id("poison").unwrap(), None);
        let mut ctx = context();
        ctx.players.clear();
        let mut mobs = [Mob::new(MobKind::Stray, DVec3::ZERO, 0.), Mob::new(MobKind::Spider, DVec3::ZERO, 0.)];
        for _ in 0..10 {
            c.tick(0.05, &ctx, &mut mobs, &Default::default(), &[], &mut Rng::new(4), &mut Vec::new());
        }
        assert!((c.radius - 2.995).abs() < 1e-5);
        assert!(mobs.iter().all(|m| !m.effects.has(Effect::Poison)));
    }

    /// v1.1 Track 3: a cloud doses one `getEntitiesOfClass` list in Java's
    /// section order (by section x, then z and y as packed bits, then the
    /// order each entered its section), not players before mobs: here the
    /// radius runs out after the first dose, so only the first in that
    /// order is dosed.
    #[test]
    fn a_cloud_doses_players_and_mobs_in_java_s_section_order() {
        let dosed = |mob_at: DVec3, player_at: DVec3, mob_first: bool| {
            let mut e = Entities::new(3);
            let mut ctx = context();
            ctx.players[0].pos = player_at;
            e.mobs.push(Mob::new(MobKind::Zombie, mob_at, 0.));
            e.mobs[0].uid = 1;
            if mob_first {
                let mut empty = context();
                empty.players.clear();
                e.stamp_sections(&empty, &Default::default());
            }
            e.stamp_sections(&ctx, &Default::default());
            // One dose takes the radius below 0.5.
            let mut c = Cloud::new((mob_at + player_at) / 2.0, Potion::from_id("weakness").unwrap(), None);
            c.radius = 0.9;
            c.age = 9;
            let mut ev = Vec::new();
            let mut mobs = std::mem::take(&mut e.mobs);
            c.tick(0.05, &ctx, &mut mobs, &Default::default(), &e.section_stamps, &mut Rng::new(1), &mut ev);
            let player = ev.iter().any(|e| matches!(e, EntityEvent::PlayerEffect { .. }));
            (player, mobs[0].effects.has(Effect::Weakness))
        };
        let spot = DVec3::new(16.2, 64.0, 8.2);
        // One section: whoever entered it first.
        assert_eq!(dosed(spot, spot, false), (true, false), "the player entered first");
        assert_eq!(dosed(spot, spot, true), (false, true), "the zombie entered first");
        // Two sections: the lower x column first, whoever entered first.
        assert_eq!(dosed(DVec3::new(15.9, 64.0, 8.2), DVec3::new(16.1, 64.0, 8.2), false), (false, true));
        // One column: z before y, as packed bits (a negative z after a positive one).
        assert_eq!(dosed(DVec3::new(16.2, 64.0, -0.1), DVec3::new(16.2, 64.0, 0.1), true), (true, false));
    }

    /// v1.14 Track 6: `BrewingRecipe.assemble` makes its `output` anew
    /// (26.4.1), so a bottle's name goes with the bottle; contents of its
    /// own brew by the potion they name, and not at all without one.
    #[test]
    fn brewing_makes_a_new_bottle_from_the_potion_it_reads() {
        let p = Potion::from_id("poison").unwrap();
        let s = Stack::new(Item::splash_potion(p), 1).with_name("Night mist").unwrap();
        let lingering = brew_stack(s, Item::DRAGON_BREATH).unwrap();
        assert_eq!(lingering, Stack::lingering_potion(p));
        assert_eq!(brew_stack(lingering, Item::REDSTONE).unwrap().lingering_contents(), Potion::from_id("long_poison"));
        let own = crate::agent::item_argument::parse;
        let named = own("potion[potion_contents={potion:\"poison\",custom_color:255}]").unwrap();
        assert_eq!(
            brew_stack(named, Item::REDSTONE),
            Some(Stack::new(Item::potion(Potion::from_id("long_poison").unwrap()), 1))
        );
        let bare = own("potion[potion_contents={custom_effects:[{id:\"speed\",duration:20}]}]").unwrap();
        assert_eq!(brew_stack(bare, Item::NETHER_WART), None);
        assert_eq!(brew_stack(bare, Item::GUNPOWDER), None);
    }
}
