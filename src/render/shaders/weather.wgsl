// Rain and snow sheets. Each sheet is one column of falling weather; the
// streaks and flakes are drawn procedurally, on a 16-texel grid so they
// match the blocky art.

struct Globals {
    view_proj: mat4x4<f32>,
    inv_view_proj: mat4x4<f32>,
    fog_color: vec4<f32>,
    zenith_color: vec4<f32>,
    sun: vec4<f32>,
    // x: fog start, y: fog end, z: daylight, w: rain strength
    params: vec4<f32>,
    clouds: vec4<f32>,
    environment: vec4<f32>,
    effects: vec4<f32>,
    ambient: vec4<f32>,
    // Java's fog: environmental start/end (spherical), render-distance start/end (cylindrical).
    fog: vec4<f32>,
    // x: sky fog end, y: cloud fog end.
    fog_ends: vec4<f32>,
    // rgb: sRGB visual/sky_light_color (Java's gamma-space lightmap).
    sky_light: vec4<f32>,
    sunrise: vec4<f32>,
    cloud_color: vec4<f32>,
    fog_srgb: vec4<f32>,
    // v1.0 R15b: x: the lightmap's `BlockFactor`, y: a Wither boss bar's
    // world darkening; rgb: `visual/block_light_tint`.
    lightmap: vec4<f32>,
    block_tint: vec4<f32>,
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
// Java 26.3's fog.glsl: spherical and cylindrical distance, and the larger
// of the environmental and render-distance fogs, blended in sRGB as Java
// blends it (exact sRGB, matching the fog colour's conversion).
fn fog_distances(rel: vec3<f32>) -> vec2<f32> {
    return vec2<f32>(length(rel), max(length(rel.xz), abs(rel.y)));
}
fn linear_fog(d: f32, start: f32, end: f32) -> f32 {
    if d <= start { return 0.0; }
    if d >= end { return 1.0; }
    return (d - start) / (end - start);
}
fn fog_value(d: vec2<f32>) -> f32 {
    return max(linear_fog(d.x, g.fog.x, g.fog.y), linear_fog(d.y, g.fog.z, g.fog.w));
}
fn apply_fog(color: vec3<f32>, d: vec2<f32>) -> vec3<f32> {
    let f = fog_value(d);
    if f <= 0.0 { return color; }
    return from_srgb(mix(to_srgb(color), to_srgb(g.fog_color.rgb), f));
}

struct VsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) seed: f32,
    // x: snow, y: sky light, z: opacity, w: block light
    @location(2) params: vec4<f32>,
    @location(3) dist: vec2<f32>,
};

@vertex
fn vs_main(
    @location(0) pos: vec3<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) seed: f32,
    @location(3) params: vec4<f32>,
) -> VsOut {
    var out: VsOut;
    out.clip = g.view_proj * vec4<f32>(pos, 1.0);
    out.uv = uv;
    out.seed = seed;
    out.params = params;
    out.dist = fog_distances(pos);
    return out;
}

fn hash1(x: f32) -> f32 {
    return fract(sin(x * 127.1) * 43758.5453);
}

