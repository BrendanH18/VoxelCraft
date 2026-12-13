
// Fixed item IDs, independent of the adapter's array limit. Binding 11
// aliases the first page when there is no overflow. Use explicit
// derivatives where the caller branches between material families.
@group(1) @binding(11) var item_overflow: texture_2d_array<f32>;

fn icon_grad(uv: vec2<f32>, layer: u32, dx: vec2<f32>, dy: vec2<f32>) -> vec4<f32> {
    if BLOCK_PAGING && layer >= PAGE_LAYERS {
        return textureSampleGrad(item_overflow, blocks_sampler, uv, layer - PAGE_LAYERS, dx, dy);
    }
    return textureSampleGrad(items, blocks_sampler, uv, layer, dx, dy);
}

fn icon_level(uv: vec2<f32>, layer: u32) -> vec4<f32> {
    if BLOCK_PAGING && layer >= PAGE_LAYERS {
        return textureSampleLevel(item_overflow, blocks_sampler, uv, layer - PAGE_LAYERS, 0.0);
    }
    return textureSampleLevel(items, blocks_sampler, uv, layer, 0.0);
}
