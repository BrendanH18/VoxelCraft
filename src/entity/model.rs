//! Minecraft-style box models, animated and placed relative to the camera
//! for the entity render pass: plain boxes as instances the GPU expands
//! into faces, everything else as triangles (see [`EntityMesh`]).
//!
//! Models are authored in 1/16-block "pixels" with the origin at the feet,
//! +Y up and +Z forward. Each part has a pivot (in model space) that it
//! rotates around; its cuboids are given relative to that pivot.

#[path = "trader_model.rs"]
mod trader_model;

use std::f32::consts::{FRAC_PI_2, PI, TAU};

use glam::{DVec3, Mat3, Quat, Vec3};

use super::mob::{Ai, FUSE_TIME, Mob, MobKind};
use super::motion;
use super::nether::Weapon;
use super::{Arrow, Puff, XpOrb};
use crate::simulation::experience;
use bytemuck::{Pod, Zeroable};

mod flame;
pub(crate) use flame::flame;
mod labels;
mod nether;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable, Debug, PartialEq)]
pub struct EntityVertex {
    /// Camera-relative position.
    pub pos: [f32; 3],
    /// Model-space texel coordinates on the face (drives the pixel noise).
    pub uv: [f32; 2],
    /// rgb, a: strength of the per-texel noise.
    pub color: [u8; 4],
    /// x: sky light, y: face shade, z: hurt tint, w: emissive (flames).
    pub light: [u8; 4],
    /// x: block light (torches); the rest is padding.
    pub torch: [u8; 4],
}

/// One plain, opaque box for the GPU to expand into its six faces (`vs_box`
/// in `entity.wgsl`), a twelfth of the bytes of its 36 vertices. Rebuilt
/// every frame like the vertices were; [`BoxInstance::vertex`] is the
/// expansion the shader performs.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable, Debug, PartialEq)]
pub struct BoxInstance {
    /// Rows of the affine map from box space to camera-relative blocks
    /// (xyz: linear part, w: translation).
    pub rows: [[f32; 4]; 3],
    /// Low corner in box space; w: the face-noise offset along a face's first axis.
    pub min: [f32; 4],
    /// High corner in box space; w: the face-noise offset along its second axis.
    pub max: [f32; 4],
    /// rgb, a: strength of the per-texel noise.
    pub color: [u8; 4],
    /// x: sky light, y: block light, z: hurt tint, w: emissive.
    pub light: [u8; 4],
    /// Directional shade of the -X, +X, -Y, +Y, -Z and +Z faces, then the
    /// box's [`Pattern`] number (0: none) and a spare byte.
    pub shade: [u8; 8],
}

/// Vertices the GPU draws per [`BoxInstance`]: six faces of two triangles.
pub const BOX_VERTICES: u32 = 36;

impl BoxInstance {
    /// Vertex `index` (0..36) as `vs_box` computes it: faces in -X, +X, -Y,
    /// +Y, -Z, +Z order, each wound counter-clockwise seen from outside.
    pub fn vertex(&self, index: u32) -> EntityVertex {
        let (face, corner) = ((index / 6) as usize, (index % 6) as usize);
        let (axis, side) = (face / 2, face % 2 == 1);
        let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
        let (a, b) = corner_order(side)[corner];
        let (min, max) = (Vec3::from_slice(&self.min), Vec3::from_slice(&self.max));
        let mut p = Vec3::ZERO;
        p[axis] = if side { max[axis] } else { min[axis] };
        p[u] = min[u] + (max[u] - min[u]) * a;
        p[v] = min[v] + (max[v] - min[v]) * b;
        let row = |r: [f32; 4]| Vec3::new(r[0], r[1], r[2]).dot(p) + r[3];
        EntityVertex {
            pos: self.rows.map(row),
            uv: [p[u] + (self.min[3] + axis as f32 * 31.0 + side as u8 as f32 * 17.0), p[v] + self.max[3]],
            color: self.color,
            light: [self.light[0], self.shade[face], self.light[2], self.light[3]],
            torch: pattern_torch(self.light[1], self.shade[6]),
        }
    }
}

/// A vertex's `torch` bytes for block light `torch` and pattern number
/// `pattern`: material 6 and the pattern's layer, or plain material 0.
fn pattern_torch(torch: u8, pattern: u8) -> [u8; 4] {
    if pattern == 0 {
        return [torch, 0, 0, 0];
    }
    let [lo, hi] = pattern_layer(pattern).to_le_bytes();
    [torch, PATTERN_MATERIAL, lo, hi]
}

/// Face corners along a face's two in-plane axes, counter-clockwise seen
/// from outside (u x v = +axis), for the +axis (`side`) and -axis faces.
const fn corner_order(side: bool) -> [(f32, f32); 6] {
    if side {
        [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 0.0), (1.0, 1.0), (0.0, 1.0)]
    } else {
        [(0.0, 0.0), (1.0, 1.0), (1.0, 0.0), (0.0, 0.0), (0.0, 1.0), (1.0, 1.0)]
    }
}

/// Entity geometry for one view, relative to its camera. Plain opaque boxes,
/// which are nearly all of it, go to the GPU as [`BoxInstance`]s. Textured
/// and flat geometry (skins, armor, held items, name tags, sign text) is a
/// list of triangles, which the mesh dereferences to. Blended geometry
/// (slime shells, ground shadows) is a second list, drawn last, so the
/// renderer uploads the two lists as they are, with no sorting pass. The
/// boxes draw first; nothing translucent is among them.
#[derive(Default)]
pub struct EntityMesh {
    verts: Vec<EntityVertex>,
    /// v0.18 Track 6: triangles drawn blended after everything else.
    translucent: Vec<EntityVertex>,
    boxes: Vec<BoxInstance>,
    /// v1.2 Track 10: textured boxes (Java's UV nets into the mob atlas),
    /// drawn by their own instanced pipeline, without culling as Java's
    /// `entityCutoutNoCull` draws them.
    skinned: Vec<skins::SkinnedBox>,
    /// Expand every box into `verts` on the CPU where it is emitted.
    flat: bool,
    /// v0.15 Track D: copies of the geometry of entities under Glowing,
    /// which the renderer draws into its outline mask.
    glow_verts: Vec<EntityVertex>,
    glow_boxes: Vec<BoxInstance>,
    glow_skinned: Vec<skins::SkinnedBox>,
    /// v1.0 gap track 6c: items held by players seen from outside and by
    /// mobs, drawn by the renderer's item model pass.
    held: Vec<HeldItemModel>,
    /// v1.6 Track 5: the outline colour (`Entity.getTeamColor`) of the
    /// entities on a coloured team, by UUID; kept across frames.
    outline_colors: Vec<(super::holder::Uuid, [u8; 3])>,
}

/// v1.6 Track 5: the outline of an entity on no team, or on one without a
/// colour (`getTeamColor`'s 0xFFFFFF).
pub const WHITE_OUTLINE: [u8; 3] = [255; 3];

/// v1.0 gap track 6c: an item in a third-person or mob hand. The renderer
/// draws it as dropped and framed items are drawn (`render::block_model`),
/// with the enchantment glint and translucent blocks blended.
#[derive(Clone, Copy, Debug)]
pub struct HeldItemModel {
    pub stack: crate::inventory::Stack,
    /// The item's model space (a block is 0..1) to camera-relative blocks,
    /// its third-person display transform included.
    pub transform: glam::Mat4,
    pub sky_light: f32,
    pub block_light: f32,
    /// The block model to draw instead of the stack's (a statue's pose).
    pub block: Option<crate::world::block::Block>,
    /// The sprite to draw instead of the stack's (a compass or clock frame).
    pub icon: Option<u16>,
    /// A dyed stack's sprite tint.
    pub tint: Option<[u8; 3]>,
    /// v1.8 Track 3: where and by whom the stack is held, which a
    /// resource pack's item definition reads.
    pub view: crate::resource_pack::models::View,
}

/// v1.8 Track 3: the view of a block drawn as a block (an enderman's, a
/// minecart's): no item definition is asked.
pub const BLOCK_VIEW: crate::resource_pack::models::View = crate::resource_pack::models::View::new(
    crate::resource_pack::models::DisplayContext::None,
    crate::resource_pack::models::Holder::None,
);

/// Where an entity's geometry starts in an [`EntityMesh`], and (v1.6
/// Track 5) the colour its outline takes.
#[derive(Clone, Copy, Debug)]
pub struct GlowMark {
    verts: usize,
    translucent: usize,
    boxes: usize,
    skinned: usize,
    rgb: [u8; 3],
}

impl GlowMark {
    /// The same mark with the outline in `rgb`.
    pub fn in_color(self, rgb: [u8; 3]) -> Self {
        Self { rgb, ..self }
    }
}

impl EntityMesh {
    /// A mesh whose boxes are expanded to triangles on the CPU, in emission
    /// order: the reference the instanced path is checked against, and the
    /// form tests read vertices from.
    pub fn flat() -> Self {
        Self { flat: true, ..Self::default() }
    }

    pub fn clear(&mut self) {
        self.verts.clear();
        self.translucent.clear();
        self.boxes.clear();
        self.skinned.clear();
        self.glow_verts.clear();
        self.glow_boxes.clear();
        self.glow_skinned.clear();
        self.held.clear();
    }

    /// v1.0 gap track 6c: adds a held item.
    pub fn push_held(&mut self, item: HeldItemModel) {
        self.held.push(item);
    }

    /// The held items, in emission order.
    pub fn held_items(&self) -> &[HeldItemModel] {
        &self.held
    }

    /// Marks where the next entity's geometry starts.
    pub fn glow_start(&self) -> GlowMark {
        GlowMark {
            verts: self.verts.len(),
            translucent: self.translucent.len(),
            boxes: self.boxes.len(),
            skinned: self.skinned.len(),
            rgb: WHITE_OUTLINE,
        }
    }

    /// v1.6 Track 5: sets the outline colours of the entities on coloured
    /// teams, by UUID.
    pub fn set_outline_colors(&mut self, colors: Vec<(super::holder::Uuid, [u8; 3])>) {
        self.outline_colors = colors;
    }

    /// The outline colour of the entity with this UUID.
    pub fn outline_of(&self, uuid: super::holder::Uuid) -> [u8; 3] {
        if !uuid.is_some() {
            return WHITE_OUTLINE;
        }
        self.outline_colors.iter().find(|(u, _)| *u == uuid).map_or(WHITE_OUTLINE, |c| c.1)
    }

    /// The outline geometry's lengths, before an entity's is added.
    fn glow_lengths(&self) -> (usize, usize, usize) {
        (self.glow_verts.len(), self.glow_boxes.len(), self.glow_skinned.len())
    }

    /// v1.6 Track 5: the outline geometry added since `from` takes `rgb`,
    /// which the mask keeps for the outline (`OutlineBufferSource`'s team
    /// colour).
    fn tint_glow(&mut self, from: (usize, usize, usize), rgb: [u8; 3]) {
        for v in &mut self.glow_verts[from.0..] {
            v.color[..3].copy_from_slice(&rgb);
        }
        for b in &mut self.glow_boxes[from.1..] {
            b.color[..3].copy_from_slice(&rgb);
        }
        for b in &mut self.glow_skinned[from.2..] {
            b.color[..3].copy_from_slice(&rgb);
        }
    }

    /// v0.15 Track D: when `glowing`, copies everything emitted since `mark`
    /// into the outline geometry (`LivingEntity.isCurrentlyGlowing`).
    pub fn glow_end(&mut self, mark: GlowMark, glowing: bool) {
        if glowing {
            let from = self.glow_lengths();
            self.glow_verts.extend_from_slice(&self.verts[mark.verts.min(self.verts.len())..]);
            self.glow_verts.extend_from_slice(&self.translucent[mark.translucent.min(self.translucent.len())..]);
            self.glow_boxes.extend_from_slice(&self.boxes[mark.boxes.min(self.boxes.len())..]);
            self.glow_skinned.extend_from_slice(&self.skinned[mark.skinned.min(self.skinned.len())..]);
            self.tint_glow(from, mark.rgb);
        }
    }

    /// v1.1 Track 3: moves everything emitted since `mark` into the outline
    /// geometry alone: an invisible glowing entity's hidden body, which
    /// Java draws only into the outline buffer
    /// (`LivingEntityRenderer.getRenderType`'s `outline` render type when
    /// the body isn't visible but the entity glows).
    pub fn glow_only(&mut self, mark: GlowMark) {
        let from = self.glow_lengths();
        self.glow_verts.extend(self.verts.drain(mark.verts.min(self.verts.len())..));
        self.glow_verts.extend(self.translucent.drain(mark.translucent.min(self.translucent.len())..));
        self.glow_boxes.extend(self.boxes.drain(mark.boxes.min(self.boxes.len())..));
        self.glow_skinned.extend(self.skinned.drain(mark.skinned.min(self.skinned.len())..));
        self.tint_glow(from, mark.rgb);
    }

    /// The outline geometry: glowing entities' boxes and triangles.
    pub fn glow_boxes(&self) -> &[BoxInstance] {
        &self.glow_boxes
    }

    pub fn glow_verts(&self) -> &[EntityVertex] {
        &self.glow_verts
    }

    /// v1.2 Track 10: the glowing entities' textured boxes.
    pub fn glow_skinned(&self) -> &[skins::SkinnedBox] {
        &self.glow_skinned
    }

    /// v1.2 Track 10: the textured boxes the GPU expands.
    pub fn skinned(&self) -> &[skins::SkinnedBox] {
        &self.skinned
    }

    /// The boxes the GPU expands.
    pub fn boxes(&self) -> &[BoxInstance] {
        &self.boxes
    }

    /// The blended triangles, drawn after the opaque ones. A flat mesh
    /// keeps them with the rest, in emission order.
    pub fn translucent(&self) -> &[EntityVertex] {
        &self.translucent
    }

    /// Where blended triangles go: their own list, or the one list of a
    /// flat mesh.
    pub fn translucent_mut(&mut self) -> &mut Vec<EntityVertex> {
        if self.flat { &mut self.verts } else { &mut self.translucent }
    }

    /// Every vertex the mesh draws, in draw order: each box expanded as the
    /// GPU expands it, then the opaque triangles, then the blended ones.
    pub fn expanded(&self) -> Vec<EntityVertex> {
        let boxes = self.boxes.iter().flat_map(|b| (0..BOX_VERTICES).map(|i| b.vertex(i)));
        let skinned = self.skinned.iter().flat_map(|b| b.expand());
        boxes.chain(skinned).chain(self.verts.iter().copied()).chain(self.translucent.iter().copied()).collect()
    }
}

impl std::ops::Deref for EntityMesh {
    type Target = Vec<EntityVertex>;
    fn deref(&self) -> &Vec<EntityVertex> {
        &self.verts
    }
}

impl std::ops::DerefMut for EntityMesh {
    fn deref_mut(&mut self) -> &mut Vec<EntityVertex> {
        &mut self.verts
    }
}

pub(super) type Rgb = [u8; 3];

/// v0.18 Track 6: first texture layer of the mob material patterns (the
/// track's reservation 1280–1289, one layer per [`Pattern`]).
pub const PATTERN_TEX: u16 = 1280;
/// v1.9 Track 4: the frostbite's frost pattern ([`Pattern::Frost`]), the
/// first of the track's layers 5617–5632.
pub const FROST_TEX: u16 = 5617;
pub const FROST_TEX_END: u16 = FROST_TEX + 1;

/// The texture layer of pattern number `pattern` (a [`Pattern`]'s `u8`).
const fn pattern_layer(pattern: u8) -> u16 {
    if pattern == Pattern::Frost as u8 { FROST_TEX } else { PATTERN_TEX + pattern as u16 - 1 }
}

/// An original surface pattern a box can carry instead of plain per-texel
/// noise: a tileable grey modulation of its colour (`render::mob_textures`),
/// one texel per model pixel, fading to the plain colour with distance.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Pattern {
    Wool = 1,
    Fur,
    Hide,
    Feather,
    Mottle,
    Bone,
    Speckle,
    Bristle,
    Cloth,
    Rot,
    /// v1.9 Track 4: rime and hairline ice cracks (the frostbite's).
    Frost,
}

impl Pattern {
    pub const ALL: [Pattern; 11] = [
        Pattern::Wool,
        Pattern::Fur,
        Pattern::Hide,
        Pattern::Feather,
        Pattern::Mottle,
        Pattern::Bone,
        Pattern::Speckle,
        Pattern::Bristle,
        Pattern::Cloth,
        Pattern::Rot,
        Pattern::Frost,
    ];

    /// Its texture layer.
    pub const fn layer(self) -> u16 {
        pattern_layer(self as u8)
    }

    pub fn from_layer(layer: u16) -> Option<Pattern> {
        Self::ALL.into_iter().find(|p| p.layer() == layer)
    }
}

/// The entity shader's material number for a patterned box.
pub const PATTERN_MATERIAL: u8 = 6;

/// v0.18 Track 6: the pattern a mob's plain surface boxes take when its
/// model doesn't choose one box by box (the boxes with surface noise, so
/// eyes, mouths and other flat details stay crisp). The mobs whose models
/// set patterns themselves get none here.
pub fn default_pattern(kind: MobKind) -> Option<Pattern> {
    use MobKind::*;
    use Pattern::*;
    Some(match kind {
        Pig | Cow | Sheep | Chicken | Zombie | Husk | Drowned | Frostbite | Skeleton | Stray | Bogged
        | WitherSkeleton | Creeper | Spider | CaveSpider | Enderman | Wolf | Villager | ZombieVillager => return None,
        // Woven clothes and robes.
        Witch | Pillager | Vindicator | Evoker | Illusioner | WanderingTrader => Cloth,
        // Fur and hair.
        Horse | Donkey | Mule | Camel | Cat | Ocelot | Fox | Rabbit | Panda | PolarBear | Bee | Bat | Sniffer
        | Mooshroom | Creaking => Fur,
        Llama | TraderLlama | Goat | SnowGolem => Wool,
        Hoglin => Bristle,
        // Smooth skin.
        Piglin | PiglinBrute | Strider | Squid | GlowSquid | Dolphin | Axolotl | Frog | Tadpole | Slime | Ghast
        | HappyGhast | Phantom | Ravager | Allay => Hide,
        // Rot and bone.
        ZombifiedPiglin | Zoglin | ZombieHorse | CamelHusk | ZombieNautilus => Rot,
        SkeletonHorse | Parched | IronGolem | Wither => Bone,
        // Scales and plates.
        Cod | Salmon | TropicalFish | Pufferfish | Parrot | Silverfish => Feather,
        Turtle | Guardian | ElderGuardian | Armadillo | Shulker | Blaze | SulfurCube | Nautilus => Mottle,
        // Glints and sculk.
        MagmaCube | Endermite | Vex | Breeze | Warden | CopperGolem => Speckle,
    })
}

#[derive(Clone, Copy)]
pub(super) struct Cuboid {
    min: [f32; 3],
    max: [f32; 3],
    color: Rgb,
    /// Per-texel brightness noise, 0..255 (255 = ±50%).
    noise: u8,
    /// Drawn alpha-blended after the opaque pass (entity material 4).
    translucent: bool,
    /// v0.18 Track 6: a [`Pattern`] number, or 0 for per-texel noise.
    pattern: u8,
    /// v1.2 Track 10: Java's texture net (`texOffs`, the `addBox` size and
    /// `mirror`), for a part with a [`skins::Skin`]; a box without one, or
    /// in a part without a skin, draws in its colour as before.
    tex: Option<skins::TexBox>,
}

pub(super) const fn cube(min: [f32; 3], max: [f32; 3], color: Rgb, noise: u8) -> Cuboid {
    Cuboid { min, max, color, noise, translucent: false, pattern: 0, tex: None }
}

impl Cuboid {
    /// The same box with a material pattern in place of its noise.
    pub(super) const fn with(self, p: Pattern) -> Cuboid {
        Cuboid { pattern: p as u8, ..self }
    }
}

/// A box Java draws through the translucent entity layer, like the slime shell.
/// Distance from a sleeping villager's pillow-block centre back to its feet.
const SLEEP_FEET_BACK: f32 = 1.52;
pub(super) const fn glass(min: [f32; 3], max: [f32; 3], color: Rgb, noise: u8) -> Cuboid {
    Cuboid { min, max, color, noise, translucent: true, pattern: 0, tex: None }
}

const MAGMA_BODY: &[Cuboid] = &[cube([-4.08, 0.0, -4.08], [4.08, 8.16, 4.08], [50, 28, 25], 80)];
static MAGMA_GLOW: &[Cuboid] = &[
    cube([-4.1, 1.8, -4.1], [4.1, 2.1, 4.1], [245, 99, 16], 0),
    cube([-4.1, 3.8, -4.1], [4.1, 4.1, 4.1], [245, 99, 16], 0),
    cube([-4.1, 5.8, -4.1], [4.1, 6.1, 4.1], [245, 99, 16], 0),
    cube([-2.6, 4.5, 4.1], [-1.1, 6.0, 4.15], [255, 205, 55], 0),
    cube([1.1, 4.5, 4.1], [2.6, 6.0, 4.15], [255, 205, 55], 0),
    // v0.18 Track 6: dark pupils in the burning eyes.
    cube([-2.0, 4.8, 4.15], [-1.5, 5.6, 4.2], [80, 20, 6], 0),
    cube([1.5, 4.8, 4.15], [2.0, 5.6, 4.2], [80, 20, 6], 0),
];
// v0.18 Track 6: grey tear streaks under the eyes (the hide takes the
// default pattern).
const GHAST_BODY: &[Cuboid] = &[
    cube([-18.0, 24.0, -18.0], [18.0, 64.0, 18.0], [236, 236, 236], 16),
    cube([-7.0, 42.0, 18.0], [-2.0, 48.0, 18.5], [176, 32, 32], 0),
    cube([2.0, 42.0, 18.0], [7.0, 48.0, 18.5], [176, 32, 32], 0),
    cube([-3.5, 34.0, 18.0], [3.5, 38.0, 18.4], [120, 36, 40], 0),
    cube([-6.0, 36.0, 18.0], [-5.0, 42.0, 18.2], [170, 170, 176], 0),
    cube([5.0, 37.0, 18.0], [6.0, 42.0, 18.2], [170, 170, 176], 0),
    // v0.18 Track 6 round 4: heavy grey brows and pale rims round the eyes.
    cube([-7.5, 48.5, 18.0], [-1.5, 49.5, 18.3], [196, 196, 202], 0),
    cube([1.5, 48.5, 18.0], [7.5, 49.5, 18.3], [196, 196, 202], 0),
    cube([-7.5, 41.5, 18.0], [-1.5, 42.0, 18.55], [214, 120, 120], 0),
    cube([1.5, 41.5, 18.0], [7.5, 42.0, 18.55], [214, 120, 120], 0),
];
const GHAST_TENTACLE: &[Cuboid] = &[
    cube([-2.0, -24.0, -2.0], [2.0, 0.0, 2.0], [214, 214, 214], 12),
    cube([-2.05, -24.0, -2.05], [2.05, -21.0, 2.05], [186, 186, 192], 0),
];
// Java's slime: an opaque 6-unit core with the face, inside a translucent
// 8-unit shell (`SlimeOuterLayer`).
const SLIME_BODY: &[Cuboid] = &[
    cube([-3.06, 1.02, -3.06], [3.06, 7.14, 3.06], [76, 134, 56], 55),
    cube([-2.0, 4.0, 3.0], [-0.6, 5.4, 3.1], [20, 44, 16], 0),
    cube([0.6, 4.0, 3.0], [2.0, 5.4, 3.1], [20, 44, 16], 0),
    cube([-0.4, 2.2, 3.0], [0.4, 3.0, 3.1], [20, 44, 16], 0),
    // v0.18 Track 6: eye glints in the core.
    cube([-1.3, 4.9, 3.1], [-0.9, 5.3, 3.15], [180, 220, 160], 0),
    cube([1.3, 4.9, 3.1], [1.7, 5.3, 3.15], [180, 220, 160], 0),
    glass([-4.08, 0.0, -4.08], [4.08, 8.16, 4.08], [105, 180, 78], 55),
];

// ---------------------------------------------------------------- pig

const PIG_SKIN: Rgb = [238, 160, 158];
const PIG_LEG: Rgb = [222, 142, 142];
const PIG_SNOUT: Rgb = [226, 128, 138];
const DARK: Rgb = [60, 30, 36];
const WHITE: Rgb = [235, 235, 235];

