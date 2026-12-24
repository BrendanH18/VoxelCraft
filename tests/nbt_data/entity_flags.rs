//! v1.15 map-maker flags through the same commands as a player's chat.
use super::*;
use voxelcraft::entity::{
    ItemEntity, Rng,
    decor::Decor,
    dragon::Fight,
    flags::Flag,
    minecart::{CartKind, Minecart},
    trident::Throw,
};
use voxelcraft::inventory::Stack;

const COW: &str = "@e[type=cow,limit=1]";
const PASS: &str = "Test passed. Count: 1";

#[test]
fn summon_data_selectors_and_predicates_see_the_same_mob() {
    let mut g = Game::new();
    let flags = "{NoAI:1b,NoGravity:1b,Invulnerable:1b,Silent:1b,Glowing:1b,Invisible:1b,CustomNameVisible:1b,HasVisualFire:1b,LeftHanded:1b}";
    g.ok(&format!("summon cow 8.5 150 10.5 {flags}"));
    assert_eq!(g.ok(&format!("execute if entity @e[type=cow,nbt={flags}]")), PASS);
    assert_eq!(g.ok(&format!("execute if data entity {COW} NoAI")), PASS);
    assert_eq!(g.ok(&format!("data get entity {COW} NoAI")), "Cow has the following entity data: 1b");
    let predicate = r#"execute as @e[type=cow] if predicate {type:"minecraft:entity_properties",entity:"this",predicate:{nbt:"{Silent:1b,NoAI:1b}"}}"#;
    assert_eq!(g.ok(predicate), "Test passed");
    let m = g.mob(MobKind::Cow);
    assert!(m.no_ai() && m.no_gravity() && m.invisible() && m.glowing() && m.silent());
    assert!(!m.burning && m.flags.has(Flag::HasVisualFire));
    assert!(m.flags.has(Flag::LeftHanded) && m.flags.has(Flag::CustomNameVisible));
    g.ok(&format!(r#"data merge entity {COW} {{CustomName:{{text:"Spot",bold:true}},NoAI:0b,PortalCooldown:31}}"#));
    assert_eq!(g.ok(&format!("execute unless data entity {COW} NoAI")), "Test passed");
    assert!(g.run(predicate).0.feedback.is_empty());
    assert!(!g.mob(MobKind::Cow).no_ai());
    assert!(g.mob(MobKind::Cow).silent());
    for key in ["Silent", "Glowing", "Invisible", "NoGravity", "HasVisualFire", "CustomNameVisible"] {
        g.ok(&format!("data remove entity {COW} {key}"));
        assert_eq!(g.ok(&format!("execute unless data entity {COW} {key}")), "Test passed");
    }
    for key in ["LeftHanded", "Invulnerable"] {
        g.ok(&format!("data modify entity {COW} {key} set value false"));
        assert_eq!(g.ok(&format!("data get entity {COW} {key}")), "Spot has the following entity data: 0b");
    }
    let m = g.mob(MobKind::Cow);
    assert_eq!(m.portal_cooldown, 31);
    assert!(m.flags.is_empty());
    g.ok(&format!("execute store success entity {COW} NoAI byte 1 run data get entity {COW} Health"));
    assert!(g.mob(MobKind::Cow).no_ai());
    g.ok(&format!("data remove entity {COW} CustomName"));
    assert_eq!(g.mob(MobKind::Cow).name.as_str(), None);
}

#[test]
fn a_summoned_cart_uses_the_common_schema_but_does_not_gain_mob_flags() {
    let mut g = Game::new();
    assert_eq!(
        g.ok(r#"summon minecart ~2 ~ ~ {CustomName:"Ferry",NoGravity:true,Invulnerable:true,NoAI:true,Silent:true}"#),
        "Summoned new Ferry"
    );
    assert_eq!(
        g.ok("execute if entity @e[type=minecart,name=Ferry,nbt={NoGravity:1b,Invulnerable:1b,Silent:1b}]"),
        PASS
    );
    assert_eq!(g.ok("execute unless data entity @e[type=minecart,limit=1] NoAI"), "Test passed");
    g.ok("data remove entity @e[type=minecart,limit=1] Invulnerable");
    assert_eq!(g.ok("execute if entity @e[type=minecart,nbt={Invulnerable:0b,NoGravity:1b}]"), PASS);
}

#[test]
fn invulnerability_ignores_ordinary_hits_but_not_creative_the_void_or_kill() {
    let mut g = Game::new();
    g.ok("summon cow 8 150 10 {Invulnerable:true,NoAI:true}");
    g.err(&format!("damage {COW} 2"));
    assert_eq!(g.mob(MobKind::Cow).health, 10.0);
    g.ok("gamemode creative Ada");
    g.ok(&format!("damage {COW} 2 player_attack by Ada"));
    assert_eq!(g.mob(MobKind::Cow).health, 8.0);
    g.err(&format!("damage {COW} 20"));
    g.ok(&format!("damage {COW} 4 out_of_world"));
    assert!(g.mob(MobKind::Cow).health < 8.0);
    g.ok(&format!("kill {COW}"));
    assert!(!g.mob(MobKind::Cow).alive());
}

#[test]
fn reload_and_data_edits_cover_all_existing_command_entity_lists() {
    let mut g = Game::new();
    for id in ["villager", "pig"] {
        g.ok(&format!(
            "summon {id} 8 150 10 {{NoAI:true,Rotation:[42f,25f],LeftHanded:true,CanPickUpLoot:true,PersistenceRequired:false}}"
        ));
    }
    let frozen = |g: &Game| {
        for kind in [MobKind::Villager, MobKind::Pig] {
            let m = g.mob(kind);
            let [body, head, pitch, ..] = m.pose_values();
            assert!((body.to_degrees() - 132.).abs() < 0.001, "{kind:?}");
            assert_eq!(head, 0., "{kind:?} has a body-relative head turn");
            assert!((pitch.to_degrees() + 25.).abs() < 0.001, "{kind:?}");
            assert_eq!(m.render_pose(0.)[..3], [body, head, pitch], "first frame for {kind:?}");
        }
    };
    frozen(&g);
    let e = &mut g.entities;
    e.items.push(ItemEntity::new(Stack::new(Item::DIAMOND, 1), FEET, DVec3::ZERO, 2.0, &mut Rng::new(5)));
    e.spawn_xp(FEET, 1);
    e.minecarts.push(Minecart::new(1, CartKind::Rideable, FEET));
    e.decor.push(Decor::dispensed_stand(FEET.as_ivec3(), 0.0));
    e.shoot_arrow(FEET, DVec3::X, 0.1, true);
    e.prime_tnt(FEET.as_ivec3(), false, None);
    e.throw_trident(
        Stack::new(voxelcraft::weapons::TRIDENT, 1),
        Throw {
            owner: PlayerId::HOST,
            eye: FEET,
            y_rot: 0.0,
            x_rot: 0.0,
            carry: DVec3::ZERO,
            on_ground: true,
            creative: false,
        },
    );
    e.crystals.place(FEET + DVec3::Z * 3.0);
    let end = Generator::for_dimension(1, Dimension::End);
    e.fight = Some(Fight::new(end.end().unwrap()));
    let ids = [
        "villager",
        "pig",
        "item",
        "experience_orb",
        "minecart",
        "armor_stand",
        "arrow",
        "tnt",
        "trident",
        "end_crystal",
        "ender_dragon",
    ];
    let flags = r#"{NoGravity:1b,Silent:1b,Glowing:1b,Invulnerable:1b,CustomNameVisible:1b,HasVisualFire:1b,PortalCooldown:26}"#;
    for id in ids {
        let target = format!("@e[type={id},limit=1]");
        g.ok(&format!("data merge entity {target} {flags}"));
        g.ok(&format!(r#"data merge entity {target} {{CustomName:{{text:"Map, ; {id}",color:"yellow"}}}}"#));
        assert_eq!(g.ok(&format!("execute if entity @e[type={id},nbt={flags}]")), PASS);
    }
    let stand = "@e[type=armor_stand,limit=1]";
    g.ok(&format!("data merge entity {stand} {{Invisible:1b,NoAI:1b}}"));
    assert_eq!(g.ok(&format!("execute unless data entity {stand} NoAI")), "Test passed");
    let mut props = std::collections::BTreeMap::new();
    g.entities.save_props(&mut props);
    let fight = g.entities.fight.as_ref().unwrap().serialize(&g.entities.crystals);
    g.entities = Entities::new(2);
    g.entities.load_props(&props);
    g.entities.fight = Some(Fight::load(end.end().unwrap(), Some(&fight)));
    frozen(&g);
    for id in ids {
        let target = format!("@e[type={id},limit=1]");
        assert_eq!(g.ok(&format!("execute if entity @e[type={id},nbt={flags}]")), PASS, "{id}");
        let name = g.ok(&format!("data get entity {target} CustomName"));
        assert!(name.contains(&format!("Map, ; {id}")) && name.contains("yellow"), "{name}");
        g.ok(&format!("data remove entity {target} Silent"));
        assert_eq!(g.ok(&format!("execute unless data entity {target} Silent")), "Test passed");
    }
    for kind in [MobKind::Villager, MobKind::Pig] {
        let m = g.mob(kind);
        assert!(m.no_ai() && m.can_pick_up_loot && !m.persistent, "{kind:?}");
    }
    assert_eq!(g.ok("execute if entity @e[type=armor_stand,nbt={Invisible:1b}]"), PASS);
    assert!(g.entities.crystals.list[0].invulnerable);
    g.ok("data remove entity @e[type=end_crystal,limit=1] Invulnerable");
    assert!(!g.entities.crystals.list[0].invulnerable);
}

#[cfg(feature = "client")]
#[test]
fn each_view_picks_a_name_while_forced_names_require_only_the_hud() {
    let mut g = Game::new();
    let viewer = &g.players[0].1.player;
    let camera = viewer.eye();
    let forward = viewer.forward();
    let pos = camera + forward.as_dvec3() * 2.25 - DVec3::Y * 0.55;
    g.entities.spawn(MobKind::Cow, pos);
    g.ok(&format!(r#"data merge entity {COW} {{CustomName:"Spot"}}"#));
    let maps = voxelcraft::world::maps::MapStorage::default();
    let shows = |g: &mut Game, i: usize, hud| {
        g.entities.set_name_view(&g.world, &g.players[i].1, 0, std::iter::once(&g.players[1 - i].1), hud, 0.25);
        let mesh = g.entities.mesh(&maps, camera, forward, 64., 0., 1.);
        mesh.names().iter().any(|part| !part.is_empty())
    };
    assert!(shows(&mut g, 0, true));
    assert!(!shows(&mut g, 1, true));
    g.players[1].1.player.pos = FEET + forward.as_dvec3();
    assert!(!shows(&mut g, 0, true), "a nearer player is under the crosshair");
    g.players[1].1.player.pos = FEET + DVec3::X * 4.0;
    g.ok(&format!("data merge entity {COW} {{CustomNameVisible:true}}"));
    assert!(shows(&mut g, 1, true));
    assert!(!shows(&mut g, 0, false));
    g.ok(&format!("data merge entity {COW} {{Invisible:true}}"));
    assert!(!shows(&mut g, 0, true));
    g.ok(&format!("data remove entity {COW} Invisible"));
    g.ok(&format!("data remove entity {COW} CustomName"));
    assert!(shows(&mut g, 0, true));
}
