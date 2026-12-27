//! v1.13 Track 5: the events of real play. One game has a host, a
//! controller's seat and a guest, whose own windowless game is joined over
//! a socket, and all three do the same things.

use serde_json::json;

use super::appearance_tests::{join, open, settle};
use super::*;
use crate::app::mods::tests::Folder;
use crate::app::mods::tests::support::recorder;
use crate::entity::MobKind;
use crate::item::{ArmorMaterial, ArmorPiece, Item, Tier, ToolKind};
use voxelcraft::rules::GameMode;
use voxelcraft::session::PlayerSession;

mod mob_spear;

const SEAT: &str = "Player2";
const GUEST: &str = "Alex";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Who {
    Host,
    Seat,
    Guest,
}

const EVERYONE: [Who; 3] = [Who::Host, Who::Seat, Who::Guest];

impl Who {
    fn name(self) -> &'static str {
        match self {
            Who::Host => "Host",
            Who::Seat => SEAT,
            Who::Guest => GUEST,
        }
    }

    fn uuid(self) -> Value {
        json!(voxelcraft::commands::offline_uuid(self.name()))
    }
}

/// The game, on a stone floor high in the air where each player has a
/// place of their own.
struct Play {
    host: Box<Game>,
    guest: Box<Game>,
    base: IVec3,
    _folder: Folder,
}

impl Play {
    /// `listen` is what the mod "recorder" subscribes to. The mod "refuser"
    /// cancels every event of `refuse`; it is asked after the recorder.
    fn new(test: &str, listen: Value, refuse: &[&str]) -> Play {
        Play::with(test, listen, refuse, &EVERYONE)
    }

    /// The same on a dedicated server, with the guest as its only player.
    fn dedicated(test: &str, listen: Value, refuse: &[&str]) -> Play {
        Play::with(test, listen, refuse, &[Who::Guest])
    }

