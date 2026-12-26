// Volumetric clouds (round 2, T4), the stage in post/clouds.rs. Java's cloud
// cells (atmosphere/clouds.rs) as volumes, where Java puts its boxes: the
// same cells, base height, drift and Cloud Distance. `fs_march` runs at half
// size into one packed image, and `fs_composite` lays it over the view in
// the box clouds' place among the translucent world. Detailed Sky's air
// (sky_common.wgsl) lights and hazes them.
//
// g.extra[EXTRA_SKY]: xy the eye's place over the pattern in blocks
// (wrapping at WRAP), z 1 for Fast and 2 for Fancy clouds, w the moon's
// phase. g.levels.y is 1 on Medium and 2 on High, 0 when they don't draw.

// The march reads the pattern of cells as `image` and the noise as
// `second`, which this repeats; the composite reads the march's `packed`
// image alone.
@group(1) @binding(2) var wrap: sampler;
@group(1) @binding(3) var packed: texture_2d<u32>;

// A cloud's front is kept as a byte, log2(1 + blocks) in steps of 13/255:
// about 4 percent apart, out to 8191 blocks.
const FRONT_SCALE: f32 = 19.615385;

// The pattern's 256 cells of 12 blocks wrap here.
const WRAP: f32 = 3072.0;
// Java's layer, and how far a top may billow over it in clear weather.
const THICKNESS: f32 = 4.0;
const BILLOW: f32 = 6.0;
// Fast clouds stay a thin sheet at the base.
const SHEET: f32 = 1.6;
// Light lost per block in the thickest cloud.
const EXTINCTION: f32 = 2.0;
// How far the taps toward the sun or moon reach, in blocks.
const LIGHT_REACH: f32 = 8.0;
// Sun and moon light on cloud as on a white block facing them: four times
// the phase's share of an even sphere, 1/(4 pi), is a matte face's 1/pi.
const DIRECT: f32 = 4.5;
// The noise image's side, in lattice points.
const NOISE: f32 = 64.0;

fn fancy() -> bool {
    return g.extra[EXTRA_SKY].z > 1.5;
}

fn storm() -> f32 {
    return g.params.w;
}

// The highest a top can reach over the base.
fn deck_height() -> f32 {
    return select(SHEET, THICKNESS + BILLOW * (1.0 + 0.5 * storm()), fancy());
}

// Where a camera-relative point is over the pattern, in blocks, and its
// height over Java's cloud base.
fn cloud_space(rel: vec3<f32>) -> vec3<f32> {
    return vec3<f32>(g.extra[EXTRA_SKY].x + rel.x, rel.y - g.clouds.y, g.extra[EXTRA_SKY].y + rel.z);
}

// The part of a ray from `eye` along `dir` that crosses the deck, up to
// the scene's surface `scene` blocks away and the cloud fog's end. Empty
// when x >= y.
fn deck_span(eye: vec3<f32>, dir: vec3<f32>, scene: f32) -> vec2<f32> {
    let low = g.clouds.y - eye.y;
    let high = low + deck_height();
    var span = vec2<f32>(0.0, 1e9);
    if abs(dir.y) > 1e-5 {
        let a = low / dir.y;
        let b = high / dir.y;
        span = vec2<f32>(max(min(a, b), 0.0), max(a, b));
    } else if low > 0.0 || high < 0.0 {
        return vec2<f32>(1.0, 0.0);
    }
    span.y = min(span.y, min(scene, g.fog_ends.y));
    return span;
}

// Value noise in 3D from one bilinear read: the noise image holds a lattice
// layer in r (or b) and the next layer in g (or a), offset by (37, 17), so
// `y` picks the pair. The image repeats every 64 points, and the scales
// used divide the pattern's wrap into whole repeats.
fn noise3(p: vec3<f32>, second_pair: bool) -> f32 {
    let i = floor(p);
    var f = p - i;
    f = f * f * (3.0 - 2.0 * f);
    let uv = (i.xz + vec2<f32>(37.0, 17.0) * i.y + f.xz + 0.5) / NOISE;
    let n = textureSampleLevel(second, wrap, uv, 0.0);
    let pair = select(n.rg, n.ba, second_pair);
    return mix(pair.x, pair.y, f.y);
}

