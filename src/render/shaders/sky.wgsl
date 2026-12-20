// Procedural sky: Java 26.3's sky colour overhead fogged toward the fog
// colour (`sky.fsh`), with VoxelCraft's own sun, moon, stars and glow.
// Clouds are their own pass (clouds.wgsl).

// ---------------------------------------------------------------- sky

struct SkyOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) ndc: vec2<f32>,
};

@vertex
fn vs_sky(@builtin(vertex_index) i: u32) -> SkyOut {
    // Full-screen triangle at the far plane (depth 0 with reverse-Z), so the
    // depth test limits it to pixels no geometry covered.
    let uv = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    let ndc = uv * 2.0 - 1.0;
    var out: SkyOut;
    out.clip = vec4<f32>(ndc, 0.0, 1.0);
    out.ndc = ndc;
    return out;
}

@fragment
fn fs_sky(in: SkyOut) -> @location(0) vec4<f32> {
    let far = g.inv_view_proj * vec4<f32>(in.ndc, 0.0001, 1.0);
    if g.stages.w > 0.0 {
        // Half a display step of fixed noise, so the long gradients of dusk
        // and night show no bands.
        let color = sky_background(normalize(far.xyz / far.w));
        let grain = fract(52.982918 * fract(dot(floor(in.clip.xy), vec2<f32>(0.06711056, 0.00583715)))) - 0.5;
        return vec4<f32>(max(color + sqrt(color) * (grain * 2.0 / 255.0), vec3<f32>(0.0)), 1.0);
    }
    return vec4<f32>(sky_background(normalize(far.xyz / far.w)), 1.0);
}
