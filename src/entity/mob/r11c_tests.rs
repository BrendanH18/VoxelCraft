//! v1.0 second gap round R11c: cats, ocelots, rabbits and parrots on the
//! shared goal selector.
use glam::{DVec3, IVec3};

use super::registered::{Slot, table};
use super::selector::{JUMP, LOOK, MOVE};
use super::{MobKind, feline, parrot, rabbit};
use crate::entity::mob::goals::{self, Goal as G};
use crate::entity::{Ctx, Entities, EntityEvent, PlayerId, Target};
use crate::item::Item;
use crate::physics::test_util::Grid;
use crate::world::block::{Block, Crop};
use crate::world::terrain::Dimension;

fn ctx(players: Vec<Target>) -> Ctx {
    Ctx {
        spawn_light: crate::simulation::lighting::SpawnLight::DAY,
        players,
        daylight: 1.0,
        spawning: false,
        raining: false,
        dimension: Dimension::Overworld,
    }
}

fn spawn(e: &mut Entities, kind: MobKind, pos: DVec3) -> usize {
    e.spawn(kind, pos);
    e.ensure_mob_ids();
    e.mobs.len() - 1
}

fn holder(e: &Entities, i: usize, flag: u8) -> Option<Slot> {
    let m = &e.mobs[i];
    m.goals.sel.holder(flag).map(|g| table(m.kind).unwrap()[g].slot)
}

fn tame(e: &mut Entities, i: usize, owner: u32) {
    e.mobs[i].animal.as_mut().unwrap().owner = Some(PlayerId(owner));
}

/// Each table carries every goal of the kind's movement and look tables
/// once, at Java's priority and flags, and its own goals with theirs, in
/// `registerGoals` order.
#[test]
fn r11c_tables_follow_javas_registration() {
    for kind in [MobKind::Cat, MobKind::Ocelot, MobKind::Rabbit, MobKind::Parrot] {
        let t = table(kind).unwrap();
        for (i, e) in goals::table(kind).iter().enumerate() {
            let regs: Vec<_> = t.iter().filter(|r| r.slot == Slot::Table(i as u8)).collect();
            assert_eq!(regs.len(), 1, "{kind:?} {:?}", e.goal);
            assert_eq!(regs[0].spec.priority, e.priority, "{kind:?} {:?}", e.goal);
            let flags = match e.goal {
                G::Panic | G::Stroll | G::Avoid(_) => MOVE,
                G::Breed | G::Tempt | G::FollowOwner { .. } => MOVE | LOOK,
                other => panic!("{kind:?}: unexpected {other:?}"),
            };
            assert_eq!(regs[0].spec.flags, flags, "{kind:?} {:?}", e.goal);
        }
        for (i, (priority, moves, every)) in super::Mob::look_goal_traits(kind).into_iter().enumerate() {
            let r = t.iter().find(|r| r.slot == Slot::Look(i as u8)).unwrap();
            assert_eq!((r.spec.priority, r.spec.every_tick), (priority, every), "{kind:?}");
            assert_eq!(r.spec.flags, if moves { MOVE | LOOK } else { LOOK });
        }
        let float = t.iter().find(|r| r.slot == Slot::Float).unwrap().spec;
        assert_eq!((float.flags, float.every_tick), (JUMP, true));
        assert_eq!(float.priority, if kind == MobKind::Parrot { 0 } else { 1 }, "{kind:?}");
    }
    let own = |kind, g| table(kind).unwrap().iter().find(|r| r.slot == Slot::Own(g)).unwrap().spec;
    let cat = |g| own(MobKind::Cat, g);
    assert_eq!((cat(feline::RELAX).priority, cat(feline::RELAX).flags), (3, 0));
    assert_eq!(
        (cat(feline::LIE).priority, cat(feline::LIE).flags, cat(feline::LIE).every_tick),
        (5, JUMP | MOVE, true)
    );
    assert_eq!((cat(feline::SIT_ON).priority, cat(feline::SIT_ON).flags), (7, MOVE | JUMP));
    assert_eq!((cat(feline::LEAP).priority, cat(feline::LEAP).flags), (8, JUMP | MOVE));
    assert_eq!((cat(feline::ATTACK).priority, cat(feline::ATTACK).every_tick), (9, true));
    let ocelot = |g| own(MobKind::Ocelot, g);
    assert_eq!((ocelot(feline::LEAP).priority, ocelot(feline::ATTACK).priority), (7, 8));
    assert!(table(MobKind::Ocelot).unwrap().iter().all(|r| !matches!(r.slot, Slot::Own(feline::RELAX | feline::LIE))));
    // The untamed cat's and untrusting ocelot's player avoidance come last
    // (`reassessTameGoals`, `reassessTrustingGoals`), at 4.
    for kind in [MobKind::Cat, MobKind::Ocelot] {
        let last = table(kind).unwrap().last().unwrap();
        let Slot::Table(i) = last.slot else { panic!() };
        assert!(matches!(goals::table(kind)[i as usize].goal, G::Avoid(_)));
        assert_eq!(last.spec.priority, 4);
    }
    let rabbit = |g| own(MobKind::Rabbit, g);
    assert_eq!((rabbit(rabbit::CLIMB).priority, rabbit(rabbit::CLIMB).flags), (1, JUMP));
    assert_eq!((rabbit(rabbit::RAID).priority, rabbit(rabbit::RAID).flags), (5, MOVE | JUMP));
    let parrot = |g| own(MobKind::Parrot, g);
    assert_eq!((parrot(parrot::WANDER).priority, parrot(parrot::WANDER).flags), (2, MOVE));
    assert_eq!((parrot(parrot::SHOULDER).priority, parrot(parrot::SHOULDER).flags), (3, 0));
    assert_eq!((parrot(parrot::FOLLOW_MOB).priority, parrot(parrot::FOLLOW_MOB).flags), (3, MOVE | LOOK));
}

