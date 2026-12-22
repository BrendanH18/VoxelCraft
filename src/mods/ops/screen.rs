//! `screen`: how large a player's view is and what is open in it, and how
//! much room text takes, so client code can place its HUD. Client code can't
//! open screens: menus and dialogs come from the server half.

use super::client::seat_or_first;
use super::hud;
use super::prelude::*;
use crate::mods::limits;
use crate::mods::values::player_uuid;

pub static GROUP: Group =
    Group { name: "screen", ops: &[op("info", info).client(), op("text_size", text_size).client()] };

/// `screen.info {seat? | player?}`.
fn info(ctx: &mut Ctx, args: &Args) -> OpResult {
    ctx.charge(limits::CLIENT_FUEL)?;
    let (scene, at) = seat_or_first(ctx, args)?;
    let seat = scene.seats.get(at).ok_or("there is no such seat")?;
    let seats: Vec<Value> = scene
        .seats
        .iter()
        .enumerate()
        .map(|(i, s)| json!({"seat": i, "player": player_uuid(&s.name), "name": s.name}))
        .collect();
    Ok(json!({
        "seat": at,
        "width": seat.size.0,
        "height": seat.size.1,
        "scale": seat.scale,
        "screen": seat.screen,
        "hud": seat.hud,
        "debug": seat.debug,
        "language": scene.language,
        "seats": seats,
    }))
}

/// `screen.text_size {text, wrap?, scale?}`: the room a HUD text takes.
fn text_size(ctx: &mut Ctx, args: &Args) -> OpResult {
    ctx.charge(limits::HUD_ELEMENT_FUEL)?;
    let text = hud::read_text(ctx, args, "text")?;
    let lines = text.lines();
    let [w, h] = text.size(&lines);
    Ok(json!({"width": w, "height": h, "lines": lines.len()}))
}
