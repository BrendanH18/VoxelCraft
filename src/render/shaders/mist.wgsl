// Volumetric fog and lamp halos (round 2, T6). See post/mist.rs for the
// passes. `image` holds, at half size, the light the air adds in rgb and
// how much of what lies behind it still shows in a.
//
// The air is a few media: mist over low ground at dawn, thicker air in
// rain, haze over swamps, the Nether's haze that its lava seas light from
// below, the End's mist and dust deep underground. Daylight, the sun (with
// its shadow, mist_sun.wgsl), block light (the hue volume's colour and the
// light levels beside it) and the dynamic lights light it. Lamps and
// dynamic lights also light a thin dust in clear air near them, their halo.
// Java's fog still decides where things vanish: the march stops at its
// end, and the air never hides more than MIST_HIDE of what is behind it.
// Water and glass don't write depth, so the air would carry on through
// them: the low air's media stop at the sea's surface.

@group(1) @binding(2) var mist_levels: texture_3d<f32>;
@group(1) @binding(3) var mist_depth: texture_depth_2d;

// The noise repeats every MIST_WRAP blocks along x and z
// (render::lights::WRAP), and its cells divide that. Over the clock's
// hour it drifts by whole wraps, so the clock's wrap doesn't show.
const MIST_WRAP: f32 = 256.0;
const MIST_CELL: f32 = 16.0;
const MIST_CELL_FINE: f32 = 4.0;
const MIST_DRIFT: vec2<f32> = vec2<f32>(256.0, -256.0);

const MIST_SEA: f32 = 63.0;
const MIST_LAVA_SEA: f32 = 32.0;
const MIST_HIDE: f32 = 0.7;
// Halos: their light a block in clear air, and the most they add to a
// pixel, which they near smoothly.
const MIST_HALO: f32 = 0.014;
const MIST_HALO_MOST: f32 = 0.3;
// The radius of a dynamic light's halo's bright core, in blocks.
const MIST_CORE: f32 = 1.0;
// Blocks from the eye over which lamps give way, inside the hue volume.
const MIST_LAMPS_NEAR: f32 = 30.0;
const MIST_LAMPS_FAR: f32 = 44.0;

// The same 4 x 4 order as the light shafts' (shafts.wgsl): the two blur
// passes average exactly one period of it away.
fn mist_order(p: vec2<i32>) -> f32 {
    let x = u32(p.x) & 3u;
    let y = u32(p.y) & 3u;
    let d = x ^ y;
    return (f32(((d & 1u) << 3u) | ((y & 1u) << 2u) | (d & 2u) | (y >> 1u)) + 0.5) / 16.0;
}

fn mist_hash(c: vec3<i32>, period: i32) -> f32 {
    let x = u32(((c.x % period) + period) % period);
    let z = u32(((c.z % period) + period) % period);
    var h = x * 73856093u ^ bitcast<u32>(c.y) * 19349663u ^ z * 83492791u;
    h = (h ^ (h >> 13u)) * 1274126177u;
    h = h ^ (h >> 16u);
    return f32(h & 0xffffu) / 65535.0;
}

// Smooth value noise, 0 to 1, in cells of `cell` blocks. `w` is a place in
// the world, x and z wrapped to MIST_WRAP.
fn mist_noise(w: vec3<f32>, cell: f32) -> f32 {
    let q = w / cell;
    let i = vec3<i32>(floor(q));
    let f = q - floor(q);
    let u = f * f * (3.0 - 2.0 * f);
    let period = i32(MIST_WRAP / cell);
    let a = mix(mist_hash(i, period), mist_hash(i + vec3<i32>(1, 0, 0), period), u.x);
    let b = mix(mist_hash(i + vec3<i32>(0, 1, 0), period), mist_hash(i + vec3<i32>(1, 1, 0), period), u.x);
    let c = mix(mist_hash(i + vec3<i32>(0, 0, 1), period), mist_hash(i + vec3<i32>(1, 0, 1), period), u.x);
    let d = mix(mist_hash(i + vec3<i32>(0, 1, 1), period), mist_hash(i + vec3<i32>(1, 1, 1), period), u.x);
    return mix(mix(a, b, u.y), mix(c, d, u.y), u.z);
}

// The world's place of a camera-relative point, x and z wrapped and moved
// by the drift.
fn mist_place(p: vec3<f32>, drift: vec2<f32>) -> vec3<f32> {
    let place = g.extra[EXTRA_LIGHT + 1u];
    let xz = fract((p.xz + place.xz + drift) / MIST_WRAP) * MIST_WRAP;
    return vec3<f32>(xz.x, p.y + place.y, xz.y);
}

