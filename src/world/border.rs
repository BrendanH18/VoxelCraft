//! v1.7 Track 5 (DEF-03): Java 26.3's world border
//! (`net.minecraft.world.level.border.WorldBorder`).
//!
//! In 26.3 each dimension has a border of its own, kept as the level's
//! `minecraft:world_border` saved data (`ServerLevel.getWorldBorder`), and
//! `/worldborder` changes the border of the level the command runs in. No
//! coordinate scale links them: the Nether's border is not the
//! Overworld's divided by 8 (the `Level` subclass that did that was removed
//! when the border became saved data; `LegacyWorldBorderFix` moved the old
//! `level.dat` keys into it).
//!
//! The border is a square around `center` of side `size`, which can move
//! from one size to another over a number of ticks (`MovingBorderExtent`,
//! counted in game ticks since 26.x, not milliseconds). Its edges are
//! clamped to the server's absolute world size (29,999,984). A player whose
//! box is outside it takes `damage_per_block` for every block beyond
//! `safe_zone` once a tick (`LivingEntity.baseTick`); entities inside and
//! close to it collide with it (`Entity.collectCollidersIgnoringWorldBorder`);
//! players can't use blocks outside it (`ServerLevel.mayInteract`).
//!
//! The client draws the wall near the camera (`WorldBorderRenderer`) and
//! reddens the vignette as the camera nears it (`Hud.extractVignette`):
//! [`WorldBorder::wall`] and [`WorldBorder::warning`] work those out.

use glam::{DVec3, IVec3};
use serde_json::{Value, json};

/// `WorldBorder.MAX_SIZE`: `5.999997E7F` as a double, 59,999,968.
pub const MAX_SIZE: f64 = 5.999997e7_f32 as f64;
/// `WorldBorder.MAX_CENTER_COORDINATE`.
pub const MAX_CENTER: f64 = 2.9999984e7;
/// `MinecraftServer.getAbsoluteMaxWorldSize`.
pub const ABSOLUTE_MAX: i32 = 29_999_984;

/// The level file key the border is saved under (Java's saved data id).
pub const KEY: &str = "world_border";

/// Texture layer 5200 (v1.7 Track 5's 6200..6232 moved by the integrator
/// onto Track 4's unused 5200..: the block array ends right after it): the
/// wall's force field.
pub const TEX: u16 = 5200;
pub const FORCEFIELD: u16 = TEX;
pub const TEX_END: u16 = TEX + 1;
const _: () = assert!(TEX >= 5200 && TEX_END <= 5232);

/// `BorderStatus`, with its colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Growing,
    Shrinking,
    Stationary,
}

impl Status {
    /// `BorderStatus.getColor`.
    pub fn color(self) -> u32 {
        match self {
            Status::Growing => 4_259_712,
            Status::Shrinking => 16_724_016,
            Status::Stationary => 2_138_367,
        }
    }
}

/// `WorldBorder.BorderExtent`: a fixed size, or a size moving between two.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Extent {
    Static {
        size: f64,
    },
    Moving {
        from: f64,
        to: f64,
        /// `lerpDuration`, ticks.
        duration: f64,
        /// `lerpProgress`: ticks left.
        left: i64,
        size: f64,
        previous: f64,
    },
}

/// Java's `WorldBorder` (one dimension's).
#[derive(Clone, Debug, PartialEq)]
pub struct WorldBorder {
    pub damage_per_block: f64,
    pub safe_zone: f64,
    /// Ticks (`WorldBorderWarningTimeFix` turned the old seconds into ticks).
    pub warning_time: i32,
    pub warning_blocks: i32,
    center_x: f64,
    center_z: f64,
    absolute_max: i32,
    extent: Extent,
    /// Counts the changes the border's listeners hear (not the ticks of a
    /// move), so LAN guests are sent the border again only when it changes.
    revision: u32,
}

impl Default for WorldBorder {
    /// `WorldBorder.Settings.DEFAULT`.
    fn default() -> Self {
        Self {
            damage_per_block: 0.2,
            safe_zone: 5.0,
            warning_time: 300,
            warning_blocks: 5,
            center_x: 0.0,
            center_z: 0.0,
            absolute_max: ABSOLUTE_MAX,
            extent: Extent::Static { size: MAX_SIZE },
            revision: 0,
        }
    }
}

