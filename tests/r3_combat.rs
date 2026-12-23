//! v1.0 second gap round R3 (combat): Java 26.3's attack sounds, sweeps from
//! any struck entity, the push on vehicles, shields against axe-wielding mobs
//! and hoglins, the equip sounds of `LivingEntity.onEquipItem`, armor wear
//! exceptions and the saved state of PLY-05a/b
//! (`docs/verification/2026-11-29-v1.0-r2-r3-combat.md`).
use glam::{DVec3, IVec3};
use std::sync::Arc;
use voxelcraft::{
    combat_cues::Cue,
    entity::{Entities, MobKind, PlayerId, minecart::CartKind},
    inventory::{Inventory, Stack},
    item::{ArmorMaterial, ArmorPiece, Item, Tier, ToolKind},
    knockback::{self, Hit, Push, Throw},
    session::{
        PlayerSession,
        combat::{Outcome, Target},
    },
    simulation::damage::{Cause, DamageType},
    world::{World, block::Block, chunk::ChunkData, terrain::Generator},
};

fn scene() -> (World, PlayerSession, Entities) {
    let mut w = World::new_remote(Arc::new(Generator::new(7)), 2);
    w.receive_chunk(IVec3::new(0, 4, 0), Arc::new(ChunkData::Uniform(Block::AIR)));
    for x in 0..16 {
        for z in 0..16 {
            w.set_block(IVec3::new(x, 144, z), Block::STONE);
        }
    }
    let mut s = PlayerSession::new(PlayerId(3), DVec3::new(4.5, 145., 4.5));
    s.player.on_ground = true;
    s.player.yaw = 0.0;
    s.player.pitch = 0.0;
    s.inventory.slots[0] = Some(Stack::new(Item::tool(ToolKind::Sword, Tier::Diamond), 1));
    (w, s, Entities::new(7))
}

fn charge(s: &mut PlayerSession, ticks: u32) {
    for _ in 0..ticks {
        s.tick_attack_strength(0);
    }
}

fn spawn(e: &mut Entities, kind: MobKind, x: f64, z: f64) -> usize {
    e.spawn(kind, DVec3::new(x, 145.0, z));
    let i = e.mobs.len() - 1;
    e.mobs[i].attrs.knockback_bonus = 0.0;
    e.mobs[i].on_ground = true;
    e.mobs[i].vel = DVec3::ZERO;
    // The game gives each mob its uid on the next update; these tests name
    // attackers before one runs.
    e.mobs[i].uid = 100 + i as u32;
    i
}

fn aim_at(s: &mut PlayerSession, at: DVec3) {
    let to = at - s.player.eye();
    s.player.pitch = to.y.atan2(to.x.hypot(to.z)) as f32;
}

fn sounds(e: &Entities) -> Vec<Cue> {
    e.queued_combat_sounds().into_iter().map(|(c, _)| c).collect()
}

// --- PLY-05a: `Player.attack`'s sounds --------------------------------------------------

/// Every attack plays Java's own sounds at the attacker's feet, through the
/// entity sounds every input path shares; a hit the hurt cooldown refuses
/// plays `nodamage`.
#[test]
fn attacks_play_javas_sounds_and_a_refused_hit_plays_nodamage() {
    let (w, mut s, mut e) = scene();
    let zombie = spawn(&mut e, MobKind::Zombie, 6.5, 4.5);
    aim_at(&mut s, e.mobs[zombie].pos + DVec3::Y);
    // A sword without room to sweep: an axe-free strong hit.
    s.inventory.slots[0] = Some(Stack::new(Item::tool(ToolKind::Axe, Tier::Iron), 1));
    charge(&mut s, 40);
    let out = s.attack(0, &w, &mut e, false).unwrap();
    assert!(matches!(out, Outcome::Hit { target: Target::Mob(_), hurt: true, strong: true, .. }), "{out:?}");
    assert_eq!(sounds(&e), vec![Cue::AttackStrong]);
    assert_eq!(e.queued_combat_sounds()[0].1, s.player.pos, "at the attacker's feet");
    e.clear_pending_sounds();
    // At once again, weakly: inside the zombie's hurt cooldown and no harder.
    let out = s.attack(0, &w, &mut e, false).unwrap();
    assert!(matches!(out, Outcome::Hit { hurt: false, strong: false, .. }), "{out:?}");
    assert_eq!(sounds(&e), vec![Cue::AttackNoDamage]);
    e.clear_pending_sounds();
    // Sprinting and strong on a fresh zombie: knockback first.
    let (w, mut s, mut e) = scene();
    let zombie = spawn(&mut e, MobKind::Zombie, 6.5, 4.5);
    aim_at(&mut s, e.mobs[zombie].pos + DVec3::Y);
    s.inventory.slots[0] = Some(Stack::new(Item::tool(ToolKind::Axe, Tier::Iron), 1));
    charge(&mut s, 40);
    s.player.sprinting = true;
    s.attack(0, &w, &mut e, true).unwrap();
    assert_eq!(sounds(&e), vec![Cue::AttackKnockback, Cue::AttackStrong]);
}

