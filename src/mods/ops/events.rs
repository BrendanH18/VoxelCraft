//! `events`: what a mod wants to hear.

use super::prelude::*;
use crate::mods::events::Event;

pub static GROUP: Group =
    Group { name: "events", ops: &[op("subscribe", subscribe).both(), op("unsubscribe", unsubscribe).both()] };

/// The events named, or an error about the first that this half can't hear.
fn named(ctx: &Ctx, args: &Args) -> Result<Vec<(Event, bool)>, OpError> {
    let names = args.strs("events")?;
    if names.is_empty() {
        return Err("\"events\" must be a list of events".into());
    }
    let side = ctx.me.side();
    names
        .into_iter()
        .map(|name| match Event::parse(name) {
            Some((event, before)) if event.heard_by(side) => Ok((event, before)),
            Some(_) => Err(format!("\"{name}\" isn't for this half of a mod").into()),
            None => {
                let name: String = name.chars().take(64).collect();
                Err(format!("there is no event \"{name}\"").into())
            }
        })
        .collect()
}

/// `events.subscribe {events, blocks?}`. `block.changed` needs `blocks`, the
/// ids whose coming and going the mod hears. All or nothing.
fn subscribe(ctx: &mut Ctx, args: &Args) -> OpResult {
    let events = named(ctx, args)?;
    let blocks: Vec<String> = args.strs("blocks")?.into_iter().map(str::to_owned).collect();
    if events.contains(&(Event::BlockChanged, false)) {
        if blocks.is_empty() {
            return Err("\"block.changed\" needs \"blocks\", a list of block ids".into());
        }
        // It goes through every block state.
        ctx.charge(500_000)?;
        ctx.me.subscriptions.watch(&blocks)?;
    }
    for (event, before) in events {
        ctx.me.subscriptions.set(event, before, true);
    }
    Ok(Value::Null)
}

/// `events.unsubscribe {events}`.
fn unsubscribe(ctx: &mut Ctx, args: &Args) -> OpResult {
    for (event, before) in named(ctx, args)? {
        ctx.me.subscriptions.set(event, before, false);
        if event == Event::BlockChanged {
            ctx.me.subscriptions.unwatch();
        }
    }
    Ok(Value::Null)
}
