//! Common Entity fields on the object lists and on world-owned falls.
use super::*;
use voxelcraft::entity::{MobSound, flags::Flag};

const TYPES: &[&str] = &[
    "area_effect_cloud",
    "breeze_wind_charge",
    "dragon_fireball",
    "egg",
    "ender_pearl",
    "evoker_fangs",
    "experience_bottle",
    "eye_of_ender",
    "falling_block",
    "fireball",
    "firework_rocket",
    "ice_ball",
    "leash_knot",
    "lightning_bolt",
    "lingering_potion",
    "llama_spit",
    "ominous_item_spawner",
    "shulker_bullet",
    "small_fireball",
    "snowball",
    "splash_potion",
    "wind_charge",
    "wither_skull",
];
const PASS: &str = "Test passed. Count: 1";
const FLAGS: &str =
    "NoGravity:1b,Silent:1b,Glowing:1b,HasVisualFire:1b,CustomNameVisible:1b,Invulnerable:1b,PortalCooldown:37";

#[test]
fn commands_select_edit_and_reload_all_object_lists() {
    let mut g = Game::new();
    for &id in TYPES {
        let stack = if id == "ominous_item_spawner" { ",item:{id:'minecraft:bread'}" } else { "" };
        let nbt = format!(
            "{{Tags:[one,two],CustomName:{{text:'Map_{id}',bold:true}},{FLAGS},NoAI:true,Invisible:true{stack}}}"
        );
        assert_eq!(g.ok(&format!("summon {id} 6.5 151 7.5 {nbt}")), format!("Summoned new Map_{id}"));
        let check = format!("execute if entity @e[name=Map_{id},type={id},tag=one,tag=two,nbt={{{FLAGS}}}]");
        assert_eq!(g.ok(&check), PASS, "{id}");
        let t = format!("@e[type={id},limit=1]");
        for key in ["NoAI", "LeftHanded", "Invisible"] {
            assert_eq!(g.ok(&format!("execute unless data entity {t} {key}")), "Test passed", "{id} {key}");
        }
        g.ok(&format!(
            "data merge entity {t} {{PortalCooldown:12,Silent:0b,CustomName:{{text:'A, B; C',color:'gold'}}}}"
        ));
        assert_eq!(g.ok(&format!(r#"execute if entity @e[type={id},name="A, B; C",nbt={{PortalCooldown:12}}]"#)), PASS);
        assert_eq!(g.ok(&format!("execute unless data entity {t} Silent")), "Test passed");
        g.ok(&format!("execute store success entity {t} Silent byte 1 run data get entity {t} PortalCooldown"));
        g.check(id, "Silent", "1b");
    }
    g.reload();
    for &id in TYPES {
        if matches!(id, "lightning_bolt" | "leash_knot") {
            g.err(&format!("execute if entity @e[type={id}]"));
            continue;
        }
        let saved = FLAGS.replace(":37", ":12");
        let check = format!(r#"execute if entity @e[name="A, B; C",type={id},tag=one,tag=two,nbt={{{saved}}}]"#);
        assert_eq!(g.ok(&check), PASS, "{id}");
        g.check(id, "CustomName.color", "\"gold\"");
        let t = format!("@e[type={id},limit=1]");
        for key in ["Silent", "Glowing", "HasVisualFire", "CustomNameVisible", "CustomName", "NoGravity"] {
            g.ok(&format!("data remove entity {t} {key}"));
            assert_eq!(g.ok(&format!("execute unless data entity {t} {key}")), "Test passed", "{id} {key}");
        }
        for (key, value) in [("Invulnerable", "0b"), ("PortalCooldown", "0")] {
            g.ok(&format!("data remove entity {t} {key}"));
            g.check(id, key, value);
        }
    }
}

#[test]
fn execute_summon_edits_the_same_cloud_and_clamps_cooldown() {
    let mut g = Game::new();
    g.ok("execute summon area_effect_cloud run data merge entity @s {CustomName:'x',Silent:1b,PortalCooldown:999999}");
    assert_eq!(g.ok("execute if entity @e[name=x,nbt={PortalCooldown:65535,Silent:1b}]"), PASS);
    g.ok("data modify entity @e[name=x,limit=1] PortalCooldown set value -42");
    g.check("area_effect_cloud", "PortalCooldown", "0");
    g.ok("data remove entity @e[name=x,limit=1] CustomName");
    g.err("execute if entity @e[name=x]");
}

#[test]
fn no_gravity_preserves_a_falls_velocity_age_tags_and_tile() {
    let mut g = Game::new();
    g.ok("summon falling_block 5.5 151 7.5 {BlockState:'minecraft:chest',TileEntityData:{CustomName:'Box, 2; eggs'},Tags:[fall,map],NoGravity:1b,Glowing:1b,CustomName:'Hover',PortalCooldown:9}");
    for _ in 0..5 {
        g.world.tick_falling(0.05);
    }
    g.reload();
    let f = &g.world.falling_blocks()[0];
    assert_eq!(f.pos, DVec3::new(5., 151., 7.));
    assert!(f.look().0.has(Flag::Glowing));
    g.check("falling_block", "Time", "5");
    g.check("falling_block", "PortalCooldown", "9");
    g.check("falling_block", "TileEntityData.CustomName", "\"Box, 2; eggs\"");
    assert_eq!(g.ok("execute if entity @e[name=Hover,tag=map,tag=fall]"), PASS);
    g.ok("data modify entity @e[name=Hover,limit=1] Motion set value [0.1d,0.25d,0d]");
    g.world.tick_falling(0.05);
    let pos = g.world.falling_blocks()[0].pos;
    assert!((pos - DVec3::new(5.1, 151.25, 7.)).length() < 1e-6, "{pos:?}");
    g.ok("data merge entity @e[name=Hover,limit=1] {NoGravity:0b,Motion:[0d,0d,0d]}");
    g.world.tick_falling(0.05);
    assert!(g.world.falling_blocks()[0].pos.y < pos.y);
    g.ok("data merge entity @e[name=Hover,limit=1] {Time:600,NoGravity:1b}");
    g.world.tick_falling(0.05);
    assert!(g.world.falling_blocks().is_empty());
}

#[test]
fn no_gravity_removes_only_downward_acceleration() {
    let mut g = Game::new();
    for (i, id) in ["snowball", "llama_spit", "experience_bottle", "ender_pearl", "splash_potion", "shulker_bullet"]
        .into_iter()
        .enumerate()
    {
        g.ok(&format!("summon {id} {} 151 5.5 {{NoGravity:1b,Motion:[0.1d,0d,0d]}}", 3.5 + i as f64 * 2.));
    }
    g.reload();
    g.tick();
    let vertical = |g: &Game| {
        let e = &g.entities;
        [
            e.thrown[0].velocity().y,
            e.thrown[1].velocity().y,
            e.thrown[2].velocity().y,
            e.pearls[0].vel.y,
            e.potions[0].vel.y,
            e.shulker_bullets[0].pos.y - 151.,
        ]
    };
    assert_eq!(vertical(&g), [0.; 6]);
    let snowball = &g.entities.thrown[0];
    assert!(snowball.pos.x > 3.5 && snowball.velocity().x > 0. && snowball.velocity().x < 2.);
    g.ok("execute as @e[nbt={NoGravity:1b}] run data remove entity @s NoGravity");
    g.tick();
    let v = vertical(&g);
    assert!(v.iter().all(|&y| y < 0.), "{v:?}");
}

#[test]
fn silent_lightning_still_flashes_and_counts_down() {
    let mut g = Game::new();
    g.ok("summon lightning_bolt 4 151 5 {CustomName:'Quiet',PortalCooldown:4}");
    g.ok("summon lightning_bolt 12 151 5 {CustomName:'Loud',Silent:1b}");
    g.ok("data merge entity @e[name=Quiet,limit=1] {Silent:1b}");
    g.ok("data remove entity @e[name=Loud,limit=1] Silent");
    let ctx = Ctx {
        players: Vec::new(),
        daylight: 1.,
        spawn_light: voxelcraft::simulation::lighting::SpawnLight::DAY,
        spawning: false,
        raining: false,
        dimension: Dimension::Overworld,
    };
    g.entities.tick_lightning(0.05, &mut g.world, &ctx, false);
    assert!(g.entities.lightning.iter().all(|b| b.visible() && b.life == 1));
    let thunder: Vec<_> = g
        .tick()
        .into_iter()
        .filter_map(|ev| match ev {
            EntityEvent::Sound { sound: MobSound::Thunder, pos } => Some(pos),
            _ => None,
        })
        .collect();
    assert_eq!(thunder, [DVec3::new(12.5, 151., 5.5)]);
    assert_eq!(g.ok("execute if entity @e[name=Quiet,nbt={Silent:1b,PortalCooldown:3}]"), PASS);
}

#[test]
fn cooldowns_resume_on_the_normal_portal_and_timed_object_ticks() {
    let mut g = Game::new();
    let travelling = [
        "snowball",
        "fireball",
        "dragon_fireball",
        "wither_skull",
        "ender_pearl",
        "splash_potion",
        "eye_of_ender",
        "shulker_bullet",
        "firework_rocket",
        "area_effect_cloud",
        "falling_block",
    ];
    for id in travelling {
        g.ok(&format!("summon {id} 5.5 151 3.5 {{PortalCooldown:4}}"));
    }
    g.ok("summon evoker_fangs 3.5 151 5.5 {Warmup:3,PortalCooldown:4}");
    g.ok("summon ominous_item_spawner 3.5 151 6.5 {item:{id:'minecraft:bread'},spawn_item_after_ticks:9L,PortalCooldown:4}");
    g.reload();
    g.entities.portal_departures(&g.world, true, &mut Default::default());
    g.world.falling_portal_departures(|w, aabb, cd| {
        voxelcraft::entity::portal_travel::step(w, aabb, true, cd, &mut |_| true)
    });
    for id in travelling {
        g.check(id, "PortalCooldown", "3");
    }
    g.tick();
    g.entities.tick_trial(&mut g.world, &[], TrialRules { spawner_blocks: true, spawn_mobs: false, peaceful: false });
    g.check("evoker_fangs", "PortalCooldown", "3");
    g.check("ominous_item_spawner", "PortalCooldown", "3");
}

#[test]
fn silent_projectiles_still_land_and_emit_their_bursts() {
    for silent in [true, false] {
        let mut g = Game::new();
        for (i, id) in [
            "experience_bottle",
            "splash_potion",
            "fireball",
            "wither_skull",
            "wind_charge",
            "shulker_bullet",
            "ice_ball",
        ]
        .into_iter()
        .enumerate()
        {
            let x = 2 + i as i32 * 2;
            g.world.set_block(IVec3::new(x, 149, 4), Block::STONE);
            g.ok(&format!("summon {id} {x}.5 150.25 4.5 {{Motion:[0d,-1d,0d],Silent:{silent}}}"));
        }
        g.ok(&format!("summon evoker_fangs 2.5 151 6.5 {{Warmup:0,Silent:{silent}}}"));
        let events = (0..3).flat_map(|_| g.tick()).collect::<Vec<_>>();
        let points: u32 = g.entities.orbs.iter().map(|o| o.value * o.count).sum();
        assert!((3..=11).contains(&points), "{points} points after {events:?}");
        assert_eq!(
            events
                .iter()
                .filter(|e| matches!(e, EntityEvent::PotionSplashed { silent: s, .. } if *s == silent))
                .count(),
            2
        );
        assert!(events.iter().any(|e| matches!(e, EntityEvent::Explosion { silent: s, .. } if *s == silent)));
        assert!(events.iter().any(|e| matches!(e, EntityEvent::WitherBlast { silent: s, .. } if *s == silent)));
        assert!(events.iter().any(|e| matches!(e, EntityEvent::WindBurst(b) if b.silent == silent)));
        let sounded = |cue| events.iter().any(|e| matches!(e, EntityEvent::Sound { sound, .. } if *sound == cue));
        assert_eq!(sounded(MobSound::Shulker(voxelcraft::entity::shulker::Cue::BulletHit)), !silent);
        assert_eq!(sounded(MobSound::Illager(voxelcraft::entity::illager::Cue::Fangs)), !silent);
        assert_eq!(sounded(MobSound::Event(voxelcraft::event_cues::Cue::IceBallBreak)), !silent);
    }
}

#[test]
fn a_damaged_bullet_keeps_the_crit_burst_when_silent() {
    use voxelcraft::particles::{Kind, Request};
    for silent in [true, false] {
        let mut g = Game::new();
        g.ok(&format!("summon shulker_bullet 8 151 7 {{Silent:{silent}}}"));
        g.ok("damage @e[type=shulker_bullet,limit=1] 1");
        assert!(g.entities.shulker_bullets.is_empty());
        assert!(
            g.entities
                .particles
                .drain()
                .any(|p| matches!(p, Request::Burst(b) if b.kind == Kind::Crit && b.count == 15))
        );
        let hurt = MobSound::Shulker(voxelcraft::entity::shulker::Cue::BulletHurt);
        let events = g.tick();
        let heard = events.iter().any(|ev| matches!(ev, EntityEvent::Sound { sound, .. } if *sound == hurt));
        assert_eq!(heard, !silent);
    }
}

#[test]
fn silent_anvils_land_and_cancelled_falls_still_emit_particles() {
    let mut g = Game::new();
    for (x, block, silent) in [(3, "anvil", true), (5, "anvil", false), (7, "sand", true), (9, "sand", false)] {
        g.world.set_block(IVec3::new(x, 149, 5), Block::STONE);
        let cancel = block == "sand";
        g.ok(&format!("summon falling_block {x}.5 150.5 5.5 {{BlockState:'minecraft:{block}',Silent:{silent},CancelDrop:{cancel}}}"));
    }
    g.reload();
    for _ in 0..10 {
        g.world.tick_falling(0.05);
    }
    for x in [3, 5] {
        assert!(g.world.get_block(IVec3::new(x, 150, 5)).is_some_and(Block::is_anvil));
    }
    let sounds: Vec<_> = g
        .world
        .take_env_cues()
        .into_iter()
        .filter_map(|(pos, cue)| (cue == voxelcraft::env_cues::Cue::AnvilLand).then_some(pos.x))
        .collect();
    assert_eq!(sounds, [5]);
    assert_eq!(g.world.take_break_sounds(), [(IVec3::new(9, 150, 5), Block::SAND)]);
    let mut bits: Vec<_> = g
        .world
        .particles
        .drain()
        .filter_map(|r| match r {
            voxelcraft::particles::Request::Break { cell, block: Block::SAND } => Some(cell.x),
            _ => None,
        })
        .collect();
    bits.sort_unstable();
    assert_eq!(bits, [7, 9]);
}
