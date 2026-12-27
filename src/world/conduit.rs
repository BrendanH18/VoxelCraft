//! v0.16 Track F: the conduit (Java 26.3 `ConduitBlock` and
//! `ConduitBlockEntity`). See the dated verification record for sources and
//! differences.
//!
//! States 30848 (dry) and 30849 (waterlogged) from Track F's reservation
//! 30848–30975; texture layer 989 (the shell) from 989–1028. The block is the
//! 6 × 6 × 6 shell `Block.cube(6)`, strength 3, light 15, mined faster with
//! a pickaxe but dropping itself either way, and placed waterlogged in a
//! water source (`getStateForPlacement`).
//!
//! Each conduit is a block entity kept by position (saved in the
//! dimension's `conduits` property) and ticked in loaded chunks:
//!
//! - every 40 game ticks it re-reads its shape (`updateShape`): the 3 × 3 × 3
//!   around it must all be water, and the blocks of `#conduit_effect_block`
//!   on the three 5 × 5 rings around it (42 cells) make its frame; 16 or
//!   more make it active, 42 make it hunt;
//! - while active, the same pulse gives Conduit Power (260 ticks, ambient,
//!   with particles) to players in water or rain within
//!   `frame / 7 * 16` blocks (32 for 16 frame blocks up to 96 for 42), and a hunting conduit
//!   keeps or picks a hostile mob in water or rain within 8 blocks and hurts
//!   it for 4 (magic);
//! - it plays its activation and deactivation sounds when that changes, an
//!   ambient sound every 80 ticks and a short one every 60–99 ticks while
//!   active, and turns its cage (`activeRotation`) every tick.
//!
//! The world owns the shape and the timers; the game applies the powers,
//! the strikes (it holds the mobs) and the sounds from [`Event`]s.

use std::collections::BTreeMap;

use glam::IVec3;
use serde_json::{Value, json};

use super::block::{Block, Fluid, RenderKind};
use super::shape::{Box16, Boxes};

pub const FIRST: u16 = 30848;
pub const CONDUIT: Block = Block(FIRST);
pub const WATERLOGGED: Block = Block(FIRST + 1);
pub const LAST: u16 = FIRST + 1;

/// The shell's texture layer.
pub const SHELL_TEX: u16 = 989;
/// v1.0 second gap round R8c: `ConduitRenderer`'s textures in Java's
/// layouts, original art, each cut into 16 × 16 layers row by row: the
/// cage (`entity/conduit/cage`, 32 × 16: two layers), the open and closed
/// eye (16 × 16), and one frame of the wind and the vertical wind (64 × 32:
/// eight layers each).
pub const CAGE_TEX: u16 = 990;
pub const OPEN_EYE_TEX: u16 = 992;
pub const CLOSED_EYE_TEX: u16 = 993;
pub const WIND_TEX: u16 = 994;
pub const WIND_VERTICAL_TEX: u16 = 1002;
pub const TEX_END: u16 = 1010;
// Inside Track F's reservations: states 30848–30975, layers 989–1028.
const _: () = assert!(FIRST >= 30848 && LAST <= 30975 && SHELL_TEX >= 989 && TEX_END <= 1029);

/// v1.2 Track 6 (GEN-05e): `ConduitRenderer.SHELL_TEXTURE`
/// (`entity/conduit/base`, 32 × 16) in Java's `createShellLayer` box
/// layout, cut into two 16 × 16 layers row by row, on Track 6's layers
/// 4416–4479; original art, each face the middle of [`SHELL_TEX`]'s.
pub const SHELL_BASE_TEX: u16 = 4416;
pub const SHELL_BASE_TEX_END: u16 = SHELL_BASE_TEX + 2;
const _: () = assert!(SHELL_BASE_TEX >= 4416 && SHELL_BASE_TEX_END <= 4480);

