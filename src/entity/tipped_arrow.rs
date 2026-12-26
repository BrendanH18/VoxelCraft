//! Potion components of tipped arrows and their pickup stacks. Potion indices
//! use Stack's existing saved component payload; old ordinary arrows stay zero.
use super::{Arrow, Entities, EntityEvent, Mob, PlayerId, Rng};
use crate::{
    inventory::Stack,
    item::Item,
    potion::Potion,
    simulation::effects::{Active, Effect},
};
use glam::DVec3;

/// Adapter transaction state for physical arrow damage and its potion effects.
/// Feed actual damage accepted by the player, then the matching event markers.
pub struct ArrowEffectGate {
    last: Option<(PlayerId, bool)>,
    allowed: bool,
}
impl Default for ArrowEffectGate {
    fn default() -> Self {
        Self { last: None, allowed: true }
    }
}
impl ArrowEffectGate {
    pub fn record_hit(&mut self, player: PlayerId, accepted: f32) {
        self.last = Some((player, accepted > 0.));
    }
    pub fn begin(&mut self, player: PlayerId) {
        self.allowed = self.last == Some((player, true));
    }
    pub fn end(&mut self) {
        self.allowed = true;
        self.last = None;
    }
    pub fn allows(&self) -> bool {
        self.allowed
    }
    /// R18: whether the last recorded hit was on `player` and hurt.
    pub fn landed_on(&self, player: PlayerId) -> bool {
        self.last == Some((player, true))
    }
}

/// v0.15 Track D: the `entity_data` of a crossbow charged with a spectral
/// arrow (a tipped bolt stores its potion + 1, an empty tipped one
/// `u32::MAX`).
pub const SPECTRAL_BOLT: u32 = u32::MAX - 1;

impl Stack {
    pub fn tipped_arrow(potion: Potion, count: u8) -> Self {
        let mut stack = Self::new(Item::TIPPED_ARROW, count);
        stack.entity_data = u32::from(potion.0) + 1;
        stack
    }
    /// Potion component on a tipped arrow or the bolt held in a charged crossbow.
    pub fn arrow_potion(self) -> Option<Potion> {
        if !matches!(self.item, Item::TIPPED_ARROW | Item::CHARGED_CROSSBOW) {
            return None;
        }
        self.entity_data.checked_sub(1).filter(|&i| i < Potion::COUNT as u32).map(|i| Potion(i as u8))
    }
}
/// `PotionContents.BASE_POTION_COLOR`, `getColor`'s colour for contents
/// with no visible effect.
const BASE_POTION_COLOUR: [u8; 3] = [0x38, 0x5D, 0xC6];
impl Arrow {
    /// v1.1 Track 3: the colour of the arrow's potion contents
    /// (`PotionContents.getColor`, which `Arrow.updateColor` takes): the
    /// amplifier-weighted mix (`getColorOptional`) of its potion's effects
    /// and its custom effect, a stray's, bogged's or parched's, which used
    /// to draw a generic purple. `None` for an arrow with no contents.
    pub fn tip_colour(&self) -> Option<[u8; 3]> {
        if let Some(own) = super::brew::colour(self.own) {
            return Some(own);
        }
        if self.potion.is_none() && self.custom_effect.is_none() {
            return None;
        }
        let Some((effect, amplifier, _)) = self.custom_effect else {
            return self.potion.map(Potion::colour);
        };
        let (mut sum, mut weight) = ([0u32; 3], 0u32);
        let effects = self.potion.into_iter().flat_map(|p| p.effects()).chain([(effect, amplifier, 0)]);
        for (effect, amplifier, _) in effects {
            let w = u32::from(amplifier) + 1;
            weight += w;
            for (s, c) in sum.iter_mut().zip(effect.colour()) {
                *s += u32::from(c) * w;
            }
        }
        Some(if weight == 0 { BASE_POTION_COLOUR } else { sum.map(|c| (c / weight) as u8) })
    }
    /// v1.14 Track 19: whether it flies as `arrow_tipped`
    /// (`TippableArrowRenderer`: `getColor() > 0`). Java 26.4.1 works a
    /// potion's colour out as an opaque ARGB number, which is negative, so
    /// a brewed tipped arrow flies as a plain one; only a `custom_color`
    /// given as plain RGB shows the tipped picture.
    pub fn looks_tipped(&self) -> bool {
        let own = self.own.and_then(|s| s.own()).filter(|o| !o.removes("potion_contents"));
        own.and_then(|o| o.potion.as_ref()).and_then(|p| p.custom_color).is_some_and(|c| c > 0)
    }

