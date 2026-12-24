struct Axes { right: vec4<f32>, up: vec4<f32> };

@group(1) @binding(0) var blocks: texture_2d_array<f32>;
@group(1) @binding(2) var items: texture_2d_array<f32>;
@group(1) @binding(1) var blocks_sampler: sampler;
// Extra pages on adapters that cap texture arrays (see `block_shader`).
@group(1) @binding(3) var blocks_1: texture_2d_array<f32>;
@group(1) @binding(4) var blocks_2: texture_2d_array<f32>;
@group(1) @binding(5) var blocks_3: texture_2d_array<f32>;
@group(1) @binding(6) var blocks_4: texture_2d_array<f32>;
@group(1) @binding(7) var blocks_5: texture_2d_array<f32>;
@group(1) @binding(8) var blocks_6: texture_2d_array<f32>;
@group(1) @binding(9) var blocks_7: texture_2d_array<f32>;
const BLOCK_PAGING: bool = false;
const PAGE_LAYERS: u32 = 8192u;
fn sample_block(uv: vec2<f32>, layer: u32) -> vec4<f32> {
    if !BLOCK_PAGING {
        if texel_scale() < 1.0 { return textureSampleBias(blocks, blocks_sampler, uv, layer, log2(texel_scale())); }
        return textureSample(blocks, blocks_sampler, uv, layer);
    }
    let dx = dpdx(uv) * texel_scale();
    let dy = dpdy(uv) * texel_scale();
    let local = layer % PAGE_LAYERS;
    switch layer / PAGE_LAYERS {
        case 1u: { return textureSampleGrad(blocks_1, blocks_sampler, uv, local, dx, dy); }
        case 2u: { return textureSampleGrad(blocks_2, blocks_sampler, uv, local, dx, dy); }
        case 3u: { return textureSampleGrad(blocks_3, blocks_sampler, uv, local, dx, dy); }
        case 4u: { return textureSampleGrad(blocks_4, blocks_sampler, uv, local, dx, dy); }
        case 5u: { return textureSampleGrad(blocks_5, blocks_sampler, uv, local, dx, dy); }
        case 6u: { return textureSampleGrad(blocks_6, blocks_sampler, uv, local, dx, dy); }
        case 7u: { return textureSampleGrad(blocks_7, blocks_sampler, uv, local, dx, dy); }
        default: { return textureSampleGrad(blocks, blocks_sampler, uv, local, dx, dy); }
    }
}
@group(2) @binding(0) var sprites: texture_2d_array<f32>;
@group(2) @binding(1) var sprite_sampler: sampler;
@group(2) @binding(2) var<uniform> axes: Axes;
struct Output {
    @builtin(position) clip: vec4<f32>, @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>, @location(2) @interpolate(flat) light: vec4<f32>,
    @location(3) dist: vec3<f32>,
    @location(4) rel: vec3<f32>,
    // 1 for the splash of a raindrop, plus twice Particle Detail's glow in
    // sixteenths (`glow_of`).
    @location(5) @interpolate(flat) rain: f32,
    // How far off a surface it starts to fade, for `fs_soft`.
    @location(6) @interpolate(flat) fade: f32,
};
// Blocks over which a big soft particle fades into what is behind it.
const SOFT_DEPTH: f32 = 0.3;
@vertex fn vs_main(
    @builtin(vertex_index) vertex: u32, @location(0) center: vec3<f32>,
    @location(1) size: f32, @location(2) uv: vec4<f32>, @location(3) color: vec4<f32>,
    @location(4) light: vec4<f32>, @location(5) roll: vec4<f32>,
) -> Output {
    let corners = array<vec2<f32>, 6>(vec2<f32>(0., 1.), vec2<f32>(1., 1.), vec2<f32>(1., 0.), vec2<f32>(1., 0.), vec2<f32>(0., 0.), vec2<f32>(0., 1.));
    let c = corners[vertex];
    // R16b: the quad's roll (`SingleQuadParticle.roll`) in the view plane.
    let off = vec2<f32>((c.x * 2. - 1.) * size, (1. - c.y * 2.) * size);
    let cr = cos(roll.x); let sr = sin(roll.x);
    let turned = vec2<f32>(off.x * cr - off.y * sr, off.x * sr + off.y * cr);
    var quad = axes.right.xyz * turned.x + axes.up.xyz * turned.y;
    // v1.14 Track 8 (`turn` in render/particles.rs): a quad that stands
    // upright and only turns about, and one with its own way to face: its
    // sway, then its pitch, then its yaw.
    if roll.w > 1.5 {
        let cs = cos(roll.y); let ss = sin(roll.y);
        let pitch = (roll.w - 2.) * 6.2831853;
        let cp = cos(pitch); let sp = sin(pitch);
        let a = vec3<f32>(off.x * cs, off.y, -off.x * ss);
        let b = vec3<f32>(a.x, a.y * cp - a.z * sp, a.y * sp + a.z * cp);
        quad = vec3<f32>(b.x * cr + b.z * sr, b.y, b.z * cr - b.x * sr);
    } else if roll.w > 0.5 {
        let across = axes.right.xz / max(length(axes.right.xz), 0.0001);
        quad = vec3<f32>(across.x * turned.x, turned.y, across.y * turned.x);
    }
    let pos = center + quad;
    var out: Output;
    out.clip = g.view_proj * vec4<f32>(pos, 1.);
    out.uv = mix(uv.xy, uv.zw, c);
    out.color = color; out.light = light; out.dist = fog_distances(center);
    out.rel = pos;
    // v1.14 Track 8: a small puff keeps to Java's hard edge. A furnace's
    // smoke starts a fiftieth of a block off its front and would never show.
    out.fade = SOFT_DEPTH * smoothstep(0.08, 0.3, size);
    out.rain = select(roll.y, 0., roll.w > 1.5) + 2. * round(clamp(roll.z, 0., 4.) * 16.);
    return out;
}

