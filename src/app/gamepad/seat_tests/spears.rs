//! Spear contacts through the host's mouse and a controller's triggers.
use super::*;
use crate::audio::Sound;
use crate::item::Tier;
use voxelcraft::{
    enchant::Enchantment,
    entity::attributes,
    weapons::{self, Cue},
};

const FEET: DVec3 = DVec3::new(4.5, 64.0, 6.5);
const RUN: DVec3 = DVec3::new(6.0, -1.0, 2.0);

fn arena(test: &str) -> Couch {
    let mut c = Couch::new(test);
    c.lan.pvp = true;
    c.world.load_test_column(glam::IVec2::ZERO, 63);
    c.session.set_mode(GameMode::Survival);
    c.session.inventory = Default::default();
    c.session.player.pos = FEET;
    c.session.player.on_ground = true;
    c.session.player.vel = DVec3::ZERO;
    let name = c.name.clone();
    let a = &mut c.agents.players.get_mut(&name).unwrap().agent;
    a.set_mode(GameMode::Survival);
    a.player.pos = FEET + DVec3::X * 2.5;
    a.player.on_ground = true;
    a.player.vel = DVec3::ZERO;
    c
}

fn ready(s: &mut PlayerSession, spear: Stack) {
    s.inventory.slots[0] = Some(spear);
    s.player.yaw = 0.0;
    s.player.pitch = 0.0;
    s.player.sprinting = true;
    s.player.vel = RUN;
    for _ in 0..25 {
        s.tick_attack_strength(0);
    }
}

fn worn_spear(uses: u16) -> Stack {
    let mut spear = Stack::new(weapons::spear(Tier::Iron), 1);
    spear.damage = spear.durability().unwrap() - uses;
    spear.enchants = spear.enchants.with(Enchantment::Lunge, 1).with(Enchantment::Sharpness, 3);
    spear
}

fn heard(c: &Couch, sound: Sound) -> usize {
    c.audio.tap.as_ref().unwrap().iter().filter(|event| event.0 == sound).count()
}

#[test]
fn a_spear_jab_spends_wear_on_the_player_before_lunge_and_reports_the_break_once() {
    for uses in [1, 2] {
        let mut c = arena("jab-break");
        let spear = worn_spear(uses);
        ready(&mut c.session, spear);
        c.audio.tap = Some(Vec::new());
        c.attack_button(true);
        assert_eq!(c.session().vitals.health, 15., "the stab still has Sharpness III");
        let lunge = if uses == 2 { f64::from(0.458_f32) * 20. } else { 0. };
        assert!(c.session.player.vel.abs_diff_eq(DVec3::new(3.6 + lunge, -1., 1.2), 1e-6));
        assert_eq!(c.session.inventory.get(0), None);
        assert_eq!(c.session.inventory.take_broken(), [spear.item]);
        assert!(c.view.bar.take().ends_with(" broke"));
        assert_eq!(heard(&c, Sound::Event(voxelcraft::event_cues::Cue::ItemBreak)), 1);
        assert_eq!(heard(&c, Sound::Weapon(Cue::SpearHit)), 1);
        assert_eq!(heard(&c, Sound::Weapon(Cue::SpearAttack)), 1);
        assert_eq!(heard(&c, Sound::Weapon(Cue::Lunge1)), usize::from(uses == 2));
        // The dragon's wing check reads the same lastHurtByMob timestamp
        // that a PvP jab records for the victim's trusted foxes.
        let ctx = crate::entity::Ctx {
            players: Vec::new(),
            daylight: 1.,
            spawn_light: voxelcraft::simulation::lighting::SpawnLight::DAY,
            spawning: false,
            raining: false,
            dimension: Dimension::Overworld,
        };
        let game = &mut *c;
        game.mobs.entities.update(0.05, &game.world, &ctx);
        assert!(c.mobs.entities.wild_dragons.recent_mob_hurt.contains(&c.id));
    }
}

