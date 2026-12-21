// Sun and moon light in the air. See post/shafts.rs for the passes.
// `image` holds light in x and the distance it was gathered over in y, at
// half size.

// A 4 x 4 order without repeats. The two blur passes average over exactly
// one period of it, so none of it is left in the picture.
fn order(p: vec2<i32>) -> f32 {
    let x = u32(p.x) & 3u;
    let y = u32(p.y) & 3u;
    let d = x ^ y;
    return (f32(((d & 1u) << 3u) | ((y & 1u) << 2u) | (d & 2u) | (y >> 1u)) + 0.5) / 16.0;
}

// The finest map with room for the point and the second tap round it.
// `aside` is in blocks across the light.
fn air(rel: vec3<f32>, distance: f32, aside: vec2<f32>) -> vec2<f32> {
    var at: vec3<f32>;
    var scale = 1.0;
    let last = sun_last();
    if distance < 34.0 || last == 0u {
        at = sun_near(rel);
    } else {
        let map = select(last, 1u, distance < 0.95 * g.cascades[3].y);
        at = sun_far(rel, map);
        scale = g.cascades[0][map - 1u];
    }
    let blocks = g.cascades[0].zw / g.shadow_extent.x * scale;
    return vec2<f32>(sun_tap(at.xy, at.z), sun_tap(at.xy + aside * blocks, at.z));
}

// Henyey and Greenstein's forward scattering, about 1 side on.
fn forward(c: f32) -> f32 {
    return min(1.62 / pow(1.45 - 1.344 * c, 1.5), 12.0);
}

// Ripples bend sunlight into moving columns under water. Periods divide
// 128 blocks and the clock's hour.
fn ripples(rel: vec3<f32>, caster: vec3<f32>) -> f32 {
    let y = rel.y + g.cascades[3].x;
    let p = rel.xz + g.environment.zw - caster.xz / max(caster.y, 0.2) * y;
    let t = g.sun.w * 0.6283185;
    let a = sin(dot(p, vec2<f32>(0.8835729, 0.3436117)) + t) + sin(dot(p, vec2<f32>(-0.4417865, 1.0799225)) - t);
    let b = sin(dot(p, vec2<f32>(1.4726216, -0.8835729)) + 2.0 * t);
    return pow(clamp(0.5 + 0.25 * a + 0.15 * b, 0.0, 1.0), 3.0) * 2.2;
}

@fragment
fn fs_march(in: Full) -> @location(0) vec4<f32> {
    let cell = vec2<i32>(in.position.xy);
    let pixel = min(cell * 2, vec2<i32>(g.screen.zw) - 1);
    let eye = eye_at();
    let ray = position_at((vec2<f32>(pixel) + 0.5) / g.screen.zw, depth_at(pixel)) - eye;
    let distance = min(length(ray), 1000.0);
    let dir = normalize(ray);
    let caster = sun_caster();
    let water = g.cascades[3].w > 0.5;
    let high = g.stages.z > 1.5;
    let steps = select(12, 24, high);
    let reach = min(distance, select(0.95 * g.shadow_extent.w, 48.0, water));

    let phase = forward(dot(dir, caster));
    // Light beside shade shows best: dust in a beam, mist under branches.
    // Open air only gathers a little glow round the sun, less at noon, and
    // more in rain's haze and low ground. Volumetric fog (mist.wgsl) has
    // the rain's, when it is on.
    let low = 1.0 - smoothstep(0.15, 0.75, caster.y);
    let beam = 0.013 * (0.5 + 0.4 * min(phase, 5.0)) * (0.9 + 0.4 * low);
    let rain = select(g.params.w, 0.0, g.levels.z > 0.0);
    let haze = 0.00013 * phase * (0.2 + low) * (1.0 + 3.0 * rain);

    let jitter = order(cell);
    var light = 0.0;
    var start = 0.0;
    for (var i = 0; i < steps; i += 1) {
        // Short steps near the eye.
        let x = (f32(i) + 1.0) / f32(steps);
        let end = reach * x * sqrt(x);
        let at = mix(start, end, jitter);
        let angle = 6.2831853 * fract(jitter * 7.0 + f32(i) * 0.618034);
        let aside = vec2<f32>(cos(angle), sin(angle)) * (0.8 + 2.2 * fract(jitter * 3.0 + f32(i) * 0.7548777));
        let p = eye + dir * at;
        let lit = air(p, at, aside);
        var gain = 0.0;
        if water {
            gain = 0.014 * (0.5 + 0.5 * phase) * ripples(p, caster) * exp(-at / 18.0);
        } else {
            let height = exp(-max(p.y + g.cascades[3].x - 64.0, 0.0) / 48.0);
            gain = beam * (1.0 - lit.y) * exp(-at / 32.0) + haze * height;
        }
        light += lit.x * gain * (end - start);
        start = end;
    }
    // Many weak beams behind each other must not hide what is past them.
    return vec4<f32>(0.3 * (1.0 - exp(-light / 0.3)) * g.shadows.x, distance, 0.0, 1.0);
}

