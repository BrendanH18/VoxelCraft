//! A real dedicated server and a windowless guest use the desktop adapter
//! on both ends. Only the actual GPU submission is left out.
use super::*;
use crate::app::{Gpu, Shell, resource_packs::Packs, server, settings::Settings};
use crate::entity::{Mob, PlayerId, model, nether::Weapon};
use crate::inventory::StackName;
use crate::inventory::components::{dyed_color, with_dyed_color};
use crate::item::Item;
use glam::Vec3;

mod beams_and_wolves;
mod custom_mobs;
mod flying;

// A host and two guests can exhaust a Windows test thread's stack.
// Box each game at creation so helpers never return several games by value.
pub(super) fn join(dir: &Path, host: &mut Game, name: &str) -> Box<Game> {
    let address = host.lan.host.as_ref().unwrap().address;
    let args = crate::parse_args_from([
        "--join".into(),
        address.to_string(),
        "--profile".into(),
        name.into(),
        "--screenshot".into(),
        "unused.png".into(),
    ])
    .unwrap();
    let mut settings = Settings { render_distance: 2, ..Default::default() };
    let shell = Shell {
        renderer: Gpu::none(),
        audio: crate::audio::Audio::silent(),
        packs: Packs::load(None, &[], &mut settings, &[]),
        settings,
        settings_path: None,
        session_options: Default::default(),
        updates: crate::update::Updater::new(dir, crate::update::Source::GitHub, false),
        gilrs: None,
        loading: None,
        mods: Default::default(),
    };
    let mut guest =
        Box::new(Game::start(shell, &args, dir, "lan-client", None, crate::app::startup::WorldData::guest()));
    guest.lan.client = Some(Connection::connect(address, name).unwrap());
    guest.lan.offline_render_distance = Some(2);
    guest.arrival = None;
    guest.placed = true;
    pump(host, &mut guest, |g| g.lan.welcomed);
    guest
}