// How thick the air is at `p`, 0 to about 1.5 times its mean: one octave,
// and on High a finer one that fades out with distance.
fn mist_texture(p: vec3<f32>, far: f32) -> f32 {
    let hour = g.sun.w / 3600.0;
    var n = mist_noise(mist_place(p, MIST_DRIFT * hour), MIST_CELL);
    if g.levels.z > 1.5 {
        let fine = mist_noise(mist_place(p, MIST_DRIFT * (2.0 * hour)), MIST_CELL_FINE);
        n = mix(n, 0.7 * n + 0.6 * fine - 0.15, 1.0 - smoothstep(16.0, 48.0, far));
    }
    return clamp(n, 0.0, 1.0);
}

// Extinction a block at world height `y`, with the noise `n`.
fn mist_medium(y: f32, n: f32) -> f32 {
    let inputs = g.extra[EXTRA_LIGHT];
    let dawn = g.extra[EXTRA_LIGHT + 1u].w;
    var sigma = 0.0;
    if g.environment.x < 0.5 {
        let h = clamp(y - MIST_SEA, 0.0, 320.0);
        // Open air above the sea's surface, as open to the sky as the eye.
        let open = inputs.z * smoothstep(-0.2, 0.4, y - MIST_SEA);
        // Dawn mist, thinning upward by half every six blocks as Detailed
        // Sky's flat mist does (fog.wgsl's dawn_mist).
        var low = dawn * 0.0075 * exp(-0.1155 * h) * (0.2 + 1.6 * n);
        // Rain thickens the low air.
        low += g.params.w * 0.004 * exp(-h / 40.0) * (0.6 + 0.8 * n);
        // Swamp haze a few blocks deep over the water.
        low += inputs.x * 0.012 * exp(-h / 7.0) * (0.2 + 1.6 * n);
        sigma += low * open;
    } else if g.environment.x < 1.5 {
        // A type with no skybox shares this background path, but
        // only the Nether preset carries haze from a lava sea.
        if g.ambient.w < 0.5 {
            sigma += (0.0015 + 0.004 * exp(-max(y - MIST_LAVA_SEA, 0.0) / 16.0)) * (0.5 + n);
        }
    } else {
        // The End's mist lies below the islands' tops.
        sigma += (0.0012 + 0.008 * (1.0 - smoothstep(28.0, 62.0, y))) * (0.3 + 1.4 * n);
    }
    // Dust deep underground.
    sigma += inputs.y * 0.005 * (0.4 + 1.2 * n);
    return sigma * inputs.w;
}

// Daylight in the air: the fog's colour, as Java's fog takes it, so that
// thick mist comes to the fog's colour. Below the open sky little is left.
// The Nether's lava seas light its haze from below.
fn mist_ambient(y: f32) -> vec3<f32> {
    let sky = g.extra[EXTRA_LIGHT].z;
    if g.environment.x < 0.5 {
        return g.fog_color.rgb * mix(0.06, 1.0, sky);
    }
    if g.environment.x < 1.5 && g.ambient.w < 0.5 {
        // Beyond the hue volume's lamps.
        let lava = exp(-max(y - MIST_LAVA_SEA, 0.0) / 12.0);
        return g.fog_color.rgb + vec3<f32>(1.0, 0.32, 0.06) * (0.2 * lava);
    }
    return g.fog_color.rgb;
}

// Forward scattering for the sun, half Henyey and Greenstein (g = 0.55)
// and half the same all ways.
fn mist_phase(c: f32) -> f32 {
    return min(0.5 + 0.5 * 0.6975 / pow(1.3025 - 1.1 * c, 1.5), 4.0);
}

// The sun's or the moon's light, before its shadow.
fn mist_sunlight() -> vec3<f32> {
    if g.environment.x > 0.5 { return vec3<f32>(0.0); }
    let up = sun_caster().y;
    var color = mix(vec3<f32>(1.0, 0.50, 0.20), vec3<f32>(1.0, 0.76, 0.46), smoothstep(0.08, 0.7, up));
    if g.sun.y < 0.0 { color = vec3<f32>(0.05, 0.075, 0.13); }
    return color * (smoothstep(-0.04, 0.1, up) * (1.0 - 0.8 * g.params.w));
}

// How bright a block light of `level` (0 to 1) lights the air, and its halo,
// which only the brightest few blocks round a lamp have.
fn mist_lamp(level: f32) -> vec2<f32> {
    let near = smoothstep(0.55, 1.0, level);
    return vec2<f32>(light_brightness(level), near * near);
}

