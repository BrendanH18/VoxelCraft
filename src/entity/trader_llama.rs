//! v1.14 Track 5: the trader llama as a llama (`TraderLlama extends
//! Llama`): a coat, a strength, a temper, a chest and a carpet of its own,
//! kept in the same mount state as a llama's. What is only its own is
//! here: the merchant's lead, when it leaves the world, and its record in
//! the village file, where it was saved before it had a mount state.
use super::*;
use crate::inventory::Stack;
use crate::item::Item;
use serde_json::{Value, json};

/// How a record from before v1.14 loads: creamy, wild and at its old 30
/// health, as the game drew and kept every trader llama then.
fn plain() -> mounts::State {
    let mut s = mounts::State::new(MobKind::TraderLlama, &mut Rng::new(0));
    (s.variant, s.strength) = (0, 1);
    s.max_health = MobKind::TraderLlama.max_health();
    s
}

impl Mob {
    /// `isLeashedToWanderingTrader`: `trader_upkeep` puts the merchant's
    /// end of the lead in `leash_pos`; any other lead has a `leash` too.
    pub(crate) fn led_by_trader(&self) -> bool {
        self.kind == MobKind::TraderLlama && self.leash.is_none() && self.leash_pos.is_some()
    }

    /// `!TraderLlama.canDespawn`: tamed, on somebody else's lead, ridden by
    /// a player, age-locked or persistent, it stays and its
    /// `despawnDelay` stands still.
    pub(super) fn trader_llama_stays(&self) -> bool {
        self.leash.is_some()
            || self.age_locked
            || self.persistent
            || self.mount.as_ref().is_some_and(|s| s.tame)
            || self.player_riders().count() == 1
    }

    /// Whether its `despawnDelay` has run out (`WanderingTrader.maybeDespawn`
    /// and `TraderLlama.maybeDespawn`).
    pub(super) fn trader_leaves(&self) -> bool {
        self.trader.as_ref().is_some_and(|t| t.despawn <= 0.0)
            && (self.kind != MobKind::TraderLlama || !self.trader_llama_stays())
    }
}

impl Entities {
    /// `dropLeash` for the merchant's lead on mob `index`: it falls as an
    /// item and the llama no longer follows the merchant.
    pub(super) fn take_from_trader(&mut self, index: usize) -> bool {
        let m = &mut self.mobs[index];
        if !m.led_by_trader() {
            return false;
        }
        m.leash_pos = None;
        m.hunt = None;
        let pos = m.pos;
        if let Some(t) = m.trader.as_mut() {
            t.leader = 0;
        }
        if self.entity_drops {
            self.scatter(Stack::new(Item::LEAD, 1), pos);
        }
        true
    }

    /// The llamas merchant `id` leads.
    pub(super) fn led_by_merchant(&self, id: u64) -> Vec<usize> {
        let led = |m: &Mob| m.led_by_trader() && m.trader.as_ref().is_some_and(|t| t.leader == id);
        (0..self.mobs.len()).filter(|&i| led(&self.mobs[i])).collect()
    }
}

/// Its keys in the village record beside the ones from before v1.14. A
/// llama such a record made, and nobody has touched since, writes none.
pub(super) fn save(m: &Mob, v: &mut Value) {
    if let Some(s) = m.mount.as_ref().map(|s| s.save()).filter(|s| *s != plain().save()) {
        v["mount"] = s;
    }
    if m.age != 0 {
        v["age"] = json!(m.age);
    }
    if m.forced_age != 0 {
        v["forced_age"] = json!(m.forced_age);
    }
    if m.age_locked {
        v["age_locked"] = json!(true);
    }
    if let Some(a) = m.animal.as_ref().filter(|a| a.love > 0.0) {
        v["animal"] = animals::save(a);
    }
    // A name makes it persistent as it loads.
    if m.persistent && m.name.as_str().is_none() {
        v["persistent"] = json!(true);
    }
}

/// Reads [`save`]'s keys; `None` for a broken mount state.
pub(super) fn load(m: &mut Mob, v: &Value, health: f32) -> Option<()> {
    let state = if v["mount"].is_object() { mounts::State::load(m.kind, &v["mount"])? } else { plain() };
    m.mount = Some(Box::new(state));
    m.age = v["age"].as_i64().unwrap_or(0).clamp(-24000, 6000) as i32;
    m.baby = m.age < 0;
    m.forced_age = v["forced_age"].as_i64().unwrap_or(0).clamp(0, 24000) as i32;
    m.age_locked = v["age_locked"] == true;
    if v["animal"].is_object()
        && let Some(a) = m.animal.as_mut()
    {
        animals::load(a, &v["animal"]);
    }
    m.persistent = v["persistent"] == true;
    m.health = health.min(m.max_health());
    Some(())
}

#[cfg(test)]
mod tests;
