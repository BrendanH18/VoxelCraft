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
    if g.stages.w >= 1.0 { return detailed_sky(dir); }
    if g.stages.w > 0.0 { return mix(java_sky(dir), detailed_sky(dir), g.stages.w); }
    return java_sky(dir);
}

// In named presets the moon is opposite the sun. An inline dimension
// can move the moon independently, including onto the same side of the sky.
fn moon_coords(dir: vec3<f32>, facing: f32) -> vec2<f32> {
    let right = normalize(cross(-g.moon.xyz, vec3<f32>(0.0, 0.0, 1.0)));
    let top = cross(right, -g.moon.xyz);
    return vec2<f32>(dot(dir, right), dot(dir, top)) / max(facing, 0.0001);
}

fn moon_phase() -> f32 {
    return select(g.extra[EXTRA_SKY].w, g.moon.w, g.stars.w > 0.5);
}

// Classic's sky, and Enhanced's with Detailed Sky off.
fn java_sky(dir: vec3<f32>) -> vec3<f32> {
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
    let toward_sun = max(dot(normalize(vec3<f32>(dir.x, 0.0, dir.z) + vec3<f32>(0.0, 1e-4, 0.0)), normalize(vec3<f32>(sun.x, 1e-6, sun.z))), 0.0);
    let horizon = 1.0 - smoothstep(0.0, 0.45, abs(dir.y));
    color = srgb_mix(color, g.sunrise.rgb, g.sunrise.w * pow(toward_sun, 3.0) * horizon);

    // An inline type supplies star brightness after its weather layer.
    let rain = g.params.w;
    let night = select((1.0 - smoothstep(0.15, 0.5, daylight)) * (1.0 - rain), g.stars.z, g.stars.w > 0.5);
    if night > 0.0 && (dir.y > -0.1 || g.stars.w > 0.5) {
        let spin = g.stars.xy;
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
    }
    let moon_facing = dot(dir, g.moon.xyz);
    if moon_facing > 0.99 {
        let p = moon_coords(dir, moon_facing);
        let d = max(abs(p.x), abs(p.y));
        let cell = floor((p + 0.045) / 0.005625);
        let plain = vec3<f32>(0.84, 0.88, 0.96);
        let sea = hash2(floor((cell + 1.0) / 3.0) + 7.0);
        let fine = hash2(cell * 3.0 + 6.0);
        let albedo = mix(0.68, 1.0, smoothstep(0.1, 0.55, sea)) + 0.10 * (fine - 0.5);
        let phase = select(1.0, moon_lit(cell), g.stars.w > 0.5);
        let disk = plain * albedo * phase * select(1.0, 0.82, d > 0.039375);
        color = mix(color, disk, 1.0 - smoothstep(0.045 - edge, 0.045 + edge, d));
    }
    color = mix(color, clear, rain);

    return occlude_sky(dir, color);
}

fn occlude_sky(dir: vec3<f32>, sky: vec3<f32>) -> vec3<f32> {
    var color = sky;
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
    if g.stars.w > 0.5 { return color; }
    // A high view can see a large unbroken field of fog below the
    // horizon. Let the same skylight colour reach that haze in both
    // the sky pass and the outermost terrain. Preserve the horizon.
    if g.sky_light.w > 0.0 {
        let falloff = smoothstep(0.045, 0.88, -dir.y);
        color = srgb_mix(color, g.zenith_color.rgb, 0.28 * g.sky_light.w * falloff);
    }
    return color;
}

// ---------------------------------------------------------------- detailed sky

// Enhanced's Detailed Sky (g.stages.w, docs/graphics.md). `air_color` is the
// light of the air alone, cheap enough for every fogged fragment. Terrain,
// actors and clouds fade into it and the sky is made of it, so distance has
// no seam against the sky. `detailed_sky` adds the sun, moon and stars.
// Java's sky and fog colours stay its base, with their biome, hour, rain and
// Night Vision. g.end_flash holds its extra numbers (render/air.rs).

// Blend by square roots. Close to Java's sRGB blend without its powers.
fn root_mix(a: vec3<f32>, b: vec3<f32>, t: f32) -> vec3<f32> {
    let c = mix(sqrt(a), sqrt(b), t);
    return c * c;
}

