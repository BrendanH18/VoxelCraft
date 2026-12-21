// Rain and snow sheets. Each sheet is one column of falling weather; the
// streaks and flakes are drawn procedurally, on a 16-texel grid so they
// match the blocky art. Detailed Sky draws its own (`detailed_weather`).

struct VsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) seed: f32,
    // x: snow, y: sky light, z: opacity, w: block light
    @location(2) params: vec4<f32>,
    @location(3) dist: vec3<f32>,
    @location(4) rel: vec3<f32>,
    // 1 along the sheet's foot, 0 along its top.
    @location(5) foot: f32,
};

// Every sheet reaches this far above the eye (`HALF_HEIGHT` in app/weather.rs).
const SHEET_TOP: f32 = 14.0;


@vertex
fn vs_main(
    @location(0) pos: vec3<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) seed: f32,
    @location(3) params: vec4<f32>,
) -> VsOut {
    var out: VsOut;
    out.clip = g.view_proj * vec4<f32>(pos, 1.0);
    out.uv = uv;
    out.seed = seed;
    out.params = params;
    out.dist = fog_distances(pos);
    out.rel = pos;
    out.foot = select(0.0, 1.0, pos.y < SHEET_TOP - 0.01);
    return out;
}

fn hash1(x: f32) -> f32 {
    return fract(sin(x * 127.1) * 43758.5453);
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    if g.stages.w >= 1.0 { return detailed_weather(in); }
    if g.stages.w > 0.0 { return weather_between(in, g.stages.w); }
    let drop = java_drop(in);
    if drop.a <= 0.0 { discard; }
    return drop;
}

// Java's streaks and flakes, clear where none falls.
fn java_drop(in: VsOut) -> vec4<f32> {
    let t = g.sun.w;
    let snow = in.params.x > 0.5;
    // Four lanes of drops per sheet, each with its own speed and phase.
    let lanes = 4.0;
    let lane = floor(in.uv.x * lanes);
    let h = hash1(in.seed * 13.7 + lane * 3.1);
    // Texel position within the lane (16 texels per block, 4 per lane).
    let tx = floor(fract(in.uv.x * lanes) * 4.0);
    var alpha = 0.0;
    var color = vec3<f32>(0.0);
    if snow {
        // Flakes drift down slowly and sway from side to side.
        let fall = in.uv.y + t * (1.2 + h * 0.6) + h * 9.0;
        let cell = floor(fall * 2.0);
        let ch = hash1(cell * 7.3 + in.seed + lane * 11.0);
        let sway = floor((sin(t * 1.5 + ch * 6.28) * 0.5 + 0.5) * 3.0);
        let ty = floor(fract(fall * 2.0) * 8.0);
        if ch > 0.65 && tx == sway && ty == 3.0 {
            alpha = 0.9;
            color = vec3<f32>(0.95, 0.97, 1.0);
        }
    } else {
        // Thin streaks falling fast, on a 64-texel grid across the sheet as
        // Java's rain texture is (v0.18 Track 8: the old 16-texel streaks
        // were four times as wide and crowded the view near the camera).
        let rain_lanes = 8.0;
        let rain_lane = floor(in.uv.x * rain_lanes);
        let rh = hash1(in.seed * 13.7 + rain_lane * 3.1);
        let rx = floor(fract(in.uv.x * rain_lanes) * 8.0);
        let fall = (in.uv.y + t * (11.0 + rh * 4.0)) * 0.75 + rh * 7.0;
        let cell = floor(fall);
        let ch = hash1(cell * 5.9 + in.seed + rain_lane * 17.0);
        let ty = fract(fall);
        if ch > 0.5 && rx == floor(fract(ch * 7.0) * 8.0) && ty < 0.22 {
            alpha = 0.6 * (1.0 - ty / 0.22 * 0.5);
            color = vec3<f32>(0.62, 0.7, 0.85);
        }
    }
    // Thin out right in front of the eyes.
    alpha *= smoothstep(0.8, 3.0, in.dist.x);
    if alpha <= 0.0 {
        return vec4<f32>(0.0);
    }
    // v1.0 R15b: the column's lightmap colour (`WeatherEffectRenderer`'s
    // light coordinates through `sample_lightmap`), converted once for the
    // sRGB target.
    let light = from_srgb(sample_lightmap(in.params.w * 15.0, in.params.y * 15.0));
    var c = pow(color, vec3<f32>(2.2)) * light;
    c = object_fog(c, in.dist, in.rel);
    return vec4<f32>(c, alpha * in.params.z);
}

