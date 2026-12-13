
// A premultiplied, overscanned terrain reflection. Empty pixels let the
// analytic sky and its sun glint through. Only actual banks cover them.
@group(0) @binding(4) var mirror_image: texture_2d<f32>;
@group(0) @binding(5) var mirror_read: sampler;

fn bank(in: VsOut, texel: vec4<f32>) -> vec4<f32> {
    if in.rel.y < g.water.x - 0.006 { discard; }
    let mirrored = vec3<f32>(in.rel.x, 2.0 * g.water.x - in.rel.y, in.rel.z);
    let haze = fog_value(fog_distances(mirrored));
    let cover = 1.0 - smoothstep(72.0, 96.0, length(in.rel));
    let rgb = apply_tint(texel.rgb, in.tint) * lighting(in);
    return vec4<f32>(mix(rgb, g.fog_color.rgb, haze) * cover, cover);
}

@fragment
fn fs_mirror_solid(in: VsOut) -> @location(0) vec4<f32> {
    return bank(in, sample_opaque(in));
}

@fragment
fn fs_mirror_cutout(in: VsOut, @builtin(front_facing) front: bool) -> @location(0) vec4<f32> {
    let cross_back = !front && ((in.variant.w >> 4) & 7) >= 6;
    let uv = select(in.uv, vec2<f32>(1.0 - in.uv.x, in.uv.y), cross_back);
    let texel = sample_block(uv, in.layer);
    if texel.a < 0.5 || in.layer == 89u || in.layer == 1300u { discard; }
    return bank(in, texel);
}

fn reflected_bank(rel: vec3<f32>, reflected: vec3<f32>) -> vec4<f32> {
    if g.water.y <= 0.0 || abs(rel.y - g.water.x) > 0.005 { return vec4<f32>(0.0); }
    let base = g.view_proj * vec4<f32>(rel, 1.0);
    let ray = g.view_proj * vec4<f32>(reflected.x, -reflected.y, reflected.z, 0.0);
    if min(base.w, ray.w) < 0.0001 { return vec4<f32>(0.0); }
    let ndc = mix(base.xy / base.w, ray.xy / ray.w, 0.70) * g.water.z;
    let edge = 1.0 - smoothstep(0.925, 0.998, max(abs(ndc.x), abs(ndc.y)));
    let uv = ndc * vec2<f32>(0.5, -0.5) + 0.5;
    var bank_texel = textureSampleLevel(mirror_image, mirror_read, uv, 0.0);
    // A ripple can displace a bank below the clip plane. Fill that
    // disocclusion from the undistorted ray, retaining open sky offshore.
    if bank_texel.a < 1.0 {
        let anchor_uv = (base.xy / base.w) * g.water.z * vec2<f32>(0.5, -0.5) + 0.5;
        let anchor = textureSampleLevel(mirror_image, mirror_read, anchor_uv, 0.0);
        bank_texel += anchor * (1.0 - bank_texel.a);
    }
    return bank_texel * (g.water.y * edge);
}

// Spatial and temporal periods divide the camera and clock wraps. The
// same world texel receives the same normal on either side of a chunk.
fn water_normal(rel: vec3<f32>) -> vec3<f32> {
    let p = (floor((rel.xz + g.environment.zw) * 16.0) + 0.5) / 16.0;
    let t = g.sun.w;
    let a = dot(p, vec2<f32>(0.7853982, 0.3926991)) + t * 1.0471976;
    let b = dot(p, vec2<f32>(-0.3926991, 0.7853982)) + t * 0.6283185;
    let c = dot(p, vec2<f32>(0.19634954, 0.19634954)) - t * 0.4188790;
    let broad = 0.12 * cos(a) * vec2<f32>(0.7853982, 0.3926991)
        + 0.07 * cos(b) * vec2<f32>(-0.3926991, 0.7853982)
        + 0.10 * cos(c) * vec2<f32>(0.19634954, 0.19634954);
    let small = vec2<f32>(sin(dot(p, vec2<f32>(4.712389, 3.141593)) + 2.0943951 * t),
                          cos(dot(p, vec2<f32>(1.570796, -5.497787)) - 1.3962634 * t));
    let slope = 0.34 * broad + (0.009 + 0.018 * g.params.w) * small;
    return normalize(vec3<f32>(-slope.x, 1.0, -slope.y));
}