// What is left of sunlight after the air it crosses, by the sine of the
// sun's height: white at noon, gold low down, red at the horizon.
fn sky_sunlight(height: f32) -> vec3<f32> {
    return exp(-vec3<f32>(0.02, 0.07, 0.17) / (max(height, 0.0) + 0.06));
}

// Sunset's strength, and the colour of its brightest part.
fn sky_sunset() -> vec4<f32> {
    if g.stars.w > 0.5 { return g.sunrise; }
    let h = g.sun.y;
    let low = smoothstep(-0.24, -0.05, h) * (1.0 - smoothstep(0.05, 0.40, h));
    let strength = max(g.sunrise.w * 0.95, 0.65 * low) * (1.0 - 0.85 * g.params.w);
    let java = g.sunrise.rgb * 1.2 + vec3<f32>(0.04, 0.05, 0.0);
    return vec4<f32>(mix(sky_sunlight(h), java, 0.65 * g.sunrise.w), strength);
}

fn overworld_air(dir: vec3<f32>) -> vec3<f32> {
    let h = g.sun.y;
    let clear = 1.0 - g.params.w;
    let up = max(dir.y, 0.0);
    let mu = dot(dir, g.sun.xyz);
    let spread = dot(dir.xz, dir.xz) * dot(g.sun.xz, g.sun.xz);
    let toward = 0.5 + 0.5 * dot(dir.xz, g.sun.xz) * inverseSqrt(max(spread, 1e-6));
    let day = smoothstep(-0.30, 0.04, h);
    let blue_hour = exp(-70.0 * (h + 0.16) * (h + 0.16)) * clear;

    // Pale and a little warm at the horizon, deep overhead. Storms are grey
    // all over.
    let fog = g.fog_color.rgb;
    let grey = dot(fog, vec3<f32>(0.2126, 0.7152, 0.0722)) * mix(vec3<f32>(0.90, 1.0, 1.16), vec3<f32>(1.0), clear);
    var low = mix(fog, grey, mix(0.80, 0.16, clear)) * mix(vec3<f32>(1.0), vec3<f32>(1.10, 1.04, 0.95), clear * day);
    var high = g.zenith_color.rgb * mix(vec3<f32>(0.64, 0.71, 0.84), vec3<f32>(0.46, 0.66, 0.88), clear);
    // Twilight's blue, then a night that is dark but never black.
    let night = (1.0 - day) * (1.0 - 0.5 * g.params.w);
    high += blue_hour * vec3<f32>(0.010, 0.030, 0.120) + night * vec3<f32>(0.0016, 0.0032, 0.0100);
    low += blue_hour * (1.0 - 0.5 * toward) * vec3<f32>(0.020, 0.050, 0.130) + night * vec3<f32>(0.0040, 0.0075, 0.0180);
    let thin = exp(-up * vec2<f32>(7.0, 2.0));
    // A night without a moon is darker (T4).
    let moonless = night * 0.38 * (1.0 - moon_bright());
    high -= moonless * vec3<f32>(0.0016, 0.0032, 0.0100);
    low -= moonless * vec3<f32>(0.0040, 0.0075, 0.0180);
    var c = mix(sqrt(high), sqrt(low), 0.5 * thin.x + 0.5 * thin.y);
    // Below the horizon the same haze deepens again, so it stands as a soft
    // band and not as the top of a wall.
    let down = exp(2.6 * min(dir.y, 0.0));
    c = mix(sqrt(mix(low, high, 0.5)), c, 0.25 + 0.75 * down);

    // Sunset: gold and red on the sun's side under a rose layer. Opposite,
    // a pink band stands over the earth's own shadow.
    var glow = sky_sunset();
    if glow.w > 0.0 {
        glow.w *= down;
        let lit = 0.25 + 0.75 * smoothstep(-0.42, -0.05, h);
        let away = 1.0 - toward;
        let rose = (up - 0.25) / 0.17;
        let belt = (up - 0.17) / 0.11;
        c = mix(c, sqrt(vec3<f32>(0.62, 0.24, 0.34) * lit), glow.w * 0.62 * toward * exp(-rose * rose));
        c = mix(c, sqrt(vec3<f32>(0.46, 0.27, 0.42) * lit), glow.w * 0.55 * away * away * exp(-belt * belt));
        c = mix(c, sqrt(glow.rgb), glow.w * 0.96 * toward * toward * toward * exp(-up * (9.0 - 4.5 * toward)));
    }
    var color = c * c;

    // Light scattered forward round the sun and, faintly, the moon.
    let around = exp(-(1.0 - mu) * vec2<f32>(7.0, 45.0));
    let risen = smoothstep(-0.20, 0.06, h) * clear;
    color += sky_sunlight(h) * (risen * (0.10 * around.x + 0.20 * around.y));
    if g.moon.y > 0.0 {
        let moon = exp(-(1.0 - dot(dir, g.moon.xyz)) * vec2<f32>(10.0, 110.0));
        color += vec3<f32>(0.55, 0.72, 1.0) * (clear * smoothstep(0.02, 0.3, g.moon.y) * moon_bright() * (0.006 * moon.x + 0.020 * moon.y));
    }
    // A bolt lights the cloud deck more than the horizon, and most round
    // itself.
    return color + vec3<f32>(0.34, 0.39, 0.56) * (g.end_flash.w * (0.35 + 0.65 * up + bolt_glow(dir)));
}

