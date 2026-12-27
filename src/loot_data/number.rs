//! `ContextIntProvider`s and `ContextFloatProvider`s (Java 26.3's number
//! providers), `LevelBasedValue`, `IntRange`/`IntLimit` and `MinMaxBounds`.
//!
//! An int provider's arithmetic is exact: an overflow, a division by zero or
//! `0^0` makes `getInt` give 0, as Java's `ArithmeticException` does. A float
//! provider's non-finite result reads as 0.

mod builtin;

use serde_json::Value;

use super::condition::Input;
use super::{Condition, Ctx, HolderSet, Who, field, full_id, string};

thread_local! {
    static DEPTH: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

/// Bound unchecked contexts too. Validated worlds reject cycles before play.
const MOST_REFERENCES: u32 = 64;

/// Whether another reference may be followed.
fn may_follow() -> bool {
    DEPTH.with(|d| d.get()) < MOST_REFERENCES
}

struct Depth;

impl Depth {
    fn enter() -> Self {
        DEPTH.with(|d| d.set(d.get() + 1));
        Depth
    }
}

impl Drop for Depth {
    fn drop(&mut self) {
        DEPTH.with(|d| d.set(d.get() - 1));
    }
}

/// `ArithmeticException`.
#[derive(Debug)]
pub struct Overflow;
type IntResult = Result<i32, Overflow>;

#[derive(Clone, Debug, PartialEq)]
pub enum Int {
    Constant(i32),
    /// A registry reference (`context_int_provider`), resolved through the
    /// context's data pack registries (v1.8 Track 6).
    Reference(String),
    Abs(Box<Int>),
    Avg(HolderSet<Int>),
    Binomial(Box<Int>, Box<Float>),
    Conditional(Box<Condition>, Box<Int>, Box<Int>),
    Sub(Box<Int>, Box<Int>),
    FromFloat(Box<Float>),
    Max(HolderSet<Int>),
    Min(HolderSet<Int>),
    FloorMod(Box<Int>, Box<Int>),
    FloorDiv(Box<Int>, Box<Int>),
    Mod(Box<Int>, Box<Int>),
    Div(Box<Int>, Box<Int>),
    Negate(Box<Int>),
    Dispatcher(Vec<(Condition, Int)>, Box<Int>),
    Pow(Box<Int>, Box<Int>),
    Mul(HolderSet<Int>),
    Add(HolderSet<Int>),
    Score(Score, String, Box<Int>),
    Storage(String, String, Box<Int>),
    Uniform(Box<Int>, Box<Int>),
    Weighted(Vec<(Int, u32)>),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Float {
    Constant(f32),
    Reference(String),
    Abs(Box<Float>),
    Avg(HolderSet<Float>),
    Ceil(Box<Float>),
    Conditional(Box<Condition>, Box<Float>, Box<Float>),
    Cos(Box<Float>),
    Sub(Box<Float>, Box<Float>),
    EnchantmentLevel(Level),
    Floor(Box<Float>),
    FromInt(Box<Int>),
    Length(HolderSet<Float>),
    Max(HolderSet<Float>),
    Min(HolderSet<Float>),
    Mod(Box<Float>, Box<Float>),
    Negate(Box<Float>),
    Dispatcher(Vec<(Condition, Float)>, Box<Float>),
    Pow(Box<Float>, Box<Float>),
    Mul(HolderSet<Float>),
    Div(Box<Float>, Box<Float>),
    Round(Box<Float>),
    Sin(Box<Float>),
    Sqrt(Box<Float>),
    Storage(String, String, Box<Float>),
    Add(HolderSet<Float>),
    Truncate(Box<Float>),
    Uniform(Box<Float>, Box<Float>),
    Weighted(Vec<(Float, u32)>),
    Environment(super::environment::Number),
}

/// `ScoreboardNameProvider`: a fixed name or a context entity.
#[derive(Clone, Debug, PartialEq)]
pub enum Score {
    Fixed(String),
    Context(Who),
}

impl Score {
    pub fn parse(v: &Value) -> Result<Self, String> {
        if v.is_string() {
            return Who::parse(v).map(Score::Context);
        }
        match kind(v)? {
            "fixed" => Ok(Score::Fixed(string(v, "name")?.to_string())),
            "context" => Who::parse(field(v, "target")?).map(Score::Context),
            k => Err(format!("Unknown score provider type: {k}")),
        }
    }

    pub fn holder(&self, ctx: &Ctx) -> Option<String> {
        match self {
            Score::Fixed(name) => Some(name.clone()),
            Score::Context(who) => ctx.entity(*who).and_then(|e| e.holder.clone()),
        }
    }
}

/// A typed object's `type`, without the default namespace.
pub(crate) fn kind(v: &Value) -> Result<&str, String> {
    let t = string(v, "type")?;
    Ok(t.strip_prefix("minecraft:").unwrap_or(t))
}

fn list<T>(v: &Value, key: &str, parse: impl Fn(&Value) -> Result<T, String>) -> Result<Vec<T>, String> {
    field(v, key)?.as_array().ok_or_else(|| format!("Not a list: {}", v[key]))?.iter().map(parse).collect()
}

fn boxed<T>(v: &Value, key: &str, parse: impl Fn(&Value) -> Result<T, String>) -> Result<Box<T>, String> {
    parse(field(v, key)?).map(Box::new)
}

fn weighted<T>(v: &Value, parse: impl Fn(&Value) -> Result<T, String>) -> Result<Vec<(T, u32)>, String> {
    let entries = list(v, "distribution", |e| {
        let w = field(e, "weight")?.as_u64().filter(|&w| w <= i32::MAX as u64).ok_or("Invalid weight")?;
        Ok((parse(field(e, "data")?)?, w as u32))
    })?;
    // WeightedList.nonEmptyCodec uses the total, not the entry count.
    // WeightedRandom rejects a sum that cannot be drawn as one Java int.
    let total = entries.iter().map(|e| e.1 as u64).sum::<u64>();
    if !(1..=i32::MAX as u64).contains(&total) {
        return Err(format!("Invalid total distribution weight: {total}"));
    }
    Ok(entries)
}

impl Input {
    fn cases<T>(self, v: &Value, parse: impl Fn(&Value) -> Result<T, String>) -> Result<Vec<(Condition, T)>, String> {
        list(v, "cases", |c| Ok((self.condition(field(c, "condition")?)?, parse(field(c, "value")?)?)))
    }
}

/// Picks from a weighted list as `WeightedList.getRandomOrThrow`.
fn pick<'a, T>(ctx: &mut Ctx, list: &'a [(T, u32)]) -> Option<&'a T> {
    let total: u64 = list.iter().map(|e| e.1 as u64).sum();
    if total == 0 {
        return None;
    }
    let mut roll = ctx.rng.bounded(total.min(i32::MAX as u64) as u32);
    for (t, w) in list {
        if roll < *w {
            return Some(t);
        }
        roll -= w;
    }
    None
}

