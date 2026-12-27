//! The dimension layer has a single entry per attribute. Its modifier
//! acts on the registry default, before any biome or timeline is sampled.
use serde_json::Value;

use crate::atmosphere::{Rgb, Rgba, argb};

fn number(v: &Value) -> Result<f32, String> {
    v.as_f64().map(|n| n as f32).filter(|n| n.is_finite()).ok_or_else(|| "expected a finite number".into())
}

pub(super) fn unit(v: &Value) -> Result<f32, String> {
    let n = number(v)?;
    if (0.0..=1.0).contains(&n) { Ok(n) } else { Err("expected a number from 0 to 1".into()) }
}

/// Java's RGB and ARGB vector codecs accept a hex string, a packed integer,
/// or a list of floats. Alpha is first in hex and last in the vector.
fn color(v: &Value, alpha: bool) -> Result<Rgba, String> {
    decode_color(v, alpha, unit)
}

/// ExtraCodecs' RGB and ARGB vectors take plain floats. The restrictions
/// on the renderer's dimension inputs do not apply to a comparison value.
pub(crate) fn expected_color<const N: usize>(v: &Value) -> Result<[f32; N], String> {
    let rgba = decode_color(v, N == 4, number)?;
    Ok(std::array::from_fn(|i| rgba[i]))
}

fn decode_color(v: &Value, alpha: bool, channel: fn(&Value) -> Result<f32, String>) -> Result<Rgba, String> {
    let count = if alpha { 4 } else { 3 };
    if let Some(channels) = v.as_array().filter(|a| a.len() == count) {
        let mut out = [1.0; 4];
        for (dst, c) in out.iter_mut().zip(channels) {
            *dst = channel(c)?;
        }
        return Ok(out);
    }
    let packed = if let Some(n) = v.as_i64().filter(|n| (i64::from(i32::MIN)..=i64::from(u32::MAX)).contains(n)) {
        n as u32
    } else {
        v.as_str()
            .and_then(|s| s.strip_prefix('#'))
            .filter(|s| s.len() == 2 * count && s.bytes().all(|c| c.is_ascii_hexdigit()))
            .and_then(|s| u32::from_str_radix(s, 16).ok())
            .ok_or_else(|| {
                format!(
                    "expected a {} colour, packed integer or {count} channels",
                    if alpha { "#AARRGGBB" } else { "#RRGGBB" }
                )
            })?
    };
    Ok(argb(if alpha { packed } else { packed | 0xff000000 }))
}

#[derive(Clone, Copy)]
pub(super) struct Entry<'a> {
    op: &'a str,
    arg: &'a Value,
}

impl<'a> Entry<'a> {
    pub fn read(v: &'a Value) -> Result<Self, String> {
        if let Some(op) = v.get("modifier") {
            let op = op.as_str().ok_or("modifier must be a string")?;
            let arg = v.get("argument").ok_or("missing modifier argument")?;
            Ok(Self { op, arg })
        } else {
            Ok(Self { op: "override", arg: v })
        }
    }

    fn invalid(self) -> String {
        format!("modifier {:?} isn't valid for this attribute", self.op)
    }

    pub fn value(self) -> Result<&'a Value, String> {
        if self.op == "override" { Ok(self.arg) } else { Err(self.invalid()) }
    }

    pub fn list(self) -> Result<&'a [Value], String> {
        if !matches!(self.op, "override" | "append") {
            return Err(self.invalid());
        }
        self.arg.as_array().map(Vec::as_slice).ok_or_else(|| "expected a particle list".into())
    }

    pub fn boolean(self, base: bool) -> Result<bool, String> {
        let x = self.arg.as_bool().ok_or("expected a boolean")?;
        Ok(match self.op {
            "override" => x,
            "and" => base && x,
            "nand" => !(base && x),
            "or" => base || x,
            "nor" => !(base || x),
            "xor" => base != x,
            "xnor" => base == x,
            _ => return Err(self.invalid()),
        })
    }

    pub fn float(self, base: f32) -> Result<f32, String> {
        let v = match self.op {
            "override" => number(self.arg)?,
            "add" => base + number(self.arg)?,
            "subtract" => base - number(self.arg)?,
            "multiply" => base * number(self.arg)?,
            "minimum" => base.min(number(self.arg)?),
            "maximum" => base.max(number(self.arg)?),
            "alpha_blend" => {
                let x = number(self.arg.get("value").unwrap_or(self.arg))?;
                let alpha = self.arg.get("alpha").map(unit).transpose()?.unwrap_or(1.0);
                base + alpha * (x - base)
            }
            _ => return Err(self.invalid()),
        };
        if v.is_finite() { Ok(v) } else { Err("modifier overflow".into()) }
    }

    /// The value codec checks overrides. A modifier's *argument* need not
    /// lie in range. Its result is clamped only after the dynamic layers.
    pub fn unit(self, base: f32) -> Result<f32, String> {
        if self.op == "override" { unit(self.arg) } else { self.float(base) }
    }

    pub fn distance(self, base: f32) -> Result<f32, String> {
        let x = self.float(base)?;
        if self.op == "override" && x < 0.0 {
            return Err("end distance must be non-negative".into());
        }
        Ok(x.max(0.0))
    }

    pub fn rgb(self, [r, g, b]: Rgb) -> Result<Rgb, String> {
        let [r, g, b, _] = self.blend([r, g, b, 1.0], false)?;
        Ok([r, g, b])
    }

    pub fn rgba(self, base: Rgba) -> Result<Rgba, String> {
        self.blend(base, true)
    }

    fn blend(self, mut base: Rgba, alpha: bool) -> Result<Rgba, String> {
        match self.op {
            "override" => return color(self.arg, alpha),
            "add" | "subtract" => {
                let x = color(self.arg, false)?;
                for c in 0..3 {
                    base[c] = if self.op == "add" { (base[c] + x[c]).min(1.0) } else { (base[c] - x[c]).max(0.0) };
                }
            }
            "multiply" => {
                let x = color(self.arg, alpha)?;
                for c in 0..4 {
                    base[c] *= x[c];
                }
            }
            "alpha_blend" => {
                let x = color(self.arg, true)?;
                if x[3] > 0.0 {
                    let a = x[3] + base[3] * (1.0 - x[3]);
                    for c in 0..3 {
                        base[c] = (x[c] * x[3] + base[c] * (a - x[3])) / a;
                    }
                    base[3] = a;
                }
            }
            "blend_to_gray" => {
                let brightness = unit(&self.arg["brightness"])?;
                let factor = unit(&self.arg["factor"])?;
                let grey = (base[0] * 0.3 + base[1] * 0.59 + base[2] * 0.11) * brightness;
                for c in &mut base[..3] {
                    *c += factor * (grey - *c);
                }
            }
            _ => return Err(self.invalid()),
        }
        Ok(base)
    }
}
