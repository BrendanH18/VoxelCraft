//! Gravity blocks (sand, gravel, anvils). When nothing holds one up
//! ([`yielding::free`]) it leaves the grid and falls as a free block, a
//! `FallingBlockEntity`, until a collision shape stops it. It goes back in
//! the grid in the cell it came to rest in if what is there gives way
//! ([`yielding::gives_way`]: air, a fluid, grass, one layer of snow), and
//! breaks into its item in any other: on a slab, a carpet or soul sand,
//! whose top is inside their own cell, and on a torch, a rail or a plate,
//! which it falls into.

use glam::{DVec3, IVec3};

use super::World;
use super::block::{Block, Facing, Shaped, StateSet};
use super::vibration::{EventSource, GameEvent};
use super::{waterlog, yielding};
use crate::inventory::components::{decode64, encode64};
use crate::nbt::Tag;
use crate::physics::{CollisionContext, EntityBox};

/// `FallingBlockEntity.getDefaultGravity`, 0.04 a tick, in blocks per second
/// squared.
const GRAVITY: f64 = 16.0;
/// `getAirDrag`: what is left of the speed after a tick.
const AIR_DRAG: f64 = 0.98;
/// The speed gravity and drag settle at: two blocks a tick.
const TERMINAL_SPEED: f64 = 40.0;

#[derive(Clone, Debug)]
pub struct FallingBlock {
    pub(crate) identity: crate::entity::objects::Identity,
    /// A command's TileEntityData compound. Keep it out of ordinary sand's
    /// record and share it with the copy that finishes an End portal tick.
    pub(crate) block_data: Option<std::sync::Arc<Tag>>,
    /// Overrides for a block created or configured by a command. Natural
    /// falls keep their usual anvil and stalactite rules.
    pub(crate) settings: Option<FallSettings>,
    pub block: Block,
    /// Minimum corner; x and z stay on the grid unless a piston pushed it.
    pub pos: DVec3,
    pub previous_pos: DVec3,
    speed: f64,
    /// v1.0 final F9: sideways speed (blocks a second, y unused) a slime
    /// block's horizontal push gave it (`deltaMovement`, 0.98 drag a tick).
    /// v1.0 round 2 R1: saved in `falling_motion`.
    side: DVec3,
    /// Damage per block fallen to whatever it lands on
    /// (`FallingBlockEntity.setHurtsEntities`; only a stalactite's tip).
    pub(super) hurt: f32,
    /// Where it started falling, for the fall distance.
    pub(super) from_y: f64,
    /// v1.0 second gap round R8b: ticks until it can use a portal again
    /// (`Entity.portalCooldown`), saved as Java's `PortalCooldown` (the
    /// fourth number of its `falling_motion` entry, while it runs).
    pub portal_cooldown: u16,
    /// v1.0 second gap round R8c: it came to rest inside a portal block
    /// (which has no collision, so Java's falls into it) and waits for its
    /// portal step (`onGround`; not saved).
    pub(super) resting: bool,
    /// v1.2 Track 4 (GEN-04c): ticks since it began to fall
    /// (`FallingBlockEntity.time`, counted at the start of each of its
    /// ticks), saved as Java's `Time` (the fifth number of its
    /// `falling_motion` entry, while it is above 0).
    pub(crate) time: u32,
    /// It touched a cobweb this tick, which slows its next move to a crawl
    /// (`Entity.stuckSpeedMultiplier`; not saved, as in Java).
    webbed: bool,
    /// It has touched water, after which no fall counts for it: nothing
    /// clears `EntityFluidInteraction`'s `touchedWhileMoving` for a falling
    /// block (not saved, as in Java).
    doused: bool,
    /// An anvil worn out by a landing whose cell a piston held: it breaks
    /// once the piston is done (`cancelDrop`). Only for those two ticks, so
    /// not saved.
    worn_out: bool,
    /// What a spectator watching it knows it by
    /// ([`crate::entity::targets::Watch`]). Not saved.
    pub(crate) watch: u32,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct FallSettings {
    pub drop_item: bool,
    pub cancel_drop: bool,
    pub hurt_entities: bool,
    pub amount: f32,
    pub max: i32,
}

impl FallingBlock {
    /// Map-maker appearance and the scoreboard holder for its outline.
    pub fn look(&self) -> (crate::entity::flags::MapData, crate::entity::holder::Uuid) {
        (self.identity.map_data, self.identity.uuid)
    }

    pub fn replica(&self) -> serde_json::Value {
        let (p, q) = (self.pos, self.previous_pos);
        self.identity.with_look(serde_json::json!([self.block.0, p.x, p.y, p.z, q.x, q.y, q.z]))
    }

    fn from_replica(row: &serde_json::Value) -> Option<Self> {
        let n = |i: usize| row.get(i).and_then(serde_json::Value::as_f64);
        let block = Block(u16::try_from(row.get(0)?.as_u64()?).ok()?);
        if block.0 as usize >= super::block::STATE_CAPACITY {
            return None;
        }
        let pos = DVec3::new(n(1)?, n(2)?, n(3)?);
        let previous_pos = DVec3::new(n(4)?, n(5)?, n(6)?);
        if !pos.is_finite() || !previous_pos.is_finite() {
            return None;
        }
        Some(Self {
            identity: crate::entity::objects::Identity::from_look(row),
            previous_pos,
            ..Self::new(block, pos, 0.0)
        })
    }

    pub(crate) fn settings(&self) -> FallSettings {
        self.settings.unwrap_or(FallSettings {
            drop_item: true,
            cancel_drop: super::archaeology::owns(self.block.0) || self.worn_out,
            hurt_entities: self.block.is_anvil() || self.hurt > 0.,
            amount: if self.block.is_anvil() { 2. } else { self.hurt },
            max: 40,
        })
    }

    pub(crate) fn set_position(&mut self, feet: DVec3) {
        self.pos = feet - DVec3::new(0.5, 0., 0.5);
        self.previous_pos = self.pos;
        self.from_y = self.pos.y;
        self.resting = false;
    }

    pub(crate) fn set_motion(&mut self, vel: DVec3) {
        self.speed = -vel.y;
        self.side = DVec3::new(vel.x, 0., vel.z);
        self.resting = false;
    }

    /// v1.8 Track 3: the cell it started falling from
    /// (`FallingBlockEntity.getStartPos`), which seeds a resource pack's
    /// random pick of its model.
    pub fn start_pos(&self) -> IVec3 {
        IVec3::new(self.pos.x.round() as i32, self.from_y.round() as i32, self.pos.z.round() as i32)
    }

    pub(super) fn new(block: Block, pos: DVec3, speed: f64) -> Self {
        FallingBlock {
            identity: Default::default(),
            block_data: None,
            settings: None,
            block,
            pos,
            previous_pos: pos,
            speed,
            side: DVec3::ZERO,
            hurt: 0.0,
            from_y: pos.y,
            portal_cooldown: 0,
            resting: false,
            time: 0,
            webbed: false,
            doused: false,
            worn_out: false,
            watch: crate::entity::targets::next_watch(),
        }
    }

    /// v1.0 second gap round R8b: its box (`EntityType.FALLING_BLOCK`'s
    /// 0.98 square, centred on its cell).
    pub fn aabb(&self) -> (DVec3, DVec3) {
        FALLING_SHAPE.aabb(self.pos + DVec3::new(0.5, 0.0, 0.5))
    }

    /// v1.0 second gap round R8b: its motion in blocks a second (sideways
    /// speed, and the fall as negative y), for a portal trip.
    pub fn motion(&self) -> DVec3 {
        DVec3::new(self.side.x, -self.speed, self.side.z)
    }

