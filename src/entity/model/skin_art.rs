//! v1.2 Track 10: this game's own textures for the rabbit and the
//! nautilus, painted procedurally onto Java 26.3's nets
//! (`AdultRabbitModel` and `NautilusModel`/`ZombieNautilusCoralModel`
//! `texOffs` and box sizes, from [`super::rigged::rabbit::NETS`] and
//! [`super::new_mobs::NAUTILUS_NETS`]). Which faces are see-through follows
//! Java's textures' layout (the nautilus's open lower shell, body and
//! mouths, measured as per-face opaque fractions only); every colour,
//! marking and cut-out shape is this game's.

use super::Rgb;
use super::skins::{self, Face, Image, Rgba, TexBox, grain, hash, shade};

/// Smooth value noise in 0..1 on a grid of `cell` texels.
fn value_noise(x: f32, y: f32, cell: f32, seed: u32) -> f32 {
    let (gx, gy) = (x / cell, y / cell);
    let (x0, y0) = (gx.floor(), gy.floor());
    let (fx, fy) = (gx - x0, gy - y0);
    let (sx, sy) = (fx * fx * (3.0 - 2.0 * fx), fy * fy * (3.0 - 2.0 * fy));
    let h = |dx: f32, dy: f32| hash((x0 + dx) as i32, (y0 + dy) as i32, seed);
    let top = h(0.0, 0.0) + (h(1.0, 0.0) - h(0.0, 0.0)) * sx;
    let bottom = h(0.0, 1.0) + (h(1.0, 1.0) - h(0.0, 1.0)) * sx;
    top + (bottom - top) * sy
}

// ---------------------------------------------------------------- rabbit

/// A rabbit coat's colours and markings.
struct Coat {
    fur: Rgb,
    belly: Rgb,
    tail: Rgb,
    eye: Rgb,
    nose: Rgb,
    inner_ear: Rgb,
    /// Dark patches (white splotched) or salt-and-pepper speckles.
    patches: Option<Rgb>,
    speckle: bool,
    /// Toast's white blaze, muzzle, chest and belly on a black coat.
    toast: bool,
    /// The killer bunny's bloodied mouth.
    bloody: bool,
}

fn coat(t: skins::Tex) -> Coat {
    let t = if t == skins::RABBIT_TOAST_BABY {
        skins::RABBIT_TOAST
    } else if t == skins::RABBIT_EVIL_BABY {
        skins::RABBIT_EVIL
    } else if t >= skins::RABBIT_BABY {
        skins::RABBIT + (t - skins::RABBIT_BABY)
    } else {
        t
    };
    let plain = |fur: Rgb, belly: Rgb, tail: Rgb, eye: Rgb| Coat {
        fur,
        belly,
        tail,
        eye,
        nose: [218, 150, 150],
        inner_ear: [214, 160, 158],
        patches: None,
        speckle: false,
        toast: false,
        bloody: false,
    };
    match t {
        skins::RABBIT_TOAST => {
            Coat { toast: true, ..plain([40, 37, 38], [234, 232, 228], [234, 232, 228], [28, 24, 22]) }
        }
        skins::RABBIT_EVIL => Coat {
            bloody: true,
            nose: [222, 92, 90],
            ..plain([244, 228, 228], [250, 240, 238], [250, 242, 240], [176, 40, 44])
        },
        _ => match t - skins::RABBIT {
            0 => plain([158, 123, 88], [204, 176, 140], [236, 225, 202], [30, 28, 26]),
            1 => plain([232, 228, 228], [244, 242, 240], [248, 246, 244], [176, 40, 44]),
            2 => Coat {
                inner_ear: [96, 70, 72],
                nose: [92, 72, 74],
                ..plain([36, 33, 38], [58, 54, 60], [64, 60, 64], [92, 54, 36])
            },
            3 => Coat {
                patches: Some([46, 42, 44]),
                ..plain([234, 230, 228], [244, 242, 240], [248, 246, 244], [30, 28, 26])
            },
            4 => plain([238, 208, 140], [250, 232, 186], [252, 240, 210], [30, 28, 26]),
            _ => Coat { speckle: true, ..plain([152, 138, 114], [184, 172, 150], [206, 198, 182], [30, 28, 26]) },
        },
    }
}

