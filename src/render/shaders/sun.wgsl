
// Directional light is a visual adjustment to the sky component only.
// All lighting and emission values remain in the ordinary lightmap.
@group(0) @binding(2) var sun_depth: texture_depth_2d;
@group(0) @binding(3) var sun_compare: sampler_comparison;
@group(0) @binding(6) var actor_depth: texture_depth_2d;

fn sun_fade(rel: vec3<f32>) -> f32 {
    return g.shadows.x * (1.0 - smoothstep(g.shadow_extent.y, g.shadow_extent.z, length(rel)));
}

fn sunlight(rel: vec3<f32>, normal: vec3<f32>, sky: f32, block: f32) -> vec3<f32> {
    let one = vec3<f32>(1.0);
    if g.shadows.x <= 0.0 { return one; }
    let weight = sun_fade(rel) * smoothstep(0.48, 0.95, sky) * (1.0 - smoothstep(0.35, 1.0, block));
    if weight <= 0.001 { return one; }
    let cosine = dot(normal, g.sun.xyz);
    let facing = select(-normal, normal, cosine >= 0.0);
    // Bias in texels, so changing resolution also tightens contact.
    let bias = (facing * 1.28 + g.sun.xyz * 0.35) * g.shadow_extent.x;
    let projected = (g.sun_matrix * vec4<f32>(rel + bias, 1.0)).xyz;
    let uv = projected.xy * vec2<f32>(0.5, -0.5) + vec2<f32>(0.5);
    let t = 0.63 * g.shadows.y;
    let z = projected.z - 0.00004;
    var lit = 0.25 * (
        textureSampleCompareLevel(sun_depth, sun_compare, uv + vec2<f32>(-t, -t), z) +
        textureSampleCompareLevel(sun_depth, sun_compare, uv + vec2<f32>(-t,  t), z) +
        textureSampleCompareLevel(sun_depth, sun_compare, uv + vec2<f32>( t, -t), z) +
        textureSampleCompareLevel(sun_depth, sun_compare, uv + vec2<f32>( t,  t), z));
    if g.shadows.z > 0.5 {
        // Filter the current poses separately. Static terrain stays in
        // its own map, so moving an actor requires no depth copy.
        let actors = 0.5 * (
            textureSampleCompareLevel(actor_depth, sun_compare, uv + vec2<f32>(-0.55*t, t), z) +
            textureSampleCompareLevel(actor_depth, sun_compare, uv + vec2<f32>( 0.55*t,-t), z));
        lit = min(lit, actors);
    }
    // The lightmap and sun_tint already provide directional lighting.
    // Only occlusion fades with range. A fully lit pixel has gain 1
    // everywhere, including at the edge of the shadow map.
    let incidence = smoothstep(0.0, 0.42, cosine);
    let shade = mix(vec3<f32>(0.69, 0.76, 0.88), vec3<f32>(0.40, 0.51, 0.67), incidence);
    return mix(one, shade, (1.0 - lit) * weight);
}
