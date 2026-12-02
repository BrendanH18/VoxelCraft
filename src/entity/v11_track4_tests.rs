//! v1.1 Track 4 (MOB-03a, MOB-03e, FOO-02): goat milking, the killer
//! bunny, a fox's chorus fruit and shears on growing plants.
use super::*;
use crate::{
    event_cues::Cue,
    inventory::{Inventory, Stack},
    item::Item,
    world::{World, terrain::Generator},
};
use glam::DVec3;

fn world() -> World {
    World::new_headless(std::sync::Arc::new(Generator::new(42)), Default::default(), 2)
}

/// The first event cue among `e`'s pending sounds.
fn first_cue(e: &Entities) -> Option<Cue> {
    e.pending_sounds.iter().find_map(|ev| match ev {
        EntityEvent::Sound { sound: MobSound::Event(c), .. } => Some(*c),
        _ => None,
    })
}

/// `Goat.mobInteract` milks an adult goat with its own sound (the
/// screaming goat's own event); a kid, like a calf
/// (`AbstractCow.mobInteract`), can't be milked.
#[test]
fn goats_are_milked_with_their_own_sound_and_kids_and_calves_are_not() {
    let w = world();
    let reach = crate::survival_items::Reach { block: 4.5, entity: 3.0 };
    let mut player = crate::player::Player::new(DVec3::new(0.5, 150.0, 0.5));
    player.yaw = 0.0;
    player.pitch = ((150.4 - player.eye().y) / 2.0).atan() as f32;
    let milk = |kind: MobKind, baby: bool, screaming: bool| {
        let mut e = Entities::new(7);
        e.spawn(kind, DVec3::new(2.5, 150.0, 0.5));
        let m = &mut e.mobs[0];
        if baby {
            m.baby = true;
            m.age = -24000;
        }
        if let Some(a) = m.animal.as_mut() {
            a.screaming = screaming;
        }
        let mut inv = Inventory::default();
        inv.slots[0] = Some(Stack::new(Item::BUCKET, 1));
        let used = crate::survival_items::use_mob(&player, &mut inv, 0, false, &w, &mut e, PlayerId::HOST, reach);
        (used, inv.get(0).map(|s| s.item), first_cue(&e))
    };
    assert_eq!(milk(MobKind::Goat, false, false), (true, Some(Item::MILK_BUCKET), Some(Cue::GoatMilk)));
    assert_eq!(milk(MobKind::Goat, false, true), (true, Some(Item::MILK_BUCKET), Some(Cue::GoatScreamingMilk)));
    assert_eq!(milk(MobKind::Cow, false, false), (true, Some(Item::MILK_BUCKET), Some(Cue::CowMilk)));
    assert_eq!(milk(MobKind::Goat, true, false).1, Some(Item::BUCKET), "a kid isn't milked");
    assert_eq!(milk(MobKind::Cow, true, false).1, Some(Item::BUCKET), "a calf isn't milked");
}

fn ctx(players: Vec<Target>) -> Ctx {
    Ctx {
        spawn_light: crate::simulation::lighting::SpawnLight::DAY,
        players,
        daylight: 1.0,
        spawning: false,
        raining: false,
        dimension: crate::world::terrain::Dimension::Overworld,
    }
}

fn rabbit(e: &mut Entities, at: DVec3, variant: u8) -> usize {
    e.spawn(MobKind::Rabbit, at);
    e.ensure_mob_ids();
    let i = e.mobs.len() - 1;
    e.mobs[i].set_rabbit_variant(variant);
    i
}

