//! v1.13 Track 3: a custom mob on a real dedicated server, in a guest's game
//! and after a restart. The library here isn't built for tests, so its
//! registry is this whole process's: the mobs below have no `spawn`, and no
//! other test sees them.
use super::*;
use voxelcraft::mods::mobs::{self, Definition, textures};

fn ash_wolf() -> &'static Definition {
    static ONCE: std::sync::OnceLock<&'static Definition> = std::sync::OnceLock::new();
    ONCE.get_or_init(|| {
        let json = r#"{"name": "Ash Wolf", "base": "minecraft:wolf", "texture": "appear:entity/ash_wolf",
            "health": 44, "attack": 6, "fire_immune": true}"#;
        let def = mobs::register("appear", "ash_wolf", json).unwrap();
        let [w, h] = textures::size(def.base, false).unwrap();
        textures::supply(def, false, [w, h], [200, 60, 20, 255].repeat(w * h)).unwrap();
        // What the renderer does with the GPU's limit when it makes the atlas.
        assert_eq!(textures::layout(8192).left_out, 0);
        def
    })
}

/// Loads the server's chunks round its player, and leaves only the mobs by
/// `eye`: new chunks bring herds of their own.
fn load(host: &mut Game, eye: DVec3) {
    let centers = host.agents.chunk_loading_positions(&host.gamerules);
    host.world.set_player_centers(&centers);
    let until = Instant::now() + Duration::from_secs(60);
    while host.world.get_block(eye.floor().as_ivec3()).is_none() {
        host.world.update_background();
        assert!(Instant::now() < until, "waiting for the chunk");
        std::thread::sleep(Duration::from_millis(2));
    }
    host.mobs.entities.sync_chunk_entities(&mut host.world);
    host.mobs.entities.mobs.retain(|m| m.pos.distance(eye) < 9.0);
}

#[test]
fn a_custom_mob_reaches_a_guest_and_survives_a_restart() {
    let def = ash_wolf();
    let (dir, mut host, mut guest) = pair("custom");
    let eye = DVec3::new(0.5, 100.0, 0.5);
    host.agents.players.get_mut("Alex").unwrap().agent.session.player.pos = eye;
    load(&mut host, eye);
    host.mobs.entities.mobs.clear();
    // The server's own console, beside a plain wolf.
    let told = host.run_console_command("summon appear:ash_wolf 5.5 100 0.5");
    assert_eq!(told[0].words().to_string(), "Summoned new Ash Wolf");
    host.run_console_command("summon wolf 5.5 100 4.5");
    host.mobs.entities.ensure_mob_ids();
    let check = |game: &mut Game, stage: &str| {
        let mobs = &game.mobs.entities.mobs;
        assert_eq!(mobs.len(), 2, "{stage}");
        let i = mobs.iter().position(|m| m.custom().is_some()).unwrap_or_else(|| panic!("{stage}: no custom mob"));
        let (ash, wolf) = (&mobs[i], &mobs[1 - i]);
        assert_eq!((ash.kind, ash.shown_name(), ash.max_health()), (MobKind::Wolf, "Ash Wolf".into(), 44.0), "{stage}");
        assert_eq!((wolf.custom(), wolf.shown_name()), (None, "Wolf".into()), "{stage}");
        assert!(ash.custom_def().is_some_and(|d| std::ptr::eq(d, def)), "{stage}");
        // Drawn from its own texture, below the atlas; the wolf from the atlas.
        let own = |b: &&model::skins::SkinnedBox| (b.skins[0] >> 16) as usize >= model::skins::ATLAS_H;
        let mesh = mesh(game, eye);
        let (theirs, all) = (mesh.skinned().iter().filter(own).count(), mesh.skinned().len());
        assert!(theirs > 5 && all == theirs * 2, "{stage}: {theirs} of {all} boxes");
    };
    check(&mut host, "on the server");
    send(&mut host, &mut guest);
    check(&mut guest, "for the guest");
    // F3 names it to whoever looks at it, and says nothing of the wolf.
    let mut line = |z: f64| {
        let player = &mut guest.session.player;
        (player.pos, player.yaw, player.pitch) = (DVec3::new(4.0, 100.0, z), 0.0, -0.65);
        guest.custom_mob_line()
    };
    assert_eq!(line(0.5).as_deref(), Some("Mob: Ash Wolf (appear:ash_wolf, a wolf) 44.0 / 44.0"));
    assert_eq!(line(4.5), None);

    // A guest that lacks the mod, or a server that lost it, reads the id and
    // the name alone; `entity::custom` tests that copy. Here the server
    // stops and the chunk brings the mob back.
    assert!(host.stop_server());
    drop((guest, host));
    let mut host = open(&dir);
    let mut guest = join(&dir, &mut host, "Alex");
    load(&mut host, eye);
    check(&mut host, "on the restarted server");
    send(&mut host, &mut guest);
    check(&mut guest, "on rejoining");
    drop((guest, host));
    let _ = std::fs::remove_dir_all(dir);
}
