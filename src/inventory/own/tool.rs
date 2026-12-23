//! The `tool` component a stack sets itself (Java 26.4.1's `Tool`): what it
//! digs and how fast, whether that drops anything, and what a block costs
//! it. The items' own rules stay in [`crate::mining`], which asks here first.

use serde_json::{Map, Value, json};

use super::{Set, boolean, flag, float, int, number};
use crate::inventory::Stack;
use crate::world::block::Block;

/// `Tool`.
#[derive(Clone, Debug, PartialEq)]
pub struct Tool {
    rules: Vec<Rule>,
    default_mining_speed: f32,
    damage_per_block: u32,
    pub can_destroy_blocks_in_creative: bool,
}

/// `Tool.Rule`.
#[derive(Clone, Debug, PartialEq)]
struct Rule {
    blocks: Set,
    speed: Option<f32>,
    correct_for_drops: Option<bool>,
}

impl Tool {
    pub(super) fn read(v: &Value) -> Result<Self, String> {
        let known = |id: &str| crate::java_registry::block(id, "").is_some();
        let rules = v.get("rules").and_then(Value::as_array).ok_or("tool needs a list of rules")?;
        let rules = rules.iter().map(|r| {
            Ok(Rule {
                blocks: Set::read(r.get("blocks").ok_or("a rule needs blocks")?, "block", known)?,
                speed: r
                    .get("speed")
                    .map(|n| number(n).filter(|&n| n > 0.0).ok_or("speed is a number over 0"))
                    .transpose()?,
                correct_for_drops: r
                    .get("correct_for_drops")
                    .map(|b| boolean(b).ok_or("correct_for_drops is a boolean"))
                    .transpose()?,
            })
        });
        Ok(Self {
            rules: rules.collect::<Result<_, String>>()?,
            default_mining_speed: match v.get("default_mining_speed") {
                None => 1.0,
                Some(n) => number(n).ok_or("default_mining_speed is a number")?,
            },
            damage_per_block: int(v, "damage_per_block", Some(1))?.unwrap_or(1),
            can_destroy_blocks_in_creative: flag(v, "can_destroy_blocks_in_creative", true)?,
        })
    }

    pub(super) fn json(&self) -> Value {
        let rules = self.rules.iter().map(|r| {
            let mut o = Map::from_iter([("blocks".to_owned(), r.blocks.json())]);
            if let Some(speed) = r.speed {
                o.insert("speed".into(), float(speed));
            }
            if let Some(correct) = r.correct_for_drops {
                o.insert("correct_for_drops".into(), json!(correct));
            }
            Value::Object(o)
        });
        let mut o = Map::from_iter([("rules".to_owned(), rules.collect())]);
        if self.default_mining_speed != 1.0 {
            o.insert("default_mining_speed".into(), float(self.default_mining_speed));
        }
        if self.damage_per_block != 1 {
            o.insert("damage_per_block".into(), json!(self.damage_per_block));
        }
        if !self.can_destroy_blocks_in_creative {
            o.insert("can_destroy_blocks_in_creative".into(), json!(false));
        }
        Value::Object(o)
    }

    /// `Tool.getMiningSpeed`: the first rule for the block with a speed.
    pub fn mining_speed(&self, block: Block) -> f32 {
        let speed = self.rules.iter().find_map(|r| r.speed.filter(|_| r.blocks.holds_block(block)));
        speed.unwrap_or(self.default_mining_speed)
    }

    /// `Tool.isCorrectForDrops`: the first rule for the block that says.
    pub fn correct_for_drops(&self, block: Block) -> bool {
        let correct = self.rules.iter().find_map(|r| r.correct_for_drops.filter(|_| r.blocks.holds_block(block)));
        correct.unwrap_or(false)
    }

    /// `Tool.damagePerBlock`.
    pub fn wear(&self) -> u16 {
        self.damage_per_block.min(u32::from(u16::MAX)) as u16
    }
}

impl Stack {
    /// Its own `tool`; `Some(None)` where it takes the item's away.
    pub fn own_tool(&self) -> Option<Option<&'static Tool>> {
        let own = self.own()?;
        if own.removes("tool") {
            return Some(None);
        }
        own.tool.as_ref().map(Some)
    }
}
