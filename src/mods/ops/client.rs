//! `client`: what the player of this window sees of their own game, for
//! client code to show: what the HUD and the F3 screen tell them, and
//! nothing else.
//!
//! The window's game writes it down as a [`Scene`] before it hands client
//! code anything ([`Mods::show`](crate::mods::Mods::show)), so an operation
//! here only reads a copy. It also says which *seats* the window has: the
//! player of the window itself is seat 0, and the split-screen players are
//! 1, 2 and 3 in the order of their views. One instance of a mod's client
//! code serves all of them.

use std::sync::{Arc, Mutex, PoisonError};

use glam::{DVec3, IVec3};

use super::hud::Totals;
use super::prelude::*;
use crate::inventory::Stack;
use crate::mods::values::{block_json, item_json, level_name, place_json, player_uuid, pos_json};
use crate::mods::{Side, limits};
use crate::world::block::Block;
use crate::world::terrain::Dimension;

pub static GROUP: Group = Group { name: "client", ops: &[op("player", player).client()] };

/// What client code shares with the window.
#[derive(Default)]
pub struct Local {
    scene: Mutex<Option<Arc<Scene>>>,
    /// How much all mods' HUDs hold together.
    pub(super) hud: Arc<Totals>,
}

impl Local {
    pub(in crate::mods) fn show(&self, scene: Scene) {
        *self.scene.lock().unwrap_or_else(PoisonError::into_inner) = Some(Arc::new(scene));
    }

    /// The window as it is now; not in `vc_init`.
    pub fn scene(&self) -> Result<Arc<Scene>, OpError> {
        let scene = self.scene.lock().unwrap_or_else(PoisonError::into_inner).clone();
        scene.ok_or_else(|| "there is no player yet: wait for the first event".into())
    }
}

/// A window's players and what they see.
#[derive(Clone, Debug, Default)]
pub struct Scene {
    /// By number, the window's own player first. Never empty in a game.
    pub seats: Vec<Seat>,
    pub fps: f64,
    /// The world's name, or for a guest the server's.
    pub world: String,
    /// The world is someone else's: a LAN world or a server.
    pub guest: bool,
    /// The language's code (`en_us`).
    pub language: String,
}

/// One player at this window and their view.
#[derive(Clone, Debug)]
pub struct Seat {
    /// The player's name.
    pub name: String,
    /// The view in GUI pixels, and the pixels of the window in each.
    pub size: (f32, f32),
    pub scale: f32,
    /// The kind of screen that is open in the view.
    pub screen: Option<&'static str>,
    /// The HUD is shown (F1).
    pub hud: bool,
    /// The F3 screen is shown.
    pub debug: bool,
    pub player: PlayerView,
}

/// A player's state as their own HUD and F3 screen show it.
#[derive(Clone, Debug, Default)]
pub struct PlayerView {
    pub level: Dimension,
    pub game_mode: &'static str,
    pub health: f32,
    pub max_health: f32,
    pub absorption: f32,
    pub food: i32,
    pub armor: i32,
    /// In ticks, as Java counts it.
    pub air: i32,
    pub max_air: i32,
    pub experience_level: i32,
    pub experience_progress: f32,
    pub selected: usize,
    pub held: Option<Stack>,
    pub offhand: Option<Stack>,
    /// What `reducedDebugInfo` hides; `None` where it does.
    pub place: Option<Place>,
}

/// The part of the F3 screen the `reducedDebugInfo` rule hides.
#[derive(Clone, Debug, Default)]
pub struct Place {
    pub pos: DVec3,
    /// Java's yaw and pitch in degrees.
    pub rotation: (f32, f32),
    /// `None` where the terrain isn't loaded yet.
    pub biome: Option<String>,
    /// Block and sky light at the feet.
    pub light: (u8, u8),
    /// The time in ticks with the whole days before it.
    pub day_time: i64,
    pub target_block: Option<(IVec3, Block)>,
    /// The type and the shown name of the entity under the crosshair.
    pub target_entity: Option<(String, String)>,
}