// Block light at `p`: rgb the colour times its brightness, a the halo.
// `far` is its distance from the eye.
fn mist_blocks(p: vec3<f32>, far: f32) -> vec4<f32> {
    let fade = 1.0 - smoothstep(MIST_LAMPS_NEAR, MIST_LAMPS_FAR, far);
    if fade <= 0.0 { return vec4<f32>(0.0); }
    let at = (hue_cell(p) + 1.0) / (HUE_SPAN + 2.0);
    let level = textureSampleLevel(mist_levels, mirror_read, at, 0.0).r;
    if level < 0.03 { return vec4<f32>(0.0); }
    let hue = textureSampleLevel(hue_volume, mirror_read, at, 0.0);
    let tint = mix(g.block_tint.rgb, hue.rgb / max(max(hue.r, hue.g), max(hue.b, 1e-3)), smoothstep(0.0, 0.25, hue.a));
    let lamp = mist_lamp(level) * (fade * g.lightmap.x);
    return vec4<f32>(tint * lamp.x, lamp.y);
}

// A dynamic light's halo: from x = 0 to x along a line that passes s
// blocks from the light, the sum of 1 / (d² + MIST_CORE²)² over it, d the
// distance from the light, where s2 is s² plus MIST_CORE².
fn mist_glow_to(x: f32, s: f32, s2: f32) -> f32 {
    return x / (2.0 * s2 * (x * x + s2)) + atan(x / s) / (2.0 * s2 * s);
}

// The halo of a dynamic light at `place` (camera-relative) along the ray
// from `eye` along `dir` to `reach`. Its dust is 1 at the light and thins
// as MIST_CORE⁴ / (d² + MIST_CORE²)², a quarter a block out and a
// twenty-fifth two blocks out. This is its exact sum along the ray (π/2
// through the light), so it needs no steps and doesn't shimmer. It ends where the ray meets a wall. A light near the
// eye, such as one's own torch, has none: its halo would veil the view.
fn mist_glow(place: vec3<f32>, eye: vec3<f32>, dir: vec3<f32>, reach: f32) -> f32 {
    let to = place - eye;
    let t = dot(to, dir);
    let core = MIST_CORE * MIST_CORE;
    let s2 = max(dot(to, to) - t * t, 0.0) + core;
    let s = sqrt(s2);
    let sum = mist_glow_to(reach - t, s, s2) - mist_glow_to(-t, s, s2);
    return core * core * max(sum, 0.0) * smoothstep(2.0, 6.0, length(to));
}

@fragment
fn fs_march(in: Full) -> @location(0) vec4<f32> {
    let inputs = g.extra[EXTRA_LIGHT];
    if inputs.w <= 0.0 { return vec4<f32>(0.0, 0.0, 0.0, 1.0); }
    let cell = vec2<i32>(in.position.xy);
    let pixel = min(cell * 2, vec2<i32>(g.screen.zw) - 1);
    let eye = eye_at();
    let ray = mist_point(pixel) - eye;
    let far = length(ray);
    let dir = ray / max(far, 1e-4);
    let high = g.levels.z > 1.5;
    let steps = select(16, 32, high);
    // Java's fog ends what can be seen.
    let reach = min(min(far, select(48.0, 96.0, high)), min(g.fog.y, g.fog.w));
    if reach <= 0.0 { return vec4<f32>(0.0, 0.0, 0.0, 1.0); }

    let sun = mist_sunlight() * mist_phase(dot(dir, sun_caster()));
    // Lamps' halos don't show by day in the open, and lava seas would make
    // the Nether's all halo.
    let halo_gain = MIST_HALO * (1.0 - 0.85 * g.params.z * inputs.z)
        * select(1.0, 0.4, g.environment.x > 0.5 && g.environment.x < 1.5 && g.ambient.w < 0.5) * inputs.w;
    let jitter = mist_order(cell);
    var light = vec3<f32>(0.0);
    var glow = vec3<f32>(0.0);
    var through = 1.0;
    var start = 0.0;
    for (var i = 0; i < steps; i += 1) {
        // Short steps near the eye.
        let x = (f32(i) + 1.0) / f32(steps);
        let end = reach * x * sqrt(x);
        let span = end - start;
        let at = mix(start, end, jitter);
        let p = eye + dir * at;
        let y = p.y + g.extra[EXTRA_LIGHT + 1u].y;
        let sigma = mist_medium(y, mist_texture(p, at));
        var scatter = vec3<f32>(0.0);
        if sigma > 1e-5 {
            scatter = sigma * (mist_ambient(y) + sun * mist_sun(p, at));
        }
        // A halo is thicker in mist, and none wraps the eye.
        let halo = halo_gain * (1.0 + min(sigma / 0.004, 1.5)) * smoothstep(1.0, 4.0, at);
        let blocks = mist_blocks(p, at);
        scatter += blocks.rgb * sigma;
        for (var l = 0u; l < MAX_LIGHTS; l += 1u) {
            let place = g.lights[2u * l];
            let c = g.lights[2u * l + 1u];
            if c.w <= 0.0 { break; }
            let level = c.w * (1.0 - distance(place.xyz, p) / place.w);
            if level <= 0.0 { continue; }
            // Less from one's own torch, which would light the air all round.
            let own = mix(0.3, 1.0, smoothstep(2.0, 6.0, length(place.xyz - eye)));
            scatter += c.rgb * (light_brightness(level) * sigma * own);
        }
        // What this step adds and takes away, exactly for a step of even air.
        let kept = exp(-sigma * span);
        let width = select(span, (1.0 - kept) / sigma, sigma * span > 1e-4);
        light += through * scatter * width;
        glow += through * blocks.rgb * (halo * blocks.a * width);
        through *= kept;
        start = end;
    }
    // The dynamic lights' halos, thicker in mist where they are. Their core
    // is brighter than a lamp's, whose halo spreads over the blocks round it.
    for (var l = 0u; l < MAX_LIGHTS; l += 1u) {
        let place = g.lights[2u * l].xyz;
        let c = g.lights[2u * l + 1u];
        if c.w <= 0.0 { break; }
        let sum = mist_glow(place, eye, dir, reach);
        if sum <= 0.0 { continue; }
        let y = place.y + g.extra[EXTRA_LIGHT + 1u].y;
        let thick = 1.0 + min(mist_medium(y, 0.5) / 0.004, 1.5);
        glow += c.rgb * (7.0 * halo_gain * thick * sum * c.w);
    }
    // Many lamps' halos together come to no more than MIST_HALO_MOST.
    let bright = dot(glow, vec3<f32>(0.2126, 0.7152, 0.0722));
    light += glow * inverseSqrt(1.0 + bright * bright / (MIST_HALO_MOST * MIST_HALO_MOST));
    // Java's fog does the rest.
    let shown = max(through, 1.0 - MIST_HIDE);
    if through < shown {
        light *= MIST_HIDE / max(1.0 - through, 1e-4);
    }
    return vec4<f32>(light, shown);
}

