//! v1.14 Track 11: a line-up of mobs drawn on the CPU, to look at the
//! textures while painting them. Real pictures come from the game.
//!
//! `VC_LINEUP=dir cargo test --lib lineup -- --ignored` writes the PNGs.

use super::skins::blended::{BLENDED_MATERIAL, Mode};
use super::*;

struct Canvas {
    w: usize,
    h: usize,
    px: Vec<[f32; 3]>,
    z: Vec<f32>,
    eye: DVec3,
    /// Right, up and forward.
    axes: [Vec3; 3],
    zoom: f32,
}

impl Canvas {
    fn new(w: usize, h: usize, eye: DVec3, target: DVec3, fov: f32) -> Self {
        let f = (target - eye).as_vec3().normalize();
        let r = f.cross(Vec3::Y).normalize();
        let sky = [0.55, 0.68, 0.85];
        Self {
            w,
            h,
            px: vec![sky; w * h],
            z: vec![0.0; w * h],
            eye,
            axes: [r, r.cross(f), f],
            zoom: h as f32 / (2.0 * (fov.to_radians() / 2.0).tan()),
        }
    }

    /// A triangle's fragments: its pixel, `1 / depth` and `f(barycentrics)`
    /// as a colour and alpha.
    fn triangle(&mut self, p: [Vec3; 3], solid: bool, f: &dyn Fn([f32; 3]) -> Option<([f32; 3], f32, bool)>) {
        let v = p.map(|p| {
            let c = self.axes.map(|a| a.dot(p));
            let k = self.zoom / c[2];
            (self.w as f32 / 2.0 + c[0] * k, self.h as f32 / 2.0 - c[1] * k, c[2])
        });
        if v.iter().any(|v| v.2 < 0.05) {
            return;
        }
        let area = (v[1].0 - v[0].0) * (v[2].1 - v[0].1) - (v[2].0 - v[0].0) * (v[1].1 - v[0].1);
        if area.abs() < 1e-6 {
            return;
        }
        let bound = |g: fn(f32, f32) -> f32, k: usize| {
            let q = v.map(|v| if k == 0 { v.0 } else { v.1 });
            g(g(q[0], q[1]), q[2])
        };
        let (x0, x1) = (bound(f32::min, 0).max(0.0) as usize, bound(f32::max, 0).min(self.w as f32 - 1.0) as usize);
        let (y0, y1) = (bound(f32::min, 1).max(0.0) as usize, bound(f32::max, 1).min(self.h as f32 - 1.0) as usize);
        for y in y0..=y1 {
            for x in x0..=x1 {
                let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
                let edge =
                    |a: usize, b: usize| ((v[b].0 - v[a].0) * (fy - v[a].1) - (fx - v[a].0) * (v[b].1 - v[a].1)) / area;
                let w = [edge(1, 2), edge(2, 0), edge(0, 1)];
                if w.iter().any(|&w| w < 0.0) {
                    continue;
                }
                let inv = w[0] / v[0].2 + w[1] / v[1].2 + w[2] / v[2].2;
                let i = y * self.w + x;
                if inv <= self.z[i] {
                    continue;
                }
                let b = std::array::from_fn(|k| w[k] / v[k].2 / inv);
                let Some((c, a, adds)) = f(b) else { continue };
                if solid {
                    self.z[i] = inv;
                    self.px[i] = c;
                } else {
                    for k in 0..3 {
                        let keep = if adds { 1.0 } else { 1.0 - a };
                        self.px[i][k] = (self.px[i][k] * keep + c[k] * a).min(1.0);
                    }
                }
            }
        }
    }

