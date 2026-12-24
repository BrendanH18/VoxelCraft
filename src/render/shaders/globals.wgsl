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
    // rgb: visual/ambient_light_color, w: inline dimension type.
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
    // rgb: visual/block_light_tint, w: Nether cardinal lighting.
    block_tint: vec4<f32>,
    night_vision_color: vec4<f32>,
    // xyz: moon direction, w: phase. Stars have their own rotation,
    // brightness and a flag for explicit sky attributes.
    moon: vec4<f32>,
    stars: vec4<f32>,
    // The End's flash, for `sky_background` (sky_common.wgsl). Elsewhere
    // Detailed Sky's inputs, 0 without it (render/air.rs): the eye's height
    // over the sea or the lava sea, dawn mist, unused, lightning flash.
    end_flash: vec4<f32>,
    sun_matrix: mat4x4<f32>,
    // Strength, inverse map size, actor map present, pass (see passes.wgsl).
    shadows: vec4<f32>,
    // The nearest sun map's texel in blocks, the start and end of its fade,
    // and the end of the farthest map's.
    shadow_extent: vec4<f32>,
    water: vec4<f32>,
    // The Enhanced effects (docs/graphics.md). All zero in Classic and on a
    // device without room for them. Levels are 0 off, 1 Medium, 2 High.
    // This view's rectangle in the frame: x, y, width, height in pixels.
    // Post passes and the world's HDR image start at 0, 0. Below 100 %
    // Render Scale, zw is the size the world's HDR images are drawn at.
    screen: vec4<f32>,
    // x: waving plants, y: surface detail, z: water detail, w: coloured light.
    detail: vec4<f32>,
    // x: ambient occlusion, y: bloom, z: light shafts, w: detailed
    // sky, which falls from 1 to 0 as Blindness, Darkness or the void close in.
    stages: vec4<f32>,
    // xy: the wind's horizontal direction, z: its strength, w: how wet open
    // ground is, 0 to 1.
    wind: vec4<f32>,
    // The farther sun maps, for sun.wgsl. 0: their scales relative to
    // sun_matrix (0 for none), then a texel of the image. 1, 2: offset and
    // turn. 3: the eye's height, the end of map 1, the start of the last
    // fade, and 1 with the eye in water.
    cascades: array<vec4<f32>, 4>,
    // xyz: the eye's position wrapped to the hue volume, in blocks, so its
    // fraction is the place in its block. w: unused (round 1's held light,
    // now a dynamic light).
    hue: vec4<f32>,
    // x: exposure, yzw: unused.
    grade: vec4<f32>,
    // Round 2 (docs/graphics.md), zero exactly when the fields above are.
    // x: screen reflections, y: volumetric clouds, z: volumetric fog, w:
    // temporal smoothing, each 0 off, 1 Medium, 2 High.
    levels: vec4<f32>,
    // 0 or 1. x: dynamic lights, y: particle detail, z: contact shadows,
    // w: coloured shadows.
    switches: vec4<f32>,
    // x: eye adaptation (0 or 1), y: motion blur, z: depth of field (levels),
    // w: lens flare (0 or 1).
    camera: vec4<f32>,
    // x: colour grading (level), y: heat haze (0 or 1), z: Render Scale, 1
    // for the whole view, w: reset the camera when this slot changes level.
    look: vec4<f32>,
    // The last frame's view_proj in this frame's camera-relative space, for
    // where a pixel was, without temporal smoothing's jitter. view_proj and
    // inv_view_proj carry this frame's (g.extra[EXTRA_TEMPORAL].xy, in NDC):
    // inv_view_proj * (ndc + jitter, depth, 1) is the point at ndc's pixel
    // middle. Enhanced views only (post/temporal.rs).
    prev_view_proj: mat4x4<f32>,
    // Each track's own inputs, two from its EXTRA_ index below.
    extra: array<vec4<f32>, 16>,
    // Dynamic lights, two each: xyz camera-relative position, w radius in
    // blocks; rgb linear colour, its luma the strength, w the level at the
    // source, 0 to 0.95 (lights.wgsl). Zero for none, after the rest.
    lights: array<vec4<f32>, 16>,
    damage_min_count: vec4<i32>,
    damage_max: vec4<i32>,
    damage_cells: array<vec4<i32>, 16>,
};

@group(0) @binding(0) var<uniform> g: Globals;

// Globals.extra's slots, two for each round-2 track (render::EXTRA_*).
const EXTRA_TEMPORAL: u32 = 0u;
const EXTRA_REFLECTIONS: u32 = 2u;
const EXTRA_WATER: u32 = 4u;
const EXTRA_SKY: u32 = 6u;
const EXTRA_CAMERA: u32 = 8u;
// Volumetric fog's (render/lights.rs): swamp share, cave dust, the eye's
// sky light, the share of the fog shown; the eye's x and z wrapped to
// MIST_WRAP, its y, the dawn mist.
const EXTRA_LIGHT: u32 = 10u;
const EXTRA_SURFACES: u32 = 12u;
const EXTRA_SHADOWS: u32 = 14u;
// Globals.lights holds this many (render::lights::MAX).
const MAX_LIGHTS: u32 = 8u;

// Render Scale (T1): a view's own world passes, drawn at a share of its
// pixels, sample textures as finely as the whole view would, so texels stay
// sharp. Multiply a texture's UV gradients by this. 1 in Classic, at 100 %
// and in the sun, mirror and portrait passes.
fn texel_scale() -> f32 {
    return select(1.0, g.look.z, g.look.z > 0.0 && g.shadows.w == 0.0);
}
