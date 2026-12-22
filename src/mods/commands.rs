//! v1.13 Track 7: a mod's command, handed to it by the command that runs
//! ([`crate::commands::modded`]).

use serde_json::Value;

use super::{Access, Event, Mods, events, limits};

impl Mods {
    /// Calls the mod `id` (`name` to a player) with `command.called` and
    /// returns its answer. An error is what the caller of the command reads.
    ///
    /// As [`Mods::call`], but a mod without the fuel for a whole event isn't
    /// called: however often players run its commands, they can't use up what
    /// it has and get it stopped. A guest's calls count for them
    /// ([`super::guests`]).
    pub(crate) fn command(&self, id: &str, name: &str, fields: Value, game: Access) -> Result<Option<Value>, String> {
        let off = || format!("The mod {name} isn't running");
        let Some(s) = &self.0 else { return Err(off()) };
        let Some(mut running) = s.running() else {
            return Err("A mod's command can't run while a mod is running".into());
        };
        let Some(at) = running.slots.iter().position(|s| s.is_on() && s.me().id() == id) else { return Err(off()) };
        let guest = s.guest();
        if running.slots[at].fuel < limits::EVENT_FUEL || !running.slots[at].serves(guest) {
            return Err(format!("The mod {name} is too busy; try again soon"));
        }
        let text = events::text(Event::CommandCalled, false, s.tick(), fields);
        if text.len() > limits::MESSAGE_BYTES {
            return Err("The command's arguments are too long".into());
        }
        let answer = running.event_of(guest, at, &text, Some(game), &s.env());
        s.settle(&mut running);
        answer.map_err(|reason| format!("The mod {name} was stopped: {reason}"))
    }
}
