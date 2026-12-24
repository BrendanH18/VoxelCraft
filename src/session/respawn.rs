//! A respawn belongs to one level, even if its owner or the world spawn
//! moves. Old saves imply the Overworld for beds and points, the Nether
//! for anchors. A removed level keeps its key, but cannot supply terrain.

use glam::{DVec3, IVec3};

use super::{BED_SEARCH_REACH, DEFAULT_SPAWN_YAW, PersonalSpawn, PlayerSession};
use crate::world::terrain::Dimension;
use crate::world::{World, colour_blocks::straw_bed, custom_dimension, dismount, storage, utilities};

/// A saved key that cannot be resolved is distinct from an omitted key.
/// Never substitute a dimension with similar rules for a missing one.
#[derive(Debug)]
pub enum SpawnDimension {
    Known(Dimension),
    Missing(Box<str>),
}

impl SpawnDimension {
    pub fn from_save(name: &str) -> Option<Self> {
        let level = if name.starts_with("minecraft:") { Dimension::from_id(name) } else { Dimension::from_name(name) };
        if let Some(level) = level {
            return Some(Self::Known(level));
        }
        (name.len() <= custom_dimension::MAX_ID && storage::valid_custom_dimension_id(name))
            .then(|| Self::Missing(name.into()))
    }
}

/// The angle saved alongside either kind of spawn. Older saves face south.
pub fn parse_spawn_angle(text: Option<&str>) -> [f32; 2] {
    let parsed = text.and_then(|t| {
        let (yaw, pitch) = t.split_once(',')?;
        let (yaw, pitch) = (yaw.trim().parse::<f32>().ok()?, pitch.trim().parse::<f32>().ok()?);
        (yaw.is_finite() && pitch.is_finite()).then_some([yaw, pitch.clamp(-90.0, 90.0)])
    });
    parsed.unwrap_or([0.0; 2])
}

/// `BlockPosArgument.getSpawnablePos` checks coordinate limits, not build
/// height or whether a second level's chunks happen to be loaded.
pub fn spawnable(p: IVec3) -> bool {
    let horizontal = -30_000_000..30_000_000;
    horizontal.contains(&p.x) && horizontal.contains(&p.z) && (-20_000_000..20_000_000).contains(&p.y)
}

impl PlayerSession {
    fn spawn_cell(&self) -> Option<IVec3> {
        self.spawn_anchor.or(self.spawn_bed).or(self.spawn_point)
    }

    fn implied_spawn_dimension(&self) -> Option<Dimension> {
        if self.spawn_anchor.is_some() {
            Some(Dimension::Nether)
        } else {
            self.spawn_bed.or(self.spawn_point).map(|_| Dimension::Overworld)
        }
    }

    /// The personal destination, if its level is available in this world.
    pub fn personal_spawn_dimension(&self) -> Option<Dimension> {
        let implied = self.implied_spawn_dimension()?;
        match self.spawn_dimension {
            Some(SpawnDimension::Known(d)) => Some(d),
            Some(SpawnDimension::Missing(_)) => None,
            None => Some(implied),
        }
    }

    pub fn respawn_dimension(&self, world_spawn_dimension: Dimension) -> Dimension {
        self.personal_spawn_dimension().unwrap_or(world_spawn_dimension)
    }

    /// Omit the key when the original three coordinate fields fully specify
    /// the destination. Preserve a removed pack's key for its next load.
    pub fn saved_spawn_dimension(&self) -> Option<&str> {
        let implied = self.implied_spawn_dimension()?;
        match &self.spawn_dimension {
            Some(SpawnDimension::Known(d)) if *d != implied => Some(d.name()),
            Some(SpawnDimension::Missing(name)) => Some(name),
            _ => None,
        }
    }

    /// Read after the coordinates. Malformed data must not turn a custom
    /// anchor into permission to consume a block at the same Nether cell.
    pub fn restore_spawn_dimension(&mut self, name: Option<&str>) {
        let Some(cell) = self.spawn_cell() else { return };
        self.spawn_dimension = name.and_then(SpawnDimension::from_save);
        if !spawnable(cell) || (name.is_some() && self.spawn_dimension.is_none()) {
            self.clear_spawn();
        }
    }

