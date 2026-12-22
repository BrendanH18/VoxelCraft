//! v1.13 Track 1: how saves name the mods' blocks and items, and the
//! placeholders for what isn't installed (docs/saves.md, "Blocks and items
//! of mods").
//!
//! A mod's numbers are this run's, so nothing on disk holds one. A chunk
//! record lists full state names, `gems:lamp[facing=north,lit=true]`. The
//! text records of falling blocks, moving pistons and carried blocks, whose
//! fields are split at `,` `;` `|` and `:`, hold a token without any of
//! them: `gems.lamp/facing.north/lit.true`. A stack's token is the same
//! without properties: `gems.ruby`.
//!
//! A block name nothing registered takes a state from the top of the mods'
//! range, one per name, for as long as the game runs. When they run out the
//! cell holds [`UNNAMED`] and its name goes beside the chunk ([`Unnamed`]),
//! so it is still written back. An item needs no number of its own: it is
//! [`MISSING_ITEM`](super::MISSING_ITEM), and the stack's components keep
//! the name.

use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use rustc_hash::FxHashMap;

use super::{FIRST_STATE, LAST_STATE, MISSING_ITEM, STATES, define, owns_state, registry};
use crate::item::Item;
use crate::world::block::{Block, STATE_CAPACITY};
use crate::world::chunk::CHUNK_VOLUME;

/// The placeholder whose name is kept beside the chunk: what every cell gets
/// once the placeholder states have run out.
pub const UNNAMED: Block = Block(LAST_STATE);

/// Placeholder states only [`Keep::Loose`] may take, so that a world whose
/// chunks used up the rest can still load a falling block.
const KEPT_FOR_LOOSE: usize = 16;

/// A run's block id in a version 2 chunk record that names entry
/// `id - NAMED` of the record's list.
pub const NAMED: u16 = 0x8000;
const _: () = assert!(STATE_CAPACITY <= NAMED as usize && CHUNK_VOLUME <= NAMED as usize);

/// The names of a chunk's [`UNNAMED`] cells, by cell index, in order.
pub type Names = Arc<Vec<(u16, Arc<str>)>>;
/// [`Names`], or `None` for nearly every chunk.
pub type Unnamed = Option<Names>;

/// The namespace of what no mod wrote: numbers of the mods' range found in
/// a save, which no version of the game puts there.
const NOBODY: &str = "voxelcraft";
const NO_NAME: &str = "voxelcraft:unknown_block";
const NO_ITEM: &str = "voxelcraft:unknown_item";
/// More than the longest name a definition can lead to.
const MAX_STATE_NAME: usize = 512;

/// A placeholder block state.
struct Missing {
    /// `gems:lamp[facing=north,lit=true]`.
    name: &'static str,
    /// `gems:lamp`.
    id: &'static str,
}

/// The placeholders handed out, by state. Read without a lock.
static MISSING: [OnceLock<Missing>; STATES] = [const { OnceLock::new() }; STATES];

#[derive(Default)]
struct Pool {
    states: FxHashMap<&'static str, Block>,
    told: bool,
}

static POOL: Mutex<Option<Pool>> = Mutex::new(None);

/// What a block name is read for.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Keep {
    /// A cell of a chunk, whose name can be kept beside it.
    Cell,
    /// A block that is its own record: falling, pushed or carried.
    Loose,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum NameError {
    /// Not a name the game writes.
    Malformed,
    /// It would need a placeholder, and none is left.
    NoneLeft,
}

/// A block name taken apart: the id, and the properties sorted by name.
struct Parsed<'a> {
    id: &'a str,
    properties: Vec<(&'a str, &'a str)>,
}

/// Whether `space:path` can be the id of a mod's block or item.
fn valid_id(space: &str, path: &str) -> bool {
    (define::valid_mod_id(space) || space == NOBODY) && define::valid_name(path)
}

fn parse(name: &str) -> Option<Parsed<'_>> {
    if name.len() > MAX_STATE_NAME {
        return None;
    }
    let (id, list) = match name.split_once('[') {
        Some((id, rest)) => (id, rest.strip_suffix(']')?),
        None => (name, ""),
    };
    let (space, path) = id.split_once(':')?;
    if !valid_id(space, path) {
        return None;
    }
    let mut properties = Vec::new();
    for pair in list.split(',').filter(|_| !list.is_empty()) {
        let (key, value) = pair.split_once('=')?;
        if !define::valid_word(key) || !define::valid_word(value) || properties.iter().any(|(k, _)| *k == key) {
            return None;
        }
        properties.push((key, value));
    }
    properties.sort_unstable();
    Some(Parsed { id, properties })
}

