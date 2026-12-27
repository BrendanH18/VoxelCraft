//! Validated block placement; input/presentation and other item uses stay in adapters.
use super::PlayerSession;
use crate::item::Item;
use crate::{
    entity::PlayerId,
    inventory::{HOTBAR_SLOTS, Stack},
    player::Player,
    world::{
        World,
        block::{Block, Facing, RenderKind},
        colour_blocks::{self as cb, candle, straw_bed},
        overworld_blocks as ob, petals, slab_stair_states as ss, waterlog,
    },
};
use glam::{DVec3, IVec3};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Block,
    Bed,
    Door,
    Ladder,
    CombinedSlab,
}

/// What Java's `BlockPlaceContext` gives `getStateForPlacement`: where the
/// player clicked and how they were facing. Family placement rules
/// (slab halves, stair halves, door hinges, button faces, waterlogging)
/// read it instead of re-deriving the raycast.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlaceContext {
    /// The clicked cell and the block in it.
    pub clicked: IVec3,
    pub clicked_block: Block,
    /// Outward normal of the clicked face (Java's `getClickedFace`).
    pub face: IVec3,
    /// The click point relative to the clicked cell's minimum corner, each
    /// axis in 0..=1 (Java's `getClickLocation` minus the clicked position).
    pub click: DVec3,
    /// The cell the block goes into: the clicked cell when it is replaceable
    /// or the held slab merges into it, otherwise the cell across `face`.
    pub at: IVec3,
    /// The horizontal direction the player looks along (Java's
    /// `getHorizontalDirection`). Opposite to the legacy `Facing::toward`,
    /// which gives the front facing back at the player.
    pub facing: Facing,
    /// The player's unit look vector (Java's `getNearestLookingDirections`).
    pub look: glam::Vec3,
    pub sneaking: bool,
}

