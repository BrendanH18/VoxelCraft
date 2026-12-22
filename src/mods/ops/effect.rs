//! `effect`: sounds and particles, as `/playsound`, `/stopsound` and
//! `/particle` make them. They go out with the commands' outputs and the
//! levels' particles, so the host, split-screen players and LAN guests have
//! them alike.

use glam::DVec3;

use super::people;
use super::prelude::*;
use crate::commands::SOUND_SOURCES;
use crate::commands::display::particle_named;
use crate::commands::run::Shown;
use crate::commands::sound::NamedSound;
use crate::entity::PlayerId;
use crate::mods::{limits, values};

pub static GROUP: Group =
    Group { name: "effect", ops: &[op("sound", sound), op("stop_sound", stop_sound), op("particle", particle)] };

/// What a mod has played and shown this tick: a computer can't play or draw
/// any number at once.
#[derive(Default)]
struct Made {
    tick: u64,
    sounds: u32,
    calls: u32,
    particles: u32,
}

impl Made {
    fn at(&mut self, tick: u64) -> &mut Made {
        if self.tick != tick {
            *self = Made { tick, ..Made::default() };
        }
        self
    }
}

/// `effect.sound {sound, level? + pos? | entity?, players?, category?,
/// volume?, pitch?, min_volume?}`: how many players hear it.
fn sound(ctx: &mut Ctx, args: &Args) -> OpResult {
    ctx.charge(limits::SOUND_FUEL)?;
    let named = NamedSound {
        event: args.str("sound")?.to_owned(),
        source: category(args)?.unwrap_or(0),
        volume: args.num_or("volume", 1.0)? as f32,
        pitch: args.num_or("pitch", 1.0)? as f32,
        min_volume: args.num_or("min_volume", 0.0)? as f32,
    };
    let at = match (args.get("entity"), args.get("pos")) {
        (Some(_), Some(_)) => return Err("give \"entity\" or \"pos\", not both".into()),
        (Some(_), None) => {
            let fuel = values::look_fuel(ctx.server()?);
            ctx.charge(fuel)?;
            let entity = values::find_target(ctx.server()?, args.str("entity")?);
            let entity = entity.ok_or("no player or loaded entity has the UUID in \"entity\"")?;
            let server = ctx.server()?;
            Some((server.dimension_of(entity), server.placement(entity).pos))
        }
        (None, Some(_)) => Some((args.level("level")?, args.pos("pos")?)),
        (None, None) => None,
    };
    let players = players(ctx, args)?;
    let tick = ctx.tick();
    let made = ctx.me.ext.get::<Made>().at(tick);
    if made.sounds >= limits::SOUNDS_PER_TICK {
        return Err(format!("a mod can play {} sounds in a tick", limits::SOUNDS_PER_TICK).into());
    }
    made.sounds += 1;
    let server = ctx.server()?;
    let mut heard = 0;
    match players {
        None => heard = server.play_named(None, at, &named)?,
        Some(players) => {
            for (_, id) in players {
                heard += server.play_named(Some(id), at, &named)?;
            }
        }
    }
    Ok(json!(heard))
}

/// `effect.stop_sound {sound?, category?, players?}`.
fn stop_sound(ctx: &mut Ctx, args: &Args) -> OpResult {
    ctx.charge(limits::SOUND_FUEL)?;
    let event = args.opt_str("sound")?;
    if event.is_some_and(|e| NamedSound::new(e, 0).checked().is_err()) {
        return Err("\"sound\" must be a sound's id".into());
    }
    let category = category(args)?;
    let players = players(ctx, args)?;
    let server = ctx.server()?;
    match players {
        None => server.stop_named(None, category, event),
        Some(players) => players.iter().for_each(|(_, id)| server.stop_named(Some(*id), category, event)),
    }
    Ok(Value::Null)
}

/// `effect.particle {particle, level, pos, delta?, speed?, count?, force?,
/// players?}`: how many players are near enough to see it.
fn particle(ctx: &mut Ctx, args: &Args) -> OpResult {
    ctx.charge(limits::PARTICLE_FUEL)?;
    let name = args.str("particle")?;
    if name.len() > 1024 {
        return Err("\"particle\" is longer than 1024 bytes".into());
    }
    let shown = Shown {
        particle: particle_named(name)?,
        dimension: args.level("level")?,
        pos: args.pos("pos")?,
        delta: if args.get("delta").is_some() { args.pos("delta")? } else { DVec3::ZERO },
        speed: args.num_or("speed", 0.0)? as f32,
        count: args.int_or("count", 0, limits::PARTICLES_PER_TICK as i32, 1)?,
        force: args.bool_or("force", false)?,
    };
    if shown.speed < 0.0 {
        return Err("\"speed\" must be 0 or more".into());
    }
    let viewers: Vec<usize> = match players(ctx, args)? {
        None => (0..ctx.server()?.players.len()).collect(),
        Some(players) => players.into_iter().map(|(i, _)| i).collect(),
    };
    let tick = ctx.tick();
    let made = ctx.me.ext.get::<Made>().at(tick);
    let count = shown.count.max(1) as u32;
    if made.calls >= limits::PARTICLE_CALLS_PER_TICK || made.particles + count > limits::PARTICLES_PER_TICK {
        let (calls, most) = (limits::PARTICLE_CALLS_PER_TICK, limits::PARTICLES_PER_TICK);
        return Err(format!("a mod can show {most} particles in {calls} calls in a tick").into());
    }
    (made.calls, made.particles) = (made.calls + 1, made.particles + count);
    // Each particle of some kinds is a request of its own.
    ctx.charge(200 * u64::from(count.min(256)))?;
    Ok(json!(ctx.server()?.show_particle(&shown, &viewers)))
}

/// The argument `category`: its place in [`SOUND_SOURCES`].
fn category(args: &Args) -> Result<Option<usize>, OpError> {
    let Some(name) = args.opt_str("category")? else { return Ok(None) };
    match SOUND_SOURCES.iter().position(|s| *s == name) {
        Some(at) => Ok(Some(at)),
        None => Err(format!("\"category\" must be one of {}", SOUND_SOURCES.join(", ")).into()),
    }
}

/// The argument `players`: their places among the server's and their ids,
/// each once; `None` is everyone.
fn players(ctx: &mut Ctx, args: &Args) -> Result<Option<Vec<(usize, PlayerId)>>, OpError> {
    if args.get("players").is_none() {
        return Ok(None);
    }
    let names = args.strs("players")?;
    if names.len() > limits::EFFECT_PLAYERS {
        return Err(format!("\"players\" can name {} players", limits::EFFECT_PLAYERS).into());
    }
    let mut out: Vec<(usize, PlayerId)> = Vec::with_capacity(names.len());
    for name in names {
        let Some(i) = people::online(ctx, name)? else {
            let name: String = name.chars().take(64).collect();
            return Err(format!("\"players\": \"{name}\" isn't in the game").into());
        };
        if !out.iter().any(|(j, _)| *j == i) {
            out.push((i, ctx.server()?.players[i].session.id));
        }
    }
    Ok(Some(out))
}