// Half of a 5 x 5 tent-ended box: weights 1/2, 1, 1, 1, 1/2 cover a period
// of the order. Light doesn't cross from one surface to another behind it.
fn blur(cell: vec2<i32>, axis: vec2<i32>) -> vec4<f32> {
    let edge = vec2<i32>(textureDimensions(image)) - 1;
    let here = textureLoad(image, cell, 0).xy;
    var sum = here.x;
    var weight = 1.0;
    for (var i = -2; i <= 2; i += 1) {
        if i == 0 { continue; }
        let s = textureLoad(image, clamp(cell + axis * i, vec2<i32>(0), edge), 0).xy;
        let w = select(1.0, 0.5, abs(i) == 2) * step(abs(s.y - here.y), 0.12 * here.y + 0.5);
        sum += s.x * w;
        weight += w;
    }
    return vec4<f32>(sum / weight, here.y, 0.0, 1.0);
}

@fragment
fn fs_across(in: Full) -> @location(0) vec4<f32> {
    return blur(vec2<i32>(in.position.xy), vec2<i32>(1, 0));
}

@fragment
fn fs_down(in: Full) -> @location(0) vec4<f32> {
    return blur(vec2<i32>(in.position.xy), vec2<i32>(0, 1));
}

// The four nearest half-size pixels, those at this pixel's distance first.
@fragment
fn fs_add(in: Full) -> @location(0) vec4<f32> {
    let pixel = vec2<i32>(in.position.xy);
    let distance = min(length(position_at(in.position.xy / g.screen.zw, depth_at(pixel)) - eye_at()), 1000.0);
    let edge = vec2<i32>(textureDimensions(image)) - 1;
    // Each half-size pixel looked along the first of its four.
    let place = (in.position.xy - 0.5) * 0.5;
    let corner = vec2<i32>(floor(place));
    let f = fract(place);
    var sum = 0.0;
    var weight = 0.0;
    for (var i = 0; i < 4; i += 1) {
        let o = vec2<i32>(i & 1, i >> 1u);
        let s = textureLoad(image, clamp(corner + o, vec2<i32>(0), edge), 0).xy;
        let b = mix(1.0 - f, f, vec2<f32>(o));
        let w = (b.x * b.y + 0.001) / (0.02 + abs(s.y - distance) / (0.05 * distance + 0.1));
        sum += s.x * w;
        weight += w;
    }
    // A toe keeps a real beam and drops the thin veil that dappled light
    // under leaves would lay over everything.
    var light = sum / weight;
    light *= light / (light + 0.06);

    let up = sun_caster().y;
    var color = mix(vec3<f32>(1.0, 0.50, 0.20), vec3<f32>(1.0, 0.76, 0.46), smoothstep(0.08, 0.7, up));
    if g.sun.y < 0.0 { color = vec3<f32>(0.05, 0.075, 0.13); }
    if g.cascades[3].w > 0.5 {
        // Water takes the red first. Its fog has the biome's own blue.
        color = dot(color, vec3<f32>(0.3333)) * (vec3<f32>(0.03, 0.22, 0.25) + g.fog_color.rgb);
    }
    return vec4<f32>(color * light, 0.0);
}
