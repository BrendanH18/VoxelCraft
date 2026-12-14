//! v1.7 Track 5 (DEF-03): `/worldborder` (`WorldBorderCommand`): the
//! border of the level the command runs in.

use super::Server;
use super::Source;
use super::reader::{Parse, Pos2, Reader};
use crate::world::border::{MAX_CENTER, MAX_SIZE};

/// `Vec2Argument.vec2()`: x and z, a whole absolute number centred on its
/// block (`centerCorrect`), or (v1.9 Track 7) local `^ ^`.
pub type Vec2 = Pos2;

pub(super) fn vec2(r: &mut Reader) -> Parse<Vec2> {
    Pos2::parse(r, true, false)
}

/// `Vec2Argument.getVec2`: floats, from the source's x and z (and yaw).
pub(super) fn resolve_vec2(pos: Vec2, source: &Source) -> [f32; 2] {
    pos.resolve(source.pos, source.rotation[0]).map(|v| v as f32)
}

#[derive(Clone, Debug, PartialEq)]
pub enum BorderCmd {
    /// `add <distance> [<time>]`.
    Add(f64, Option<i32>),
    /// `set <distance> [<time>]`.
    Set(f64, Option<i32>),
    Center(Vec2),
    DamageAmount(f32),
    DamageBuffer(f32),
    Get,
    WarningDistance(i32),
    WarningTime(i32),
}

/// `DoubleArgumentType.doubleArg(-5.999997E7F, 5.999997E7F)`.
fn distance(r: &mut Reader) -> Parse<f64> {
    let start = r.at;
    let n = r.double()?;
    if n < -MAX_SIZE {
        return r.error_at(start, format!("Double must not be less than {}: found {}", jd(-MAX_SIZE), jd(n)));
    }
    if n > MAX_SIZE {
        return r.error_at(start, format!("Double must not be more than {}: found {}", jd(MAX_SIZE), jd(n)));
    }
    Ok(n)
}

/// Java's `Double.toString` for the bounds Brigadier prints.
fn jd(n: f64) -> String {
    if n.fract() == 0.0 && n.abs() < 1.0e7 {
        format!("{n:.1}")
    } else if n.abs() >= 1.0e7 {
        // Rust's shortest digits, in Java's `1.0E7` form.
        let text = format!("{n:e}");
        let (m, exp) = text.split_once('e').unwrap_or((&text, "0"));
        let dot = if m.contains('.') { "" } else { ".0" };
        format!("{m}{dot}E{exp}")
    } else {
        format!("{n}")
    }
}

pub fn parse(r: &mut Reader) -> Parse<BorderCmd> {
    r.space()?;
    let word = r.literal(&["add", "center", "damage", "get", "set", "warning"])?;
    match word {
        "get" => Ok(BorderCmd::Get),
        "add" | "set" => {
            r.space()?;
            let d = distance(r)?;
            let time = if r.more()? { Some(r.time(0)?) } else { None };
            Ok(if word == "add" { BorderCmd::Add(d, time) } else { BorderCmd::Set(d, time) })
        }
        "center" => {
            r.space()?;
            Ok(BorderCmd::Center(vec2(r)?))
        }
        "damage" => {
            r.space()?;
            let what = r.literal(&["amount", "buffer"])?;
            r.space()?;
            let v = r.float(0.0, f32::MAX)?;
            Ok(if what == "amount" { BorderCmd::DamageAmount(v) } else { BorderCmd::DamageBuffer(v) })
        }
        _ => {
            r.space()?;
            let what = r.literal(&["distance", "time"])?;
            r.space()?;
            Ok(if what == "distance" {
                BorderCmd::WarningDistance(r.int(0, i32::MAX)?)
            } else {
                BorderCmd::WarningTime(r.time(0)?)
            })
        }
    }
}

/// `formatTicksToSeconds`.
fn seconds(ticks: i64) -> String {
    format!("{:.2}", ticks as f64 / 20.0)
}

