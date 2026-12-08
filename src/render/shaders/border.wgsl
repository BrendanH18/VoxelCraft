// v1.7 Track 5 (DEF-03): the world border's wall (`WorldBorderRenderer`):
// VoxelCraft's force field texture repeated every two blocks, scrolling,
// tinted by the border's status and faded by the camera's distance, added
// onto what is behind it.

struct Globals {
    view_proj: mat4x4<f32>,
};
@group(0) @binding(0) var<uniform> g: Globals;

@group(1) @binding(0) var blocks: texture_2d_array<f32>;
@group(1) @binding(1) var block_sampler: sampler;
// Extra pages on adapters that cap texture arrays (see `block_shader`).
@group(1) @binding(3) var blocks_1: texture_2d_array<f32>;
@group(1) @binding(4) var blocks_2: texture_2d_array<f32>;
@group(1) @binding(5) var blocks_3: texture_2d_array<f32>;
@group(1) @binding(6) var blocks_4: texture_2d_array<f32>;
@group(1) @binding(7) var blocks_5: texture_2d_array<f32>;
@group(1) @binding(8) var blocks_6: texture_2d_array<f32>;
@group(1) @binding(9) var blocks_7: texture_2d_array<f32>;
const BLOCK_PAGING: bool = false;
const PAGE_SHIFT: u32 = 8u;
fn sample_block(uv: vec2<f32>, layer: u32, dx: vec2<f32>, dy: vec2<f32>) -> vec4<f32> {
    if !BLOCK_PAGING { return textureSampleGrad(blocks, block_sampler, uv, layer, dx, dy); }
    let local = layer & ((1u << PAGE_SHIFT) - 1u);
    switch layer >> PAGE_SHIFT {
        case 1u: { return textureSampleGrad(blocks_1, block_sampler, uv, local, dx, dy); }
        case 2u: { return textureSampleGrad(blocks_2, block_sampler, uv, local, dx, dy); }
        case 3u: { return textureSampleGrad(blocks_3, block_sampler, uv, local, dx, dy); }
        case 4u: { return textureSampleGrad(blocks_4, block_sampler, uv, local, dx, dy); }
        case 5u: { return textureSampleGrad(blocks_5, block_sampler, uv, local, dx, dy); }
        case 6u: { return textureSampleGrad(blocks_6, block_sampler, uv, local, dx, dy); }
        case 7u: { return textureSampleGrad(blocks_7, block_sampler, uv, local, dx, dy); }
        default: { return textureSampleGrad(blocks, block_sampler, uv, local, dx, dy); }
    }
}

struct Output {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(2) @interpolate(flat) layer: u32,
};

@vertex fn vs_main(
    @location(0) pos: vec3<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) color: vec4<f32>,
    @location(3) layer: u32,
) -> Output {
    var out: Output;
    out.clip = g.view_proj * vec4<f32>(pos, 1.0);
    out.uv = uv;
    out.color = color;
    out.layer = layer;
    return out;
}

@fragment fn fs_main(in: Output) -> @location(0) vec4<f32> {
    // The tile repeats; derivatives of the unwrapped coordinates keep the
    // sample's level steady across the seams.
    let texel = sample_block(fract(in.uv), in.layer, dpdx(in.uv), dpdy(in.uv));
    let a = texel.a * in.color.a;
    if a <= 0.0 { discard; }
    return vec4<f32>(texel.rgb * in.color.rgb, a);
}