fn checked(v: i64) -> IntResult {
    i32::try_from(v).map_err(|_| Overflow)
}

impl Input {
    pub(crate) fn int(self, v: &Value) -> Result<Int, String> {
        match v {
            Value::Number(n) => {
                // `Codec.INT` reads any number as `Number.intValue()`.
                return Ok(Int::Constant(match n.as_i64() {
                    Some(i) => i as i32,
                    None => n.as_f64().unwrap_or(0.0) as i32,
                }));
            }
            Value::String(s) => return Ok(Int::Reference(full_id(s))),
            _ => {}
        }
        let p = |v: &Value| self.int(v);
        Ok(match kind(v)? {
            "constant" => Int::Constant(p(field(v, "value")?).and_then(|c| match c {
                Int::Constant(c) => Ok(c),
                _ => Err("Not an int".to_string()),
            })?),
            "abs" => Int::Abs(boxed(v, "input", p)?),
            "avg" => Int::Avg(HolderSet::parse(field(v, "inputs")?, p)?),
            "binomial" => Int::Binomial(boxed(v, "n", p)?, boxed(v, "p", |v| self.float(v))?),
            "conditional" => Int::Conditional(
                boxed(v, "condition", |v| self.condition(v))?,
                boxed(v, "on_true", p)?,
                Box::new(v.get("on_false").map(p).transpose()?.unwrap_or(Int::Constant(0))),
            ),
            "sub" => Int::Sub(boxed(v, "left", p)?, boxed(v, "right", p)?),
            "from_float" => Int::FromFloat(boxed(v, "input", |v| self.float(v))?),
            "max" => Int::Max(HolderSet::parse(field(v, "inputs")?, p)?),
            "min" => Int::Min(HolderSet::parse(field(v, "inputs")?, p)?),
            "floor_mod" => Int::FloorMod(boxed(v, "left", p)?, boxed(v, "right", p)?),
            "floor_div" => Int::FloorDiv(boxed(v, "left", p)?, boxed(v, "right", p)?),
            "mod" => Int::Mod(boxed(v, "left", p)?, boxed(v, "right", p)?),
            "div" => Int::Div(boxed(v, "left", p)?, boxed(v, "right", p)?),
            "negate" => Int::Negate(boxed(v, "input", p)?),
            "number_dispatcher" => Int::Dispatcher(
                self.cases(v, p)?,
                Box::new(v.get("default").map(p).transpose()?.unwrap_or(Int::Constant(0))),
            ),
            "pow" => Int::Pow(boxed(v, "base", p)?, boxed(v, "exponent", p)?),
            "mul" => Int::Mul(HolderSet::parse(field(v, "inputs")?, p)?),
            "add" => Int::Add(HolderSet::parse(field(v, "inputs")?, p)?),
            "score" => Int::Score(
                Score::parse(field(v, "target")?)?,
                string(v, "score")?.to_string(),
                Box::new(v.get("fallback").map(p).transpose()?.unwrap_or(Int::Constant(0))),
            ),
            "storage" => Int::Storage(
                full_id(string(v, "storage")?),
                string(v, "path")?.to_string(),
                Box::new(v.get("fallback").map(p).transpose()?.unwrap_or(Int::Constant(0))),
            ),
            "uniform" => Int::Uniform(boxed(v, "min", p)?, boxed(v, "max", p)?),
            "weighted_list" => Int::Weighted(weighted(v, p)?),
            // None of 26.4.1's registered attributes have an integer codec.
            "environment_attribute" => {
                return Err(format!("{} cannot be converted to an integer", string(v, "attribute")?));
            }
            k => return Err(format!("Unknown int provider type: {k}")),
        })
    }
}

