//! v1.14 Track 0: where a world's options ([`WorldOptions`]) come from when
//! the game opens it: its own level file, the create screen, the command
//! line, or a dedicated server's `server.properties`.

use std::sync::Arc;

use serde_json::Value;

use super::title::NewWorld;
use crate::Args;
use crate::world::storage::LevelInfo;
use crate::world::world_type::{BiomeName, BonusChest, FlatSettings, WorldKind, WorldOptions, flat};

/// What a world opens with. The error is why it can't be opened, or made,
/// and says that nothing was changed: it comes before anything is written.
/// A saved world's own options always win, as its seed does.
pub(super) fn starting(
    existing: Option<&LevelInfo>,
    new: Option<&NewWorld>,
    args: &Args,
) -> Result<(Arc<WorldOptions>, BonusChest), String> {
    if let Some(level) = existing {
        let options = WorldOptions::from_props(&level.props).map_err(|e| {
            format!(
                "This version can't read or generate the kind of world it is ({e}). Its unexplored land would come out wrong, so it stays closed. Nothing was changed."
            )
        })?;
        return Ok((Arc::new(options), BonusChest::from_props(&level.props)));
    }
    // The create screen gives a Hardcore world none (`WorldCreationUiState
    // .isBonusChest`), nor does a world the command line makes without it. A
    // dedicated server's `--bonusChest` holds in any (`Main
    // .createNewWorldData`).
    let (options, chest) = match new {
        Some(new) => (new.options.clone(), new.bonus_chest),
        None => (from_args(args), args.bonus_chest && !args.hardcore),
    };
    options.check().map_err(|e| format!("This world can't be created: {e}."))?;
    // `setInitialSpawn` is done with a debug world before it comes to one.
    let chest = chest && options.kind != WorldKind::Debug;
    Ok((Arc::new(options), BonusChest::asked(chest)))
}

/// The options of a world the command line creates.
fn from_args(args: &Args) -> WorldOptions {
    WorldOptions { kind: args.world_type.clone().unwrap_or_default(), structures: !args.no_structures }
}

/// `--world-type`'s value: the id of one of Java's world presets, and after
/// a `=` the biome of a Single Biome world or a flat world's preset or text.
pub(crate) fn parse_type(text: &str) -> Result<WorldKind, String> {
    let (id, detail) = text.split_once('=').map_or((text, None), |(id, detail)| (id, Some(detail)));
    let kind = WorldKind::preset(id).ok_or_else(|| format!("no world type {id}"))?;
    let kind = match (kind, detail) {
        (kind, None) => kind,
        (WorldKind::SingleBiome(_), Some(b)) => {
            WorldKind::SingleBiome(BiomeName::parse(b).ok_or_else(|| format!("no biome {b}"))?)
        }
        (WorldKind::Flat(settings), Some(text)) => WorldKind::Flat(match flat::preset(text) {
            Some(preset) => preset.settings.clone(),
            None => settings.with_text(text),
        }),
        (_, Some(detail)) => return Err(format!("{id} takes no value (got {detail})")),
    };
    WorldOptions::new(kind.clone()).check()?;
    Ok(kind)
}

/// `generator-settings` as `GsonHelper.parse` reads it, which wants an
/// object: Java's server doesn't start with anything else.
pub(super) fn generator_settings(text: &str) -> Result<Value, String> {
    let text = if text.is_empty() { "{}" } else { text };
    match serde_json::from_str(text) {
        Ok(v @ Value::Object(_)) => Ok(v),
        Ok(_) => Err(format!("generator-settings: not a JSON object: {text}")),
        Err(e) => Err(format!("generator-settings: {e}")),
    }
}

/// `DedicatedServerProperties.WorldDimensionData.create`: the type of the
/// world a server makes from its `level-type` and `generator-settings`. An
/// id that is no world preset gives a Default world, and what is wrong with a
/// flat world's settings is logged and left out. Only settings no world can
/// have are an error, which stops the server.
pub(super) fn from_server(level_type: &str, settings: &Value) -> Result<WorldKind, String> {
    let kind = WorldKind::preset(level_type).unwrap_or_else(|| {
        log::warn!("Failed to parse level-type {level_type}, defaulting to minecraft:normal");
        WorldKind::Default
    });
    if !matches!(kind, WorldKind::Flat(_)) {
        return Ok(kind);
    }
    let reading = FlatSettings::read(settings);
    if !reading.errors.is_empty() {
        log::error!("{}", reading.errors.join("; "));
    }
    let Some(flat) = reading.settings else { return Ok(kind) };
    for e in &reading.ignored {
        log::error!("generator-settings: {e}");
    }
    if settings.get("biome").and_then(Value::as_str).and_then(BiomeName::parse).is_none() {
        log::error!("Unknown biome, defaulting to plains");
    }
    let kind = WorldKind::Flat(flat);
    WorldOptions::new(kind.clone()).check().map_err(|e| format!("generator-settings: {e}"))?;
    Ok(kind)
}

#[cfg(test)]
mod first_start;
#[cfg(test)]
mod noise_types_tests;
#[cfg(test)]
mod superflat;
#[cfg(test)]
mod tests;