/// `Rabbit.setVariant(EVIL)`: the killer bunny is named "The Killer Bunny"
/// unless it has a name; the variant and name are saved (`RabbitType` 99).
#[test]
fn the_killer_bunny_is_named_and_saved() {
    let mut e = Entities::new(3);
    let i = rabbit(&mut e, DVec3::new(0.5, 64.0, 0.5), mob::rabbit_evil());
    let m = &e.mobs[i];
    assert!(m.is_killer_bunny());
    assert_eq!(m.name.as_str(), Some("The Killer Bunny"));
    let back = nether::load_mob(&nether::save_mob(m)).unwrap();
    assert!(back.is_killer_bunny(), "variant 99 survives a reload");
    assert_eq!(back.name.as_str(), Some("The Killer Bunny"));
    // A named rabbit keeps its name.
    let mut named = Mob::new(MobKind::Rabbit, DVec3::ZERO, 0.0);
    named.name = crate::inventory::StackName::new("Toast").unwrap();
    named.set_rabbit_variant(mob::rabbit_evil());
    assert_eq!(named.name.as_str(), Some("Toast"));
    // Plain variants carry no name.
    let mut plain = Mob::new(MobKind::Rabbit, DVec3::ZERO, 0.0);
    plain.set_rabbit_variant(5);
    assert!(!plain.is_killer_bunny() && plain.name.as_str().is_none());
}

/// `/summon rabbit x y z {RabbitType:N}` (`Rabbit.Variant.LEGACY_CODEC`:
/// unknown ids are brown); other data isn't read.
#[test]
fn summon_reads_a_rabbit_type() {
    use crate::agent::command::Command;
    let ok = |t: &str| match Command::parse(t) {
        Ok(Command::Summon(MobKind::Rabbit, _, v)) => v,
        Ok(_) => panic!("{t}: another command"),
        Err(e) => panic!("{t}: {e}"),
    };
    assert_eq!(ok("/summon rabbit ~ ~ ~ {RabbitType:99}"), Some(99));
    assert_eq!(ok("/summon minecraft:rabbit 1 2 3 {RabbitType:4}"), Some(4));
    assert_eq!(ok("/summon rabbit ~ ~ ~ {RabbitType:7}"), Some(0));
    assert_eq!(ok("/summon rabbit ~ ~ ~"), None);
    assert!(Command::parse("/summon rabbit ~ ~ ~ {Variant:1}").is_err());
    assert!(Command::parse("/summon zombie ~ ~ ~ {RabbitType:99}").is_err());
    let mut e = Entities::new(5);
    e.spawn(MobKind::Rabbit, DVec3::ZERO);
    e.summoned_rabbit_variant(99);
    assert!(e.mobs[0].is_killer_bunny());
}

/// The killer bunny's 8 armor (`setVariant`): a 2-point hit lands as
/// `2 × (1 − 7 / 25)` (armor less half the damage).
#[test]
fn the_killer_bunny_has_eight_armor() {
    let mut e = Entities::new(9);
    let evil = rabbit(&mut e, DVec3::ZERO, mob::rabbit_evil());
    let plain = rabbit(&mut e, DVec3::new(4.0, 0.0, 0.0), 0);
    let mut rng = Rng::new(1);
    e.mobs[evil].damage(2.0, None, &mut rng);
    e.mobs[plain].damage(2.0, None, &mut rng);
    assert!((e.mobs[evil].health - (3.0 - 2.0 * (1.0 - 7.0 / 25.0))).abs() < 1e-4, "{}", e.mobs[evil].health);
    assert!((e.mobs[plain].health - 1.0).abs() < 1e-6);
}