#[test]
fn a_weak_hit_plays_weak_and_a_sweep_plays_sweep() {
    let (w, mut s, mut e) = scene();
    let zombie = spawn(&mut e, MobKind::Zombie, 6.5, 4.5);
    aim_at(&mut s, e.mobs[zombie].pos + DVec3::Y);
    charge(&mut s, 2);
    s.attack(0, &w, &mut e, false).unwrap();
    assert_eq!(sounds(&e), vec![Cue::AttackWeak]);
    let (w, mut s, mut e) = scene();
    let zombie = spawn(&mut e, MobKind::Zombie, 6.5, 4.5);
    aim_at(&mut s, e.mobs[zombie].pos + DVec3::Y);
    charge(&mut s, 40);
    let out = s.attack(0, &w, &mut e, false).unwrap();
    assert!(matches!(out, Outcome::Hit { sweep: true, .. }), "{out:?}");
    assert_eq!(sounds(&e), vec![Cue::AttackSweep]);
}

// --- PLY-05a: sweeps from any struck entity ---------------------------------------------

/// `doSweepAttack` runs after a sword hit on any entity the hit hurt: a
/// minecart sweeps the mobs beside it, and the sweep leaves Java's
/// `sweep_attack` particle.
#[test]
fn a_sword_hit_on_a_minecart_sweeps_the_mobs_beside_it() {
    let (w, mut s, mut e) = scene();
    e.spawn_cart(CartKind::Rideable, DVec3::new(6.5, 145.0, 4.5));
    let beside = spawn(&mut e, MobKind::Zombie, 6.5, 5.6);
    aim_at(&mut s, DVec3::new(6.5, 145.3, 4.5));
    charge(&mut s, 40);
    let out = s.attack(0, &w, &mut e, false).unwrap();
    assert!(matches!(out, Outcome::Hit { target: Target::Cart, sweep: true, hurt: true, .. }), "{out:?}");
    assert!(e.mobs[beside].health < MobKind::Zombie.max_health(), "the zombie beside the cart is swept");
    assert!(sounds(&e).contains(&Cue::AttackSweep));
}

/// `causeExtraKnockback` pushes a vehicle it didn't break by
/// `(-sin(yaw) * k, 0.1, cos(yaw) * k)` (`Entity.push`).
#[test]
fn extra_knockback_pushes_a_struck_minecart() {
    let (w, mut s, mut e) = scene();
    let id = e.spawn_cart(CartKind::Rideable, DVec3::new(6.5, 145.0, 4.5));
    let mut sword = Stack::new(Item::tool(ToolKind::Sword, Tier::Wood), 1);
    sword.enchants = sword.enchants.with(voxelcraft::enchant::Enchantment::Knockback, 2);
    s.inventory.slots[0] = Some(sword);
    aim_at(&mut s, DVec3::new(6.5, 145.3, 4.5));
    charge(&mut s, 2);
    let before = e.minecarts.iter().find(|c| c.id == id).unwrap().vel;
    let out = s.attack(0, &w, &mut e, false).unwrap();
    assert!(matches!(out, Outcome::Hit { target: Target::Cart, sprint_cancelled: true, .. }), "{out:?}");
    let cart = e.minecarts.iter().find(|c| c.id == id).expect("a weak wooden hit leaves the cart");
    let (sin, minus_cos) = knockback::facing_vector(knockback::java_yaw_degrees(0.0));
    let k = 1.0; // Knockback II: level / 2.
    let pushed = cart.vel - before;
    assert!((pushed - DVec3::new(-sin * k, 0.1, -minus_cos * k)).length() < 1e-9, "{pushed:?}");
}

