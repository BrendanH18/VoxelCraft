// Rays of light under water (round 2, T3), at half size, with the sun's
// maps (sun.wgsl). See post/haze.rs. x is the light, y the distance it was
// gathered over, as the full-size pass in haze.wgsl reads them.

// Where the surface's waves gather the light: bright lanes that drift, a
// block or two wide. Whole cycles in 128 blocks and turns an hour.
fn lanes(p: vec2<f32>) -> f32 {
    let a = drift(p, vec2<f32>(37.0, 14.0), 380.0, 0.0);
    let b = drift(p, vec2<f32>(-16.0, 41.0), -470.0, 1.1 * a);
    let c = drift(p, vec2<f32>(23.0, -31.0), 300.0, 0.0);
    let v = 0.5 + 0.3 * a + 0.3 * b + 0.2 * c;
    return pow(clamp(v, 0.0, 1.0), 4.0) * 3.0;
}

// Light scattered toward the eye, mostly forward.
fn toward(c: f32) -> f32 {
    return min(0.75 / pow(1.36 - 1.2 * c, 1.5), 8.0);
}

@fragment
fn fs_rays(in: Full) -> @location(0) vec4<f32> {
    let cell = vec2<i32>(in.position.xy);
    let pixel = min(cell * 2, vec2<i32>(g.screen.zw) - 1);
    let s = sight(pixel);
    let surface = haze_surface();
    let eye = eye_at();
    var reach = min(s.distance, 40.0);
    if s.dir.y > 1e-3 { reach = min(reach, (surface - eye.y) / s.dir.y); }
    let caster = sun_caster();
    // The sun's light bent down through a level surface.
    let bent = refract(-caster, vec3<f32>(0.0, 1.0, 0.0), 1.0 / 1.333);
    let up = -bent / max(-bent.y, 0.2);
    let strength = g.shadows.x * smoothstep(0.02, 0.2, caster.y) * (1.0 - g.params.w)
        * smoothstep(0.5, 0.95, g.extra[EXTRA_WATER].w);
    if strength <= 0.0 || reach <= 0.0 {
        return vec4<f32>(0.0, s.distance, 0.0, 1.0);
    }
    let absorb = dot(haze_absorb(), vec3<f32>(0.2126, 0.7152, 0.0722));
    let phase = toward(dot(s.dir, -bent));
    let steps = select(12, 20, g.detail.z > 1.5);
    // A 2 x 2 stagger, which the full-size pass averages away.
    let jitter = (f32((u32(cell.x) & 1u) * 2u + (u32(cell.y) & 1u)) + 0.5) / 4.0;
    var light = 0.0;
    var start = 0.0;
    for (var i = 0; i < steps; i++) {
        let x = (f32(i) + 1.0) / f32(steps);
        let end = reach * x * sqrt(x);
        let at = mix(start, end, jitter);
        let p = eye + s.dir * at;
        // Up to the surface along the light, where its waves are.
        let depth = max(surface - p.y, 0.0);
        let top = p + up * depth;
        let w = haze_world(vec3<f32>(top.x, 0.0, top.z));
        let near = sun_near(p);
        let lit = sun_tap(near.xy, near.z - 0.0002);
        let gain = lanes(w.xz) * exp(-absorb * (at + depth)) * smoothstep(0.0, 1.0, depth);
        light += lit * gain * (end - start);
        start = end;
    }
    // Faint where the lanes average out, so the shafts stand out of the
    // water rather than veil it.
    light *= 0.004 * phase * strength;
    light = light * light / (light + 0.03);
    return vec4<f32>(0.3 * (1.0 - exp(-light / 0.3)), s.distance, 0.0, 1.0);
}
