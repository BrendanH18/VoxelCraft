//! Incoming mob spear contacts through the real player defenses and mod hooks.

use super::*;
use voxelcraft::enchant::Enchantment;
use voxelcraft::entity::{Mob, MobSpearHit, equipment::Slot, minecart::CartKind, trident::Owner};
use voxelcraft::knockback::Push;
use voxelcraft::simulation::{damage::DamageType, difficulty::Difficulty, effects::Effect};

fn listen() -> Value {
    json!({"events": ["before.entity.hurt", "entity.hurt", "entity.died"]})
}

/// Exercise the path from the spear goal through Entities::update and the
/// game's event dispatch. A husk can make the charge in daylight.
#[test]
fn a_charging_husk_cannot_push_or_ignite_a_seat_through_a_veto() {
    let mut p = Play::new("mob-spear-goal", listen(), &["before.entity.hurt"]);
    let at = p.feet(Who::Seat);
    p.host.difficulty = Difficulty::Normal;
    p.host.world.set_simulation_players([at]);
    let mut husk = Mob::new(MobKind::Husk, at - DVec3::Z * 7., 0.);
    husk.persistent = true;
    let mut spear = Stack::new(voxelcraft::weapons::spear(Tier::Iron), 1);
    spear.enchants.set(Enchantment::FireAspect, 1);
    husk.set_worn(Slot::MainHand, Some(spear));
    p.host.mobs.entities.mobs.push(husk);
    for _ in 0..160 {
        p.host.mods.server.begin_tick();
        let motion = p.session(Who::Seat).player.vel;
        p.host.update_mobs(0.05);
        let events = p.heard();
        if events.is_empty() {
            continue;
        }
        assert_eq!(names(&events), ["before.entity.hurt"]);
        assert_eq!(events[0]["entity"], Who::Seat.uuid());
        assert_eq!(events[0]["cause"], "minecraft:spear");
        let s = p.session(Who::Seat);
        assert_eq!((s.vitals.health, s.player.vel), (20., motion));
        assert!(!s.vitals.burning());
        return;
    }
    panic!("the husk never reached the seat");
}

impl Play {
    /// The event from a zombie charging along +X. Each player has a
    /// separate cart and a helmet whose Thorns roll always succeeds.
    fn incoming_stab(&mut self, who: Who, shield: Option<Stack>) -> (MobSpearHit, u32) {
        self.host.difficulty = Difficulty::Normal;
        self.stand(who);
        self.give(who, shield);
        let player = self.session(who).id;
        let at = self.feet(who);
        let entities = &mut self.host.mobs.entities;
        let cart = entities.spawn_cart(CartKind::Rideable, at);
        entities.cart_mut(cart).unwrap().rider = Some(player);
        let mut zombie = Mob::new(MobKind::Zombie, at - DVec3::X * 1.8, 0.);
        let mut spear = Stack::new(voxelcraft::weapons::spear(Tier::Iron), 1);
        spear.enchants = spear.enchants.with(Enchantment::FireAspect, 1).with(Enchantment::Knockback, 1);
        zombie.set_worn(Slot::MainHand, Some(spear));
        zombie.vel = DVec3::X * 4.;
        entities.mobs.clear();
        entities.mobs.push(zombie);
        entities.ensure_mob_ids();
        entities.tell_mods(false);
        let cause = Cause::new(DamageType::Spear, "was speared by a zombie").by(Some(Owner::Mob(entities.mobs[0].uid)));
        let mut helmet = Stack::new(Item::armor(ArmorPiece::Helmet, ArmorMaterial::Leather), 1);
        helmet.enchants.set(Enchantment::Thorns, 7);
        let game = &mut *self.host;
        let victim = match who {
            Who::Host => &mut game.session,
            _ => &mut game.agents.players.get_mut(who.name()).unwrap().agent.session,
        };
        victim.inventory.armor[0] = Some(helmet);
        victim.player.vehicle = Some(cart);
        if shield.is_some() {
            victim.player.yaw = std::f32::consts::PI;
            assert!(victim.start_blocking(0, &game.world));
            for _ in 0..voxelcraft::session::hands::SHIELD_DELAY {
                victim.tick_blocking(0, true);
            }
        }
        let stab = MobSpearHit {
            player,
            damage: Some(6.),
            cause,
            toward: DVec3::NEG_X * 1.8,
            pushes: [Some(Push::facing(0.4, -90.)), Some(Push::facing(0.5, -90.))],
            dismount: true,
            fire: 4.,
            pending: Some(12),
        };
        (stab, cart)
    }

