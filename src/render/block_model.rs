//! Free-standing textured blocks (falling sand and gravel, dropped items):
//! cubes, two crossed planes for plants, or a flat item icon, built on the
//! CPU each frame from the block texture array. Moving blocks take the
//! shade of their baked face. Block entities and displayed models use
//! the level's diffuse lights in inline dimension types.

use bytemuck::{Pod, Zeroable};
use glam::{DVec3, Vec3};

use super::DEPTH_FORMAT;
use crate::world::block::{Block, RenderKind};
use crate::world::shape;

/// A block drawn outside the chunk meshes.
#[derive(Clone, Copy, Debug)]
pub struct BlockModel {
    /// The owning entity's outline, including its team colour.
    pub outline: Option<[u8; 3]>,
    /// World position of the minimum corner.
    pub min: DVec3,
    /// Edge length in blocks.
    pub size: f32,
    pub block: Block,
    /// Sky light at the block, 0..1.
    pub sky_light: f32,
    /// Torch light at the block, 0..1.
    pub block_light: f32,
    /// Turn about the vertical axis through the centre, in radians.
    pub yaw: f32,
    /// Draw this texture layer as a flat, upright square (an item icon)
    /// instead of the block.
    pub icon: Option<u16>,
    /// A full turn about the centre instead of `yaw` (an item in a frame).
    pub orient: Option<glam::Quat>,
    /// Per-stack item colour (white for blocks and untinted items). v1.14
    /// Track 19: alpha is the overlay ([`crate::entity::model::Overlay`]),
    /// 255 for none.
    pub tint: [u8; 4],
    /// A banner's pattern layers (v0.15 Track B), drawn over its flag.
    pub patterns: Option<voxelcraft::inventory::components::StackPayload>,
    /// v0.16 Track B: a placed shulker box's lid, 0 shut to 1 open; the
    /// block is then drawn as `ShulkerBoxRenderer` draws it. v0.18 Track 9:
    /// a chest's lid the same way (`ChestRenderer`).
    pub lid: Option<f32>,
    /// v1.0 final track F3: a shaking bell's body turned about x and z
    /// (radians, `BellModel.setupAnim`) about its pivot (`world::bell`).
    pub swing: Option<[f32; 2]>,
    /// v1.0 gap track 6b: an item with the enchantment glint
    /// (`ItemStack.hasFoil`).
    pub glint: bool,
    /// v1.0 gap track 6b: an item Java draws translucent (stained glass and
    /// its panes, tinted glass, ice, slime and honey blocks), blended
    /// instead of cut out.
    pub translucent: bool,
    /// v1.0 gap track 6b: an item drawn with its 3D mesh
    /// (`content::item_models`) in this display context: placed at `min`
    /// (the item's origin, not a corner), turned by `orient` or `yaw` and
    /// scaled by `size`.
    pub mesh: Option<(
        voxelcraft::inventory::Stack,
        voxelcraft::content::item_models::Context,
        voxelcraft::resource_pack::models::View,
    )>,
    /// v1.0 gap track 6c: an item placed by a whole matrix from its model
    /// space (a block is 0..1) to camera-relative blocks, its display
    /// transform included (held in a third-person hand, on a shelf):
    /// `min`, `size`, `yaw` and `orient` are then unused, and a mesh's
    /// context is ignored.
    pub transform: Option<glam::Mat4>,
    /// v1.8 Track 3: a block of the world (falling, moved by a piston,
    /// primed TNT), drawn with a resource pack's model of its state where
    /// a pack has one. v1.14 Track 1: set for every such block, which keeps
    /// the facing and axis of its state; an item has none.
    pub loose: Option<voxelcraft::resource_pack::models::Loose>,
}

/// v1.0 gap track 6c: a held item ([`crate::entity::model::HeldItemModel`])
/// as a model placed by its matrix: its 3D mesh, its model block (a pose's
/// statue first) or its sprite (a compass or clock frame first), tinted as
/// the stack is, with the glint and translucency of dropped items.
pub fn held_model(h: &crate::entity::model::HeldItemModel) -> BlockModel {
    use voxelcraft::resource_pack::models::DisplayContext;
    let stack = h.stack;
    // v1.8 Track 3: a resource pack's model for the stack where it is held
    // (a block drawn as a block, a statue's pose, asks none).
    let _view = voxelcraft::resource_pack::models::enter(h.view);
    let packed = h.block.is_none()
        && voxelcraft::resource_pack::models::item_kind(&stack) != voxelcraft::resource_pack::models::Kind::Own;
    let in_hand = h.view.entity != Some("item_display")
        || matches!(
            h.view.context,
            DisplayContext::FirstPersonRightHand
                | DisplayContext::FirstPersonLeftHand
                | DisplayContext::ThirdPersonRightHand
                | DisplayContext::ThirdPersonLeftHand
        );
    let has_mesh = if h.block.is_some() {
        voxelcraft::content::item_models::has_mesh(stack.item)
            || voxelcraft::content::item_models::has_in_hand_mesh(stack.item)
    } else {
        voxelcraft::content::item_models::has_mesh_for(&stack)
            || in_hand && voxelcraft::content::item_models::has_in_hand_mesh_for(&stack)
    };
    let mesh = has_mesh.then_some((stack, voxelcraft::content::item_models::Context::ThirdPersonRightHand, h.view));
    let block = if mesh.is_some() { None } else { h.block.or_else(|| crate::item::model_block(&stack)) };
    let icon = match (mesh, block) {
        // The pack's sprite, not the game's compass or pulling frame.
        (None, None) if packed => crate::item::stack_flat_layer(&stack),
        (None, None) => h.icon.or_else(|| crate::item::stack_flat_layer(&stack)),
        _ => None,
    };
    let tint = if packed { None } else { h.tint };
    let tint =
        tint.or_else(|| crate::inventory::components::icon_tint(&stack)).map_or([255; 4], |[r, g, b]| [r, g, b, 255]);
    BlockModel {
        outline: None,
        loose: None,
        min: DVec3::ZERO,
        size: 1.0,
        block: block.unwrap_or(Block::AIR),
        sky_light: h.sky_light,
        block_light: h.block_light,
        yaw: 0.0,
        icon,
        orient: None,
        tint,
        // R13b: a banner's patterns (a captain's ominous banner on its head).
        patterns: voxelcraft::content::banner_patterns::banner_color(stack.item).and(stack.payload),
        lid: None,
        swing: None,
        glint: stack.has_foil(),
        translucent: crate::item::translucent(&stack),
        mesh,
        transform: Some(h.transform),
    }
}

/// v1.14 Track 19: a block an entity shows
/// ([`crate::entity::model::PlacedBlock`]): the world's own state, a pack's
/// model of it included, its chest or shulker box shut.
pub fn placed_model(b: &crate::entity::model::PlacedBlock) -> BlockModel {
    use voxelcraft::world::biome_tint::TintKind;
    let lidded =
        crate::world::shulker_box::decode(b.block).is_some() || crate::world::lids::chest_model(b.block).is_some();
    // `BlockModelResolver.update`: a block is lit by what it gives off, if
    // that is more than falls on it, and an emissive one (`emissiveRendering`)
    // fully.
    let (sky_light, block_light) = match crate::mesh::emissive(b.block) {
        true => (1.0, 1.0),
        false => (b.sky_light, b.block_light.max(f32::from(b.block.emission()) / 15.0)),
    };
    BlockModel {
        min: DVec3::ZERO,
        size: 1.0,
        block: b.block,
        sky_light,
        block_light,
        yaw: 0.0,
        icon: None,
        orient: None,
        tint: [255, 255, 255, b.overlay.byte()],
        patterns: None,
        lid: lidded.then_some(0.0),
        swing: None,
        glint: false,
        translucent: b.block.item_translucent(),
        mesh: None,
        transform: Some(b.transform),
        outline: None,
        // Java draws them with no place in the world (`BlockModelResolver`):
        // the first variant, in the colours of no biome.
        loose: Some(voxelcraft::resource_pack::models::Loose {
            seed: [0; 3],
            biome: TintKind::ALL.map(TintKind::reference),
            short_head: false,
        }),
    }
}

/// The indices in both outline lists refer to held items followed by
/// placed blocks. Leave each model's final pose and texture to `vertices`.
pub(super) fn entity_models(models: &mut Vec<BlockModel>, mesh: &crate::entity::model::EntityMesh) {
    models.clear();
    models.extend(mesh.held_items().iter().map(held_model));
    models.extend(mesh.placed_blocks().iter().map(placed_model));
    for (index, rgb) in mesh.model_outlines().chain(mesh.outlined_models()) {
        models[index].outline = Some(rgb);
    }
}

/// v1.0 gap track 6b: a vertex flag in [`BlockVertex::layer`]'s top bit:
/// the fragment adds the enchantment glint (see `block_model.wgsl`).
pub const GLINT: u32 = 1 << 31;