/// A swept armor stand wobbles, as a punch on one does.
#[test]
fn a_sweep_wobbles_an_armor_stand_beside_the_target() {
    let (w, mut s, mut e) = scene();
    let zombie = spawn(&mut e, MobKind::Zombie, 6.5, 4.5);
    assert_eq!(
        e.place_decor(&w, Item::ARMOR_STAND, IVec3::new(6, 144, 5), IVec3::Y, 0.0, &[]),
        Some(Some(voxelcraft::entity::decor::Effect::Placed(voxelcraft::entity::decor::Kind::Stand)))
    );
    aim_at(&mut s, e.mobs[zombie].pos + DVec3::Y);
    charge(&mut s, 40);
    let out = s.attack(0, &w, &mut e, false).unwrap();
    assert!(matches!(out, Outcome::Hit { sweep: true, .. }), "{out:?}");
    assert_eq!(e.decor.len(), 1);
    assert!(e.decor[0].wobble > 0, "the stand took the swept hit");
}

// --- PLY-05b: shields --------------------------------------------------------------------

fn raised_shield(s: &mut PlayerSession) {
    s.inventory.offhand = Some(Stack::new(Item::SHIELD, 1));
    s.inventory.slots[0] = None;
    assert!(s.start_blocking(0));
    for _ in 0..6 {
        s.tick_blocking(0, true);
    }
    assert!(s.blocking());
}

/// `LivingEntity.getSecondsToDisableBlocking`: a mob's main-hand axe
/// (`Weapon.disable_blocking_for_seconds` 5) disables the shield its melee
/// hit is stopped by; a sword, an arrow and a mob without an axe don't.
#[test]
fn axe_wielding_mobs_disable_shields() {
    let (_, mut s, mut e) = scene();
    let vindicator = spawn(&mut e, MobKind::Vindicator, 6.5, 4.5);
    e.mobs[vindicator]
        .equipment
        .set(voxelcraft::entity::equipment::Slot::MainHand, Some(Stack::new(Item::tool(ToolKind::Axe, Tier::Iron), 1)));
    let zombie = spawn(&mut e, MobKind::Zombie, 6.5, 5.5);
    let by = |i: usize| Cause::mob("was slain by").by(Some(voxelcraft::entity::trident::Owner::Mob(e.mobs[i].uid)));
    assert_eq!(e.hit_disables_shield(by(vindicator)), 5.0);
    assert_eq!(e.hit_disables_shield(by(zombie)), 0.0);
    assert_eq!(e.hit_disables_shield(Cause::mob("was slain by")), 0.0, "no attacker named");
    raised_shield(&mut s);
    let hit = s.shield_intercept_by(0, 5.0, DVec3::X, e.hit_disables_shield(by(vindicator)));
    assert!(hit.blocked && hit.disabled, "{hit:?}");
    assert!(!s.shield_raised());
    assert_eq!(s.shield_cooldown(), voxelcraft::session::hands::DISABLE_TICKS);
    s.shield_sounds(hit, &mut e);
    assert_eq!(sounds(&e), vec![Cue::ShieldBreak, Cue::ShieldBlock], "disabled, then blocked");
}

/// A piglin brute's golden axe is its own weapon, apart from its equipment.
#[test]
fn a_piglin_brutes_axe_disables_shields_too() {
    let (_, _, mut e) = scene();
    let brute = spawn(&mut e, MobKind::PiglinBrute, 6.5, 4.5);
    assert_eq!(e.mobs[brute].disables_blocking(), 5.0, "{:?}", e.mobs[brute].weapon_item());
}

/// `DamageReduction.resolve` blocks up to and including 90 degrees off the view.
#[test]
fn a_shield_blocks_a_hit_from_exactly_its_side() {
    let (_, mut s, _) = scene();
    raised_shield(&mut s);
    let side = DVec3::new(0.0, 0.0, 1.0);
    assert!(s.shield_intercept(0, 1.0, side).blocked);
    assert!(!s.shield_intercept(0, 1.0, DVec3::new(-0.01, 0.0, 1.0)).blocked);
}

