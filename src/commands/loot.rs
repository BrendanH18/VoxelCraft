//! v1.6 Track 3: `/loot` (`LootCommand`): drops from a loot table, a
//! fishing roll, a kill or a mined block, given to players, put in a
//! container or an entity's slots, or spawned in the world.

use glam::IVec3;

use super::items::{ArgOf, resource_or_id};
use super::loot_env::PackRoll;
use super::reader::{Parse, Position, Reader};
use super::selector::{ENTITIES, ENTITY, PLAYERS, Selector};
use super::{Server, Source, Target};
use crate::entity::equipment::Slot;
use crate::entity::targets::Key;
use crate::inventory::Stack;
use crate::loot_data::table::Table;
use crate::loot_data::{full_id, slot};

/// Java's highest slot id (`horse.14`, 500 + 14; `SlotRanges`).
const LAST_SLOT_ID: i32 = 514;

#[derive(Clone, Debug)]
pub enum LootTarget {
    /// `replace entity <entities> <slot> [<count>]`.
    ReplaceEntity(Selector, i32, Option<i32>),
    /// `replace block <pos> <slot> [<count>]`.
    ReplaceBlock(Position, i32, Option<i32>),
    Insert(Position),
    Give(Selector),
    Spawn(Position),
}

/// The tool a `fish` or `mine` source uses.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Tool {
    /// None given: an empty stack.
    Empty,
    Item(Stack),
    MainHand,
    OffHand,
}

#[derive(Clone, Debug)]
pub enum LootSource {
    Fish(ArgOf<Table>, Position, Tool),
    Loot(ArgOf<Table>),
    Kill(Selector),
    Mine(Position, Tool),
}

#[derive(Clone, Debug)]
pub struct LootCmd {
    pub target: LootTarget,
    pub source: LootSource,
}

pub fn parse(r: &mut Reader) -> Parse<LootCmd> {
    r.space()?;
    let target = match r.literal(&["give", "insert", "replace", "spawn"])? {
        "give" => {
            r.space()?;
            LootTarget::Give(Selector::parse(r, PLAYERS)?)
        }
        "insert" => {
            r.space()?;
            LootTarget::Insert(Position::parse(r, false, true)?)
        }
        "spawn" => {
            r.space()?;
            LootTarget::Spawn(Position::parse(r, true, false)?)
        }
        _ => {
            r.space()?;
            let entity = r.literal(&["block", "entity"])? == "entity";
            r.space()?;
            let holder = if entity { Err(Selector::parse(r, ENTITIES)?) } else { Ok(Position::parse(r, false, true)?) };
            r.space()?;
            let slot = single_slot(r)?;
            r.space()?;
            // `[<count>]`: a number here, else the source's word.
            let count = if r.peek().is_some_and(|c| c.is_ascii_digit() || c == '-') {
                let n = r.int(0, i32::MAX)?;
                r.space()?;
                Some(n)
            } else {
                None
            };
            match holder {
                Ok(pos) => LootTarget::ReplaceBlock(pos, slot, count),
                Err(selector) => LootTarget::ReplaceEntity(selector, slot, count),
            }
        }
    };
    if !matches!(target, LootTarget::ReplaceBlock(..) | LootTarget::ReplaceEntity(..)) {
        r.space()?;
    }
    let source = match r.literal(&["fish", "kill", "loot", "mine"])? {
        "fish" => {
            r.space()?;
            let table = resource_or_id(r, Table::parse)?;
            r.space()?;
            let pos = Position::parse(r, false, true)?;
            LootSource::Fish(table, pos, tool(r)?)
        }
        "loot" => {
            r.space()?;
            LootSource::Loot(resource_or_id(r, Table::parse)?)
        }
        "kill" => {
            r.space()?;
            LootSource::Kill(Selector::parse(r, ENTITY)?)
        }
        _ => {
            r.space()?;
            let pos = Position::parse(r, false, true)?;
            LootSource::Mine(pos, tool(r)?)
        }
    };
    Ok(LootCmd { target, source })
}

/// `SlotArgument`: one slot by name.
fn single_slot(r: &mut Reader) -> Parse<i32> {
    let start = r.at;
    if r.offers(start) {
        r.suggest(start, slot::names());
    }
    let name = r.token();
    match slot::range(name) {
        None => r.error_at(start, format!("Unknown slot '{name}'")),
        Some(slots) if slots.len() != 1 => r.error_at(start, format!("Only single slots allowed: got '{name}'")),
        Some(slots) => Ok(slots[0]),
    }
}