/// `CatLieOnBlockGoal` (5): a tame cat walks to a bed and lies on it
/// (`isLying`). Java's search (`MoveToBlockGoal.findNearestBlock` from
/// `verticalSearchStart` -2) steps through the layers -3, +2, -4, +3, ... of
/// the cat's feet and never looks at its own level or the ones beside it,
/// so a bed beside the cat is found by `CatSitOnBlockGoal` (7), which sits
/// it on the foot, and the lying goal finds one three below.
/// `CatSitOnBlockGoal` sits it on a lit furnace but not an unlit one.
#[test]
fn tame_cats_lie_on_beds_and_sit_on_lit_furnaces() {
    // The owner is in the world, 7 blocks off (a tame cat whose owner is
    // away sits: `SitWhenOrderedToGoal`), awake.
    let c = ctx(vec![Target::new(PlayerId(1), DVec3::new(0.5, 0.0, -6.5), true)]);
    // A bed beside it: it sits on the foot.
    let mut w = Grid::flat(0);
    w.set(IVec3::new(3, 0, 0), Block::BED_FOOT);
    w.set(IVec3::new(4, 0, 0), Block::BED_HEAD);
    let mut e = Entities::new(21);
    let i = spawn(&mut e, MobKind::Cat, DVec3::new(0.5, 0.0, 0.5));
    tame(&mut e, i, 1);
    let mut sat = false;
    for _ in 0..400 {
        e.update(0.05, &w, &c);
        assert!(!e.mobs[i].slot_running(Slot::Own(feline::LIE)), "Java's lying search skips its own level");
        if e.mobs[i].slot_running(Slot::Own(feline::SIT_ON)) && e.mobs[i].animal.as_ref().unwrap().sit_pose {
            sat = true;
            assert!(e.mobs[i].pos.distance(DVec3::new(3.5, 0.5625, 0.5)) < 0.6, "on the foot: {}", e.mobs[i].pos);
            break;
        }
    }
    assert!(sat, "sits on the bed's foot");
    // A bed in a pit three below: it lies on it.
    let mut w = Grid::flat(0);
    w.set(IVec3::new(3, -1, 0), Block::AIR);
    w.set(IVec3::new(3, -2, 0), Block::AIR);
    w.set(IVec3::new(3, -3, 0), Block::BED_FOOT);
    w.set(IVec3::new(4, -3, 0), Block::BED_HEAD);
    let mut e = Entities::new(21);
    let i = spawn(&mut e, MobKind::Cat, DVec3::new(0.5, 0.0, 0.5));
    tame(&mut e, i, 1);
    let mut lay = false;
    for _ in 0..400 {
        e.update(0.05, &w, &c);
        if e.mobs[i].cat_lying() {
            lay = true;
            assert_eq!(holder(&e, i, MOVE), Some(Slot::Own(feline::LIE)));
            // `isReachedTarget`: within 1 of the centre of the cell above.
            assert!(e.mobs[i].pos.distance(DVec3::new(3.5, -1.5, 0.5)) < 1.0, "at the bed: {}", e.mobs[i].pos);
            break;
        }
    }
    assert!(lay, "a tame cat lies on the bed within 20 seconds");
    // A wild cat doesn't.
    let mut e = Entities::new(21);
    let i = spawn(&mut e, MobKind::Cat, DVec3::new(0.5, 0.0, 0.5));
    for _ in 0..200 {
        e.update(0.05, &w, &c);
        assert!(!e.mobs[i].cat_lying() && !e.mobs[i].slot_running(Slot::Own(feline::LIE)));
    }
    // Furnaces: only a lit one.
    let mut w = Grid::flat(0);
    w.set(IVec3::new(2, 0, 0), Block::FURNACE);
    let mut e = Entities::new(22);
    let i = spawn(&mut e, MobKind::Cat, DVec3::new(0.5, 0.0, 0.5));
    tame(&mut e, i, 1);
    for _ in 0..600 {
        e.update(0.05, &w, &c);
        assert!(!e.mobs[i].slot_running(Slot::Own(feline::SIT_ON)), "an unlit furnace isn't a seat");
    }
    w.set(IVec3::new(2, 0, 0), Block::LIT_FURNACE);
    let mut sat = false;
    for _ in 0..1600 {
        // Held within the goal's 8-block search until it starts (the
        // stroll would wander off).
        if !e.mobs[i].slot_running(Slot::Own(feline::SIT_ON)) {
            e.mobs[i].pos = DVec3::new(0.5, 0.0, 0.5);
        }
        e.update(0.05, &w, &c);
        if e.mobs[i].slot_running(Slot::Own(feline::SIT_ON)) && e.mobs[i].animal.as_ref().unwrap().sit_pose {
            sat = true;
            break;
        }
    }
    assert!(sat, "a tame cat sits on a lit furnace");
}