impl Int {
    pub fn parse(v: &Value) -> Result<Self, String> {
        Input::Json.int(v)
    }

    /// `getInt`: an arithmetic failure gives 0.
    pub fn get(&self, ctx: &mut Ctx) -> i32 {
        self.unsafe_get(ctx).unwrap_or(0)
    }

    /// v1.8 Track 6: `getIntUnsafe`, for `/compute`.
    pub fn get_unsafe(&self, ctx: &mut Ctx) -> Result<i32, Overflow> {
        self.unsafe_get(ctx)
    }

    pub fn constant(&self) -> Option<i32> {
        match self {
            Int::Constant(c) => Some(*c),
            _ => None,
        }
    }

    fn unsafe_get(&self, ctx: &mut Ctx) -> IntResult {
        Ok(match self {
            Int::Constant(c) => *c,
            // v1.8 Track 6: a data pack's `context_int_provider`.
            Int::Reference(id) => match Self::lookup(ctx.registries, id) {
                Some(p) if may_follow() => {
                    if !ctx.spend(1) {
                        return Err(Overflow);
                    }
                    let _depth = Depth::enter();
                    p.unsafe_get(ctx)?
                }
                _ => 0,
            },
            Int::Abs(i) => i.unsafe_get(ctx)?.checked_abs().ok_or(Overflow)?,
            Int::Avg(inputs) => {
                let inputs = inputs.resolve(ctx.registries).ok_or(Overflow)?;
                let mut sum = 0i64;
                for i in inputs {
                    sum += i.unsafe_get(ctx)? as i64;
                }
                if inputs.is_empty() {
                    return Err(Overflow);
                }
                checked(sum / inputs.len() as i64)?
            }
            Int::Binomial(n, p) => {
                let n = n.unsafe_get(ctx)?;
                let p = p.get_or_throw(ctx)?;
                if !ctx.spend(n.max(0) as usize) {
                    return Err(Overflow);
                }
                let mut result = 0;
                for _ in 0..n {
                    if ctx.rng.float() < p {
                        result += 1;
                    }
                }
                result
            }
            Int::Conditional(c, t, f) => {
                if c.test(ctx) {
                    t.unsafe_get(ctx)?
                } else {
                    f.unsafe_get(ctx)?
                }
            }
            Int::Sub(a, b) => a.unsafe_get(ctx)?.checked_sub(b.unsafe_get(ctx)?).ok_or(Overflow)?,
            Int::FromFloat(f) => {
                let v = f.unsafe_get(ctx);
                if !v.is_finite() {
                    return Err(Overflow);
                }
                checked(v as i64)?
            }
            Int::Max(inputs) => {
                let inputs = inputs.resolve(ctx.registries).ok_or(Overflow)?;
                let mut v = i32::MIN;
                for i in inputs {
                    v = v.max(i.unsafe_get(ctx)?);
                }
                v
            }
            Int::Min(inputs) => {
                let inputs = inputs.resolve(ctx.registries).ok_or(Overflow)?;
                let mut v = i32::MAX;
                for i in inputs {
                    v = v.min(i.unsafe_get(ctx)?);
                }
                v
            }
            Int::FloorMod(a, b) => {
                let (a, b) = (a.unsafe_get(ctx)?, b.unsafe_get(ctx)?);
                if b == 0 {
                    return Err(Overflow);
                }
                let m = a.wrapping_rem(b);
                if m != 0 && ((m ^ b) < 0) { m + b } else { m }
            }
            Int::FloorDiv(a, b) => {
                let (a, b) = (a.unsafe_get(ctx)?, b.unsafe_get(ctx)?);
                if b == 0 || (a == i32::MIN && b == -1) {
                    return Err(Overflow);
                }
                let q = a / b;
                if (a % b != 0) && ((a ^ b) < 0) { q - 1 } else { q }
            }
            Int::Mod(a, b) => {
                let (a, b) = (a.unsafe_get(ctx)?, b.unsafe_get(ctx)?);
                if b == 0 {
                    return Err(Overflow);
                }
                a.wrapping_rem(b)
            }
            Int::Div(a, b) => {
                let (a, b) = (a.unsafe_get(ctx)?, b.unsafe_get(ctx)?);
                if b == 0 {
                    return Err(Overflow);
                }
                a.wrapping_div(b)
            }
            Int::Negate(i) => i.unsafe_get(ctx)?.checked_neg().ok_or(Overflow)?,
            Int::Dispatcher(cases, default) => {
                for (c, v) in cases {
                    if c.test(ctx) {
                        return v.unsafe_get(ctx);
                    }
                }
                default.unsafe_get(ctx)?
            }
            Int::Pow(base, exponent) => {
                let (b, e) = (base.unsafe_get(ctx)?, exponent.unsafe_get(ctx)?);
                if (b == 0 && e == 0) || e < 0 {
                    return Err(Overflow);
                }
                b.checked_pow(e as u32).ok_or(Overflow)?
            }
            Int::Mul(inputs) => {
                let inputs = inputs.resolve(ctx.registries).ok_or(Overflow)?;
                let mut v = 1i64;
                for i in inputs {
                    v = v.checked_mul(i.unsafe_get(ctx)? as i64).ok_or(Overflow)?;
                }
                checked(v)?
            }
            Int::Add(inputs) => {
                let inputs = inputs.resolve(ctx.registries).ok_or(Overflow)?;
                let mut v = 0i64;
                for i in inputs {
                    v += i.unsafe_get(ctx)? as i64;
                }
                checked(v)?
            }
            Int::Score(target, objective, fallback) => {
                match target.holder(ctx).and_then(|h| ctx.env.score(&h, objective)) {
                    Some(v) => v,
                    None => fallback.unsafe_get(ctx)?,
                }
            }
            Int::Storage(storage, path, fallback) => match ctx.env.storage_number(storage, path) {
                // `Number.intValue()` of the tag's own type.
                Some(v) => v as i64 as i32,
                None => fallback.unsafe_get(ctx)?,
            },
            Int::Uniform(min, max) => {
                let (min, max) = (min.unsafe_get(ctx)?, max.unsafe_get(ctx)?);
                ctx.checked_next_int(min, max).ok_or(Overflow)?
            }
            Int::Weighted(list) => match pick(ctx, list) {
                Some(i) => i.unsafe_get(ctx)?,
                None => return Err(Overflow),
            },
        })
    }
}