impl Server<'_> {
    pub(super) fn world_border(&mut self, source: &Source, cmd: &BorderCmd) -> Result<i32, String> {
        let level = self.source_level(source)?;
        let border = &self.levels[level].world.border;
        match *cmd {
            BorderCmd::Get => {
                let size = border.size();
                self.answer(format!("The world border is currently {size:.0} block(s) wide"));
                Ok((size + 0.5).floor() as i32)
            }
            BorderCmd::Add(d, time) => {
                let size = border.size() + d;
                let ticks = time.map_or(0, |t| border.lerp_time() + i64::from(t));
                self.set_border_size(level, size, ticks)
            }
            BorderCmd::Set(d, time) => self.set_border_size(level, d, time.map_or(0, i64::from)),
            BorderCmd::Center(pos) => {
                let [x, z] = resolve_vec2(pos, source);
                let (x, z) = (f64::from(x), f64::from(z));
                if border.center() == (x, z) {
                    return Err("Nothing changed. The world border is already centered there".into());
                }
                if x.abs() > MAX_CENTER || z.abs() > MAX_CENTER {
                    return Err("World border cannot be further out than 2.9999984E7 blocks".into());
                }
                self.levels[level].world.border.set_center(x, z);
                self.say(format!("Set the center of the world border to {x:.2}, {z:.2}"));
                Ok(0)
            }
            BorderCmd::DamageAmount(v) => {
                if border.damage_per_block == f64::from(v) {
                    return Err("Nothing changed. The world border damage is already that amount".into());
                }
                self.levels[level].world.border.set_damage_per_block(f64::from(v));
                self.say(format!("Set the world border damage to {v:.2} per block each second"));
                Ok(v as i32)
            }
            BorderCmd::DamageBuffer(v) => {
                if border.safe_zone == f64::from(v) {
                    return Err("Nothing changed. The world border damage buffer is already that distance".into());
                }
                self.levels[level].world.border.set_safe_zone(f64::from(v));
                self.say(format!("Set the world border damage buffer to {v:.2} block(s)"));
                Ok(v as i32)
            }
            BorderCmd::WarningDistance(v) => {
                if border.warning_blocks == v {
                    return Err("Nothing changed. The world border warning is already that distance".into());
                }
                self.levels[level].world.border.set_warning_blocks(v);
                self.say(format!("Set the world border warning distance to {v} block(s)"));
                Ok(v)
            }
            BorderCmd::WarningTime(v) => {
                if border.warning_time == v {
                    return Err("Nothing changed. The world border warning is already that amount of time".into());
                }
                self.levels[level].world.border.set_warning_time(v);
                self.say(format!("Set the world border warning time to {} second(s)", seconds(i64::from(v))));
                Ok(v)
            }
        }
    }

    /// `WorldBorderCommand.setSize`.
    fn set_border_size(&mut self, level: usize, size: f64, ticks: i64) -> Result<i32, String> {
        let border = &mut self.levels[level].world.border;
        let current = border.size();
        if current == size {
            return Err("Nothing changed. The world border is already that size".into());
        }
        if size < 1.0 {
            return Err("World border cannot be smaller than 1 block wide".into());
        }
        if size > MAX_SIZE {
            return Err("World border cannot be bigger than 5.999997E7 blocks wide".into());
        }
        if ticks > 0 {
            border.lerp_size(current, size, ticks);
            let verb = if size > current { "Growing" } else { "Shrinking" };
            self.say(format!("{verb} the world border to {size:.1} block(s) wide over {} second(s)", seconds(ticks)));
        } else {
            border.set_size(size);
            self.say(format!("Set the world border to {size:.1} block(s) wide"));
        }
        Ok((size - current) as i32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parsed(line: &str) -> Result<BorderCmd, String> {
        let mut r = Reader::new(line, &[]);
        r.literal(&["worldborder"]).map_err(|e| e.message.clone())?;
        let out = parse(&mut r).map_err(|e| e.message.clone())?;
        if !r.done() {
            return Err("trailing".into());
        }
        Ok(out)
    }

    #[test]
    fn the_tree_reads_javas_arguments() {
        assert_eq!(parsed("worldborder get"), Ok(BorderCmd::Get));
        assert_eq!(parsed("worldborder set 100 10s"), Ok(BorderCmd::Set(100.0, Some(200))));
        assert_eq!(parsed("worldborder add -5.5"), Ok(BorderCmd::Add(-5.5, None)));
        assert_eq!(parsed("worldborder damage amount 0.5"), Ok(BorderCmd::DamageAmount(0.5)));
        assert_eq!(parsed("worldborder warning time 2d"), Ok(BorderCmd::WarningTime(48_000)));
        assert!(parsed("worldborder warning distance -1").unwrap_err().contains("must not be less than 0"));
        assert!(parsed("worldborder set 60000000").unwrap_err().contains("Double must not be more than 5.9999968E7"));
        assert!(parsed("worldborder damage buffer -1").unwrap_err().contains("Float must not be less than 0.0"));
        assert_eq!(parsed("worldborder center 1").unwrap_err(), "Incomplete (expected 2 coordinates)");
        let Ok(BorderCmd::Center(Pos2::World([x, z]))) = parsed("worldborder center 3 ~2.5") else { panic!() };
        assert_eq!((x.value, x.relative, z.value, z.relative), (3.5, false, 2.5, true));
    }

    /// v1.9 Track 7: Java 26.4's `Vec2Argument` and `ColumnPosArgument`
    /// take `^left ^forwards` (`LocalCoordinates.XZ`), turned by the yaw.
    #[test]
    fn two_coordinates_take_local_left_and_forwards() {
        let Ok(BorderCmd::Center(local)) = parsed("worldborder center ^1 ^") else { panic!() };
        assert_eq!(local, Pos2::Local([1.0, 0.0]));
        let pos = glam::DVec3::new(10.0, 64.0, 20.0);
        // Yaw 0 faces south (+z), so left is east (+x).
        let [x, z] = Pos2::Local([1.0, 5.0]).resolve(pos, 0.0);
        assert!((x - 11.0).abs() < 1e-6 && (z - 25.0).abs() < 1e-6, "{x} {z}");
        // Yaw 90 faces west (-x), left is south (+z).
        let [x, z] = Pos2::Local([1.0, 5.0]).resolve(pos, 90.0);
        assert!((x - 5.0).abs() < 1e-6 && (z - 21.0).abs() < 1e-6, "{x} {z}");
        assert_eq!(
            parsed("worldborder center ^1 2").unwrap_err(),
            "Cannot mix world and local coordinates (everything must either use ^ or not)"
        );
        assert_eq!(
            parsed("worldborder center 1 ^2").unwrap_err(),
            "Cannot mix world and local coordinates (everything must either use ^ or not)"
        );
        assert_eq!(parsed("worldborder center ^1").unwrap_err(), "Incomplete (expected 2 coordinates)");
    }
}
