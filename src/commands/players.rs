//! v1.13 Track 13: the working parts of the commands that change one
//! player (`/give`, `/clear`, `/item`, `/gamemode`, `/experience`,
//! `/advancement`, `/spawnpoint`), and text components for players. The
//! commands do them for every target and say so; the mods' `player`
//! operations (`src/mods/ops/player.rs`) do them for one and say nothing.
//!
//! A player is named by its place in [`Server::players`].

use std::time::{SystemTime, UNIX_EPOCH};

use glam::IVec3;
use serde_json::Value;

use super::items::Owner;
use super::parse::{ItemTest, item_test};
use super::reader::Reader;
use super::run::BUDGET;
use super::{Output, SERVER_CALLER, Server, Source, Target, text};
use crate::advancement::{self, AdvancementId};
use crate::agent::PermissionLevel;
use crate::agent::command::XpChange;
use crate::inventory::Stack;
use crate::loot_data::slot;
use crate::mods::values;
use crate::rules::GameMode;
use crate::text::Text;
use crate::world::terrain::Dimension;

/// A text component read for a mod, not yet resolved for a reader.
pub struct ModText {
    component: text::Component,
    /// It has a score, selector or NBT, so each reader may see another.
    pub differs: bool,
}

/// What a mod's text may use up: entities tested, blocks, storages and
/// entities whose NBT is read, and bytes made.
pub struct TextLimits {
    pub tests: u64,
    pub reads: usize,
    pub bytes: usize,
}

/// What resolving a text took: entities tested, and NBT read.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TextWork {
    pub tests: u64,
    pub reads: u64,
}

fn differs(v: &Value) -> bool {
    match v {
        Value::Object(o) => o.iter().any(|(k, v)| matches!(k.as_str(), "score" | "selector" | "nbt") || differs(v)),
        Value::Array(list) => list.iter().any(differs),
        _ => false,
    }
}

/// The slots a slot range's name means for a player (`hotbar.0`,
/// `armor.*`), or `None` when it names none of a player's.
pub fn player_slots(name: &str) -> Option<Vec<i32>> {
    let slots: Vec<i32> = slot::range(name)?.into_iter().filter(|&i| player_slot_name(i).is_some()).collect();
    (!slots.is_empty()).then_some(slots)
}

/// Java's name for one of a player's slots.
pub fn player_slot_name(i: i32) -> Option<String> {
    Some(match i {
        0..=8 => format!("hotbar.{i}"),
        9..=35 => format!("inventory.{}", i - 9),
        200..=226 => format!("enderchest.{}", i - 200),
        98 => "weapon.mainhand".into(),
        99 => "weapon.offhand".into(),
        100 => "armor.feet".into(),
        101 => "armor.legs".into(),
        102 => "armor.chest".into(),
        103 => "armor.head".into(),
        499 => "player.cursor".into(),
        _ => return None,
    })
}

/// What `/clear` takes for its items: an id, a `#tag` or `*`, with or
/// without `[…]` component tests.
pub fn read_item_test(text: &str) -> Result<ItemTest, String> {
    let mut r = Reader::new(text, &[]);
    let test = item_test(&mut r).map_err(|e| e.message)?;
    if r.done() { Ok(test) } else { Err(format!("\"{text}\" isn't an item, a tag or a test of one")) }
}

