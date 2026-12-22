//! Not an example but a check: runs every function of `world`, `entity`,
//! `mob`, `command`, `score` and `effect` in the real game, so that the
//! crate's idea of the game's requests and replies is the game's own.
//! `src/app/mods/tests/examples.rs` types `/worlds do <part>` for each part
//! and reads what it says.

use std::collections::BTreeSet;
use std::fmt::Debug;
use std::panic::Location;

use voxelcraft_mod::command::{
    self, Caller, Permission, block, block_pos, boolean, choice, entities, greedy, int, item, literal, number, player,
    players, pos, text, word,
};
use voxelcraft_mod::effect::{self, Category};
use voxelcraft_mod::entity::{self, Operation};
use voxelcraft_mod::event::{
    BlockChanged, CommandTyped, EntityDied, EntityHurt, EntityRemoved, EntitySpawned, EventType, Explosion,
};
use voxelcraft_mod::mob;
use voxelcraft_mod::score::{self, Look, Slot};
use voxelcraft_mod::world::{self, HeightMap, Hit};
use voxelcraft_mod::{
    Answer, Block, BlockPos, Face, Handlers, Level, Result, Rotation, Uuid, Vec3, block_get, block_set, json,
};

/// The events that came.
type Heard = BTreeSet<String>;

voxelcraft_mod::entry!(server = start);

fn start(on: &mut Handlers<Heard>) -> Result<Heard> {
    let parts = ["world", "entity", "mob", "score", "effect", "command", "blast", "crater"];
    on.command("worlds")
        .description("Runs a part of the check")
        .permission(Permission::Gamemasters)
        .sub("do", choice("part", parts), |_, by, part| run(&by, &part).map(|()| "fine"))
        .sub(
            "read",
            (
                word("word"),
                text("text"),
                int("int", -5..=5),
                number("number", 0.0..),
                boolean("bool"),
                choice("choice", ["a", "b"]),
                literal("so"),
                greedy("rest"),
            ),
            |_, _, values| format!("{values:?}"),
        )
        .sub(
            "find",
            (
                player("one"),
                players("all"),
                command::entity("it"),
                entities("them"),
                pos("place"),
                block_pos("cell"),
                block("block"),
                item("item"),
            ),
            |_, by, values| found(&by, values).map(|()| "fine"),
        )
        .sub("maybe", (int("first", ..).optional(), word("second").optional()), |_, _, values| format!("{values:?}"))
        .sub("heard", (), |heard: &mut Heard, _, ()| format!("{:?}", std::mem::take(heard)));
    on.event(|heard: &mut Heard, _: EntitySpawned| note::<EntitySpawned>(heard));
    on.event(|heard: &mut Heard, _: EntityRemoved| note::<EntityRemoved>(heard));
    on.event(|heard: &mut Heard, _: EntityHurt| note::<EntityHurt>(heard));
    on.event(|heard: &mut Heard, _: EntityDied| note::<EntityDied>(heard));
    on.event(|heard: &mut Heard, _: Explosion| note::<Explosion>(heard));
    on.event(|heard: &mut Heard, _: CommandTyped| note::<CommandTyped>(heard));
    on.block_changed(["minecraft:gold_block"], |heard: &mut Heard, _: BlockChanged| note::<BlockChanged>(heard));
    on.before(|_, e: &CommandTyped| if e.text == "worlds never" { Answer::Cancel } else { Answer::Allow });
    Ok(Heard::new())
}

fn note<T: EventType>(heard: &mut Heard) {
    heard.insert(T::NAME.to_owned());
}

fn run(by: &Caller, part: &str) -> Result {
    let player = by.a_player()?;
    let (l, feet) = (by.level, by.pos);
    match part {
        "world" => blocks(l, feet).and_then(|()| looks(l, feet, player)),
        "entity" => animals(l, feet, player).and_then(|()| riders(l, feet)),
        "mob" => mobs(l, feet, player),
        "score" => scores(player),
        "effect" => effects(l, feet, player),
        "command" => commands(l, feet),
        "blast" => blast(l, feet, player),
        _ => crater(l, feet),
    }
}

/// An error with the line it is in when these aren't the same.
#[track_caller]
fn same<T: Debug + PartialEq>(is: T, wanted: T) -> Result {
    let line = Location::caller().line();
    if is == wanted { Ok(()) } else { Err(format!("line {line}: {is:?}, not {wanted:?}").into()) }
}

#[track_caller]
fn yes(it_is: bool) -> Result {
    same(it_is, true)
}

