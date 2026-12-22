//! v1.14 Track 10: the iron golem and the snow golem on Java 26.4.1's
//! textured models.
//!
//! - The iron golem is `IronGolemModel` (128 × 128): a broad chest over a
//!   narrow waist, arms down to its shins and a long nose. It walks,
//!   swings and offers its poppy as `IronGolemModel.setupAnim` does, and
//!   rolls from side to side as it walks (`IronGolemRenderer.
//!   setupRotations`). `IronGolemCrackinessLayer`'s three textures lie
//!   over its own as it loses health, and `IronGolemFlowerLayer` holds the
//!   poppy out.
//! - The snow golem is `SnowGolemModel` (64 × 64): two snowballs and a
//!   head, each half a pixel smaller than its net, with sticks for arms
//!   that ride round with the upper snowball. `SnowGolemHeadLayer` puts
//!   the carved pumpkin block over its head until it is sheared.

use std::f32::consts::{FRAC_PI_2, PI};

use glam::Mat4;

use super::super::rig::{Bone, ROOT, Rig, bone, java_quat, jtex, jtexg};
use super::*;
use crate::world::block::{Block, Facing};

const ZERO: [f32; 3] = [0.0; 3];

// ---------------------------------------------------------- the iron golem

const BODY: usize = 0;
const LEFT_LEG: usize = 1;
const RIGHT_LEG: usize = 2;
const LEFT_ARM: usize = 3;
pub(super) const RIGHT_ARM: usize = 4;
const HEAD: usize = 5;

/// The chest and the waist (grown half a pixel).
static I_BODY: &[Cuboid] =
    &[jtex([-9.0, -2.0, -6.0], [18.0, 12.0, 11.0], [0, 40]), jtexg([-4.5, 10.0, -3.0], [9.0, 5.0, 6.0], 0.5, [0, 70])];
static I_LEFT_LEG: &[Cuboid] = &[jtex([-3.5, -3.0, -3.0], [6.0, 16.0, 5.0], [60, 0]).mirrored()];
static I_RIGHT_LEG: &[Cuboid] = &[jtex([-3.5, -3.0, -3.0], [6.0, 16.0, 5.0], [37, 0])];
static I_LEFT_ARM: &[Cuboid] = &[jtex([9.0, -2.5, -3.0], [4.0, 30.0, 6.0], [60, 58])];
static I_RIGHT_ARM: &[Cuboid] = &[jtex([-13.0, -2.5, -3.0], [4.0, 30.0, 6.0], [60, 21])];
/// The head and the nose.
static I_HEAD: &[Cuboid] =
    &[jtex([-4.0, -12.0, -5.5], [8.0, 10.0, 8.0], [0, 0]), jtex([-1.0, -5.0, -7.5], [2.0, 4.0, 2.0], [24, 0])];

/// `IronGolemModel.createBodyLayer`, in the humanoids' part order. The
/// arms turn about the middle of the chest, as Java's do.
pub(in crate::entity::model) static IRON_GOLEM_BONES: &[Bone] = &[
    bone(I_BODY, ROOT, [0.0, -7.0, 0.0], ZERO),
    bone(I_LEFT_LEG, ROOT, [5.0, 11.0, 0.0], ZERO),
    bone(I_RIGHT_LEG, ROOT, [-4.0, 11.0, 0.0], ZERO),
    bone(I_LEFT_ARM, ROOT, [0.0, -7.0, 0.0], ZERO),
    bone(I_RIGHT_ARM, ROOT, [0.0, -7.0, 0.0], ZERO),
    bone(I_HEAD, ROOT, [0.0, -7.0, -2.0], ZERO),
];

/// `Crackiness.GOLEM.byFraction`: the crack layer over the golem's own
/// texture, below three quarters, half and a quarter of its health.
fn cracks(m: &Mob) -> Option<Tex> {
    let health = m.health / m.max_health();
    let level = [0.25, 0.5, 0.75].iter().position(|&f| health < f)?;
    Some(skins::IRON_GOLEM_CRACKS + 2 - level as Tex)
}

