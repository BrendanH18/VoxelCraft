use super::*;
use voxelcraft::{content::chorus, entity::MobWorld, physics::BlockSource, player::SHAPE};

#[test]
fn chorus_uses_the_first_landing_and_checks_both_floor_and_body() {
    with_tags(
        "chorus",
        &[
            ("block/entities_can_teleport_to", &["dirt", "poppy", "sand"]),
            ("block/consumable_does_not_teleport_to", &["sand", "torch"]),
        ],
        |pack| {
            let mut w = world();
            let p = IVec3::new(7, 1, 7);
            let target = DVec3::new(7.5, 5.25, 7.5);
            let land = |w: &World| chorus::random_teleport(w, target, SHAPE, &|_, _| false).map(|to| to.y);
            assert_eq!(land(&w), (!pack).then_some(1.25), "stone removed");
            w.set_block(p - IVec3::Y, Block::DIRT);
            assert_eq!(land(&w), Some(1.25));
            w.set_block(p, Block::POPPY);
            assert_eq!(land(&w), Some(if pack { 2.25 } else { 1.25 }), "a new non-solid floor");
            w.set_block(p, Block::TORCH);
            assert_eq!(land(&w), (!pack).then_some(1.25), "body intersects a forbidden torch");
            w.set_block(p, Block::WATER);
            assert_eq!(land(&w), None);
            w.set_block(p, Block::AIR);
            assert_eq!(chorus::random_teleport(&w, target, SHAPE, &|_, _| true), None, "another entity");
            w.set_block(p, Block::SAND);
            assert_eq!(land(&w), (!pack).then_some(2.25), "no retry below a forbidden landing");
        },
    );
}

/// Every random destination has the same supporting surface.
struct Floor(Block);

impl BlockSource for Floor {
    fn block(&self, p: IVec3) -> Option<Block> {
        Some(if p.y <= 0 { self.0 } else { Block::AIR })
    }
}

impl MobWorld for Floor {
    fn loaded(&self, _: IVec3) -> bool {
        true
    }
    fn surface(&self, _: i32, _: i32) -> Option<i32> {
        Some(0)
    }
    fn exposed(&self, p: IVec3) -> bool {
        p.y > 0
    }
}

#[test]
fn enderman_landing_and_shulker_attachment_obey_their_own_avoidance() {
    with_tags(
        "avoidance",
        &[("block/enderman_does_not_teleport_to", &["stone"]), ("block/shulker_does_not_teleport_to", &["dirt"])],
        |pack| {
            let mut c = ctx();
            c.players[0].targetable = false;
            c.daylight = 0.;
            for (base, enderman, shulker) in
                [(Block::BEDROCK, pack, pack), (Block::STONE, !pack, true), (Block::DIRT, true, !pack)]
            {
                let floor = Floor(base);
                let mut e = Entities::new(5);
                let pos = DVec3::new(0.5, 7., 0.5);
                e.spawn(K::Enderman, pos);
                e.mobs[0].teleport_pending = true;
                e.update(0.05, &floor, &c);
                assert_eq!(e.mobs[0].pos.distance(pos) > 2., enderman, "enderman {base:?}");
                let mut e = Entities::new(5);
                e.spawn(K::Shulker, pos);
                e.mobs[0].persistent = true;
                for _ in 0..40 {
                    e.update(0.05, &floor, &c);
                }
                assert_eq!(e.mobs[0].pos.y, if shulker { 1. } else { pos.y }, "shulker {base:?}");
            }
        },
    );
}

#[test]
fn a_cat_leaves_its_morning_gift_where_it_is_allowed_to_land() {
    with_tags("cat", &[("block/cat_does_not_teleport_to", &["stone", "#beds"])], |pack| {
        let mut w = world();
        let bed = IVec3::new(14, 1, 14);
        w.set_block(bed - IVec3::X, Block::BED_FOOT);
        w.set_block(bed, Block::BED_HEAD);
        let mut gifts = 0;
        let mut moved = 0;
        for seed in 30..42 {
            let mut e = Entities::new(seed);
            let mut c = ctx();
            c.players[0].pos = bed.as_dvec3() + DVec3::new(0.5, 0.6, 0.5);
            c.players[0].sleeping = true;
            e.spawn(K::Cat, bed.as_dvec3() + DVec3::new(-3.5, 0., 2.5));
            e.mobs[0].animal.as_mut().unwrap().owner = Some(PlayerId::HOST);
            for t in 0..200 {
                c.players[0].sleep_ticks = t;
                e.update(0.05, &w, &c);
            }
            let before = e.mobs[0].pos;
            e.cat_morning_gifts(PlayerId::HOST, c.players[0].pos);
            c.players[0].sleeping = false;
            for _ in 0..6 {
                e.update(0.05, &w, &c);
                if !e.items.is_empty() {
                    gifts += 1;
                    moved += usize::from(e.mobs[0].pos.distance(before) > 2.);
                    break;
                }
            }
        }
        assert!(gifts > 0);
        assert_eq!(moved > 0, !pack, "{moved} long moves on {gifts} gifts");
    });
}