/// `CatRelaxOnOwnerGoal` (3): with its owner asleep in a bed within 10
/// blocks, a tame cat walks to the foot, relaxes, then lies down; when the
/// owner wakes in the morning (`getSleepTimer()` 100) the goal stops and,
/// seven times in ten, leaves a morning gift.
#[test]
fn cats_relax_on_sleeping_owners_and_leave_morning_gifts() {
    let mut w = Grid::flat(0);
    w.set(IVec3::new(3, 0, 0), Block::BED_FOOT);
    w.set(IVec3::new(4, 0, 0), Block::BED_HEAD);
    let mut gifts = 0;
    for seed in 0..6 {
        let mut owner = Target::new(PlayerId(1), DVec3::new(4.5, 0.6, 0.5), true);
        owner.sleeping = true;
        let mut c = ctx(vec![owner]);
        let mut e = Entities::new(30 + seed);
        let i = spawn(&mut e, MobKind::Cat, DVec3::new(0.5, 0.0, 2.5));
        tame(&mut e, i, 1);
        let mut relaxed = false;
        for t in 0..400 {
            c.players[0].sleep_ticks = t;
            e.update(0.05, &w, &c);
            relaxed |= e.mobs[i].cat_relax_one();
            if e.mobs[i].cat_lying() && e.mobs[i].slot_running(Slot::Own(feline::RELAX)) {
                break;
            }
        }
        assert!(relaxed, "relaxes first (`RELAX_STATE_ONE`)");
        assert!(e.mobs[i].cat_lying(), "then lies on the bed");
        let items = e.items.len();
        e.cat_morning_gifts(PlayerId(1), DVec3::ZERO);
        c.players[0].sleeping = false;
        for _ in 0..6 {
            e.update(0.05, &w, &c);
        }
        // (`CatLieOnBlockGoal` may keep it lying on the bed.)
        assert!(!e.mobs[i].slot_running(Slot::Own(feline::RELAX)) && !e.mobs[i].cat_relax_one());
        gifts += usize::from(e.items.len() > items);
    }
    assert!((1..6).contains(&gifts), "about seven gifts in ten: {gifts} of 6");
    // Woken without a full night (no `cat_morning_gifts`): no gift.
    let mut owner = Target::new(PlayerId(1), DVec3::new(4.5, 0.6, 0.5), true);
    owner.sleeping = true;
    let mut c = ctx(vec![owner]);
    let mut e = Entities::new(40);
    let i = spawn(&mut e, MobKind::Cat, DVec3::new(0.5, 0.0, 2.5));
    tame(&mut e, i, 1);
    for _ in 0..300 {
        e.update(0.05, &w, &c);
    }
    c.players[0].sleeping = false;
    for _ in 0..6 {
        e.update(0.05, &w, &c);
    }
    assert!(e.items.is_empty(), "no gift without the morning wake");
}

