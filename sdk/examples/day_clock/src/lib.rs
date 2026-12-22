//! Each player's game is told the day and the weather. A mod with both
//! halves in one file: `server` runs with the world and `client` in every
//! player's game, and they talk through `net`.

use serde::{Deserialize, Serialize};
use voxelcraft_mod::event::{self, Message, Tick, Timer};
use voxelcraft_mod::game::{self, Weather};
use voxelcraft_mod::{Handlers, Result, info, net, timer};

/// From a player's game: tell me.
const HELLO: &str = "day_clock:hello";
/// From the server: a [`Today`].
const TODAY: &str = "day_clock:today";

/// Both halves use this type, so they can't disagree about its form.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
struct Today {
    day: i64,
    weather: Weather,
}

voxelcraft_mod::entry!(server = server, client = client);

/// The server half: what it told the players last.
#[derive(Default)]
struct Server {
    told: Option<Today>,
}

fn server(on: &mut Handlers<Server>) -> Result<Server> {
    timer::every(20, ())?;
    on.event(Server::look);
    on.event(Server::asked);
    Ok(Server::default())
}

fn today() -> Result<Today> {
    Ok(Today { day: game::time()?.day + 1, weather: game::weather()? })
}

impl Server {
    /// Once a second: tells everyone when something is new.
    fn look(&mut self, _: Timer) -> Result {
        let now = today()?;
        if self.told != Some(now) {
            self.told = Some(now);
            net::send_to_all(TODAY, &now)?;
        }
        Ok(())
    }

    /// A player's game has started and doesn't know yet. The game fills in
    /// who asks, so nobody can ask for another player.
    fn asked(&mut self, e: Message) -> Result {
        if e.channel == HELLO {
            net::send_to(e.player, TODAY, &today()?)?;
        }
        Ok(())
    }
}

/// The client half: what this player's game knows.
#[derive(Default)]
struct Client {
    today: Option<Today>,
}

fn client(on: &mut Handlers<Client>) -> Result<Client> {
    on.event(Client::greet);
    on.event(Client::told);
    Ok(Client::default())
}

impl Client {
    /// Asks as soon as there is a server with the other half. No event says
    /// so, so it looks in each tick until then.
    fn greet(&mut self, _: Tick) -> Result {
        if net::server_has()? {
            net::send_to_server(HELLO, &())?;
            event::unsubscribe(&["tick"])?;
        }
        Ok(())
    }

    /// On a split screen it comes once for each player here.
    fn told(&mut self, e: Message) -> Result {
        let today: Today = e.read()?;
        if self.today != Some(today) {
            self.today = Some(today);
            info!("day {}, {:?}", today.day, today.weather);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use voxelcraft_mod::testing::Game;
    use voxelcraft_mod::{Uuid, json};

    fn message(channel: &str, data: voxelcraft_mod::Value) -> voxelcraft_mod::Value {
        json!({"event": "message", "player": Uuid(5), "channel": channel, "data": data})
    }

    #[test]
    fn the_server_tells_everyone_what_is_new_and_whoever_asks() {
        let mut game = Game::new();
        game.reply("game.time", |_| Ok(json!({"time": 0, "day": 2, "game_time": 0})));
        game.reply("game.weather", |_| Ok(json!("rain")));
        game.start_server(server);
        game.ticks(100);
        let now = json!({"day": 3, "weather": "rain"});
        assert_eq!(game.take_sent(), [json!({"channel": TODAY, "data": now})], "only once");
        game.send(message(HELLO, json!(null)));
        assert_eq!(game.take_sent(), [json!({"channel": TODAY, "data": now, "to": Uuid(5)})]);
        game.send(message("day_clock:other", json!(null)));
        assert!(game.take_sent().is_empty() && game.trouble().is_empty());
    }

    #[test]
    fn the_client_asks_once_and_shows_what_it_is_told() {
        let mut game = Game::new();
        game.reply("net.has", |_| Ok(json!(false)));
        game.start_client(client);
        game.ticks(3);
        assert!(game.take_sent().is_empty());
        game.reply("net.has", |_| Ok(json!(true)));
        game.ticks(3);
        assert_eq!(game.take_sent(), [json!({"channel": HELLO, "data": null})]);
        for _ in 0..2 {
            game.send(message(TODAY, json!({"day": 3, "weather": "rain"})));
        }
        assert_eq!(game.log(), ["day 3, Rain"]);
        game.send(message(TODAY, json!({"day": "three"})));
        assert_eq!(game.trouble().len(), 1);
    }
}
