// Lens flare (round 2, T5): post/lens.rs's pass, and the flare and vignette
// the resolve adds.
//
// fs_sun (1 x 1) looks at 16 points over the disc of the sun, or of the moon
// at night. A point counts where the opaque world leaves the sky and the
// image there is as bright as the disc, so a wall, a cloud, rain or a hand in
// front hides it, and a point off the view counts as hidden. The share seen
// eases over a tenth of a second, so leaves moving across the disc don't
// flicker. The resolve then adds `lens_flare`: a glow and starburst round
// the disc, a faint ring, and ghosts on the line from the disc through the
// middle of the view. Everything follows the disc smoothly, so nothing in it
// can shimmer.

struct Source {
    dir: vec3<f32>,
    // 0 below the horizon, up to 1 for the sun and 0.2 for the moon.
    strength: f32,
    color: vec3<f32>,
    moon: bool,
};

// The sun by day, the moon by night.
fn flare_source() -> Source {
    let sun = normalize(g.sun.xyz);
    if sun.y > -0.03 {
        let up = smoothstep(-0.02, 0.08, sun.y);
        let high = smoothstep(0.0, 0.4, sun.y);
        return Source(sun, up, mix(vec3<f32>(1.0, 0.62, 0.34), vec3<f32>(1.0, 0.94, 0.84), high), false);
    }
    return Source(-sun, 0.2 * smoothstep(0.03, 0.12, -sun.y), vec3<f32>(0.62, 0.74, 1.0), true);
}

// The disc's frame, as sky_common.wgsl draws it.
fn disc_frame(dir: vec3<f32>) -> mat2x3<f32> {
    let right = normalize(cross(dir, vec3<f32>(0.0, 0.0, 1.0)));
    return mat2x3<f32>(right, cross(right, dir));
}

@fragment
fn fs_sun(in: Full) -> @location(0) vec4<f32> {
    let s = flare_source();
    let frame = disc_frame(s.dir);
    // A little inside the disc's edge (0.06 for the sun, 0.045 for the moon).
    let half = select(0.048, 0.036, s.moon);
    // As bright as the disc in Detailed Sky, the plain sky's disc, or the moon.
    let disc = select(select(1.0, 2.4, g.stages.w > 0.5), 0.3, s.moon);
    let size = vec2<f32>(textureDimensions(image));
    let depths = vec2<f32>(textureDimensions(scene_depth));
    var seen = 0.0;
    for (var j = 0; j < 4; j++) {
        for (var i = 0; i < 4; i++) {
            let o = (vec2<f32>(f32(i), f32(j)) - 1.5) / 1.5 * half;
            let at = screen_of(s.dir + frame * o);
            if at.z <= 0.0 || any(at.xy < vec2<f32>(0.0)) || any(at.xy >= vec2<f32>(1.0)) {
                continue;
            }
            if depth_at(vec2<i32>(at.xy * depths)) > 0.0 {
                continue;
            }
            let lit = luma(textureLoad(image, vec2<i32>(at.xy * size), 0).rgb);
            seen += smoothstep(0.6 * disc, 0.9 * disc, lit);
        }
    }
    let last = textureLoad(second, vec2<i32>(0, 0), 0);
    return state(mix(last.x, seen / 16.0, ease(seconds_since(last.yzw), 0.1)));
}

// One ghost: a soft disc with a brighter rim, `place` of the way from the
// middle of the view to the light (negative across it), `radius` of the
// view's height.
fn ghost(p: vec2<f32>, light: vec2<f32>, place: f32, radius: f32, tint: vec3<f32>) -> vec3<f32> {
    let d = length(p - light * place) / radius;
    let disc = 1.0 - smoothstep(0.55, 1.0, d);
    let rim = exp(-((d - 0.9) * (d - 0.9)) * 90.0);
    return tint * (0.5 * disc + rim);
}

// The flare at `uv` of the view, for a light seen `share` of the way.
fn lens_flare(uv: vec2<f32>, share: f32) -> vec3<f32> {
    let s = flare_source();
    let strength = share * s.strength * g.extra[EXTRA_CAMERA].z;
    if strength <= 0.0005 {
        return vec3<f32>(0.0);
    }
    let at = screen_of(s.dir);
    // Behind the camera the projection folds back over the view, so a turn
    // away ends the flare there while the share seen still eases out.
    if at.z <= 0.0 {
        return vec3<f32>(0.0);
    }
    let scale = vec2<f32>(aspect(), 1.0);
    let light = (at.xy - 0.5) * scale;
    let p = (uv - 0.5) * scale;
    var flare = vec3<f32>(0.0);
    flare += ghost(p, light, 0.62, 0.030, vec3<f32>(0.050, 0.060, 0.030));
    flare += ghost(p, light, 0.28, 0.018, vec3<f32>(0.065, 0.045, 0.025));
    flare += ghost(p, light, -0.24, 0.045, vec3<f32>(0.025, 0.050, 0.060));
    flare += ghost(p, light, -0.55, 0.075, vec3<f32>(0.040, 0.030, 0.055));
    flare += ghost(p, light, -0.92, 0.035, vec3<f32>(0.075, 0.055, 0.025));
    flare += ghost(p, light, -1.35, 0.110, vec3<f32>(0.020, 0.035, 0.040));
    let to = p - light;
    let d = length(to);
    // Glow, and a faint ring a third of the view out.
    flare += vec3<f32>(0.30 * exp(-d * 16.0) + 0.05 * exp(-d * 3.5));
    let ring = (d - 0.34) / 0.03;
    flare += vec3<f32>(0.012, 0.016, 0.022) * exp(-ring * ring);
    // A six-point starburst and six fainter rays between, fading out.
    let a = atan2(to.y, to.x);
    let rays = pow(abs(cos(3.0 * a)), 80.0) + 0.4 * pow(abs(sin(3.0 * a)), 160.0);
    flare += vec3<f32>(0.22 * rays * exp(-d * 7.0) * smoothstep(0.004, 0.03, d));
    return flare * s.color * strength;
}

// The lens's very slight darkening toward the corners, with lens flare.
fn vignette(uv: vec2<f32>) -> f32 {
    let d = (uv - 0.5) * vec2<f32>(aspect(), 1.0);
    let corner = 0.25 * (aspect() * aspect() + 1.0);
    let r = dot(d, d) / corner;
    return 1.0 - 0.08 * r * sqrt(r);
}