#[track_caller]
pub(super) fn pump(host: &mut Game, guest: &mut Game, done: impl Fn(&Game) -> bool) {
    let until = Instant::now() + Duration::from_secs(20);
    while !done(guest) {
        host.poll_lan();
        guest.poll_lan();
        assert!(guest.lan.lost.is_none(), "{:?}", guest.lan.lost);
        assert!(Instant::now() < until, "waiting for the guest");
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[track_caller]
pub(super) fn send(host: &mut Game, guest: &mut Game) {
    // Advance a marker in State without touching the guest's caches.
    let marker = (guest.day_time + 0.125).fract();
    host.day_time = marker;
    host.send_lan_state();
    pump(host, guest, |g| g.lan.ready && g.day_time == marker);
}

/// Waits until the host has read what the guest sent, and the guest sees the
/// result. The answer to `/list` tells: another line, such as that the guest
/// joined, may still have been on its way.
#[track_caller]
pub(super) fn settle(host: &mut Game, guest: &mut Game) {
    let answers = |g: &Game| g.console.lines.iter().filter(|l| l.as_str().contains(" players online: ")).count();
    let before = answers(guest);
    guest.lan_command("/list");
    pump(host, guest, |g| answers(g) > before);
    send(host, guest);
}

fn mesh(game: &mut Game, eye: DVec3) -> &model::EntityMesh {
    // The normal render path interpolates the pose, including the swing
    // and walk, before submitting the model and its held items.
    game.mobs.entities.mesh(&game.world.maps, eye, Vec3::X, 100.0, 0.0, 0.5)
}

pub(super) fn open(dir: &Path) -> Box<Game> {
    let mut config = server::tests::test_config(dir);
    config.view_distance = 2;
    config.simulation_distance = 2;
    Box::new(server::tests::start_test_server_with(config))
}

pub(super) fn pair(test: &str) -> (PathBuf, Box<Game>, Box<Game>) {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("target/test-servers")
        .join(format!("lan-appearance-{test}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let mut host = open(&dir);
    let guest = join(&dir, &mut host, "Alex");
    (dir, host, guest)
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
fn summoned_giant_reaches_a_guest_and_survives_a_restart() {
    use crate::entity::equipment::Slot;
    let (dir, mut host, mut guest) = pair("giant");
    let eye = DVec3::new(0.5, 100.0, 0.5);
    host.agents.players.get_mut("Alex").unwrap().agent.session.player.pos = eye;
    load(&mut host, eye);
    host.mobs.entities.mobs.clear();
    host.run_console_command(concat!(
        "summon giant 5.5 100 0.5 {Health:74f,PersistenceRequired:1b,Rotation:[45f,0f],",
        r#"CustomName:"Atlas",Tags:["guard"],equipment:{mainhand:{id:"minecraft:bow"},offhand:{id:"minecraft:apple"}}}"#,
    ));
    host.mobs.entities.ensure_mob_ids();
    let check = |game: &mut Game| {
        let m = &game.mobs.entities.mobs[0];
        assert_eq!((m.kind, m.health, m.shown_name()), (MobKind::Giant, 74.0, "Atlas".into()));
        assert_eq!(m.pos, DVec3::new(5.5, 100.0, 0.5));
        // The LAN snapshot rounds angles to a thousandth of a radian.
        assert_eq!(r3(m.yaw.into()), r3(135_f64.to_radians()));
        assert_eq!((m.shape().half_width, m.shape().height), (1.8, 12.0));
        assert_eq!(m.equipment.get(Slot::MainHand).unwrap().item, Item::BOW);
        assert_eq!(m.equipment.get(Slot::OffHand).unwrap().item, Item::APPLE);
        let picture = mesh(game, eye);
        assert!(picture.skinned().len() >= 6);
        assert_eq!(picture.held_items().iter().map(|h| h.stack.item).collect::<Vec<_>>(), [Item::BOW, Item::APPLE]);
    };
    check(&mut host);
    send(&mut host, &mut guest);
    check(&mut guest);

    assert!(host.stop_server());
    drop((guest, host));
    let mut host = open(&dir);
    let mut guest = join(&dir, &mut host, "Alex");
    load(&mut host, eye);
    check(&mut host);
    let m = &host.mobs.entities.mobs[0];
    assert!(m.persistent && m.tags.has("guard"));
    send(&mut host, &mut guest);
    check(&mut guest);
    drop((guest, host));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn guest_models_follow_live_poses_conversions_and_level_changes() {
    let (dir, mut host, mut guest) = pair("levels");
    let eye = DVec3::new(0.5, 100.0, 0.5);
    host.agents.players.get_mut("Alex").unwrap().agent.session.player.pos = eye;
    let at = eye + DVec3::X * 7.0;
    let mut strider = Mob::new(MobKind::Strider, at, 0.0);
    strider.hold_still(&host.world, at + DVec3::X);
    assert_eq!(strider.look()["cold"], true);
    strider.tick_count = 234;
    strider.age = -24000;
    let mut piglin = Mob::new(MobKind::Piglin, at + DVec3::Z * 2.0, 0.0);
    piglin.set_nether_weapon(Weapon::GoldenSword);
    piglin.swing.anim = 0.5;
    let n = piglin.nether.as_mut().unwrap();
    n.offhand = Some(Stack::new(Item::GOLD_INGOT, 1));
    n.zombify = 1.0;
    let horse_at = at - DVec3::Z * 2.0;
    let mut horse = Mob::new(MobKind::Horse, horse_at, 0.0);
    horse.name = StackName::new("Overworld").unwrap();
    (horse.limb_phase, horse.limb_amp) = (10.75, 0.375);
    horse.in_water = true;
    horse.anim.tail_counter = 6;
    let s = horse.mount.as_mut().unwrap();
    s.slots[0] = Some(Stack::new(Item::SADDLE, 1));
    let leather = Stack::new(Item::LEATHER_HORSE_ARMOR, 1);
    s.slots[1] = Some(with_dyed_color(leather, Some([19, 21, 203])));
    s.rider = Some(PlayerId(42));
    let mut cube = Mob::new(MobKind::MagmaCube, at + DVec3::X * 15.0, 0.0);
    cube.set_size(7);
    cube.on_ground = true;
    host.mobs.entities.mobs = vec![strider, piglin, horse, cube];
    host.mobs.entities.ensure_mob_ids();
    host.mobs.entities.snapshot_positions();
    send(&mut host, &mut guest);
    let mobs = &guest.mobs.entities.mobs;
    assert_eq!(mobs.len(), 4);
    assert!(mobs[0].is_baby() && mobs[0].tick_count == 234);
    assert_eq!((mobs[1].swing.anim, mobs[2].limb_phase, mobs[2].limb_amp), (0.5, 10.75, 0.375));
    assert!(mobs[2].in_water);
    assert_eq!(mobs[2].anim.tail_counter, 6);
    assert_eq!(mobs[3].size, 7);
    let (expected, actual) = (mesh(&mut host, eye), mesh(&mut guest, eye));
    assert!(!expected.skinned().is_empty());
    assert_eq!(expected.skinned(), actual.skinned());
    assert_eq!(actual.held_items().len(), 2);
    assert_eq!(actual.held_items()[1].stack.item, Item::GOLD_INGOT);
    assert_eq!(actual.held_items()[1].transform, expected.held_items()[1].transform);

    // All these changes happen before the next one-second refresh.
    host.mobs.entities.snapshot_positions();
    host.mobs.entities.mobs[0].age = 0;
    host.mobs.entities.mobs[1].swing.anim = 0.75;
    let n = host.mobs.entities.mobs[1].nether.as_mut().unwrap();
    n.offhand = None;
    n.zombify = 0.0;
    host.mobs.entities.mobs[2].anim.tail_counter = 0;
    host.mobs.entities.mobs[2].in_water = false;
    host.mobs.entities.mobs[2].animate_replica(0.05);
    host.mobs.entities.mobs[2].hurt = 0.4;
    host.mobs.entities.mobs[2].limb_amp = motion::HURT_KICK;
    let s = host.mobs.entities.mobs[2].mount.as_mut().unwrap();
    s.slots[1] = Some(leather);
    s.rider = None;
    send(&mut host, &mut guest);
    let mobs = &guest.mobs.entities.mobs;
    assert!(!mobs[0].is_baby() && !mobs[2].in_water);
    assert!(!mobs[1].nether.as_ref().unwrap().is_admiring());
    let s = mobs[2].mount.as_ref().unwrap();
    assert!(!s.ridden() && dyed_color(&s.slots[1].unwrap()).is_none());
    assert_eq!(mobs[2].anim.tail_counter, 0);
    assert_eq!(mobs[2].limb_amp, motion::HURT_KICK);
    assert_eq!(mesh(&mut host, eye).skinned(), mesh(&mut guest, eye).skinned());

    // Entities::zombify preserves the uid. Replace the model immediately,
    // and send its periodic look even though this uid is already known.
    let old = &host.mobs.entities.mobs[1];
    let mut converted = Mob::new(MobKind::ZombifiedPiglin, old.pos, 0.0);
    converted.uid = old.uid;
    converted.name = StackName::new("Converted").unwrap();
    converted.held = Some(Weapon::GoldenSpear);
    host.mobs.entities.mobs[1] = converted;
    send(&mut host, &mut guest);
    let changed = &guest.mobs.entities.mobs[1];
    assert_eq!((changed.kind, changed.held), (MobKind::ZombifiedPiglin, Some(Weapon::GoldenSpear)));
    assert!(changed.nether.is_none());
    assert_eq!(changed.name.as_str(), Some("Converted"));

    // Both levels can have a horse with this uid. The first snapshot of
    // the new level must bring its own name as well as its current gear.
    let mut observer = join(&dir, &mut host, "Bo");
    host.agents.players.get_mut("Bo").unwrap().agent.session.player.pos = eye;
    host.agents.players.get_mut("Alex").unwrap().dimension = Some(Dimension::Nether);
    assert_eq!(host.place_returning_guest("Alex"), Dimension::Nether);
    let level = host.open_level(Dimension::Nether);
    let mut other = Mob::new(MobKind::Horse, horse_at, 0.0);
    other.uid = host.mobs.entities.mobs[2].uid;
    other.name = StackName::new("Nether").unwrap();
    other.mount.as_mut().unwrap().slots[1] = Some(with_dyed_color(leather, Some([0, 0, 0])));
    host.levels[level].entities.mobs = vec![other];
    send(&mut host, &mut guest);
    assert_eq!(guest.dimension, Dimension::Nether);
    let [horse] = guest.mobs.entities.mobs.as_slice() else { panic!("only the Nether horse") };
    assert_eq!(horse.name.as_str(), Some("Nether"));
    assert_eq!(dyed_color(&horse.mount.as_ref().unwrap().slots[1].unwrap()), Some([0; 3]));
    pump(&mut host, &mut observer, |g| g.lan.ready);
    assert_eq!(observer.dimension, Dimension::Overworld);
    let seen = &observer.mobs.entities.mobs;
    assert_eq!(seen.len(), 4);
    assert_eq!(seen[2].uid, horse.uid);
    assert_eq!(seen[2].name.as_str(), Some("Overworld"));
    assert_eq!(dyed_color(&seen[2].mount.as_ref().unwrap().slots[1].unwrap()), None);
    host.levels[level].entities.mobs[0].pos = eye + DVec3::X * 160.0;
    send(&mut host, &mut guest);
    assert!(guest.mobs.entities.mobs.is_empty());
    let returning = &mut host.levels[level].entities.mobs[0];
    returning.pos = horse_at;
    returning.baby = true;
    // An oversized stride must stay finite when the baby model scales it.
    (returning.limb_phase, returning.limb_amp) = (f32::MAX, f32::MAX);
    send(&mut host, &mut guest);
    let returning = &guest.mobs.entities.mobs[0];
    assert_eq!(returning.name.as_str(), Some("Nether"));
    assert!(returning.render_pose(1.0)[3].is_finite());
    assert_eq!(returning.limb_amp, motion::HURT_KICK);
    assert_eq!(returning.render_pose(1.0)[4], 1.0);
    drop((observer, guest, host));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_saved_gift_and_dyed_horse_reach_a_guest_after_server_restart() {
    let (dir, mut host, mut guest) = pair("restart");
    let eye = DVec3::new(0.5, 100.0, 0.5);
    host.agents.players.get_mut("Alex").unwrap().agent.session.player.pos = eye;
    let mut piglin = Mob::new(MobKind::Piglin, eye + DVec3::X * 5.0, 0.0);
    piglin.persistent = true;
    let n = piglin.nether.as_mut().unwrap();
    n.offhand = Some(Stack::new(Item::GOLD_INGOT, 1));
    n.admire_left = 2.0;
    let mut horse = Mob::new(MobKind::Horse, eye + DVec3::X * 7.0, 0.0);
    let coat = [39, 153, 184];
    let s = horse.mount.as_mut().unwrap();
    s.tame = true;
    s.slots[1] = Some(with_dyed_color(Stack::new(Item::LEATHER_HORSE_ARMOR, 1), Some(coat)));
    host.mobs.entities.mobs = vec![piglin, horse];
    host.mobs.entities.ensure_mob_ids();
    let check = |game: &mut Game, stage: &str| {
        let drawn = mesh(game, eye);
        assert!(drawn.held_items().iter().any(|h| h.stack.item == Item::GOLD_INGOT), "gift {stage}");
        assert!(drawn.skinned().iter().any(|b| b.color[..3] == coat && b.color[3] != 0), "dye {stage}");
    };
    send(&mut host, &mut guest);
    check(&mut guest, "on first join");
    assert!(host.stop_server());
    drop((guest, host));

    let mut host = open(&dir);
    let mut guest = join(&dir, &mut host, "Alex");
    // The server saves unloaded mobs with their chunk. Stream the
    // returning player's column before checking its occupants. Don't
    // tick the AI, which would finish admiring the ingot.
    let centers = host.agents.chunk_loading_positions(&host.gamerules);
    host.world.set_player_centers(&centers);
    let until = Instant::now() + Duration::from_secs(60);
    while host.world.get_block(eye.floor().as_ivec3()).is_none() {
        host.world.update_background();
        assert!(Instant::now() < until, "waiting for the saved chunk at {eye:?}, guest centers {centers:?}");
        std::thread::sleep(Duration::from_millis(2));
    }
    host.mobs.entities.sync_chunk_entities(&mut host.world);
    assert_eq!(host.mobs.entities.mobs.len(), 2, "the saved chunk restored both mobs");
    check(&mut host, "on the restarted server");
    send(&mut host, &mut guest);
    check(&mut guest, "on rejoining");
    drop((guest, host));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn crowded_frames_keep_poses_or_clear_the_list_and_retry_looks() {
    let (dir, mut host, mut guest) = pair("crowd");
    let pos = host.agents.players["Alex"].agent.session.player.pos + 5.0 * DVec3::X;
    let gold = Some(Stack::new(Item::GOLD_INGOT, 1));
    let name = StackName::new(&"x".repeat(128)).unwrap();
    for _ in 0..=MAX_MOBS {
        let mut piglin = Mob::new(MobKind::Piglin, pos, 0.0);
        piglin.name = name;
        piglin.set_nether_weapon(Weapon::Crossbow);
        piglin.nether.as_mut().unwrap().offhand = gold;
        host.mobs.entities.mobs.push(piglin);
    }
    host.mobs.entities.ensure_mob_ids();
    // Unrecognized shown events are ignored on the guest. Use one to
    // leave space for the poses but not the names, then for neither.
    host.lan.peers[0].show(json!(["padding", "x".repeat(STATE_BYTES - 64 * 1024)]));
    send(&mut host, &mut guest);
    assert_eq!(guest.mobs.entities.mobs.len(), MAX_MOBS);
    for m in &guest.mobs.entities.mobs {
        assert_eq!(m.name.as_str(), None);
        assert_eq!(m.nether_weapon(), Weapon::Crossbow);
        assert_eq!(m.nether.as_ref().unwrap().offhand, gold);
    }
    send(&mut host, &mut guest);
    assert_eq!(guest.mobs.entities.mobs[MAX_MOBS - 1].name, name);
    host.lan.peers[0].show(json!(["padding", "x".repeat(STATE_BYTES - 16 * 1024)]));
    send(&mut host, &mut guest);
    assert!(guest.mobs.entities.mobs.is_empty());
    send(&mut host, &mut guest);
    assert_eq!(guest.mobs.entities.mobs.len(), MAX_MOBS);
    assert_eq!(guest.mobs.entities.mobs[0].name, name);
    drop((guest, host));
    let _ = std::fs::remove_dir_all(dir);
}
