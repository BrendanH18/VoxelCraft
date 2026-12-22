//! Ring a bell and a shop opens: a menu of goods for emeralds. A left click
//! buys, a right click asks how many in a dialog, and nobody knows what is in
//! the lucky dip.

use serde::Deserialize;
use voxelcraft_mod::dialog::{self, Button, Dialog, Slider};
use voxelcraft_mod::event::{BlockUsed, DialogAnswered, MenuClicked};
use voxelcraft_mod::menu::{self, Change, Kind, Menu};
use voxelcraft_mod::player::{self, Take};
use voxelcraft_mod::text::{Color, Text};
use voxelcraft_mod::{Handlers, Item, Result, Uuid, json, random_below};

const MONEY: &str = "minecraft:emerald";
/// The slot that shows what the player has.
const PURSE: usize = 22;
/// The most one can buy at once.
const MOST: u32 = 16;

struct Good {
    name: &'static str,
    slot: usize,
    icon: &'static str,
    price: u32,
    /// One of these is what the buyer gets.
    gives: &'static [(&'static str, u32)],
}

const GOODS: [Good; 4] = [
    Good { name: "Bread", slot: 10, icon: "minecraft:bread", price: 1, gives: &[("minecraft:bread", 4)] },
    Good { name: "Torches", slot: 12, icon: "minecraft:torch", price: 1, gives: &[("minecraft:torch", 16)] },
    Good { name: "Name Tag", slot: 14, icon: "minecraft:name_tag", price: 8, gives: &[("minecraft:name_tag", 1)] },
    Good {
        name: "Lucky Dip",
        slot: 16,
        icon: "minecraft:chest",
        price: 3,
        gives: &[
            ("minecraft:stick", 1),
            ("minecraft:cookie", 8),
            ("minecraft:golden_apple", 1),
            ("minecraft:diamond", 1),
            ("minecraft:cake", 1),
        ],
    },
];

voxelcraft_mod::entry!(server = start);

fn start(on: &mut Handlers) -> Result {
    on.event(|_, e: BlockUsed| used(e));
    on.event(|_, e: MenuClicked| clicked(e));
    on.event(|_, e: DialogAnswered| answered(e));
    Ok(())
}

/// Someone clicked a block: a bell opens the shop.
fn used(e: BlockUsed) -> Result {
    if e.block.id != "minecraft:bell" {
        return Ok(());
    }
    let buyer = e.player;
    let mut shop = Menu::new(3).title("What can I get you?").rest(Kind::Locked).item(PURSE, purse(buyer)?);
    for good in &GOODS {
        let icon = Item::new(good.icon).named(Text::new(good.name).color(Color::YELLOW));
        let price = Text::new(emeralds(good.price)).color(Color::GREEN);
        shop = shop.button(good.slot, icon.lore([price, "Right click for more".into()]));
    }
    menu::show(buyer, shop)?;
    Ok(())
}

/// The picture of what a player has to spend. Nobody can take it.
fn purse(player: Uuid) -> Result<Item> {
    Ok(Item::new(MONEY).named(format!("You have {}", emeralds(player::count(player, MONEY)?))))
}

fn emeralds(count: u32) -> String {
    if count == 1 { "1 emerald".into() } else { format!("{count} emeralds") }
}

/// A click on one of the goods. The shop stays open after a left click.
fn clicked(e: MenuClicked) -> Result {
    let Some(at) = GOODS.iter().position(|good| good.slot == e.slot) else { return Ok(()) };
    let good = &GOODS[at];
    let most = (player::count(e.player, MONEY)? / good.price).min(MOST);
    if e.button == 1 && most > 1 {
        let ask = Dialog::confirm(good.name, Button::new("Buy").answer_with("buy", json!({"good": at})), "Never mind")
            .body(format!("They are {} each. How many do you want?", emeralds(good.price)))
            .input(Slider::new("count", "Count", 1..=most).step(1).initial(1));
        menu::close(e.menu)?;
        dialog::show(e.player, ask)?;
    } else {
        buy(e.player, good, 1)?;
        menu::update(e.menu, Change::new().item(PURSE, purse(e.player)?))?;
    }
    Ok(())
}

/// What the dialog sends: `good` is from its button and `count` from its
/// slider.
#[derive(Deserialize)]
struct Order {
    good: usize,
    count: u32,
}

/// The answer comes from the player's game, which may be changed. So it only
/// says what they want, and the price and the limits are looked up here.
fn answered(e: DialogAnswered) -> Result {
    let order: Order = e.read()?;
    match GOODS.get(order.good) {
        Some(good) if (1..=MOST).contains(&order.count) => buy(e.player, good, order.count),
        _ => Err("nobody sells that".into()),
    }
}

