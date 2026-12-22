//! `menu`: chest-like menus on players' screens
//! ([`crate::session::menus`]).
//!
//! The menus and the players are lent, not copied, so each operation is
//! done when it answers: the items it reports are the ones that were there,
//! also when a guest moved them a moment before. Only the screens follow
//! after the batch ([`Output::Menu`]).
//!
//! No item is lost on the way. A menu's `normal` and `output` slots hold
//! real items, and one that a mod puts something else in place of goes
//! where the menu's `on_close` says, or to the mod if it asks for that
//! ([`update`]).

use super::people;
use super::prelude::*;
use crate::commands::{Output, Server};
use crate::entity::PlayerId;
use crate::inventory::Stack;
use crate::mods::limits;
use crate::mods::values;
use crate::mods::values::player_uuid;
use crate::session::menus::{COLUMNS, MAX_ROWS, MenuError, MenuSpec, MenuView, OnClose, Rule, Slot, SlotChange};
use crate::text::{self, Text};

pub static GROUP: Group =
    Group { name: "menu", ops: &[op("show", show), op("get", get), op("update", update), op("close", close)] };

impl From<MenuError> for OpError {
    fn from(e: MenuError) -> Self {
        OpError::Message(e.to_string())
    }
}

/// The menu `"menu"` names, if it is this mod's.
fn own(ctx: &mut Ctx, args: &Args) -> Result<(u32, MenuView), OpError> {
    let given = args.get("menu").and_then(Value::as_u64).and_then(|n| u32::try_from(n).ok());
    let id = given.ok_or("\"menu\" must be a menu's number")?;
    ctx.charge(5_000)?;
    let view = ctx.view()?.menus.view(id);
    let view = view.filter(|m| *m.owner == *ctx.me.id()).ok_or(MenuError::NoMenu(id))?;
    Ok((id, view))
}

fn kind(v: Option<&Value>, name: &str) -> Result<Option<Rule>, OpError> {
    let Some(v) = v.filter(|v| !v.is_null()) else { return Ok(None) };
    let rule = v.as_str().and_then(Rule::from_name);
    rule.map(Some).ok_or_else(|| format!("\"{name}\" must be normal, output, locked or button").into())
}

/// The list `"slots"`: each has `slot`, and `kind` and `item` if they are
/// given.
fn slots(ctx: &mut Ctx, args: &Args) -> Result<Vec<SlotChange>, OpError> {
    if args.get("slots").is_none() {
        return Ok(Vec::new());
    }
    let list = args.list("slots")?;
    if list.len() > MAX_ROWS * COLUMNS {
        return Err(format!("\"slots\" can name {} at most", MAX_ROWS * COLUMNS).into());
    }
    let mut out = Vec::with_capacity(list.len());
    for v in list {
        let slot = v.get("slot").and_then(Value::as_u64).and_then(|n| usize::try_from(n).ok());
        let slot = slot.ok_or("each of \"slots\" must be an object with a \"slot\" number")?;
        let rule = kind(v.get("kind"), "kind")?;
        let stack = match v.get("item") {
            Some(item) => Some(people::item(ctx, item).map_err(|e| match e {
                OpError::Message(e) => OpError::Message(format!("slot {slot}: {e}")),
                e => e,
            })?),
            None => None,
        };
        out.push(SlotChange { slot, rule, stack });
    }
    Ok(out)
}

/// The argument `"title"`: one text for everyone, filled in for `reader`.
fn title(ctx: &mut Ctx, args: &Args, reader: Option<usize>) -> Result<Option<Text>, OpError> {
    if args.get("title").is_none() {
        return Ok(None);
    }
    let texts = people::texts(ctx, args, "title", reader.as_slice(), limits::TITLE_BYTES)?;
    Ok(Some(texts.get(0).clone()))
}

fn index(server: &Server, player: PlayerId) -> Option<usize> {
    server.players.iter().position(|p| p.session.id == player)
}

/// How many stacks a menu would hand to players.
fn real(menu: &MenuView) -> u64 {
    menu.slots.iter().filter(|s| s.rule.may_pickup() && s.stack.is_some()).count() as u64
}