#[cfg(test)]
impl PlaceContext {
    /// A player looking north clicks the middle of `face` of a stone at the
    /// origin.
    pub(crate) fn clicking(face: IVec3) -> Self {
        Self {
            clicked: IVec3::ZERO,
            clicked_block: Block::STONE,
            face,
            click: DVec3::splat(0.5) + face.as_dvec3() * 0.5,
            at: face,
            facing: Facing::North,
            look: glam::Vec3::NEG_Z,
            sneaking: false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Placed { player: PlayerId, cell: IVec3, block: Block, kind: Kind },
    WaterEvaporated { player: PlayerId, cell: IVec3 },
}

impl PlayerSession {
    /// v1.1 Track 5: `Abilities.mayBuild`, or for an Adventure player
    /// `ItemStack.canPlaceOnBlockInAdventureMode` (`ItemStack.useOn`'s and
    /// `Player.mayUseItemAt`'s test): `stack`'s `can_place_on` names the
    /// clicked block.
    pub fn may_use_item_on(&self, stack: Option<Stack>, clicked: Block) -> bool {
        self.mode.can_build()
            || (self.mode == crate::rules::GameMode::Adventure
                && stack
                    .and_then(|s| s.extra)
                    .is_some_and(|e| e.can_place_on.as_ref().is_some_and(|p| p.test(clicked))))
    }

    /// v1.10 Track 6 (ENV-01b): [`Self::may_use_item_on`] for the block at
    /// `pos`, whose block entity a predicate's `nbt` reads.
    pub fn may_use_item_on_at(&self, stack: Option<Stack>, world: &crate::world::World, pos: IVec3) -> bool {
        self.mode.can_build()
            || (self.mode == crate::rules::GameMode::Adventure
                && stack
                    .and_then(|s| s.extra)
                    .is_some_and(|e| e.can_place_on.as_ref().is_some_and(|p| p.test_at(world, pos))))
    }

    /// v1.1 Track 5: `!Player.blockActionRestricted`: Survival and Creative
    /// players break anything, an Adventure player what the main hand's
    /// `can_break` names, a spectator nothing.
    /// Game master blocks only for an operator in Creative
    /// (`ServerPlayerGameMode.destroyBlock`'s `GameMasterBlock` check).
    pub fn may_break_block(&self, block: Block, main_hand: Option<Stack>) -> bool {
        if block.is_game_master_block() && !self.can_use_game_master_blocks() {
            return false;
        }
        self.mode.can_build()
            || (self.mode == crate::rules::GameMode::Adventure
                && main_hand.and_then(|s| s.extra).is_some_and(|e| e.can_break.as_ref().is_some_and(|p| p.test(block))))
    }

    /// v1.10 Track 6 (ENV-01b): [`Self::may_break_block`] for the block at
    /// `pos`, whose block entity a predicate's `nbt` reads.
    pub fn may_break_block_at(&self, world: &crate::world::World, pos: IVec3, main_hand: Option<Stack>) -> bool {
        let Some(block) = world.get_block(pos) else { return false };
        if block.is_game_master_block() && !self.can_use_game_master_blocks() {
            return false;
        }
        self.mode.can_build()
            || (self.mode == crate::rules::GameMode::Adventure
                && main_hand
                    .and_then(|s| s.extra)
                    .is_some_and(|e| e.can_break.as_ref().is_some_and(|p| p.test_at(world, pos))))
    }

    /// The placement context for `held` against `target`, whose default
    /// destination (after replaceable and snow rules) is `at`.
    fn place_context(&self, target: crate::world::BlockHit, clicked: Block, held: Item, at: IVec3) -> PlaceContext {
        let (hit, normal) = (target.cell, target.normal);
        let click = (target.point - hit.as_dvec3()).clamp(DVec3::ZERO, DVec3::ONE);
        // `SlabBlock.canBeReplaced` with `replacingClickedOnBlock`: a single
        // slab of the held kind clicked on its open side takes the other half.
        let merges_slab = held.places().is_some_and(|r| ss::slab_takes_click(clicked, r, normal, click.y));
        // `CandleBlock.canBeReplaced`: a candle of the held kind takes another.
        let merges_slab =
            merges_slab || held.places().is_some_and(|r| candle::takes_another(clicked, r, self.player.sneaking));
        PlaceContext {
            clicked: hit,
            clicked_block: clicked,
            face: normal,
            click,
            at: if merges_slab { hit } else { at },
            facing: Facing::toward(glam::Vec3::new(self.player.yaw.cos(), 0., self.player.yaw.sin())).opposite(),
            look: self.player.forward(),
            sneaking: self.player.sneaking,
        }
    }

    /// Place from the selected stack against an engine-computed raycast.
    /// All destination/support/player checks precede edits, spending and RNG use.
    /// Existing block-state conventions are retained; full shape/hinge parity
    /// is a separate registry/geometry task.
    pub fn place_held(&mut self, slot: usize, world: &mut World, others: &[DVec3]) -> Result<Outcome, &'static str> {
        // v1.1 Track 5: Adventure places only where `can_place_on` lets it
        // (checked against the clicked block below).
        if !(self.mode.can_build() || self.mode == crate::rules::GameMode::Adventure)
            || self.vitals.is_dead()
            || self.sleeping.is_some()
        {
            return Err("player cannot place now");
        }
        if self.player.vehicle.is_some() {
            return Err("cannot place while riding");
        }
        if slot >= HOTBAR_SLOTS {
            return Err("selected slot out of range");
        }
        let feet = self.player.pos.floor().as_ivec3();
        if !self.player.pos.is_finite()
            || !self.player.yaw.is_finite()
            || !self.player.pitch.is_finite()
            || !world.is_loaded(feet)
            || !world.is_loaded(feet - IVec3::Y)
            || others.iter().any(|p| !p.is_finite())
        {
            return Err("player terrain or view is unavailable");
        }
        let held = self.inventory.get(slot).ok_or("selected slot empty")?;
        if held.count == 0 || held.count > held.max() {
            return Err("invalid held stack");
        }
        // v1.5 Track 4: `GameMasterBlockItem.getPlacementState`.
        if held.item.places().is_some_and(Block::is_game_master_block) && !self.can_use_game_master_blocks() {
            return Err("only an operator in Creative can place this");
        }
        // v1.10 Track 6 (ENV-01b): lily pads and frogspawn are Java's
        // `PlaceOnFluidBlockItem`: `useOn` passes, and `use` places above
        // the block or fluid source the eye meets (`SOURCE_ONLY`) through
        // `BlockItem.useOn`, never `ItemStack.useOn`, so an Adventure
        // player places them without `can_place_on`.
        let frogspawn = held.item.places() == Some(crate::world::frog_blocks::FROGSPAWN);
        let on_fluid = frogspawn || held.item.places() == Some(ob::LILY_PAD);
        let target = if on_fluid {
            let (cell, normal) = world
                .raycast_sources(self.player.eye(), self.player.forward().as_dvec3(), self.block_reach())
                .ok_or("no water within reach")?;
            if frogspawn && !world.get_block(cell).is_some_and(Block::holds_water) {
                return Err("frogspawn needs water");
            }
            Some(crate::world::BlockHit { cell, normal, point: cell.as_dvec3() + DVec3::new(0.5, 1.0, 0.5) })
        } else if held.item == Item::SCAFFOLDING {
            world.raycast_scaffolding(self.player.eye(), self.player.forward().as_dvec3(), self.block_reach())
        } else {
            self.block_hit_with(world, slot)
        }
        .ok_or("no block within reach")?;
        let (hit, normal) = (target.cell, target.normal);
        let clicked = world.get_block(hit).ok_or("target is unloaded")?;
        // `ItemStack.useOn`: without `mayBuild`, the clicked block must
        // match the stack's `can_place_on`.
        if !on_fluid && !self.may_use_item_on_at(Some(held), world, hit) {
            return Err("player cannot place now");
        }
        // `SnowLayerBlock.canBeReplaced`: a snow layer item stacks onto a snow
        // block of fewer than eight layers, from its top face or in the cell
        // beside it; another face of a snow block places next to it.
        let snow = ob::snow_layers(clicked).filter(|_| held.item.places() == Some(ob::SNOW_LAYER));
        let at = if on_fluid {
            hit + IVec3::Y
        } else if snow.is_some() {
            if normal == IVec3::Y && snow < Some(8) { hit } else { hit + normal }
        } else if let Some(petals) = held.item.places().filter(|&b| petals::same_kind(b, clicked)) {
            // v1.14 Track 1 (`SegmentableBlock.canBeReplaced`): another
            // segment goes into the same cell; a full bed, or a player
            // holding sneak, starts one beside it.
            if petals::stacks(petals, clicked, self.player.sneaking) { hit } else { hit + normal }
        } else if clicked.is_replaceable()
            && !(matches!(clicked.kind(), RenderKind::Undrawn) && held.item.places() == Some(clicked.base()))
        {
            hit
        } else {
            hit + normal
        };
        // Horizontal placement follows yaw even when looking straight down/up.
        let facing = Facing::toward(glam::Vec3::new(self.player.yaw.cos(), 0., self.player.yaw.sin()));
        let mut ctx = self.place_context(target, clicked, held.item, at);
        if held.item == Item::SCAFFOLDING {
            let inside = self.player.eye().floor().as_ivec3() == hit;
            // A ray beginning inside returns the face opposite its dominant look
            // axis (`Direction.getApproximateNearest`: ties go to Y, then Z).
            if ctx.face == IVec3::ZERO {
                let look = self.player.forward();
                let axis = if look.x.abs() > look.y.abs() && look.x.abs() > look.z.abs() {
                    0
                } else if look.y.abs() >= look.z.abs() {
                    1
                } else {
                    2
                };
                ctx.face[axis] = if look[axis] > 0.0 { -1 } else { 1 };
            }
            ctx.at = crate::world::scaffolding::placement_target(
                |p| world.support_block(p),
                &ctx,
                inside,
                world.min_y(),
                world.max_y(),
            )
            .ok_or("scaffolding cannot extend here")?;
        }
        let at = ctx.at;
        let blocked =
            |cell| self.player.intersects_block(cell) || others.iter().any(|&p| Player::new(p).intersects_block(cell));
        let free = |world: &World, cell: IVec3| {
            cell.y >= world.min_y()
                && cell.y < world.max_y()
                && world.is_loaded(cell)
                && world.get_block(cell).is_some_and(Block::is_replaceable)
        };
        // v1.12 Track 7 (BLD-05a): support tests read an open shulker box
        // as its open support shape (`World::support_block`).
        let supported = |world: &World, cell| {
            world.support_block(cell - IVec3::Y).is_some_and(|b| crate::world::mount_states::face_sturdy(b, IVec3::Y))
        };
        // Java's `isUnobstructed`: the placed state's collision shape against players.
        let obstructed = |world: &World, cell: IVec3, block: Block| {
            let boxes = collision_boxes(world, cell, block);
            boxes.iter().any(|&(lo, hi)| {
                self.player.intersects_box(lo, hi) || others.iter().any(|&p| Player::new(p).intersects_box(lo, hi))
            })
        };
        let (cell, mut block, partner, kind) = if let Some(color) = held.item.bed_color() {
            let head = at + facing.opposite().offset();
            if !free(world, at)
                || !free(world, head)
                || !supported(world, at)
                || !supported(world, head)
                || blocked(at)
                || blocked(head)
            {
                return Err("bed does not fit");
            }
            // v1.2 Track 8: both halves keep `BedBlock.FACING`, the way the
            // player looks (foot to head).
            let toward = facing.opposite();
            (
                at,
                crate::world::bed_facing::bed(color, false, toward),
                Some((head, crate::world::bed_facing::bed(color, true, toward))),
                Kind::Bed,
            )
        } else if held.item.places() == Some(straw_bed::ITEM_BLOCK) {
            // `AbstractBedBlock.getStateForPlacement` and `setPlacedBy`: the
            // head goes the way the player looks; beds need no support.
            let toward = facing.opposite();
            let head = at + toward.offset();
            if !free(world, at) || !free(world, head) || blocked(at) || blocked(head) {
                return Err("bed does not fit");
            }
            (at, straw_bed::half(toward, false), Some((head, straw_bed::half(toward, true))), Kind::Bed)
        } else if let Some([lower, upper]) = crate::content::placement::door_halves(held.item, facing) {
            // `DoorBlock.getHinge`: neighbouring doors and solid blocks, then the click.
            let lower = if crate::world::mount_states::door_hinge_right(&ctx, |c| world.get_block(c)) {
                crate::world::mount_states::right_of(lower).unwrap_or(lower)
            } else {
                lower
            };
            let up = at + IVec3::Y;
            if up.y >= world.max_y()
                || !free(world, at)
                || !free(world, up)
                || !supported(world, at)
                || blocked(at)
                || blocked(up)
            {
                return Err("door does not fit");
            }
            // Java `DoorBlock.getStateForPlacement`: either half receiving
            // a neighbour signal sets OPEN and POWERED before the first tick.
            let powered = world.redstone_power(at) > 0 || world.redstone_power(up) > 0;
            let (lower, upper) = if powered { (lower.toggled(facing), upper.toggled(facing)) } else { (lower, upper) };
            (at, lower, Some((up, upper)), Kind::Door)
        } else {
            let raw = held.item.places().ok_or("selected item cannot be placed")?;
            if raw.kind() == RenderKind::Invisible || raw.is_fire() {
                return Err("this block cannot be placed");
            }
            if raw.is_ladder() {
                let direction = Facing::from_offset(normal).ok_or("ladders need a wall")?;
                let cell = hit + normal;
                // v1.12 Track 7: `LadderBlock.canAttachTo`, the wall's
                // `isFaceSturdy` (an open shulker box's support shape).
                let wall = world.support_block(hit).is_some_and(|b| crate::world::mount_states::face_sturdy(b, normal));
                if !wall || !free(world, cell) || blocked(cell) {
                    return Err("ladder does not fit");
                }
                (cell, raw.with_facing(direction), None, Kind::Ladder)
            } else if world.get_block(at).is_some_and(|b| candle::takes_another(b, raw, self.player.sneaking)) {
                // `CandleBlock.getStateForPlacement` on its own kind: one more candle.
                let more = candle::placed(raw, world.get_block(at).unwrap_or(Block::AIR));
                if obstructed(world, at, more) {
                    return Err("placement intersects a player");
                }
                (at, more, None, Kind::Block)
            } else if world.get_block(at).is_some_and(|b| ss::slab_takes_placement(b, raw)) {
                // `SlabBlock.getStateForPlacement` on a slab of the same kind:
                // the double slab, never waterlogged.
                let double = ss::placed(raw, world.get_block(at).unwrap_or(Block::AIR), normal, ctx.click.y, |_| None);
                if obstructed(world, at, double) {
                    return Err("placement intersects a player");
                }
                (at, double, None, Kind::CombinedSlab)
            } else {
                let mut raw = raw;
                if crate::world::scaffolding::is_scaffolding(raw) {
                    raw = crate::world::scaffolding::placed(|p| world.support_block(p), at, false);
                }
                if petals::state(raw).is_some() {
                    // v1.14 Track 1: a bed of petals or leaf litter, or one
                    // more segment of the bed that is there. Nothing stands
                    // in its way: it has no collision shape.
                    let there = world.get_block(at).unwrap_or(Block::AIR);
                    if petals::same_kind(raw, there) {
                        if !petals::stacks(raw, there, self.player.sneaking) {
                            return Err("destination occupied or unloaded");
                        }
                    } else if !free(world, at) {
                        return Err("destination occupied or unloaded");
                    }
                    let bed = petals::placed(raw, there, facing).unwrap_or(raw);
                    let ground = world.support_block(at - IVec3::Y);
                    if !ground.is_some_and(|b| petals::may_place_on(bed, b) == Some(true)) {
                        return Err("block cannot survive here");
                    }
                    (at, bed, None, Kind::Block)
                } else if raw == ob::SNOW_LAYER
                    && let Some(layers) = world.get_block(at).and_then(ob::snow_layers).filter(|&n| n < 8)
                {
                    // Stacking replaces the existing snow block with one more layer.
                    raw = ob::snow_layer(layers + 1);
                    if blocked(at) && raw.height() > 0.0 {
                        return Err("placement intersects a player");
                    }
                    let below = world.get_block(at - IVec3::Y);
                    if !below.is_some_and(|b| ob::can_stay_on(raw, b).unwrap_or(true)) {
                        return Err("block cannot survive here");
                    }
                    (at, raw, None, Kind::Block)
                } else {
                    // Levers, buttons, grindstones, lanterns and redstone torches
                    // follow Java's nearest-looking-direction rules.
                    let block = if let Some(placed) = crate::mods::content::placed(raw, &ctx) {
                        // v1.13 Track 1: a mod's block, turned as it says.
                        placed
                    } else if let Some(placed) = crate::world::vines::placed(
                        raw,
                        at,
                        crate::world::vines::looking_directions(ctx.look, ctx.face, at == ctx.clicked),
                        |c| world.block_with_piston_base(c),
                    ) {
                        // v1.2 Track 8: a vine takes the first free face
                        // with support, on a vine already there too.
                        placed.ok_or("block cannot survive here")?
                    } else if let Some(placed) =
                        crate::world::cave_blocks::placed(raw, at, ctx.look, |c| world.block_with_piston_base(c))
                    {
                        // Glow lichen and sculk veins take a face (`MultifaceBlock`).
                        placed.ok_or("block cannot survive here")?
                    } else if let Some(placed) = crate::world::wood::placed(raw, &ctx, |c| world.get_block(c)) {
                        // Signs, shelves and chiseled bookshelves (`world::wood`).
                        placed.ok_or("block cannot survive here")?
                    } else if let Some(shulker) = crate::world::shulker_box::placed(raw, normal) {
                        // v0.16 Track B: the lid faces away from the clicked face.
                        shulker
                    } else if let Some(crafter) =
                        crate::world::crafter::placed(raw, ctx.look, ctx.facing, world.redstone_power(at) > 0)
                    {
                        // v0.17 Track C1: `CrafterBlock.getStateForPlacement`.
                        crafter
                    } else if raw.is_jigsaw() {
                        crate::world::technical_blocks::placed_jigsaw(ctx.face, ctx.facing)
                    } else if let Some(block) = crate::world::command_block::placed(raw, ctx.look) {
                        // v1.5 Track 4: `CommandBlock.getStateForPlacement`.
                        block
                    } else if let Some(placed) = crate::world::gen5_blocks::placed(raw, &ctx, |c| world.get_block(c)) {
                        // Sulfur spikes and shelf mushrooms (`world::gen5_blocks`).
                        placed.ok_or("block cannot survive here")?
                    } else if let Some(placed) = crate::world::ice_blocks::placed(raw, &ctx, |c| world.support_block(c))
                    {
                        // v1.9 Track 2: icicles and ice crystals.
                        placed.ok_or("block cannot survive here")?
                    } else if let Some(banner) = cb::placed(raw, &ctx, |c| world.get_block(c)) {
                        banner.ok_or("block cannot survive here")?
                    } else if let Some(head) =
                        crate::world::skulls::placed(raw, &ctx, world.redstone_power(at) > 0, |c| world.get_block(c))
                    {
                        // v0.16 Track C: heads on the floor or a wall.
                        head.ok_or("block cannot survive here")?
                    } else if let Some(mounted) = crate::world::copper::placed(raw, &ctx, |c| world.support_block(c))
                        .or_else(|| crate::world::mount_states::placed(raw, &ctx, |c| world.support_block(c)))
                        // v1.2 Track 6: bells' floor, ceiling and wall attachments.
                        .or_else(|| crate::world::bell_states::placed(raw, &ctx, |c| world.support_block(c)))
                        // v1.14 Track 1: torches and soul torches on the floor or a wall.
                        .or_else(|| crate::world::wall_torches::placed(raw, &ctx, |c| world.support_block(c)))
                    {
                        // v1.12 Track 7: these read their supports through
                        // `World::support_block`, as icicles and ice crystals
                        // do above (a copper chest's search for a partner
                        // finds no chest in a box either way).
                        mounted.ok_or("block cannot survive here")?
                    } else if let Some(rail) = crate::world::rails::placed(raw, ctx.facing) {
                        rail
                    } else {
                        // v0.16 Track A: purpur pillar axes and End rod facings.
                        let raw = crate::world::end_blocks::placed(raw, normal, world.get_block(hit));
                        let block = ob::placed(raw, normal).unwrap_or(raw).with_facing(facing);
                        let block = along_side(block, normal);
                        let block =
                            crate::world::redstone_blocks::placed_with_look(block, normal, self.player.forward());
                        let block = crate::world::village_blocks::placed_with_look(block, self.player.forward());
                        // Slab type and stairs half and corner shape (Java's
                        // `getStateForPlacement` of `SlabBlock` and `StairBlock`).
                        let block =
                            ss::placed(block, world.get_block(at).unwrap_or(Block::AIR), normal, ctx.click.y, |f| {
                                world.get_block(at + f.offset())
                            });
                        // v0.12 utilities: campfires, chests and pots face the
                        // player; coral fans hang on a clicked wall.
                        let block = match crate::world::utilities::placed(
                            block,
                            at,
                            ctx.facing,
                            ctx.look,
                            world.get_block(at).is_some_and(waterlog::holds_source),
                            |c| world.get_block(c),
                        ) {
                            Some(b) => b,
                            None if crate::world::overworld_blocks::coral_of(block.canonical())
                                .is_some_and(|(kind, ..)| kind == 2) =>
                            {
                                return Err("block cannot survive here");
                            }
                            None => block,
                        };
                        // Chests pair with a neighbour (`ChestBlock.getStateForPlacement`).
                        let block =
                            crate::world::double_chest::placed(block, &ctx, |c| world.get_block(c)).unwrap_or(block);
                        // `CalibratedSculkSensorBlock.getStateForPlacement`: facing where the player looks.
                        if crate::world::cave_blocks::calibrated_of(block).is_some() {
                            block.with_facing(ctx.facing)
                        } else if block == ob::BAMBOO {
                            // v1.0 gap track 6c: `BambooStalkBlock.getStateForPlacement`.
                            let at_cell = |c: IVec3| world.get_block(c).unwrap_or(Block::AIR);
                            ob::bamboo_placed(at_cell(at - IVec3::Y), at_cell(at + IVec3::Y))
                        } else {
                            block
                        }
                    };
                    if !free(world, at) {
                        return Err("destination occupied or unloaded");
                    }
                    // v1.12 Track 7: what stands by the support shape below
                    // reads an open shulker box as its open support shape.
                    let below = if crate::world::mount_states::stands_by_support(block) {
                        world.support_block(at - IVec3::Y)
                    } else {
                        world.get_block(at - IVec3::Y)
                    };
                    let support = world
                        .chorus_placement_ok(at, block)
                        .or_else(|| world.overworld_placement_ok(at, block))
                        .unwrap_or_else(|| below.is_some_and(|b| crate::world::plant_soils::stands_on(block, b)))
                        && (block != Block::SUGAR_CANE
                            || below.is_some_and(crate::world::sugar_cane::is_cane)
                            || world.cane_has_water(at))
                        && (!block.is_mushroom() || world.mushroom_survives(at))
                        // v1.14 Track 2: `CactusBlock.canSurvive`'s open sides.
                        && (block != Block::CACTUS || world.cactus_survives(at))
                        // `CropBlock.canSurvive`: seeds need light 8.
                        && (!crate::world::crops::needs_light(block) || world.crop_has_light(at));
                    if !support || !world.redstone_supported(at, block) {
                        return Err("block cannot survive here");
                    }
                    let partner = if block == crate::world::sniffer_plants::PITCHER_PLANT {
                        Some((at + IVec3::Y, crate::world::sniffer_plants::partner(block)))
                    } else if let Some((lower, false)) = ob::double_of(block) {
                        Some((at + IVec3::Y, Block(lower.0 + 1)))
                    } else if block == ob::TALL_SEAGRASS {
                        Some((at + IVec3::Y, ob::TALL_SEAGRASS_TOP))
                    } else {
                        None
                    };
                    // `BlockItem.canPlace`'s `isUnobstructed`: the placed
                    // state's own collision shape against players (R4: every
                    // block, so lightning rods, chains, lanterns and other
                    // thin blocks place beside a player as in Java; full
                    // cubes test the whole cell as before).
                    if (block.is_solid() && obstructed(world, at, block))
                        || partner.is_some_and(|(p, b)| !free(world, p) || (b.is_solid() && blocked(p)))
                    {
                        return Err("placement intersects a player or occupied partner cell");
                    }
                    if block.is_water() && world.generator.dimension.water_evaporates() {
                        world.particles.push(crate::particles::evaporation(at));
                        return Ok(Outcome::WaterEvaporated { player: self.id, cell: at });
                    }
                    (at, block, partner, Kind::Block)
                }
            }
        };
        // Every `SimpleWaterloggedBlock.getStateForPlacement`: waterlogged
        // exactly when the final cell holds a water source.
        if let Some(statue) = crate::world::copper_golem_statue::decode(block) {
            block = crate::world::copper_golem_statue::block(crate::world::copper_golem_statue::Statue {
                pose: crate::world::copper_golem_statue::Pose::from_id(held.entity_data),
                ..statue
            });
        }
        let watered =
            |world: &World, at: IVec3, b: Block| b.with_water(world.get_block(at).is_some_and(waterlog::holds_source));
        if !block.is_light() {
            block = watered(world, cell, block);
        }
        // v1.14 Track 2: `LeavesBlock.getStateForPlacement` (`persistent`) and
        // `PathBlock.getStateForPlacement` (dirt under a solid block).
        block = crate::world::leaves::placed(block);
        if block == Block::DIRT_PATH && !world.path_survives(cell) {
            block = Block::DIRT;
        }
        let partner = partner.map(|(at, b)| (at, watered(world, at, b)));
        block = world.wall_by_neighbours(cell, block);
        // v1.2 Track 8: `SnowyBlock.getStateForPlacement`: grass, podzol and
        // mycelium placed under `#snow` are snowy.
        if crate::world::snowy::snowy_of(block).is_some() {
            let snow = world.get_block(cell + IVec3::Y).is_some_and(crate::world::snowy::snow_above);
            block = crate::world::snowy::with_snowy(block, snow);
        }
        // Complete validation before rolling vine age or changing neighbor/drop rules.
        block = world.placed_vine_age(cell, block)?;
        // v1.0 second gap round R15: `RepeaterBlock.getStateForPlacement`'s lock.
        block = world.placed_repeater(cell, block);
        // R15c: the other redstone `getStateForPlacement` states.
        block = world.placed_redstone_state(cell, block);
        // v1.13 Track 5: a mod can refuse it before anything has changed.
        if self.refuses_place(cell, block, held) {
            return Err(super::mod_events::REFUSED);
        }
        world.strike_redstone_ore(hit);
        if kind == Kind::Block {
            world.before_overworld_place(cell, block);
        }
        let placed = world.set_block(cell, block);
        debug_assert!(placed, "validated loaded placement must succeed");
        // R15c: `setPlacedBy` (a diode's first tick).
        world.redstone_placed_by(cell);
        world.restore_hive_item(cell, held.hive);
        // `BlockItem.updateBlockStateFromTag` uses UPDATE_CLIENTS. In
        // particular an explicit waterlogged=false overrides a source.
        if held.own().is_some_and(|o| o.block_state.is_some())
            && let Some(placed) = world.get_block(cell)
            && placed.base() == block.base()
        {
            let changed = held.apply_block_state(placed);
            if changed != placed {
                world.edit_exact_flags(cell, changed, crate::world::redstone_order::flags::UPDATE_CLIENTS);
                world.update_block_light();
            }
            block = changed;
        }
        world.restore_shulker_box_item(cell, &held);
        world.restore_pot_item(cell, &held);
        world.restore_banner_item(cell, &held);
        world.name_copper_golem_statue(cell, held.name);
        // v1.1 Track 5: names, locks and head profiles.
        world.apply_item_components(cell, &held);
        if self.mode.can_build() && crate::world::wood::signs::sign(block).is_some() {
            world.begin_sign_edit(self.id, cell, true);
        }
        if kind != Kind::Block
            && let Some((pos, partner)) = partner
        {
            let placed = world.set_block(pos, partner);
            debug_assert!(placed, "validated loaded partner must succeed");
        }
        if kind == Kind::Door {
            world.finish_door_placement(cell);
        }
        if self.mode.is_survival() {
            self.inventory.take_one(slot);
        }
        // `BlockItem.place`: `block_place` names the placed state.
        world.emit_game_event(
            cell.as_dvec3() + glam::DVec3::splat(0.5),
            crate::world::vibration::GameEvent::BlockPlace,
            crate::world::vibration::EventSource::player(self.id, self.player.sneaking),
            Some(block),
        );
        self.tell_placed(cell, block, held);
        Ok(Outcome::Placed { player: self.id, cell, block, kind })
    }
}

/// `RotatedPillarBlock.getStateForPlacement` and those like it (chains, hay,
/// creaking hearts, deepslate): a pillar lies along the axis of the
/// clicked side, `normal`. It comes after [`Block::with_facing`], which gives
/// a block without a front its first, upright state when it faces south.
pub(crate) fn along_side(block: Block, normal: IVec3) -> Block {
    let block = crate::world::creaking::placed(block, normal);
    let block = crate::world::ice_calcite::placed(block, normal);
    let block = crate::world::infested::placed(block, normal).unwrap_or(block);
    let block = crate::world::frog_blocks::placed(block, normal);
    // v1.14 Track 1: deepslate and muddy mangrove roots.
    let block = crate::world::turned_blocks::placed(block, normal);
    crate::world::village_blocks::placed(crate::world::nether_blocks::placed(block, normal), normal)
}

/// World-space collision boxes `block` would have at `cell`.
fn collision_boxes(world: &World, cell: IVec3, block: Block) -> Vec<(DVec3, DVec3)> {
    let lo = cell.as_dvec3();
    let neighbour = |f: Facing| world.get_block(cell + f.offset()).unwrap_or(Block::AIR);
    let below = world.get_block(cell - IVec3::Y).unwrap_or(Block::AIR);
    let v = |c: [u8; 3]| DVec3::new(c[0] as f64, c[1] as f64, c[2] as f64) / 16.0;
    crate::world::shape::collision_or_cube(block, neighbour, below, crate::world::shape::Above::NONE)
        .as_slice()
        .iter()
        .map(|b| (lo + v(b.min), lo + v(b.max)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::BlockHit;

    #[test]
    fn place_context_faces_where_the_player_looks_and_merges_slabs_in_place() {
        let mut session = PlayerSession::new(PlayerId(0), DVec3::ZERO);
        let slab = Block::slab_of(Block::STONE).unwrap();
        let cell = IVec3::new(7, 145, 4);
        let hit = BlockHit { cell, normal: IVec3::Y, point: DVec3::new(7.25, 146.0, 4.75) };
        for (yaw, facing) in [
            (0.0f32, Facing::East),
            (std::f32::consts::FRAC_PI_2, Facing::South),
            (std::f32::consts::PI, Facing::West),
            (-std::f32::consts::FRAC_PI_2, Facing::North),
        ] {
            session.player.yaw = yaw;
            let ctx = session.place_context(hit, slab, Item::from_block(Block::STONE), cell + IVec3::Y);
            assert_eq!(ctx.facing, facing, "yaw {yaw}");
            assert!(ctx.look.dot(ctx.facing.offset().as_vec3()) > 0.99, "look and facing agree at yaw {yaw}");
            assert_eq!(ctx.at, cell + IVec3::Y);
            assert_eq!(ctx.click, DVec3::new(0.25, 1.0, 0.75));
        }
        let merging = session.place_context(hit, slab, Item::from_block(slab), cell + IVec3::Y);
        assert_eq!(merging.at, cell, "a matching slab clicked from above merges into its own cell");
    }

    /// `BannerBlockEntity.applyImplicitComponents`, from the hand.
    #[test]
    fn a_banner_placed_by_hand_keeps_its_patterns_and_name() {
        use crate::color::DyeColor;
        use crate::content::banner_patterns as bp;
        use crate::inventory::Stack;
        use crate::inventory::components::BannerPattern;
        use crate::world::chunk::ChunkData;
        use crate::world::terrain::Generator;
        use std::sync::Arc;
        let plain = Stack::new(bp::banner_item(DyeColor::Blue), 1);
        let dye = Stack::new(DyeColor::Yellow.dye(), 1);
        let flag = bp::loom_result(plain, dye, BannerPattern::from_name("cross").unwrap()).unwrap();
        for item in [plain, flag.with_name("Flag").unwrap()] {
            let mut w = World::new_remote(Arc::new(Generator::new(7)), 2);
            w.receive_chunk(IVec3::new(0, 4, 0), Arc::new(ChunkData::Uniform(Block::AIR)));
            for p in [IVec3::new(4, 144, 4), IVec3::new(7, 146, 4), IVec3::new(6, 145, 4)] {
                w.set_block(p, Block::STONE);
            }
            let mut s = PlayerSession::new(PlayerId::HOST, DVec3::new(4.5, 145.0, 4.5));
            s.player.on_ground = true;
            s.inventory.slots[0] = Some(item);
            let Ok(Outcome::Placed { cell, .. }) = s.place_held(0, &mut w, &[]) else { panic!("not placed") };
            assert_eq!(w.banner_item_at(cell), Some(item));
        }
    }
}