const PIG_HOOF: Rgb = [128, 78, 80];
const PIG_BODY: &[Cuboid] = &[cube([-5.0, 6.0, -8.0], [5.0, 14.0, 8.0], PIG_SKIN, 22).with(Pattern::Hide)];
// v0.18 Track 6: hide texture, darker cloven feet and a mouth under the snout.
const PIG_LEG_BOX: &[Cuboid] = &[
    cube([-2.0, -5.0, -2.0], [2.0, 0.0, 2.0], PIG_LEG, 22).with(Pattern::Hide),
    cube([-2.0, -6.0, -2.0], [2.0, -5.0, 2.0], PIG_HOOF, 12),
    cube([-0.25, -6.0, 2.0], [0.25, -5.0, 2.05], DARK, 0),
];
// R11b: `ColdPigModel`: a coat over the body (the body box grown 0.5).
const COLD_PIG_COAT: &[Cuboid] = &[cube([-5.5, 5.5, -8.5], [5.5, 14.5, 8.5], PIG_SKIN, 30).with(Pattern::Fur)];
const PIG_HEAD: &[Cuboid] = &[
    cube([-4.0, -4.0, 0.0], [4.0, 4.0, 8.0], PIG_SKIN, 22).with(Pattern::Hide),
    cube([-2.0, -3.0, 8.0], [2.0, 0.0, 9.0], PIG_SNOUT, 14).with(Pattern::Hide),
    cube([-1.5, -2.0, 9.0], [-0.5, -1.0, 9.1], DARK, 0),
    cube([0.5, -2.0, 9.0], [1.5, -1.0, 9.1], DARK, 0),
    cube([-4.0, 0.0, 8.0], [-3.0, 1.0, 8.1], DARK, 0),
    cube([-3.0, 0.0, 8.0], [-2.0, 1.0, 8.1], WHITE, 0),
    cube([3.0, 0.0, 8.0], [4.0, 1.0, 8.1], DARK, 0),
    cube([2.0, 0.0, 8.0], [3.0, 1.0, 8.1], WHITE, 0),
    // Mouth and a little blush under the eyes.
    cube([-1.5, -3.8, 8.0], [1.5, -3.4, 8.05], [150, 82, 92], 0),
    cube([-4.0, -1.5, 8.0], [-3.0, -0.5, 8.05], [242, 136, 146], 0),
    cube([3.0, -1.5, 8.0], [4.0, -0.5, 8.05], [242, 136, 146], 0),
];

// ---------------------------------------------------------------- zombie

const ZOMBIE_SKIN: Rgb = [92, 146, 74];
const ZOMBIE_SHIRT: Rgb = [0, 158, 160];
const ZOMBIE_PANTS: Rgb = [62, 56, 150];
const ZOMBIE_SHOES: Rgb = [72, 72, 82];
const ZOMBIE_EYES: Rgb = [24, 40, 24];

// v0.18 Track 6: rotting skin, woven clothes with a torn shirt, sunken
// eyes with a pale glint, a nose and a ragged mouth.
const ZOMBIE_BODY: &[Cuboid] = &[
    cube([-4.0, 12.0, -2.0], [4.0, 24.0, 2.0], ZOMBIE_SHIRT, 40).with(Pattern::Cloth),
    cube([1.0, 13.0, 2.0], [3.0, 16.0, 2.05], ZOMBIE_SKIN, 36).with(Pattern::Rot),
    cube([-3.0, 18.0, 2.0], [-2.0, 19.0, 2.05], ZOMBIE_SKIN, 36),
    cube([-4.0, 12.0, 2.0], [4.0, 13.0, 2.05], [36, 52, 110], 0),
];
const ZOMBIE_LEG: &[Cuboid] = &[
    cube([-2.0, -10.0, -2.0], [2.0, 0.0, 2.0], ZOMBIE_PANTS, 40).with(Pattern::Cloth),
    cube([-2.0, -12.0, -2.0], [2.0, -10.0, 2.0], ZOMBIE_SHOES, 30),
];
const ZOMBIE_ARM: &[Cuboid] = &[
    cube([-2.0, -4.0, -2.0], [2.0, 2.0, 2.0], ZOMBIE_SHIRT, 40).with(Pattern::Cloth),
    cube([-2.0, -10.0, -2.0], [2.0, -4.0, 2.0], ZOMBIE_SKIN, 36).with(Pattern::Rot),
];
const ZOMBIE_HEAD: &[Cuboid] = &[
    cube([-4.0, 0.0, -4.0], [4.0, 8.0, 4.0], ZOMBIE_SKIN, 36).with(Pattern::Rot),
    cube([-3.0, 3.0, 4.0], [-1.0, 4.0, 4.1], ZOMBIE_EYES, 0),
    cube([1.0, 3.0, 4.0], [3.0, 4.0, 4.1], ZOMBIE_EYES, 0),
    cube([-2.0, 3.0, 4.1], [-1.0, 4.0, 4.15], [150, 170, 120], 0),
    cube([1.0, 3.0, 4.1], [2.0, 4.0, 4.15], [150, 170, 120], 0),
    cube([-0.5, 2.0, 4.0], [0.5, 3.0, 4.05], [66, 104, 54], 0),
    cube([-2.0, 1.0, 4.0], [2.0, 1.6, 4.05], ZOMBIE_EYES, 10),
    cube([-1.0, 0.6, 4.0], [0.0, 1.0, 4.05], ZOMBIE_EYES, 0),
];

/// Zombie-shaped boxes in another palette.
macro_rules! zombie_boxes {
    ($body:ident, $leg:ident, $arm:ident, $head:ident, $skin:expr, $shirt:expr, $pants:expr) => {
        const $body: &[Cuboid] = &[
            cube([-4.0, 12.0, -2.0], [4.0, 24.0, 2.0], $shirt, 40).with(Pattern::Cloth),
            cube([1.0, 13.0, 2.0], [3.0, 16.0, 2.05], $skin, 36).with(Pattern::Rot),
        ];
        const $leg: &[Cuboid] = &[
            cube([-2.0, -10.0, -2.0], [2.0, 0.0, 2.0], $pants, 40).with(Pattern::Cloth),
            cube([-2.0, -12.0, -2.0], [2.0, -10.0, 2.0], ZOMBIE_SHOES, 30),
        ];
        const $arm: &[Cuboid] = &[
            cube([-2.0, -4.0, -2.0], [2.0, 2.0, 2.0], $shirt, 40).with(Pattern::Cloth),
            cube([-2.0, -10.0, -2.0], [2.0, -4.0, 2.0], $skin, 36).with(Pattern::Rot),
        ];
        const $head: &[Cuboid] = &[
            cube([-4.0, 0.0, -4.0], [4.0, 8.0, 4.0], $skin, 36).with(Pattern::Rot),
            cube([-3.0, 3.0, 4.0], [-1.0, 4.0, 4.1], ZOMBIE_EYES, 0),
            cube([1.0, 3.0, 4.0], [3.0, 4.0, 4.1], ZOMBIE_EYES, 0),
            cube([-2.0, 1.0, 4.0], [2.0, 1.6, 4.05], ZOMBIE_EYES, 10),
        ];
    };
}
zombie_boxes!(HUSK_BODY, HUSK_LEG, HUSK_ARM, HUSK_HEAD, [150, 128, 92], [118, 100, 70], [86, 72, 50]);
zombie_boxes!(DROWNED_BODY, DROWNED_LEG, DROWNED_ARM, DROWNED_HEAD, [104, 164, 152], [62, 118, 124], [48, 82, 120]);

// v1.9 Track 4: the frostbite (`FrostbiteModel`: the drowned's
// `createBodyLayerWithCustomLeftArmsAndLegs` boxes, and
// `FrostbiteOuterLayer` grown 0.25 over them on an adult). Original art:
// pale frost-bitten skin, a torn shirt rimed with ice, glinting pale eyes,
// and a cut-out crust of ice over the head, shoulders, chest and shins.
const FROSTBITE_SKIN: Rgb = [164, 190, 206];
const FROSTBITE_SHIRT: Rgb = [66, 90, 126];
const FROSTBITE_PANTS: Rgb = [52, 66, 96];
const FROSTBITE_EYES: Rgb = [214, 244, 255];
const FROSTBITE_ICE: Rgb = [206, 232, 246];
const FROSTBITE_BODY: &[Cuboid] = &[
    cube([-4.0, 12.0, -2.0], [4.0, 24.0, 2.0], FROSTBITE_SHIRT, 40).with(Pattern::Cloth),
    cube([1.0, 13.0, 2.0], [3.0, 16.0, 2.05], FROSTBITE_SKIN, 36).with(Pattern::Frost),
    cube([-3.0, 12.0, 2.0], [-1.0, 14.0, 2.05], FROSTBITE_SKIN, 36).with(Pattern::Frost),
];
const FROSTBITE_LEG: &[Cuboid] = &[
    cube([-2.0, -10.0, -2.0], [2.0, 0.0, 2.0], FROSTBITE_PANTS, 40).with(Pattern::Cloth),
    cube([-2.0, -12.0, -2.0], [2.0, -10.0, 2.0], FROSTBITE_SKIN, 30).with(Pattern::Frost),
];
const FROSTBITE_ARM: &[Cuboid] = &[
    cube([-2.0, -3.0, -2.0], [2.0, 2.0, 2.0], FROSTBITE_SHIRT, 40).with(Pattern::Cloth),
    cube([-2.0, -10.0, -2.0], [2.0, -3.0, 2.0], FROSTBITE_SKIN, 36).with(Pattern::Frost),
];
const FROSTBITE_HEAD: &[Cuboid] = &[
    cube([-4.0, 0.0, -4.0], [4.0, 8.0, 4.0], FROSTBITE_SKIN, 36).with(Pattern::Frost),
    cube([-3.0, 3.0, 4.0], [-1.0, 4.0, 4.1], FROSTBITE_EYES, 0),
    cube([1.0, 3.0, 4.0], [3.0, 4.0, 4.1], FROSTBITE_EYES, 0),
    cube([-2.0, 3.0, 4.1], [-1.0, 4.0, 4.15], [92, 150, 196], 0),
    cube([1.0, 3.0, 4.1], [2.0, 4.0, 4.15], [92, 150, 196], 0),
    cube([-2.0, 1.0, 4.0], [2.0, 1.6, 4.05], [40, 58, 84], 10),
];
// `FrostbiteOuterLayer`: the boxes grown 0.25, drawn where its cut-out
// texture has ice: a cap with a fringe of icicles, shoulders and a chest
// plate, and the shins.
const FROSTBITE_CRUST_HEAD: &[Cuboid] = &[
    cube([-4.25, 6.0, -4.25], [4.25, 8.25, 4.25], FROSTBITE_ICE, 30).with(Pattern::Frost),
    cube([-4.25, 5.0, -4.25], [-2.0, 6.0, 4.25], FROSTBITE_ICE, 30).with(Pattern::Frost),
    cube([1.0, 4.5, -4.25], [4.25, 6.0, 4.25], FROSTBITE_ICE, 30).with(Pattern::Frost),
    cube([-1.0, 5.0, 4.0], [0.0, 6.0, 4.25], FROSTBITE_ICE, 20),
];
const FROSTBITE_CRUST_BODY: &[Cuboid] = &[
    cube([-4.25, 19.0, -2.25], [4.25, 24.25, 2.25], FROSTBITE_ICE, 30).with(Pattern::Frost),
    cube([-4.25, 17.0, 1.0], [0.0, 19.0, 2.25], FROSTBITE_ICE, 30).with(Pattern::Frost),
];
const FROSTBITE_CRUST_ARM: &[Cuboid] = &[
    cube([-2.25, -1.0, -2.25], [2.25, 2.25, 2.25], FROSTBITE_ICE, 30).with(Pattern::Frost),
    cube([-2.25, -9.0, -2.25], [2.25, -7.0, 2.25], FROSTBITE_ICE, 30).with(Pattern::Frost),
];
const FROSTBITE_CRUST_LEG: &[Cuboid] =
    &[cube([-2.25, -8.0, -2.25], [2.25, -4.0, 2.25], FROSTBITE_ICE, 30).with(Pattern::Frost)];

// ---------------------------------------------------------------- witch

const WITCH_SKIN: Rgb = [142, 168, 118];
const WITCH_ROBE: Rgb = [84, 44, 118];
const WITCH_HAT: Rgb = [38, 28, 52];
const WITCH_NOSE: Rgb = [118, 96, 78];

// v0.18 Track 6: a sash, a hat band, a mouth (the robe and skin take the
// default patterns).
const WITCH_BODY: &[Cuboid] = &[
    cube([-4.0, 8.0, -3.0], [4.0, 19.0, 3.0], WITCH_ROBE, 36),
    cube([-4.5, 5.0, -3.5], [4.5, 10.0, 3.5], WITCH_ROBE, 36),
    cube([-4.02, 10.0, -3.02], [4.02, 11.0, 3.02], [58, 30, 82], 10),
    // Crossed arms.
    cube([-7.0, 11.0, 3.0], [7.0, 15.0, 6.0], WITCH_ROBE, 30),
    cube([-1.5, 11.0, 5.5], [1.5, 14.0, 6.5], WITCH_SKIN, 30),
];
const WITCH_LEG: &[Cuboid] = &[cube([-2.0, -8.0, -2.0], [2.0, 0.0, 2.0], WITCH_ROBE, 36)];
const WITCH_HEAD: &[Cuboid] = &[
    cube([-4.0, 0.0, -4.0], [4.0, 8.0, 4.0], WITCH_SKIN, 36),
    cube([-1.0, 1.5, 4.0], [1.0, 4.5, 6.0], WITCH_NOSE, 30),
    cube([0.2, 2.0, 5.5], [1.2, 3.0, 6.4], [90, 130, 80], 0),
    cube([-3.0, 4.5, 4.0], [-1.0, 6.0, 4.1], [30, 40, 24], 0),
    cube([1.0, 4.5, 4.0], [3.0, 6.0, 4.1], [30, 40, 24], 0),
    cube([-1.5, 0.6, 4.0], [1.5, 1.0, 4.05], [70, 86, 60], 0),
    // The pointed hat, with a band.
    cube([-5.0, 8.0, -5.0], [5.0, 9.0, 5.0], WITCH_HAT, 24),
    cube([-3.5, 9.0, -3.5], [3.5, 10.5, 3.5], WITCH_HAT, 24),
    cube([-3.55, 9.0, -3.55], [3.55, 9.6, 3.55], [96, 70, 40], 8),
    cube([-2.5, 10.5, -2.5], [2.5, 11.5, 2.5], WITCH_HAT, 24),
    cube([-1.5, 11.5, -1.5], [1.5, 12.0, 1.5], WITCH_HAT, 24),
];

// v0.18 Track 6: vines climbing the chest, side and one arm, and a heavy
// brow (the iron takes the default pattern's seams and cracks).
const VINE: Rgb = [70, 112, 46];
const IRON_BODY: &[Cuboid] = &[
    cube([-9.0, 0.0, -6.0], [9.0, 18.0, 6.0], [188, 188, 192], 18),
    cube([-4.0, 16.0, 6.0], [4.0, 20.0, 8.0], [160, 160, 164], 12),
    cube([4.0, 2.0, 6.0], [5.0, 15.0, 6.08], VINE, 0),
    cube([3.0, 9.0, 6.0], [6.0, 11.0, 6.1], VINE, 0),
    cube([5.0, 5.0, 6.0], [7.0, 6.0, 6.1], [90, 140, 58], 0),
    cube([-9.08, 3.0, -2.0], [-9.0, 14.0, -1.0], VINE, 0),
    cube([-9.1, 8.0, -3.0], [-9.0, 10.0, 0.0], [90, 140, 58], 0),
];
const IRON_LEG: &[Cuboid] = &[cube([-3.0, -12.0, -3.0], [3.0, 0.0, 3.0], [168, 168, 172], 16)];
const IRON_ARM: &[Cuboid] = &[
    cube([-3.0, -16.0, -3.0], [3.0, 2.0, 3.0], [176, 176, 180], 16),
    cube([-3.06, -4.0, -3.06], [3.06, -3.0, 3.06], VINE, 0),
];
const IRON_HEAD: &[Cuboid] = &[
    cube([-4.0, 0.0, -4.0], [4.0, 10.0, 4.0], [200, 200, 204], 14),
    cube([-4.0, 7.0, 4.0], [4.0, 8.0, 4.15], [150, 150, 156], 0),
    cube([-1.0, 2.0, 4.0], [1.0, 6.0, 8.0], [150, 150, 154], 10),
    cube([-2.0, 6.0, 4.0], [-0.5, 7.0, 4.2], [120, 36, 32], 0),
    cube([0.5, 6.0, 4.0], [2.0, 7.0, 4.2], [120, 36, 32], 0),
];
const IRON_CRACK: &[Cuboid] = &[cube([-7.0, 4.0, 6.05], [6.0, 5.0, 6.2], [70, 70, 74], 0)];
const SNOW_BALL: &[Cuboid] = &[cube([-5.0, -8.0, -5.0], [5.0, 2.0, 5.0], [244, 248, 252], 12)];
const SNOW_HEAD: &[Cuboid] = &[
    cube([-4.0, 0.0, -4.0], [4.0, 8.0, 4.0], [226, 140, 28], 20),
    cube([-1.0, 2.0, 4.0], [1.0, 5.0, 7.0], [90, 50, 16], 8),
    cube([-2.0, 5.0, 4.0], [-0.6, 6.2, 4.2], [40, 24, 12], 0),
    cube([0.6, 5.0, 4.0], [2.0, 6.2, 4.2], [40, 24, 12], 0),
    // v0.18 Track 6 round 4: a carved, gap-toothed mouth and the pumpkin's ribs.
    cube([-3.0, 1.0, 4.0], [3.0, 2.0, 4.1], [52, 28, 10], 0),
    cube([-1.5, 1.5, 4.1], [-0.5, 2.0, 4.15], [226, 140, 28], 0),
    cube([0.8, 1.0, 4.1], [1.8, 1.5, 4.15], [226, 140, 28], 0),
    cube([-2.9, 0.0, 4.0], [-2.6, 8.0, 4.03], [192, 112, 20], 0),
    cube([2.6, 0.0, 4.0], [2.9, 8.0, 4.03], [192, 112, 20], 0),
    cube([-4.03, 0.0, -0.2], [4.03, 8.0, 0.2], [192, 112, 20], 0),
];
/// v1.3 Track 4 (AUT-03): a sheared snow golem's bare snow head (`!hasPumpkin`).
const SNOW_HEAD_BARE: &[Cuboid] = &[
    cube([-4.0, 0.0, -4.0], [4.0, 8.0, 4.0], [244, 248, 252], 12),
    cube([-2.0, 4.5, 4.0], [-1.0, 5.5, 4.1], [32, 32, 36], 0),
    cube([1.0, 4.5, 4.0], [2.0, 5.5, 4.1], [32, 32, 36], 0),
    cube([-2.0, 2.0, 4.0], [2.0, 2.8, 4.1], [32, 32, 36], 0),
];
const SNOW_STICK: &[Cuboid] = &[cube([-0.5, -8.0, -0.5], [0.5, 2.0, 0.5], [120, 78, 42], 16)];
// ---------------------------------------------------------------- zombified piglin

const PIGLIN_SKIN: Rgb = [226, 150, 140];
const PIGLIN_ROT: Rgb = [116, 150, 80];
const PIGLIN_CLOTH: Rgb = [112, 78, 46];
const GOLD: Rgb = [250, 210, 60];

const PIGLIN_BODY: &[Cuboid] = &[
    cube([-4.0, 12.0, -2.0], [4.0, 24.0, 2.0], PIGLIN_SKIN, 36),
    // Rotted-through ribs and a loincloth.
    cube([-3.0, 16.0, 2.0], [1.0, 21.0, 2.1], PIGLIN_ROT, 40),
    cube([-4.1, 11.0, -2.1], [4.1, 14.0, 2.1], PIGLIN_CLOTH, 30),
];
const PIGLIN_LEG: &[Cuboid] = &[
    cube([-2.0, -12.0, -2.0], [2.0, 0.0, 2.0], PIGLIN_SKIN, 36),
    cube([-2.05, -3.0, -2.05], [2.05, 0.0, 2.05], PIGLIN_CLOTH, 30),
];
const PIGLIN_ARM: &[Cuboid] = &[cube([-2.0, -10.0, -2.0], [2.0, 2.0, 2.0], PIGLIN_ROT, 40)];
const PIGLIN_SWORD_ARM: &[Cuboid] = &[
    cube([-2.0, -10.0, -2.0], [2.0, 2.0, 2.0], PIGLIN_SKIN, 36),
    // A golden sword gripped in the fist, pointing forward.
    cube([-0.5, -10.0, 1.0], [0.5, -9.0, 3.0], [100, 70, 30], 10),
    cube([-1.5, -10.0, 3.0], [1.5, -9.0, 3.5], GOLD, 10),
    cube([-0.5, -10.0, 3.5], [0.5, -9.0, 11.0], GOLD, 10),
];
/// v1.0 gap Track 2b: the zombified piglin's golden spear (see
/// `nether::SPEAR_ARM`).
const PIGLIN_SPEAR_ARM: &[Cuboid] = &[
    cube([-2.0, -10.0, -2.0], [2.0, 2.0, 2.0], PIGLIN_SKIN, 36),
    cube([-0.5, -10.0, -7.0], [0.5, -9.0, 13.0], [137, 103, 39], 10),
    cube([-1.0, -10.5, 13.0], [1.0, -8.5, 15.0], GOLD, 10),
    cube([-0.5, -10.0, 15.0], [0.5, -9.0, 18.0], GOLD, 10),
];
const PIGLIN_HEAD: &[Cuboid] = &[
    cube([-5.0, 0.0, -4.0], [5.0, 8.0, 4.0], PIGLIN_SKIN, 36),
    cube([-2.0, 0.0, 4.0], [2.0, 3.0, 5.0], [236, 168, 160], 14),
    cube([-1.5, 1.0, 5.0], [-0.5, 2.0, 5.1], DARK, 0),
    cube([0.5, 1.0, 5.0], [1.5, 2.0, 5.1], DARK, 0),
    cube([-4.0, 4.0, 4.0], [-2.0, 5.0, 4.1], WHITE, 0),
    cube([2.0, 4.0, 4.0], [4.0, 5.0, 4.1], DARK, 0),
    // Floppy ears, one half rotted.
    cube([-6.0, 2.0, -1.0], [-5.0, 7.0, 2.0], PIGLIN_SKIN, 36),
    cube([5.0, 2.0, -1.0], [6.0, 7.0, 2.0], PIGLIN_ROT, 40),
    cube([-1.0, 4.0, -4.1], [3.0, 8.0, 0.0], PIGLIN_ROT, 40),
    // v1.0 Track 10: tusks beside the snout and a ragged mouth under it.
    cube([-3.0, 0.0, 4.0], [-2.2, 1.6, 4.7], [226, 214, 186], 0),
    cube([2.2, 0.0, 4.0], [3.0, 1.6, 4.7], [226, 214, 186], 0),
    cube([-1.5, 0.0, 5.0], [1.5, 0.4, 5.1], [70, 30, 30], 0),
];

// ---------------------------------------------------------------- cow

const COW_HIDE: Rgb = [88, 62, 46];
const COW_PATCH: Rgb = [232, 230, 224];
const COW_NOSE: Rgb = [206, 160, 150];
const HORN: Rgb = [222, 216, 196];

const COW_HOOF: Rgb = [46, 36, 30];
const COW_UDDER: Rgb = [222, 160, 156];
// v0.18 Track 6: short fur on the hide and its patches, more patches over
// the back and flanks, an udder, dark hooves and nostrils.
const COW_BODY: &[Cuboid] = &[
    cube([-6.0, 12.0, -9.0], [6.0, 22.0, 9.0], COW_HIDE, 24).with(Pattern::Fur),
    cube([-6.1, 14.0, -2.0], [-5.9, 20.0, 5.0], COW_PATCH, 10).with(Pattern::Fur),
    cube([-6.1, 17.0, -8.0], [-5.9, 21.0, -5.0], COW_PATCH, 10).with(Pattern::Fur),
    cube([5.9, 16.0, -7.0], [6.1, 21.0, -1.0], COW_PATCH, 10).with(Pattern::Fur),
    cube([5.9, 13.0, 3.0], [6.1, 17.0, 7.0], COW_PATCH, 10).with(Pattern::Fur),
    cube([-3.0, 21.9, -6.0], [2.0, 22.1, 0.0], COW_PATCH, 10).with(Pattern::Fur),
    cube([1.0, 21.9, 3.0], [5.0, 22.1, 7.0], COW_PATCH, 10).with(Pattern::Fur),
    cube([-2.0, 11.0, -7.0], [2.0, 12.0, -3.0], COW_UDDER, 10).with(Pattern::Hide),
];
const COW_LEG: &[Cuboid] = &[
    cube([-2.0, -10.0, -2.0], [2.0, 0.0, 2.0], COW_HIDE, 24).with(Pattern::Fur),
    cube([-2.0, -12.0, -2.0], [2.0, -10.0, 2.0], COW_HOOF, 12),
];
const COW_HEAD: &[Cuboid] = &[
    cube([-4.0, -4.0, 0.0], [4.0, 4.0, 6.0], COW_HIDE, 24).with(Pattern::Fur),
    cube([-3.0, -4.0, 6.0], [3.0, -1.0, 7.0], COW_NOSE, 12).with(Pattern::Hide),
    cube([-2.0, -3.0, 7.0], [-1.0, -2.0, 7.05], [96, 60, 56], 0),
    cube([1.0, -3.0, 7.0], [2.0, -2.0, 7.05], [96, 60, 56], 0),
    cube([-1.0, -1.0, 6.0], [1.0, 4.0, 6.05], COW_PATCH, 8),
    cube([-5.0, 2.0, 1.0], [-4.0, 5.0, 2.0], HORN, 8),
    cube([4.0, 2.0, 1.0], [5.0, 5.0, 2.0], HORN, 8),
    cube([-5.05, 4.0, 0.95], [-3.95, 5.05, 2.05], [150, 140, 120], 0),
    cube([3.95, 4.0, 0.95], [5.05, 5.05, 2.05], [150, 140, 120], 0),
    cube([-3.0, 0.0, 6.0], [-2.0, 1.0, 6.1], DARK, 0),
    cube([2.0, 0.0, 6.0], [3.0, 1.0, 6.1], DARK, 0),
    cube([-4.0, 0.0, 6.0], [-3.0, 1.0, 6.1], WHITE, 0),
    cube([3.0, 0.0, 6.0], [4.0, 1.0, 6.1], WHITE, 0),
];