/// `IronGolemModel.setupAnim` and `IronGolemRenderer.setupRotations`.
pub(in crate::entity::model) fn iron_golem(m: &Mob) -> Parts {
    let mut r = Rig::new(IRON_GOLEM_BONES);
    let (pos, speed) = (m.limb_phase, m.limb_amp);
    let wave = motion::triangle_wave(pos, 13.0);
    let attack = m.attack_anim / motion::TICK;
    let offer = m.offer_flower_tick();
    let (right, left) = if attack > 0.0 {
        let both = -2.0 + 1.5 * motion::triangle_wave(attack, 10.0);
        (both, both)
    } else if offer > 0 {
        (-0.8 + 0.025 * motion::triangle_wave(offer as f32, 70.0), 0.0)
    } else {
        ((-0.2 + 1.5 * wave) * speed, (-0.2 - 1.5 * wave) * speed)
    };
    r.x_rot(RIGHT_ARM, right);
    r.x_rot(LEFT_ARM, left);
    r.look(HEAD, m);
    r.x_rot(RIGHT_LEG, -1.5 * wave * speed);
    r.x_rot(LEFT_LEG, 1.5 * wave * speed);
    let mut p = r.parts();
    p.skin_all(skins::Skin::layers(&[Some(skins::IRON_GOLEM), cracks(m)]));
    if speed >= 0.01 {
        let roll = (((pos + 6.0) % 13.0 - 6.5).abs() - 3.25) / 3.25;
        p.turn_about(Vec3::ZERO, java_quat([0.0, 0.0, (6.5 * roll).to_radians()]));
    }
    p
}

/// `IronGolemFlowerLayer`: a poppy block from the right arm's pivot.
pub(super) fn flower(frame: Mat4, light: ([u8; 4], u8), out: &mut EntityMesh) {
    let layer = Mat4::from_translation(Vec3::new(-1.1875, 1.0625, -0.9375))
        * Mat4::from_translation(Vec3::splat(0.5))
        * Mat4::from_scale(Vec3::splat(0.5))
        * Mat4::from_rotation_x(-FRAC_PI_2)
        * Mat4::from_translation(Vec3::splat(-0.5));
    push_block(Block::POPPY, frame * layer, light, out);
}

// ---------------------------------------------------------- the snow golem

pub(super) const SNOW_HEAD: usize = 0;
const SNOW_LEFT_ARM: usize = 1;
const SNOW_RIGHT_ARM: usize = 2;
const SNOW_UPPER: usize = 3;
const SNOW_LOWER: usize = 4;

static S_HEAD: &[Cuboid] = &[jtexg([-4.0, -8.0, -4.0], [8.0, 8.0, 8.0], -0.5, [0, 0])];
static S_ARM: &[Cuboid] = &[jtexg([-1.0, 0.0, -1.0], [12.0, 2.0, 2.0], -0.5, [32, 0])];
static S_UPPER: &[Cuboid] = &[jtexg([-5.0, -10.0, -5.0], [10.0, 10.0, 10.0], -0.5, [0, 16])];
static S_LOWER: &[Cuboid] = &[jtexg([-6.0, -12.0, -6.0], [12.0, 12.0, 12.0], -0.5, [0, 36])];

/// `SnowGolemModel.createBodyLayer`: the head, the left and right arm,
/// the upper and the lower snowball.
pub(in crate::entity::model) static SNOW_GOLEM_BONES: &[Bone] = &[
    bone(S_HEAD, ROOT, [0.0, 4.0, 0.0], ZERO),
    bone(S_ARM, ROOT, [5.0, 6.0, 1.0], [0.0, 0.0, 1.0]),
    bone(S_ARM, ROOT, [-5.0, 6.0, -1.0], [0.0, PI, -1.0]),
    bone(S_UPPER, ROOT, [0.0, 13.0, 0.0], ZERO),
    bone(S_LOWER, ROOT, [0.0, 24.0, 0.0], ZERO),
];

