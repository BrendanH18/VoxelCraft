// The colour of nearby block light. Levels stay the world's own: this only
// turns the lightmap's warm white toward the colour of the block that gives
// the light, and adds the soft light of a lamp in the player's hand. Bound
// in the world, mirror and scene groups.
//
// One texel a block, wrapped every HUE_SPAN blocks, with a border of one
// texel for the filter (hue.rs). rgb: the hue, its brightest channel 1, or
// zero with alpha where no light reaches, so solid cells weigh nothing.
// Alpha is 1 or 254 in 255 in a lamp's own cell.
@group(0) @binding(9) var hue_volume: texture_3d<f32>;

const HUE_SPAN: f32 = 96.0;
// Blocks from the eye over which the colour gives way to Java's.
const HUE_NEAR: f32 = 27.0;
const HUE_FAR: f32 = 36.0;

fn hue_luma(c: vec3<f32>) -> f32 {
    return dot(c, vec3<f32>(0.2126, 0.7152, 0.0722));
}

fn hue_cell(at: vec3<f32>) -> vec3<f32> {
    return fract((g.hue.xyz + at) / HUE_SPAN) * HUE_SPAN;
}

// Whether a surface belongs to a lamp: lava, glowstone, a torch.
fn hue_lamp_at(rel: vec3<f32>, normal: vec3<f32>) -> bool {
    let cell = vec3<i32>(floor(hue_cell(rel - normal * 0.02))) + 1;
    let code = u32(round(textureLoad(hue_volume, cell, 0).a * 255.0));
    return code == 1u || code == 254u;
}

// A hue of luma 1, and how far to trust it. Half a block off the surface is
// the middle of the air in front of it, so the wall behind has no say.
fn hue_near(rel: vec3<f32>, normal: vec3<f32>, block: f32, actor: bool) -> vec4<f32> {
    let near = 1.0 - smoothstep(HUE_NEAR, HUE_FAR, length(rel));
    if near <= 0.0 { return vec4<f32>(1.0, 1.0, 1.0, 0.0); }
    // Flames, which only their art should colour. Nothing else but the
    // inside of a lamp reaches the full level.
    if !actor && block > 0.999 { return vec4<f32>(1.0, 1.0, 1.0, near); }
    let cell = hue_cell(rel + normal * 0.5);
    let s = textureSampleLevel(hue_volume, mirror_read, (cell + 1.0) / (HUE_SPAN + 2.0), 0.0);
    if s.a < 0.004 { return vec4<f32>(1.0, 1.0, 1.0, 0.0); }
    // A lamp's art has its light's colour already, so it takes a third of
    // it: for a warm lamp, what Java's own light gives it.
    if !actor && hue_lamp_at(rel, normal) {
        let own = mix(vec3<f32>(1.0), s.rgb / max(s.r, max(s.g, s.b)), 0.35);
        return vec4<f32>(own / hue_luma(own), near);
    }
    return vec4<f32>(s.rgb / hue_luma(s.rgb), near * smoothstep(0.0, 0.25, s.a));
}

// What block light adds to the lightmap before it is clamped (`lightmap_texel`).
fn hue_lamp(block: f32) -> vec3<f32> {
    let p = (2.0 * block - 1.0) * (2.0 * block - 1.0);
    return mix(g.block_tint.rgb, vec3<f32>(1.0), 0.9 * p) * (light_brightness(block) * g.lightmap.x);
}

// Multiplies a block's light. `sky` and `block` are its levels, 0 to 1: a
// surface the sky lights more than the block keeps more of its own. 1
// leaves it alone. Called only with Coloured Light on (g.detail.w).
fn block_hue(rel: vec3<f32>, normal: vec3<f32>, sky: f32, block: f32) -> vec3<f32> {
    return hue_of(rel, normal, sky, block, false);
}
// The same for a mob or an item, which may stand in a lamp's cell.
fn actor_hue(rel: vec3<f32>, normal: vec3<f32>, sky: f32, block: f32) -> vec3<f32> {
    return hue_of(rel, normal, sky, block, true);
}

fn hue_of(rel: vec3<f32>, normal: vec3<f32>, sky: f32, block: f32, actor: bool) -> vec3<f32> {
    // The held lamp: hue.w packs its level and colour, grade.yzw is the way
    // to it. It falls a little faster than a placed one.
    let code = u32(g.hue.w);
    var held = 0.0;
    var facing = 1.0;
    if code != 0u {
        let way = g.grade.yzw - rel;
        let dist = length(way);
        held = clamp((f32(code & 15u) * 0.95 - 1.1 * dist) / 15.0, 0.0, 1.0);
        facing = 0.7 + 0.3 * dot(normal, way) / (dist + 0.75);
    }
    if max(block, held) < 0.002 { return vec3<f32>(1.0); }

    // The light with and without the lamps, so daylight, ambient light and
    // Night Vision keep their own colour and take the lamp's share.
    let rest = ambient_light() + g.sky_light.rgb * (light_brightness(sky) * g.params.z);
    let without = from_srgb(lightmap(rest));
    let now = from_srgb(lightmap(rest + hue_lamp(block)));
    let lamp = hue_luma(now - without);
    let hue = hue_near(rel, normal, block, actor);
    var lit = mix(now, without + hue.rgb * lamp, hue.a);
    if held > 0.0 {
        let tint = vec3<f32>(f32((code >> 4u) & 127u) / 127.0, f32((code >> 11u) & 127u) / 127.0,
                             f32((code >> 18u) & 63u) / 63.0);
        let carried = hue_luma(from_srgb(lightmap(rest + hue_lamp(held))) - without) * facing;
        lit += tint * (max(carried - lamp, 0.0) / hue_luma(tint));
    }
    return lit / max(now, vec3<f32>(1e-4));
}