    pub fn clear_spawn(&mut self) {
        self.spawn_bed = None;
        self.spawn_anchor = None;
        self.spawn_point = None;
        self.spawn_dimension = None;
        self.spawn_angle = [0.0; 2];
    }

    pub fn set_spawn_point(&mut self, dimension: Dimension, pos: IVec3, angle: [f32; 2]) {
        self.clear_spawn();
        self.spawn_point = Some(pos);
        self.spawn_dimension = Some(SpawnDimension::Known(dimension));
        self.spawn_angle = angle;
    }

    /// `ServerPlayer.setRespawnPosition` updates the angle on every use,
    /// but only tells the player when the location changed.
    pub fn set_spawn_bed(&mut self, dimension: Dimension, foot: IVec3) -> bool {
        let changed = self.spawn_cell() != Some(foot) || self.personal_spawn_dimension() != Some(dimension);
        self.clear_spawn();
        self.spawn_bed = Some(foot);
        self.spawn_dimension = Some(SpawnDimension::Known(dimension));
        self.spawn_angle = self.look_angle();
        changed
    }

    pub fn set_spawn_anchor(&mut self, dimension: Dimension, pos: IVec3) -> bool {
        // RespawnConfig.isSamePosition compares the GlobalPos, even for a
        // point forced by a command. Clicking it must not unforce it.
        if self.spawn_cell() == Some(pos) && self.personal_spawn_dimension() == Some(dimension) {
            return false;
        }
        self.clear_spawn();
        self.spawn_anchor = Some(pos);
        self.spawn_dimension = Some(SpawnDimension::Known(dimension));
        true
    }

    /// Every player waits for the same columns before checking a block.
    /// A command can name a bed and a block can change since it was used.
    pub fn respawn_ground(&self, dimension: Dimension) -> Option<(IVec3, i32)> {
        if self.personal_spawn_dimension()? != dimension {
            return None;
        }
        self.spawn_cell().map(|p| (p, BED_SEARCH_REACH))
    }

    /// The pitch for an arrival which moves an existing body, including
    /// the one already replaced on the other side of a dimension change.
    pub fn take_respawn_pitch(&mut self) -> f32 {
        std::mem::take(&mut self.respawn_pitch)
    }

    /// Sets the angle that the next respawn or arrival will take.
    pub fn prepare_spawn_angle(&mut self, [yaw, pitch]: [f32; 2]) -> f32 {
        let (yaw, pitch) = crate::agent::command::from_java_rotation(f64::from(yaw), f64::from(pitch));
        self.respawn_pitch = pitch;
        yaw
    }

    /// Inspect the bed or forced point, as for the original single-level
    /// respawn. A death can also consume a charge via [`Self::resolve_spawn`].
    pub fn personal_spawn(&mut self, world: &World) -> PersonalSpawn {
        self.find_spawn(world, true)
    }

    /// `ServerPlayer.findRespawnPositionAndUseSpawnBlock`. A successful
    /// death consumes one charge. A living traveller neither consumes a
    /// charge nor forgets a blocked spawn. A missing level does neither.
    pub fn resolve_spawn(&mut self, world: &mut World, death: bool) -> PersonalSpawn {
        if death
            && self.spawn_point.is_none()
            && let Some((anchor, _)) = self.respawn_ground(world.generator.dimension)
            && world.get_block(anchor).and_then(utilities::anchor_charges).is_some()
        {
            self.respawn_pitch = 0.0;
            return self.checked_spawn(world.use_anchor_respawn(anchor), true);
        }
        self.find_spawn(world, death)
    }

    fn find_spawn(&mut self, world: &World, death: bool) -> PersonalSpawn {
        self.respawn_pitch = 0.0;
        let Some((pos, _)) = self.respawn_ground(world.generator.dimension) else {
            return PersonalSpawn { position: None, yaw: DEFAULT_SPAWN_YAW, missing_bed: false };
        };
        let at = self.at_spawn(world, pos);
        self.checked_spawn(at, death)
    }