fn write_name(id: &str, properties: &[(&str, &str)]) -> String {
    let mut sorted = properties.to_vec();
    sorted.sort_unstable();
    let list: Vec<String> = sorted.iter().map(|(k, v)| format!("{k}={v}")).collect();
    if list.is_empty() { id.to_owned() } else { format!("{id}[{}]", list.join(",")) }
}

fn missing(b: Block) -> Option<&'static Missing> {
    if !owns_state(b.0) {
        return None;
    }
    MISSING[usize::from(b.0 - FIRST_STATE)].get()
}

/// Whether `b` stands for a block of a mod that isn't installed.
pub fn is_missing(b: Block) -> bool {
    owns_state(b.0) && registry::block_type(b).is_none()
}

/// The id of a block of the mods' range, `gems:ruby_ore`, installed or not.
/// `None` for the game's own blocks and a placeholder without a name.
pub fn block_id(b: Block) -> Option<&'static str> {
    registry::block_type(b).map(|t| t.id).or_else(|| missing(b).map(|m| m.id))
}

/// The id of a placeholder a world may hold: one handed out for a name, or
/// [`UNNAMED`]. `None` for every other state, one not handed out included.
pub fn missing_id(b: Block) -> Option<&'static str> {
    missing(b).map(|m| m.id).or_else(|| (b == UNNAMED).then_some(NO_NAME))
}

/// The name a save gives a state of the mods' range.
pub fn state_name(b: Block) -> Option<String> {
    if !owns_state(b.0) {
        return None;
    }
    if let Some(ty) = registry::block_type(b) {
        return Some(write_name(ty.id, &registry::properties(b)));
    }
    Some(missing(b).map_or(NO_NAME, |m| m.name).to_owned())
}

/// The state a save's name means now: the installed block, with the
/// properties it still has set as they were and its defaults for the rest,
/// or a placeholder that keeps the whole name.
pub fn state_from_name(name: &str, keep: Keep) -> Result<Block, NameError> {
    let parsed = parse(name).ok_or(NameError::Malformed)?;
    if let Some(ty) = registry::find_block(parsed.id) {
        let set = |b: Block, (key, value): &(&str, &str)| registry::with_property(b, key, value).unwrap_or(b);
        return Ok(parsed.properties.iter().fold(ty.default_state(), set));
    }
    placeholder(&write_name(parsed.id, &parsed.properties), keep)
}

/// The placeholder for `name`, which is in the order [`write_name`] gives.
fn placeholder(name: &str, keep: Keep) -> Result<Block, NameError> {
    // Numbering is settled from here on: the states below the placeholders
    // are the registered ones.
    registry::seal();
    let mut pool = POOL.lock().unwrap_or_else(PoisonError::into_inner);
    let pool = pool.get_or_insert_with(Pool::default);
    if let Some(&b) = pool.states.get(name) {
        return Ok(b);
    }
    // All but the last state, which is `UNNAMED`.
    let room = STATES - 1 - registry::states_used();
    let room = if keep == Keep::Cell { room.saturating_sub(KEPT_FOR_LOOSE) } else { room };
    let used = pool.states.len();
    if used >= room {
        if !pool.told {
            pool.told = true;
            log::warn!(
                "{used} kinds of block belong to mods that aren't installed, more than there are placeholders for: the \
                 rest look alike, and keep their names in the save"
            );
        }
        return Err(NameError::NoneLeft);
    }
    let index = STATES - 2 - used;
    let name: &'static str = Box::leak(name.to_owned().into_boxed_str());
    let id = name.split_once('[').map_or(name, |(id, _)| id);
    // The lock is held and `used` only grows, so the slot is empty.
    let _ = MISSING[index].set(Missing { name, id });
    let b = Block(FIRST_STATE + index as u16);
    pool.states.insert(name, b);
    Ok(b)
}