/// The game says no to this.
#[track_caller]
fn no<T: Debug>(result: Result<T>) -> Result {
    let line = Location::caller().line();
    result.map_or(Ok(()), |got| Err(format!("line {line}: it worked: {got:?}").into()))
}

/// In the air above whoever runs it.
fn above(feet: Vec3) -> BlockPos {
    feet.block().up(10)
}

fn blocks(l: Level, feet: Vec3) -> Result {
    let (at, far) = (above(feet), BlockPos::new(90_000, 64, 0));
    same(world::block(l, at)?, "minecraft:air".into())?;
    same(world::block(l, feet.block().up(-1))?, "minecraft:stone".into())?;
    same((world::is_loaded(l, at)?, world::is_loaded(l, far)?), (true, false))?;
    no(world::block(l, far))?;

    let bread = json!({"Items": [{"Slot": 3, "id": "minecraft:bread", "count": 2}]});
    yes(world::set_block(l, at, "minecraft:chest[facing=east]").data(bread).run()?)?;
    same(world::block(l, at)?.get("facing"), Some("east"))?;
    same(world::block_data(l, at)?.map(|d| d["Items"][0]["count"].clone()), Some(json!(2)))?;
    yes(world::block_snbt(l, at)?.is_some_and(|text| text.contains("minecraft:bread")))?;
    yes(world::set_block_data(l, at, json!({"CustomName": "Lunch"}))?)?;
    same(world::block_data(l, at)?.map(|d| d["CustomName"].clone()), Some(json!("Lunch")))?;
    same((world::block_data(l, at.up(1))?, world::block_snbt(l, at.up(1))?), (None, None))?;
    yes(!world::set_block(l, at, "minecraft:stone").keep().run()?)?;
    yes(world::set_block(l, at, "minecraft:stone").destroy().run()?)?;
    yes(world::set_block(l, at, "minecraft:glass").strict().run()?)?;

    let (from, to) = (at.up(3), BlockPos::new(at.x + 2, at.y + 5, at.z + 2));
    let fill = |block: &str| world::fill(l, from, to, block);
    same(fill("minecraft:glass").outline().run()?, 26)?;
    same(fill("minecraft:stone").hollow().run()?, 26)?;
    same(fill("minecraft:dirt").keep().run()?, 1)?;
    same(fill("minecraft:gold_block").only("minecraft:stone").run()?, 26)?;
    same(world::find_blocks(l, from, to, ["minecraft:gold_block"], None)?.len(), 26)?;
    same(world::find_blocks(l, from, to, ["#minecraft:dirt", "minecraft:gold_block"], 5)?.len(), 5)?;
    same(
        world::find_blocks(l, from, to, ["#minecraft:dirt"], None)?,
        vec![BlockPos::new(at.x + 1, at.y + 4, at.z + 1)],
    )?;
    same(fill("minecraft:stone").strict().run()?, 27)?;
    same(fill("minecraft:glass").run()?, 27)?;
    same(fill("minecraft:air").destroy().run()?, 27)?;

    let stone = world::state_id("minecraft:stone")?;
    same(block_set(l, at, stone), Some(true))?;
    same(block_get(l, at), Some(stone))?;
    for map in [
        None,
        Some(HeightMap::MotionBlocking),
        Some(HeightMap::MotionBlockingNoLeaves),
        Some(HeightMap::OceanFloor),
        Some(HeightMap::WorldSurface),
    ] {
        same(world::height(l, at.x, at.z, map)?, at.y + 1)?;
    }
    yes(world::biome(l, at)?.starts_with("minecraft:"))?;
    let light = world::light(l, at.up(1))?;
    yes(light.block < 16 && light.sky.is_none_or(|sky| sky < 16) && light.now.is_none_or(|now| now < 16))?;

    let bread = world::drop_item(l, at.up(2).center(), "minecraft:bread")
        .velocity(Vec3::new(0.0, 0.25, 0.0))
        .pickup_delay(100)
        .run()?;
    let lying = entity::get(bread)?;
    same((&*lying.kind, lying.health, lying.age.is_some()), ("minecraft:item", None, true))?;
    same(lying.velocity, Some(Vec3::new(0.0, 0.25, 0.0)))?;
    entity::remove(bread)
}