/// A texel of the shell's 32 × 16 texture: the six 6 × 6 faces of
/// `addBox(-3, -3, -3, 6, 6, 6)` at `texOffs(0, 0)` (the top row's two at
/// 6 and 12, the sides along 0..24 below them), each the middle 6 × 6 of
/// the block art; clear elsewhere.
pub fn shell_base_pixel(layer: u16, x: usize, y: usize) -> [u8; 4] {
    let u = x + 16 * usize::from(layer.saturating_sub(SHELL_BASE_TEX));
    let used = if y < 6 { (6..18).contains(&u) } else { y < 12 && u < 24 };
    if !used {
        return [0; 4];
    }
    pixel(SHELL_TEX, 5 + u % 6, 5 + y % 6)
}

/// v1.1 Track 7: Java's `wind.png` and `wind_vertical.png` are 22 frames
/// of 64 × 32 (`wind.png.mcmeta`: `frametime` 3, `height` 32, no
/// interpolation); frame 0 is [`WIND_TEX`] and [`WIND_VERTICAL_TEX`], and
/// the other 21 of each follow here, each frame's six used 16 × 16 tiles
/// ([`WIND_USED_TILES`]; the top row's first and last are unused, as in
/// Java's layout), the wind's frames then the vertical wind's, on Track 7's
/// layers 4480–4731.
pub const WIND_FRAMES_TEX: u16 = 4480;
pub const WIND_FRAMES: u16 = 22;
/// Client ticks a wind frame shows (`frametime`).
pub const WIND_FRAME_TICKS: u32 = 3;
/// The tiles of a 64 × 32 wind frame the box's faces sample, row by row.
pub const WIND_USED_TILES: [u16; 6] = [1, 2, 4, 5, 6, 7];
pub const WIND_FRAMES_END: u16 = WIND_FRAMES_TEX + 2 * (WIND_FRAMES - 1) * WIND_USED_TILES.len() as u16;
// Track 7's reservation: layers 4480–4799.
const _: () = assert!(WIND_FRAMES_TEX >= 4480 && WIND_FRAMES_END <= 4800);

/// The layer of tile `tile` (0..8, row by row) of frame `frame` of the wind
/// (`vertical`: the vertical wind's). An unused tile answers with frame
/// 0's, which is clear.
pub fn wind_layer(vertical: bool, frame: u16, tile: u16) -> u16 {
    let first = if vertical { WIND_VERTICAL_TEX } else { WIND_TEX };
    let frame = frame % WIND_FRAMES;
    match WIND_USED_TILES.iter().position(|&t| t == tile) {
        Some(used) if frame > 0 => {
            WIND_FRAMES_TEX + (u16::from(vertical) * (WIND_FRAMES - 1) + frame - 1) * 6 + used as u16
        }
        _ => first + tile,
    }
}

/// The frame Java's animated wind shows `ticks` client ticks in.
pub fn wind_frame(ticks: u64) -> u16 {
    (ticks / u64::from(WIND_FRAME_TICKS) % u64::from(WIND_FRAMES)) as u16
}

/// A texel of [`WIND_FRAMES_TEX`]'s layers.
pub fn wind_frame_pixel(layer: u16, x: usize, y: usize) -> [u8; 4] {
    let i = layer - WIND_FRAMES_TEX;
    let (slot, used) = (i / 6, usize::from(i % 6));
    let vertical = slot >= WIND_FRAMES - 1;
    let frame = slot % (WIND_FRAMES - 1) + 1;
    wind_pixel(vertical, frame, usize::from(WIND_USED_TILES[used]), x, y)
}

/// A texel of tile `tile` of the wind's frame `frame`: three pale gusts
/// across each face, drifting a face's width over the 22 frames so the
/// loop closes, their dashes sliding along them twice as fast; the
/// vertical wind's run the other way. Original art in Java's layout.
fn wind_pixel(vertical: bool, frame: u16, tile: usize, x: usize, y: usize) -> [u8; 4] {
    const CLEAR: [u8; 4] = [0, 0, 0, 0];
    if tile == 0 || tile == 3 {
        return CLEAR;
    }
    let grain = ((x * 5 + y * 11 + (x ^ y) * 3) % 7) as u8 * 4;
    let (a, b) = if vertical { (y, x) } else { (x, y) };
    let drift = f32::from(frame) * 16.0 / f32::from(WIND_FRAMES);
    let slide = (drift * 2.0).round() as usize;
    for k in 0..3 {
        let row = (k as f32 * 16.0 / 3.0 + tile as f32 * 5.0 + drift).rem_euclid(16.0);
        let off = (b as f32 + 0.5 - row).rem_euclid(16.0);
        if off.min(16.0 - off) >= 0.5 {
            continue;
        }
        let along = (a + slide + k * 5 + tile * 3) % 16;
        if along % 8 < 5 {
            return [220, 240, 238, (180 + grain) | 0x80];
        }
    }
    CLEAR
}