// R11b: the climate variants' own shapes (26.3 `ColdCowModel`,
// `WarmCowModel`, `ColdPigModel`, `ColdChickenModel`), in this model's
// frame (y up, the head facing +Z); their colouring stays the original
// variant tints (`farm_variant::tint`).
//
// `ColdCowModel`: a shaggy coat over the body (the body box grown 0.5,
// `CubeDeformation(0.5)`), and instead of the small horns two 2 x 2 x 6
// horns along the head's sides, reaching two pixels past the face.
const COLD_COW_COAT: &[Cuboid] = &[cube([-6.5, 11.5, -9.5], [6.5, 22.5, 9.5], COW_HIDE, 30).with(Pattern::Fur)];
const COLD_COW_HEAD: &[Cuboid] = &[
    cube([-4.0, -4.0, 0.0], [4.0, 4.0, 6.0], COW_HIDE, 24).with(Pattern::Fur),
    cube([-3.0, -4.0, 6.0], [3.0, -1.0, 7.0], COW_NOSE, 12).with(Pattern::Hide),
    cube([-2.0, -3.0, 7.0], [-1.0, -2.0, 7.05], [96, 60, 56], 0),
    cube([1.0, -3.0, 7.0], [2.0, -2.0, 7.05], [96, 60, 56], 0),
    cube([-1.0, -1.0, 6.0], [1.0, 4.0, 6.05], COW_PATCH, 8),
    cube([4.0, 2.0, 2.0], [6.0, 4.0, 8.0], HORN, 8),
    cube([-6.0, 2.0, 2.0], [-4.0, 4.0, 8.0], HORN, 8),
    cube([-3.0, 0.0, 6.0], [-2.0, 1.0, 6.1], DARK, 0),
    cube([2.0, 0.0, 6.0], [3.0, 1.0, 6.1], DARK, 0),
    cube([-4.0, 0.0, 6.0], [-3.0, 1.0, 6.1], WHITE, 0),
    cube([3.0, 0.0, 6.0], [4.0, 1.0, 6.1], WHITE, 0),
];
// `WarmCowModel`: long horns out to the sides (4 x 2 x 2), their tips
// turned up (2 x 2 x 2), in place of the small horns.
const WARM_COW_HEAD: &[Cuboid] = &[
    cube([-4.0, -4.0, 0.0], [4.0, 4.0, 6.0], COW_HIDE, 24).with(Pattern::Fur),
    cube([-3.0, -4.0, 6.0], [3.0, -1.0, 7.0], COW_NOSE, 12).with(Pattern::Hide),
    cube([-2.0, -3.0, 7.0], [-1.0, -2.0, 7.05], [96, 60, 56], 0),
    cube([1.0, -3.0, 7.0], [2.0, -2.0, 7.05], [96, 60, 56], 0),
    cube([-1.0, -1.0, 6.0], [1.0, 4.0, 6.05], COW_PATCH, 8),
    cube([4.0, 1.0, 3.0], [8.0, 3.0, 5.0], HORN, 8),
    cube([6.0, 3.0, 3.0], [8.0, 5.0, 5.0], HORN, 8),
    cube([-8.0, 1.0, 3.0], [-4.0, 3.0, 5.0], HORN, 8),
    cube([-8.0, 3.0, 3.0], [-6.0, 5.0, 5.0], HORN, 8),
    cube([-3.0, 0.0, 6.0], [-2.0, 1.0, 6.1], DARK, 0),
    cube([2.0, 0.0, 6.0], [3.0, 1.0, 6.1], DARK, 0),
    cube([-4.0, 0.0, 6.0], [-3.0, 1.0, 6.1], WHITE, 0),
    cube([3.0, 0.0, 6.0], [4.0, 1.0, 6.1], WHITE, 0),
];

/// R11b: the cow's head for its climate variant.
fn cow_head(v: crate::content::farm_variant::FarmVariant) -> &'static [Cuboid] {
    use crate::content::farm_variant::FarmVariant as V;
    match v {
        V::Temperate => COW_HEAD,
        V::Cold => COLD_COW_HEAD,
        V::Warm => WARM_COW_HEAD,
    }
}

// ---------------------------------------------------------------- sheep

const WOOL: Rgb = [232, 232, 226];
const SHEEP_SKIN: Rgb = [214, 190, 170];

const SHEEP_HOOF: Rgb = [72, 60, 52];
// v0.18 Track 6: tufted wool, skin texture, eye whites, a pink nose and
// dark hooves.
const SHEARED_BODY: &[Cuboid] = &[cube([-4.0, 11.0, -7.0], [4.0, 18.0, 7.0], SHEEP_SKIN, 14).with(Pattern::Hide)];
const SHEARED_HEAD: &[Cuboid] = &[
    cube([-3.0, -3.0, 0.0], [3.0, 3.0, 7.0], SHEEP_SKIN, 14).with(Pattern::Hide),
    cube([-2.5, 0.0, 7.0], [-1.5, 1.0, 7.1], DARK, 0),
    cube([1.5, 0.0, 7.0], [2.5, 1.0, 7.1], DARK, 0),
];
const SHEARED_LEG: &[Cuboid] = &[
    cube([-2.0, -10.0, -2.0], [2.0, 0.0, 2.0], SHEEP_SKIN, 14).with(Pattern::Hide),
    cube([-2.0, -12.0, -2.0], [2.0, -10.0, 2.0], SHEEP_HOOF, 10),
];
const SHEEP_BODY: &[Cuboid] = &[cube([-5.0, 10.0, -8.0], [5.0, 19.0, 8.0], WOOL, 34).with(Pattern::Wool)];
const SHEEP_LEG: &[Cuboid] = &[
    cube([-2.5, -5.0, -2.5], [2.5, 0.0, 2.5], WOOL, 34).with(Pattern::Wool),
    cube([-2.0, -10.0, -2.0], [2.0, -5.0, 2.0], SHEEP_SKIN, 14).with(Pattern::Hide),
    cube([-2.0, -12.0, -2.0], [2.0, -10.0, 2.0], SHEEP_HOOF, 10),
];
const SHEEP_HEAD: &[Cuboid] = &[
    cube([-3.0, -3.0, 0.0], [3.0, 3.0, 7.0], SHEEP_SKIN, 14).with(Pattern::Hide),
    cube([-3.5, 0.5, -0.5], [3.5, 4.0, 5.0], WOOL, 34).with(Pattern::Wool),
    cube([-2.5, 0.0, 7.0], [-1.5, 1.0, 7.1], DARK, 0),
    cube([1.5, 0.0, 7.0], [2.5, 1.0, 7.1], DARK, 0),
    cube([-3.0, 0.0, 7.0], [-2.5, 1.0, 7.1], WHITE, 0),
    cube([2.5, 0.0, 7.0], [3.0, 1.0, 7.1], WHITE, 0),
    cube([-1.0, -2.0, 7.0], [1.0, -1.0, 7.05], [204, 140, 138], 0),
];

// ---------------------------------------------------------------- chicken

const FEATHERS: Rgb = [240, 240, 236];
const BEAK: Rgb = [240, 170, 40];
const WATTLE: Rgb = [205, 30, 30];
const CHICKEN_FEET: Rgb = [226, 176, 52];

const WING_EDGE: Rgb = [206, 204, 196];
// v0.18 Track 6: layered feathers, darker wing edges and tail tips.
const CHICKEN_BODY: &[Cuboid] = &[
    cube([-3.0, 4.0, -4.0], [3.0, 9.0, 3.0], FEATHERS, 18).with(Pattern::Feather),
    cube([-2.0, 7.0, -4.05], [2.0, 9.0, -4.0], WING_EDGE, 10),
];
const CHICKEN_LEG: &[Cuboid] = &[
    cube([-0.5, -4.0, -0.5], [0.5, 0.0, 0.5], CHICKEN_FEET, 8),
    cube([-1.0, -4.0, -1.0], [1.0, -3.6, 1.5], CHICKEN_FEET, 8),
];
const CHICKEN_WING_L: &[Cuboid] = &[
    cube([-1.0, -3.0, -3.0], [0.0, 0.0, 3.0], FEATHERS, 18).with(Pattern::Feather),
    cube([-1.0, -4.0, -3.0], [0.0, -3.0, 3.0], WING_EDGE, 10),
];
const CHICKEN_WING_R: &[Cuboid] = &[
    cube([0.0, -3.0, -3.0], [1.0, 0.0, 3.0], FEATHERS, 18).with(Pattern::Feather),
    cube([0.0, -4.0, -3.0], [1.0, -3.0, 3.0], WING_EDGE, 10),
];
// R11b: `ColdChickenModel`: a tail fin standing up behind the body (a 0 x 3
// x 5 plane in Java, a thin slab here) and a fluffy crest over the top of
// the head, a pixel wider on each side.
const COLD_CHICKEN_TAIL: &[Cuboid] =
    &[cube([-0.05, 5.0, -6.0], [0.05, 10.0, -3.0], FEATHERS, 18).with(Pattern::Feather)];
const COLD_CHICKEN_CREST: &[Cuboid] = &[cube([-3.0, 2.0, -1.0], [3.0, 5.0, 3.02], FEATHERS, 22).with(Pattern::Feather)];
const CHICKEN_HEAD: &[Cuboid] = &[
    cube([-2.0, 0.0, 0.0], [2.0, 4.0, 3.0], FEATHERS, 18).with(Pattern::Feather),
    cube([-2.0, 1.0, 3.0], [2.0, 2.5, 6.0], BEAK, 8),
    cube([-2.0, 1.0, 3.0], [2.0, 1.3, 6.05], [200, 128, 30], 0),
    cube([-1.0, -1.0, 3.0], [1.0, 1.0, 4.0], WATTLE, 8),
    cube([-2.0, 2.5, 3.0], [-1.0, 3.5, 3.1], DARK, 0),
    cube([1.0, 2.5, 3.0], [2.0, 3.5, 3.1], DARK, 0),
];

// ---------------------------------------------------------------- skeleton

const BONE: Rgb = [214, 214, 208];
const RIBS: Rgb = [176, 176, 170];
const BOW: Rgb = [112, 80, 42];

const WITHER_BONE: Rgb = [58, 58, 60];
const WITHER_RIBS: Rgb = [44, 44, 46];
const STONE_BLADE: Rgb = [128, 128, 128];
// v0.18 Track 6: bone texture, a darker skull mouth with teeth, and the
// nose hole; the wither skeleton keeps its charred palette.
const WITHER_BODY: &[Cuboid] = &[
    cube([-1.0, 12.0, -1.0], [1.0, 24.0, 1.0], WITHER_RIBS, 20).with(Pattern::Bone),
    cube([-4.0, 21.0, -1.5], [4.0, 23.0, 1.5], WITHER_BONE, 24).with(Pattern::Bone),
    cube([-3.5, 18.0, -1.5], [3.5, 19.5, 1.5], WITHER_BONE, 24).with(Pattern::Bone),
    cube([-3.0, 15.0, -1.5], [3.0, 16.5, 1.5], WITHER_BONE, 24).with(Pattern::Bone),
    cube([-4.0, 12.0, -1.5], [4.0, 13.5, 1.5], WITHER_BONE, 24).with(Pattern::Bone),
];
const WITHER_LIMB: &[Cuboid] = &[cube([-1.0, -12.0, -1.0], [1.0, 0.0, 1.0], WITHER_BONE, 24).with(Pattern::Bone)];
/// The sword arm holds a stone sword out in front.
const WITHER_SWORD_ARM: &[Cuboid] = &[
    cube([-1.0, -12.0, -1.0], [1.0, 0.0, 1.0], WITHER_BONE, 24).with(Pattern::Bone),
    cube([-0.5, -13.0, -1.0], [0.5, -12.0, 4.0], BOW, 16),
    cube([-0.5, -13.0, 4.0], [0.5, -9.0, 5.0], STONE_BLADE, 8),
];
const WITHER_HEAD: &[Cuboid] = &[
    cube([-4.0, 0.0, -4.0], [4.0, 8.0, 4.0], WITHER_BONE, 24).with(Pattern::Bone),
    cube([-3.0, 3.0, 4.0], [-1.0, 5.0, 4.1], DARK, 0),
    cube([1.0, 3.0, 4.0], [3.0, 5.0, 4.1], DARK, 0),
    cube([-0.5, 2.0, 4.0], [0.5, 3.0, 4.1], DARK, 0),
    cube([-3.0, 1.0, 4.0], [3.0, 1.5, 4.05], DARK, 0),
];
const SKELETON_BODY: &[Cuboid] = &[
    cube([-1.0, 12.0, -1.0], [1.0, 24.0, 1.0], RIBS, 20).with(Pattern::Bone),
    cube([-4.0, 21.0, -1.5], [4.0, 23.0, 1.5], BONE, 24).with(Pattern::Bone),
    cube([-3.5, 18.0, -1.5], [3.5, 19.5, 1.5], BONE, 24).with(Pattern::Bone),
    cube([-3.0, 15.0, -1.5], [3.0, 16.5, 1.5], BONE, 24).with(Pattern::Bone),
    cube([-4.0, 12.0, -1.5], [4.0, 13.5, 1.5], BONE, 24).with(Pattern::Bone),
];
const SKELETON_LEG: &[Cuboid] = &[cube([-1.0, -12.0, -1.0], [1.0, 0.0, 1.0], BONE, 24).with(Pattern::Bone)];
const SKELETON_ARM: &[Cuboid] = &[cube([-1.0, -12.0, -1.0], [1.0, 0.0, 1.0], BONE, 24).with(Pattern::Bone)];
const SKELETON_BOW_ARM: &[Cuboid] = &[
    cube([-1.0, -12.0, -1.0], [1.0, 0.0, 1.0], BONE, 24).with(Pattern::Bone),
    cube([-0.5, -13.0, -5.0], [0.5, -12.0, 5.0], BOW, 16),
];
const SKULL_SHADOW: Rgb = [40, 38, 40];
const SKELETON_HEAD: &[Cuboid] = &[
    cube([-4.0, 0.0, -4.0], [4.0, 8.0, 4.0], BONE, 24).with(Pattern::Bone),
    cube([-3.0, 3.0, 4.0], [-1.0, 5.0, 4.1], SKULL_SHADOW, 0),
    cube([1.0, 3.0, 4.0], [3.0, 5.0, 4.1], SKULL_SHADOW, 0),
    cube([-0.5, 2.0, 4.0], [0.5, 3.0, 4.1], SKULL_SHADOW, 0),
    cube([-3.0, 0.8, 4.0], [3.0, 1.6, 4.05], SKULL_SHADOW, 0),
    cube([-2.0, 0.8, 4.05], [-1.5, 1.6, 4.1], [196, 194, 186], 0),
    cube([-0.75, 0.8, 4.05], [-0.25, 1.6, 4.1], [196, 194, 186], 0),
    cube([0.5, 0.8, 4.05], [1.0, 1.6, 4.1], [196, 194, 186], 0),
    cube([1.75, 0.8, 4.05], [2.25, 1.6, 4.1], [196, 194, 186], 0),
];

// ---------------------------------------------------------------- creeper

const CREEPER: Rgb = [94, 172, 80];
const CREEPER_FACE: Rgb = [20, 26, 20];

// v0.18 Track 6: mottled, leafy skin and darker feet.
const CREEPER_BODY: &[Cuboid] = &[cube([-4.0, 6.0, -2.0], [4.0, 18.0, 2.0], CREEPER, 70).with(Pattern::Mottle)];
const CREEPER_LEG: &[Cuboid] = &[
    cube([-2.0, -5.0, -2.0], [2.0, 0.0, 2.0], CREEPER, 70).with(Pattern::Mottle),
    cube([-2.0, -6.0, -2.0], [2.0, -5.0, 2.0], [58, 116, 50], 30),
];
const CREEPER_HEAD: &[Cuboid] = &[
    cube([-4.0, 0.0, -4.0], [4.0, 8.0, 4.0], CREEPER, 70).with(Pattern::Mottle),
    cube([-3.0, 4.0, 4.0], [-1.0, 6.0, 4.1], CREEPER_FACE, 0),
    cube([1.0, 4.0, 4.0], [3.0, 6.0, 4.1], CREEPER_FACE, 0),
    cube([-1.0, 1.0, 4.0], [1.0, 4.0, 4.1], CREEPER_FACE, 0),
    cube([-2.0, 0.0, 4.0], [-1.0, 3.0, 4.1], CREEPER_FACE, 0),
    cube([1.0, 0.0, 4.0], [2.0, 3.0, 4.1], CREEPER_FACE, 0),
];

// ---------------------------------------------------------------- spider

const SPIDER: Rgb = [52, 44, 40];
const SPIDER_BACK: Rgb = [64, 52, 46];
const SPIDER_EYES: Rgb = [230, 30, 24];
/// Leg length (pixels) and droop; the pivot height puts the tips on the ground.
const SPIDER_LEG_LEN: f32 = 14.0;
const SPIDER_LEG_DROOP: f32 = std::f32::consts::FRAC_PI_6;

// v0.18 Track 6: bristly hair, a faint marking on the abdomen and eight eyes.
const SPIDER_BODY: &[Cuboid] = &[
    cube([-3.0, 4.0, -3.0], [3.0, 10.0, 3.0], SPIDER, 30).with(Pattern::Bristle),
    cube([-5.0, 5.0, -15.0], [5.0, 14.0, -3.0], SPIDER_BACK, 40).with(Pattern::Bristle),
    cube([-1.5, 14.0, -12.0], [1.5, 14.05, -5.0], [104, 52, 44], 0),
    cube([-3.0, 14.0, -10.0], [3.0, 14.05, -9.0], [104, 52, 44], 0),
];
const SPIDER_LEG_R: &[Cuboid] =
    &[cube([0.0, -1.0, -1.0], [SPIDER_LEG_LEN, 1.0, 1.0], SPIDER, 30).with(Pattern::Bristle)];
const SPIDER_LEG_L: &[Cuboid] =
    &[cube([-SPIDER_LEG_LEN, -1.0, -1.0], [0.0, 1.0, 1.0], SPIDER, 30).with(Pattern::Bristle)];
const SPIDER_HEAD: &[Cuboid] = &[
    cube([-4.0, -4.0, 0.0], [4.0, 4.0, 8.0], SPIDER, 30).with(Pattern::Bristle),
    cube([-3.0, 1.0, 8.0], [-1.0, 2.0, 8.1], SPIDER_EYES, 0),
    cube([1.0, 1.0, 8.0], [3.0, 2.0, 8.1], SPIDER_EYES, 0),
    cube([-2.0, 2.5, 8.0], [-1.0, 3.5, 8.1], SPIDER_EYES, 0),
    cube([1.0, 2.5, 8.0], [2.0, 3.5, 8.1], SPIDER_EYES, 0),
    cube([-4.0, 2.0, 8.0], [-3.0, 3.0, 8.1], [170, 24, 20], 0),
    cube([3.0, 2.0, 8.0], [4.0, 3.0, 8.1], [170, 24, 20], 0),
    cube([-1.0, -0.5, 8.0], [-0.2, 0.3, 8.1], [170, 24, 20], 0),
    cube([0.2, -0.5, 8.0], [1.0, 0.3, 8.1], [170, 24, 20], 0),
    cube([-2.5, -3.0, 8.0], [2.5, -2.0, 8.05], [30, 24, 22], 0),
];

// ---------------------------------------------------------------- enderman

const ENDER: Rgb = [22, 20, 26];
const ENDER_JAW: Rgb = [14, 12, 18];

// v0.18 Track 6: a speckled, faintly glittering hide.
const ENDERMAN_BODY: &[Cuboid] = &[cube([-4.0, 28.0, -2.0], [4.0, 40.0, 2.0], ENDER, 18).with(Pattern::Speckle)];
const ENDERMAN_LIMB: &[Cuboid] = &[cube([-1.0, -28.0, -1.0], [1.0, 2.0, 1.0], ENDER, 18).with(Pattern::Speckle)];
const ENDERMAN_HEAD: &[Cuboid] = &[cube([-4.0, 0.0, -4.0], [4.0, 8.0, 4.0], ENDER, 18).with(Pattern::Speckle)];
/// The lower jaw left behind when an angry enderman's head lifts.
const ENDERMAN_JAW: &[Cuboid] = &[cube([-4.2, -0.2, -4.2], [4.2, 3.0, 4.2], ENDER_JAW, 10).with(Pattern::Speckle)];
/// Drawn glowing, like Java's eye layer.
static ENDERMAN_EYES: &[Cuboid] = &[
    cube([-3.5, 3.0, 4.0], [-1.0, 4.0, 4.1], [204, 0, 250], 0),
    cube([-2.5, 3.0, 4.1], [-1.5, 4.0, 4.15], [240, 150, 255], 0),
    cube([1.0, 3.0, 4.0], [3.5, 4.0, 4.1], [204, 0, 250], 0),
    cube([1.5, 3.0, 4.1], [2.5, 4.0, 4.15], [240, 150, 255], 0),
];

// ---------------------------------------------------------------- silverfish

const SILVERFISH: Rgb = [138, 138, 146];
/// Java's seven segments (width, height, depth in pixels), head first.
const fn segment(w: f32, h: f32, d: f32) -> Cuboid {
    cube([-w / 2.0, 0.0, -d / 2.0], [w / 2.0, h, d / 2.0], SILVERFISH, 34)
}
// v0.18 Track 6 round 4: eyes and mandibles on the head, darker plate
// edges on the widest segments.
const SILVERFISH_EDGE: Rgb = [104, 104, 112];
const SILVERFISH_SEGMENTS: [&[Cuboid]; 7] = [
    &[
        segment(3.0, 2.0, 2.0),
        cube([-1.3, 1.0, 1.0], [-0.6, 1.6, 1.05], [24, 24, 30], 0),
        cube([0.6, 1.0, 1.0], [1.3, 1.6, 1.05], [24, 24, 30], 0),
        cube([-1.0, 0.0, 1.0], [-0.6, 0.5, 1.5], [96, 96, 104], 0),
        cube([0.6, 0.0, 1.0], [1.0, 0.5, 1.5], [96, 96, 104], 0),
    ],
    &[segment(4.0, 3.0, 2.0), cube([-2.05, 2.5, -1.05], [2.05, 3.05, -0.6], SILVERFISH_EDGE, 0)],
    &[segment(6.0, 4.0, 3.0), cube([-3.05, 3.5, -1.55], [3.05, 4.05, -1.0], SILVERFISH_EDGE, 0)],
    &[segment(3.0, 3.0, 3.0)],
    &[segment(2.0, 2.0, 3.0)],
    &[segment(2.0, 1.0, 2.0)],
    &[segment(1.0, 1.0, 2.0)],
];
const SILVERFISH_DEPTHS: [f32; 7] = [2.0, 2.0, 3.0, 3.0, 3.0, 2.0, 2.0];

// ---------------------------------------------------------------- blaze

const BLAZE_SKIN: Rgb = [236, 172, 42];
const BLAZE_ROD: Rgb = [252, 206, 70];
const BLAZE_FACE: Rgb = [92, 40, 10];

const BLAZE_HEAD: &[Cuboid] = &[
    cube([-4.0, 0.0, -4.0], [4.0, 8.0, 4.0], BLAZE_SKIN, 40),
    cube([-3.0, 3.0, 4.0], [-1.0, 4.0, 4.1], BLAZE_FACE, 0),
    cube([1.0, 3.0, 4.0], [3.0, 4.0, 4.1], BLAZE_FACE, 0),
    cube([-2.0, 1.0, 4.0], [2.0, 1.5, 4.05], BLAZE_FACE, 0),
    // v0.18 Track 6: hot pupils, a heavy brow and a smoky crown.
    cube([-2.0, 3.0, 4.1], [-1.5, 4.0, 4.15], [255, 236, 150], 0),
    cube([1.5, 3.0, 4.1], [2.0, 4.0, 4.15], [255, 236, 150], 0),
    cube([-3.5, 4.4, 4.0], [3.5, 5.0, 4.05], [176, 96, 24], 0),
    cube([-4.05, 7.0, -4.05], [4.05, 8.05, 4.05], [150, 96, 40], 20),
];
const BLAZE_ROD_BOX: &[Cuboid] = &[cube([-1.0, -4.0, -1.0], [1.0, 4.0, 1.0], BLAZE_ROD, 30)];

// ---------------------------------------------------------------- arrow

const ARROW: &[Cuboid] = &[
    cube([-0.5, -0.5, -4.0], [0.5, 0.5, 4.0], [140, 104, 64], 10),
    cube([-0.75, -0.75, 4.0], [0.75, 0.75, 5.5], [150, 150, 150], 10),
    cube([-1.5, -0.2, -4.5], [1.5, 0.2, -2.0], [235, 235, 235], 0),
    cube([-0.2, -1.5, -4.5], [0.2, 1.5, -2.0], [235, 235, 235], 0),
];

/// A part placed in model space.
#[derive(Clone, Copy)]
struct Part {
    boxes: &'static [Cuboid],
    pivot: Vec3,
    rot: Quat,
    /// v1.0 gap Track 7d: the part's boxes stretched before its turn, as
    /// Java's `ModelPart` scales them (`xScale`, `yScale`, `zScale`, and
    /// its parents' scales carried through their turns): identity for
    /// every part but a [`rig::Rig`]'s scaled ones.
    stretch: Mat3,
    /// v1.2 Track 10: the textures its textured boxes draw with, layered
    /// (none: they draw in their colours).
    skin: skins::Skin,
}