// ------------------------------------------------- the night sky (round 2, T4)

// Java's moon phase, 0 full to 4 new and back (g.extra[EXTRA_SKY].w, 0
// without the inputs), as the moon's light: Java's own 1, 0.75, ... 0.
fn moon_bright() -> f32 {
    return abs(moon_phase() - 4.0) * 0.25;
}

// The light of a bolt in the sky round it, for `overworld_air`. The bolt is
// the nearest one showing, g.extra[EXTRA_SKY + 1].zw blocks off in x and z.
fn bolt_glow(dir: vec3<f32>) -> f32 {
    let bolt = g.extra[EXTRA_SKY + 1u].zw;
    let toward = normalize(vec3<f32>(bolt.x, max(g.clouds.y, 24.0), bolt.y));
    return 1.3 * exp(-(1.0 - dot(dir, toward)) * 9.0);
}

// Which of the moon's 16 x 16 cells the sun lights in Java's phase. Waning
// moons are lit on their south side (+y here, `top`) and waxing ones on
// their north, as Java's phase art lies on its quad.
fn moon_lit(cell: vec2<f32>) -> f32 {
    let uv = (cell + 0.5) / 8.0 - 1.0;
    let n = normalize(vec3<f32>(uv, sqrt(max(1.0 - 0.5 * dot(uv, uv), 0.0))));
    let phase = moon_phase() * 0.7853982;
    return smoothstep(-0.06, 0.06, dot(n, vec3<f32>(0.0, sin(phase), cos(phase))));
}

// A shooting star now and then: a 4-second slot holds one in eleven
// times, so one comes every 45 seconds or so. 900 slots fill the clock's
// hour, so the wrap starts a slot, and each streak ends inside its own.
fn shooting_star(dir: vec3<f32>) -> vec3<f32> {
    let slot = floor(g.sun.w * 0.25);
    let id = i32(slot);
    let pick = sky_scatter(vec3<i32>(id, 4099, 77));
    if pick.x >= 0.09 { return vec3<f32>(0.0); }
    let shape = sky_scatter(vec3<i32>(id, 4099, 78));
    let way = sky_scatter(vec3<i32>(id, 4099, 79));
    let life = 0.45 + 0.55 * shape.x;
    let age = (g.sun.w - slot * 4.0 - pick.y * (3.9 - life)) / life;
    if age <= 0.0 || age >= 1.0 { return vec3<f32>(0.0); }
    // From somewhere 25 to 70 degrees up, falling along a great circle.
    let azimuth = 6.2831853 * shape.y;
    let elevation = 0.44 + 0.78 * shape.z;
    let start = vec3<f32>(cos(elevation) * cos(azimuth), sin(elevation), cos(elevation) * sin(azimuth));
    let side = normalize(cross(start, vec3<f32>(0.0, 1.0, 0.0)));
    let down = cross(side, start);
    let slant = 1.2 * way.x - 0.6;
    let tangent = normalize(side * cos(slant) - down * sin(slant) * select(1.0, -1.0, way.z > 0.5));
    let normal = cross(start, tangent);
    // The head travels 8 to 20 degrees, trailing up to 6.
    let head = (0.14 + 0.21 * way.y) * age;
    let along = atan2(dot(dir, tangent), dot(dir, start));
    let behind = head - along;
    let tail = 0.105 * min(age * 3.0, 1.0);
    let across = abs(dot(dir, normal));
    let width = max(g.effects.w * 0.8, 0.0004);
    if behind < -2.0 * width || behind > tail || across > 4.0 * width { return vec3<f32>(0.0); }
    let fade = sin(3.1415927 * age);
    let trail = (1.0 - clamp(behind / tail, 0.0, 1.0));
    let core = exp(-(across * across) / (width * width)) * smoothstep(-2.0 * width, 0.0, behind);
    return vec3<f32>(1.0, 0.92, 0.80) * (core * trail * trail * fade * 1.6);
}