/// The names given to placeholder blocks in this run, for the game to list.
pub fn missing_blocks() -> Vec<&'static str> {
    let pool = POOL.lock().unwrap_or_else(PoisonError::into_inner);
    let mut names: Vec<&'static str> = pool.iter().flat_map(|p| p.states.keys().copied()).collect();
    names.sort_unstable();
    names
}

/// Whether some block found no placeholder left in this run. Its name is
/// kept, but the game can't tell it from the others.
pub fn placeholders_ran_out() -> bool {
    POOL.lock().unwrap_or_else(PoisonError::into_inner).as_ref().is_some_and(|p| p.told)
}

/// What a raw number from a save means. The mods' range is never written as
/// numbers, so one there isn't any mod's block, whatever is installed.
pub fn block_from_number(id: u16) -> Block {
    if !owns_state(id) {
        return Block(id);
    }
    placeholder(&format!("{NOBODY}:state_{id}"), Keep::Cell).unwrap_or(UNNAMED)
}

/// `b` for a text record: its number, as ever, or a mod block's token.
pub fn block_text(b: Block) -> String {
    match state_name(b) {
        None => b.0.to_string(),
        Some(name) => token(&name),
    }
}

fn token(name: &str) -> String {
    let (id, list) = name.split_once('[').unwrap_or((name, ""));
    let mut out = id.replacen(':', ".", 1);
    for pair in list.trim_end_matches(']').split(',').filter(|p| !p.is_empty()) {
        out.push('/');
        out.push_str(&pair.replacen('=', ".", 1));
    }
    out
}

/// Reads [`block_text`]. `None` for text that is neither, and for a
/// placeholder when none is left.
pub fn block_from_text(text: &str) -> Option<Block> {
    if text.bytes().all(|b| b.is_ascii_digit()) {
        let id: u16 = text.parse().ok()?;
        return (usize::from(id) < STATE_CAPACITY).then(|| block_from_number(id));
    }
    let mut parts = text.split('/');
    let id = parts.next()?.replacen('.', ":", 1);
    let list: Option<Vec<String>> = parts.map(|p| p.split_once('.').map(|(k, v)| format!("{k}={v}"))).collect();
    let list = list?;
    let name = if list.is_empty() { id } else { format!("{id}[{}]", list.join(",")) };
    state_from_name(&name, Keep::Loose).ok()
}

/// The token of an item of the mods' ranges for a stack's text. A
/// [`MISSING_ITEM`] whose stack lost the name, which only a command can do,
/// has a name of its own.
pub fn item_token(item: Item) -> String {
    let block = || item.0.checked_sub(crate::item::BLOCK_ITEM_BASE).and_then(|id| block_id(Block(id)));
    id_token(registry::item_type(item).map(|t| t.id).or_else(block).unwrap_or(NO_ITEM))
}

/// The token of `gems:ruby`: `gems.ruby`.
pub fn id_token(id: &str) -> String {
    id.replacen(':', ".", 1)
}

/// The item a token names, or [`MISSING_ITEM`] with the id for its stack to
/// keep. `None` for text that is no token.
pub fn item_from_token(text: &str) -> Option<(Item, Option<String>)> {
    let (space, path) = text.split_once('.')?;
    if !valid_id(space, path) {
        return None;
    }
    let id = format!("{space}:{path}");
    Some(match registry::find_item(&id) {
        Some(item) => (item, None),
        None => (MISSING_ITEM, Some(id)),
    })
}

/// The id a broken or picked block of a missing mod gives its item:
/// `gems:lamp`, from the block or from the name kept beside its chunk.
pub fn id_of_name(name: &str) -> &str {
    name.split_once('[').map_or(name, |(id, _)| id)
}

