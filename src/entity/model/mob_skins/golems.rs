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
    push_block(Block::POPPY, frame * layer, light, Overlay::None, out);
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
/// a block across, its face the golem's, and red with it when it is hurt.
/// `frame` is the head's ([`java_frame`]).
pub(super) fn pumpkin(frame: Mat4, light: ([u8; 4], u8), out: &mut EntityMesh) {
    push_block(Block::CARVED_PUMPKIN.with_facing(Facing::North), frame * pumpkin_layer(), light, hurt(light.0), out);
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

/// Draws a crack layer: thin lines running in from the edges of every face
/// but the nose's, each forking a third of the way along and paling to a
/// hair at its ends, and none across the eyes. A deeper level draws the
/// ones before it and adds its own, which stop short of those.
fn paint_cracks(level: i32, img: &mut Image) {
    /// A crack from its mouth to its tip.
    const DEPTHS: [Rgb; 3] = [[78, 64, 56], [112, 96, 84], [146, 130, 116]];
    for (bone, b) in IRON_GOLEM_BONES.iter().enumerate() {
        for (cube, c) in b.boxes.iter().enumerate().filter(|&(cube, _)| (bone, cube) != (HEAD, 1)) {
            let tex = c.tex.expect("textured");
            for face in 0..6 {
                let side = skins::face_at(face, tex.mirror);
                let [x0, y0, w, h] = skins::rect(side, &tex).map(|v| v as i32);
                let open = |x: i32, y: i32| {
                    let eyes =
                        bone == HEAD && side == skins::Face::North && (4..=6).contains(&y) && (1..=6).contains(&x);
                    (0..w).contains(&x) && (0..h).contains(&y) && !eyes
                };
                let roll = |line: i32, i: i32| hash(line * 64 + i, (bone * 16 + cube * 8 + face) as i32, 0xC4AE);
                // Draws `long` texels from `at` on along `(dx, dy)`, edging
                // to the `lean` side as it goes, until it leaves the face
                // or comes up beside another crack (a fork's first three
                // texels may, beside its own). Returns where it forks.
                let mut run = |line: i32, fork: bool, at: (i32, i32), (dx, dy): (i32, i32), lean: i32, long: i32| {
                    let ((mut x, mut y), mut lean, mut last, mut forks) = (at, lean, at, None);
                    let salt = if fork { 34 } else { 4 };
                    for step in 0..long {
                        let mut around = (0..9).map(|n| (x + n % 3 - 1, y + n / 3 - 1)).filter(|&at| at != last);
                        let beside = around.any(|(x, y)| open(x, y) && img.get(x0 + x, y0 + y)[3] != 0);
                        if !open(x, y) || beside && step >= if fork { 3 } else { 1 } {
                            break;
                        }
                        if img.get(x0 + x, y0 + y)[3] == 0 {
                            let depth = (step * 5 + if fork { 2 * long } else { 0 }) / (long * 2);
                            img.set(x0 + x, y0 + y, shade(DEPTHS[depth.min(2) as usize], 1.0));
                        }
                        if step == long / 3 {
                            forks = Some((x, y));
                        }
                        last = (x, y);
                        if step % 4 == 3 && roll(line, salt + step) > 0.7 {
                            lean = -lean;
                        }
                        let aside = if fork && step < 2 || roll(line, salt + 16 + step) > 0.45 { lean } else { 0 };
                        (x, y) = (x + dx + aside * dy.abs(), y + dy + aside * dx.abs());
                    }
                    forks
                };
                let lines = (w * h / 90).clamp(1, 2) + level * (w * h / 70).clamp(1, 2);
                for line in 0..lines {
                    // From the top or the foot of the face, or a side, and
                    // away from its corners.
                    let along = 0.12 + 0.76 * roll(line, 0);
                    let (across, down) = ((along * w as f32) as i32, (along * h as f32) as i32);
                    let (at, dir) = match (roll(line, 1) * 4.0) as i32 {
                        0 => ((across, 0), (0, 1)),
                        1 => ((across, h - 1), (0, -1)),
                        2 => ((0, down), (1, 0)),
                        _ => ((w - 1, down), (-1, 0)),
                    };
                    let lean = if roll(line, 2) < 0.5 { -1 } else { 1 };
                    let long = 4 + ((0.3 + 0.3 * roll(line, 3)) * w.max(h).min(16) as f32) as i32;
                    if let Some((x, y)) = run(line, false, at, dir, lean, long).filter(|_| long >= 6) {
                        let beside = (x + dir.0 - lean * dir.1.abs(), y + dir.1 - lean * dir.0.abs());
                        run(line, true, beside, dir, -lean, long / 2);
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

#[cfg(test)]
mod tests {
    use super::super::tests::{assert_model, assert_painted, assert_turn, mesh, opaque, placed_at};
    use super::*;
    use crate::entity::model::skins::Face;
    use crate::simulation::effects::Effect;
    use glam::DVec3;

    fn mob(kind: MobKind) -> Mob {
        Mob::new(kind, DVec3::ZERO, 0.0)
    }

    /// `IronGolemModel.createBodyLayer` and `SnowGolemModel.
    /// createBodyLayer`, number for number.
    #[test]
    fn golems_are_java_s_textured_models() {
        let arm = |x, uv| ([x, -2.5, -3.0], [4.0, 30.0, 6.0], uv, 0.0, false);
        let leg = |uv, mirror| ([-3.5, -3.0, -3.0], [6.0, 16.0, 5.0], uv, 0.0, mirror);
        assert_model(
            IRON_GOLEM_BONES,
            &[
                (
                    ROOT,
                    [0.0, -7.0, 0.0],
                    ZERO,
                    &[
                        ([-9.0, -2.0, -6.0], [18.0, 12.0, 11.0], [0, 40], 0.0, false),
                        ([-4.5, 10.0, -3.0], [9.0, 5.0, 6.0], [0, 70], 0.5, false),
                    ],
                ),
                (ROOT, [5.0, 11.0, 0.0], ZERO, &[leg([60, 0], true)]),
                (ROOT, [-4.0, 11.0, 0.0], ZERO, &[leg([37, 0], false)]),
                (ROOT, [0.0, -7.0, 0.0], ZERO, &[arm(9.0, [60, 58])]),
                (ROOT, [0.0, -7.0, 0.0], ZERO, &[arm(-13.0, [60, 21])]),
                (
                    ROOT,
                    [0.0, -7.0, -2.0],
                    ZERO,
                    &[
                        ([-4.0, -12.0, -5.5], [8.0, 10.0, 8.0], [0, 0], 0.0, false),
                        ([-1.0, -5.0, -7.5], [2.0, 4.0, 2.0], [24, 0], 0.0, false),
                    ],
                ),
            ],
        );
        let stick = ([-1.0, 0.0, -1.0], [12.0, 2.0, 2.0], [32, 0], -0.5, false);
        assert_model(
            SNOW_GOLEM_BONES,
            &[
                (ROOT, [0.0, 4.0, 0.0], ZERO, &[([-4.0, -8.0, -4.0], [8.0; 3], [0, 0], -0.5, false)]),
                (ROOT, [5.0, 6.0, 1.0], [0.0, 0.0, 1.0], &[stick]),
                (ROOT, [-5.0, 6.0, -1.0], [0.0, PI, -1.0], &[stick]),
                (ROOT, [0.0, 13.0, 0.0], ZERO, &[([-5.0, -10.0, -5.0], [10.0; 3], [0, 16], -0.5, false)]),
                (ROOT, [0.0, 24.0, 0.0], ZERO, &[([-6.0, -12.0, -6.0], [12.0; 3], [0, 36], -0.5, false)]),
            ],
        );
    }

    /// The golems' own textures cover every face; the crack layers only
    /// break them, more as the golem weakens, and leave the nose whole as
    /// Java's do.
    #[test]
    fn golem_textures_cover_the_body_and_cracks_grow() {
        const ALL: [Face; 6] = [Face::Down, Face::Up, Face::West, Face::North, Face::East, Face::South];
        for (t, bones) in [(skins::IRON_GOLEM, IRON_GOLEM_BONES), (skins::SNOW_GOLEM, SNOW_GOLEM_BONES)] {
            assert_painted(t, bones, &[]);
            for c in bones.iter().flat_map(|b| b.boxes) {
                assert!(ALL.iter().all(|&f| opaque(t, c, f) == 1.0), "{}", skins::java_path(t));
            }
        }
        let mut last = 0.0;
        for t in skins::IRON_GOLEM_CRACKS..skins::IRON_GOLEM_CRACKS + 3 {
            let mut total = 0.0;
            for (i, b) in IRON_GOLEM_BONES.iter().enumerate() {
                for (j, c) in b.boxes.iter().enumerate() {
                    for face in ALL {
                        let part = opaque(t, c, face);
                        assert!(part <= 0.4, "{} hides part {i} {face:?}: {part}", skins::java_path(t));
                        assert!((i, j) != (HEAD, 1) || part == 0.0, "the nose is whole");
                        total += part;
                    }
                }
            }
            assert!(total > last, "{} breaks it further", skins::java_path(t));
            last = total;
        }
        // A deeper level only adds to the one before it, and at every
        // level a crack is a line: hardly any four texels of it in a
        // square, which would read as a hole.
        let all = skins::textures();
        let [low, mid, high] = [0, 1, 2].map(|l| &all[usize::from(skins::IRON_GOLEM_CRACKS) + l]);
        let dark = |img: &Image, x: i32, y: i32| img.get(x, y)[3] != 0;
        for (less, more) in [(low, mid), (mid, high)] {
            for (x, y) in (0..128).flat_map(|y| (0..128).map(move |x| (x, y))) {
                assert!(!dark(less, x, y) || less.get(x, y) == more.get(x, y), "{x}, {y}");
            }
        }
        let cracked = (0..128 * 128).filter(|n| dark(high, n % 128, n / 128)).count();
        let holes = (0..127 * 127)
            .map(|n| (n % 127, n / 127))
            .filter(|&(x, y)| [(0, 0), (1, 0), (0, 1), (1, 1)].iter().all(|(i, j)| dark(high, x + i, y + j)))
            .count();
        assert!(cracked > 500 && holes * 50 < cracked, "{holes} squares in {cracked}");
    }

    /// `Crackiness.GOLEM.byFraction`: a layer below three quarters, half
    /// and a quarter of its health, none at the threshold itself.
    #[test]
    fn an_iron_golem_cracks_as_it_weakens() {
        let mut m = mob(MobKind::IronGolem);
        assert_eq!(m.max_health(), 100.0);
        for (health, level) in [
            (100.0, None),
            (75.0, None),
            (74.9, Some(0)),
            (50.0, Some(0)),
            (49.9, Some(1)),
            (25.0, Some(1)),
            (24.9, Some(2)),
            (0.0, Some(2)),
        ] {
            m.health = health;
            let want =
                skins::Skin::layers(&[Some(skins::IRON_GOLEM), level.map(|l: Tex| skins::IRON_GOLEM_CRACKS + l)]);
            assert!(iron_golem(&m).iter().all(|p| p.skin == want), "at {health}");
        }
    }

    /// `IronGolemModel.setupAnim`: both arms swing from overhead when it
    /// hits, one is held out with the poppy, and otherwise they swing with
    /// the walk, the whole golem rolling 6.5 degrees each way.
    #[test]
    fn an_iron_golem_hits_offers_a_poppy_and_rolls_as_it_walks() {
        let mut m = mob(MobKind::IronGolem);
        for (ticks, x) in [(10.0, -0.5), (7.5, -2.0), (5.0, -3.5)] {
            m.attack_anim = ticks * motion::TICK;
            let p = iron_golem(&m);
            assert_turn(&p[RIGHT_ARM], [x, 0.0, 0.0]);
            assert_turn(&p[LEFT_ARM], [x, 0.0, 0.0]);
        }
        m.attack_anim = 0.0;
        m.set_offer_flower_tick(300);
        let p = iron_golem(&m);
        assert_turn(&p[RIGHT_ARM], [-0.8 - 0.025 / 7.0, 0.0, 0.0]);
        assert_turn(&p[LEFT_ARM], ZERO);
        m.set_offer_flower_tick(0);
        // At the start of a stride the wave is 1.
        (m.limb_phase, m.limb_amp) = (0.0, 1.0);
        let lean = |p: &Parts| (p[BODY].rot * Vec3::Y).x;
        let p = iron_golem(&m);
        let upright = p[BODY].rot.inverse();
        for (i, x) in [(RIGHT_ARM, 1.3), (LEFT_ARM, -1.7), (RIGHT_LEG, -1.5), (LEFT_LEG, 1.5)] {
            let unrolled = Part { rot: upright * p[i].rot, ..p[i] };
            assert_turn(&unrolled, [x, 0.0, 0.0]);
        }
        let first = lean(&p);
        assert!((first.abs() - (6.5 * 2.75f32 / 3.25).to_radians().sin()).abs() < 1e-4, "{first}");
        m.limb_phase = 6.5;
        assert!((lean(&iron_golem(&m)) + first).abs() < 1e-4, "and back to the other side");
        m.limb_amp = 0.0;
        assert_eq!(lean(&iron_golem(&m)), 0.0, "standing still it is upright");
    }

    /// `IronGolemFlowerLayer`: the poppy, half a block across, stands in
    /// front of the golem beyond the fist of its raised right arm.
    #[test]
    fn an_iron_golem_holds_its_poppy_out() {
        let mut m = mob(MobKind::IronGolem);
        assert!(mesh(&m).placed_blocks().is_empty());
        m.set_offer_flower_tick(300);
        let out = mesh(&m);
        let [poppy] = out.placed_blocks() else { panic!("one poppy") };
        assert_eq!(poppy.block, Block::POPPY);
        let (foot, top) = (placed_at(poppy, Vec3::new(0.5, 0.0, 0.5)), placed_at(poppy, Vec3::new(0.5, 1.0, 0.5)));
        assert!((foot.distance(top) - 8.0).abs() < 1e-3);
        // The fist is 27.5 pixels down the arm, 11 to the golem's right.
        let p = iron_golem(&m);
        let fist = p[RIGHT_ARM].pivot + p[RIGHT_ARM].rot * Vec3::new(-11.0, -27.5, 0.0);
        let fist = Vec3::new(fist.z, fist.y, fist.x);
        assert!((foot.z - -11.0).abs() < 1.0 && foot.distance(fist) < 14.0, "{foot} by the fist {fist}");
        assert!(top.y > foot.y + 4.0, "it stands up: {foot} to {top}");
    }

    /// `SnowGolemModel.setupAnim`: the upper snowball turns a quarter as
    /// far as the head, and the sticks ride round with it, drooping.
    #[test]
    fn a_snow_golem_s_arms_go_round_with_its_middle() {
        let mut m = mob(MobKind::SnowGolem);
        let p = snow_golem(&m);
        assert!(p.iter().all(|p| p.skin == skins::Skin::one(skins::SNOW_GOLEM)));
        for (i, side) in [(SNOW_LEFT_ARM, 1.0), (SNOW_RIGHT_ARM, -1.0)] {
            assert!(p[i].pivot.distance(Vec3::new(side * 5.0, 18.0, 0.0)) < 1e-4);
            let along = p[i].rot * Vec3::X;
            assert!(along.distance(Vec3::new(side * 1f32.cos(), -1f32.sin(), 0.0)) < 1e-4, "{along}");
        }
        m.head_yaw = 0.8;
        let p = snow_golem(&m);
        assert_turn(&p[SNOW_HEAD], [0.0, 0.8, 0.0]);
        assert_turn(&p[SNOW_UPPER], [0.0, 0.2, 0.0]);
        assert_turn(&p[SNOW_LOWER], ZERO);
        let (sin, cos) = 0.2f32.sin_cos();
        assert!(p[SNOW_LEFT_ARM].pivot.distance(Vec3::new(5.0 * cos, 18.0, 5.0 * sin)) < 1e-4);
        assert!(p[SNOW_RIGHT_ARM].pivot.distance(Vec3::new(-5.0 * cos, 18.0, -5.0 * sin)) < 1e-4);
    }

    /// `SnowGolemHeadLayer`: a carved pumpkin ten pixels across over the
    /// head with its face forward, until shears take it, red when the golem
    /// is hurt; an invisible golem's shows only as an outline, and only when
    /// it glows.
    #[test]
    fn a_snow_golem_wears_its_pumpkin_until_sheared() {
        let mut m = mob(MobKind::SnowGolem);
        let out = mesh(&m);
        let [pumpkin] = out.placed_blocks() else { panic!("one pumpkin") };
        assert_eq!(pumpkin.block, Block::CARVED_PUMPKIN.with_facing(Facing::North));
        let mid = placed_at(pumpkin, Vec3::splat(0.5));
        assert!(mid.distance(Vec3::new(0.0, 25.5, 0.0)) < 1e-3, "{mid}");
        // The face of a pumpkin looking north is its z = 0 side.
        let face = placed_at(pumpkin, Vec3::new(0.5, 0.5, 0.0));
        assert!(face.distance(Vec3::new(5.0, 25.5, 0.0)) < 1e-3, "{face}");
        let top = placed_at(pumpkin, Vec3::new(0.5, 1.0, 0.5));
        assert!(top.distance(Vec3::new(0.0, 30.5, 0.0)) < 1e-3, "{top}");
        assert!(out.glow_boxes().is_empty());
        assert_eq!(pumpkin.overlay, Overlay::None);
        m.hurt = crate::entity::mob::HURT_TIME;
        assert_eq!(mesh(&m).placed_blocks()[0].overlay, Overlay::Hurt);
        m.hurt = 0.0;
        m.effects.add(Effect::Glowing, 0, 100);
        let out = mesh(&m);
        assert_eq!((out.placed_blocks().len(), out.glow_boxes().len()), (1, 1));
        assert_eq!(out.glow_skinned().len(), out.skinned().len());
        m.effects.add(Effect::Invisibility, 0, 100);
        let out = mesh(&m);
        assert_eq!((out.placed_blocks().len(), out.glow_boxes().len()), (0, 1));
        m.sheared = true;
        let out = mesh(&m);
        assert_eq!((out.placed_blocks().len(), out.glow_boxes().len()), (0, 0));
        assert!(out.skinned().is_empty() && !out.glow_skinned().is_empty());
        let mut hidden = mob(MobKind::SnowGolem);
        hidden.effects.add(Effect::Invisibility, 0, 100);
        assert!(mesh(&hidden).placed_blocks().is_empty());
    }
}