fn part(boxes: &'static [Cuboid], pivot: [f32; 3], rot: Quat) -> Part {
    Part { boxes, pivot: Vec3::from_array(pivot), rot, stretch: Mat3::IDENTITY, skin: skins::Skin::NONE }
}

impl Part {
    /// v1.0 gap Track 7b: the part moved from the old mapping of Java's
    /// model space (turned through the origin, which kept every rotation's
    /// sign but put Java's right on this model's +X, the mob's own left)
    /// to the true one, a half turn about X: Java's right goes to -X, the
    /// mob's own right, and every y and z turn changes sign. A part whose
    /// boxes are symmetric about its pivot looks the same, only mirrored
    /// across the body.
    fn on_java_side(self) -> Self {
        let r = self.rot;
        let mirror = Mat3::from_diagonal(Vec3::new(-1.0, 1.0, 1.0));
        Self {
            pivot: self.pivot * Vec3::new(-1.0, 1.0, 1.0),
            rot: Quat::from_xyzw(r.x, -r.y, -r.z, r.w),
            stretch: mirror * self.stretch * mirror,
            ..self
        }
    }
}

// Fixed-capacity poses keep every mob, including villagers, allocation-free per frame.
struct Parts {
    data: [Part; 24],
    len: usize,
    /// v1.0 second gap round R6c: the model root's turn (a rig's root
    /// part and any whole-model turn since), for pieces Java hangs from the
    /// root (a baby's armor waist).
    root: Quat,
}
impl Parts {
    fn new() -> Self {
        Self { data: [part(&[], [0.0; 3], Quat::IDENTITY); 24], len: 0, root: Quat::IDENTITY }
    }
    fn push(&mut self, p: Part) {
        self.data[self.len] = p;
        self.len += 1;
    }

    /// v1.0 gap Track 7b: [`Part::on_java_side`] for the parts in `range`
    /// (a humanoid's body, legs and arms; never its head, whose turn
    /// follows the world).
    fn java_side(&mut self, range: std::ops::Range<usize>) {
        for p in &mut self.data[range] {
            *p = p.on_java_side();
        }
    }

    /// v1.0 gap Track 7b: the whole model turned by `rot` about `centre`
    /// (pixels), as a renderer's `setupRotations` turns it, baked into
    /// every part so worn armor and held items follow.
    fn turn_about(&mut self, centre: Vec3, rot: Quat) {
        self.transform(centre - rot * centre, rot);
    }

    /// Every part moved by `p -> offset + rot * p`.
    fn transform(&mut self, offset: Vec3, rot: Quat) {
        for p in &mut self.data[..self.len] {
            (p.pivot, p.rot) = (offset + rot * p.pivot, rot * p.rot);
        }
        self.root = rot * self.root;
    }

    /// v1.2 Track 10: every part's textured boxes draw with `skin`.
    fn skin_all(&mut self, skin: skins::Skin) {
        for p in &mut self.data[..self.len] {
            p.skin = skin;
        }
    }
}
impl FromIterator<Part> for Parts {
    fn from_iter<T: IntoIterator<Item = Part>>(items: T) -> Self {
        let mut out = Self::new();
        for p in items {
            out.push(p);
        }
        out
    }
}
impl std::ops::Deref for Parts {
    type Target = [Part];
    fn deref(&self) -> &[Part] {
        &self.data[..self.len]
    }
}
macro_rules! parts {($($p:expr),* $(,)?) => {{let mut out=Parts::new();$(out.push($p);)*out}}}

mod adult_feline;
mod adult_rigs;
mod allay;
mod animals;
mod aquatic;
mod babies;
mod baby_rigs;
mod bee;
mod breeze;
mod camel_anim;
mod captain_banner;
mod conduit;
mod copper_golem;
mod creaking;
mod elder_curse;
mod fox_model;
mod hostiles;
mod illager;
mod keyframes;
mod lectern_book;
mod mounts;
mod new_mobs;
mod passive;
mod phantom;
mod rig;
mod rigged;
mod shulker;
mod skin_art;
pub mod skins;
mod spawner_display;
mod villager_outfit;
mod warden;
mod wither;
mod wolf;
pub(crate) mod worn_head;
pub use conduit::build_conduits;
pub use elder_curse::{CURSE_TICKS, build_elder_curse};
pub use lectern_book::{BOOK_SHEET_LAYER, build_lectern_books, sheet_pixels as lectern_book_sheet};
pub use spawner_display::build_spawner_displays;
pub use wither::{build_beacon_beams, build_wither_skulls};

/// v1.0 gap Track 7: a limb's rotation as Java's model sets it, `xRot`,
/// `yRot` and `zRot`, applied as `ModelPart` does (`rotationZYX`). This
/// game's limb models are Java's turned through their origin (front to
/// +Z, up to +Y and Java's right to +X), which keeps every rotation's
/// sign.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub(super) struct Limb {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

impl Limb {
    pub fn quat(self) -> Quat {
        Quat::from_rotation_z(self.z) * Quat::from_rotation_y(self.y) * Quat::from_rotation_x(self.x)
    }
}

/// `walkAnimationSpeed * cos(walkAnimationPos * 0.6662)`: what every limb
/// model's walk scales.
pub(super) fn walk_cos(m: &Mob) -> f32 {
    (m.limb_phase * motion::WALK_FREQ).cos() * m.limb_amp
}

/// Java's `ageInTicks` for the idle animations, from the mob's own clock
/// in seconds (v1.0 gap Track 7b: [`Mob::age_in_ticks`]).
pub(super) fn age_ticks(time: f32) -> f32 {
    time * 20.0
}

/// `HumanoidModel.setupAnim`'s limbs and body twist.
#[derive(Clone, Copy, Debug)]
pub(super) struct Humanoid {
    pub right_arm: Limb,
    pub left_arm: Limb,
    pub right_leg: f32,
    pub left_leg: f32,
    /// `body.yRot`, turned by an arm swing.
    pub body_y: f32,
}

impl Humanoid {
    /// The walk: arms `cos(pos * 0.6662 [+ pi]) * speed`, legs the same
    /// times 1.4 (`leg_scale` 0.5 for villagers, witches and illagers).
    pub fn walk(m: &Mob, leg_scale: f32) -> Self {
        let c = walk_cos(m);
        let arm = |x: f32| Limb { x, ..Limb::default() };
        let leg = c * motion::LEG_SWING * leg_scale;
        Self { right_arm: arm(-c), left_arm: arm(c), right_leg: leg, left_leg: -leg, body_y: 0.0 }
    }

    /// `setupAttackAnimation` for a right-handed whack (`SwingAnimation`
    /// `WHACK`): the body twists and the arm sweeps down across it.
    pub fn attack(&mut self, swing: f32, head_x: f32) {
        if swing <= 0.0 {
            return;
        }
        self.body_y = ((swing.sqrt()) * TAU).sin() * 0.2;
        self.right_arm.y += self.body_y;
        self.left_arm.y += self.body_y;
        self.left_arm.x += self.body_y;
        let out_quart = 1.0 - (1.0 - swing).powi(4);
        let aa = (out_quart * PI).sin();
        let bb = (swing * PI).sin() * -(head_x - 0.7) * 0.75;
        self.right_arm.x -= aa * 1.2 + bb;
        self.right_arm.y += self.body_y * 2.0;
        self.right_arm.z += (swing * PI).sin() * -0.4;
    }

    /// `AnimationUtils.bobModelPart` on both arms.
    pub fn bob(&mut self, age: f32) {
        for (arm, k) in [(&mut self.right_arm, 1.0), (&mut self.left_arm, -1.0)] {
            arm.z += k * ((age * 0.09).cos() * 0.05 + 0.05);
            arm.x += motion::arm_bob(age, k);
        }
    }

    /// The body's turn, and an arm's pivot `[x, y, z]` carried round with it.
    pub fn body(&self) -> Quat {
        Quat::from_rotation_y(self.body_y)
    }

    pub fn arm_at(&self, pivot: [f32; 3]) -> [f32; 3] {
        (self.body() * Vec3::from(pivot)).into()
    }
}

/// v1.0 gap Track 7b: `ChickenModel`'s and `ParrotModel`'s wing angle,
/// `(sin(flap) + 1) * flapSpeed`, each lerped with the partial tick.
pub(super) fn flap_angle(m: &Mob, alpha: f32) -> f32 {
    use super::mob_anim::lerp;
    let a = &m.anim;
    (lerp(alpha, a.o_flap, a.flap).sin() + 1.0) * lerp(alpha, a.o_flap_speed, a.flap_speed)
}

use super::mob_anim::lerp as mob_anim_lerp;

/// Java's `head.xRot` (positive looks down) for this mob's pitch.
pub(super) fn head_x(m: &Mob) -> f32 {
    -m.head_pitch
}

/// `ZombieModel` and `ZombifiedPiglinModel`: a humanoid's walk and arm
/// swing, then `AnimationUtils.animateZombieArms` (arms raised unless a
/// baby holds something; higher while chasing) and the idle bob.
/// v1.0 gap Track 7b: an aggressive drowned holding its trident raises it
/// overhead (`ArmPose.THROW_TRIDENT`: the walk's swing halved, less pi),
/// and `animateZombieArms` leaves that arm be.
pub(super) fn zombie_limbs(m: &Mob, time: f32, empty_hand: bool) -> Humanoid {
    let mut h = Humanoid::walk(m, 1.0);
    let trident = m.ai == Ai::Chase && m.holds_trident();
    if trident {
        h.right_arm = Limb { x: h.right_arm.x * 0.5 - PI, ..Limb::default() };
    }
    h.attack(m.swing.anim, head_x(m));
    let raised = !m.is_baby() || empty_hand;
    let (x, y) = motion::zombie_arms(m.ai == Ai::Chase, raised, m.swing.anim);
    if !trident {
        h.right_arm = Limb { x, y: if raised { -y } else { y }, z: 0.0 };
    }
    h.left_arm = Limb { x, y: if raised { y } else { -y }, z: 0.0 };
    h.bob(age_ticks(time));
    h
}

/// `Mth.rotLerpRad`: `from` toward `to` the short way round.
fn rot_lerp(a: f32, from: f32, to: f32) -> f32 {
    from + a * ((to - from + PI).rem_euclid(TAU) - PI)
}

/// v1.0 gap Track 7b: `DrownedModel.setupSwimAnimation` by `swim`
/// (`swimAmount`): both arms reach forward over the head (-144 degrees),
/// out 0.15 and stroking on `sin(0.1 * ageInTicks)`, the legs kicking
/// against them.
pub(super) fn drowned_swim(h: &mut Humanoid, swim: f32, age: f32) {
    let stroke = swim * (0.1 * age).sin();
    h.right_arm.x = rot_lerp(swim, h.right_arm.x, -PI * 4.0 / 5.0) + stroke * 0.35;
    h.left_arm.x = rot_lerp(swim, h.left_arm.x, -PI * 4.0 / 5.0) - stroke * 0.35;
    h.right_arm.z = rot_lerp(swim, h.right_arm.z, -0.15);
    h.left_arm.z = rot_lerp(swim, h.left_arm.z, 0.15);
    h.left_leg -= stroke * 0.55;
    h.right_leg += stroke * 0.55;
}

/// Animated parts for a mob, in model space (pixels).
fn pose(m: &Mob, time: f32, alpha: f32) -> Parts {
    // v1.0 gap Track 7: the legs Java's quadruped and humanoid models
    // swing, `cos(walkAnimationPos * 0.6662) * 1.4 * walkAnimationSpeed`
    // (right hind and right leg; the others alternate).
    let swing = walk_cos(m) * motion::LEG_SWING;
    let head = Quat::from_rotation_y(-m.head_yaw) * Quat::from_rotation_x(-m.head_pitch);
    // v1.0 gap Track 7b: Java 26.3's own baby models.
    if m.is_baby()
        && let Some(parts) = babies::pose(m, time, alpha, head)
    {
        return parts;
    }
    let rx = Quat::from_rotation_x;
    match m.kind {
        MobKind::Bee => bee::pose(m, time, alpha),
        MobKind::Phantom => phantom::pose(m, time),
        MobKind::SkeletonHorse | MobKind::ZombieHorse | MobKind::Horse | MobKind::Donkey | MobKind::Mule => {
            mounts::pose(m, time, alpha)
        }
        MobKind::Llama => mounts::llama(m),
        MobKind::Camel | MobKind::CamelHusk => mounts::camel(m, alpha),
        MobKind::HappyGhast => new_mobs::happy_ghast(m, time),
        MobKind::Wither => wither::pose(m, time),
        MobKind::Nautilus | MobKind::ZombieNautilus => new_mobs::nautilus(m, time),
        MobKind::SulfurCube => new_mobs::sulfur_cube(m),
        MobKind::Cod
        | MobKind::Salmon
        | MobKind::TropicalFish
        | MobKind::Pufferfish
        | MobKind::Squid
        | MobKind::GlowSquid
        | MobKind::Dolphin
        | MobKind::Axolotl
        | MobKind::Guardian
        | MobKind::ElderGuardian
        | MobKind::Turtle => aquatic::pose(m, time, alpha),
        // R11f: Java's `AdultFelineModel` part tree.
        MobKind::Cat | MobKind::Ocelot => adult_feline::pose(m, alpha),
        MobKind::Pillager | MobKind::Vindicator | MobKind::Evoker | MobKind::Illusioner => {
            illager::pose(m, head, time, alpha)
        }
        MobKind::Vex => illager::vex(m, head, time),
        MobKind::Ravager => illager::ravager(m, head, alpha),
        MobKind::Wolf | MobKind::Fox | MobKind::Parrot | MobKind::Rabbit | MobKind::Goat => {
            animals::pose(m, time, alpha)
        }
        MobKind::Pig => {
            let mut p = parts![
                part(PIG_BODY, [0.0; 3], Quat::IDENTITY),
                part(PIG_LEG_BOX, [-3.0, 6.0, 5.0], rx(-swing)),
                part(PIG_LEG_BOX, [3.0, 6.0, 5.0], rx(swing)),
                part(PIG_LEG_BOX, [-3.0, 6.0, -5.0], rx(swing)),
                part(PIG_LEG_BOX, [3.0, 6.0, -5.0], rx(-swing)),
                part(PIG_HEAD, [0.0, 12.0, 8.0], head),
            ];
            if m.farm_variant() == crate::content::farm_variant::FarmVariant::Cold {
                p.push(part(COLD_PIG_COAT, [0.0; 3], Quat::IDENTITY));
            }
            p
        }
        MobKind::Mooshroom => passive::mooshroom(m),
        MobKind::Bat => rigged::bat::pose(m, alpha),
        MobKind::Frog => passive::frog(m),
        MobKind::PolarBear => passive::polar_bear(m),
        MobKind::Panda => passive::panda(m, time),
        MobKind::Armadillo => adult_rigs::armadillo::pose(m, alpha),
        MobKind::CopperGolem => copper_golem::pose(m, time),
        MobKind::Sniffer => adult_rigs::sniffer::pose(m, alpha),
        MobKind::Warden => warden::pose(m, time),
        MobKind::Creaking => creaking::pose(m, time),
        MobKind::Allay => allay::pose(m, time, alpha),
        MobKind::Breeze => breeze::pose(m, time, alpha),
        MobKind::Endermite => hostiles::endermite(time),
        MobKind::Shulker => shulker::pose(m, time),
        MobKind::Tadpole => passive::tadpole(m, time),
        MobKind::Cow => {
            let variant = m.farm_variant();
            let mut p = parts![
                part(COW_BODY, [0.0; 3], Quat::IDENTITY),
                part(COW_LEG, [-4.0, 12.0, 6.0], rx(-swing)),
                part(COW_LEG, [4.0, 12.0, 6.0], rx(swing)),
                part(COW_LEG, [-4.0, 12.0, -6.0], rx(swing)),
                part(COW_LEG, [4.0, 12.0, -6.0], rx(-swing)),
                part(cow_head(variant), [0.0, 18.0, 9.0], head),
            ];
            if variant == crate::content::farm_variant::FarmVariant::Cold {
                p.push(part(COLD_COW_COAT, [0.0; 3], Quat::IDENTITY));
            }
            p
        }
        MobKind::Sheep => parts![
            part(if m.sheared { SHEARED_BODY } else { SHEEP_BODY }, [0.0; 3], Quat::IDENTITY),
            part(if m.sheared { SHEARED_LEG } else { SHEEP_LEG }, [-3.0, 12.0, 5.0], rx(-swing)),
            part(if m.sheared { SHEARED_LEG } else { SHEEP_LEG }, [3.0, 12.0, 5.0], rx(swing)),
            part(if m.sheared { SHEARED_LEG } else { SHEEP_LEG }, [-3.0, 12.0, -5.0], rx(swing)),
            part(if m.sheared { SHEARED_LEG } else { SHEEP_LEG }, [3.0, 12.0, -5.0], rx(-swing)),
            part(if m.sheared { SHEARED_HEAD } else { SHEEP_HEAD }, [0.0, 16.0, 7.0], head),
        ],
        MobKind::Chicken => {
            // v1.0 gap Track 7b: `ChickenModel`: the wings open by
            // `(sin(flap) + 1) * flapSpeed` (`Chicken.aiStep`'s state), the
            // right leg (on -X) on the walk's cosine.
            let flap = flap_angle(m, alpha);
            let rz = Quat::from_rotation_z;
            let mut p = parts![
                part(CHICKEN_BODY, [0.0; 3], Quat::IDENTITY),
                part(CHICKEN_LEG, [-1.5, 4.0, 0.0], rx(swing)),
                part(CHICKEN_LEG, [1.5, 4.0, 0.0], rx(-swing)),
                part(CHICKEN_WING_L, [-3.0, 8.5, 0.0], rz(-flap)),
                part(CHICKEN_WING_R, [3.0, 8.5, 0.0], rz(flap)),
                part(CHICKEN_HEAD, [0.0, 8.0, 2.0], head),
            ];
            if m.farm_variant() == crate::content::farm_variant::FarmVariant::Cold {
                p.push(part(COLD_CHICKEN_TAIL, [0.0; 3], Quat::IDENTITY));
                p.push(part(COLD_CHICKEN_CREST, [0.0, 8.0, 2.0], head));
            }
            p
        }
        MobKind::Stray | MobKind::Bogged | MobKind::Parched => hostiles::pose(m, time, head),
        MobKind::Skeleton => {
            let h = hostiles::skeleton_limbs(m, time, false);
            let mut parts = parts![
                part(SKELETON_BODY, [0.0; 3], Quat::IDENTITY),
                part(SKELETON_LEG, [-2.0, 12.0, 0.0], rx(h.left_leg)),
                part(SKELETON_LEG, [2.0, 12.0, 0.0], rx(h.right_leg)),
                part(SKELETON_ARM, [-5.0, 22.0, 0.0], h.left_arm.quat()),
                part(SKELETON_BOW_ARM, [5.0, 22.0, 0.0], h.right_arm.quat()),
                part(SKELETON_HEAD, [0.0, 24.0, 0.0], head),
            ];
            parts.java_side(0..5);
            parts
        }
        MobKind::WitherSkeleton => {
            // `SkeletonModel` with a sword: raised and swung while hunting.
            let h = hostiles::skeleton_limbs(m, time, true);
            let mut parts = parts![
                part(WITHER_BODY, [0.0; 3], Quat::IDENTITY),
                part(WITHER_LIMB, [-2.0, 12.0, 0.0], rx(h.left_leg)),
                part(WITHER_LIMB, [2.0, 12.0, 0.0], rx(h.right_leg)),
                part(WITHER_LIMB, [-5.0, 22.0, 0.0], h.left_arm.quat()),
                part(WITHER_SWORD_ARM, [5.0, 22.0, 0.0], h.right_arm.quat()),
                part(WITHER_HEAD, [0.0, 24.0, 0.0], head),
            ];
            parts.java_side(0..5);
            parts
        }
        // v1.0 gap Track 7e: `VillagerModel` and `ZombieVillagerModel` on
        // Java's parts, with `VillagerProfessionLayer`'s outfits.
        MobKind::Villager | MobKind::WanderingTrader => villager_outfit::villager(m, time),
        MobKind::ZombieVillager => villager_outfit::zombie_villager(m, time),
        MobKind::TraderLlama => parts![
            part(trader_model::LLAMA_BODY, [0.0; 3], Quat::IDENTITY),
            part(trader_model::LLAMA_HEAD, [0.0, 20.0 * trader_model::LLAMA_Y, 5.0], head),
            part(trader_model::LLAMA_LEG, [-3.0, 14.0 * trader_model::LLAMA_Y, 5.0], rx(-swing)),
            part(trader_model::LLAMA_LEG, [3.0, 14.0 * trader_model::LLAMA_Y, 5.0], rx(swing)),
            part(trader_model::LLAMA_LEG, [-3.0, 14.0 * trader_model::LLAMA_Y, -5.0], rx(swing)),
            part(trader_model::LLAMA_LEG, [3.0, 14.0 * trader_model::LLAMA_Y, -5.0], rx(-swing))
        ],
        MobKind::IronGolem => {
            // Cracks at Java's 75 / 50 / 25 percent health.
            let cracks = if m.health > 75.0 {
                0
            } else if m.health > 50.0 {
                1
            } else if m.health > 25.0 {
                2
            } else {
                3
            };
            // `IronGolemModel`: legs and arms on a 13-unit triangle wave;
            // both arms thrown up and down over the 10-tick attack.
            let (pos, speed) = (m.limb_phase, m.limb_amp);
            let wave = motion::triangle_wave(pos, 13.0);
            let attack = m.attack_anim / motion::TICK;
            // v1.10 Track 3: `offerFlowerTick` holds the right arm out
            // (-0.8 with a 70-tick sway of 0.025) and the left arm still.
            let offer = m.offer_flower_tick();
            let (right_arm, left_arm) = if attack > 0.0 {
                let a = -2.0 + 1.5 * motion::triangle_wave(attack, 10.0);
                (a, a)
            } else if offer > 0 {
                (-0.8 + 0.025 * motion::triangle_wave(offer as f32, 70.0), 0.0)
            } else {
                ((-0.2 + 1.5 * wave) * speed, (-0.2 - 1.5 * wave) * speed)
            };
            let mut parts = parts![
                part(IRON_BODY, [0.0, 12.0, 0.0], Quat::IDENTITY),
                part(IRON_LEG, [-4.0, 12.0, 0.0], rx(1.5 * wave * speed)),
                part(IRON_LEG, [4.0, 12.0, 0.0], rx(-1.5 * wave * speed)),
                part(IRON_ARM, [-11.0, 28.0, 0.0], rx(left_arm)),
                part(IRON_ARM, [11.0, 28.0, 0.0], rx(right_arm)),
                part(IRON_HEAD, [0.0, 32.0, 2.0], head),
            ];
            parts.java_side(1..5);
            for i in 0..cracks {
                let y = 16.0 - i as f32 * 4.0;
                parts.push(part(IRON_CRACK, [0.0, y, 0.0], Quat::IDENTITY));
            }
            parts
        }
        MobKind::SnowGolem => parts![
            part(SNOW_BALL, [0.0, 8.0, 0.0], Quat::IDENTITY),
            part(SNOW_BALL, [0.0, 16.0, 0.0], Quat::IDENTITY),
            part(if m.sheared { SNOW_HEAD_BARE } else { SNOW_HEAD }, [0.0, 22.0, 0.0], head),
            part(SNOW_STICK, [-6.0, 16.0, 0.0], rx(0.6)),
            part(SNOW_STICK, [6.0, 16.0, 0.0], rx(0.6)),
        ],
        MobKind::Witch => {
            let mut parts = parts![
                part(WITCH_BODY, [0.0; 3], Quat::IDENTITY),
                // `WitchModel`: half the usual stride.
                part(WITCH_LEG, [-2.0, 8.0, 0.0], rx(-swing * 0.5)),
                part(WITCH_LEG, [2.0, 8.0, 0.0], rx(swing * 0.5)),
                part(WITCH_HEAD, [0.0, 19.0, 0.0], head),
            ];
            parts.java_side(1..3);
            parts
        }
        MobKind::Creeper => parts![
            part(CREEPER_BODY, [0.0; 3], Quat::IDENTITY),
            part(CREEPER_LEG, [-2.0, 6.0, 4.0], rx(-swing)),
            part(CREEPER_LEG, [2.0, 6.0, 4.0], rx(swing)),
            part(CREEPER_LEG, [-2.0, 6.0, -4.0], rx(swing)),
            part(CREEPER_LEG, [2.0, 6.0, -4.0], rx(-swing)),
            part(CREEPER_HEAD, [0.0, 18.0, 0.0], head),
        ],
        MobKind::MagmaCube => {
            parts![part(MAGMA_BODY, [0.0; 3], Quat::IDENTITY), part(MAGMA_GLOW, [0.0; 3], Quat::IDENTITY)]
        }
        MobKind::Ghast => {
            // Nine-tenths of the body is the cube; eight tentacles hang to
            // the feet. v1.0 gap Track 7b: `GhastModel.animateTentacles`:
            // each trails back by `0.2 * sin(ageInTicks * 0.3 + i) + 0.4`.
            let age = age_ticks(time);
            let mut parts = parts![part(GHAST_BODY, [0.0; 3], Quat::IDENTITY)];
            for i in 0..8 {
                let a = i as f32 * FRAC_PI_2 * 0.5;
                let trail = 0.2 * (age * 0.3 + i as f32).sin() + 0.4;
                parts.push(part(GHAST_TENTACLE, [a.cos() * 12.0, 24.0, a.sin() * 12.0], rx(trail)));
            }
            parts
        }
        MobKind::Slime => parts![part(SLIME_BODY, [0.0; 3], Quat::IDENTITY)],
        MobKind::Spider | MobKind::CaveSpider => {
            // Four legs a side, fanned out and drooping onto the ground; the
            // pivot height puts each tip exactly at the feet.
            let pivot_y = SPIDER_LEG_LEN * SPIDER_LEG_DROOP.sin() + SPIDER_LEG_DROOP.cos();
            let mut parts = parts![part(SPIDER_BODY, [0.0; 3], Quat::IDENTITY)];
            // `SpiderModel`: each pair sweeps (yaw) at twice the walk
            // frequency and lifts (roll) at the walk frequency, the four
            // pairs a quarter cycle apart, front to hind.
            let (a, speed) = (m.limb_phase * motion::WALK_FREQ, m.limb_amp);
            for (i, &z) in [2.0f32, 0.7, -0.7, -2.0].iter().enumerate() {
                let fan = 0.6 - i as f32 * 0.4;
                let offset = [1.5 * PI, 0.5 * PI, PI, 0.0][i];
                let sweep = -(a * 2.0 + offset).cos() * 0.4 * speed;
                let lift = ((a + offset).sin() * 0.4).abs() * speed;
                let ry = Quat::from_rotation_y;
                let rz = Quat::from_rotation_z;
                parts.push(part(SPIDER_LEG_R, [3.0, pivot_y, z], ry(-fan + sweep) * rz(-SPIDER_LEG_DROOP + lift)));
                parts.push(part(SPIDER_LEG_L, [-3.0, pivot_y, z], ry(fan - sweep) * rz(SPIDER_LEG_DROOP - lift)));
            }
            parts.push(part(SPIDER_HEAD, [0.0, 8.0, 3.0], head));
            parts
        }
        MobKind::ZombifiedPiglin => {
            // `ZombifiedPiglinModel`: a humanoid's walk with
            // `animateZombieArms` (raised, higher while angry) and the
            // idle bob. A converted piglin keeps its own main hand.
            let held = m.held.unwrap_or(Weapon::GoldenSword);
            let mut h = zombie_limbs(m, time, held == Weapon::None);
            // v1.0 gap Track 2b: a charging spear is couched level.
            if held == Weapon::GoldenSpear && m.spear_use.is_some() {
                h.right_arm = Limb { x: -0.35 - m.head_pitch * 0.5, y: 0.0, z: h.right_arm.z };
            }
            let right = match held {
                Weapon::GoldenSword => PIGLIN_SWORD_ARM,
                Weapon::GoldenAxe => nether::AXE_ARM,
                Weapon::Crossbow => nether::CROSSBOW_ARM,
                Weapon::GoldenSpear => PIGLIN_SPEAR_ARM,
                Weapon::None | Weapon::Other => PIGLIN_ARM,
            };
            let mut parts = parts![
                part(PIGLIN_BODY, [0.0; 3], h.body()),
                part(PIGLIN_LEG, [-2.0, 12.0, 0.0], rx(h.left_leg)),
                part(PIGLIN_LEG, [2.0, 12.0, 0.0], rx(h.right_leg)),
                part(PIGLIN_ARM, h.arm_at([-6.0, 22.0, 0.0]), h.left_arm.quat()),
                part(right, h.arm_at([6.0, 22.0, 0.0]), h.right_arm.quat()),
                part(PIGLIN_HEAD, [0.0, 24.0, 0.0], head),
            ];
            parts.java_side(0..5);
            parts
        }
        MobKind::Silverfish => {
            // Segments head to tail. v1.0 gap Track 7b: `SilverfishModel`:
            // segment i turns `cos(ageInTicks * 0.9 + i * 0.15 pi) * pi *
            // 0.05 * (1 + |i - 2|)` and shifts `sin(..) * pi * 0.2 * |i -
            // 2|` pixels sideways (Java's turn on this model's sides).
            let mut z = SILVERFISH_DEPTHS.iter().sum::<f32>() / 2.0;
            let age = age_ticks(time);
            SILVERFISH_SEGMENTS
                .iter()
                .zip(SILVERFISH_DEPTHS)
                .enumerate()
                .map(|(i, (&boxes, d))| {
                    z -= d / 2.0;
                    let k = (i as f32 - 2.0).abs();
                    let phase = age * 0.9 + i as f32 * 0.15 * PI;
                    let at = [phase.sin() * PI * 0.2 * k, 0.0, z];
                    z -= d / 2.0;
                    part(boxes, at, Quat::from_rotation_y(-phase.cos() * PI * 0.05 * (1.0 + k)))
                })
                .collect()
        }
        MobKind::Blaze => {
            // v1.0 gap Track 7b: `BlazeModel.setupAnim`'s three rings of
            // four rods. Rod i's top sits at Java's y (pixels down from
            // 1.5 blocks up) `-2`, `2` or `11` plus `cos((i * 2 + age) *
            // 0.25)` (the bottom ring `cos((i * 1.5 + age) * 0.5)`), 9, 7
            // or 5 pixels out, at angles starting `age * pi * -0.1`, `pi /
            // 4 + age * pi * 0.03` and `0.471 + age * pi * -0.05`, a
            // radian apart (Java's z on this model's front).
            let age = age_ticks(time);
            let mut parts = parts![part(BLAZE_HEAD, [0.0, 20.0, 0.0], head)];
            let rings = [
                (9.0, age * PI * -0.1, -2.0f32, 2.0f32, 0.25f32),
                (7.0, FRAC_PI_2 * 0.5 + age * PI * 0.03, 2.0, 2.0, 0.25),
                (5.0, 0.471_238_94 + age * PI * -0.05, 11.0, 1.5, 0.5),
            ];
            for (ring, (radius, start, y, step, rate)) in rings.into_iter().enumerate() {
                for j in 0..4 {
                    let i = (ring * 4 + j) as f32;
                    let a = start + j as f32;
                    let top = y + ((i * step + age) * rate).cos();
                    // The rod box is centred: its middle is 4 below its top.
                    parts.push(part(
                        BLAZE_ROD_BOX,
                        [a.cos() * radius, 24.0 - top - 4.0, -a.sin() * radius],
                        Quat::IDENTITY,
                    ));
                }
            }
            parts
        }
        MobKind::Enderman => {
            // `EndermanModel`: a humanoid's walk, swing and bob, then
            // every limb's x turn halved and held within 0.4; an angry
            // ("creepy") one lifts its head 5 pixels off its jaw.
            let angry = m.ai == Ai::Chase;
            let mut h = Humanoid::walk(m, 1.0);
            h.attack(m.swing.anim, head_x(m));
            h.bob(age_ticks(time));
            let half = |x: f32| (x * 0.5).clamp(-0.4, 0.4);
            for arm in [&mut h.right_arm, &mut h.left_arm] {
                arm.x = half(arm.x);
            }
            // v1.0 second gap round R12d: carrying a block, both arms reach
            // forward to hold it.
            if m.carried_block.is_some() {
                h.right_arm.x = -0.5;
                h.left_arm.x = -0.5;
                h.right_arm.z = 0.05;
                h.left_arm.z = -0.05;
            }
            let lift = if angry { 5.0 } else { 0.0 };
            let mut parts = parts![
                part(ENDERMAN_BODY, [0.0; 3], h.body()),
                part(ENDERMAN_LIMB, [-2.0, 28.0, 0.0], rx(half(h.left_leg))),
                part(ENDERMAN_LIMB, [2.0, 28.0, 0.0], rx(half(h.right_leg))),
                part(ENDERMAN_LIMB, h.arm_at([-5.0, 38.0, 0.0]), h.left_arm.quat()),
                part(ENDERMAN_LIMB, h.arm_at([5.0, 38.0, 0.0]), h.right_arm.quat()),
                part(ENDERMAN_HEAD, [0.0, 40.0 + lift, 0.0], head),
                part(ENDERMAN_EYES, [0.0, 40.0 + lift, 0.0], head),
            ];
            parts.java_side(0..5);
            if angry {
                parts.push(part(ENDERMAN_JAW, [0.0, 40.0, 0.0], head));
            }
            parts
        }
        MobKind::Piglin | MobKind::PiglinBrute | MobKind::Hoglin | MobKind::Zoglin | MobKind::Strider => {
            nether::pose(m, time)
        }
        MobKind::Zombie | MobKind::Husk | MobKind::Drowned | MobKind::Frostbite => {
            let (body, leg, arm_box, head_box) = match m.kind {
                MobKind::Husk => (HUSK_BODY, HUSK_LEG, HUSK_ARM, HUSK_HEAD),
                MobKind::Drowned => (DROWNED_BODY, DROWNED_LEG, DROWNED_ARM, DROWNED_HEAD),
                MobKind::Frostbite => (FROSTBITE_BODY, FROSTBITE_LEG, FROSTBITE_ARM, FROSTBITE_HEAD),
                _ => (ZOMBIE_BODY, ZOMBIE_LEG, ZOMBIE_ARM, ZOMBIE_HEAD),
            };
            // `ZombieModel`: a humanoid's walk, its arms raised by
            // `animateZombieArms` (higher while chasing) and swung down to
            // strike, and the idle bob.
            let mut h = zombie_limbs(m, time, m.equipment.get(super::equipment::Slot::MainHand).is_none());
            let swim = mob_anim_lerp(alpha, m.anim.o_swim, m.anim.swim);
            let head = if swim > 0.0 {
                // Swimming, the head looks round but not up or down.
                drowned_swim(&mut h, swim, age_ticks(time));
                Quat::from_rotation_y(-m.head_yaw)
            } else {
                head
            };
            let mut parts = parts![
                part(body, [0.0; 3], h.body()),
                part(leg, [-2.0, 12.0, 0.0], rx(h.left_leg)),
                part(leg, [2.0, 12.0, 0.0], rx(h.right_leg)),
                part(arm_box, h.arm_at([-6.0, 22.0, 0.0]), h.left_arm.quat()),
                part(arm_box, h.arm_at([6.0, 22.0, 0.0]), h.right_arm.quat()),
                part(head_box, [0.0, 24.0, 0.0], head),
            ];
            parts.java_side(0..5);
            // v1.9 Track 4: `FrostbiteOuterLayer` follows the same pose.
            if m.kind == MobKind::Frostbite {
                for p in [
                    part(FROSTBITE_CRUST_BODY, [0.0; 3], h.body()),
                    part(FROSTBITE_CRUST_LEG, [-2.0, 12.0, 0.0], rx(h.left_leg)),
                    part(FROSTBITE_CRUST_LEG, [2.0, 12.0, 0.0], rx(h.right_leg)),
                    part(FROSTBITE_CRUST_ARM, h.arm_at([-6.0, 22.0, 0.0]), h.left_arm.quat()),
                    part(FROSTBITE_CRUST_ARM, h.arm_at([6.0, 22.0, 0.0]), h.right_arm.quat()),
                    part(FROSTBITE_CRUST_HEAD, [0.0, 24.0, 0.0], head),
                ] {
                    parts.push(p.on_java_side());
                }
            }
            if swim > 0.0 {
                // `DrownedRenderer.setupRotations`: the body tips forward
                // by `swim * (-10 - pitch)` degrees about its middle.
                let tip = swim * (-10.0 - head_x(m).to_degrees());
                let centre = Vec3::new(0.0, m.shape().height as f32 * 8.0, 0.0);
                parts.turn_about(centre, rx(-tip.to_radians()));
            }
            parts
        }
    }
}