    /// What a LAN guest is sent of an arrow in flight or stuck.
    pub fn replica(&self) -> serde_json::Value {
        // v1.14 Track 19: a fourth number where the colour isn't a plain
        // RGB one ([`Arrow::looks_tipped`]).
        let colour = super::brew::for_guests(self.own).map(|[r, g, b]| {
            let rgb = [r, g, b].to_vec();
            if self.looks_tipped() { rgb } else { [rgb, vec![255]].concat() }
        });
        let mut v = serde_json::json!({
            "pos": self.pos.to_array(),
            "previous": self.previous_pos.to_array(),
            "dir": self.dir.to_array(),
            "player": self.from_player,
            "critical": self.critical,
            "tipped": self.tipped,
            // v1.14 Track 8: for its gold head and its trail.
            "spectral": self.spectral,
            "potion": self.potion.map(|p| p.0),
            "effect": self.custom_effect.map(|(e, amp, ticks)| serde_json::json!([e.id(), amp, ticks])),
            "colour": colour,
            "fire": self.burning(),
        });
        self.map_data.write_look(self.uuid, &mut v);
        // v1.14 Track 19: the ticks one in a block still shivers.
        if self.is_stuck() {
            v["stuck"] = (self.shake.ceil() as u8).into();
        } else if self.previous_dir != glam::Vec3::ZERO {
            // And which way one in flight pointed a tick ago.
            v["turned"] = self.previous_dir.to_array().to_vec().into();
        }
        v
    }
    /// A guest's copy of it, `point` reading a position within the world.
    pub fn from_replica(v: &serde_json::Value, point: fn(&serde_json::Value) -> Option<DVec3>) -> Option<Self> {
        let (pos, dir) = (point(&v["pos"])?, point(&v["dir"])?);
        let mut arrow = Self::shot(pos - dir * 0.3, dir, 0.0, false);
        arrow.map_data = super::flags::MapData::read(v);
        arrow.uuid = super::holder::saved(v);
        arrow.pos = pos;
        arrow.previous_pos = point(&v["previous"]).unwrap_or(pos);
        arrow.from_player = v["player"] == true;
        arrow.critical = v["critical"] == true;
        arrow.tipped = v["tipped"] == true;
        arrow.spectral = v["spectral"] == true;
        arrow.set_burning(v["fire"] == true);
        arrow.potion = v["potion"].as_u64().filter(|i| *i < Potion::COUNT as u64).map(|i| Potion(i as u8));
        // v1.1 Track 3: a mob's custom effect, for its colour (the
        // snapshot's JSON gains a key that older builds ignore).
        arrow.custom_effect = Self::replica_effect(&v["effect"]);
        // v1.14 Track 6: the colour of contents of its own.
        arrow.own = super::brew::from_host(&v["colour"]);
        if let Some(shake) = v["stuck"].as_u64() {
            arrow.set_stuck(shake.min(255) as u8);
        }
        arrow.previous_dir = point(&v["turned"]).unwrap_or_default().as_vec3().normalize_or_zero();
        Some(arrow)
    }
    /// v1.14 Track 6: becomes the arrow `stack` is: its potion, a spectral
    /// arrow's glow and its own components. Anything but an arrow, as a
    /// crossbow loaded by a command may hold, flies as a plain one
    /// (`ProjectileWeaponItem.createProjectile`) and is picked up as itself.
    pub fn fill(&mut self, stack: &Stack) {
        // The shot can already forbid pickup (Creative or Infinity).
        // Apply the ammunition's restriction before with_own strips it.
        if stack.own().is_some_and(|o| o.intangible) {
            self.pickup = false;
        }
        self.potion = stack.arrow_potion().filter(|_| stack.item == Item::TIPPED_ARROW);
        self.tipped = stack.item == Item::TIPPED_ARROW;
        self.spectral = stack.item == Item::SPECTRAL_ARROW;
        self.with_own(stack);
        if !matches!(stack.item, Item::ARROW | Item::TIPPED_ARROW | Item::SPECTRAL_ARROW) {
            self.own = Some(Stack { count: 1, ..*stack });
        }
    }
    /// Takes on what `stack`, the arrow it was, says of itself. Multishot's
    /// copies are only told apart until they leave the crossbow.
    pub fn with_own(&mut self, stack: &Stack) {
        let stack = stack.without_own("intangible_projectile");
        self.own = stack.own().map(|_| Stack { count: 1, ..stack });
    }
    /// Whether it carries potion contents to give (or to lose in the ground).
    pub fn is_filled(&self) -> bool {
        self.potion.is_some()
            || self.custom_effect.is_some()
            || self.own.is_some_and(|s| super::brew::own(&s).is_some())
    }
    pub fn pickup_stack(&self) -> Stack {
        if let Some(own) = self.own {
            return own;
        }
        if self.spectral {
            return Stack::new(Item::SPECTRAL_ARROW, 1);
        }
        self.potion.map_or_else(
            || Stack::new(if self.tipped { Item::TIPPED_ARROW } else { Item::ARROW }, 1),
            |p| Stack::tipped_arrow(p, 1),
        )
    }