// How much cloud is at `c` (cloud space), 0 to 1, and how far up its own
// column it is. `octaves` is 1 to 3, and detail fades out with the
// distance `far`, so nothing smaller than a pixel is left to crawl.
fn cloud_density(c: vec3<f32>, octaves: i32, far: f32) -> vec2<f32> {
    let h = c.y;
    if h <= 0.0 || h >= deck_height() { return vec2<f32>(0.0); }
    // r: the cell is filled, so its edges lie halfway between cell centres
    // and its corners round off; g: how much cloud is round it; b: how far
    // it is from the nearest gap; a: each cell's own share of height.
    let cell = textureSampleLevel(image, wrap, c.xz / WRAP, 0.0);
    // Rain spreads a deck over the gaps.
    let rain = storm();
    let cover = max(cell.r, rain * (0.45 + 0.40 * cell.g));
    if cover < 0.01 { return vec2<f32>(0.0); }
    var top = SHEET;
    if fancy() {
        let rise = BILLOW * (1.0 + 0.5 * rain) * smoothstep(0.08, 0.75, cell.b + 0.3 * cell.g * rain);
        top = THICKNESS * mix(0.8, 1.15, cell.a) + rise * (0.45 + 0.55 * cell.a);
    }
    if h >= top { return vec2<f32>(0.0); }
    // A flat base, as Java's, and tops that round off into billows.
    let up = h / top;
    let base = smoothstep(0.0, 0.55, h);
    let fall = 1.0 - smoothstep(0.35, 1.0, up);
    var n = noise3(c * vec3<f32>(1.0 / 8.0, 1.0 / 5.0, 1.0 / 8.0), false) * 0.62;
    if octaves > 1 {
        n += noise3(c * (1.0 / 3.0) + vec3<f32>(11.0, 3.0, 29.0), true) * 0.38;
    }
    if octaves > 2 {
        let near = 1.0 - smoothstep(60.0, 180.0, far);
        n += (noise3(c * (1.0 / 1.5) + vec3<f32>(5.0, 7.0, 13.0), false) - 0.5) * 0.24 * near;
    }
    let shape = cover * fall;
    // A storm's deck is whole, with its lumps where the cells are.
    let lumps = clamp((n - (1.0 - shape)) / max(shape, 0.05), 0.0, 1.0);
    return vec2<f32>(base * max(lumps, rain * 0.35 * shape), up);
}

// Optical depth toward the light from `c`, in steps that double out to
// LIGHT_REACH.
fn toward_light(c: vec3<f32>, light: vec3<f32>, taps: i32, far: f32) -> f32 {
    var depth = 0.0;
    var at = 0.0;
    var step = LIGHT_REACH / (exp2(f32(taps)) - 1.0);
    for (var i = 0; i < taps; i++) {
        depth += cloud_density(c + light * (at + 0.5 * step), 1, far).x * step;
        at += step;
        step *= 2.0;
    }
    return depth * EXTINCTION;
}

// Henyey and Greenstein's phase function.
fn phase_hg(c: f32, k: f32) -> f32 {
    let k2 = k * k;
    return (1.0 - k2) / (12.566371 * pow(max(1.0 + k2 - 2.0 * k * c, 1e-4), 1.5));
}

struct Light {
    // Unit vector toward the sun or the moon.
    dir: vec3<f32>,
    // Their light, linear.
    color: vec3<f32>,
    // Three orders of scattering: their phases at this view's angle.
    phases: vec3<f32>,
    // 1 looking straight away from the light, 0 straight at it.
    away: f32,
};

fn cloud_light(view: vec3<f32>) -> Light {
    let h = g.sun.y;
    let clear = 1.0 - storm();
    var light: Light;
    // The deck still catches the sun a little after it sets on the ground.
    let sun = smoothstep(-0.16, 0.05, h) * clear;
    if h > -0.16 {
        light.dir = g.sun.xyz;
        var color = sky_sunlight(h + 0.03);
        let glow = sky_sunset();
        color = mix(color, glow.rgb * 1.1, 0.45 * glow.w);
        light.color = color * sun;
    } else {
        light.dir = g.moon.xyz;
        let moon = clear * smoothstep(0.16, 0.30, g.moon.y) * mix(0.05, 1.0, moon_bright());
        light.color = vec3<f32>(0.075, 0.082, 0.095) * moon;
    }
    let mu = dot(view, light.dir);
    light.away = 0.5 - 0.5 * mu;
    for (var i = 0; i < 3; i++) {
        let k = pow(0.5, f32(i));
        light.phases[i] = mix(phase_hg(mu, 0.72 * k), phase_hg(mu, -0.22 * k), 0.30);
    }
    return light;
}

