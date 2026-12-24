//! Signs and shelf items, drawn outside the chunk meshes like Java's block
//! entity renderers: sign boards and posts as Java 26.3's sign block
//! models (`template_sign_rot_*`, `template_wall_sign`,
//! `template_hanging_sign_*`, baked from the jar with their UVs, v1.0
//! second gap round R6b), their text placed as `StandingSignRenderer`
//! and `HangingSignRenderer` place it, and the items on shelves as
//! `ShelfRenderer` places them. Bodies and shelf items are rebuilt each
//! frame for the signs and shelves within [`RANGE`] blocks; sign text is
//! laid out once per side and kept in a [`TextCache`] until its text,
//! colour, glow, block state or font changes.

use glam::{DVec3, IVec3, Vec3};
use rustc_hash::FxHashMap;

use super::BlockModel;
use super::block_model::{BlockVertex, FACE_SHADE, FaceLight};
use crate::entity::model::EntityVertex;
use crate::world::World;
use crate::world::block::Block;
use crate::world::wood::entities::{SignText, text_color};
use crate::world::wood::signs::{Mount, Sign};
use crate::world::wood::{self, shelves};
use voxelcraft::font;

/// Java's default block entity view distance.
pub const RANGE: f64 = 64.0;
/// Java draws the glow outline within 16 blocks (`OUTLINE_RENDER_DISTANCE`).
const OUTLINE_RANGE: f64 = 16.0;

/// A sign body to draw: 26.3's sign block model for its mount, turned as
/// its blockstate turns it (v1.0 second gap round R6b: the baked faces, in
/// the wood's sign texture).
#[derive(Clone, Debug)]
pub struct SignModel {
    pub cell: IVec3,
    pub(super) faces: Vec<voxelcraft::mesh::JavaItemFace>,
    pub sky_light: f32,
    pub block_light: f32,
}

/// The body of `sign`: its block model's baked faces.
pub(super) fn faces(sign: Sign) -> Vec<voxelcraft::mesh::JavaItemFace> {
    use voxelcraft::mesh::SignRow;
    let row = match sign.mount {
        Mount::Standing { rotation } => SignRow::Standing(rotation),
        Mount::Wall { facing } => SignRow::Wall(facing),
        Mount::Hanging { rotation, attached } => SignRow::Hanging { rotation, attached },
        Mount::WallHanging { facing } => SignRow::WallHanging(facing),
    };
    let hanging = matches!(sign.mount, Mount::Hanging { .. } | Mount::WallHanging { .. });
    voxelcraft::mesh::java_sign_faces(row, voxelcraft::content::big_art::sign_layer(sign.kind as u8, hanging))
}

pub(super) fn light(world: &World, cell: IVec3) -> (f32, f32) {
    let centre = cell.as_dvec3() + DVec3::splat(0.5);
    (crate::entity::sky_light(world, centre), world.block_light(cell) as f32 / 15.0)
}

/// Sign bodies within [`RANGE`] of `camera`.
pub fn models(world: &World, camera: DVec3) -> Vec<SignModel> {
    let mut out = Vec::new();
    for (&cell, _) in world.wood_entities().signs() {
        if (cell.as_dvec3() + DVec3::splat(0.5)).distance_squared(camera) > RANGE * RANGE {
            continue;
        }
        let Some(sign) = world.get_block(cell).and_then(wood::signs::sign) else { continue };
        let (sky_light, block_light) = light(world, cell);
        out.push(SignModel { cell, faces: faces(sign), sky_light, block_light });
    }
    out
}

/// Triangles of `models`, camera-relative, for the block model pass.
pub fn vertices(models: &[SignModel], camera: DVec3, out: &mut Vec<BlockVertex>) {
    for m in models {
        let origin = (m.cell.as_dvec3() - camera).as_vec3();
        for f in &m.faces {
            let layer = FaceLight::Block(f.shade).layer(f.layer);
            for i in [0, 1, 2, 2, 3, 0] {
                out.push(BlockVertex {
                    pos: (origin + Vec3::from_array(f.corners[i])).to_array(),
                    uv: f.uv[i],
                    layer,
                    light: [m.sky_light, FACE_SHADE[f.shade.min(5)], m.block_light],
                    tint: [255; 4],
                });
            }
        }
    }
}

// ---- Text ------------------------------------------------------------------

