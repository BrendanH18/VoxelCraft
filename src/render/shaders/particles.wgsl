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
    // 1 for the splash of a raindrop.
    @location(5) @interpolate(flat) rain: f32,
};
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
    let pos = center + axes.right.xyz * turned.x + axes.up.xyz * turned.y;
    var out: Output;
    out.clip = g.view_proj * vec4<f32>(pos, 1.);
    out.uv = mix(uv.xy, uv.zw, c);
    out.color = color; out.light = light; out.dist = fog_distances(center);
    out.rel = pos;
    out.rain = roll.y;
    return out;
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
    if (in.light.w % 4.) > 1.5 { light = vec2<f32>(15.); }
    let lit = from_srgb(sample_lightmap(light.y, light.x));
    var base = texel.rgb * pow(in.color.rgb, vec3<f32>(2.2)) * lit;
    // Full-bright particles take no more light.
    if g.switches.x > 0.5 && (in.light.w % 4.) < 1.5 {
        base += texel.rgb * pow(in.color.rgb, vec3<f32>(2.2)) * dynamic_light(in.rel, vec3<f32>(0.0));
    }
    if in.rain > 0.5 && g.stages.w > 0.0 {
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
    return particle(in);
}