/// The parts of `AdultRabbitModel`, in [`super::rigged::rabbit::NETS`]' order.
#[derive(Clone, Copy, PartialEq, Eq)]
enum RabbitPart {
    Body,
    Tail,
    Head,
    LeftEar,
    RightEar,
    RightFrontLeg,
    LeftFrontLeg,
    RightHaunch,
    LeftHaunch,
}

pub(super) fn rabbit(t: skins::Tex, img: &mut Image) {
    use RabbitPart::*;
    let c = coat(t);
    let parts = [Body, Tail, Head, LeftEar, RightEar, RightFrontLeg, LeftFrontLeg, RightHaunch, LeftHaunch];
    for (part, net) in parts.into_iter().zip(super::rigged::rabbit::NETS) {
        img.paint_box(&net, |face, x, y, w, h| Some(rabbit_texel(&c, part, &net, face, x, y, w, h, false)));
    }
}

/// v1.3 Track 1: `BabyRabbitModel`'s 32 × 32 coat textures (each variant,
/// Toast and the killer bunny), in the same coats and markings as adults.
pub(super) fn rabbit_baby(t: skins::Tex, img: &mut Image) {
    use RabbitPart::*;
    let c = coat(t);
    let parts = [Body, Tail, Head, LeftEar, RightEar, RightFrontLeg, LeftFrontLeg, RightHaunch, LeftHaunch];
    for (part, net) in parts.into_iter().zip(super::baby_rigs::rabbit::NETS) {
        img.paint_box(&net, |face, x, y, w, h| Some(rabbit_texel(&c, part, &net, face, x, y, w, h, true)));
    }
}