/// The part of `line` a sign shows in `max` font pixels: the first line
/// Java's renderer wraps it to (`font.split(line, maxWidth).get(0)`), or
/// the whole line when the pre-v0.18 font fitted all of it, so signs
/// written then keep every character they showed
/// ([`font::legacy_prefix`]). A line longer than the old editor allowed
/// (from a command or another tool) is Java's first line, split at the
/// last space that fits rather than cut by character (v1.2 Track 6,
/// BLD-01a).
pub fn fitted(line: &str, max: i32) -> &str {
    let java = font::first_line(line, max);
    if java.len() < line.len() && font::legacy_prefix(line, max).len() == line.len() { line } else { java }
}

/// Where a sign side's text sits: its centre, its right and its out-of-face
/// direction, and the size of a font pixel, all in world space.
fn text_frame(sign: Sign, cell: IVec3, front: bool) -> (DVec3, DVec3, DVec3, f64) {
    let yaw = (sign.yaw_degrees() as f64).to_radians();
    let (sin, cos) = yaw.sin_cos();
    let right = DVec3::new(cos, 0.0, sin);
    let out = DVec3::new(-sin, 0.0, cos);
    // (height of the line block's middle, distance in front of the centre),
    // as the renderers' text transformations.
    let (y, z, scale) = match sign.mount {
        Mount::Standing { .. } => (0.5 + 1.0 / 3.0, 0.046_666_667, 1.0 / 96.0),
        Mount::Wall { .. } => (0.5 - 0.3125 + 1.0 / 3.0, -0.4375 + 0.046_666_667, 1.0 / 96.0),
        Mount::Hanging { .. } | Mount::WallHanging { .. } => (0.9375 - 0.3125 - 0.32, 0.073, 0.014_062_5),
    };
    let base = cell.as_dvec3() + DVec3::new(0.5, y, 0.5);
    if front {
        (base + out * z, right, out, scale)
    } else {
        // The back side turns half round about the centre line; a wall
        // sign's back is pushed into its wall with the board.
        let back_z = match sign.mount {
            Mount::Wall { .. } => -0.4375 - 0.046_666_667,
            _ => -z,
        };
        (base + out * back_z, -right, -out, scale)
    }
}

struct Pen<'a> {
    out: &'a mut Vec<EntityVertex>,
    camera: DVec3,
    origin: DVec3,
    right: DVec3,
    normal: DVec3,
    scale: f64,
}

impl Pen<'_> {
    /// A rectangle `w` by `h` font pixels whose top left is (`x`, `y`),
    /// y down, `lift` font pixels toward the reader.
    fn rect(&mut self, (x, y, w, h): (f64, f64, f64, f64), lift: f64, color: [u8; 3], light: [u8; 4], torch: u8) {
        let at = |px: f64, py: f64| {
            (self.origin + self.right * (px * self.scale) - DVec3::Y * (py * self.scale) + self.normal * (lift * 0.002)
                - self.camera)
                .as_vec3()
        };
        let corners = [at(x, y + h), at(x + w, y + h), at(x + w, y), at(x, y)];
        for i in [0, 1, 2, 0, 2, 3] {
            self.out.push(EntityVertex {
                pos: corners[i].to_array(),
                uv: [0.0; 2],
                color: [color[0], color[1], color[2], 0],
                light,
                torch: [torch, 0, 0, 0],
            });
        }
    }

    /// v1.12 Track 6: one piece of styled ink ([`font::styled_ink`]) with
    /// its top left at (`x0`, `y0`) font pixels, leaning as italic does.
    fn ink(&mut self, ink: &font::Ink, (x0, y0): (f64, f64), lift: f64, color: [u8; 3], light: [u8; 4], torch: u8) {
        let at = |px: f64, py: f64| {
            (self.origin + self.right * (px * self.scale) - DVec3::Y * (py * self.scale) + self.normal * (lift * 0.002)
                - self.camera)
                .as_vec3()
        };
        let (x, y, w, h) = (x0 + f64::from(ink.x), y0 + f64::from(ink.y), f64::from(ink.w), f64::from(ink.h));
        let (top, bottom) = (f64::from(ink.top_shift), f64::from(ink.bottom_shift));
        let corners = [at(x + bottom, y + h), at(x + w + bottom, y + h), at(x + w + top, y), at(x + top, y)];
        for i in [0, 1, 2, 0, 2, 3] {
            self.out.push(EntityVertex {
                pos: corners[i].to_array(),
                uv: [0.0; 2],
                color: [color[0], color[1], color[2], 0],
                light,
                torch: [torch, 0, 0, 0],
            });
        }
    }

    /// One line of text, its glyph rows merged into runs.
    fn line(&mut self, line: &str, x0: f64, y0: f64, offset: (f64, f64), lift: f64, style: ([u8; 3], [u8; 4], u8)) {
        let (color, light, torch) = style;
        let mut pen = x0;
        for c in line.chars() {
            let glyph = font::glyph(c);
            for (x, y, n) in glyph.runs() {
                let (px, py) = (pen + x as f64 + offset.0, y0 + y as f64 + offset.1);
                self.rect((px, py, n as f64, 1.0), lift, color, light, torch);
            }
            pen += glyph.advance() as f64;
        }
    }
}