/// `Mth.SIN`: Java's 65536-entry sine table.
fn sin_table(i: usize) -> f32 {
    (i as f64 * std::f64::consts::PI * 2.0 / 65536.0).sin() as f32
}
pub fn mth_sin(v: f32) -> f32 {
    sin_table(((v * 10430.378) as i64 as i32 & 65535) as usize)
}
pub fn mth_cos(v: f32) -> f32 {
    sin_table(((v * 10430.378 + 16384.0) as i64 as i32 & 65535) as usize)
}

impl Input {
    pub(crate) fn float(self, v: &Value) -> Result<Float, String> {
        match v {
            Value::Number(n) => return Ok(Float::Constant(n.as_f64().unwrap_or(0.0) as f32)),
            Value::String(s) => return Ok(Float::Reference(full_id(s))),
            _ => {}
        }
        let p = |v: &Value| self.float(v);
        Ok(match kind(v)? {
            "constant" => Float::Constant(field(v, "value")?.as_f64().ok_or("Not a number")? as f32),
            "abs" => Float::Abs(boxed(v, "input", p)?),
            "avg" => Float::Avg(HolderSet::parse(field(v, "inputs")?, p)?),
            "ceil" => Float::Ceil(boxed(v, "input", p)?),
            "conditional" => Float::Conditional(
                boxed(v, "condition", |v| self.condition(v))?,
                boxed(v, "on_true", p)?,
                Box::new(v.get("on_false").map(p).transpose()?.unwrap_or(Float::Constant(0.0))),
            ),
            "cos" => Float::Cos(boxed(v, "input", p)?),
            "sub" => Float::Sub(boxed(v, "left", p)?, boxed(v, "right", p)?),
            "enchantment_level" => Float::EnchantmentLevel(Level::parse(field(v, "amount")?)?),
            "floor" => Float::Floor(boxed(v, "input", p)?),
            "from_int" => Float::FromInt(boxed(v, "input", |v| self.int(v))?),
            "length" => Float::Length(HolderSet::parse(field(v, "inputs")?, p)?),
            "max" => Float::Max(HolderSet::parse(field(v, "inputs")?, p)?),
            "min" => Float::Min(HolderSet::parse(field(v, "inputs")?, p)?),
            "mod" => Float::Mod(boxed(v, "left", p)?, boxed(v, "right", p)?),
            "negate" => Float::Negate(boxed(v, "input", p)?),
            "number_dispatcher" => Float::Dispatcher(
                self.cases(v, p)?,
                Box::new(v.get("default").map(p).transpose()?.unwrap_or(Float::Constant(0.0))),
            ),
            "pow" => Float::Pow(boxed(v, "base", p)?, boxed(v, "exponent", p)?),
            "mul" => Float::Mul(HolderSet::parse(field(v, "inputs")?, p)?),
            "div" => Float::Div(boxed(v, "left", p)?, boxed(v, "right", p)?),
            "round" => Float::Round(boxed(v, "input", p)?),
            "sin" => Float::Sin(boxed(v, "input", p)?),
            "sqrt" => Float::Sqrt(boxed(v, "input", p)?),
            "storage" => Float::Storage(
                full_id(string(v, "storage")?),
                string(v, "path")?.to_string(),
                Box::new(v.get("fallback").map(p).transpose()?.unwrap_or(Float::Constant(0.0))),
            ),
            "add" => Float::Add(HolderSet::parse(field(v, "inputs")?, p)?),
            "truncate" => Float::Truncate(boxed(v, "input", p)?),
            "uniform" => Float::Uniform(boxed(v, "min", p)?, boxed(v, "max", p)?),
            "weighted_list" => Float::Weighted(weighted(v, p)?),
            "environment_attribute" => Float::Environment(super::environment::Number::parse(string(v, "attribute")?)?),
            k => return Err(format!("Unknown float provider type: {k}")),
        })
    }
}