    /// v1.0 second gap round R8b: its entry of the `falling` property and
    /// of `falling_motion`, as [`World::falling_to_string`] and
    /// [`World::falling_motion_to_string`] write them, for a portal batch.
    pub fn entry(&self) -> (String, String) {
        let block = crate::mods::content::saved::block_text(self.block);
        let entry = format!("{},{},{},{},{}", block, self.pos.x, self.pos.y, self.pos.z, self.speed);
        // A stalactite's tip also keeps its damage and start height.
        let entry = if self.hurt > 0.0 { format!("{entry},{},{}", self.hurt, self.from_y) } else { entry };
        let entry = if let Some(tag) = &self.block_data {
            // SNBT itself can contain the fall list's separators.
            format!("{entry},tile,{}", encode64(tag.to_snbt().as_bytes()))
        } else {
            entry
        };
        // Preserve the original format for ordinary falls. The last field
        // can have commas (the separators of the tag set).
        let mut entry =
            if self.settings.is_some() || self.identity != Default::default() || self.speed.abs() > TERMINAL_SPEED {
                let s = self.settings();
                let uuid = self.identity.uuid;
                format!(
                    "{entry},cmd,{},{},{},{},{},{},{},{}",
                    self.settings.is_some(),
                    s.drop_item,
                    s.cancel_drop,
                    s.hurt_entities,
                    s.amount,
                    s.max,
                    if uuid.is_some() { uuid.to_string() } else { String::new() },
                    self.identity.tags.serialize()
                )
            } else {
                entry
            };
        // '=' cannot occur in a tag. Split this suffix before the final
        // comma-separated tag set or the encoded TileEntityData.
        entry.push_str(&self.identity.map_data.field());
        let motion =
            if self.side == DVec3::ZERO && self.from_y == self.pos.y && self.portal_cooldown == 0 && self.time == 0 {
                String::new()
            } else if self.time > 0 {
                // v1.2 Track 4: `Time` after the cooldown (0 when none runs).
                format!("{},{},{},{},{}", self.side.x, self.side.z, self.from_y, self.portal_cooldown, self.time)
            } else if self.portal_cooldown > 0 {
                format!("{},{},{},{}", self.side.x, self.side.z, self.from_y, self.portal_cooldown)
            } else {
                format!("{},{},{}", self.side.x, self.side.z, self.from_y)
            };
        (entry, motion)
    }

    /// Read level and region lists in the same order, consuming the
    /// matching motion even when its block entry is invalid.
    pub(super) fn entries<'a>(text: &'a str, motion: &'a str) -> Option<impl Iterator<Item = Self> + 'a> {
        let mut entries = text.split('|');
        if entries.next() != Some("v1") {
            return None;
        }
        let mut motions = motion.split(';');
        Some(entries.filter_map(move |entry| Self::parse(entry, motions.next().unwrap_or(""))))
    }

    /// Reads one [`FallingBlock::entry`]; `None` for a malformed or
    /// impossible block. A malformed motion is ignored.
    pub fn parse(entry: &str, motion: &str) -> Option<FallingBlock> {
        let (entry, map) = entry.rsplit_once(",map=").map_or((entry, None), |(base, s)| (base, Some(s)));
        let (entry, settings) = entry.split_once(",cmd,").map_or((entry, None), |(base, s)| (base, Some(s)));
        let (entry, data) = entry.split_once(",tile,").map_or((entry, None), |(base, s)| (base, Some(s)));
        let fields: Vec<_> = entry.split(',').collect();
        let (&[block, x, y, z, speed], tip) = fields.split_at_checked(5)? else {
            return None;
        };
        let block = crate::mods::content::saved::block_from_text(block)?;
        let pos = DVec3::new(x.parse().ok()?, y.parse().ok()?, z.parse().ok()?);
        let speed: f64 = speed.parse().ok()?;
        let mut f = FallingBlock::new(block, pos, speed);
        if let Some(map) = map {
            f.identity.map_data = crate::entity::flags::MapData::decode(map);
        }
        if let Some(encoded) = data {
            let text = String::from_utf8(decode64(encoded)?).ok()?;
            let (data, end) = crate::nbt::parse_compound_prefix(&text).ok()?;
            if end != text.len() {
                return None;
            }
            f.block_data = Some(Tag::Compound(data).into());
        }
        if let Some(settings) = settings {
            let mut fields = settings.splitn(8, ',');
            let enabled: bool = fields.next()?.parse().ok()?;
            let s = FallSettings {
                drop_item: fields.next()?.parse().ok()?,
                cancel_drop: fields.next()?.parse().ok()?,
                hurt_entities: fields.next()?.parse().ok()?,
                amount: fields.next()?.parse().ok()?,
                max: fields.next()?.parse().ok()?,
            };
            if !s.amount.is_finite() {
                return None;
            }
            f.settings = enabled.then_some(s);
            f.identity.uuid = crate::entity::holder::Uuid::parse(fields.next()?).unwrap_or_default();
            f.identity.tags = crate::entity::tags::Tags::deserialize(fields.next()?);
        }
        if let &[hurt, from_y] = tip {
            (f.hurt, f.from_y) = (hurt.parse().ok()?, from_y.parse().ok()?);
        } else if !tip.is_empty() {
            return None;
        }
        // v1.13 Track 1: a mod's block falls on to its landing, whatever
        // the mod says of it now, or if it is missing.
        let valid = (block.has_gravity()
            || f.settings.is_some() && block != Block::AIR
            || crate::mods::content::owns_state(block.0)
            || super::scaffolding::is_scaffolding(block)
            || super::speleothem::of(block).is_some())
            && pos.is_finite()
            && speed.is_finite()
            && f.hurt.is_finite()
            && f.from_y.is_finite()
            // A slime block or a bubble column sends one up.
            && speed.abs() <= if settings.is_some() { 200.0 } else { TERMINAL_SPEED };
        if !valid {
            return None;
        }
        let n: Vec<f64> = motion.split(',').filter_map(|v| v.parse().ok()).filter(|v: &f64| v.is_finite()).collect();
        if let &[sx, sz, from_y, ..] = &n[..]
            && n.len() <= 5
        {
            f.side = DVec3::new(sx, 0.0, sz);
            f.from_y = from_y;
            f.portal_cooldown = n.get(3).map_or(0, |&c| c.clamp(0.0, f64::from(u16::MAX)) as u16);
            f.time = n.get(4).map_or(0, |&t| t.clamp(0.0, f64::from(i32::MAX)) as u32);
        }
        Some(f)
    }
}

/// `EntityType.FALLING_BLOCK`'s 0.98 × 0.98 box, for piston pushes.
pub const FALLING_SHAPE: crate::physics::Shape = crate::physics::Shape { half_width: 0.49, height: 0.98 };

/// v1.0 second gap round R8c: Nether portals, End portals and End gateways
/// have no collision (`Blocks`' `noCollision`), so a falling block falls
/// into them, but they can't be replaced: one landing in them drops as an
/// item (`canBeReplaced` fails), unless it goes through first.
pub fn is_portal_cell(b: Block) -> bool {
    b.is_nether_portal() || b == Block::END_PORTAL || b == Block::END_GATEWAY
}

/// `WebBlock.entityInside`'s hold on a move.
const WEB_SPEED: DVec3 = DVec3::new(0.25, 0.05, 0.25);

/// `Entity.onInsideBlock`: a fall starts anew in `b`
/// (`#fall_damage_resetting`: what is climbed, sweet berries, cobwebs).
fn resets_fall(b: Block) -> bool {
    use crate::datapack::game_tags::{BlockTag, block_or};
    block_or(BlockTag::FallDamageResetting, b, || {
        b.is_climbable() || matches!(b.base(), Block::COBWEB | super::overworld_blocks::SWEET_BERRY_BUSH)
    })
}

/// What a falling block's tick comes to ([`World::step_falling`]).
enum Step {
    /// It is still a falling block.
    Falls,
    /// It left the world.
    Gone,
    /// It came to rest, or a concrete powder met water, in this cell
    /// (`blockPosition`).
    Lands { cell: IVec3, in_water: bool },
}

/// The top of a block Java's collision shape is lower for than the game's: a
/// chest's and a lectern's 14, a stonecutter's 9. A falling block comes to
/// rest inside their cell.
fn low_top(b: Block) -> Option<f64> {
    static LOW: std::sync::LazyLock<StateSet> = std::sync::LazyLock::new(|| {
        StateSet::of(|b| {
            crate::commands::blocks::state_java_id(b).is_some_and(|id| {
                !id.contains(':') && (id.ends_with("chest") || id == "lectern" || id == "stonecutter")
            })
        })
    });
    if !LOW.has(b) {
        return None;
    }
    let sixteenths = if crate::commands::blocks::state_java_id(b) == Some("stonecutter") { 9.0 } else { 14.0 };
    Some(sixteenths / 16.0)
}

/// The boxes a falling block meets in the cell `p`, which holds `b`
/// (`getCollisionShape` with its `EntityCollisionContext`).
pub(super) fn boxes<W: crate::physics::BlockSource + ?Sized>(
    world: &W,
    p: IVec3,
    b: Block,
    context: CollisionContext,
    mut f: impl FnMut(DVec3, DVec3),
) {
    match low_top(b) {
        Some(top) => f(p.as_dvec3(), p.as_dvec3() + DVec3::new(1.0, top, 1.0)),
        None => crate::physics::cell_boxes_context(world, p, Some(context), f),
    }
}

/// The collision context of `f` where it is.
fn context_of(f: &FallingBlock) -> CollisionContext {
    CollisionContext { falling_block: true, ..CollisionContext::entity(f.pos.y, (f.from_y - f.pos.y).max(0.0), false) }
}

impl World {
    /// v1.0 final F7: `PistonMovingBlockEntity.moveCollidedEntities` for
    /// falling blocks, right after the moving blocks advance. A slime
    /// block's launch becomes its fall speed (v1.0 final F9: or, pushing
    /// sideways, its sideways speed); a horizontal push moves it off the
    /// grid, and it then moves as its box does ([`World::tick_falling`]).
    pub(super) fn push_falling_blocks(&mut self) {
        if self.falling.is_empty() {
            return;
        }
        let mut falling = std::mem::take(&mut self.falling);
        for f in &mut falling {
            let half = DVec3::new(0.5, 0.0, 0.5);
            let mut feet = f.pos + half;
            let mut vel = DVec3::new(f.side.x, -f.speed, f.side.z);
            let body = super::piston::PushBody {
                pos: &mut feet,
                vel: &mut vel,
                vel_per_tick: 20.0,
                shape: FALLING_SHAPE,
                on_ground: Some(false),
                noclip: false,
                step: 0.0,
            };
            if super::piston::push_body(self, body) {
                f.pos = feet - half;
                f.speed = -vel.y;
                f.side = DVec3::new(vel.x, 0.0, vel.z);
            }
        }
        self.falling = falling;
    }