    fn vertices(&mut self, verts: &[EntityVertex], solid: bool) {
        for t in verts.as_chunks::<3>().0 {
            let [a, b, c] = [t[0], t[1], t[2]];
            self.triangle([a, b, c].map(|v| Vec3::from_array(v.pos)), solid, &|w| {
                let mix = |k: &dyn Fn(&EntityVertex) -> f32| w[0] * k(&a) + w[1] * k(&b) + w[2] * k(&c);
                let shade = if a.light[3] > 127 { 1.0 } else { f32::from(a.light[1]) / 255.0 };
                let tint: [f32; 3] = std::array::from_fn(|i| mix(&|v| f32::from(v.color[i]) / 255.0));
                let alpha = mix(&|v| f32::from(v.color[3]) / 255.0);
                let material = a.torch[1];
                let mode = a.torch[2];
                if material == BLENDED_MATERIAL && mode == Mode::Ray as u8 {
                    return Some((tint, alpha, true));
                }
                let (mut c, texel) = if material == skins::SKIN_MATERIAL || material == BLENDED_MATERIAL {
                    let t = skins::atlas_texel(mix(&|v| v.uv[0]).floor() as i32, mix(&|v| v.uv[1]).floor() as i32);
                    if t[3] < 26 {
                        return None;
                    }
                    (std::array::from_fn(|i| f32::from(t[i]) / 255.0 * tint[i] * shade), f32::from(t[3]) / 255.0)
                } else {
                    (tint.map(|v| v * shade), 0.6)
                };
                let (over, amount) = match a.light[2] {
                    0 => ([0.0; 3], 0.0),
                    o if o < 128 => ([1.0; 3], f32::from(o) / 127.0),
                    _ => ([1.0, 0.0, 0.0], 0.3),
                };
                for k in 0..3 {
                    c[k] += (over[k] - c[k]) * amount;
                }
                if solid {
                    return Some((c, 1.0, false));
                }
                if material == BLENDED_MATERIAL {
                    let adds = mode == Mode::Add as u8;
                    return Some((c, if adds { 1.0 } else { texel * alpha }, adds));
                }
                Some((c, texel, false))
            });
        }
    }

    fn ground(&mut self, y: f64, reach: i32) {
        for gx in -reach..reach {
            for gz in -reach..reach {
                let at = |x: i32, z: i32| (DVec3::new(f64::from(x), y, f64::from(z)) - self.eye).as_vec3();
                let c = if (gx + gz) & 1 == 0 { [0.42, 0.5, 0.36] } else { [0.38, 0.46, 0.33] };
                let q = [at(gx, gz), at(gx + 1, gz), at(gx + 1, gz + 1), at(gx, gz + 1)];
                self.triangle([q[0], q[1], q[2]], true, &|_| Some((c, 1.0, false)));
                self.triangle([q[0], q[2], q[3]], true, &|_| Some((c, 1.0, false)));
            }
        }
    }

    fn mesh(&mut self, out: &EntityMesh) {
        let boxes = out.boxes().iter().flat_map(|b| (0..BOX_VERTICES).map(|i| b.vertex(i)));
        let solid: Vec<EntityVertex> = boxes.chain(out.skinned().iter().flat_map(|b| b.expand())).collect();
        self.vertices(&solid, true);
        self.vertices(&out[..], true);
        self.vertices(out.translucent(), false);
    }

    fn save(&self, name: &str) {
        let Some(dir) = std::env::var_os("VC_LINEUP") else { return };
        // Two samples each way to a pixel.
        let (w, h) = (self.w / 2, self.h / 2);
        let mut data = Vec::with_capacity(w * h * 3);
        for y in 0..h {
            for x in 0..w {
                let sum = [(0, 0), (1, 0), (0, 1), (1, 1)]
                    .map(|(i, j)| Vec3::from_array(self.px[(y * 2 + j) * self.w + x * 2 + i]))
                    .into_iter()
                    .sum::<Vec3>();
                data.extend((sum * 0.25 * 255.0).to_array().map(|v| v as u8));
            }
        }
        let file = std::fs::File::create(std::path::Path::new(&dir).join(format!("{name}.png"))).unwrap();
        let mut e = png::Encoder::new(file, w as u32, h as u32);
        e.set_color(png::ColorType::Rgb);
        e.set_depth(png::BitDepth::Eight);
        e.write_header().unwrap().write_image_data(&data).unwrap();
    }
}

