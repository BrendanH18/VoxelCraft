//! Java 26.4.1 GrowingPlantBlock placement, shape changes and survival
//! checks for kelp, cave vines and the two Nether vines. These run on
//! world edits only. Decoration keeps its generation-specific rules.

use glam::IVec3;

use super::World;
use super::block::Block;
use super::nether_biome_blocks::{self as nb, Vine};
use super::overworld_blocks as ob;
use super::plant_ages::{self, Head};
use super::redstone_order::{ShapeUpdate, flags, priority};

/// The state shared by a head and the body it turns into. Cave vines
/// carry their berries through either conversion.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Plant {
    Nether(Vine),
    Overworld(Head),
}

impl Plant {
    pub(super) fn of(b: Block) -> Option<Self> {
        if let Some((vine, _)) = Vine::of(b) {
            return Some(Self::Nether(vine));
        }
        Some(Self::Overworld(match b {
            ob::KELP_PLANT => Head::Kelp,
            ob::CAVE_VINES_PLANT | ob::CAVE_VINES_PLANT_LIT => {
                Head::CaveVines { berries: b == ob::CAVE_VINES_PLANT_LIT }
            }
            _ => plant_ages::head(b)?.0,
        }))
    }

    /// Scheduled ticks match the block type, ignoring age and berries.
    /// Block::base folds kelp and cave vine bodies into their item heads.
    pub(super) fn tick_block(b: Block) -> Option<Block> {
        match b {
            ob::KELP_PLANT => Some(b),
            ob::CAVE_VINES_PLANT | ob::CAVE_VINES_PLANT_LIT => Some(ob::CAVE_VINES_PLANT),
            _ => Self::of(b).map(|_| b.base()),
        }
    }

    fn grows(self) -> IVec3 {
        match self {
            Self::Nether(vine) => vine.grows(),
            Self::Overworld(head) => head.grows(),
        }
    }

    fn body(self) -> Block {
        match self {
            Self::Nether(vine) => vine.plant(),
            Self::Overworld(head) => head.body(),
        }
    }

    fn random_head(self, roll: u64) -> Block {
        match self {
            Self::Nether(vine) => nb::placed_vine(vine.head(0), roll),
            Self::Overworld(head) => plant_ages::placed(head.at(0), roll),
        }
    }

    fn is_segment(self, b: Block) -> bool {
        match self {
            Self::Nether(vine) => vine.is_segment(b),
            Self::Overworld(Head::Kelp) => plant_ages::is_kelp(b),
            Self::Overworld(Head::CaveVines { .. }) => plant_ages::is_cave_vines(b),
        }
    }
}

