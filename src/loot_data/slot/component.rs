//! The three component kinds exposed by a `contents` slot source.
//! A nested write builds a replacement for its owner. No child slot
//! outlives the item that supplied it.

use std::cell::Cell;

use super::{Action, Change, Selector};
use crate::content::{bundle, fireworks::FIREWORK_ROCKET, shulker_box::MAX_CONTAINER_SLOTS};
use crate::inventory::components::Payload;
use crate::inventory::{Stack, stack_to_string};
use crate::item::Item;
use crate::session::ranged::FIREWORK_BOLT;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Component {
    Container,
    Bundle,
    Projectiles,
}

impl Component {
    pub(super) fn parse(key: &str) -> Result<Self, String> {
        match key.strip_prefix("minecraft:").unwrap_or(key) {
            "container" => Ok(Self::Container),
            "bundle_contents" => Ok(Self::Bundle),
            "charged_projectiles" => Ok(Self::Projectiles),
            _ => Err(format!("No items in component {key}")),
        }
    }

    pub(super) fn read(self, owner: Stack) -> Vec<Option<Stack>> {
        match (self, owner.payload()) {
            (Self::Container, Some(Payload::Container(slots))) => slots.clone(),
            (Self::Bundle, Some(Payload::Bundle(items))) => items.iter().copied().map(Some).collect(),
            (Self::Projectiles, _) if owner.item == Item::CHARGED_CROSSBOW => vec![Some(bolt(owner))],
            _ => Vec::new(),
        }
    }

    /// VoxelCraft has a single variable-sized payload per stack. A
    /// command cannot overwrite an unrelated component to make room.
    fn writable(self, owner: Stack) -> bool {
        match self {
            Self::Container => matches!(owner.payload(), None | Some(Payload::Container(_))),
            Self::Bundle => matches!(owner.payload(), None | Some(Payload::Bundle(_))),
            Self::Projectiles => {
                matches!(owner.item, Item::CROSSBOW | Item::CHARGED_CROSSBOW)
                    && matches!(owner.payload(), None | Some(Payload::Fireworks(_)))
            }
        }
    }

    fn may_grow(self, len: usize, weight: bundle::Fraction) -> bool {
        match self {
            Self::Container => len < MAX_CONTAINER_SLOTS,
            Self::Bundle => weight < bundle::Fraction::ONE,
            Self::Projectiles => len == 0,
        }
    }

    /// A bundle checks the weight of the entire incoming stack. Keep
    /// the running total so a fill only weighs each offer once.
    fn accepts(self, weight: &mut bundle::Fraction, old: Option<Stack>, next: Option<Stack>) -> bool {
        match self {
            Self::Container => true,
            Self::Projectiles => load_bolt(Stack::new(Item::CROSSBOW, 1), next).is_some(),
            Self::Bundle => {
                let Some(removed) = stack_weight(old) else { return false };
                let Some(added) = stack_weight(next) else { return false };
                let Some(updated) = weight.saturating_sub(removed).checked_add(added) else { return false };
                if next.is_some_and(|s| !bundle::can_fit(&s) || updated > bundle::Fraction::ONE) {
                    return false;
                }
                *weight = updated;
                true
            }
        }
    }

    pub(super) fn edit<A: ?Sized>(
        self,
        owner: Stack,
        access: &mut A,
        action: &mut Action<A>,
        selector: &Selector,
    ) -> Option<Change> {
        if !self.writable(owner) || selector.bytes_left().get() == 0 {
            return None;
        }
        let mut slots = self.read(owner);
        let mut weight = if self == Self::Bundle {
            bundle::contents_weight(owner.bundle_contents())?
        } else {
            bundle::Fraction::ZERO
        };
        let mut count = 0;
        for slot in &mut slots {
            if !action.ready() {
                break;
            }
            if selector.try_select(slot.as_ref())
                && let Some(change) = action.apply(access, *slot)
                && self.accepts(&mut weight, *slot, change.stack)
            {
                *slot = change.stack;
                count += change.count;
            }
        }
        // Only a replacement can grow the container. A modifier visits
        // exactly the existing slots, including gaps in a shulker box.
        if let Action::Replace(items) = action {
            while items.has_next() && self.may_grow(slots.len(), weight) && selector.try_select(None) {
                if self != Self::Container {
                    let Some(next) = items.next_non_empty() else { break };
                    if !self.accepts(&mut weight, None, Some(next)) {
                        break;
                    }
                }
                slots.push(items.take_next());
                count += 1;
            }
        }
        if count == 0 {
            return None;
        }
        let result = match self {
            Self::Container => {
                slots.truncate(slots.iter().rposition(Option::is_some).map_or(0, |i| i + 1));
                attach(owner, Payload::Container(slots), selector.bytes_left())?
            }
            Self::Bundle => attach(owner, Payload::Bundle(merged(slots)?), selector.bytes_left())?,
            Self::Projectiles => load_bolt(owner, slots.first().copied().flatten())?,
        };
        Some(Change { stack: Some(result), count })
    }
}

