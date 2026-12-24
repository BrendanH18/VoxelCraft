//! A generator made from the game's terrain and biome sources.
use serde_json::Value;

use super::Dimension;
use crate::world::world_type::{WorldKind, WorldOptions};

#[derive(Debug, PartialEq)]
pub struct Terrain {
    pub shape: Dimension,
    pub kind: WorldKind,
}

impl Terrain {
    pub(super) fn parse(v: &Value) -> Result<Self, String> {
        let id = |v: &Value| v.as_str().map(crate::datapack::bare).unwrap_or("").to_owned();
        let source = &v["biome_source"];
        let settings = id(&v["settings"]);
        let shape = match (id(&v["type"]).as_str(), settings.as_str(), id(&source["type"]).as_str()) {
            ("noise", "nether", "multi_noise") if id(&source["preset"]) == "nether" => Dimension::Nether,
            ("noise", "end", "the_end") => Dimension::End,
            _ => {
                let kind = WorldKind::from_json(v).map_err(|e| format!("generator: {e}"))?;
                WorldOptions::new(kind.clone()).check()?;
                return Ok(Self { shape: Dimension::Overworld, kind });
            }
        };
        Ok(Self { shape, kind: WorldKind::Default })
    }
}
