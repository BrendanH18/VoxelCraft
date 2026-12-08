//! v1.7 Track 5 (DEF-03): `/forceload` (`ForceLoadCommand`): chunks the
//! level keeps loaded and ticking (`ServerLevel.setChunkForced`, the
//! `FORCED` ticket), saved with the level.

use super::Server;
use super::Source;
use super::parse::dimension_id;
use super::reader::{Coordinate, Parse, Position, Reader};

/// `ColumnPosArgument`: block x and z.
pub type ColumnPos = [Coordinate; 2];

#[derive(Clone, Debug, PartialEq)]
pub enum ForceloadCmd {
    Add(ColumnPos, Option<ColumnPos>),
    Remove(ColumnPos, Option<ColumnPos>),
    RemoveAll,
    /// `query` lists; `query <pos>` asks about one chunk.
    Query(Option<ColumnPos>),
}

/// `MAX_CHUNK_LIMIT`.
const MOST_CHUNKS: i64 = 256;

fn column(r: &mut Reader) -> Parse<ColumnPos> {
    r.suggest(r.at, ["~"]);
    let start = r.at;
    if r.done() {
        return r.error("Incomplete (expected 2 coordinates)");
    }
    let x = Position::world_part(r, false, true)?;
    if !r.eat(' ') {
        return r.error_at(start, "Incomplete (expected 2 coordinates)");
    }
    r.suggest(r.at, ["~"]);
    Ok([x, Position::world_part(r, false, true)?])
}

pub fn parse(r: &mut Reader) -> Parse<ForceloadCmd> {
    r.space()?;
    match r.literal(&["add", "query", "remove"])? {
        "query" => Ok(ForceloadCmd::Query(if r.more()? { Some(column(r)?) } else { None })),
        word => {
            r.space()?;
            if word == "remove" {
                r.suggest(r.at, ["all"]);
                if r.rest().starts_with("all") {
                    r.literal(&["all"])?;
                    return Ok(ForceloadCmd::RemoveAll);
                }
            }
            let from = column(r)?;
            let to = if r.more()? { Some(column(r)?) } else { None };
            Ok(if word == "add" { ForceloadCmd::Add(from, to) } else { ForceloadCmd::Remove(from, to) })
        }
    }
}

/// `ColumnPosArgument.getColumnPos`.
fn resolve([x, z]: ColumnPos, source: &Source) -> (i32, i32) {
    (x.get(source.pos.x).floor() as i32, z.get(source.pos.z).floor() as i32)
}

/// `ChunkPos.toString`.
fn chunk(c: (i32, i32)) -> String {
    format!("[{}, {}]", c.0, c.1)
}

/// `ChunkPos.pack`, the order `/forceload query` lists chunks in.
fn packed(&(x, z): &(i32, i32)) -> i64 {
    (i64::from(z) << 32) | i64::from(x as u32)
}

impl Server<'_> {
    pub(super) fn forceload(&mut self, source: &Source, cmd: &ForceloadCmd) -> Result<i32, String> {
        let level = self.source_level(source)?;
        let dim = dimension_id(self.levels[level].dimension);
        match *cmd {
            ForceloadCmd::Query(Some(pos)) => {
                let (x, z) = resolve(pos, source);
                let c = (x >> 4, z >> 4);
                if self.levels[level].world.forced.contains(&c) {
                    self.say(format!("Chunk at {} in {dim} is marked for force loading", chunk(c)));
                    Ok(1)
                } else {
                    Err(format!("Chunk at {} in {dim} is not marked for force loading", chunk(c)))
                }
            }
            ForceloadCmd::Query(None) => {
                let mut list: Vec<(i32, i32)> = self.levels[level].world.forced.iter().copied().collect();
                list.sort_by_key(packed);
                let names = list.iter().map(|&c| chunk(c)).collect::<Vec<_>>().join(", ");
                match list.len() {
                    // v1.8 Track 6: `sendFailure`, not a throw: the command
                    // succeeds with 0.
                    0 => {
                        self.complain(format!("No force loaded chunks were found in {dim}"));
                        Ok(0)
                    }
                    1 => {
                        self.say(format!("A force loaded chunk was found in {dim} at: {names}"));
                        Ok(1)
                    }
                    n => {
                        self.say(format!("{n} force loaded chunks were found in {dim} at: {names}"));
                        Ok(n as i32)
                    }
                }
            }
            ForceloadCmd::RemoveAll => {
                self.levels[level].world.forced.clear();
                self.say(format!("Unmarked all force loaded chunks in {dim}"));
                Ok(0)
            }
            ForceloadCmd::Add(from, to) | ForceloadCmd::Remove(from, to) => {
                let add = matches!(cmd, ForceloadCmd::Add(..));
                let (a, b) = (resolve(from, source), resolve(to.unwrap_or(from), source));
                let (min_x, min_z, max_x, max_z) = (a.0.min(b.0), a.1.min(b.1), a.0.max(b.0), a.1.max(b.1));
                if min_x < -30_000_000 || min_z < -30_000_000 || max_x >= 30_000_000 || max_z >= 30_000_000 {
                    return Err("That position is out of this world!".into());
                }
                let (c0, c1) = ((min_x >> 4, min_z >> 4), (max_x >> 4, max_z >> 4));
                let count = (i64::from(c1.0 - c0.0) + 1) * (i64::from(c1.1 - c0.1) + 1);
                if count > MOST_CHUNKS {
                    return Err(format!(
                        "Too many chunks in the specified area (maximum {MOST_CHUNKS}, but specified {count})"
                    ));
                }
                let forced = &mut self.levels[level].world.forced;
                let mut changed = Vec::new();
                for x in c0.0..=c1.0 {
                    for z in c0.1..=c1.1 {
                        let done = if add { forced.insert((x, z)) } else { forced.remove(&(x, z)) };
                        if done {
                            changed.push((x, z));
                        }
                    }
                }
                // `CommandResponseTracker.sendFeedback`.
                match (changed.as_slice(), add) {
                    ([], true) => return Err("No chunks were marked for force loading".into()),
                    ([], false) => return Err("No chunks were removed from force loading".into()),
                    ([one], true) => self.say(format!("Marked chunk {} in {dim} to be force loaded", chunk(*one))),
                    ([one], false) => self.say(format!("Unmarked chunk {} in {dim} for force loading", chunk(*one))),
                    (many, true) => self.say(format!(
                        "Marked {} chunks in {dim} from {} to {} to be force loaded",
                        many.len(),
                        chunk(c0),
                        chunk(c1)
                    )),
                    (many, false) => self.say(format!(
                        "Unmarked {} chunks in {dim} from {} to {} for force loading",
                        many.len(),
                        chunk(c0),
                        chunk(c1)
                    )),
                }
                Ok(changed.len() as i32)
            }
        }
    }
}
