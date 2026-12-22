//! `storage`: a mod's JSON values, saved with the world
//! ([`crate::mods::storage`]).

use super::prelude::*;

pub static GROUP: Group = Group {
    name: "storage",
    ops: &[
        op("get", get).any_time(),
        op("set", set).any_time(),
        op("delete", delete).any_time(),
        op("keys", keys).any_time(),
    ],
};

/// `storage.get {key}`: the value, or null.
fn get(ctx: &mut Ctx, args: &Args) -> OpResult {
    Ok(ctx.me.storage.get(args.str("key")?).cloned().unwrap_or_default())
}

/// `storage.set {key, value}`.
fn set(ctx: &mut Ctx, args: &Args) -> OpResult {
    ctx.me.storage.set(args.str("key")?, args.value("value"))?;
    Ok(Value::Null)
}

/// `storage.delete {key}`: whether it was there.
fn delete(ctx: &mut Ctx, args: &Args) -> OpResult {
    Ok(ctx.me.storage.delete(args.str("key")?).into())
}

/// `storage.keys {prefix?}`: the keys in order.
fn keys(ctx: &mut Ctx, args: &Args) -> OpResult {
    let prefix = args.opt_str("prefix")?.unwrap_or_default();
    ctx.charge(4 * ctx.me.storage.len() as u64)?;
    Ok(ctx.me.storage.keys(prefix).collect())
}
