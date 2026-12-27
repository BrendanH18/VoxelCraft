//! v1.0 gap Track 2b: golden spears on piglins and zombified piglins, the
//! piglin's spear behaviours, mob stabs on mobs, knockback-only and
//! dismount contacts, and the look's turn limits, against Java 26.3.
use glam::DVec3;

use super::*;
use crate::entity::mob::chase::SpearCharge;
use crate::entity::mounts::MOB_VEHICLE;
use crate::entity::nether::Weapon;
use crate::entity::{Ctx, Entities, EntityEvent, PlayerId, Target};
use crate::item::Tier;
use crate::physics::test_util::Grid;
use crate::world::terrain::Dimension;

fn ctx(players: Vec<Target>, dimension: Dimension) -> Ctx {
    Ctx { dimension, ..Ctx::overworld(players, 0.0) }
}

fn iron_spear() -> crate::inventory::Stack {
    crate::inventory::Stack::new(crate::weapons::spear(Tier::Iron), 1)
}

/// A zombie at the origin facing +X with an iron spear lowered past its
/// 12-tick delay, charging at 4 blocks a second, its look on `at`.
fn charging_zombie(e: &mut Entities, at: DVec3) -> usize {
    let mut m = Mob::new(MobKind::Zombie, DVec3::new(0.5, 0.0, 0.5), 0.0);
    m.persistent = true;
    m.equipment.set(crate::entity::equipment::Slot::MainHand, Some(iron_spear()));
    m.vel = DVec3::new(4.0, 0.0, 0.0);
    m.spear_use = Some(SpearCharge { used: 12, stabbed: Vec::new() });
    m.set_look_at(at, SPEAR_GOAL_TURN, SPEAR_GOAL_TURN);
    m.look_tick();
    e.mobs.push(m);
    e.ensure_mob_ids();
    e.mobs.len() - 1
}

/// `Piglin.createSpawnWeapon`: half crossbows, and of the rest one in ten
/// golden spears; `ZombifiedPiglin.populateDefaultEquipmentSlots`: one
/// golden spear in twenty.
#[test]
fn piglins_and_zombified_piglins_roll_golden_spears_at_javas_odds() {
    let mut e = Entities::new(4);
    let (mut adults, mut crossbows, mut spears) = (0, 0, 0);
    for i in 0..4000 {
        e.spawn(MobKind::Piglin, DVec3::new(f64::from(i % 64) + 0.5, 0.0, f64::from(i / 64) + 0.5));
        let m = e.mobs.pop().unwrap();
        if m.baby {
            assert_eq!(m.nether_weapon(), Weapon::None, "babies carry nothing");
            continue;
        }
        adults += 1;
        match m.nether_weapon() {
            Weapon::Crossbow => crossbows += 1,
            Weapon::GoldenSpear => spears += 1,
            w => assert_eq!(w, Weapon::GoldenSword),
        }
    }
    let share = |n: i32| f64::from(n) / f64::from(adults);
    assert!((0.46..0.54).contains(&share(crossbows)), "crossbows {}", share(crossbows));
    assert!((0.035..0.065).contains(&share(spears)), "spears {}", share(spears));
    let mut spears = 0;
    for i in 0..4000 {
        e.spawn(MobKind::ZombifiedPiglin, DVec3::new(f64::from(i % 64) + 0.5, 0.0, f64::from(i / 64) + 0.5));
        let m = e.mobs.pop().unwrap();
        match m.held {
            Some(Weapon::GoldenSpear) => spears += 1,
            held => assert_eq!(held, Some(Weapon::GoldenSword)),
        }
    }
    assert!((0.035..0.065).contains(&(f64::from(spears) / 4000.0)), "zombified spears {spears}");
}

/// The saved `nether::Weapon` gains `golden_spear` at the end: a piglin's
/// and a zombified piglin's spear survive a save, and the names saves
/// already hold still load as before.
#[test]
fn golden_spears_save_and_reload() {
    let mut e = Entities::new(4);
    e.mobs.push(Mob::new(MobKind::Piglin, DVec3::new(0.5, 10.0, 0.5), 0.0));
    e.mobs[0].set_nether_weapon(Weapon::GoldenSpear);
    e.mobs[0].persistent = true;
    e.mobs.push(Mob::new(MobKind::ZombifiedPiglin, DVec3::new(3.5, 10.0, 0.5), 0.0));
    e.mobs[1].held = Some(Weapon::GoldenSpear);
    e.mobs[1].persistent = true;
    let text = e.nether_mobs_to_string();
    assert!(text.contains("golden_spear"));
    let mut back = Entities::new(4);
    back.load_nether_mobs(&text);
    let piglin = back.mobs.iter().find(|m| m.kind == MobKind::Piglin).unwrap();
    assert_eq!(piglin.nether_weapon(), Weapon::GoldenSpear);
    assert_eq!(piglin.holds_spear(), Some(Tier::Gold));
    let zombified = back.mobs.iter().find(|m| m.kind == MobKind::ZombifiedPiglin).unwrap();
    assert_eq!(zombified.held, Some(Weapon::GoldenSpear));
    assert_eq!(zombified.holds_spear(), Some(Tier::Gold));
    assert_eq!(zombified.melee_attack().0, 5.0, "a golden spear adds no attack damage");
    for w in [Weapon::None, Weapon::GoldenSword, Weapon::Crossbow, Weapon::GoldenAxe, Weapon::GoldenSpear] {
        assert_eq!(Weapon::from_name(w.name()), w);
    }
}

/// `Mob.dropCustomDeathLoot`: a zombified piglin's main hand drops on a
/// player kill with the default 0.085 chance, randomly worn; never
/// otherwise.
#[test]
fn zombified_piglins_drop_their_weapon_by_the_default_chance() {
    let mut e = Entities::new(4);
    let pos = DVec3::new(0.5, 10.0, 0.5);
    let spear = crate::weapons::spear(Tier::Gold);
    for player_kill in [true, false] {
        e.items.clear();
        for _ in 0..4000 {
            let mut m = Mob::new(MobKind::ZombifiedPiglin, pos, 0.0);
            m.held = Some(Weapon::GoldenSpear);
            m.health = 0.0;
            m.dying = Some(0.0);
            e.mobs.push(m);
            e.mob_equipment_drops(MobKind::ZombifiedPiglin, pos, 0, player_kill);
            e.mobs.pop();
        }
        let drops: Vec<_> = e.items.iter().filter(|i| i.stack.item == spear).collect();
        if player_kill {
            let share = drops.len() as f64 / 4000.0;
            assert!((0.065..0.105).contains(&share), "{share}");
            assert!(drops.iter().any(|i| i.stack.damage > 0), "dropped worn");
        } else {
            assert!(drops.is_empty());
        }
    }
}

