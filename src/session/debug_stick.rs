//! Java 26.4.1 `DebugStickItem`. The selection belongs to the stack and
//! the block type, so it follows the item and works on every state of that
//! block. The authority chooses the target and the next value.

use glam::IVec3;

use super::PlayerSession;
use crate::commands::blocks;
use crate::item::Item;
use crate::loot_data::full_id;
use crate::world::World;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Action {
    Select,
    Update,
}

/// An action bar message for the player who clicked. A denied click and
/// a stack with its component removed both fail silently.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Feedback {
    Denied,
    Empty(&'static str),
    Selected(&'static str, &'static str),
    Updated(&'static str, &'static str),
    /// The game cannot store this Java state.
    Unavailable(&'static str),
    /// The stack's component size limit would be exceeded.
    Full,
}

impl Feedback {
    pub fn message(self) -> Option<String> {
        use crate::text::{EMPTY, Text};
        let translated = |key, fallback, args: &[Text]| {
            let template = crate::resource_pack::lang::text(key, fallback);
            Text::translate(&template, args, &EMPTY).to_string()
        };
        Some(match self {
            Self::Denied => return None,
            Self::Empty(id) => {
                translated("item.minecraft.debug_stick.empty", "%s has no properties", &[full_id(id).into()])
            }
            Self::Selected(key, value) => {
                translated("item.minecraft.debug_stick.select", r#"selected "%s" (%s)"#, &[key.into(), value.into()])
            }
            Self::Updated(key, value) => {
                translated("item.minecraft.debug_stick.update", r#""%s" to %s"#, &[key.into(), value.into()])
            }
            Self::Unavailable(key) => format!("Cannot store this value of \"{key}\""),
            Self::Full => "Cannot store another debug stick selection".into(),
        })
    }
}

/// `Util.findNextInIterable` / `findPreviousInIterable` on a nonempty list.
fn relative(len: usize, current: Option<usize>, reverse: bool) -> usize {
    if reverse { (current.unwrap_or(0) + len - 1) % len } else { current.map_or(0, |i| (i + 1) % len) }
}

impl PlayerSession {
    /// The input adapters check the player's current permission on a stick
    /// click, even if the regular operator sync hasn't run yet.
    pub fn holds_debug_stick(&self, slot: usize) -> bool {
        let stick = |s: &crate::inventory::Stack| s.item == Item::DEBUG_STICK;
        self.inventory.slots.get(slot).and_then(Option::as_ref).is_some_and(stick)
            || self.inventory.offhand.as_ref().is_some_and(stick)
    }

    /// `LocalPlayer.pick` stops at a pickable entity even if it doesn't
    /// interact with the stick. This also applies to a CLI player's mine.
    pub(super) fn debug_stick_occluded(&self, world: &World, entities: &crate::entity::Entities, slot: usize) -> bool {
        if let Some(cover) = entities.interaction_cover
            && cover.viewer == self.id
            && self
                .block_hit_with(world, slot)
                .is_some_and(|hit| cover.distance < hit.point.distance(self.player.eye()))
        {
            return true;
        }
        crate::spectating::seen_with_light(
            world,
            entities,
            self,
            std::iter::empty::<((), &Self)>(),
            self.holds_light(slot),
        )
        .is_some()
    }

    pub(super) fn debug_stick(
        &mut self,
        slot: usize,
        world: &mut World,
        pos: IVec3,
        action: Action,
        reverse: bool,
    ) -> Feedback {
        let Some(stack) = self.inventory.get(slot).filter(|s| s.item == Item::DEBUG_STICK) else {
            return Feedback::Denied;
        };
        if !self.can_use_game_master_blocks() {
            return Feedback::Denied;
        }
        let Some(block) = world.get_block(pos) else { return Feedback::Denied };
        let Some(id) = blocks::state_java_id(block) else { return Feedback::Denied };
        // Only stored properties can be edited. A fence's connections, for
        // example, are computed from its neighbours.
        let properties = blocks::properties(block);
        if properties.is_empty() {
            return Feedback::Empty(id);
        }
        if stack.removes("debug_stick_state") {
            return Feedback::Denied;
        }
        let name = full_id(id);
        let selections = stack.own().and_then(|o| o.debug_stick_state.as_ref());
        let selected = selections.and_then(|s| s.get(&name));
        let index = selected.and_then(|key| properties.iter().position(|(k, _)| *k == key));
        if action == Action::Select {
            let (key, value) = properties[relative(properties.len(), index, reverse)];
            let mut map = selections.cloned().unwrap_or_default();
            map.insert(name, key.to_owned());
            let Ok(stack) = stack.with_own("debug_stick_state", Some(&serde_json::json!(map))) else {
                return Feedback::Full;
            };
            *self.inventory.slot_mut(slot) = Some(stack);
            return Feedback::Selected(key, value);
        }
        // An unconfigured stick uses the first property without selecting
        // it. Never silently edit a different one if a command selected a
        // property the game derives instead of storing.
        if let Some(key) = selected.filter(|_| index.is_none()) {
            return Feedback::Unavailable(key);
        }
        let (key, current) = properties[index.unwrap_or(0)];
        let Some(values) = blocks::property_values(id, key) else { return Feedback::Unavailable(key) };
        let Some(at) = values.iter().position(|&v| v == current) else { return Feedback::Unavailable(key) };
        let value = values[relative(values.len(), Some(at), reverse)];
        let Some(next) =
            blocks::with_property(block, key, value).filter(|&b| blocks::properties(b).contains(&(key, value)))
        else {
            return Feedback::Unavailable(key);
        };
        if !world.set_debug_state(pos, next) {
            return Feedback::Unavailable(key);
        }
        Feedback::Updated(key, value)
    }
}