/// `SnowGolemModel.setupAnim`: the upper snowball follows a quarter of the
/// head's turn, and the arms go round with it.
pub(in crate::entity::model) fn snow_golem(m: &Mob) -> Parts {
    let mut r = Rig::new(SNOW_GOLEM_BONES);
    r.look(SNOW_HEAD, m);
    let turn = m.head_yaw * 0.25;
    r.y_rot(SNOW_UPPER, turn);
    let (sin, cos) = turn.sin_cos();
    r.y_rot(SNOW_LEFT_ARM, turn);
    r.y_rot(SNOW_RIGHT_ARM, turn + PI);
    (r.at[SNOW_LEFT_ARM][0], r.at[SNOW_LEFT_ARM][2]) = (cos * 5.0, -sin * 5.0);
    (r.at[SNOW_RIGHT_ARM][0], r.at[SNOW_RIGHT_ARM][2]) = (-cos * 5.0, sin * 5.0);
    let mut p = r.parts();
    p.skin_all(skins::Skin::one(skins::SNOW_GOLEM));
    p
}

/// `SnowGolemHeadLayer`: the carved pumpkin over the head, five eighths of
/// a block across, its face the golem's. `frame` is the head's
/// ([`java_frame`]).
pub(super) fn pumpkin(frame: Mat4, light: ([u8; 4], u8), out: &mut EntityMesh) {
    push_block(Block::CARVED_PUMPKIN.with_facing(Facing::North), frame * pumpkin_layer(), light, out);
}

fn pumpkin_layer() -> Mat4 {
    Mat4::from_translation(Vec3::new(0.0, -0.34375, 0.0))
        * Mat4::from_rotation_y(PI)
        * Mat4::from_scale(Vec3::new(0.625, -0.625, -0.625))
        * Mat4::from_translation(Vec3::splat(-0.5))
}

/// The pumpkin's box, for the outline of a glowing golem: the block itself
/// is drawn by the item model pass, which no outline sees.
pub(super) const PUMPKIN_OUTLINE: Cuboid = cube([-5.0, 0.5, -5.0], [5.0, 10.5, 5.0], [255; 3], 0);

// ------------------------------------------------------------------- art

const IRON: Rgb = [208, 200, 192];
const IRON_LIGHT: Rgb = [228, 224, 219];
const IRON_DARK: Rgb = [166, 152, 141];
const GRIME: Rgb = [134, 107, 88];
const SOOT: Rgb = [92, 72, 60];
const RUST: Rgb = [156, 110, 78];
const VINE: [Rgb; 3] = [[70, 94, 36], [94, 122, 46], [122, 148, 62]];
const NOSE: Rgb = [138, 112, 97];
const EYE: Rgb = [158, 34, 28];
const SOCKET: Rgb = [70, 50, 44];

/// Cast iron: broad paler and darker castings, a fine pitting.
fn cast(at: &At, seed: u32) -> Rgb {
    let [x, y] = at.texel;
    let broad = hash(x.div_euclid(3), y.div_euclid(4), seed);
    let c = if broad > 0.5 { mix(IRON, IRON_LIGHT, (broad - 0.5) * 1.6) } else { mix(IRON, IRON_DARK, 0.5 - broad) };
    let pit = at.noise(seed ^ 0x9D);
    if pit > 0.93 { mix(c, GRIME, 0.35) } else { c }
}

/// Dirt that has run down from a joint: `run` texels long at most, each
/// column its own length.
fn runs(c: Rgb, at: &At, from: i32, run: i32, seed: u32) -> Rgb {
    let row = at.row() - from;
    let across = if at.side() { at.depth() + 31 } else { at.col() };
    let long = (hash(across, at.bone as i32, seed) * run as f32).round() as i32;
    if row >= 0 && row < long { mix(c, GRIME, 0.55 - 0.45 * row as f32 / run as f32) } else { c }
}

/// A vine hanging along a column of a face, wavering a texel to either
/// side with leaves standing out from it: its colour where it grows.
fn vine(across: i32, row: i32, column: i32, top: i32, long: i32, seed: u32) -> Option<Rgb> {
    let down = row - top;
    if down < 0 || down >= long {
        return None;
    }
    let sway = (hash(down / 2, column, seed) * 3.0) as i32 - 1;
    let off = across - (column + sway);
    let leaf = hash(down, off + column * 9, seed ^ 0x3C);
    let grows = off == 0 || off.abs() == 1 && leaf > 0.45 || off.abs() == 2 && leaf > 0.86;
    grows.then(|| VINE[if off == 0 && leaf < 0.5 { 0 } else { 1 + usize::from(leaf > 0.8) }])
}

