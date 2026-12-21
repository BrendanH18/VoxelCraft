// How much sunlight reaches a point in volumetric fog's air (mist.wgsl),
// through the sun maps, one tap. `rel` is camera-relative and `far` its
// distance. Where the maps end, or while they aren't drawn, the air is as
// open to the sky as the eye. mist_flat.wgsl on a device without them.
fn mist_sun(rel: vec3<f32>, far: f32) -> f32 {
    let open = g.extra[EXTRA_LIGHT].z;
    let end = 0.95 * g.shadow_extent.w;
    if g.shadows.x <= 0.0 || far >= end { return open; }
    var at: vec3<f32>;
    let last = sun_last();
    if far < 34.0 || last == 0u {
        at = sun_near(rel);
    } else {
        at = sun_far(rel, select(last, 1u, far < 0.95 * g.cascades[3].y));
    }
    return mix(sun_tap(at.xy, at.z), open, smoothstep(0.8 * end, end, far));
}
