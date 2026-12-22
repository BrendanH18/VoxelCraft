//! What the review of the merged v1.13 branch found (2026-12-22).

use super::*;

/// `fire` and `break_blocks` are two arguments of `world.explode`, and Java's
/// `ServerExplosion.explode` sets its fires whether or not blocks break.
#[test]
fn a_blast_that_leaves_the_blocks_still_sets_fires() {
    let (_f, mut game) = server("review-fire");
    let mut none = None;
    let at = high(&game);
    let stand = floor(&mut game, &mut none, HERE, at);
    let (from, to) = ([at[0] - 9, at[1] - 1, at[2] - 9], [at[0] + 9, at[1] - 1, at[2] + 9]);
    // It breaks in neither blast, so both have the same cells.
    ok(&mut game, json!({"op": "world.fill", "level": HERE, "from": from, "to": to, "block": "obsidian"}));
    let up = [at[0] + 9, at[1] + 4, at[2] + 9];
    let mut fires = |breaks: bool| {
        ok(
            &mut game,
            json!({"op": "world.explode", "level": HERE, "pos": stand, "power": 5, "fire": true,
            "break_blocks": breaks}),
        );
        let fire = json!({"op": "world.find_blocks", "level": HERE, "from": from, "to": up, "block": "fire"});
        let found = ok(&mut game, fire).as_array().unwrap().len();
        let clear = [from[0], at[1], from[2]];
        ok(&mut game, json!({"op": "world.fill", "level": HERE, "from": clear, "to": up, "block": "air"}));
        found
    };
    assert!(fires(true) > 0, "with broken blocks");
    assert!(fires(false) > 0, "without");
}

/// One mod's data file that can't be written keeps neither the level file,
/// with the players and everything else in it, nor other mods' from being
/// saved.
#[test]
fn a_mods_file_that_cant_be_written_doesnt_keep_the_world_from_being_saved() {
    let (f, mut game) = server("review-save");
    let mut alex = Some(join_player(&mut game, "Alex"));
    step(&mut game, &mut alex);
    game.save();
    assert_eq!(game.save_error, None);
    let before = f.text("world/level.txt");
    assert!(!before.contains("review_marker"));

    ok(&mut game, json!({"op": "storage.set", "key": "a", "value": 1}));
    // As a file the system won't let go of: on Windows any program that has
    // it open is enough.
    fs::create_dir_all(f.0.join("world/mods/puppet.json.tmp/full")).unwrap();
    game.run_console_command("scoreboard objectives add review_marker dummy");
    ok(&mut game, json!({"op": "player.give", "player": offline_uuid("Alex"), "item": "minecraft:diamond"}));
    game.save();
    assert!(game.save_error.is_some(), "the failure is told");
    assert!(f.text("world/level.txt").contains("review_marker"), "the rest of the world is saved");
}

/// Every operation `docs/mods.md` shows for server code works as it is shown,
/// but for the names and numbers that only stand for something.
#[test]
fn the_contracts_examples_work() {
    const DOCS: &str = include_str!("../../../../../docs/mods.md");
    let (_f, mut game) = server("review-docs");
    let mut alex = Some(join_player(&mut game, "Alex"));
    let id = offline_uuid("Alex").to_string();
    let stand = floor(&mut game, &mut alex, HERE, [0, 64, 0]);
    game.run_console_command("gamemode creative Alex");
    game.run_console_command("gamerule spawn_mobs false");
    ok(&mut game, json!({"op": "entity.teleport", "entity": id, "pos": stand}));
    ok(&mut game, json!({"op": "score.objective", "action": "create", "name": "gems"}));
    step(&mut game, &mut alex);

    let mut examples = Vec::new();
    let mut code: Option<String> = None;
    for line in DOCS.lines() {
        match (&mut code, line) {
            (None, "```json") => code = Some(String::new()),
            (Some(text), "```") => {
                let starts: Vec<usize> = text.match_indices("{\"op\": ").map(|(i, _)| i).collect();
                for (n, &start) in starts.iter().enumerate() {
                    let shown = &text[start..starts.get(n + 1).copied().unwrap_or(text.len())];
                    let mut values = serde_json::Deserializer::from_str(shown).into_iter::<Value>();
                    let request = values.next().unwrap().unwrap_or_else(|e| panic!("{shown}: {e}"));
                    examples.push((request, shown[values.byte_offset()..].trim().to_owned()));
                }
                code = None;
            }
            (Some(text), line) => *text += &format!("{line}\n"),
            _ => {}
        }
    }
    assert!(examples.len() > 60, "{}", examples.len());
    // The kick last: nothing works on somebody who is gone.
    examples.sort_by_key(|(request, _)| request["op"] == "player.kick");

    let (mut zombie, mut menu, mut dialog) = (String::new(), json!(7), json!(3));
    let mut wrong = Vec::new();
    for (request, reply) in examples {
        let op = request["op"].as_str().unwrap().to_owned();
        if ["key.", "hud.", "screen.", "client."].iter().any(|client| op.starts_with(client)) {
            continue;
        }
        if zombie.is_empty() || run(&mut game, json!({"op": "entity.get", "entity": zombie})).is_err() {
            let summon = json!({"op": "entity.summon", "level": HERE, "pos": [3.5, 64, 3.5], "type": "zombie",
                "data": {"PersistenceRequired": true}});
            zombie = ok(&mut game, summon).as_str().unwrap().to_owned();
        }
        let mut text = request.to_string();
        for player in [
            "5b3b6b3e-6c3f-4c5e-9d0a-0f2f3f1c9d11",
            "5627dd98-e6be-3c21-b8a8-e92344183641",
            "5627dd98-...",
            "0f1e2d3c-...",
            "b50ad385-829d-3141-a216-7e7d7539ba7f",
        ] {
            text = text.replace(player, &id);
        }
        text =
            text.replace("0b8f8a4e-2f0c-4e55-8f4e-6b1f3f2f7a10", &zombie).replace("\"gems:shop\"", "\"puppet:shop\"");
        let mut request: Value = serde_json::from_str(&text).unwrap();
        if request["menu"] == 7 {
            request["menu"] = menu.clone();
        }
        if request["dialog"] == 3 {
            request["dialog"] = dialog.clone();
        }
        if request["op"] == "score.objective" && request["action"] == "create" {
            ok(&mut game, json!({"op": "score.objective", "action": "remove", "name": "gems"}));
        }
        if op == "command.run" {
            // It runs in the Nether, which a server opens when it is needed.
            game.open_level(Dimension::Nether);
        }
        let got = run(&mut game, request.clone());
        if let (Ok(Value::Bool(got)), Ok(shown)) = (&got, serde_json::from_str::<Value>(&reply))
            && shown["ok"].is_boolean()
            && shown["ok"] != *got
        {
            wrong.push(format!("{request}: {got}, and the contract shows {shown}"));
        }
        println!("\n{request}\n  documented: {}\n  got: {got:?}", reply.replace('\n', " "));
        match (&got, op.as_str()) {
            (Ok(value), "menu.show") => menu = value["menu"].clone(),
            (Ok(value), "dialog.show") => dialog = value["dialog"].clone(),
            // A mob of a mod that isn't here.
            (Err(_), "mob.variant") => {}
            (Err(error), _) => wrong.push(format!("{request}: {error}")),
            _ => {}
        }
        step(&mut game, &mut alex);
    }
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
}
