//! A level's land and biome source are independent. World types already
//! describe the built-in terrain. Extra sources live in the immutable
//! dimension definition, never in the root world's saved options.

mod multi_noise;

use serde_json::Value;

use super::Dimension;
use crate::world::biome::Biome;
use crate::world::world_type::{BiomeName, WorldKind, WorldOptions};
use multi_noise::Parameters;

#[derive(Debug, Default, PartialEq)]
pub struct Terrain {
    pub shape: Dimension,
    pub kind: WorldKind,
    source: Option<Source>,
}

#[derive(Debug, PartialEq)]
enum Source {
    Fixed(Biome),
    Checkerboard { biomes: Box<[Biome]>, possible: Box<[Biome]>, shift: u32 },
    MultiNoise(Parameters),
}

/// Reject extra fields, in particular two conflicting ways of choosing a
/// source. Ignoring one would silently generate different land.
fn keys(v: &Value, known: &[&str]) -> Result<(), String> {
    let map = v.as_object().ok_or("expected an object")?;
    if let Some(key) = map.keys().find(|k| !known.contains(&k.as_str())) {
        return Err(format!("unknown field {key:?}"));
    }
    Ok(())
}

fn id<'a>(v: &'a Value, field: &str) -> Result<&'a str, String> {
    let name = v[field].as_str().ok_or_else(|| format!("{field} must be a built-in id"))?;
    Ok(name.strip_prefix("minecraft:").or_else(|| name.strip_prefix(':')).unwrap_or(name))
}

fn biome(v: &Value) -> Result<Biome, String> {
    let name = v.as_str().ok_or("expected a built-in biome id")?;
    BiomeName::parse(name)
        .and_then(BiomeName::overworld)
        .ok_or_else(|| format!("unknown or unsupported biome {name:?}"))
}

impl Terrain {
    pub(super) fn parse(v: &Value) -> Result<Self, String> {
        Self::generator(v).map_err(|e| format!("generator: {e}"))
    }

    fn generator(v: &Value) -> Result<Self, String> {
        if id(v, "type")? != "noise" {
            // Flat (layers, features, lakes and structure sets) and debug
            // have their own source. Their codecs reject extra fields.
            let kind = WorldKind::from_json(v)?;
            WorldOptions::new(kind.clone()).check()?;
            return Ok(Self { kind, ..Self::default() });
        }
        keys(v, &["type", "settings", "biome_source"])?;
        let settings = id(v, "settings")?;
        let (shape, kind) = match settings {
            "overworld" => (Dimension::Overworld, WorldKind::Default),
            "large_biomes" => (Dimension::Overworld, WorldKind::LargeBiomes),
            "amplified" => (Dimension::Overworld, WorldKind::Amplified),
            "nether" => (Dimension::Nether, WorldKind::Default),
            "end" => (Dimension::End, WorldKind::Default),
            _ => return Err(format!("unsupported noise settings {settings:?}")),
        };
        let mut terrain = Self { shape, kind, source: None };
        terrain.read_source(&v["biome_source"], settings).map_err(|e| format!("biome_source: {e}"))?;
        Ok(terrain)
    }

