//! v1.0 second gap round R11e: foxes, turtles, pandas, fish and squid on the
//! shared goal selector.
use super::registered::{Slot, table};
use super::selector::{JUMP, LOOK, MOVE};
use super::{MobKind, fish, fox, panda_ai, turtle};
use crate::entity::mob::goals::{self, Goal as G};

/// One registration: priority, flags, every tick, interruptable, and what
/// it is (a table goal by its `Goal`, an own goal, a look goal, the float).
#[derive(Debug, PartialEq)]
enum What {
    Table(&'static str),
    Own(u8),
    Look(u8),
    Float,
}

fn regs(kind: MobKind) -> Vec<(u8, u8, bool, bool, What)> {
    table(kind)
        .unwrap()
        .iter()
        .map(|r| {
            let what = match r.slot {
                Slot::Table(i) => What::Table(match goals::table(kind)[i as usize].goal {
                    G::Panic => "panic",
                    G::Breed => "breed",
                    G::Tempt => "tempt",
                    G::Avoid(_) => "avoid",
                    G::FollowParent => "follow parent",
                    G::Stroll => "stroll",
                    G::LayEgg => "lay egg",
                    G::GoToWater => "go to water",
                    other => panic!("{kind:?}: unexpected {other:?}"),
                }),
                Slot::Own(i) => What::Own(i),
                Slot::Look(i) => What::Look(i),
                Slot::Float => What::Float,
                other => panic!("{kind:?}: unexpected {other:?}"),
            };
            (r.spec.priority, r.spec.flags, r.spec.every_tick, r.spec.interruptable, what)
        })
        .collect()
}

/// Each table is Java 26.3's `registerGoals`, in registration order, with
/// each goal's priority, `setFlags`, `requiresUpdateEveryTick` and
/// `isInterruptable`.
#[test]
fn r11e_tables_follow_javas_registration() {
    use What::{Float, Look, Own, Table as T};
    let (m, l, j) = (MOVE, LOOK, JUMP);
    assert_eq!(
        regs(MobKind::Fox),
        vec![
            (0, j, true, true, Own(fox::FLOAT)),
            (0, j, true, true, Own(fox::CLIMB)),
            (1, l | j | m, false, true, Own(fox::FACEPLANT)),
            (2, m, false, true, T("panic")),
            (3, m | l, false, true, T("breed")),
            (4, m, false, true, T("avoid")),
            (4, m, false, true, T("avoid")),
            (4, m, false, true, T("avoid")),
            (5, m | l, false, true, Own(fox::STALK)),
            (6, m | j, false, false, Own(fox::POUNCE)),
            (6, m, false, true, Own(fox::SHELTER)),
            (7, m | l, true, true, Own(fox::MELEE)),
            (7, m | l | j, false, true, Own(fox::SLEEP)),
            (8, 0, false, true, T("follow parent")),
            (9, m, false, true, Own(fox::VILLAGE)),
            (10, m | j, true, true, Own(fox::BERRIES)),
            (10, j | m, false, true, Own(fox::LEAP)),
            (11, m, false, true, T("stroll")),
            (11, m, false, true, Own(fox::ITEMS)),
            (12, l, false, true, Look(0)),
            (13, m | l, false, true, Own(fox::PERCH)),
        ]
    );
    // The fox's three avoid goals: players, wolves, polar bears.
    let avoided: Vec<_> = goals::table(MobKind::Fox)
        .iter()
        .filter_map(|e| match e.goal {
            G::Avoid(a) => Some((a.what, a.dist, a.walk, a.sprint)),
            _ => None,
        })
        .collect();
    use goals::Avoided as A;
    assert_eq!(avoided, vec![(A::Player, 16.0, 1.6, 1.4), (A::Wolf, 8.0, 1.6, 1.4), (A::PolarBear, 8.0, 1.6, 1.4)]);
    assert_eq!(
        regs(MobKind::Turtle),
        vec![
            (0, m, false, true, Own(turtle::PANIC)),
            (1, m | l, false, true, T("breed")),
            (1, m | j, true, true, T("lay egg")),
            (2, m | l, false, true, T("tempt")),
            (3, m | j, true, true, T("go to water")),
            (4, 0, false, true, Own(turtle::GO_HOME)),
            (7, 0, false, true, Own(turtle::TRAVEL)),
            (8, l, false, true, Look(0)),
            (9, m, false, true, Own(turtle::STROLL)),
        ]
    );
    assert_eq!(
        regs(MobKind::Panda),
        vec![
            (0, j, true, true, Float),
            (2, m, false, true, T("panic")),
            (2, m | l, false, true, T("breed")),
            (3, m | l, true, true, Own(panda_ai::ATTACK)),
            (4, m | l, false, true, T("tempt")),
            (6, m, false, true, T("avoid")),
            (6, m, false, true, T("avoid")),
            (7, m, false, true, Own(panda_ai::SIT)),
            (8, 0, false, true, Own(panda_ai::LIE)),
            (8, 0, false, true, Own(panda_ai::SNEEZE)),
            (9, l, false, true, Look(0)),
            (10, m | l, true, true, Look(1)),
            (12, m | l | j, false, false, Own(panda_ai::ROLL)),
            (13, 0, false, true, T("follow parent")),
            (14, m, false, true, T("stroll")),
        ]
    );
    for kind in [MobKind::Cod, MobKind::Salmon, MobKind::TropicalFish] {
        assert_eq!(
            regs(kind),
            vec![
                (0, m, false, true, Own(fish::PANIC)),
                (2, m, false, true, T("avoid")),
                (4, m, false, true, Own(fish::SWIM)),
                (5, 0, false, true, Own(fish::FLOCK)),
            ],
            "{kind:?}"
        );
    }
    // The pufferfish's flagless puff goal (1) runs in R16b's upkeep.
    assert_eq!(
        regs(MobKind::Pufferfish),
        vec![
            (0, m, false, true, Own(fish::PANIC)),
            (2, m, false, true, T("avoid")),
            (4, m, false, true, Own(fish::SWIM))
        ]
    );
    for kind in [MobKind::Squid, MobKind::GlowSquid] {
        assert_eq!(
            regs(kind),
            vec![(0, 0, false, true, Own(fish::SQUID_MOVE)), (1, 0, true, true, Own(fish::SQUID_FLEE))],
            "{kind:?}"
        );
    }
    // The look goals: the fox's `FoxLookAtPlayerGoal(24)`, the turtle's
    // `LookAtPlayerGoal(8)`, the panda's `PandaLookAtPlayerGoal(6)` and
    // `RandomLookAroundGoal`.
    for kind in [MobKind::Fox, MobKind::Turtle, MobKind::Panda] {
        for (i, (priority, moves, every)) in super::Mob::look_goal_traits(kind).into_iter().enumerate() {
            let r = table(kind).unwrap().iter().find(|r| r.slot == Slot::Look(i as u8)).unwrap();
            assert_eq!((r.spec.priority, r.spec.every_tick), (priority, every), "{kind:?}");
            assert_eq!(r.spec.flags, if moves { MOVE | LOOK } else { LOOK }, "{kind:?}");
        }
    }
}
