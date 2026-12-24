// Java 26.4.1 CardinalLighting in chunk face order (+X, -X, +Y, -Y,
// +Z, -Z, then the two crossed plant faces). Moving blocks and sign
// bodies use the same baked directions as the terrain.
fn inline_face_shades() -> array<f32, 8> {
    let nether = g.block_tint.w > 0.5;
    // Both planes in cross and tinted_cross request the upward shade.
    let up = select(1.0, 0.9, nether);
    return array<f32, 8>(0.6, 0.6, up, select(0.5, 0.9, nether), 0.8, 0.8, up, up);
}

// Lighting.updateLevel selects a pair of unit directions for models.
// The second light shines from below in the Nether. Java's light.glsl
// clamps each contribution before adding the ambient term.
fn level_diffuse(normal: vec3<f32>) -> f32 {
    let a = normalize(vec3<f32>(0.2, 1.0, -0.7));
    let b = vec3<f32>(-a.x, select(a.y, -a.y, g.block_tint.w > 0.5), -a.z);
    return min(1.0, 0.4 + 0.6 * (max(dot(normal, a), 0.0) + max(dot(normal, b), 0.0)));
}

// A negative shade asks the fragment for the visible normal, including
// the reverse side of a two-sided cutout. All baked shades are >= 0.
fn visible_shade(baked: f32, normal: vec3<f32>) -> f32 {
    if baked < 0.0 { return level_diffuse(normal); }
    return baked;
}

// v1.0 gap Track 5c: lightmap.fsh's ambient term, added before sky and
// block light: the dimension's `visual/ambient_light_color`, or Night
// Vision's `visual/night_vision_color` (default #999999) times
// its strength (g.effects.x), whichever is brighter.
fn ambient_light() -> vec3<f32> {
    return max(g.ambient.rgb, g.night_vision_color.rgb * g.effects.x);
}
// The lightmap of an unclamped light sum, as lightmap.fsh finishes it:
// Darkness's pulsing `DarknessScale` (g.effects.z) comes off before the
// clamp, then the Brightness option (lowered by Darkness's blend on the
// CPU) clamps and curves it.
fn lightmap(raw: vec3<f32>) -> vec3<f32> {
    return brightness(raw - vec3<f32>(g.effects.z));
}

// The Brightness option (Java's gamma, g.effects.y): lightmap.fsh moves each
// clamped light level toward its `notGamma` curve, which lifts dark levels.
fn brightness(lit: vec3<f32>) -> vec3<f32> {
    let c = clamp(lit, vec3<f32>(0.0), vec3<f32>(1.0));
    let peak = max(max(c.r, c.g), max(c.b, 1e-4));
    let inverted = 1.0 - peak;
    let curved = c * ((1.0 - inverted * inverted * inverted * inverted) / peak);
    return mix(c, curved, g.effects.y);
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

// Directional skylight; caves retain their block lighting and dimensions
// without a sun keep their steady ambient illumination.
fn daylight_tint(normal: vec3<f32>) -> vec3<f32> {
    if g.environment.x > 0.5 {
        return vec3<f32>(1.0);
    }
    if g.environment.y < 0.5 {
        return vec3<f32>(1.0);
    }
    let moon = g.sun.y < 0.0;
    let dir = select(g.sun.xyz, g.moon.xyz, moon);
    if dir.y < 0.0 { return vec3<f32>(1.0); }
    let elevation = dir.y;
    let dusk = 1.0 - smoothstep(0.05, 0.45, elevation);
    let warm = mix(vec3<f32>(1.0), vec3<f32>(1.12, 0.80, 0.58), dusk);
    // Moonlight takes its blue from `visual/sky_light_color` (the lightmap).
    let tint = select(warm, vec3<f32>(1.0), moon);
    // Round 2, T8: the moon's own light follows its phase (render::sun's
    // `moon_light`, 0 when no view inputs are set, which counts as full).
    let phase = g.extra[EXTRA_SHADOWS].x;
    let moonlit = select(1.0, phase, moon && phase > 0.0);
    let diffuse = max(dot(normal, dir), 0.0) * moonlit;
    return mix(tint * (0.62 + 0.38 * diffuse), vec3<f32>(0.85), g.params.w);
}

// VoxelCraft's Enhanced graphics: the sun-facing tint, weighted by the
// sky's share of the light; none in Classic, the Nether and the End.
// Outside the lightmap (a VoxelCraft addition Java doesn't have).
fn sun_tint(block: f32, sky: f32, normal: vec3<f32>) -> vec3<f32> {
    if g.environment.x > 0.5 || g.environment.y < 0.5 {
        return vec3<f32>(1.0);
    }
    let sky_c = light_brightness(sky / 15.0) * g.params.z * g.sky_light.rgb;
    let bl = block / 15.0;
    let p = (2.0 * bl - 1.0) * (2.0 * bl - 1.0);
    let block_c = mix(g.block_tint.rgb, vec3<f32>(1.0), 0.9 * p) * light_brightness(bl) * g.lightmap.x;
    let s = max(max(sky_c.r, sky_c.g), sky_c.b);
    let b = max(max(block_c.r, block_c.g), block_c.b);
    let share = clamp(s / max(s + b, 1e-4), 0.0, 1.0);
    return mix(vec3<f32>(1.0), daylight_tint(normal), share);
}