fn stack_weight(stack: Option<Stack>) -> Option<bundle::Fraction> {
    match stack {
        None => Some(bundle::Fraction::ZERO),
        Some(s) => bundle::weight(&s)?.checked_mul(u64::from(s.count)),
    }
}

/// Bundle mutations collapse matching stacks at the last occurrence.
fn merged(slots: Vec<Option<Stack>>) -> Option<Vec<Stack>> {
    let mut result: Vec<Stack> = Vec::new();
    for mut s in slots.into_iter().flatten() {
        if s.max() > 1
            && let Some(i) = result.iter().position(|old| old.stacks_with(&s))
        {
            s.count = s.count.checked_add(result.remove(i).count)?;
        }
        result.push(s);
    }
    Some(result)
}

/// A fill can repeat a large nested book or box in every slot. Check
/// sizes before expanding the shared payloads into the save's JSON.
fn attach(mut owner: Stack, payload: Payload, bytes_left: &Cell<usize>) -> Option<Stack> {
    if !payload.is_valid() {
        return None;
    }
    if owner.payload() == Some(&payload) {
        return Some(owner);
    }
    let mut budget = bytes_left.get();
    let mut fits = |s: &Stack| {
        let plain = stack_to_string(Some(Stack { payload: None, ..*s }));
        let bytes = plain.len() + s.payload.map_or(0, |p| p.field().len());
        budget = budget.checked_sub(bytes)?;
        Some(())
    };
    match &payload {
        Payload::Container(slots) => slots.iter().flatten().try_for_each(&mut fits)?,
        Payload::Bundle(items) => items.iter().try_for_each(&mut fits)?,
        _ => return None,
    }
    owner.payload = if payload.is_default() {
        None
    } else {
        let encoded = payload.intern_with_limit(bytes_left.get())?;
        bytes_left.set(bytes_left.get() - encoded.field().len());
        Some(encoded)
    };
    Some(owner)
}

/// Use the same single loaded bolt as the normal crossbow action.
fn bolt(owner: Stack) -> Stack {
    match owner.entity_data {
        FIREWORK_BOLT => Stack { payload: owner.payload, ..Stack::new(FIREWORK_ROCKET, 1) },
        crate::entity::SPECTRAL_BOLT => Stack::new(Item::SPECTRAL_ARROW, 1),
        0 => Stack::new(Item::ARROW, 1),
        u32::MAX => Stack::new(Item::TIPPED_ARROW, 1),
        entity_data => Stack { entity_data, ..Stack::new(Item::TIPPED_ARROW, 1) },
    }
}

fn load_bolt(mut owner: Stack, projectile: Option<Stack>) -> Option<Stack> {
    owner.payload = None;
    let Some(s) = projectile else {
        owner.item = Item::CROSSBOW;
        owner.entity_data = 0;
        return Some(owner);
    };
    owner.item = Item::CHARGED_CROSSBOW;
    owner.entity_data = match s.item {
        Item::ARROW => 0,
        Item::SPECTRAL_ARROW => crate::entity::SPECTRAL_BOLT,
        Item::TIPPED_ARROW if s.entity_data == 0 => u32::MAX,
        Item::TIPPED_ARROW if s.arrow_potion().is_some() => s.entity_data,
        FIREWORK_ROCKET if matches!(s.payload(), None | Some(Payload::Fireworks(_))) => {
            owner.payload = s.payload;
            FIREWORK_BOLT
        }
        _ => return None,
    };
    (bolt(owner) == s).then_some(owner)
}