// The clock's whole turns per hour nearest to `rate` turns a second, so
// nothing jumps when the clock wraps.
fn steady(rate: f32) -> f32 {
    return round(rate * 3600.0) / 3600.0;
}

// Which of the things that pass in an hour at a `steady` rate this one is,
// so the one in view as the clock wraps stays the same.
fn of_hour(count: f32, rate: f32) -> f32 {
    let hour = round(rate * 3600.0);
    return count - hour * floor(count / hour);
}

// Interpolating the seed leaves it a hair off from pixel to pixel, and the
// hash makes that into noise. Seeds are tenths (app/weather.rs).
fn seed_of(in: VsOut) -> f32 {
    return round(in.seed * 10.0) * 0.1;
}

fn detailed_weather(in: VsOut) -> vec4<f32> {
    let drop = detailed_drop(in);
    if drop.a <= 0.0 { discard; }
    return drop;
}

// Partway through a Blindness or Darkness fade, while Detailed Sky's share
// is between 0 and 1, the two looks cross-fade rather than swap (T4).
fn weather_between(in: VsOut, share: f32) -> vec4<f32> {
    let java = java_drop(in);
    let detailed = detailed_drop(in);
    let alpha = mix(java.a, detailed.a, share);
    if alpha <= 0.0 { discard; }
    return vec4<f32>(mix(java.rgb * java.a, detailed.rgb * detailed.a, share) / alpha, alpha);
}

// Detailed Sky's rain and snow, clear where none falls.
fn detailed_drop(in: VsOut) -> vec4<f32> {
    let near = smoothstep(0.7, 2.6, in.dist.x);
    var drop: vec2<f32>;
    if in.params.x > 0.5 {
        drop = snowfall(in);
    } else {
        drop = rainfall(in);
    }
    var alpha = drop.x * near * in.params.z;
    if alpha <= 0.002 { return vec4<f32>(0.0); }
    // Water and ice show the sky they bend toward the eye, so they take its
    // colour, brighter against the sun. Lamps light them too.
    let view = normalize(in.rel);
    let sky = air_color(normalize(vec3<f32>(view.x, abs(view.y) * 0.5 + 0.35, view.z)));
    let light = from_srgb(sample_lightmap(in.params.w * 15.0, in.params.y * 15.0));
    let lamp = from_srgb(sample_lightmap(in.params.w * 15.0, 0.0));
    let open = in.params.y * in.params.y;
    var c: vec3<f32>;
    if in.params.x > 0.5 {
        c = vec3<f32>(0.86, 0.90, 0.97) * mix(light, max(light, sky * 1.35 + 0.03), open);
    } else {
        c = rain_color(view, in.params.y, lamp, light);
    }
    c *= drop.y;
    return vec4<f32>(object_fog(c, in.dist, in.rel), alpha);
}

// Coverage and brightness of rain here: two curtains of streaks in one
// sheet, the second finer and fainter, and a splash where drops land.
fn rainfall(in: VsOut) -> vec2<f32> {
    let t = g.sun.w;
    var best = vec2<f32>(0.0);
    for (var layer = 0; layer < 2; layer++) {
        let back = f32(layer);
        let lanes = 7.0 + 4.0 * back;
        let x = in.uv.x * lanes;
        let lane = floor(x);
        let h = hash1(seed_of(in) * 13.7 + lane * 3.1 + back * 41.0);
        // One drop per stretch of a lane, each with its own place, length
        // and brightness.
        let stretch = 1.7 + 1.5 * h;
        let speed = steady((12.0 + 5.0 * h - 2.5 * back) / stretch);
        let fall = in.uv.y / stretch + t * speed + h * 7.0;
        let cell = of_hour(floor(fall), speed);
        let k = hash1(fract(cell * 0.0137) * 431.0 + seed_of(in) + lane * 17.0 + back * 5.0);
        if k < 0.34 { continue; }
        let column = floor(fract(k * 7.0) * 9.0);
        let width = 9.0 - 2.0 * back;
        if floor(fract(x) * width) != min(column, width - 1.0) { continue; }
        // 0 at the drop's head, 1 at the end of its tail.
        let length = (0.22 + 0.62 * fract(k * 23.0)) * (1.0 - 0.25 * back);
        let tail = fract(fall) * stretch / length;
        if tail >= 1.0 { continue; }
        let body = (1.0 - tail) * (0.35 + 0.65 * smoothstep(0.0, 0.10, tail));
        let cover = body * mix(0.62, 0.34, back) * (0.6 + 0.4 * fract(k * 51.0));
        if cover > best.x { best = vec2<f32>(cover, 1.0 + 0.5 * (1.0 - tail)); }
    }
    let crown = splash(in);
    return select(best, crown, crown.x > best.x);
}