// Rainbow colours across a bow, 0 its violet inside to 1 its red outside.
fn bow_colors(x: f32) -> vec3<f32> {
    let r = exp(-pow((x - 0.86) / 0.17, 2.0)) + 0.25 * exp(-pow(x / 0.10, 2.0));
    let gr = exp(-pow((x - 0.55) / 0.17, 2.0));
    let b = exp(-pow((x - 0.20) / 0.17, 2.0));
    return vec3<f32>(r, gr, b) * smoothstep(-0.08, 0.10, x) * (1.0 - smoothstep(0.92, 1.08, x));
}

// After rain with the sun out and low, a bow round the point opposite it:
// red outside 42 degrees, a fainter second bow with its red inside 51, and
// darker air between (g.extra[EXTRA_SKY + 1].x, how wet the air is).
fn rainbow(dir: vec3<f32>) -> vec3<f32> {
    let strength = g.extra[EXTRA_SKY + 1u].x;
    if strength <= 0.0 || g.environment.x > 0.5 { return vec3<f32>(0.0); }
    let deg = degrees(acos(clamp(-dot(dir, g.sun.xyz), -1.0, 1.0)));
    if deg > 56.0 { return vec3<f32>(0.0); }
    let sun = sky_sunlight(g.sun.y) * smoothstep(0.0, 0.06, g.sun.y) * (1.0 - g.params.w);
    let primary = bow_colors((deg - 40.5) / 2.1);
    let secondary = bow_colors((53.7 - deg) / 3.3);
    let inside = 0.10 * (1.0 - smoothstep(36.0, 40.6, deg));
    let ground = smoothstep(-0.01, 0.05, dir.y);
    return sun * ((primary * 0.085 + secondary * 0.030 + inside * 0.04) * strength * ground);
}

// Curtains of light low in the north on clear nights over snow
// (g.extra[EXTRA_SKY + 1].y, the share of cold land round the eye). Each
// fold drifts at whole turns an hour, so the clock's wrap moves nothing.
fn aurora(dir: vec3<f32>, dark: f32) -> vec3<f32> {
    let strength = g.extra[EXTRA_SKY + 1u].y * dark * (1.0 - g.params.w);
    if strength <= 0.0 || dir.y <= 0.02 || dir.z > 0.35 { return vec3<f32>(0.0); }
    let turn = 0.0017453293;
    let t = g.sun.w * turn;
    var glow = vec3<f32>(0.0);
    for (var i = 0; i < 10; i++) {
        let rise = f32(i) / 9.0;
        // Where the ray meets a sky 1 to 2.3 units over the eye.
        let at = dir.xz * ((1.0 + 1.3 * rise) / dir.y);
        let line = -4.0 + 0.9 * sin(at.x * 0.31 + t * 7.0) + 0.45 * sin(at.x * 0.83 - t * 11.0) + 0.2 * sin(at.x * 1.9 + t * 17.0);
        let off = (at.y - line) * (1.6 - 0.6 * rise);
        let fold = exp(-off * off * 1.4);
        let rays = 0.55 + 0.45 * sin(at.x * 7.3 + 2.0 * sin(at.x * 1.7 + t * 23.0) + t * 31.0);
        let tone = mix(vec3<f32>(0.10, 1.0, 0.45), vec3<f32>(0.55, 0.20, 0.85), smoothstep(0.35, 1.0, rise));
        glow += tone * (fold * rays * (1.0 - 0.75 * rise));
    }
    let low = smoothstep(0.02, 0.14, dir.y) * (1.0 - smoothstep(0.55, 0.9, dir.y));
    return glow * (0.008 * strength * low);
}