/// `PiglinAi.initFightActivity`: a piglin with a golden spear approaches to
/// 10 blocks (`SpearApproach`), lowers the spear for `computeDamageUseDuration`
/// = 14 + 275 ticks and charges, stabbing the player (`SpearAttack`), then
/// raises it and retreats 9–11 blocks for up to 100 ticks (`SpearRetreat`).
/// It never swings it in melee.
#[test]
fn piglins_fight_with_golden_spears() {
    let world = Grid::flat(0);
    let mut e = Entities::new(4);
    e.mobs.push(Mob::new(MobKind::Piglin, DVec3::new(0.5, 0.0, 0.5), 0.0));
    e.mobs[0].persistent = true;
    e.mobs[0].set_nether_weapon(Weapon::GoldenSpear);
    let player = DVec3::new(14.5, 0.0, 0.5);
    let c = ctx(vec![Target::new(PlayerId(1), player, true)], Dimension::Nether);
    let mut seen = Vec::new();
    let mut lowered_at = None;
    let mut lowered_ticks = 0;
    let mut hits = Vec::new();
    for tick in 0..900 {
        for ev in e.update(0.05, &world, &c) {
            if let EntityEvent::PlayerStab(MobSpearHit { damage: Some(damage), cause, .. }) = ev {
                assert_eq!(cause.kind, DamageType::Spear);
                assert_eq!(cause.text, "was speared by a piglin");
                hits.push((tick, damage));
            }
        }
        let m = &e.mobs[0];
        let s = m.nether.as_ref().unwrap().spear;
        if seen.last() != Some(&s.status) {
            seen.push(s.status);
        }
        if m.spear_use.is_some() {
            lowered_ticks += 1;
            lowered_at.get_or_insert(m.pos.distance(player));
        }
    }
    let at = lowered_at.expect("the spear was lowered");
    assert!(at <= PIGLIN_APPROACH + 0.5, "lowered within 10 blocks: {at}");
    let s = Some;
    let order = [s(SpearStatus::Approach), s(SpearStatus::Charging), s(SpearStatus::Retreat)];
    let starts = seen.windows(3).position(|w| w == order);
    assert!(starts.is_some(), "approach, charge, retreat: {seen:?}");
    let gold = spear::kinetic(Tier::Gold);
    assert_eq!(gold.damage_use_duration(), 289);
    assert!(lowered_ticks >= 289, "held lowered for the whole charge: {lowered_ticks}");
    assert!(!hits.is_empty(), "the charge stabs the player");
    // The piglin's base 5 plus `floor(relative speed × 0.7)`.
    assert!(hits.iter().all(|&(_, d)| d >= 5.0), "{hits:?}");
}

/// Java 26.4.1 KineticWeapon tests relative speed for damage but the
/// attacker's own speed for knockback. Running into a stationary spear
/// hurts both kinds of target without changing either one's motion.
#[test]
fn incoming_targets_take_spear_damage_without_a_hurt_push() {
    let world = Grid::flat(0);
    let at = DVec3::new(2.3, 0.0, 0.5);
    let mut e = Entities::new(4);
    let z = charging_zombie(&mut e, at + DVec3::Y * 1.6);
    e.mobs[z].vel = DVec3::ZERO;
    let by = Some(Owner::Mob(e.mobs[z].uid));
    let mut player = Target::new(PlayerId(1), at, true);
    let motion = DVec3::new(-4., 0., 2.);
    player.vel = motion;
    e.mobs.push(Mob::new(MobKind::Skeleton, at, 0.0));
    e.mobs[1].vel = motion;
    let mut events = Vec::new();
    e.mob_spear_stabs(&world, &ctx(vec![player], Dimension::Overworld), &mut events);
    e.resolve_mob_hits(&mut events);

    assert_eq!(e.mobs[1].health, 14.);
    assert_eq!(e.mobs[1].vel, motion);
    let [EntityEvent::PlayerStab(stab)] = events.as_slice() else {
        panic!("damage alone, without a facing shove: {events:?}");
    };
    assert_eq!((stab.damage, stab.cause.kind, stab.cause.by), (Some(6.), DamageType::Spear, by));
    assert_eq!(stab.cause.text, "was speared by a zombie");
    assert_eq!(e.mobs[1].last_cause, Some(stab.cause));
    assert_eq!(stab.hit(), crate::knockback::Hit::default());
    assert_eq!(stab.pushes, [None, None]);
    assert!(stab.toward.x < 0. && stab.toward.z == 0., "shields still need the source direction");
}

#[test]
fn only_the_vetoed_player_can_be_stabbed_again_next_tick() {
    use crate::entity::equipment::Slot;
    use crate::mods::tests::{Folder, support::recorder};
    let f = Folder::new("spear-riders");
    f.code("recorder", &recorder(serde_json::json!({"events": ["before.entity.hurt"]}), ""));
    let mut e = Entities::new(4);
    e.mods = f.start();
    let at = DVec3::new(2.3, 0., 0.5);
    let z = charging_zombie(&mut e, at + DVec3::Y * 1.6);
    let mut spear = iron_spear();
    spear.enchants = spear.enchants.with(Enchantment::FireAspect, 1).with(Enchantment::Knockback, 1);
    e.mobs[z].set_worn(Slot::MainHand, Some(spear));
    let mut rider = Target::new(PlayerId(1), at, true);
    rider.passenger = true;
    let c = ctx(vec![rider, Target::new(PlayerId(2), at, true)], Dimension::Overworld);
    let world = Grid::flat(0);
    let mut events = Vec::new();
    e.mob_spear_stabs(&world, &c, &mut events);
    let [EntityEvent::PlayerStab(a), EntityEvent::PlayerStab(b)] = events.as_slice() else { panic!("{events:?}") };
    assert_eq!((a.player, a.fire, a.dismount, a.damage), (PlayerId(1), 4., true, Some(6.)));
    assert!(a.pushes.iter().all(Option::is_some));
    e.finish_player_stab(*a, None);
    assert_eq!((e.mobs[z].vel.x, e.mobs[z].attack_anim), (4., 0.));
    e.finish_player_stab(*b, Some(false)); // Ordinary block, both pushes.
    assert!((e.mobs[z].vel.x - 4. * 0.6 * 0.6).abs() < 1e-6);
    e.mobs[z].vel.x = 4.;
    events.clear();
    e.mob_spear_stabs(&world, &c, &mut events);
    assert!(matches!(events.as_slice(), [EntityEvent::PlayerStab(MobSpearHit { player: PlayerId(1), .. })]));
}