/// A frame's model vertices: the opaque (cut-out) ones, then the
/// translucent ones, drawn blended after them.
#[derive(Default)]
pub(super) struct ModelVertices {
    pub(super) opaque: Vec<BlockVertex>,
    pub(super) translucent: Vec<BlockVertex>,
    outline: Vec<BlockVertex>,
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable, Debug)]
pub struct BlockVertex {
    /// Camera-relative position.
    pub(super) pos: [f32; 3],
    pub(super) uv: [f32; 2],
    /// Texture in the low 16 bits, then [`FaceLight`] and [`GLINT`].
    pub(super) layer: u32,
    /// Sky light, face shade and torch light, or the outline's RGB.
    pub(super) light: [f32; 3],
    pub(super) tint: [u8; 4],
}

/// Built-in and item shading, ordered +X, -X, +Y, -Y, +Z, -Z.
pub(super) const FACE_SHADE: [f32; 6] = [0.8, 0.8, 1.0, 0.55, 0.68, 0.68];

/// Bits 16..18 above the texture address tell `block_model.wgsl` how to
/// light this face in an inline dimension. Keep the original shade for
/// built-in types and portraits. The glint bit is independent.
#[derive(Clone, Copy)]
pub(super) enum FaceLight {
    Item,
    /// Java's BlockModelLighter uses the baked shade direction, which
    /// can differ from the normal of a tilted face.
    Block(usize),
    /// A block entity or a block displayed by an entity.
    Diffuse,
}

impl FaceLight {
    pub(super) fn layer(self, layer: u16) -> u32 {
        let mode = match self {
            Self::Item => 0,
            Self::Block(face) => 1 + face.min(5) as u32,
            Self::Diffuse => 7,
        };
        u32::from(layer) | (mode << 16)
    }
}

/// v1.3 Track 4 (BLD-01d): whether `layer` (ignoring the vertex flags) is a
/// banner-pattern mask layer, which carries smooth 8-bit alpha and blends in
/// the translucent pass.
fn is_pattern_layer(layer: u32) -> bool {
    let raw = layer as u16;
    (crate::world::workstations::PATTERN_TEX..crate::world::workstations::BOOK_TOP).contains(&raw)
}

/// The hand shader pulls depth toward the eye but preserves its order.
/// Sort both stacks together. The stable sort retains coplanar dye layers.
pub(super) fn order_hands(vertices: &mut [BlockVertex], forward: Vec3) {
    let (triangles, tail) = vertices.as_chunks_mut::<3>();
    debug_assert!(tail.is_empty());
    let depth = |t: &[BlockVertex; 3]| {
        (Vec3::from_array(t[0].pos) + Vec3::from_array(t[1].pos) + Vec3::from_array(t[2].pos)).dot(forward)
    };
    triangles.sort_by(|a, b| depth(b).total_cmp(&depth(a)));
}

/// Classify triangles after the stack and any pack model have resolved.
/// A mixed model can have a solid frame and a translucent centre. Keep
/// pattern order and leave the vertex flags out of the texture address.
fn split_blends(
    opaque: &mut Vec<BlockVertex>,
    start: usize,
    translucent: &mut Vec<BlockVertex>,
    masks: &super::hand::SpriteMasks,
    fallback: bool,
) {
    let blends = |v: &BlockVertex| is_pattern_layer(v.layer) || masks.blends(v.layer as u16, fallback);
    if !opaque[start..].iter().step_by(3).any(blends) {
        return;
    }
    let mut keep = start;
    let mut i = start;
    while i + 3 <= opaque.len() {
        if blends(&opaque[i]) {
            translucent.extend_from_slice(&opaque[i..i + 3]);
        } else {
            if keep != i {
                opaque.copy_within(i..i + 3, keep);
            }
            keep += 3;
        }
        i += 3;
    }
    opaque.truncate(keep);
}

/// Triangles for every model, camera-relative. `ticks` (game ticks, with
/// the fraction) sways banner flags; `masks` caches flat icons' shapes.
pub(super) fn vertices(
    models: &[BlockModel],
    camera: DVec3,
    ticks: f64,
    masks: &mut super::hand::SpriteMasks,
) -> ModelVertices {
    let mut all = ModelVertices { opaque: Vec::with_capacity(models.len() * 36), ..Default::default() };
    for m in models {
        let start = all.opaque.len();
        model_vertices(&mut all.opaque, m, camera, ticks, masks);
        if let Some(rgb) = m.outline {
            // Keep the actual pose, UVs and texture for alpha cutouts.
            // Clear FaceLight so vs_main doesn't shade the green channel
            // of the outline RGB stored in the light attribute.
            let light = rgb.map(|c| f32::from(c) / 255.0);
            all.outline.extend(all.opaque[start..].iter().map(|v| BlockVertex {
                layer: v.layer & 0xffff,
                light,
                ..*v
            }));
        }
        if m.glint {
            all.opaque[start..].iter_mut().for_each(|v| v.layer |= GLINT);
        }
        // v1.14 Track 19: the overlay covers a block's tinted faces too.
        if m.tint[3] != u8::MAX {
            all.opaque[start..].iter_mut().for_each(|v| v.tint[3] = m.tint[3]);
        }
        split_blends(&mut all.opaque, start, &mut all.translucent, masks, m.translucent);
    }
    all
}