impl Server<'_> {
    /// `/give`: `count` of `stack` into the inventory. Returns what didn't
    /// fit, in stacks.
    pub fn add_items(&mut self, i: usize, stack: Stack, count: i32) -> Vec<Stack> {
        let size = i32::from(stack.item.max_stack());
        let mut left = count;
        let mut over = Vec::new();
        while left > 0 {
            let part = left.min(size);
            left -= part;
            let n = self.players[i].session.inventory.add_stack(Stack { count: part as u8, ..stack });
            if n > 0 {
                over.push(Stack { count: n, ..stack });
            }
        }
        over
    }

    /// `/give`'s dropped items: on the ground round the player. False, with
    /// nothing dropped, when the player's level isn't loaded.
    pub fn scatter_at(&mut self, i: usize, stacks: Vec<Stack>) -> bool {
        let pos = self.players[i].session.player.pos;
        let Some(entities) = self.home(i) else { return false };
        stacks.into_iter().for_each(|s| entities.scatter(s, pos));
        true
    }

    /// Throws what a closed screen gave back and the inventory couldn't
    /// hold. A player between levels keeps it until there is ground.
    pub fn drop_overflow(&mut self, i: usize) {
        if let Some(level) =
            self.player_level(i).filter(|&l| self.in_level(Target::Player(i), self.levels[l].dimension))
        {
            self.players[i].session.drop_overflow(self.levels[level].entities);
        }
    }

    /// `/clear`'s `clearOrCountMatchingItems`: takes up to `most` (`None`
    /// all, 0 only counts) of what matches out of the inventory, the armor,
    /// the off hand and the cursor. Returns how many it took, or counted.
    pub fn take_items(&mut self, i: usize, matches: impl Fn(&Stack) -> bool, most: Option<i32>) -> i32 {
        let inv = &mut self.players[i].session.inventory;
        let mut left = most.unwrap_or(i32::MAX);
        let mut total = 0;
        let slots = inv.slots.iter_mut().chain(&mut inv.armor).chain([&mut inv.offhand, &mut inv.cursor]);
        for slot in slots {
            let Some(stack) = slot.as_mut().filter(|s| matches(s)) else { continue };
            if most == Some(0) {
                total += i32::from(stack.count);
                continue;
            }
            let taken = left.min(i32::from(stack.count));
            left -= taken;
            total += taken;
            stack.count -= taken as u8;
            if stack.count == 0 {
                *slot = None;
            }
        }
        total
    }

    /// What is in a player's slot; `None` when they have no such slot.
    pub fn player_slot(&self, i: usize, slot: i32) -> Option<Option<Stack>> {
        self.entity_slot(Target::Player(i), slot)
    }

    /// `/item replace`: whether the slot took the stack. Armor slots but
    /// the head's take only what is worn there.
    pub fn set_player_slot(&mut self, i: usize, slot: i32, stack: Option<Stack>) -> bool {
        self.slot_set(Owner::Entity(Target::Player(i)), slot, stack)
    }

    /// `/gamemode`: whether it changed.
    pub fn change_mode(&mut self, i: usize, mode: GameMode) -> bool {
        let session = &mut *self.players[i].session;
        if session.mode == mode {
            return false;
        }
        session.set_mode(mode);
        self.outputs.push(Output::Mode(session.id, mode));
        true
    }

    /// `/experience`: false when the level has no room for the points to
    /// set (`setExperiencePoints`: only within the current level).
    pub fn change_xp(&mut self, i: usize, change: XpChange) -> bool {
        let session = &mut *self.players[i].session;
        let xp = &mut session.vitals.xp;
        let most = i64::from(crate::simulation::experience::points_to_next(xp.level));
        if change.set && !change.levels && change.amount >= most {
            return false;
        }
        if let Some(volume) = change.apply(xp) {
            self.outputs.push(Output::Chime(session.id, volume));
        }
        true
    }

    /// `/advancement`: grants or revokes one criterion, or every one of the
    /// advancement's. Whether anything changed. The caller has
    /// `reward_advancements` run once it is done with the player.
    pub fn change_advancement(&mut self, i: usize, grant: bool, id: AdvancementId, criterion: Option<&str>) -> bool {
        let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let progress = &mut self.players[i].session.advancements;
        if let Some(criterion) = criterion {
            return if grant { progress.grant(id, criterion, now) } else { progress.revoke(id, criterion) };
        }
        let due = if grant { !progress.is_done(id) } else { progress.started(id) };
        if due {
            for c in &advancement::get(id).criteria {
                if grant {
                    progress.grant(id, &c.name, now);
                } else {
                    progress.revoke(id, &c.name);
                }
            }
        }
        due
    }

    /// `/spawnpoint`: the forced spawn point, in the Overworld, with the
    /// yaw and pitch in Java degrees.
    pub fn set_spawn_point(&mut self, i: usize, p: IVec3, angle: [f32; 2]) {
        let s = &mut *self.players[i].session;
        (s.spawn_bed, s.spawn_anchor, s.spawn_point) = (None, None, Some(p));
        s.spawn_angle = angle;
    }

    /// Reads a text component a mod gave (`ComponentSerialization.CODEC`).
    pub fn mod_text(&self, v: &Value) -> Result<ModText, String> {
        let names: Vec<String> = self.players.iter().map(|p| p.name.clone()).collect();
        let component = text::from_value(v, &names, 0).map_err(|e| format!("the text can't be read: {e}"))?;
        Ok(ModText { component, differs: differs(v) })
    }

    /// [`Self::resolve_component`] for a mod's text, as the server at
    /// `spawn`, and what it took. `reader` is the player who reads it.
    pub fn resolve_mod_text(
        &mut self,
        t: &ModText,
        reader: Option<usize>,
        spawn: IVec3,
        limits: &TextLimits,
    ) -> (Result<Text, String>, TextWork) {
        let source = Source {
            entity: None,
            pos: spawn.as_dvec3(),
            rotation: [0.0; 2],
            eyes: false,
            dimension: Dimension::Overworld,
            caller: SERVER_CALLER,
            level: PermissionLevel::Gamemasters,
        };
        let start = BUDGET.saturating_sub(limits.tests);
        let look = values::look_fuel(self) / crate::mods::limits::SELECTOR_TEST_FUEL;
        let looked = std::mem::replace(&mut self.look, look);
        let before = std::mem::replace(&mut self.spent, start);
        let mut budget = text::Budget::new(limits.reads, limits.bytes);
        let result = self.resolve_within(&t.component, &source, reader.map(Target::Player), &mut budget);
        let tests = std::mem::replace(&mut self.spent, before) - start;
        self.look = looked;
        (result, TextWork { tests, reads: (limits.reads - budget.reads_left()) as u64 })
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn every_slot_has_one_name_that_means_it() {
        let named: Vec<(i32, String)> = (0..600).filter_map(|i| Some((i, player_slot_name(i)?))).collect();
        assert_eq!(named.len(), 36 + 27 + 2 + 4 + 1);
        for (i, name) in named {
            assert_eq!(player_slots(&name), Some(vec![i]), "{name}");
        }
        assert_eq!(player_slots("armor.*").map(|s| s.len()), Some(4));
        for none in ["", "hotbar", "hotbar.9", "saddle", "horse.0", "contents", "contents.99", "villager.3"] {
            assert!(player_slots(none).is_none_or(|s| s.iter().all(|i| player_slot_name(*i).is_some())), "{none}");
        }
        assert_eq!((player_slots("hotbar.9"), player_slots("saddle")), (None, None));
    }

    /// A template that says its argument over and over is refused before it
    /// is made, not after.
    #[test]
    fn a_mods_text_can_only_grow_so_much() {
        let generator = std::sync::Arc::new(crate::world::terrain::Generator::new(7));
        let mut world = crate::world::World::new_headless(generator, Default::default(), 2);
        let mut entities = crate::entity::Entities::new(7);
        let rules = crate::rules::GameRules::default();
        let level =
            super::super::LevelRef { dimension: Dimension::Overworld, world: &mut world, entities: &mut entities };
        let mut server = Server::new(Vec::new(), Dimension::Overworld, vec![level], &rules, 7);
        let limits = TextLimits { tests: 1_000, reads: 4, bytes: 1_000 };
        let mut resolve = |v: Value| {
            let read = server.mod_text(&v).unwrap();
            server.resolve_mod_text(&read, None, IVec3::ZERO, &limits)
        };
        let says =
            |fallback: String, arg: Value| json!({"translate": "no.such.key", "fallback": fallback, "with": [arg]});
        let (text, work) = resolve(says("%1$s and %1$s".into(), json!("this")));
        assert_eq!((text.unwrap().as_str(), work.reads), ("this and this", 0));
        let long = json!({"text": "x".repeat(900)});
        assert!(resolve(says("%1$s".repeat(2_000), long.clone())).0.is_err());
        let nested = (0..30).fold(json!("ab"), |v, _| says("%1$s%1$s".into(), v));
        assert!(resolve(nested).0.is_err());
        assert!(resolve(json!([long, long])).0.is_err());
        let reads = |n: usize| Value::Array(vec![json!({"nbt": "a", "storage": "b:c"}); n]);
        assert_eq!(resolve(reads(4)).1.reads, 4);
        assert!(resolve(reads(5)).0.is_err());
    }
}