    /// Commands can replace an arrow's pickup stack without changing
    /// whether the entity is a spectral arrow.
    pub(crate) fn replace_pickup(&mut self, stack: Option<Stack>) {
        let spectral = self.spectral;
        let base = if spectral { Item::SPECTRAL_ARROW } else { Item::ARROW };
        let stack = stack.map_or_else(|| Stack::new(base, 1), |s| Stack { count: 1, ..s });
        self.fill(&stack);
        if spectral != self.spectral {
            self.own = Some(stack);
            self.spectral = spectral;
        }
    }
    fn effects(&self) -> impl Iterator<Item = Active> + '_ {
        // `potion_duration_scale`, an eighth for a tipped arrow.
        let scale = super::brew::scale(self.own, 0.125);
        let other = |(effect, amplifier, ticks)| Active::new(effect, amplifier, ticks);
        super::brew::effects(self.own, self.potion)
            .map(move |a| a.scaled(scale))
            .chain(self.custom_effect.map(other))
            // v0.15 Track D: `SpectralArrow.doPostHurtEffects`.
            .chain(self.spectral.then(|| Active::new(Effect::Glowing, 0, self.spectral_duration)))
    }
    pub(super) fn effects_on_player(&self, player: PlayerId, events: &mut Vec<EntityEvent>) {
        for active in self.effects() {
            let Active { effect, amplifier, .. } = active;
            if effect.is_instant() {
                let base = if effect == Effect::InstantDamage { 6.0 } else { -4.0 };
                // v1.0 gap Track 8g: `addEffect`, whose tick hurts with `magic`
                // (the shooter takes the kill credit from the arrow's hit).
                events.push(EntityEvent::PlayerMagic {
                    player,
                    amount: base * (1u32 << amplifier.min(20)) as f32,
                    cause: crate::simulation::damage::Cause::MAGIC,
                });
            } else {
                events.push(EntityEvent::potion_effect(player, active));
            }
        }
    }
    pub(super) fn effects_on_mob(&self, mob: &mut Mob, rng: &mut Rng) {
        for active in self.effects() {
            let Active { effect, amplifier, ticks, .. } = active;
            let undead = mob.kind.inverted_healing();
            if !mob.kind.accepts_potion_effect(effect) {
                continue;
            }
            if !effect.is_instant() {
                mob.effects.add_instance(active);
                if effect == Effect::Weakness {
                    mob.weakness_left = mob.weakness_left.max(ticks as f32 / 20.0);
                }
                continue;
            }
            let harms = (effect == Effect::InstantDamage) != undead;
            let base = if harms { 6.0 } else { 4.0 };
            let amount = base * (1u32 << amplifier.min(20)) as f32;
            if harms {
                let amount = if mob.kind == super::MobKind::Witch { amount * 0.15 } else { amount };
                mob.expect_hit("magic", None);
                // Magic bypasses wolf armor (`BYPASSES_WOLF_ARMOR`).
                mob.damage_bypassing_wolf_armor(amount, None, rng);
            } else {
                mob.health = (mob.health + amount).min(mob.max_health());
            }
        }
    }
}
impl Entities {
    /// Shared host, controller and CLI pickup retaining potion components.
    pub fn collect_arrow_stacks(&mut self, feet: DVec3) -> Vec<Stack> {
        self.collect_arrows_by(feet, false, |_, _| true)
    }