fn clamp_edge(v: f64, max: i32) -> f64 {
    v.clamp(-f64::from(max), f64::from(max))
}

impl WorldBorder {
    pub fn center(&self) -> (f64, f64) {
        (self.center_x, self.center_z)
    }

    pub fn revision(&self) -> u32 {
        self.revision
    }

    fn changed(&mut self) {
        self.revision = self.revision.wrapping_add(1);
    }

    /// `getSize`.
    pub fn size(&self) -> f64 {
        match self.extent {
            Extent::Static { size } | Extent::Moving { size, .. } => size,
        }
    }

    /// The size `partial` of the way from the last tick's to this one's.
    fn size_at(&self, partial: f32) -> f64 {
        match self.extent {
            Extent::Static { size } => size,
            Extent::Moving { size, previous, .. } => previous + f64::from(partial) * (size - previous),
        }
    }

    /// `getLerpTime`: the ticks a move has left, 0 when still.
    pub fn lerp_time(&self) -> i64 {
        match self.extent {
            Extent::Static { .. } => 0,
            Extent::Moving { left, .. } => left,
        }
    }

    /// `getLerpTarget`.
    pub fn lerp_target(&self) -> f64 {
        match self.extent {
            Extent::Static { size } => size,
            Extent::Moving { to, .. } => to,
        }
    }

    /// `getLerpSpeed`: blocks a tick.
    pub fn lerp_speed(&self) -> f64 {
        match self.extent {
            Extent::Static { .. } => 0.0,
            Extent::Moving { from, to, duration, .. } => (from - to).abs() / duration,
        }
    }

    /// `getStatus`.
    pub fn status(&self) -> Status {
        match self.extent {
            Extent::Static { .. } => Status::Stationary,
            Extent::Moving { from, to, .. } if to < from => Status::Shrinking,
            Extent::Moving { .. } => Status::Growing,
        }
    }

    pub fn min_x(&self, partial: f32) -> f64 {
        clamp_edge(self.center_x - self.size_at(partial) / 2.0, self.absolute_max)
    }
    pub fn max_x(&self, partial: f32) -> f64 {
        clamp_edge(self.center_x + self.size_at(partial) / 2.0, self.absolute_max)
    }
    pub fn min_z(&self, partial: f32) -> f64 {
        clamp_edge(self.center_z - self.size_at(partial) / 2.0, self.absolute_max)
    }
    pub fn max_z(&self, partial: f32) -> f64 {
        clamp_edge(self.center_z + self.size_at(partial) / 2.0, self.absolute_max)
    }

    /// `isWithinBounds(x, z, margin)`.
    pub fn within(&self, x: f64, z: f64, margin: f64) -> bool {
        x >= self.min_x(0.0) - margin
            && x < self.max_x(0.0) + margin
            && z >= self.min_z(0.0) - margin
            && z < self.max_z(0.0) + margin
    }

    /// `isWithinBounds(BlockPos)`.
    pub fn contains_block(&self, p: IVec3) -> bool {
        self.within(f64::from(p.x), f64::from(p.z), 0.0)
    }

    /// `isWithinBounds(ChunkPos)`: a 16-block chunk wholly inside.
    pub fn contains_chunk(&self, x: i32, z: i32) -> bool {
        let (x0, z0) = (f64::from(x * 16), f64::from(z * 16));
        self.within(x0, z0, 0.0) && self.within(x0 + 15.0, z0 + 15.0, 0.0)
    }

    /// `isWithinBounds(AABB)`: both corners, the far one pulled in by
    /// `1.0E-5F`.
    pub fn contains_box(&self, min: DVec3, max: DVec3) -> bool {
        let e = f64::from(1.0e-5_f32);
        self.within(min.x, min.z, 0.0) && self.within(max.x - e, max.z - e, 0.0)
    }

    /// `clampVec3ToBound`.
    pub fn clamp(&self, p: DVec3) -> DVec3 {
        let e = f64::from(1.0e-5_f32);
        // A damaged save or a border clipped at the absolute limit may
        // have no interior. Keep the edge itself in that case.
        let inside = |v: f64, lo: f64, hi: f64| v.clamp(lo, (hi - e).max(lo));
        DVec3::new(inside(p.x, self.min_x(0.0), self.max_x(0.0)), p.y, inside(p.z, self.min_z(0.0), self.max_z(0.0)))
    }