/// `mobs` in a row along x, each with its turn from facing the camera
/// (degrees, positive to its left) and the room it takes, seen from `up`
/// blocks above the ground.
fn row(name: &str, mobs: Vec<(Mob, f32, f32)>, tall: f32, up: f64) {
    let wide: f32 = mobs.iter().map(|m| m.2).sum();
    let (w, h) = (1500usize, 700usize);
    let fov = 24.0f32;
    let need = (wide / (w as f32 / h as f32)).max(tall * 1.25);
    let d = need / (2.0 * (fov.to_radians() / 2.0).tan()) + 1.0;
    let mut x = -wide / 2.0;
    let mut placed = Vec::new();
    for (mut m, turn, room) in mobs {
        let at = DVec3::new(f64::from(x + room / 2.0), m.pos.y, 0.0);
        (m.pos, m.previous_pos) = (at, at);
        // Yaw a quarter turn on faces +z, the camera.
        m.yaw = FRAC_PI_2 + turn.to_radians();
        m.sky_light = 1.0;
        x += room;
        placed.push(m);
    }
    let eye = DVec3::new(0.0, up, f64::from(d));
    let target = DVec3::new(0.0, f64::from(tall) * 0.45, 0.0);
    let mut c = Canvas::new(w * 2, h * 2, eye, target, fov);
    c.ground(0.0, 14);
    let mut out = EntityMesh::default();
    build(&placed, eye, (target - eye).as_vec3().normalize(), 400.0, 1.0, &mut out);
    c.mesh(&out);
    c.save(name);
}

fn mob(kind: MobKind) -> Mob {
    let mut m = Mob::new(kind, DVec3::ZERO, 0.0);
    m.tick_count = 40;
    m.on_ground = true;
    m
}

fn turned(m: impl Fn() -> Mob, room: f32) -> Vec<(Mob, f32, f32)> {
    [0.0, 55.0, 180.0].map(|turn| (m(), turn, room)).into()
}