    fn read_source(&mut self, v: &Value, settings: &str) -> Result<(), String> {
        // The Overworld's Single Biome path has special decorators and
        // structures for *one* foreign biome. Neither it nor the Nether or
        // End decorators can mix families in a variable source.
        let compatible = |v: &Value| -> Result<Biome, String> {
            let b = biome(v)?;
            let ok = match self.shape {
                Dimension::Overworld => b.is_overworld(),
                Dimension::Nether => b.nether().is_some(),
                Dimension::End => b.is_end(),
                Dimension::Custom(_) => unreachable!(),
            };
            if !ok {
                return Err(format!("biome {:?} is incompatible with {settings} settings for this source", b.name()));
            }
            Ok(b)
        };
        match id(v, "type")? {
            "fixed" => {
                keys(v, &["type", "biome"])?;
                let b = if self.shape == Dimension::Overworld { biome(&v["biome"])? } else { compatible(&v["biome"])? };
                if settings == "overworld" {
                    self.kind = WorldKind::SingleBiome(b.into());
                } else {
                    self.source = Some(Source::Fixed(b));
                }
            }
            "checkerboard" => {
                keys(v, &["type", "biomes", "scale"])?;
                let shift = match v.get("scale") {
                    Some(n) => n.as_u64().filter(|&n| n <= 62).ok_or("scale must be an integer in 0..=62")? as u32 + 2,
                    None => 4,
                };
                // Biome.LIST_CODEC also accepts a single id. Preserve all
                // duplicates and their order, which determine the pattern.
                let list = match &v["biomes"] {
                    Value::Array(list) if !list.is_empty() => list.as_slice(),
                    one @ Value::String(_) => std::slice::from_ref(one),
                    _ => return Err("biomes must be a nonempty list of built-in biome ids".into()),
                };
                let mut possible = Vec::new();
                let biomes = list
                    .iter()
                    .enumerate()
                    .map(|(i, v)| {
                        let biome = compatible(v).map_err(|e| format!("biomes[{i}]: {e}"))?;
                        if !possible.contains(&biome) {
                            possible.push(biome);
                        }
                        Ok::<_, String>(biome)
                    })
                    .collect::<Result<_, _>>()?;
                self.source = Some(Source::Checkerboard { biomes, possible: possible.into_boxed_slice(), shift });
            }
            "multi_noise" => {
                keys(v, &["type", "preset", "biomes"])?;
                match (v.get("preset"), v.get("biomes")) {
                    (Some(_), Some(_)) | (None, None) => {
                        return Err("multi_noise requires exactly one of preset or biomes".into());
                    }
                    (Some(_), None) => {
                        let preset = id(v, "preset")?;
                        if !matches!(
                            (self.shape, preset),
                            (Dimension::Overworld, "overworld") | (Dimension::Nether, "nether")
                        ) {
                            return Err(format!("unsupported multi_noise preset {preset:?} with {settings} settings"));
                        }
                    }
                    (None, Some(list)) => self.source = Some(Source::MultiNoise(Parameters::parse(list, compatible)?)),
                }
            }
            "the_end" if self.shape == Dimension::End => keys(v, &["type"])?,
            other => return Err(format!("unsupported type {other:?} with {settings} settings")),
        }
        Ok(())
    }

    /// Built-in generators, including their named presets and Single
    /// Biome, keep the same code paths and random draws as existing saves.
    pub(in crate::world) fn explicit(&self) -> bool {
        self.source.is_some()
    }

    pub(in crate::world) fn fixed(&self) -> Option<Biome> {
        if let Some(Source::Fixed(b)) = self.source { Some(b) } else { None }
    }

    pub(in crate::world) fn multi_noise(&self) -> bool {
        matches!(self.source, Some(Source::MultiNoise(_)))
    }

    pub(in crate::world) fn possible(&self) -> &[Biome] {
        match &self.source {
            Some(Source::Fixed(b)) => std::slice::from_ref(b),
            Some(Source::Checkerboard { possible, .. }) => possible,
            Some(Source::MultiNoise(list)) => list.biomes(),
            None => &[],
        }
    }

    /// The raw noise biome at a quart (four-block cell), before the
    /// BiomeManager zoom. Only multi_noise needs the shape's climate.
    pub(in crate::world) fn sample(&self, qx: i32, qz: i32, climate: impl FnOnce() -> [f32; 6]) -> Biome {
        match self.source.as_ref().expect("explicit biome source") {
            Source::Fixed(b) => *b,
            Source::Checkerboard { biomes, shift, .. } => {
                // Java int shifts use the low five bits, even at scales
                // 30..=62. The signed shift rounds down west/north of 0.
                let tile = qx.wrapping_shr(*shift).wrapping_add(qz.wrapping_shr(*shift));
                biomes[tile.rem_euclid(biomes.len() as i32) as usize]
            }
            Source::MultiNoise(list) => list.find(climate()),
        }
    }
}

#[cfg(test)]
mod tests;