    /// `players`: who plays, on a dedicated server the guest alone.
    fn with(test: &str, listen: Value, refuse: &[&str], players: &[Who]) -> Play {
        let folder = Folder::new(&format!("events-{test}"));
        folder.add("recorder", &recorder(listen, ""));
        if !refuse.is_empty() {
            folder.add("refuser", &recorder(json!({"events": refuse}), r#"{"cancel":true}"#));
        }
        Self::from_folder(folder, players)
    }

    fn from_folder(folder: Folder, players: &[Who]) -> Play {
        let mut host = open(&folder.0);
        let guest = join(&folder.0, &mut host, GUEST);
        if players.contains(&Who::Host) {
            // From here on it is a desktop game open to LAN.
            host.server = None;
            host.lan.profile = "Host".into();
            host.virtual_pad("");
            host.mouse_grabbed = true;
        }
        let mut play = Play { host, guest, base: IVec3::ZERO, _folder: folder };
        play.guest.mouse_grabbed = true;
        for rule in ["spawn_mobs false", "random_tick_speed 0", "natural_health_regeneration false"] {
            play.command(&format!("gamerule {rule}"));
        }
        let at = play.session(Who::Guest).player.pos.floor().as_ivec3();
        play.base = IVec3::new((at.x & !15) + 8, 200, (at.z & !15) + 8);
        let (corner, across) = (play.base - IVec3::new(16, 0, 16), IVec3::new(32, 0, 32));
        for cell in [play.base, corner, corner + across.with_x(0), corner + across.with_z(0), corner + across] {
            load(&mut play.host, cell);
        }
        // The chunks brought animals of their own.
        play.host.tick();
        play.host.mobs.entities.mobs.clear();
        for p in play.around() {
            let floor = p.y == play.base.y - 1;
            play.host.world.set_block(p, if floor { Block::STONE } else { Block::AIR });
        }
        for &who in players {
            play.session(who).set_mode(GameMode::Survival);
            play.stand(who);
        }
        play.host.tick();
        play.settle();
        play.heard();
        play
    }

    /// The floor and the air over it.
    fn around(&self) -> Vec<IVec3> {
        let b = self.base;
        let cells = (-1..5).flat_map(|y| (-7..8).flat_map(move |z| (-7..8).map(move |x| IVec3::new(x, y, z))));
        cells.map(|d| b + d).collect()
    }

    fn feet(&self, who: Who) -> DVec3 {
        let x = [-5, 0, 5][who as usize];
        (self.base + IVec3::new(x, 0, 4)).as_dvec3() + DVec3::new(0.5, 0.0, 0.5)
    }

    /// The cell in front of a player.
    fn cell(&self, who: Who) -> IVec3 {
        self.feet(who).floor().as_ivec3() - IVec3::Z * 2
    }

    fn stand(&mut self, who: Who) {
        let feet = self.feet(who);
        let p = &mut self.session(who).player;
        (p.pos, p.vel, p.on_ground) = (feet, DVec3::ZERO, true);
    }

    fn session(&mut self, who: Who) -> &mut PlayerSession {
        match who {
            Who::Host => &mut self.host.session,
            _ => &mut self.host.agents.players.get_mut(who.name()).unwrap().agent.session,
        }
    }

    /// Empty hands but for `stack`.
    fn give(&mut self, who: Who, stack: impl Into<Option<Stack>>) {
        let s = self.session(who);
        s.inventory = Default::default();
        s.inventory.slots[0] = stack.into();
    }

    fn look(&mut self, who: Who, at: DVec3) {
        let eye = self.session(who).player.eye();
        let d = (at - eye).normalize();
        let (yaw, pitch) = (d.z.atan2(d.x) as f32, d.y.asin() as f32);
        let p = if who == Who::Guest { &mut self.guest.session.player } else { &mut self.session(who).player };
        (p.yaw, p.pitch) = (yaw, pitch);
    }

    /// The top of the floor where the player's cell is.
    fn look_at_floor(&mut self, who: Who) {
        let c = self.cell(who).as_dvec3();
        self.look(who, c + DVec3::new(0.5, 0.0, 0.5));
    }

    fn look_at_cell(&mut self, who: Who) {
        let c = self.cell(who).as_dvec3();
        self.look(who, c + DVec3::splat(0.5));
    }

    /// The host has read what the guest sent, and the guest sees the result.
    #[track_caller]
    fn settle(&mut self) {
        settle(&mut self.host, &mut self.guest);
    }

    /// The Attack or Use button goes down or up, as each player's own does.
    #[track_caller]
    fn button(&mut self, who: Who, attack: bool, pressed: bool) {
        match who {
            Who::Host if attack => self.host.attack_button(pressed),
            Who::Host => self.host.use_button(pressed),
            Who::Seat => {
                self.host.press_pad(attack, pressed);
                self.host.tick();
            }
            Who::Guest => {
                if attack {
                    self.guest.attack_button(pressed);
                } else {
                    self.guest.use_button(pressed);
                }
                self.settle();
                self.tick_host();
                self.settle();
            }
        }
    }

    fn click(&mut self, who: Who, attack: bool) {
        self.button(who, attack, true);
        if who == Who::Host {
            // Digging starts with the next tick.
            self.tick(1);
        }
        self.button(who, attack, false);
    }

    #[track_caller]
    fn tick(&mut self, n: usize) {
        for _ in 0..n {
            // A guest's game sends what is held all the time.
            let held = self.guest.sample_lan_input();
            self.guest.lan_send(Packet::Input(held));
            self.tick_host();
            // It counts from the next tick on, however long it is under way.
            let until = Instant::now() + Duration::from_secs(20);
            self.host.poll_lan();
            while self.host.lan.peers.iter().any(|p| p.input.sequence != held.sequence) {
                assert!(Instant::now() < until, "the host reads what the guest holds");
                std::thread::sleep(Duration::from_millis(1));
                self.host.poll_lan();
            }
        }
    }

    /// The host's tick. It lets go of a guest's buttons and look after half a
    /// second without news. Here that only means that the machine stood
    /// still, before the tick or in it.
    fn tick_host(&mut self) {
        for peer in &mut self.host.lan.peers {
            peer.last_input = Instant::now() + Duration::from_secs(60);
        }
        self.host.tick();
    }

    fn command(&mut self, line: &str) {
        for text in self.host.run_console_command(line) {
            let text = text.into_string();
            assert!(
                !["rror", "nknown", "nvalid", "xpected", "ould not", "does not"].iter().any(|w| text.contains(w)),
                "{line}: {text}"
            );
        }
    }

    /// TNT at `at` that goes off in the next tick.
    fn blow_up(&mut self, at: DVec3) {
        self.host.mobs.entities.tnt.push(voxelcraft::entity::tnt::PrimedTnt::new(at, DVec3::ZERO, 0.01));
    }

    /// What the mod heard since the last time, delivered now: the before
    /// events first, since those come at once.
    fn heard(&mut self) -> Vec<Value> {
        self.host.poll_mods();
        heard(&self.host, "recorder")
    }

    /// Plays on until the mod hears something.
    #[track_caller]
    fn wait_for(&mut self, longest: Duration) -> Vec<Value> {
        let deadline = Instant::now() + longest;
        loop {
            stream(&mut self.host);
            self.tick(1);
            let heard = self.heard();
            if !heard.is_empty() {
                return heard;
            }
            assert!(Instant::now() < deadline, "the mod hears something");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// All that an action could leave behind: the player, the blocks around,
    /// and the entities.
    fn traces(&mut self, who: Who) -> Vec<String> {
        let s = self.session(who);
        let stats = s.stats.serialize();
        let stats: Vec<_> = stats.split(',').filter(|s| !s.contains("time")).collect();
        let v = &s.vitals;
        let player = [
            s.inventory.serialize(),
            stats.join(","),
            s.advancements.serialize(),
            v.xp.serialize(),
            v.effects.serialize(),
            format!("{} {:?}", v.health, (v.hunger.food, v.hunger.saturation, v.hunger.exhaustion)),
            format!("{:?}", v.burning()),
        ];
        let blocks: Vec<_> = self.around().iter().map(|&p| self.host.world.get_block(p).unwrap().0).collect();
        let e = &self.host.mobs.entities;
        let mobs: Vec<_> = e.mobs.iter().map(|m| (m.kind, m.health, m.animal.as_ref().map(|a| a.love))).collect();
        let items: Vec<_> = e.items.iter().map(|i| i.stack).collect();
        player.into_iter().chain([format!("{blocks:?}"), format!("{mobs:?}"), format!("{items:?}")]).collect()
    }

    /// The guest's own game shows the same block and inventory as the host's.
    #[track_caller]
    fn guest_agrees(&mut self) {
        self.settle();
        let cell = self.cell(Who::Guest);
        assert_eq!(self.guest.world.get_block(cell), self.host.world.get_block(cell));
        let real = self.session(Who::Guest).inventory.serialize();
        assert_eq!(self.guest.session.inventory.serialize(), real);
    }
}

/// Loads the chunks round the players, as the game does before each tick.
fn stream(host: &mut Game) {
    let centers = host.agents.chunk_loading_positions(&host.gamerules);
    host.world.set_player_centers(&centers);
    host.world.update_background();
    host.world.update_block_light();
}

#[track_caller]
fn load(host: &mut Game, cell: IVec3) {
    let deadline = Instant::now() + Duration::from_secs(60);
    while host.world.get_block(cell).is_none() {
        stream(host);
        assert!(Instant::now() < deadline, "the chunk at {cell} loads");
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// Takes what a recorder has stored.
fn heard(game: &Game, id: &str) -> Vec<Value> {
    let taken = game.mods.server.with_me(id, |me| {
        let keys: Vec<String> = me.storage.keys("").map(String::from).collect();
        let mut all = Vec::new();
        for k in keys {
            all.push(me.storage.get(&k).unwrap());
            me.storage.delete(&k);
        }
        all
    });
    taken.expect("the mod runs")
}

fn names(events: &[Value]) -> Vec<&str> {
    events.iter().map(|e| e["event"].as_str().unwrap()).collect()
}

/// An event without the tick it came in.
fn untimed(e: &Value) -> Value {
    let mut e = e.clone();
    e.as_object_mut().unwrap().remove("tick").expect("every event has its tick");
    e
}

fn block_item(b: Block, count: u8) -> Stack {
    Stack::new(Item::from(b), count)
}

#[test]
fn breaking_a_block() {
    let events = json!({"events": ["before.block.broken", "block.broken"]});
    for refused in [false, true] {
        let mut p = Play::new("broken", events.clone(), if refused { &["before.block.broken"] } else { &[] });
        for who in EVERYONE {
            let cell = p.cell(who);
            p.host.world.set_block(cell, Block::TNT);
            p.give(who, Stack::new(Item::STICK, 3));
            p.look_at_cell(who);
            p.tick(20);
            p.settle();
            p.heard();
            let before = p.traces(who);
            p.click(who, true);
            let heard = p.heard();
            let mut wanted = json!({
                "event": "before.block.broken", "level": "minecraft:overworld", "pos": cell.to_array(),
                "player": who.uuid(), "block": {"id": "minecraft:tnt", "properties": {}},
                "tool": {"id": "minecraft:stick", "count": 3},
            });
            assert_eq!(untimed(&heard[0]), wanted, "{who:?}");
            if refused {
                assert_eq!(heard.len(), 1, "{who:?} {heard:?}");
                assert_eq!(p.traces(who), before, "{who:?}");
            } else {
                wanted["event"] = "block.broken".into();
                assert_eq!(untimed(&heard[1]), wanted, "{who:?}");
                assert_eq!(heard.len(), 2);
                assert_eq!(p.host.world.get_block(cell), Some(Block::AIR));
            }
        }
        p.guest_agrees();
    }
}

#[test]
fn a_dedicated_server_sends_and_asks_the_same() {
    let events = json!({"events": [
        "before.block.broken", "block.broken", "before.item.dropped", "item.dropped", "before.chat", "chat",
        "before.entity.hurt", "entity.hurt", "player.died", "player.respawn"
    ]});
    let who = Who::Guest;
    for refuse in [&[][..], &["before.block.broken", "before.item.dropped", "before.chat", "before.entity.hurt"]] {
        let mut p = Play::dedicated("dedicated", events.clone(), refuse);
        assert!(p.host.server.is_some());
        let cell = p.cell(who);
        p.host.world.set_block(cell, Block::TNT);
        p.give(who, Stack::new(Item::STICK, 3));
        p.look_at_cell(who);
        p.tick(20);
        p.settle();
        let before = p.traces(who);
        p.click(who, true);
        p.guest.drop_selected(false);
        p.guest.submit_line("hello there".into());
        p.settle();
        p.command(&format!("damage {GUEST} 4 minecraft:generic"));
        // The click's tick has delivered what the click did.
        let (mut heard, later): (Vec<_>, Vec<_>) =
            p.heard().into_iter().partition(|e| e["event"].as_str().unwrap().starts_with("before."));
        heard.extend(later);
        for e in &heard {
            assert!(e["level"] == "minecraft:overworld" && e["pos"].is_array(), "{e}");
        }
        let asked = ["before.block.broken", "before.item.dropped", "before.chat", "before.entity.hurt"];
        if refuse.is_empty() {
            let told = asked.map(|a| a.strip_prefix("before.").unwrap());
            assert_eq!(names(&heard), [asked, told].concat());
            p.command(&format!("kill {GUEST}"));
            p.tick(1);
            assert_eq!(names(&p.heard()), ["player.died"]);
            p.guest.lan_command("respawn");
            p.settle();
            p.tick(2);
            assert_eq!(names(&p.heard()), ["player.respawn"]);
        } else {
            assert_eq!(names(&heard), asked);
            assert_eq!(p.traces(who), before);
            p.guest_agrees();
        }
    }
}

#[test]
fn a_block_that_takes_time_is_asked_about_when_it_would_break_and_can_be_dug_again() {
    let mut p = Play::new("digging", json!({"events": ["before.block.broken"]}), &["before.block.broken"]);
    let cell = p.cell(Who::Host);
    p.host.world.set_block(cell, Block::DIRT);
    p.give(Who::Host, None);
    p.look_at_cell(Who::Host);
    p.button(Who::Host, true, true);
    p.tick(5);
    assert_eq!(p.heard().len(), 0, "still digging");
    p.tick(40);
    let asked = p.heard().len();
    assert!((1..=3).contains(&asked), "once for each time it is dug through: {asked}");
    assert_eq!(p.host.world.get_block(cell), Some(Block::DIRT));
    assert_eq!(p.host.session.stats.serialize().matches("mined").count(), 0);
}

#[test]
fn using_and_placing_a_block() {
    let events = json!({"events": [
        "before.block.used", "block.used", "before.item.used", "item.used", "before.block.placed", "block.placed"
    ]});
    let (asked, told) =
        (["before.block.used", "before.item.used", "before.block.placed"], ["block.used", "block.placed", "item.used"]);
    for refuse in [None, Some("before.block.used"), Some("before.item.used"), Some("before.block.placed")] {
        let mut p = Play::new("placed", events.clone(), refuse.as_slice());
        for who in EVERYONE {
            let cell = p.cell(who);
            p.give(who, block_item(Block::PLANKS, 5));
            p.look_at_floor(who);
            p.tick(20);
            p.settle();
            p.heard();
            let before = p.traces(who);
            p.click(who, false);
            let heard = p.heard();
            let stack = json!({"id": "minecraft:oak_planks", "count": 5});
            let used = json!({
                "event": "before.block.used", "level": "minecraft:overworld", "pos": (cell - IVec3::Y).to_array(),
                "player": who.uuid(), "block": {"id": "minecraft:stone", "properties": {}}, "face": "up",
                "hand": "main", "item": stack, "sneaking": false,
            });
            assert_eq!(untimed(&heard[0]), used, "{who:?}");
            if let Some(refuse) = refuse {
                let end = asked.iter().position(|o| *o == refuse).unwrap();
                let told = [&[][..], &["block.used"], &["block.used", "item.used"]][end];
                assert_eq!(names(&heard), [&asked[..=end], told].concat(), "{who:?}");
                assert!(end < 2 || heard[4]["acted"] == false, "{who:?}");
                assert_eq!(p.traces(who), before, "{who:?} {refuse}");
                continue;
            }
            assert_eq!(names(&heard), [asked, told].concat(), "{who:?}");
            let placed = json!({
                "event": "block.placed", "level": "minecraft:overworld", "pos": cell.to_array(),
                "player": who.uuid(), "block": {"id": "minecraft:oak_planks", "properties": {}}, "item": stack,
            });
            assert_eq!(untimed(&heard[4]), placed, "{who:?}");
            let item = &heard[5];
            assert_eq!((&item["item"], &item["acted"], &item["hand"]), (&stack, &json!(true), &json!("main")));
            assert_eq!(item["on"], json!((cell - IVec3::Y).to_array()));
            assert_eq!(p.host.world.get_block(cell), Some(Block::PLANKS));
            assert_eq!(p.session(who).inventory.slots[0].unwrap().count, 4);
        }
        p.guest_agrees();
    }
}

#[test]
fn a_block_that_answers_a_click_takes_it_from_the_item() {
    let events = json!({"events": ["before.block.used", "block.used", "before.item.used", "item.used"]});
    for refused in [false, true] {
        let mut p = Play::new("lever", events.clone(), if refused { &["before.block.used"] } else { &[] });
        for who in EVERYONE {
            let cell = p.cell(who);
            p.command(&format!("setblock {} {} {} oak_door[half=lower]", cell.x, cell.y, cell.z));
            p.give(who, Stack::new(Item::APPLE, 1));
            p.look_at_cell(who);
            p.tick(20);
            p.settle();
            p.heard();
            let before = p.traces(who);
            p.click(who, false);
            let heard = p.heard();
            if refused {
                assert_eq!(names(&heard), ["before.block.used"], "{who:?}");
                assert_eq!(p.traces(who), before, "{who:?}");
            } else {
                assert_eq!(names(&heard), ["before.block.used", "block.used"], "{who:?}");
                assert_ne!(p.traces(who), before, "the door opened");
            }
        }
        p.guest_agrees();
    }
}

#[test]
fn using_and_attacking_an_entity() {
    let events = json!({"events": [
        "before.entity.used", "entity.used", "before.player.attack", "player.attack", "before.entity.hurt", "entity.hurt"
    ]});
    for refuse in [&[][..], &["before.entity.used", "before.player.attack"], &["before.entity.hurt"]] {
        let mut p = Play::new("entity-used", events.clone(), refuse);
        for who in EVERYONE {
            p.host.mobs.entities.mobs.clear();
            let at = p.cell(who).as_dvec3() + DVec3::new(0.5, 0.0, 0.5);
            p.host.mobs.entities.spawn(MobKind::Cow, at);
            p.host.mobs.entities.mobs[0].age = 0;
            p.give(who, Stack::new(Item::WHEAT, 2));
            p.look(who, at + DVec3::Y * 0.7);
            p.tick(20);
            // It doesn't walk off between the clicks.
            let cow = &mut p.host.mobs.entities.mobs[0];
            (cow.pos, cow.vel) = (at, DVec3::ZERO);
            p.settle();
            p.heard();
            assert_eq!(p.host.mobs.entities.mobs.len(), 1);
            let uuid = json!(p.host.mobs.entities.mobs[0].uuid.to_string());
            let before = p.traces(who);
            p.click(who, false);
            let heard = p.heard();
            assert_eq!(heard[0]["event"], "before.entity.used", "{who:?}");
            for (k, v) in [
                ("player", who.uuid()),
                ("entity", uuid.clone()),
                ("type", json!("minecraft:cow")),
                ("item", json!({"id": "minecraft:wheat", "count": 2})),
                ("hand", json!("main")),
                ("sneaking", json!(false)),
                ("level", json!("minecraft:overworld")),
            ] {
                assert_eq!(heard[0][k], v, "{who:?} {k}");
            }
            if refuse.contains(&"before.entity.used") {
                assert_eq!(heard.len(), 1, "{who:?}");
                assert_eq!(p.traces(who), before, "{who:?}");
            } else {
                assert_eq!(names(&heard), ["before.entity.used", "entity.used"], "{who:?}");
                assert_eq!(p.session(who).inventory.slots[0].unwrap().count, 1, "{who:?} fed it");
            }

            let sword = Stack::new(Item::tool(ToolKind::Sword, Tier::Iron), 1);
            p.give(who, sword);
            p.tick(20);
            let cow = &mut p.host.mobs.entities.mobs[0];
            (cow.pos, cow.vel) = (at, DVec3::ZERO);
            p.settle();
            p.heard();
            let before = p.traces(who);
            p.click(who, true);
            let heard = p.heard();
            assert_eq!(heard[0]["event"], "before.player.attack", "{who:?}");
            assert_eq!(
                (&heard[0]["player"], &heard[0]["entity"], &heard[0]["type"], &heard[0]["item"]["id"]),
                (&who.uuid(), &uuid, &json!("minecraft:cow"), &json!("minecraft:iron_sword"))
            );
            if refuse.contains(&"before.player.attack") {
                assert_eq!(p.session(who).attack_strength(0, 0.0), 1.0, "{who:?}'s next hit is as strong");
                assert_eq!(heard.len(), 1, "{who:?} {heard:?}");
                assert_eq!(p.traces(who), before, "{who:?}");
                continue;
            }
            assert_eq!(names(&heard)[..3], ["before.player.attack", "before.entity.hurt", "player.attack"]);
            let hurt = &heard[1];
            assert_eq!(
                (&hurt["entity"], &hurt["attacker"], &hurt["cause"]),
                (&uuid, &who.uuid(), &json!("minecraft:player_attack"))
            );
            assert!(hurt["amount"].as_f64().unwrap() > 5.0, "{hurt}");
            let cow = &p.host.mobs.entities.mobs[0];
            if refuse.is_empty() {
                assert_eq!(names(&heard)[3..], ["entity.hurt"], "{who:?}");
                assert!(cow.health < 10.0);
                assert_eq!(p.session(who).inventory.slots[0].unwrap().damage, 1);
            } else {
                assert_eq!(heard.len(), 3, "{who:?} {heard:?}");
                assert_eq!((cow.health, cow.vel.with_y(0.0)), (10.0, DVec3::ZERO), "{who:?}");
                assert_eq!(p.session(who).inventory.slots[0], Some(sword), "{who:?}");
            }
        }
        p.guest_agrees();
    }
}

#[test]
fn using_an_item() {
    let events = json!({"events": ["before.item.used", "item.used", "projectile.hit"]});
    for refused in [false, true] {
        let mut p = Play::new("item-used", events.clone(), if refused { &["before.item.used"] } else { &[] });
        for who in EVERYONE {
            // A snowball leaves the hand at once.
            p.give(who, Stack::new(Item::SNOWBALL, 3));
            p.look_at_floor(who);
            p.session(who).player.sneaking = false;
            // It hits a block that is out of the click's reach.
            let up = p.feet(who) + DVec3::new(0.0, 8.5, -1.0);
            for (x, z) in (-1..2).flat_map(|x| (-1..2).map(move |z| (x, z))) {
                p.host.world.set_block(up.floor().as_ivec3() + IVec3::new(x, 0, z), Block::STONE);
            }
            p.look(who, up);
            p.tick(20);
            p.settle();
            p.heard();
            let before = p.traces(who);
            p.click(who, false);
            let heard = p.heard();
            let fields = json!({
                "event": "before.item.used", "level": "minecraft:overworld", "player": who.uuid(),
                "pos": heard[0]["pos"], "item": {"id": "minecraft:snowball", "count": 3},
                "hand": "main", "on": null, "sneaking": false,
            });
            assert_eq!(untimed(&heard[0]), fields, "{who:?}");
            if refused {
                assert_eq!(names(&heard), ["before.item.used"], "{who:?}");
                assert_eq!(p.traces(who), before, "{who:?}");
                assert!(p.host.mobs.entities.thrown.is_empty());
            } else {
                assert_eq!(names(&heard)[..2], ["before.item.used", "item.used"], "{who:?}");
                assert_eq!(heard[1]["acted"], true);
                assert_eq!(p.session(who).inventory.slots[0].unwrap().count, 2);
                p.tick(10);
                let hit: Vec<_> = heard[2..].iter().cloned().chain(p.heard()).collect();
                assert_eq!(names(&hit), ["projectile.hit"], "{who:?}");
                assert_eq!(hit[0]["block"]["id"], "minecraft:stone");
                assert_eq!(hit[0]["block_pos"][1], up.y.floor() as i32);
                assert_eq!((&hit[0]["type"], &hit[0]["owner"]), (&json!("minecraft:snowball"), &who.uuid()));
            }

            // An apple is told of when it is eaten.
            p.give(who, Stack::new(Item::APPLE, 3));
            p.session(who).vitals.hunger.food = 10.0;
            p.look(who, up);
            p.tick(20);
            p.settle();
            p.heard();
            p.button(who, false, true);
            assert_eq!(names(&p.heard()), ["before.item.used"], "{who:?}");
            p.tick(40);
            p.button(who, false, false);
            let heard = p.heard();
            let left = p.session(who).inventory.slots[0].unwrap().count;
            if refused {
                assert!(names(&heard).iter().all(|n| *n == "before.item.used"), "{who:?} {heard:?}");
                assert!(!p.session(who).consuming());
                assert_eq!((left, p.session(who).vitals.hunger.food), (3, 10.0), "{who:?}");
            } else {
                let eaten: Vec<_> = heard.iter().filter(|e| e["event"] == "item.used").collect();
                assert_eq!(eaten.len(), 1, "{who:?} {heard:?}");
                assert_eq!((&eaten[0]["item"]["id"], &eaten[0]["acted"]), (&json!("minecraft:apple"), &json!(true)));
                assert_eq!((left, p.session(who).vitals.hunger.food), (2, 14.0), "{who:?}");
            }
        }
        p.guest_agrees();
    }
}

#[test]
fn items_that_are_held_and_let_go() {
    use voxelcraft::weapons::TRIDENT;
    let events = json!({"events": ["before.item.used", "item.used", "projectile.hit"]});
    for refused in [false, true] {
        let mut p = Play::new("drawn", events.clone(), if refused { &["before.item.used"] } else { &[] });
        for who in EVERYONE {
            let up = p.feet(who) + DVec3::new(0.0, 8.5, -1.0);
            for (x, z) in (-1..2).flat_map(|x| (-1..2).map(move |z| (x, z))) {
                p.host.world.set_block(up.floor().as_ivec3() + IVec3::new(x, 0, z), Block::STONE);
            }
            for (item, flies) in [
                (Item::BOW, Some("minecraft:arrow")),
                (Item::CROSSBOW, None),
                (TRIDENT, Some("minecraft:trident")),
                (Item::SPYGLASS, None),
                (voxelcraft::weapons::spear(Tier::Iron), None),
            ] {
                let e = &mut p.host.mobs.entities;
                (e.arrows, e.tridents) = Default::default();
                p.give(who, Stack::new(item, 1));
                p.session(who).inventory.slots[1] = Some(Stack::new(Item::ARROW, 4));
                p.look(who, up);
                p.tick(20);
                p.settle();
                p.heard();
                let before = p.traces(who);
                p.button(who, false, true);
                let first = p.heard();
                assert_eq!(first[0]["event"], "before.item.used", "{who:?} {item:?}");
                p.tick(30);
                p.button(who, false, false);
                p.tick(10);
                let heard: Vec<_> = first.into_iter().chain(p.heard()).collect();
                if refused {
                    assert!(names(&heard).iter().all(|n| *n == "before.item.used"), "{who:?} {item:?} {heard:?}");
                    assert_eq!(p.traces(who), before, "{who:?} {item:?}");
                    let e = &p.host.mobs.entities;
                    assert!(e.arrows.is_empty() && e.tridents.is_empty(), "{who:?} {item:?}");
                    continue;
                }
                let mut wanted = vec!["before.item.used", "item.used"];
                wanted.extend(flies.map(|_| "projectile.hit"));
                assert_eq!(names(&heard), wanted, "{who:?} {item:?} {heard:?}");
                assert_eq!((&heard[1]["acted"], &heard[1]["item"]), (&json!(true), &heard[0]["item"]), "{who:?}");
                if let Some(kind) = flies {
                    let hit = &heard[2];
                    assert_eq!((&hit["type"], &hit["owner"]), (&json!(kind), &who.uuid()), "{who:?}");
                    assert_eq!((&hit["block"]["id"], &hit["entity"]), (&json!("minecraft:stone"), &Value::Null));
                    assert!(hit["projectile"].is_string(), "{hit}");
                }
                if item == Item::CROSSBOW {
                    // Loaded now. The next press shoots, and is asked about.
                    p.click(who, false);
                    p.tick(10);
                    let heard = p.heard();
                    assert_eq!(names(&heard), ["before.item.used", "item.used", "projectile.hit"], "{who:?}");
                    assert_eq!(heard[0]["item"]["id"], "minecraft:crossbow");
                    let loaded = &heard[0]["item"]["components"]["minecraft:charged_projectiles"];
                    assert_eq!(loaded[0]["id"], "minecraft:arrow", "{}", heard[0]["item"]);
                    assert_eq!((&heard[2]["type"], &heard[2]["owner"]), (&json!("minecraft:arrow"), &who.uuid()));
                }
            }
        }
        p.guest_agrees();
    }
}

impl Play {
    fn ready_spear(&mut self) {
        self.host.lan.pvp = true;
        let at = self.feet(Who::Host) + DVec3::X * 3.5;
        self.session(Who::Seat).player.pos = at;
        self.session(Who::Seat).player.vel = DVec3::ZERO;
        self.give(Who::Host, Stack::new(voxelcraft::weapons::spear(Tier::Iron), 1));
        let s = self.session(Who::Host);
        s.player.yaw = 0.0;
        s.player.pitch = 0.0;
        s.player.vel = DVec3::X * 6.0;
        s.player.sprinting = true;
        s.vitals.hunger.exhaustion = 0.0;
    }

    fn jab(&mut self) {
        for _ in 0..25 {
            self.host.session.tick_attack_strength(0);
        }
        self.button(Who::Host, true, true);
        self.button(Who::Host, true, false);
    }

    fn block_spear(&mut self, shield: Stack) {
        self.give(Who::Seat, shield);
        let s = &mut self.host.agents.players.get_mut(SEAT).unwrap().agent.session;
        s.player.yaw = std::f32::consts::PI;
        assert!(s.start_blocking(0, &self.host.world));
        for _ in 0..voxelcraft::session::hands::SHIELD_DELAY {
            s.tick_blocking(0, true);
        }
    }

    fn seat_thorns(&mut self) {
        let mut helmet = Stack::new(Item::armor(ArmorPiece::Helmet, ArmorMaterial::Leather), 1);
        helmet.enchants = helmet.enchants.with(voxelcraft::enchant::Enchantment::Thorns, 7);
        self.session(Who::Seat).inventory.armor[0] = Some(helmet);
    }

    fn ready_rider_charge(&mut self) -> (crate::entity::PlayerId, u32) {
        use voxelcraft::entity::minecart::CartKind;
        self.ready_spear();
        let seat = self.session(Who::Seat);
        let (rider, at) = (seat.id, seat.player.pos);
        let cart = self.host.mobs.entities.spawn_cart(CartKind::Rideable, at);
        self.host.mobs.entities.cart_mut(cart).unwrap().rider = Some(rider);
        self.session(Who::Seat).player.vehicle = Some(cart);
        self.host.session.player.vel = DVec3::X * 12.;
        (rider, cart)
    }

    #[track_caller]
    fn check_spared(&mut self) {
        assert_eq!(self.session(Who::Seat).player.vel, DVec3::ZERO);
        let s = &self.host.session;
        assert!(s.player.sprinting);
        assert_eq!(s.player.vel, DVec3::X * 6.0);
        assert_eq!(s.inventory.get(0).unwrap().damage, 0);
        assert_eq!(s.vitals.hunger.exhaustion, 0.0);
        assert_eq!(s.stats.get(Custom::DamageDealt), 0);
    }
}

#[test]
fn resisted_spear_hits_wear_armor_only_by_the_amount_that_landed() {
    use voxelcraft::simulation::{damage::Cause, effects::Effect};

    let mut p = Play::new("spear-resistance", json!({"events":["entity.hurt"]}), &[]);
    let chestplate = Item::armor(ArmorPiece::Chestplate, ArmorMaterial::Iron);
    for who in EVERYONE {
        let s = p.session(who);
        s.vitals.effects.add(Effect::Resistance, 4, 200);
        s.inventory.armor[1] = Some(Stack::new(chestplate, 1));
        let hits = s.vitals.hits_landed();
        for (amount, damage, count) in [(8., 2, 1), (8., 2, 1), (12., 3, 2)] {
            let host = &mut *p.host;
            let taken = match who {
                Who::Host => host.damage_player_armored(amount, Cause::PLAYER_SPEAR),
                _ => host.agents.players.get_mut(who.name()).unwrap().agent.hurt(
                    amount,
                    Cause::PLAYER_SPEAR,
                    DVec3::ZERO,
                    &mut host.mobs.entities,
                ),
            };
            let s = p.session(who);
            assert_eq!((taken, s.vitals.health), (0., 20.), "{who:?}");
            assert_eq!(s.vitals.hits_landed(), hits + count, "{who:?}");
            assert_eq!(s.inventory.armor[1].unwrap().damage, damage, "{who:?}");
        }
    }
}

#[test]
fn a_vetoed_spear_charge_leaves_the_rider_in_place_until_one_accepted_contact() {
    let events = json!({"events": ["before.player.attack", "before.entity.hurt", "entity.hurt"]});
    for veto in ["before.player.attack", "before.entity.hurt"] {
        let mut p = Play::new("spear-rider", events.clone(), &[veto]);
        let (rider, cart) = p.ready_rider_charge();
        // Both players have Thorns. Reflected damage must not reflect again.
        p.seat_thorns();
        p.host.session.inventory.armor[0] = p.session(Who::Seat).inventory.armor[0];
        p.start_charge();
        let asked = ["before.player.attack", "before.entity.hurt"];
        assert_eq!(names(&p.heard()), &asked[..if veto == asked[0] { 1 } else { 2 }]);
        assert_eq!(p.host.mobs.entities.claim_rider(rider), Some(cart));
        assert_eq!(p.session(Who::Seat).player.vehicle, Some(cart));
        assert_eq!(p.session(Who::Seat).player.vel, DVec3::ZERO);
        assert_eq!(p.session(Who::Seat).inventory.armor[0].unwrap().damage, 0);
        assert_eq!(p.host.session.stats.get(Custom::DamageDealt), 0);
        assert_eq!(p.host.session.vitals.health, 20.);
        assert_eq!(p.host.session.inventory.get(0).unwrap().damage, 0);

        p.allow(veto);
        p.charge_tick();
        let heard = p.heard();
        assert_eq!(
            names(&heard),
            ["before.player.attack", "before.entity.hurt", "before.entity.hurt", "entity.hurt", "entity.hurt"]
        );
        assert_eq!((&heard[1]["cause"], &heard[1]["attacker"]), (&json!("minecraft:spear"), &Who::Host.uuid()));
        assert_eq!((&heard[2]["cause"], &heard[2]["attacker"]), (&json!("minecraft:thorns"), &Who::Seat.uuid()));
        assert_eq!(p.host.mobs.entities.claim_rider(rider), None);
        assert_eq!(p.session(Who::Seat).player.vehicle, None);
        assert!((p.session(Who::Seat).player.vel.x - 8.).abs() < 1e-6);
        assert_eq!(p.host.session.vitals.hits_landed(), 1);
        assert_eq!(p.host.session.inventory.armor[0].unwrap().damage, 1);
        let dealt = 20. - p.session(Who::Seat).vitals.health;
        assert_eq!(p.host.session.stats.get(Custom::DamageDealt), (dealt * 10.).round() as u32);
        assert_eq!(p.host.session.inventory.get(0).unwrap().damage, 1);
    }
}

#[test]
fn a_shield_blocks_spear_damage_and_thorns_but_the_charge_can_still_dismount() {
    let events = json!({"events": ["before.player.attack", "before.entity.hurt", "entity.hurt"]});
    let mut p = Play::new("spear-blocked-rider", events, &[]);
    let (rider, _) = p.ready_rider_charge();
    p.block_spear(Stack::new(Item::SHIELD, 1));
    p.seat_thorns();
    p.start_charge();
    assert_eq!(names(&p.heard()), ["before.player.attack", "before.entity.hurt"]);
    assert_eq!(p.host.mobs.entities.claim_rider(rider), None);
    let seat = p.session(Who::Seat);
    assert!(seat.stats.get(Custom::DamageBlockedByShield) > 0);
    assert_eq!(seat.vitals.health, 20.);
    assert_eq!(seat.inventory.armor[0].unwrap().damage, 0);
    assert_eq!(seat.player.vehicle, None);
    assert!((seat.player.vel.x - 8.).abs() < 1e-6);
    assert_eq!(p.host.session.vitals.health, 20.);
    assert_eq!(p.host.session.stats.get(Custom::DamageDealt), 0);
    assert_eq!(p.host.session.inventory.get(0).unwrap().damage, 1);
}

#[test]
fn a_refused_spear_hit_on_a_player_neither_pushes_nor_stops_the_attacker() {
    let events = json!({"events": ["before.player.attack", "before.entity.hurt", "entity.hurt"]});
    for veto in ["before.player.attack", "before.entity.hurt"] {
        let mut p = Play::new("spear-pvp", events.clone(), &[veto]);
        p.ready_spear();
        p.jab();
        let heard = p.heard();
        let asked = ["before.player.attack", "before.entity.hurt"];
        assert_eq!(names(&heard), &asked[..if veto == asked[0] { 1 } else { 2 }]);
        assert_eq!(heard[0]["entity"], Who::Seat.uuid());
        assert_eq!(p.session(Who::Seat).vitals.health, 20.0);
        p.check_spared();
        // A second, identical damage check in this tick reuses the veto.
        p.jab();
        assert_eq!(names(&p.heard()), ["before.player.attack"]);
        p.check_spared();
    }
}

#[test]
fn a_guests_spear_charge_consumes_a_new_sprint_press_only_on_a_push() {
    use crate::app::keys::Action;
    use voxelcraft::weapons;

    let events = json!({"events": ["before.player.attack", "player.attack"]});
    // At five blocks per second the spear hurts without a facing push.
    for (speed, refused, keeps_sprint) in [(6.0, true, true), (5.0, false, true), (6.0, false, false)] {
        let veto: &[_] = if refused { &["before.player.attack"] } else { &[] };
        let mut p = Play::dedicated("charge-sprint", events.clone(), veto);
        let who = Who::Guest;
        p.give(who, Stack::new(weapons::spear(Tier::Wood), 1));
        (p.guest.session.player.yaw, p.guest.session.player.pitch) = (-std::f32::consts::FRAC_PI_2, 0.0);
        p.button(who, false, true);
        let delay = weapons::spear::kinetic(Tier::Wood).delay_ticks;
        p.tick((delay - 1) as usize);
        assert_eq!(p.session(who).weapon_charge_ticks(), Some(delay));

        let target = p.feet(who) - DVec3::Z * 3.0;
        p.host.mobs.entities.spawn(MobKind::IronGolem, target);
        p.session(who).player.vel = -DVec3::Z * speed;
        assert!(!p.session(who).player.sprinting);
        p.guest.settings.toggle_sprint = false;
        for key in [Action::Forward, Action::Sprint] {
            p.guest.keys.insert(p.guest.settings.keys.get(key));
        }
        let held = p.guest.sample_lan_input();
        assert!(held.movement().sprint);
        p.guest.lan_send(Packet::Input(held));
        p.settle();
        p.tick_host();
        let heard = p.heard();
        let attacks = ["before.player.attack", "player.attack"];
        assert_eq!(names(&heard), &attacks[..if refused { 1 } else { 2 }]);
        assert_eq!(p.session(who).player.sprinting, keeps_sprint);
    }
}

fn refuse_second_hurt(test: &str) -> Play {
    let folder = Folder::new(test);
    let events = json!({"events": ["before.player.attack", "before.entity.hurt", "entity.hurt"]});
    folder.add("recorder", &recorder(events, ""));
    // Accept the shield check, then veto only the damage left over.
    let subscribe = r#"{"op":"events.subscribe","events":["before.entity.hurt"]}"#;
    let cancel = r#"{"cancel":true}"#;
    let wasm = wat::parse_str(format!(
        r#"(module
            (import "voxelcraft" "call" (func $call (param i32 i32) (result i32)))
            (import "voxelcraft" "answer" (func $answer (param i32 i32)))
            (memory (export "memory") 1)
            (data (i32.const 0) {subscribe:?})
            (data (i32.const 128) {cancel:?})
            (global $seen (mut i32) (i32.const 0))
            (func (export "vc_api") (result i32) (i32.const 1))
            (func (export "vc_init") (drop (call $call (i32.const 0) (i32.const {}))))
            (func (export "vc_event") (param i32)
                (global.set $seen (i32.add (global.get $seen) (i32.const 1)))
                (if (i32.eq (global.get $seen) (i32.const 2))
                    (then (call $answer (i32.const 128) (i32.const {}))))))"#,
        subscribe.len(),
        cancel.len()
    ))
    .unwrap();
    folder.add("refuser", &wasm);
    Play::from_folder(folder, &EVERYONE)
}

#[test]
fn a_spear_veto_on_the_damage_left_after_a_partial_block_cancels_the_push() {
    let mut p = refuse_second_hurt("spear-partial");
    p.ready_spear();
    let shield = "shield[blocks_attacks={damage_reductions:[{base:2,factor:0}]}]";
    p.block_spear(voxelcraft::agent::item_argument::parse(shield).unwrap());
    p.jab();
    let heard = p.heard();
    assert_eq!(names(&heard), ["before.player.attack", "before.entity.hurt", "before.entity.hurt"]);
    assert_eq!((&heard[1]["amount"], &heard[2]["amount"]), (&json!(3.0), &json!(1.0)));
    let target = p.session(Who::Seat);
    assert_eq!(target.stats.get(Custom::DamageBlockedByShield), 20);
    assert_eq!(target.vitals.health, 20.0);
    p.check_spared();

    p.host.mods.server.begin_tick();
    p.jab();
    let heard = p.heard();
    assert_eq!(names(&heard), ["before.player.attack", "before.entity.hurt", "before.entity.hurt", "entity.hurt"]);
    assert_eq!(heard[3]["dealt"], 1.0);
    assert_eq!(p.session(Who::Seat).vitals.health, 19.0);
    assert_eq!(p.host.session.stats.get(Custom::DamageDealt), 10);
    assert_eq!(p.host.session.inventory.get(0).unwrap().damage, 1);
}

#[test]
fn a_spear_push_on_hurt_cooldown_ignores_an_earlier_veto_of_the_same_amount() {
    let events = json!({"events": ["before.player.attack", "before.entity.hurt", "entity.hurt"]});
    let mut p = Play::new("spear-cooldown", events, &["before.entity.hurt"]);
    p.ready_spear();
    // A mod's own damage starts the hurt cooldown without asking other mods.
    p.host.mods.server.set_applying(true);
    let target = p.session(Who::Seat);
    assert_eq!(target.vitals.damage(3.0, voxelcraft::simulation::damage::Cause::MAGIC, false), 3.0);
    p.host.mods.server.set_applying(false);
    p.heard();
    p.block_spear(Stack::new(Item::SHIELD, 1));
    p.seat_thorns();
    p.jab();
    assert_eq!(names(&p.heard()), ["before.player.attack", "before.entity.hurt"]);
    p.check_spared();
    // Without the shield the game turns away the damage before asking.
    p.session(Who::Seat).stop_blocking();
    p.jab();
    assert_eq!(names(&p.heard()), ["before.player.attack"]);
    let target = p.session(Who::Seat);
    assert_eq!(target.vitals.health, 17.0);
    assert!((target.player.vel.x - 8.0).abs() < 1e-6, "the facing push still lands");
    assert_eq!(target.inventory.armor[0].unwrap().damage, 0);
    assert_eq!(p.host.session.vitals.health, 20.);
    assert_eq!(p.host.session.stats.get(Custom::DamageDealt), 0);
    assert!(!p.host.session.player.sprinting);
    assert_eq!(p.host.session.inventory.get(0).unwrap().damage, 1);
}

impl Play {
    fn start_charge(&mut self) {
        self.host.session.start_draw(0, &self.host.world, &mut self.host.mobs.entities).unwrap();
        for _ in 0..=voxelcraft::weapons::spear::kinetic(Tier::Iron).delay_ticks {
            self.charge_tick();
        }
    }

    fn charge_tick(&mut self) {
        let g = &mut self.host;
        g.mods.server.begin_tick();
        g.session.tick_weapons(&mut g.mobs.entities);
        let (_, reach) = g.session.tick_draw_with_reach(0, true, &g.world, &mut g.mobs.entities);
        if let Some(reach) = reach {
            g.charge_players(&PlayerRef::Host, &reach);
        }
        g.session.tick_progress(&g.world, &g.mobs.entities);
    }

    fn spear_targets(&mut self, n: usize) {
        let at = self.feet(Who::Host) + DVec3::X * 3.0;
        let entities = &mut self.host.mobs.entities;
        for _ in 0..n {
            entities.spawn(MobKind::IronGolem, at);
        }
        entities.ensure_mob_ids();
        entities.tell_mods(false);
    }

    /// Charge through a mob and another player, then let the next contact through.
    fn refused_charge(veto: &str) -> Play {
        let events = json!({"events": ["before.player.attack", "before.entity.hurt", "entity.hurt"]});
        let mut p = Play::new("spear-charge", events, &[veto]);
        p.ready_spear();
        p.spear_targets(1);
        p.start_charge();
        let heard = p.heard();
        let asked = ["before.player.attack", "before.entity.hurt"];
        let one = &asked[..if veto == asked[0] { 1 } else { 2 }];
        assert_eq!(names(&heard), one.repeat(2));
        assert_eq!(heard[0]["type"], "minecraft:iron_golem");
        assert_eq!(heard[one.len()]["entity"], Who::Seat.uuid());
        let mob = &p.host.mobs.entities.mobs[0];
        assert_eq!((mob.health, mob.vel), (MobKind::IronGolem.max_health(), DVec3::ZERO));
        assert_eq!(p.session(Who::Seat).vitals.health, 20.0);
        assert_eq!(p.host.session.ticks_since_kinetic_hit(), None);
        p.check_spared();
        p.allow(veto);
        p
    }

    fn allow(&self, veto: &str) {
        let (event, before) = voxelcraft::mods::Event::parse(veto).unwrap();
        self.host.mods.server.with_me("refuser", |me| me.subscriptions.set(event, before, false)).unwrap();
    }
}

#[test]
fn vetoed_spear_charge_retries_the_player_and_mob_next_tick_then_observes_cooldown() {
    for veto in ["before.player.attack", "before.entity.hurt"] {
        let mut p = Play::refused_charge(veto);
        p.charge_tick();
        let heard = p.heard();
        assert_eq!(
            names(&heard),
            [
                "before.player.attack",
                "before.entity.hurt",
                "before.player.attack",
                "before.entity.hurt",
                "entity.hurt",
                "entity.hurt",
            ],
            "{veto}"
        );
        assert!(p.host.mobs.entities.mobs[0].health < MobKind::IronGolem.max_health());
        assert_eq!(p.session(Who::Seat).vitals.health, 14.0);
        assert_eq!(p.host.session.ticks_since_kinetic_hit(), Some(0));
        assert_eq!(p.host.session.inventory.get(0).unwrap().damage, 2);
        p.host.session.player.vel = DVec3::X * 6.0;
        p.charge_tick();
        assert!(p.heard().is_empty(), "both accepted contacts are on cooldown");
        assert_eq!(p.host.session.inventory.get(0).unwrap().damage, 2);
    }
}

#[test]
fn vetoed_spear_charge_cannot_supply_the_fifth_target_for_mob_kabob() {
    let id = voxelcraft::advancement::by_key("adventure/spear_many_mobs").unwrap();
    for player_fifth in [false, true] {
        let mut p = Play::refused_charge("before.entity.hurt");
        p.session(Who::Seat).player.pos += DVec3::Z * 3.0;
        p.host.mobs.entities.mobs[0].pos += DVec3::Z * 3.0;
        p.spear_targets(4);
        p.charge_tick();
        assert_eq!(p.host.session.inventory.get(0).unwrap().damage, 4);
        assert!(!p.host.session.advancements.is_done(id), "only four contacts were allowed");
        p.host.session.player.vel = DVec3::X * 6.0;
        if player_fifth {
            p.session(Who::Seat).player.pos -= DVec3::Z * 3.0;
        } else {
            p.host.mobs.entities.mobs[0].pos -= DVec3::Z * 3.0;
        }
        p.charge_tick();
        assert!(p.host.session.advancements.is_done(id), "the fifth valid contact counts, player={player_fifth}");
    }
}

#[test]
fn a_push_only_spear_charge_and_an_interaction_retry_after_an_attack_veto() {
    use voxelcraft::entity::display::Kind;

    let events = json!({"events": ["before.player.attack", "before.entity.hurt", "entity.hurt"]});
    let mut p = Play::new("spear-push", events, &["before.player.attack", "before.entity.hurt"]);
    p.ready_spear();
    p.seat_thorns();
    // At matching speed the charge pushes without attempting damage.
    p.session(Who::Seat).player.vel = DVec3::X * 6.0;
    let at = p.feet(Who::Host) + DVec3::new(3., 1., 0.);
    p.host.mobs.entities.spawn_display(Kind::Interaction, at);
    p.start_charge();
    assert_eq!(names(&p.heard()), ["before.player.attack"; 2]);
    assert!(p.host.mobs.entities.displays[0].interaction().unwrap().attack.is_none());
    assert_eq!(p.session(Who::Seat).player.vel, DVec3::X * 6.0);
    assert!(p.host.session.player.sprinting);
    assert_eq!(p.host.session.inventory.get(0).unwrap().damage, 0);

    p.allow("before.player.attack");
    p.charge_tick();
    assert_eq!(names(&p.heard()), ["before.player.attack"; 2]);
    assert!(p.host.mobs.entities.displays[0].interaction().unwrap().attack.is_some());
    assert!((p.session(Who::Seat).player.vel.x - 11.0).abs() < 1e-6);
    assert_eq!(p.session(Who::Seat).vitals.health, 20.0);
    assert_eq!(p.session(Who::Seat).inventory.armor[0].unwrap().damage, 0);
    assert_eq!(p.host.session.stats.get(Custom::DamageDealt), 0);
    assert_eq!(p.host.session.inventory.get(0).unwrap().damage, 1);
}

#[test]
fn a_spear_is_an_attack_on_each_mob_it_reaches() {
    let events = json!({"events": ["before.player.attack", "player.attack", "entity.hurt"]});
    for refused in [false, true] {
        let mut p = Play::new("spear", events.clone(), if refused { &["before.player.attack"] } else { &[] });
        for who in EVERYONE {
            p.host.mobs.entities.mobs.clear();
            let at = p.cell(who).as_dvec3() + DVec3::new(0.5, 0.0, -0.4);
            p.command(&format!("summon cow {} {} {} {{NoAI:1b}}", at.x, at.y, at.z));
            p.give(who, Stack::new(voxelcraft::weapons::spear(Tier::Iron), 1));
            p.look(who, at + DVec3::Y * 0.7);
            p.tick(25);
            p.settle();
            p.heard();
            let before = p.traces(who);
            p.click(who, true);
            let heard = p.heard();
            assert_eq!(heard[0]["event"], "before.player.attack", "{who:?}");
            assert_eq!((&heard[0]["type"], &heard[0]["player"]), (&json!("minecraft:cow"), &who.uuid()));
            assert_eq!(heard[0]["item"]["id"], "minecraft:iron_spear");
            if refused {
                assert_eq!(heard.len(), 1, "{who:?} {heard:?}");
                assert_eq!(p.traces(who), before, "{who:?}");
            } else {
                assert_eq!(names(&heard), ["before.player.attack", "player.attack", "entity.hurt"], "{who:?}");
            }
        }
    }
}

/// PiercingWeapon jabs at the two pickable parts in the ray. A
/// KineticWeapon charge first resolves both to their one living parent.
#[test]
fn a_spear_asks_mods_before_attacking_a_dragon() {
    use voxelcraft::entity::{
        dragon::{Fight, MAX_HEALTH},
        holder::Uuid,
    };
    let events = json!({"events": ["before.player.attack", "player.attack"]});
    for refused in [false, true] {
        let mut p = Play::new("spear-dragon", events.clone(), if refused { &["before.player.attack"] } else { &[] });
        for (who, charge) in EVERYONE.into_iter().flat_map(|who| [(who, false), (who, true)]) {
            for in_fight in [true, false] {
                p.stand(who);
                p.give(who, Stack::new(voxelcraft::weapons::spear(Tier::Wood), 1));
                let at = p.feet(who) + DVec3::new(0., 2., -10.);
                p.look(who, p.feet(who) + DVec3::new(0., 1.62, -3.));
                p.tick(25);
                p.settle();
                if charge {
                    p.button(who, false, true);
                    p.tick(17);
                    p.session(who).player.vel = DVec3::NEG_Z * 10.;
                }
                let uuid = Uuid(1234);
                let wild = &mut p.host.mobs.entities.wild_dragons;
                wild.spawn(at, 180.);
                wild.dragons[0].dragon.uuid = uuid;
                if in_fight {
                    let mut fight = Fight::new(&crate::world::end::EndGen::new(5));
                    fight.dragon = Some(wild.dragons.pop().unwrap().dragon);
                    p.host.mobs.entities.fight = Some(fight);
                }
                p.heard();
                if charge {
                    p.tick(1);
                } else {
                    p.click(who, true);
                }
                let heard = p.heard();
                let hits = if charge { 1 } else { 2 };
                let case = format!("{who:?}, charge={charge}, refused={refused}, fight={in_fight}");
                assert_eq!(heard.len(), hits * if refused { 1 } else { 2 }, "{case} {heard:?}");
                for (i, event) in heard.iter().enumerate() {
                    assert_eq!(
                        event["event"],
                        if i < hits { "before.player.attack" } else { "player.attack" },
                        "{case}"
                    );
                    assert_eq!(event["player"], who.uuid(), "{case}");
                    assert_eq!(event["type"], "minecraft:ender_dragon", "{case}");
                    assert_eq!(event["entity"], uuid.to_string(), "{case}");
                    assert_eq!(event["pos"], json!(at.to_array()), "{case}");
                    assert_eq!(event["item"]["id"], "minecraft:wooden_spear", "{case}");
                }
                if charge {
                    // Repeat at the same speed. A veto permits one new
                    // attempt next tick. Only an accepted hit is on cooldown.
                    p.session(who).player.vel = DVec3::NEG_Z * 10.;
                    p.tick(1);
                    let next = p.heard();
                    if refused {
                        assert_eq!(names(&next), ["before.player.attack"], "{case}");
                        assert_eq!(next[0]["entity"], uuid.to_string(), "{case}");
                        assert_eq!(next[0]["player"], who.uuid(), "{case}");
                        assert_ne!(next[0]["tick"], heard[0]["tick"], "{case}");
                    } else {
                        assert!(next.is_empty(), "{case} {next:?}");
                    }
                    p.button(who, false, false);
                }
                let dragon = match p.host.mobs.entities.fight.take() {
                    Some(fight) => fight.dragon.unwrap(),
                    None => p.host.mobs.entities.wild_dragons.dragons.pop().unwrap().dragon,
                };
                assert_eq!(dragon.health == MAX_HEALTH, refused, "{case}");
                assert_eq!(p.session(who).inventory.get(0).unwrap().damage == 0, refused, "{case}");
            }
        }
    }
}

#[test]
fn a_dragon_hurt_veto_prevents_spear_wear_and_allows_a_charge_retry() {
    use voxelcraft::entity::dragon::{Fight, MAX_HEALTH};
    for in_fight in [true, false] {
        for charge in [true, false] {
            let events = json!({"events": ["before.entity.hurt", "entity.hurt"]});
            let mut p = Play::new("dragon-veto", events, &["before.entity.hurt"]);
            p.ready_spear();
            let feet = p.feet(Who::Host);
            p.look(Who::Host, feet + DVec3::new(0., 1.62, -3.));
            let speed = DVec3::NEG_Z * 10.;
            p.host.session.player.vel = speed;
            let e = &mut p.host.mobs.entities;
            e.wild_dragons.spawn(feet + DVec3::new(0., 2., -10.), 180.);
            if in_fight {
                let mut fight = Fight::new(&crate::world::end::EndGen::new(5));
                fight.dragon = Some(e.wild_dragons.dragons.pop().unwrap().dragon);
                e.fight = Some(fight);
            }
            e.tell_mods(false);
            let health = |p: &Play| {
                let e = &p.host.mobs.entities;
                if in_fight {
                    e.fight.as_ref().unwrap().dragon.as_ref().unwrap().health
                } else {
                    e.wild_dragons.dragons[0].dragon.health
                }
            };
            if charge {
                p.start_charge();
            } else {
                p.jab();
            }
            let heard = p.heard();
            assert_eq!(names(&heard), ["before.entity.hurt"], "fight={in_fight}, charge={charge}");
            assert_eq!(heard[0]["type"], "minecraft:ender_dragon");
            assert_eq!(heard[0]["cause"], "minecraft:spear");
            assert_eq!(health(&p), MAX_HEALTH);
            let s = &p.host.session;
            assert_eq!(s.inventory.get(0).unwrap().damage, 0);
            assert_eq!(s.player.vel, speed);
            assert!(s.player.sprinting);
            assert_eq!(s.ticks_since_kinetic_hit(), None);
            if charge {
                p.allow("before.entity.hurt");
                p.charge_tick();
                assert_eq!(names(&p.heard()), ["before.entity.hurt", "entity.hurt"]);
                assert!(health(&p) < MAX_HEALTH);
                assert_eq!(p.host.session.inventory.get(0).unwrap().damage, 1);
                assert_eq!(p.host.session.ticks_since_kinetic_hit(), Some(0));
                p.host.session.player.vel = speed;
                p.charge_tick();
                assert!(p.heard().is_empty());
                assert_eq!(p.host.session.inventory.get(0).unwrap().damage, 1);
            }
        }
    }
}

#[test]
fn dropping_and_picking_up_items() {
    let events = json!({"events": [
        "before.item.dropped", "item.dropped", "before.item.picked_up", "item.picked_up"
    ]});
    for refused in [false, true] {
        let refuse: &[_] = if refused { &["before.item.dropped", "before.item.picked_up"] } else { &[] };
        let mut p = Play::new("dropped", events.clone(), refuse);
        for who in EVERYONE {
            p.host.mobs.entities.items.clear();
            p.give(who, Stack::new(Item::DIAMOND, 7));
            p.tick(1);
            p.settle();
            p.heard();
            let before = p.traces(who);
            match who {
                Who::Host => p.host.drop_selected(false),
                Who::Seat => {
                    p.host.press_pad_drop();
                    p.host.tick();
                }
                Who::Guest => {
                    p.guest.drop_selected(false);
                    p.settle();
                }
            }
            let heard = p.heard();
            let one = json!({"id": "minecraft:diamond", "count": 1});
            assert_eq!(
                (&heard[0]["event"], &heard[0]["player"], &heard[0]["item"]),
                (&json!("before.item.dropped"), &who.uuid(), &one)
            );
            if refused {
                assert_eq!(heard.len(), 1, "{who:?}");
                assert_eq!(p.traces(who), before, "{who:?}");
            } else {
                assert_eq!(names(&heard), ["before.item.dropped", "item.dropped"], "{who:?}");
                assert_eq!(p.session(who).inventory.slots[0].unwrap().count, 6);
                assert_eq!(p.host.mobs.entities.items.len(), 1);
            }

            p.host.mobs.entities.items.clear();
            let feet = p.feet(who);
            p.host.mobs.entities.throw(Stack::new(Item::EMERALD, 5), feet, DVec3::ZERO);
            let item = &mut p.host.mobs.entities.items[0];
            (item.pos, item.vel, item.pickup_delay) = (feet, DVec3::ZERO, 0.0);
            let before = p.session(who).inventory.serialize();
            p.tick(3);
            let heard = p.heard();
            assert_eq!(
                (&heard[0]["event"], &heard[0]["player"], &heard[0]["item"]),
                (&json!("before.item.picked_up"), &who.uuid(), &json!({"id": "minecraft:emerald", "count": 5}))
            );
            assert!(heard[0]["entity"].is_string());
            if refused {
                assert!(names(&heard).iter().all(|n| *n == "before.item.picked_up"), "{who:?}");
                assert_eq!(p.session(who).inventory.serialize(), before, "{who:?}");
                let items = &p.host.mobs.entities.items;
                assert_eq!((items.len(), items[0].stack.count, items[0].pickup_delay), (1, 5, 0.0));
            } else {
                assert_eq!(names(&heard), ["before.item.picked_up", "item.picked_up"], "{who:?}");
                assert_eq!(heard[1]["entity"], heard[0]["entity"]);
                assert!(p.host.mobs.entities.items.is_empty());
            }
        }
        p.guest_agrees();
    }
}

#[test]
fn crafting() {
    let mut p = Play::new("crafted", json!({"events": ["item.crafted"]}), &[]);
    for who in EVERYONE {
        p.give(who, None);
        let craft = |s: &mut crate::app::screen::Screen| {
            s.session.inventory.cursor = Some(block_item(Block::LOG, 1));
            s.click_slot(SlotRef::Craft(0), false);
            assert!(s.session.inventory.cursor.is_none());
            s.click_slot(SlotRef::CraftResult, false);
            assert_eq!(s.session.inventory.cursor.take().unwrap().count, 4);
        };
        if who == Who::Host {
            p.host.with_screen(craft);
        } else {
            p.host.agent_screen(who.name(), &mut Container::Inventory, craft).unwrap();
        }
        let heard = p.heard();
        assert_eq!(names(&heard), ["item.crafted"], "{who:?}");
        assert_eq!(heard[0]["player"], who.uuid());
        assert_eq!(heard[0]["item"], json!({"id": "minecraft:oak_planks", "count": 4}));
    }
}

#[test]
fn hurting_a_player() {
    let events = json!({"events": ["before.entity.hurt", "entity.hurt", "entity.died", "player.died"]});
    for refused in [false, true] {
        let mut p = Play::new("hurt", events.clone(), if refused { &["before.entity.hurt"] } else { &[] });
        p.command("difficulty normal");
        let far = (p.base + IVec3::new(0, 0, -6)).as_dvec3() + DVec3::new(0.5, 0.0, 0.5);
        p.host.mobs.entities.spawn(MobKind::Cow, far);
        p.tick(1);
        let cow = json!(p.host.mobs.entities.mobs[0].uuid.to_string());
        for who in EVERYONE {
            p.give(who, None);
            let chestplate = Item::armor(ArmorPiece::Chestplate, ArmorMaterial::Iron);
            p.session(who).inventory.armor[1] = Some(Stack::new(chestplate, 1));
            p.session(who).inventory.offhand = Some(Stack::new(Item::TOTEM_OF_UNDYING, 1));
            p.tick(12);
            p.settle();
            p.heard();
            let before = p.traces(who);
            let by = "by @e[type=cow,limit=1]";
            p.command(&format!("damage {} 6 minecraft:mob_attack {by}", who.name()));
            let heard = p.heard();
            let mut wanted = json!({
                "event": "before.entity.hurt", "level": "minecraft:overworld", "pos": heard[0]["pos"],
                "entity": who.uuid(), "type": "minecraft:player", "amount": 6.0,
                "cause": "minecraft:mob_attack", "attacker": cow,
            });
            assert_eq!(untimed(&heard[0]), wanted, "{who:?}");
            let health = p.session(who).vitals.health;
            if refused {
                assert_eq!(heard.len(), 1, "{who:?} {heard:?}");
                assert_eq!(p.traces(who), before, "{who:?}");
            } else {
                wanted["event"] = "entity.hurt".into();
                wanted["dealt"] = heard[1]["dealt"].clone();
                assert_eq!(untimed(&heard[1]), wanted, "{who:?}");
                let dealt = heard[1]["dealt"].as_f64().unwrap() as f32;
                assert!(dealt > 0.0 && dealt < 6.0, "after armour: {dealt}");
                assert_eq!(health, 20.0 - dealt, "{who:?}");
                // The hurt cooldown refuses a hit as strong by itself.
                p.command(&format!("damage {} 6 minecraft:mob_attack {by}", who.name()));
                assert_eq!(p.heard().len(), 0, "{who:?}");
            }

            // A deadly hit: a totem saves the player, and nobody has died.
            p.tick(12);
            p.heard();
            p.command(&format!("damage {} 500 minecraft:generic", who.name()));
            p.tick(1);
            let heard = p.heard();
            let totem = p.session(who).inventory.offhand;
            assert_eq!(heard[0]["attacker"], Value::Null);
            if refused {
                assert_eq!(names(&heard), ["before.entity.hurt"], "{who:?}");
                assert!(totem.is_some() && p.session(who).vitals.health == 20.0, "{who:?}");
                // `/kill` isn't damage a mod can refuse.
                p.command(&format!("kill {}", who.name()));
                p.tick(1);
                assert_eq!(names(&p.heard()), ["player.died", "entity.died"], "{who:?}");
                continue;
            }
            assert_eq!(names(&heard), ["before.entity.hurt", "entity.hurt"], "{who:?}");
            assert!(totem.is_none() && !p.session(who).vitals.is_dead(), "{who:?}");
            p.tick(12);
            p.command(&format!("damage {} 500 minecraft:mob_attack {by}", who.name()));
            p.tick(1);
            let heard = p.heard();
            assert_eq!(
                names(&heard),
                ["before.entity.hurt", "entity.hurt", "player.died", "entity.died"],
                "{who:?} {heard:?}"
            );
            let died = &heard[2];
            assert_eq!(
                (&died["player"], &died["name"], &died["cause"], &died["killer"]),
                (&who.uuid(), &json!(who.name()), &json!("minecraft:mob_attack"), &cow)
            );
            let died = &heard[3];
            assert_eq!(
                (&died["entity"], &died["type"], &died["cause"], &died["killer"]),
                (&who.uuid(), &json!("minecraft:player"), &json!("minecraft:mob_attack"), &cow)
            );
        }
    }
}

#[test]
fn a_raised_shield_works_as_before_and_a_refused_hit_never_reaches_it() {
    let events = json!({"events": ["before.entity.hurt", "entity.hurt"]});
    for refused in [false, true] {
        let mut p = Play::new("shield", events.clone(), if refused { &["before.entity.hurt"] } else { &[] });
        p.command("difficulty normal");
        for who in EVERYONE {
            p.host.mobs.entities.mobs.clear();
            let front = p.cell(who).as_dvec3() + DVec3::new(0.5, 0.0, -0.5);
            p.host.mobs.entities.spawn(MobKind::Cow, front);
            p.give(who, Stack::new(Item::SHIELD, 1));
            let eye = p.session(who).player.eye();
            p.look(who, eye - DVec3::Z * 5.0 + DVec3::Y * 2.0);
            p.tick(1);
            p.button(who, false, true);
            p.tick(8);
            p.heard();
            // A mob's hit from the front: `/damage` goes past a shield.
            let cow = voxelcraft::entity::trident::Owner::Mob(p.host.mobs.entities.mobs[0].uid);
            let cause = voxelcraft::simulation::damage::Cause::mob("was slain by a cow").by(Some(cow));
            if who == Who::Host {
                p.host.damage_player_from(9.0, cause, Some(DVec3::NEG_Z));
            } else {
                let bot = p.host.agents.players.get_mut(who.name()).unwrap();
                bot.agent.hurt(9.0, cause, DVec3::Z, &mut p.host.mobs.entities);
            }
            let heard = p.heard();
            assert_eq!(p.session(who).vitals.health, 20.0, "{who:?}");
            let wear = p.session(who).inventory.slots[0].unwrap().damage;
            assert_eq!(names(&heard), ["before.entity.hurt"], "{who:?}: a blocked hit hurts nobody");
            assert_eq!(wear, if refused { 0 } else { 10 }, "{who:?}");

            // The full melee block starts the hurt cooldown. An arrow a
            // tick later still wears the shield but earns no advancement.
            // At ten ticks the next arrow counts, including on the guest.
            let id = voxelcraft::advancement::by_key("story/deflect_arrow").unwrap();
            p.tick(1);
            assert!(!p.session(who).advancements.is_done(id));
            let arrow = voxelcraft::simulation::damage::Cause::ARROW;
            for (delay, wear, earned) in [(0, 15, false), (8, 20, true)] {
                p.tick(delay);
                if who == Who::Host {
                    p.host.damage_player_from(4., arrow, Some(DVec3::NEG_Z));
                } else {
                    let bot = p.host.agents.players.get_mut(who.name()).unwrap();
                    bot.agent.hurt(4., arrow, DVec3::Z, &mut p.host.mobs.entities);
                }
                p.tick(1);
                let s = p.session(who);
                assert_eq!(s.inventory.slots[0].unwrap().damage, if refused { 0 } else { wear });
                assert_eq!(s.advancements.is_done(id), !refused && earned, "{who:?} {delay}");
            }
            let progress = &p.session(who).advancements;
            if who == Who::Guest {
                // The advancement tree arrives in parts before progress
                // can be sent. Wait for this revision to cross the socket.
                let revision = progress.revision;
                let until = Instant::now() + Duration::from_secs(20);
                while p.host.lan.peers[0].advancements_sent != Some(revision) {
                    assert!(Instant::now() < until, "waiting for the guest's advancement progress");
                    super::appearance_tests::send(&mut p.host, &mut p.guest);
                }
                assert_eq!(p.guest.session.advancements.is_done(id), !refused);
            }
            p.button(who, false, false);
        }
    }
}

#[test]
fn stings_and_sonic_booms_reach_the_same_blocker_on_every_input() {
    use voxelcraft::entity::warden::SONIC_SOUND_AT;
    use voxelcraft::session::stats::Custom::DamageBlockedByShield;
    use voxelcraft::world::vibration::EntityRef;

    let mut p = Play::new("special-shields", json!({"events": ["before.entity.hurt"]}), &[]);
    p.command("difficulty normal");
    for who in EVERYONE {
        let shield = Stack::new(Item::SHIELD, 1);
        let custom = voxelcraft::agent::item_argument::parse("stick[blocks_attacks={}]").unwrap();
        for (kind, held, blocked) in
            [(MobKind::Bee, shield, 20), (MobKind::Warden, custom, 100), (MobKind::Warden, shield, 0)]
        {
            p.stand(who);
            p.give(who, held);
            let eye = p.session(who).player.eye();
            p.look(who, eye - DVec3::Z);
            p.tick(1);
            p.button(who, false, true);
            p.tick(8);
            p.heard();
            let before = p.session(who).stats.get(DamageBlockedByShield);
            let id = p.session(who).id;
            if kind == MobKind::Bee {
                let at = p.feet(who) + DVec3::new(0., 1.2, -0.5);
                p.host.mobs.entities.spawn(kind, at);
                let bee = p.host.mobs.entities.mobs.last_mut().unwrap().bee.as_mut().unwrap();
                bee.anger = 600;
                bee.target = Some(id.0);
            } else {
                let at = p.feet(who) - DVec3::Z * 6.;
                p.host.mobs.entities.spawn(kind, at);
                let warden = p.host.mobs.entities.mobs.last_mut().unwrap().warden.as_mut().unwrap();
                warden.attack_target = Some(EntityRef::Player(id));
                warden.anger.increase(EntityRef::Player(id), 100);
                warden.sonic = Some(SONIC_SOUND_AT - 1);
            }
            p.tick(4);
            let heard = p.heard();
            let case = format!("{who:?} {kind:?} {}", held.item.name());
            assert_eq!(names(&heard), ["before.entity.hurt"], "{case}: {heard:?}");
            assert_eq!(heard[0]["entity"], who.uuid(), "{case}");
            let cause = if kind == MobKind::Bee { "minecraft:sting" } else { "minecraft:sonic_boom" };
            assert_eq!(heard[0]["cause"], cause, "{case}");
            let s = p.session(who);
            assert_eq!(s.stats.get(DamageBlockedByShield) - before, blocked, "{case}");
            assert_eq!(s.vitals.health, if blocked > 0 { 20. } else { 10. }, "{case}");
            p.host.mobs.entities.mobs.clear();
            // The unblocked boom pushes this player off the raised floor.
            p.stand(who);
            p.button(who, false, false);
        }
    }
}

#[test]
fn respawning_and_changing_level() {
    let events = json!({"events": ["player.respawn", "player.changed_level", "player.join", "player.leave"]});
    let mut p = Play::new("travel", events, &[]);
    for who in EVERYONE {
        p.session(who).set_mode(GameMode::Creative);
    }
    for who in EVERYONE {
        p.command(&format!("kill {}", who.name()));
        p.tick(1);
        assert_eq!(p.heard().len(), 0, "{who:?} is dead, not gone");
        match who {
            Who::Host => p.host.respawn(),
            Who::Seat => {
                let bot = p.host.agents.players.get_mut(SEAT).unwrap();
                bot.screen_respawn = true;
                p.host.drive_pads(0.05);
            }
            Who::Guest => {
                p.guest.lan_command("respawn");
                p.settle();
            }
        }
        let heard = p.wait_for(Duration::from_secs(60));
        assert_eq!(names(&heard), ["player.respawn"], "{who:?} {heard:?}");
        let e = &heard[0];
        assert_eq!((&e["player"], &e["name"]), (&who.uuid(), &json!(who.name())));
        assert_eq!(e["level"], "minecraft:overworld");
        let pos = p.session(who).player.pos;
        assert!((e["pos"][0].as_f64().unwrap() - pos.x).abs() < 2.0, "{who:?} stands there: {e} {pos}");
    }
    // Each player changes level once and independently.
    for traveller in [Who::Guest, Who::Host, Who::Seat] {
        p.command(&format!("execute in minecraft:the_nether run tp {} 8 80 8", traveller.name()));
        let arrived = p.wait_for(Duration::from_secs(60));
        assert_eq!(arrived.len(), 1, "{arrived:?}");
        let e = &arrived[0];
        assert_eq!((&e["event"], &e["player"]), (&json!("player.changed_level"), &traveller.uuid()));
        assert_eq!(e["from"], "minecraft:overworld");
        assert_eq!((&e["to"], &e["level"]), (&json!("minecraft:the_nether"), &json!("minecraft:the_nether")));
    }
    p.tick(5);
    assert_eq!(p.heard().len(), 0, "once each");
}

#[test]
fn a_level_the_host_isnt_in_sends_and_asks_the_same() {
    let events = json!({
        "events": [
            "before.block.broken", "block.broken", "block.changed", "entity.spawned", "before.entity.hurt",
            "entity.hurt", "entity.died", "before.explosion", "explosion"
        ],
        "blocks": ["minecraft:gold_block"],
    });
    let nether = json!("minecraft:the_nether");
    for refuse in [&[][..], &["before.block.broken", "before.entity.hurt", "before.explosion"]] {
        let mut p = Play::new("nether", events.clone(), refuse);
        p.command(&format!("execute in minecraft:the_nether run tp {GUEST} 8 100 8"));
        let level = |p: &Play| p.host.levels.iter().position(|l| l.players.contains_key(GUEST));
        let deadline = Instant::now() + Duration::from_secs(60);
        while level(&p).is_none() {
            p.tick(1);
            assert!(Instant::now() < deadline, "the guest arrives");
            std::thread::sleep(Duration::from_millis(5));
        }
        let l = level(&p).unwrap();
        assert_eq!((p.host.dimension, p.host.levels[l].dimension), (Dimension::Overworld, Dimension::Nether));
        let feet = IVec3::new(8, 100, 8);
        let cells = (-1..5).flat_map(|y| (-5..6).flat_map(move |z| (-5..6).map(move |x| IVec3::new(x, y, z))));
        for d in cells {
            p.host.levels[l].world.set_block(feet + d, if d.y == -1 { Block::STONE } else { Block::AIR });
        }
        let cell = feet - IVec3::Z * 2;
        p.host.levels[l].world.set_block(cell, Block::TNT);
        p.host.levels[l].entities.mobs.clear();
        let s = &mut p.host.levels[l].players.get_mut(GUEST).unwrap().agent.session;
        (s.player.pos, s.player.vel, s.player.on_ground) =
            (feet.as_dvec3() + DVec3::new(0.5, 0.0, 0.5), DVec3::ZERO, true);
        let d = (cell.as_dvec3() + DVec3::splat(0.5) - s.player.eye()).normalize();
        let looking = (d.z.atan2(d.x) as f32, d.y.asin() as f32);
        p.tick(5);
        p.settle();
        (p.guest.session.player.yaw, p.guest.session.player.pitch) = looking;
        p.tick(1);
        p.settle();
        p.heard();

        // Digging, a changed block, a mob, a hit and a blast.
        p.click(Who::Guest, true);
        p.command("execute in minecraft:the_nether run setblock 10 100 10 gold_block");
        p.command("execute in minecraft:the_nether run summon cow 5 100 9 {NoAI:1b}");
        p.tick(1);
        p.command("execute in minecraft:the_nether positioned 5 100 9 run damage @e[type=cow,distance=..2,limit=1] 3");
        let center = feet.as_dvec3() + DVec3::new(0.5, 3.0, -3.0);
        p.host.levels[l].entities.tnt.push(voxelcraft::entity::tnt::PrimedTnt::new(center, DVec3::ZERO, 0.01));
        p.tick(3);
        let heard = p.heard();
        assert!(heard.iter().all(|e| e["level"] == nether), "{heard:?}");
        let named = names(&heard);
        let there = p.host.levels[l].world.get_block(cell);
        for (before, after) in [
            ("before.block.broken", "block.broken"),
            ("before.entity.hurt", "entity.hurt"),
            ("before.explosion", "explosion"),
        ] {
            assert!(named.contains(&before), "{before} {named:?}");
            assert_eq!(named.contains(&after), refuse.is_empty(), "{after} {named:?}");
        }
        assert!(named.contains(&"block.changed") && named.contains(&"entity.spawned"), "{named:?}");
        assert_eq!(there == Some(Block::TNT), !refuse.is_empty());
    }
}

#[test]
fn chatting() {
    for refused in [false, true] {
        let events = json!({"events": ["before.chat", "chat"]});
        let mut p = Play::new("chat", events, if refused { &["before.chat"] } else { &[] });
        for who in [Who::Host, Who::Guest] {
            let shown = |g: &Game| g.console.lines.iter().filter(|l| l.contains(&format!("<{}>", who.name()))).count();
            let game = if who == Who::Host { &mut p.host } else { &mut p.guest };
            game.submit_line("hello there".into());
            p.settle();
            let heard = p.heard();
            assert_eq!(
                (&heard[0]["event"], &heard[0]["player"], &heard[0]["name"], &heard[0]["text"]),
                (&json!("before.chat"), &who.uuid(), &json!(who.name()), &json!("hello there"))
            );
            if refused {
                assert_eq!(heard.len(), 1);
                assert_eq!((shown(&p.host), shown(&p.guest)), (0, 0), "{who:?}");
            } else {
                assert_eq!(names(&heard), ["before.chat", "chat"]);
                assert_eq!((shown(&p.host), shown(&p.guest)), (1, 1), "{who:?}");
            }
        }
        // Commands aren't chat.
        p.host.submit_line("/seed".into());
        assert_eq!(p.heard().len(), 0);
    }
}

#[test]
fn players_attack_each_other() {
    let events = json!({"events": ["before.player.attack", "player.attack", "entity.hurt"]});
    for refused in [false, true] {
        let mut p = Play::new("pvp", events.clone(), if refused { &["before.player.attack"] } else { &[] });
        p.host.lan.pvp = true;
        for (who, other) in [(Who::Host, Who::Guest), (Who::Guest, Who::Seat), (Who::Seat, Who::Host)] {
            for w in EVERYONE {
                p.stand(w);
            }
            let at = p.cell(who).as_dvec3() + DVec3::new(0.5, 0.0, 0.5);
            p.session(other).player.pos = at;
            p.give(who, Stack::new(Item::STICK, 1));
            p.look(who, at + DVec3::Y);
            p.tick(12);
            p.session(other).player.pos = at;
            p.settle();
            p.heard();
            let (mine, theirs) = (p.traces(who), p.traces(other));
            p.click(who, true);
            let heard = p.heard();
            assert_eq!(
                (&heard[0]["event"], &heard[0]["player"], &heard[0]["entity"], &heard[0]["type"]),
                (&json!("before.player.attack"), &who.uuid(), &other.uuid(), &json!("minecraft:player")),
            );
            if refused {
                assert_eq!(heard.len(), 1, "{who:?} {heard:?}");
                assert_eq!((p.traces(who), p.traces(other)), (mine, theirs), "{who:?}");
            } else {
                assert_eq!(names(&heard), ["before.player.attack", "player.attack", "entity.hurt"], "{who:?}");
                assert_eq!((&heard[2]["entity"], &heard[2]["attacker"]), (&other.uuid(), &who.uuid()));
                assert!(p.session(other).vitals.health < 20.0);
                p.session(other).vitals.health = 20.0;
            }
        }
    }
}

#[test]
fn a_blast_names_the_blocks_it_breaks_and_can_be_refused() {
    let events = json!({"events": ["before.explosion", "explosion", "entity.hurt"]});
    for refused in [false, true] {
        let mut p = Play::new("explosion", events.clone(), if refused { &["before.explosion"] } else { &[] });
        let middle = p.base + IVec3::new(0, 1, -4);
        for d in [IVec3::X, IVec3::NEG_X, IVec3::Z * 2, IVec3::NEG_Z] {
            p.host.world.set_block(middle + d, Block::DIRT);
        }
        p.host.mobs.entities.spawn(MobKind::Cow, middle.as_dvec3() + DVec3::new(3.0, 0.0, 0.0));
        p.tick(20);
        p.heard();
        let before = p.traces(Who::Seat);
        let blocks =
            |p: &Play| -> Vec<_> { p.around().into_iter().map(|c| (c, p.host.world.get_block(c).unwrap())).collect() };
        let was = blocks(&p);
        let c = middle.as_dvec3() + DVec3::new(0.5, 0.0, 0.5);
        p.blow_up(c);
        p.tick(2);
        let heard = p.heard();
        let e = &heard[0];
        assert_eq!(
            (&e["event"], &e["level"], &e["power"], &e["kind"], &e["cause"], &e["source"]),
            (
                &json!("before.explosion"),
                &json!("minecraft:overworld"),
                &json!(4.0),
                &json!("tnt"),
                &json!("minecraft:explosion"),
                &Value::Null
            )
        );
        let named: Vec<IVec3> = serde_json::from_value::<Vec<[i32; 3]>>(e["blocks"].clone())
            .unwrap()
            .into_iter()
            .map(IVec3::from_array)
            .collect();
        assert_eq!(e["block_count"], named.len());
        assert!(named.len() > 10, "{e}");
        if refused {
            assert_eq!(heard.len(), 1);
            assert_eq!(p.traces(Who::Seat), before);
            continue;
        }
        let mut same = untimed(e);
        same["event"] = "explosion".into();
        assert_eq!(untimed(&heard[1]), same);
        assert!(names(&heard).contains(&"entity.hurt"));
        // Exactly what it said, the falling dirt aside.
        let gone: Vec<IVec3> = was.into_iter().zip(blocks(&p)).filter(|(a, b)| a.1 != b.1).map(|(a, _)| a.0).collect();
        let mut named: Vec<IVec3> = named;
        named.sort_by_key(|c| (c.y, c.z, c.x));
        assert_eq!(gone, named);
    }
}

#[test]
fn a_changed_block_is_told_of_whatever_changed_it() {
    let watch =
        json!({"events": ["block.changed"], "blocks": ["minecraft:gold_block", "minecraft:fire", "minecraft:water"]});
    let mut p = Play::new("changed", watch, &[]);
    let at = p.cell(Who::Host);
    let gold = json!({"id": "minecraft:gold_block", "properties": {}});
    let air = json!({"id": "minecraft:air", "properties": {}});
    let changed = |pos: IVec3, from: &Value, to: &Value| json!({"event": "block.changed", "level": "minecraft:overworld", "pos": pos.to_array(), "from": from, "to": to});
    // A command.
    p.command(&format!("setblock {} {} {} gold_block", at.x, at.y, at.z));
    let heard = p.heard();
    assert_eq!(heard.iter().map(untimed).collect::<Vec<_>>(), [changed(at, &air, &gold)]);
    // The same block again, and one nobody watches.
    p.command(&format!("setblock {} {} {} dirt", at.x + 1, at.y, at.z));
    p.host.world.set_block(at, Block::GOLD_BLOCK);
    assert_eq!(p.heard().len(), 0);
    // A player digs it.
    p.give(Who::Host, None);
    p.session(Who::Host).set_mode(GameMode::Creative);
    p.look_at_cell(Who::Host);
    p.click(Who::Host, true);
    assert_eq!(p.heard().iter().map(untimed).collect::<Vec<_>>(), [changed(at, &gold, &air)]);
    // A piston pushes it.
    let (b, y) = (p.base, p.base.y);
    p.command(&format!("setblock {} {y} {} gold_block", b.x, b.z - 3));
    use voxelcraft::world::redstone_blocks::{direction, piston};
    let east = (0..4).find(|&f| direction(f) == IVec3::X).unwrap();
    let east = piston(east, false, false);
    p.host.world.set_block(IVec3::new(b.x - 1, y, b.z - 3), east);
    p.heard();
    p.command(&format!("setblock {} {y} {} redstone_block", b.x - 2, b.z - 3));
    p.tick(6);
    let moved = p.heard();
    let row: Vec<_> = (-2..3).map(|x| p.host.world.get_block(IVec3::new(b.x + x, y, b.z - 3))).collect();
    assert!(moved.len() > 1, "{moved:?} {row:?}");
    let (first, last) = (moved.first().unwrap(), moved.last().unwrap());
    assert_eq!((&first["from"], &first["pos"]), (&gold, &json!([b.x, y, b.z - 3])));
    assert_eq!((&last["to"], &last["pos"]), (&gold, &json!([b.x + 1, y, b.z - 3])));
    // A fire comes and goes out by itself.
    p.command(&format!("setblock {} {y} {} fire", b.x + 4, b.z - 3));
    let mut fire = p.heard();
    for _ in 0..60 {
        p.tick(20);
        fire.extend(p.heard());
    }
    assert!(fire.len() >= 2, "{fire:?}");
    let last = fire.last().unwrap();
    assert_eq!((&last["from"]["id"], &last["to"]), (&json!("minecraft:fire"), &air));
    // Water flows.
    p.command(&format!("setblock {} {y} {} water", b.x + 5, b.z - 5));
    assert_eq!(p.heard().len(), 1);
    p.tick(6);
    let flowed = p.heard();
    assert!(flowed.len() >= 4 && flowed.iter().all(|e| e["to"]["id"] == "minecraft:water"), "{flowed:?}");
    p.command(&format!("fill {} {y} {} {} {y} {} air", b.x - 7, b.z - 7, b.x + 7, b.z - 4));
    p.tick(40);
    p.heard();
    // A blast.
    p.command(&format!("fill {} {y} {} {} {y} {} gold_block", b.x - 1, b.z, b.x + 1, b.z));
    assert_eq!(p.heard().len(), 3);
    p.blow_up(b.as_dvec3() + DVec3::new(0.5, 1.0, 0.5));
    p.tick(2);
    let blown = p.heard();
    assert!(!blown.is_empty() && blown.iter().all(|e| e["from"] == gold && e["to"] == air), "{blown:?}");
}

#[test]
fn new_and_loaded_chunks_change_no_block() {
    let watch = json!({"events": ["block.changed"], "blocks": ["minecraft:deepslate", "minecraft:grass_block"]});
    let mut p = Play::new("generated", watch, &[]);
    let there = p.session(Who::Guest).player.pos + DVec3::new(400.0, 0.0, 0.0);
    p.session(Who::Guest).player.pos = there;
    let cell = there.floor().as_ivec3().with_y(0);
    let deadline = Instant::now() + Duration::from_secs(60);
    while p.host.world.get_block(cell).is_none() {
        p.session(Who::Guest).player.pos = there;
        stream(&mut p.host);
        p.tick(1);
        assert!(Instant::now() < deadline, "the land there loads");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(p.heard(), Vec::<Value>::new());
}

#[test]
fn entities_come_and_go_once() {
    let events = json!({"events": ["entity.spawned", "entity.removed", "entity.died"]});
    let mut p = Play::new("spawned", events, &[]);
    p.host.mobs.entities.mobs.clear();
    p.host.mobs.entities.items.clear();
    p.tick(2);
    p.heard();
    let (b, c) = (p.base, p.base.as_dvec3() + DVec3::new(0.5, 0.0, -3.5));
    p.command(&format!("summon cow {} {} {} {{NoAI:1b}}", c.x, c.y, c.z));
    p.tick(3);
    let heard = p.heard();
    let uuid = heard[0]["entity"].clone();
    assert_eq!(names(&heard), ["entity.spawned"], "once");
    assert_eq!(
        (&heard[0]["type"], &heard[0]["loaded"], &heard[0]["level"]),
        (&json!("minecraft:cow"), &json!(false), &json!("minecraft:overworld"))
    );
    assert_eq!(uuid, p.host.mobs.entities.mobs[0].uuid.to_string());

    // It leaves with its chunk and comes back with it, the same entity.
    let column = crate::world::tickets::chunk_of(b.x, b.z);
    p.host.world.unload_test_column(column);
    p.host.mobs.entities.sync_chunk_entities(&mut p.host.world);
    let heard = p.heard();
    assert_eq!(names(&heard), ["entity.removed"]);
    assert_eq!((&heard[0]["entity"], &heard[0]["loaded"]), (&uuid, &json!(true)));
    p.host.world.load_test_column(column, b.y - 1);
    p.host.mobs.entities.sync_chunk_entities(&mut p.host.world);
    p.tick(1);
    let heard = p.heard();
    assert_eq!(names(&heard), ["entity.spawned"], "{heard:?}");
    assert_eq!((&heard[0]["entity"], &heard[0]["loaded"]), (&uuid, &json!(true)));

    p.command("kill @e[type=cow]");
    p.tick(40);
    let heard = p.heard();
    assert_eq!(heard[0]["event"], "entity.died");
    assert_eq!(
        (&heard[0]["entity"], &heard[0]["cause"], &heard[0]["killer"]),
        (&uuid, &json!("minecraft:generic_kill"), &Value::Null)
    );
    let gone: Vec<_> = heard.iter().filter(|e| e["entity"] == uuid && e["event"] == "entity.removed").collect();
    assert_eq!(gone.len(), 1);
    assert_eq!(gone[0]["loaded"], false);
    // What it dropped is new.
    for e in heard.iter().filter(|e| e["event"] == "entity.spawned") {
        assert_eq!(e["loaded"], false);
    }
}

#[test]
fn a_flood_fills_the_queue_and_the_game_goes_on() {
    let listen = json!({
        "events": ["block.changed", "explosion", "entity.spawned", "entity.removed", "entity.hurt", "entity.died"],
        "blocks": ["minecraft:gold_block", "minecraft:tnt"],
    });
    let mut p = Play::new("floods", listen, &[]);
    let b = p.base;
    let area = |y0: i32, y1: i32| format!("{} {} {} {} {} {}", b.x - 7, b.y + y0, b.z - 7, b.x + 7, b.y + y1, b.z + 7);
    p.command(&format!("fill {} gold_block", area(10, 59)));
    let heard = p.heard();
    assert_eq!(heard.len(), 4096, "of 11,250; the first ones, and the rest are lost");
    assert!(heard.iter().all(|e| e["to"]["id"] == "minecraft:gold_block"));
    p.command(&format!("fill {} air", area(10, 59)));
    assert_eq!(p.heard().len(), 4096);
    // The next one comes through again.
    p.command(&format!("setblock {} {} {} gold_block", b.x, b.y + 20, b.z));
    assert_eq!(p.heard().len(), 1);

    // A chain of 450 blasts.
    p.command(&format!("fill {} tnt", area(10, 11)));
    p.heard();
    p.blow_up(b.as_dvec3() + DVec3::new(0.5, 12.0, 0.5));
    let mut blasts = 0;
    for _ in 0..30 {
        p.tick(10);
        blasts += p.heard().iter().filter(|e| e["event"] == "explosion").count();
    }
    assert_eq!(blasts, 451);

    // A mob farm.
    for i in 0..600 {
        let at = b.as_dvec3() + DVec3::new(f64::from(i % 12) - 5.5, 0.0, f64::from(i / 12 % 12) - 5.5);
        p.host.mobs.entities.spawn(MobKind::Chicken, at);
    }
    p.tick(1);
    let heard = p.heard();
    assert_eq!(
        heard.iter().filter(|e| e["type"] == "minecraft:chicken" && e["event"] == "entity.spawned").count(),
        600
    );
    p.command("kill @e[type=chicken]");
    let (mut died, mut gone) = (0, 0);
    for _ in 0..5 {
        p.tick(10);
        for e in p.heard().iter().filter(|e| e["type"] == "minecraft:chicken") {
            died += usize::from(e["event"] == "entity.died");
            gone += usize::from(e["event"] == "entity.removed");
        }
    }
    assert_eq!((died, gone), (600, 600));
}

#[test]
fn a_huge_blast_names_the_nearest_blocks_and_how_many_there_are() {
    let mut p = Play::new("huge", json!({"events": ["explosion"]}), &[]);
    let center = p.base.with_y(10).as_dvec3() + DVec3::splat(0.5);
    p.host.explode(center, 100.0, voxelcraft::simulation::damage::Cause::TNT, false);
    let heard = p.heard();
    let blocks: Vec<[i32; 3]> = serde_json::from_value(heard[0]["blocks"].clone()).unwrap();
    let count = heard[0]["block_count"].as_u64().unwrap();
    assert_eq!(blocks.len(), 4096);
    assert!(count > 4096, "{count}");
    let away = |c: &[i32; 3]| (IVec3::from_array(*c).as_dvec3() + DVec3::splat(0.5)).distance(center);
    assert!(blocks.is_sorted_by(|a, b| away(a) <= away(b)));
}

#[test]
fn what_a_mod_does_is_told_but_not_asked() {
    use crate::app::mods::tests::support::module;
    let at = IVec3::new(8, 200, 8);
    // One mod copies the block under the cell with the quick calls, and
    // another hears of it.
    let cell = |y: i32| format!("(i32.const 0) (i32.const {}) (i32.const {y}) (i32.const {})", at.x, at.z);
    let copy = format!("(drop (call $block_set {} (call $block_get {})))", cell(at.y), cell(at.y - 1));
    let folder = Folder::new("events-own");
    folder.add("copier", &module("", &copy));
    let listen = json!({"events": ["block.changed"], "blocks": ["minecraft:gold_block"]});
    folder.add("recorder", &recorder(listen, ""));
    let mut host = open(&folder.0);
    let _guest = join(&folder.0, &mut host, GUEST);
    host.run_console_command(&format!("tp {GUEST} {} {} {}", at.x, at.y, at.z));
    load(&mut host, at);
    host.world.set_block(at - IVec3::Y, Block::GOLD_BLOCK);
    host.poll_mods();
    heard(&host, "recorder");
    host.mods.server.post_to(voxelcraft::mods::Event::Message, "copier", || json!({}));
    host.poll_mods();
    assert_eq!(host.world.get_block(at), Some(Block::GOLD_BLOCK), "the mod's doing");
    // What a delivery causes comes with the next one.
    host.poll_mods();
    let told = heard(&host, "recorder");
    assert_eq!(names(&told), ["block.changed"]);
    assert_eq!(told[0]["pos"], json!(at.to_array()));
}

#[test]
fn what_is_applied_after_the_mods_ran_isnt_asked_about() {
    let events = json!({"events": ["before.entity.hurt", "entity.hurt", "before.explosion", "explosion"]});
    let mut p = Play::new("applied", events, &["before.entity.hurt", "before.explosion"]);
    let blast = |p: &mut Play| {
        let at = p.feet(Who::Seat) - DVec3::Z * 4.0;
        p.host.explode(at, 2.0, voxelcraft::simulation::damage::Cause::TNT, false);
    };
    p.command(&format!("damage {GUEST} 3 minecraft:generic"));
    blast(&mut p);
    assert_eq!(names(&p.heard()), ["before.entity.hurt", "before.explosion"], "a player's doing is refused");
    p.host.mods.server.set_applying(true);
    p.command(&format!("damage {GUEST} 3 minecraft:generic"));
    blast(&mut p);
    p.host.mods.server.set_applying(false);
    let heard = p.heard();
    assert!(names(&heard).iter().all(|n| !n.starts_with("before.")), "{heard:?}");
    assert!(names(&heard).contains(&"entity.hurt") && names(&heard).contains(&"explosion"));
}
