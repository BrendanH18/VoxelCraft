//! R15d (AUT-04c): the open book on a lectern, Java 26.3's
//! `LecternRenderer` drawing `BookModel`. Its seven parts are Java's
//! `BookModel.createBodyLayer` boxes with Java's texture offsets on a
//! 64 × 32 sheet, posed as `LecternRenderer`'s fixed `BOOK_STATE`
//! (`State.forAnimation(0, 0.1, 0.9, 1.2)`: openness 1.5, page flips 0.1
//! and 0.9), placed at `(0.5, 1.0625, 0.5)` in the cell, turned
//! `-getClockWise().toYRot()` about y and 67.5° about z, then moved
//! 0.125 down. The sheet is original art in the layout of Java's
//! `entity/enchantment/enchanting_table_book.png`, a texture of the mob
//! atlas since v1.14 Track 19, so that a resource pack can replace it.
//! [`super::table_book`] draws the same book over an enchanting table.

use super::*;

/// `BookModel.State.forAnimation(0, 0.1, 0.9, 1.2)`'s openness:
/// `(sin(0 * 0.02) * 0.1 + 1.25) * 1.2`.
const OPENNESS: f32 = 1.5;
const PAGE_FLIP_1: f32 = 0.1;
const PAGE_FLIP_2: f32 = 0.9;
/// `LecternRenderer.BOOK_STATE`.
const BOOK_STATE: State = State { openness: OPENNESS, flips: [PAGE_FLIP_1, PAGE_FLIP_2] };

/// `BookModel.State`: how far it is open (radians) and how far each loose
/// page has turned.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct State {
    pub openness: f32,
    pub flips: [f32; 2],
}

/// One `BookModel` part: its pose (`x` offset in model pixels and `yRot`)
/// and its one `addBox(min, size)` at `texOffs`.
#[derive(Clone, Copy, Debug)]
struct Part {
    offset: Vec3,
    y_rot: f32,
    min: Vec3,
    size: Vec3,
    tex: (f32, f32),
}

/// The seven parts after `BookModel.setupAnim(state)`.
fn parts(state: State) -> [Part; 7] {
    let open = state.openness;
    let page_x = crate::knockback::mth_sin(f64::from(open));
    let part = |offset: Vec3, y_rot: f32, min: [f32; 3], size: [f32; 3], tex: (f32, f32)| Part {
        offset,
        y_rot,
        min: Vec3::from_array(min),
        size: Vec3::from_array(size),
        tex,
    };
    let page = |flip: f32| {
        part(Vec3::new(page_x, 0.0, 0.0), open - open * 2.0 * flip, [0.0, -4.0, 0.0], [5.0, 8.0, 0.005], (24.0, 10.0))
    };
    [
        part(Vec3::new(0.0, 0.0, -1.0), PI + open, [-6.0, -5.0, -0.005], [6.0, 10.0, 0.005], (0.0, 0.0)),
        part(Vec3::new(0.0, 0.0, 1.0), -open, [0.0, -5.0, -0.005], [6.0, 10.0, 0.005], (16.0, 0.0)),
        part(Vec3::ZERO, FRAC_PI_2, [-1.0, -5.0, 0.0], [2.0, 10.0, 0.005], (12.0, 0.0)),
        part(Vec3::new(page_x, 0.0, 0.0), open, [0.0, -4.0, -0.99], [5.0, 8.0, 1.0], (0.0, 10.0)),
        part(Vec3::new(page_x, 0.0, 0.0), -open, [0.0, -4.0, -0.01], [5.0, 8.0, 1.0], (12.0, 10.0)),
        page(state.flips[0]),
        page(state.flips[1]),
    ]
}