    pub fn clamp_to_block(&self, p: DVec3) -> IVec3 {
        self.clamp(p).floor().as_ivec3()
    }

    pub fn from_props(props: &std::collections::BTreeMap<String, String>) -> Self {
        props.get(KEY).map_or_else(Self::default, |t| Self::load(t))
    }

    /// `getDistanceToBorder`: to the nearest edge, negative outside.
    pub fn distance(&self, x: f64, z: f64) -> f64 {
        let north = z - self.min_z(0.0);
        let south = self.max_z(0.0) - z;
        let west = x - self.min_x(0.0);
        let east = self.max_x(0.0) - x;
        west.min(east).min(north).min(south)
    }

    /// `isInsideCloseToBorder`: whether an entity at `(x, z)` moving within
    /// the box `min..max` collides with the border.
    pub fn close_inside(&self, x: f64, z: f64, min: DVec3, max: DVec3) -> bool {
        let (sx, sz) = (max.x - min.x, max.z - min.z);
        let big = (if sx.abs() >= sz.abs() { sx } else { sz }).max(1.0);
        self.distance(x, z) < big * 2.0 && self.within(x, z, big)
    }

    /// `getCollisionShape` near `min..max`: everything outside the whole
    /// blocks the border passes through, as up to four slabs cut to the
    /// query's neighbourhood.
    pub fn collision_boxes(&self, min: DVec3, max: DVec3, mut f: impl FnMut(DVec3, DVec3)) {
        let (x0, x1) = (self.min_x(0.0).floor(), self.max_x(0.0).ceil());
        let (z0, z1) = (self.min_z(0.0).floor(), self.max_z(0.0).ceil());
        let pad = 16.0;
        let (lo, hi) = (min - DVec3::splat(pad), max + DVec3::splat(pad));
        let mut slab = |a: DVec3, b: DVec3| {
            let (a, b) = (a.max(lo), b.min(hi));
            if a.cmplt(b).all() && a.cmplt(max).all() && b.cmpgt(min).all() {
                f(a, b);
            }
        };
        slab(DVec3::new(lo.x, lo.y, lo.z), DVec3::new(x0, hi.y, hi.z));
        slab(DVec3::new(x1, lo.y, lo.z), DVec3::new(hi.x, hi.y, hi.z));
        slab(DVec3::new(x0, lo.y, lo.z), DVec3::new(x1, hi.y, z0));
        slab(DVec3::new(x0, lo.y, z1), DVec3::new(x1, hi.y, hi.z));
    }

    /// `LivingEntity.baseTick`'s border damage for a player whose box is
    /// `min..max` and centre `(x, z)`: at least 1, a whole number.
    pub fn damage(&self, x: f64, z: f64, min: DVec3, max: DVec3) -> Option<f32> {
        if self.contains_box(min, max) {
            return None;
        }
        let dist = self.distance(x, z) + self.safe_zone;
        (dist < 0.0 && self.damage_per_block > 0.0).then(|| (-dist * self.damage_per_block).floor().max(1.0) as f32)
    }

    /// `Hud.extractVignette`'s `borderWarningStrength` for a camera at
    /// `(x, z)`, 0 to 1.
    pub fn warning(&self, x: f64, z: f64) -> f32 {
        let dist = self.distance(x, z) as f32;
        let moving = (self.lerp_speed() * f64::from(self.warning_time)).min((self.lerp_target() - self.size()).abs());
        let warning = f64::from(self.warning_blocks).max(moving);
        if f64::from(dist) < warning { (1.0 - (f64::from(dist) / warning) as f32).clamp(0.0, 1.0) } else { 0.0 }
    }

    pub fn set_center(&mut self, x: f64, z: f64) {
        self.center_x = x;
        self.center_z = z;
        self.changed();
    }

    /// `setSize`: at once.
    pub fn set_size(&mut self, size: f64) {
        self.extent = Extent::Static { size };
        self.changed();
    }

    /// `lerpSizeBetween`: from `from` to `to` over `ticks`.
    pub fn lerp_size(&mut self, from: f64, to: f64, ticks: i64) {
        self.extent = if from == to || ticks <= 0 {
            Extent::Static { size: to }
        } else {
            let duration = ticks as f64;
            Extent::Moving { from, to, duration, left: ticks, size: from, previous: from }
        };
        self.changed();
    }