/// `[<tool>|mainhand|offhand]`.
fn tool(r: &mut Reader) -> Parse<Tool> {
    if !r.more()? {
        return Ok(Tool::Empty);
    }
    r.suggest(r.at, ["mainhand", "offhand"]);
    let word = r.rest().split(char::is_whitespace).next().unwrap_or("");
    if word == "mainhand" || word == "offhand" {
        r.at += word.len();
        return Ok(if word == "mainhand" { Tool::MainHand } else { Tool::OffHand });
    }
    let mut stack = super::parse::item(r)?;
    stack.count = 1;
    Ok(Tool::Item(stack))
}

/// `ItemStack.getDisplayName` as chat shows it.
fn display(stack: Option<&Stack>) -> String {
    match stack {
        Some(s) => format!("[{}]", super::run::item_name(s)),
        None => "[Air]".into(),
    }
}

impl Server<'_> {
    pub(super) fn loot(&mut self, source: &Source, cmd: &LootCmd) -> Result<i32, String> {
        let (drops, table) = self.drops(source, &cmd.source)?;
        let used = self.place_drops(source, &cmd.target, &drops)?;
        // `CommandResponseTracker.sendFeedback`: one drop by name, else a count.
        let from = table.map_or(String::new(), |t| format!(" from loot table {t}"));
        let line = match used.as_slice() {
            [one] => format!("Dropped {} {}{from}", one.map_or(0, |s| s.count), display(one.as_ref())),
            many => format!("Dropped {} items{from}", many.len()),
        };
        self.answer(line);
        Ok(used.len() as i32)
    }

    /// The source's drops, and the table named in the feedback (`kill` and
    /// `mine` name theirs).
    fn drops(&mut self, source: &Source, from: &LootSource) -> Result<(Vec<Stack>, Option<String>), String> {
        match from {
            LootSource::Loot(table) => {
                let roll = PackRoll { this: source.entity, origin: source.pos, ..Default::default() };
                Ok((self.roll_table(source, table, roll)?, None))
            }
            LootSource::Fish(table, pos, tool) => {
                let level = self.source_level(source)?;
                let p = self.loaded_block(source, level, *pos)?;
                let tool = self.tool(source, *tool)?;
                let roll = PackRoll {
                    this: source.entity,
                    origin: p.as_dvec3() + 0.5,
                    tool: Some(tool),
                    ..Default::default()
                };
                Ok((self.roll_table(source, table, roll)?, None))
            }
            LootSource::Kill(selector) => {
                let target = self.target(selector, source)?;
                let kind = match target {
                    Target::Player(_) => None,
                    Target::Entity(l, Key::Mob(i)) => Some(self.levels[l].entities.mobs[i].kind),
                    Target::Entity(..) => return Err(format!("Entity {} has no loot table", self.name(target))),
                };
                // v1.13 Track 8: a custom mob's own table, where it has one.
                let custom = match target {
                    Target::Entity(l, Key::Mob(i)) => self.levels[l].entities.mobs[i].custom_def(),
                    _ => None,
                };
                let id = custom.and_then(|d| d.loot_table.clone()).unwrap_or_else(|| {
                    format!("minecraft:entities/{}", full_id(&self.type_of(target)).trim_start_matches("minecraft:"))
                });
                let roll = PackRoll {
                    this: Some(target),
                    killer: source.entity.filter(|&t| self.exists(t)),
                    kill: true,
                    origin: source.pos,
                    ..Default::default()
                };
                let drops = match (self.pack_table(&id), kind) {
                    (Some(table), _) => self.roll_pack_table(source, &table, &roll),
                    // A player's table is empty.
                    (None, None) => Vec::new(),
                    (None, Some(kind)) => {
                        kind.drops(&mut self.rng, 0).into_iter().map(|(item, n)| Stack::new(item, n)).collect()
                    }
                };
                Ok((split(drops), Some(id)))
            }
            LootSource::Mine(pos, tool) => {
                let level = self.source_level(source)?;
                let p = self.loaded_block(source, level, *pos)?;
                let block = self.levels[level].world.get_block(p).unwrap_or(crate::world::block::Block::AIR);
                let name = super::blocks::java_id(block);
                // `noLootTable()`: air and the fluids.
                if block == crate::world::block::Block::AIR || block.is_water() || block.is_lava() {
                    return Err(format!("Block {} has no loot table", crate::entity::targets::title_case(name)));
                }
                let id = crate::mods::content::loot_table(block).unwrap_or_else(|| super::blocks::loot_table(block));
                let tool = self.tool(source, *tool)?;
                let drops = match self.pack_table(&id) {
                    Some(table) => {
                        let roll = PackRoll {
                            this: source.entity,
                            origin: p.as_dvec3() + 0.5,
                            tool: Some(tool),
                            block: Some(p),
                            ..Default::default()
                        };
                        self.roll_pack_table(source, &table, &roll)
                    }
                    None => {
                        let keep = self.rules.bool("block_drops");
                        let world = &mut *self.levels[level].world;
                        let before = world.drops.len();
                        world.set_tile_drops(true);
                        world.spill_with_item(p, block, tool);
                        world.set_tile_drops(keep);
                        world.drops.drain(before..).map(|(_, s)| s).collect()
                    }
                };
                Ok((split(drops), Some(id)))
            }
        }
    }

    /// v1.7 Track 1: `AdvancementRewards.grant`'s loot and function for
    /// player `player`: each loot table rolled with the player as `this`
    /// at its position (`ADVANCEMENT_REWARD`), the items added to its
    /// inventory with the pickup sound, and the rest dropped as the player
    /// drops items, with no pickup delay and for that player alone (v1.8
    /// Track 1), then the function run as the player, silent, at level 2.
    pub fn advancement_rewards(&mut self, player: usize, rewards: &crate::advancement::Rewards) {
        if player >= self.players.len() {
            return;
        }
        let source = self.source(player, super::PermissionLevel::Gamemasters);
        let roll = PackRoll { this: Some(Target::Player(player)), origin: source.pos, ..Default::default() };
        for id in &rewards.loot {
            let drops = match self.roll_table(&source, &ArgOf::Id(id.clone()), roll) {
                Ok(d) => d,
                Err(e) => {
                    log::warn!("Advancement reward loot table {id}: {e}");
                    continue;
                }
            };
            for stack in drops {
                let session = &mut *self.players[player].session;
                let over = session.inventory.add_stack(stack);
                // `Inventory.add`: true when it all went in, and for a
                // player with infinite materials (creative), who loses the
                // rest.
                if over == 0 || session.mode.is_creative() {
                    self.reward_pickup_sound(player, source.dimension);
                    continue;
                }
                let (id, eye, dir) = (session.id, session.player.eye(), session.player.forward().as_dvec3());
                if let Some(level) = self.player_level(player) {
                    self.levels[level].entities.drop_reward(Stack { count: over, ..stack }, eye, dir, id);
                }
            }
        }
        if let Some(f) = &rewards.function {
            self.run_function_as(f, player);
        }
    }

    /// v1.8 Track 1: `AdvancementRewards.grant`'s `ITEM_PICKUP` at the
    /// player (`level.playSound(null, ..)`: players source, volume 0.2,
    /// pitch `((r - r) * 0.7 + 1) * 2`), for every player in the 16 blocks
    /// such a quiet sound reaches.
    fn reward_pickup_sound(&mut self, player: usize, dimension: crate::world::terrain::Dimension) {
        let pos = self.players[player].session.player.pos;
        let pitch = ((self.rng.next_f32() - self.rng.next_f32()) * 0.7 + 1.0) * 2.0;
        let played = super::PlayedSound { sound: "entity.item.pickup".into(), source: 7, pos, volume: 0.2, pitch };
        for (i, p) in self.players.iter().enumerate() {
            if self.in_level(Target::Player(i), dimension) && p.session.player.pos.distance_squared(pos) < 16.0 * 16.0 {
                self.outputs.push(super::Output::Sound(p.session.id, played.clone()));
            }
        }
    }

    fn pack_table(&self, id: &str) -> Option<std::sync::Arc<Table>> {
        self.loot.registries.and_then(|r| r.loot_tables.get(id)).cloned()
    }

    /// A `ResourceOrIdArgument` loot table rolled: a data pack's (or an
    /// inline one), else the game's own.
    fn roll_table(&mut self, source: &Source, table: &ArgOf<Table>, roll: PackRoll) -> Result<Vec<Stack>, String> {
        let id = match table {
            ArgOf::Inline(t) => return Ok(self.roll_pack_table(source, t, &roll)),
            ArgOf::Id(id) => id,
        };
        if let Some(t) = self.pack_table(id) {
            return Ok(self.roll_pack_table(source, &t, &roll));
        }
        let active = self.sequence_level()?;
        if id == FISHING {
            let level = self.level_of(source.dimension).unwrap_or(active);
            let p = roll.origin.floor().as_ivec3();
            let jungle = self.levels[level].world.generator.shape == crate::world::terrain::Dimension::Overworld
                && self.levels[level].world.biome_at(p).is_jungle();
            let world = &mut *self.levels[active].world;
            let seed = world.generator.seed;
            let mut rng = *world.loot_sequences.get(seed, FISHING);
            // No hook: `fishing_hook{in_open_water}` fails, so no treasure.
            let ctx = crate::entity::CatchContext { open_water: false, jungle };
            let caught = crate::entity::roll_catch(&mut rng, 0, ctx);
            *world.loot_sequences.get(seed, FISHING) = rng;
            return Ok(caught.into_iter().collect());
        }
        if let Some(key) = crate::world::loot::builtin_table_key(id) {
            // The server keeps the sequence and map numbers on its active
            // world. Explorer searches and conditions use the source level.
            let level = self.level_of(source.dimension).unwrap_or(active);
            let seed = self.levels[active].world.generator.seed;
            let mut rng = *self.levels[active].world.loot_sequences.get(seed, id);
            let mut maps = std::mem::take(&mut self.levels[active].world.maps);
            let packs = crate::datapack::active::active();
            let items = self.with_roll_context(source, &roll, &mut rng, |ctx| {
                let generator = &self.levels[level].world.generator;
                let at = roll.origin.floor().as_ivec3();
                crate::world::loot::roll_items_in(&key, ctx, packs.as_deref(), &mut |s| {
                    maps.explorer_stack(generator, at, s, 50)
                })
            });
            self.levels[active].world.maps = maps;
            *self.levels[active].world.loot_sequences.get(seed, id) = rng;
            return Ok(items);
        }
        // v1.8 Track 1: Java's other built-in tables (blocks, mobs,
        // gameplay), rolled as data with the command's context.
        match crate::loot_data::builtin::referenced(id) {
            Some(t) => Ok(self.roll_pack_table(source, t, &roll)),
            None => Err(format!("Can't find element '{id}' in registry 'minecraft:loot_table'")),
        }
    }

    /// `getSourceHandItem`, or the given tool.
    fn tool(&self, source: &Source, tool: Tool) -> Result<Option<Stack>, String> {
        let slot = match tool {
            Tool::Empty => return Ok(None),
            Tool::Item(s) => return Ok(Some(s)),
            Tool::MainHand => Slot::MainHand,
            Tool::OffHand => Slot::OffHand,
        };
        let Some(t) = source.entity.filter(|&t| self.exists(t)) else {
            return Err("An entity is required to run this command here".into());
        };
        match t {
            Target::Player(i) => {
                let p = &self.players[i];
                let inv = &p.session.inventory;
                Ok(if slot == Slot::MainHand { inv.slots[p.selected] } else { inv.offhand })
            }
            Target::Entity(l, Key::Mob(i)) => Ok(self.levels[l].entities.mobs[i].equipment.get(slot).copied()),
            Target::Entity(..) => Err("Entity can't hold any items".into()),
        }
    }

    /// The target's part: the drops it used, one per `track`.
    fn place_drops(
        &mut self,
        source: &Source,
        target: &LootTarget,
        drops: &[Stack],
    ) -> Result<Vec<Option<Stack>>, String> {
        let mut used = Vec::new();
        // v1.13: a mod pays for each copy (`slot_set` counts those it puts).
        let copies = |n: usize| move || n as u64 * drops.iter().map(super::run::stack_work).sum::<u64>();
        match target {
            LootTarget::Give(selector) => {
                let players = self.players(selector, source)?;
                self.mod_pays(copies(players.len()))?;
                for drop in drops {
                    for &i in &players {
                        let session = &mut *self.players[i].session;
                        // `Inventory.add`: leftovers are lost.
                        let over = session.inventory.add_stack(*drop);
                        if over < drop.count || session.mode.is_creative() {
                            used.push(Some(*drop));
                        }
                    }
                }
            }
            LootTarget::Insert(pos) => {
                let (level, p) = self.container_at(source, *pos)?;
                let size = self.container_size(level, p).unwrap_or(0);
                self.mod_pays(copies(1))?;
                for drop in drops {
                    let Some(chest) = self.levels[level].world.chest_mut(p) else { break };
                    if distribute(&mut chest.slots[..size], *drop) {
                        used.push(Some(*drop));
                    }
                }
            }
            LootTarget::ReplaceBlock(pos, start, count) => {
                let (level, p) = self.container_at(source, *pos)?;
                let size = self.container_size(level, p).unwrap_or(0) as i32;
                if !(0..size).contains(start) {
                    return Err(format!("The target does not have slot {start}"));
                }
                let owner = super::items::Owner::Block(level, p);
                // Slots past the container's last are `SlotAccess.NULL`:
                // nothing to do there, however large the count.
                for i in 0..count.unwrap_or(drops.len() as i32).min(size - start) {
                    let item = drops.get(i as usize).copied();
                    if self.slot_set(owner, start + i, item) {
                        used.push(item);
                    }
                }
            }
            LootTarget::ReplaceEntity(selector, start, count) => {
                for t in self.targets(selector, source)? {
                    let owner = super::items::Owner::Entity(t);
                    // No entity has a slot past Java's highest id, so a larger
                    // count stops there rather than counting on.
                    for i in 0..count.unwrap_or(drops.len() as i32).min(LAST_SLOT_ID + 1 - start) {
                        let item = drops.get(i as usize).copied();
                        if self.slot_exists(owner, start + i) && self.slot_set(owner, start + i, item) {
                            used.push(item);
                        }
                    }
                }
            }
            LootTarget::Spawn(pos) => {
                let level = self.source_level(source)?;
                let at = pos.resolve(&self.at(source));
                self.mod_pays(copies(1))?;
                for drop in drops {
                    self.pop_item(level, at, *drop, None, crate::entity::item::PICKUP_DELAY);
                    used.push(Some(*drop));
                }
            }
        }
        Ok(used)
    }

    /// `BlockItemAccessor.getContainer` for a target.
    fn container_at(&self, source: &Source, pos: Position) -> Result<(usize, IVec3), String> {
        let level = self.source_level(source)?;
        let p = self.loaded_block(source, level, pos)?;
        if self.container_size(level, p).is_none() {
            return Err(format!("Target position {}, {}, {} is not a container", p.x, p.y, p.z));
        }
        Ok((level, p))
    }
}