#[allow(clippy::too_many_arguments)]
fn rabbit_texel(
    c: &Coat,
    part: RabbitPart,
    net: &TexBox,
    face: Face,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    baby: bool,
) -> Rgba {
    use RabbitPart::*;
    // Where the texel is in the texture, for its grain and markings.
    let [rx, ry, ..] = skins::rect(face, net);
    let (tx, ty) = (rx as i32 + x, ry as i32 + y);
    let fur = |colour: Rgb| -> Rgba {
        // Short strands: a column's tone runs two texels.
        shade(colour, 0.93 + hash(tx, ty / 2 + tx * 5, 7) * 0.12)
    };
    let mut colour = c.fur;
    // Undersides and the chest are the belly colour.
    let under = match (part, face) {
        (_, Face::Up) => true,
        (Body, Face::West | Face::East) => y >= h - 1,
        (Body, Face::North) => y >= (h - 2).max(1),
        (Head, Face::North) => y >= h - 2,
        _ => false,
    };
    if under {
        colour = c.belly;
    }
    if part == Tail {
        colour = c.tail;
    }
    // Markings.
    if let Some(dark) = c.patches {
        let cell = if baby { 2.0 } else { 3.0 };
        let marked = matches!(part, Body | Head | LeftEar | RightEar | RightHaunch | LeftHaunch)
            && !under
            && value_noise(tx as f32, ty as f32, cell, 31) > 0.58;
        if marked {
            colour = dark;
        }
    }
    if c.speckle && hash(tx, ty, 41) > 0.82 {
        colour = if hash(tx, ty, 43) > 0.5 { [96, 86, 70] } else { [204, 194, 174] };
    }
    if c.toast {
        // A white blaze up the face, a white muzzle and chest, white
        // forepaws.
        let white = match (part, face) {
            (Head, Face::North) => x == w / 2 || y >= h - 2,
            (Head, Face::Down) => x == w / 2 && y >= (h - 3).max(0),
            (Body, Face::North) => y >= (h - 2).max(1),
            (Body, Face::Up) => true,
            (RightFrontLeg | LeftFrontLeg, _) => y >= (h - 2).max(0) || face == Face::Up,
            (Tail, _) => true,
            _ => false,
        };
        colour = if white { c.belly } else { c.fur };
    }
    let mut px = fur(colour);
    match (part, face) {
        // Eyes on the face's outer corners and on the sides near the
        // front, with a glint; a pink nose and a darker mouth.
        (Head, Face::North) => {
            if y == 1 && (x == 0 || x == w - 1) {
                px = shade(c.eye, 1.0);
            }
            if y == 2 && x == w / 2 {
                px = shade(c.nose, 1.0);
            }
            if y == 3 && x == w / 2 {
                px = shade(if c.bloody { [176, 30, 32] } else { [120, 90, 84] }, 1.0);
            }
            if c.bloody && y == h - 1 && (1..w - 1).contains(&x) {
                px = shade([196, 46, 44], 0.9 + hash(tx, ty, 5) * 0.2);
            }
        }
        (Head, Face::West | Face::East) => {
            // West runs back to front, east front to back.
            let front = if face == Face::West { w - 1 } else { 0 };
            if y == 1 && x == front {
                px = shade(c.eye, 1.0);
            }
            if y == 1 && x == front + if face == Face::West { -1 } else { 1 } {
                px = shade(c.eye, 0.7);
            }
            if y == 0 && x == front {
                px = shade([236, 232, 224], 1.0);
            }
        }
        // The inner ear down the front.
        (LeftEar | RightEar, Face::North) if (1..h).contains(&y) && x == if part == LeftEar { 0 } else { w - 1 } => {
            px = shade(c.inner_ear, 0.95 + hash(tx, ty, 9) * 0.1);
        }
        // Darker pads under the feet.
        (RightFrontLeg | LeftFrontLeg | RightHaunch | LeftHaunch, Face::Up) => {
            px = shade(colour, 0.82);
        }
        _ => {}
    }
    px
}

// ---------------------------------------------------------------- nautilus

/// A nautilus texture's colours.
struct Shell {
    shell: Rgb,
    stripe: Rgb,
    soft: Rgb,
    inner: Rgb,
    mouth: Rgb,
    eye: Rgb,
    rot: bool,
    corals: bool,
}

fn shell_colours(t: skins::Tex) -> Shell {
    let normal = Shell {
        shell: [222, 204, 172],
        stripe: [166, 86, 52],
        soft: [196, 132, 116],
        inner: [92, 52, 40],
        mouth: [150, 92, 84],
        eye: [24, 24, 30],
        rot: false,
        corals: false,
    };
    match t {
        skins::NAUTILUS => normal,
        skins::ZOMBIE_NAUTILUS => Shell {
            shell: [150, 158, 128],
            stripe: [86, 104, 72],
            soft: [104, 132, 96],
            inner: [44, 54, 40],
            mouth: [70, 92, 64],
            rot: true,
            ..normal
        },
        _ => Shell {
            shell: [214, 128, 140],
            stripe: [176, 64, 96],
            soft: [104, 132, 96],
            inner: [72, 40, 52],
            mouth: [70, 92, 64],
            rot: true,
            corals: true,
            ..normal
        },
    }
}

/// `NautilusModel`'s boxes and `ZombieNautilusCoralModel`'s corals, in
/// [`super::new_mobs::NAUTILUS_NETS`]' order.
#[derive(Clone, Copy, PartialEq, Eq)]
enum NautilusPart {
    UpperShell,
    LowerShell,
    ShellPlane,
    Body,
    BodyPlane,
    UpperMouth,
    InnerMouth,
    LowerMouth,
    Yellow,
    Pink,
    Blue,
    Red,
}

