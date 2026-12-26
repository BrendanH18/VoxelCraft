//! The integer providers of `DimensionType.MonsterSettings`. Parse and
//! bound the whole tree once. A spawn samples just one branch per level.
use serde_json::Value;

use super::{Dimension, bare, float, integer};
use crate::entity::Rng;

#[derive(Debug, PartialEq)]
pub(super) enum LightTest {
    Constant(i32),
    Range { min: i32, width: u32, draws: u8 },
    Trapezoid { min: i32, left: u32, right: u32 },
    Normal { mean: f32, deviation: f32, min: i32, max: i32 },
    Clamped { source: Box<Self>, min: i32, max: i32 },
    Weighted(Vec<(u32, Self)>),
}

impl LightTest {
    pub(super) fn builtin(d: Dimension) -> Self {
        match d {
            Dimension::Nether => Self::Constant(7),
            Dimension::End => Self::Constant(15),
            _ => Self::Range { min: 0, width: 8, draws: 1 },
        }
    }

    pub(super) fn parse(v: &Value) -> Result<Self, String> {
        let (provider, min, max) = Self::read(v, 0)?;
        if min < 0 || max > 15 {
            return Err(format!("range {min}..={max} is outside 0..=15"));
        }
        Ok(provider)
    }

    fn read(v: &Value, depth: usize) -> Result<(Self, i32, i32), String> {
        if depth > 16 {
            return Err("integer provider nesting exceeds 16".into());
        }
        let int = |key| integer(v, key, i32::MIN, i32::MAX);
        let kind = v["type"].as_str().map(bare);
        if v.is_number() || kind == Some("constant") {
            let n = if v.is_number() {
                v.as_i64().and_then(|n| i32::try_from(n).ok()).ok_or("expected an integer")?
            } else {
                int("value")?
            };
            return Ok((Self::Constant(n), n, n));
        }
        let Some(kind) = kind else { return Err("expected an integer or integer provider".into()) };
        if kind == "weighted_list" {
            let items = v["distribution"].as_array().ok_or("expected a distribution list")?;
            let (mut total, mut lo, mut hi) = (0i32, i32::MAX, i32::MIN);
            let mut list = Vec::new();
            for item in items {
                let weight = integer(item, "weight", 0, i32::MAX)?;
                total = total.checked_add(weight).ok_or("distribution weight exceeds 2147483647")?;
                let (child, min, max) = Self::read(&item["data"], depth + 1)?;
                lo = lo.min(min);
                hi = hi.max(max);
                if weight > 0 {
                    list.push((total as u32, child));
                }
            }
            if total == 0 {
                return Err("distribution needs a positive weight".into());
            }
            return Ok((Self::Weighted(list), lo, hi));
        }
        let (min, max) = match kind {
            "trapezoid" => (int("min")?, int("max")?),
            "uniform" | "biased_to_bottom" | "very_biased_to_bottom" | "clamped_normal" | "clamped" => {
                (int("min_inclusive")?, int("max_inclusive")?)
            }
            _ => return Err(format!("unsupported integer provider {kind:?}")),
        };
        if min > max {
            return Err("minimum exceeds maximum".into());
        }
        let test = match kind {
            "clamped" => {
                let (source, lo, hi) = Self::read(&v["source"], depth + 1)?;
                let provider = Self::Clamped { source: Box::new(source), min, max };
                return Ok((provider, lo.clamp(min, max), hi.clamp(min, max)));
            }
            "clamped_normal" => Self::Normal { mean: float(&v["mean"])?, deviation: float(&v["deviation"])?, min, max },
            _ => {
                let span = max.checked_sub(min).filter(|&n| n < i32::MAX).ok_or("integer range is too large")?;
                let width = span as u32 + 1;
                if kind == "trapezoid" {
                    // Java bounds only the upper end. A negative plateau
                    // can still yield two valid, non-negative draw widths.
                    let plateau = integer(v, "plateau", i32::MIN, span)?;
                    let half = span.checked_sub(plateau).ok_or("trapezoid span is too large")? / 2;
                    if half > span {
                        return Err("trapezoid plateau gives a negative draw width".into());
                    }
                    let right = half as u32;
                    Self::Trapezoid { min, left: width - right, right: right + 1 }
                } else {
                    let draws = match kind {
                        "biased_to_bottom" => 2,
                        "very_biased_to_bottom" => 3,
                        _ => 1,
                    };
                    Self::Range { min, width, draws }
                }
            }
        };
        Ok((test, min, max))
    }

    pub(super) fn sample(&self, rng: &mut Rng) -> u8 {
        self.draw(rng) as u8
    }

    fn draw(&self, rng: &mut Rng) -> i32 {
        match *self {
            Self::Constant(n) => n,
            Self::Range { min, width, draws } => {
                let mut bound = width;
                for _ in 1..draws {
                    bound = rng.next_int(bound) + 1;
                }
                min + rng.next_int(bound) as i32
            }
            Self::Trapezoid { min, left, right } => {
                let first = min + rng.next_int(left) as i32;
                if right == 1 { first } else { first + rng.next_int(right) as i32 }
            }
            Self::Normal { mean, deviation, min, max } => {
                // One standard normal draw from the simulation's own random stream.
                let radius = (-2.0 * (1.0 - rng.next_f64()).ln()).sqrt();
                let normal = radius * (rng.next_f64() * std::f64::consts::TAU).cos();
                ((mean + deviation * normal as f32) as i32).clamp(min, max)
            }
            Self::Clamped { ref source, min, max } => source.draw(rng).clamp(min, max),
            Self::Weighted(ref list) => {
                let roll = rng.next_int(list.last().expect("positive total").0);
                list[list.partition_point(|(end, _)| *end <= roll)].1.draw(rng)
            }
        }
    }
}