// The Nether's air at the end of a ray: the biome's fog, lit from below
// near the lava sea. Past the fog's end every point has the same colour.
fn nether_air(rel: vec3<f32>) -> vec3<f32> {
    // A type with skybox "none" gets its fog, without Nether lava haze.
    if g.ambient.w > 0.5 { return g.fog_color.rgb; }
    let far = max(length(rel), 1e-3);
    let height = g.end_flash.x + rel.y * min(1.0, g.fog.y / far);
    let fog = g.fog_color.rgb;
    let heat = exp(-max(height, 0.0) * 0.075);
    // Blue and grey biomes take less of the lava's red.
    let red = fog.r / max(fog.r + fog.g + fog.b, 1e-4);
    let glow = vec3<f32>(0.34, 0.070, 0.008) * (heat * (0.35 + 0.65 * smoothstep(0.25, 0.75, red)));
    return fog * (1.0 + 0.25 * heat) + glow;
}

// The light of the air along `rel`, whose length matters only in the Nether.
fn air_color(rel: vec3<f32>) -> vec3<f32> {
    if g.environment.x > 1.5 { return g.fog_color.rgb; }
    if g.environment.x > 0.5 { return nether_air(rel); }
    return overworld_air(normalize(rel));
}

// The colour of falling water seen along `view`. It shows the sky it bends
// toward the eye where its sky light `open` (0 to 1) lets it, and lamps
// light it too. `lamp` is block light alone and `light` all of it.
fn rain_color(view: vec3<f32>, open: f32, lamp: vec3<f32>, light: vec3<f32>) -> vec3<f32> {
    let sky = air_color(normalize(vec3<f32>(view.x, abs(view.y) * 0.5 + 0.35, view.z)));
    return sky * (open * open * 1.5) + (lamp + 0.15 * light) * vec3<f32>(0.42, 0.50, 0.62);
}

// Three independent numbers from 0 to 1 for a lattice point.
fn sky_scatter(p: vec3<i32>) -> vec3<f32> {
    var v = bitcast<vec3<u32>>(p) * 1664525u + 1013904223u;
    v.x += v.y * v.z; v.y += v.z * v.x; v.z += v.x * v.y;
    v = v ^ (v >> vec3<u32>(16u));
    v.x += v.y * v.z; v.y += v.z * v.x; v.z += v.x * v.y;
    return vec3<f32>(v >> vec3<u32>(8u)) / 16777215.0;
}

// Three smooth noises at once.
fn sky_noise(p: vec3<f32>) -> vec3<f32> {
    let cell = floor(p);
    let i = vec3<i32>(cell);
    let f = p - cell;
    let t = f * f * (3.0 - 2.0 * f);
    let low = mix(mix(sky_scatter(i), sky_scatter(i + vec3<i32>(1, 0, 0)), t.x),
                  mix(sky_scatter(i + vec3<i32>(0, 1, 0)), sky_scatter(i + vec3<i32>(1, 1, 0)), t.x), t.y);
    let high = mix(mix(sky_scatter(i + vec3<i32>(0, 0, 1)), sky_scatter(i + vec3<i32>(1, 0, 1)), t.x),
                   mix(sky_scatter(i + vec3<i32>(0, 1, 1)), sky_scatter(i + vec3<i32>(1, 1, 1)), t.x), t.y);
    return mix(low, high, t.z);
}