impl World {
    /// GrowingPlantBlock.getStateForPlacement fills a gap before a loose
    /// end with a body. Only an accepted head placement consumes a roll.
    pub(crate) fn placed_vine_age(&mut self, cell: IVec3, block: Block) -> Result<Block, &'static str> {
        let mut next = self.rng;
        let candidate = if let Some(plant) = Plant::of(block)
            && block != plant.body()
        {
            if self.get_block(cell + plant.grows()).is_some_and(|b| plant.is_segment(b)) {
                plant.body()
            } else {
                plant.random_head(super::noise::splitmix64(&mut next))
            }
        } else {
            block
        };
        if self.get_block(cell) == Some(candidate) {
            return Err("block is unchanged");
        }
        self.rng = next;
        Ok(candidate)
    }

    /// GrowingPlantBlock.canSurvive. A missing chunk is unknown. Outside
    /// build height Java reads void air, including below our bedrock floor.
    pub(super) fn growing_plant_support(&self, p: IVec3, plant: Plant) -> Option<bool> {
        let at = p - plant.grows();
        if !self.contains_y(at.y) {
            return Some(false);
        }
        let support = self.support_block(at)?;
        Some(match plant {
            Plant::Nether(vine) => vine.supported_by(support),
            Plant::Overworld(Head::Kelp) => super::plant_soils::stands_on(ob::KELP, support),
            Plant::Overworld(Head::CaveVines { .. }) => super::plant_soils::supports_cave_vines(support),
        })
    }

    /// GrowingPlantHeadBlock and GrowingPlantBodyBlock.updateShape read
    /// support live. The growth side uses the state carried by the update,
    /// even if that neighbour has since changed again.
    pub(super) fn growing_plant_shape_update(&mut self, p: IVec3, b: Block, plant: Plant, update: ShapeUpdate) {
        let ShapeUpdate { toward, neighbor, flags, limit } = update;
        let growth = plant.grows();
        let body = plant.body();
        let ahead = if toward == -growth {
            if self.growing_plant_support(p, plant) != Some(true) {
                self.schedule_redstone(p, 1, priority::NORMAL);
                None
            } else if b != body {
                // A newly supported head also checks for a continuation.
                self.get_block(p + growth)
            } else {
                None
            }
        } else if toward == growth {
            neighbor.or_else(|| self.get_block(p + growth))
        } else {
            None
        };
        if let Some(ahead) = ahead
            && plant.is_segment(ahead) != (b == body)
        {
            let next = if b == body { plant.random_head(self.roll()) } else { body };
            self.set_block_limited(p, next, flags & !flags::UPDATE_SUPPRESS_DROPS, limit);
        } else if plant == Plant::Overworld(Head::Kelp) {
            self.schedule_water_tick(p);
        }
    }

    /// GrowingPlantBlock.tick breaks just this segment if it still lacks
    /// support. Its removal schedules the next one for the following tick.
    pub(super) fn growing_plant_tick(&mut self, p: IVec3, b: Block, plant: Plant) {
        let support = self.growing_plant_support(p, plant);
        if support == Some(true) {
            return;
        }
        // Java loads a whole vertical column. Our storage chunks can split
        // it while streaming. Wait for the support and, before breaking a
        // body, for the segment that must receive its removal update.
        if support.is_none() || (b == plant.body() && !self.is_loaded(p + plant.grows())) {
            self.schedule_redstone(p, 1, priority::NORMAL);
        } else if self.destroy_block(p, true) {
            self.queue_break_sound(p, b);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::chunk::ChunkData;
    use crate::world::terrain::Generator;
    use std::sync::Arc;

    const AT: IVec3 = IVec3::new(4, 200, 4);
    const PLANTS: [Plant; 4] = [
        Plant::Nether(Vine::Weeping),
        Plant::Nether(Vine::Twisting),
        Plant::Overworld(Head::Kelp),
        Plant::Overworld(Head::CaveVines { berries: true }),
    ];

    fn world() -> World {
        let mut w = World::new_headless(Arc::new(Generator::new(42)), Default::default(), 2);
        for y in w.generator.dimension.chunk_rows() {
            w.insert_chunk(IVec3::new(0, y, 0), Arc::new(ChunkData::Uniform(Block::AIR)), false);
        }
        w
    }

    impl Plant {
        fn head(self, age: u8) -> Block {
            match self {
                Self::Nether(vine) => vine.head(age),
                Self::Overworld(head) => head.at(age),
            }
        }

        fn assert_new_head(self, b: Option<Block>) {
            assert!((0..25).any(|age| Some(self.head(age)) == b), "expected a new head of {self:?}, got {b:?}");
        }

        fn remainder(self) -> Block {
            if self == Self::Overworld(Head::Kelp) { Block::WATER } else { Block::AIR }
        }
    }

    #[test]
    fn shape_updates_read_live_support_and_the_queued_growth_side() {
        for plant in PLANTS {
            let mut w = world();
            let d = plant.grows();
            let head = plant.head(25);
            w.place_by_command(AT, head, true);
            w.set_block(AT + IVec3::X, Block::STONE);
            assert!(!w.redstone_tick_scheduled(AT), "a side change leaves a strict placement alone");

            // The queued neighbour can differ from the cell by the time
            // updateShape runs. Only a message from the growth side uses it.
            w.neighbor_shape_changed(AT, d, head);
            assert_eq!(w.get_block(AT), Some(plant.body()));
            w.neighbor_shape_changed(AT, d, Block::AIR);
            plant.assert_new_head(w.get_block(AT));
            w.neighbor_shape_changed(AT, -d, Block::STONE);
            assert!(w.redstone_tick_scheduled(AT), "the actual support is air");
            w.set_block(AT - d, Block::GLASS);
            w.tick_block_ticks();
            assert!(w.get_block(AT).is_some_and(|b| plant.is_segment(b)));
            assert!(w.take_break_sounds().is_empty());
            assert!(w.drops.is_empty());

            w.place_by_command(AT + d, head, true);
            w.set_block(AT - d, Block::STONE);
            assert_eq!(w.get_block(AT), Some(plant.body()), "a supported head also checks ahead");
        }
    }

    #[test]
    fn survival_checks_ignore_age_and_skip_changed_block_types() {
        for plant in PLANTS {
            let mut w = world();
            let d = plant.grows();
            w.set_block_by_command(AT, plant.head(1));
            assert!(w.redstone_tick_scheduled(AT));
            w.set_block(AT, plant.head(25));
            w.tick_block_ticks();
            assert_eq!(w.get_block(AT), Some(plant.remainder()));
            assert_eq!(w.take_break_sounds(), [(AT, plant.head(25))]);

            // GrowingPlantBlock.tick belongs to the type that scheduled it.
            w.set_block_by_command(AT, plant.head(1));
            w.set_block(AT + d, plant.head(2));
            w.tick_block_ticks();
            assert_eq!(w.get_block(AT), Some(plant.body()), "the old head tick cannot break a body");
            w.set_block(AT - d, Block::STONE);
            w.set_block(AT - d, Block::AIR);
            assert!(w.redstone_tick_scheduled(AT));
            w.set_block(AT + d, Block::AIR);
            let exposed = w.get_block(AT);
            plant.assert_new_head(exposed);
            w.tick_block_ticks();
            assert_eq!(w.get_block(AT), exposed, "the old body tick cannot break a head");
            assert!(w.take_break_sounds().is_empty());
        }
    }

    #[test]
    fn a_head_and_body_can_each_keep_a_check_at_the_same_position() {
        for plant in PLANTS {
            let mut w = world();
            let tip = AT + plant.grows();
            w.set_block_by_command(AT, plant.head(1));
            assert!(w.redstone_tick_scheduled(AT));
            w.set_block(tip, plant.head(2));
            assert_eq!(w.get_block(AT), Some(plant.body()));
            assert!(!w.redstone_tick_scheduled(AT), "the body has no check yet");
            w.neighbor_shape_changed(AT, -plant.grows(), Block::AIR);
            let saved = w.redstone_to_string();
            w.load_redstone(&saved);
            assert!(w.redstone_tick_scheduled(AT), "the body has its own check");
            w.set_block(tip, Block::AIR);
            let exposed = w.get_block(AT).unwrap();
            plant.assert_new_head(Some(exposed));
            assert!(w.redstone_tick_scheduled(AT), "the original head check is still pending");
            w.tick_block_ticks();
            assert_eq!(w.get_block(AT), Some(plant.remainder()));
            assert_eq!(w.take_break_sounds(), [(AT, exposed)]);
        }
    }

    #[test]
    fn a_plant_cannot_attach_outside_build_height() {
        let mut w = world();
        for plant in PLANTS {
            let y = if plant.grows() == IVec3::Y { w.min_y() } else { w.max_y() - 1 };
            let p = AT.with_y(y);
            assert!(!w.redstone_supported(p, plant.head(0)));
            assert!(w.set_block_by_command(p, plant.head(0)));
            assert!(w.redstone_tick_scheduled(p));
            w.tick_block_ticks();
            assert_eq!(w.get_block(p), Some(plant.remainder()));
        }
    }

    /// First cell of a storage chunk in this plant's growth direction.
    fn across_seam(plant: Plant) -> IVec3 {
        AT.with_y(if plant.grows() == IVec3::Y { 0 } else { -1 })
    }

    #[test]
    fn a_pending_check_waits_for_its_support_chunk() {
        use crate::world::chunk::chunk_of;
        for plant in PLANTS {
            let mut w = world();
            let p = across_seam(plant);
            let support = p - plant.grows();
            w.set_block(support, Block::STONE);
            w.set_block(p, plant.head(9));
            w.set_block(support, Block::AIR);
            w.remove_chunk(chunk_of(support));
            w.tick_block_ticks();
            assert_eq!(w.get_block(support), None);
            assert_eq!(w.get_block(p), Some(plant.head(9)));
            assert!(w.redstone_tick_scheduled(p));
            assert!(w.load_chunk_now(chunk_of(support)));
            w.tick_block_ticks();
            assert_eq!(w.get_block(p), Some(plant.remainder()));
        }
    }

    #[test]
    fn a_body_waits_for_its_unloaded_tip_to_receive_the_removal_update() {
        use crate::world::chunk::chunk_of;
        for plant in PLANTS {
            let mut w = world();
            let tip = across_seam(plant);
            let root = tip - plant.grows();
            let support = root - plant.grows();
            w.set_block(support, Block::STONE);
            w.set_block(root, plant.head(8));
            w.set_block(tip, plant.head(9));
            w.set_block(support, Block::AIR);
            w.remove_chunk(chunk_of(tip));
            w.tick_block_ticks();
            assert_eq!(w.get_block(tip), None);
            assert_eq!(w.get_block(root), Some(plant.body()));
            assert!(w.load_chunk_now(chunk_of(tip)));
            w.tick_block_ticks();
            assert_eq!(w.get_block(root), Some(plant.remainder()));
            assert_eq!(w.get_block(tip), Some(plant.head(9)));
            w.tick_block_ticks();
            assert_eq!(w.get_block(tip), Some(plant.remainder()));
        }
    }

    #[test]
    fn pending_heads_and_bodies_survive_unload_save_and_inactive_chunks() {
        use crate::world::chunk::chunk_of;
        use crate::world::storage::{LevelInfo, Storage};

        let mut w = world();
        let cases = std::array::from_fn::<_, 4, _>(|i| (PLANTS[i], AT + 3 * i as i32 * IVec3::X));
        for (plant, p) in cases {
            for root in [p, p + IVec3::X] {
                w.set_block(root - plant.grows(), Block::STONE);
                w.set_block(root, plant.head(17));
            }
            w.set_block(p + plant.grows(), plant.head(18));
            for root in [p, p + IVec3::X] {
                w.set_block(root - plant.grows(), Block::AIR);
            }
            assert!(!w.redstone_tick_scheduled(p + plant.grows()), "the tip still has its body");
        }
        let chunk = chunk_of(AT);
        w.remove_chunk(chunk);
        w.tick_block_ticks();
        let dir = std::env::temp_dir().join(format!("voxelcraft-growing-plant-ticks-{}", std::process::id()));
        let storage = Storage::new(&dir);
        let props = [("redstone".to_owned(), w.redstone_to_string())].into();
        storage.save(&LevelInfo { seed: 42, player: None, props }, &w.modified_chunks()).unwrap();
        drop(w);

        let level = storage.load_level().unwrap();
        let mut back = World::new_headless(Arc::new(Generator::new(level.seed)), storage.load_chunks().unwrap(), 2);
        back.load_redstone(&level.props["redstone"]);
        std::fs::remove_dir_all(dir).unwrap();
        back.tick_block_ticks();
        assert_eq!(back.get_block(AT), None);
        assert!(back.load_chunk_now(chunk));
        back.set_simulation_players([]);
        back.tick_block_ticks();
        for (plant, p) in cases {
            assert_eq!(back.get_block(p), Some(plant.body()));
            assert_eq!(back.get_block(p + IVec3::X), Some(plant.head(17)));
            assert!(back.redstone_tick_scheduled(p) && back.redstone_tick_scheduled(p + IVec3::X));
        }
        back.set_simulation_players([AT.as_dvec3()]);
        back.tick_block_ticks();
        for (plant, p) in cases {
            assert_eq!(back.get_block(p), Some(plant.remainder()));
            assert_eq!(back.get_block(p + IVec3::X), Some(plant.remainder()));
            assert_eq!(back.get_block(p + plant.grows()), Some(plant.head(18)));
        }
        back.tick_block_ticks();
        for (plant, p) in cases {
            assert_eq!(back.get_block(p + plant.grows()), Some(plant.remainder()));
        }
        assert_eq!(back.take_break_sounds().len(), cases.len() * 3);
    }

    #[test]
    fn vine_checks_follow_the_live_shape_of_a_shulker_lid() {
        use crate::world::shulker_box::{Dir, State, block};
        use crate::world::vibration::GameEvent;

        let mut w = world();
        w.set_entity_listeners(true);
        w.set_block(AT, block(State { colour: None, facing: Dir::East }));
        for vine in Vine::ALL {
            w.set_block(AT + vine.grows(), vine.head(12));
        }
        for close in [true, false] {
            w.set_shulker_viewers(&[AT]);
            w.tick_shulker_boxes();
            for vine in Vine::ALL {
                let p = AT + vine.grows();
                assert_eq!(w.get_block(p), Some(vine.head(12)));
                assert!(w.redstone_tick_scheduled(p));
            }
            if close {
                w.set_shulker_viewers(&[]);
                w.tick_shulker_boxes();
            }
            w.tick_block_ticks();
            for vine in Vine::ALL {
                assert_eq!(w.get_block(AT + vine.grows()), Some(if close { vine.head(12) } else { Block::AIR }));
            }
            let events = w.take_entity_game_events();
            let destroyed = events.iter().filter(|e| e.event == GameEvent::BlockDestroy).count();
            assert_eq!(destroyed, if close { 0 } else { 2 });
            assert_eq!(w.take_break_sounds().len(), destroyed);
        }
    }

    #[test]
    fn kelp_cannot_attach_to_magma_and_leaves_water_and_drops_behind() {
        use crate::item::Item;

        let mut w = world();
        let floor = AT - IVec3::Y;
        let tip = AT + IVec3::Y;
        w.set_block(floor, Block::SAND);
        w.set_block(AT, Head::Kelp.at(12));
        w.set_block(tip, Head::Kelp.at(13));
        w.set_block(floor, Block::MAGMA);
        assert!(w.redstone_tick_scheduled(AT));
        w.set_block(floor, Block::STONE);
        w.tick_block_ticks();
        assert_eq!(w.get_block(AT), Some(ob::KELP_PLANT));
        assert!(w.drops.is_empty());

        w.set_block(floor, Block::MAGMA);
        for (i, p) in [AT, tip].into_iter().enumerate() {
            assert!(w.get_block(p).is_some_and(plant_ages::is_kelp));
            w.tick_block_ticks();
            assert_eq!(w.get_block(p), Some(Block::WATER));
            assert_eq!(w.drops.iter().filter(|(_, s)| s.item == Item::from_block(ob::KELP)).count(), i + 1);
        }
    }

    #[test]
    fn changing_berries_preserves_pending_head_and_body_checks() {
        for lit in [ob::CAVE_VINES_PLANT_LIT, Head::CaveVines { berries: true }.at(9)] {
            let mut w = world();
            let unlit = plant_ages::with_berries(lit, false).unwrap();
            w.place_by_command(AT, unlit, true);
            w.neighbor_shape_changed(AT, IVec3::Y, Block::AIR);
            assert!(w.apply_bone_meal(AT));
            assert_eq!(w.get_block(AT), Some(lit));
            assert!(w.redstone_tick_scheduled(AT));
            w.tick_block_ticks();
            assert_eq!(w.get_block(AT), Some(Block::AIR));
            assert_eq!(w.take_break_sounds(), [(AT, lit)]);
        }
    }

    #[test]
    fn copying_a_head_preserves_its_check_and_replacing_it_allows_another_timer() {
        use crate::world::redstone::CopiedTicks;

        for plant in PLANTS {
            let mut w = world();
            let to = AT + IVec3::X;
            let head = plant.head(19);
            w.set_block_by_command(AT, head);
            let mut copy = CopiedTicks::default();
            copy.capture(&w, AT, to, head);
            w.place_by_command(to, head, true);
            copy.apply(&mut w);
            assert!(w.redstone_tick_scheduled(to));

            let full = crate::world::composter::state(7);
            w.set_block(AT, full);
            assert!(w.redstone_tick_scheduled(AT));
            w.tick_block_ticks();
            assert_eq!(w.get_block(AT), Some(full));
            assert_eq!(w.get_block(to), Some(plant.remainder()));
            assert!(w.redstone_tick_scheduled(AT));
        }
    }

    #[test]
    fn a_side_update_queues_only_the_water_in_the_kelp_cell() {
        for kelp in [ob::KELP_PLANT, Head::Kelp.at(19)] {
            let mut w = world();
            w.place_by_command(AT, kelp, true);
            assert_eq!(w.active_fluids(), 0);
            w.neighbor_shape_changed(AT, IVec3::X, Block::STONE);
            assert!(!w.redstone_tick_scheduled(AT));
            assert_eq!(w.fluid_ticks_to_string(), format!("w{},{},{}", AT.x, AT.y, AT.z));
        }
    }
}