// The march's result for a pixel of its half-size image: the light
// gathered as if over black, how much of what is behind the clouds they
// hide, and where they start, in blocks.
struct Cloud {
    light: vec4<f32>,
    front: f32,
};

// Light as three halves, then cover and front a byte each.
fn pack_cloud(c: Cloud) -> vec4<u32> {
    let rg = pack2x16float(c.light.rg);
    let b = pack2x16float(vec2<f32>(c.light.b, 0.0));
    let cover = u32(round(clamp(c.light.a, 0.0, 1.0) * 255.0));
    let front = u32(clamp(round(log2(1.0 + max(c.front, 0.0)) * FRONT_SCALE), 0.0, 255.0));
    return vec4<u32>(rg & 0xffffu, rg >> 16u, b & 0xffffu, (cover << 8u) | front);
}

fn unpack_cloud(raw: vec4<u32>) -> Cloud {
    var c: Cloud;
    let rg = unpack2x16float(raw.x | (raw.y << 16u));
    c.light = vec4<f32>(rg, unpack2x16float(raw.z).x, f32(raw.w >> 8u) / 255.0);
    c.front = exp2(f32(raw.w & 255u) / FRONT_SCALE) - 1.0;
    return c;
}

// How much of a surface at camera-relative `rel` has given way to the sky
// behind it: the render distance's fog, which takes terrain toward that
// sky (`detailed_fog` in fog.wgsl) with Improved Fog on. The clouds behind
// show through by the same share, so a hill fading at the edge fades into
// the deck rather than standing pale in front of it. With Improved Fog off
// the fog takes terrain to the horizon's colour, so no cloud shows through.
fn sky_share(rel: vec3<f32>) -> f32 {
    if g.fog_srgb.w <= 0.5 { return 0.0; }
    return distance_fog(fog_distances(rel)) * g.stages.w;
}

// How far the clouds count a surface along `rel` (`depth` its depth): at
// the surface, or past it once the fog has begun to give it up.
fn scene_reach(rel: vec3<f32>, depth: f32) -> f32 {
    if depth <= 0.0 || sky_share(rel) > 0.0 { return 1e9; }
    return length(rel);
}

// The ray of the march's pixel `cell`, through the farthest of the four
// view pixels it covers, so clouds reach behind an edge; the composite
// keeps them off the nearer side. xyz its way, w how far to the scene.
fn march_ray(cell: vec2<i32>, eye: vec3<f32>) -> vec4<f32> {
    let last = vec2<i32>(g.screen.zw) - 1;
    let a = min(cell * 2, last);
    let b = min(cell * 2 + 1, last);
    let depth = min(min(depth_at(a), depth_at(vec2<i32>(b.x, a.y))), min(depth_at(vec2<i32>(a.x, b.y)), depth_at(b)));
    let ray = position_at((vec2<f32>(cell * 2) + 1.0) / g.screen.zw, depth) - eye;
    return vec4<f32>(normalize(ray), scene_reach(ray, depth));
}

// A 2 x 2 order without repeats, for the march's start. It is fixed to the
// view's pixels and the same every frame, and the blurs average it away.
fn stagger(p: vec2<i32>) -> f32 {
    let x = u32(p.x) & 1u;
    let y = u32(p.y) & 1u;
    return (f32(((x ^ y) << 1u) | y) + 0.5) / 4.0;
}