/// A wild cat's `NonTameRandomTargetGoal<Rabbit>` picks a rabbit in sight,
/// `OcelotAttackGoal` (9) chases and bites it; a tame cat doesn't hunt.
#[test]
fn wild_cats_hunt_rabbits_and_tame_ones_dont() {
    let w = Grid::flat(0);
    let c = ctx(vec![]);
    let mut e = Entities::new(50);
    let i = spawn(&mut e, MobKind::Cat, DVec3::new(0.5, 0.0, 0.5));
    let r = spawn(&mut e, MobKind::Rabbit, DVec3::new(4.5, 0.0, 0.5));
    let full = e.mobs[r].health;
    let mut attacked = false;
    for _ in 0..200 {
        e.mobs[r].pos = DVec3::new(4.5, 0.0, 0.5);
        e.update(0.05, &w, &c);
        attacked |= holder(&e, i, MOVE) == Some(Slot::Own(feline::ATTACK));
        if e.mobs[r].health < full {
            break;
        }
    }
    assert!(attacked && e.mobs[i].feline_target().is_some(), "targets and chases the rabbit");
    assert!(e.mobs[r].health < full, "and bites it");
    let mut e = Entities::new(50);
    let i = spawn(&mut e, MobKind::Cat, DVec3::new(0.5, 0.0, 0.5));
    tame(&mut e, i, 1);
    spawn(&mut e, MobKind::Rabbit, DVec3::new(4.5, 0.0, 0.5));
    for _ in 0..100 {
        e.update(0.05, &w, &c);
        assert!(e.mobs[i].feline_target().is_none(), "tame cats don't hunt");
    }
}

/// `RaidGardenGoal` (5) with `mobGriefing`: a rabbit beside a ripe carrot
/// on farmland nibbles it down an age and waits its 40 `moreCarrotTicks`;
/// without griefing it leaves the carrot. The count is saved
/// (`MoreCarrotTicks`) and an older save loads without it.
#[test]
fn rabbits_raid_ripe_carrots_and_save_their_wait() {
    let mut w = Grid::flat(0);
    w.set(IVec3::new(0, -1, 0), Block::FARMLAND);
    w.set(IVec3::new(0, 0, 0), Block::crop(Crop::Carrot, 7));
    let c = ctx(vec![]);
    let mut e = Entities::new(60);
    let i = spawn(&mut e, MobKind::Rabbit, DVec3::new(0.5, 0.0, 0.5));
    let mut ate = None;
    'ticks: for _ in 0..2000 {
        e.mobs[i].pos = DVec3::new(0.5, 0.0, 0.5);
        let events = e.update(0.05, &w, &c);
        for ev in events {
            if let EntityEvent::AnimalBlock { cell, from, to, .. } = ev {
                ate = Some((cell, from, to));
                break 'ticks;
            }
        }
    }
    let (cell, from, to) = ate.expect("the rabbit eats the carrot");
    assert_eq!((cell, from, to), (IVec3::ZERO, Block::crop(Crop::Carrot, 7), Block::crop(Crop::Carrot, 6)));
    let ticks = e.mobs[i].animal.as_ref().unwrap().more_carrot_ticks;
    assert!((38..=40).contains(&ticks), "{ticks}");
    // Saved, and loaded back; an older save without the field loads 0.
    let text = e.nether_mobs_to_string();
    assert!(text.contains("more_carrot_ticks"));
    let mut back = Entities::new(62);
    back.load_nether_mobs(&text);
    let r = back.mobs.iter().find(|m| m.kind == MobKind::Rabbit).unwrap();
    assert_eq!(r.animal.as_ref().unwrap().more_carrot_ticks, ticks);
    let mut old = Entities::new(63);
    old.load_nether_mobs(&text.replace("more_carrot_ticks", "unknown_key"));
    let r = old.mobs.iter().find(|m| m.kind == MobKind::Rabbit).unwrap();
    assert_eq!(r.animal.as_ref().unwrap().more_carrot_ticks, 0);
    // No griefing, no raid.
    let mut e = Entities::new(61);
    let i = spawn(&mut e, MobKind::Rabbit, DVec3::new(0.5, 0.0, 0.5));
    e.villager_griefing = false;
    for _ in 0..2000 {
        e.mobs[i].pos = DVec3::new(0.5, 0.0, 0.5);
        let events = e.update(0.05, &w, &c);
        assert!(!events.iter().any(|ev| matches!(ev, EntityEvent::AnimalBlock { .. })));
    }
}