/// Java's `ModelPart.Cube` faces of a box: each face's four corners and
/// its texture rectangle `(u1, v1, u2, v2)`, corner 0 taking `(u2, v1)`,
/// 1 `(u1, v1)`, 2 `(u1, v2)` and 3 `(u2, v2)` (`ModelPart.Polygon`).
fn faces(p: &Part) -> [([Vec3; 4], [f32; 4]); 6] {
    let (lo, hi) = (p.min, p.min + p.size);
    let v = |x: bool, y: bool, z: bool| {
        Vec3::new(if x { hi.x } else { lo.x }, if y { hi.y } else { lo.y }, if z { hi.z } else { lo.z })
    };
    let (v0, v1, v2, v3) = (v(false, false, false), v(true, false, false), v(true, true, false), v(false, true, false));
    let (v4, v5, v6, v7) = (v(false, false, true), v(true, false, true), v(true, true, true), v(false, true, true));
    let (w, h, d) = (p.size.x, p.size.y, p.size.z);
    let (u, t) = p.tex;
    let (f4, f5) = (u, u + d);
    let (f6, f7) = (f5 + w, f5 + w + w);
    let (f8, f9) = (f5 + w + d, f5 + w + d + w);
    let (f10, f11, f12) = (t, t + d, t + d + h);
    [
        ([v5, v4, v0, v1], [f5, f10, f6, f11]),
        ([v2, v3, v7, v6], [f6, f11, f7, f10]),
        ([v0, v4, v7, v3], [f4, f11, f5, f12]),
        ([v1, v0, v3, v2], [f5, f11, f6, f12]),
        ([v5, v1, v2, v6], [f6, f11, f8, f12]),
        ([v4, v5, v6, v7], [f8, f11, f9, f12]),
    ]
}

/// `LecternRenderer.submit`'s pose for a lectern facing `facing`: model
/// pixels to blocks from the cell's minimum corner.
fn pose(facing: crate::world::block::Facing) -> impl Fn(Vec3) -> Vec3 {
    use crate::world::block::Facing;
    // `Direction.getClockWise().toYRot()`: south 0, west 90, north 180, east 270.
    let y_rot: f32 = match facing {
        Facing::North => 270.0,
        Facing::East => 0.0,
        Facing::South => 90.0,
        Facing::West => 180.0,
    };
    let turn = Quat::from_rotation_y((-y_rot).to_radians()) * Quat::from_rotation_z(67.5f32.to_radians());
    move |v: Vec3| Vec3::new(0.5, 1.0625, 0.5) + turn * (Vec3::new(0.0, -0.125, 0.0) + v / 16.0)
}

/// The book's triangles for the cell at `rel` (its minimum corner,
/// camera-relative), `place` putting the model's pixels in the cell.
pub(super) fn push_book(
    out: &mut EntityMesh,
    rel: Vec3,
    place: impl Fn(Vec3) -> Vec3,
    state: State,
    light: ([u8; 4], u8),
) {
    for part in parts(state) {
        let turn = Quat::from_rotation_y(part.y_rot);
        for (corners, [u1, v1, u2, v2]) in faces(&part) {
            let at = corners.map(|v| place(part.offset + turn * v));
            let normal = (at[1] - at[0]).cross(at[2] - at[1]).normalize_or_zero();
            let uv = [[u2, v1], [u1, v1], [u1, v2], [u2, v2]];
            let corners = std::array::from_fn(|i| (rel + at[i], uv[i]));
            let face =
                skins::standing::Face { tex: skins::ENCHANTING_TABLE_BOOK, corners, colors: [[255; 3]; 4], normal };
            face.push(out, light, false);
        }
    }
}

/// The light a block's own model is drawn in, at its cell.
pub(super) fn cell_light(world: &crate::world::World, p: glam::IVec3) -> ([u8; 4], u8) {
    let sky = crate::entity::sky_light(world, p.as_dvec3() + DVec3::splat(0.5));
    ([(sky * 255.0) as u8, 0, 0, 0], world.block_light(p) * 17)
}

/// Every lectern holding a book within Java's 64 blocks
/// (`BlockEntityRenderer.shouldRender`).
pub fn build_lectern_books(
    world: &crate::world::World,
    camera: DVec3,
    view: impl Into<crate::entity::draw_distance::DrawDistance>,
    out: &mut EntityMesh,
) {
    let view = view.into();
    for (p, facing) in world.lectern_books() {
        let centre = p.as_dvec3() + DVec3::splat(0.5);
        if !view.conduit(centre, camera) {
            continue;
        }
        push_book(out, (p.as_dvec3() - camera).as_vec3(), pose(facing), BOOK_STATE, cell_light(world, p));
    }
}

