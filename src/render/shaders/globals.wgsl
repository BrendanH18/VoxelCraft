// All views use this binding. See render::Globals and its layout test.
struct Globals {
    view_proj: mat4x4<f32>,
    inv_view_proj: mat4x4<f32>,
    fog_color: vec4<f32>,
    zenith_color: vec4<f32>,
    sun: vec4<f32>,
    // z: daylight (skylight multiplier), w: rain
    params: vec4<f32>,
    clouds: vec4<f32>,
    environment: vec4<f32>,
    // x: night vision strength 0..1, y: Brightness (less Darkness's blend),
    // z: Darkness's pulsing lightmap scale, w: vertical angular pixel size.
    effects: vec4<f32>,
    // rgb: visual/ambient_light_color; w: use the skyless dimension lightmap.
    ambient: vec4<f32>,
    // Java's fog: environmental start/end (spherical), render-distance start/end (cylindrical).
    fog: vec4<f32>,
    // x: sky fog end, y: cloud fog end, zw: the sky occluder's angles.
    fog_ends: vec4<f32>,
    // rgb: sRGB visual/sky_light_color (Java's gamma-space lightmap).
    // w: aerial perspective in Enhanced high-altitude views.
    sky_light: vec4<f32>,
    sunrise: vec4<f32>,
    cloud_color: vec4<f32>,
    // rgb: the fog colour, sRGB-encoded on the CPU (to_srgb(fog_color));
    // w: 1 with Improved Fog (v1.9 Track 8).
    fog_srgb: vec4<f32>,
    // v1.0 R15b: x: the lightmap's `BlockFactor` (1.4 plus the flicker),
    // y: a Wither boss bar's world darkening.
    lightmap: vec4<f32>,
    // rgb: `visual/block_light_tint` (#FFD88C).
    block_tint: vec4<f32>,
    // The End's flash, for `sky_background` (sky_common.wgsl).
    end_flash: vec4<f32>,
    sun_matrix: mat4x4<f32>,
    // Strength, inverse map size, actor map present, pass (see passes.wgsl).
    shadows: vec4<f32>,
    shadow_extent: vec4<f32>,
    water: vec4<f32>,
    damage_min_count: vec4<i32>,
    damage_max: vec4<i32>,
    damage_cells: array<vec4<i32>, 16>,
};

@group(0) @binding(0) var<uniform> g: Globals;