/// Rewrites a chunk's runs (`u16` count, `u16` block state) for a version 2
/// record: the names of the mod states in it, in order of first appearance,
/// and the runs with [`NAMED`] ids for them. `None` when it holds none, so
/// that the record stays the one every version since 1.0 reads.
pub fn name_runs(runs: &[u8], unnamed: &Unnamed) -> Option<(Vec<String>, Vec<u8>)> {
    let split = |r: &[u8; 4]| (u16::from_le_bytes([r[0], r[1]]), u16::from_le_bytes([r[2], r[3]]));
    let runs = runs.as_chunks::<4>().0;
    if !runs.iter().any(|r| owns_state(split(r).1)) {
        return None;
    }
    let mut names: Vec<String> = Vec::new();
    let mut index: FxHashMap<String, u16> = FxHashMap::default();
    let mut by_state: FxHashMap<u16, u16> = FxHashMap::default();
    let mut out: Vec<u8> = Vec::with_capacity(runs.len() * 4);
    let mut last: Option<(u16, u16)> = None;
    let mut push = |n: u16, id: u16| match &mut last {
        Some((run, of)) if *of == id && *run <= u16::MAX - n => *run += n,
        _ => {
            if let Some((run, of)) = last.replace((n, id)) {
                out.extend_from_slice(&run.to_le_bytes());
                out.extend_from_slice(&of.to_le_bytes());
            }
        }
    };
    let mut intern = |name: String| {
        *index.entry(name).or_insert_with_key(|name| {
            names.push(name.clone());
            // At most one name a cell, and `CHUNK_VOLUME` is at most `NAMED`.
            NAMED + (names.len() - 1) as u16
        })
    };
    let mut cell = 0usize;
    for (n, id) in runs.iter().map(split) {
        if id == UNNAMED.0 {
            for at in cell..cell + usize::from(n) {
                let list = unnamed.as_deref().map_or(&[][..], Vec::as_slice);
                let found = list.binary_search_by_key(&at, |(c, _)| usize::from(*c)).ok();
                let name = found.map_or(NO_NAME, |i| &*list[i].1);
                push(1, intern(name.to_owned()));
            }
        } else if owns_state(id) {
            let of = *by_state
                .entry(id)
                .or_insert_with(|| intern(state_name(Block(id)).unwrap_or_else(|| NO_NAME.to_owned())));
            push(n, of);
        } else {
            push(n, id);
        }
        cell += usize::from(n);
    }
    if let Some((run, of)) = last {
        out.extend_from_slice(&run.to_le_bytes());
        out.extend_from_slice(&of.to_le_bytes());
    }
    Some((names, out))
}

