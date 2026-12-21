// Dynamic lights (round 2, T6; docs/graphics.md): light from carried,
// dropped, burning and glowing things, shots, fireworks, lightning and
// explosions, which the world's light levels don't hold. Globals.lights has
// up to MAX_LIGHTS of them, two vec4s each, first, and zeros after them
// (render/lights.rs): xyz the place from the camera and w the reach in
// blocks; rgb the colour, its luma the light's strength, and w its level at
// the source, 0 to 0.95 for levels 0 to 15.
//
// A light raises the block light a surface has, as a lamp of its level
// would, falling a level and a tenth a block. Light the surface already has
// from lamps, daylight or Night Vision counts against it, as in Java where
// the brightest light wins, so a torch adds nothing in full sun. Walls don't
// stop it, and it casts no shadow.

fn dyn_luma(c: vec3<f32>) -> f32 {
    return dot(c, vec3<f32>(0.2126, 0.7152, 0.0722));
}

// What block light of `level` (0 to 1) adds to the lightmap's sum, as
// lightmap_texel adds it.
fn dyn_lamp(level: f32) -> vec3<f32> {
    let p = (2.0 * level - 1.0) * (2.0 * level - 1.0);
    return mix(g.block_tint.rgb, vec3<f32>(1.0), 0.9 * p) * (light_brightness(level) * g.lightmap.x);
}

// Java's face shade, as the terrain bakes it into its light (top 1, north
// and south 0.8, east and west 0.6, bottom 0.5), for the light these add
// after it. 1 for a particle, which has no normal.
fn dyn_face(normal: vec3<f32>) -> f32 {
    let n = normal * normal;
    let total = n.x + n.y + n.z;
    if total < 0.01 { return 1.0; }
    return (n.y * select(0.5, 1.0, normal.y > 0.0) + 0.8 * n.z + 0.6 * n.x) / total;
}

// The light the dynamic lights add to a surface at `rel` (camera-relative)
// facing `normal`, in the units of the light the world shaders multiply by
// the albedo. `sky` and `block` are the surface's own levels, 0 to 1.
// `normal` is zero for a particle, which faces every way. Called only with
// Dynamic Lights on (g.switches.x), after the sun's shadow and the hue.
fn dynamic_light(rel: vec3<f32>, normal: vec3<f32>, sky: f32, block: f32) -> vec3<f32> {
    if g.lights[1].w <= 0.0 { return vec3<f32>(0.0); }
    let rest = ambient_light() + g.sky_light.rgb * (light_brightness(sky) * g.params.z);
    let without = dyn_luma(from_srgb(lightmap(rest)));
    let lamp = dyn_luma(from_srgb(lightmap(rest + dyn_lamp(block)))) - without;
    let flat = dot(normal, normal) < 0.01;
    var top = 0.0;
    var sum = 0.0;
    var tint = vec3<f32>(0.0);
    for (var i = 0u; i < MAX_LIGHTS; i += 1u) {
        let at = g.lights[2u * i];
        let c = g.lights[2u * i + 1u];
        if c.w <= 0.0 { break; }
        let way = at.xyz - rel;
        let dist = length(way);
        let level = c.w * (1.0 - dist / at.w);
        if level <= 0.0 { continue; }
        // A surface turned toward the light takes more of it.
        let facing = select(0.7 + 0.3 * dot(normal, way) / (dist + 0.75), 0.85, flat);
        let gain = max(dyn_luma(from_srgb(lightmap(rest + dyn_lamp(level)))) - without, 0.0) * facing;
        top = max(top, gain);
        sum += gain;
        tint += c.rgb * gain;
    }
    if sum <= 0.0 { return vec3<f32>(0.0); }
    // The brightest counts, and a little of the rest, as two torches
    // together light a wall a little more than one.
    let total = top + 0.25 * (sum - top);
    return tint / sum * (max(total - lamp, 0.0) * dyn_face(normal));
}