#[test]
fn only_the_first_player_stab_gets_the_spears_last_use() {
    let mut c = arena("jab-two-players");
    let second = c.join_pad(None).unwrap();
    let far = &mut c.agents.players.get_mut(&second).unwrap().agent;
    far.set_mode(GameMode::Survival);
    far.player.pos = FEET + DVec3::X * 3.75;
    let mut spear = worn_spear(1);
    spear.enchants = spear.enchants.with(Enchantment::FireAspect, 1).with(Enchantment::Knockback, 1);
    ready(&mut c.session, spear);
    c.audio.tap = Some(Vec::new());
    c.attack_button(true);
    // Player iteration order is immaterial. One contact uses Sharpness
    // and Fire Aspect, and one receives just the jab's base damage.
    let victims = [&c.agents.players[&second].agent, &c.agents.players[&c.name].agent];
    let mut hits = victims.map(|a| (a.vitals.health, a.vitals.burning()));
    hits.sort_by(|a, b| a.0.total_cmp(&b.0));
    assert_eq!(hits, [(15., true), (17., false)]);
    assert!((c.session.player.vel.x - RUN.x * 0.6_f64.powi(3)).abs() < 1e-6);
    assert_eq!(c.session.inventory.take_broken(), [spear.item]);
    assert_eq!(heard(&c, Sound::Weapon(Cue::SpearHit)), 1);
    assert_eq!(heard(&c, Sound::Weapon(Cue::Lunge1)), 0);
}

#[test]
fn a_spear_jab_inside_melee_reach_pushes_in_order_then_lunges() {
    let mut c = arena("jab");
    let second = c.join_pad(None).unwrap();
    let far = &mut c.agents.players.get_mut(&second).unwrap().agent;
    far.set_mode(GameMode::Survival);
    far.player.pos = FEET + DVec3::X * 3.75;
    far.player.vel = DVec3::ZERO;
    let mut spear = Stack::new(weapons::spear(Tier::Iron), 1);
    spear.enchants = spear.enchants.with(Enchantment::Knockback, 1).with(Enchantment::Lunge, 1);
    ready(&mut c.session, spear);
    c.audio.tap = Some(Vec::new());
    c.session.vitals.attributes.set_base(attributes::by_id("attack_knockback").unwrap(), 0.5);
    let target = c.session();
    target.player.vel = DVec3::new(4.0, 2.0, -8.0);
    target.vitals.attributes.set_base(attributes::by_id("knockback_resistance").unwrap(), 0.5);
    c.attack_button(true);
    let target = c.session();
    assert_eq!(target.vitals.health, 17.0);
    // Java 26.4.1 Player.stabAttack. Half resistance leaves 4, 4 and 7.5
    // blocks/s. Each push halves the previous motion and Y caps at 8.
    assert!(target.player.vel.abs_diff_eq(DVec3::new(11.0, 8.0, -1.0), 1e-6), "{:?}", target.player.vel);
    // The same jab pierces a second player outside ordinary melee reach.
    let far = &c.agents.players[&second].agent;
    assert_eq!(far.vitals.health, 17.0);
    assert!((far.player.vel.x - 21.0).abs() < 1e-6, "{:?}", far.player.vel);
    let slowed = DVec3::new(6.0 * 0.36 * 0.36, -1.0, 2.0 * 0.36 * 0.36);
    let lunge = DVec3::X * (f64::from(0.458_f32) * 20.0);
    assert!(c.session.player.vel.abs_diff_eq(slowed + lunge, 1e-6), "{:?}", c.session.player.vel);
    assert!(!c.session.player.sprinting);
    assert_eq!(c.session.inventory.get(0).unwrap().damage, 3, "two stabs and one Lunge");
    assert_eq!(heard(&c, Sound::Weapon(Cue::SpearHit)), 1);
    assert_eq!(heard(&c, Sound::Weapon(Cue::Lunge1)), 1);
}

fn running_seat(c: &mut Couch) {
    c.session.player.pos = FEET + DVec3::X * 3.5;
    c.session().player.pos = FEET;
    ready(c.session(), Stack::new(weapons::spear(Tier::Wood), 1));
    c.pads.seats[0].held.walk = Vec2::Y;
    c.pads.seats[0].presses.push(Press::Sprint);
}

fn check_sprint(c: &Couch, sprint: bool) {
    let a = &c.agents.players[&c.name].agent;
    assert_eq!(a.player.sprinting, sprint);
    assert_eq!(a.movement_input().sprint, sprint);
    assert_eq!(c.pads.seats[0].sprinting, sprint);
    assert_eq!(a.movement_input().forward, 1.0);
}