    fn checked_spawn(&mut self, at: Option<(DVec3, f32)>, death: bool) -> PersonalSpawn {
        if let Some((position, yaw)) = at {
            return PersonalSpawn { position: Some(position), yaw, missing_bed: false };
        }
        if death {
            self.clear_spawn();
        }
        PersonalSpawn { position: None, yaw: DEFAULT_SPAWN_YAW, missing_bed: true }
    }

    fn at_spawn(&mut self, world: &World, pos: IVec3) -> Option<(DVec3, f32)> {
        // The recorded coordinate selects the level and cell. The block
        // there now determines how to stand up and whether to use fuel.
        let block = world.block_or_void(pos)?;
        let forced = self.spawn_point.is_some();
        if utilities::anchor_charges(block).is_some() && world.generator.dimension.respawn_anchor_works() {
            if !forced {
                return world.anchor_respawn(pos);
            }
            // A forced anchor need not be charged and never spends a charge.
            let at = utilities::anchor::stand_up(world, pos)?;
            return Some((at, dismount::look_at_bed(at, pos)));
        }
        let straw = straw_bed::decode(block.0);
        if (block.is_bed() || straw.is_some())
            && world.generator.dimension.can_respawn_at_bed(straw.is_some(), world.sky_darken())
        {
            if self.spawn_bed.is_some() && (block.is_bed_head() || straw.is_some_and(|(_, head)| head)) {
                return None;
            }
            return stand_by_bed(world, pos, self.spawn_angle[0]);
        }
        if !forced {
            return None;
        }
        let top = world.block_or_void(pos + IVec3::Y)?;
        // Block.isPossibleToRespawnInThis uses BlockState.isSolid().
        // A sign counts as solid there, a ladder does not.
        if [block, top].into_iter().any(|b| crate::world::solid::is_solid(b) || b.is_fluid()) {
            return None;
        }
        let yaw = self.prepare_spawn_angle(self.spawn_angle);
        Some((pos.as_dvec3() + DVec3::new(0.5, 0.1, 0.5), yaw))
    }
}

/// VoxelCraft keeps the foot for a used bed. A command may name either
/// half. Check that the pair is still together before standing by its head.
fn stand_by_bed(world: &World, pos: IVec3, yaw: f32) -> Option<(DVec3, f32)> {
    let half = world.get_block(pos)?;
    let straw = straw_bed::decode(half.0);
    let (head, facing) = if let Some((facing, is_head)) = straw {
        let foot = if is_head { pos - facing.offset() } else { pos };
        let head = foot + facing.offset();
        if world.get_block(foot)? != straw_bed::half(facing, false)
            || world.get_block(head)? != straw_bed::half(facing, true)
        {
            return None;
        }
        (head, facing)
    } else {
        let other = world.bed_partner(pos, half)?;
        let orientation = if half.is_bed_head() {
            dismount::bed_orientation(other, pos)?
        } else {
            dismount::bed_orientation(pos, other)?
        };
        if crate::world::bed_facing::facing(world.get_block(other)?).is_some_and(|f| f != orientation.1) {
            return None;
        }
        orientation
    };
    dismount::bed_stand_up(world, head, facing, yaw)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::block::Facing;

    #[test]
    fn either_straw_bed_half_requires_a_matching_pair() {
        let mut world = crate::world::lighting::flat_test_world([glam::IVec2::ZERO], 63);
        let foot = IVec3::new(8, 64, 8);
        let head = foot + IVec3::X;
        world.set_block(foot, straw_bed::half(Facing::East, false));
        world.set_block(head, straw_bed::half(Facing::East, true));
        let beside = stand_by_bed(&world, foot, 0.0).unwrap();
        assert_eq!(stand_by_bed(&world, head, 0.0), Some(beside));
        world.set_block(head, straw_bed::half(Facing::South, true));
        assert_eq!(stand_by_bed(&world, foot, 0.0), None);
        assert_eq!(stand_by_bed(&world, head, 0.0), None);
    }
}