pub(super) fn nautilus(t: skins::Tex, img: &mut Image) {
    use NautilusPart::*;
    let s = shell_colours(t);
    let parts = [
        UpperShell, LowerShell, ShellPlane, Body, BodyPlane, UpperMouth, InnerMouth, LowerMouth, Yellow, Pink, Blue,
        Red,
    ];
    for (part, net) in parts.into_iter().zip(super::new_mobs::NAUTILUS_NETS) {
        if matches!(part, Yellow | Pink | Blue | Red) && !s.corals {
            continue;
        }
        img.paint_box(&net, |face, x, y, w, h| nautilus_texel(&s, part, &net, face, x, y, w, h));
    }
}

/// v1.3 Track 1: `NautilusModel.createBabyBodyLayer`'s 64 × 64 texture
/// (`nautilus/nautilus_baby`), with the same shell bands, aperture cut-outs,
/// soft body eyes and tentacle strands scaled to the baby's nets.
pub(super) fn nautilus_baby(img: &mut Image) {
    use NautilusPart::*;
    let s = shell_colours(skins::NAUTILUS);
    let parts = [UpperShell, LowerShell, ShellPlane, Body, BodyPlane, UpperMouth, InnerMouth, LowerMouth];
    for (part, net) in parts.into_iter().zip(super::baby_rigs::nautilus::NETS) {
        img.paint_box(&net, |face, x, y, w, h| nautilus_baby_texel(&s, part, &net, face, x, y, w, h));
    }
}

