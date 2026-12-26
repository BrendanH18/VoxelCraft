//! Removing whole components from captured buckets through the command server.
use super::*;
use voxelcraft::{
    agent::PermissionLevel,
    commands::{LevelRef, PlayerRef, Server},
    entity::sulfur_cube,
    inventory::extra::with_extra,
    nbt::{Compound, Tag},
    rules::GameRules,
};

const DISPENSER: IVec3 = IVec3::new(8, 102, 5);

fn remove(world: &mut World, agent: &mut Agent, entities: &mut Entities, component: &str) {
    let players = vec![PlayerRef { name: "Ada".into(), selected: 0, session: &mut agent.session }];
    let levels = vec![LevelRef { dimension: Dimension::Overworld, world, entities }];
    let rules = GameRules::default();
    let mut server = Server::new(players, Dimension::Overworld, levels, &rules, 7);
    let command = format!(r#"data remove block 8 102 5 Items[0].components."minecraft:{component}""#);
    let reply = server.run(0, PermissionLevel::Owners, &command);
    assert!(reply.errors.is_empty(), "{command} failed: {reply:?}");
}

#[test]
fn player_releases_a_healthy_creature_after_removing_the_whole_component_and_reloading() {
    for kind in [MobKind::Axolotl, MobKind::Tadpole, MobKind::Cod] {
        let (mut world, mut agent, mut entities) = scene(Dimension::Overworld);
        entities.spawn(kind, DVec3::new(5.5, 102.5, 4.));
        let m = &mut entities.mobs[0];
        m.health = 1.125;
        m.flags.set(Flag::Silent, true);
        if kind == MobKind::Axolotl {
            m.aquatic.as_mut().unwrap().variant = 4;
            (m.age, m.baby, m.age_locked) = (-137, true, true);
        }
        if let Some(t) = &mut m.frog {
            (t.age, t.age_locked) = (23_999, true);
        }
        agent.inventory.slots[0] = Some(Stack::new(Item::WATER_BUCKET, 1));
        agent.execute(Command::Place, &mut world, &mut entities, &[]).unwrap();
        assert!(entities.mobs.is_empty(), "{kind:?} wasn't captured");
        let filled = agent.inventory.slots[0].take().unwrap().with_name("Pond").unwrap();
        let mut data = Compound::new();
        data.put("plot", Tag::Long(17));
        let filled = with_extra(filled, |e| e.set_custom_data(data.clone()));
        world.set_block(DISPENSER, redstone_blocks::dispenser(2, false));
        world.chest_mut(DISPENSER).unwrap().slots[0] = Some(filled);
        remove(&mut world, &mut agent, &mut entities, "bucket_entity_data");
        agent.inventory.slots[0] = world.chest_mut(DISPENSER).unwrap().slots[0].take();
        agent.inventory = Inventory::deserialize(&agent.inventory.serialize()).unwrap();
        let edited = agent.inventory.get(0).unwrap();
        assert_eq!(edited.extra.unwrap().custom_data(), Some(data));
        assert!(edited.extra.unwrap().bucket_entity_data.is_none());
        agent.execute(Command::Place, &mut world, &mut entities, &[]).unwrap();
        let [m] = entities.mobs.as_slice() else { panic!("expected one {kind:?}") };
        assert_eq!(m.kind, kind);
        assert_eq!(m.name, filled.name);
        assert!(m.came_from_bucket() && !m.silent() && !m.persistent);
        assert_eq!(m.health, m.max_health(), "{kind:?}");
        if kind == MobKind::Axolotl {
            assert_eq!(m.aquatic.as_ref().unwrap().variant, 4);
            assert_eq!((m.age, m.baby, m.age_locked), (0, false, false));
        }
        if let Some(t) = &m.frog {
            assert_eq!((t.age, t.age_locked), (0, false));
        }
    }
}

#[test]
fn dispenser_respects_independent_cube_component_removals_across_a_pending_release_save() {
    const DATA: &str = "bucket_entity_data";
    const BODY: &str = "sulfur_cube_content";
    for removed in [&[DATA][..], &[BODY], &[DATA, BODY], &[BODY, DATA]] {
        let (mut world, mut agent, mut entities) = scene(Dimension::Overworld);
        entities.spawn(MobKind::SulfurCube, DVec3::ZERO);
        let body = Stack::new(Block::STONE, 1).with_name("Inlay").unwrap();
        let mut data = Compound::new();
        data.put("quarry", Tag::Int(12));
        let body = with_extra(body, |e| e.set_custom_data(data));
        assert!(entities.sulfur_swallow(0, body));
        let m = &mut entities.mobs[0];
        (m.health, m.age, m.age_locked) = (2.375, 317, true);
        let Some(sulfur_cube::Use::Bucketed(filled)) = entities.use_sulfur_cube(0, Some(Stack::new(Item::BUCKET, 1)))
        else {
            panic!("expected to capture an adult cube");
        };
        world.set_block(DISPENSER, redstone_blocks::dispenser(2, false));
        world.chest_mut(DISPENSER).unwrap().slots[0] = Some(filled);
        for component in removed {
            remove(&mut world, &mut agent, &mut entities, component);
        }
        world.set_block(DISPENSER - IVec3::X, redstone_blocks::REDSTONE_BLOCK);
        for _ in 0..5 {
            world.tick_redstone();
        }
        assert_eq!(world.chest(DISPENSER).unwrap().slots[0], Some(Stack::new(Item::BUCKET, 1)));
        world.load_automation(&world.automation_to_string());
        world.tick_automation_entities(&mut entities);
        world.tick_automation_entities(&mut entities);
        let [m] = entities.mobs.as_slice() else { panic!("expected one released cube") };
        assert_eq!(m.kind, MobKind::SulfurCube);
        assert_eq!(m.sulfur_body(), (!removed.contains(&BODY)).then_some(&body), "{removed:?}");
        let expected = if removed.contains(&DATA) { (m.max_health(), 0, false) } else { (2.375, 317, true) };
        assert_eq!((m.health, m.age, m.age_locked), expected, "{removed:?}");
    }
}