impl Scene {
    /// The number of a player's seat.
    pub fn seat_of(&self, name: &str) -> Option<usize> {
        self.seats.iter().position(|s| s.name == name)
    }
}

/// The one seat a request names with `seat` or `player`, if it does.
pub(super) fn named_seat(ctx: &Ctx, args: &Args) -> Result<Option<(Arc<Scene>, usize)>, OpError> {
    let (seat, player) = (args.get("seat"), args.opt_str("player")?);
    let at = match (seat, player) {
        (None, None) => return Ok(None),
        (Some(_), Some(_)) => return Err("give \"seat\" or \"player\", not both".into()),
        (Some(_), None) => args.int_in("seat", 0, i32::MAX)? as usize,
        (None, Some(uuid)) => {
            let scene = ctx.local().scene()?;
            let at = scene.seats.iter().position(|s| player_uuid(&s.name).eq_ignore_ascii_case(uuid));
            return at.map(|at| Some((scene, at))).ok_or_else(|| "that player isn't at this window".into());
        }
    };
    let scene = ctx.local().scene()?;
    if at >= scene.seats.len() {
        return Err(format!("there is no seat {at} at this window").into());
    }
    Ok(Some((scene, at)))
}

/// [`named_seat`], or the window's own player's.
pub(super) fn seat_or_first(ctx: &Ctx, args: &Args) -> Result<(Arc<Scene>, usize), OpError> {
    match named_seat(ctx, args)? {
        Some(found) => Ok(found),
        None => {
            let scene = ctx.local().scene()?;
            if scene.seats.is_empty() { Err("there is no player at this window".into()) } else { Ok((scene, 0)) }
        }
    }
}

/// `client.player {seat? | player?}`: the state of a player at this window.
fn player(ctx: &mut Ctx, args: &Args) -> OpResult {
    ctx.charge(limits::CLIENT_FUEL)?;
    debug_assert_eq!(ctx.me.side(), Side::Client);
    let (scene, at) = seat_or_first(ctx, args)?;
    let seat = scene.seats.get(at).ok_or("there is no such seat")?;
    let p = &seat.player;
    let mut out = json!({
        "seat": at,
        "player": player_uuid(&seat.name),
        "name": seat.name,
        "world": scene.world,
        "guest": scene.guest,
        "fps": scene.fps.round(),
        "level": level_name(p.level),
        "game_mode": p.game_mode,
        "health": p.health,
        "max_health": p.max_health,
        "absorption": p.absorption,
        "food": p.food,
        "armor": p.armor,
        "air": p.air,
        "max_air": p.max_air,
        "experience": {"level": p.experience_level, "progress": p.experience_progress},
        "selected": p.selected,
        "held": item_json(p.held.as_ref()),
        "offhand": item_json(p.offhand.as_ref()),
    });
    let place = p.place.as_ref();
    let hidden = |v: Option<Value>| v.unwrap_or(Value::Null);
    out["reduced"] = place.is_none().into();
    out["pos"] = hidden(place.map(|p| place_json(p.pos)));
    out["rotation"] = hidden(place.map(|p| json!([p.rotation.0, p.rotation.1])));
    out["biome"] = hidden(place.and_then(|p| Some(json!(p.biome.as_ref()?))));
    out["light"] = hidden(place.map(|p| json!({"block": p.light.0, "sky": p.light.1})));
    out["time"] =
        hidden(place.map(|p| json!({"day": p.day_time.div_euclid(24_000), "time": p.day_time.rem_euclid(24_000)})));
    out["target_block"] = hidden(
        place
            .and_then(|p| p.target_block)
            .map(|(pos, block)| json!({"pos": pos_json(pos), "block": block_json(block)})),
    );
    out["target_entity"] =
        hidden(place.and_then(|p| p.target_entity.as_ref()).map(|(kind, name)| json!({"type": kind, "name": name})));
    Ok(out)
}

#[cfg(test)]
#[path = "client_tests.rs"]
mod tests;