/// The zombie looks sideways at the victim while its body charges along
/// +X. Only the two calls in LivingEntity.stabAttack may halve the motion.
#[test]
fn a_mob_spears_along_its_body_yaw_once_per_facing_push() {
    use crate::entity::equipment::Slot;
    use crate::session::PlayerSession;
    let world = Grid::flat(0);
    let at = DVec3::new(2.3, 0., 1.1);
    for (level, expected) in [(0, DVec3::new(8., 7., 2.)), (1, DVec3::new(14., 8., 1.))] {
        let mut e = Entities::new(4);
        let z = charging_zombie(&mut e, at + DVec3::Y * 1.6);
        let mut spear = iron_spear();
        spear.enchants.set(Enchantment::Knockback, level);
        e.mobs[z].equipment.set(Slot::MainHand, Some(spear));
        e.mobs.push(Mob::new(MobKind::Skeleton, at, 0.0));
        e.mobs[1].on_ground = true;
        e.mobs[1].vel = DVec3::new(0., -2., 4.);
        let mut player = Target::new(PlayerId(1), at, true);
        player.vel = e.mobs[1].vel;
        let mut session = PlayerSession::new(player.id, at);
        session.player.vel = player.vel;
        session.player.on_ground = true;
        let mut events = Vec::new();
        e.mob_spear_stabs(&world, &ctx(vec![player], Dimension::Overworld), &mut events);
        // The player and skeleton both slow the zombie before it moves.
        // The later damage pass cannot slow it a second time.
        let speed = 4. * 0.6_f64.powi(if level == 0 { 2 } else { 4 });
        assert!((e.mobs[z].vel.x - speed).abs() < 1e-6);
        assert_eq!(e.mobs[z].attack_anim, 0.35);
        e.resolve_mob_hits(&mut events);
        assert_eq!(e.mobs[1].health, 14.);
        assert!(e.mobs[1].vel.abs_diff_eq(expected, 1e-5), "level {level}: {:?}", e.mobs[1].vel);
        let [EntityEvent::PlayerStab(stab)] = events.as_slice() else {
            panic!("the two facing pushes are separate from damage: {events:?}");
        };
        assert_eq!(stab.cause.kind, DamageType::Spear);
        assert_eq!(stab.hit(), crate::knockback::Hit::default());
        session.shoved(stab.pushes, &mut || 0.5);
        assert!(session.player.vel.abs_diff_eq(expected, 1e-5));
        assert!((e.mobs[z].vel.x - speed).abs() < 1e-6);
    }
}

#[test]
fn hurt_cooldown_refuses_the_damage_but_not_the_spears_facing_push() {
    use crate::entity::equipment::Slot;

    let mut e = Entities::new(4);
    let at = DVec3::new(2.3, 0., 0.5);
    let z = charging_zombie(&mut e, at + DVec3::Y * 1.6);
    e.mobs.push(Mob::new(MobKind::Skeleton, at, 0.));
    e.ensure_mob_ids();
    let punch = EntityEvent::MobHit {
        target: e.mobs[1].uid,
        attacker: e.mobs[z].uid,
        damage: 6.,
        knockback: DVec3::ZERO,
        melee: true,
    };
    e.resolve_mob_hits(&mut vec![punch]);
    assert_eq!(e.mobs[1].last_striker.unwrap().damage, "mob_attack");
    assert!(e.mobs[1].vel.abs_diff_eq(DVec3::X * 8., 1e-5));

    let mut spear = iron_spear();
    spear.enchants.set(Enchantment::FireAspect, 1);
    e.mobs[z].equipment.set(Slot::MainHand, Some(spear));
    e.mobs[1].vel = DVec3::Z * 2.;
    e.mobs[1].set_worn(Slot::Head, Some(thorns_helmet()));
    let mut events = Vec::new();
    e.mob_spear_stabs(&Grid::flat(0), &ctx(vec![], Dimension::Overworld), &mut events);
    e.resolve_mob_hits(&mut events);
    assert_eq!(e.mobs[1].health, 14.);
    assert_eq!(e.mobs[1].last_striker.unwrap().damage, "mob_attack");
    assert!(e.mobs[1].vel.abs_diff_eq(DVec3::new(8., 0., 1.), 1e-5));
    assert!(!e.mobs[1].burning);
    assert_eq!(e.mobs[1].worn(Slot::Head).unwrap().damage, 0);
    assert!(e.mobs[z].vel.abs_diff_eq(DVec3::X * 2.4, 1e-6));
}

fn thorns_helmet() -> Stack {
    use crate::item::{ArmorMaterial, ArmorPiece, Item};
    let mut helmet = Stack::new(Item::armor(ArmorPiece::Helmet, ArmorMaterial::Iron), 1);
    helmet.enchants.set(Enchantment::Thorns, 7); // 15% per level, certain for this test.
    helmet
}

/// The spider is below the ray. Only its rider is a contact.
fn charging_at_rider(kind: MobKind) -> Entities {
    use crate::entity::equipment::Slot;

    let mut e = Entities::new(4);
    let at = DVec3::new(2.3, 1., 0.5);
    let z = charging_zombie(&mut e, at + DVec3::Y * 0.6);
    let mut spear = iron_spear();
    spear.enchants.set(Enchantment::Knockback, 1);
    spear.enchants.set(Enchantment::FireAspect, 1);
    e.mobs[z].equipment.set(Slot::MainHand, Some(spear));
    e.mobs.push(Mob::new(kind, at, 0.));
    e.mobs[1].set_worn(Slot::Head, Some(thorns_helmet()));
    e.mobs.push(Mob::new(MobKind::Spider, at - DVec3::Y, 0.));
    e.ensure_mob_ids();
    e.mobs[1].riding = Some(MOB_VEHICLE | e.mobs[2].uid);
    e
}