/// `ClimbOnTopOfPowderSnowGoal` (1): a rabbit sunk in powder snow jumps and
/// rises 0.2 a tick until it stands on top.
#[test]
fn rabbits_climb_out_of_powder_snow() {
    let snow = crate::world::scaffolding::POWDER_SNOW;
    let mut w = Grid::flat(0);
    for y in 0..3 {
        w.set(IVec3::new(0, y, 0), snow);
    }
    let c = ctx(vec![]);
    let mut e = Entities::new(70);
    let i = spawn(&mut e, MobKind::Rabbit, DVec3::new(0.5, 0.2, 0.5));
    let mut climbed = false;
    for _ in 0..80 {
        e.update(0.05, &w, &c);
        climbed |= e.mobs[i].slot_running(Slot::Own(rabbit::CLIMB));
        if e.mobs[i].pos.y >= 2.99 {
            break;
        }
    }
    assert!(climbed, "the climb goal runs");
    assert!(e.mobs[i].pos.y >= 2.99, "on top of the snow: {}", e.mobs[i].pos.y);
}

/// `LandOnOwnersShoulderGoal` (3): a tame parrot past its 100-tick ride
/// cooldown, touching its owner on the ground, lands on a shoulder; a
/// parrot ordered to sit or an owner in water doesn't take it.
#[test]
fn parrots_land_on_their_owners_shoulder_after_the_cooldown() {
    let w = Grid::flat(0);
    let c = ctx(vec![Target::new(PlayerId(1), DVec3::new(0.5, 0.0, 0.5), true)]);
    let mut e = Entities::new(80);
    let i = spawn(&mut e, MobKind::Parrot, DVec3::new(0.6, 1.0, 0.5));
    tame(&mut e, i, 1);
    // R11f: it lands into the player's shoulder data
    // (`Entities::shoulder_pass`) and leaves the world.
    let mut sh = crate::entity::shoulder::Shoulders::default();
    let mut first = None;
    for t in 0..200 {
        e.mobs[i].pos = DVec3::new(0.6, 1.0, 0.5);
        e.update(0.05, &w, &c);
        e.shoulder_pass(&c.players[0], &mut sh, &mut Vec::new());
        if sh.records[0].is_some() {
            assert!(e.mobs.iter().all(|m| m.kind != MobKind::Parrot));
            first = Some(t);
            break;
        }
    }
    let t = first.expect("perches");
    assert!(t > 100, "after the ride cooldown: {t}");
    let mut e = Entities::new(80);
    let i = spawn(&mut e, MobKind::Parrot, DVec3::new(0.6, 1.0, 0.5));
    tame(&mut e, i, 1);
    e.mobs[i].animal.as_mut().unwrap().sitting = true;
    let mut sh = crate::entity::shoulder::Shoulders::default();
    for _ in 0..200 {
        e.mobs[i].pos = DVec3::new(0.6, 1.0, 0.5);
        e.update(0.05, &w, &c);
        e.shoulder_pass(&c.players[0], &mut sh, &mut Vec::new());
        assert!(sh.is_empty(), "ordered to sit");
    }
}

/// `ParrotWanderGoal` (2), one chance in `reducedTickDelay(120)`, picks a
/// free cell on leaves or a log near the parrot (`getTreePos`) 999 times
/// in 1000, and flies there.
#[test]
fn parrots_wander_to_trees() {
    let mut w = Grid::flat(0);
    w.set(IVec3::new(2, 0, 2), Block::LOG);
    w.set(IVec3::new(2, 1, 2), Block::LEAVES);
    // A player within 32 blocks keeps `noActionTime` at 0, which the
    // stroll needs.
    let c = ctx(vec![Target::new(PlayerId(1), DVec3::new(0.5, 0.0, -9.5), true)]);
    let mut e = Entities::new(90);
    let i = spawn(&mut e, MobKind::Parrot, DVec3::new(0.5, 0.0, 0.5));
    let mut wanted = None;
    for _ in 0..4000 {
        e.update(0.05, &w, &c);
        if e.mobs[i].slot_running(Slot::Own(parrot::WANDER)) {
            wanted = e.mobs[i].parrot_wanted();
            break;
        }
        assert!(e.mobs[i].idle < 5.0);
    }
    assert_eq!(wanted, Some(DVec3::new(2.5, 2.0, 2.5)), "the cell on the leaves");
}

