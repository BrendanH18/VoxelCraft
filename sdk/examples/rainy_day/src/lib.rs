//! Every seventh day it rains until the evening. A mod with server code
//! that remembers something with the world.

use serde::{Deserialize, Serialize};
use voxelcraft_mod::event::Timer;
use voxelcraft_mod::game::{self, Weather};
use voxelcraft_mod::{Handlers, Result, info, storage, timer};

/// It rains on the last day of each week.
const WEEK: i64 = 7;
/// When the rain ends: the sun sets.
const EVENING: u32 = 12_000;

/// What the mod keeps in memory and in the world's storage.
#[derive(Default, Serialize, Deserialize)]
struct Rain {
    /// The day it rained last, so that a player who clears the sky, or
    /// closes the world and comes back, isn't rained on again that day.
    last: Option<i64>,
    /// How many rainy days there were.
    count: u32,
}

voxelcraft_mod::entry!(server = start);

fn start(on: &mut Handlers<Rain>) -> Result<Rain> {
    // Looking every five seconds costs less than looking in every tick.
    timer::every(5 * 20, ())?;
    on.event(Rain::look);
    Ok(storage::get("rain")?.unwrap_or_default())
}

impl Rain {
    fn look(&mut self, _: Timer) -> Result {
        let now = game::time()?;
        // The first day is number 0.
        let rainy = now.day % WEEK == WEEK - 1;
        if !rainy || now.time >= EVENING || self.last == Some(now.day) {
            return Ok(());
        }
        game::set_weather(Weather::Rain, EVENING - now.time)?;
        self.last = Some(now.day);
        self.count += 1;
        info!("day {}: rainy day number {}", now.day + 1, self.count);
        storage::set("rain", self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::rc::Rc;
    use voxelcraft_mod::json;
    use voxelcraft_mod::testing::Game;

    #[test]
    fn it_rains_once_on_the_seventh_day() {
        let mut game = Game::new();
        let now = Rc::new(Cell::new((5, 0)));
        let clock = now.clone();
        game.reply("game.time", move |_| {
            let (day, time) = clock.get();
            Ok(json!({"time": time, "day": day, "game_time": 0}))
        });
        game.reply("game.set_weather", |_| Ok(json!(null)));
        game.start_server(start);
        let rains = |game: &mut Game, day, time| {
            now.set((day, time));
            game.take_calls();
            game.ticks(5 * 20);
            game.take_calls().into_iter().find(|c| c["op"] == "game.set_weather").map(|c| c["ticks"].clone())
        };
        assert_eq!(rains(&mut game, 5, 500), None);
        assert_eq!(rains(&mut game, 6, 500), Some(json!(11_500)));
        assert_eq!(rains(&mut game, 6, 600), None, "once a day");
        game.start_server(start);
        assert_eq!(rains(&mut game, 6, 700), None, "also when the world was closed");
        assert_eq!(rains(&mut game, 13, 12_000), None, "not at night");
        assert_eq!(rains(&mut game, 20, 0), Some(json!(12_000)));
        assert_eq!(game.stored("rain"), Some(json!({"last": 20, "count": 2})));
    }
}