fn iron_texel(at: &At) -> Rgba {
    let (row, col, depth) = (at.row(), at.col(), at.depth());
    let rows = at.size.y.round() as i32;
    let across = if at.side() { depth } else { col };
    let wide = if at.side() { at.size.z } else { at.size.x }.round() as i32;
    let edge = across == 0 || across == wide - 1;
    let c = cast(at, 0x160 + at.bone as u32 * 7 + at.cube as u32);
    // The mob's left is +x.
    let left = at.n.x > 0.5;
    let c = match (at.bone, at.cube) {
        (HEAD, 1) => {
            // The long nose, darker than the face, its bridge worn bright.
            if at.front() {
                mix(NOSE, IRON_DARK, if row == 0 { 0.5 } else { 0.25 - row as f32 * 0.08 })
            } else {
                mix(NOSE, SOOT, if at.bottom() { 0.6 } else { 0.35 })
            }
        }
        (HEAD, _) if at.front() => face(c, row, col),
        (HEAD, _) => {
            if at.bottom() {
                mix(c, GRIME, 0.75)
            } else if at.top() {
                mix(c, IRON_LIGHT, 0.4)
            } else if row >= rows - 2 {
                // The jaw's shadow, all round.
                mix(c, GRIME, 0.22 + 0.2 * (row - rows + 2) as f32)
            } else if at.side() && row == 5 && (2..=5).contains(&depth) {
                // A seam from the brow back over each ear.
                mix(c, IRON_DARK, 0.7)
            } else {
                c
            }
        }
        (BODY, 0) => {
            if at.top() {
                // Moss and dirt where the neck and shoulders meet.
                let moss = at.noise(0x77) > 0.8 && col > 9;
                if moss { VINE[1] } else { mix(c, GRIME, if at.inset() < 2 { 0.45 } else { 0.15 }) }
            } else if at.bottom() {
                mix(c, GRIME, 0.6)
            } else if at.front() {
                let plate = if col == 8 || col == 9 {
                    // The breastbone, a groove between two plates.
                    mix(c, IRON_DARK, if row < 9 { 0.75 } else { 0.4 })
                } else if row == 8 && (2..=15).contains(&col) {
                    mix(c, IRON_DARK, 0.6)
                } else if row == 0 || row == 9 {
                    mix(c, IRON_LIGHT, 0.5)
                } else {
                    c
                };
                let plate = if row == rows - 1 { mix(plate, GRIME, 0.35) } else { runs(plate, at, 9, 3, 0x51) };
                vine(col, row, 14, 3, 9, 0x21).or_else(|| vine(col, row, 4, 7, 5, 0x22)).unwrap_or(plate)
            } else if at.back() {
                let seam = (4..=13).contains(&col) && row == 5 || col == 9 && row > 5;
                let c = if seam { mix(c, IRON_DARK, 0.65) } else { runs(c, at, 0, 6, 0x52) };
                vine(col, row, 5, 0, 8, 0x23).unwrap_or(c)
            } else {
                // Under the arms: worn darker, a vine down its right side.
                let c = mix(c, GRIME, if row > 7 { 0.35 } else { 0.18 });
                if left { c } else { vine(depth, row, 5, 1, 11, 0x24).unwrap_or(c) }
            }
        }
        (BODY, _) => {
            if at.bottom() {
                mix(c, SOOT, 0.6)
            } else {
                let c = mix(c, GRIME, if row == rows - 1 || edge { 0.4 } else { 0.12 });
                // The vine off the chest reaches its belt.
                if at.front() { vine(col, row, 6, 0, 5, 0x25).unwrap_or(c) } else { c }
            }
        }
        (LEFT_ARM | RIGHT_ARM, _) => {
            let outer = left == (at.bone == LEFT_ARM);
            if at.top() {
                let moss = at.bone == LEFT_ARM && at.noise(0x91) > 0.3;
                if moss { VINE[usize::from(at.noise(0x92) > 0.5)] } else { mix(c, GRIME, 0.75) }
            } else if at.bottom() {
                mix(c, RUST, 0.25)
            } else {
                // Shoulder, elbow and wrist joints, then the fist.
                let joint = matches!(row, 7 | 16 | 25);
                let c = if joint {
                    mix(c, SOOT, 0.4)
                } else if matches!(row, 8 | 17 | 26) {
                    mix(c, IRON_LIGHT, 0.65)
                } else if row > 26 {
                    let knuckle = !at.side() && col % 2 == 1 && row == rows - 1;
                    mix(c, if knuckle { SOOT } else { GRIME }, 0.3)
                } else if at.side() && !outer {
                    mix(c, GRIME, 0.28)
                } else {
                    runs(c, at, 0, 6, 0x53)
                };
                let c = if row > 17 { c } else { runs(c, at, 17, 3, 0x54) };
                match at.bone {
                    LEFT_ARM if outer => vine(depth, row, 3, 0, 13, 0x26).unwrap_or(c),
                    LEFT_ARM if at.front() => vine(col, row, 2, 0, 7, 0x27).unwrap_or(c),
                    RIGHT_ARM if at.front() => vine(col, row, 1, 18, 5, 0x28).unwrap_or(c),
                    _ => c,
                }
            }
        }
        _ => {
            if at.top() {
                mix(c, GRIME, 0.3)
            } else if at.bottom() {
                mix(c, GRIME, 0.6)
            } else {
                let c = if row == 5 {
                    // The knee.
                    mix(c, IRON_DARK, 0.7)
                } else if row == 6 {
                    mix(c, IRON_LIGHT, 0.5)
                } else if row >= rows - 3 {
                    mix(c, GRIME, 0.3 + 0.12 * (row - rows + 3) as f32)
                } else {
                    runs(c, at, 6, 6, 0x55)
                };
                match (at.bone, at.front()) {
                    (RIGHT_LEG, true) => vine(col, row, 2, 3, 11, 0x29).unwrap_or(c),
                    (RIGHT_LEG, false) if at.side() && !left => vine(depth, row, 1, 5, 8, 0x2A).unwrap_or(c),
                    _ => c,
                }
            }
        }
    };
    speckle(c, at, 0.035)
}