fn model_vertices(
    out: &mut Vec<BlockVertex>,
    m: &BlockModel,
    camera: DVec3,
    ticks: f64,
    masks: &mut super::hand::SpriteMasks,
) {
    if let Some(t) = m.transform {
        if m.loose.is_some() {
            // Water, lava and a bubble column have no model of their own:
            // Java's `FluidRenderer` draws them, and only in the world.
            if m.block.is_fluid() {
                return;
            }
            // Build at the local origin. The placement transform already
            // includes the camera offset. A display has no world cell.
            let start = out.len();
            let own = BlockModel { transform: None, min: DVec3::ZERO, size: 1.0, yaw: 0.0, orient: None, ..*m };
            model_vertices(out, &own, DVec3::ZERO, ticks, masks);
            place_vertices(&mut out[start..], &t);
            return;
        }
        transformed_vertices(out, m, t, masks);
        return;
    }
    if let Some((stack, context, view)) = m.mesh {
        let _view = voxelcraft::resource_pack::models::enter(view);
        let Some(mesh) = voxelcraft::content::item_models::mesh(&stack) else { return };
        let anchor = (m.min - camera).as_vec3();
        let (sin, cos) = m.yaw.sin_cos();
        let turn = |p: Vec3| match m.orient {
            Some(q) => q * p,
            None => Vec3::new(p.x * cos - p.z * sin, p.y, p.x * sin + p.z * cos),
        };
        for q in mesh.placed(context) {
            let q =
                crate::world::colour_blocks::banner::Quad { corners: q.corners.map(turn), normal: turn(q.normal), ..q };
            push_quad(out, m, anchor, q, FaceLight::Item);
        }
        return;
    }
    {
        let min = (m.min - camera).as_vec3();
        if let Some(loose) = m.loose
            && voxelcraft::resource_pack::models::visit_loose_quads(m.block, &loose, |q, face| {
                push_quad(out, m, min, q, FaceLight::Block(face));
            })
            .is_some()
        {
            return;
        }
        let s = m.size;
        if let Some(b) = crate::world::colour_blocks::banner::decode(m.block.0) {
            banner_vertices(out, m, b, min, ticks);
            return;
        }
        // v1.0 second gap round R5: a decorated pot's sherd sides over the
        // chunk mesh's pot (`DecoratedPotRenderer`'s side sprites).
        let pot = crate::world::utilities::decorated_pot_of(m.block);
        if let Some((facing, ..)) = pot
            && let Some(voxelcraft::inventory::components::Payload::Pot(d)) = m.patterns.map(|p| p.get())
        {
            let mut quads = crate::world::utilities::pots::sherd_quads(facing, d);
            // v1.2 Track 6: a wobbling pot's sides turn with it.
            if m.yaw != 0.0 {
                let (sin, cos) = m.yaw.sin_cos();
                let turn = |p: Vec3| Vec3::new(p.x * cos - p.z * sin, p.y, p.x * sin + p.z * cos);
                let about = Vec3::new(0.5, 0.0, 0.5);
                for q in &mut quads {
                    q.corners = q.corners.map(|c| about + turn(c - about));
                    q.normal = turn(q.normal);
                }
            }
            for q in quads {
                push_quad(out, m, min, q, FaceLight::Diffuse);
            }
            return;
        }
        if let (Some(lid), Some(s)) = (m.lid, crate::world::shulker_box::decode(m.block)) {
            crate::world::shulker_box::quads(s, lid, |q| push_quad(out, m, min, q, FaceLight::Diffuse));
            return;
        }
        // v0.18 Track 9: a chest in use, its lid at `lid` (`ChestRenderer`).
        if let (Some(lid), Some((facing, bounds))) = (m.lid, crate::world::lids::chest_model(m.block)) {
            let faces = m.block.info().tex;
            crate::world::lids::chest_quads(facing, bounds, faces, lid, |q| {
                push_quad(out, m, min, q, FaceLight::Diffuse)
            });
            return;
        }
        // v0.16 Track C: placed heads (`SkullBlockRenderer`); a powered
        // piglin or dragon head animates with the game ticks.
        if m.icon.is_none()
            && m.orient.is_none()
            && m.size == 1.0
            && let Some(s) = crate::world::skulls::decode(m.block)
        {
            let anim = if s.powered { ticks as f32 } else { 0.0 };
            for q in crate::world::skulls::quads(s, anim) {
                push_quad(out, m, min, q, FaceLight::Diffuse);
            }
            return;
        }
        // An item's front faces north, as Java's item models have it. v1.14
        // Track 1: a falling or pushed block keeps the way it faced and lay
        // (`PistonHeadRenderer.createMovingBlock`).
        let placed = m.loose.is_some() || m.lid.is_some();
        // Chests and shulker boxes returned above. An open barrel and
        // the stationary parts of a bell still use their block models.
        let lighting = |face, swung: bool| {
            if placed || (m.swing.is_some() && !swung) {
                FaceLight::Block(face)
            } else if swung || (pot.is_some() && m.size == 1.0) {
                FaceLight::Diffuse
            } else {
                FaceLight::Item
            }
        };
        let tex = if placed { m.block } else { m.block.item_facing() }.info().tex;
        let (sin, cos) = m.yaw.sin_cos();
        // Unit-cube corner -> camera-relative position, turned about the centre.
        let place = |c: Vec3| match m.orient {
            Some(q) => min + (q * (c - Vec3::splat(0.5)) + Vec3::splat(0.5)) * s,
            None => {
                let (x, z) = (c.x - 0.5, c.z - 0.5);
                min + Vec3::new(x * cos - z * sin + 0.5, c.y, x * sin + z * cos + 0.5) * s
            }
        };
        // v1.0 final track F3: a shaking bell's body, `ModelPart`'s turn
        // `rotationZYX(zRot, 0, xRot)` about the body's pivot.
        let swing = m.swing.map(|[x, z]| {
            let pivot = Vec3::from_array(crate::world::bell::PIVOT);
            let turn = glam::Mat3::from_rotation_z(z) * glam::Mat3::from_rotation_x(x);
            move |c: Vec3| pivot + turn * (c - pivot)
        });
        let from = out.len();
        // v1.0 gap track 6d: Java's face UVs, as `chunk.wgsl` maps them.
        // v1.0 gap track 6f: a box face (its box in sixteenths) takes the
        // jar's item UVs where the item model has them (trapdoors' rims);
        // v1.0 final track F3: `swung` faces turn with a shaking bell.
        let mut quad =
            |corners: [Vec3; 4], layer: u16, shade: f32, face: usize, bx: Option<([u8; 3], [u8; 3])>, swung: bool| {
                let mut uvs = corners.map(|c| crate::mesh::face_uv(face, c.to_array()));
                if let Some((lo, hi)) = bx {
                    let turn = if placed { crate::mesh::placed_face_uvs } else { crate::mesh::item_face_uvs };
                    uvs = turn(m.block, face, lo, hi, uvs);
                }
                // Both planes of cross and tinted_cross have an upward
                // shade_direction_override, independent of their UV axis.
                let layer = lighting(if bx.is_some() { face } else { 2 }, swung).layer(layer);
                for i in [0, 1, 2, 2, 3, 0] {
                    let c = corners[i];
                    let at = match swing {
                        Some(turn) if swung => turn(c),
                        _ => c,
                    };
                    out.push(BlockVertex {
                        pos: place(at).to_array(),
                        uv: uvs[i],
                        layer,
                        light: [m.sky_light, shade, m.block_light],
                        tint: m.tint,
                    });
                }
            };
        if let Some(layer) = m.icon {
            // v1.0 gap track 6b: Java's `item/generated` model, the sprite
            // extruded 1/16 of the model deep and centred (7.5 to 8.5), so
            // 1/32 of a block for a dropped item's half-size model.
            drop(quad);
            let mask = masks.get(layer);
            let turn = |p: Vec3| match m.orient {
                Some(q) => q * p,
                None => Vec3::new(p.x * cos - p.z * sin, p.y, p.x * sin + p.z * cos),
            };
            super::hand::extrude(mask, |c, uv| {
                let c = c.map(|p| Vec3::new(p.x, p.y, p.z + 0.5 - 1.0 / 32.0));
                let n = turn((c[1] - c[0]).cross(c[2] - c[0]).normalize_or_zero());
                let vertical = if n.y > 0.0 { FACE_SHADE[2] } else { FACE_SHADE[3] };
                let shade = n.y * n.y * vertical + n.x * n.x * FACE_SHADE[0] + n.z * n.z * FACE_SHADE[4];
                // The front and back faces keep the full light a flat icon had.
                let shade = if n.z.abs() > 0.99 && m.orient.is_none() { 1.0 } else { shade };
                for i in [0, 1, 2, 2, 3, 0] {
                    out.push(BlockVertex {
                        pos: place(c[i]).to_array(),
                        uv: uv[i],
                        layer: layer as u32,
                        light: [m.sky_light, shade, m.block_light],
                        tint: m.tint,
                    });
                }
            });
            return;
        }
        if m.block.kind() == RenderKind::Cross {
            // Both diagonal planes run 0 -> 1 in z, so z works as u (a west
            // face's mapping).
            let v = |x: f32, y: f32, z: f32| Vec3::new(x, y, z);
            quad([v(0., 0., 0.), v(1., 0., 1.), v(1., 1., 1.), v(0., 1., 0.)], tex[0], 0.9, 1, None, false);
            quad([v(1., 0., 0.), v(0., 0., 1.), v(0., 1., 1.), v(1., 1., 0.)], tex[0], 0.9, 1, None, false);
            drop(quad);
            if placed {
                // v1.14 Track 19: `block/cross` spans 0.8 to 15.2 of a
                // placed block, as the terrain draws it.
                for v in &mut out[from..] {
                    v.pos[0] = min.x + (0.05 + 0.9 * (v.pos[0] - min.x) / s) * s;
                    v.pos[2] = min.z + (0.05 + 0.9 * (v.pos[2] - min.z) / s) * s;
                }
            }
            return;
        }
        // v1.0 second gap round R6: a falling or moving block drawn from
        // Java's baked faces (an anvil, a piston) shows its placed model;
        // v1.14: so do a sign, which the terrain leaves to `signs`, and a
        // hopper and the others it draws from the jar's layout.
        let sign = m.loose.and_then(|_| crate::world::wood::signs::sign(m.block)).map(super::signs::faces);
        let short_head = m.loose.is_some_and(|loose| loose.short_head);
        let layout = || m.loose.and_then(|_| crate::mesh::java_layout_faces(m.block));
        if m.lid.is_none()
            && m.swing.is_none()
            && let Some(faces) = sign.or_else(|| crate::mesh::java_block_faces(m.block, short_head)).or_else(layout)
        {
            drop(quad);
            for f in faces {
                let corners = f.corners.map(Vec3::from_array);
                let layer = lighting(f.shade, false).layer(f.layer);
                for i in [0, 1, 2, 2, 3, 0] {
                    out.push(BlockVertex {
                        pos: place(corners[i]).to_array(),
                        uv: f.uv[i],
                        layer,
                        light: [m.sky_light, FACE_SHADE[f.shade.min(5)], m.block_light],
                        tint: m.tint,
                    });
                }
            }
            return;
        }
        // Every item model shares the item's boxes; a falling or pushed
        // block has its own, as it stands alone.
        let boxes = if placed { shape::placed_boxes(m.block) } else { shape::item_boxes(m.block) };
        for (i, bx) in boxes.as_slice().iter().enumerate() {
            // Candle wicks, the beacon's plinth and core: their own layers.
            let tex = shape::item_box_layer(m.block, i).map_or(tex, |l| [l; 6]);
            let swung = m.swing.is_some() && crate::world::bell::is_body(bx.min, bx.max);
            let (lo, mut hi) = (bx.min.map(|c| c as f32 / 16.0), bx.max.map(|c| c as f32 / 16.0));
            if m.block == crate::world::frog_blocks::FROGSPAWN {
                hi[1] = crate::world::frog_blocks::HEIGHT as f32;
            }
            for (face, (&layer, &shade)) in tex.iter().zip(&FACE_SHADE).enumerate() {
                let (d, positive) = (face / 2, face % 2 == 0);
                let (u, v) = ((d + 1) % 3, (d + 2) % 3);
                let corner = |a: bool, b: bool| {
                    let mut p = [0.0f32; 3];
                    p[d] = if positive { hi[d] } else { lo[d] };
                    p[u] = if a { hi[u] } else { lo[u] };
                    p[v] = if b { hi[v] } else { lo[v] };
                    Vec3::from_array(p)
                };
                // Counter-clockwise seen from outside (the pipeline doesn't
                // cull, so this is only for consistency).
                let c = if positive {
                    [corner(false, false), corner(true, false), corner(true, true), corner(false, true)]
                } else {
                    [corner(false, false), corner(false, true), corner(true, true), corner(true, false)]
                };
                quad(c, layer, shade, face, Some((bx.min, bx.max)), swung);
            }
        }
    }
}

