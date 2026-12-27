//! Validate reachable provider arguments in their caller's context.
//! A provider declared on its own is checked in GENERIC and checked
//! again in the narrower context of a table or command that uses it.

use super::{
    BLOCK_ENTITY, CONTAINER, Condition, ENCHANTMENT_LEVEL, HolderSet, Kind, Member, ORIGIN, Validator, who_param,
};
use crate::loot_data::number::{Float, FloatRange, Int, IntRange, Score};
use crate::loot_data::slot::{SlotHolder, SlotSource};

impl Validator<'_> {
    fn environment(&mut self, path: &str, attribute: &str) {
        if !matches!(attribute, "minecraft:gameplay/sky_light_level" | "minecraft:gameplay/fast_lava") {
            self.require(path, ORIGIN);
        }
    }

    fn aggregate<T: Member>(&mut self, path: &str, inputs: &HolderSet<T>, check: fn(&mut Self, &str, &T)) {
        let at = format!("{path}.inputs");
        let list = self.members(&at, inputs);
        if list.is_empty() {
            self.report(&at, false, "List must contain at least 1 element(s)".into());
        }
        for (i, input) in list.iter().enumerate() {
            check(self, &format!("{at}[{i}]"), input);
        }
    }

    fn conditional<T>(&mut self, path: &str, c: &Condition, yes: &T, no: &T, check: fn(&mut Self, &str, &T)) {
        self.condition(&format!("{path}.condition"), c);
        let constant = self.constant_warning(path, c);
        self.guarded(constant != Some(false), |v| check(v, &format!("{path}.on_true"), yes));
        self.guarded(constant != Some(true), |v| check(v, &format!("{path}.on_false"), no));
    }

    fn dispatcher<T>(&mut self, path: &str, cases: &[(Condition, T)], default: &T, check: fn(&mut Self, &str, &T)) {
        for (i, (c, value)) in cases.iter().enumerate() {
            let at = format!("{path}.cases[{i}]");
            let possible = self.condition_can_pass(&at, Some(c));
            self.guarded(possible, |v| check(v, &format!("{at}.value"), value));
        }
        check(self, &format!("{path}.default"), default);
    }

    fn weighted<T>(&mut self, path: &str, values: &[(T, u32)], check: fn(&mut Self, &str, &T)) {
        for (i, (value, _)) in values.iter().enumerate() {
            check(self, &format!("{path}.distribution[{i}]"), value);
        }
    }

    pub fn int(&mut self, path: &str, value: &Int) {
        match value {
            Int::Constant(_) => {}
            Int::Reference(id) => self.reference(path, Int::REGISTRY, id, Int::lookup(self.registries, id), Self::int),
            Int::Environment(id) => self.environment(path, id),
            Int::Abs(input) | Int::Negate(input) => self.int(&format!("{path}.input"), input),
            Int::FromFloat(input) => self.float(&format!("{path}.input"), input),
            Int::Binomial(n, p) => {
                self.int(&format!("{path}.n"), n);
                self.float(&format!("{path}.p"), p);
            }
            Int::Sub(a, b) | Int::Div(a, b) | Int::Mod(a, b) | Int::FloorDiv(a, b) | Int::FloorMod(a, b) => {
                self.int(&format!("{path}.left"), a);
                self.int(&format!("{path}.right"), b);
            }
            Int::Uniform(min, max) => {
                self.int(&format!("{path}.min"), min);
                self.int(&format!("{path}.max"), max);
            }
            Int::Pow(base, exponent) => {
                self.int(&format!("{path}.base"), base);
                self.int(&format!("{path}.exponent"), exponent);
            }
            Int::Add(s) | Int::Avg(s) | Int::Max(s) | Int::Min(s) | Int::Mul(s) => self.aggregate(path, s, Self::int),
            Int::Conditional(c, yes, no) => self.conditional(path, c, yes.as_ref(), no.as_ref(), Self::int),
            Int::Dispatcher(cases, default) => self.dispatcher(path, cases, default, Self::int),
            Int::Weighted(values) => self.weighted(path, values, Self::int),
            Int::Score(target, _, fallback) => {
                if let Score::Context(who) = target {
                    self.require(&format!("{path}.target"), who_param(*who));
                }
                self.int(&format!("{path}.fallback"), fallback);
            }
            Int::Storage(_, _, fallback) => self.int(&format!("{path}.fallback"), fallback),
        }
    }

    pub fn float(&mut self, path: &str, value: &Float) {
        match value {
            Float::Constant(_) => {}
            Float::Reference(id) => {
                self.reference(path, Float::REGISTRY, id, Float::lookup(self.registries, id), Self::float)
            }
            Float::Environment(id) => self.environment(path, id),
            Float::EnchantmentLevel(_) => self.require(path, ENCHANTMENT_LEVEL),
            Float::FromInt(input) => self.int(&format!("{path}.input"), input),
            Float::Abs(input)
            | Float::Ceil(input)
            | Float::Cos(input)
            | Float::Floor(input)
            | Float::Negate(input)
            | Float::Round(input)
            | Float::Sin(input)
            | Float::Sqrt(input)
            | Float::Truncate(input) => {
                self.float(&format!("{path}.input"), input);
            }
            Float::Sub(a, b) | Float::Div(a, b) | Float::Mod(a, b) => {
                self.float(&format!("{path}.left"), a);
                self.float(&format!("{path}.right"), b);
            }
            Float::Uniform(min, max) => {
                self.float(&format!("{path}.min"), min);
                self.float(&format!("{path}.max"), max);
            }
            Float::Pow(base, exponent) => {
                self.float(&format!("{path}.base"), base);
                self.float(&format!("{path}.exponent"), exponent);
            }
            Float::Add(s) | Float::Avg(s) | Float::Length(s) | Float::Max(s) | Float::Min(s) | Float::Mul(s) => {
                self.aggregate(path, s, Self::float);
            }
            Float::Conditional(c, yes, no) => self.conditional(path, c, yes.as_ref(), no.as_ref(), Self::float),
            Float::Dispatcher(cases, default) => self.dispatcher(path, cases, default, Self::float),
            Float::Weighted(values) => self.weighted(path, values, Self::float),
            Float::Storage(_, _, fallback) => self.float(&format!("{path}.fallback"), fallback),
        }
    }

    pub fn slots(&mut self, path: &str, source: &SlotSource) {
        match source {
            SlotSource::Empty => {}
            SlotSource::Reference(id) => {
                let found = self.registries.and_then(|r| r.slot_sources.get(id));
                self.reference(path, SlotSource::REGISTRY, id, found, Self::slots);
            }
            SlotSource::Group(terms) => {
                let at = format!("{path}.terms");
                for (i, term) in self.members(&at, terms).iter().enumerate() {
                    self.slots(&format!("{at}[{i}]"), term);
                }
            }
            SlotSource::Filtered(source, _) | SlotSource::Limit(source, _) | SlotSource::Contents(source, _) => {
                self.slots(&format!("{path}.slot_source"), source);
            }
            SlotSource::Range(holder, ..) => {
                self.require(
                    path,
                    match holder {
                        SlotHolder::Container => CONTAINER,
                        SlotHolder::BlockEntity => BLOCK_ENTITY,
                        SlotHolder::Entity(who) => who_param(*who),
                    },
                );
            }
        }
    }

    fn bounds<T>(&mut self, path: &str, min: &Option<T>, max: &Option<T>, check: fn(&mut Self, &str, &T)) {
        if let Some(lo) = min {
            check(self, &format!("{path}.min"), lo);
        }
        if let Some(hi) = max {
            check(self, &format!("{path}.max"), hi);
        }
    }

    fn int_range(&mut self, path: &str, range: &IntRange) {
        match range {
            IntRange::Point(value) => self.int(path, value),
            IntRange::Bounds(lo, hi) => self.bounds(path, lo, hi, Self::int),
        }
    }

    pub(super) fn condition_values(&mut self, path: &str, condition: &Condition) {
        match condition {
            // RandomChance has no context validation. Its provider names
            // still need to bind at registry load time.
            Condition::RandomChance(chance) => self.guarded(false, |v| v.float(&format!("{path}.chance"), chance)),
            Condition::EntityScores(_, scores) => {
                for (key, range) in scores {
                    self.int_range(&format!("{path}.scores[{key}]"), range);
                }
            }
            Condition::TimeCheck { value, .. } => self.int_range(&format!("{path}.value"), value),
            Condition::IntValueCheck(value, range) => {
                self.int(&format!("{path}.value"), value);
                self.int_range(&format!("{path}.range"), range);
            }
            Condition::FloatValueCheck(value, range) => {
                self.float(&format!("{path}.value"), value);
                let at = format!("{path}.range");
                match range {
                    FloatRange::Point(value) => self.float(&at, value),
                    FloatRange::Bounds(lo, hi) => self.bounds(&at, lo, hi, Self::float),
                }
            }
            _ => {}
        }
    }

    pub(super) fn function_values(&mut self, path: &str, kind: &Kind) {
        match kind {
            Kind::SetCount(n, _) => self.int(&format!("{path}.count"), n),
            Kind::EnchantedCountIncrease(_, n, _) => self.float(&format!("{path}.count"), n),
            Kind::SetDamage(n, _) => self.float(&format!("{path}.damage"), n),
            Kind::SetAttributes(modifiers, _) => {
                for (i, modifier) in modifiers.iter().enumerate() {
                    self.float(&format!("{path}.modifiers[{i}].amount"), &modifier.amount);
                }
            }
            Kind::EnchantWithLevels(n, _) => self.int(&format!("{path}.levels"), n),
            Kind::SetOminousBottleAmplifier(n) => self.int(&format!("{path}.amplifier"), n),
            Kind::LimitCount(limit) => self.bounds(&format!("{path}.limit"), &limit.0, &limit.1, Self::int),
            Kind::SetStewEffect(effects) => {
                for (i, (_, n)) in effects.iter().enumerate() {
                    self.int(&format!("{path}.effects[{i}].duration"), n);
                }
            }
            Kind::SetEnchantments(levels, _) => {
                for (key, n) in levels {
                    self.int(&format!("{path}.enchantments[{key}]"), n);
                }
            }
            _ => {}
        }
    }
}