/// `Blocks.CONDUIT`: `strength(3.0F)`.
pub const HARDNESS: f32 = 3.0;
/// `lightLevel(state -> 15)`.
pub const LIGHT: u8 = 15;

/// `ConduitBlockEntity`'s cadence and sizes.
pub const SHAPE_INTERVAL: u64 = 40;
pub const AMBIENT_INTERVAL: u64 = 80;
pub const MIN_ACTIVE_SIZE: usize = 16;
pub const MIN_KILL_SIZE: usize = 42;
pub const KILL_RANGE: f64 = 8.0;
/// `applyEffects`: Conduit Power for 260 ticks.
pub const EFFECT_TICKS: u32 = 260;
/// `updateAndAttackTarget`: 4 magic damage.
pub const ATTACK_DAMAGE: f32 = 4.0;
/// `getActiveRotation`'s radians per active tick.
pub const ROTATION_SPEED: f32 = -0.0375;

pub const fn owns(id: u16) -> bool {
    id >= FIRST && id <= LAST
}

pub fn is_conduit(b: Block) -> bool {
    owns(b.0)
}

/// The other half of the waterlogged pair, and whether `id` is the wet one.
pub const fn water_pair(id: u16) -> Option<(u16, bool)> {
    if owns(id) { Some((id ^ 1, id == LAST)) } else { None }
}

pub const fn registry(_id: u16) -> (&'static str, RenderKind, [u16; 6]) {
    ("conduit", RenderKind::Shaped, [SHELL_TEX; 6])
}

/// `Block.cube(6.0)`: the shape, outline and collision.
pub fn boxes() -> Boxes {
    Boxes::from_box(Box16 { min: [5, 5, 5], max: [11, 11, 11] })
}

/// `#conduit_effect_block`.
pub fn is_frame(b: Block) -> bool {
    if let Some(v) = crate::datapack::game_tags::block(crate::datapack::game_tags::BlockTag::ConduitEffectBlock, b) {
        return v;
    }
    use super::overworld_blocks as ob;
    matches!(b, ob::PRISMARINE | ob::PRISMARINE_BRICKS | ob::SEA_LANTERN | ob::DARK_PRISMARINE)
}

/// `Level.isWaterAt`: the cell's fluid is water (water, flowing water, and
/// blocks that hold it).
pub fn is_water(b: Block) -> bool {
    b.fluid() == Some(Fluid::Water) || b.is_waterlogged()
}

/// The 42 frame cells of `updateShape`: outside the 3 × 3 × 3 core, on one
/// of the three axis planes through the conduit, at distance 2 along one of
/// that plane's axes.
pub fn frame_offsets() -> impl Iterator<Item = IVec3> {
    (-2..=2i32).flat_map(|x| {
        (-2..=2i32).flat_map(move |y| {
            (-2..=2i32).filter_map(move |z| {
                let (ax, ay, az) = (x.abs(), y.abs(), z.abs());
                let outside = ax > 1 || ay > 1 || az > 1;
                let ring = (x == 0 && (ay == 2 || az == 2))
                    || (y == 0 && (ax == 2 || az == 2))
                    || (z == 0 && (ax == 2 || ay == 2));
                (outside && ring).then_some(IVec3::new(x, y, z))
            })
        })
    })
}

/// `applyEffects`: the power's range for a frame of `blocks`.
pub fn range(blocks: usize) -> i32 {
    blocks as i32 / 7 * 16
}