/// The blocks of a version 2 record, in cell order, with the names of those
/// that found no placeholder. `None` when the names or runs are malformed.
pub fn read_named_runs(names: &[String], runs: &[u8]) -> Option<(Vec<Block>, Unnamed)> {
    enum Entry {
        State(Block),
        Beside(Arc<str>),
    }
    let entries: Option<Vec<Entry>> = names
        .iter()
        .map(|name| match state_from_name(name, Keep::Cell) {
            Ok(b) => Some(Entry::State(b)),
            Err(NameError::NoneLeft) => Some(Entry::Beside(name.as_str().into())),
            Err(NameError::Malformed) => None,
        })
        .collect();
    let entries = entries?;
    let (runs, []) = runs.as_chunks::<4>() else { return None };
    let mut blocks: Vec<Block> = Vec::with_capacity(CHUNK_VOLUME);
    let mut beside: Vec<(u16, Arc<str>)> = Vec::new();
    for run in runs {
        let n = usize::from(u16::from_le_bytes([run[0], run[1]]));
        let id = u16::from_le_bytes([run[2], run[3]]);
        let at = blocks.len();
        if n == 0 || at + n > CHUNK_VOLUME {
            return None;
        }
        let b = match id.checked_sub(NAMED) {
            None => block_from_number(id),
            Some(i) => match entries.get(usize::from(i))? {
                Entry::State(b) => *b,
                Entry::Beside(name) => {
                    beside.extend((at..at + n).map(|cell| (cell as u16, name.clone())));
                    UNNAMED
                }
            },
        };
        blocks.resize(at + n, b);
    }
    (blocks.len() == CHUNK_VOLUME).then(|| (blocks, (!beside.is_empty()).then(|| Arc::new(beside))))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_checked_and_put_in_one_order() {
        let name = |text: &str| parse(text).map(|p| write_name(p.id, &p.properties));
        assert_eq!(name("gems:ore").as_deref(), Some("gems:ore"));
        assert_eq!(name("gems:lamp[lit=true,facing=up]").as_deref(), Some("gems:lamp[facing=up,lit=true]"));
        for bad in [
            "",
            "ore",
            "minecraft:stone",
            "gems:",
            ":ore",
            "gems:Ore",
            "gems:ore[",
            "gems:ore[lit]",
            "gems:ore[lit=]",
            "gems:ore[lit=a,lit=b]",
            "gems:ore[lit=a]]",
            "gems:ore[a=b,]",
            "gems:o/re",
            "gems:o:re",
            "../x:ore",
            "gems:ore\n",
        ] {
            assert_eq!(name(bad), None, "{bad:?}");
        }
        assert_eq!(name(&format!("gems:{}", "a".repeat(65))), None);
    }

    #[test]
    fn a_missing_block_keeps_its_name_through_tokens_and_runs() {
        let lamp = state_from_name("lost_mod:lamp[lit=true,facing=up]", Keep::Cell).unwrap();
        assert!(is_missing(lamp) && block_id(lamp) == Some("lost_mod:lamp"));
        assert_eq!(state_name(lamp).as_deref(), Some("lost_mod:lamp[facing=up,lit=true]"));
        assert_eq!(state_from_name("lost_mod:lamp[facing=up,lit=true]", Keep::Loose), Ok(lamp));
        let text = block_text(lamp);
        assert_eq!(text, "lost_mod.lamp/facing.up/lit.true");
        assert_eq!(block_from_text(&text), Some(lamp));
        assert_eq!(block_text(Block::STONE), "1");
        assert_eq!(block_from_text("1"), Some(Block::STONE));
        for bad in ["", "-1", "1.5", "+1", "32768", "99999", "lost_mod.", "lost_mod.lamp/lit", "lost_mod.lamp/", "x y"]
        {
            assert_eq!(block_from_text(bad), None, "{bad:?}");
        }
    }

    /// A number of the range in an old record is nobody's block, and stays
    /// what it was through later saves.
    #[test]
    fn numbers_of_the_range_never_become_a_mods_block() {
        let b = block_from_number(FIRST_STATE);
        assert_ne!(b, Block(FIRST_STATE));
        assert_eq!(state_name(b).as_deref(), Some("voxelcraft:state_23373"));
        assert_eq!(block_from_number(FIRST_STATE - 1), Block(FIRST_STATE - 1));
        assert_eq!(block_from_number(LAST_STATE + 1), Block(LAST_STATE + 1));
    }

    fn runs(list: &[(u16, u16)]) -> Vec<u8> {
        list.iter().flat_map(|(n, id)| n.to_le_bytes().into_iter().chain(id.to_le_bytes())).collect()
    }

    #[test]
    fn runs_without_mod_blocks_are_left_alone() {
        assert_eq!(name_runs(&runs(&[(32768 - 5, 0), (5, 1)]), &None), None);
    }

    #[test]
    fn cells_without_a_placeholder_keep_their_names_beside_the_chunk() {
        let a: Arc<str> = "far:a".into();
        let b: Arc<str> = "far:b[lit=true]".into();
        let unnamed: Unnamed = Some(Arc::new(vec![(1, a.clone()), (2, a), (3, b)]));
        let full = CHUNK_VOLUME as u16;
        // Cell 4 was copied by a command, which can't copy the name.
        let (names, named) = name_runs(&runs(&[(1, 1), (4, UNNAMED.0), (full - 5, 0)]), &unnamed).unwrap();
        assert_eq!(names, ["far:a", "far:b[lit=true]", NO_NAME]);
        assert_eq!(named, runs(&[(1, 1), (2, NAMED), (1, NAMED + 1), (1, NAMED + 2), (full - 5, 0)]));
    }

    #[test]
    fn hostile_runs_and_names_are_refused() {
        let full = CHUNK_VOLUME as u16;
        let names = |n: &[&str]| n.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert!(read_named_runs(&names(&["lost_mod:ore"]), &runs(&[(full, NAMED)])).is_some());
        for (n, r) in [
            (vec!["lost_mod:ore"], runs(&[(full, NAMED + 1)])),
            (vec!["lost_mod:ore"], runs(&[(full, u16::MAX)])),
            (vec!["lost_mod:ore"], runs(&[(full - 1, NAMED)])),
            (vec!["lost_mod:ore"], runs(&[(full, NAMED), (1, NAMED)])),
            (vec!["lost_mod:ore"], runs(&[(0, NAMED), (full, 0)])),
            (vec!["lost_mod:ore"], vec![0; 7]),
            (vec!["lost mod:ore"], runs(&[(full, NAMED)])),
        ] {
            assert!(read_named_runs(&names(&n), &r).is_none(), "{n:?}");
        }
    }
}