// A pixel's camera-relative point, from the depth of the solid world (water
// and glass write none). The sky is far off.
fn mist_point(pixel: vec2<i32>) -> vec3<f32> {
    let size = vec2<i32>(textureDimensions(mist_depth));
    let depth = textureLoad(mist_depth, clamp(pixel, vec2<i32>(0), size - 1), 0);
    let uv = (vec2<f32>(pixel) + 0.5) / g.screen.zw;
    let p = position_at(uv, max(depth, 1e-6));
    let eye = eye_at();
    let d = p - eye;
    return eye + d * min(1.0, 4000.0 / max(length(d), 1e-4));
}

fn mist_distance(pixel: vec2<i32>) -> f32 {
    return length(mist_point(pixel) - eye_at());
}

// Half of a 5 x 5 tent-ended box: weights 1/2, 1, 1, 1, 1/2 cover a period
// of the order. The air doesn't cross from one surface to another behind it.
fn mist_blur(cell: vec2<i32>, axis: vec2<i32>) -> vec4<f32> {
    let edge = vec2<i32>(textureDimensions(image)) - 1;
    let here = mist_distance(cell * 2);
    var sum = textureLoad(image, cell, 0);
    var weight = 1.0;
    for (var i = -2; i <= 2; i += 1) {
        if i == 0 { continue; }
        let at = clamp(cell + axis * i, vec2<i32>(0), edge);
        let near = step(abs(mist_distance(at * 2) - here), 0.12 * here + 0.5);
        let w = select(1.0, 0.5, abs(i) == 2) * near;
        sum += textureLoad(image, at, 0) * w;
        weight += w;
    }
    return sum / weight;
}

@fragment
fn fs_across(in: Full) -> @location(0) vec4<f32> {
    return mist_blur(vec2<i32>(in.position.xy), vec2<i32>(1, 0));
}

@fragment
fn fs_down(in: Full) -> @location(0) vec4<f32> {
    return mist_blur(vec2<i32>(in.position.xy), vec2<i32>(0, 1));
}

// The four nearest half-size pixels, those at this pixel's distance first.
// The blend keeps this much of the world (a) and adds the air (rgb).
@fragment
fn fs_add(in: Full) -> @location(0) vec4<f32> {
    let pixel = vec2<i32>(in.position.xy);
    let far = mist_distance(pixel);
    let edge = vec2<i32>(textureDimensions(image)) - 1;
    let place = (in.position.xy - 0.5) * 0.5;
    let corner = vec2<i32>(floor(place));
    let f = fract(place);
    var sum = vec4<f32>(0.0);
    var weight = 0.0;
    for (var i = 0; i < 4; i += 1) {
        let o = vec2<i32>(i & 1, i >> 1u);
        let at = clamp(corner + o, vec2<i32>(0), edge);
        let b = mix(1.0 - f, f, vec2<f32>(o));
        let w = (b.x * b.y + 0.001) / (0.02 + abs(mist_distance(at * 2) - far) / (0.05 * far + 0.1));
        sum += textureLoad(image, at, 0) * w;
        weight += w;
    }
    return sum / weight;
}