/// `BlockPos.closerThan(Vec3i, double)`: squared distance between the two
/// integer positions under `range` squared.
pub fn closer_than(a: IVec3, b: IVec3, range: f64) -> bool {
    ((a - b).as_dvec3()).length_squared() < range * range
}

/// What a conduit remembers between ticks.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Conduit {
    pub tick_count: u32,
    pub active: bool,
    pub hunting: bool,
    /// The frame cells `updateShape` found, in its order.
    pub frame: Vec<IVec3>,
    /// The mob it is hurting (`destroyTarget`), by uid; saved with the
    /// conduit (Java's `Target`), as mob uids are.
    pub target: Option<u32>,
    /// `activeRotation`, counted in ticks.
    pub rotation: f32,
    next_ambient: u64,
}

impl Conduit {
    /// `getActiveRotation(partial)`. Java uses this value as radians for
    /// the active cage and as degrees for the inactive shell.
    pub fn active_rotation(&self, partial: f32) -> f32 {
        (self.rotation + partial) * ROTATION_SPEED
    }
}

/// Conduits by position, kept while their chunk is unloaded.
#[derive(Default, Debug)]
pub struct State {
    pub conduits: BTreeMap<[i32; 3], Conduit>,
    /// A LAN replica's own tick count, for its conduits' cadence.
    replica_ticks: u64,
}

/// The conduit's sounds (`SoundEvents.CONDUIT_*`, played as `BLOCKS`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Cue {
    Activate,
    Deactivate,
    Ambient,
    AmbientShort,
    AttackTarget,
}

impl Cue {
    pub const ALL: [Cue; 5] = [Cue::Activate, Cue::Deactivate, Cue::Ambient, Cue::AmbientShort, Cue::AttackTarget];
}

/// What conduits did this tick, for the game to apply and play.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Event {
    Sound(Cue, IVec3),
    /// `applyEffects`: Conduit Power to players in water or rain whose block
    /// is closer than `range` to `pos`.
    Power {
        pos: IVec3,
        range: i32,
    },
    /// `updateAndAttackTarget`: keep or choose the target and strike it;
    /// `hunting` is false when the frame is short of 42 (the target is
    /// dropped).
    Hunt {
        pos: IVec3,
        hunting: bool,
    },
}

impl super::World {
    pub(super) fn track_conduit(&mut self, p: IVec3, old: Block, new: Block) {
        let key = p.to_array();
        if is_conduit(new) {
            if !is_conduit(old) {
                self.conduits.conduits.entry(key).or_default();
            }
        } else if is_conduit(old) {
            self.conduits.conduits.remove(&key);
        }
    }

    pub fn conduit(&self, p: IVec3) -> Option<&Conduit> {
        self.conduits.conduits.get(&p.to_array())
    }