/// v1.14 Track 19: carries a block's triangles, in its own space, by `t`,
/// and shades each face by the way it looks then.
fn place_vertices(vertices: &mut [BlockVertex], t: &glam::Mat4) {
    let turn = glam::Mat3::from_mat4(*t);
    for tri in vertices.as_chunks_mut::<3>().0 {
        let [a, b, c] = tri.map(|v| Vec3::from_array(v.pos));
        let mut n = (b - a).cross(c - a);
        // The faces' winding isn't kept to; the shade tells up from down.
        if n.y.abs() > n.x.abs().max(n.z.abs()) && (n.y > 0.0) != (tri[0].light[1] > FACE_SHADE[0]) {
            n = -n;
        }
        let n = (turn * n).normalize_or_zero();
        let vertical = if n.y > 0.0 { FACE_SHADE[2] } else { FACE_SHADE[3] };
        let shade = n.y * n.y * vertical + n.x * n.x * FACE_SHADE[0] + n.z * n.z * FACE_SHADE[4];
        for v in tri {
            v.pos = t.transform_point3(Vec3::from_array(v.pos)).to_array();
            v.layer = FaceLight::Diffuse.layer(v.layer as u16);
            v.light[1] = shade;
        }
    }
}

/// v1.0 gap track 6c: an item placed by `t` ([`BlockModel::transform`]):
/// its 3D mesh, its extruded sprite (Java's `item/generated` model, 7.5 to
/// 8.5 sixteenths deep) or its block's boxes, every face shaded by how it
/// ends up turned.
fn transformed_vertices(
    out: &mut Vec<BlockVertex>,
    m: &BlockModel,
    t: glam::Mat4,
    masks: &mut super::hand::SpriteMasks,
) {
    let mut push = |corners: [Vec3; 4], normal: Vec3, uv: [[f32; 2]; 4], layer: u16, tint: [u8; 4]| {
        let n = t.transform_vector3(normal).normalize_or_zero();
        let vertical = if n.y > 0.0 { FACE_SHADE[2] } else { FACE_SHADE[3] };
        let shade = n.y * n.y * vertical + n.x * n.x * FACE_SHADE[0] + n.z * n.z * FACE_SHADE[4];
        let v = std::array::from_fn::<_, 4, _>(|i| BlockVertex {
            pos: t.transform_point3(corners[i]).to_array(),
            uv: uv[i],
            layer: layer as u32,
            light: [m.sky_light, shade, m.block_light],
            tint,
        });
        out.extend_from_slice(&[v[0], v[1], v[2], v[2], v[3], v[0]]);
    };
    // v1.0 gap track 6d: a hand holds the trident's and spyglass's in-hand models.
    let hand = |c| c == voxelcraft::content::item_models::Context::ThirdPersonRightHand;
    if let Some(mesh) = m.mesh.and_then(|(stack, context, view)| {
        let _view = voxelcraft::resource_pack::models::enter(view);
        voxelcraft::content::item_models::mesh(&stack)
            .or_else(|| hand(context).then(|| voxelcraft::content::item_models::in_hand_mesh(&stack)).flatten())
    }) {
        for q in &mesh.quads {
            push(q.corners, q.normal, q.uv, q.layer, q.tint.unwrap_or(m.tint));
        }
        return;
    }
    if let Some(layer) = m.icon {
        let depth = Vec3::new(0.0, 0.0, 7.5 / 16.0);
        super::hand::extrude(masks.get(layer), |c, uv| {
            let normal = (c[1] - c[0]).cross(c[2] - c[0]);
            push(c.map(|p| p + depth), normal, uv, layer, m.tint);
        });
        return;
    }
    // R13b: a banner item's special model, the standing banner's
    // block-entity model in the unit cell, with its patterns (still: the
    // item's flag doesn't sway).
    if let Some(b) = crate::world::colour_blocks::banner::decode(m.block.0) {
        use crate::world::colour_blocks::banner;
        let layers = match m.patterns.map(|p| p.get()) {
            Some(voxelcraft::inventory::components::Payload::Banner(p)) => p.layers.as_slice(),
            _ => &[],
        };
        for q in banner::quads(b, 0.0).into_iter().chain(banner::pattern_quads(b, 0.0, layers)) {
            push(q.corners, q.normal, q.uv, q.layer, q.tint.unwrap_or(m.tint));
        }
        return;
    }
    let block = m.block.item_facing();
    let tex = block.info().tex;
    if block.kind() == RenderKind::Cross {
        let v = Vec3::new;
        let uv = [[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]];
        for (c, n) in [
            ([v(0., 0., 0.), v(1., 0., 1.), v(1., 1., 1.), v(0., 1., 0.)], v(-1., 0., 1.)),
            ([v(1., 0., 0.), v(0., 0., 1.), v(0., 1., 1.), v(1., 1., 0.)], v(1., 0., 1.)),
        ] {
            push(c, n, uv, tex[0], m.tint);
        }
        return;
    }
    // v1.0 gap track 6d: the block item's model as a slot draws it (Java's
    // face UVs, a head's skull box), so every context shows the same model.
    for q in super::ui::block_item_quads(block) {
        push(q.corners, q.normal, q.uv, q.layer, m.tint);
    }
}

/// v1.0 gap track 6c: the lowest and highest y of `stack`'s model placed by
/// `local` (`ItemStackRenderState.getModelBoundingBox`): its 3D mesh, the
/// boxes of `block`, or the whole square of its extruded sprite.
pub fn extent_y(stack: &voxelcraft::inventory::Stack, block: Option<Block>, local: glam::Mat4) -> (f32, f32) {
    let mut corners: Vec<Vec3> = Vec::new();
    if let Some(mesh) = voxelcraft::content::item_models::mesh(stack) {
        corners.extend(mesh.quads.iter().flat_map(|q| q.corners));
    } else if let Some(block) = block {
        corners.extend(super::ui::block_item_quads(block).iter().flat_map(|q| q.corners));
    } else {
        for i in 0..8 {
            let z = if i & 4 == 0 { 7.5 } else { 8.5 } / 16.0;
            corners.push(Vec3::new((i & 1) as f32, ((i >> 1) & 1) as f32, z));
        }
    }
    corners
        .iter()
        .map(|&c| local.transform_point3(c).y)
        .fold((f32::MAX, f32::MIN), |(lo, hi), y| (lo.min(y), hi.max(y)))
}

/// A banner's pole, bar and flag (`colour_blocks::banner::quads`), lit by
/// its cell and shaded by how each face is turned.
fn banner_vertices(
    out: &mut Vec<BlockVertex>,
    m: &BlockModel,
    b: crate::world::colour_blocks::Banner,
    min: Vec3,
    ticks: f64,
) {
    use crate::world::colour_blocks::banner;
    // Only the block entity renderer animates the cloth. A block model
    // uses BannerSpecialRenderer and BannerRenderer.submitSpecial.
    let phase = if m.loose.is_none() && m.size == 1.0 { banner::phase(m.min.floor().as_ivec3(), ticks) } else { 0. };
    let layers = match m.patterns.map(|p| p.get()) {
        Some(voxelcraft::inventory::components::Payload::Banner(p)) => p.layers.as_slice(),
        _ => &[],
    };
    // Only a placed banner is full size. A partly uncovered archaeology
    // reward can also draw the block here, at item scale.
    let lighting = if m.size == 1.0 { FaceLight::Diffuse } else { FaceLight::Item };
    for q in banner::quads(b, phase).into_iter().chain(banner::pattern_quads(b, phase, layers)) {
        push_quad(out, m, min, q, lighting);
    }
}

/// One model quad, lit by its cell and shaded by how it is turned.
fn push_quad(
    out: &mut Vec<BlockVertex>,
    m: &BlockModel,
    min: Vec3,
    q: crate::world::colour_blocks::banner::Quad,
    lighting: FaceLight,
) {
    // FACE_SHADE blended by the normal: up, down, then x and z sides.
    let n = q.normal;
    let vertical = if n.y > 0.0 { FACE_SHADE[2] } else { FACE_SHADE[3] };
    let shade = n.y * n.y * vertical + n.x * n.x * FACE_SHADE[0] + n.z * n.z * FACE_SHADE[4];
    let layer = lighting.layer(q.layer);
    for i in [0, 1, 2, 2, 3, 0] {
        out.push(BlockVertex {
            pos: (min + q.corners[i] * m.size).to_array(),
            uv: q.uv[i],
            layer,
            light: [m.sky_light, shade, m.block_light],
            tint: q.tint.unwrap_or(m.tint),
        });
    }
}

struct Pipelines {
    world: wgpu::RenderPipeline,
    /// The first-person hand: depth pulled in front of everything.
    hand: wgpu::RenderPipeline,
    /// v1.0 gap track 6b: translucent items (stained glass), blended over
    /// the rest without writing depth, in the world and in the hand.
    translucent: wgpu::RenderPipeline,
    hand_translucent: wgpu::RenderPipeline,
}

impl super::pipelines::Retarget for BlockModelPass {
    fn retarget(&mut self, device: &wgpu::Device, format: wgpu::TextureFormat) {
        self.pipelines = (self.make)(device, format);
    }
}

pub(super) struct BlockModelPass {
    mask: wgpu::RenderPipeline,
    outline: std::ops::Range<u32>,
    caster: wgpu::RenderPipeline,
    caster_runs: super::sun::Runs,
    pipelines: Pipelines,
    make: super::pipelines::Make<Pipelines>,
    buffer: wgpu::Buffer,
    capacity: usize,
    world: std::ops::Range<u32>,
    pub(super) blended: super::blend::Triangles,
    hands: [std::ops::Range<u32>; 2],
    sprite_masks: super::hand::SpriteMasks,
}