/// The iron golem's face, by row and column from its top left: a heavy
/// brow over two red eyes in their sockets, the nose's shadow and a jaw.
fn face(c: Rgb, row: i32, col: i32) -> Rgb {
    let side = col.min(7 - col);
    match (row, side) {
        (0..=2, _) => mix(c, IRON_LIGHT, 0.25),
        (3, 1..=2) => mix(c, IRON_DARK, 0.55),
        (4, 0) => mix(c, GRIME, 0.35),
        (4, _) => mix(SOOT, GRIME, 0.35),
        (5, 1) => SOCKET,
        (5, 2) => EYE,
        (5, 0) => mix(c, GRIME, 0.4),
        (5, _) => mix(c, SOOT, 0.55),
        (6, 1..=2) => mix(c, GRIME, 0.5),
        (6.., 3) => mix(c, GRIME, 0.6),
        (8, _) => mix(c, GRIME, 0.45),
        (9, _) => mix(c, GRIME, 0.3),
        _ => mix(c, IRON_DARK, 0.2),
    }
}

/// Draws a crack layer: lines wandering in from the edges of every face
/// but the nose's. A deeper level keeps the lines of the ones before it,
/// longer, and adds its own.
fn paint_cracks(level: i32, img: &mut Image) {
    const CORE: Rgb = [58, 42, 32];
    const CHIP: Rgb = [128, 92, 62];
    const BRIGHT: Rgb = [186, 178, 164];
    for (bone, b) in IRON_GOLEM_BONES.iter().enumerate() {
        for (cube, c) in b.boxes.iter().enumerate().filter(|&(cube, _)| (bone, cube) != (HEAD, 1)) {
            let tex = c.tex.expect("textured");
            for face in 0..6 {
                let [x0, y0, w, h] = skins::rect(skins::face_at(face, tex.mirror), &tex).map(|v| v as i32);
                let roll = |line: i32, i: i32| hash(line * 37 + i, (bone * 16 + cube * 8 + face) as i32, 0xC4AC);
                let lines = (w * h / 45).clamp(1, 5) + level * (w * h / 40).clamp(1, 5);
                for line in 0..lines {
                    // From the top or the foot of the face, or a side.
                    let along = roll(line, 0);
                    let (mut x, mut y, dx, dy): (i32, i32, i32, i32) = match (roll(line, 1) * 4.0) as i32 {
                        0 => ((along * w as f32) as i32, 0, 0, 1),
                        1 => ((along * w as f32) as i32, h - 1, 0, -1),
                        2 => (0, (along * h as f32) as i32, 1, 0),
                        _ => (w - 1, (along * h as f32) as i32, -1, 0),
                    };
                    let long = 2 + ((0.25 + 0.35 * roll(line, 2)) * w.max(h).min(14) as f32) as i32 + level;
                    for step in 0..long {
                        if !(0..w).contains(&x) || !(0..h).contains(&y) {
                            break;
                        }
                        let end = step + 2 >= long;
                        img.set(x0 + x, y0 + y, shade(if end { CHIP } else { CORE }, 1.0));
                        // A bright chipped lip beside the wider part.
                        let (lx, ly) = (x + dy.abs(), y + dx.abs());
                        if !end
                            && roll(line, 40 + step) > 0.55
                            && (0..w).contains(&lx)
                            && (0..h).contains(&ly)
                            && img.get(x0 + lx, y0 + ly)[3] == 0
                        {
                            img.set(
                                x0 + lx,
                                y0 + ly,
                                shade(if roll(line, 80 + step) > 0.5 { BRIGHT } else { CHIP }, 1.0),
                            );
                        }
                        let turn = roll(line, 10 + step);
                        let aside = if turn < 0.3 { -1 } else { i32::from(turn > 0.7) };
                        if aside == 0 || roll(line, 25 + step) > 0.5 {
                            (x, y) = (x + dx, y + dy);
                        }
                        (x, y) = (x + aside * dy.abs(), y + aside * dx.abs());
                    }
                }
            }
        }
    }
}