// A crown of drops thrown up where rain meets the ground, on the art's 16
// texels to a block.
fn splash(in: VsOut) -> vec2<f32> {
    if in.foot < 0.5 { return vec2<f32>(0.0); }
    let height = (SHEET_TOP - in.rel.y) * (1.0 - in.foot) / in.foot;
    // A foot off the block grid is only the edge of what is drawn.
    let ground = in.uv.y - height;
    if height > 0.36 || abs(ground - round(ground)) > 0.02 { return vec2<f32>(0.0); }
    let side = floor(in.uv.x * 2.0);
    let rate = steady(1.2 + 1.1 * hash1(seed_of(in) * 3.1 + side));
    let clock = g.sun.w * rate + seed_of(in) + 0.37 * side;
    let drop = hash1(fract(of_hour(floor(clock), rate) * 0.6180340) * 97.0 + seed_of(in) * 5.7 + side * 9.0);
    let life = fract(clock) / 0.55;
    if drop < 0.25 || life >= 1.0 { return vec2<f32>(0.0); }
    let texel = floor(vec2<f32>(fract(in.uv.x * 2.0) * 8.0, height * 16.0));
    let out = abs(texel.x - 2.0 - floor(drop * 4.0));
    let arc = floor(16.0 * life * (1.0 - life) * (0.5 + 0.8 * drop));
    let thrown = out == 1.0 + floor(life * 2.0) && texel.y == arc;
    let jet = out == 0.0 && texel.y <= 2.0 - floor(life * 8.0);
    if !thrown && !jet { return vec2<f32>(0.0); }
    return vec2<f32>(0.75 - 0.45 * life, 1.45);
}

// Coverage and brightness of snow here: near and far flakes, each swinging
// on its own slow drift.
fn snowfall(in: VsOut) -> vec2<f32> {
    let turn = 6.2831853;
    let t = g.sun.w;
    var cover = 0.0;
    for (var layer = 0; layer < 2; layer++) {
        let back = f32(layer);
        let lanes = 3.0 + 2.0 * back;
        let x = in.uv.x * lanes;
        let lane = floor(x);
        let h = hash1(seed_of(in) * 11.3 + lane * 5.3 + back * 29.0);
        let stretch = 0.65 + 0.55 * h;
        let speed = steady((1.0 + 0.7 * h - 0.25 * back) / stretch);
        let fall = in.uv.y / stretch + t * speed + h * 9.0;
        let cell = of_hour(floor(fall), speed);
        let k = hash1(fract(cell * 0.0171) * 389.0 + seed_of(in) + lane * 11.0 + back * 3.0);
        if k < 0.38 { continue; }
        let a = fract(k * 13.0);
        let b = fract(k * 57.0);
        let sway = 0.20 * sin(turn * (t * steady(0.16 + 0.18 * a) + b)) + 0.07 * sin(turn * (t * steady(0.5 + 0.3 * b) + a));
        let offset = (vec2<f32>(fract(x), fract(fall)) - vec2<f32>(0.5 + sway, 0.35 + 0.3 * a)) * vec2<f32>(1.0 / lanes, stretch);
        let size = mix(0.018, 0.042, b * b) * (1.0 - 0.3 * back);
        let flake = 1.0 - smoothstep(size * 0.7, size * 1.25, max(abs(offset.x), abs(offset.y)));
        cover = max(cover, flake * mix(0.95, 0.6, back));
    }
    return vec2<f32>(cover, 1.0);
}