impl Float {
    pub fn parse(v: &Value) -> Result<Self, String> {
        Input::Json.float(v)
    }

    pub fn constant(&self) -> Option<f32> {
        match self {
            Float::Constant(c) => Some(*c),
            _ => None,
        }
    }

    /// v1.8 Track 6: `getFloatUnsafe`, for `/compute`.
    pub fn get_unsafe(&self, ctx: &mut Ctx) -> f32 {
        self.unsafe_get(ctx)
    }

    /// `getFloat`: a non-finite result gives 0.
    pub fn get(&self, ctx: &mut Ctx) -> f32 {
        let v = self.unsafe_get(ctx);
        if v.is_finite() { v } else { 0.0 }
    }

    fn get_or_throw(&self, ctx: &mut Ctx) -> Result<f32, Overflow> {
        let v = self.unsafe_get(ctx);
        if v.is_finite() { Ok(v) } else { Err(Overflow) }
    }

    fn unsafe_get(&self, ctx: &mut Ctx) -> f32 {
        let all = |ctx: &mut Ctx, inputs: &HolderSet<Float>| {
            inputs.resolve(ctx.registries).unwrap_or_default().iter().map(|i| i.unsafe_get(ctx)).collect::<Vec<_>>()
        };
        match self {
            Float::Constant(c) => *c,
            // v1.8 Track 6: a data pack's `context_float_provider`.
            Float::Reference(id) => match Self::lookup(ctx.registries, id) {
                Some(p) if may_follow() => {
                    if !ctx.spend(1) {
                        return f32::NAN;
                    }
                    let _depth = Depth::enter();
                    p.unsafe_get(ctx)
                }
                _ => 0.0,
            },
            Float::Environment(attribute) => attribute.get(ctx),
            Float::Abs(i) => i.unsafe_get(ctx).abs(),
            Float::Avg(inputs) => {
                let v = all(ctx, inputs);
                v.iter().sum::<f32>() / v.len() as f32
            }
            Float::Ceil(i) => i.unsafe_get(ctx).ceil() as i32 as f32,
            Float::Conditional(c, t, f) => {
                if c.test(ctx) {
                    t.unsafe_get(ctx)
                } else {
                    f.unsafe_get(ctx)
                }
            }
            Float::Cos(i) => mth_cos(i.unsafe_get(ctx)),
            Float::Sub(a, b) => a.unsafe_get(ctx) - b.unsafe_get(ctx),
            Float::EnchantmentLevel(amount) => amount.calculate(ctx.enchantment_level.unwrap_or(0)),
            Float::Floor(i) => i.unsafe_get(ctx).floor(),
            Float::FromInt(i) => i.unsafe_get(ctx).map_or(f32::NAN, |v| v as f32),
            Float::Length(inputs) => all(ctx, inputs).iter().map(|v| v * v).sum::<f32>().sqrt(),
            Float::Max(inputs) => all(ctx, inputs).into_iter().fold(f32::NEG_INFINITY, java_max),
            Float::Min(inputs) => all(ctx, inputs).into_iter().fold(f32::INFINITY, java_min),
            Float::Mod(a, b) => {
                let right = b.unsafe_get(ctx);
                if right == 0.0 { f32::NAN } else { a.unsafe_get(ctx) % right }
            }
            Float::Negate(i) => -i.unsafe_get(ctx),
            Float::Dispatcher(cases, default) => {
                for (c, v) in cases {
                    if c.test(ctx) {
                        return v.unsafe_get(ctx);
                    }
                }
                default.unsafe_get(ctx)
            }
            Float::Pow(base, exponent) => {
                let (b, e) = (base.unsafe_get(ctx), exponent.unsafe_get(ctx));
                if b == 0.0 && e == 0.0 { f32::NAN } else { (b as f64).powf(e as f64) as f32 }
            }
            Float::Mul(inputs) => all(ctx, inputs).iter().product(),
            Float::Div(a, b) => a.unsafe_get(ctx) / b.unsafe_get(ctx),
            Float::Round(i) => java_round(i.unsafe_get(ctx)) as f32,
            Float::Sin(i) => mth_sin(i.unsafe_get(ctx)),
            Float::Sqrt(i) => (i.unsafe_get(ctx) as f64).sqrt() as f32,
            Float::Storage(storage, path, fallback) => match ctx.env.storage_number(storage, path) {
                Some(v) => v as f32,
                None => fallback.unsafe_get(ctx),
            },
            Float::Add(inputs) => all(ctx, inputs).iter().sum(),
            Float::Truncate(i) => {
                let v = i.unsafe_get(ctx);
                if v > 0.0 { v.floor() } else { v.ceil() }
            }
            Float::Uniform(min, max) => {
                let (min, max) = (min.unsafe_get(ctx), max.unsafe_get(ctx));
                ctx.next_float(min, max)
            }
            Float::Weighted(list) => match pick(ctx, list) {
                Some(f) => f.unsafe_get(ctx),
                None => f32::NAN,
            },
        }
    }
}