const SNOW: Rgb = [242, 249, 250];
const SNOW_SHADE: Rgb = [206, 222, 233];
const COAL: Rgb = [34, 32, 36];
const BARK: Rgb = [112, 82, 44];
const BARK_DARK: Rgb = [78, 55, 30];

fn snow_texel(at: &At) -> Rgba {
    let (row, col) = (at.row(), at.col());
    let rows = at.size.y.round() as i32;
    if matches!(at.bone, SNOW_LEFT_ARM | SNOW_RIGHT_ARM) {
        // Bark along the stick, a knot part way and a pale broken end.
        let [x, y] = at.texel;
        let grain = hash(x / 2, y, 0xBA) * 0.8;
        let c = mix(BARK, BARK_DARK, if (x + y * 5) % 7 == 0 { 0.9 } else { grain });
        return speckle(c, at, 0.06);
    }
    // Packed snow: hollows between soft lumps, greyer toward the foot of
    // each ball, where it rests on the next.
    let [x, y] = at.texel;
    let lump = hash(x.div_euclid(2), y.div_euclid(2), 0x5A0);
    let foot = if at.top() || at.bottom() { 0.0 } else { (row as f32 / rows as f32 - 0.55).max(0.0) * 1.1 };
    let c = mix(SNOW, SNOW_SHADE, foot + if lump > 0.72 { 0.45 } else { 0.0 });
    let coal = at.front()
        && match at.bone {
            // Two eyes and a smile of coal under the pumpkin.
            SNOW_HEAD => matches!((row, col), (3, 2 | 5) | (5, 1 | 6) | (6, 2..=5)),
            SNOW_UPPER => matches!((row, col), (2 | 3 | 6 | 7, 4 | 5)),
            _ => matches!((row, col), (2 | 3 | 7 | 8, 5 | 6)),
        };
    if coal {
        // A glint on the upper corner of each lump of coal.
        let glint = at.bone != SNOW_HEAD && matches!((row, col), (2 | 6, 4))
            || at.bone == SNOW_LOWER && col == 5 && (row == 2 || row == 7);
        return shade(if glint { [86, 84, 92] } else { COAL }, 0.94 + at.noise(0xC0) * 0.12);
    }
    speckle(c, at, 0.012)
}

/// Paints the golems' textures.
pub(super) fn paint(t: Tex, img: &mut Image) {
    match t {
        skins::IRON_GOLEM => paint_bones(img, IRON_GOLEM_BONES, |at| Some(iron_texel(at))),
        skins::SNOW_GOLEM => paint_bones(img, SNOW_GOLEM_BONES, |at| Some(snow_texel(at))),
        _ => paint_cracks(i32::from(t - skins::IRON_GOLEM_CRACKS), img),
    }
}
