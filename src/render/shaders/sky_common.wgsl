// Sky, terrain and Enhanced aerial haze share a directional background.
// Ordinary object fog keeps its reference colour. The view assembly
// supplies globals.wgsl and the conversions in color.wgsl.

fn hash2(p: vec2<f32>) -> f32 {
    let q = fract(p * vec2<f32>(123.34, 456.21));
    let r = q + dot(q, q + 45.32);
    return fract(r.x * r.y);
}

fn hash3(p: vec3<f32>) -> f32 {
    return hash2(p.xy + hash2(p.yz + p.x * 17.0) * 91.7);
}

// Mixes two linear colours as their sRGB values, as Java blends them.
fn srgb_mix(a: vec3<f32>, b: vec3<f32>, t: f32) -> vec3<f32> {
    return from_srgb(mix(to_srgb(a), to_srgb(b), t));
}

// The sky in direction `dir` (a unit vector in world axes).
fn sky_background(dir: vec3<f32>) -> vec3<f32> {
    if g.environment.x > 0.5 {
        if g.environment.x > 1.5 {
            // A static, mottled sky in the End's fog colour (Java's
            // #181318), as dark as Java's end sky texture under its #282828
            // tint; no sun, moon, stars or clouds.
            let cell = floor(dir * 180.0);
            let grain = hash3(cell);
            var color = g.fog_color.rgb * (0.7 + grain * 0.6);
            // v1.0 R15b: an End flash (`SkyRenderer.renderEndFlash`): its
            // sprite 100 blocks off toward the flash, 120 across, added in
            // at its intensity. Original art: a soft violet glow.
            let c = dot(dir, g.end_flash.xyz);
            if g.end_flash.w > 0.0 && c > 0.0 {
                let r = sqrt(max(1.0 - c * c, 0.0)) / c / 0.6;
                let glow = clamp(1.0 - r, 0.0, 1.0);
                color += vec3<f32>(0.62, 0.42, 0.78) * glow * glow * g.end_flash.w;
            }
            return color;
        }
        return g.fog_color.rgb;
    }
    let sun = normalize(g.sun.xyz);
    let daylight = g.params.z;

    // Java's sky is a plane 16 blocks overhead in the sky colour, fogged by
    // its distance up to the sky fog end (`sky.fsh`): spherical distance
    // linearly, horizontal distance as a step. Below the horizon there is
    // only the clear colour, the fog. Blended in sRGB, as Java does.
    var fogged = 1.0;
    if dir.y > 0.0 {
        let end = max(g.fog_ends.x, 1.0);
        let spherical = 16.0 / dir.y;
        let horizontal = spherical * sqrt(max(1.0 - dir.y * dir.y, 0.0));
        fogged = select(clamp(spherical / end, 0.0, 1.0), 1.0, horizontal >= end);
    }
    var color = srgb_mix(g.zenith_color.rgb, g.fog_color.rgb, fogged);

    // Java's sunrise/sunset glow (`visual/sunrise_sunset_color`) around the
    // sun's side of the horizon.
    let toward_sun = max(dot(normalize(vec3<f32>(dir.x, 0.0, dir.z) + vec3<f32>(0.0, 1e-4, 0.0)), normalize(vec3<f32>(sun.x, 0.0, sun.z))), 0.0);
    let horizon = 1.0 - smoothstep(0.0, 0.45, abs(dir.y));
    color = srgb_mix(color, g.sunrise.rgb, g.sunrise.w * pow(toward_sun, 3.0) * horizon);

    // Stars rotate with the sun and fade in at night.
    let rain = g.params.w;
    let night = (1.0 - smoothstep(0.15, 0.5, daylight)) * (1.0 - rain);
    if night > 0.0 && dir.y > -0.1 {
        // Rotate into a frame that turns with the sun (around Z).
        // Keep the celestial grid rigid, including the tilt of the sun.
        let spin = sun.xy / max(length(sun.xy), 0.0001);
        let c = spin.x;
        let s = spin.y;
        let sd = vec3<f32>(c * dir.x + s * dir.y, -s * dir.x + c * dir.y, dir.z);
        let grid = sd * 172.0;
        let cell = floor(grid);
        let h = hash3(cell);
        if h > 0.9955 {
            // Leave a dark edge in every occupied cell so stars turn
            // with the sky without a hard on/off change at a boundary.
            let twinkle = 0.86 + 0.14 * sin(g.sun.w * 2.1 + h * 1000.0);
            let peak = (h - 0.9955) / 0.0045;
            let extent = clamp(172.0 * g.effects.w, 0.04, 0.26);
            let radius = 0.16 + 0.14 * peak;
            let shape = 1.0 - smoothstep(radius - extent, min(0.5, radius + extent), length(fract(grid) - 0.5));
            let tone = mix(vec3<f32>(0.73, 0.84, 1.0), vec3<f32>(1.0, 0.94, 0.84), hash3(cell + 5.0));
            color += tone * (night * twinkle * (0.14 + 0.86 * peak) * shape);
        }
    }

    // Square sun and moon, like Minecraft (hidden behind rain clouds).
    let clear = color;
    let right = normalize(cross(sun, vec3<f32>(0.0, 0.0, 1.0)));
    let top = cross(right, sun);
    let ds = dot(dir, sun);
    // Analytic, viewport-sized filter. The shared fog path also calls
    // this function inside divergent branches, so derivatives are unsafe.
    let edge = clamp(0.65 * g.effects.w, 0.00008, 0.004);
    if ds > 0.0 {
        let p = vec2<f32>(dot(dir, right), dot(dir, top)) / max(ds, 0.0001);
        let d = max(abs(p.x), abs(p.y));
        let rim = smoothstep(0.045 - edge, 0.045 + edge, d);
        let disk = mix(vec3<f32>(1.0, 0.95, 0.75), vec3<f32>(1.0, 1.0, 0.9), rim) * 1.2;
        color += vec3<f32>(1.0, 0.8, 0.5) * pow(ds, 200.0) * 0.4;
        color = mix(color, disk, 1.0 - smoothstep(0.06 - edge, 0.06 + edge, d));
    } else if ds < -0.99 {
        let p = vec2<f32>(dot(dir, right), dot(dir, top)) / -ds;
        let d = max(abs(p.x), abs(p.y));
        let cell = floor((p + 0.045) / 0.005625);
        let plain = vec3<f32>(0.84, 0.88, 0.96);
        let sea = hash2(floor((cell + 1.0) / 3.0) + 7.0);
        let fine = hash2(cell * 3.0 + 6.0);
        let albedo = mix(0.68, 1.0, smoothstep(0.1, 0.55, sea)) + 0.10 * (fine - 0.5);
        let disk = plain * albedo * select(1.0, 0.82, d > 0.039375);
        color = mix(color, disk, 1.0 - smoothstep(0.045 - edge, 0.045 + edge, d));
    }
    color = mix(color, clear, rain);

    // v1.9 Track 8: Java 26.4's sky occluder (`sky_occluder.fsh`), drawn
    // last in the fog colour: clear above the start angle, opaque below the
    // end angle, `smoothstep` between. Start is above end, where WGSL's
    // smoothstep is undefined, so its curve is written out as GL drivers
    // evaluate it. Equal angles (both 0) mean no occluder.
    let start = g.fog_ends.z;
    let end = g.fog_ends.w;
    if start != end {
        let angle = degrees(asin(clamp(dir.y, -1.0, 1.0)));
        let t = clamp((angle - start) / (end - start), 0.0, 1.0);
        color = srgb_mix(color, g.fog_color.rgb, t * t * (3.0 - 2.0 * t));
    }
    // A high view can see a large unbroken field of fog below the
    // horizon. Let the same skylight colour reach that haze in both
    // the sky pass and the outermost terrain. Preserve the horizon.
    if g.sky_light.w > 0.0 {
        let falloff = smoothstep(0.045, 0.88, -dir.y);
        color = srgb_mix(color, g.zenith_color.rgb, 0.28 * g.sky_light.w * falloff);
    }
    return color;
}