/// Appends triangles for every mob Java would draw at `view`'s distances
/// (v1.0 Track 2: [`super::draw_distance`]) that isn't behind the camera;
/// returns how many mobs were drawn. A plain `f32` draws everything within
/// that many blocks.
/// v1.2 Track 7 (UX-02): where `m` is drawn from its position: an invisible
/// illusioner at its four images (`IllusionerRenderer.submit`: each
/// image's offset, `getIllusionOffsets`, wobbling by `cos(i + age × 0.5) ×
/// 0.025`, `cos(i + age × 0.75) × 0.0125` and `cos(i + age × 0.7) ×
/// 0.025`), anything else once where it is.
pub(crate) fn illusioner_images(m: &Mob, alpha: f64) -> [Option<DVec3>; 4] {
    let invisible = m.effects.has(crate::simulation::effects::Effect::Invisibility);
    let (true, MobKind::Illusioner) = (invisible, m.kind) else { return [Some(DVec3::ZERO), None, None, None] };
    let offsets = m.illusion.as_ref().map_or([DVec3::ZERO; 4], |s| s.offsets(alpha as f32));
    let age = m.age_in_ticks(alpha as f32);
    std::array::from_fn(|i| {
        let k = i as f32;
        let wobble = DVec3::new(
            f64::from((k + age * 0.5).cos() * 0.025),
            f64::from((k + age * 0.75).cos() * 0.0125),
            f64::from((k + age * 0.7).cos() * 0.025),
        );
        Some(offsets[i] + wobble)
    })
}

pub fn build(
    mobs: &[Mob],
    camera: DVec3,
    forward: Vec3,
    view: impl Into<super::draw_distance::DrawDistance>,
    alpha: f64,
    out: &mut EntityMesh,
) -> usize {
    let view = view.into();
    let mut drawn = 0;
    // v1.2 Track 7 (UX-02): an invisible illusioner is drawn as its four
    // images (`IllusionerRenderer.submit`), every other mob once.
    for (m, image) in mobs.iter().flat_map(|m| illusioner_images(m, alpha).into_iter().flatten().map(move |o| (m, o))) {
        if m.trader.as_ref().is_some_and(|t| t.invisible) {
            continue;
        }
        let pos = m.previous_pos.lerp(m.pos, alpha) + image;
        let rel = (pos - camera).as_vec3();
        let center = rel + Vec3::Y * m.selection_shape().height as f32 * 0.5;
        let radius = if m.polar_bear.is_some() {
            (m.selection_shape().height as f32 * 0.5 + m.shape().half_width as f32).max(1.5)
        } else {
            1.5
        };
        if center.dot(forward) < -radius {
            continue;
        }
        let shape = m.shape();
        // Java measures from the entity's feet; the fog test takes the
        // model's centre and reach.
        if !view.mob(m.kind, pos, pos - camera, shape.half_width, shape.height, radius) || view.fogged(center, radius) {
            continue;
        }
        drawn += 1;
        // v1.6 Track 5: the outline in the mob's team colour.
        let outline = out.outline_of(m.uuid);
        let glow = out.glow_start().in_color(outline);
        // v1.0 gap Track 7b: the clock this mob's animations run on is its
        // own `ageInTicks` (in seconds), not the shared one.
        let time = m.age_in_ticks(alpha as f32) * motion::TICK;

        // v1.0 gap Track 7: death topples the mob over about its feet onto
        // its left side (spiders, silverfish and endermites onto their
        // backs), as `LivingEntityRenderer.setupRotations` turns it; a
        // sleeper lies on its side, lifted onto the bed.
        let asleep = m.villager.as_ref().is_some_and(|v| v.sleeping);
        // v1.9 Track 3: `LivingEntityRenderer.isShaking` is also a full
        // freeze (`isFullyFrozen`) on every living entity in Java 26.4;
        // v1.9 Track 4: the zombies' `isUnderWaterConverting() ||
        // isFreezingConverting()`.
        let shaking = m.water_conversion.shaking() || m.fully_frozen() || m.freeze_converting();
        let shake = if shaking { (time * 65.).cos() * 0.02 } else { 0. };
        let (tilt, origin) = if asleep {
            (-FRAC_PI_2, rel + Vec3::Y * m.shape().half_width as f32)
        } else {
            (-motion::death_fall(m.death_ticks(alpha as f32)) * motion::flip(m.kind), rel)
        };
        let body = Quat::from_rotation_y(FRAC_PI_2 - m.yaw + shake) * Quat::from_rotation_z(tilt);
        // Java's red overlay is on or off: while `hurtTime` runs (10 ticks)
        // and from death on (`hasRedOverlay`).
        // (Counted in whole ticks, as Java's `hurtTime` is.)
        let hurt = if (m.hurt / motion::TICK).round() > 0.0 || m.dying.is_some_and(|t| t > 0.0) { 1.0 } else { 0.0 };
        let light = [(m.sky_light.clamp(0.0, 1.0) * 255.0) as u8, 0, (hurt * 255.0) as u8, 0];
        let torch = (m.block_light.clamp(0.0, 1.0) * 255.0) as u8;
        // A lit creeper swells and flashes white (burning ones carry the flame below).
        let fuse = m.fuse / FUSE_TIME;
        let scale = (1.0 + fuse * 0.18)
            * if m.kind == MobKind::CaveSpider {
                0.55
            } else if m.kind.is_cube() {
                m.size as f32
            } else if m.kind == MobKind::WitherSkeleton {
                1.2
            } else if m.kind == MobKind::Wither {
                super::wither::model_scale(m)
            } else if m.kind == MobKind::Phantom {
                1. + m.phantom.as_ref().map_or(0., |p| f32::from(p.size) * 0.15)
            } else if m.kind == MobKind::ElderGuardian {
                2.35
            } else if m.kind == MobKind::Pufferfish {
                0.8 + m.aquatic.as_ref().map_or(0.0, |a| a.puff as f32 * 0.4)
            } else if m.kind == MobKind::Parrot && m.animal.as_ref().is_some_and(|a| a.perched.is_some()) {
                // R11f: a shoulder parrot is drawn inside the player's
                // 0.9375 scale (`ParrotOnShoulderLayer`).
                0.9375
            } else if m.baby || m.age < 0 {
                if babies::has_model(m.kind) {
                    // v1.0 gap Tracks 7b and 7c: Java's baby models, drawn at
                    // full scale.
                    1.0
                } else if m.kind == MobKind::HappyGhast {
                    super::happy_ghast::BABY_SCALE as f32
                } else {
                    0.5
                }
            } else {
                1.0
            };
        // Java's `LivingEntityRenderer` slides a sleeper's feet back from the pillow by
        // `eyeHeight - 0.1` (villager eyes: 1.62) so the head ends up on the pillow block.
        let origin = if asleep {
            origin - Vec3::new(-m.yaw.sin(), 0.0, m.yaw.cos()) * (SLEEP_FEET_BACK * scale)
        } else {
            origin
        };
        // v1.0 gap Track 7e: `villagerLikeScale`, in the villager's mesh
        // (after the sleeper's slide, which the renderer makes).
        let scale = if matches!(m.kind, MobKind::Villager | MobKind::WanderingTrader) && !m.is_baby() {
            scale * villager_outfit::VILLAGER_SCALE
        } else {
            scale
        };
        let sulfur_fuse = m.sulfur_cube.as_ref().filter(|s| s.primed()).map(|s| s.fuse);
        let tint = if let Some(fuse) = sulfur_fuse {
            // `TntRenderer`'s white flash every 5 ticks of the fuse.
            ([255.0; 3], if (fuse / 5) % 2 == 0 { 0.8 } else { 0.0 })
        } else if m.fuse > 0.0 {
            ([255.0; 3], ((m.fuse * (8.0 + 16.0 * fuse)).sin() * 0.5 + 0.5) * 0.7)
        } else if m.kind == MobKind::CaveSpider {
            ([40.0, 80.0, 95.0], 0.65)
        } else if m.kind == MobKind::Wolf && m.wolf_wet_shade() < 1.0 {
            // R16b: `WolfRenderer.getModelTint`: a wet wolf's fur is drawn at
            // `getWetShade` (0.75, lightening as it shakes).
            ([0.0; 3], 1.0 - m.wolf_wet_shade())
        } else if m.kind == MobKind::Ghast && m.charged {
            ([210.0, 48.0, 36.0], 0.55)
        } else if let Some(invul) = m.wither.as_ref().map(|s| s.invul).filter(|&t| t > 0) {
            // `WitherBossRenderer`'s invulnerable skin: blue-white, blinking
            // over the last 80 ticks.
            let lit = invul > 80 || invul / 5 % 2 != 1;
            ([200.0, 220.0, 255.0], if lit { 0.55 } else { 0.0 })
        } else {
            (FIRE, 0.0)
        };
        labels::attachments(m, camera, forward, rel, out);
        aquatic::beam(m, camera, out);
        // v0.16 Track C: the Wither's armor at half health shimmers like a
        // charged creeper's.
        if m.kind == MobKind::Creeper && m.lightning_charged || super::wither::powered(m) {
            charged_aura(m, rel, time, out);
        }
        passive::tongue(m, camera, out, (light, torch));
        let mut posed = pose(m, time, alpha as f32);
        aquatic::track_eye(m, camera, &mut posed);
        if matches!(m.kind, MobKind::Pig | MobKind::Strider) {
            mounts::equipment(m, &mut posed);
        }
        let model_scale = animals::model_scale(m);
        // v1.0 gap track 6d: the allay's and the copper golem's items, as
        // their `ItemInHandLayer`s hold them.
        let grip_light = (f32::from(light[0]) / 255.0, f32::from(torch) / 255.0);
        allay::held(m, &posed, origin, body, scale * model_scale, alpha as f32, grip_light, out);
        copper_golem::cargo(m, &posed, origin, body, scale * model_scale, grip_light, out);
        // v1.0 R2: Invisibility hides the body (`LivingEntityRenderer.
        // isBodyVisible`); the eyes layers (`EyesLayer`: spiders' and
        // endermen's) draw anyway, as do the armor and held items drawn
        // after the body.
        // v1.2 Track 7: `IllusionerRenderer.isBodyVisible` is always true.
        let invisible =
            m.effects.has(crate::simulation::effects::Effect::Invisibility) && m.kind != MobKind::Illusioner;
        // v1.1 Track 3: an invisible glowing mob's hidden body still
        // outlines (into the outline geometry alone).
        let outlined = m.effects.glowing() && m.alive();
        for (pi, p) in posed.iter().enumerate() {
            let rot = body * p.rot;
            let xf = |v: Vec3| origin + body * ((p.pivot + p.rot * (p.stretch * v)) * model_scale) * scale / 16.0;
            // v0.18 Track 6: the part's map and shades, once for all its boxes.
            let frame = (!out.flat).then(|| BoxFrame::new(&xf, rot));
            // Endermen eyes and blazes glow at full brightness.
            let glow = std::ptr::eq(p.boxes, ENDERMAN_EYES)
                || std::ptr::eq(p.boxes, MAGMA_GLOW)
                || matches!(m.kind, MobKind::Blaze | MobKind::GlowSquid);
            let light = if glow { [light[0], 0, light[2], 255] } else { light };
            for (ci, c) in p.boxes.iter().enumerate() {
                let hidden = invisible
                    && !std::ptr::eq(p.boxes, ENDERMAN_EYES)
                    && !(matches!(m.kind, MobKind::Spider | MobKind::CaveSpider) && c.color == SPIDER_EYES);
                if hidden && !outlined {
                    continue;
                }
                let mut cuboid = *c;
                animals::colour(m, &mut cuboid);
                mounts::colour(m, &mut cuboid);
                if m.is_baby() {
                    baby_rigs::colour(m, &mut cuboid);
                }
                if matches!(m.kind, MobKind::Stray | MobKind::Bogged) {
                    hostiles::colour(m, &mut cuboid);
                }
                passive::colour(m, &mut cuboid);
                if cuboid.pattern == 0
                    && !cuboid.translucent
                    && cuboid.noise >= 12
                    && let Some(p) = default_pattern(m.kind)
                {
                    cuboid = cuboid.with(p);
                }
                fox_model::colour(m, &mut cuboid);
                if matches!(m.kind, MobKind::Villager | MobKind::WanderingTrader | MobKind::ZombieVillager) {
                    villager_outfit::colour(m, &mut cuboid);
                }
                copper_golem::colour(m, &mut cuboid);
                new_mobs::colour(m, &mut cuboid);
                shulker::colour(m, &mut cuboid);
                if m.kind == MobKind::GlowSquid && c.color == [49, 71, 80] {
                    cuboid.color = [44, 161, 151];
                }
                // v0.18 Track 6: the glow squid's paler stripes.
                if m.kind == MobKind::GlowSquid && c.color == aquatic::SQUID_STRIPE {
                    cuboid.color = [118, 214, 200];
                }
                // v0.18 Track 6: each axolotl variant's own gill colour.
                if m.kind == MobKind::Axolotl && c.color == aquatic::AXOLOTL_GILL {
                    cuboid.color = aquatic::AXOLOTL_GILLS[m.aquatic.as_ref().map_or(0, |a| a.variant as usize) % 5];
                }
                if m.kind == MobKind::ElderGuardian && c.color == [105, 138, 129] {
                    cuboid.color = [173, 170, 146];
                }
                if m.kind == MobKind::TropicalFish && c.color == [245, 155, 45] {
                    const COLORS: [[u8; 3]; 12] = [
                        [245, 155, 45],
                        [89, 145, 225],
                        [207, 93, 171],
                        [185, 224, 100],
                        [232, 77, 58],
                        [134, 90, 199],
                        [94, 198, 205],
                        [244, 218, 74],
                        [168, 116, 72],
                        [238, 191, 204],
                        [80, 152, 112],
                        [225, 220, 198],
                    ];
                    cuboid.color = COLORS[m.aquatic.as_ref().map_or(0, |a| a.variant as usize) % 12];
                }
                if m.kind == MobKind::Axolotl && matches!(c.color, [237, 160, 184] | [243, 179, 198] | [235, 151, 183])
                {
                    cuboid.color = aquatic::AXOLOTL_BODIES[m.aquatic.as_ref().map_or(0, |a| a.variant as usize) % 5];
                }
                // v0.15 Track D: warm and cold chickens, cows and pigs take
                // their variant's original colouring.
                if super::animals::has_farm_variant(m.kind) {
                    cuboid.color = crate::content::farm_variant::tint(m.farm_variant(), cuboid.color);
                }
                if m.kind == MobKind::Sheep && c.color == WOOL {
                    cuboid.color = if m.sheared { SHEEP_SKIN } else { m.wool_color.sheep_rgb() };
                    if m.sheared {
                        cuboid.noise = 14;
                    }
                }
                let seed = (pi * 8 + ci) as f32;
                let hidden_from = hidden.then(|| out.glow_start().in_color(outline));
                // v1.2 Track 10: a textured box of a part with a skin
                // draws from the mob atlas.
                if let Some(tex) = c.tex.as_ref().filter(|_| !p.skin.is_none()) {
                    let own;
                    let frame = match &frame {
                        Some(f) => f,
                        None => {
                            own = BoxFrame::new(&xf, rot);
                            &own
                        }
                    };
                    skins::push(out, &cuboid, tex, p.skin, frame, (light, torch), tint);
                    if let Some(mark) = hidden_from {
                        out.glow_only(mark);
                    }
                    continue;
                }
                match &frame {
                    Some(frame) if !cuboid.translucent => push_framed(out, &cuboid, frame, (light, torch), tint, seed),
                    _ => push_cuboid(out, &cuboid, &xf, rot, (light, torch), tint, seed),
                }
                if let Some(mark) = hidden_from {
                    out.glow_only(mark);
                }
            }
        }
        // Zombie villagers wear their armor on `ZombieVillagerModel`'s
        // humanoid parts (v1.0 gap Track 7e: the adult). Zombified piglins
        // wear it as piglins do (`ZOMBIFIED_PIGLIN_ARMOR`).
        // v1.2 Track 6: wither skeletons too (`AbstractSkeletonRenderer` is a
        // `HumanoidMobRenderer` with its armor and head layers).
        if m.kind.is_zombie()
            || m.kind.is_bow_skeleton()
            || m.kind == MobKind::WitherSkeleton
            || m.kind == MobKind::Piglin
            || m.kind == MobKind::ZombifiedPiglin
        {
            let worn = m.equipment.worn();
            if let Some(armor) = m.is_baby().then(|| babies::baby_armor(m.kind, &posed)).flatten() {
                // v1.0 second gap round R6c: Java's baby armor mesh and its
                // `humanoid_baby` sheets.
                super::player_model::draw_baby_armor(out, &armor.slots(), &worn, origin, body, scale, (light, torch));
            } else if m.kind == MobKind::ZombieVillager {
                let limbs = villager_outfit::zombie_villager_armor(&posed);
                super::player_model::draw_armor(out, &limbs, &worn, origin, body, scale, (light, torch));
            } else {
                let limbs = humanoid_armor(&posed);
                super::player_model::draw_armor(out, &limbs, &worn, origin, body, scale, (light, torch));
            }
            // v1.1 Track 5 + v1.3 Track 1 (PRO-06): `CustomHeadLayer` draws a
            // worn head or skull on both adults and babies (`HumanoidMobRenderer`,
            // piglins' and zombie villagers' own transforms).
            if let Some(stack) = worn_head::worn_skull(m.equipment.get(crate::entity::equipment::Slot::Head).copied()) {
                let head = if m.is_baby() {
                    let p = posed[5];
                    (p.pivot, p.rot)
                } else if m.kind == MobKind::ZombieVillager {
                    let h = villager_outfit::zombie_villager_armor(&posed)[0];
                    (h.pivot, h.rot)
                } else {
                    let h = humanoid_armor(&posed)[0];
                    (h.pivot, h.rot)
                };
                let t = if matches!(m.kind, MobKind::Piglin | MobKind::ZombifiedPiglin) {
                    worn_head::Transforms::PIGLIN
                } else if m.kind == MobKind::ZombieVillager {
                    worn_head::Transforms::VILLAGER
                } else {
                    worn_head::Transforms::DEFAULT
                };
                let lit = (f32::from(light[0]) / 255.0, f32::from(torch) / 255.0);
                worn_head::draw(out, head.0, head.1, stack, origin, body, scale, lit, t);
            }
        }
        if let Some(stack) = held_stack(m) {
            if m.is_baby() && babies::has_model(m.kind) {
                // A baby's hand holds the item at Java's baby scale.
                let k = babies::BODY_ARMOR;
                let arm = Part { pivot: posed[4].pivot / k, ..posed[4] };
                draw_held(out, &arm, stack, origin, body, scale * k, (light, torch), true);
            } else {
                draw_held(out, &posed[4], stack, origin, body, scale, (light, torch), false);
            }
        }
        // R13b: `IllagerRenderer`'s `CustomHeadLayer`: a banner on the head
        // (a captain's ominous banner).
        if matches!(m.kind, MobKind::Pillager | MobKind::Vindicator | MobKind::Evoker | MobKind::Illusioner)
            && let Some(stack) = captain_banner::worn_banner(m)
        {
            captain_banner::draw(out, &posed[5], stack, origin, body, scale, (light, torch));
        }
        // v1.2 Track 6 + v1.3 Track 1 (PRO-06): `CustomHeadLayer` draws a worn
        // head or skull on an illager's head part, on a villager's (adult or
        // baby, `VillagerRenderer.CUSTOM_HEAD_TRANSFORMS`) or wandering
        // trader's (`Transforms.DEFAULT`), and on a copper golem
        // (`CopperGolemModel.translateToHead`).
        let villager_like = matches!(m.kind, MobKind::Villager | MobKind::WanderingTrader);
        if (villager_like
            || matches!(
                m.kind,
                MobKind::Pillager | MobKind::Vindicator | MobKind::Evoker | MobKind::Illusioner | MobKind::CopperGolem
            ))
            && let Some(stack) = worn_head::worn_skull(m.equipment.get(crate::entity::equipment::Slot::Head).copied())
        {
            let head = if m.kind == MobKind::CopperGolem {
                posed.get(1).copied()
            } else if m.kind == MobKind::Villager && m.is_baby() {
                posed.get(babies::CHILD_HEAD_PART).copied()
            } else if villager_like {
                posed.get(villager_outfit::HEAD).copied()
            } else {
                posed.get(5).copied()
            };
            if let Some(head) = head {
                let t = match m.kind {
                    MobKind::Villager => worn_head::Transforms::VILLAGER,
                    MobKind::CopperGolem => worn_head::Transforms::COPPER_GOLEM,
                    _ => worn_head::Transforms::DEFAULT,
                };
                let lit = (f32::from(light[0]) / 255.0, f32::from(torch) / 255.0);
                worn_head::draw(out, head.pivot, head.rot, stack, origin, body, scale, lit, t);
            }
        }
        // v1.0 gap Track 7e: `CrossedArmsItemLayer`, the shown trade held up
        // in front of the folded arms (a child's `arms` part sits at Java's
        // y 17.5, unturned).
        if let Some(stack) = villager_outfit::crossed_arms_stack(m) {
            let arms =
                if m.is_baby() { part(&[], [0.0, 6.5, 0.0], Quat::IDENTITY) } else { posed[villager_outfit::ARMS] };
            villager_outfit::crossed_arms_item(out, stack, &arms, origin, body, scale, (light, torch));
        }
        // v1.10 Track 3: `IronGolemFlowerLayer`, the poppy it offers.
        if m.kind == MobKind::IronGolem && m.offer_flower_tick() > 0 {
            golem_flower(&posed[4], origin, body, scale, (light, torch), out);
        }
        // v1.0 gap Track 7f: `FoxHeldItemLayer`, the item in the fox's mouth.
        if m.kind == MobKind::Fox
            && let Some(stack) = m.main_hand()
        {
            fox_model::held_item(out, m, stack, &posed[0], origin, body, scale, (light, torch), alpha as f32);
        }
        if m.kind == MobKind::SulfurCube {
            // v1.3 Track 1 (PRO-06): `SulfurCubeRenderer`'s `CustomHeadLayer`
            // draws a contained skull (`body` armor slot, or `head` slot)
            // inside the jelly shell with `CUSTOM_HEAD_TRANSFORMS`.
            if let Some(stack) = worn_head::worn_skull(
                m.sulfur_body().copied().or_else(|| m.equipment.get(crate::entity::equipment::Slot::Head).copied()),
            ) {
                let lit = (f32::from(light[0]) / 255.0, f32::from(torch) / 255.0);
                // Fit the 8-pixel skull inside the 7.84-pixel jelly shell
                // (matching `sulfur_block`'s 5.8-pixel interior, centered at y 3.92).
                const SHELL_FIT: f32 = 0.725;
                let pivot_y = 10.0 + 1.02 / (worn_head::Transforms::SULFUR_CUBE.vertical_scale * SHELL_FIT);
                worn_head::draw(
                    out,
                    Vec3::new(0.0, pivot_y, 0.0),
                    Quat::IDENTITY,
                    stack,
                    origin,
                    body,
                    scale * SHELL_FIT,
                    lit,
                    worn_head::Transforms::SULFUR_CUBE,
                );
            } else {
                new_mobs::sulfur_block(m, origin, body, scale, (light, torch), out);
            }
        }
        // v1.0 second gap round R12d: `CarriedBlockLayer`.
        if m.kind == MobKind::Enderman
            && let Some(block) = m.carried_block
        {
            carried_block(block, origin, body, scale, (light, torch), out);
        }
        // v1.0 gap Track 8d: `displayFireAnimation` submits Java's flame
        // over the mob's box (it replaces rising cubes and an orange tint).
        if m.burning {
            let sky = (m.sky_light.clamp(0.0, 1.0) * 255.0) as u8;
            flame::flame(out, rel, (shape.half_width as f32 * 2.0, shape.height as f32), forward, sky, time);
        }
        out.glow_end(glow, m.effects.glowing() && m.alive());
    }
    drawn
}

