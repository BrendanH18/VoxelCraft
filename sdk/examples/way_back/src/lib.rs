//! A key remembers where you are. From then on a pointer at the top of the
//! view shows which way that is and how far, until the key is pressed again.
//! All of it runs in the player's own game, so it works on any server.

use std::collections::BTreeMap;

use voxelcraft_mod::client;
use voxelcraft_mod::event::{KeyPressed, Tick};
use voxelcraft_mod::hud::{self, Align, Anchor, Icon, Label, List, Rect};
use voxelcraft_mod::key::{self, Key, Pad};
use voxelcraft_mod::screen;
use voxelcraft_mod::text::Color;
use voxelcraft_mod::{Handlers, Item, Level, Result, Uuid, Vec3};

/// The one list this mod draws.
const POINTER: &str = "pointer";
/// How wide the pointer's line is.
const WIDTH: f64 = 120.0;

voxelcraft_mod::entry!(client = start);

/// The place each player here remembers: with split screen there are up to
/// four.
#[derive(Default)]
struct WayBack {
    places: BTreeMap<Uuid, (Level, Vec3)>,
}

fn start(on: &mut Handlers<WayBack>) -> Result<WayBack> {
    key::register(Key::new("remember", "Remember This Place").starts_on("key.keyboard.b").pad(Pad::Up))?;
    on.event(WayBack::pressed);
    on.event(WayBack::point);
    Ok(WayBack::default())
}

impl WayBack {
    /// Remembers the place, or forgets the one there is.
    fn pressed(&mut self, e: KeyPressed) -> Result {
        if self.places.remove(&e.player).is_some() {
            hud::remove_for(e.player, POINTER)?;
            return Ok(());
        }
        let me = client::player(e.player)?;
        // A world that hides coordinates hides them here too.
        if let Some(pos) = me.pos {
            self.places.insert(e.player, (me.level, pos));
        }
        Ok(())
    }

    /// Draws each player's pointer. The game leaves it as it is while nothing
    /// changes.
    fn point(&mut self, _: Tick) -> Result {
        if self.places.is_empty() {
            return Ok(());
        }
        // Who has left the window needs no pointer any more.
        let here = screen::info(0)?.seats;
        self.places.retain(|player, _| here.iter().any(|seat| seat.player == *player));
        for (player, (level, place)) in &self.places {
            let me = client::player(*player)?;
            let (Some(pos), Some(look)) = (me.pos, me.rotation) else { continue };
            let there = (me.level == *level).then(|| (pos.distance(*place), turn(pos, look.yaw, *place)));
            hud::set_for(*player, POINTER, pointer(there, *level)?)?;
        }
        Ok(())
    }
}

/// How far a player has to turn to the right to look at a place, from -180 to
/// 180 degrees.
fn turn(from: Vec3, yaw: f64, to: Vec3) -> f64 {
    let way = to - from;
    // Java's yaw: 0 is south and 90 west.
    let to = (-way.x).atan2(way.z).to_degrees();
    (to - yaw + 180.0).rem_euclid(360.0) - 180.0
}

/// A line with a compass on it, which is at an end of the line when the place
/// is behind the player, and the distance in a box that fits the words.
fn pointer(there: Option<(f64, f64)>, level: Level) -> Result<List> {
    let words = match there {
        Some((blocks, _)) if blocks < 2.0 => "Here!".to_owned(),
        Some((blocks, _)) => format!("{blocks:.0} blocks"),
        None => match level {
            Level::Overworld => "In the Overworld".into(),
            Level::Nether => "In the Nether".into(),
            Level::End => "In the End".into(),
            Level::Custom(_) => format!("In {level}"),
        },
    };
    let words = Label::new(words).at(WIDTH / 2.0, 19).align(Align::Center);
    let width = screen::text_size(&words)?.width + 6.0;
    let shade = Color::BLACK.opacity(0.5);
    let mut list = List::new(Anchor::Top)
        .offset(0, 4)
        .size(WIDTH, 30)
        .draw(Rect::new(width, 12).at((WIDTH - width) / 2.0, 17).color(shade))
        .draw(words);
    if let Some((_, turn)) = there {
        let along = (turn / 90.0).clamp(-1.0, 1.0) * (WIDTH / 2.0 - 8.0);
        list = list
            .draw(Rect::new(WIDTH, 2).at(0, 7).color(shade))
            .draw(Icon::new(Item::new("minecraft:compass")).at(WIDTH / 2.0 - 8.0 + along, 0));
    }
    Ok(list)
}