/// `Math.max(float, float)`: NaN wins.
fn java_max(a: f32, b: f32) -> f32 {
    if a.is_nan() || b.is_nan() { f32::NAN } else { a.max(b) }
}
fn java_min(a: f32, b: f32) -> f32 {
    if a.is_nan() || b.is_nan() { f32::NAN } else { a.min(b) }
}

/// `Math.round(float)`: half up, NaN to 0, saturating.
pub fn java_round(v: f32) -> i32 {
    if v.is_nan() { 0 } else { (v as f64 + 0.5).floor().clamp(i32::MIN as f64, i32::MAX as f64) as i32 }
}

/// `LevelBasedValue`.
#[derive(Clone, Debug, PartialEq)]
pub enum Level {
    Constant(f32),
    Linear(f32, f32),
    Clamped(Box<Level>, f32, f32),
    Fraction(Box<Level>, Box<Level>),
    LevelsSquared(f32),
    Exponent(Box<Level>, Box<Level>),
    Lookup(Vec<f32>, Box<Level>),
}

impl Level {
    pub fn parse(v: &Value) -> Result<Self, String> {
        if let Some(n) = v.as_f64() {
            return Ok(Level::Constant(n as f32));
        }
        let f = |k: &str| {
            field(v, k).and_then(|n| n.as_f64().map(|n| n as f32).ok_or_else(|| format!("Not a number: {n}")))
        };
        let b = |k: &str| field(v, k).and_then(Level::parse).map(Box::new);
        Ok(match kind(v)? {
            "constant" => Level::Constant(f("value")?),
            "linear" => Level::Linear(f("base")?, f("per_level_above_first")?),
            "clamped" => {
                let (value, min, max) = (b("value")?, f("min")?, f("max")?);
                // Also keeps `f32::clamp` from panicking.
                if max <= min {
                    return Err(format!("Max must be larger than min, min: {min}, max: {max}"));
                }
                Level::Clamped(value, min, max)
            }
            "fraction" => Level::Fraction(b("numerator")?, b("denominator")?),
            "levels_squared" => Level::LevelsSquared(f("added")?),
            "exponent" => Level::Exponent(b("base")?, b("power")?),
            "lookup" => Level::Lookup(
                field(v, "values")?
                    .as_array()
                    .ok_or("Not a list")?
                    .iter()
                    .map(|n| n.as_f64().map(|n| n as f32).ok_or("Not a number"))
                    .collect::<Result<_, _>>()?,
                b("fallback")?,
            ),
            k => return Err(format!("Unknown level based value type: {k}")),
        })
    }