/// MOB-02d: the main-hand item drawn in the weapon hand (the `x = 5` arm
/// of the humanoid models) of the mobs whose models don't carry their own
/// weapon: zombies, husks and drowned, skeletons, strays and bogged
/// holding something other than their bow, illagers and vexes when
/// `ItemInHandLayer` shows it, and piglins holding a weapon their arm
/// models don't carry (R12c).
fn held_stack(m: &Mob) -> Option<crate::inventory::Stack> {
    let stack = m.main_hand()?;
    let shown = match m.kind {
        // v1.0 gap Track 7e: the zombie villager is a humanoid too
        // (`HumanoidMobRenderer`'s `ItemInHandLayer`).
        MobKind::Zombie | MobKind::Husk | MobKind::Drowned | MobKind::Frostbite | MobKind::ZombieVillager => true,
        k if k.is_bow_skeleton() => stack.item != crate::item::Item::BOW,
        MobKind::Pillager | MobKind::Vindicator | MobKind::Evoker | MobKind::Illusioner | MobKind::Vex => {
            illager::shows_item(m)
        }
        // v1.0 second gap round R12c: the piglin models' right arms carry
        // the golden sword, axe and spear and the crossbow; any other weapon
        // a piglin picked up (and a zombified piglin kept) is drawn in that
        // hand as `PiglinRenderer`'s `ItemInHandLayer` draws it.
        MobKind::Piglin => super::nether::Weapon::of(stack.item) == super::nether::Weapon::Other,
        // The zombified piglin's arm follows the weapon type it kept.
        MobKind::ZombifiedPiglin => m.held == Some(super::nether::Weapon::Other),
        _ => false,
    };
    shown.then_some(stack)
}

/// `ItemInHandLayer`'s right grip on `arm`, the stack's model with its
/// third-person display transform (v1.0 gap track 6c; it was a small cube
/// or a flat icon), drawn by the renderer's item model pass. A baby's model
/// takes Java's baby offset.
#[allow(clippy::too_many_arguments)]
fn draw_held(
    out: &mut EntityMesh,
    arm: &Part,
    stack: crate::inventory::Stack,
    origin: Vec3,
    body: Quat,
    scale: f32,
    light: ([u8; 4], u8),
    baby: bool,
) {
    let hand = super::player_model::third_person_hand(arm.pivot, arm.rot, origin, body, scale, baby);
    let light = (f32::from(light.0[0]) / 255.0, f32::from(light.1) / 255.0);
    // v1.8 Track 3: a mob's right hand, for a resource pack's item models.
    let view = crate::resource_pack::models::View::new(
        crate::resource_pack::models::DisplayContext::ThirdPersonRightHand,
        crate::resource_pack::models::Holder::Living,
    );
    out.push_held(super::player_model::held_item(stack, hand, light, None, None, None, view));
}

/// Arrows, pointing along their flight. v1.0 gap Track 8c: a burning one
/// (Flame, fire, lava, a perched dragon's scales) carries Java's flame
/// ([`flame::flame`]) over its 0.5 by 0.5 box, seen along `forward`.
pub fn build_arrows(arrows: &[Arrow], camera: DVec3, forward: Vec3, time: f32, alpha: f64, out: &mut EntityMesh) {
    for a in arrows {
        let rel = (a.previous_pos.lerp(a.pos, alpha) - camera).as_vec3();
        if a.burning() {
            flame::flame(out, rel, (0.5, 0.5), forward, 230, time);
        }
        let rot = Quat::from_rotation_arc(Vec3::Z, a.dir.normalize_or(Vec3::Z));
        // Stuck arrows sit with the tip buried.
        let origin = if a.is_stuck() { rel - a.dir * 0.2 } else { rel };
        for (i, c) in ARROW.iter().enumerate() {
            let mut c = *c;
            if i == 1 {
                if a.spectral {
                    // v0.15 Track D: a glowstone-gold spectral head.
                    c.color = [246, 206, 72];
                } else if let Some(colour) = a.tip_colour() {
                    // v1.1 Track 3: the contents' colour, a mob's custom
                    // effect's too.
                    c.color = colour;
                } else if a.tipped {
                    c.color = [162, 99, 181];
                }
            }
            push_cuboid(out, &c, &|v: Vec3| origin + rot * v / 16.0, rot, ([230, 0, 0, 0], 0), (FIRE, 0.0), i as f32);
        }
    }
}

/// Original thrown-trident model, pointing along +Z: a teal shaft, a
/// crossbar and three prongs; a glinting (enchanted) trident is brighter.
const TRIDENT: &[Cuboid] = &[
    cube([-0.5, -0.5, -12.0], [0.5, 0.5, 6.0], [58, 116, 108], 10),
    cube([-2.5, -0.5, 6.0], [2.5, 0.5, 7.0], [96, 182, 168], 6),
    cube([-0.5, -0.5, 7.0], [0.5, 0.5, 12.0], [110, 200, 186], 6),
    cube([-2.5, -0.5, 7.0], [-1.5, 0.5, 10.5], [110, 200, 186], 6),
    cube([1.5, -0.5, 7.0], [2.5, 0.5, 10.5], [110, 200, 186], 6),
];

/// Thrown tridents (v0.16): stuck ones sit with their prongs buried.
pub use illager::build_fangs;

/// v1.0 gap Track 8c: a burning trident carries Java's flame over its 0.5
/// by 0.5 box too.
pub fn build_tridents(
    tridents: &[super::trident::Trident],
    camera: DVec3,
    forward: Vec3,
    time: f32,
    alpha: f64,
    out: &mut EntityMesh,
) {
    for t in tridents {
        let rel = (t.previous_pos.lerp(t.pos, alpha) - camera).as_vec3();
        if t.burning() {
            flame::flame(out, rel, (0.5, 0.5), forward, 230, time);
        }
        let dir = t.dir.normalize_or(Vec3::Z);
        let rot = Quat::from_rotation_arc(Vec3::Z, dir);
        let origin = if t.in_ground { rel - dir * 0.45 } else { rel + Vec3::Y * 0.25 };
        for (i, c) in TRIDENT.iter().enumerate() {
            let mut c = *c;
            if t.foil() {
                c.color = c.color.map(|v| v.saturating_add(40));
            }
            push_cuboid(out, &c, &|v: Vec3| origin + rot * v / 16.0, rot, ([230, 0, 0, 0], 0), (FIRE, 0.0), i as f32);
        }
    }
}

/// Thrown snowballs and eggs: small cubes that tumble with no facing.
pub fn build_thrown(thrown: &[super::thrown::Thrown], camera: DVec3, alpha: f64, out: &mut EntityMesh) {
    for t in thrown {
        let rel = (t.previous_pos.lerp(t.pos, alpha) - camera).as_vec3();
        let (color, size) = match t.kind {
            super::thrown::Kind::Snowball => ([245, 245, 250], 2.0),
            super::thrown::Kind::Egg => ([236, 224, 196], 2.2),
            super::thrown::Kind::LlamaSpit => ([235, 238, 228], 1.5),
            super::thrown::Kind::WindCharge => ([200, 224, 240], 2.4),
            super::thrown::Kind::BreezeWindCharge => ([170, 200, 236], 3.0),
            super::thrown::Kind::ExperienceBottle => ([96, 186, 168], 2.4),
            super::thrown::Kind::BlueEgg => (crate::content::farm_variant::BLUE_SHELL, 2.2),
            super::thrown::Kind::BrownEgg => (crate::content::farm_variant::BROWN_SHELL, 2.2),
            // v1.9 Track 3: the ice ball's pale blue.
            super::thrown::Kind::IceBall => ([170, 214, 242], 2.0),
        };
        let c = cube([-size, -size, -size], [size, size, size], color, 16);
        push_cuboid(out, &c, &|v: Vec3| rel + v / 16.0, Quat::IDENTITY, ([230, 0, 0, 0], 0), (FIRE, 0.0), 0.0);
    }
}

/// A fishing bobber: a white float with a red tip. It dips while a fish bites.
pub fn build_bobbers(bobbers: &[super::bobber::Bobber], camera: DVec3, alpha: f64, out: &mut EntityMesh) {
    for b in bobbers {
        let mut rel = (b.previous_pos.lerp(b.pos, alpha) - camera).as_vec3();
        if b.biting {
            rel.y -= 0.25;
        }
        let body = cube([-1.2, -1.2, -1.2], [1.2, 0.4, 1.2], [236, 236, 232], 12);
        let tip = cube([-0.7, 0.4, -0.7], [0.7, 1.5, 0.7], [176, 40, 36], 8);
        for (i, c) in [&body, &tip].into_iter().enumerate() {
            push_cuboid(out, c, &|v: Vec3| rel + v / 16.0, Quat::IDENTITY, ([230, 0, 0, 0], 0), (FIRE, 0.0), i as f32);
        }
    }
}

/// Thrown ender pearls: small dark teal cubes with a pale glint.
pub fn build_pearls(pearls: &[super::pearl::Pearl], camera: DVec3, alpha: f64, out: &mut EntityMesh) {
    const PEARL: &[Cuboid] = &[
        cube([-1.5, -1.5, -1.5], [1.5, 1.5, 1.5], [20, 92, 80], 20),
        cube([-1.6, 0.4, -1.6], [-0.4, 1.6, -0.4], [120, 220, 190], 0),
    ];
    for p in pearls {
        let rel = (p.previous_pos.lerp(p.pos, alpha) - camera).as_vec3();
        for (i, c) in PEARL.iter().enumerate() {
            push_cuboid(out, c, &|v: Vec3| rel + v / 16.0, Quat::IDENTITY, ([230, 0, 0, 0], 0), (FIRE, 0.0), i as f32);
        }
    }
}

/// v0.16 Track B: firework rockets in flight (`FireworkEntityRenderer`
/// draws the item; this is an original stand-in): a red-banded paper tube
/// with a grey cap, nose along the flight. Held rockets aren't drawn.
pub fn build_fireworks(rockets: &[super::firework::Rocket], camera: DVec3, alpha: f64, out: &mut EntityMesh) {
    const ROCKET: &[Cuboid] = &[
        cube([-1.0, -3.0, -1.0], [1.0, 3.0, 1.0], [226, 220, 204], 10),
        cube([-1.1, -0.6, -1.1], [1.1, 0.6, 1.1], [190, 50, 42], 6),
        cube([-0.9, 3.0, -0.9], [0.9, 4.0, 0.9], [120, 120, 128], 6),
        cube([-0.3, -4.2, -0.3], [0.3, -3.0, 0.3], [70, 58, 44], 0),
    ];
    for r in rockets.iter().filter(|r| r.attached.is_none()) {
        let rel = (r.previous_pos.lerp(r.pos, alpha) - camera).as_vec3();
        let turn = Quat::from_rotation_arc(Vec3::Y, r.heading());
        for (i, c) in ROCKET.iter().enumerate() {
            push_cuboid(out, c, &|v: Vec3| rel + turn * v / 16.0, turn, ([230, 0, 0, 0], 0), (FIRE, 0.0), i as f32);
        }
    }
}

/// Thrown splash potions: a small tumbling flask tinted like its liquid.
pub fn build_potions(potions: &[super::potion::ThrownPotion], camera: DVec3, alpha: f64, out: &mut EntityMesh) {
    for p in potions {
        let rel = (p.previous_pos.lerp(p.pos, alpha) - camera).as_vec3();
        let colour = p.potion.colour();
        let flask = [
            cube([-2.0, -2.0, -2.0], [2.0, 2.0, 2.0], colour, 16),
            cube([-1.0, 2.0, -1.0], [1.0, 3.5, 1.0], [150, 150, 158], 8),
            cube([-0.8, 3.5, -0.8], [0.8, 4.3, 0.8], [140, 98, 58], 8),
        ];
        let spin = Quat::from_rotation_z(p.pos.x as f32 * 2.0) * Quat::from_rotation_x(p.pos.z as f32 * 2.0);
        for (i, c) in flask.iter().enumerate() {
            push_cuboid(out, c, &|v: Vec3| rel + spin * v / 16.0, spin, ([230, 0, 0, 0], 0), (FIRE, 0.0), i as f32);
        }
    }
}

/// Thrown eyes of ender: a green pearl with a dark pupil, spinning slowly
/// and glowing faintly so it can be followed at night.
pub fn build_eyes(eyes: &[super::eye::EnderEye], camera: DVec3, time: f32, alpha: f64, out: &mut EntityMesh) {
    const EYE: &[Cuboid] = &[
        cube([-1.5, -1.5, -1.5], [1.5, 1.5, 1.5], [70, 160, 110], 20),
        cube([-0.5, -1.0, -1.6], [0.5, 1.0, 1.6], [16, 36, 26], 0),
    ];
    let rot = Quat::from_rotation_y(time * 3.0);
    for e in eyes {
        let rel = (e.previous_pos.lerp(e.pos, alpha) - camera).as_vec3();
        for (i, c) in EYE.iter().enumerate() {
            push_cuboid(out, c, &|v: Vec3| rel + rot * v / 16.0, rot, ([230, 0, 0, 60], 0), (FIRE, 0.0), i as f32);
        }
    }
}

/// Blaze fireballs: a glowing orange cube around a yellow core, tumbling.
pub use shulker::build_shulker_bullets;

pub fn build_fireballs(
    fireballs: &[super::fireball::Fireball],
    camera: DVec3,
    time: f32,
    alpha: f64,
    out: &mut EntityMesh,
) {
    const BALL: &[Cuboid] = &[
        cube([-2.5, -2.5, -2.5], [2.5, 2.5, 2.5], [250, 120, 20], 60),
        cube([-3.0, -1.5, -1.5], [3.0, 1.5, 1.5], [255, 220, 90], 30),
    ];
    for (i, f) in fireballs.iter().enumerate() {
        let rel = (f.previous_pos.lerp(f.pos, alpha) - camera).as_vec3();
        let rot = Quat::from_rotation_arc(Vec3::X, f.heading().normalize_or(Vec3::X))
            * Quat::from_rotation_x(time * 9.0 + i as f32);
        let scale = if f.is_large() { 3.0 } else { 1.0 };
        for (j, c) in BALL.iter().enumerate() {
            push_cuboid(
                out,
                c,
                &|v: Vec3| rel + rot * v * scale / 16.0,
                rot,
                ([255, 255, 0, 255], 0),
                (FIRE, 0.0),
                j as f32,
            );
        }
    }
}

/// Explosion smoke: grey cubes that swell, then shrink as they fade.
pub fn build_puffs(puffs: &[Puff], camera: DVec3, alpha: f64, out: &mut EntityMesh) {
    for (i, p) in puffs.iter().enumerate() {
        let t = p.age / p.life;
        let size = p.size * 16.0 * (t * 4.0).min(1.0) * (1.0 - t);
        let grey = (230.0 - 120.0 * t) as u8;
        let c = Cuboid {
            min: [-size / 2.0; 3],
            max: [size / 2.0; 3],
            color: [grey; 3],
            noise: 30,
            translucent: false,
            pattern: 0,
            tex: None,
        };
        let rel = (p.previous_pos.lerp(p.pos, alpha) - camera).as_vec3();
        // Emissive while hot, so the flash reads at night too.
        let glow = ((1.0 - t * 3.0).max(0.0) * 255.0) as u8;
        push_cuboid(
            out,
            &c,
            &|v: Vec3| rel + v / 16.0,
            Quat::IDENTITY,
            ([255, 255, 0, glow], 0),
            (FIRE, 0.0),
            i as f32,
        );
    }
}