const FISHING: &str = "minecraft:gameplay/fishing";

/// `getRandomItems`: stacks split to their size.
fn split(drops: Vec<Stack>) -> Vec<Stack> {
    let mut out = Vec::new();
    for mut s in drops {
        let max = s.max().max(1);
        while s.count > max {
            out.push(Stack { count: max, ..s });
            s.count -= max;
        }
        if s.count > 0 {
            out.push(s);
        }
    }
    out
}

/// `distributeToContainer`: into the first empty slot, merging into equal
/// stacks before it; whether anything changed (a merge into a full stack
/// counts, as in Java).
fn distribute(slots: &mut [Option<Stack>], mut stack: Stack) -> bool {
    let mut changed = false;
    for slot in slots.iter_mut() {
        if stack.count == 0 {
            break;
        }
        match slot {
            None => {
                *slot = Some(stack);
                return true;
            }
            Some(current) if current.count <= current.max() && current.stacks_with(&stack) => {
                let space = stack.max().saturating_sub(current.count);
                let n = stack.count.min(space);
                stack.count -= n;
                current.count += n;
                changed = true;
            }
            Some(_) => {}
        }
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::item::Item;

    #[test]
    fn distribute_merges_then_fills() {
        let mut slots = [Some(Stack::new(Item::STICK, 60)), None, Some(Stack::new(Item::STICK, 1))];
        assert!(distribute(&mut slots, Stack::new(Item::STICK, 10)));
        assert_eq!(slots[0].unwrap().count, 64);
        assert_eq!(slots[1].unwrap().count, 6);
        assert_eq!(slots[2].unwrap().count, 1, "the empty slot ends it");
        let mut full = [Some(Stack::new(Item::STICK, 64))];
        assert!(distribute(&mut full, Stack::new(Item::STICK, 1)), "a full stack still counts as changed");
    }

    #[test]
    fn split_keeps_stack_sizes() {
        let out = split(vec![Stack::new(Item::ENDER_PEARL, 40)]);
        assert_eq!(out.iter().map(|s| s.count).collect::<Vec<_>>(), [16, 16, 8]);
    }
}