    pub fn calculate(&self, level: i32) -> f32 {
        match self {
            Level::Constant(c) => *c,
            Level::Linear(base, per) => base + per * (level - 1) as f32,
            Level::Clamped(v, min, max) => v.calculate(level).clamp(*min, *max),
            Level::Fraction(n, d) => {
                let d = d.calculate(level);
                if d == 0.0 { 0.0 } else { n.calculate(level) / d }
            }
            Level::LevelsSquared(added) => (level * level) as f32 + added,
            Level::Exponent(b, p) => (b.calculate(level) as f64).powf(p.calculate(level) as f64) as f32,
            Level::Lookup(values, fallback) => {
                if level >= 1 && level as usize <= values.len() {
                    values[level as usize - 1]
                } else {
                    fallback.calculate(level)
                }
            }
        }
    }
}

/// `IntRange`: one value, or optional ends.
#[derive(Clone, Debug, PartialEq)]
pub enum IntRange {
    Point(Int),
    Bounds(Option<Int>, Option<Int>),
}

impl Input {
    pub(super) fn int_range(self, v: &Value) -> Result<IntRange, String> {
        if v.is_object() && v.get("type").is_none() {
            let end = |k: &str| v.get(k).map(|v| self.int(v)).transpose();
            return Ok(IntRange::Bounds(end("min")?, end("max")?));
        }
        self.int(v).map(IntRange::Point)
    }
}

impl IntRange {
    pub fn parse(v: &Value) -> Result<Self, String> {
        Input::Json.int_range(v)
    }