fn buy(buyer: Uuid, good: &Good, count: u32) -> Result {
    let price = good.price * count;
    // All of the price or nothing.
    if player::take(buyer, Take::new(MONEY).count(price).whole())?.taken < price {
        let sorry = format!("{} costs {}", good.name, emeralds(price));
        player::actionbar(buyer, Text::new(sorry).color(Color::RED))?;
        return Ok(());
    }
    for _ in 0..count {
        let (item, count) = good.gives[random_below(good.gives.len() as u32) as usize];
        player::give_or_drop(buyer, Item::new(item).count(count))?;
    }
    let thanks = Text::new(format!("{count} x {}", good.name)).color(Color::YELLOW).push(". Thank you!");
    player::actionbar(buyer, thanks)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::rc::Rc;
    use voxelcraft_mod::Value;
    use voxelcraft_mod::testing::Game;

    const ALEX: Uuid = Uuid(5);

    /// A game in which Alex has this many emeralds.
    fn game(emeralds: u32) -> (Game, Rc<Cell<u32>>) {
        let mut game = Game::server(start);
        let has = Rc::new(Cell::new(emeralds));
        let purse = has.clone();
        game.reply("player.take", move |args| {
            let wanted = args["count"].as_u64().unwrap() as u32;
            let taken = if wanted <= purse.get() { wanted } else { 0 };
            purse.set(purse.get() - taken);
            Ok(json!({"taken": taken, "left": purse.get()}))
        });
        game.reply("menu.update", |_| Ok(json!({"replaced": []})));
        used(&mut game, "minecraft:bell");
        (game, has)
    }

    /// Alex clicks on a block.
    fn used(game: &mut Game, block: &str) {
        game.send(json!({"event": "block.used", "player": ALEX, "level": "minecraft:overworld", "pos": [0, 64, 0],
            "block": {"id": block}, "face": "up", "item": null, "hand": "main", "sneaking": false}));
    }

    fn click(game: &mut Game, slot: usize, button: u8) {
        game.send(json!({"event": "menu.clicked", "player": ALEX, "menu": 1, "name": "menu", "slot": slot,
            "click": "pickup", "button": button}));
    }

    fn answer(game: &mut Game, payload: Value) {
        game.send(json!({"event": "dialog.answered", "player": ALEX, "dialog": 1, "id": "minecraft:buy",
            "payload": payload}));
    }

    /// The calls of one operation since the last time.
    fn calls(game: &mut Game, op: &str) -> Vec<Value> {
        game.take_calls().into_iter().filter(|call| call["op"] == op).collect()
    }

    #[test]
    fn a_bell_opens_the_shop_and_a_click_buys() {
        let (mut game, has) = game(2);
        let shop = calls(&mut game, "menu.show").remove(0);
        assert_eq!(shop["slots"].as_array().unwrap().len(), 1 + GOODS.len());
        assert_eq!(shop["slots"][0]["item"]["components"]["minecraft:custom_name"]["text"], "You have 2 emeralds");
        click(&mut game, 12, 0);
        let given = calls(&mut game, "player.give");
        assert_eq!((&given[0]["item"]["id"], &given[0]["count"]), (&json!("minecraft:torch"), &json!(16)));
        assert_eq!(has.get(), 1);
        // Too dear, and a slot without goods.
        click(&mut game, 14, 0);
        click(&mut game, PURSE, 0);
        assert!(calls(&mut game, "player.give").is_empty());
        assert_eq!((has.get(), game.trouble()), (1, vec![]));
        used(&mut game, "minecraft:stone");
        assert!(calls(&mut game, "menu.show").is_empty());
    }

    #[test]
    fn a_right_click_asks_how_many() {
        let (mut game, has) = game(10);
        click(&mut game, 16, 1);
        let ask = calls(&mut game, "dialog.show").remove(0);
        assert_eq!(ask["dialog"]["inputs"][0]["end"], 3.0);
        answer(&mut game, json!({"good": 3, "count": 3.0}));
        assert_eq!((has.get(), calls(&mut game, "player.give").len()), (1, 3));
        // Not enough for two: no question.
        click(&mut game, 10, 1);
        assert_eq!((has.get(), calls(&mut game, "dialog.show").len()), (0, 0));
        assert_eq!(game.trouble(), [""; 0]);
    }

    #[test]
    fn a_changed_game_gets_nothing_for_free() {
        let (mut game, has) = game(100);
        for order in [json!({"good": 9, "count": 1}), json!({"good": 0, "count": 0}), json!({"good": 0, "count": 17})] {
            answer(&mut game, order);
        }
        answer(&mut game, json!({"good": 0, "count": -4}));
        answer(&mut game, json!(null));
        assert_eq!((has.get(), game.trouble().len()), (100, 5));
    }
}