/// Paints the sheet: leather
/// covers and a spine above, the page blocks and a loose page below, in
/// Java's 64 × 32 layout. Original art.
pub(super) fn paint(img: &mut skins::Image) {
    let hash = |x: usize, y: usize, s: u32| {
        let mut h = (x as u32).wrapping_mul(0x9E37_79B1) ^ (y as u32).wrapping_mul(0x85EB_CA77) ^ s;
        h ^= h >> 15;
        h = h.wrapping_mul(0x2C1B_3C6D);
        h ^= h >> 12;
        (h & 0xFF) as f32 / 255.0
    };
    let mut put = |x: usize, y: usize, rgb: [f32; 3]| {
        let [r, g, b] = rgb.map(|c| c.clamp(0.0, 255.0) as u8);
        img.set(x as i32, y as i32, [r, g, b, 255]);
    };
    // Covers: (0..12, 0..10) and (16..28, 0..10), each an outer and inner
    // face of 6 × 10: grained brown leather with a darker rim and a pale
    // tooled frame on the outer face.
    for (u0, outer_first) in [(0usize, true), (16, false)] {
        for face in 0..2 {
            let outer = (face == 0) == outer_first;
            let fx = u0 + face * 6;
            for y in 0..10 {
                for x in 0..6 {
                    let grain = hash(fx + x, y, 11) * 18.0 - 9.0;
                    let rim = x == 0 || x == 5 || y == 0 || y == 9;
                    let frame = outer && !rim && (x == 1 || x == 4 || y == 1 || y == 8) && (x + y) % 2 == 0;
                    let base = if !outer {
                        [122.0, 78.0, 48.0]
                    } else if rim {
                        [74.0, 42.0, 26.0]
                    } else if frame {
                        [176.0, 140.0, 82.0]
                    } else {
                        [112.0, 66.0, 38.0]
                    };
                    put(fx + x, y, base.map(|c| c + grain));
                }
            }
        }
    }
    // Spine: (12..16, 0..10), dark leather with two raised bands.
    for y in 0..10 {
        for x in 12..16 {
            let band = y == 2 || y == 7;
            let grain = hash(x, y, 23) * 14.0 - 7.0;
            let base = if band { [142.0, 98.0, 58.0] } else { [84.0, 48.0, 30.0] };
            put(x, y, base.map(|c| c + grain));
        }
    }
    // Page blocks: (0..24, 10..19). The 5 × 8 faces carry ruled lines of
    // writing; the 1-texel edges and the top strip are the stacked page
    // edges, light and darker in turn.
    for y in 10..19 {
        for x in 0..24 {
            let lx = x % 12;
            let edge = y == 10 || lx == 0 || lx == 6;
            let paper = 222.0 + hash(x, y, 31) * 10.0;
            let rgb = if edge {
                let stripe = if (x + y) % 2 == 0 { 0.0 } else { -26.0 };
                [paper + stripe - 6.0, paper + stripe - 14.0, paper + stripe - 40.0]
            } else {
                let face_x = if lx < 6 { lx - 1 } else { lx - 7 };
                let line = (y - 11) % 2 == 1 && (1..4).contains(&face_x.min(4)) && hash(x, y, 37) > 0.25;
                if line { [150.0, 136.0, 112.0] } else { [paper, paper - 8.0, paper - 30.0] }
            };
            put(x, y, rgb);
        }
    }
    // The loose page: (24..34, 10..18), both sides written.
    for y in 10..18 {
        for x in 24..34 {
            let paper = 228.0 + hash(x, y, 41) * 8.0;
            let lx = (x - 24) % 5;
            let line = y % 2 == 1 && (1..4).contains(&lx) && y < 17 && hash(x, y, 43) > 0.2;
            put(x, y, if line { [150.0, 136.0, 112.0] } else { [paper, paper - 8.0, paper - 30.0] });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::block::Facing;

    /// Java's `BookModel` boxes and their texture rectangles: the lids'
    /// faces at (0, 0) and (16, 0), the spine at (12, 0), the page blocks
    /// at (0, 10) and (12, 10), the loose pages at (24, 10).
    #[test]
    fn parts_take_javas_boxes_and_texture_layout() {
        let p = parts(BOOK_STATE);
        let rect = |i: usize, f: usize, want: [f32; 4], what: &str| {
            let got = faces(&p[i])[f].1;
            assert!(got.iter().zip(want).all(|(a, b)| (a - b).abs() < 1e-4), "{what}: {got:?}");
        };
        rect(0, 3, [0.005, 0.005, 6.005, 10.005], "left lid, its north face");
        rect(1, 3, [16.005, 0.005, 22.005, 10.005], "right lid");
        rect(2, 3, [12.005, 0.005, 14.005, 10.005], "spine");
        rect(3, 3, [1.0, 11.0, 6.0, 19.0], "left pages' north face");
        rect(4, 5, [19.0, 11.0, 24.0, 19.0], "right pages' south face");
        rect(5, 3, [24.005, 10.005, 29.005, 18.005], "a loose page");
        // `setupAnim`: openness 1.5, flips 0.1 and 0.9.
        assert!((p[0].y_rot - (PI + 1.5)).abs() < 1e-6 && (p[1].y_rot + 1.5).abs() < 1e-6);
        assert!((p[5].y_rot - 1.2).abs() < 1e-5 && (p[6].y_rot + 1.2).abs() < 1e-5);
        assert!((p[3].offset.x - 1.5f32.sin()).abs() < 1e-3);
        // Every texel a face samples is painted.
        let sheet = &skins::textures()[usize::from(skins::ENCHANTING_TABLE_BOOK)];
        for part in &p {
            for (_, [u1, v1, u2, v2]) in faces(part) {
                let (x, y) = (((u1 + u2) / 2.0) as usize, ((v1 + v2) / 2.0) as usize);
                assert_eq!(sheet.get(x as i32, y as i32)[3], 255, "{part:?} at {x}, {y}");
            }
        }
    }

    /// `LecternRenderer`'s pose: the book's spine lies on the board's
    /// slope above the lectern (the cell's middle, near its top), turned
    /// with the lectern: a quarter turn of the facing turns the book a
    /// quarter about the cell's vertical axis.
    #[test]
    fn the_book_sits_on_the_board_and_turns_with_the_lectern() {
        let spine = pose(Facing::North)(Vec3::ZERO);
        assert!((spine.x - 0.5).abs() < 0.13 && (spine.z - 0.5).abs() < 0.13, "{spine}");
        assert!((0.9..1.1).contains(&spine.y), "{spine}");
        // From any side the near face of each part's box shows, and the
        // lids' and pages' other sides don't.
        let mut out = EntityMesh::default();
        push_book(&mut out, Vec3::new(-0.5, -2.0, -3.0), pose(Facing::North), BOOK_STATE, ([255, 0, 0, 0], 0));
        assert!((7 * 6..=7 * 18).contains(&out.len()), "{}", out.len());
        assert!(out.iter().all(|v| v.torch[1] == skins::SKIN_MATERIAL && v.light[0] == 255));
        let centre = Vec3::new(0.5, 0.0, 0.5);
        for (a, b) in [(Facing::North, Facing::East), (Facing::East, Facing::South), (Facing::South, Facing::West)] {
            let (p, q) = (pose(a)(Vec3::new(3.0, 0.0, 0.0)) - centre, pose(b)(Vec3::new(3.0, 0.0, 0.0)) - centre);
            let turned = Quat::from_rotation_y(-FRAC_PI_2) * p;
            assert!((turned - q).length() < 1e-4, "{a:?} to {b:?}: {turned} vs {q}");
        }
    }
}