    pub fn set_safe_zone(&mut self, v: f64) {
        self.safe_zone = v;
        self.changed();
    }

    pub fn set_damage_per_block(&mut self, v: f64) {
        self.damage_per_block = v;
        self.changed();
    }

    pub fn set_warning_time(&mut self, ticks: i32) {
        self.warning_time = ticks;
        self.changed();
    }

    pub fn set_warning_blocks(&mut self, blocks: i32) {
        self.warning_blocks = blocks;
        self.changed();
    }

    /// `tick`: a moving border takes its next step (`MovingBorderExtent.update`).
    pub fn tick(&mut self) {
        if let Extent::Moving { from, to, duration, left, size, .. } = self.extent {
            let left = left - 1;
            let progress = (duration - left as f64) / duration;
            let next = if progress < 1.0 { from + progress * (to - from) } else { to };
            self.extent = if left <= 0 {
                Extent::Static { size: to }
            } else {
                Extent::Moving { from, to, duration, left, size: next, previous: size }
            };
        }
    }

    /// `WorldBorder.Settings`, as the level saves it (`world_border.dat`'s
    /// `data`), with Java's keys.
    pub fn to_json(&self) -> Value {
        json!({
            "center_x": self.center_x,
            "center_z": self.center_z,
            "damage_per_block": self.damage_per_block,
            "safe_zone": self.safe_zone,
            "warning_blocks": self.warning_blocks,
            "warning_time": self.warning_time,
            "size": self.size(),
            "lerp_time": self.lerp_time(),
            "lerp_target": self.lerp_target(),
        })
    }

    pub fn save(&self) -> String {
        self.to_json().to_string()
    }

    /// Reads [`WorldBorder::save`] as `applyInitialSettings` does. A missing
    /// or unreadable entry is the default border (old worlds), as Java's
    /// codec failing leaves it; out-of-range centres are refused too
    /// (`Codec.doubleRange`).
    pub fn load(text: &str) -> Self {
        Self::from_json(&serde_json::from_str(text).unwrap_or_default()).unwrap_or_default()
    }

    fn from_json(v: &Value) -> Option<Self> {
        let f = |k: &str| v[k].as_f64().filter(|n| n.is_finite());
        let i = |k: &str| v[k].as_i64().and_then(|n| i32::try_from(n).ok());
        let (cx, cz) = (f("center_x")?, f("center_z")?);
        if cx.abs() > MAX_CENTER || cz.abs() > MAX_CENTER {
            return None;
        }
        let mut b = WorldBorder {
            center_x: cx,
            center_z: cz,
            damage_per_block: f("damage_per_block")?,
            safe_zone: f("safe_zone")?,
            warning_blocks: i("warning_blocks")?,
            warning_time: i("warning_time")?,
            ..Default::default()
        };
        let (size, lerp_time, target) = (f("size")?, v["lerp_time"].as_i64()?, f("lerp_target")?);
        if lerp_time > 0 {
            b.lerp_size(size, target, lerp_time);
        } else {
            b.set_size(size);
        }
        Some(b)
    }

    /// `ClientboundInitializeBorderPacket` (and the six packets that change
    /// one part), with the damage settings a guest needs to show what its
    /// host does.
    pub fn sync(&self) -> Sync {
        Sync {
            center: [self.center_x, self.center_z],
            old_size: self.size(),
            new_size: self.lerp_target(),
            lerp_time: self.lerp_time(),
            absolute_max: self.absolute_max,
            warning_blocks: self.warning_blocks,
            warning_time: self.warning_time,
            damage_per_block: self.damage_per_block,
            safe_zone: self.safe_zone,
        }
    }

    /// `ClientPacketListener.handleInitializeBorder`.
    pub fn apply(&mut self, s: &Sync) {
        self.center_x = s.center[0];
        self.center_z = s.center[1];
        if s.lerp_time > 0 {
            self.lerp_size(s.old_size, s.new_size, s.lerp_time);
        } else {
            self.set_size(s.new_size);
        }
        self.absolute_max = s.absolute_max;
        self.warning_blocks = s.warning_blocks;
        self.warning_time = s.warning_time;
        self.damage_per_block = s.damage_per_block;
        self.safe_zone = s.safe_zone;
        self.changed();
    }