    /// `FallingBlockEntity.fall`: the cell keeps its fluid, the entity is dry.
    pub(super) fn start_scaffolding_fall(&mut self, p: IVec3, block: Block, wet: bool) {
        self.set_block(p, if wet { Block::WATER } else { Block::AIR });
        self.falling.push(FallingBlock::new(block, p.as_dvec3(), 0.0));
    }

    /// Keep the ordered motion entries paired with the blocks that
    /// remain in the level file after region records have been taken.
    pub fn save_falling_state(&self, props: &mut std::collections::BTreeMap<String, String>) {
        props.insert("falling".into(), self.falling_to_string());
        let motion = self.falling_motion_to_string();
        if motion.is_empty() {
            props.remove("falling_motion");
        } else {
            props.insert("falling_motion".into(), motion);
        }
    }

    /// Optional dimension property. Removed source cells and these in-flight
    /// blocks are saved in the same world snapshot, preventing loss mid-fall.
    pub fn falling_to_string(&self) -> String {
        let mut entries = vec!["v1".to_string()];
        let mut stored: Vec<_> = self.stored_falling.iter().collect();
        stored.sort_unstable_by_key(|(p, _)| (p.x, p.y, p.z));
        entries
            .extend(self.falling.iter().chain(stored.into_iter().flat_map(|(_, blocks)| blocks)).map(|f| f.entry().0));
        entries.join("|")
    }

    /// v1.0 round 2 R1: the `falling_motion` dimension property, one `;`
    /// entry per [`World::falling_to_string`] block in the same order: the
    /// sideways speed and the height the fall began at (Java's `Motion` and
    /// `fall_distance`), empty for a block falling straight from where it
    /// is. Empty when every entry is.
    pub fn falling_motion_to_string(&self) -> String {
        let mut stored: Vec<_> = self.stored_falling.iter().collect();
        stored.sort_unstable_by_key(|(p, _)| (p.x, p.y, p.z));
        let entries: Vec<String> =
            self.falling.iter().chain(stored.into_iter().flat_map(|(_, blocks)| blocks)).map(|f| f.entry().1).collect();
        if entries.iter().all(String::is_empty) { String::new() } else { entries.join(";") }
    }

    /// Moves the falling blocks of chunk `pos`, which is unloading, into
    /// storage until the chunk loads again.
    pub(super) fn store_falling(&mut self, pos: IVec3) {
        if self.falling.is_empty() {
            return;
        }
        let mut kept = Vec::with_capacity(self.falling.len());
        for f in std::mem::take(&mut self.falling) {
            if self.entity_chunk(f.pos) == pos {
                self.stored_falling.entry(pos).or_default().push(f);
            } else {
                kept.push(f);
            }
        }
        self.falling = kept;
    }

    /// Falling blocks waiting in unloaded chunks.
    pub fn stored_falling_blocks(&self) -> usize {
        self.stored_falling.values().map(Vec::len).sum()
    }

    /// The scoreboard keeps a falling block's scores in an unloaded chunk, too.
    pub fn falling_uuids(&self) -> impl Iterator<Item = crate::entity::holder::Uuid> + '_ {
        self.falling
            .iter()
            .chain(self.stored_falling.values().flatten())
            .map(|f| f.identity.uuid)
            .filter(|u| u.is_some())
    }

    pub fn load_falling(&mut self, text: &str) {
        self.load_falling_with_motion(text, "");
    }

    /// [`World::load_falling`] with the `falling_motion` property
    /// ([`World::falling_motion_to_string`]; v1.0 round 2 R1), whose entries
    /// go with the blocks in order. A malformed motion entry is ignored.
    pub fn load_falling_with_motion(&mut self, text: &str, motion: &str) {
        let Some(blocks) = FallingBlock::entries(text, motion) else { return };
        self.falling.clear();
        self.stored_falling.clear();
        let newer = std::mem::take(&mut self.region_records.superseding_falling);
        for block in blocks {
            if !newer.contains(&block.identity.uuid) {
                self.restore_falling(block);
            }
        }
    }

    pub(super) fn restore_falling(&mut self, block: FallingBlock) {
        let chunk = self.entity_chunk(block.pos);
        if self.chunk_loaded(chunk) {
            self.falling.push(block);
        } else {
            self.stored_falling.entry(chunk).or_default().push(block);
        }
    }

    /// A LAN client's copy of the host's falling blocks: drawn only.
    pub fn set_falling_replica(&mut self, blocks: impl IntoIterator<Item = (Block, DVec3, DVec3)>) {
        self.stored_falling.clear();
        self.falling = blocks
            .into_iter()
            .take(256)
            .map(|(block, pos, previous_pos)| FallingBlock { previous_pos, ..FallingBlock::new(block, pos, 0.0) })
            .collect();
    }

    /// A host sends draw data only. Older rows end after the two positions.
    pub fn apply_falling_snapshot(&mut self, rows: &[serde_json::Value]) {
        self.stored_falling.clear();
        self.falling = rows.iter().take(256).filter_map(FallingBlock::from_replica).collect();
    }

    /// Reacts to the block at `p` changing: wakes fluids, drops the block
    /// if it is an unsupported gravity block, and pops off or drops whatever
    /// rested on it, all the way up.
    pub(super) fn settle(&mut self, mut p: IVec3) {
        self.update_sponges(p);
        self.drop_unsupported_signs(p);
        self.drop_unhung_ladders(p);
        self.drop_unhung_lantern(p);
        self.update_bells(p);
        self.drop_unsupported_copper(p);
        self.drop_unsupported_wall_torches(p);
        self.drop_unhung_colour_blocks(p);
        self.solidify_nearby_powder(p);
        self.update_overworld_plants(p);
        // v1.2 Track 8: `VineBlock.updateShape` beside the change, and
        // `SnowyBlock.updateShape` under it.
        self.update_vines(p);
        self.update_snowy_below(p);
        self.update_sniffer_plants(p);
        // v1.0 Track 4: `FarmlandBlock.updateShape` and `CropBlock.canSurvive`'s light.
        self.update_farmland_below(p);
        self.update_crop_light(p);
        self.update_utilities(p);
        self.update_multiface(p);
        self.update_chorus(p);
        loop {
            self.wake_fluids(p);
            self.wake_hanging(p, false);
            let Some(b) = self.get_block(p) else { return };
            if b.has_gravity()
                && !super::archaeology::owns(b.0)
                && self.block_or_void(p - IVec3::Y).is_some_and(yielding::free)
            {
                self.edit(p, Block::AIR, true);
                self.falling.push(FallingBlock::new(b, p.as_dvec3(), 0.0));
                continue; // `p` is air now: look at what was on top of it
            }
            let above = p + IVec3::Y;
            match self.get_block(above) {
                // Cactus, kelp and twisting vines recheck support on their own ticks.
                Some(a)
                    if !super::plant_soils::stands_on(a, b)
                        && super::growth_states::cactus_age(a).is_none()
                        && super::growing_plant::Plant::of(a).is_none() =>
                {
                    // A plant or torch that just lost its support pops off;
                    // seagrass leaves its water behind.
                    self.break_unsupported(above, a, if a.is_waterlogged() { Block::WATER } else { Block::AIR });
                    p = above;
                }
                Some(a) if super::archaeology::owns(a.0) && yielding::free(b) => {
                    self.schedule_redstone(above, 2, 0);
                    return;
                }
                Some(a) if a.has_gravity() && yielding::free(b) => p = above,
                _ => return,
            }
        }
    }