#[test]
fn a_spear_broken_on_a_mob_loses_its_enchantments_for_the_same_attacks_player_contact() {
    for kinetic in [false, true] {
        let mut c = arena("mixed-break");
        running_seat(&mut c);
        let mut spear = worn_spear(1);
        spear.enchants = spear.enchants.with(Enchantment::Knockback, 1).with(Enchantment::FireAspect, 1);
        ready(c.session(), spear);
        c.mobs.entities.spawn(crate::entity::MobKind::IronGolem, FEET + DVec3::X * 2.5);
        c.audio.tap = Some(Vec::new());
        c.press_pad(!kinetic, true);
        let delay = if kinetic { weapons::spear::kinetic(Tier::Iron).delay_ticks } else { 0 };
        for _ in 0..=delay {
            c.drive_pads(0.05);
        }
        assert_eq!(c.session.vitals.health, if kinetic { 14. } else { 17. });
        assert!(!c.session.vitals.burning());
        assert!((c.session.player.vel.x - 12.).abs() < 1e-6, "{:?}", c.session.player.vel);
        assert!((c.session().player.vel.x - RUN.x * 0.6_f64.powi(3)).abs() < 1e-6);
        assert_eq!(c.session().inventory.take_broken(), [spear.item]);
        assert!(!c.session().charging_weapon());
        assert_eq!(heard(&c, Sound::Event(voxelcraft::event_cues::Cue::ItemBreak)), 1);
        assert_eq!(heard(&c, Sound::Weapon(Cue::SpearHit)), 1);
        assert_eq!(heard(&c, Sound::Weapon(Cue::Lunge1)), 0);
        c.drive_pads(0.05);
        assert_eq!(heard(&c, Sound::Event(voxelcraft::event_cues::Cue::ItemBreak)), 1);
    }
}

#[test]
fn a_controller_attack_while_charging_a_spear_cannot_jab_or_add_lunge_speed() {
    let mut c = arena("charge-jab");
    running_seat(&mut c);
    let spear = worn_spear(1);
    ready(c.session(), spear);
    c.audio.tap = Some(Vec::new());
    c.press_pad(false, true);
    for _ in 0..weapons::spear::kinetic(Tier::Iron).delay_ticks {
        c.drive_pads(0.05);
    }
    c.press_pad(true, true);
    c.drive_pads(0.05);
    assert_eq!(c.session.vitals.health, 12., "1 + floor(6 × 0.95) + Sharpness III");
    assert!(c.session().player.vel.abs_diff_eq(DVec3::new(3.6, -1., 1.2), 1e-9));
    assert_eq!(c.session().attack_strength(0, 0.), 1.);
    assert!(!c.session().charging_weapon());
    assert!(c.session().inventory.get(0).is_none());
    let name = c.name.clone();
    assert!(c.agents.players.get_mut(&name).unwrap().view.bar.take().ends_with(" broke"));
    assert_eq!(heard(&c, Sound::Weapon(Cue::Lunge1)), 0);
    assert_eq!(heard(&c, Sound::Weapon(Cue::SpearAttack)), 0);
    assert_eq!(heard(&c, Sound::Weapon(Cue::SpearHit)), 1);
    assert_eq!(heard(&c, Sound::Event(voxelcraft::event_cues::Cue::ItemBreak)), 1);
}

#[test]
fn a_controller_spear_jab_finishes_before_the_next_swap_in_the_batch() {
    let mut c = arena("jab-swap");
    running_seat(&mut c);
    ready(c.session(), worn_spear(1));
    let other = Stack::new(weapons::spear(Tier::Iron), 1);
    c.session().inventory.offhand = Some(other);
    c.pads.seats[0].presses.extend([Press::MineDown, Press::SwapHands]);
    c.drive_pads(0.05);
    assert_eq!(c.session.vitals.health, 15.);
    assert_eq!(c.session().inventory.get(0), Some(other));
    assert!(c.session().inventory.offhand.is_none());
}