    /// `WorldBorderRenderer.extract` and `prepare`: the wall's faces near a
    /// camera at `camera`, `distance` blocks of render distance, `far` the
    /// depth's far plane. `None` when the camera is too far from every edge
    /// (or far outside).
    pub fn wall(&self, camera: DVec3, distance: f64, far: f64, partial: f32) -> Option<Wall> {
        let (min_x, max_x) = (self.min_x(partial), self.max_x(partial));
        let (min_z, max_z) = (self.min_z(partial), self.max_z(partial));
        let (cx, cz) = (camera.x, camera.z);
        let deep_inside =
            cx < max_x - distance && cx > min_x + distance && cz < max_z - distance && cz > min_z + distance;
        let far_out = cx < min_x - distance || cx > max_x + distance || cz < min_z - distance || cz > max_z + distance;
        if deep_inside || far_out {
            return None;
        }
        let alpha = (1.0 - self.distance(cx, cz) / distance).powi(4).clamp(0.0, 1.0);
        if alpha <= 0.0 {
            return None;
        }
        let half = far as f32;
        let v0 = -((camera.y * 0.5) - (camera.y * 0.5).floor()) as f32;
        let v1 = v0 + half;
        let (bmin_x, bmax_x) = (min_x + 0.01, max_x - 0.01);
        let (bmin_z, bmax_z) = (min_z + 0.01, max_z - 0.01);
        let lo_z = (cz - distance).floor().max(bmin_z);
        let hi_z = (cz + distance).ceil().min(bmax_z);
        let lo_x = (cx - distance).floor().max(bmin_x);
        let hi_x = (cx + distance).ceil().min(bmax_x);
        let u0z = ((lo_z.floor() as i64 & 1) as f32) * 0.5;
        let u1z = (hi_z - lo_z) as f32 / 2.0;
        let u0x = ((lo_x.floor() as i64 & 1) as f32) * 0.5;
        let u1x = (hi_x - lo_x) as f32 / 2.0;
        let y = |up: bool| camera.y + if up { f64::from(half) } else { -f64::from(half) };
        let p = |x: f64, up: bool, z: f64| DVec3::new(x, y(up), z);
        // North, south, west, east in `Direction.get2DDataValue` order
        // (south 0, west 1, north 2, east 3), as `rebuildWorldBorderBuffer`
        // lays them out.
        let south = [
            (p(lo_x, false, bmax_z), [u0x, v1]),
            (p(hi_x, false, bmax_z), [u1x + u0x, v1]),
            (p(hi_x, true, bmax_z), [u1x + u0x, v0]),
            (p(lo_x, true, bmax_z), [u0x, v0]),
        ];
        let west = [
            (p(bmin_x, false, lo_z), [u0z, v1]),
            (p(bmin_x, false, hi_z), [u1z + u0z, v1]),
            (p(bmin_x, true, hi_z), [u1z + u0z, v0]),
            (p(bmin_x, true, lo_z), [u0z, v0]),
        ];
        let north = [
            (p(hi_x, false, bmin_z), [u0x, v1]),
            (p(lo_x, false, bmin_z), [u1x + u0x, v1]),
            (p(lo_x, true, bmin_z), [u1x + u0x, v0]),
            (p(hi_x, true, bmin_z), [u0x, v0]),
        ];
        let east = [
            (p(bmax_x, false, hi_z), [u0z, v1]),
            (p(bmax_x, false, lo_z), [u1z + u0z, v1]),
            (p(bmax_x, true, lo_z), [u1z + u0z, v0]),
            (p(bmax_x, true, hi_z), [u0z, v0]),
        ];
        // `WorldBorderRenderState.closestBorder`, nearest first; a side is
        // drawn while nearer than the render distance.
        let mut sides = [(cz - min_z, north), (max_z - cz, south), (cx - min_x, west), (max_x - cx, east)];
        sides.sort_by(|a, b| a.0.total_cmp(&b.0));
        let faces = sides.iter().filter(|(d, _)| *d < distance).map(|(_, f)| *f).collect();
        Some(Wall { alpha: alpha as f32, color: self.status().color(), faces })
    }
}