/// v1.12 Track 7: `LivingEntity.applyItemBlocking` (26.4) lets a raised
/// shield stop a snowball's hit of 0 (a weapon in
/// `#knocks_back_players_even_with_zero_damage`) from in front: no push or
/// flash, the shield's block sound, and none of a blocked hit's wear,
/// statistic or use count. The hurt cooldown it restarts refuses the next
/// one; from behind, it lands and pushes as before.
#[test]
fn a_shield_stops_a_snowball_from_in_front() {
    use voxelcraft::session::{
        combat::ZeroHit,
        hands::ShieldHit,
        stats::{Custom, Type, registry},
    };
    let (_, mut s, mut e) = scene();
    raised_shield(&mut s);
    // Thrown from +X (the view) toward -X.
    let snowball = Cause::PLAYER_THROWN;
    let pushes = [Some(Push::projectile(DVec3::new(-1.5, 0.0, 0.0))), None];
    let mut jitter = || 0.5;
    let vel = s.player.vel;
    assert_eq!(s.zero_hit(snowball, pushes, &mut jitter), ZeroHit::Blocked);
    assert_eq!(s.player.vel, vel, "no push");
    assert_eq!(s.vitals.since_damage(), 1e3, "no hurt flash");
    assert_eq!(s.inventory.offhand.as_ref().map(|st| st.damage), Some(0), "no wear");
    assert_eq!(s.stats.get(Custom::DamageBlockedByShield), 0);
    assert_eq!(s.stats.counted(Type::Used, registry().item(Item::SHIELD).unwrap()), 0);
    assert!(s.blocking());
    s.shield_sounds(ShieldHit { blocked: true, ..ShieldHit::default() }, &mut e);
    assert_eq!(sounds(&e), vec![Cue::ShieldBlock]);
    assert_eq!(s.zero_hit(snowball, pushes, &mut jitter), ZeroHit::Refused, "inside the hurt cooldown");
    let (_, mut back, _) = scene();
    raised_shield(&mut back);
    let behind = [Some(Push::projectile(DVec3::new(1.5, 0.0, 0.0))), None];
    assert_eq!(back.zero_hit(snowball, behind, &mut jitter), ZeroHit::Landed);
    assert!(back.player.vel.x > 0.0, "pushed on along the snowball's flight: {:?}", back.player.vel);
    assert_eq!(back.vitals.since_damage(), 0.0, "the hurt flash");
    let (_, mut lowered, _) = scene();
    lowered.inventory.offhand = Some(Stack::new(Item::SHIELD, 1));
    assert_eq!(lowered.zero_hit(snowball, pushes, &mut jitter), ZeroHit::Landed, "a shield not raised");
}

/// A hoglin's or zoglin's `blockedByItem` tosses a player whose shield
/// stopped it (`HoglinBase.throwTarget`); a baby, or any other attacker,
/// pushes nothing on a full block.
#[test]
fn hoglins_toss_a_blocking_player_and_others_push_nothing() {
    let (_, mut s, mut e) = scene();
    let hoglin = spawn(&mut e, MobKind::Hoglin, 6.5, 4.5);
    let baby = spawn(&mut e, MobKind::Hoglin, 6.5, 6.5);
    e.mobs[baby].baby = true;
    let zombie = spawn(&mut e, MobKind::Zombie, 6.5, 5.5);
    let by = |i: usize| Cause::mob("was slain by").by(Some(voxelcraft::entity::trident::Owner::Mob(e.mobs[i].uid)));
    assert!(e.blocked_attacker_tosses(by(hoglin)));
    assert!(!e.blocked_attacker_tosses(by(baby)));
    assert!(!e.blocked_attacker_tosses(by(zombie)));
    let toss = Throw { strength: 1.0, dx: -2.0, dz: 0.0, turn: 3.0, reach: 0.5, lift: 0.5 };
    let hit = Hit {
        pushes: [Some(Push::hurt(DVec3::new(6.5, 145.0, 4.5), s.player.pos)), None],
        punch: None,
        throw: Some(toss),
    };
    s.player.vel = DVec3::ZERO;
    s.thrown_while_blocking(&hit, &mut || 0.5);
    let expected = toss.push(0.0).unwrap() * knockback::TICK_RATE;
    assert!((s.player.vel - expected).length() < 1e-9, "only the toss: {:?}", s.player.vel);
}

/// `IronGolem.doHurtTarget`: `hurtServer`'s push, then `0.4F * max(0, 1 -
/// knockback_resistance)` blocks a tick upward.
#[test]
fn an_iron_golems_lift_is_javas_scaled_by_resistance() {
    let lift = Throw { strength: 1.0, dx: 0.0, dz: 0.0, turn: 0.0, reach: 0.0, lift: 0.8 };
    for resistance in [0.0, 0.1, 0.4, 1.0] {
        let expected = f64::from(0.4f32) * (1.0f64 - resistance).max(0.0);
        let got = lift.push(resistance).map_or(0.0, |p| p.y);
        assert!((got - expected).abs() < 1e-12, "{resistance}: {got} vs {expected}");
        assert_eq!(lift.push(resistance).map_or(0.0, |p| p.x.abs() + p.z.abs()), 0.0);
    }
}

