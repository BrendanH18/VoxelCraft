//! v1.8 Track 6: `/compute` (`ComputeCommand`): a number provider
//! (`ContextFloatProvider` or `ContextIntProvider`, inline or a data pack's
//! `context_float_provider` / `context_int_provider` id) evaluated in one of
//! `LootContextSources`' contexts: `default` (the source's entity and
//! position), `block <pos>` (also the block and its block entity) or
//! `entity <target>` (also the target entity).

use super::items::{ArgOf, resource_or_id};
use super::reader::{Parse, Position, Reader};
use super::selector::{ENTITY, Selector};
use super::{Server, Source};
use crate::loot_data::condition::Input;
use crate::loot_data::number::{Float, Int};
use crate::loot_data::validate::{ParamSet, command_entry};
use crate::nbt::java_float;

/// `LootContextSources`' three contexts.
#[derive(Clone, Debug)]
pub enum Context {
    Default,
    Block(Position),
    Entity(Selector),
}

#[derive(Clone, Debug)]
pub enum Provider {
    Float(ArgOf<Float>, f32),
    Int(ArgOf<Int>),
}

#[derive(Clone, Debug)]
pub struct ComputeCmd {
    pub context: Context,
    pub provider: Provider,
}

/// `/compute …`, after its word.
pub(super) fn parse(r: &mut Reader) -> Parse<ComputeCmd> {
    r.space()?;
    let context = match r.literal(&["block", "default", "entity"])? {
        "default" => Context::Default,
        "block" => {
            r.space()?;
            Context::Block(Position::parse(r, false, true)?)
        }
        _ => {
            r.space()?;
            Context::Entity(Selector::parse(r, ENTITY)?)
        }
    };
    r.space()?;
    let provider = if r.literal(&["float", "integer"])? == "float" {
        r.space()?;
        let provider = resource_or_id(r, |v| Input::Nbt.float(v))?;
        let scale = if r.more()? { r.float(f32::MIN, f32::MAX)? } else { 1.0 };
        Provider::Float(provider, scale)
    } else {
        r.space()?;
        Provider::Int(resource_or_id(r, |v| Input::Nbt.int(v))?)
    };
    Ok(ComputeCmd { context, provider })
}

impl Server<'_> {
    pub(super) fn compute(&mut self, source: &Source, cmd: &ComputeCmd) -> Result<i32, String> {
        let block = match &cmd.context {
            Context::Block(pos) => {
                let level = self.source_level(source)?;
                Some(self.loaded_block(source, level, *pos)?)
            }
            _ => None,
        };
        let target = match &cmd.context {
            Context::Entity(s) => Some(self.target(s, source)?),
            _ => None,
        };
        let registries = self.loot.registries;
        let set = match cmd.context {
            Context::Default => ParamSet::COMMAND_COMPUTE_DEFAULT,
            Context::Block(_) => ParamSet::COMMAND_COMPUTE_POSITION,
            Context::Entity(_) => ParamSet::COMMAND_COMPUTE_ENTITY,
        };
        // `Holder.unwrapKey`: an id names the provider in the messages.
        let (named, outcome) = match &cmd.provider {
            Provider::Int(arg) => {
                let (name, provider) = match arg {
                    ArgOf::Id(id) => {
                        let found = Int::lookup(registries, id);
                        (Some(id.clone()), found.ok_or_else(|| unknown(id, "context_int_provider"))?)
                    }
                    ArgOf::Inline(p) => (None, p),
                };
                command_entry("context_int_provider", set, registries, name.as_deref(), |v, path| {
                    v.int(path, provider)
                })?;
                let result = self.with_compute_context(source, block, target, |ctx| provider.get_unsafe(ctx));
                // `ArithmeticException.getMessage`: every failure reads as
                // `Math.*Exact`'s (a division by zero says `/ by zero` in Java).
                (name, result.map(Value::Int).map_err(|_| "integer overflow".to_string()))
            }
            Provider::Float(arg, scale) => {
                let (name, provider) = match arg {
                    ArgOf::Id(id) => {
                        let found = Float::lookup(registries, id);
                        (Some(id.clone()), found.ok_or_else(|| unknown(id, "context_float_provider"))?)
                    }
                    ArgOf::Inline(p) => (None, p),
                };
                command_entry("context_float_provider", set, registries, name.as_deref(), |v, path| {
                    v.float(path, provider)
                })?;
                let original = self.with_compute_context(source, block, target, |ctx| provider.get_unsafe(ctx));
                let outcome = if original.is_finite() {
                    Ok(Value::Float(original, (original * scale).floor() as i32))
                } else {
                    Err(java_float(original))
                };
                (name, outcome)
            }
        };
        let value = outcome.map_err(|invalid| match &named {
            Some(id) => format!("{id} returned invalid value ({invalid})"),
            None => format!("Number provider returned invalid value ({invalid})"),
        })?;
        let (result, line) = match value {
            Value::Int(result) => (result, exact(&named, result)),
            // `result == original` compares the floored scaled value with
            // the unscaled one.
            Value::Float(original, result) if result as f32 == original => (result, exact(&named, result)),
            Value::Float(original, result) => {
                let original = java_float(original);
                let line = match &named {
                    Some(id) => format!("{id} returned value {original} (rounded to {result})"),
                    None => format!("Number provider returned value {original} (rounded to {result})"),
                };
                (result, line)
            }
        };
        self.answer(line);
        Ok(result)
    }
}

enum Value {
    Int(i32),
    /// The provider's value and `Mth.floor(original * scale)`.
    Float(f32, i32),
}

fn exact(named: &Option<String>, result: i32) -> String {
    match named {
        Some(id) => format!("{id} returned value {result}"),
        None => format!("Number provider returned value {result}"),
    }
}

/// `ResourceOrIdArgument`'s error for an id its registry lacks.
fn unknown(id: &str, registry: &str) -> String {
    format!("Can't find element '{id}' of type 'minecraft:{registry}'")
}