    /// Conduits in loaded chunks, for drawing and particles.
    pub fn loaded_conduits(&self) -> impl Iterator<Item = (IVec3, &Conduit)> + '_ {
        self.conduits
            .conduits
            .iter()
            .map(|(p, c)| (IVec3::from_array(*p), c))
            .filter(|(p, _)| self.chunk_loaded(super::chunk::chunk_of(*p)))
    }

    /// Records the mob a hunting conduit now hurts (the game resolves it).
    pub fn set_conduit_target(&mut self, p: IVec3, target: Option<u32>) {
        if let Some(c) = self.conduits.conduits.get_mut(&p.to_array()) {
            c.target = target;
        }
    }

    /// Takes the conduit events since the last call.
    pub fn take_conduit_events(&mut self) -> Vec<Event> {
        std::mem::take(&mut self.conduit_events)
    }

    /// `updateShape`: whether the conduit at `p` is active, filling `frame`.
    pub fn conduit_shape(&self, p: IVec3, frame: &mut Vec<IVec3>) -> bool {
        frame.clear();
        for x in -1..=1 {
            for y in -1..=1 {
                for z in -1..=1 {
                    if !self.get_block(p + IVec3::new(x, y, z)).is_some_and(is_water) {
                        return false;
                    }
                }
            }
        }
        for o in frame_offsets() {
            if self.get_block(p + o).is_some_and(is_frame) {
                frame.push(p + o);
            }
        }
        frame.len() >= MIN_ACTIVE_SIZE
    }

    /// `ConduitBlockEntity.serverTick` (and `clientTick` on a LAN replica,
    /// which only animates) for every conduit in a loaded chunk, at game
    /// time `time`. `roll` is `level.getRandom().nextInt(40)` for the short
    /// ambient sound's next time.
    pub fn tick_conduits(&mut self, time: u64, mut roll: impl FnMut() -> u64) {
        if self.remote {
            let present: Vec<[i32; 3]> =
                self.banners().filter(|(_, b)| is_conduit(*b)).map(|(p, _)| p.to_array()).collect();
            self.conduits.conduits.retain(|k, _| present.contains(k));
            for k in present {
                self.conduits.conduits.entry(k).or_default();
            }
        }
        let keys: Vec<[i32; 3]> = self.conduits.conduits.keys().copied().collect();
        for key in keys {
            let p = IVec3::from_array(key);
            if !self.chunk_loaded(super::chunk::chunk_of(p)) || !self.get_block(p).is_some_and(is_conduit) {
                continue;
            }
            let Some(mut c) = self.conduits.conduits.remove(&key) else { continue };
            c.tick_count = c.tick_count.wrapping_add(1);
            if time.is_multiple_of(SHAPE_INTERVAL) {
                let mut frame = std::mem::take(&mut c.frame);
                let active = self.conduit_shape(p, &mut frame);
                c.frame = frame;
                if active != c.active && !self.remote {
                    self.conduit_events.push(Event::Sound(if active { Cue::Activate } else { Cue::Deactivate }, p));
                }
                c.active = active;
                c.hunting = c.frame.len() >= MIN_KILL_SIZE;
                if active && !self.remote {
                    self.conduit_events.push(Event::Power { pos: p, range: range(c.frame.len()) });
                    self.conduit_events.push(Event::Hunt { pos: p, hunting: c.hunting });
                }
            }
            if c.active {
                c.rotation += 1.0;
                if !self.remote {
                    if time.is_multiple_of(AMBIENT_INTERVAL) {
                        self.conduit_events.push(Event::Sound(Cue::Ambient, p));
                    }
                    if time > c.next_ambient {
                        c.next_ambient = time + 60 + roll();
                        self.conduit_events.push(Event::Sound(Cue::AmbientShort, p));
                    }
                }
            }
            self.conduits.conduits.insert(key, c);
        }
    }

    /// A LAN replica's conduits tick on its own clock (no powers, no sounds).
    pub fn tick_conduit_replicas(&mut self) {
        self.conduits.replica_ticks = self.conduits.replica_ticks.wrapping_add(1);
        let t = self.conduits.replica_ticks;
        self.tick_conduits(t, || 0);
    }

    /// `conduits` dimension property: each conduit's position, and (R8,
    /// 2026-11-29) under `targets` each hunting conduit's target by mob uid
    /// with its position, as Java saves `Target` (an `EntityReference`).
    /// Older saves have no `targets`; older readers ignore it.
    pub fn conduits_to_string(&self) -> String {
        let list: Vec<Value> = self.conduits.conduits.keys().map(|p| json!(p)).collect();
        let targets: Vec<Value> = self
            .conduits
            .conduits
            .iter()
            .filter_map(|(p, c)| c.target.map(|uid| json!([p[0], p[1], p[2], uid])))
            .collect();
        if targets.is_empty() {
            json!({"version": 1, "conduits": list}).to_string()
        } else {
            json!({"version": 1, "conduits": list, "targets": targets}).to_string()
        }
    }

    pub fn load_conduits(&mut self, text: &str) {
        let Ok(v) = serde_json::from_str::<Value>(text) else { return };
        let int = |a: &[Value], i: usize| a[i].as_i64().and_then(|n| i32::try_from(n).ok());
        for e in v["conduits"].as_array().into_iter().flatten() {
            let Some(p) =
                e.as_array().filter(|a| a.len() == 3).and_then(|a| Some([int(a, 0)?, int(a, 1)?, int(a, 2)?]))
            else {
                continue;
            };
            self.conduits.conduits.insert(p, Conduit::default());
        }
        for e in v["targets"].as_array().into_iter().flatten() {
            let Some((p, uid)) = e.as_array().filter(|a| a.len() == 4).and_then(|a| {
                let uid = a[3].as_u64().and_then(|u| u32::try_from(u).ok()).filter(|&u| u != 0)?;
                Some(([int(a, 0)?, int(a, 1)?, int(a, 2)?], uid))
            }) else {
                continue;
            };
            if let Some(c) = self.conduits.conduits.get_mut(&p) {
                c.target = Some(uid);
            }
        }
    }
}