/// The font the sign text is laid out with: [`font::VERSION`], which
/// changes with any glyph's shape or advance. Cached text is keyed on it,
/// so a font switched at run time (a font option) must pass its own
/// version to [`text`].
pub const FONT_VERSION: u32 = font::VERSION;

/// Calls of [`text`] an unseen side stays cached for (split screen draws a
/// view per player, each its own call).
const KEEP_CALLS: u64 = 8;

/// One sign side's laid-out text, in the sign cell's own coordinates (the
/// cell's minimum corner at the origin), with its lighting left to fill in.
struct CachedSide {
    block: Block,
    text: SignText,
    origin: DVec3,
    normal: DVec3,
    verts: Vec<EntityVertex>,
    /// Ranges of `verts` in drawing order, marked when they are a glowing
    /// line's outline (drawn near the camera, or always for black text).
    runs: Vec<(u32, u32, bool)>,
    seen: u64,
}

/// Sign text laid out once and kept between frames (v0.18 Track 10). Each
/// side is rebuilt only when its text, colour or glow, the sign's block
/// state (mount, rotation, wood) or the font changes; a frame then copies
/// the cached vertices, moved to the camera and lit by the world.
#[derive(Default)]
pub struct TextCache {
    sides: FxHashMap<(IVec3, bool), CachedSide>,
    font: u32,
    calls: u64,
    /// Sides laid out since the cache was made (for tests and profiling).
    pub builds: u64,
}

#[cfg(test)]
impl TextCache {
    /// Sides currently cached.
    pub fn len(&self) -> usize {
        self.sides.len()
    }

    pub fn is_empty(&self) -> bool {
        self.sides.is_empty()
    }
}

/// Text of the signs within [`RANGE`] of `camera`, as entity geometry:
/// dyed text darkened to 40% and lit by the world, glowing text at full
/// colour and full brightness with a dark outline (Java's
/// `AbstractSignRenderer.submitSignText`). `font` is the font version
/// ([`FONT_VERSION`]) the cache is keyed on.
pub fn text(cache: &mut TextCache, font: u32, world: &World, camera: DVec3, out: &mut Vec<EntityVertex>) {
    if cache.font != font {
        cache.sides.clear();
        cache.font = font;
    }
    cache.calls += 1;
    let call = cache.calls;
    for (&cell, entity) in world.wood_entities().signs() {
        let distance = (cell.as_dvec3() + DVec3::splat(0.5)).distance(camera);
        if distance > RANGE {
            continue;
        }
        let Some(block) = world.get_block(cell) else { continue };
        let Some(sign) = wood::signs::sign(block) else { continue };
        let mut lighting = None;
        for front in [true, false] {
            let text = entity.side(front);
            if !text.has_message() {
                continue;
            }
            let side = cache.sides.entry((cell, front)).or_insert_with(|| CachedSide {
                block: Block::AIR,
                text: SignText::default(),
                origin: DVec3::ZERO,
                normal: DVec3::ZERO,
                verts: Vec::new(),
                runs: Vec::new(),
                seen: 0,
            });
            side.seen = call;
            if side.block != block || side.text != *text || side.runs.is_empty() {
                side.block = block;
                side.text.clone_from(text);
                lay_out(sign, cell, text, front, side);
                cache.builds += 1;
            }
            // Only the side facing the camera can be seen.
            if (camera - (cell.as_dvec3() + side.origin)).dot(side.normal) <= 0.0 {
                continue;
            }
            let (sky, block_light) = *lighting.get_or_insert_with(|| light(world, cell));
            let lit = [(sky.clamp(0.0, 1.0) * 255.0) as u8, 255, 0, 0];
            let torch = [(block_light.clamp(0.0, 1.0) * 255.0) as u8, 0, 0, 0];
            let outline = distance <= OUTLINE_RANGE || text.color == crate::color::DyeColor::Black;
            let offset = (cell.as_dvec3() - camera).as_vec3();
            out.reserve(side.verts.len());
            for &(start, end, is_outline) in &side.runs {
                if is_outline && !outline {
                    continue;
                }
                out.extend(side.verts[start as usize..end as usize].iter().map(|v| {
                    let mut v = *v;
                    v.pos = (Vec3::from_array(v.pos) + offset).to_array();
                    if !text.glowing {
                        v.light = lit;
                        v.torch = torch;
                    }
                    v
                }));
            }
        }
    }
    if !cache.sides.is_empty() {
        cache.sides.retain(|_, s| call - s.seen < KEEP_CALLS);
    }
}