const VERTEX_ATTRIBUTES: [wgpu::VertexAttribute; 5] = wgpu::vertex_attr_array![
    0 => Float32x3, 1 => Float32x2, 2 => Uint32, 3 => Float32x3, 4 => Unorm8x4
];

impl BlockModelPass {
    pub(super) fn new(
        device: &wgpu::Device,
        layout: &wgpu::PipelineLayout,
        format: wgpu::TextureFormat,
        paged_blocks: Option<u32>,
        inputs: super::Inputs,
    ) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("block model shader"),
            source: super::lit_shader(super::MODEL_WGSL, paged_blocks, inputs),
        });
        let vertices = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<BlockVertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &VERTEX_ATTRIBUTES,
        };
        let caster = super::sun::pipeline(device, layout, &shader, "vs_main", &vertices, true);
        let mask = super::entity::EntityPass::mask_pipeline(
            device,
            layout,
            &shader,
            "model outlines",
            "vs_main",
            vertices.clone(),
        );
        let layout = layout.clone();
        let pipeline = move |device: &wgpu::Device, format, label, entry_point, translucent: bool| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some(entry_point),
                    compilation_options: Default::default(),
                    buffers: &[Some(vertices.clone())],
                },
                primitive: Default::default(),
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH_FORMAT,
                    depth_write_enabled: Some(!translucent),
                    depth_compare: Some(wgpu::CompareFunction::Greater),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(if translucent { "fs_translucent" } else { "fs_main" }),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: translucent.then_some(wgpu::BlendState::ALPHA_BLENDING),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let make = move |device: &wgpu::Device, format| Pipelines {
            world: pipeline(device, format, "block models", "vs_main", false),
            hand: pipeline(device, format, "hand", "vs_hand", false),
            translucent: pipeline(device, format, "translucent block models", "vs_main", true),
            hand_translucent: pipeline(device, format, "translucent hand", "vs_hand", true),
        };
        let capacity = 36 * 16;
        Self {
            mask,
            outline: 0..0,
            pipelines: make(device, format),
            make: Box::new(make),
            caster_runs: Default::default(),
            caster,
            buffer: Self::create_buffer(device, capacity),
            capacity,
            world: 0..0,
            blended: Default::default(),
            hands: Default::default(),
            sprite_masks: Default::default(),
        }
    }

    /// v1.8 Track 4: the side faces of the sprites resource packs replace
    /// (`hand::SpriteMasks`), for held and dropped icons.
    pub(super) fn set_pack_sprites(&mut self, sprites: rustc_hash::FxHashMap<u16, super::hand::SpriteMask>) {
        self.sprite_masks.set_pack(sprites);
    }

    pub(super) fn blends(&self, layer: u16, fallback: bool) -> bool {
        self.sprite_masks.blends(layer, fallback)
    }

    fn create_buffer(device: &wgpu::Device, capacity: usize) -> wgpu::Buffer {
        device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("block model vertices"),
            size: (capacity * std::mem::size_of::<BlockVertex>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        })
    }

    /// Uploads this frame's models, signs and hand.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn set(
        &mut self,
        device: &wgpu::Device,
        queue: &super::submission::Uploads,
        models: &[BlockModel],
        held: &[BlockModel],
        signs: &[super::signs::SignModel],
        hand: Option<(&super::hand::Hand, Vec3, f32, f32, glam::Mat4)>,
        camera: DVec3,
        ticks: f64,
        sun: Option<&super::sun::Projection>,
    ) {
        let ModelVertices { opaque: mut verts, mut translucent, mut outline } =
            vertices(models, camera, ticks, &mut self.sprite_masks);
        // v1.0 gap track 6c: items in third-person and mob hands.
        let more = vertices(held, camera, ticks, &mut self.sprite_masks);
        outline.extend(more.outline);
        verts.extend(more.opaque);
        translucent.extend(more.translucent);
        super::signs::vertices(signs, camera, &mut verts);
        let world = verts.len() as u32;
        self.caster_runs.triangles(sun, &verts, |v| v.pos);
        let mut hand_translucent = Vec::new();
        if let Some((hand, forward, fov_y, aspect, view_effect)) = hand {
            for (v, blend) in super::hand::hands(hand, forward, fov_y, aspect, view_effect, &mut self.sprite_masks) {
                let start = verts.len();
                verts.extend(v);
                split_blends(&mut verts, start, &mut hand_translucent, &self.sprite_masks, blend);
            }
            if !hand_translucent.is_empty() {
                let view = glam::camera::rh::view::look_to_mat4(Vec3::ZERO, forward, Vec3::Y);
                order_hands(&mut hand_translucent, -(view_effect * view).row(2).truncate());
            }
        }
        let held = verts.len() as u32;
        self.blended.set(held, &translucent, |v| v.pos);
        verts.extend(translucent);
        let blended = verts.len() as u32;
        verts.extend(hand_translucent);
        self.world = 0..world;
        self.hands = [world..held, blended..verts.len() as u32];
        let start = verts.len() as u32;
        verts.extend(outline);
        self.outline = start..verts.len() as u32;
        if verts.len() > self.capacity {
            self.capacity = verts.len().next_power_of_two();
            self.buffer = Self::create_buffer(device, self.capacity);
        }
        if !verts.is_empty() {
            queue.write_buffer(&self.buffer, 0, bytemuck::cast_slice(&verts));
        }
    }

    pub(super) fn glowing(&self) -> bool {
        !self.outline.is_empty()
    }

    pub(super) fn draw_mask(&self, pass: &mut super::submission::Pass<'_>) {
        if self.glowing() {
            pass.set_pipeline(&self.mask);
            pass.set_vertex_buffer(0, self.buffer.slice(..));
            pass.draw(self.outline.clone(), 0..1);
        }
    }

    pub(super) fn draw_world(&self, pass: &mut super::submission::Pass<'_>) {
        if self.world.is_empty() {
            return;
        }
        pass.set_pipeline(&self.pipelines.world);
        pass.set_vertex_buffer(0, self.buffer.slice(..));
        pass.draw(self.world.clone(), 0..1);
    }

    pub(super) fn portrait_geometry(
        &mut self,
        mesh: &crate::entity::model::EntityMesh,
        forward: Vec3,
    ) -> ModelVertices {
        let mut models: Vec<_> = mesh.held_items().iter().map(held_model).collect();
        models.extend(mesh.placed_blocks().iter().map(placed_model));
        let mut v = vertices(&models, DVec3::ZERO, 0., &mut self.sprite_masks);
        order_hands(&mut v.translucent, forward);
        v
    }

    pub(super) fn portrait_pipeline(&self, pass: &mut super::submission::Pass<'_>, blended: bool) {
        pass.set_pipeline(if blended { &self.pipelines.translucent } else { &self.pipelines.world });
    }

    pub(super) fn has_casters(&self) -> bool {
        !self.caster_runs.0.is_empty()
    }

    pub(super) fn draw_casters(&self, pass: &mut super::submission::Pass<'_>) {
        if self.has_casters() {
            pass.set_pipeline(&self.caster);
            pass.set_vertex_buffer(0, self.buffer.slice(..));
            for run in &self.caster_runs.0 {
                pass.draw(run.clone(), 0..1);
            }
        }
    }

    pub(super) fn bind_blended(&self, pass: &mut super::submission::Pass<'_>) {
        pass.set_pipeline(&self.pipelines.translucent);
        pass.set_vertex_buffer(0, self.buffer.slice(..));
    }

    /// Both hands sit in front of the completed world, including clouds,
    /// weather and glass. Opaque hands still occlude blended items.
    pub(super) fn draw_hands(&self, pass: &mut super::submission::Pass<'_>) {
        for (range, pipeline) in self.hands.iter().zip([&self.pipelines.hand, &self.pipelines.hand_translucent]) {
            if !range.is_empty() {
                pass.set_pipeline(pipeline);
                pass.set_vertex_buffer(0, self.buffer.slice(..));
                pass.draw(range.clone(), 0..1);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check_outline(v: &ModelVertices, rgb: [u8; 3]) {
        assert!(!v.outline.is_empty());
        assert_eq!(v.outline.len(), v.opaque.len() + v.translucent.len());
        for (mask, shown) in v.outline.iter().zip(v.opaque.iter().chain(&v.translucent)) {
            assert_eq!((mask.pos, mask.uv), (shown.pos, shown.uv));
            assert_eq!(mask.layer, u32::from(shown.layer as u16));
            assert_eq!(mask.light, rgb.map(|c| f32::from(c) / 255.));
        }
    }

    #[test]
    fn outline_rgb_survives_directional_and_diffuse_face_lighting() {
        use crate::entity::model::{EntityMesh, Overlay, PlacedBlock};
        let camera = DVec3::new(125., 61., -3.);
        let rgb = [23, 107, 212];
        let mut mesh = EntityMesh::default();
        let mark = mesh.glow_start().in_color(rgb);
        mesh.push_block(PlacedBlock {
            block: Block::TNT,
            transform: glam::Mat4::from_translation(Vec3::new(1., 0., -2.)),
            sky_light: 0.5,
            block_light: 0.25,
            overlay: Overlay::White(1.),
        });
        mesh.glow_end(mark, true);
        let mut models = Vec::new();
        entity_models(&mut models, &mesh);
        let placed = models[0];
        let loose = BlockModel { transform: None, min: camera + DVec3::NEG_Z * 4., ..placed };
        let mut masks = Default::default();
        for m in [loose, placed] {
            let v = vertices(&[m], camera, 11., &mut masks);
            assert_eq!(v.opaque.len(), 36);
            for (face, quad) in v.opaque.as_chunks::<6>().0.iter().enumerate() {
                let mode = if m.transform.is_some() { 7 } else { 1 + face as u32 };
                assert!(quad.iter().all(|v| v.layer >> 16 == mode));
            }
            check_outline(&v, rgb);
        }
    }

    #[test]
    fn display_entities_use_the_actual_model_and_sprite_alpha_in_the_outline() {
        use crate::entity::display::{Body, Kind, Picture};
        use crate::inventory::Stack;
        use crate::world::{colour_blocks::banner, skulls, wood::signs};
        use voxelcraft::resource_pack::models::DisplayContext;
        let mut e = crate::entity::Entities::new(3);
        let trident = Some(Stack::new(voxelcraft::weapons::TRIDENT, 1));
        let head = |kind| skulls::encode(skulls::Skull { kind, mount: skulls::Mount::Floor(3), powered: true });
        let camera = DVec3::new(15_000_000.5, 72., -5.);
        for (kind, picture, color) in [
            (Kind::Block, Picture::Block(Block(signs::FIRST)), 0x112233),
            (Kind::Item, Picture::Item(trident, DisplayContext::Fixed), 0x445566),
            (Kind::Item, Picture::Item(trident, DisplayContext::FirstPersonLeftHand), 0x778899),
            (Kind::Block, Picture::Block(banner::standing(2, 3)), 0x123456),
            (Kind::Block, Picture::Block(head(skulls::Kind::Piglin)), 0xabcdef),
            (Kind::Block, Picture::Block(head(skulls::Kind::Dragon)), 0xfedcba),
        ] {
            e.spawn_display(kind, camera + DVec3::new(2., 0., -4.));
            let entity = e.displays.last_mut().unwrap();
            entity.glowing = true;
            let Body::Display(d) = &mut entity.body else { panic!() };
            d.glow_color_override = color;
            d.picture = picture;
            d.appearance.transformation.left = glam::Quat::from_rotation_x(0.3);
        }
        // Sample between ticks with the dragon jaw fully open.
        let ticks = 22.5;
        let mesh = e.mesh(&Default::default(), camera, Vec3::NEG_Z, 64., ticks as f32 / 20., 0.5);
        let mut models = Vec::new();
        entity_models(&mut models, mesh);
        assert!(models[0].icon.is_some() && models[0].mesh.is_none());
        assert!(models[1].icon.is_none() && models[1].mesh.is_some());
        assert_eq!(models[2].block, Block(signs::FIRST));
        let mut masks = super::super::hand::SpriteMasks::default();
        assert_eq!(mesh.outlined_models().count(), 6);
        for (index, rgb) in mesh.outlined_models() {
            let model = models[index];
            assert_eq!(model.outline, Some(rgb));
            let v = vertices(&[model], camera, ticks, &mut masks);
            check_outline(&v, rgb);
            if signs::sign(model.block).is_some() {
                assert!(v.outline.iter().all(|v| v.layer >= u32::from(crate::world::block::tex::BIG_BASE)));
            } else if banner::decode(model.block.0).is_some() {
                // Keep the same local transform. Neither crossing a cell
                // nor advancing time should change a display's cloth.
                let other = vertices(&[model], camera + DVec3::X, 0., &mut masks);
                assert!(v.outline.iter().map(|v| v.pos).eq(other.outline.iter().map(|v| v.pos)));
                let placed = BlockModel { loose: None, transform: None, min: DVec3::ZERO, ..model };
                let first = vertices(&[placed], camera, 0., &mut masks);
                let later = vertices(&[placed], camera, ticks, &mut masks);
                assert!(later.outline.iter().zip(first.outline).any(|(a, b)| a.pos != b.pos));
            } else if skulls::decode(model.block).is_some() {
                let first = vertices(&[model], camera, 0., &mut masks);
                assert!(v.outline.iter().zip(first.outline).any(|(a, b)| a.pos != b.pos), "still: {model:?}");
            }
        }
        e.displays.iter_mut().for_each(|d| d.glowing = false);
        entity_models(&mut models, e.mesh(&Default::default(), camera, Vec3::NEG_Z, 64., 2., 0.5));
        assert_eq!(models.len(), 6);
        assert!(vertices(&models, camera, 40., &mut masks).outline.is_empty());
    }

    #[test]
    fn cubes_and_plants_get_their_triangles() {
        let at = |block| BlockModel {
            outline: None,
            loose: None,
            patterns: None,
            lid: None,
            swing: None,
            min: DVec3::new(10.0, 64.0, 5.0),
            size: 1.0,
            block,
            sky_light: 1.0,
            block_light: 0.0,
            yaw: 0.0,
            icon: None,
            orient: None,
            tint: [255; 4],
            glint: false,
            translucent: false,
            mesh: None,
            transform: None,
        };
        let icon = BlockModel { icon: Some(crate::world::block::tex::ITEM_BASE), yaw: 1.0, ..at(Block::AIR) };
        let mut masks = super::super::hand::SpriteMasks::default();
        let v = vertices(&[at(Block::SAND), at(Block::POPPY), icon], DVec3::new(10.0, 64.0, 5.0), 0.0, &mut masks);
        assert!(v.outline.is_empty());
        let marked = BlockModel { outline: Some([0, 255, 0]), ..icon };
        let mask = vertices(&[at(Block::SAND), marked], marked.min, 0.0, &mut masks).outline;
        assert_eq!(mask.len(), v.opaque.len() - 48);
        for (m, shown) in mask.iter().zip(&v.opaque[48..]) {
            assert_eq!((m.pos, m.uv, m.layer), (shown.pos, shown.uv, shown.layer));
            assert_eq!(m.light, [0., 1., 0.]);
        }
        let v = v.opaque;
        // v1.0 gap track 6b: the icon is extruded, its two faces and edges.
        assert!(v.len() > 36 + 12 + 12, "{}", v.len());
        // Camera-relative and within the unit cube (a turned icon too).
        assert!(v.iter().all(|v| v.pos.iter().all(|&c| (-1e-6..=1.0 + 1e-6).contains(&c))));
        assert_eq!(v[36].layer, crate::world::block::tex::POPPY as u32);
        assert_eq!(v[48].layer, crate::world::block::tex::ITEM_BASE as u32);
        // 1/32 deep for a half-size model, about the centre plane.
        let half = BlockModel { size: 0.5, ..icon };
        let v = vertices(&[half], DVec3::new(10.0, 64.0, 5.0), 0.0, &mut masks).opaque;
        let (lo, hi) = v.iter().fold((f32::MAX, f32::MIN), |(lo, hi), v| {
            let (x, z) = (v.pos[0] - 0.25, v.pos[2] - 0.25);
            let depth = -x * 1f32.sin() + z * 1f32.cos();
            (lo.min(depth), hi.max(depth))
        });
        assert!((hi - lo - 1.0 / 32.0).abs() < 1e-4 && (hi + lo).abs() < 1e-4, "{lo} {hi}");
    }

    #[test]
    fn both_translucent_hands_share_depth_order_and_keep_coplanar_layers() {
        let mut vertices = [(1.0, 55), (3.0, 3 | GLINT), (2.0, 11), (2.0, 9)]
            .into_iter()
            .flat_map(|(z, layer)| [BlockVertex { pos: [0.0, 1.0, z], layer, ..BlockVertex::zeroed() }; 3])
            .collect::<Vec<_>>();
        order_hands(&mut vertices, Vec3::Z);
        assert_eq!(vertices.iter().step_by(3).map(|v| v.layer).collect::<Vec<_>>(), [3 | GLINT, 11, 9, 55]);
    }

    #[test]
    fn mixed_pack_art_splits_glinting_triangles_and_reverts() {
        use crate::mesh::material::Coverage;
        let mut masks = super::super::hand::SpriteMasks::default();
        let mut clear = super::super::hand::SpriteMask::new(16);
        clear.coverage = Coverage::Blend;
        masks.set_pack([(42, clear), (43, super::super::hand::SpriteMask::new(16))].into_iter().collect());
        let make = |layer| BlockVertex { layer: layer | GLINT, ..BlockVertex::zeroed() };
        let mut verts = [42u32, 43, 44].into_iter().flat_map(|l| [make(l); 3]).collect::<Vec<_>>();
        let mut blended = Vec::new();
        split_blends(&mut verts, 0, &mut blended, &masks, true);
        assert_eq!(verts.len(), 3);
        assert_eq!(verts[0].layer, 43 | GLINT);
        assert_eq!(blended.len(), 6);
        assert_eq!(blended[0].layer, 42 | GLINT);
        masks.set_pack(Default::default());
        split_blends(&mut verts, 0, &mut blended, &masks, true);
        assert!(verts.is_empty());
    }

    #[test]
    fn glinting_and_translucent_items_are_flagged_and_set_apart() {
        let item = |translucent, glint| BlockModel {
            outline: None,
            loose: None,
            patterns: None,
            lid: None,
            swing: None,
            min: DVec3::ZERO,
            size: 0.25,
            block: Block::SAND,
            sky_light: 1.0,
            block_light: 0.0,
            yaw: 0.0,
            icon: None,
            orient: None,
            tint: [255; 4],
            glint,
            translucent,
            mesh: None,
            transform: None,
        };
        let mut masks = super::super::hand::SpriteMasks::default();
        let v = vertices(&[item(false, true), item(true, false)], DVec3::ZERO, 0.0, &mut masks);
        assert_eq!((v.opaque.len(), v.translucent.len()), (36, 36));
        assert!(v.opaque.iter().all(|v| v.layer & !0xffff == GLINT));
        assert!(v.translucent.iter().all(|v| v.layer >> 16 == 0));
        let rgb = [3, 7, 21];
        let marked = BlockModel { outline: Some(rgb), ..item(true, true) };
        let v = vertices(&[marked], DVec3::ZERO, 0., &mut masks);
        assert_eq!((v.opaque.len(), v.translucent.len()), (0, 36));
        assert!(v.translucent.iter().all(|v| v.layer & GLINT != 0));
        check_outline(&v, rgb);
    }

    #[test]
    fn the_same_block_can_be_moving_displayed_or_held() {
        use crate::entity::model::Overlay;
        let display = placed(Block::STONE, glam::Mat4::IDENTITY, Overlay::None);
        let moving = BlockModel { transform: None, ..display };
        let held = BlockModel { loose: None, ..display };
        let chest = BlockModel { block: Block::CHEST, lid: Some(0.5), loose: None, ..moving };
        let mut masks = super::super::hand::SpriteMasks::default();
        let mut draw = |m| vertices(&[m], DVec3::ZERO, 0., &mut masks).opaque;
        let faces = draw(moving);
        assert_eq!(faces.len(), 36);
        for (face, quad) in faces.as_chunks::<6>().0.iter().enumerate() {
            let layer = u32::from(crate::world::block::tex::STONE) | ((face as u32 + 1) << 16);
            assert!(quad.iter().all(|v| v.layer == layer && v.light[1] == FACE_SHADE[face]));
        }
        for m in [display, chest] {
            let verts = draw(m);
            assert!(!verts.is_empty() && verts.iter().all(|v| v.layer >> 16 == 7));
        }
        let item = draw(held);
        assert_eq!(item.len(), 36);
        assert!(item.iter().all(|v| v.layer == u32::from(crate::world::block::tex::STONE)));
        let plant = draw(BlockModel { block: Block::POPPY, ..moving });
        assert_eq!(plant.len(), 12);
        assert!(plant.iter().all(|v| v.layer >> 16 == 3 && v.light[1] == 0.9));
        let barrel = draw(BlockModel { block: Block::BARREL, ..chest });
        assert!(!barrel.is_empty() && barrel.iter().all(|v| (1..=6).contains(&(v.layer >> 16))));
        let bell = draw(BlockModel { block: Block::BELL, swing: Some([0.1, 0.]), transform: None, ..held });
        assert!(bell.iter().any(|v| v.layer >> 16 == 7), "swinging body");
        assert!(bell.iter().any(|v| (1..=6).contains(&(v.layer >> 16))), "stationary support");
    }

    #[test]
    fn moving_piston_heads_draw_the_short_or_full_arm_in_each_direction() {
        use crate::world::redstone_blocks as r;
        let mut masks = super::super::hand::SpriteMasks::default();
        for facing in 0..6 {
            let axis = r::direction(facing).as_vec3();
            for sticky in [false, true] {
                let head = r::piston_head(facing, sticky);
                let mut m = placed(head, glam::Mat4::IDENTITY, Default::default());
                m.transform = None;
                for short in [false, true] {
                    m.loose.as_mut().unwrap().short_head = short;
                    let v = vertices(&[m], DVec3::ZERO, 0.0, &mut masks);
                    let along = |v: &BlockVertex| (Vec3::from(v.pos) - Vec3::splat(0.5)).dot(axis) + 0.5;
                    let back = v.opaque.iter().map(along).fold(1.0, f32::min);
                    assert_eq!(back, if short { 0.0 } else { -0.25 }, "{head:?}, short={short}");
                    let front = v.opaque.iter().find(|v| along(v) == 1.0 && v.layer as u16 == 1132);
                    assert_eq!(front.is_some(), sticky);
                }
            }
        }
    }

    /// v1.14 Track 1 (`PistonHeadRenderer.createMovingBlock`): a block a
    /// piston moves, or that falls, is drawn as the state it is, where an
    /// item of it turns its front north.
    #[test]
    fn a_moving_block_keeps_the_way_it_faces_and_lies() {
        use crate::world::block::Facing;
        use voxelcraft::world::{slab_stair_states as ss, turned_blocks};
        let model = |block, moving: bool| BlockModel {
            outline: None,
            loose: moving.then_some(voxelcraft::resource_pack::models::Loose {
                seed: [0; 3],
                biome: [0xFF_FFFF; 4],
                short_head: false,
            }),
            patterns: None,
            lid: None,
            swing: None,
            min: DVec3::ZERO,
            size: 1.0,
            block,
            sky_light: 1.0,
            block_light: 0.0,
            yaw: 0.0,
            icon: None,
            orient: None,
            tint: [255; 4],
            glint: false,
            translucent: false,
            mesh: None,
            transform: None,
        };
        let mut masks = super::super::hand::SpriteMasks::default();
        // The layer on each side: +X, -X, +Y, -Y, +Z, -Z.
        let mut sides = |block: Block, moving: bool| {
            let v = vertices(&[model(block, moving)], DVec3::ZERO, 0.0, &mut masks).opaque;
            let mut sides = [u32::MAX; 6];
            for t in v.chunks(3) {
                for d in 0..3 {
                    for (face, at) in [(d * 2, 1.0), (d * 2 + 1, 0.0)] {
                        if t.iter().all(|v| (v.pos[d] - at).abs() < 1e-6) {
                            sides[face] = u32::from(t[0].layer as u16);
                        }
                    }
                }
            }
            sides
        };
        let barrel = turned_blocks::barrel_with(Block::BARREL.with_facing(Facing::East), true).unwrap();
        for block in [
            Block::FURNACE.with_facing(Facing::East),
            Block::FURNACE.with_facing(Facing::South),
            Block::PUMPKIN,
            turned_blocks::along(Block::DEEPSLATE, 1),
            barrel,
        ] {
            assert_eq!(sides(block, true), block.info().tex.map(u32::from), "{block:?}");
        }
        let furnace = Block::FURNACE.with_facing(Facing::East);
        let front = furnace.info().tex[0];
        assert_eq!(sides(furnace, false)[5], u32::from(front), "the item's front faces north");
        // A slab against the ceiling stays there, and stairs stay turned.
        let mut heights = |block: Block, moving: bool| {
            let v = vertices(&[model(block, moving)], DVec3::ZERO, 0.0, &mut masks).opaque;
            v.iter().fold((f32::MAX, f32::MIN), |(lo, hi), v| (lo.min(v.pos[1]), hi.max(v.pos[1])))
        };
        let bottom = ss::slab(Block::slab_of(Block::STONE).unwrap()).unwrap();
        let top = ss::slab_id(ss::Slab { kind: ss::SlabType::Top, ..bottom });
        assert_eq!(heights(top, true), (0.5, 1.0));
    }

    /// 26.4.1 bakes a sign's body into its block model (`oak_sign_rot_4`), so
    /// a minecart's or a block display's is the one a placed sign shows.
    #[test]
    fn a_sign_an_entity_shows_is_the_one_that_stands() {
        let mut masks = super::super::hand::SpriteMasks::default();
        let mut seen = 0;
        for block in (0..voxelcraft::world::block::STATE_CAPACITY as u16).map(Block) {
            let Some(sign) = crate::world::wood::signs::sign(block) else { continue };
            let shown = placed(block, glam::Mat4::IDENTITY, crate::entity::model::Overlay::None);
            let shown = vertices(&[shown], DVec3::ZERO, 0.0, &mut masks).opaque;
            let mut stands = Vec::new();
            let model = super::super::signs::SignModel {
                cell: glam::IVec3::ZERO,
                faces: super::super::signs::faces(sign),
                sky_light: 0.5,
                block_light: 0.25,
            };
            super::super::signs::vertices(&[model], DVec3::ZERO, &mut stands);
            let of = |v: &[BlockVertex]| v.iter().map(|v| (v.pos, v.uv, v.layer as u16)).collect::<Vec<_>>();
            assert!(!stands.is_empty() && of(&shown) == of(&stands), "{block:?}");
            assert!(shown.iter().all(|v| v.layer >> 16 == 7), "on an entity the sign is a model");
            seen += 1;
        }
        assert_ne!(seen, 0);
    }

    #[test]
    fn banner_pattern_quads_route_to_translucent_pass() {
        use voxelcraft::color::DyeColor;
        use voxelcraft::content::banner_patterns as bp;
        use voxelcraft::inventory::Stack;
        use voxelcraft::inventory::components::BannerPattern;
        let grad = BannerPattern::from_name("gradient").unwrap();
        let banner =
            bp::loom_result(Stack::new(bp::banner_item(DyeColor::White), 1), Stack::new(DyeColor::Blue.dye(), 1), grad)
                .unwrap();
        let shield = bp::shield_decoration(&[Stack::new(crate::item::Item::SHIELD, 1), banner]).unwrap();
        let mut masks = super::super::hand::SpriteMasks::default();
        for stack in [banner, shield] {
            let m = BlockModel {
                outline: None,
                loose: None,
                min: DVec3::ZERO,
                size: 1.0,
                block: Block::AIR,
                sky_light: 1.0,
                block_light: 0.0,
                yaw: 0.0,
                icon: None,
                orient: None,
                tint: [255; 4],
                lid: None,
                swing: None,
                patterns: None,
                glint: false,
                translucent: false,
                mesh: Some((
                    stack,
                    voxelcraft::content::item_models::Context::Ground,
                    voxelcraft::resource_pack::models::View::GUI,
                )),
                transform: None,
            };
            let v = vertices(&[m], DVec3::ZERO, 0.0, &mut masks);
            assert!(!v.opaque.is_empty(), "solid base stays opaque");
            assert!(!v.translucent.is_empty(), "pattern quads route to translucent pass");
            assert!(v.opaque.iter().all(|vert| !is_pattern_layer(vert.layer)));
            assert!(v.translucent.iter().all(|vert| is_pattern_layer(vert.layer)));
            assert!(v.opaque.iter().chain(&v.translucent).all(|vert| vert.layer >> 16 == 0));
        }
    }

    /// v1.14 Track 19: how long the item pass takes over 500 of each thing
    /// that flies as its item, beside 500 dropped ones. Run it with
    /// `--ignored --nocapture`.
    #[test]
    #[ignore = "a measurement"]
    fn time_to_place_500_flying_items() {
        use crate::entity::Entities;
        use crate::entity::in_flight::InFlight;
        let mut masks = super::super::hand::SpriteMasks::default();
        for what in ["snowball", "ender_pearl", "splash_potion:poison", "eye_of_ender", "firework_rocket"] {
            let things: Vec<_> = (0..500)
                .map(|i| InFlight {
                    what: what.to_owned(),
                    at: DVec3::new((i % 25) as f64 - 12.0, (i / 25 % 5) as f64 - 2.0, -6.0 - (i / 125) as f64 * 3.0),
                    dir: DVec3::X,
                    burning: false,
                })
                .collect();
            let mut e = Entities::new(1);
            assert!(e.hold_in_flight(&things, |_| crate::entity::PlayerId::HOST).is_empty());
            let (mut best, mut count) = (f64::MAX, 0);
            for _ in 0..60 {
                let mesh = e.mesh(&Default::default(), DVec3::ZERO, Vec3::NEG_Z, 128.0, 0.0, 1.0);
                assert_eq!(mesh.held_items().len(), 500);
                let start = std::time::Instant::now();
                let models: Vec<_> = mesh.held_items().iter().map(held_model).collect();
                let v = vertices(&models, DVec3::ZERO, 0.0, &mut masks);
                best = best.min(start.elapsed().as_secs_f64());
                count = v.opaque.len() + v.translucent.len();
            }
            println!("{what:>22}: {:7.1} us, {count} vertices", best * 1e6);
        }
        let dropped = |i: i32| BlockModel {
            outline: None,
            loose: None,
            min: DVec3::new(f64::from(i % 25) - 12.0, 0.0, -6.0),
            size: 0.5,
            block: Block::AIR,
            sky_light: 1.0,
            block_light: 0.0,
            yaw: 1.0,
            icon: crate::item::stack_flat_layer(&voxelcraft::inventory::Stack::new(crate::item::Item::SNOWBALL, 1)),
            orient: None,
            tint: [255; 4],
            patterns: None,
            lid: None,
            swing: None,
            glint: false,
            translucent: false,
            mesh: None,
            transform: None,
        };
        let mut best = f64::MAX;
        for _ in 0..60 {
            let start = std::time::Instant::now();
            let models: Vec<_> = (0..500).map(dropped).collect();
            let v = vertices(&models, DVec3::ZERO, 0.0, &mut masks);
            std::hint::black_box(&v.opaque);
            best = best.min(start.elapsed().as_secs_f64());
        }
        println!("{:>22}: {:7.1} us", "dropped snowball", best * 1e6);
    }

    fn placed(block: Block, transform: glam::Mat4, overlay: crate::entity::model::Overlay) -> BlockModel {
        placed_model(&crate::entity::model::PlacedBlock {
            block,
            transform,
            sky_light: 0.5,
            block_light: 0.25,
            overlay,
        })
    }

    /// v1.14 Track 19: a block an entity shows goes where the entity's own
    /// transform puts it, is shaded by the way each face looks then, and
    /// takes the overlay on every face.
    #[test]
    fn a_placed_block_goes_where_it_is_put() {
        use crate::entity::model::Overlay;
        let mut masks = super::super::hand::SpriteMasks::default();
        // Lying on its side, three quarters size, two blocks off.
        let at = glam::Mat4::from_translation(Vec3::new(2.0, 0.0, 0.0))
            * glam::Mat4::from_rotation_z(std::f32::consts::FRAC_PI_2)
            * glam::Mat4::from_scale(Vec3::splat(0.75));
        let v = vertices(&[placed(Block::TNT, at, Overlay::White(1.0))], DVec3::new(5.0, 60.0, 5.0), 0.0, &mut masks);
        assert_eq!((v.opaque.len(), v.translucent.len()), (36, 0));
        for v in &v.opaque {
            let [x, y, z] = v.pos;
            assert!((1.25 - 1e-5..=2.0 + 1e-5).contains(&x) && (-1e-5..=0.75 + 1e-5).contains(&y), "{:?}", v.pos);
            assert!((-1e-5..=0.75 + 1e-5).contains(&z));
            assert_eq!((v.light[0], v.light[2], v.tint[3]), (0.5, 0.25, Overlay::White(1.0).byte()));
        }
        // What was its top looks west now, and one of its sides up.
        let shade = |axis: usize, to: f32| {
            let mut faces = v.opaque.chunks(3).filter(|t| t.iter().all(|v| (v.pos[axis] - to).abs() < 1e-5));
            faces.next().unwrap()[0].light[1]
        };
        assert!((shade(0, 1.25) - FACE_SHADE[0]).abs() < 1e-4 && (shade(1, 0.75) - FACE_SHADE[2]).abs() < 1e-4);
        let plain = vertices(&[placed(Block::TNT, at, Overlay::None)], DVec3::ZERO, 0.0, &mut masks).opaque;
        assert!(plain.iter().all(|v| v.tint[3] == 255));
    }

    /// v1.14 Track 19, second review: `BlockModelResolver.update`'s own light
    /// for a block shown by an entity: what the state gives off, never less
    /// than what falls on it, and full both ways for an emissive one.
    #[test]
    fn a_placed_block_lights_itself() {
        use crate::entity::model::Overlay;
        let light = |b: Block| {
            let m = placed(b, glam::Mat4::IDENTITY, Overlay::None);
            (m.sky_light, m.block_light)
        };
        assert_eq!(light(Block::TNT), (0.5, 0.25));
        assert_eq!(light(Block::GLOWSTONE), (0.5, 1.0));
        assert_eq!(light(Block::LIT_FURNACE), (0.5, 13.0 / 15.0));
        assert_eq!(light(Block::BROWN_MUSHROOM), (0.5, 0.25), "one is less than what falls on it");
        assert_eq!(light(Block::MAGMA), (1.0, 1.0));
    }

    /// v1.14 Track 19, second review: water, lava and a bubble column have no
    /// block model, only what `FluidRenderer` makes of them in the world: a
    /// cart told to show one shows nothing.
    #[test]
    fn a_placed_fluid_is_nothing() {
        use crate::entity::model::Overlay;
        let mut masks = super::super::hand::SpriteMasks::default();
        for b in [Block::WATER, Block::FALLING_WATER, Block::LAVA] {
            let v = vertices(&[placed(b, glam::Mat4::IDENTITY, Overlay::None)], DVec3::ZERO, 0.0, &mut masks);
            assert_eq!((v.opaque.len(), v.translucent.len()), (0, 0), "{}", b.name());
        }
    }

    #[test]
    #[ignore = "a measurement"]
    fn time_five_hundred_placed_blocks() {
        use crate::entity::model::Overlay;
        let mut masks = super::super::hand::SpriteMasks::default();
        for block in [Block::CHEST, Block::TNT, Block::RED_MUSHROOM] {
            let models: Vec<_> = (0..500)
                .map(|i| placed(block, glam::Mat4::from_translation(Vec3::X * i as f32), Overlay::None))
                .collect();
            let mut best = std::time::Duration::MAX;
            let mut count = 0;
            for _ in 0..200 {
                let start = std::time::Instant::now();
                count = std::hint::black_box(vertices(&models, DVec3::ZERO, 0.0, &mut masks)).opaque.len();
                best = best.min(start.elapsed());
            }
            println!("500 placed {block:?}: {:.0} us, {count} vertices", best.as_secs_f64() * 1e6);
        }
    }
}