/// What [`blocks`] put over the player is there.
fn looks(l: Level, feet: Vec3, player: Uuid) -> Result {
    let (at, up) = (above(feet), Vec3::new(0.0, 1.0, 0.0));
    let from = feet + up * 2.0;
    let hit = world::raycast(l, from, up).run()?;
    let Some(Hit::Block(b)) = &hit else { return Err(format!("{hit:?}").into()) };
    same((b.pos, &*b.block.id, b.face), (at, "minecraft:stone", Some(Face::Down)))?;
    same((b.distance, b.point), (8.0, from + up * 8.0))?;
    same(world::raycast(l, from, up).distance(3.0).run()?, None)?;
    let inside = world::raycast(l, at.center(), up).run()?;
    yes(matches!(inside, Some(Hit::Block(b)) if b.face.is_none()))?;

    world::set_block(l, at.up(-4), "minecraft:water").run()?;
    let wet = world::raycast(l, from, up).fluids().run()?;
    yes(matches!(wet, Some(Hit::Block(b)) if b.pos == at.up(-4)))?;
    same(world::raycast(l, from, up).run()?, hit)?;
    world::set_block(l, at.up(-4), "minecraft:air").run()?;

    let (beside, there) = (feet + Vec3::new(3.0, 1.0, 0.0), Vec3::new(-1.0, 0.0, 0.0));
    let met = world::raycast(l, beside, there).distance(5.0).entities().run()?;
    let Some(Hit::Entity(e)) = &met else { return Err(format!("{met:?}").into()) };
    same((e.entity, &*e.kind), (player, "minecraft:player"))?;
    yes(e.distance < 3.0 && e.point.x > feet.x)?;
    same(world::raycast(l, beside, there).distance(5.0).entities().ignore([player]).run()?, None)
}

fn animals(l: Level, feet: Vec3, player: Uuid) -> Result {
    let place = feet + Vec3::new(4.0, 0.0, 0.0);
    // The land below has cows and sheep of its own.
    let data = json!({"Age": -6000, "Tags": ["one", "ours"], "CustomName": "Bess"});
    let cow = entity::summon(l, place, "minecraft:cow").data(data).rotation(Rotation::new(90.0, 0.0)).run()?;
    let e = entity::get(cow)?;
    same((e.uuid, &*e.kind, e.base, &*e.name), (cow, "minecraft:cow", None, "Bess"))?;
    same((e.level, e.pos, e.health, e.max_health), (l, place, Some(10.0), Some(10.0)))?;
    same((e.tags, e.age, e.passengers, e.vehicle), (vec!["one".into(), "ours".into()], Some(-6000), vec![], None))?;
    yes((e.rotation.yaw - 90.0).abs() < 0.01 && e.velocity.is_some() && e.on_ground.is_some())?;

    let sheep = entity::summon(l, place + Vec3::new(0.0, 0.0, 3.0), "minecraft:sheep");
    let sheep = sheep.data(json!({"Tags": ["ours"]})).run()?;
    let names = |find: entity::Find| -> Result<Vec<Uuid>> { Ok(find.run()?.into_iter().map(|e| e.uuid).collect()) };
    let both = || entity::find(l).tag("ours").kind("minecraft:cow").kind("minecraft:sheep");
    same(names(both().nearest(place))?, vec![cow, sheep])?;
    same(names(both().furthest(place))?, vec![sheep, cow])?;
    same(names(both().nearest(place).limit(1))?, vec![cow])?;
    same(names(both().near(place, 1.0))?, vec![cow])?;
    same(names(both().within(place - Vec3::new(1.0, 1.0, 1.0), place + Vec3::new(1.0, 1.0, 1.0)))?, vec![cow])?;
    same(names(entity::find(l).tag("one"))?, vec![cow])?;
    same(names(entity::find(l).tag("ours").kind("minecraft:sheep"))?, vec![sheep])?;
    entity::remove(sheep)?;
    no(entity::get(sheep))?;

    let next = place + Vec3::new(1.0, 0.0, 0.0);
    entity::teleport(cow, next).level(l).rotation(Rotation::new(-45.0, 10.0)).run()?;
    same(entity::get(cow)?.pos, next)?;
    let (slow, up) = (Vec3::new(0.25, 0.0, 0.0), Vec3::new(0.0, 0.5, 0.0));
    same((entity::set_velocity(cow, slow)?, entity::add_velocity(cow, up)?), (slow, slow + up))?;
    same(entity::velocity(cow)?, slow + up)?;
    entity::set_velocity(cow, Vec3::new(0.0, 0.0, 0.0))?;

    yes(entity::hurt(cow, 4.0).kind("minecraft:magic").by(player).run()?)?;
    same(entity::get(cow)?.health, Some(6.0))?;
    same(entity::heal(cow, 1.0)?, 7.0)?;
    same(entity::data(cow)?["CustomName"].clone(), json!("Bess"))?;
    yes(entity::snbt(cow)?.contains("Bess"))?;
    yes(entity::merge_data(cow, json!({"Age": 0}))?)?;
    same(entity::get(cow)?.age, Some(0))?;

    yes(entity::effect(cow, "minecraft:speed").ticks(200).amplifier(1).hide_particles().run()?)?;
    yes(entity::effect(cow, "minecraft:glowing").infinite().run()?)?;
    yes(entity::clear_effect(cow, "minecraft:speed")?)?;
    yes(!entity::clear_effect(cow, "minecraft:speed")?)?;
    yes(entity::clear_effect(cow, None)?)?;

    let health = "minecraft:max_health";
    let set = || entity::set_attribute(cow, health);
    let more = set().base(12.0).add("worlds:more", 0.5, Operation::AddMultipliedBase).run()?;
    same((more.base, more.value, more.default), (12.0, 18.0, 10.0))?;
    same(more.modifiers.len(), 1)?;
    let m = &more.modifiers[0];
    same((&*m.id, m.amount, m.operation), ("worlds:more", 0.5, Operation::AddMultipliedBase))?;
    same(entity::attribute(cow, health)?, more)?;
    same(set().add("worlds:more", 2.0, Operation::AddValue).run()?.value, 14.0)?;
    same(set().add("worlds:more", 1.0, Operation::AddMultipliedTotal).run()?.value, 24.0)?;
    same(set().reset().remove("worlds:more").run()?.value, 10.0)?;
    no(entity::attribute(cow, "minecraft:nothing"))?;

    same((entity::tag(cow, "two")?, entity::tag(cow, "two")?), (true, false))?;
    same((entity::untag(cow, "two")?, entity::untag(cow, "two")?), (true, false))?;
    // It stays for the commands.
    entity::tag(cow, "kept").map(drop)
}