/// Lays out one side of `sign` into `side`, relative to the cell's minimum
/// corner. Unlit text gets its light when drawn.
fn lay_out(sign: Sign, cell: IVec3, text: &SignText, front: bool, side: &mut CachedSide) {
    side.verts.clear();
    side.runs.clear();
    let (origin, right, normal, scale) = text_frame(sign, cell, front);
    side.origin = origin - cell.as_dvec3();
    side.normal = normal;
    let colour = text_color(text.color);
    let dark = if text.color == crate::color::DyeColor::Black && text.glowing {
        [0xF0, 0xEB, 0xCC]
    } else {
        colour.map(|c| (c as f32 * 0.4) as u8)
    };
    let emissive = [255, 255, 0, 255];
    let line_height = sign.line_height() as f64;
    let midpoint = 4.0 * line_height / 2.0;
    let mut runs = Vec::new();
    let mut pen = Pen { out: &mut side.verts, camera: cell.as_dvec3(), origin, right, normal, scale };
    for (i, line) in text.lines.iter().enumerate() {
        // v1.12 Track 6: a styled line's first line by width
        // (`font.split(component, maxWidth)`), each run in its own colour
        // where it has one (undarkened), the glow's 8× outline in the sign's
        // dark colour for the glyphs only (`Font.prepare8xTextOutline`).
        if let Some(styled) = &text.styled[i] {
            let Some(first) = voxelcraft::text::wrap(styled, sign.max_line_width() as i32).into_iter().next() else {
                continue;
            };
            if first.is_empty() {
                continue;
            }
            let x0 = -(voxelcraft::text::width(&first) / 2) as f64;
            let y0 = i as f64 * line_height - midpoint;
            let mut inks = Vec::new();
            font::styled_ink(&first, font::obfuscated_pick, |ink| inks.push(ink));
            let rgb = |c: Option<u32>, base: [u8; 3]| c.map_or(base, |c| [(c >> 16) as u8, (c >> 8) as u8, c as u8]);
            let start = pen.out.len() as u32;
            if text.glowing {
                for d in [
                    (-1.0, 0.0),
                    (1.0, 0.0),
                    (0.0, -1.0),
                    (0.0, 1.0),
                    (-1.0, -1.0),
                    (1.0, 1.0),
                    (-1.0, 1.0),
                    (1.0, -1.0),
                ] {
                    for ink in inks.iter().filter(|i| i.glyph) {
                        pen.ink(ink, (x0 + d.0, y0 + d.1), 1.0, dark, emissive, 0);
                    }
                }
                let middle = pen.out.len() as u32;
                runs.push((start, middle, true));
                for ink in &inks {
                    pen.ink(ink, (x0, y0), 2.0, rgb(ink.color, colour), emissive, 0);
                }
                runs.push((middle, pen.out.len() as u32, false));
            } else {
                for ink in &inks {
                    pen.ink(ink, (x0, y0), 1.0, rgb(ink.color, dark), [0; 4], 0);
                }
                runs.push((start, pen.out.len() as u32, false));
            }
            continue;
        }
        let line = fitted(line, sign.max_line_width() as i32);
        if line.is_empty() {
            continue;
        }
        // Java: `-font.width(line) / 2`, in whole font pixels.
        let x0 = -(font::width(line) / 2) as f64;
        let y0 = i as f64 * line_height - midpoint;
        let start = pen.out.len() as u32;
        if text.glowing {
            for d in
                [(-1.0, 0.0), (1.0, 0.0), (0.0, -1.0), (0.0, 1.0), (-1.0, -1.0), (1.0, 1.0), (-1.0, 1.0), (1.0, -1.0)]
            {
                pen.line(line, x0, y0, d, 1.0, (dark, emissive, 0));
            }
            let middle = pen.out.len() as u32;
            runs.push((start, middle, true));
            pen.line(line, x0, y0, (0.0, 0.0), 2.0, (colour, emissive, 0));
            runs.push((middle, pen.out.len() as u32, false));
        } else {
            pen.line(line, x0, y0, (0.0, 0.0), 1.0, (dark, [0; 4], 0));
            runs.push((start, pen.out.len() as u32, false));
        }
    }
    // An empty layout (no line fits) still counts as built.
    if runs.is_empty() {
        runs.push((0, 0, false));
    }
    side.runs = runs;
}

// ---- Shelf items -------------------------------------------------------

