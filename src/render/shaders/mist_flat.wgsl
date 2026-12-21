// mist_sun.wgsl on a device without sun maps: the air is as open to the
// sky as the eye.
fn mist_sun(rel: vec3<f32>, far: f32) -> f32 {
    return g.extra[EXTRA_LIGHT].z;
}

// The way to the body that lights the air (sun.wgsl's).
fn sun_caster() -> vec3<f32> {
    return select(g.sun.xyz, -g.sun.xyz, g.sun.y < 0.0);
}