    /// `FallingBlock.updateShape`: a change at `p` has the blocks that fall
    /// beside and under it, which may hang in the air as generation leaves
    /// them, look below in two ticks (the dragon egg in five). `above` takes
    /// in the one over it, which [`World::settle`] drops itself.
    pub(super) fn wake_hanging(&mut self, p: IVec3, above: bool) {
        if self.remote {
            return;
        }
        let sides = [IVec3::X, IVec3::NEG_X, IVec3::Z, IVec3::NEG_Z, IVec3::NEG_Y];
        for at in sides.into_iter().chain(above.then_some(IVec3::Y)).map(|d| p + d) {
            if let Some(b) = self.get_block(at).filter(|b| b.has_gravity())
                && self.block_or_void(at - IVec3::Y).is_some_and(yielding::free)
            {
                self.schedule_redstone(at, if b == Block::DRAGON_EGG { 5 } else { 2 }, 0);
            }
        }
    }

    /// `FallingBlock.tick`: with nothing under it by now, it falls, and what
    /// rested on it after it.
    pub(super) fn hanging_tick(&mut self, p: IVec3) {
        if self.block_or_void(p - IVec3::Y).is_some_and(yielding::free) {
            self.settle(p);
        }
    }

    /// `ConcretePowderBlock.touchesLiquid`: water beside or over `p`, unless a
    /// full face closes it off (a waterlogged stair's back). Water below
    /// doesn't count.
    fn touches_water(&self, p: IVec3) -> bool {
        [IVec3::Y, IVec3::X, IVec3::NEG_X, IVec3::Z, IVec3::NEG_Z]
            .into_iter()
            .any(|d| self.get_block(p + d).is_some_and(|b| b.holds_water() && !super::mount_states::face_sturdy(b, -d)))
    }

    /// `ConcretePowderBlock.onLand` in the cell `p`, before it is filled.
    fn solidify_powder(&self, p: IVec3, block: Block) -> Block {
        match block.concrete_powder_color() {
            Some(c) if self.get_block(p).is_some_and(Block::holds_water) || self.touches_water(p) => Block::concrete(c),
            _ => block,
        }
    }

    /// `ConcretePowderBlock.updateShape` around a change at `p`. It sets
    /// before it can fall.
    pub(super) fn solidify_nearby_powder(&mut self, p: IVec3) {
        for d in [IVec3::ZERO, IVec3::X, IVec3::NEG_X, IVec3::Y, IVec3::NEG_Y, IVec3::Z, IVec3::NEG_Z] {
            let at = p + d;
            if let Some(c) = self.get_block(at).and_then(Block::concrete_powder_color)
                && self.touches_water(at)
            {
                self.edit(at, Block::concrete(c), true);
            }
        }
    }

    /// Ladders hung on `p` fall off once its face toward them is no longer
    /// sturdy (`LadderBlock.canAttachTo`: `isFaceSturdy`; v1.10 Track 5:
    /// it was opacity before, which dropped ladders from sturdy blocks
    /// that aren't opaque, such as shulker boxes, whenever their cell
    /// changed).
    fn drop_unhung_ladders(&mut self, p: IVec3) {
        let Some(wall) = self.get_block(p) else { return };
        if wall.is_opaque() {
            return;
        }
        for f in Facing::ALL {
            let at = p + f.offset();
            if let Some(ladder) = self.get_block(at)
                && ladder.shaped() == Some(Shaped::Ladder(f))
                && !super::mount_states::face_sturdy(wall, f.offset())
            {
                self.break_unsupported(at, ladder, Block::AIR);
            }
        }
    }

    /// `LanternBlock.updateShape`: a hanging lantern under `p` breaks when
    /// `p` can no longer hold it (`canSupportCenter` on its underside),
    /// leaving its water if waterlogged.
    fn drop_unhung_lantern(&mut self, p: IVec3) {
        let below = p - IVec3::Y;
        let Some(lantern) = self.get_block(below) else { return };
        if !super::mount_states::lantern_of(lantern).is_some_and(|l| l.hanging)
            || self.get_block(p).is_some_and(|b| super::mount_states::supports_center(b, IVec3::NEG_Y))
        {
            return;
        }
        self.break_unsupported(below, lantern, if lantern.is_waterlogged() { Block::WATER } else { Block::AIR });
    }

    /// v1.2 Track 4 (PLY-02c): the boxes of the entities falling blocks
    /// collide with during the next [`World::tick_falling`]
    /// (`Entities::collidable_boxes`: boats, living shulkers, still happy
    /// ghasts), as they are before the world's tick.
    pub fn set_falling_solids(&mut self, boxes: Vec<EntityBox>) {
        self.falling_solids = boxes;
    }

    /// Snap render interpolation when the offline game pauses.
    pub fn snapshot_falling_positions(&mut self) {
        for f in &mut self.falling {
            f.previous_pos = f.pos;
        }
    }

    /// `FallingBlockEntity.tick` for every falling block, one after another
    /// as Java's entities tick: what one lands as is there for the next.
    pub fn tick_falling(&mut self, dt: f64) {
        self.clear_stalactite_hits();
        self.redstone.fell_through.clear();
        let falling = std::mem::take(&mut self.falling);
        let solids = std::mem::take(&mut self.falling_solids);
        let mut kept = Vec::with_capacity(falling.len());
        for mut f in falling {
            let stays = match self.step_falling(&mut f, dt, &solids) {
                Step::Falls => true,
                Step::Gone => false,
                Step::Lands { cell, in_water } => !self.land_falling(&mut f, cell, in_water),
            };
            if stays {
                kept.push(f);
            }
        }
        // What the landings set off falls from the next tick on.
        kept.append(&mut self.falling);
        self.falling = kept;
        self.falling_solids = solids;
    }

    /// One block's tick up to where it comes to rest.
    fn step_falling(&mut self, f: &mut FallingBlock, dt: f64, solids: &[EntityBox]) -> Step {
        f.previous_pos = f.pos;
        if !self.is_entity_ticking(f.pos.floor().as_ivec3()) {
            return Step::Falls;
        }
        // v1.2 Track 4 (GEN-04c): `time++` first.
        f.time = f.time.saturating_add(1);
        if !f.identity.no_gravity() {
            f.speed = (f.speed + GRAVITY * dt).min(TERMINAL_SPEED);
        }
        let start = f.pos;
        // v1.0 final F9: off the grid, or moving sideways, it moves as
        // `FallingBlockEntity.tick`'s `move(SELF, deltaMovement)` does:
        // its 0.98 box against every block shape it meets. v1.2 Track 4
        // (PLY-02c): so does one near an entity it collides with. Any other
        // meets the shapes of its own column only.
        let on_grid = |v: f64| (v - v.round()).abs() < 1.0e-9;
        let near_entity = !solids.is_empty() && {
            let (min, max) = f.aabb();
            let reach = DVec3::new(0.0, f.speed * dt + 1.0, 0.0);
            solids.iter().any(|&(a, b)| a.cmplt(max + reach).all() && b.cmpgt(min - reach).all())
        };
        let free = f.side == DVec3::ZERO && on_grid(f.pos.x) && on_grid(f.pos.z) && !near_entity;
        let moved = if free { self.fall_in_column(f, dt) } else { self.move_falling_box(f, dt, solids) };
        // Unloaded below: wait for the chunk rather than vanish.
        let Some(on_ground) = moved else { return Step::Falls };
        self.falling_inside_blocks(f, start);
        let half = DVec3::new(0.5, 0.0, 0.5);
        // `Entity.checkFallDamage`: heard as it hits the ground, unless its
        // fall came to nothing (water). One at rest in a portal has been.
        if on_ground && !f.resting && f.from_y > f.pos.y {
            let on = self.fell_on(f);
            self.emit_game_event(f.pos + half, GameEvent::HitGround, EventSource::NONE, on);
        }
        let mut cell = (f.pos + half).floor().as_ivec3();
        let powder = f.block.concrete_powder_color().is_some();
        let mut in_water = powder && self.get_block(cell).is_some_and(Block::holds_water);
        // A powder moving over a block a tick clips its move
        // (`ClipContext.Fluid.SOURCE_ONLY`) and lands in the first source it
        // crossed (v1.2 integration, review S3 and S8).
        if powder && (DVec3::new(f.side.x, f.speed, f.side.z) / 20.0).length_squared() > 1.0 {
            let (from, to) = (start + half, f.pos + half);
            let steps = ((to - from).length() * 8.0).ceil().max(1.0) as u32;
            let crossed = (0..=steps)
                .map(|i| from.lerp(to, f64::from(i) / f64::from(steps)).floor().as_ivec3())
                .find(|&c| self.get_block(c).is_some_and(waterlog::holds_source));
            if let Some(c) = crossed {
                (cell, in_water) = (c, true);
            }
        }
        if !on_ground && !in_water {
            if self.falling_expired(f) {
                return Step::Gone;
            }
            let drag = AIR_DRAG.powf(dt * 20.0);
            f.speed *= drag;
            f.side *= drag;
            if f.side.length_squared() < 1.0e-10 {
                f.side = DVec3::ZERO;
            }
            return Step::Falls;
        }
        // R8c: at rest inside a portal it waits a tick for its portal step
        // (Java's goes in the same tick); still there after that, it lands
        // (and drops).
        if !f.resting && f.portal_cooldown == 0 && self.get_block(cell).is_some_and(is_portal_cell) {
            (f.speed, f.resting) = (0.0, true);
            return Step::Falls;
        }
        Step::Lands { cell, in_water }
    }