#[allow(clippy::too_many_arguments)]
fn nautilus_baby_texel(
    s: &Shell,
    part: NautilusPart,
    net: &TexBox,
    face: Face,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
) -> Option<Rgba> {
    use NautilusPart::*;
    let [rx, ry, ..] = skins::rect(face, net);
    let (tx, ty) = (rx as i32 + x, ry as i32 + y);
    let (xc, yc) = (x as f32 + 0.5, y as f32 + 0.5);
    match part {
        UpperShell => match face {
            Face::Up if y < h - 2 => None,
            Face::West => Some(spiral(s, (w as f32 - xc) * 2.0 - 4.0, (yc - h as f32) * 2.0, tx, ty)),
            Face::East => Some(spiral(s, xc * 2.0 - 4.0, (yc - h as f32) * 2.0, tx, ty)),
            Face::Down => {
                let band = (yc + (x as f32 * 0.9).sin() * 0.5).rem_euclid(3.0) < 1.1;
                Some(weathered(s, if band { s.stripe } else { s.shell }, tx, ty))
            }
            Face::North | Face::South => {
                let (dx, dy) = (xc - w as f32 / 2.0, yc - h as f32);
                let ring = (dx * dx + dy * dy).sqrt().rem_euclid(2.5) < 0.9;
                Some(weathered(s, if ring { s.stripe } else { s.shell }, tx, ty))
            }
            Face::Up => Some(darker(weathered(s, s.shell, tx, ty), 0.85)),
        },
        LowerShell => match face {
            Face::Down | Face::South => None,
            Face::West | Face::East => {
                let z = if face == Face::West { w as f32 - xc } else { xc };
                if z > w as f32 - 2.0 && yc < h as f32 - 1.0 {
                    return None;
                }
                Some(spiral(s, z * 2.0 - 4.0, yc * 2.0, tx, ty))
            }
            Face::Up => {
                if y >= h - 2 && (x == 0 || x == w - 1) {
                    return None;
                }
                Some(darker(weathered(s, s.shell, tx, ty), 0.9))
            }
            Face::North => {
                let (dx, dy) = (xc - w as f32 / 2.0, yc);
                let ring = (dx * dx + dy * dy).sqrt().rem_euclid(2.5) < 0.9;
                Some(weathered(s, if ring { s.stripe } else { s.shell }, tx, ty))
            }
        },
        ShellPlane => (face == Face::North).then(|| {
            let edge = x == 0 || x == w - 1 || y == h - 1;
            grain(if edge { s.stripe } else { s.inner }, tx, ty, 13, 0.08)
        }),
        Body => match face {
            Face::North | Face::South => None,
            Face::West | Face::East => {
                let z = if face == Face::West { w as f32 - xc } else { xc };
                if z > w as f32 - 1.5 && y % 2 == 1 {
                    return None;
                }
                if (z - (w as f32 - 2.5)).abs() < 0.6 && y == 1 {
                    return Some(shade(s.eye, 1.0));
                }
                if (z - (w as f32 - 2.5)).abs() < 0.6 && y == 0 {
                    return Some(shade([230, 228, 220], 0.9));
                }
                Some(grain(if y % 2 == 1 { s.mouth } else { s.soft }, tx, ty, 17, 0.07))
            }
            Face::Down | Face::Up => {
                let z = h as f32 - yc;
                if z > h as f32 - 1.5 && (x % 2 == 1 || face == Face::Up) {
                    return None;
                }
                Some(grain(if x % 2 == 1 { s.mouth } else { s.soft }, tx, ty, 19, 0.07))
            }
        },
        BodyPlane => (face == Face::North).then(|| {
            let (dx, dy) = (xc - w as f32 / 2.0, yc - h as f32 / 2.0);
            let d = (dx * dx / 3.0 + dy * dy / 2.0).sqrt();
            let c = if d < 0.9 {
                s.inner
            } else if d < 1.4 {
                s.mouth
            } else {
                s.soft
            };
            grain(c, tx, ty, 23, 0.06)
        }),
        UpperMouth | LowerMouth => {
            let lower = part == LowerMouth;
            match face {
                Face::North | Face::South => None,
                Face::Down if lower => None,
                Face::Up if !lower => None,
                Face::West | Face::East => {
                    let tip = if face == Face::West { x } else { w - 1 - x };
                    if tip == 0 && y == if lower { h - 1 } else { 0 } {
                        return None;
                    }
                    Some(grain(if y % 2 == 0 { s.soft } else { s.mouth }, tx, ty, 29, 0.08))
                }
                _ => {
                    if y == 0 && x % 2 == 1 {
                        return None;
                    }
                    Some(grain(if x % 2 == 0 { s.soft } else { s.mouth }, tx, ty, 31, 0.08))
                }
            }
        }
        InnerMouth => match face {
            Face::North | Face::South => None,
            _ => {
                let tip = matches!(face, Face::West) && x == 0 || matches!(face, Face::East) && x == w - 1;
                Some(grain(if tip { [196, 186, 160] } else { s.inner }, tx, ty, 37, 0.08))
            }
        },
        _ => None,
    }
}

/// The coil's spiral bands on the shell's sides, at Java's shell-space
/// `z` and `y`: three bands winding out from the coil's centre, a dark
/// umbilicus at its heart.
fn spiral(s: &Shell, z: f32, y: f32, tx: i32, ty: i32) -> Rgba {
    let (dz, dy) = (z - 2.0, y - 0.0);
    let r = (dz * dz + dy * dy).sqrt();
    if r < 1.6 {
        return shade(s.inner, 0.9 + hash(tx, ty, 3) * 0.2);
    }
    let turn = dy.atan2(dz) / std::f32::consts::TAU;
    let band = (turn * 3.0 + r * 0.16).rem_euclid(1.0);
    let c = if band < 0.3 { s.stripe } else { s.shell };
    weathered(s, c, tx, ty)
}

/// A texel darkened, still opaque.
fn darker(px: Rgba, k: f32) -> Rgba {
    shade([px[0], px[1], px[2]], k)
}