/// Cats are scared off a temptation by a player moving within 6 blocks
/// (`TemptGoal.canScare`), unless it is the cat's selected player.
#[test]
fn cats_are_scared_by_a_moving_tempter_unless_selected() {
    let mut e = Entities::new(95);
    let i = spawn(&mut e, MobKind::Cat, DVec3::new(0.5, 0.0, 0.5));
    let mut t = Target::new(PlayerId(1), DVec3::new(3.5, 0.0, 0.5), true);
    t.held_item = Some(Item::COD);
    assert!(e.mobs[i].cat_tempt_allowed(&t));
    assert!(e.mobs[i].cat_tempt_allowed(&t), "standing still");
    t.pos.x += 0.3;
    assert!(!e.mobs[i].cat_tempt_allowed(&t), "a step scares it");
    e.mobs[i].feline_mut().select_for_test(PlayerId(1));
    assert!(e.mobs[i].cat_tempt_allowed(&t));
    t.pos.x += 0.3;
    assert!(e.mobs[i].cat_tempt_allowed(&t), "not by its selected player");
}

/// The llama's and trader llama's target selectors (`mob::llama`): a trader
/// llama led by its trader takes the trader's attacker
/// (`TraderLlamaDefendWanderingTraderGoal`), and on its own finds a zombie
/// in sight (not a zombified piglin); a llama's `LlamaHurtByTargetGoal`
/// ends after it spits (`didSpit`).
#[test]
fn llama_target_selectors_follow_java() {
    use crate::entity::mob::goals::Foe;
    use crate::entity::mob::llama::Seen;
    let w = Grid::flat(0);
    let c = ctx(vec![Target::new(PlayerId(1), DVec3::new(6.5, 0.0, 0.5), true)]);
    let mut rng = crate::entity::Rng::new(9);
    let mut m = super::Mob::new(MobKind::TraderLlama, DVec3::new(0.5, 0.0, 0.5), 0.0);
    m.uid = 1;
    m.llama_ai_mut().trader_hurt = Some((Foe::Player(PlayerId(1)), 7));
    m.llama_targets(&w, &c, &[], false, true, &mut rng);
    assert_eq!(m.llama_target(), Some(Foe::Player(PlayerId(1))), "defends its trader");
    // The defend goal isn't ended by a spit; a vanished attacker ends it.
    m.llama_ai_mut().did_spit = true;
    m.llama_targets(&w, &c, &[], false, true, &mut rng);
    assert_eq!(m.llama_target(), Some(Foe::Player(PlayerId(1))));
    let seen = |kind| Seen { uid: 2, kind, pos: DVec3::new(4.5, 0.0, 0.5), eye: 1.74, alive: true, tame: false };
    for (kind, wanted) in [(MobKind::Zombie, true), (MobKind::ZombifiedPiglin, false), (MobKind::Pillager, true)] {
        let mut m = super::Mob::new(MobKind::TraderLlama, DVec3::new(0.5, 0.0, 0.5), 0.0);
        m.uid = 1;
        let cands = [seen(kind)];
        for _ in 0..60 {
            m.llama_targets(&w, &ctx(vec![]), &cands, false, true, &mut rng);
        }
        assert_eq!(m.llama_target() == Some(Foe::Mob(2)), wanted, "{kind:?}");
    }
    // A llama's hurt goal: the attacker until it spits.
    let mut m = super::Mob::new(MobKind::Llama, DVec3::new(0.5, 0.0, 0.5), 0.0);
    m.uid = 1;
    m.llama_hurt_by(Foe::Player(PlayerId(1)), 3);
    m.llama_targets(&w, &c, &[], false, true, &mut rng);
    assert_eq!(m.llama_target(), Some(Foe::Player(PlayerId(1))));
    m.llama_ai_mut().did_spit = true;
    m.llama_targets(&w, &c, &[], false, true, &mut rng);
    assert_eq!(m.llama_target(), None, "one spit per provocation");
    // A plain llama doesn't target zombies.
    let cands = [seen(MobKind::Zombie)];
    for _ in 0..60 {
        m.llama_targets(&w, &ctx(vec![]), &cands, false, true, &mut rng);
    }
    assert_eq!(m.llama_target(), None);
}