@fragment
fn fs_march(in: Full) -> @location(0) vec4<u32> {
    let cell = vec2<i32>(in.position.xy);
    let eye = eye_at();
    let ray = march_ray(cell, eye);
    let dir = ray.xyz;
    let span = deck_span(eye, dir, ray.w);
    if span.y <= span.x || g.levels.y <= 0.0 { return vec4<u32>(0u); }

    let high = g.levels.y > 1.5;
    var steps = select(24, 40, high);
    if !fancy() { steps /= 2; }
    let taps = select(2, 4, high);
    let octaves = select(2, 3, high);
    let light = cloud_light(dir);
    let lit = any(light.color > vec3<f32>(0.0));
    // Java's cloud colour carries the hour and the weather, so it scales
    // the sky's light on them. Sun and moon light a white cloud: Java's
    // night colour is a dark blue, which would tint the moonlight twice.
    let java = from_srgb(g.cloud_color.rgb);
    let rain = storm();
    // In rain the deck takes the grey of the sky over it.
    let overcast = air_color(vec3<f32>(0.0, 1.0, 0.0));
    let flash = vec3<f32>(0.42, 0.48, 0.68) * g.end_flash.w;
    // Low light catches the undersides, fiery toward the sun and rose away
    // from it, as the box clouds' does.
    let glow = sky_sunset();
    let toward = clamp(0.5 + 0.5 * dot(dir, g.sun.xyz), 0.0, 1.0);
    let fire = mix(vec3<f32>(0.56, 0.20, 0.30), glow.rgb, toward * toward) * (0.35 + 0.9 * toward * toward * toward);
    let dusk = glow.w * smoothstep(-0.36, -0.06, g.sun.y);
    let bolt = g.extra[EXTRA_SKY + 1u].zw;

    // Long spans space their steps out with distance.
    let length_ = span.y - span.x;
    let even = clamp(40.0 / length_, 0.2, 1.0);
    let jitter = stagger(cell);
    var gone = 1.0;
    var gathered = vec3<f32>(0.0);
    var weight = 0.0;
    var mean = 0.0;
    var front = -1.0;
    let n = f32(steps);
    for (var i = 0; i < steps; i++) {
        let x0 = f32(i) / n;
        let x1 = (f32(i) + 1.0) / n;
        let x = (f32(i) + jitter) / n;
        let t = span.x + length_ * x * (even + (1.0 - even) * x);
        let dt = length_ * (x1 - x0) * (even + (1.0 - even) * (x0 + x1));
        let c = cloud_space(eye + dir * t);
        // Java's clouds thin out over the last of their range.
        let edge = t / max(g.fog_ends.y, 1.0);
        let found = cloud_density(c, octaves, t);
        let density = found.x * (1.0 - edge * edge * edge * edge);
        if density <= 0.0 { continue; }
        let sigma = density * EXTINCTION * mix(1.0, 1.4, rain);
        let taken = 1.0 - exp(-sigma * dt);
        // Sky light from above, less low in a cloud and deep inside it.
        let up = found.y * found.y * (3.0 - 2.0 * found.y);
        var source = java * mix(vec3<f32>(0.40, 0.46, 0.58), vec3<f32>(0.90, 0.93, 0.97), up);
        source = mix(source, overcast * (0.45 + 0.50 * up), rain);
        source *= 1.0 - 0.35 * density;
        var depth_l = 0.0;
        if lit {
            depth_l = toward_light(c, light.dir, taps, t);
            // Three orders of scattering (Wrenninge's approximation), and
            // the powder that darkens the rims facing a viewer with the
            // light behind them.
            let scatter = light.phases.x * exp(-depth_l) + 0.5 * light.phases.y * exp(-0.45 * depth_l)
                + 0.25 * light.phases.z * exp(-0.2 * depth_l);
            let powder = 1.0 - 0.6 * light.away * exp(-2.0 * depth_l);
            source += light.color * (scatter * powder * DIRECT);
        }
        if dusk > 0.0 {
            let catches = clamp(0.30 + 0.45 * (1.0 - up) + 0.6 * exp(-0.5 * depth_l), 0.0, 0.9);
            source = mix(source, fire, dusk * catches);
        }
        if g.end_flash.w > 0.0 {
            // A bolt lights the deck from inside, most round itself.
            let near = exp(-length(eye.xz + dir.xz * t - bolt) / 56.0);
            source += flash * (0.25 + 2.2 * near) * (0.4 + 0.6 * density);
        }
        gathered += gone * taken * source;
        weight += gone * taken;
        mean += gone * taken * t;
        if front < 0.0 && gone < 0.9 { front = t - dt; }
        gone *= 1.0 - taken;
        if gone < 0.01 { break; }
    }
    if weight <= 0.0 { return vec4<u32>(0u); }
    var color = gathered / weight;
    let far = mean / weight;
    // Night's deck is a cool shape against the stars.
    color *= mix(vec3<f32>(1.0), vec3<f32>(0.55, 0.78, 1.05), smoothstep(0.1, 0.4, -g.sun.y));
    // Java's clouds let a fifth of the sky through. Night Vision brightens
    // the sky alone, so without its light they would be black there.
    let air = air_color(dir * far);
    color = mix(color, air, 0.2 * g.effects.x);
    // Far clouds sink into the sky behind them.
    let haze = far / 620.0;
    color = root_mix(color, air, 1.0 - exp(-haze * haze));
    // As Blindness or Darkness closes in, Java's flat colour.
    color = mix(from_srgb(g.cloud_color.rgb) * 0.85, color, g.stages.w);
    let cover = 1.0 - gone;
    return pack_cloud(Cloud(vec4<f32>(color * cover, cover), max(select(front, far, front < 0.0), span.x)));
}