// One star or none per cell of a cube round the sky. Each is a square turned
// its own way, as Java's are. One smaller than a pixel spreads over the pixel and dims, so
// it doesn't blink as the view turns.
fn sky_stars(dir: vec3<f32>, cells: f32, share: f32, size: f32) -> vec3<f32> {
    let a = abs(dir);
    var p = dir.xy / a.z;
    var face = select(0, 1, dir.z < 0.0);
    if a.x >= a.y && a.x >= a.z {
        p = dir.yz / a.x;
        face = select(2, 3, dir.x < 0.0);
    } else if a.y >= a.z {
        p = dir.xz / a.y;
        face = select(4, 5, dir.y < 0.0);
    }
    let cell = floor((p * 0.5 + 0.5) * cells);
    let id = vec3<i32>(vec2<i32>(cell), face + i32(cells) * 8);
    let pick = sky_scatter(id);
    if pick.x >= share { return vec3<f32>(0.0); }
    let kind = sky_scatter(id + vec3<i32>(0, 0, 4096));
    let bright = kind.x * kind.x * kind.x;
    // Undo the cube's stretch: offsets along and across the way to the
    // face's middle, as angles.
    let centre = (cell + 0.28 + 0.44 * pick.yz) / cells * 2.0 - 1.0;
    let out = normalize(centre + vec2<f32>(1e-5, 0.0));
    let away = 1.0 / (1.0 + dot(centre, centre));
    let offset = abs(vec2<f32>(dot(p - centre, out) * away, dot(p - centre, vec2<f32>(-out.y, out.x)) * sqrt(away)));
    let pixel = g.effects.w;
    let true_radius = size * (0.55 + 0.75 * bright);
    let radius = max(true_radius, 0.55 * pixel);
    let shape = 1.0 - smoothstep(radius - 0.5 * pixel, radius + 0.5 * pixel, max(offset.x, offset.y));
    let dim = true_radius / radius;
    // Whole turns in the clock's hour, so the twinkle has no jump.
    let rate = floor(500.0 + 1100.0 * kind.y) * 0.0017453293;
    let twinkle = 0.82 + 0.18 * sin(g.sun.w * rate + 6.2831853 * kind.z);
    let warmth = kind.y * kind.y;
    let tone = mix(vec3<f32>(0.66, 0.80, 1.0), vec3<f32>(1.0, 0.82, 0.60), smoothstep(0.25, 0.85, warmth));
    return tone * (shape * dim * dim * twinkle * (0.16 + 1.5 * bright));
}

// Stars and a faint Milky Way in a frame that turns with the sun.
fn sky_night(dir: vec3<f32>) -> vec3<f32> {
    let off = dot(dir, vec3<f32>(0.52, 0.36, 0.7746));
    let band = exp(-off * off * 14.0);
    var color = sky_stars(dir, 24.0, 0.24, 0.0034) + sky_stars(dir, 74.0, 0.15 + 0.35 * band, 0.0017) * 0.55;
    if band > 0.02 {
        let broad = sky_noise(dir * 3.3 + 7.0);
        let fine = sky_noise(dir * 9.0 + 3.0);
        let dust = smoothstep(0.02, 0.16, abs(off + 0.22 * (broad.y - 0.5) + 0.10 * (fine.y - 0.5)));
        let thick = band * (0.25 + 0.75 * smoothstep(0.25, 0.80, 0.55 * broad.x + 0.45 * fine.x)) * (0.30 + 0.70 * dust);
        let core = exp(-3.0 * (1.0 - dot(dir, vec3<f32>(0.6387, -0.7695, 0.0))));
        color += mix(vec3<f32>(0.50, 0.66, 1.0), vec3<f32>(1.0, 0.78, 0.66), 0.7 * core) * (thick * (0.030 + 0.045 * core));
    }
    return color;
}

// The End: Java's mottled dark, with a void nebula and stars over it.
fn end_sky(dir: vec3<f32>) -> vec3<f32> {
    var color = g.fog_color.rgb * (0.78 + 0.40 * hash3(floor(dir * 180.0)));
    let broad = sky_noise(dir * 2.1 + 11.0);
    let fine = sky_noise(dir * 5.1 + broad * 2.4);
    // Filaments where the fine noise crosses its middle.
    let thread = 1.0 - abs(2.0 * fine.z - 1.0);
    let body = smoothstep(0.38, 0.90, 0.6 * broad.x + 0.4 * fine.x);
    let wisp = smoothstep(0.45, 0.95, 0.55 * broad.y + 0.45 * fine.y);
    color += (vec3<f32>(0.026, 0.008, 0.042) * body + vec3<f32>(0.004, 0.017, 0.022) * wisp) * (0.35 + 1.15 * thread * thread);
    color += (sky_stars(dir, 24.0, 0.12, 0.0028) + sky_stars(dir, 62.0, 0.12, 0.0016) * 0.5) * vec3<f32>(0.50, 0.42, 0.62);
    let c = dot(dir, g.end_flash.xyz);
    if g.end_flash.w > 0.0 && c > 0.0 {
        // The flash as `java_sky` draws it, with a brighter heart.
        let r = sqrt(max(1.0 - c * c, 0.0)) / c / 0.6;
        let glow = clamp(1.0 - r, 0.0, 1.0);
        color += vec3<f32>(0.62, 0.42, 0.78) * (glow * glow * (1.0 + 0.9 * glow * glow) * g.end_flash.w);
    }
    return color;
}