    /// `Entity.move` for a block falling straight down its column: to the
    /// highest shape under it, so a fast one never tunnels through a floor.
    /// Whether it came to rest; `None` over a chunk that isn't loaded.
    fn fall_in_column(&self, f: &mut FallingBlock, dt: f64) -> Option<bool> {
        let cell = (f.pos + DVec3::new(0.5, 0.0, 0.5)).floor().as_ivec3();
        let context = context_of(f);
        // Its box is 0.98 wide: a shape that keeps to the cell's edge misses it.
        let meets = |lo: DVec3, hi: DVec3| {
            let (x, z) = (f64::from(cell.x), f64::from(cell.z));
            lo.x < x + 0.99 && hi.x > x + 0.01 && lo.z < z + 0.99 && hi.z > z + 0.01
        };
        let mut target = f.pos.y - f.speed * dt;
        if f.webbed {
            target = f.pos.y - f.speed * dt * WEB_SPEED.y;
            (f.speed, f.webbed) = (0.0, false);
        }
        // Launched up by a slime block or a bubble column: it stops under
        // whatever it would rise into.
        if target > f.pos.y {
            let top = IVec3::new(cell.x, (target + FALLING_SHAPE.height).floor() as i32, cell.z);
            let mut open = true;
            match self.block_or_void(top) {
                Some(b) if top.y > cell.y => boxes(self, top, b, context, |lo, hi| open &= !meets(lo, hi)),
                Some(_) => {}
                None => open = false,
            }
            if open {
                f.pos.y = target;
            } else {
                f.speed = 0.0;
            }
            return Some(false);
        }
        let mut floor: Option<f64> = None;
        let mut y = cell.y;
        // A fence's shape reaches half a block into the cell above it.
        while f64::from(y) + 1.5 > target && floor.is_none_or(|h| h < f64::from(y) + 1.5) {
            let p = IVec3::new(cell.x, y, cell.z);
            // v1.14 Track 3: out of the world it falls on through the void
            // until `falling_expired`.
            match self.block_or_void(p) {
                Some(b) => boxes(self, p, b, context, |lo, hi| {
                    if meets(lo, hi) && hi.y <= f.pos.y + 1.0e-7 && hi.y > target {
                        floor = Some(floor.map_or(hi.y, |h| h.max(hi.y)));
                    }
                }),
                None if floor.is_none() && f64::from(y) + 1.0 > target => return None,
                None => break,
            }
            y -= 1;
        }
        f.pos.y = floor.unwrap_or(target);
        if floor.is_some() {
            f.speed = 0.0;
        }
        Some(floor.is_some())
    }

    /// The block `f` came down on (`getOnPosLegacy`): the one 0.2 under it, or
    /// the fence or wall that reaches up to it from the cell below.
    fn fell_on(&self, f: &FallingBlock) -> Option<Block> {
        let at = (f.pos + DVec3::new(0.5, -0.2, 0.5)).floor().as_ivec3();
        let b = self.get_block(at)?;
        if b != Block::AIR {
            return Some(b);
        }
        let fence = self.get_block(at - IVec3::Y)?;
        let mut holds = false;
        boxes(self, at - IVec3::Y, fence, context_of(f), |_, hi| holds |= (hi.y - f.pos.y).abs() < 1.0e-6);
        holds.then_some(fence)
    }

    /// How far `f` fell for the block it landed on (`Block.fallOn`): two and
    /// a half further on a stalagmite's tip, half as far on a bed or a shelf
    /// mushroom, and nowhere in powder snow.
    pub(super) fn fall_distance_on_landing(&self, f: &FallingBlock) -> f64 {
        let fell = f.from_y - f.pos.y;
        match self.fell_on(f) {
            _ if fell <= 0.0 => 0.0,
            Some(super::scaffolding::POWDER_SNOW) => 0.0,
            Some(b) if super::speleothem::stalagmite_tip(b) => fell + super::speleothem::STALAGMITE_FALL_EXTRA,
            b => fell * f64::from(1.0 - crate::player::fall_distance_reduction(b)),
        }
    }

    /// `applyEffectsFromBlocks` after a move from `start`: what the cells it
    /// touched on the way do to it, and it to them.
    fn falling_inside_blocks(&mut self, f: &mut FallingBlock, start: DVec3) {
        let half = DVec3::new(0.5, 0.0, 0.5);
        let (a, b) = (FALLING_SHAPE.aabb(start + half), f.aabb());
        let (min, max) = (a.0.min(b.0), a.1.max(b.1));
        let (lo, hi) = ((min + 1.0e-5).floor().as_ivec3(), (max - 1.0e-5).floor().as_ivec3());
        // Its middle's way, which the blocks that stop a fall ask for.
        let middle = (f.pos + half).floor().as_ivec3();
        let top = start.y.max(f.pos.y);
        let mut pressed = false;
        for y in lo.y..=hi.y {
            for z in lo.z..=hi.z {
                for x in lo.x..=hi.x {
                    let p = IVec3::new(x, y, z);
                    let Some(b) = self.get_block(p).filter(|&b| b != Block::AIR) else { continue };
                    f.doused |= b.holds_water();
                    pressed |= super::redstone_contacts::contact_block(b);
                    match b {
                        // `FrogspawnBlock.entityInside`: `destroyBlock(pos, false)`.
                        super::frog_blocks::FROGSPAWN => {
                            self.edit(p, Block::AIR, false);
                            self.post_destroyed(p, b);
                            self.destroy_effects(p, b);
                        }
                        // `WebBlock.entityInside`: `makeStuckInBlock`.
                        Block::COBWEB => (f.webbed, f.from_y) = (true, top),
                        _ => {}
                    }
                    if (x, z) == (middle.x, middle.z) && f64::from(y) <= top && resets_fall(b) {
                        f.from_y = top;
                    }
                }
            }
        }
        // `EntityFluidInteraction.getFallDistanceMultiplier`: 0 in water.
        if f.doused {
            f.from_y = f.pos.y;
        }
        // Pressure plates and strings on its way, for the next
        // [`World::redstone_contacts`].
        if pressed {
            self.redstone.fell_through.push((min, max));
        }
        // `BubbleColumnBlock.entityInside`.
        if let Some(dy) = super::bubble::apply(|p| self.get_block(p), min, max, -f.speed / 20.0) {
            (f.speed, f.from_y) = (-dy * 20.0, f.pos.y);
        }
    }