/// Closes the mod menu player `i` has open, if any, and settles its items.
fn leave(server: &mut Server, i: usize) -> bool {
    let open = server.players[i].session.close_mod_menu();
    if open {
        server.drop_overflow(i);
    }
    open
}

/// `menu.show {player | players, title?, rows, slots?, rest?, on_close?,
/// name?}`: makes a menu and opens it. `menu.show {player | players, menu}`:
/// opens one of the mod's menus for more players. Everyone gets it, or
/// nobody and an error.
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
        people::alive(ctx, i)?;
        people::here(ctx, i)?;
        if !ctx.server()?.players[i].session.mode.can_interact() {
            return Err(format!("{} is a spectator", person.name).into());
        }
        // What a menu it takes the place of hands back.
        let old = ctx.server()?.players[i].session.mod_menu().map(|m| m.id());
        let stacks = match old {
            Some(old) => ctx.view()?.menus.view(old).map_or(0, |m| real(&m)),
            None => 0,
        };
        ctx.charge(limits::SCREEN_FUEL + stacks * limits::DROP_FUEL)?;
    }
    let id = if args.get("menu").is_some() {
        for name in ["title", "rows", "slots", "rest", "on_close", "name"] {
            if args.get(name).is_some() {
                return Err(format!("\"{name}\" can't be given for a menu that is open; use menu.update").into());
            }
        }
        own(ctx, args)?.0
    } else {
        let spec = spec(ctx, args, to[0])?;
        ctx.view()?.menus.create(spec)?
    };
    let menus = ctx.view()?.menus.clone();
    let server = ctx.server()?;
    for i in to {
        if server.players[i].session.mod_menu_as(id).is_some_and(|m| m.is_open()) {
            continue;
        }
        leave(server, i);
        let session = &mut *server.players[i].session;
        session.open_mod_menu(&menus, id)?;
        let player = session.id;
        server.outputs.push(Output::Menu(player));
    }
    Ok(json!({"menu": id}))
}

fn spec(ctx: &mut Ctx, args: &Args, reader: usize) -> Result<MenuSpec, OpError> {
    let rows = args.int_in("rows", 1, MAX_ROWS as i32)? as usize;
    let on_close = match args.opt_str("on_close")? {
        None => OnClose::default(),
        Some(name) => OnClose::from_name(name).ok_or("\"on_close\" must be return, drop or keep")?,
    };
    let name = match args.opt_str("name")? {
        Some(name) => name,
        None if on_close == OnClose::Keep => return Err("a menu that keeps its items needs a \"name\"".into()),
        None => "menu",
    };
    let rest = kind(args.get("rest"), "rest")?.unwrap_or_default();
    let mut out = vec![Slot::new(rest, None); rows * COLUMNS];
    let mut seen = [false; MAX_ROWS * COLUMNS];
    for c in slots(ctx, args)? {
        let slot = out.get_mut(c.slot).ok_or(MenuError::Slot(c.slot))?;
        if std::mem::replace(&mut seen[c.slot], true) {
            return Err(MenuError::Twice(c.slot).into());
        }
        *slot = Slot::new(c.rule.unwrap_or(rest), c.stack.flatten());
    }
    let title = title(ctx, args, Some(reader))?.unwrap_or_default();
    Ok(MenuSpec { owner: ctx.me.id().to_owned(), name: name.to_owned(), title, rows, slots: out, on_close })
}

/// `menu.get {menu}`: the menu as it is now, with every slot.
fn get(ctx: &mut Ctx, args: &Args) -> OpResult {
    let (_, menu) = own(ctx, args)?;
    let mut size = 0;
    let mut slots = Vec::with_capacity(menu.slots.len());
    for (i, slot) in menu.slots.iter().enumerate() {
        ctx.charge(200)?;
        let item = people::item_json(ctx, slot.stack.as_ref(), &mut size)?;
        slots.push(json!({"slot": i, "kind": slot.rule.name(), "item": item}));
    }
    let server = ctx.server()?;
    let players = menu.viewers.iter().filter_map(|&p| index(server, p)).map(|i| player_uuid(&server.players[i].name));
    Ok(json!({
        "name": &*menu.name,
        "title": text::to_json(&menu.title),
        "rows": menu.slots.len() / COLUMNS,
        "on_close": menu.on_close.name(),
        "players": players.collect::<Vec<_>>(),
        "slots": slots,
    }))
}

