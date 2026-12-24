//! v1.14 Track 6: `ItemCooldowns`, for the stacks that carry a
//! `use_cooldown` of their own: how long each cooldown group waits. An
//! item's own cooldown (an ender pearl's, a disabled shield's) stays where
//! the game had it.

use serde_json::{Value, json};

use crate::inventory::Stack;

/// The most groups counted at once; past them the one nearest its end makes
/// room, so stacks with made-up group names can't grow the list.
const MOST: usize = 64;

#[derive(Clone, Debug, PartialEq)]
struct Cooldown {
    group: String,
    left: f32,
    total: f32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cooldowns(Vec<Cooldown>);

/// The longest group name counted by the name itself.
const LONGEST: usize = 128;

/// `ItemCooldowns.getCooldownGroup`: the component's, or the item's id.
fn group(stack: &Stack) -> String {
    let own = stack.own().and_then(|o| o.use_cooldown.as_ref()).and_then(|c| c.group.as_deref());
    if let Some(name) = own {
        return short(name);
    }
    let id = crate::content::advanced_tooltip::java_id(stack);
    if id.contains(':') { id } else { format!("minecraft:{id}") }
}

/// A group's name, which a stack may make 32 KiB long: past [`LONGEST`] its
/// start and a hash (FNV-1a) of it all, since a guest is sent every group
/// that waits with each snapshot. The guest shortens its own stacks' names
/// the same way.
fn short(name: &str) -> String {
    if name.len() <= LONGEST {
        return name.to_owned();
    }
    let hash = name.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3));
    // `#` is in no id.
    format!("{}#{hash:016x}", name.get(..LONGEST / 2).unwrap_or_default())
}

impl Cooldowns {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// `getCooldownPercent`: the share of its group's cooldown left.
    pub fn share(&self, stack: &Stack) -> f32 {
        if self.0.is_empty() {
            return 0.0;
        }
        let group = group(stack);
        self.0.iter().find(|c| c.group == group).map_or(0.0, |c| (c.left / c.total).clamp(0.0, 1.0))
    }

    /// `isOnCooldown`.
    pub fn on(&self, stack: &Stack) -> bool {
        self.share(stack) > 0.0
    }

    /// `addCooldown`: every stack of `stack`'s group waits `ticks`.
    pub fn start(&mut self, stack: &Stack, ticks: u32) {
        let group = group(stack);
        self.0.retain(|c| c.group != group);
        if ticks == 0 {
            return;
        }
        if self.0.len() >= MOST
            && let Some(i) = (0..self.0.len()).min_by(|&a, &b| self.0[a].left.total_cmp(&self.0[b].left))
        {
            self.0.swap_remove(i);
        }
        let total = ticks as f32 * crate::simulation::TICK_SECONDS as f32;
        self.0.push(Cooldown { group, left: total, total });
    }

    pub fn tick(&mut self, dt: f32) {
        if self.0.is_empty() {
            return;
        }
        for c in &mut self.0 {
            c.left -= dt;
        }
        // Half a tick's slack for the sum of the steps.
        self.0.retain(|c| c.left > 1e-3);
    }

    /// What a guest is sent of its own (`ClientboundCooldownPacket`).
    pub fn to_json(&self) -> Value {
        self.0.iter().map(|c| json!([c.group, c.left, c.total])).collect()
    }

    pub fn from_json(v: &Value) -> Self {
        let read = |v: &Value| {
            let [left, total] = [1, 2].map(|i| v[i].as_f64().unwrap_or(0.0) as f32);
            let fits = left.is_finite() && total.is_finite() && 0.0 < left && left <= total;
            fits.then(|| Some(Cooldown { group: v[0].as_str()?.to_owned(), left, total }))?
        };
        Self(v.as_array().into_iter().flatten().take(MOST).filter_map(read).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::item_argument::parse;

    #[test]
    fn a_group_waits_together_and_the_list_is_bounded() {
        let one = parse("stick[use_cooldown={seconds:1,cooldown_group:\"a:wands\"}]").unwrap();
        let other = parse("apple[use_cooldown={seconds:5,cooldown_group:\"a:wands\"}]").unwrap();
        let plain = Stack::new(crate::item::Item::STICK, 1);
        let mut c = Cooldowns::default();
        c.start(&one, 20);
        assert!(c.on(&one) && c.on(&other), "one group");
        assert!(!c.on(&plain), "a plain stick's group is its item");
        c.tick(0.5);
        assert_eq!(c.share(&other), 0.5);
        assert_eq!(Cooldowns::from_json(&c.to_json()), c);
        for _ in 0..10 {
            c.tick(0.05);
        }
        assert!(c.is_empty(), "{c:?}");
        for i in 0..200 {
            c.start(&parse(&format!("stick[use_cooldown={{seconds:1,cooldown_group:\"a:g{i}\"}}]")).unwrap(), 20 + i);
        }
        assert_eq!(c.0.len(), MOST);
    }

    /// A full list with the longest names is a small part of a snapshot,
    /// and tells the names apart by their ends too.
    #[test]
    fn long_group_names_stay_short_on_the_wire() {
        let wand = |i: usize| {
            let group = format!("a:{}{i}", "x".repeat(30_000));
            parse(&format!("stick[use_cooldown={{seconds:9,cooldown_group:\"{group}\"}}]")).unwrap()
        };
        let mut c = Cooldowns::default();
        for i in 0..MOST {
            c.start(&wand(i), 200);
        }
        let sent = c.to_json();
        assert!(sent.to_string().len() < 16 * 1024, "{}", sent.to_string().len());
        let guest = Cooldowns::from_json(&sent);
        assert!((0..MOST).all(|i| guest.on(&wand(i))) && !guest.on(&wand(MOST)));
    }
}