    /// The landing half of `FallingBlockEntity.tick`: the block goes back in
    /// the grid at `p` if what is there gives way and it can stay, and
    /// breaks into its item otherwise. False while a moving piston has the
    /// cell: it waits.
    fn land_falling(&mut self, f: &mut FallingBlock, p: IVec3, in_water: bool) -> bool {
        // `Block block = blockState.getBlock()`, before the landing wears an
        // anvil: the item is of the block that fell.
        let fell = f.block;
        // `BrushableBlock` disables placement and drops after falling
        // (`cancelDrop`).
        let settings = f.settings();
        let mut cancelled = settings.cancel_drop || f.worn_out;
        if f.settings.is_some() && settings.hurt_entities {
            let distance = (self.fall_distance_on_landing(f) - 1.).ceil().max(0.) as f32;
            let damage = (distance * settings.amount).floor().min(settings.max as f32);
            if damage > 0.0 {
                self.landing_hit(fell, p, damage);
            }
        }
        // `causeFallDamage`: an anvil that fell more than a block may land
        // one step more worn, or break. v1.0 second gap round R15: it hurts
        // the living entities in its box (2 a block past the first, at most
        // 40, as the `falling_anvil` damage type), and plays level event
        // 1031 as it lands (`AnvilBlock.onLand`) or 1029 as it breaks
        // (`onBrokenAfterFall`).
        if fell.is_anvil() && settings.hurt_entities && settings.amount > 0. && settings.max > 0 {
            let roll = (self.roll() >> 40) as f32 / (1u64 << 24) as f32;
            let (damage, wear) = crate::enchant::falling_anvil_landing(fell, self.fall_distance_on_landing(f), roll);
            if damage > 0.0 && f.settings.is_none() {
                self.anvil_hit(p, damage);
            }
            match wear {
                Some(None) => cancelled = true,
                Some(Some(worn)) => f.block = worn,
                None => {}
            }
        }
        let here = self.block_or_void(p).unwrap_or(Block::STONE);
        if here == super::redstone_blocks::MOVING {
            (f.speed, f.side, f.from_y) = (0.0, f.side * 0.7, f.pos.y);
            f.worn_out = cancelled;
            return false;
        }
        if cancelled {
            if fell.is_anvil() {
                if !f.identity.silent() {
                    self.env_cue(p, crate::env_cues::Cue::AnvilDestroy);
                }
            } else {
                // v1.0 Track 9: `BrushableBlock.onBrokenAfterFall` breaks
                // for all to see and hear, and posts `block_destroy`, at the
                // falling block's centre.
                let centre = f.pos + DVec3::new(0.5, FALLING_SHAPE.height / 2.0, 0.5);
                let cell = centre.floor().as_ivec3();
                self.destroy_effects_with_sound(cell, fell, !f.identity.silent());
                self.emit_game_event(centre, GameEvent::BlockDestroy, EventSource::NONE, None);
            }
            return true;
        }
        // Pointed dripstone can't stay on its tip (`canSurvive`).
        if self.stalactite_landed(p, f) {
            return true;
        }
        // Scaffolding neither, too far from a post. An unloaded support
        // neighbour isn't proof of that: place it and let its scheduled tick
        // decide once the chunk loads.
        let mut survives = true;
        if super::scaffolding::is_scaffolding(fell) {
            if [IVec3::NEG_Y, IVec3::X, IVec3::NEG_X, IVec3::Z, IVec3::NEG_Z]
                .into_iter()
                .any(|d| self.get_block(p + d).is_none())
            {
                self.schedule_redstone(p, 1, 0);
            } else {
                survives = super::scaffolding::distance(|q| self.support_block(q), p) != 7;
            }
        }
        // `wouldContinueFalling`: at rest on a ledge's edge or on a boat, with
        // nothing under the cell itself.
        let nothing_under = !in_water && self.block_or_void(p - IVec3::Y).is_some_and(yielding::free);
        if survives && !nothing_under && yielding::gives_way(here) {
            // Outside the build height nothing is placed, and it breaks too.
            let block = self.solidify_powder(p, f.block);
            if self.edit(p, block, true) {
                if fell.is_anvil() && !f.identity.silent() {
                    self.env_cue(p, crate::env_cues::Cue::AnvilLand);
                }
                if let Some(data) = f.block_data.as_deref().and_then(Tag::as_compound) {
                    crate::commands::block_nbt::load_fallen(self, p, data);
                }
                self.settle(p);
                return true;
            }
        }
        if self.rules.entity_drops && settings.drop_item {
            // v1.14 Track 1: `callOnBrokenAfterFall`, with the item.
            if fell.is_anvil() && !f.identity.silent() {
                self.env_cue(p, crate::env_cues::Cue::AnvilDestroy);
            }
            self.drop_fallen(p, fell);
        }
        true
    }

    /// v1.2 Track 4 (GEN-04c): `FallingBlockEntity.tick`'s limit for a
    /// block still in the air after its move (not on the ground, not a
    /// concrete powder stuck in water): past 600 ticks, or past 100 in or
    /// below the bottom row or above the top one (`getMinY`, `getMaxY`), it
    /// leaves the world, dropping its block's item with `entity_drops`
    /// (never suspicious sand or gravel, whose drop `BrushableBlock`
    /// disables). One inside a portal it may use this tick goes through it
    /// first (`handlePortal` comes before this check), so it stays for its
    /// portal step. Returns whether it left.
    fn falling_expired(&mut self, f: &FallingBlock) -> bool {
        let cell = (f.pos + DVec3::new(0.5, 0.0, 0.5)).floor().as_ivec3();
        let outside = cell.y <= self.min_y() || cell.y > self.max_y() - 1;
        if !(f.time > 600 || f.time > 100 && outside) {
            return false;
        }
        let (min, max) = f.aabb();
        if f.portal_cooldown == 0 && crate::entity::portal_travel::touched_portal(&*self, min, max).is_some() {
            return false;
        }
        if f.settings().drop_item && !super::archaeology::owns(f.block.0) {
            self.drop_fallen(cell, f.block);
        }
        true
    }

    /// v1.0 R2: `FallingBlockEntity`'s `spawnAtLocation(block)` for a block
    /// that couldn't settle: its own item, only with `entity_drops`. No loot
    /// table has a say (gravel is gravel, never flint), nor `block_drops`.
    pub(in crate::world) fn drop_fallen(&mut self, p: IVec3, block: Block) {
        if !self.rules.entity_drops {
            return;
        }
        if crate::mods::content::owns_state(block.0) {
            let tile = std::mem::replace(&mut self.tile_drops, true);
            self.spill_block(p, block);
            self.tile_drops = tile;
        } else if let Some(item) = block.canonical().drop() {
            self.drops.push((p, crate::inventory::Stack::new(item, 1)));
        }
    }

    /// A Java blast of `power` at `center` that breaks blocks
    /// ([`World::exploded_cells`] then [`World::detonate`]): each drop
    /// survives by its loot table's explosion rules. Chunks are remeshed on
    /// the workers; what rested on the blasted blocks falls or pops off.
    /// Returns how many blocks were destroyed. Hurt entities first with
    /// [`crate::entity::Entities::explode`].
    pub fn explode(&mut self, center: DVec3, power: f64) -> usize {
        self.explode_with_drops(center, power, true)
    }

    /// As [`World::explode`], with block drops controlled by `drop_blocks`.
    pub fn explode_with_drops(&mut self, center: DVec3, power: f64, drop_blocks: bool) -> usize {
        self.explode_with_decay(center, power, drop_blocks, true)
    }

    /// As [`World::explode_with_drops`]. With `decay` (Java's
    /// `DESTROY_WITH_DECAY`) drops are rolled with the explosion radius;
    /// without it (`DESTROY`, which TNT uses by default) every drop stays.
    pub fn explode_with_decay(&mut self, center: DVec3, power: f64, drop_blocks: bool, decay: bool) -> usize {
        let cells = self.exploded_cells(center, power as f32);
        self.detonate(&cells, power as f32, drop_blocks, decay, false)
    }

    /// Removes many blocks at once without drops (the dragon smashing
    /// through), remeshing on the workers and relighting once.
    pub fn break_blocks(&mut self, cells: &[IVec3]) {
        // `Level.removeBlock` leaves the cell's fluid: a waterlogged block's
        // water ([`World::edit`]), and (v1.0 gap Track 8b) a bubble column's
        // source, from which the column re-forms on the next bubble tick.
        let to = |w: &Self, p: IVec3| {
            if w.get_block(p).is_some_and(super::bubble::is_column) { Block::WATER } else { Block::AIR }
        };
        let removed: Vec<IVec3> = cells
            .iter()
            .copied()
            .filter(|&p| {
                let to = to(self, p);
                self.edit(p, to, false)
            })
            .collect();
        for &p in &removed {
            self.settle(p);
        }
        self.update_block_light();
    }

    /// v1.0 final F9: one step of a falling block that left the grid: its
    /// 0.98 box moves through `physics` with the falling block's collision
    /// context (powder snow holds it). Whether it is on the ground; `None`
    /// while the cell below it isn't loaded.
    fn move_falling_box(&mut self, f: &mut FallingBlock, dt: f64, solids: &[EntityBox]) -> Option<bool> {
        let half = DVec3::new(0.5, 0.0, 0.5);
        let mut feet = f.pos + half;
        let cell = feet.floor().as_ivec3();
        if self.get_block(cell - IVec3::Y).is_none() || self.get_block(cell).is_none() {
            f.speed = 0.0;
            return None;
        }
        let mut vel = DVec3::new(f.side.x, -f.speed, f.side.z);
        let context = context_of(f);
        let mut delta = vel * dt;
        let webbed = std::mem::take(&mut f.webbed);
        if webbed {
            delta *= WEB_SPEED;
        }
        // v1.2 Track 4 (PLY-02c): `Entity.collide` meets the boxes of the
        // entities it collides with too (boats, living shulkers, still
        // happy ghasts).
        let hit =
            crate::physics::move_box_with(&*self, &mut feet, &mut vel, delta, FALLING_SHAPE, Some(context), solids);
        if webbed {
            vel = DVec3::ZERO;
        }
        // v1.2 Track 4 (PLY-02c): `applyEffectsFromBlocks` after the move:
        // honey's side slows its fall (`HoneyBlock.entityInside`; a falling
        // block plays no slide effects).
        if let Some(slide) = crate::physics::honey_slide(&*self, feet, FALLING_SHAPE, hit.on_ground, vel / 20.0) {
            vel = slide * 20.0;
            f.from_y = feet.y;
        }
        if hit.on_ground {
            feet.y = self.rest_height(feet, context);
        }
        f.pos = feet - half;
        f.speed = -vel.y;
        f.side = DVec3::new(vel.x, 0.0, vel.z);
        Some(hit.on_ground)
    }