/// A shell colour with its grain, and the zombie's rot.
fn weathered(s: &Shell, c: Rgb, tx: i32, ty: i32) -> Rgba {
    if s.rot && value_noise(tx as f32, ty as f32, 2.5, 77) > 0.66 {
        return grain([62, 78, 56], tx, ty, 79, 0.08);
    }
    grain(c, tx, ty, 11, 0.05)
}

#[allow(clippy::too_many_arguments)]
fn nautilus_texel(
    s: &Shell,
    part: NautilusPart,
    net: &TexBox,
    face: Face,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
) -> Option<Rgba> {
    use NautilusPart::*;
    let [rx, ry, ..] = skins::rect(face, net);
    let (tx, ty) = (rx as i32 + x, ry as i32 + y);
    let (xc, yc) = (x as f32 + 0.5, y as f32 + 0.5);
    match part {
        UpperShell => {
            // Java's upper shell: z -7 (front) to 9, y -10 to 0.
            match face {
                // Only the front quarter of its underside shows.
                Face::Up if y < h - 4 => None,
                Face::West => Some(spiral(s, 9.0 - xc, -10.0 + yc, tx, ty)),
                Face::East => Some(spiral(s, -7.0 + xc, -10.0 + yc, tx, ty)),
                // Bands across the top, from the coil back.
                Face::Down => {
                    let band = (yc + (x as f32 * 0.9).sin()).rem_euclid(5.0) < 1.6;
                    Some(weathered(s, if band { s.stripe } else { s.shell }, tx, ty))
                }
                // The coil's flat face: rings round its middle.
                Face::North | Face::South => {
                    let (dx, dy) = (xc - w as f32 / 2.0, yc - h as f32);
                    let ring = (dx * dx + dy * dy).sqrt().rem_euclid(4.0) < 1.3;
                    Some(weathered(s, if ring { s.stripe } else { s.shell }, tx, ty))
                }
                Face::Up => Some(darker(weathered(s, s.shell, tx, ty), 0.85)),
            }
        }
        LowerShell => {
            // Java's lower shell: z -7 (front) to 13, y 0 to 8; open on top
            // and behind, where the body comes out.
            match face {
                Face::Down | Face::South => None,
                Face::West | Face::East => {
                    let z = if face == Face::West { 13.0 - xc } else { -7.0 + xc };
                    // The aperture's curve cut out of the back of the sides.
                    if z > 9.0 && yc < 6.5 - (z - 9.0) * 0.4 {
                        return None;
                    }
                    Some(spiral(s, z, yc, tx, ty))
                }
                // The keel underneath, frayed at the back corners.
                Face::Up => {
                    if y >= h - 3 && (x < 2 || x >= w - 2) {
                        return None;
                    }
                    Some(darker(weathered(s, s.shell, tx, ty), 0.9))
                }
                Face::North => {
                    let (dx, dy) = (xc - w as f32 / 2.0, yc);
                    let ring = (dx * dx + dy * dy).sqrt().rem_euclid(4.0) < 1.3;
                    Some(weathered(s, if ring { s.stripe } else { s.shell }, tx, ty))
                }
            }
        }
        // The aperture's back wall, seen through the open shell: the dark
        // inside, lighter round the rim.
        ShellPlane => (face == Face::North).then(|| {
            let edge = x == 0 || x == w - 1 || y == h - 1;
            grain(if edge { s.stripe } else { s.inner }, tx, ty, 13, 0.08)
        }),
        // The soft body, a tube open at both ends: grooves along it,
        // strands where it frays into tentacles at the back, and an eye on
        // each side near the face.
        Body => match face {
            Face::North | Face::South => None,
            Face::West | Face::East => {
                // Java's body: z -3 (in the shell) to 11, the face at 7.
                let z = if face == Face::West { 11.0 - xc } else { -3.0 + xc };
                if z > 7.0 && (y % 2 == 1 || y >= h - 2) {
                    return None;
                }
                if (z - 6.4).abs() < 0.6 && y == 2 {
                    return Some(shade(s.eye, 1.0));
                }
                if (z - 6.4).abs() < 0.6 && y == 1 {
                    return Some(shade([230, 228, 220], 0.9));
                }
                let groove = y % 3 == 2;
                Some(grain(if groove { s.mouth } else { s.soft }, tx, ty, 17, 0.07))
            }
            Face::Down | Face::Up => {
                // Rows run back (first) to front (last).
                let z = 11.0 - yc;
                if z > 7.0 && (x % 2 == 1 || face == Face::Up) {
                    return None;
                }
                if face == Face::Up && x % 3 == 0 && z < 2.0 {
                    return None;
                }
                Some(grain(if x % 3 == 1 { s.mouth } else { s.soft }, tx, ty, 19, 0.07))
            }
        },
        // The face at the tube's end: a dark mouth ringed by the body.
        BodyPlane => (face == Face::North).then(|| {
            let (dx, dy) = (xc - w as f32 / 2.0, yc - h as f32 / 2.0);
            let d = (dx * dx / 9.0 + dy * dy / 4.0).sqrt();
            let c = if d < 1.0 {
                s.inner
            } else if d < 1.6 {
                s.mouth
            } else {
                s.soft
            };
            grain(c, tx, ty, 23, 0.06)
        }),
        // The tentacle clusters round the mouth: open at both ends, cut
        // into strands at their tips.
        UpperMouth | LowerMouth => {
            let lower = part == LowerMouth;
            match face {
                Face::North | Face::South => None,
                Face::Down if lower => None,
                Face::Up if !lower => None,
                Face::West | Face::East => {
                    // Tips at the back (west's first columns, east's last).
                    let tip = if face == Face::West { x } else { w - 1 - x };
                    let edge = if lower { y == h - 1 } else { y == 0 };
                    if tip == 0 && (y % 2 == 1) || tip == 1 && edge || lower && tip == 0 {
                        return None;
                    }
                    Some(grain(if y % 2 == 0 { s.soft } else { s.mouth }, tx, ty, 29, 0.08))
                }
                _ => {
                    if y == 0 && x % 2 == 1 {
                        return None;
                    }
                    Some(grain(if x % 2 == 0 { s.soft } else { s.mouth }, tx, ty, 31, 0.08))
                }
            }
        }
        // The beak inside: dark, with a pale tip.
        InnerMouth => match face {
            Face::North | Face::South => None,
            _ => {
                if (face == Face::West || face == Face::East) && y == h - 1 && (x == 0 || x == w - 1) {
                    return None;
                }
                let tip = matches!(face, Face::West) && x == 0 || matches!(face, Face::East) && x == w - 1;
                Some(grain(if tip { [196, 186, 160] } else { s.inner }, tx, ty, 37, 0.08))
            }
        },
        // Coral fans (the warm zombie's): branching shapes, see-through
        // between the branches.
        Yellow | Blue | Red if face == Face::North => {
            let colour = match part {
                Yellow => [226, 196, 64],
                Blue => [70, 100, 214],
                _ => [188, 50, 48],
            };
            // A fan from a stem at the bottom middle.
            let (dx, up) = (xc - w as f32 / 2.0, h as f32 - yc);
            let spread = up * 0.45 + 0.6;
            let branch = (dx * 1.7 + up * 0.8).rem_euclid(2.0) < 1.1 || dx.abs() < 0.6;
            (dx.abs() < spread && branch).then(|| grain(colour, tx, ty, 43, 0.12))
        }
        Pink if face == Face::Down => {
            let (dx, dy) = (xc - w as f32 / 2.0, yc - h as f32 / 2.0);
            let arm = (dx.abs() < 0.8 || dy.abs() < 0.8 || (dx - dy).abs() < 0.8) && dx * dx + dy * dy < 12.0;
            arm.then(|| grain([214, 108, 150], tx, ty, 47, 0.12))
        }
        _ => None,
    }
}