#[test]
#[ignore = "writes pictures"]
fn lineup() {
    let sized = |kind, size| {
        let mut m = mob(kind);
        m.set_size(size);
        m
    };
    let mut slimes = vec![
        (sized(MobKind::Slime, 1), 25.0, 1.2),
        (sized(MobKind::Slime, 2), -25.0, 1.9),
        (sized(MobKind::Slime, 4), 30.0, 3.4),
    ];
    let mut flat = sized(MobKind::Slime, 2);
    (flat.anim.monster.squish, flat.anim.monster.o_squish) = (-0.4, -0.4);
    slimes.push((flat, 25.0, 2.1));
    let mut long = sized(MobKind::Slime, 2);
    (long.anim.monster.squish, long.anim.monster.o_squish) = (0.6, 0.6);
    slimes.push((long, 25.0, 1.9));
    let mut lava = sized(MobKind::MagmaCube, 2);
    (lava.anim.monster.squish, lava.anim.monster.o_squish) = (0.6, 0.6);
    slimes.push((lava, 25.0, 1.9));
    row("slime", slimes, 2.6, 2.6);

    let cube = |size| {
        let mut m = mob(MobKind::SulfurCube);
        m.set_sulfur_size(size);
        m
    };
    let mut row_of = turned(|| cube(2), 1.6);
    row_of.extend(turned(|| cube(1), 1.1));
    row("sulfur", row_of, 1.6, 1.6);

    let mut row_of = turned(|| mob(MobKind::Silverfish), 0.9);
    row_of.push((mob(MobKind::Endermite), 55.0, 0.8));
    row("silverfish", row_of, 0.8, 1.2);

    let bat = || {
        let mut m = mob(MobKind::Phantom);
        m.pos.y = 1.5;
        m
    };
    row("phantom", turned(bat, 4.0), 3.6, 3.4);

    let guard = || mob(MobKind::Guardian);
    let elder = mob(MobKind::ElderGuardian);
    row(
        "guardian",
        vec![(guard(), 0.0, 1.8), (guard(), 55.0, 1.9), (guard(), 140.0, 1.9), (elder, 35.0, 4.0)],
        2.6,
        1.8,
    );

    let shulker = |color: Option<u8>, amount: f32| {
        let mut m = mob(MobKind::Shulker);
        let s = m.shulker.as_mut().unwrap();
        s.color = color.and_then(|c| crate::color::DyeColor::ALL.get(usize::from(c)).copied());
        (s.amount, s.amount_before) = (amount, amount);
        m
    };
    let shells = vec![
        (shulker(None, 0.0), 30.0, 1.3),
        (shulker(None, 0.3), 30.0, 1.3),
        (shulker(None, 1.0), 0.0, 1.3),
        (shulker(None, 1.0), 40.0, 1.3),
        (shulker(Some(14), 0.5), 30.0, 1.3),
        (shulker(Some(3), 0.5), 30.0, 1.3),
    ];
    row("shulker", shells, 1.8, 1.9);
    let shells = (0..16).map(|c| (shulker(Some(c), 0.0), 30.0, 1.15)).collect();
    row("shulker-colours", shells, 1.5, 1.9);

    row("breeze", turned(|| mob(MobKind::Breeze), 1.6), 2.0, 1.6);

    let creaking = |active, walking| {
        let mut m = mob(MobKind::Creaking);
        m.creaking.as_mut().unwrap().active = active;
        if walking {
            (m.limb_phase, m.limb_amp) = (3.0, 1.0);
        }
        m
    };
    let mut torn = creaking(true, false);
    torn.creaking.as_mut().unwrap().teardown = 1.0;
    torn.anim.monster.started[2] = Some(12);
    let mut row_of = turned(|| creaking(false, false), 1.5);
    row_of.extend([
        (creaking(true, false), 20.0, 1.5),
        (creaking(true, true), 60.0, 1.6),
        (torn, 20.0, 1.8),
        (mob(MobKind::Zombie), 20.0, 1.2),
    ]);
    row("creaking", row_of, 2.9, 1.8);

    let warden = || {
        let mut m = mob(MobKind::Warden);
        (m.anim.monster.heart, m.anim.monster.tendril) = ([8, 8], [6, 6]);
        m
    };
    let mut roar = warden();
    roar.anim.monster.started[4] = Some(5);
    let mut row_of = turned(warden, 2.4);
    row_of.extend([(roar, 25.0, 2.8), (mob(MobKind::Zombie), 20.0, 1.2)]);
    row("warden", row_of, 3.3, 2.0);

    let mut charging = mob(MobKind::Wither);
    charging.wither.as_mut().unwrap().invul = 100;
    let mut half = mob(MobKind::Wither);
    half.health = 100.0;
    let mut row_of = turned(|| mob(MobKind::Wither), 3.4);
    row_of.extend([(charging, 25.0, 3.0), (half, 25.0, 3.4)]);
    row("wither", row_of, 3.9, 2.4);

    // The dragon from the front quarter, above, below and behind.
    let flight = |landing, death| Flight {
        flap: 0.55,
        history: std::array::from_fn(|i| (180.0 - i as f32 * 1.2, 70.0 - i as f64 * 0.03)),
        landing,
        sitting: false,
        hurt: false,
        death,
    };
    for (name, eye, death) in [
        ("dragon-front", DVec3::new(9.0, 4.0, -17.0), None),
        ("dragon-side", DVec3::new(24.0, 3.0, 0.0), None),
        ("dragon-top", DVec3::new(5.0, 22.0, 6.0), None),
        ("dragon-below", DVec3::new(-10.0, -12.0, -10.0), None),
        ("dragon-dying", DVec3::new(12.0, 5.0, -18.0), Some(0.6)),
    ] {
        let mut c = Canvas::new(2400, 1400, eye, DVec3::new(0.0, 1.0, 0.0), 45.0);
        let mut out = EntityMesh::default();
        build_dragon(&mut out, &flight(None, death), (-eye).as_vec3(), (255, 0));
        c.mesh(&out);
        c.save(name);
    }
}