    /// Where a box the game's collision stopped at `feet` is in Java: lower
    /// if all that holds it up are blocks of [`low_top`].
    fn rest_height(&self, feet: DVec3, context: CollisionContext) -> f64 {
        let (min, max) = FALLING_SHAPE.aabb(feet);
        let y = (feet.y - 1.0e-6).floor() as i32;
        let mut top: Option<f64> = None;
        let mut low = false;
        for z in min.z.floor() as i32..=max.z.floor() as i32 {
            for x in min.x.floor() as i32..=max.x.floor() as i32 {
                let p = IVec3::new(x, y, z);
                let Some(b) = self.block_or_void(p) else { continue };
                low |= low_top(b).is_some();
                boxes(self, p, b, context, |lo, hi| {
                    if lo.x < max.x && hi.x > min.x && lo.z < max.z && hi.z > min.z && hi.y <= feet.y + 1.0e-6 {
                        top = Some(top.map_or(hi.y, |t: f64| t.max(hi.y)));
                    }
                });
            }
        }
        if low { top.unwrap_or(feet.y) } else { feet.y }
    }

    pub fn falling_blocks(&self) -> &[FallingBlock] {
        &self.falling
    }

    pub(crate) fn summon_falling(&mut self, feet: DVec3, block: Block) -> usize {
        let mut f = FallingBlock::new(block, feet - DVec3::new(0.5, 0., 0.5), 0.);
        f.settings = Some(FallSettings { cancel_drop: false, amount: 0., ..f.settings() });
        self.falling.push(f);
        self.falling.len() - 1
    }

    pub(crate) fn falling_mut(&mut self, index: usize) -> Option<&mut FallingBlock> {
        self.falling.get_mut(index)
    }

    pub(crate) fn remove_falling(&mut self, index: usize) {
        if index < self.falling.len() {
            self.falling.remove(index);
        }
    }

    /// v1.0 second gap round R8b: every falling block's portal step
    /// (`FallingBlockEntity.tick` calls `handlePortal`): `step` marks it
    /// or counts its cooldown down, and those that go leave the world.
    pub fn falling_portal_departures(
        &mut self,
        mut step: impl FnMut(&World, (DVec3, DVec3), &mut u16) -> Option<(super::portal::PortalKind, IVec3)>,
    ) -> Vec<(super::portal::PortalKind, IVec3, FallingBlock)> {
        if self.falling.is_empty() {
            return Vec::new();
        }
        let mut falling = std::mem::take(&mut self.falling);
        let mut out = Vec::new();
        falling.retain_mut(|f| match step(self, f.aabb(), &mut f.portal_cooldown) {
            Some((kind, cell)) => {
                out.push((kind, cell, f.clone()));
                false
            }
            None => true,
        });
        self.falling = falling;
        out
    }

    /// v1.0 second gap round R8c: the rest of the tick of a falling block
    /// that just crossed to or from the End (`FallingBlockEntity.teleport`
    /// sets `forceTickAfterTeleportToDuplicate`, so the departed entity
    /// finishes `tick` in the old level): on the ground it lands where it
    /// is, which in a portal it can't (`canBeReplaced` fails), so it drops
    /// as an item with `entity_drops`, while its copy goes on. In the air
    /// nothing more happens (its 600-tick limit isn't modelled).
    pub fn finish_departed_falling(&mut self, f: &FallingBlock) {
        if !f.resting {
            return;
        }
        let p = (f.pos + DVec3::new(0.5, 0.0, 0.5)).floor().as_ivec3();
        self.land_falling(&mut f.clone(), p, false);
    }

    /// v1.0 second gap round R8b: a falling block arrives through a portal
    /// with its feet at `feet` and motion `vel` (blocks a second; see
    /// [`FallingBlock::motion`]), on its cooldown. Its fall so far goes
    /// with it.
    pub fn arrive_falling(&mut self, mut f: FallingBlock, feet: DVec3, vel: DVec3, cooldown: u16) {
        let pos = feet - DVec3::new(0.5, 0.0, 0.5);
        f.from_y += pos.y - f.pos.y;
        (f.pos, f.previous_pos) = (pos, pos);
        // Up, too: a bubble column can send one through a gateway.
        f.speed = (-vel.y).clamp(-TERMINAL_SPEED, TERMINAL_SPEED);
        f.side = DVec3::new(vel.x, 0.0, vel.z);
        f.portal_cooldown = cooldown;
        f.resting = false;
        let chunk = self.entity_chunk(f.pos);
        if self.chunk_loaded(chunk) {
            self.falling.push(f);
        } else {
            self.stored_falling.entry(chunk).or_default().push(f);
        }
    }
}

#[cfg(test)]
mod piston_tests {
    //! v1.0 final F7: moving blocks push falling blocks
    //! (`FallingBlockEntity` is `PushReaction.PUSH_PULL`).
    use super::*;
    use crate::world::{chunk::ChunkData, redstone_blocks as r, terrain::Generator};
    use std::sync::Arc;

    const O: IVec3 = IVec3::new(8, 140, 8);

    /// v1.0 round 2 R1: a save keeps a pushed block's sideways speed and
    /// where its fall began (`falling_motion`); `falling` keeps its format.
    #[test]
    fn a_saved_falling_block_keeps_its_sideways_speed_and_fall() {
        let mut w = World::new_headless(Arc::new(Generator::new(7)), Default::default(), 2);
        w.insert_chunk(IVec3::new(0, 4, 0), Arc::new(ChunkData::Uniform(Block::AIR)), false);
        let mut f = FallingBlock::new(Block::SAND, O.as_dvec3(), 3.0);
        f.side = DVec3::new(2.5, 0.0, -1.0);
        f.from_y = O.y as f64 + 6.0;
        w.falling.push(FallingBlock::new(Block::GRAVEL, O.as_dvec3() + DVec3::X, 0.0));
        w.falling.push(f.clone());
        let (blocks, motion) = (w.falling_to_string(), w.falling_motion_to_string());
        assert_eq!(blocks.split('|').count(), 3, "v1 and two plain entries");
        assert!(!blocks.contains(&format!("{}", O.y + 6)), "the old key's format is unchanged");
        let mut loaded = World::new_headless(Arc::new(Generator::new(7)), Default::default(), 2);
        loaded.insert_chunk(IVec3::new(0, 4, 0), Arc::new(ChunkData::Uniform(Block::AIR)), false);
        loaded.load_falling_with_motion(&blocks, &motion);
        let sand = loaded.falling.iter().find(|b| b.block == Block::SAND).unwrap();
        assert_eq!((sand.side, sand.from_y, sand.speed), (f.side, f.from_y, 3.0));
        let gravel = loaded.falling.iter().find(|b| b.block == Block::GRAVEL).unwrap();
        assert_eq!((gravel.side, gravel.from_y), (DVec3::ZERO, gravel.pos.y));
        // Without the key (an older save), they fall from where they are.
        loaded.load_falling(&blocks);
        assert!(loaded.falling.iter().all(|b| b.side == DVec3::ZERO && b.from_y == b.pos.y));
    }

    #[test]
    fn a_falling_block_in_front_of_a_pushed_stone_moves_with_it_and_lands_in_its_new_column() {
        let mut w = World::new_headless(Arc::new(Generator::new(7)), Default::default(), 2);
        for c in [IVec3::new(0, 4, 0), IVec3::new(0, 3, 0)] {
            w.insert_chunk(c, Arc::new(ChunkData::Uniform(Block::AIR)), false);
        }
        assert!(w.set_block(O, r::piston(2, false, false)));
        assert!(w.set_block(O + IVec3::X, Block::STONE));
        // Sand in the stone's destination cell, hanging there mid-fall.
        w.falling.push(FallingBlock::new(Block::SAND, (O + IVec3::X * 2).as_dvec3(), 0.0));
        assert!(w.set_block(O - IVec3::Z, r::REDSTONE_BLOCK));
        for _ in 0..3 {
            w.tick_redstone();
        }
        // 0.98 wide from x + 2.01: two pushes of 0.5 put it 0.01 past the
        // stone's face, back on the grid one cell east.
        let f = &w.falling[0];
        assert!((f.pos.x - (O.x as f64 + 3.0)).abs() < 1e-9, "{:?}", f.pos);
        assert_eq!(f.pos.y, O.y as f64);
        assert!(w.set_block(O + IVec3::X * 3 - IVec3::Y * 2, Block::STONE));
        for _ in 0..40 {
            w.tick_falling(0.05);
        }
        assert_eq!(w.get_block(O + IVec3::X * 3 - IVec3::Y), Some(Block::SAND));
    }