// Particle Detail (round 2, T6): how far past display white a glowing
// particle goes, so Bloom catches it. 0 for the rest (render/particles.rs).
fn glow_of(in: Output) -> f32 {
    return floor(in.rain * 0.5) / 16.;
}
fn is_rain(in: Output) -> bool {
    return in.rain - 2. * floor(in.rain * 0.5) > 0.5;
}
fn particle(in: Output) -> vec4<f32> {
    var texel: vec4<f32>;
    // light.w: 0 sprite, 1 block, 4 item icon (v1.0 gap Track 2g); +2 emissive.
    if in.light.w > 3.5 {
        texel = icon_level(in.uv, u32(in.light.z));
    } else if (in.light.w % 2.) > 0.5 {
        texel = sample_block(in.uv, u32(in.light.z));
    } else {
        texel = textureSampleLevel(sprites, sprite_sampler, in.uv, i32(in.light.z), 0.);
    }
    let coverage = texel.a * in.color.a;
    if coverage < 0.004 { discard; }
    // v1.0 R15b: particle.vsh's `sample_lightmap` at the particle's light;
    // full-bright particles read `FULL_BRIGHT`'s texel (block and sky 15).
    var light = in.light.xy * 15.;
    let bright = (in.light.w % 4.) > 1.5;
    if bright { light = vec2<f32>(15.); }
    var lit = from_srgb(sample_lightmap(light.y, light.x));
    // Particle Detail: the sun's shadow and the colour of block light, as
    // actors take them. Full-bright particles take no more light.
    let detail = g.switches.y > 0.5 && g.shadows.w != PASS_PORTRAIT;
    if detail && !bright {
        lit *= sunlight(in.rel, vec3<f32>(0.0), in.light.x, in.light.y);
        if g.detail.w > 0.5 { lit *= actor_hue(in.rel, vec3<f32>(0.0), in.light.x, in.light.y); }
    }
    var base = texel.rgb * pow(in.color.rgb, vec3<f32>(2.2)) * lit;
    if g.switches.x > 0.5 && !bright {
        base += texel.rgb * pow(in.color.rgb, vec3<f32>(2.2)) * dynamic_light(in.rel, vec3<f32>(0.0), in.light.x, in.light.y);
    }
    if detail { base *= 1. + glow_of(in); }
    if is_rain(in) && g.stages.w > 0.0 {
        // Detailed Sky's rain takes the sky's colour (weather.wgsl), so its
        // splashes do too. The sprite only shades them, darker than a streak
        // because it is opaque and a streak is mostly air.
        let lamp = from_srgb(sample_lightmap(light.y, 0.0));
        let drop = rain_color(normalize(in.rel), in.light.x, lamp, lit);
        let shade = 0.45 + 0.65 * dot(texel.rgb, vec3<f32>(0.2126, 0.7152, 0.0722));
        base = mix(base, drop * shade, g.stages.w);
    }
    return vec4<f32>(object_fog(base, in.dist, in.rel), coverage);
}

@fragment fn fs_main(in: Output) -> @location(0) vec4<f32> {
    let texel = particle(in);
    if texel.a < 0.1 { discard; }
    return vec4<f32>(texel.rgb, material_alpha(0.0, 1.0, 0.0));
}

@fragment fn fs_soft(in: Output) -> @location(0) vec4<f32> {
    var c = particle(in);
    // Particle Detail: a soft particle fades where it meets the opaque
    // world behind it (the translucent pass reads its depth copy), so smoke
    // and flashes show no straight edge against the ground.
    if g.switches.y > 0.5 && has_scene() {
        let depth = depth_at(vec2<i32>(in.clip.xy));
        if depth > 0.0 {
            let behind = length(position_at(in.clip.xy / g.screen.zw, depth));
            c.a *= clamp((behind - length(in.rel)) / max(in.fade, 0.0001), 0., 1.);
        }
    }
    return c;
}