/// `NearestAttackableTargetGoal<Player>` and `MeleeAttackGoal(1.4, true)`:
/// a killer bunny goes for a survival player it sees, bites for 8 (3 and
/// the evil 5) with `RABBIT_ATTACK`; a plain rabbit doesn't.
#[test]
fn the_killer_bunny_hunts_and_bites_players() {
    let w = crate::physics::test_util::Grid::flat(0);
    let c = ctx(vec![Target::new(PlayerId(1), DVec3::new(6.5, 0.0, 0.5), true)]);
    for evil in [true, false] {
        let mut e = Entities::new(13);
        rabbit(&mut e, DVec3::new(0.5, 0.0, 0.5), if evil { mob::rabbit_evil() } else { 0 });
        let mut bites = 0;
        let mut sounds = 0;
        for _ in 0..400 {
            for ev in e.update(0.05, &w, &c) {
                match ev {
                    EntityEvent::PlayerHit { player, damage, .. } => {
                        assert_eq!((player, damage), (PlayerId(1), 8.0));
                        bites += 1;
                    }
                    // v1.2 Track 7: the game plays it once the bite lands.
                    EntityEvent::AttackSound {
                        target: nether::Foe::Player(PlayerId(1)),
                        sound: MobSound::Event(Cue::RabbitAttack),
                        ..
                    } => sounds += 1,
                    _ => {}
                }
            }
        }
        if evil {
            assert!(bites > 0, "the killer bunny bit");
            assert_eq!(bites, sounds, "each bite with its sound");
        } else {
            assert_eq!(bites, 0, "a plain rabbit doesn't attack");
        }
    }
}

/// `Rabbit.getRandomRabbitVariant`: snowy biomes 80% white, 20% white
/// splotched; deserts gold; elsewhere 50% brown, 40% salt, 10% black.
#[test]
fn rabbit_variants_follow_their_biome_odds() {
    use crate::world::terrain::Biome;
    let count = |b: Biome, v: u8| (0..100).filter(|&r| super::animals::rabbit_variant_for(b, r) == v).count();
    assert_eq!((count(Biome::SnowyPlains, 1), count(Biome::SnowyPlains, 3)), (80, 20));
    assert_eq!((count(Biome::FrozenRiver, 1), count(Biome::Grove, 3)), (80, 20));
    assert_eq!(count(Biome::Desert, 4), 100);
    assert_eq!((count(Biome::Plains, 0), count(Biome::Plains, 5), count(Biome::Plains, 2)), (50, 40, 10));
}

/// MOB-02d: the snow golem's `registerGoals` on the shared selector: its
/// target goal takes an enemy it sees within 16 blocks, its
/// `RangedAttackGoal` throws a snowball at it every 20 ticks with
/// `SNOW_GOLEM_SHOOT`; a sulfur cube isn't an `Enemy`.
#[test]
fn snow_golems_throw_at_enemies_on_their_goal_table() {
    use crate::entity::mob::registered::{self, Slot};
    assert_eq!(registered::table(MobKind::SnowGolem).map(<[_]>::len), Some(4));
    let w = crate::physics::test_util::Grid::flat(0);
    let c = ctx(Vec::new());
    for (foe, throws) in [(MobKind::Zombie, true), (MobKind::SulfurCube, false)] {
        let mut e = Entities::new(17);
        e.spawn(MobKind::SnowGolem, DVec3::new(0.5, 0.0, 0.5));
        e.spawn(foe, DVec3::new(6.5, 0.0, 0.5));
        e.ensure_mob_ids();
        let golem = e.mobs[0].uid;
        let mut shots = Vec::new();
        let mut sounds = 0;
        for tick in 0..120 {
            // Keep the foe where it is.
            e.mobs[1].pos = DVec3::new(6.5, 0.0, 0.5);
            e.mobs[1].vel = DVec3::ZERO;
            for ev in e.update(0.05, &w, &c) {
                if matches!(ev, EntityEvent::Sound { sound: MobSound::Event(Cue::SnowGolemShoot), .. }) {
                    sounds += 1;
                }
            }
            if e.thrown.iter().any(|t| t.shooter == Some(golem) && t.pos.distance(e.mobs[0].pos) < 2.5) {
                shots.push(tick);
            }
            e.thrown.retain(|t| t.shooter != Some(golem) || t.pos.distance(e.mobs[0].pos) < 2.5);
        }
        if throws {
            assert!(e.mobs[0].slot_running(Slot::Own(0)), "the ranged goal runs");
            assert!(sounds >= 3, "{sounds} throws");
            assert!(!shots.is_empty());
        } else {
            assert_eq!(sounds, 0, "a sulfur cube isn't an enemy");
        }
    }
}