    #[track_caller]
    fn untouched_rider(&mut self, who: Who, cart: u32) {
        let s = self.session(who);
        let id = s.id;
        assert_eq!((s.vitals.health, s.vitals.cooling_down(), s.vitals.kill_credit()), (20., None, None));
        assert_eq!((s.player.vehicle, s.player.vel), (Some(cart), DVec3::ZERO));
        assert!(!s.vitals.burning());
        assert_eq!(s.inventory.armor[0].unwrap().damage, 0);
        assert_eq!(s.inventory.get(0).unwrap().damage, 0);
        assert_eq!(s.stats.get(Custom::DamageBlockedByShield), 0);
        assert_eq!(self.host.mobs.entities.claim_rider(id), Some(cart));
        let zombie = &self.host.mobs.entities.mobs[0];
        assert_eq!((zombie.health, zombie.vel, zombie.attack_anim), (20., DVec3::X * 4., 0.));
    }
}

#[test]
fn a_veto_cancels_the_entire_stab_with_or_without_a_raised_shield() {
    let mut p = Play::new("mob-spear-veto", listen(), &["before.entity.hurt"]);
    for who in EVERYONE {
        let (stab, cart) = p.incoming_stab(who, Some(Stack::new(Item::SHIELD, 1)));
        p.host.mob_stab_player(stab);
        let heard = p.heard();
        assert_eq!(names(&heard), ["before.entity.hurt"]);
        assert_eq!(heard[0]["cause"], "minecraft:spear");
        assert_eq!(heard[0]["entity"], who.uuid());
        assert_eq!(heard[0]["attacker"], p.host.mobs.entities.mobs[0].uuid.to_string());
        p.untouched_rider(who, cart);
        p.session(who).stop_blocking();
        p.host.mob_stab_player(stab);
        assert!(p.heard().is_empty(), "a cached veto is still a veto");
        p.untouched_rider(who, cart);
    }
}

#[test]
fn vetoing_only_the_remainder_of_a_partial_block_spares_the_shield_too() {
    let mut p = refuse_second_hurt("mob-spear-partial");
    let shield = "shield[blocks_attacks={damage_reductions:[{base:4,factor:0}]}]";
    let (stab, cart) = p.incoming_stab(Who::Seat, Some(voxelcraft::agent::item_argument::parse(shield).unwrap()));
    p.host.mob_stab_player(stab);
    let heard = p.heard();
    assert_eq!(names(&heard), ["before.entity.hurt", "before.entity.hurt"]);
    assert_eq!((&heard[0]["amount"], &heard[1]["amount"]), (&json!(6.), &json!(2.)));
    p.untouched_rider(Who::Seat, cart);
    p.host.mods.server.begin_tick();
    p.host.mob_stab_player(stab);
    let heard = p.heard();
    assert_eq!(
        names(&heard),
        ["before.entity.hurt", "before.entity.hurt", "before.entity.hurt", "entity.hurt", "entity.hurt"]
    );
    assert_eq!(heard[2]["cause"], "minecraft:thorns");
    let s = p.session(Who::Seat);
    assert!(s.vitals.health < 20. && s.vitals.burning());
    assert_eq!(s.stats.get(Custom::DamageBlockedByShield), 40);
    assert!(s.inventory.get(0).unwrap().damage > 0);
    assert_eq!(s.inventory.armor[0].unwrap().damage, 3);
}

#[test]
fn a_block_cooldown_or_shove_only_contact_still_pushes_and_dismounts_without_post_effects() {
    for (shield, cooldown) in [(true, false), (false, true), (false, false)] {
        let mut p = Play::new("mob-spear-shove", listen(), &[]);
        for who in EVERYONE {
            let (mut stab, _) = p.incoming_stab(who, shield.then(|| Stack::new(Item::SHIELD, 1)));
            if cooldown {
                p.session(who).vitals.damage(6., Cause::MAGIC, false);
                p.heard();
            } else if !shield {
                stab.damage = None;
                stab.pending = None;
            }
            p.host.mob_stab_player(stab);
            let heard = p.heard();
            assert_eq!(names(&heard), &["before.entity.hurt"][..usize::from(shield)]);
            assert_eq!(p.host.mobs.entities.claim_rider(stab.player), None);
            assert_eq!(p.host.mobs.entities.mobs[0].health, 20.);
            let s = p.session(who);
            assert_eq!(s.player.vehicle, None);
            assert!(s.player.vel.abs_diff_eq(DVec3::new(14., 8., 0.), 1e-5), "{who:?} {:?}", s.player.vel);
            assert_eq!(s.vitals.health, if cooldown { 14. } else { 20. });
            assert!(!s.vitals.burning());
            assert_eq!(s.inventory.armor[0].unwrap().damage, 0);
            if shield {
                assert_eq!(s.inventory.get(0).unwrap().damage, 7);
                assert_eq!(s.vitals.kill_credit(), stab.cause.by);
            }
        }
    }
}