/// The level file key of the chunks `/forceload` marked.
pub const FORCED_KEY: &str = "forced_chunks";

impl super::World {
    /// v1.7 Track 5: writes the level's border, forced chunks and
    /// `/fillbiome` cells into its level file's `props`, each only when it
    /// differs from a new level's (older worlds' files stay as they were).
    pub fn save_level_extras(&self, props: &mut std::collections::BTreeMap<String, String>) {
        let border = self.border.save();
        if border != WorldBorder::default().save() {
            props.insert(KEY.to_string(), border);
        }
        if !self.forced.is_empty() {
            let list: Vec<[i32; 2]> = self.forced.iter().map(|&(x, z)| [x, z]).collect();
            props.insert(FORCED_KEY.to_string(), json!(list).to_string());
        }
        if let Some(edits) = self.biome_edits.save() {
            props.insert(super::biome_edits::KEY.to_string(), edits);
        }
    }

    /// Reads [`super::World::save_level_extras`]; a level without them (an
    /// old world's) has the default border, no forced chunks and its
    /// generated biomes.
    pub fn load_level_extras(&mut self, props: &std::collections::BTreeMap<String, String>) {
        self.border = WorldBorder::from_props(props);
        self.forced = props
            .get(FORCED_KEY)
            .and_then(|t| serde_json::from_str::<Vec<[i32; 2]>>(t).ok())
            .unwrap_or_default()
            .into_iter()
            .map(|[x, z]| (x, z))
            .collect();
        self.biome_edits = props
            .get(super::biome_edits::KEY)
            .map_or_else(Default::default, |t| super::biome_edits::BiomeEdits::load(t));
    }
}

/// The wall's faces to draw this frame: four corners each (world position
/// and texture coordinates, in blocks of the 2-block repeat), nearest side
/// first.
#[derive(Clone, Debug, PartialEq)]
pub struct Wall {
    pub alpha: f32,
    /// `0xRRGGBB`, the status colour.
    pub color: u32,
    pub faces: Vec<[(DVec3, [f32; 2]); 4]>,
}

/// The texture's scroll at `millis` (`(millis % 3000) / 3000`, along both
/// texture axes).
pub fn scroll(millis: u64) -> f32 {
    (millis % 3000) as f32 / 3000.0
}

/// What a LAN guest is sent of its level's border (tag 18).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sync {
    pub center: [f64; 2],
    pub old_size: f64,
    pub new_size: f64,
    pub lerp_time: i64,
    pub absolute_max: i32,
    pub warning_blocks: i32,
    pub warning_time: i32,
    pub damage_per_block: f64,
    pub safe_zone: f64,
}

/// Bytes of an encoded [`Sync`].
pub const SYNC_BYTES: usize = 8 * 4 + 8 + 4 * 3 + 8 * 2;

impl Sync {
    pub fn encode(&self, out: &mut Vec<u8>) {
        for v in [self.center[0], self.center[1], self.old_size, self.new_size] {
            out.extend_from_slice(&v.to_le_bytes());
        }
        out.extend_from_slice(&self.lerp_time.to_le_bytes());
        for v in [self.absolute_max, self.warning_blocks, self.warning_time] {
            out.extend_from_slice(&v.to_le_bytes());
        }
        out.extend_from_slice(&self.damage_per_block.to_le_bytes());
        out.extend_from_slice(&self.safe_zone.to_le_bytes());
    }

    /// Reads [`Sync::encode`]; `None` for the wrong length or values no
    /// border can hold.
    pub fn decode(b: &[u8]) -> Option<Self> {
        if b.len() != SYNC_BYTES {
            return None;
        }
        let f = |i: usize| f64::from_le_bytes(b[i..i + 8].try_into().unwrap());
        let n = |i: usize| i32::from_le_bytes(b[i..i + 4].try_into().unwrap());
        let s = Sync {
            center: [f(0), f(8)],
            old_size: f(16),
            new_size: f(24),
            lerp_time: i64::from_le_bytes(b[32..40].try_into().unwrap()),
            absolute_max: n(40),
            warning_blocks: n(44),
            warning_time: n(48),
            damage_per_block: f(52),
            safe_zone: f(60),
        };
        let finite = [s.center[0], s.center[1], s.old_size, s.new_size, s.damage_per_block, s.safe_zone]
            .iter()
            .all(|v| v.is_finite());
        (finite
            && s.center[0].abs() <= MAX_CENTER
            && s.center[1].abs() <= MAX_CENTER
            && s.lerp_time >= 0
            && (0..=ABSOLUTE_MAX).contains(&s.absolute_max))
        .then_some(s)
    }
}

