//! What the review of the merged v1.13 branch found (2026-12-22).

use super::*;
use crate::nbt::{Compound, Tag};

/// What `nbt` components show counts only for a mod. A storage counts once
/// each time it is read, as in v1.12: counting it again as it is shown would
/// halve what players' and packs' texts can do.
#[test]
fn a_long_text_of_nbt_still_shows_without_mods() {
    let mut s = Scene::new();
    let list = Tag::List(vec![Tag::Int(0); 60_000]);
    let data: Compound = [("l".to_string(), list)].into_iter().collect();
    s.storage.set("t:big", data);
    let part = r#"{"nbt":"l","storage":"t:big"}"#;
    for count in [2, 50] {
        let line = format!("/tellraw @s [\"\",{}]", vec![part; count].join(","));
        let reply = s.run(&Mods::default(), 0, OPS, &line);
        assert!(reply.errors.is_empty(), "{count} components: {:?}", reply.errors);
    }
}

/// A copy costs what is in it: 12 commands could make 128 MiB of one full
/// command block for the price of its 4,096 cells. A stack's data is in
/// memory once, but in the save with each copy.
#[test]
fn a_mod_pays_for_what_it_copies() {
    let f = Folder::new("copies");
    f.code("puppet", &puppet());
    let mods = f.start();
    let mut s = Scene::new();
    let long = "x".repeat(30_000);
    let heavy = format!("stick[custom_data={{a:\"{}\"}}]", "x".repeat(8_000));
    for line in [
        "setblock 3 75 3 command_block".to_owned(),
        format!("setblock 5 75 3 command_block{{Command:\"say {long}\"}}"),
        "setblock 3 75 5 shulker_box".to_owned(),
        "setblock 5 75 5 shulker_box".to_owned(),
        format!("item replace block 5 75 5 container.0 with {heavy}"),
        "item replace entity Ada weapon.mainhand with stick".to_owned(),
        format!("item replace entity Bo weapon.mainhand with {heavy}"),
        "setblock 3 75 7 chest".to_owned(),
    ] {
        let says = s.says(&mods, &line);
        assert!(says.iter().any(|l| l.starts_with("Changed") || l.starts_with("Replaced")), "{says:?}");
    }
    let mut cost = |line: &str| {
        (0..10).for_each(|_| mods.refill());
        let before = fuel(&mods, "puppet");
        let reply = s.op(&mods, json!({"op": "command.run", "command": line})).unwrap();
        assert_eq!(reply["errors"], json!([]), "{line}");
        before - fuel(&mods, "puppet")
    };
    for (little, much, letters) in [
        ("clone 3 75 3 3 75 3 3 80 3", "clone 5 75 3 5 75 3 5 80 3", 30_000),
        ("clone 3 75 5 3 75 5 3 80 5", "clone 5 75 5 5 75 5 5 80 5", 8_000),
        (
            "item replace block 3 75 7 container.0 from entity Ada weapon.mainhand",
            "item replace block 3 75 7 container.0 from entity Bo weapon.mainhand",
            8_000,
        ),
        (
            "item replace block 3 75 7 container.0 from entity Ada weapon.mainhand",
            "item fill block 3 75 7 container.* from entity Bo weapon.mainhand",
            27 * 8_000,
        ),
        ("loot give Ada mine 3 75 5", "loot give Ada mine 5 75 5", 8_000),
        ("loot spawn 8 61 8 mine 3 75 5", "loot spawn 8 61 8 mine 5 75 5", 8_000),
    ] {
        let (a, b) = (cost(little), cost(much));
        // What `/data` takes to write as many, and up to twice that for how a
        // stack in a stack is written.
        let price = 3 * letters / 16 * limits::COMMAND_WORK_FUEL;
        assert!(b >= a + price && b < a + 2 * price, "{little} is {a}, {much} is {b}");
    }

    // A player copies as many as before, and a mod runs out.
    assert_eq!(s.says(&mods, "clone 5 75 3 5 75 3 6 75 3"), ["Successfully cloned 1 block(s)"]);
    for (to, n) in [("5 75 4", 2), ("5 76 3", 4), ("5 78 3", 8)] {
        let from = ["5 75 3 6 75 3", "5 75 3 6 75 4", "5 75 3 6 76 4"][n as usize / 4];
        assert_eq!(s.says(&mods, &format!("clone {from} {to}")), [format!("Successfully cloned {n} block(s)")]);
    }
    assert_eq!(s.says(&mods, "clone 5 75 3 6 79 4 7 75 3").len(), 1);
    let line = "clone 5 75 3 8 79 4 5 90 3";
    (0..10).for_each(|_| mods.refill());
    let mut view = View::default();
    let request = json!({"op": "command.run", "command": line});
    let ran = s
        .server(&mods, |server| mods.call("puppet", Event::Message, request, Some(Access { server, view: &mut view })));
    assert!(ran.unwrap_err().contains("ran out of fuel"));
    assert!(!mods.is_running("puppet"));
    assert_eq!(s.world.get_block(glam::IVec3::new(5, 90, 3)), Some(Block::AIR), "nothing was copied");
    assert!(s.says(&mods, line)[0].starts_with("Successfully cloned"));
}
