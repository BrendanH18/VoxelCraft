// Procedural sky: Java 26.3's sky colour overhead fogged toward the fog
// colour (`sky.fsh`), with VoxelCraft's own sun, moon, stars and glow.
// Clouds are their own pass (clouds.wgsl).

struct Globals {
    view_proj: mat4x4<f32>,
    inv_view_proj: mat4x4<f32>,
    // Linear fog colour: the horizon, and what terrain fades into.
    fog_color: vec4<f32>,
    // Linear sky colour overhead (Java's `visual/sky_color`).
    zenith_color: vec4<f32>,
    // xyz: direction towards the sun, w: time in seconds.
    sun: vec4<f32>,
    // z: daylight, w: rain strength
    params: vec4<f32>,
    clouds: vec4<f32>,
    environment: vec4<f32>,
    effects: vec4<f32>,
    ambient: vec4<f32>,
    fog: vec4<f32>,
    // x: sky fog end, y: cloud fog end, zw: the sky occluder's start and
    // end angles (equal when there is none).
    fog_ends: vec4<f32>,
    sky_light: vec4<f32>,
    // Linear sunrise/sunset colour and strength.
    sunrise: vec4<f32>,
    cloud_color: vec4<f32>,
    fog_srgb: vec4<f32>,
    lightmap: vec4<f32>,
    block_tint: vec4<f32>,
    // v1.0 R15b: xyz: the way to the End's flash, w: its intensity.
    end_flash: vec4<f32>,
};

@group(0) @binding(0) var<uniform> g: Globals;

// The exact sRGB transfer the target encodes with, so a colour taken
// from linear to sRGB and back is unchanged and a fully fogged pixel
// shows Java's fog colour byte for byte.
fn to_srgb(c: vec3<f32>) -> vec3<f32> {
    let x = max(c, vec3<f32>(0.0));
    return select(1.055 * pow(x, vec3<f32>(1.0 / 2.4)) - 0.055, x * 12.92, x <= vec3<f32>(0.0031308));
}
fn from_srgb(c: vec3<f32>) -> vec3<f32> {
    let x = max(c, vec3<f32>(0.0));
    return select(pow((x + 0.055) / 1.055, vec3<f32>(2.4)), x / 12.92, x <= vec3<f32>(0.04045));
}

// ---------------------------------------------------------------- sky

struct SkyOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) ndc: vec2<f32>,
};

@vertex
fn vs_sky(@builtin(vertex_index) i: u32) -> SkyOut {
    // Full-screen triangle at the far plane (depth 0 with reverse-Z), so the
    // depth test limits it to pixels no geometry covered.
    let uv = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    let ndc = uv * 2.0 - 1.0;
    var out: SkyOut;
    out.clip = vec4<f32>(ndc, 0.0, 1.0);
    out.ndc = ndc;
    return out;
}

@fragment
fn fs_sky(in: SkyOut) -> @location(0) vec4<f32> {
    let far = g.inv_view_proj * vec4<f32>(in.ndc, 0.0001, 1.0);
    return vec4<f32>(sky_background(normalize(far.xyz / far.w)), 1.0);
}