#[test]
fn a_mod_veto_spares_the_rider_and_allows_the_next_mob_stab() {
    use crate::entity::equipment::Slot;
    use crate::mods::tests::{Folder, heard, support::recorder};
    use crate::world::block::Block;

    for kind in [MobKind::Skeleton, MobKind::SulfurCube] {
        let f = Folder::new("mob-spear-veto");
        let listen = serde_json::json!({"events": ["before.entity.hurt", "entity.hurt", "entity.died"]});
        f.code("recorder", &recorder(listen, r#"{"cancel":true}"#));
        let mut e = charging_at_rider(kind);
        e.mods = f.start();
        let mount = e.mobs[1].riding;
        if kind == MobKind::SulfurCube {
            e.mobs[1].set_sulfur_size(2);
            assert!(e.sulfur_swallow(1, Stack::new(Block::DIRT, 1)));
            e.clear_pending_sounds();
            // SulfurCube.hurtServer accepts this before the regular hurt cooldown.
            e.mobs[1].damage_cooldown = 20;
            e.mobs[1].last_hurt = 10.;
        }
        let health = e.mobs[1].health;
        e.tell_mods(false);
        let mut events = Vec::new();
        let world = Grid::flat(0);
        let c = ctx(Vec::new(), Dimension::Overworld);
        e.mob_spear_stabs(&world, &c, &mut events);
        assert_eq!(e.mobs[0].vel, DVec3::X * 4.);
        assert_eq!(e.mobs[1].vel, DVec3::ZERO);
        e.resolve_mob_hits(&mut events);
        e.mods.deliver(None);
        let asked = heard(&e.mods, "recorder");
        assert_eq!(asked.len(), 1, "{kind:?}: {asked:?}");
        assert_eq!(asked[0]["event"], "before.entity.hurt");
        assert_eq!(asked[0]["cause"], "minecraft:spear");
        assert_eq!(asked[0]["attacker"], e.mobs[0].uuid.to_string());
        let victim = &e.mobs[1];
        assert_eq!((victim.health, victim.vel, victim.riding), (health, DVec3::ZERO, mount), "{kind:?}");
        assert!(!victim.burning && victim.last_striker.is_none() && victim.hit_cause.is_none());
        assert_eq!(victim.worn(Slot::Head).unwrap().damage, 0);
        assert!(events.is_empty() && e.pending_sounds.is_empty());
        assert_eq!((e.mobs[0].vel, e.mobs[0].attack_anim), (DVec3::X * 4., 0.));

        // A veto consumes no contact. Allow the very next attempt.
        e.mods.begin_tick();
        e.mods.set_applying(true);
        e.mob_spear_stabs(&world, &c, &mut events);
        e.resolve_mob_hits(&mut events);
        assert_eq!(e.mobs[1].riding, None);
        assert!(e.mobs[1].vel.x > 0.);
        assert_eq!(e.mobs[1].fire_left, 4.);
        assert_eq!(e.mobs[1].worn(Slot::Head).unwrap().damage, 2);
        assert_eq!(e.mobs[0].attack_anim, 0.35);
        if kind == MobKind::SulfurCube {
            assert_eq!(e.mobs[1].health, health);
        }
        assert_eq!(e.pending_sounds.len(), if kind == MobKind::SulfurCube { 2 } else { 0 });
    }
}

#[test]
fn a_withers_guard_rejects_the_stab_but_allows_both_pushes_and_dismount() {
    use crate::entity::equipment::Slot;

    let mut e = charging_at_rider(MobKind::Wither);
    let health = e.mobs[1].health;
    let mut events = Vec::new();
    e.mob_spear_stabs(&Grid::flat(0), &ctx(vec![], Dimension::Overworld), &mut events);
    e.resolve_mob_hits(&mut events);
    let victim = &e.mobs[1];
    assert_eq!((victim.health, victim.riding), (health, None));
    assert!(victim.vel.abs_diff_eq(DVec3::X * 14., 1e-5));
    assert!(!victim.burning && victim.last_striker.is_none());
    assert_eq!(victim.worn(Slot::Head).unwrap().damage, 0);
    assert!(e.mobs[0].vel.abs_diff_eq(DVec3::X * (4. * 0.6 * 0.6), 1e-6));
}

#[test]
fn vetoing_one_mob_does_not_cancel_a_shove_farther_along_the_same_spear() {
    use crate::mods::tests::{Folder, heard, support::recorder};

    let f = Folder::new("mob-spear-crowd");
    f.code("recorder", &recorder(serde_json::json!({"events": ["before.entity.hurt"]}), r#"{"cancel":true}"#));
    let mut e = charging_at_rider(MobKind::Skeleton);
    e.mods = f.start();
    let mut other = Mob::new(MobKind::Skeleton, e.mobs[1].pos + DVec3::X * 0.4, 0.);
    other.vel = e.mobs[0].vel; // No relative speed, so this contact only pushes.
    e.mobs.push(other);
    e.ensure_mob_ids();
    e.tell_mods(false);
    let mut events = Vec::new();
    e.mob_spear_stabs(&Grid::flat(0), &ctx(vec![], Dimension::Overworld), &mut events);
    // The shove-only contact does not need to wait for the listener.
    assert!(e.mobs[0].vel.abs_diff_eq(DVec3::X * (4. * 0.6 * 0.6), 1e-6));
    e.resolve_mob_hits(&mut events);
    assert_eq!(heard(&e.mods, "recorder").len(), 1);
    assert_eq!(e.mobs[1].vel, DVec3::ZERO);
    assert!(e.mobs[3].vel.abs_diff_eq(DVec3::X * 15., 1e-5));
    assert!(e.mobs[0].vel.abs_diff_eq(DVec3::X * (4. * 0.6 * 0.6), 1e-6));
    let charge = e.mobs[0].spear_use.as_ref().unwrap();
    assert_eq!(charge.stabbed, [(Stabbed::Mob(e.mobs[3].uid), 12)]);
}

#[test]
fn absorbed_mob_stabs_trigger_thorns_after_the_push_then_bane_and_fire() {
    use crate::entity::MobSound;
    use crate::entity::equipment::Slot;
    use crate::event_cues::Cue;
    use crate::mods::tests::{Folder, heard, support::recorder};
    use crate::simulation::effects::Effect;

    let f = Folder::new("mob-spear-absorbed");
    let listen = serde_json::json!({"events": ["before.entity.hurt", "entity.hurt"]});
    f.code("recorder", &recorder(listen, ""));
    let mut e = Entities::new(4);
    e.mods = f.start();
    let at = DVec3::new(2.3, 1., 0.5);
    let z = charging_zombie(&mut e, at + DVec3::Y * 0.6);
    let mut spear = iron_spear();
    spear.enchants.set(Enchantment::BaneOfArthropods, 1);
    spear.enchants.set(Enchantment::FireAspect, 2);
    e.mobs[z].equipment.set(Slot::MainHand, Some(spear));
    e.mobs[z].set_worn(Slot::Head, Some(thorns_helmet()));
    e.mobs.push(Mob::new(MobKind::Spider, at, 0.));
    e.mobs[1].set_worn(Slot::Head, Some(thorns_helmet()));
    e.mobs[1].persistent = true;
    e.mobs[1].effects.add(Effect::Absorption, 2, 80);
    e.ensure_mob_ids();
    e.tell_mods(false);
    let health = e.mobs[1].health;
    let mut events = Vec::new();
    e.mob_spear_stabs(&Grid::flat(0), &ctx(vec![], Dimension::Overworld), &mut events);
    e.resolve_mob_hits(&mut events);
    let victim = &e.mobs[1];
    assert_eq!(victim.health, health);
    assert!(victim.effects.absorption() < 12.);
    let slow = victim.effects.get(Effect::Slowness).unwrap();
    assert_eq!((slow.amplifier, slow.ticks, victim.fire_left), (3, 30, 8.));
    assert_eq!(victim.worn(Slot::Head).unwrap().damage, 2);
    let attacker = &e.mobs[z];
    assert_eq!(attacker.last_striker, Some(Striker::mob(victim.uid, "thorns")));
    assert_eq!(attacker.last_cause, Some(Cause::THORNS.by(Some(Owner::Mob(victim.uid)))));
    assert!(attacker.health < attacker.kind.max_health());
    assert_eq!(attacker.worn(Slot::Head).unwrap().damage, 0, "no recursive reflection");
    assert!(matches!(events.as_slice(), [EntityEvent::Sound { sound: MobSound::Event(Cue::ThornsHit), .. }]));
    // The spear slows the attacker first. Thorns halves that velocity and adds its own hurt push.
    assert!(attacker.vel.abs_diff_eq(DVec3::X * (4. * 0.6 / 2. - 8.), 1e-5));
    e.mods.deliver(None);
    let told = heard(&e.mods, "recorder");
    assert_eq!(told.len(), 4, "{told:?}");
    assert_eq!(told[0]["cause"], "minecraft:spear");
    assert_eq!(told[0]["amount"], 8.5);
    assert_eq!(told[1]["cause"], "minecraft:thorns");
    assert_eq!(told[1]["attacker"], victim.uuid.to_string());
    assert_eq!(told[2]["dealt"], 0.);
    let mut back = Entities::new(9);
    back.load_nether_mobs(&e.nether_mobs_to_string());
    let spider = back.mobs.iter().find(|m| m.kind == MobKind::Spider).unwrap();
    assert_eq!(spider.worn(Slot::Head).unwrap().damage, 2);
    assert_eq!(spider.effects.serialize(), victim.effects.serialize());
}

#[test]
fn fire_aspect_on_a_lethal_mob_stab_cooks_drops_even_in_water() {
    use crate::entity::equipment::Slot;
    use crate::item::Item;

    for (level, drop) in [(0, Item::RAW_PORKCHOP), (1, Item::COOKED_PORKCHOP)] {
        let mut e = Entities::new(4);
        let at = DVec3::new(2.3, 1., 0.5);
        let z = charging_zombie(&mut e, at + DVec3::Y * 0.6);
        let mut spear = iron_spear();
        spear.enchants.set(Enchantment::FireAspect, level);
        e.mobs[z].equipment.set(Slot::MainHand, Some(spear));
        let mut pig = Mob::new(MobKind::Pig, at, 0.);
        pig.health = 1.;
        pig.in_water = true;
        e.mobs.push(pig);
        let mut events = Vec::new();
        e.mob_spear_stabs(&Grid::flat(0), &ctx(vec![], Dimension::Overworld), &mut events);
        e.resolve_mob_hits(&mut events);
        assert!(!e.mobs[1].alive() && !e.mobs[1].burning);
        assert!(!e.items.is_empty() && e.items.iter().all(|d| d.stack.item == drop));
        assert!(e.orbs.is_empty());
    }
}

#[test]
fn only_retained_thorns_can_kill_the_mob_that_delivered_a_lethal_stab() {
    use crate::entity::equipment::Slot;

    for dropped in [false, true] {
        let mut e = charging_at_rider(MobKind::Skeleton);
        e.mobs[0].health = 0.5;
        e.mobs[0].equipment.set_guaranteed_drop(Slot::MainHand);
        e.mobs[1].health = 1.;
        if dropped {
            e.mobs[1].equipment.set_guaranteed_drop(Slot::Head);
        }
        let mut events = Vec::new();
        e.mob_spear_stabs(&Grid::flat(0), &ctx(vec![], Dimension::Overworld), &mut events);
        e.resolve_mob_hits(&mut events);
        assert!(!e.mobs[1].alive());
        assert_eq!(e.mobs[0].alive(), dropped);
        assert_eq!(e.items.iter().any(|d| d.stack == thorns_helmet()), dropped);
        if !dropped {
            let death = e.death_context(Some(0), MobKind::Zombie, e.mobs[0].pos, false, 0);
            assert_eq!(death.damage.kind, "minecraft:thorns");
            assert_eq!(death.direct.unwrap().handle, e.mobs[1].loot_view().handle);
            assert_eq!(e.items.iter().filter(|d| d.stack.item == iron_spear().item).count(), 1);
            assert!(e.orbs.is_empty(), "neither kill belongs to a player");
        }
    }
}

#[test]
fn a_stab_and_a_queued_arrow_keep_their_own_sources() {
    use crate::entity::loot_context::Direct;

    let mut e = Entities::new(4);
    let at = DVec3::new(2.3, 0., 0.5);
    let z = charging_zombie(&mut e, at + DVec3::Y * 1.6);
    e.mobs.push(Mob::new(MobKind::Skeleton, at, 0.));
    let mut events = Vec::new();
    e.mob_spear_stabs(&Grid::flat(0), &ctx(vec![], Dimension::Overworld), &mut events);
    // Projectiles record their own striker before the level resolves hits.
    let arrow = Striker { direct: Some(Direct::Projectile("arrow", None)), ..Striker::mob(42, "arrow") };
    e.mobs[1].striker = Some(arrow);
    e.resolve_mob_hits(&mut events);
    assert_eq!(e.mobs[1].last_striker, Some(Striker::mob(e.mobs[z].uid, "spear")));
    events.push(EntityEvent::MobHit {
        target: e.mobs[1].uid,
        attacker: 42,
        damage: 8.,
        knockback: DVec3::ZERO,
        melee: false,
    });
    e.resolve_mob_hits(&mut events);
    assert_eq!(e.mobs[1].health, 12.);
    assert_eq!(e.mobs[1].last_striker, Some(arrow));
}

/// LivingEntity.stabAttack passes postEnchantmentDamage to both calls
/// even if dealsDamage is false. A loaded cube scales its response by it.
#[test]
fn a_mob_shoves_a_loaded_sulfur_cube_with_the_enchanted_amount() {
    use crate::entity::equipment::Slot;
    use crate::world::block::Block;

    let at = DVec3::new(2.3, 1., 1.1);
    // The zombie's 3 base plus Sharpness I, plus 3 only at relative speed 4.
    for (speed, damage, deals_damage, listener) in
        [(4., 4_f32, false, false), (0., 7_f32, true, false), (0., 7_f32, true, true)]
    {
        use crate::mods::tests::{Folder, support::recorder};

        let mut e = Entities::new(4);
        let folder = listener.then(|| Folder::new("mob-spear-cube"));
        if let Some(f) = &folder {
            f.code("recorder", &recorder(serde_json::json!({"events": ["before.entity.hurt"]}), ""));
            e.mods = f.start();
        }
        let z = charging_zombie(&mut e, at + DVec3::Y * 0.6);
        let mut spear = iron_spear();
        spear.enchants.set(Enchantment::Sharpness, 1);
        spear.enchants.set(Enchantment::Knockback, 1);
        e.mobs[z].equipment.set(Slot::MainHand, Some(spear));
        e.spawn(MobKind::SulfurCube, at);
        assert!(e.sulfur_swallow(1, Stack::new(Block::DIRT, 1)));
        let (eye, body, origin) = (e.mobs[z].spear_eye(), e.mobs[z].spear_looks().1, e.mobs[z].pos);
        let cube = &mut e.mobs[1];
        let health = cube.health;
        cube.vel = DVec3::ZERO;
        cube.sulfur_knockback(eye, body, origin, 1., -1., 0.);
        let unit = cube.vel;
        assert!(unit.length() > 1.);
        cube.vel = DVec3::X * speed;
        // The first push uses full power, the effect uses 0.5 / 4.
        let expected = cube.vel + unit * (f64::from(damage.sqrt()) * 1.125);
        e.tell_mods(false);
        let mut events = Vec::new();
        e.mob_spear_stabs(&Grid::flat(0), &ctx(vec![], Dimension::Overworld), &mut events);
        let [EntityEvent::MobStab(stab)] = events.as_slice() else { panic!("{events:?}") };
        assert_eq!(stab.damage, deals_damage.then_some(damage));
        assert_eq!(stab.pending.is_some(), listener);
        let before_move = if listener { DVec3::ZERO } else { expected };
        assert!(e.mobs[1].vel.abs_diff_eq(before_move, 1e-4));
        // Resolution follows mob movement. The angle is the one at contact.
        e.mobs[1].pos += DVec3::new(0.2, -0.3, 0.5);
        e.resolve_mob_hits(&mut events);
        assert_eq!(e.mobs[1].health, health);
        assert!(e.mobs[1].vel.abs_diff_eq(expected, 1e-4), "{:?} vs {expected:?}", e.mobs[1].vel);
    }
}

#[test]
fn a_mob_spear_kill_names_the_weapon_source_to_mods_advancements_and_loot() {
    use crate::mods::tests::{Folder, heard, support::recorder};
    let f = Folder::new("mob-spear");
    let listen = serde_json::json!({"events": ["before.entity.hurt", "entity.hurt", "entity.died"]});
    f.code("recorder", &recorder(listen, ""));
    let mut e = Entities::new(4);
    e.mods = f.start();
    let at = DVec3::new(2.3, 0., 0.5);
    let z = charging_zombie(&mut e, at + DVec3::Y * 1.6);
    e.mobs.push(Mob::new(MobKind::Skeleton, at, 0.));
    e.mobs[1].health = 5.;
    // A player's earlier hit gives them credit without changing the source.
    e.mobs[1].credit(PlayerId(7));
    e.ensure_mob_ids();
    e.tell_mods(false);
    let mut events = Vec::new();
    e.mob_spear_stabs(&Grid::flat(0), &ctx(vec![], Dimension::Overworld), &mut events);
    e.resolve_mob_hits(&mut events);
    assert!(!e.mobs[1].alive());
    assert!(e.mobs[1].vel.abs_diff_eq(DVec3::X * 8., 1e-5));
    let (player, blow) = e.mobs[1].killed_by().unwrap();
    assert_eq!((player, blow.damage, blow.direct, blow.dealt), (PlayerId(7), "spear", "zombie", 6.));
    assert_eq!(blow.weapon, Some(iron_spear()));
    let death = e.death_context(Some(1), MobKind::Skeleton, at, false, 0);
    assert_eq!(death.damage.kind, "minecraft:spear");
    for who in [death.damage.source, death.damage.direct] {
        assert_eq!(who.unwrap().handle, e.mobs[z].loot_view().handle);
    }
    e.tell_mods(false);
    e.mods.deliver(None);
    let told = heard(&e.mods, "recorder");
    assert_eq!(told.len(), 3, "{told:?}");
    for (event, name) in told.iter().zip(["before.entity.hurt", "entity.hurt", "entity.died"]) {
        assert_eq!(event["event"], name);
        assert_eq!(event["cause"], "minecraft:spear");
        let key = if name == "entity.died" { "killer" } else { "attacker" };
        assert_eq!(event[key], e.mobs[z].uuid.to_string());
    }
}

/// A zombified piglin's golden spear is a `KineticWeapon`: once angry it
/// runs `SpearUseGoal` and lowers it.
#[test]
fn zombified_piglins_charge_with_golden_spears() {
    let world = Grid::flat(0);
    let mut e = Entities::new(4);
    e.mobs.push(Mob::new(MobKind::ZombifiedPiglin, DVec3::new(0.5, 0.0, 0.5), 0.0));
    e.mobs[0].persistent = true;
    e.mobs[0].held = Some(Weapon::GoldenSpear);
    e.mobs[0].anger(30.0);
    let c = ctx(vec![Target::new(PlayerId(1), DVec3::new(12.5, 0.0, 0.5), true)], Dimension::Nether);
    let lowered = (0..300).any(|_| {
        e.update(0.05, &world, &c);
        e.mobs[0].spear_use.is_some()
    });
    assert!(lowered, "the spear goal lowered the golden spear");
}

/// `KineticWeapon.damageEntities` for a mob: the ray stabs the mob in the
/// way (a skeleton, for the zombie's base 3 plus `floor(4 × 0.95)`), never the spear's own
/// mount, and the spear doesn't wear (`LivingEntity.stabAttack` never calls
/// `postHurtEnemy`).
#[test]
fn mob_spears_stab_mobs_in_the_way_but_not_their_mount() {
    let world = Grid::flat(0);
    let c = ctx(Vec::new(), Dimension::Overworld);
    let mut e = Entities::new(4);
    let victim_at = DVec3::new(2.3, 0.0, 0.5);
    let z = charging_zombie(&mut e, victim_at + DVec3::Y * 1.6);
    e.mobs.push(Mob::new(MobKind::Skeleton, victim_at, 0.0));
    e.mobs[1].persistent = true;
    e.ensure_mob_ids();
    let mut events = Vec::new();
    e.mob_spear_stabs(&world, &c, &mut events);
    let stab = events.iter().find_map(|ev| match ev {
        EntityEvent::MobStab(s) => Some(*s),
        _ => None,
    });
    let stab = stab.expect("the skeleton in the way is stabbed");
    assert_eq!((stab.target, stab.damage, stab.knockback), (e.mobs[1].uid, Some(6.0), true));
    e.resolve_mob_hits(&mut events);
    assert_eq!(e.mobs[1].health, 14.0);
    assert_eq!(e.mobs[z].main_hand().unwrap().damage, 0, "a mob's stab doesn't wear the spear");
    // Within the 10-tick contact cooldown nothing more lands.
    let mut events = Vec::new();
    e.mob_spear_stabs(&world, &c, &mut events);
    assert!(!events.iter().any(|ev| matches!(ev, EntityEvent::MobStab(_))));

    // A rider's own mount in front of it is never stabbed (`isPassengerOfSameVehicle`).
    let mut e = Entities::new(4);
    let z = charging_zombie(&mut e, victim_at + DVec3::Y * 1.6);
    e.mobs.push(Mob::new(MobKind::ZombieHorse, victim_at, 0.0));
    e.ensure_mob_ids();
    e.mobs[z].riding = Some(MOB_VEHICLE | e.mobs[1].uid);
    e.mobs[1].vel = DVec3::new(4.0, 0.0, 0.0);
    let mut events = Vec::new();
    e.mob_spear_stabs(&world, &c, &mut events);
    assert!(!events.iter().any(|ev| matches!(ev, EntityEvent::MobStab(_))), "{events:?}");
}

#[test]
fn a_nested_passenger_uses_the_boats_speed_and_skips_its_other_riders() {
    use crate::entity::minecart::CartKind;
    let world = Grid::flat(0);
    let at = DVec3::new(2.3, 0.0, 0.5);
    let mut player = Target::new(PlayerId(1), at, true);
    player.passenger = true;
    let c = ctx(vec![player], Dimension::Overworld);
    let mut e = Entities::new(4);
    let z = charging_zombie(&mut e, at + DVec3::Y * 1.6);
    let boat = e.spawn_cart(CartKind::Boat { wood: 0, chest: false }, DVec3::ZERO);
    e.minecarts[0].vel = DVec3::X * 0.3;
    e.minecarts[0].rider = Some(PlayerId(1));
    e.mobs.push(Mob::new(MobKind::ZombieHorse, DVec3::ZERO, 0.0));
    e.mobs.push(Mob::new(MobKind::Skeleton, at, 0.0));
    e.mobs.push(Mob::new(MobKind::Skeleton, at, 0.0));
    e.ensure_mob_ids();
    e.mobs[z].vel = DVec3::ZERO;
    e.mobs[z].riding = Some(MOB_VEHICLE | e.mobs[1].uid);
    e.mobs[1].riding = Some(boat);
    e.mobs[2].riding = Some(boat);
    let mut events = Vec::new();
    e.mob_spear_stabs(&world, &c, &mut events);
    // One outsider. Base 3 plus floor(6 * 0.95).
    assert!(
        matches!(events.as_slice(), [EntityEvent::MobStab(s)] if s.target == e.mobs[3].uid && s.damage == Some(8.)),
        "{events:?}"
    );
}

#[test]
fn a_mob_stab_passes_its_damage_to_a_mannequin_even_without_griefing() {
    use crate::entity::decor::{Decor, Kind};
    let world = Grid::flat(0);
    let c = ctx(Vec::new(), Dimension::Overworld);
    for griefing in [true, false] {
        let mut e = Entities::new(4);
        e.villager_griefing = griefing;
        let mut d = Decor::new(Kind::Mannequin, glam::IVec3::new(2, 0, 0), glam::IVec3::Y);
        d.map_data.flags.set(crate::entity::flags::Flag::Invulnerable, true);
        charging_zombie(&mut e, d.pos + DVec3::Y * 1.6);
        e.decor.push(d);
        e.mob_spear_stabs(&world, &c, &mut Vec::new());
        assert_eq!(e.decor[0].health, 20.);
        e.decor[0].map_data.flags.set(crate::entity::flags::Flag::Invulnerable, false);
        e.mob_spear_stabs(&world, &c, &mut Vec::new());
        assert_eq!(e.decor[0].health, 14., "base 3 plus the charge's 3");
    }
}

/// A contact whose relative speed is too low to hurt but whose attacker is
/// fast enough to knock back and dismount: no damage, the 0.4 push along
/// the mob's facing, and the target off its vehicle.
#[test]
fn knockback_only_and_dismount_contacts_apply() {
    let world = Grid::flat(0);
    let mut e = Entities::new(4);
    let at = DVec3::new(2.3, 0.0, 0.5);
    let mut rider = Target::new(PlayerId(1), at, true);
    rider.passenger = true;
    rider.vel = DVec3::new(4.0, 0.0, 0.0);
    let c = ctx(vec![rider], Dimension::Overworld);
    charging_zombie(&mut e, at + DVec3::Y * 1.6);
    let mut events = Vec::new();
    e.mob_spear_stabs(&world, &c, &mut events);
    assert!(matches!(
        events.as_slice(),
        [EntityEvent::PlayerStab(MobSpearHit {
            player: PlayerId(1),
            damage: None,
            dismount: true,
            pushes: [Some(_), None],
            ..
        })]
    ));

    // A skeleton on a spider moving with the charge.
    let c = ctx(Vec::new(), Dimension::Overworld);
    let mut e = Entities::new(4);
    charging_zombie(&mut e, at + DVec3::Y * 1.6);
    e.mobs.push(Mob::new(MobKind::Spider, at, 0.0));
    e.mobs.push(Mob::new(MobKind::Skeleton, at + DVec3::Y * 0.6, 0.0));
    e.ensure_mob_ids();
    e.mobs[1].vel = DVec3::new(4.0, 0.0, 0.0);
    e.mobs[2].riding = Some(MOB_VEHICLE | e.mobs[1].uid);
    let mut events = Vec::new();
    e.mob_spear_stabs(&world, &c, &mut events);
    let stab = events.iter().find_map(|ev| match ev {
        EntityEvent::MobStab(s) => Some(*s),
        _ => None,
    });
    let stab = stab.expect("the skeleton is struck");
    assert_eq!((stab.target, stab.damage, stab.knockback, stab.dismount), (e.mobs[2].uid, None, true, true));
    let health = e.mobs[2].health;
    e.resolve_mob_hits(&mut events);
    assert_eq!(e.mobs[2].riding, None, "unseated");
    assert_eq!(e.mobs[2].health, health, "unhurt");
    assert!(e.mobs[2].vel.x > 1.0, "pushed along the zombie's facing: {:?}", e.mobs[2].vel);
    assert!(e.mobs[0].vel.x < 4.0 * 0.61, "the attacker slows (`causeExtraKnockback`)");
}

/// `LookControl.tick`: the head turns toward the wanted point by the
/// requested yaw limit while the request lasts (two ticks), then back
/// toward the body by 10°; the pitch restarts level each tick and turns by
/// at most its limit; the stab follows the head.
#[test]
fn the_spear_look_turns_by_javas_limits() {
    let mut m = Mob::new(MobKind::Zombie, DVec3::new(0.5, 0.0, 0.5), 0.0);
    assert_eq!(m.yrot(), -90.0, "facing +X");
    // Aiming (the look stays Java's while a spear is lowered).
    m.spear_use = Some(SpearCharge::default());
    let behind_above = DVec3::new(-10.5, 30.0, 0.5);
    m.set_look_at(behind_above, SPEAR_GOAL_TURN, SPEAR_GOAL_TURN);
    m.look_tick();
    assert!((m.look.head - -120.0).abs() < 1e-3, "{}", m.look.head);
    assert!((m.look.pitch - -30.0).abs() < 1e-3, "pitch held to 30°: {}", m.look.pitch);
    m.look_tick();
    assert!((m.look.head - -150.0).abs() < 1e-3, "{}", m.look.head);
    m.look_tick();
    assert!((m.look.head - -140.0).abs() < 1e-3, "back toward the body: {}", m.look.head);
    assert_eq!(m.look.pitch, 0.0, "level once the request ends");
    // The piglin's `LookAtTargetSink` asks for 10° a tick and 40° of pitch.
    let mut p = Mob::new(MobKind::Piglin, DVec3::new(0.5, 0.0, 0.5), 0.0);
    p.set_look_at(behind_above, HEAD_ROT_SPEED, MAX_HEAD_X_ROT);
    p.look_tick();
    assert!((p.look.head - -100.0).abs() < 1e-3, "{}", p.look.head);
    assert!((p.look.pitch - -40.0).abs() < 1e-3, "{}", p.look.pitch);
    // `calculateViewVector`: yaw -90 faces +X, 0 faces +Z, pitch -90 up.
    assert!(view_vector(0.0, -90.0).abs_diff_eq(DVec3::X, 1e-6));
    assert!(view_vector(0.0, 0.0).abs_diff_eq(DVec3::Z, 1e-6));
    assert!(view_vector(-90.0, 0.0).abs_diff_eq(DVec3::Y, 1e-6));
}

/// A stab follows the head: a zombie whose head hasn't turned to a player
/// beside it doesn't stab them.
#[test]
fn the_stab_follows_the_head_not_the_target() {
    let world = Grid::flat(0);
    let mut e = Entities::new(4);
    // Looking ahead (+X) while the player stands to the side (+Z).
    charging_zombie(&mut e, DVec3::new(10.5, 1.6, 0.5));
    let side = Target::new(PlayerId(1), DVec3::new(0.5, 0.0, 2.3), true);
    let c = ctx(vec![side], Dimension::Overworld);
    let mut events = Vec::new();
    e.mob_spear_stabs(&world, &c, &mut events);
    assert!(events.is_empty(), "{events:?}");
}

/// v1.0 gap Track 2c: `PiercingWeapon.canHitEntity` takes every pickable
/// entity: a minecart in the way takes ten times the stab's 6 (past 40 it
/// breaks into its item), an End crystal is set off, and the mob's own
/// cart is never stabbed (`isPassengerOfSameVehicle`).
#[test]
fn mob_spears_stab_carts_and_crystals_but_not_their_own_cart() {
    use crate::entity::minecart::CartKind;
    let world = Grid::flat(0);
    let c = ctx(Vec::new(), Dimension::Overworld);
    let at = DVec3::new(2.3, 0.0, 0.5);
    let mut e = Entities::new(4);
    charging_zombie(&mut e, at + DVec3::Y * 0.4);
    e.spawn_cart(CartKind::Rideable, at);
    let mut events = Vec::new();
    e.mob_spear_stabs(&world, &c, &mut events);
    assert!(e.minecarts.is_empty(), "60 damage breaks the cart");
    assert!(e.items.iter().any(|i| i.stack.item == crate::item::Item::MINECART));

    let mut e = Entities::new(4);
    charging_zombie(&mut e, at + DVec3::Y * 1.0);
    e.crystals.spawn(at, None, false, false);
    let mut events = Vec::new();
    e.mob_spear_stabs(&world, &c, &mut events);
    assert!(e.crystals.hits_pending(), "the crystal is set off");

    // Riding a cart, its own cart ahead isn't stabbed.
    let mut e = Entities::new(4);
    let z = charging_zombie(&mut e, at + DVec3::Y * 0.4);
    let id = e.spawn_cart(CartKind::Rideable, at);
    e.mobs[z].riding = Some(id);
    let mut events = Vec::new();
    e.mob_spear_stabs(&world, &c, &mut events);
    assert_eq!(e.minecarts.len(), 1);
    assert!(e.items.is_empty());
}

/// v1.0 gap Track 2c: `getManyEntityHitResult`'s margin. A ray passing
/// 0.1 beside a box (inside its 0.125 margin) hits it when nothing stands
/// between the margin and the box's centre, and misses when a block does;
/// a ray starting inside the margin but outside the box misses.
#[test]
fn the_margin_hit_checks_blocks_toward_the_box() {
    use crate::weapons::spear::stab_hits;
    let mut world = Grid::flat(-10);
    let (min, max) = (DVec3::new(3.0, 0.0, 0.0), DVec3::new(4.0, 1.0, 1.0));
    // Along +X at z = -0.1, just outside the box's z = 0 face.
    let (from, span) = (DVec3::new(0.5, 0.5, -0.1), DVec3::new(5.0, 0.0, 0.0));
    assert!(stab_hits(&world, from, span, min, max, 0.125));
    assert!(!stab_hits(&world, from, span, min, max, 0.0), "no margin, no hit");
    // Farther than the margin beside it: a miss.
    assert!(!stab_hits(&world, DVec3::new(0.5, 0.5, -0.2), span, min, max, 0.125));
    // A block in the corner between the margin crossing (2.875, 0.5, -0.1)
    // and the box's centre stops the clip short of the box: a miss, though
    // the ray itself passes clear of it.
    world.set(glam::IVec3::new(2, 0, 0), crate::world::block::Block::STONE);
    assert!(!stab_hits(&world, from, span, min, max, 0.125), "a block toward the centre");
    // Starting within the margin (but outside the box): `AABB.clip` finds no entry.
    assert!(!stab_hits(&Grid::flat(-10), DVec3::new(2.95, 0.5, 0.5), DVec3::new(-1.0, 0.0, 0.0), min, max, 0.125));
}

/// v1.0 gap Track 2d: a mob's spear reaches the dragon's parts
/// (`EnderDragonPart` is pickable). The stab lands and is remembered for
/// the contact cooldown, but takes no health: `EnderDragon.hurt` hurts only
/// for players and explosions.
#[test]
fn a_mob_spear_remembers_the_moving_parent_dragon_without_taking_health() {
    use crate::entity::dragon::{Hit, Part};
    let world = Grid::flat(-64);
    let c = ctx(Vec::new(), Dimension::Overworld);
    let mut e = Entities::new(4);
    let pos = DVec3::new(0.5, 20.0, 0.5);
    let id = e.wild_dragons.spawn(pos, 0.0);
    e.wild_dragons.dragons[0].dragon.previous_pos = pos + DVec3::X * 0.3;
    let (_, min, max) = e.wild_dragons.dragons[0].dragon.parts()[0];
    let centre = (min + max) * 0.5;
    let mut m = Mob::new(MobKind::Zombie, centre - DVec3::new(2.0, 1.74, 0.0), 0.0);
    m.persistent = true;
    m.equipment.set(crate::entity::equipment::Slot::MainHand, Some(iron_spear()));
    // Only the approaching dragon contributes to the relative speed.
    m.vel = DVec3::ZERO;
    m.spear_use = Some(SpearCharge { used: 12, stabbed: Vec::new() });
    m.set_look_at(centre, SPEAR_GOAL_TURN, SPEAR_GOAL_TURN);
    m.look_tick();
    e.mobs.push(m);
    e.ensure_mob_ids();
    let health = e.wild_dragons.dragons[0].dragon.health;
    let mut events = Vec::new();
    e.mob_spear_stabs(&world, &c, &mut events);
    let charge = e.mobs[0].spear_use.as_ref().unwrap();
    assert_eq!(charge.stabbed, [(Stabbed::Dragon(Hit::Wild(id, Part::Body)), 12)]);
    assert!(e.mobs[0].attack_anim > 0.0);
    assert_eq!(e.wild_dragons.dragons[0].dragon.health, health, "a mob's stab takes no health");
}
