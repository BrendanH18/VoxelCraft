//! Beacon beams (`BeaconRenderer`), and their texture.
use super::*;
use crate::entity::dragon_model::TexturedBeam;

/// v1.14 Track 19: `entity/beacon/beacon_beam`, a layer of the block
/// textures because it repeats up the whole beam.
pub const BEACON_BEAM_TEX: u16 = 5701;
const _: () = assert!(BEACON_BEAM_TEX < crate::mods::content::MISSING_LAYER);

/// v0.16 Track C: beacon beams. v1.14 Track 19: textured as Java's
/// (`submitBeaconBeam`): for each section a solid beam that turns and a
/// glow round it that doesn't, both scrolling up and at full brightness,
/// wider past 96 blocks unless seen through a spyglass (`scoping`); the
/// last section goes on for `MAX_RENDER_Y`, 2048 blocks. Only beams within
/// Java's view distance (`renderDistance * 16` blocks horizontally, v1.0
/// Track 2) are drawn.
pub fn build_beacon_beams(
    world: &crate::world::World,
    camera: DVec3,
    scoping: bool,
    time: f32,
    view: impl Into<crate::entity::draw_distance::DrawDistance>,
    out: &mut EntityMesh,
) {
    let view = view.into();
    for (pos, sections) in world.beacon_beams() {
        let centre = pos.as_dvec3() + DVec3::splat(0.5);
        // `BeaconRenderer.shouldRender` measures from the beacon's centre.
        if !view.beacon(centre, camera) {
            continue;
        }
        let sections = sections.iter().map(|s| (s.height, s.color));
        push_sections(sections, (centre - DVec3::Y * 0.5 - camera).as_vec3(), scoping, time, out);
    }
}

/// One beacon's beam from the middle of its cell's floor at `rel`.
fn push_sections(
    sections: impl ExactSizeIterator<Item = (i32, [u8; 3])>,
    rel: Vec3,
    scoping: bool,
    time: f32,
    out: &mut EntityMesh,
) {
    let wide = if scoping { 1.0 } else { (rel.with_y(0.0).length() / 96.0).max(1.0) };
    let last = sections.len().wrapping_sub(1);
    let mut start = 0;
    for (i, (height, color)) in sections.enumerate() {
        let beam = TexturedBeam {
            layer: BEACON_BEAM_TEX,
            scale: 1.0,
            // `Math.floorMod(gameTime, 40) + partialTicks`, from the frame
            // clock.
            animation: (time * 20.0).rem_euclid(40.0),
            start,
            height: if i == last { 2048 } else { height },
            color,
            solid_radius: 0.2 * wide,
            glow_radius: 0.25 * wide,
        };
        beam.push(rel, out);
        start += height;
    }
}

/// The texture's texel: this game's own art, an opaque grey the section's
/// colour tints, bright down the middle with two slow waves crossing it.
/// It tiles from bottom to top.
pub fn beacon_beam_pixel(x: usize, y: usize) -> [u8; 4] {
    let across = (x as f32 - 7.5).abs() / 7.5;
    let turn = |k: f32| (y as f32 / 16.0 * k * TAU + x as f32 * 0.55).sin();
    let light = 252.0 - 70.0 * across * across + 13.0 * turn(1.0) - 9.0 * turn(-2.0);
    let k = light.clamp(120.0, 255.0) as u8;
    [k, k, k, 255]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two sections: a coloured one of its own height, then one that goes
    /// on out of sight; as wide as Java's near by, wider far off, and not
    /// through a spyglass.
    #[test]
    fn a_beacon_s_beam_is_java_s() {
        let sections = [(5, [255, 0, 0]), (3, [0, 0, 255])];
        let draw = |rel: Vec3, scoping: bool| {
            let mut out = EntityMesh::default();
            push_sections(sections.iter().copied(), rel, scoping, 0.35, &mut out);
            assert!(out.boxes().is_empty(), "no plain boxes");
            assert_eq!((out.len(), out.translucent().len()), (2 * 24, 2 * 24));
            out
        };
        let near = draw(Vec3::new(0.0, 0.0, -20.0), false);
        let layer = |v: &EntityVertex| u16::from_le_bytes([v.torch[2], v.torch[3]]);
        assert!(near.iter().chain(near.translucent()).all(|v| layer(v) == BEACON_BEAM_TEX && v.light[3] == 255));
        let heights = |out: &EntityMesh, i: usize| {
            let ys = out[i * 24..(i + 1) * 24].iter().map(|v| v.pos[1]);
            ys.fold((f32::MAX, f32::MIN), |(l, h), y| (l.min(y), h.max(y)))
        };
        assert_eq!((heights(&near, 0), heights(&near, 1)), ((0.0, 5.0), (5.0, 2053.0)));
        let width = |out: &EntityMesh, far: f32| {
            let glow = out.translucent().iter().map(|v| v.pos[0].abs()).fold(0.0, f32::max);
            let solid = out.iter().map(|v| Vec3::new(v.pos[0], 0.0, v.pos[2] + far).length()).fold(0.0, f32::max);
            (solid, glow)
        };
        let close = |a: (f32, f32), b: (f32, f32)| (a.0 - b.0).abs() < 1e-3 && (a.1 - b.1).abs() < 1e-3;
        assert!(close(width(&near, 20.0), (0.2, 0.25)));
        assert!(close(width(&draw(Vec3::NEG_Z * 192.0, false), 192.0), (0.4, 0.5)));
        assert!(close(width(&draw(Vec3::NEG_Z * 192.0, true), 192.0), (0.2, 0.25)));
    }

    #[test]
    fn the_texture_is_opaque_and_uneven() {
        let all: Vec<_> = (0..256).map(|i| beacon_beam_pixel(i % 16, i / 16)).collect();
        assert!(all.iter().all(|p| p[3] == 255 && p[0] >= 120));
        assert!(all.iter().map(|p| p[0]).collect::<std::collections::BTreeSet<_>>().len() > 20);
    }
}