/// Experience orbs: small glowing cubes, bigger for bigger values, that
/// shimmer between yellow and green like Java's tinted sprites.
pub fn build_orbs(
    orbs: &[XpOrb],
    camera: DVec3,
    view: &super::draw_distance::DrawDistance,
    time: f32,
    alpha: f64,
    out: &mut EntityMesh,
) {
    // `EntityTypes.EXPERIENCE_ORB`: 0.5 x 0.5, tracked within 6 chunks.
    let size = super::draw_distance::box_size(0.5, 0.5, 0.5);
    for (i, o) in orbs.iter().enumerate() {
        let pos = o.previous_pos.lerp(o.pos, alpha);
        if !view.entity(pos, pos - camera, size, 6, 0.5) {
            continue;
        }
        // Java's sprites span about 4 to 12 texels at 0.3 scale; in model
        // units (1/16 block) that's roughly 1.2 to 3.6.
        let size = 1.2 + 0.24 * experience::orb_icon(o.value) as f32;
        // Java's colour: red follows a sine, green stays full.
        let h = time * 10.0 + o.phase;
        let red = ((h.sin() + 1.0) * 0.5 * 200.0 + 55.0) as u8;
        let c = Cuboid {
            min: [-size / 2.0; 3],
            max: [size / 2.0; 3],
            color: [red, 255, 40],
            noise: 40,
            translucent: false,
            pattern: 0,
            tex: None,
        };
        // Bob a little above the ground, and spin.
        let lift = 0.15 + 0.03 * (time * 3.0 + o.phase).sin();
        let rel = (pos - camera).as_vec3() + Vec3::Y * lift;
        let rot = Quat::from_rotation_y(time * 2.0 + o.phase);
        push_cuboid(
            out,
            &c,
            &|v: Vec3| rel + rot * (v / 16.0),
            rot,
            ([255, 255, 0, 220], 0),
            ([0.0; 3], 0.0),
            i as f32,
        );
    }
}

const FIRE: [f32; 3] = [255.0, 120.0, 30.0];

/// Standard humanoid boxes on this mob's pivots, so armor follows the pose
/// and inflates like HumanoidArmorLayer rather than the thin bone mesh.
fn humanoid_armor(parts: &[Part]) -> [super::player_model::Limb; 6] {
    let box_at = |p: &Part, min: [f32; 3], max: [f32; 3], uv: [f32; 2]| super::player_model::Limb {
        pivot: p.pivot,
        rot: p.rot,
        min,
        max,
        uv,
    };
    let arm = |p: &Part, uv: [f32; 2]| box_at(p, [-2.0, -10.0, -2.0], [2.0, 2.0, 2.0], uv);
    let leg = |p: &Part, uv: [f32; 2]| box_at(p, [-2.0, -12.0, -2.0], [2.0, 0.0, 2.0], uv);
    [
        box_at(&parts[5], [-4.0, 0.0, -4.0], [4.0, 8.0, 4.0], [0.0, 0.0]),
        box_at(&parts[0], [-4.0, 12.0, -2.0], [4.0, 24.0, 2.0], [16.0, 16.0]),
        // v1.0 gap Track 7b: parts 4 and 2 are the right arm and leg.
        arm(&parts[4], [40.0, 16.0]),
        arm(&parts[3], [32.0, 48.0]),
        leg(&parts[2], [0.0, 16.0]),
        leg(&parts[1], [16.0, 48.0]),
    ]
}

pub(super) fn build_minecarts(
    carts: &[super::minecart::Minecart],
    camera: DVec3,
    view: &super::draw_distance::DrawDistance,
    alpha: f64,
    out: &mut EntityMesh,
) {
    for cart in carts {
        let pos = cart.previous_pos.lerp(cart.pos, alpha);
        // `EntityTypes`: minecarts are 0.98 x 0.7 and tracked within 8
        // chunks; the cushion is 1 x 0.25 and tracked within 10.
        let (size, tracking) = if cart.kind.cushion().is_some() {
            (super::draw_distance::box_size(1.0, 0.25, 1.0), 10)
        } else {
            (super::draw_distance::box_size(0.98, 0.7, 0.98), 8)
        };
        if !view.entity(pos, pos - camera, size, tracking, 1.0) {
            continue;
        }
        let rel = (pos - camera).as_vec3();
        let rot = Quat::from_rotation_y(std::f32::consts::FRAC_PI_2 - cart.yaw);
        let xf = |p: Vec3| rel + rot * (p / 16.0);
        let light = ([220, 255, 0, 0], 160);
        if let Some(colour) = cart.kind.cushion() {
            // `CushionModel`: one 16 x 4 x 16 box filling its entity box,
            // lit by the world at its cell (v1.3 Track 4, BLD-01d).
            let cushion_light = (
                [(cart.sky_light.clamp(0.0, 1.0) * 255.0) as u8, 255, 0, 0],
                (cart.block_light.clamp(0.0, 1.0) * 255.0) as u8,
            );
            let rgb = crate::color::DyeColor::ALL[colour as usize].rgb();
            let pad = cube([-8., 0., -8.], [8., 4., 8.], rgb, 16);
            push_cuboid(out, &pad, &xf, rot, cushion_light, ([0.; 3], 0.), cart.id as f32);
            continue;
        }
        if let Some((wood, chest)) = cart.kind.boat() {
            // v1.0 second gap round R15 (ENV-01a): `AbstractBoatRenderer`'s
            // bubble-column wobble, about Java's unnormalised (1, 0, 1) axis
            // through 0.375 up (the yaw turned by 180 degrees from the game's
            // model frame, so the axis reads (-1, 0, -1) here). JOML's
            // `setAngleAxis` doesn't normalise, so the pose also scales by the
            // quaternion's squared length.
            let angle = cart.bubble_angle(alpha as f32);
            let wobble = (angle != 0.0 && !cart.boat.eye_under).then(|| {
                let (s, c) = (angle.to_radians() * 0.5).sin_cos();
                let raw = glam::Vec4::new(-s, 0.0, -s, c);
                let len2 = raw.length_squared();
                (Quat::from_vec4(raw / len2.sqrt()), len2)
            });
            let centre = Vec3::new(0.0, 0.375, 0.0);
            let xf_boat = move |p: Vec3| match wobble {
                Some((q, scale)) => rel + rot * (centre + q * (p / 16.0 - centre) * scale),
                None => rel + rot * (p / 16.0),
            };
            let rot = wobble.map_or(rot, |(q, _)| rot * q);
            let xf = &xf_boat;
            let colors = [
                [162, 130, 79],
                [104, 78, 46],
                [214, 204, 153],
                [166, 119, 83],
                [176, 91, 53],
                [66, 43, 20],
                [118, 56, 48],
                [226, 174, 174],
                [228, 218, 214],
                [196, 176, 82],
                // v0.16 Track D: poplar.
                [196, 188, 166],
            ];
            let color = colors[wood as usize];
            let boxes = [
                ([-8., 0., -14.], [8., 3., 14.]),
                ([-10., 3., -14.], [-8., 9., 14.]),
                ([8., 3., -14.], [10., 9., 14.]),
                ([-8., 3., -14.], [8., 9., -12.]),
                ([-8., 3., 12.], [8., 9., 14.]),
            ];
            for &(min, max) in &boxes[..if wood == 9 { 1 } else { 5 }] {
                push_cuboid(out, &cube(min, max, color, 20), &xf, rot, light, ([0.; 3], 0.), cart.id as f32);
            }
            for side in [-1., 1.] {
                let paddle_rot = Quat::from_rotation_z(side * (0.4 + cart.paddle.sin() * 0.35));
                let pivot = Vec3::new(side * 9., 7., 0.);
                let paddle_xf = |p: Vec3| xf(pivot + paddle_rot * p);
                for (min, max) in [([0., -12., -1.], [1., 3., 1.]), ([-2., -15., -2.], [3., -10., 2.])] {
                    push_cuboid(
                        out,
                        &cube(min, max, color, 16),
                        &paddle_xf,
                        rot * paddle_rot,
                        light,
                        ([0.; 3], 0.),
                        cart.id as f32,
                    );
                }
            }
            if chest {
                push_cuboid(
                    out,
                    &cube([-6., 3., -10.], [6., 15., 2.], [135, 88, 40], 16),
                    &xf,
                    rot,
                    light,
                    ([0.; 3], 0.),
                    cart.id as f32,
                );
            }
            // R11b: a led boat's rope, from `AbstractBoat.getLeashOffset`
            // (0.88 of its height up, 0.64 of its width ahead) to its holder.
            if let Some(anchor) = cart.leash_pos {
                let a = xf(Vec3::new(0.0, 0.88 * 9.0, 0.64 * 22.0));
                let knot = matches!(cart.leash, Some(super::leash::Leash::Fence(_)));
                labels::rope(out, a, (anchor - camera).as_vec3(), knot, light.0, light.1);
            }
            continue;
        }
        for (min, max) in [
            ([-7.0, 0.0, -9.0], [7.0, 2.0, 9.0]),
            ([-8.0, 2.0, -10.0], [-6.0, 9.0, 10.0]),
            ([6.0, 2.0, -10.0], [8.0, 9.0, 10.0]),
            ([-6.0, 2.0, -10.0], [6.0, 9.0, -8.0]),
            ([-6.0, 2.0, 8.0], [6.0, 9.0, 10.0]),
        ] {
            let body = cube(min, max, [168, 168, 172], 24);
            push_cuboid(out, &body, &xf, rot, light, ([0.0; 3], 0.0), cart.id as f32);
        }
        cart_cargo(cart, rel, rot, light, out);
    }
}

/// v1.0 second gap round R12d: `CarriedBlockLayer.submit`: the enderman's
/// carried block drawn as its block model in its hands, placed in the
/// model's root frame (`LivingEntityRenderer`'s `scale(-1, -1, 1)` and
/// `translate(0, -1.501, 0)`): `translate(0, 0.6875, -0.75)`, 20 degrees
/// about x, 45 about y, `translate(0.25, 0.1875, 0.25)`, `scale(-0.5, -0.5,
/// 0.5)` and 90 degrees about y.
fn carried_block(
    block: crate::world::block::Block,
    origin: Vec3,
    body: Quat,
    scale: f32,
    light: ([u8; 4], u8),
    out: &mut EntityMesh,
) {
    use glam::Mat4;
    let root = Mat4::from_translation(origin)
        * Mat4::from_quat(body)
        * Mat4::from_scale(Vec3::splat(scale / 16.0))
        * Mat4::from_translation(Vec3::new(0.0, 1.501 * 16.0, 0.0))
        // Java's model frame: y down, z back, in blocks.
        * Mat4::from_rotation_x(PI)
        * Mat4::from_scale(Vec3::splat(16.0));
    let layer = Mat4::from_translation(Vec3::new(0.0, 0.6875, -0.75))
        * Mat4::from_rotation_x(20f32.to_radians())
        * Mat4::from_rotation_y(45f32.to_radians())
        * Mat4::from_translation(Vec3::new(0.25, 0.1875, 0.25))
        * Mat4::from_scale(Vec3::new(-0.5, -0.5, 0.5))
        * Mat4::from_rotation_y(90f32.to_radians());
    out.push_held(HeldItemModel {
        stack: crate::inventory::Stack::new(block, 1),
        transform: root * layer,
        sky_light: f32::from(light.0[0]) / 255.0,
        block_light: f32::from(light.1) / 255.0,
        block: Some(block),
        icon: None,
        tint: None,
        view: BLOCK_VIEW,
    });
}

/// v1.10 Track 3: `IronGolemFlowerLayer`: a poppy block in the right hand
/// while the golem offers it. Java places it from the arm's pivot by
/// `translate(-1.1875, 1.0625, -0.9375)`, `translate(0.5, 0.5, 0.5)`,
/// `scale(0.5)`, -90 degrees about x and `translate(-0.5, -0.5, -0.5)`:
/// centred on the arm's axis, 2.5 pixels from its hand end and 7 pixels in
/// front. This model's arm is shorter than Java's (18 pixels, pivoted at
/// its shoulder), so the same placement is taken from its own axis and
/// hand end; the turn is Java's.
fn golem_flower(arm: &Part, origin: Vec3, body: Quat, scale: f32, light: ([u8; 4], u8), out: &mut EntityMesh) {
    use glam::Mat4;
    // The hand end of `IRON_ARM`, below its pivot, and Java's 2.5 pixels back.
    const CENTRE_DOWN: f32 = 16.0 - 2.5;
    let hand = Mat4::from_translation(origin)
        * Mat4::from_quat(body)
        * Mat4::from_scale(Vec3::splat(scale / 16.0))
        * Mat4::from_translation(arm.pivot)
        * Mat4::from_quat(arm.rot)
        // Java's model frame: y down, z back, in blocks.
        * Mat4::from_rotation_x(PI)
        * Mat4::from_scale(Vec3::splat(16.0));
    let layer = Mat4::from_translation(Vec3::new(-0.5, CENTRE_DOWN / 16.0 - 0.5, -0.9375))
        * Mat4::from_translation(Vec3::splat(0.5))
        * Mat4::from_scale(Vec3::splat(0.5))
        * Mat4::from_rotation_x(-FRAC_PI_2)
        * Mat4::from_translation(Vec3::splat(-0.5));
    let block = crate::world::block::Block::POPPY;
    out.push_held(HeldItemModel {
        stack: crate::inventory::Stack::new(block, 1),
        transform: hand * layer,
        sky_light: f32::from(light.0[0]) / 255.0,
        block_light: f32::from(light.1) / 255.0,
        block: Some(block),
        icon: None,
        tint: None,
        view: BLOCK_VIEW,
    });
}

/// R11b: a cart's display block (`getDefaultDisplayBlockState`) drawn as its
/// textured block model, as `AbstractMinecartRenderer.submit` places it:
/// 0.375 up, scaled by 0.75, offset by `(getDisplayOffset() - 8) / 16`
/// (chests 8, hoppers 1, the others 6) and centred. The cart's frame is
/// Java's turned a quarter (its long axis is +Z here), which takes
/// `rotateDegrees(YP, 90)` with it, so the block keeps its own axes: the
/// chest and furnace face north (-Z), the furnace lit while it has fuel. A
/// TNT cart's block swells over the last 10 ticks of its fuse
/// (`TntRenderer.getSwellAmount`) and flashes white every other five ticks
/// (`isLit`), drawn as a white box.
fn cart_cargo(cart: &super::minecart::Minecart, rel: Vec3, rot: Quat, light: ([u8; 4], u8), out: &mut EntityMesh) {
    use super::minecart::CartKind;
    use crate::world::block::{Block, Facing};
    let (block, offset) = match cart.kind {
        CartKind::Chest => (Block::CHEST.with_facing(Facing::North), 8.0),
        CartKind::Hopper => (crate::world::redstone_blocks::HOPPER, 1.0),
        CartKind::Tnt => (Block::TNT, 6.0),
        // v1.5 Track 4: `getDefaultDisplayBlockState`, the command block.
        CartKind::CommandBlock => (crate::world::command_block::IMPULSE, 6.0),
        CartKind::Furnace => {
            (if cart.has_fuel() { Block::LIT_FURNACE } else { Block::FURNACE }.with_facing(Facing::North), 6.0)
        }
        CartKind::Rideable | CartKind::Boat { .. } | CartKind::Cushion { .. } => return,
    };
    let (swell, white) = match (cart.kind, cart.fuse) {
        (CartKind::Tnt, Some(fuse)) => {
            let g = (1.0 - f32::from(fuse) / 10.0).clamp(0.0, 1.0).powi(4);
            (g * 0.3, fuse / 5 % 2 == 0)
        }
        _ => (0.0, false),
    };
    let model = glam::Mat4::from_translation(rel)
        * glam::Mat4::from_quat(rot)
        * glam::Mat4::from_translation(Vec3::new(0.0, 0.375, 0.0))
        * glam::Mat4::from_scale(Vec3::splat(0.75))
        * glam::Mat4::from_translation(Vec3::new(-0.5 - swell * 0.5, (offset - 8.0) / 16.0, -0.5 - swell * 0.5))
        * glam::Mat4::from_scale(Vec3::splat(1.0 + swell));
    if white {
        // `submitWhiteSolidBlock` with `white`: the block's shape in white.
        let xf = |p: Vec3| model.transform_point3(p / 16.0);
        let box_ = cube([0.0; 3], [16.0; 3], [245, 245, 245], 16);
        push_cuboid(out, &box_, &xf, rot, light, ([0.0; 3], 0.0), cart.id as f32 + 1.0);
        return;
    }
    out.push_held(HeldItemModel {
        stack: crate::inventory::Stack::new(block, 1),
        transform: model,
        sky_light: f32::from(light.0[0]) / 255.0,
        block_light: f32::from(light.1) / 255.0,
        block: Some(block),
        icon: None,
        tint: None,
        view: BLOCK_VIEW,
    });
}

/// Appends one cuboid; `tint` blends its colour toward a colour by an amount.
/// `xf` must be affine (box space to camera-relative blocks) and `rot` its
/// rotation, for the face shading. A plain box becomes one [`BoxInstance`];
/// a translucent one, or any box of a flat mesh, becomes triangles.
pub(super) fn push_cuboid(
    out: &mut EntityMesh,
    c: &Cuboid,
    xf: &impl Fn(Vec3) -> Vec3,
    rot: Quat,
    (light, torch): ([u8; 4], u8),
    tint: ([f32; 3], f32),
    seed: f32,
) {
    if c.translucent {
        return push_cuboid_flat(out.translucent_mut(), c, xf, rot, (light, torch), tint, seed);
    }
    if out.flat {
        return push_cuboid_flat(&mut out.verts, c, xf, rot, (light, torch), tint, seed);
    }
    push_framed(out, c, &BoxFrame::new(xf, rot), (light, torch), tint, seed);
}

/// v0.18 Track 6: what every plain box of one part shares, its map to
/// camera-relative blocks and its faces' shades, worked out once per part
/// instead of once per box.
pub(super) struct BoxFrame {
    rows: [[f32; 4]; 3],
    shade: [u8; 6],
}

impl BoxFrame {
    pub(super) fn new(xf: &impl Fn(Vec3) -> Vec3, rot: Quat) -> Self {
        let origin = xf(Vec3::ZERO);
        let (x, y, z) = (xf(Vec3::X) - origin, xf(Vec3::Y) - origin, xf(Vec3::Z) - origin);
        let mut shade = [0; 6];
        for axis in 0..3 {
            let mut n = Vec3::ZERO;
            n[axis] = 1.0;
            // The -axis face's normal is exactly the negative of this one.
            let wn = rot * n;
            shade[axis * 2] = face_shade(-wn);
            shade[axis * 2 + 1] = face_shade(wn);
        }
        Self { rows: [[x.x, y.x, z.x, origin.x], [x.y, y.y, z.y, origin.y], [x.z, y.z, z.z, origin.z]], shade }
    }
}

/// One plain, opaque box of a part whose [`BoxFrame`] is `frame`, as an instance.
fn push_framed(
    out: &mut EntityMesh,
    c: &Cuboid,
    frame: &BoxFrame,
    (light, torch): ([u8; 4], u8),
    tint: ([f32; 3], f32),
    seed: f32,
) {
    let s = frame.shade;
    out.boxes.push(BoxInstance {
        rows: frame.rows,
        min: [c.min[0], c.min[1], c.min[2], seed * 7.0],
        max: [c.max[0], c.max[1], c.max[2], seed * 3.0],
        color: tinted(c, tint),
        light: [light[0], torch, light[2], light[3]],
        shade: [s[0], s[1], s[2], s[3], s[4], s[5], c.pattern, 0],
    });
}

/// A cuboid's colour blended toward `tint`, with its noise strength as alpha.
fn tinted(c: &Cuboid, (to, amount): ([f32; 3], f32)) -> [u8; 4] {
    let ch = |i: usize| (c.color[i] as f32 + (to[i] - c.color[i] as f32) * amount) as u8;
    [ch(0), ch(1), ch(2), c.noise]
}

/// The same directional shading as terrain faces, for a world-space normal.
fn face_shade(wn: Vec3) -> u8 {
    let shade = 0.8 * wn.x * wn.x + 0.68 * wn.z * wn.z + if wn.y > 0.0 { 1.0 } else { 0.55 } * wn.y * wn.y;
    (shade * 255.0) as u8
}

/// Appends one cuboid as 36 vertices: the form textured boxes are painted
/// in, and what the GPU expands a [`BoxInstance`] into.
pub(super) fn push_cuboid_flat(
    out: &mut Vec<EntityVertex>,
    c: &Cuboid,
    xf: &impl Fn(Vec3) -> Vec3,
    rot: Quat,
    (light, torch): ([u8; 4], u8),
    tint: ([f32; 3], f32),
    seed: f32,
) {
    let (min, max) = (Vec3::from_array(c.min), Vec3::from_array(c.max));
    let color = tinted(c, tint);
    for axis in 0..3 {
        let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
        for side in [false, true] {
            let mut n = Vec3::ZERO;
            n[axis] = if side { 1.0 } else { -1.0 };
            let mut l = light;
            l[1] = face_shade(rot * n);
            let offset = [seed * 7.0 + axis as f32 * 31.0 + side as u8 as f32 * 17.0, seed * 3.0];
            for (a, b) in corner_order(side) {
                let mut p = Vec3::ZERO;
                p[axis] = if side { max[axis] } else { min[axis] };
                p[u] = min[u] + (max[u] - min[u]) * a;
                p[v] = min[v] + (max[v] - min[v]) * b;
                out.push(EntityVertex {
                    pos: xf(p).to_array(),
                    uv: [p[u] + offset[0], p[v] + offset[1]],
                    color,
                    light: l,
                    torch: if c.translucent { [torch, 4, 0, 0] } else { pattern_torch(torch, c.pattern) },
                });
            }
        }
    }
}

pub use super::player_model::{Aim, PlayerAppearance, build_player};

/// A player's name tag above their head, as Java shows within 64 blocks (hidden while sneaking).
///
/// v1.5 Track 2: in its team's colour, and with the below-name objective's
/// line under it (`EntityRenderer.submitNameDisplay` lifts the name by
/// 9 × 1.15 font pixels).
pub fn build_player_name(
    player: &crate::player::Player,
    feet: DVec3,
    (name, color): (&str, [u8; 3]),
    below: Option<&str>,
    camera: DVec3,
    out: &mut EntityMesh,
) {
    let rel = (feet - camera).as_vec3();
    if player.sneaking || name.is_empty() || rel.length_squared() > 64.0 * 64.0 {
        return;
    }
    let toward = (rel + Vec3::Y * 2.1).normalize_or(Vec3::X);
    let mut at = rel + Vec3::Y * 2.1;
    if let Some(line) = below {
        labels::label_colored(line, at, toward, [255; 3], out);
        at += Vec3::Y * (9.0 * 1.15 * labels::PIXEL);
    }
    labels::label_colored(name, at, toward, color, out);
}
pub use super::player_pose::{PlayerPose, fits_player, resolve_pose};