// --- PLY-05b: equip sounds ---------------------------------------------------------------

/// Every armor material's `Equippable.equipSound`, and the generic sound of
/// the other equippable items.
#[test]
fn equip_sounds_follow_the_armor_materials() {
    let cases = [
        (Item::armor(ArmorPiece::Helmet, ArmorMaterial::Leather), Some(Cue::EquipLeather)),
        (Item::armor(ArmorPiece::Chestplate, ArmorMaterial::Iron), Some(Cue::EquipIron)),
        (Item::armor(ArmorPiece::Leggings, ArmorMaterial::Gold), Some(Cue::EquipGold)),
        (Item::armor(ArmorPiece::Boots, ArmorMaterial::Diamond), Some(Cue::EquipDiamond)),
        (Item::armor(ArmorPiece::Boots, ArmorMaterial::Netherite), Some(Cue::EquipNetherite)),
        (Item::armor(ArmorPiece::Boots, ArmorMaterial::Copper), Some(Cue::EquipCopper)),
        (voxelcraft::equipment::chainmail(ArmorPiece::Chestplate), Some(Cue::EquipChain)),
        (Item::TURTLE_HELMET, Some(Cue::EquipTurtle)),
        (Item::WOLF_ARMOR, Some(Cue::EquipWolf)),
        (Item::IRON_HORSE_ARMOR, Some(Cue::HorseArmor)),
        (voxelcraft::equipment::IRON_NAUTILUS_ARMOR, Some(Cue::EquipNautilus)),
        (Item::SHIELD, Some(Cue::EquipGeneric)),
        (voxelcraft::content::elytra::ELYTRA, None),
        (Item::STICK, None),
    ];
    for (item, cue) in cases {
        assert_eq!(Cue::equip(item), cue, "{}", item.name());
    }
    assert_eq!(Cue::EquipChain.event(), "item.armor.equip_chain");
    assert_eq!(Cue::HorseArmor.event(), "entity.horse.armor");
}

/// `onEquipItem` plays when a slot is set to a different stack, however it
/// got there; wear, taking a piece off and the first tick play nothing.
#[test]
fn the_equip_watcher_plays_for_slot_changes_only() {
    let (_, mut s, mut e) = scene();
    s.inventory.armor[0] = Some(Stack::new(Item::armor(ArmorPiece::Helmet, ArmorMaterial::Iron), 1));
    assert!(s.newly_equipped().is_empty(), "the first tick, a world just loaded");
    s.inventory.armor[1] = Some(Stack::new(voxelcraft::equipment::chainmail(ArmorPiece::Chestplate), 1));
    let on: Vec<_> = s.newly_equipped().into_iter().map(|s| s.item).collect();
    assert_eq!(on, vec![voxelcraft::equipment::chainmail(ArmorPiece::Chestplate)]);
    s.inventory.armor[0].as_mut().unwrap().damage += 3;
    assert!(s.newly_equipped().is_empty(), "wear isn't an equip");
    s.inventory.armor[1] = None;
    assert!(s.newly_equipped().is_empty(), "taking it off");
    s.inventory.offhand = Some(Stack::new(Item::SHIELD, 1));
    s.inventory.armor[3] = Some(Stack::new(Item::armor(ArmorPiece::Boots, ArmorMaterial::Gold), 1));
    s.equip_sounds(&mut e);
    assert_eq!(sounds(&e), vec![Cue::EquipGold, Cue::EquipGeneric]);
    s.inventory.offhand = Some(Stack::new(Item::TOTEM_OF_UNDYING, 1));
    assert!(s.newly_equipped().is_empty(), "a totem isn't equippable");
}

// --- PLY-05b: armor wear -----------------------------------------------------------------

