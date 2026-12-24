//! v1.7 Track 5 (DEF-03): `/place` (`PlaceCommand`).
//!
//! `feature` places the configured features of Java 26.3's data that
//! VoxelCraft's generator runs (`world::java_feature`: trees, huge
//! mushrooms, the cave, ocean and surface features). `template` and
//! `jigsaw` use [`super::template`] for map making. `structure` still
//! parses but fails with Java's message.

use glam::IVec3;

use super::reader::{HERE, Parse, Position, Reader};
use super::{Server, Source};
use crate::world::World;

#[derive(Clone, Debug, PartialEq)]
pub enum PlaceCmd {
    Feature(String, Position),
    Jigsaw {
        pool: String,
        target: String,
        depth: i32,
        pos: Position,
    },
    Structure(String, Position),
    /// v1.8 Track 6: a data pack's template.
    Template(Box<super::template::TemplateCmd>),
}

/// A namespaced id (`minecraft:` added to a bare one).
fn full(id: &str) -> String {
    if id.contains(':') { id.to_string() } else { format!("minecraft:{id}") }
}

fn at(r: &mut Reader) -> Parse<Position> {
    if r.more()? { Position::parse(r, false, true) } else { Ok(HERE) }
}

pub fn parse(r: &mut Reader) -> Parse<PlaceCmd> {
    r.space()?;
    let word = r.literal_with_hidden(&["feature", "jigsaw", "template"], &["structure"])?;
    r.space()?;
    match word {
        "feature" => {
            r.suggest(r.at, World::feature_names().map(|n| format!("minecraft:{n}")));
            let id = full(r.id()?);
            Ok(PlaceCmd::Feature(id, at(r)?))
        }
        "jigsaw" => {
            if r.offers(r.at) {
                r.suggest(r.at, super::template::jigsaw::pool_ids());
            }
            let pool = full(r.id()?);
            r.space()?;
            let target = full(r.id()?);
            r.space()?;
            let depth = r.int(1, 20)?;
            Ok(PlaceCmd::Jigsaw { pool, target, depth, pos: at(r)? })
        }
        "structure" => {
            let id = full(r.id()?);
            Ok(PlaceCmd::Structure(id, at(r)?))
        }
        _ => {
            if r.offers(r.at) {
                let generated = r.known.map_or(&[][..], |known| known.generated_templates.as_ref());
                let pack = super::template::ids();
                r.suggest(r.at, generated.iter().chain(&pack));
            }
            let id = full(r.id()?);
            Ok(PlaceCmd::Template(Box::new(super::template::parse(r, id)?)))
        }
    }
}

impl Server<'_> {
    pub(super) fn place(&mut self, source: &Source, cmd: &PlaceCmd) -> Result<i32, String> {
        let level = self.source_level(source)?;
        match cmd {
            PlaceCmd::Feature(id, pos) => {
                let p = self.loaded_block(source, level, *pos)?;
                let name = id.strip_prefix("minecraft:").unwrap_or("");
                if !World::feature_names().any(|n| n == name) {
                    return Err(format!("There is no feature with type \"{id}\""));
                }
                self.chunks_loaded(level, p - IVec3::new(16, 0, 16), p + IVec3::new(16, 0, 16))?;
                match self.levels[level].world.place_feature(name, p) {
                    Some(true) => {
                        self.say(format!("Placed \"{id}\" at {}, {}, {}", p.x, p.y, p.z));
                        Ok(1)
                    }
                    _ => Err("Failed to place feature".into()),
                }
            }
            PlaceCmd::Jigsaw { pool, target, depth, pos } => {
                let p = self.loaded_block(source, level, *pos)?;
                self.place_jigsaw(level, pool, target, *depth as u8, p, false)?;
                self.say(format!("Generated jigsaw at {}, {}, {}", p.x, p.y, p.z));
                Ok(1)
            }
            PlaceCmd::Structure(_, pos) => {
                self.loaded_block(source, level, *pos)?;
                Err("Failed to place structure".into())
            }
            PlaceCmd::Template(cmd) => self.place_template(source, cmd),
        }
    }

    /// `PlaceCommand.checkLoaded`: every chunk from `min` to `max`.
    pub(super) fn chunks_loaded(&self, level: usize, min: IVec3, max: IVec3) -> Result<(), String> {
        let world = &*self.levels[level].world;
        for cz in (min.z >> 4)..=(max.z >> 4) {
            for cx in (min.x >> 4)..=(max.x >> 4) {
                if !super::blocks::chunk_loaded(world, IVec3::new(cx << 4, min.y, cz << 4)) {
                    return Err("That position is not loaded".into());
                }
            }
        }
        Ok(())
    }
}