// v1.0 gap Track 5c: lightmap.fsh's ambient term, as in chunk.wgsl.
fn ambient_light() -> vec3<f32> {
    return max(g.ambient.rgb, vec3<f32>(153.0 / 255.0 * g.effects.x));
}
// Darkness (g.effects.z) comes off before the clamp; Brightness (Java's
// gamma, g.effects.y) curves it, as in chunk.wgsl.
fn lightmap(raw: vec3<f32>) -> vec3<f32> {
    let c = clamp(raw - vec3<f32>(g.effects.z), vec3<f32>(0.0), vec3<f32>(1.0));
    let top = max(max(c.r, c.g), max(c.b, 1e-4));
    let inv = 1.0 - top;
    return mix(c, c * ((1.0 - inv * inv * inv * inv) / top), g.effects.y);
}
// v1.0 R15b: Java 26.3's lightmap (`Lightmap`, `lightmap.fsh`), a 16 x 16
// RGBA8 texture of every block and sky light level rebuilt each frame from
// `LightmapRenderState`: the ambient colour (or night vision's), plus sky
// light (the curve times `SkyFactor` and `visual/sky_light_color`), plus
// block light (`visual/block_light_tint` mixed toward white by
// 0.9 (2l - 1)^2, times the curve and `BlockFactor`, 1.4 plus the flicker),
// darkened by a Wither's boss bar, less Darkness's pulse, clamped and
// curved by Brightness. `lightmap_texel` is one texel in Java's gamma
// space, rounded to the texture's 8 bits.
fn light_brightness(level: f32) -> f32 {
    return level / (4.0 - 3.0 * level);
}
fn lightmap_texel(block: f32, sky: f32) -> vec3<f32> {
    let block_level = block / 15.0;
    let sky_level = sky / 15.0;
    let block_brightness = light_brightness(block_level) * g.lightmap.x;
    let sky_brightness = light_brightness(sky_level) * g.params.z;
    var color = ambient_light();
    color += g.sky_light.rgb * sky_brightness;
    let p = (2.0 * block_level - 1.0) * (2.0 * block_level - 1.0);
    color += mix(g.block_tint.rgb, vec3<f32>(1.0), 0.9 * p) * block_brightness;
    color = mix(color, color * vec3<f32>(0.7, 0.6, 0.6), g.lightmap.y);
    return round(lightmap(color) * 255.0) / 255.0;
}
// `sample_lightmap.glsl` for block and sky levels 0..15 (Java's UV2 / 16):
// the texture's linear filter blends the four nearest texels, clamped to
// its edge texels. Whole levels read one texel.
fn sample_lightmap(block: f32, sky: f32) -> vec3<f32> {
    let b = clamp(block, 0.0, 15.0);
    let s = clamp(sky, 0.0, 15.0);
    let b0 = floor(b);
    let s0 = floor(s);
    let fb = b - b0;
    let fs = s - s0;
    var c = lightmap_texel(b0, s0);
    if fb > 0.0 || fs > 0.0 {
        let b1 = min(b0 + 1.0, 15.0);
        let s1 = min(s0 + 1.0, 15.0);
        c = mix(mix(c, lightmap_texel(b1, s0), fb), mix(lightmap_texel(b0, s1), lightmap_texel(b1, s1), fb), fs);
    }
    return c;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let t = g.sun.w;
    let snow = in.params.x > 0.5;
    // Four lanes of drops per sheet, each with its own speed and phase.
    let lanes = 4.0;
    let lane = floor(in.uv.x * lanes);
    let h = hash1(in.seed * 13.7 + lane * 3.1);
    // Texel position within the lane (16 texels per block, 4 per lane).
    let tx = floor(fract(in.uv.x * lanes) * 4.0);
    var alpha = 0.0;
    var color = vec3<f32>(0.0);
    if snow {
        // Flakes drift down slowly and sway from side to side.
        let fall = in.uv.y + t * (1.2 + h * 0.6) + h * 9.0;
        let cell = floor(fall * 2.0);
        let ch = hash1(cell * 7.3 + in.seed + lane * 11.0);
        let sway = floor((sin(t * 1.5 + ch * 6.28) * 0.5 + 0.5) * 3.0);
        let ty = floor(fract(fall * 2.0) * 8.0);
        if ch > 0.65 && tx == sway && ty == 3.0 {
            alpha = 0.9;
            color = vec3<f32>(0.95, 0.97, 1.0);
        }
    } else {
        // Thin streaks falling fast, on a 64-texel grid across the sheet as
        // Java's rain texture is (v0.18 Track 8: the old 16-texel streaks
        // were four times as wide and crowded the view near the camera).
        let rain_lanes = 8.0;
        let rain_lane = floor(in.uv.x * rain_lanes);
        let rh = hash1(in.seed * 13.7 + rain_lane * 3.1);
        let rx = floor(fract(in.uv.x * rain_lanes) * 8.0);
        let fall = (in.uv.y + t * (11.0 + rh * 4.0)) * 0.75 + rh * 7.0;
        let cell = floor(fall);
        let ch = hash1(cell * 5.9 + in.seed + rain_lane * 17.0);
        let ty = fract(fall);
        if ch > 0.5 && rx == floor(fract(ch * 7.0) * 8.0) && ty < 0.22 {
            alpha = 0.6 * (1.0 - ty / 0.22 * 0.5);
            color = vec3<f32>(0.62, 0.7, 0.85);
        }
    }
    // Thin out right in front of the eyes.
    alpha *= smoothstep(0.8, 3.0, in.dist.x);
    if alpha <= 0.0 {
        discard;
    }
    // v1.0 R15b: the column's lightmap colour (`WeatherEffectRenderer`'s
    // light coordinates through `sample_lightmap`), converted once for the
    // sRGB target.
    let light = from_srgb(sample_lightmap(in.params.w * 15.0, in.params.y * 15.0));
    var c = pow(color, vec3<f32>(2.2)) * light;
    c = apply_fog(c, in.dist);
    return vec4<f32>(c, alpha * in.params.z);
}