/// `doHurtEquipment`: fire spares netherite (`canBeHurtBy`), and the elytra
/// is never worn by a hit (`damageOnHurt` false).
#[test]
fn fire_spares_netherite_and_hits_never_wear_the_elytra() {
    let mut inv = Inventory::default();
    inv.armor[0] = Some(Stack::new(Item::armor(ArmorPiece::Helmet, ArmorMaterial::Netherite), 1));
    inv.armor[1] = Some(Stack::new(voxelcraft::content::elytra::ELYTRA, 1));
    inv.armor[3] = Some(Stack::new(Item::armor(ArmorPiece::Boots, ArmorMaterial::Iron), 1));
    inv.wear_armor_by(40.0, DamageType::InFire);
    assert_eq!(inv.armor[0].unwrap().damage, 0, "netherite resists fire");
    assert_eq!(inv.armor[1].unwrap().damage, 0, "the elytra");
    assert!(inv.armor[3].unwrap().damage > 0, "iron burns");
    inv.wear_armor_by(40.0, DamageType::MobAttack);
    assert!(inv.armor[0].unwrap().damage > 0, "netherite wears from other hits");
    assert_eq!(inv.armor[1].unwrap().damage, 0, "the elytra still");
}

// --- Save and reload ---------------------------------------------------------------------

/// PLY-05b: worn armor, its wear, enchantments and dyes, and an off-hand
/// shield with its wear and banner pattern survive a save and reload with
/// the same protection, and the reload plays no equip sound (`firstTick`).
#[test]
fn armor_and_the_offhand_shield_survive_a_save_and_reload() {
    let (_, mut s, mut e) = scene();
    let cap = voxelcraft::inventory::components::with_dyed_color(
        Stack::new(Item::armor(ArmorPiece::Helmet, ArmorMaterial::Leather), 1),
        Some([200, 30, 40]),
    );
    assert_eq!(voxelcraft::inventory::components::dyed_color(&cap), Some([200, 30, 40]));
    let mut chest = Stack::new(voxelcraft::equipment::chainmail(ArmorPiece::Chestplate), 1);
    chest.enchants = chest.enchants.with(voxelcraft::enchant::Enchantment::Protection, 3);
    chest.damage = 40;
    let mut boots = Stack::new(Item::armor(ArmorPiece::Boots, ArmorMaterial::Netherite), 1);
    boots.damage = 5;
    let mut shield = Stack::new(Item::SHIELD, 1);
    shield.damage = 120;
    s.inventory.armor = [Some(cap), Some(chest), None, Some(boots)];
    s.inventory.offhand = Some(shield);
    let saved = s.inventory.serialize();
    let mut back = PlayerSession::new(PlayerId(4), s.player.pos);
    back.inventory = Inventory::deserialize(&saved).unwrap();
    assert_eq!(back.inventory.armor, s.inventory.armor);
    assert_eq!(back.inventory.offhand, s.inventory.offhand);
    assert_eq!(back.inventory.knockback_resistance(), s.inventory.knockback_resistance());
    assert_eq!(back.inventory.armor_points(), s.inventory.armor_points());
    back.equip_sounds(&mut e);
    assert!(sounds(&e).is_empty(), "nothing plays as a world loads");
    // The reloaded shield still blocks and wears.
    raised_shield_keeping(&mut back);
    let hit = back.shield_intercept(0, 4.0, DVec3::X);
    assert!(hit.blocked);
    assert!(back.inventory.offhand.unwrap().damage > 120);
}

fn raised_shield_keeping(s: &mut PlayerSession) {
    s.inventory.slots[0] = None;
    assert!(s.start_blocking(0));
    for _ in 0..6 {
        s.tick_blocking(0, true);
    }
}

/// PLY-05a: a mob knocked back and saved mid-flight reloads with its
/// `Motion`; a mob at rest saves no motion (older records are unchanged).
#[test]
fn a_knocked_back_mob_keeps_its_motion_through_a_save() {
    let (w, mut s, mut e) = scene();
    let zombie = spawn(&mut e, MobKind::Zombie, 6.5, 4.5);
    let at_rest = e.nether_mobs_to_string();
    assert!(at_rest.contains("zombie") && !at_rest.contains("\"motion\""), "a mob at rest writes no motion");
    aim_at(&mut s, e.mobs[zombie].pos + DVec3::Y);
    s.inventory.slots[0] = Some(Stack::new(Item::tool(ToolKind::Axe, Tier::Iron), 1));
    charge(&mut s, 40);
    s.attack(0, &w, &mut e, true).unwrap();
    let flying = e.mobs[zombie].vel;
    assert!(flying.length() > 1.0, "{flying:?}");
    let saved = e.nether_mobs_to_string();
    assert!(saved.contains("\"motion\""));
    let mut back = Entities::new(7);
    back.load_nether_mobs(&saved);
    let m = back.mobs.iter().find(|m| m.kind == MobKind::Zombie).expect("reloaded");
    assert!((m.vel - flying).length() < 1e-6, "{:?} vs {flying:?}", m.vel);
}