/// Original segmented bolt with a bright core and blue outer branches.
pub fn build_lightning(bolts: &[super::lightning::Bolt], camera: DVec3, out: &mut EntityMesh) {
    for b in bolts.iter().filter(|b| b.visible()) {
        let mut seed = b.seed;
        let base = (b.pos - camera).as_vec3();
        let mut at = Vec3::ZERO;
        for i in 0..16 {
            let r = crate::world::noise::splitmix64(&mut seed);
            let to = Vec3::new((r & 255) as f32 / 32. - 4., (i + 1) as f32 * 8., (r >> 8 & 255) as f32 / 32. - 4.);
            let delta = to - at;
            let rot = Quat::from_rotation_arc(Vec3::Y, delta.normalize());
            for (w, color) in [(0.23, [95, 125, 255]), (0.07, [250, 250, 255])] {
                let c = cube([-w, 0., -w], [w, delta.length(), w], color, 0);
                push_cuboid(
                    out,
                    &c,
                    &|p| base + at + rot * p,
                    rot,
                    ([255, 255, 0, 255], 255),
                    ([255.; 3], 0.),
                    i as f32,
                );
            }
            at = to;
        }
    }
}
fn charged_aura(m: &Mob, rel: Vec3, time: f32, out: &mut EntityMesh) {
    // Moving electric ribs keep the original creeper model visible.
    for i in 0..8 {
        let angle = time * 2. + i as f32 * std::f32::consts::TAU / 8.;
        let (s, c) = angle.sin_cos();
        let rib = glass([-0.025, 0., -0.025], [0.025, m.shape().height as f32 + 0.1, 0.025], [80, 155, 255], 0);
        let at = rel + Vec3::new(c * 0.5, -0.05, s * 0.5);
        push_cuboid(out, &rib, &|p| at + p, Quat::IDENTITY, ([255, 255, 0, 255], 255), ([255.; 3], 0.), i as f32);
    }
}
/// Deterministic original motes for lingering area-effect clouds.
pub fn build_clouds(clouds: &[super::lingering::Cloud], camera: DVec3, out: &mut EntityMesh) {
    for c in clouds {
        let colour = c.potion.colour();
        for i in 0..24 {
            let angle = i as f32 * 2.399963 + c.age as f32 * 0.045;
            let r = c.radius * ((i as f32 + 0.5) / 24.).sqrt();
            let p =
                (c.pos - camera).as_vec3() + Vec3::new(angle.cos() * r, 0.08 + (i % 4) as f32 * 0.08, angle.sin() * r);
            let b = glass([-0.035; 3], [0.035; 3], colour, 0);
            push_cuboid(out, &b, &|v| p + v, Quat::IDENTITY, ([230, 0, 0, 0], 0), (FIRE, 0.), i as f32);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// v1.9 Track 4: the entity shader's instanced boxes turn a pattern
    /// number into its layer themselves; they must agree with
    /// [`pattern_layer`], the frost pattern's own layer included.
    #[test]
    fn the_shader_maps_patterns_to_their_layers() {
        let wgsl = include_str!("../render/shaders/entity.wgsl");
        assert_eq!(PATTERN_TEX - 1, 1279);
        let frost = format!("select(1279u + pattern, {FROST_TEX}u, pattern == {}u)", Pattern::Frost as u8);
        assert!(wgsl.contains(&frost), "entity.wgsl lacks {frost}");
        for p in Pattern::ALL {
            let n = p as u8;
            let shader = if n == Pattern::Frost as u8 { FROST_TEX } else { 1279 + u16::from(n) };
            assert_eq!(p.layer(), shader, "{p:?}");
        }
    }

    /// The same scene as triangles built on the CPU (the reference) and as
    /// drawn: box instances expanded as the GPU expands them, then triangles.
    fn both_ways(build: impl Fn(&mut EntityMesh)) -> (EntityMesh, EntityMesh) {
        let (mut flat, mut drawn) = (EntityMesh::flat(), EntityMesh::default());
        build(&mut flat);
        build(&mut drawn);
        (flat, drawn)
    }

    /// Asserts the drawn mesh shows exactly the reference's triangles: for
    /// every reference vertex, a drawn one with identical texture
    /// coordinates, colour, light and material, at the same place to within
    /// rounding (far below a pixel). The drawn order differs only in that
    /// the boxes come before the loose triangles.
    fn assert_same_picture(flat: &EntityMesh, drawn: &EntityMesh, what: &str) {
        assert!(flat.boxes().is_empty(), "{what}: a flat mesh holds only triangles");
        let got = drawn.expanded();
        let loose = drawn.len() + drawn.translucent().len();
        // v1.2 Track 10: a textured box expands into each of its layers.
        let skinned: usize = drawn.skinned().iter().map(|b| b.expand().count()).sum();
        assert_eq!(got.len(), drawn.boxes().len() * BOX_VERTICES as usize + skinned + loose, "{what}");
        assert_eq!(flat.len(), got.len(), "{what}: vertex count");
        let key = |v: &EntityVertex| (v.uv.map(f32::to_bits), v.color, v.light, v.torch);
        let mut unmatched: std::collections::HashMap<_, Vec<Vec3>> = Default::default();
        for v in &got {
            unmatched.entry(key(v)).or_default().push(Vec3::from_array(v.pos));
        }
        for v in flat.iter() {
            let at = Vec3::from_array(v.pos);
            let alike = unmatched.get_mut(&key(v)).unwrap_or_else(|| panic!("{what}: nothing drawn like {v:?}"));
            let nearest = alike.iter().map(|p| p.distance(at)).enumerate().min_by(|a, b| a.1.total_cmp(&b.1));
            let (i, apart) = nearest.unwrap_or_else(|| panic!("{what}: too few drawn like {v:?}"));
            assert!(apart < 3e-5 * (1.0 + at.length()), "{what}: {apart} apart at {at}");
            alike.swap_remove(i);
        }
    }

    #[test]
    fn box_instances_expand_to_the_triangles_they_replace() {
        // Every mob kind in several states: walking, looking around, hurt,
        // lit, burning, a baby, dying, and at a distance where rounding is coarser.
        let (mut instanced, mut triangles) = (0, 0);
        for (i, kind) in MobKind::ALL.into_iter().enumerate() {
            for variant in 0..6 {
                let far = if variant == 5 { 180.0 } else { 6.0 };
                let mut mob = Mob::new(kind, DVec3::new(far, 64.0 + i as f64 * 0.25, 2.5), 0.7 + i as f32);
                mob.previous_pos = mob.pos - DVec3::new(0.3, 0.0, 0.1);
                mob.limb_phase = 1.3 * variant as f32;
                mob.limb_amp = 0.8;
                mob.head_yaw = 0.4;
                mob.head_pitch = -0.2;
                mob.sky_light = 0.8;
                mob.block_light = 0.3;
                match variant {
                    1 => mob.hurt = crate::entity::mob::HURT_TIME * 0.5,
                    2 => mob.burning = true,
                    3 => mob.baby = true,
                    4 => mob.dying = Some(0.3),
                    _ => {}
                }
                mob.tick_count = 74 + 20 * variant as u32;
                let (flat, drawn) = both_ways(|out| {
                    build(std::slice::from_ref(&mob), DVec3::new(0.0, 65.0, 0.0), Vec3::X, 256.0, 0.4, out);
                });
                assert_same_picture(&flat, &drawn, &format!("{kind:?} variant {variant}"));
                // Nothing translucent may be instanced: the boxes draw first, unblended.
                let loose = drawn.iter().chain(drawn.translucent());
                assert_eq!(
                    flat.iter().filter(|v| !matches!(v.torch[1], 0 | PATTERN_MATERIAL | skins::SKIN_MATERIAL)).count(),
                    loose.filter(|v| !matches!(v.torch[1], 0 | PATTERN_MATERIAL | skins::SKIN_MATERIAL)).count(),
                    "{kind:?}: textured and translucent faces stay triangles"
                );
                assert!(drawn.translucent().iter().all(|v| v.torch[1] >= 4), "{kind:?}: only blended faces are last");
                instanced += drawn.boxes().len() * BOX_VERTICES as usize;
                triangles += drawn.len() + drawn.translucent().len();
            }
        }
        assert!(instanced > 4 * triangles, "mobs are nearly all plain boxes: {instanced} vs {triangles}");
    }

    #[test]
    fn a_rebuilt_mesh_follows_the_mob_and_drops_the_dead() {
        // Nothing is kept between frames, so a change to a mob shows in the
        // next mesh: there is no cached model to go stale.
        let camera = DVec3::new(0.0, 64.0, 0.0);
        let mut mobs = vec![
            Mob::new(MobKind::Sheep, DVec3::new(8.0, 64.0, 0.0), 0.0),
            Mob::new(MobKind::Zombie, DVec3::new(8.0, 64.0, 3.0), 0.0),
        ];
        let mut mesh = EntityMesh::default();
        let rebuild = |mobs: &[Mob], mesh: &mut EntityMesh| {
            mesh.clear();
            build(mobs, camera, Vec3::X, 100.0, 1.0, mesh);
            (mesh.boxes().to_vec(), mesh.to_vec())
        };
        let before = rebuild(&mobs, &mut mesh);
        assert_eq!(rebuild(&mobs, &mut mesh), before, "the same state builds the same mesh");

        // Pose, colour, age and equipment each change what is drawn.
        mobs[0].limb_phase = 1.0;
        mobs[0].limb_amp = 1.0;
        let walking = rebuild(&mobs, &mut mesh);
        assert_ne!(walking.0, before.0, "pose");
        mobs[0].wool_color = crate::color::DyeColor::Red;
        let dyed = rebuild(&mobs, &mut mesh);
        assert_ne!(dyed.0, walking.0, "colour");
        assert!(dyed.0.iter().any(|b| b.color[..3] == crate::color::DyeColor::Red.sheep_rgb()));
        mobs[0].baby = true;
        let lamb = rebuild(&mobs, &mut mesh);
        assert_ne!(lamb.0, dyed.0, "age");
        mobs[1].equipment.wear_set(crate::entity::armor::ArmorKind::Iron, false);
        let armored = rebuild(&mobs, &mut mesh);
        assert_eq!(armored.0, lamb.0, "armor is textured: no new boxes");
        assert!(armored.1.len() > lamb.1.len() && armored.1.iter().any(|v| v.torch[1] == 3), "equipment");

        // A mob behind the camera isn't built; it is again once it is ahead.
        let boxes = armored.0.len();
        mobs[0].pos.x = -8.0;
        mobs[0].previous_pos = mobs[0].pos;
        let culled = rebuild(&mobs, &mut mesh);
        assert!(culled.0.len() < boxes);
        mobs[0].pos.x = 8.0;
        mobs[0].previous_pos = mobs[0].pos;
        assert_eq!(rebuild(&mobs, &mut mesh), armored, "a culled mob reappears as it was");

        // A removed mob leaves nothing behind.
        mobs.remove(0);
        let alone = rebuild(&mobs, &mut mesh);
        assert!(alone.0.len() < boxes && !alone.0.is_empty());
        mobs.clear();
        assert_eq!(rebuild(&mobs, &mut mesh), (Vec::new(), Vec::new()));
    }

    #[test]
    fn a_box_instance_is_a_twelfth_of_its_vertices() {
        assert_eq!(std::mem::size_of::<BoxInstance>(), 96);
        assert_eq!(std::mem::size_of::<EntityVertex>() * BOX_VERTICES as usize, 1152);
        // One box under a scaled, rotated and translated map, against the triangles.
        let c = cube([-4.08, 0.0, -2.5], [4.08, 8.16, 3.0], [50, 28, 25], 80);
        let rot = Quat::from_rotation_y(0.9) * Quat::from_rotation_x(-0.35);
        let origin = Vec3::new(31.5, -7.25, 112.0);
        let xf = |v: Vec3| origin + rot * (v * 1.2) / 16.0;
        let light = ([200, 0, 90, 0], 77);
        let (mut flat, mut drawn) = (EntityMesh::flat(), EntityMesh::default());
        for out in [&mut flat, &mut drawn] {
            push_cuboid(out, &c, &xf, rot, light, (FIRE, 0.3), 13.0);
        }
        assert_eq!((flat.len(), drawn.len(), drawn.boxes().len()), (36, 0, 1));
        // Here the order is the same too: the GPU walks the faces as the CPU did.
        for (i, (a, b)) in flat.iter().zip(drawn.expanded()).enumerate() {
            assert_eq!((a.uv, a.color, a.light, a.torch), (b.uv, b.color, b.light, b.torch), "vertex {i}");
            assert!((Vec3::from_array(a.pos) - Vec3::from_array(b.pos)).length() < 2e-4, "vertex {i}");
        }
        // A translucent box is never instanced.
        drawn.clear();
        push_cuboid(&mut drawn, &glass([0.0; 3], [1.0; 3], [9; 3], 0), &xf, rot, light, (FIRE, 0.0), 0.0);
        assert_eq!((drawn.len(), drawn.translucent().len(), drawn.boxes().len()), (0, 36, 0));
        assert!(drawn.translucent().iter().all(|v| v.torch[1] == 4));
    }

    #[test]
    fn interpolated_models_leave_simulation_positions_unchanged() {
        let mut mob = Mob::new(MobKind::Pig, DVec3::new(10.0, 64.0, 0.0), 0.0);
        mob.pos.x += 2.0;
        let mut halfway = EntityMesh::flat();
        let mut current = EntityMesh::flat();
        let camera = DVec3::new(0.0, 64.0, 0.0);
        build(std::slice::from_ref(&mob), camera, Vec3::X, 100.0, 0.5, &mut halfway);
        build(std::slice::from_ref(&mob), camera, Vec3::X, 100.0, 1.0, &mut current);
        assert!(!current.is_empty());
        assert_eq!(halfway.len(), current.len());
        for (a, b) in halfway.iter().zip(current.iter()) {
            assert!((b.pos[0] - a.pos[0] - 1.0).abs() < 1e-5);
            assert_eq!(a.pos[1..], b.pos[1..]);
        }
        assert_eq!(mob.pos, DVec3::new(12.0, 64.0, 0.0));
        assert_eq!(mob.previous_pos, DVec3::new(10.0, 64.0, 0.0));
    }

    #[test]
    fn slime_shells_are_the_only_translucent_entity_faces_and_follow_the_core() {
        let build_one = |kind| {
            let mob = Mob::new(kind, DVec3::new(3.0, 0.0, 0.0), 0.0);
            let mut out = EntityMesh::flat();
            build(std::slice::from_ref(&mob), DVec3::ZERO, Vec3::X, 100.0, 1.0, &mut out);
            out
        };
        let slime = build_one(MobKind::Slime);
        let first = slime.iter().position(|v| v.torch[1] == 4).expect("slime shell is translucent");
        assert_eq!(slime.len() - first, 36, "one six-face shell box");
        assert!(slime[first..].iter().all(|v| v.torch[1] == 4), "shell is emitted after the core and face");
        for kind in [MobKind::MagmaCube, MobKind::Pig, MobKind::Zombie] {
            assert!(build_one(kind).iter().all(|v| v.torch[1] != 4), "{kind:?}");
        }
    }

    /// v0.18 Track 6: every axolotl variant's side gills and frill are its
    /// own colour, pinned here, clearly apart from its body and more
    /// saturated than it (round three had painted the wild one's gills
    /// nearly its body brown).
    #[test]
    fn every_axolotl_variant_has_its_own_vivid_gills() {
        assert_eq!(
            aquatic::AXOLOTL_GILLS,
            [[222, 70, 136], [218, 120, 124], [244, 120, 30], [232, 140, 200], [176, 98, 222]]
        );
        let saturation = |c: [u8; 3]| i32::from(*c.iter().max().unwrap()) - i32::from(*c.iter().min().unwrap());
        let apart = |a: [u8; 3], b: [u8; 3]| (0..3).map(|i| (i32::from(a[i]) - i32::from(b[i])).abs()).sum::<i32>();
        for variant in 0..5u8 {
            let mut mob = Mob::new(MobKind::Axolotl, DVec3::new(3.0, 0.0, 0.0), 0.0);
            mob.aquatic.as_mut().unwrap().variant = variant;
            let mut out = EntityMesh::default();
            build(std::slice::from_ref(&mob), DVec3::ZERO, Vec3::X, 100.0, 1.0, &mut out);
            let colours: Vec<[u8; 3]> = out.boxes().iter().map(|b| [b.color[0], b.color[1], b.color[2]]).collect();
            let (body, gills) = (aquatic::AXOLOTL_BODIES[variant as usize], aquatic::AXOLOTL_GILLS[variant as usize]);
            assert_eq!(
                colours.iter().filter(|&&c| c == gills).count(),
                3,
                "variant {variant}: two gills and the frill"
            );
            assert!(colours.contains(&body), "variant {variant}");
            assert!(!colours.contains(&aquatic::AXOLOTL_GILL), "variant {variant}: no unpainted marker");
            assert!(apart(gills, body) > 100, "variant {variant}: gills stand out from the body");
            assert!(saturation(gills) > saturation(body), "variant {variant}: gills are the vivid part");
        }
    }

    /// v1.0 second gap round R6c (UX-01's "pattern-only mobs' hand
    /// detail"): no mob, adult or baby, is drawn from material patterns
    /// alone: each has hand-drawn detail (eyes, mouths, markings: boxes
    /// drawn in a plain colour) besides its patterned surface.
    #[test]
    fn every_mob_and_baby_has_hand_detail() {
        let mut bare = Vec::new();
        for kind in MobKind::ALL {
            for baby in [false, true] {
                if baby && !babies::has_model(kind) {
                    continue;
                }
                let mut m = Mob::new(kind, DVec3::new(10.0, 64.0, 0.0), 0.0);
                m.on_ground = true;
                m.in_water = kind.is_aquatic();
                if baby {
                    m.baby = true;
                    m.age = crate::entity::animals::BABY_AGE;
                }
                let mut out = EntityMesh::flat();
                build(std::slice::from_ref(&m), DVec3::new(0.0, 64.0, 0.0), Vec3::X, 100.0, 1.0, &mut out);
                // v1.2 Track 10: a textured mob's detail is in its texture.
                let detail = out.iter().filter(|v| matches!(v.torch[1], 0 | skins::SKIN_MATERIAL)).count() / 36;
                let patterned = out.iter().filter(|v| v.torch[1] == PATTERN_MATERIAL).count() / 36;
                if detail == 0 {
                    bare.push((kind, baby, patterned));
                }
            }
        }
        assert!(bare.is_empty(), "drawn without hand detail (kind, baby, patterned boxes): {bare:?}");
    }

    #[test]
    fn zombies_and_skeletons_wear_inflated_armor() {
        let mut zombie = Mob::new(MobKind::Zombie, DVec3::new(3.0, 0.0, 0.0), 0.0);
        zombie.equipment.wear_set(crate::entity::armor::ArmorKind::Chain, false);
        let mut out = EntityMesh::flat();
        build(std::slice::from_ref(&zombie), DVec3::ZERO, Vec3::X, 100.0, 1.0, &mut out);
        assert!(out.iter().any(|v| v.torch[1] == 3));
        let mut pig = Mob::new(MobKind::Pig, DVec3::new(3.0, 0.0, 0.0), 0.0);
        pig.equipment = zombie.equipment.clone();
        out.clear();
        build(std::slice::from_ref(&pig), DVec3::ZERO, Vec3::X, 100.0, 1.0, &mut out);
        assert!(out.iter().all(|v| matches!(v.torch[1], 0 | PATTERN_MATERIAL)), "no armor on a pig");
    }

    /// v1.0 gap Track 7b: humanoids hold their weapon in their own right
    /// hand: the weapon arm (part 4, which `draw_held` grips) and the right
    /// leg (part 2) are on -X, the mob's right, as Java's are.
    #[test]
    fn humanoids_hold_with_their_right_hands() {
        for kind in [
            MobKind::Zombie,
            MobKind::Drowned,
            MobKind::Skeleton,
            MobKind::WitherSkeleton,
            MobKind::Stray,
            MobKind::Pillager,
            MobKind::Vindicator,
            MobKind::Piglin,
            MobKind::PiglinBrute,
            MobKind::ZombifiedPiglin,
            MobKind::Enderman,
        ] {
            let m = Mob::new(kind, DVec3::ZERO, 0.0);
            let p = pose(&m, 0.0, 1.0);
            assert!(p[4].pivot.x < 0.0 && p[3].pivot.x > 0.0, "{kind:?} arms");
            assert!(p[2].pivot.x < 0.0 && p[1].pivot.x > 0.0, "{kind:?} legs");
        }
    }

    #[test]
    fn models_face_their_yaw_and_stand_on_the_ground() {
        for kind in MobKind::ALL {
            // Facing +X (yaw 0): the head is the part furthest along +X.
            let mut mob = Mob::new(kind, DVec3::new(10.0, 64.0, 0.0), 0.0);
            // Track 7b: out of water a fish lies on its side, as Java's do.
            mob.in_water = kind.is_aquatic();
            // Standing, not in flight (a flying parrot tucks its legs up).
            mob.on_ground = true;
            let mut out = EntityMesh::flat();
            // At `ageInTicks` 0 (Track 7b: each mob's own clock).
            assert_eq!(build(std::slice::from_ref(&mob), DVec3::new(0.0, 64.0, 0.0), Vec3::X, 100.0, 0.0, &mut out), 1);
            let (lo, hi) = out.iter().fold((Vec3::splat(f32::MAX), Vec3::splat(f32::MIN)), |(lo, hi), v| {
                let p = Vec3::from_array(v.pos);
                (lo.min(p), hi.max(p))
            });
            // Swimming bodies and animated tentacles need not rest on a floor.
            // (Track 7b: the phantom's wings beat below its body, the allay
            // bobs and the vex leans.)
            let floats =
                matches!(kind, MobKind::Blaze | MobKind::Bat | MobKind::Phantom | MobKind::Allay | MobKind::Vex)
                    || kind.is_aquatic();
            // The Wither's tail ends about 0.65 above the floor, as in Java's
            // `WitherBossModel` drawn at twice its pixels.
            let hovers = kind == MobKind::Wither && (0.0..1.0).contains(&lo.y)
                // v1.0 gap Track 7b: `BlazeModel`'s bottom rods end 4 to 6
                // pixels above the feet.
                || kind == MobKind::Blaze && (0.24..0.38).contains(&lo.y)
                // and the ghast's tentacles trail back, lifting their tips.
                || kind == MobKind::Ghast && (0.0..0.1).contains(&lo.y)
                // v1.0 gap Track 7c: the phantom's wing tips beat on their
                // bases' angle again, reaching further below.
                || kind == MobKind::Phantom && (-0.4..0.0).contains(&lo.y)
                // and Java's rabbit's front paws dip a fraction of a pixel
                // below its feet.
                || kind == MobKind::Rabbit && (-0.01..0.0).contains(&lo.y)
                // R11f: and `AdultFelineModel`'s front legs a tenth of a
                // pixel (the cat's at its 0.8).
                || matches!(kind, MobKind::Cat | MobKind::Ocelot) && (-0.01..0.0).contains(&lo.y)
                // and (Track 7d) Java's adult nautilus's lower mouth, a
                // hundredth of a pixel.
                || matches!(kind, MobKind::Nautilus | MobKind::ZombieNautilus) && (-0.01..0.0).contains(&lo.y);
            assert!(lo.y.abs() < 1e-4 || floats && lo.y.abs() < 0.25 || hovers, "{kind:?} feet at {}", lo.y);
            // The mooshroom cap layer extends above its cow collision box.
            // (v1.0 gap Track 7c: Java's adult rabbit's ears stand about a
            // block up, above its half-block box.)
            let h = kind.shape().height as f32
                + match kind {
                    MobKind::Mooshroom => 0.4,
                    MobKind::Rabbit => 0.55,
                    // v1.0 gap Track 7d: Java's nautilus shell stands 18
                    // pixels, its rider's seat, above its 0.95 box.
                    MobKind::Nautilus | MobKind::ZombieNautilus => 0.175,
                    // v1.0 gap Track 7e: `ZombieVillagerModel` isn't scaled
                    // like the villager's: its 10-pixel head tops 34 pixels.
                    MobKind::ZombieVillager => 0.175,
                    // R16b: a flat pufferfish's box is half its type's 0.7
                    // (`getScale`).
                    MobKind::Pufferfish => -0.35,
                    // v1.0 second gap round R6: `GuardianModel`'s 16-pixel
                    // body stands above the 0.85 box; the elder's is scaled
                    // 2.35.
                    MobKind::Guardian => 1.0 - 0.85,
                    MobKind::ElderGuardian => 2.35 - kind.shape().height as f32,
                    // `SnifferModel`'s body (and its moss) tops 34 pixels.
                    MobKind::Sniffer => 34.1 / 16.0 - 1.75,
                    _ => 0.0,
                };
            assert!((hi.y - h).abs() < 0.15, "{kind:?} top {} vs box {h}", hi.y);
            assert!(
                // A sulfur cube is a plain cube with no head to lead; the vex's
                // arms hang at its sides (Track 7b).
                hi.x > if kind.is_aquatic()
                    || matches!(kind, MobKind::Bat | MobKind::Allay | MobKind::SulfurCube | MobKind::Vex)
                {
                    10.05
                } else {
                    10.25
                },
                "{kind:?} should extend forward along +X"
            );
            // Behind the camera: culled.
            out.clear();
            assert_eq!(
                build(std::slice::from_ref(&mob), DVec3::new(0.0, 64.0, 0.0), Vec3::NEG_X, 100.0, 1.0, &mut out),
                0
            );
        }
    }
}

/// R11b: the climate variants' own shapes.
#[cfg(test)]
mod farm_variant_shapes {
    use super::*;
    use crate::content::farm_variant::FarmVariant as V;

    fn boxes(kind: MobKind, v: V) -> Vec<&'static [Cuboid]> {
        let mut m = Mob::new(kind, DVec3::new(0.0, 64.0, 0.0), 0.0);
        m.set_farm_variant(v);
        let p = pose(&m, 0.0, 0.0);
        p.data[..p.len].iter().map(|p| p.boxes).collect()
    }

    /// Whether a part draws exactly `wanted`'s boxes (a `const` slice has no
    /// fixed address to compare).
    fn has(parts: &[&'static [Cuboid]], wanted: &'static [Cuboid]) -> bool {
        let same = |a: &Cuboid, b: &Cuboid| a.min == b.min && a.max == b.max && a.color == b.color;
        parts.iter().any(|b| b.len() == wanted.len() && b.iter().zip(wanted).all(|(x, y)| same(x, y)))
    }

    #[test]
    fn cold_and_warm_animals_take_their_java_shapes() {
        let cow = |v| boxes(MobKind::Cow, v);
        assert!(has(&cow(V::Temperate), COW_HEAD) && !has(&cow(V::Temperate), COLD_COW_COAT));
        assert!(has(&cow(V::Cold), COLD_COW_HEAD) && has(&cow(V::Cold), COLD_COW_COAT));
        assert!(has(&cow(V::Warm), WARM_COW_HEAD) && !has(&cow(V::Warm), COLD_COW_COAT));
        assert!(has(&boxes(MobKind::Pig, V::Cold), COLD_PIG_COAT));
        assert!(!has(&boxes(MobKind::Pig, V::Warm), COLD_PIG_COAT), "warm pigs use the normal model");
        let chicken = boxes(MobKind::Chicken, V::Cold);
        assert!(has(&chicken, COLD_CHICKEN_TAIL) && has(&chicken, COLD_CHICKEN_CREST));
        assert!(!has(&boxes(MobKind::Chicken, V::Warm), COLD_CHICKEN_TAIL), "warm chickens use the normal model");
        // `CubeDeformation(0.5)`: the coats are the body boxes grown half a pixel.
        let grown = |coat: &Cuboid, body: &Cuboid| {
            (0..3).all(|i| coat.min[i] == body.min[i] - 0.5 && coat.max[i] == body.max[i] + 0.5)
        };
        assert!(grown(&COLD_COW_COAT[0], &COW_BODY[0]));
        assert!(grown(&COLD_PIG_COAT[0], &PIG_BODY[0]));
        // The warm cow's horns reach 8 pixels out, the cold cow's 2 past the face.
        assert_eq!(WARM_COW_HEAD.iter().map(|c| c.max[0]).fold(f32::MIN, f32::max), 8.0);
        assert_eq!(COLD_COW_HEAD.iter().map(|c| c.max[2]).fold(f32::MIN, f32::max), 8.0);
    }
}