fn riders(l: Level, feet: Vec3) -> Result {
    let place = feet + Vec3::new(-4.0, 0.0, 0.0);
    let pig = entity::summon(l, place, "minecraft:pig").run()?;
    let strider = entity::summon(l, place, "minecraft:strider").run()?;
    yes(entity::ride(pig, strider)?)?;
    same((entity::get(pig)?.vehicle, entity::get(strider)?.passengers), (Some(strider), vec![pig]))?;
    same((entity::dismount(pig)?, entity::dismount(pig)?), (true, false))?;
    entity::remove(strider)?;
    // This one dies, for the event.
    yes(entity::hurt(pig, 1000.0).run()?)?;
    // Only mobs, as with /summon.
    no(entity::summon(l, place, "minecraft:oak_boat").run())?;
    no(entity::summon(l, place, "minecraft:lightning_bolt").run())?;
    entity::lightning(l, feet + Vec3::new(7.0, 0.0, -7.0))
}

fn mobs(l: Level, feet: Vec3, player: Uuid) -> Result {
    let husk = entity::summon(l, feet + Vec3::new(0.0, 0.0, 6.0), "minecraft:husk").run()?;
    mob::move_to(husk, feet).speed(1.2).within(2.0).run()?;
    mob::move_to(husk, feet.block()).run()?;
    mob::move_to(husk, player).run()?;
    mob::look_at(husk, feet)?;
    mob::look_at(husk, player)?;
    mob::attack(husk, player, 1.2)?;
    mob::attack(husk, player, None)?;
    mob::stop(husk)?;
    same((mob::clear_intent(husk)?, mob::clear_intent(husk)?), (true, false))?;
    // This check has no mob of its own.
    no(mob::variant(husk, "worlds:ghoul"))?;
    mob::clear_variant(husk)?;
    no(mob::stop(player))?;
    entity::remove(husk)
}

fn scores(player: Uuid) -> Result {
    let create = || score::create("gems").criterion("dummy").title(json!({"text": "Gems"})).run();
    same((create()?, create()?), (true, false))?;
    yes(score::create("hearts").criterion("health").run()?)?;
    same(score::get("gems", player)?, None)?;
    score::set("gems", player, 3)?;
    same((score::add("gems", player, 2)?, score::get("gems", player)?), (5, Some(5)))?;
    same(score::add("gems", "#total", -4)?, -4)?;
    same(score::get("gems", "#total".to_owned())?, Some(-4))?;
    no(score::get("nothing", player))?;
    let all = score::objectives()?;
    let look = |name: &str| all.iter().find(|o| o.name == name).map(|o| (&*o.criterion, o.display));
    same((look("gems"), look("hearts")), (Some(("dummy", Look::Integer)), Some(("health", Look::Hearts))))?;
    for slot in [Slot::List, Slot::Sidebar, Slot::BelowName, Slot::TeamSidebar("dark_red".into())] {
        same((score::display(slot.clone(), "gems")?, score::display(slot.clone(), "gems")?), (true, false))?;
        yes(score::display(slot, None)?)?;
    }
    same((score::remove("gems")?, score::remove("gems")?, score::remove("hearts")?), (true, false, true))
}

