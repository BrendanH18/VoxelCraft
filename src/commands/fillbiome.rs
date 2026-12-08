//! v1.7 Track 5 (DEF-03): `/fillbiome` (`FillBiomeCommand`): sets the
//! biome of the 4 × 4 × 4 cells in a box, optionally only where a biome or
//! biome tag is ([`crate::world::biome_edits`]).

use glam::IVec3;

use super::Server;
use super::Source;
use super::reader::{Parse, Position, Reader};
use super::run::biomes;

#[derive(Clone, Debug, PartialEq)]
pub enum BiomeFilter {
    Any,
    Biome(&'static str),
    /// A tag of Java 26.3's data, without `#` or namespace.
    Tag(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct FillBiomeCmd {
    pub from: Position,
    pub to: Position,
    pub biome: &'static str,
    pub filter: BiomeFilter,
}

const KIND: &str = "worldgen/biome";

/// `ResourceArgument.resource(.., BIOME)`.
fn biome(r: &mut Reader) -> Parse<&'static str> {
    let at = r.at;
    r.suggest(at, biomes().map(|b| format!("minecraft:{b}")).chain(biomes().map(str::to_string)));
    let id = r.id()?;
    let bare = id.strip_prefix("minecraft:").unwrap_or(id);
    match biomes().find(|b| *b == bare) {
        Some(b) => Ok(b),
        None => {
            let name = if id.contains(':') { id.to_string() } else { format!("minecraft:{id}") };
            r.error_at(at, format!("Can't find element '{name}' of type 'minecraft:worldgen/biome'"))
        }
    }
}

/// Whether Java 26.3's biome tag `tag` holds `biome` (nested tags too).
/// Data packs' biome tags aren't read: VoxelCraft keeps its own world
/// generation (FE-01).
pub fn tagged(tag: &str, biome: &str) -> bool {
    super::tags::builtin_values(KIND, tag).iter().any(|v| match v.strip_prefix('#') {
        Some(inner) => tagged(inner, biome),
        None => *v == biome,
    })
}

fn known_tag(tag: &str) -> bool {
    super::tags::builtin_names(KIND).any(|t| t == tag)
}

pub fn parse(r: &mut Reader) -> Parse<FillBiomeCmd> {
    r.space()?;
    let from = Position::parse(r, false, true)?;
    r.space()?;
    let to = Position::parse(r, false, true)?;
    r.space()?;
    let biome = biome(r)?;
    let mut filter = BiomeFilter::Any;
    if r.more()? {
        r.literal(&["replace"])?;
        r.space()?;
        let at = r.at;
        r.suggest(at, super::tags::builtin_names(KIND).map(|t| format!("#minecraft:{t}")));
        if r.eat('#') {
            let id = r.id()?;
            let bare = id.strip_prefix("minecraft:").unwrap_or(id);
            if !known_tag(bare) {
                let name = if id.contains(':') { id.to_string() } else { format!("minecraft:{id}") };
                return r.error_at(at, format!("Can't find tag '{name}' of type 'minecraft:worldgen/biome'"));
            }
            filter = BiomeFilter::Tag(bare.to_string());
        } else {
            filter = BiomeFilter::Biome(self::biome(r)?);
        }
    }
    Ok(FillBiomeCmd { from, to, biome, filter })
}

/// `QuartPos.toBlock(QuartPos.fromBlock(..))`.
fn quantize(p: IVec3) -> IVec3 {
    (p >> 2) << 2
}

impl Server<'_> {
    pub(super) fn fill_biome(&mut self, source: &Source, cmd: &FillBiomeCmd) -> Result<i32, String> {
        let level = self.source_level(source)?;
        let a = self.loaded_block(source, level, cmd.from)?;
        let b = self.loaded_block(source, level, cmd.to)?;
        let (from, to) = (quantize(a), quantize(b));
        let (min, max) = (from.min(to), from.max(to));
        let span = (max - min + IVec3::ONE).as_i64vec3();
        let volume = span.x * span.y * span.z;
        let limit = self.rules.int("max_block_modifications");
        if volume > i64::from(limit) {
            return Err(format!("Too many blocks in the specified volume (maximum {limit}, but specified {volume})"));
        }
        self.spend(super::run::block_cost(volume / 64 + 1))?;
        let world = &mut *self.levels[level].world;
        // Every chunk the box touches must be loaded.
        for cz in (min.z >> 4)..=(max.z >> 4) {
            for cx in (min.x >> 4)..=(max.x >> 4) {
                if !super::blocks::chunk_loaded(world, IVec3::new(cx << 4, min.y, cz << 4)) {
                    return Err("That position is not loaded".into());
                }
            }
        }
        // Only the cells inside the build height change.
        let (lo, hi) = (min.with_y(min.y.max(world.min_y())), max.with_y(max.y.min(world.max_y() - 1)));
        let changed = if lo.y > hi.y {
            0
        } else {
            match &cmd.filter {
                BiomeFilter::Any => world.fill_biome(lo, hi, cmd.biome, |_| true),
                BiomeFilter::Biome(only) => world.fill_biome(lo, hi, cmd.biome, |b| b == *only),
                BiomeFilter::Tag(tag) => world.fill_biome(lo, hi, cmd.biome, |b| tagged(tag, b)),
            }
        };
        if changed == 0 {
            return Err("No biome entries were changed".into());
        }
        self.say(format!(
            "{changed} biome entry/entries set between {}, {}, {} and {}, {}, {}",
            min.x, min.y, min.z, max.x, max.y, max.z
        ));
        Ok(changed as i32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn javas_biome_tags_are_read_with_their_nested_tags() {
        assert!(tagged("is_overworld", "plains"));
        assert!(tagged("is_nether", "crimson_forest"));
        assert!(!tagged("is_nether", "plains"));
        assert!(tagged("is_forest", "birch_forest"));
        assert_eq!(quantize(IVec3::new(-1, 5, 7)), IVec3::new(-4, 4, 4));
    }
}