#[test]
fn a_spear_ignores_players_inside_minimum_reach_and_fellow_passengers() {
    for (distance, vehicle) in [(1.0, None), (2.5, Some(42))] {
        let mut c = arena("jab-skip");
        ready(&mut c.session, Stack::new(weapons::spear(Tier::Iron), 1));
        c.session.player.vehicle = vehicle;
        c.session().player.vehicle = vehicle;
        c.session().player.pos = FEET + DVec3::X * distance;
        c.attack_button(true);
        assert_eq!(c.session().vitals.health, 20.0);
        assert_eq!(c.session().player.vel, DVec3::ZERO);
        assert_eq!(c.session.player.vel, RUN);
        assert!(c.session.player.sprinting);
        assert_eq!(c.session.inventory.get(0).unwrap().damage, 0);
    }
}

#[test]
fn a_spear_excludes_a_mount_and_the_other_riders_on_its_boat() {
    use voxelcraft::entity::{MobKind, minecart::CartKind, mounts::MOB_VEHICLE};
    for share_boat in [true, false] {
        let mut c = arena("jab-boat");
        ready(&mut c.session, Stack::new(weapons::spear(Tier::Iron), 1));
        let e = &mut c.mobs.entities;
        let kind = CartKind::Boat { wood: 0, chest: false };
        let boat = e.spawn_cart(kind, FEET);
        let other = if share_boat { boat } else { e.spawn_cart(kind, FEET + DVec3::X * 2.5) };
        // The mount and a fellow rider are both in the path of the jab.
        let horse = e.mobs.len();
        e.spawn(MobKind::Horse, FEET + DVec3::X * 2.5);
        e.ensure_mob_ids();
        e.mobs[horse].riding = Some(boat);
        let health = e.mobs[horse].health;
        c.session.player.vehicle = Some(MOB_VEHICLE | e.mobs[horse].uid);
        c.session().player.vehicle = Some(other);
        c.attack_button(true);
        assert_eq!(c.mobs.entities.mobs[horse].health, health);
        assert_eq!(c.session().vitals.health, if share_boat { 20.0 } else { 17.0 });
        assert_eq!(c.session.inventory.get(0).unwrap().damage, if share_boat { 0 } else { 1 });
    }
}

#[test]
fn a_controller_spear_jab_clears_the_latch_only_for_eligible_targets() {
    let mut c = arena("jab-seat");
    running_seat(&mut c);
    c.scoreboard.add_team("red").friendly_fire = false;
    let name = c.name.clone();
    c.scoreboard.join(&name, "red");
    c.scoreboard.join("Host", "red");
    c.press_pad(true, true);
    c.drive_pads(0.05);
    check_sprint(&c, true);
    assert_eq!(c.session.player.vel, DVec3::ZERO);
    assert_eq!(c.session().player.vel, RUN);

    c.scoreboard.leave("Host");
    c.session.vitals.attributes.set_base(attributes::by_id("knockback_resistance").unwrap(), 1.0);
    ready(c.session(), Stack::new(weapons::spear(Tier::Wood), 1));
    c.press_pad(true, false);
    c.press_pad(true, true);
    c.drive_pads(0.05);
    assert!(c.session.vitals.health < 20.0);
    assert_eq!(c.session.player.vel, DVec3::ZERO);
    assert!(c.session().player.vel.abs_diff_eq(DVec3::new(3.6, -1.0, 1.2), 1e-9));
    check_sprint(&c, false);
}

#[test]
fn a_controller_spear_charge_distinguishes_a_push_from_damage() {
    for (speed, target_speed, pushes) in [(6.0, 6.0, true), (5.0, 0.0, false)] {
        let mut c = arena("charge-seat");
        running_seat(&mut c);
        c.session().vitals.attributes.set_base(attributes::by_id("attack_knockback").unwrap(), 1.5);
        c.session().player.vel.x = speed;
        c.session.player.vel.x = target_speed;
        c.press_pad(false, true);
        for _ in 0..=weapons::spear::kinetic(Tier::Wood).delay_ticks {
            c.drive_pads(0.05);
        }
        check_sprint(&c, !pushes);
        // At matching speed the spear only pushes. At 5 it only hurts.
        assert_eq!(c.session.vitals.health < 20.0, !pushes);
        let x = if pushes { (6.0 / 2.0 + 8.0) / 2.0 + 15.0 } else { 8.0 };
        assert!((c.session.player.vel.x - x).abs() < 1e-6, "{:?}", c.session.player.vel);
        let expected = if pushes { DVec3::new(6.0 * 0.36, -1.0, 2.0 * 0.36) } else { RUN.with_x(speed) };
        assert!(c.session().player.vel.abs_diff_eq(expected, 1e-9));
        assert_eq!(c.session().inventory.get(0).unwrap().damage, 1, "one wear per contact");
        let before = c.session.player.vel;
        c.drive_pads(0.05);
        assert_eq!(c.session.player.vel, before, "contact cooldown");
        assert!(c.session().player.vel.abs_diff_eq(expected, 1e-9));
    }
}