/// `menu.update {menu, title?, slots?, take?}`: changes an open menu, all of
/// it or nothing and an error. The reply lists the real items the changes
/// took the place of. They go where `on_close` says, as if the menu closed,
/// or with `take` to the mod, which then has to do something with them.
fn update(ctx: &mut Ctx, args: &Args) -> OpResult {
    let (id, menu) = own(ctx, args)?;
    let viewer = menu.viewers.iter().find_map(|&p| ctx.server().ok().and_then(|s| index(s, p)));
    let title = title(ctx, args, viewer)?;
    let changes = slots(ctx, args)?;
    let take = args.bool_or("take", false)?;
    if title.is_none() && changes.is_empty() {
        return Err("give \"title\", \"slots\" or both".into());
    }
    // The reply and the handing on are paid for first: past the change
    // nothing may go wrong.
    let mut size = 0;
    for c in &changes {
        ctx.charge(500)?;
        let Some(old) = menu.slots.get(c.slot).filter(|s| s.rule.may_pickup() && s.stack.is_some()) else { continue };
        if c.stack.is_some() || c.rule.is_some_and(|r| !r.may_pickup()) {
            people::item_json(ctx, old.stack.as_ref(), &mut size)?;
            ctx.charge(limits::DROP_FUEL)?;
        }
    }
    let hand_on = !take && size > 0 && menu.on_close != OnClose::Keep;
    if hand_on && viewer.is_none() {
        return Err("nobody is looking at this menu to take its items; use \"take\"".into());
    }
    let taken = ctx.view()?.menus.update(id, title, &changes, !take)?;
    if let Some(i) = viewer.filter(|_| hand_on) {
        give_back(ctx.server()?, i, menu.on_close, taken.iter().map(|(_, s)| *s));
    }
    let replaced = taken.iter().map(|(slot, s)| json!({"slot": slot, "item": values::item_json(Some(s))}));
    Ok(json!({"replaced": replaced.collect::<Vec<_>>()}))
}

/// Hands a menu's items to player `i`, as closing it does.
fn give_back(server: &mut Server, i: usize, how: OnClose, stacks: impl Iterator<Item = Stack>) {
    let session = &mut *server.players[i].session;
    for stack in stacks {
        match how {
            OnClose::Drop => session.inventory.spill_stack(stack),
            OnClose::Return | OnClose::Keep => session.take_or_spill(stack),
        }
    }
    server.drop_overflow(i);
}

/// `menu.close {menu, player? | players?}`: for these players, or for
/// everyone who looks. Returns how many looked.
fn close(ctx: &mut Ctx, args: &Args) -> OpResult {
    let (id, menu) = own(ctx, args)?;
    let named = args.get("player").is_some() || args.get("players").is_some();
    let named = if named { Some(people::some(ctx, args, false)?) } else { None };
    let server = ctx.server()?;
    // The one who has looked the longest is the last to go, and gets the
    // items.
    let from = menu.viewers.iter().rev().filter_map(|&p| index(server, p));
    let from: Vec<usize> = from.filter(|i| named.as_ref().is_none_or(|n| n.contains(i))).collect();
    ctx.charge(limits::SCREEN_FUEL * from.len() as u64 + limits::DROP_FUEL * real(&menu))?;
    let server = ctx.server()?;
    let mut closed = 0;
    for i in from {
        if server.players[i].session.mod_menu_as(id).is_some() && leave(server, i) {
            closed += 1;
            let player = server.players[i].session.id;
            server.outputs.push(Output::Menu(player));
        }
    }
    Ok(closed.into())
}