    pub fn test(&self, ctx: &mut Ctx, value: i32) -> bool {
        match self {
            IntRange::Point(i) => i.get(ctx) == value,
            IntRange::Bounds(min, max) => {
                min.as_ref().is_none_or(|m| m.get(ctx) <= value) && max.as_ref().is_none_or(|m| value <= m.get(ctx))
            }
        }
    }
}

/// `FloatRange`, the same over floats.
#[derive(Clone, Debug, PartialEq)]
pub enum FloatRange {
    Point(Float),
    Bounds(Option<Float>, Option<Float>),
}

impl Input {
    pub(super) fn float_range(self, v: &Value) -> Result<FloatRange, String> {
        if v.is_object() && v.get("type").is_none() {
            let end = |k: &str| v.get(k).map(|v| self.float(v)).transpose();
            return Ok(FloatRange::Bounds(end("min")?, end("max")?));
        }
        self.float(v).map(FloatRange::Point)
    }
}

impl FloatRange {
    pub fn parse(v: &Value) -> Result<Self, String> {
        Input::Json.float_range(v)
    }

    pub fn test(&self, ctx: &mut Ctx, value: f32) -> bool {
        match self {
            FloatRange::Point(f) => f.get(ctx) == value,
            FloatRange::Bounds(min, max) => {
                min.as_ref().is_none_or(|m| m.get(ctx) <= value) && max.as_ref().is_none_or(|m| value <= m.get(ctx))
            }
        }
    }
}

/// `IntLimit`: a clamp with optional ends.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct IntLimit(pub Option<Int>, pub Option<Int>);

impl Input {
    pub(super) fn int_limit(self, v: &Value) -> Result<IntLimit, String> {
        if let Some(n) = v.as_i64() {
            let n = Int::Constant(n as i32);
            return Ok(IntLimit(Some(n.clone()), Some(n)));
        }
        let end = |k: &str| v.get(k).map(|v| self.int(v)).transpose();
        Ok(IntLimit(end("min")?, end("max")?))
    }
}

impl IntLimit {
    pub fn parse(v: &Value) -> Result<Self, String> {
        Input::Json.int_limit(v)
    }

    pub fn apply(&self, ctx: &mut Ctx, value: i32) -> i32 {
        let mut v = value;
        if let Some(min) = &self.0 {
            v = v.max(min.get(ctx));
        }
        if let Some(max) = &self.1 {
            v = v.min(max.get(ctx));
        }
        v
    }
}

/// `MinMaxBounds`: a number, or `{min, max}` with either end optional.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Bounds {
    pub min: Option<f64>,
    pub max: Option<f64>,
}

impl Bounds {
    pub fn parse(v: &Value) -> Result<Self, String> {
        if let Some(n) = v.as_f64() {
            return Ok(Bounds { min: Some(n), max: Some(n) });
        }
        if !v.is_object() {
            return Err(format!("Not a range: {v}"));
        }
        let end = |k: &str| v.get(k).map(|n| n.as_f64().ok_or_else(|| format!("Not a number: {n}"))).transpose();
        let b = Bounds { min: end("min")?, max: end("max")? };
        if let (Some(a), Some(z)) = (b.min, b.max)
            && a > z
        {
            return Err("Swapped min and max".into());
        }
        Ok(b)
    }

    pub fn opt(v: &Value, key: &str) -> Result<Option<Self>, String> {
        v.get(key).map(Bounds::parse).transpose()
    }

    pub fn matches(&self, v: f64) -> bool {
        !self.min.is_some_and(|m| m > v) && !self.max.is_some_and(|m| m < v)
    }

    /// `matchesSqr`: a distance squared against the bounds squared.
    pub fn matches_sqr(&self, squared: f64) -> bool {
        !self.min.is_some_and(|m| m * m > squared) && !self.max.is_some_and(|m| m * m < squared)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `LevelBasedValue.Clamped.CODEC` refuses what `Math.clamp` would.
    #[test]
    fn a_clamp_needs_its_max_over_its_min() {
        let clamped = |min: f32, max: f32| {
            Level::parse(&serde_json::json!({"type": "clamped", "value": 0.5, "min": min, "max": max}))
        };
        assert_eq!(clamped(1.0, 2.0).unwrap().calculate(1), 1.0);
        for (min, max) in [(1.0, 0.0), (1.0, 1.0)] {
            assert!(clamped(min, max).unwrap_err().starts_with("Max must be larger than min"));
        }
    }
}