/// The force field's texture: VoxelCraft's own (not Java's
/// `forcefield.png`), white diagonal bands on a 16 × 16 tile that the wall
/// repeats every two blocks, so the scroll reads as moving lines.
pub fn pixel(layer: u16, x: usize, y: usize) -> [u8; 4] {
    if layer != FORCEFIELD {
        return [255, 0, 255, 255];
    }
    let d = (x + y) % 16;
    let a = match d {
        0 | 1 => 230,
        2 => 120,
        8 => 170,
        _ => 0,
    };
    // Dots between the bands, sparse, so the field shimmers.
    let dot = (x * 7 + y * 3) % 16 == 5 && d > 3 && d < 7;
    if dot { [255, 255, 255, 140] } else { [255, 255, 255, a] }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_border_is_javas() {
        let b = WorldBorder::default();
        assert_eq!(b.size(), 59_999_968.0);
        assert_eq!((b.min_x(0.0), b.max_x(0.0)), (-29_999_984.0, 29_999_984.0));
        assert_eq!((b.damage_per_block, b.safe_zone, b.warning_blocks, b.warning_time), (0.2, 5.0, 5, 300));
        assert_eq!(b.status(), Status::Stationary);
        // An old world (no key) and a damaged entry load it.
        assert_eq!(WorldBorder::load(""), b);
        assert_eq!(WorldBorder::load("{\"center_x\": 1e9}"), b);
    }

    #[test]
    fn a_moving_border_steps_each_tick_and_saves_where_it_is() {
        let mut b = WorldBorder::default();
        b.set_size(100.0);
        b.lerp_size(100.0, 50.0, 10);
        assert_eq!((b.size(), b.lerp_time(), b.status()), (100.0, 10, Status::Shrinking));
        assert_eq!(b.lerp_speed(), 5.0);
        b.tick();
        assert_eq!((b.size(), b.lerp_time()), (95.0, 9));
        assert_eq!(b.size_at(0.5), 97.5);
        for _ in 0..4 {
            b.tick();
        }
        let saved = b.save();
        let back = WorldBorder::load(&saved);
        assert_eq!((back.size(), back.lerp_time(), back.lerp_target()), (75.0, 5, 50.0));
        b.tick();
        assert_eq!(b.size(), 70.0);
        for _ in 0..4 {
            b.tick();
        }
        assert_eq!((b.size(), b.lerp_time(), b.status()), (50.0, 0, Status::Stationary));
    }

    #[test]
    fn bounds_distance_clamp_and_damage() {
        let mut b = WorldBorder::default();
        b.set_center(10.5, -4.0);
        b.set_size(20.0);
        assert_eq!((b.min_x(0.0), b.max_x(0.0), b.min_z(0.0), b.max_z(0.0)), (0.5, 20.5, -14.0, 6.0));
        assert!(b.contains_block(IVec3::new(1, 0, 5)) && !b.contains_block(IVec3::new(0, 0, 5)));
        assert!(!b.contains_block(IVec3::new(10, 0, 6)), "the far edge is outside");
        assert_eq!(b.distance(10.5, -4.0), 10.0);
        assert_eq!(b.distance(25.5, -4.0), -5.0);
        let c = b.clamp(DVec3::new(-100.0, 64.0, 100.0));
        assert_eq!((c.x, c.y), (0.5, 64.0));
        assert!((c.z - (6.0 - f64::from(1.0e-5_f32))).abs() < 1e-12);
        // Damage: none inside or within the safe zone, at least 1 beyond it.
        let at = |x: f64| (DVec3::new(x - 0.3, 64.0, -4.3), DVec3::new(x + 0.3, 65.8, -3.7));
        let (lo, hi) = at(10.0);
        assert_eq!(b.damage(10.0, -4.0, lo, hi), None);
        let (lo, hi) = at(24.0);
        assert_eq!(b.damage(24.0, -4.0, lo, hi), None, "3.5 out, inside the 5-block buffer");
        let (lo, hi) = at(26.0);
        assert_eq!(b.damage(26.0, -4.0, lo, hi), Some(1.0), "0.5 beyond the buffer: at least 1");
        let (lo, hi) = at(60.0);
        assert_eq!(b.damage(60.0, -4.0, lo, hi), Some(6.0), "34.5 beyond × 0.2");
        b.set_damage_per_block(0.0);
        assert_eq!(b.damage(60.0, -4.0, lo, hi), None);
    }

    #[test]
    fn collision_shapes_stop_at_whole_blocks_outside() {
        let mut b = WorldBorder::default();
        b.set_size(9.0);
        // Edges at ±4.5: the shape fills x < -5 and x > 5.
        let mut boxes = Vec::new();
        b.collision_boxes(DVec3::new(3.0, 0.0, -1.0), DVec3::new(6.0, 2.0, 1.0), |a, c| boxes.push((a, c)));
        assert_eq!(boxes.len(), 1);
        assert_eq!(boxes[0].0.x, 5.0);
        assert!(b.close_inside(4.0, 0.0, DVec3::new(3.7, 0.0, -0.3), DVec3::new(4.3, 1.8, 0.3)));
        assert!(!b.close_inside(0.0, 0.0, DVec3::new(-0.3, 0.0, -0.3), DVec3::new(0.3, 1.8, 0.3)));
        assert!(!b.close_inside(9.0, 0.0, DVec3::new(8.7, 0.0, -0.3), DVec3::new(9.3, 1.8, 0.3)), "outside");
    }

    #[test]
    fn the_warning_reddens_near_the_edge_and_ahead_of_a_shrink() {
        let mut b = WorldBorder::default();
        b.set_size(100.0);
        assert_eq!(b.warning(0.0, 0.0), 0.0);
        assert_eq!(b.warning(47.5, 0.0), 0.5, "2.5 of 5 warning blocks");
        // Shrinking 1 block a tick with 300 ticks of warning time: the
        // warning reaches as far as the border still moves (100 blocks).
        b.lerp_size(100.0, 0.0, 100);
        assert_eq!(b.warning(0.0, 0.0), 0.5);
        assert_eq!(b.warning(25.0, 0.0), 0.75);
    }

    #[test]
    fn the_wall_shows_its_near_sides_with_javas_fade() {
        let mut b = WorldBorder::default();
        b.set_size(64.0);
        assert!(b.wall(DVec3::ZERO, 16.0, 512.0, 0.0).is_none(), "16 blocks from every side");
        let w = b.wall(DVec3::new(28.0, 70.0, 0.0), 16.0, 512.0, 0.0).unwrap();
        assert!((w.alpha - (0.75f64).powi(4) as f32).abs() < 1e-6);
        assert_eq!(w.faces.len(), 1, "only the east side is within 16 blocks");
        assert!(w.faces[0].iter().all(|(p, _)| (p.x - 31.99).abs() < 1e-9));
        assert_eq!(w.color, Status::Stationary.color());
        // Far outside: nothing.
        assert!(b.wall(DVec3::new(100.0, 70.0, 0.0), 16.0, 512.0, 0.0).is_none());
        assert_eq!(scroll(4500), 0.5);
    }

    #[test]
    fn guests_get_the_border_their_host_has() {
        let mut host = WorldBorder::default();
        host.set_center(100.0, -20.0);
        host.set_size(400.0);
        host.lerp_size(400.0, 200.0, 600);
        host.tick();
        let mut bytes = Vec::new();
        host.sync().encode(&mut bytes);
        assert_eq!(bytes.len(), SYNC_BYTES);
        let mut guest = WorldBorder::default();
        guest.apply(&Sync::decode(&bytes).unwrap());
        assert_eq!((guest.center(), guest.lerp_time(), guest.lerp_target()), ((100.0, -20.0), 599, 200.0));
        assert!((guest.size() - host.size()).abs() < 1e-9);
        assert_eq!(Sync::decode(&bytes[1..]), None);
        let mut bad = bytes.clone();
        bad[..8].copy_from_slice(&f64::NAN.to_le_bytes());
        assert_eq!(Sync::decode(&bad), None);
    }
}
