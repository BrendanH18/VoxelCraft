// Dynamic lights (round 2, T6; docs/graphics.md): light from carried,
// dropped and burning things, which the world's light levels don't hold.
// Globals.lights has up to MAX_LIGHTS of them, two vec4s each, and zeros
// for the rest.
//
// The light they add to a surface at `rel` (camera-relative) facing
// `normal`, in the units of the light the world shaders multiply by the
// albedo. `normal` is zero for a particle, which faces every way. Called
// only with Dynamic Lights on (g.switches.x), after the sun's shadow and
// the hue. Zero adds nothing.
fn dynamic_light(rel: vec3<f32>, normal: vec3<f32>) -> vec3<f32> {
    return vec3<f32>(0.0);
}