#[test]
fn accepted_hits_with_no_health_loss_trigger_thorns_and_credit_the_wearer() {
    for effect in [Effect::Absorption, Effect::Resistance] {
        let mut p = Play::new("mob-spear-thorns", listen(), &[]);
        for who in EVERYONE {
            let (stab, _) = p.incoming_stab(who, None);
            p.host.mobs.entities.mobs[0].health = 0.5;
            p.session(who).vitals.apply_effect(effect, 4, 200);
            p.host.mob_stab_player(stab);
            p.host.mobs.entities.tell_mods(false);
            let heard = p.heard();
            assert_eq!(
                names(&heard),
                ["before.entity.hurt", "before.entity.hurt", "entity.hurt", "entity.hurt", "entity.died"]
            );
            assert_eq!((&heard[1]["cause"], &heard[1]["attacker"]), (&json!("minecraft:thorns"), &who.uuid()));
            assert_eq!((&heard[4]["cause"], &heard[4]["killer"]), (&json!("minecraft:thorns"), &who.uuid()));
            assert!(!p.host.mobs.entities.mobs[0].alive());
            let s = p.session(who);
            assert_eq!(s.vitals.health, 20.);
            assert_eq!(s.vitals.hits_landed(), 1);
            assert!(s.vitals.burning());
            assert_eq!(s.inventory.armor[0].unwrap().damage, 3);
            assert_eq!(s.vitals.kill_credit(), stab.cause.by);
        }
    }
}

#[test]
fn only_surviving_gear_can_retaliate_and_then_shorten_the_fire() {
    use voxelcraft::session::stats::{Type, registry};
    let mut p = Play::new("mob-spear-break", listen(), &[]);
    for (who, remaining) in [(Who::Host, 1), (Who::Seat, 3), (Who::Guest, 4)] {
        let (stab, _) = p.incoming_stab(who, None);
        let s = p.session(who);
        let helmet = s.inventory.armor[0].as_mut().unwrap();
        let item = helmet.item;
        helmet.damage = helmet.durability().unwrap() - remaining;
        helmet.enchants.set(Enchantment::FireProtection, 7);
        // Start with stale protection, as can happen on a same-tick swap.
        s.vitals.fire_protection = if remaining == 4 { 0 } else { 7 };
        p.host.mob_stab_player(stab);
        let game = &mut *p.host;
        assert_eq!(game.mobs.entities.mobs[0].health < 20., remaining > 1);
        let s = match who {
            Who::Host => &mut game.session,
            _ => &mut game.agents.players.get_mut(who.name()).unwrap().agent.session,
        };
        s.settle_deeds(&mut game.mobs.entities);
        assert_eq!(s.vitals.burning(), remaining <= 3);
        assert_eq!(s.inventory.armor[0].is_some(), remaining > 3);
        assert_eq!(s.stats.counted(Type::Broken, registry().item(item).unwrap()), u32::from(remaining <= 3));
    }
}

#[test]
fn a_veto_of_the_reflected_hit_spares_only_the_mob() {
    let mut p = refuse_second_hurt("mob-spear-thorns-veto");
    let (stab, _) = p.incoming_stab(Who::Host, None);
    p.host.mob_stab_player(stab);
    let heard = p.heard();
    assert_eq!(names(&heard), ["before.entity.hurt", "before.entity.hurt", "entity.hurt"]);
    assert_eq!(heard[1]["cause"], "minecraft:thorns");
    let zombie = &p.host.mobs.entities.mobs[0];
    assert_eq!(zombie.health, 20.);
    assert!(zombie.vel.abs_diff_eq(DVec3::X * 1.44, 1e-5), "just the two push slowdowns");
    let s = p.session(Who::Host);
    assert!(s.vitals.health < 20. && s.vitals.burning());
    assert_eq!(s.inventory.armor[0].unwrap().damage, 3);
}