    /// [`Entities::collect_arrow_stacks`], leaving those `take` refuses.
    pub(super) fn collect_arrows_by(
        &mut self,
        feet: DVec3,
        creative: bool,
        mut take: impl FnMut(&Arrow, Stack) -> bool,
    ) -> Vec<Stack> {
        let mut stacks: Vec<Stack> = Vec::new();
        self.arrows.retain(|a| {
            let near = (a.pos - (feet + DVec3::Y * 0.9)).abs().cmple(DVec3::new(1.3, 1.5, 1.3)).all();
            if a.creative_only && near && a.is_stuck() && a.shake <= 0. {
                // CREATIVE_ONLY removes it on contact without granting a stack.
                return !creative;
            }
            if !a.takeable() || !near {
                return true;
            }
            let stack = a.pickup_stack();
            if !take(a, stack) {
                return true;
            }
            if let Some(s) = stacks.iter_mut().find(|s| s.stacks_with(&stack) && s.count < s.max()) {
                s.count += 1;
            } else {
                stacks.push(stack);
            }
            false
        });
        stacks
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entity::projectile_tick::ProjectileTick;
    use crate::{
        entity::{Ctx, MobKind, Target},
        physics::test_util::Grid,
    };
    fn ctx() -> Ctx {
        Ctx {
            players: vec![Target::new(PlayerId::HOST, DVec3::new(3., 10., 0.5), true)],
            spawning: false,
            daylight: 0.,
            raining: false,
            dimension: crate::world::terrain::Dimension::Overworld,
            spawn_light: crate::simulation::lighting::SpawnLight::NIGHT,
        }
    }
    /// v1.14 Track 8: a guest's copy of a spectral, critical or tipped arrow
    /// keeps what its trail comes from; one without a place is dropped.
    #[test]
    fn a_guests_arrow_keeps_what_its_trail_comes_from() {
        let point = |v: &serde_json::Value| {
            let at: Vec<f64> = v.as_array()?.iter().filter_map(serde_json::Value::as_f64).collect();
            <[f64; 3]>::try_from(at).ok().map(DVec3::from_array)
        };
        let mut arrow = Arrow::shot(DVec3::new(1.0, 2.0, 3.0), DVec3::X, 1., true);
        arrow.previous_pos = arrow.pos - DVec3::X;
        (arrow.spectral, arrow.critical) = (true, true);
        let copy = Arrow::from_replica(&arrow.replica(), point).unwrap();
        assert!(copy.spectral && copy.critical && copy.from_player);
        assert_eq!((copy.pos, copy.previous_pos), (arrow.pos, arrow.previous_pos));
        assert_eq!(copy.pickup_stack().item, Item::SPECTRAL_ARROW);
        (arrow.spectral, arrow.potion) = (false, Potion::from_id("harming"));
        let copy = Arrow::from_replica(&arrow.replica(), point).unwrap();
        assert!(!copy.spectral);
        assert_eq!((copy.potion, copy.tip_colour()), (arrow.potion, arrow.tip_colour()));
        assert!(Arrow::from_replica(&serde_json::json!({"dir": [1.0, 0.0, 0.0]}), point).is_none());
    }
    #[test]
    fn harming_arrows_bypass_wolf_armor() {
        let mut wolf = Mob::new(MobKind::Wolf, DVec3::ZERO, 0.);
        wolf.wolf_armor.as_mut().unwrap().armor = Some(Stack::new(Item::WOLF_ARMOR, 1));
        let full = wolf.health;
        let mut arrow = Arrow::shot(DVec3::ZERO, DVec3::X, 1., true);
        arrow.potion = Potion::from_id("harming");
        arrow.effects_on_mob(&mut wolf, &mut Rng::new(1));
        // `BYPASSES_WOLF_ARMOR` includes magic: the wolf takes it, not the armor.
        assert_eq!(wolf.health, full - 6.);
        assert_eq!(wolf.wolf_armor.as_ref().unwrap().armor.unwrap().damage, 0);
    }
    #[test]
    fn player_arrows_anger_the_bee_they_hit() {
        let world = Grid::flat(10);
        let mut e = Entities::new(5);
        e.spawn(MobKind::Bee, DVec3::new(2.5, 10.0, 0.5));
        e.shoot_enchanted_for(DVec3::new(0.5, 10.5, 0.5), DVec3::X, 0.5, false, Default::default(), PlayerId::HOST);
        for _ in 0..20 {
            e.update(0.05, &world, &ctx());
        }
        let bee = &e.mobs[0];
        assert!(bee.health < bee.max_health() && bee.alive(), "the arrow must hit without killing");
        assert!(bee.bee.is_some_and(|s| s.anger > 0), "BeeHurtByOtherGoal targets the shooter");
    }
    #[test]
    fn trap_protection_refuses_the_arrow_and_its_payload() {
        for protected in [true, false] {
            let world = Grid::flat(10);
            let mut e = Entities::new(5);
            e.spawn(MobKind::SkeletonHorse, DVec3::new(2.5, 10.0, 0.5));
            e.mobs[0].undead_mount.protection = if protected { 3. } else { 0. };
            let flame = crate::enchant::Enchants::NONE.with(crate::enchant::Enchantment::Flame, 1);
            e.shoot_enchanted_for(DVec3::new(0.5, 10.5, 0.5), DVec3::X, 0.5, false, flame, PlayerId::HOST);
            e.arrows.last_mut().unwrap().potion = Potion::from_id("slowness");
            for _ in 0..20 {
                e.update(0.05, &world, &ctx());
            }
            let horse = &e.mobs[0];
            assert_eq!(horse.health < horse.max_health(), !protected);
            assert_eq!(horse.effects.has(Effect::Slowness), !protected, "no potion on a refused hit");
            assert_eq!(horse.burning, !protected, "Flame is undone on a refused hit");
        }
    }
    #[test]
    fn potion_components_round_trip_without_merging_different_potions() {
        for p in Potion::all() {
            let s = Stack::tipped_arrow(p, 8);
            let text = crate::inventory::stack_to_string(Some(s));
            assert_eq!(crate::inventory::stack_from_str(&text), Some(Some(s)));
            assert_eq!(s.arrow_potion(), Some(p));
        }
        assert!(!Stack::tipped_arrow(Potion(11), 1).stacks_with(&Stack::tipped_arrow(Potion(20), 1)));
    }
    #[test]
    fn mob_custom_effects_and_loot_potion_arrows_have_distinct_durations() {
        for (kind, potion, ticks) in [(MobKind::Stray, "slowness", 600), (MobKind::Bogged, "poison", 100)] {
            let mut arrow = Arrow::aimed(DVec3::new(0., 11., 0.5), DVec3::new(3., 11., 0.5), "test", &mut Rng::new(8));
            arrow.custom_effect = kind.arrow_effect();
            assert!(!arrow.pickup);
            let mut events = Vec::new();
            for _ in 0..40 {
                if !arrow.update(
                    &mut ProjectileTick::at(
                        &Grid::flat(10),
                        &ctx(),
                        &mut [],
                        &Default::default(),
                        &mut Rng::new(1),
                        &mut events,
                    ),
                    &[],
                    None,
                ) {
                    break;
                }
            }
            assert!(
                events.iter().any(|e| matches!(e, EntityEvent::PlayerEffect { ticks:t, .. } if *t==ticks)),
                "{events:?}"
            );
            let p = Potion::from_id(potion).unwrap();
            let mut player_arrow = Arrow::shot(DVec3::ZERO, DVec3::X, 1., true);
            player_arrow.potion = Some(p);
            assert_eq!(player_arrow.effects().next().unwrap().ticks, p.effects().next().unwrap().2 / 8);
        }
    }
    /// v1.1 Track 3: a mob's custom-effect arrow takes its effect's colour
    /// (`PotionContents.getColor`), mixed by amplifier with a potion's, and
    /// the replicated `[id, amplifier, ticks]` reads back.
    #[test]
    fn custom_effect_arrows_take_java_s_contents_colour() {
        use crate::simulation::effects::Effect;
        let mut a = Arrow::shot(DVec3::ZERO, DVec3::X, 1., true);
        assert_eq!(a.tip_colour(), None, "a plain arrow");
        a.custom_effect = MobKind::Stray.arrow_effect();
        assert_eq!(a.tip_colour(), Some(Effect::Slowness.colour()));
        a.custom_effect = Some((Effect::Poison, 1, 100));
        let p = Potion::from_id("swiftness").unwrap();
        a.potion = Some(p);
        let (speed, poison) = (Effect::Speed.colour(), Effect::Poison.colour());
        let mixed: [u8; 3] = std::array::from_fn(|i| ((u32::from(speed[i]) + 2 * u32::from(poison[i])) / 3) as u8);
        assert_eq!(a.tip_colour(), Some(mixed), "Speed I weighs 1, Poison II 2");
        a.custom_effect = None;
        assert_eq!(a.tip_colour(), Some(p.colour()));
        let sent = serde_json::json!([Effect::Weakness.id(), 0, 160]);
        assert_eq!(Arrow::replica_effect(&sent), Some((Effect::Weakness, 0, 160)));
        assert_eq!(Arrow::replica_effect(&serde_json::Value::Null), None);
    }
    #[test]
    fn embedded_tipped_arrows_keep_their_payload_on_pickup() {
        let world = Grid::flat(10);
        let p = Potion::from_id("poison").unwrap();
        let mut a = Arrow::shot(DVec3::new(0.5, 12., 0.5), DVec3::NEG_Y, 1., true);
        a.potion = Some(p);
        a.tipped = true;
        for _ in 0..30 {
            if a.is_stuck() {
                break;
            }
            a.update(
                &mut ProjectileTick::at(
                    &world,
                    &ctx(),
                    &mut [],
                    &Default::default(),
                    &mut Rng::new(9),
                    &mut Vec::new(),
                ),
                &[],
                None,
            );
        }
        assert!(a.is_stuck() && !a.takeable(), "nobody takes one that still shivers");
        a.shake = 0.0;
        let mut e = Entities::new(7);
        let mut unpickupable = Arrow::aimed(a.pos, a.pos + DVec3::X, "mob", &mut Rng::new(8));
        unpickupable.custom_effect = MobKind::Bogged.arrow_effect();
        e.arrows.push(a);
        e.arrows.push(unpickupable);
        let stacks = e.collect_arrow_stacks(DVec3::new(0.5, 10., 0.5));
        assert_eq!(stacks, vec![Stack::tipped_arrow(p, 1)]);
        assert_eq!(e.arrows.len(), 1);
    }

    #[test]
    fn poison_immunity_and_inverted_instant_effects_apply_to_undead() {
        let mut a = Arrow::shot(DVec3::ZERO, DVec3::X, 1., true);
        let mut m = Mob::new(MobKind::Stray, DVec3::ZERO, 0.);
        a.potion = Potion::from_id("poison");
        a.effects_on_mob(&mut m, &mut Rng::new(1));
        assert!(!m.effects.has(Effect::Poison));
        m.health = 10.;
        a.potion = Potion::from_id("harming");
        a.effects_on_mob(&mut m, &mut Rng::new(1));
        assert_eq!(m.health, 14.);
        m.health = 10.;
        a.potion = Potion::from_id("healing");
        a.effects_on_mob(&mut m, &mut Rng::new(1));
        assert_eq!(m.health, 4.);
    }
    #[test]
    fn a_shield_blocks_the_tipped_effect_with_the_arrow() {
        for shield in [false, true] {
            let mut victim = crate::agent::Agent::new(DVec3::ZERO);
            victim.session.id = PlayerId(7);
            if shield {
                victim.session.inventory.offhand = Some(Stack::new(Item::SHIELD, 1));
                assert!(victim.session.start_blocking(0));
                for _ in 0..5 {
                    victim.session.tick_blocking(0, true);
                }
            }
            let mut arrow = Arrow::aimed(
                DVec3::new(3., 1.2, 0.),
                DVec3::new(0., 1.2, 0.),
                crate::simulation::damage::Cause::BOGGED_ARROW,
                &mut Rng::new(9),
            );
            arrow.custom_effect = MobKind::Bogged.arrow_effect();
            let mut c = ctx();
            c.players = vec![Target::new(PlayerId(7), DVec3::ZERO, true)];
            let mut events = Vec::new();
            for _ in 0..40 {
                if !arrow.update(
                    &mut ProjectileTick::at(
                        &Grid::flat(0),
                        &c,
                        &mut [],
                        &Default::default(),
                        &mut Rng::new(7),
                        &mut events,
                    ),
                    &[],
                    None,
                ) {
                    break;
                }
            }
            let mut gate = ArrowEffectGate::default();
            let mut entities = Entities::new(1);
            for event in events {
                match event {
                    EntityEvent::PlayerHit { player, damage, java: Some(hit), cause, .. } => {
                        gate.record_hit(player, victim.hurt_knocked(damage, cause, &hit, &mut entities))
                    }
                    EntityEvent::ArrowEffectsStart { player } => gate.begin(player),
                    EntityEvent::ArrowEffectsEnd => gate.end(),
                    EntityEvent::PlayerEffect { effect, amplifier, ticks, .. } if gate.allows() => {
                        victim.session.vitals.apply_effect(effect, amplifier, ticks);
                    }
                    _ => {}
                }
            }
            assert_eq!(victim.session.vitals.effects.has(Effect::Poison), !shield);
            if shield {
                assert_eq!(victim.session.vitals.health, 20.);
                assert!(victim.session.inventory.offhand.unwrap().damage > 0);
            } else {
                assert!(victim.session.vitals.health < 20.);
            }
        }
    }
}