/// Original art: a curled cream shell banded in tan.
pub fn pixel(layer: u16, x: usize, y: usize) -> [u8; 4] {
    if layer >= CAGE_TEX {
        return model_pixel(layer, x, y);
    }
    let (cx, cy) = (x as f32 - 7.5, y as f32 - 7.5);
    let n = ((x * 7 + y * 13 + x * y) % 9) as u8;
    // A spiral of growth bands around the middle.
    let band = ((cx * cx + cy * cy).sqrt() + cy.atan2(cx) * 1.6).rem_euclid(3.0) < 1.0;
    let c: [u8; 3] = if band { [196, 160, 118] } else { [236, 220, 188] };
    [c[0] - n, c[1] - n, c[2] - n, 255]
}

#[cfg(test)]
mod tests;

/// v1.0 second gap round R8c: a texel of the model textures (original art in
/// Java's layouts; transparent where Java's cutout textures are).
fn model_pixel(layer: u16, x: usize, y: usize) -> [u8; 4] {
    const CLEAR: [u8; 4] = [0, 0, 0, 0];
    let shade = |c: [u8; 3], d: u8| [c[0].saturating_sub(d), c[1].saturating_sub(d), c[2].saturating_sub(d), 255];
    let grain = ((x * 5 + y * 11 + (x ^ y) * 3) % 7) as u8 * 4;
    if layer < OPEN_EYE_TEX {
        // The cage: each 8 × 8 face (top at 8, bottom at 16, the sides
        // along the second row) a prismarine frame with corner studs.
        let u = x + 16 * usize::from(layer - CAGE_TEX);
        let (fx, fy) = (u % 8, y % 8);
        let used = y >= 8 || (8..24).contains(&u);
        if !used {
            return CLEAR;
        }
        let edge = fx == 0 || fx == 7 || fy == 0 || fy == 7;
        let stud = (fx == 1 || fx == 6) && (fy == 1 || fy == 6);
        return if edge {
            shade([108, 176, 156], grain)
        } else if stud {
            shade([60, 116, 104], grain / 2)
        } else {
            CLEAR
        };
    }
    if layer < WIND_TEX {
        // The eye's two faces, at 0 and 8 across the top half.
        if y >= 8 {
            return CLEAR;
        }
        let (cx, cy) = ((x % 8) as f32 - 3.5, y as f32 - 3.5);
        let lens = (cx / 3.6).powi(2) + (cy / 2.6).powi(2);
        if lens > 1.0 {
            return CLEAR;
        }
        if layer == CLOSED_EYE_TEX {
            // A shut lid with a dark seam across it.
            return if cy.abs() < 0.6 { [28, 52, 48, 255] } else { shade([74, 146, 128], grain) };
        }
        let r = (cx * cx + cy * cy).sqrt();
        return if lens > 0.72 {
            [30, 58, 54, 255]
        } else if r < 0.9 {
            [20, 14, 14, 255]
        } else if r < 2.0 {
            shade([212, 72, 44], grain / 2)
        } else {
            [226, 236, 230, 255]
        };
    }
    // The wind's first frame: pale gusts across the six 16 × 16 faces (the
    // top row's first and last tiles are unused, as in Java's layout); the
    // vertical wind's run the other way (v1.1 Track 7: [`wind_pixel`]).
    let vertical = layer >= WIND_VERTICAL_TEX;
    let tile = (layer - if vertical { WIND_VERTICAL_TEX } else { WIND_TEX }) as usize;
    wind_pixel(vertical, 0, tile, x, y)
}