#[cfg(test)]
mod tests {
    use super::*;
    use voxelcraft_mod::testing::Game;
    use voxelcraft_mod::{Value, client, json};

    /// A game in which each letter of a text is 6 wide.
    fn game() -> Game {
        let mut game = Game::client(start);
        game.reply("screen.text_size", |args| {
            Ok(json!({"width": args["text"].as_str().unwrap().len() * 6, "height": 9, "lines": 1}))
        });
        game
    }

    fn press(game: &mut Game) {
        let player = client::player(0).unwrap().player;
        game.send(json!({"event": "key.pressed", "id": "remember", "seat": 0, "player": player}));
    }

    /// What is drawn after a tick, if something is.
    fn drawn(game: &mut Game) -> Option<Value> {
        game.take_calls();
        game.ticks(1);
        assert_eq!(game.trouble(), [""; 0]);
        game.take_calls().into_iter().find(|call| call["op"] == "hud.set")
    }

    #[test]
    fn the_pointer_knows_left_from_right() {
        let me = Vec3::new(10.0, 64.0, 10.0);
        let south = Vec3::new(10.0, 80.0, 20.0);
        for (yaw, wanted) in [(0.0, 0.0), (90.0, -90.0), (-90.0, 90.0), (720.0, 0.0), (180.0, -180.0)] {
            assert_eq!(turn(me, yaw, south), wanted, "{yaw}");
        }
        let west = Vec3::new(0.0, 64.0, 10.0);
        assert_eq!(turn(me, 0.0, west), 90.0);
    }

    #[test]
    fn a_key_remembers_and_forgets() {
        let mut game = game();
        assert_eq!(game.take_calls()[1]["op"], "key.register");
        assert_eq!(drawn(&mut game), None);
        press(&mut game);
        let here = drawn(&mut game).unwrap();
        assert_eq!((&here["id"], &here["elements"][1]["text"]), (&json!("pointer"), &json!("Here!")));

        game.reply_with("client.player", json!({"pos": [30.5, 64.0, 0.5], "rotation": [90.0, 0.0]}));
        let away = drawn(&mut game).unwrap();
        assert_eq!(away["elements"][1]["text"], "30 blocks");
        let icon = &away["elements"][3];
        assert_eq!((&icon["type"], &icon["x"]), (&json!("item"), &json!(52.0)), "straight ahead");

        game.reply_with("client.player", json!({"level": "minecraft:the_nether"}));
        let elsewhere = drawn(&mut game).unwrap();
        assert_eq!(elsewhere["elements"][1]["text"], "In the Overworld");
        assert_eq!(elsewhere["elements"].as_array().unwrap().len(), 2);

        press(&mut game);
        assert_eq!(game.take_calls().last().unwrap()["op"], "hud.remove");
        assert_eq!(drawn(&mut game), None);
    }

    #[test]
    fn a_world_that_hides_coordinates_and_a_player_who_leaves() {
        let mut game = game();
        game.reply_with("client.player", json!({"reduced": true, "pos": null, "rotation": null}));
        press(&mut game);
        assert_eq!(drawn(&mut game), None);
        game.reply_with("client.player", json!({}));
        press(&mut game);
        assert!(drawn(&mut game).is_some());
        game.reply_with("screen.info", json!({"seats": []}));
        assert_eq!(drawn(&mut game), None);
    }
}
