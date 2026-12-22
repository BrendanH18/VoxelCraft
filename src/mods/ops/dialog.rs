//! `dialog`: Java's data-driven dialogs ([`crate::dialog`]) on players'
//! screens. The mod that showed one, and no other, hears its answer
//! (`dialog.answered`).

use std::sync::Arc;

use super::people;
use super::prelude::*;
use crate::commands::Output;
use crate::dialog::answers;
use crate::mods::limits;

pub static GROUP: Group = Group { name: "dialog", ops: &[op("show", show), op("close", close)] };

/// The number of the last dialog this mod showed.
#[derive(Default)]
struct Last(u32);

/// `dialog.show {player | players, dialog}`: Java's JSON, or the id of a
/// data pack's dialog. It takes the place of a dialog they have open.
/// Everyone gets it, or nobody and an error.
fn show(ctx: &mut Ctx, args: &Args) -> OpResult {
    let to = people::some(ctx, args, false)?;
    if to.is_empty() {
        return Err("\"players\" is empty".into());
    }
    for &i in &to {
        let person = people::person(ctx, i)?;
        if !person.kind.has_screen() {
            return Err(format!("{} is an agent and has no screen", person.name).into());
        }
    }
    let dialog = args.get("dialog").ok_or("\"dialog\" must be a dialog or the id of one")?;
    if !(dialog.is_string() || dialog.is_object()) {
        return Err("\"dialog\" must be a dialog or the id of one".into());
    }
    let bytes = people::weight(dialog);
    ctx.charge(40 * bytes as u64)?;
    if bytes > limits::DIALOG_BYTES || answers::text_bound(dialog) > limits::DIALOG_BYTES {
        return Err(format!("\"dialog\" is longer than {} KiB", limits::DIALOG_BYTES >> 10).into());
    }
    ctx.charge(limits::SCREEN_FUEL * to.len() as u64)?;
    let owner: Arc<str> = ctx.me.id().into();
    let number = ctx.me.ext.get::<Last>().0.wrapping_add(1);
    let shown = ctx.server()?.mod_dialog(dialog, (owner, number))?;
    people::send(ctx, &to, bytes + 64)?;
    ctx.me.ext.get::<Last>().0 = number;
    let server = ctx.server()?;
    for i in to {
        let id = server.players[i].session.id;
        server.outputs.push(Output::Dialog(id, Some(shown.clone())));
    }
    Ok(json!({"dialog": number}))
}

/// `dialog.close {player | players, dialog?}`: takes this mod's dialog off
/// their screens, and no other. Returns how many had one.
fn close(ctx: &mut Ctx, args: &Args) -> OpResult {
    let from = people::some(ctx, args, false)?;
    let number = match args.get("dialog") {
        None => None,
        Some(v) => {
            let n = v.as_u64().and_then(|n| u32::try_from(n).ok());
            Some(n.ok_or("\"dialog\" must be a dialog's number")?)
        }
    };
    let mut closed = 0;
    for i in from {
        ctx.charge(limits::PLAYER_FUEL)?;
        let id = ctx.server()?.players[i].session.id;
        // What this batch did to their screen, or what was there before.
        let recent = ctx.server()?.outputs.iter().rev().find_map(|o| match o {
            Output::Dialog(to, shown) if *to == id => Some(shown.as_ref().and_then(|s| s.owner.clone())),
            _ => None,
        });
        let current = match recent {
            Some(owner) => owner,
            None => ctx.view()?.dialogs.get(&id).cloned(),
        };
        if current.is_some_and(|(owner, n)| *owner == *ctx.me.id() && number.is_none_or(|want| want == n)) {
            ctx.charge(limits::SCREEN_FUEL)?;
            ctx.server()?.outputs.push(Output::Dialog(id, None));
            closed += 1;
        }
    }
    Ok(closed.into())
}