// How far the march's ray for `cell` reached into the deck.
fn reach_of(cell: vec2<i32>, eye: vec3<f32>) -> f32 {
    let ray = march_ray(cell, eye);
    return max(deck_span(eye, ray.xyz, ray.w).y, 0.0);
}

// How much a result whose ray reached `theirs` counts for a ray that
// reached `mine`: rays that ended much nearer or farther, on land or in the
// sky, count for little.
fn alike(mine: f32, theirs: f32) -> f32 {
    let off = (mine - theirs) / (0.04 * max(mine, theirs) + 0.5);
    return 1.0 / (1.0 + off * off);
}

// Two passes at half size, across and then down, average the march's
// stagger away as the light shafts' blurs do: three reads, the ends at half
// weight, so each place in the order's period counts alike.
fn blur(cell: vec2<i32>, step: vec2<i32>) -> vec4<u32> {
    let last = vec2<i32>(textureDimensions(packed)) - 1;
    var found: array<Cloud, 3>;
    var any_cloud = false;
    for (var k = 0; k < 3; k++) {
        found[k] = unpack_cloud(textureLoad(packed, clamp(cell + step * (k - 1), vec2<i32>(0), last), 0));
        any_cloud = any_cloud || found[k].light.a > 0.0;
    }
    if !any_cloud { return vec4<u32>(0u); }
    let eye = eye_at();
    let mine = reach_of(cell, eye);
    var light = vec4<f32>(0.0);
    var front = 0.0;
    var fronts = 0.0;
    var total = 0.0;
    for (var k = 0; k < 3; k++) {
        let q = clamp(cell + step * (k - 1), vec2<i32>(0), last);
        let w = select(1.0, 0.5, k != 1) * alike(mine, reach_of(q, eye));
        light += found[k].light * w;
        front += found[k].front * (found[k].light.a * w);
        fronts += found[k].light.a * w;
        total += w;
    }
    return pack_cloud(Cloud(light / total, select(0.0, front / fronts, fronts > 0.0)));
}

@fragment
fn fs_blur_across(in: Full) -> @location(0) vec4<u32> {
    return blur(vec2<i32>(in.position.xy), vec2<i32>(1, 0));
}

@fragment
fn fs_blur_down(in: Full) -> @location(0) vec4<u32> {
    return blur(vec2<i32>(in.position.xy), vec2<i32>(0, 1));
}

// The march at full size: each pixel takes the four half-size results
// round it, as far as their rays reached as far as its own does, and of
// those whose cloud starts beyond its own surface only the share the fog
// has given up to the sky.
@fragment
fn fs_composite(in: Full) -> @location(0) vec4<f32> {
    let pixel = vec2<i32>(in.position.xy);
    let depth = depth_at(pixel);
    let eye = eye_at();
    let ray = position_at((vec2<f32>(pixel) + 0.5) / g.screen.zw, depth) - eye;
    let dir = normalize(ray);
    let scene = select(1e9, length(ray), depth > 0.0);
    let through = select(0.0, sky_share(ray), depth > 0.0);
    let span = deck_span(eye, dir, scene_reach(ray, depth));
    if span.y <= span.x { discard; }
    let reach = span.y;
    let at = (vec2<f32>(pixel) - 0.5) * 0.5;
    let corner = vec2<i32>(floor(at));
    let f = at - floor(at);
    let last = vec2<i32>(textureDimensions(packed)) - 1;
    var sum = vec4<f32>(0.0);
    var total = 0.0;
    for (var k = 0; k < 4; k++) {
        let o = vec2<i32>(k & 1, k >> 1u);
        let q = clamp(corner + o, vec2<i32>(0), last);
        let share = mix(1.0 - f.x, f.x, f32(o.x)) * mix(1.0 - f.y, f.y, f32(o.y));
        let cloud = unpack_cloud(textureLoad(packed, q, 0));
        let w = share * (alike(reach, reach_of(q, eye)) + 1e-3);
        let seen = max(clamp((scene - cloud.front) / max(0.08 * cloud.front, 1.0) + 1.0, 0.0, 1.0), through);
        sum += cloud.light * (w * seen);
        total += w;
    }
    let cloud = sum / max(total, 1e-6);
    if cloud.a <= 0.0 { discard; }
    // The bow forms in the drops in front of the clouds.
    return vec4<f32>(cloud.rgb + rainbow(dir) * cloud.a, cloud.a);
}
