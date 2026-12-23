//! v1.14 Track 12: contact sheets of textured mobs drawn on the CPU, to
//! review the art without the game: each mob of `VC_MOB_SHEET`
//! (`kind[/baby][/look]`, separated by spaces, the looks
//! [`crate::entity::land_air_look`]'s) from the front, an angle, the side
//! and behind, through the same mesh the inventory draws, as base64 PNG on
//! the test's output. Run with `--ignored --nocapture`.

use super::*;
use crate::entity::land_air_look;
use glam::{DVec3, Vec2};

/// A cell's side in pixels.
const CELL: usize = 210;
const VIEWS: [(f32, f32); 5] = [(0.0, 0.06), (-0.65, 0.4), (-PI / 2.0, 0.06), (PI, 0.3), (0.5, -0.45)];

struct Canvas {
    w: usize,
    rgb: Vec<[f32; 3]>,
    depth: Vec<f32>,
}

/// One mob drawn into its cell, `turn` round and tipped by `tilt`.
fn draw(canvas: &mut Canvas, m: &Mob, (x0, y0): (usize, usize), (turn, tilt): (f32, f32), size: f32) {
    let mut mesh = EntityMesh::flat();
    let forward = Vec3::new(m.yaw.cos(), 0.0, m.yaw.sin());
    build(std::slice::from_ref(m), m.pos, forward, 64.0, 1.0, &mut mesh);
    let face = Quat::from_rotation_x(tilt) * Quat::from_rotation_y(turn) * Quat::from_rotation_arc(forward, Vec3::Z);
    let middle = Vec3::Y * m.shape().height as f32 * 0.5;
    for t in mesh.as_chunks::<3>().0 {
        let p = t.map(|v| face * (Vec3::from(v.pos) - middle) * size);
        let uv = t.map(|v| Vec2::from(v.uv));
        let shade = f32::from(t[0].light[1]) / 255.0;
        let skinned = t[0].torch[1] == skins::SKIN_MATERIAL;
        let base = [0, 1, 2].map(|i| f32::from(t[0].color[i]) / 255.0);
        let screen = p.map(|q| Vec2::new(x0 as f32 + CELL as f32 * 0.5 + q.x, y0 as f32 + CELL as f32 * 0.52 - q.y));
        let (lo, hi) = (screen[0].min(screen[1]).min(screen[2]), screen[0].max(screen[1]).max(screen[2]));
        let area = (screen[1] - screen[0]).perp_dot(screen[2] - screen[0]);
        if area.abs() < 1e-5 {
            continue;
        }
        for y in (lo.y.floor().max(y0 as f32) as usize)..=(hi.y.ceil().min((y0 + CELL - 1) as f32) as usize) {
            for x in (lo.x.floor().max(x0 as f32) as usize)..=(hi.x.ceil().min((x0 + CELL - 1) as f32) as usize) {
                let q = Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
                let a = (screen[1] - q).perp_dot(screen[2] - q) / area;
                let b = (screen[2] - q).perp_dot(screen[0] - q) / area;
                let c = 1.0 - a - b;
                if a < 0.0 || b < 0.0 || c < 0.0 {
                    continue;
                }
                let z = p[0].z * a + p[1].z * b + p[2].z * c;
                let i = y * canvas.w + x;
                if z < canvas.depth[i] - 1e-3 {
                    continue;
                }
                let at = uv[0] * a + uv[1] * b + uv[2] * c;
                let colour = if skinned {
                    let px = skins::atlas_texel(at.x.floor() as i32, at.y.floor() as i32);
                    if px[3] < 26 {
                        continue;
                    }
                    [0, 1, 2].map(|k| f32::from(px[k]) / 255.0 * base[k])
                } else {
                    base
                };
                canvas.depth[i] = z;
                canvas.rgb[i] = colour.map(|c| c * shade.powf(0.6));
            }
        }
    }
}

fn base64(bytes: &[u8]) -> String {
    const SET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len() * 4 / 3 + 4);
    for c in bytes.chunks(3) {
        let n = c.iter().fold(0u32, |n, &b| n << 8 | u32::from(b)) << (8 * (3 - c.len()));
        for i in 0..4 {
            out.push(if i <= c.len() { SET[(n >> (18 - 6 * i) & 63) as usize] as char } else { '=' });
        }
    }
    out
}

#[test]
#[ignore]
fn contact_sheet() {
    let Ok(list) = std::env::var("VC_MOB_SHEET") else { return };
    let across: usize = std::env::var("VC_MOB_SHEET_ACROSS").ok().and_then(|v| v.parse().ok()).unwrap_or(2);
    let mobs: Vec<Mob> = list
        .split_whitespace()
        .map(|entry| {
            let mut parts = entry.split('/');
            let kind = MobKind::from_name(parts.next().unwrap()).expect(entry);
            let mut m = Mob::new(kind, DVec3::ZERO, 0.0);
            m.on_ground = true;
            m.sky_light = 1.0;
            for part in parts {
                if part == "baby" {
                    m.baby = true;
                    m.age = crate::entity::animals::BABY_AGE;
                } else if part == "flying" {
                    m.on_ground = false;
                } else {
                    assert!(land_air_look::pose(&mut m, part).is_some(), "{entry}");
                }
            }
            for _ in 0..20 {
                m.tick_count += 1;
                m.tick_anim(DVec3::ZERO);
            }
            m
        })
        .collect();
    let (cols, rows) = (across * VIEWS.len(), mobs.len().div_ceil(across));
    let (w, h) = (cols * CELL, rows * CELL);
    let back = |x: usize, y: usize| {
        let k = if (x / CELL + y / CELL).is_multiple_of(2) { 0.42 } else { 0.38 };
        [k * 0.95, k, k * 1.08]
    };
    let mut canvas = Canvas { w, rgb: (0..w * h).map(|i| back(i % w, i / w)).collect(), depth: vec![f32::MIN; w * h] };
    for (i, m) in mobs.iter().enumerate() {
        let shape = m.shape();
        let size = CELL as f32 * 0.62 / (shape.height.max(shape.half_width * 2.6) as f32);
        for (v, view) in VIEWS.into_iter().enumerate() {
            let at = ((i % across * VIEWS.len() + v) * CELL, i / across * CELL);
            draw(&mut canvas, m, at, view, size);
        }
    }
    let bytes: Vec<u8> = canvas.rgb.iter().flat_map(|c| c.map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8)).collect();
    let mut file = Vec::new();
    let mut enc = png::Encoder::new(&mut file, w as u32, h as u32);
    enc.set_color(png::ColorType::Rgb);
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header().unwrap().write_image_data(&bytes).unwrap();
    println!("SHEET {}", base64(&file));
}