#[test]
fn a_controller_spear_contact_with_a_mob_releases_sprint_only_on_knockback() {
    for (charge, speed, pushed) in [(false, 6.0, true), (true, 6.0, true), (true, 5.0, false)] {
        let mut c = arena("spear-mob");
        c.lan.pvp = false;
        running_seat(&mut c);
        c.session().player.vel.x = speed;
        let kind = crate::entity::MobKind::IronGolem;
        c.mobs.entities.spawn(kind, FEET + DVec3::X * 3.0);
        c.press_pad(!charge, true);
        let delay = if charge { weapons::spear::kinetic(Tier::Wood).delay_ticks } else { 0 };
        for _ in 0..=delay {
            c.drive_pads(0.05);
        }
        assert!(c.mobs.entities.mobs.last().unwrap().health < kind.max_health());
        check_sprint(&c, !pushed);
        assert_eq!(c.session.vitals.health, 20.0);
    }
}

#[test]
fn a_spear_push_releases_a_controller_sprint_pressed_on_the_contact_tick() {
    let mut c = arena("charge-sprint");
    c.lan.pvp = false;
    let s = c.session();
    s.inventory.slots[0] = Some(Stack::new(weapons::spear(Tier::Wood), 1));
    (s.player.yaw, s.player.pitch) = (0.0, 0.0);
    c.press_pad(false, true);
    for _ in 0..weapons::spear::kinetic(Tier::Wood).delay_ticks {
        c.drive_pads(0.05);
        c.tick_agents();
    }

    // Already moving fast enough to push, with no sprint until this click.
    let s = c.session();
    assert!(!s.player.sprinting);
    s.player.vel = DVec3::X * 6.0;
    let target = s.player.pos + DVec3::X * 3.0;
    let kind = crate::entity::MobKind::IronGolem;
    c.mobs.entities.spawn(kind, target);
    c.pads.seats[0].held.walk = Vec2::Y;
    c.pads.seats[0].presses.push(Press::Sprint);
    c.drive_pads(0.05);
    assert!(c.mobs.entities.mobs.last().unwrap().health < kind.max_health());
    check_sprint(&c, false);
    c.tick_agents();
    assert!(!c.session().player.sprinting);

    // The same target is on cooldown. A fresh click works again.
    c.pads.seats[0].presses.push(Press::Sprint);
    c.drive_pads(0.05);
    c.tick_agents();
    assert!(c.session().player.sprinting);
}

#[test]
fn a_controller_riptide_push_clears_the_seats_sprint_latch_before_the_next_input() {
    for extra in [false, true] {
        let mut c = arena("riptide-sprint");
        let s = c.session();
        let mut trident = Stack::new(weapons::TRIDENT, 1);
        trident.enchants = trident.enchants.with(Enchantment::Riptide, 1);
        s.inventory.slots[0] = Some(trident);
        if extra {
            s.vitals.attributes.set_base(attributes::by_id("attack_knockback").unwrap(), 1.0);
        }
        s.player.in_water = true;
        s.player.on_ground = false;
        let target = s.player.pos;
        c.press_pad(false, true);
        for _ in 0..weapons::trident::THROW_THRESHOLD {
            c.drive_pads(0.05);
        }
        c.press_pad(false, false);
        c.pads.seats[0].held.walk = Vec2::Y;
        c.pads.seats[0].presses.push(Press::Sprint);
        c.drive_pads(0.05);
        assert!(c.session().spinning());
        let kind = crate::entity::MobKind::IronGolem;
        c.mobs.entities.spawn(kind, target);
        c.tick_agents();
        assert!(!c.session().spinning());
        assert!(c.mobs.entities.mobs.last().unwrap().health < kind.max_health());
        assert_eq!(c.session().player.sprinting, !extra);
        c.drive_pads(0.05);
        check_sprint(&c, !extra);
    }
}