fn effects(l: Level, feet: Vec3, player: Uuid) -> Result {
    let bell = "minecraft:block.bell.use";
    let all = [
        Category::Master,
        Category::Music,
        Category::Record,
        Category::Weather,
        Category::Block,
        Category::Hostile,
        Category::Neutral,
        Category::Player,
        Category::Ambient,
        Category::Ui,
    ];
    for category in all {
        same(effect::sound(bell).at(l, feet).category(category).volume(2.0).pitch(1.5).run()?, 1)?;
        effect::stop_sound().category(category).run()?;
    }
    same(effect::sound(bell).at_entity(player).to([player]).run()?, 1)?;
    same(effect::sound(bell).run()?, 1)?;
    let far = feet + Vec3::new(500.0, 0.0, 0.0);
    same(effect::sound(bell).at(l, far).run()?, 0)?;
    same(effect::sound(bell).at(l, far).min_volume(0.5).run()?, 1)?;
    effect::stop_sound().sound(bell).to([player]).run()?;
    effect::stop_sound().run()?;
    let hearts = || effect::particle("minecraft:heart", l, feet).count(5).delta(Vec3::new(0.5, 0.5, 0.5));
    same((hearts().run()?, hearts().speed(0.1).force().to([player]).run()?), (1, 1))?;
    no(effect::particle("minecraft:nothing", l, feet).run())
}

fn commands(l: Level, feet: Vec3) -> Result {
    let at = above(feet).up(2);
    let ran = command::run(&format!("setblock {} {} {} gold_block", at.x, at.y, at.z))?;
    same((ran.result, ran.feedback.len(), ran.errors.len()), (1, 1, 0))?;
    same(world::block(l, at)?.id, "minecraft:gold_block".into())?;
    let ran = command::run("no_such_command")?;
    same((ran.result, ran.errors.is_empty()), (0, false))?;
    let kept = entity::find(l).tag("kept").run()?;
    same(kept.len(), 1)?;
    let cow = kept[0].uuid;
    same(command::line("tag @s add seen").by(cow).run()?.result, 1)?;
    yes(entity::get(cow)?.tags.contains(&"seen".into()))?;
    let here = command::line("setblock ^ ^ ^1 air").level(l).pos(at.center() - Vec3::new(1.0, 0.0, 0.0));
    same(here.rotation(Rotation::new(-90.0, 0.0)).run()?.errors, vec![])?;
    same(world::block(l, at)?.id, "minecraft:air".into())
}

type Found = (Uuid, Vec<Uuid>, Uuid, Vec<Uuid>, Vec3, BlockPos, Block, voxelcraft_mod::Item);

/// `/worlds find @s @a <the cow> <the cow> ~ ~1 ~ ~ ~-1 ~ oak_log[axis=x] diamond`
fn found(by: &Caller, (one, all, it, them, place, cell, block, item): Found) -> Result {
    let me = by.a_player()?;
    same((one, all), (me, vec![me]))?;
    same((them, &*entity::get(it)?.kind), (vec![it], "minecraft:cow"))?;
    same((place, cell), (by.pos + Vec3::new(0.0, 1.0, 0.0), by.pos.block().up(-1)))?;
    same(block, "minecraft:oak_log[axis=x]".into())?;
    same((&*item.id, item.count), ("minecraft:diamond", 1))?;
    same(by.permission >= Permission::Gamemasters, true)?;
    entity::untag(it, "kept").map(drop)
}

/// They go off when this command is over.
fn blast(l: Level, feet: Vec3, player: Uuid) -> Result {
    let at = above(feet);
    for up in [0, 20, 40] {
        world::set_block(l, at.up(up), "minecraft:stone").run()?;
    }
    world::explode(l, at.center(), 3.0).by(player).run()?;
    world::explode(l, at.up(20).center(), 3.0).keep_blocks().run()?;
    world::explode(l, at.up(41).center(), 1.0).fire().run()
}

fn crater(l: Level, feet: Vec3) -> Result {
    let at = above(feet);
    same(world::block(l, at)?.id, "minecraft:air".into())?;
    same(world::block(l, at.up(20))?.id, "minecraft:stone".into())
}