/// The items on shelves within [`RANGE`] of `camera`, as Java's
/// `ShelfRenderer` places them (v1.0 gap track 6c): from the cell's centre,
/// turned to the shelf's facing (`-toYRot`), the slot's offset of 5/16
/// across and a quarter back, a quarter size, then the item's model with
/// its `on_shelf` display transform, raised so the middle of its bounds
/// (`getModelBoundingBox`) sits there. Java's `align_items_to_bottom` is
/// only ever read from saved data, so items are always centred.
pub fn shelf_items(world: &World, camera: DVec3, out: &mut Vec<BlockModel>) {
    use glam::Mat4;
    use voxelcraft::content::{item_display, item_models};
    for (&cell, items) in world.wood_entities().shelves() {
        if (cell.as_dvec3() + DVec3::splat(0.5)).distance_squared(camera) > RANGE * RANGE {
            continue;
        }
        let Some(shelf) = world.get_block(cell).and_then(shelves::shelf) else { continue };
        let (sky_light, block_light) = light(world, cell);
        // `Direction.toYRot`: south 0, west 90, north 180, east 270.
        let y_rot = match shelf.facing {
            crate::world::block::Facing::South => 0.0f32,
            crate::world::block::Facing::West => 90.0,
            crate::world::block::Facing::North => 180.0,
            crate::world::block::Facing::East => 270.0,
        };
        for (slot, stack) in items.iter().enumerate() {
            let Some(stack) = stack else { continue };
            // v1.8 Track 3: a resource pack's model for a stack on a shelf.
            use voxelcraft::resource_pack::models as pack;
            let view = pack::View::new(pack::DisplayContext::OnShelf, pack::Holder::Thing);
            let _view = pack::enter(view);
            let mesh = item_models::has_mesh_for(stack).then_some((*stack, item_models::Context::OnShelf, view));
            let block = if mesh.is_some() { None } else { crate::item::model_block(stack) };
            let icon = match (mesh, block) {
                (None, None) => crate::item::stack_flat_layer(stack),
                _ => None,
            };
            let local = item_models::Context::OnShelf.matrix(&item_display::drawn(stack));
            let (low, high) = super::block_model::extent_y(stack, block, local);
            let transform = Mat4::from_translation((cell.as_dvec3() - camera).as_vec3() + Vec3::splat(0.5))
                * Mat4::from_rotation_y((-y_rot).to_radians())
                * Mat4::from_translation(Vec3::new((slot as f32 - 1.0) * 0.3125, 0.0, -0.25))
                * Mat4::from_scale(Vec3::splat(0.25))
                * Mat4::from_translation(Vec3::new(0.0, -(low + high) / 2.0, 0.0))
                * local;
            out.push(BlockModel {
                outline: None,
                loose: None,
                patterns: None,
                lid: None,
                swing: None,
                min: DVec3::ZERO,
                size: 1.0,
                block: block.unwrap_or(Block::AIR),
                sky_light,
                block_light,
                yaw: 0.0,
                icon,
                orient: None,
                tint: crate::inventory::components::dye_tint_bytes(*stack),
                glint: stack.has_foil(),
                translucent: crate::item::translucent(stack),
                mesh,
                transform: Some(transform),
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::world::block::Facing;
    use crate::world::chunk::ChunkData;
    use crate::world::terrain::Generator;
    use crate::world::wood::Kind;

    const AT: IVec3 = IVec3::new(8, 145, 8);

    fn world() -> World {
        let mut w = World::new_remote(Arc::new(Generator::new(7)), 2);
        w.receive_chunk(IVec3::new(0, 4, 0), Arc::new(ChunkData::Uniform(Block::AIR)));
        w
    }

    #[test]
    fn lines_are_cut_to_the_sign_width() {
        // Accented letters are two bytes; the cut falls between characters.
        let long = "É".repeat(40);
        let cut = fitted(&long, 90);
        assert_eq!(cut.chars().count(), 15, "15 six-pixel letters are 90 pixels");
        assert!(font::width(cut) <= 90);
        assert_eq!(fitted("Hi", 60), "Hi");
        // Java wraps at the last space that fits and shows the first line.
        assert_eq!(fitted("Grüße aus Zürich und Köln", 60), "Grüße aus");
    }

    /// v1.2 Track 6 (BLD-01a): an over-long line shows Java's first line,
    /// cut at the last space that fits (`StringSplitter.LineBreakFinder`),
    /// or by character in a word with no space, never the old font's
    /// character cut.
    #[test]
    fn over_long_lines_split_at_words() {
        let line = "The quick brown fox jumps over the lazy dog";
        assert!(font::legacy_prefix(line, 90).len() < line.len(), "the old editor couldn't have written it");
        let shown = fitted(line, 90);
        assert_eq!(shown, font::first_line(line, 90));
        assert!(line.starts_with(shown) && line[shown.len()..].starts_with(' '), "{shown:?} ends at a word");
        assert!(font::width(shown) <= 90 && font::width(&line[..shown.len() + 5]) > 90);
        // Hanging signs' 60 pixels.
        let shown = fitted(line, 60);
        assert_eq!(shown, font::first_line(line, 60));
        assert!(line[shown.len()..].starts_with(' '), "{shown:?}");
        // One long word: by character.
        let word = "Pneumonoultramicroscopicsilicovolcanoconiosis";
        assert_eq!(fitted(word, 90), font::first_line(word, 90));
        assert!(font::width(fitted(word, 90)) <= 90);
    }

    #[test]
    fn signs_written_before_the_new_font_keep_their_text() {
        // Every printable ASCII line the old font let a sign show is still
        // shown whole, however the new widths compare.
        for c in ' '..='~' {
            let mut line = String::new();
            while font::legacy_prefix(&format!("{line}{c}"), 90).len() > line.len() {
                line.push(c);
            }
            assert_eq!(fitted(&line, 90), line, "{c:?}");
        }
    }

    #[test]
    fn sign_bodies_stay_in_their_cell_and_turn_with_the_sign() {
        let mounts = [
            Mount::Standing { rotation: 5 },
            Mount::Wall { facing: Facing::East },
            Mount::Hanging { rotation: 3, attached: true },
            Mount::WallHanging { facing: Facing::North },
        ];
        for mount in mounts {
            let sign = Sign { kind: Kind::Cherry, mount, wet: false };
            let faces = faces(sign);
            let model = SignModel { cell: AT, faces, sky_light: 1.0, block_light: 0.0 };
            let mut v = Vec::new();
            vertices(std::slice::from_ref(&model), AT.as_dvec3(), &mut v);
            // v1.0 second gap round R6b: 26.3's sign models, in the wood's
            // sign texture.
            assert_eq!(v.len(), model.faces.len() * 6, "{mount:?}");
            let hanging = matches!(mount, Mount::Hanging { .. } | Mount::WallHanging { .. });
            let layer = voxelcraft::content::big_art::sign_layer(Kind::Cherry as u8, hanging);
            assert!(!v.is_empty() && v.iter().all(|p| p.layer as u16 == layer), "{mount:?}");
            for (face, quad) in model.faces.iter().zip(v.as_chunks::<6>().0) {
                assert!(quad.iter().all(|p| p.layer >> 16 == face.shade as u32 + 1), "{mount:?}");
            }
            // A turned body may reach past its cell only by the standing
            // board's diagonal overhang.
            for p in &v {
                assert!(p.pos.iter().all(|&c| (-0.25..=1.25).contains(&c)), "{mount:?}: {:?}", p.pos);
            }
        }
    }

    #[test]
    fn text_is_drawn_on_the_side_the_camera_sees() {
        let mut w = world();
        w.set_block(AT - IVec3::Y, Block::STONE);
        let sign = Sign { kind: Kind::Oak, mount: Mount::Standing { rotation: 0 }, wet: false };
        w.set_block(AT, sign.block());
        w.set_sign_text(AT, true, ["Hello".into(), String::new(), String::new(), String::new()]).unwrap();
        let centre = AT.as_dvec3() + DVec3::splat(0.5);
        // Rotation 0 faces south (+z): seen from there, not from the north.
        let mut front = Vec::new();
        text(&mut TextCache::default(), FONT_VERSION, &w, centre + DVec3::new(0.0, 0.5, 4.0), &mut front);
        assert!(!front.is_empty());
        let mut back = Vec::new();
        text(&mut TextCache::default(), FONT_VERSION, &w, centre + DVec3::new(0.0, 0.5, -4.0), &mut back);
        assert!(back.is_empty(), "the back side has no text");
        let mut far = Vec::new();
        text(&mut TextCache::default(), FONT_VERSION, &w, centre + DVec3::new(0.0, 0.5, RANGE + 1.0), &mut far);
        assert!(far.is_empty(), "beyond the block entity range");
        assert_eq!(models(&w, centre).len(), 1);
    }

    /// A world with a lit oak sign at `AT` saying "Hello" on its front.
    fn signed() -> World {
        let mut w = world();
        w.set_block(AT - IVec3::Y, Block::STONE);
        let sign = Sign { kind: Kind::Oak, mount: Mount::Standing { rotation: 3 }, wet: false };
        w.set_block(AT, sign.block());
        w.set_sign_text(AT, true, ["Hello".into(), "World".into(), String::new(), String::new()]).unwrap();
        w
    }

    fn draw(cache: &mut TextCache, w: &World, camera: DVec3) -> Vec<EntityVertex> {
        let mut out = Vec::new();
        text(cache, FONT_VERSION, w, camera, &mut out);
        out
    }

    #[test]
    fn cached_text_is_laid_out_once_and_redrawn_unchanged() {
        let w = signed();
        let camera = AT.as_dvec3() + DVec3::new(0.5, 1.0, 6.0);
        let mut cache = TextCache::default();
        let first = draw(&mut cache, &w, camera);
        assert!(!first.is_empty());
        assert_eq!((cache.builds, cache.len()), (1, 1), "the back side has no message");
        for _ in 0..5 {
            assert_eq!(draw(&mut cache, &w, camera), first);
        }
        assert_eq!(cache.builds, 1, "frames after the first reuse the layout");
        // A fresh cache lays out the same geometry.
        assert_eq!(draw(&mut TextCache::default(), &w, camera), first);
    }

    #[test]
    fn cached_text_follows_the_camera_without_a_rebuild() {
        let w = signed();
        let camera = AT.as_dvec3() + DVec3::new(0.5, 1.0, 6.0);
        let mut cache = TextCache::default();
        let here = draw(&mut cache, &w, camera);
        let moved = DVec3::new(-1.25, -0.5, 2.0);
        let there = draw(&mut cache, &w, camera + moved);
        assert_eq!(cache.builds, 1);
        assert_eq!(here.len(), there.len());
        for (a, b) in here.iter().zip(&there) {
            let d = Vec3::from_array(a.pos) - moved.as_vec3() - Vec3::from_array(b.pos);
            assert!(d.abs().max_element() < 1e-4, "{d}");
            assert_eq!((a.color, a.light, a.torch), (b.color, b.light, b.torch));
        }
    }

    #[test]
    fn edits_dyes_glow_state_and_font_rebuild_the_text() {
        let mut w = signed();
        let camera = AT.as_dvec3() + DVec3::new(0.5, 1.0, 6.0);
        let mut cache = TextCache::default();
        let plain = draw(&mut cache, &w, camera);
        w.set_sign_text(AT, true, ["Hullo".into(), "World".into(), String::new(), String::new()]).unwrap();
        let edited = draw(&mut cache, &w, camera);
        assert_eq!(cache.builds, 2);
        assert_ne!(edited, plain);
        assert!(w.update_sign(AT, true, |t| t.color = crate::color::DyeColor::Red));
        let red = draw(&mut cache, &w, camera);
        assert_eq!(cache.builds, 3);
        assert_ne!(red[0].color, edited[0].color);
        assert!(w.update_sign(AT, true, |t| t.glowing = true));
        let near = draw(&mut cache, &w, camera);
        assert_eq!(cache.builds, 4);
        // Glowing text: an outline of eight copies near the camera, none
        // beyond 16 blocks for a coloured dye, without a rebuild.
        assert_eq!(near.len(), red.len() * 9);
        let far = draw(&mut cache, &w, camera + DVec3::new(0.0, 0.0, 20.0));
        assert_eq!(far.len(), red.len());
        assert_eq!(cache.builds, 4);
        // A new block state (turned sign) and a new font lay it out again.
        let turned = Sign { kind: Kind::Oak, mount: Mount::Standing { rotation: 2 }, wet: false };
        w.set_block(AT, turned.block());
        let _ = draw(&mut cache, &w, camera);
        assert_eq!(cache.builds, 5);
        let mut out = Vec::new();
        text(&mut cache, FONT_VERSION + 1, &w, camera, &mut out);
        assert_eq!(cache.builds, 6);
    }

    #[test]
    fn unlit_text_takes_the_current_light_without_a_rebuild() {
        let mut w = signed();
        let camera = AT.as_dvec3() + DVec3::new(0.5, 1.0, 6.0);
        let mut cache = TextCache::default();
        let before = draw(&mut cache, &w, camera);
        w.set_block(AT + IVec3::X, Block::GLOWSTONE);
        while !w.update_block_light_within(std::time::Duration::from_secs(5)) {}
        let after = draw(&mut cache, &w, camera);
        assert_eq!(cache.builds, 1);
        assert!(after[0].torch[0] > before[0].torch[0], "{:?} -> {:?}", before[0].torch, after[0].torch);
        assert_eq!(after[0].torch[0], (w.block_light(AT) as f32 / 15.0 * 255.0) as u8);
    }

    #[test]
    fn signs_out_of_sight_leave_the_cache() {
        let mut w = signed();
        let camera = AT.as_dvec3() + DVec3::new(0.5, 1.0, 6.0);
        let mut cache = TextCache::default();
        draw(&mut cache, &w, camera);
        w.set_block(AT, Block::AIR);
        for _ in 0..KEEP_CALLS {
            draw(&mut cache, &w, camera);
        }
        assert!(cache.is_empty());
    }

    /// The frame cost of sign text with and without the cache: 100 signs
    /// with four 15-character lines on both sides, every other one glowing.
    /// A cold cache lays every side out, as each frame did before the cache.
    /// `cargo test --profile ci --bin voxelcraft sign_text_frame_cost -- --ignored --nocapture`
    #[test]
    #[ignore = "timing report, run by hand"]
    fn sign_text_frame_cost() {
        let mut w = world();
        let line = || "Fifteen letters".to_string();
        for i in 0..100 {
            let at = AT + IVec3::new(i % 10 * 2 - 6, 0, i / 10 * 2 - 6);
            w.set_block(at - IVec3::Y, Block::STONE);
            let sign = Sign { kind: Kind::Oak, mount: Mount::Standing { rotation: (i % 16) as u8 }, wet: false };
            w.set_block(at, sign.block());
            for front in [true, false] {
                w.set_sign_text(at, front, [line(), line(), line(), line()]).unwrap();
                w.update_sign(at, front, |t| t.glowing = i % 2 == 0);
            }
        }
        let camera = AT.as_dvec3() + DVec3::new(0.5, 2.0, 0.5);
        let mut out = Vec::new();
        fn time(runs: u32, out: &mut Vec<EntityVertex>, f: &mut dyn FnMut(&mut Vec<EntityVertex>)) -> f64 {
            let start = std::time::Instant::now();
            for _ in 0..runs {
                out.clear();
                f(out);
            }
            start.elapsed().as_secs_f64() * 1000.0 / f64::from(runs)
        }
        let cold = time(50, &mut out, &mut |out| text(&mut TextCache::default(), FONT_VERSION, &w, camera, out));
        let mut cache = TextCache::default();
        text(&mut cache, FONT_VERSION, &w, camera, &mut Vec::new());
        let warm = time(200, &mut out, &mut |out| text(&mut cache, FONT_VERSION, &w, camera, out));
        println!("sign text: {} vertices; laid out every frame {cold:.3} ms, cached {warm:.3} ms", out.len());
        assert_eq!(cache.builds, 200, "both sides of 100 signs, laid out once");
    }

    #[test]
    fn shelf_items_sit_on_the_shelf_a_quarter_block_each() {
        use crate::inventory::Stack;
        use crate::item::Item;
        let mut w = world();
        let shelf = shelves::Shelf {
            kind: Kind::Spruce,
            facing: Facing::South,
            powered: false,
            chain: shelves::Chain::Unconnected,
            wet: false,
        };
        w.set_block(AT, shelf.block());
        let mut hotbar = [None; 9];
        hotbar[0] = Some(Stack::new(Item::from_block(Block::STONE), 1));
        hotbar[1] = Some(Stack::new(Item::STICK, 1));
        // Clicks on the front (south) face: slot 0 on the left, slot 2 on the right.
        let front = |x: f64| AT.as_dvec3() + DVec3::new(x, 0.5, 1.0);
        w.use_shelf(AT, IVec3::Z, front(0.1), &mut hotbar, 0, false).unwrap();
        w.use_shelf(AT, IVec3::Z, front(0.9), &mut hotbar, 1, false).unwrap();
        let mut models = Vec::new();
        shelf_items(&w, AT.as_dvec3(), &mut models);
        assert_eq!(models.len(), 2);
        assert_eq!((models[0].block, models[0].icon), (Block::STONE, None));
        assert!(models[1].icon.is_some(), "a stick draws as its sprite");
        // v1.0 gap track 6c: placed by Java's `ShelfRenderer` chain and the
        // `on_shelf` transform, a quarter of a block across, inside the cell
        // and centred at half height.
        let centre = |m: &BlockModel| m.transform.unwrap().transform_point3(Vec3::splat(0.5));
        for m in &models {
            let c = centre(m);
            assert!(c.min_element() > 0.0 && c.max_element() < 1.0, "{c}");
            assert!((c.y - 0.5).abs() < 1e-4, "{c}");
            let across = m.transform.unwrap().transform_vector3(Vec3::X).length();
            assert!((across - 0.25).abs() < 1e-4, "{across}");
        }
        // Left of the front as the player sees it (west, -x) for slot 0.
        assert!(centre(&models[0]).x < centre(&models[1]).x);
    }
}
