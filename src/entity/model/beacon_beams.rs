//! Beacon beams.
use super::*;

/// v0.16 Track C: beacon beams (`BeaconRenderer`): per section a spinning
/// inner column of the section's colour and a wider translucent glow,
/// both drawn at full brightness; the last section reaches the top of the
/// world. Only beams within Java's view distance (`renderDistance * 16`
/// blocks horizontally, v1.0 Track 2) are drawn.
pub fn build_beacon_beams(
    world: &crate::world::World,
    camera: DVec3,
    time: f32,
    view: impl Into<crate::entity::draw_distance::DrawDistance>,
    out: &mut EntityMesh,
) {
    let view = view.into();
    let top = world.max_y() as f32;
    for (pos, sections) in world.beacon_beams() {
        let base = pos.as_dvec3() + DVec3::new(0.5, 0.0, 0.5);
        // `BeaconRenderer.shouldRender` measures from the beacon's centre.
        if !view.beacon(pos.as_dvec3() + DVec3::splat(0.5), camera) {
            continue;
        }
        let rel = (base - camera).as_vec3();
        let spin = Quat::from_rotation_y(time * 2.25 * 0.1);
        let mut y = 0.0f32;
        for (i, s) in sections.iter().enumerate() {
            let last = i + 1 == sections.len();
            let height = if last { (top - pos.y as f32 - y).max(s.height as f32) } else { s.height as f32 };
            // Model pixels: 16 to a block.
            let (lo, hi) = (y * 16.0, (y + height) * 16.0);
            let inner = Cuboid {
                min: [-3.2, lo, -3.2],
                max: [3.2, hi, 3.2],
                color: s.color,
                noise: 10,
                translucent: true,
                pattern: 0,
                tex: None,
            };
            let glow = Cuboid {
                min: [-4.0, lo, -4.0],
                max: [4.0, hi, 4.0],
                color: s.color,
                noise: 0,
                translucent: true,
                pattern: 0,
                tex: None,
            };
            for (j, c) in [inner, glow].iter().enumerate() {
                push_cuboid(
                    out,
                    c,
                    &|v: Vec3| rel + spin * v / 16.0,
                    spin,
                    ([255, 255, 0, 255], 255),
                    (FIRE, 0.0),
                    (i * 2 + j) as f32,
                );
            }
            y += height;
        }
    }
}