fn detailed_sky(dir: vec3<f32>) -> vec3<f32> {
    if g.environment.x > 1.5 { return end_sky(dir); }
    if g.environment.x > 0.5 { return nether_air(dir * 1024.0); }
    var color = overworld_air(dir) + rainbow(dir);
    // Inline types control the lower sky with the same occluder as Classic.
    let horizon = select(smoothstep(-0.022, 0.008, dir.y), 1.0, g.stars.w > 0.5);
    let above = horizon * (1.0 - g.params.w);
    if horizon <= 0.0 { return color; }
    let sun = g.sun.xyz;
    let facing = dot(dir, sun);
    let right = normalize(cross(sun, vec3<f32>(0.0, 0.0, 1.0)));
    let top = cross(right, sun);
    let p = vec2<f32>(dot(dir, right), dot(dir, top)) / max(abs(facing), 0.0001);
    let d = max(abs(p.x), abs(p.y));
    let edge = clamp(0.65 * g.effects.w, 0.00008, 0.004);

    let dark = 1.0 - smoothstep(-0.34, -0.10, sun.y);
    let moon_facing = dot(dir, g.moon.xyz);
    let moon_p = moon_coords(dir, moon_facing);
    let moon_d = max(abs(moon_p.x), abs(moon_p.y));
    let star_gain = select(dark * above, g.stars.z * horizon, g.stars.w > 0.5);
    if star_gain > 0.0 && !(moon_facing > 0.0 && moon_d < 0.045) {
        let spin = g.stars.xy;
        let turned = vec3<f32>(spin.x * dir.x + spin.y * dir.y, spin.x * dir.y - spin.y * dir.x, dir.z);
        // The air near the horizon and the moon's own light drown faint
        // stars. Without the moon more show.
        let bright = moon_bright();
        let moonlit = (1.0 - 0.75 * bright * exp(-(1.0 - moon_facing) * 60.0)) * (1.0 + 0.25 * (1.0 - bright));
        let clear = select(smoothstep(-0.02, 0.30, dir.y), 1.0, g.stars.w > 0.5);
        color += sky_night(turned) * (star_gain * moonlit * clear);
        color += (shooting_star(dir) + aurora(dir, dark)) * star_gain;
    }
    if facing > 0.0 {
        // The disc is far brighter than the display, so Bloom takes it.
        let light = mix(sky_sunlight(sun.y), vec3<f32>(1.0, 0.74, 0.40), 0.35);
        let cell = floor(p / 0.0075);
        let heart = max(abs(cell.x + 0.5), abs(cell.y + 0.5));
        let disc = light * select(select(4.2, 6.0, heart < 6.0), 8.0, heart < 4.0);
        let corona = exp(-(1.0 - facing) * vec2<f32>(160.0, 900.0));
        color += light * (above * (0.30 * corona.x + 0.85 * corona.y));
        color = mix(color, disc, above * (1.0 - smoothstep(0.06 - edge, 0.06 + edge, d)));
    }
    if moon_facing > 0.99 {
        let cell = floor((moon_p + 0.045) / 0.005625);
        let sea = hash2(floor((cell + 1.0) / 3.0) + 7.0);
        let fine = hash2(cell * 3.0 + 6.0);
        let albedo = mix(0.42, 1.0, smoothstep(0.1, 0.55, sea)) + 0.12 * (fine - 0.5);
        // Pale by day. At night only its brightest plains pass the
        // display's white, so its seas keep their shape.
        // The haze dims it as it rises and sets, and by day its seas are
        // only as dark as the sky in front of them.
        let haze = mix(0.55, 1.0, smoothstep(0.0, 0.16, dir.y));
        // Java's phase: the unlit cells keep a trace of earthshine, so the
        // disc still hides the stars behind it.
        let phase = 1.0 - 0.985 * (1.0 - moon_lit(cell));
        let disc = vec3<f32>(0.84, 0.89, 1.0) * (albedo * select(1.0, 0.82, moon_d > 0.039375) * mix(0.9, 1.12, dark) * haze * phase);
        color = mix(color, max(color, disc), above * (1.0 - smoothstep(0.045 - edge, 0.045 + edge, moon_d)));
    }
    if g.stars.w > 0.5 { return occlude_sky(dir, color); }
    return color;
}
