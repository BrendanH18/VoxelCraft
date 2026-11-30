//! v1.0 second gap round R12c: the dragon's breath is `indirect_magic`,
//! which `#bypasses_wolf_armor` lists, so a wolf's armor doesn't absorb it.

use glam::DVec3;

use super::BreathCloud;
use crate::entity::{Ctx, Entities, MobKind, PlayerId};
use crate::inventory::Stack;
use crate::item::Item;

fn ctx() -> Ctx {
    Ctx {
        spawn_light: crate::simulation::lighting::SpawnLight::NIGHT,
        players: Vec::new(),
        daylight: 0.0,
        spawning: false,
        raining: false,
        dimension: crate::world::terrain::Dimension::End,
    }
}

#[test]
fn the_breath_bypasses_wolf_armor() {
    let mut e = Entities::new(5);
    let centre = DVec3::new(0.5, 10.0, 0.5);
    e.wild_dragons.clouds.push(BreathCloud::new(centre, 3.0, 0.0, 100, 6.0));
    for dx in [1.0, -1.0] {
        e.spawn(MobKind::Wolf, centre + DVec3::X * dx);
    }
    e.ensure_mob_ids();
    for m in &mut e.mobs {
        m.animal.as_mut().unwrap().owner = Some(PlayerId::HOST);
        m.health = 40.0;
        m.on_ground = false;
    }
    let armor = e.use_wolf_armor(0, Some(Stack::new(Item::WOLF_ARMOR, 1)), PlayerId::HOST, false);
    assert!(armor.is_some());
    for _ in 1..=20 {
        let mut events = Vec::new();
        assert!(e.wild_dragons.clouds[0].tick(&ctx(), &mut events));
        e.breath_on_mobs(&mut events);
    }
    // The armored wolf loses the 6 as the bare one does; the armor is unworn.
    assert_eq!(e.mobs[0].health, 34.0);
    assert_eq!(e.mobs[1].health, 34.0);
    assert_eq!(e.mobs[0].wolf_armor.as_ref().unwrap().armor.unwrap().damage, 0);
}