    /// v1.0 final F9: a slime block's sideways push leaves the sand moving
    /// at a block a tick (`deltaMovement`, 0.98 drag a tick); off the grid
    /// it collides as its 0.98 box does, so it stops against a pillar,
    /// falls down its face and lands in the column under its centre.
    #[test]
    fn sand_a_slime_block_launches_sideways_flies_on_and_lands_against_a_pillar() {
        let mut w = World::new_headless(Arc::new(Generator::new(7)), Default::default(), 2);
        for c in [IVec3::new(0, 4, 0), IVec3::new(1, 4, 0)] {
            w.insert_chunk(c, Arc::new(ChunkData::Uniform(Block::AIR)), false);
        }
        assert!(w.set_block(O, r::piston(2, false, false)));
        assert!(w.set_block(O + IVec3::X, crate::world::stone_blocks::SLIME_BLOCK));
        w.falling.push(FallingBlock::new(Block::SAND, (O + IVec3::X * 2).as_dvec3(), 0.0));
        let floor = O.y - 3;
        for x in O.x..O.x + 12 {
            assert!(w.set_block(IVec3::new(x, floor, O.z), Block::STONE));
        }
        for y in floor..O.y + 2 {
            assert!(w.set_block(IVec3::new(O.x + 6, y, O.z), Block::STONE));
        }
        assert!(w.set_block(O - IVec3::Z, r::REDSTONE_BLOCK));
        for _ in 0..3 {
            w.tick_redstone();
        }
        let f = &w.falling[0];
        assert!((f.side.x - 20.0).abs() < 1e-9, "launched east: {:?}", f.side);
        for _ in 0..60 {
            w.tick_falling(0.05);
        }
        assert!(w.falling.is_empty(), "landed");
        assert_eq!(w.get_block(IVec3::new(O.x + 5, floor + 1, O.z)), Some(Block::SAND));
    }
}

#[cfg(test)]
mod portal_tests {
    //! v1.0 second gap round R8b: falling blocks through portals
    //! (`FallingBlockEntity.tick`'s `handlePortal`).
    use super::*;
    use crate::world::portal::PortalKind;
    use crate::world::{chunk::ChunkData, terrain::Generator};
    use std::sync::Arc;

    #[test]
    fn a_falling_block_leaves_through_a_portal_and_arrives_with_its_fall_and_cooldown() {
        let mut w = World::new_headless(Arc::new(Generator::new(7)), Default::default(), 2);
        w.insert_chunk(IVec3::new(0, 4, 0), Arc::new(ChunkData::Uniform(Block::AIR)), false);
        let cell = IVec3::new(8, 140, 8);
        w.set_block(cell, Block::NETHER_PORTAL);
        let mut f = FallingBlock::new(Block::SAND, cell.as_dvec3() + DVec3::Y * 0.3, 12.0);
        f.from_y = cell.y as f64 + 10.0;
        w.falling.push(f);
        let gone = w.falling_portal_departures(|world, aabb, cooldown| {
            crate::entity::portal_travel::step(world, aabb, true, cooldown, &mut |_| true)
        });
        assert_eq!(gone.len(), 1);
        assert!(w.falling.is_empty());
        let (kind, entry, f) = gone.into_iter().next().unwrap();
        assert_eq!((kind, entry), (PortalKind::Nether, cell));
        assert_eq!(f.motion(), DVec3::new(0.0, -12.0, 0.0));
        // Its batch entries read back as the same block.
        let (text, motion) = f.entry();
        let back = FallingBlock::parse(&text, &motion).expect("its entry");
        assert_eq!((back.block, back.pos, back.from_y), (f.block, f.pos, f.from_y));
        let feet = DVec3::new(8.5, 150.0, 8.5);
        w.arrive_falling(back, feet, f.motion(), 300);
        let a = &w.falling[0];
        assert_eq!((a.pos, a.portal_cooldown), (DVec3::new(8.0, 150.0, 8.0), 300));
        assert!((a.from_y - (150.0 + 9.7)).abs() < 1e-9, "its fall so far goes with it: {}", a.from_y);
        assert_eq!(a.speed, 12.0);
        // The cooldown is saved (`PortalCooldown`) and read back.
        let (text, motion) = (w.falling_to_string(), w.falling_motion_to_string());
        let mut again = World::new_headless(Arc::new(Generator::new(7)), Default::default(), 2);
        again.insert_chunk(IVec3::new(0, 4, 0), Arc::new(ChunkData::Uniform(Block::AIR)), false);
        again.load_falling_with_motion(&text, &motion);
        assert_eq!(again.falling[0].portal_cooldown, 300);
        // On cooldown, it stays.
        let gone = again.falling_portal_departures(|world, aabb, cooldown| {
            crate::entity::portal_travel::step(world, aabb, true, cooldown, &mut |_| true)
        });
        assert!(gone.is_empty());
    }
    /// R8c: a falling block falls into an End portal (no collision), rests
    /// there a tick, leaves through it, and the departed block finishes its
    /// tick in the old level: on the ground in a portal it can't replace,
    /// so it drops as an item while its copy travels (Java's End duplicate,
    /// `forceTickAfterTeleportToDuplicate`). Arriving on its cooldown, one
    /// landing in a portal drops instead of waiting.
    #[test]
    fn a_falling_block_crossing_to_the_end_leaves_its_item_behind() {
        let mut w = World::new_headless(Arc::new(Generator::new(7)), Default::default(), 2);
        w.insert_chunk(IVec3::new(0, 4, 0), Arc::new(ChunkData::Uniform(Block::AIR)), false);
        let cell = IVec3::new(8, 140, 8);
        w.set_block(cell - IVec3::Y, Block::BEDROCK);
        w.set_block(cell, Block::END_PORTAL);
        w.falling.push(FallingBlock::new(Block::SAND, (cell + IVec3::Y * 2).as_dvec3(), 12.0));
        // The game's portal step follows each tick's fall.
        for _ in 0..10 {
            w.tick_falling(0.05);
            if w.falling.first().is_some_and(|f| f.resting) {
                break;
            }
        }
        assert_eq!(w.falling.len(), 1, "it rests in the portal");
        assert!(w.falling[0].resting);
        assert_eq!(w.falling[0].pos.y, cell.y as f64);
        assert_eq!(w.get_block(cell), Some(Block::END_PORTAL), "the portal stays");
        let gone = w.falling_portal_departures(|world, aabb, cooldown| {
            crate::entity::portal_travel::step(world, aabb, true, cooldown, &mut |_| true)
        });
        assert_eq!(gone.len(), 1);
        let (kind, _, f) = gone.into_iter().next().unwrap();
        assert_eq!(kind, PortalKind::End);
        w.drops.clear();
        w.finish_departed_falling(&f);
        assert!(w.drops.iter().any(|(_, s)| s.item == crate::item::Item::from(Block::SAND)), "the item stays behind");
        assert_eq!(w.get_block(cell), Some(Block::END_PORTAL));
        // Without `entity_drops` nothing stays.
        w.drops.clear();
        w.rules.entity_drops = false;
        w.finish_departed_falling(&f);
        assert!(w.drops.is_empty());
        w.rules.entity_drops = true;
        // In the air, the departed block leaves nothing.
        let mut airborne = f;
        airborne.resting = false;
        w.finish_departed_falling(&airborne);
        assert!(w.drops.is_empty());
        // Arriving on its cooldown, one that lands in the portal drops.
        let mut back = FallingBlock::new(Block::SAND, (cell + IVec3::Y).as_dvec3(), 4.0);
        back.portal_cooldown = 300;
        w.falling.push(back);
        for _ in 0..10 {
            w.tick_falling(0.05);
        }
        assert!(w.falling.is_empty());
        assert_eq!(w.get_block(cell), Some(Block::END_PORTAL));
        assert!(w.drops.iter().any(|(_, s)| s.item == crate::item::Item::from(Block::SAND)));
    }
}
