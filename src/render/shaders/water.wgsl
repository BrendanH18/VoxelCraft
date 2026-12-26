
// A premultiplied, overscanned terrain reflection. Empty pixels let the
// analytic sky and its sun glint through. Only actual banks cover them.
@group(0) @binding(4) var mirror_image: texture_2d<f32>;

fn bank(in: VsOut, texel: vec4<f32>) -> vec4<f32> {
    if in.rel.y < g.water.x - 0.006 { discard; }
    let mirrored = vec3<f32>(in.rel.x, 2.0 * g.water.x - in.rel.y, in.rel.z);
    let haze = fog_value(fog_distances(mirrored));
    let cover = 1.0 - smoothstep(72.0, 96.0, length(in.rel));
    let rgb = apply_tint(texel.rgb, in.tint) * lighting(in);
    if g.stages.w > 0.0 {
        // Detailed Sky's air depends on the direction. The reflected ray
        // goes up from the water to the bank.
        let ray = vec3<f32>(mirrored.x, -mirrored.y, mirrored.z);
        return vec4<f32>(apply_fog(rgb, fog_distances(mirrored), ray) * cover, cover);
    }
    return vec4<f32>(mix(rgb, g.fog_color.rgb, haze) * cover, cover);
}

@fragment
fn fs_mirror_solid(in: VsOut) -> @location(0) vec4<f32> {
    return bank(in, sample_opaque(in).color);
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

// ---------------------------------------------------------------------
// Water Detail (g.detail.z): the surface of still and flowing water from
// above and below, and falls. Every other translucent face, and the sides
// of water that no fall or step makes, keep the older blend in chunk.wgsl.

// A source's surface lies 2/16 under its cell's top.
fn still_water(in: VsOut) -> bool {
    return abs(fract(in.local.y) - 0.875) < 0.02;
}

// The slope of one sine wave. `cycles` fit the 128-block wrap of the
// camera's position and `turns` the hour the clock wraps at, so both have
// to be whole numbers.
fn swell(p: vec2<f32>, cycles: vec2<f32>, turns: f32) -> vec2<f32> {
    let phase = dot(p, cycles / 128.0) + fract(g.sun.w * turns / 3600.0);
    return normalize(cycles) * cos(fract(phase) * TAU);
}

// How much of a wave of this length survives at `footprint` blocks a pixel.
fn resolved(length: f32, footprint: f32) -> f32 {
    return 1.0 - smoothstep(0.04 * length, 0.50 * length, footprint);
}

struct Waves {
    slope: vec2<f32>,
    // Slope lost to distance. It widens the highlight instead.
    rough: f32,
};

// Long waves first. Each bends the ones after it, so no two patches match.
// `open` runs from 0 in a pool to 1 at sea, `rain` from 0 to 1.
fn waves_at(p: vec2<f32>, footprint: f32, open: f32, rain: f32) -> Waves {
    let calm = 0.45 + 0.55 * open + 0.25 * rain;
    var w = Waves(vec2<f32>(0.0), 0.0);
    let long = 0.052 * (0.35 + 0.9 * open) * swell(p, vec2<f32>(9.0, 4.0), 560.0);
    let cross = 0.044 * (0.45 + 0.7 * open) * swell(p, vec2<f32>(-7.0, 15.0), 690.0);
    let broad = long + cross;
    w.slope = long * resolved(13.0, footprint) + cross * resolved(7.7, footprint);
    let q = p + broad * 9.0;
    let a = 0.040 * calm;
    let b = 0.034 * calm;
    let c = 0.030 * calm * (1.0 + rain);
    let ka = resolved(4.6, footprint);
    let kb = resolved(2.6, footprint);
    let kc = resolved(1.5, footprint);
    w.slope += a * ka * swell(q, vec2<f32>(25.0, 13.0), 1010.0);
    w.slope += b * kb * swell(q, vec2<f32>(-19.0, -45.0), 1370.0);
    w.slope += c * kc * swell(q, vec2<f32>(-74.0, 43.0), 1790.0);
    var lost = a * (1.0 - ka) + b * (1.0 - kb) + c * (1.0 - kc);
    if g.detail.z > 1.5 {
        let d = 0.026 * calm * (1.0 + rain);
        let kd = resolved(1.0, footprint);
        w.slope += d * kd * swell(q + w.slope * 2.0, vec2<f32>(101.0, 78.0), 2210.0);
        lost += d * (1.0 - kd);
    }
    w.rough = lost;
    return w;
}

// mesh.rs `fluid_data`: a water or lava face's flow and falls. A top has
// the direction it flows in (bits 0-2, eighths of a turn from +x toward
// +z), whether it flows, and on which sides a fall lands beside it. A side
// has whether a fall passes it, whether it rises out of lower water (a
// step, or the cell a fall lands in) and whether its fall reaches water
// just below it.
const FLUID_FLOWS: u32 = 8u;
const FLUID_FALL: u32 = 16u;
const FLUID_STEP: u32 = 32u;
const FLUID_LANDS: u32 = 128u;

fn fluid_data(in: VsOut) -> u32 {
    return (u32(in.variant.w) >> 10u) & 255u;
}

// The way a top flows as whole steps on x and z, (1, 0), (1, 1) and so on.
fn flow_steps(data: u32) -> vec2<f32> {
    let angle = f32(data & 7u) * 0.7853982;
    return round(vec2<f32>(cos(angle), sin(angle)) * 1.2);
}

// A wave that runs down a flow along `a` (whole steps): `c` cycles in 128
// blocks along and across it, fewer on a diagonal, at about `speed` blocks
// a second. Its cycles and turns stay whole numbers, as `swell` needs.
fn downstream(p: vec2<f32>, a: vec2<f32>, c: vec2<f32>, speed: f32) -> vec2<f32> {
    let k = round(c * select(1.0, 0.70710678, a.x * a.y != 0.0));
    let cycles = k.x * a + k.y * vec2<f32>(-a.y, a.x);
    return swell(p, cycles, -round(speed * 28.125 * length(cycles)));
}

// A flowing surface: rolls across the stream and ripples on them, all
// running downstream, faster the shorter they are.
fn flow_waves(p: vec2<f32>, a: vec2<f32>, footprint: f32, rain: f32) -> Waves {
    var w = Waves(vec2<f32>(0.0), 0.0);
    let roll = 0.060 * downstream(p, a, vec2<f32>(40.0, 6.0), 1.2);
    let q = p + roll * 5.0;
    let a1 = 0.050;
    let a2 = 0.040 * (1.0 + 0.5 * rain);
    let k0 = resolved(3.2, footprint);
    let k1 = resolved(1.8, footprint);
    let k2 = resolved(1.1, footprint);
    w.slope = roll * k0;
    w.slope += a1 * k1 * downstream(q, a, vec2<f32>(71.0, -18.0), 1.6);
    w.slope += a2 * k2 * downstream(q, a, vec2<f32>(113.0, 37.0), 2.0);
    var lost = 0.060 * (1.0 - k0) + a1 * (1.0 - k1) + a2 * (1.0 - k2);
    if g.detail.z > 1.5 {
        let a3 = 0.030;
        let k3 = resolved(0.7, footprint);
        w.slope += a3 * k3 * downstream(q + w.slope * 2.0, a, vec2<f32>(178.0, -51.0), 2.4);
        lost += a3 * (1.0 - k3);
    }
    w.rough = lost;
    return w;
}

// The texel `t` (whole texels) less multiples of the camera's wrap.
fn texel_key(t: vec2<f32>) -> vec2<f32> {
    return t - 2048.0 * floor(t / 2048.0);
}

// Foam on a flowing top, a texel wide: dashes run downstream in some of the
// rows along the flow, 24 texels a second. Rows and dashes wrap with the
// camera (2048 texels) and the clock (1350 dashes of 64 texels an hour).
fn flow_foam(p: vec2<f32>, a: vec2<f32>) -> f32 {
    let t = floor(p * 16.0);
    let along = dot(t, a);
    let row = texel_key(vec2<f32>(dot(t, vec2<f32>(-a.y, a.x)), 0.0)).x;
    let h = hash2(vec2<f32>(row, 7.0));
    let shift = floor(fract(g.sun.w * 0.375) * 64.0);
    let m = along - shift + floor(h * 64.0);
    let run = m - 64.0 * floor(m / 64.0);
    return select(0.0, 1.0, hash2(vec2<f32>(row, 3.0)) < 0.2 && run < 2.0 + floor(5.0 * fract(h * 7.0)));
}

// Where a fall lands beside a top (bits 4-7 for +x, -x, +z and -z), the
// water churns: foam thick by the middle of that edge, broken a block out
// and rounded at the sides. Each texel boils up and bursts four times a
// second, in a round of 16 seconds that the clock's hour holds 225 times.
fn landing_foam(data: u32, p: vec2<f32>, footprint: f32) -> f32 {
    let f = fract(p);
    var near = 2.0;
    if (data & 16u) != 0u { near = min(near, landing_reach(1.0 - f.x, f.y)); }
    if (data & 32u) != 0u { near = min(near, landing_reach(f.x, f.y)); }
    if (data & 64u) != 0u { near = min(near, landing_reach(1.0 - f.y, f.x)); }
    if (data & 128u) != 0u { near = min(near, landing_reach(f.y, f.x)); }
    if near > 1.5 { return 0.0; }
    let share = 0.8 * (1.0 - smoothstep(0.05, 0.9, near));
    let key = texel_key(floor(p * 16.0));
    let churn = hash2(key + vec2<f32>((floor(g.sun.w * 4.0) % 64.0) * 0.37, 5.0));
    let dots = select(0.0, 1.0, churn < share);
    return mix(dots, share, smoothstep(0.025, 0.06, footprint)) * (1.0 - 0.3 * near);
}

// Blocks from the middle part of an edge, `out` from it and `along` it.
fn landing_reach(out: f32, along: f32) -> f32 {
    return length(vec2<f32>(out, max(abs(along - 0.5) - 0.3, 0.0) * 1.2));
}

// How far a fluid face's texture has moved, in whole texels of its UV (the
// texture repeats every block, so the shift wraps without a seam). Water
// runs 0.75 blocks a second along a flowing top (2700 blocks an hour, 1909
// on each axis of a diagonal) and falls 2 blocks a second; lava drifts
// 0.07 along a top and 0.44 down a fall, as its plates do (lava.wgsl).
fn fluid_shift(in: VsOut, data: u32) -> vec2<f32> {
    let lava = in.layer == 46u;
    if in.normal.y > 0.5 {
        if (data & FLUID_FLOWS) == 0u { return vec2<f32>(0.0); }
        let a = flow_steps(data);
        let turns = select(select(2700.0, 1909.0, a.x * a.y != 0.0), 256.0, lava);
        return -a * floor(fract(g.sun.w * turns / 3600.0) * 16.0) / 16.0;
    }
    if (data & FLUID_FALL) == 0u { return vec2<f32>(0.0); }
    let turns = select(7200.0, 1600.0, lava);
    return vec2<f32>(0.0, -floor(fract(g.sun.w * turns / 3600.0) * 16.0) / 16.0);
}

// The side of a fall (FLUID_FALL) or of a step down into lower water
// (FLUID_STEP), over the older blend's colour `base` and alpha. White water
// streaks down some texel columns at 2 to 4 blocks a second, and the water
// foams where the fall lands: the top of a face that rises out of the pool
// it lands in (the rest is under the pool's surface) and the lowest part
// of one just above it. A step only catches the light a little.
fn falling_water(in: VsOut, base: vec3<f32>, alpha: f32, data: u32) -> vec4<f32> {
    let dist = fog_distances(in.rel);
    let view = normalize(in.rel - eye_at());
    let footprint = dist.x * g.effects.w / max(abs(dot(view, in.normal)), 0.05);
    let o = vec2<f32>(vec2<i32>(in.variant.x, in.variant.z) & vec2<i32>(127));
    let across = dot(o + in.local.xz, vec2<f32>(-in.normal.z, in.normal.x));
    let height = f32(in.variant.y) + in.local.y;
    // Whole texels, the columns less multiples of the camera's wrap.
    let column = texel_key(vec2<f32>(floor(across * 16.0), 0.0)).x;
    let row = floor(height * 16.0);
    let h = hash2(vec2<f32>(column, 11.0));
    let near = 1.0 - smoothstep(0.03, 0.08, footprint);
    let fall = (data & FLUID_FALL) != 0u;
    let step = (data & FLUID_STEP) != 0u;
    // The part of a face rising out of a pool that is over its surface.
    let rise = fract(height - 1e-4);
    let above = select(1.0, smoothstep(0.70, 0.80, rise), fall && step);

    // A third of the columns at each speed: 32, 48 or 64 texels a second,
    // round a period of 32 texels, so 3600, 5400 or 7200 an hour.
    var streak = 0.0;
    var sheet = 1.0;
    if fall {
        let speed = 1.0 + 0.5 * floor(h * 3.0);
        let shift = floor(fract(g.sun.w * speed) * 32.0);
        let m = row + shift + floor(fract(h * 13.0) * 32.0);
        let run = m - 32.0 * floor(m / 32.0);
        let long = 3.0 + floor(fract(h * 7.0) * 6.0);
        let lit = select(0.0, 1.0, fract(h * 29.0) < 0.5 && run < long);
        streak = mix(lit, 0.14, 1.0 - near) * above;
        // Each column is a slightly different sheet of water.
        sheet = mix(0.93 + 0.14 * fract(h * 5.0), 1.0, 1.0 - near);
    }

    var foot = select(0.0, 0.85 * above, fall && step);
    if (data & FLUID_LANDS) != 0u {
        foot = max(foot, 0.75 * (1.0 - smoothstep(0.0, 0.7, rise)));
    }
    var foam = 0.0;
    if foot > 0.0 {
        // Each texel boils up and bursts six times a second, in a round of
        // 12 seconds that the clock's hour holds 300 times. Too small to
        // see, the bursts are a paler, even froth.
        let beat = floor(g.sun.w * 6.0) % 72.0;
        let churn = hash2(vec2<f32>(column, row - 1024.0 * floor(row / 1024.0)) * 0.37 + vec2<f32>(beat * 0.61, 2.0));
        foam = mix(select(0.0, 1.0, churn < foot), foot * 0.7, 1.0 - near) * 0.85;
    }
    if step && !fall { sheet *= 1.08; }
    // Foam scatters more light than the side's shade gives water.
    let white = vec3<f32>(0.92, 1.0, 1.06) * lighting(in);
    var color = mix(base * sheet, white, max(streak * 0.45, foam));
    let cover = mix(alpha, 0.94, max(streak * 0.55, foam));
    return vec4<f32>(color, cover);
}

// Rings from raindrops on a one-block grid: one drop at a time in each
// cell, a new place for each. The clock's hour holds 4000 drops, so the one
// that falls as it wraps keeps its place. xy is the slope and z the bright
// lip of the ring.
fn rain_rings(p: vec2<f32>, salt: f32) -> vec3<f32> {
    let cell = floor(p);
    let key = cell - 128.0 * floor(cell / 128.0);
    let h = hash2(key + salt);
    let clock = g.sun.w / 0.9 + h;
    let drop = floor(clock) % 4000.0;
    let age = fract(clock);
    let place = 0.36 + 0.28 * vec2<f32>(hash2(key + salt + drop * 0.37), hash2(key.yx + salt + drop * 0.73));
    let d = p - cell - place;
    let r = length(d);
    let band = (r - 0.04 - 0.30 * age) * 16.0;
    let fade = (1.0 - age) * (1.0 - age);
    let slope = sin(band) * exp(-0.5 * band * band) * fade;
    // Every other drop leaves a lip, once its ring is wider than a texel.
    let seen = step(0.5, hash2(key.yx + salt + drop * 0.53)) * smoothstep(0.1, 0.25, age);
    return vec3<f32>(d / max(r, 0.02) * slope, step(abs(band), 0.5) * fade * seen);
}

// Whether solid ground fills the cell past an edge, looked up in the depth
// image. `q` is a point just inside that cell at the height of its top.
// The eye sees it through whatever is drawn there, so the nearest thing on
// that line has to lie in the cell too.
fn bank_at(q: vec3<f32>, cell: vec2<f32>) -> bool {
    let clip = g.view_proj * vec4<f32>(q, 1.0);
    if clip.w < 0.05 { return false; }
    let uv = clip.xy / clip.w * vec2<f32>(0.5, -0.5) + 0.5;
    if any(uv < vec2<f32>(0.0)) || any(uv > vec2<f32>(1.0)) { return false; }
    let depth = depth_at(vec2<i32>(uv * g.screen.zw));
    // Both lie on one line from the eye, so their depths give the ratio.
    let s = clip.z / max(clip.w * depth, 1e-9);
    if s > 1.0 { return false; }
    let hit = mix(eye_at(), q, s);
    return all(hit.xz > cell - 0.02) && all(hit.xz < cell + 1.02) && hit.y > q.y - 0.12;
}

// 0 to 1: foam against a bank or post. The texel at its edge is solid and
// the one or two after it are broken. The lap comes and goes slowly.
fn foam_at(in: VsOut, texel: vec2<f32>, footprint: f32) -> f32 {
    let cell = floor(texel);
    let f = texel - cell;
    // Whole texels to the nearest edge on each axis, from 0.
    let away = floor(min(f, 1.0 - f) * 16.0);
    let lap = 0.5 + 0.5 * sin(fract(g.sun.w * 600.0 / 3600.0 + dot(texel, vec2<f32>(39.0, 31.0) / 128.0)) * TAU);
    let width = 1.0 + 2.0 * lap;
    if min(away.x, away.y) >= width { return 0.0; }
    let base = cell - g.environment.zw;
    let side = select(vec2<f32>(1.0), vec2<f32>(-1.0), f < vec2<f32>(0.5));
    var edge = 16.0;
    if away.x < width {
        let q = vec3<f32>(base.x + select(1.06, -0.06, side.x < 0.0), in.rel.y + 0.06, in.rel.z);
        if bank_at(q, base + vec2<f32>(side.x, 0.0)) { edge = away.x; }
    }
    if away.y < min(width, edge) {
        let q = vec3<f32>(in.rel.x, in.rel.y + 0.06, base.y + select(1.06, -0.06, side.y < 0.0));
        if bank_at(q, base + vec2<f32>(0.0, side.y)) { edge = away.y; }
    }
    if edge >= width { return 0.0; }
    // How many texels of each row hold foam. Where texels get smaller than
    // a pixel, show that share of it instead of single dots.
    let share = clamp((width - edge) / 2.2, 0.0, 1.0) * select(0.75, 1.0, edge < 0.5);
    let key = floor(texel * 16.0) - 2048.0 * floor(texel / 128.0);
    let dots = select(0.0, 1.0, hash2(key) < share);
    return mix(dots, share, smoothstep(0.025, 0.06, footprint)) * (1.0 - 0.22 * edge);
}

// The opaque world behind the surface along a bent ray.
struct Beyond {
    color: vec3<f32>,
    at: vec3<f32>,
    // Blocks of water (or air, from below) behind the surface.
    length: f32,
    open: bool,
};

fn beyond_at(pixel: vec2<i32>) -> vec4<f32> {
    let uv = (vec2<f32>(pixel) + 0.5) / g.screen.zw;
    let depth = depth_at(pixel);
    return vec4<f32>(position_at(uv, depth), depth);
}

// Follow the ray to the far side the straight view gives, and see what is
// drawn there. Anything nearer than the surface, or on the surface's own
// side of the waterline, would leave a halo, so take less of the bend.
fn see_beyond(in: VsOut, view: vec3<f32>, bent: vec3<f32>, below: bool) -> Beyond {
    let size = g.screen.zw;
    let here = vec2<i32>(in.clip.xy);
    let straight = beyond_at(here);
    let far = straight.w <= 0.0;
    let reach = select(min(length(straight.xyz - in.rel), 10.0), 10.0, far);
    let tries = select(1, 2, g.detail.z > 1.5);
    var at = straight;
    var pixel = here;
    for (var i = 0; i < tries; i++) {
        let ray = mix(view, bent, select(1.0, 0.5, i == 1));
        let clip = g.view_proj * vec4<f32>(in.rel + ray * reach, 1.0);
        let uv = clip.xy / max(clip.w, 0.05) * vec2<f32>(0.5, -0.5) + 0.5;
        // Nothing is known past the picture's border. Squeeze the bend
        // toward it, since a clamp would smear the last row.
        let start = (vec2<f32>(here) + 0.5) / size;
        let room = min(start, 1.0 - start);
        let want = clamp(uv - start, vec2<f32>(-0.07), vec2<f32>(0.07));
        let shift = want * room / (room + abs(want));
        let p = vec2<i32>((start + shift) * size);
        let found = beyond_at(p);
        let behind = found.w < in.clip.z * 0.9998;
        let rise = (found.y - in.rel.y) * select(-1.0, 1.0, below);
        let side = rise > -0.02;
        if behind && (found.w <= 0.0 || side) {
            at = found;
            pixel = p;
            break;
        }
    }
    let open = at.w <= 0.0;
    let length = select(length(at.xyz - in.rel), 64.0, open);
    return Beyond(scene_color((vec2<f32>(pixel) + 0.5) / size), at.xyz, length, open);
}

// A short search through the depth image for what the mirror lacks: actors,
// banks past its reach and pools on another level. rgb and how sure.
fn traced(rel: vec3<f32>, dir: vec3<f32>) -> vec4<f32> {
    let start = g.view_proj * vec4<f32>(rel, 1.0);
    let step = g.view_proj * vec4<f32>(dir, 0.0);
    var near = 0.0;
    var t = 0.35;
    for (var i = 0; i < 14; i++) {
        let c = start + step * t;
        if c.w < 0.05 { break; }
        let ndc = c.xy / c.w;
        if max(abs(ndc.x), abs(ndc.y)) > 1.0 { break; }
        let z = c.z / c.w;
        let d = depth_at(vec2<i32>((ndc * vec2<f32>(0.5, -0.5) + 0.5) * g.screen.zw));
        if d > z {
            var lo = near;
            var hi = t;
            for (var k = 0; k < 4; k++) {
                let mid = 0.5 * (lo + hi);
                let m = start + step * mid;
                let uv = m.xy / m.w * vec2<f32>(0.5, -0.5) + 0.5;
                if depth_at(vec2<i32>(uv * g.screen.zw)) > m.z / m.w { hi = mid; } else { lo = mid; }
            }
            let m = start + step * hi;
            let end = m.xy / m.w;
            let uv = end * vec2<f32>(0.5, -0.5) + 0.5;
            let depth = depth_at(vec2<i32>(uv * g.screen.zw));
            // A thin thing in front hides what is behind it: not a hit.
            let gap = m.w * (1.0 - m.z / (m.w * depth));
            let hit = mix(eye_at(), rel + dir * hi, m.z / (m.w * depth));
            if depth <= 0.0 || gap > 0.6 + 0.12 * hi || hit.y < rel.y + 0.02 { return vec4<f32>(0.0); }
            let edge = 1.0 - smoothstep(0.75, 1.0, max(abs(end.x), abs(end.y)));
            let fade = edge * (1.0 - smoothstep(40.0, 80.0, hi));
            return vec4<f32>(scene_color(uv), fade);
        }
        near = t;
        t = t * 1.42 + 0.3;
    }
    return vec4<f32>(0.0);
}

// The sky's reflection: Java's gradient with its glow at sunrise and sunset.
// Detailed Sky's colour has the glow in it already.
fn mirrored_sky(dir: vec3<f32>) -> vec3<f32> {
    let color = sky_at(dir);
    let glow = g.sunrise.w * (1.0 - g.stages.w);
    if glow <= 0.0 { return color; }
    let flat = normalize(vec3<f32>(dir.x, 1e-4, dir.z));
    let toward = max(dot(flat, normalize(vec3<f32>(g.sun.x, 0.0, g.sun.z + 1e-5))), 0.0);
    let horizon = 1.0 - smoothstep(0.0, 0.45, abs(dir.y));
    return srgb_mix(color, g.sunrise.rgb, glow * toward * toward * toward * horizon);
}

// Colour and alpha for the blend. The surface is opaque over the bent view
// of the world below it. Stained glass, ice and falls behind it are only in
// the image being drawn, so let that image through by `keep` and take the
// straight opaque world back out of it. With nothing translucent behind,
// the two cancel exactly and only the bent view remains. Less of it comes
// through where the straight view is the brighter one: the difference can't
// go below black, and some drivers would clamp it there.
fn over_scene(in: VsOut, color: vec3<f32>, keep: f32) -> vec4<f32> {
    let straight = scene_color(in.clip.xy / g.screen.zw);
    let most = color / max(straight, vec3<f32>(1e-4));
    let k = clamp(min(keep, min(most.r, min(most.g, most.b))), 0.0, 0.9);
    return vec4<f32>(max(color - k * straight, vec3<f32>(0.0)) / (1.0 - k), 1.0 - k);
}

// `mean` is the average of the water texture, whatever pack it is from.
fn detailed_water(in: VsOut, texel: vec3<f32>, mean: vec3<f32>) -> vec4<f32> {
    let high = g.detail.z > 1.5;
    // `in.dist` is blended between the corners of a quad up to a section
    // wide, which is far off for an eye close over it.
    let dist = fog_distances(in.rel);
    let ray = in.rel - eye_at();
    let view = ray / max(length(ray), 1e-3);
    let below = ray.y > 0.0;
    let footprint = dist.x * g.effects.w / max(abs(view.y), 0.03);
    let p = (floor((in.rel.xz + g.environment.zw) * 16.0) + 0.5) / 16.0;
    let outdoors = smoothstep(0.80, 0.98, in.light.x) * select(1.0, 0.0, g.environment.x > 0.5);
    let rain = g.params.w * outdoors;
    let open = clamp(g.water.w - 1.0, 0.0, 1.0);
    // A flowing top's waves run downstream.
    let data = fluid_data(in);
    let flows = (data & FLUID_FLOWS) != 0u;
    let a = flow_steps(data);

    var waves = waves_at(p, footprint, open, rain);
    if flows { waves = flow_waves(p, a, footprint, rain); }
    var lip = 0.0;
    if rain > 0.01 && footprint < 0.12 {
        var rings = rain_rings(p, 0.0) + rain_rings(p + 0.5, 31.0);
        if high { rings += rain_rings(p + vec2<f32>(0.25, 0.75), 67.0); }
        rings *= rain * (1.0 - smoothstep(0.03, 0.12, footprint));
        waves.slope += rings.xy * 0.55;
        lip = min(rings.z, 1.0);
    }
    let up = vec3<f32>(0.0, 1.0, 0.0);
    let normal = normalize(vec3<f32>(-waves.slope.x, 1.0, -waves.slope.y));

    let direct = sunlight(in.rel, in.normal, in.light.x, in.light.y);
    let light = base_lighting(in) * direct;
    // Water scatters the light's strength more than its colour, so a moonlit
    // lake is dark and not a blue lamp.
    let glow = mix(vec3<f32>(dot(light, vec3<f32>(0.2126, 0.7152, 0.0722))), light, 0.6);
    let access = curve(in.light).x;
    let hue = apply_tint(mean, in.tint);
    let body = damaged(in, hue);
    // The texture's own grain stays visible on the colour of the depth.
    let grain = mix(vec3<f32>(1.0), apply_tint(texel, in.tint) / max(hue, vec3<f32>(1e-3)), 0.75);

    // Beer-Lambert: the biome's colour is what is left after some blocks.
    // A grey or brown water is a murky one.
    let pure = clamp(body / max(max(body.r, body.g), max(body.b, 1e-3)), vec3<f32>(0.03), vec3<f32>(1.0));
    let murk = min(pure.r, min(pure.g, pure.b));
    let absorb = -0.15 * log(pure) + 0.055 + 0.22 * murk;

    // The side of a wave toward the light glows a little. From high up the
    // rows would show as a plaid, so only near the eye.
    let light_xz = select(g.sun.xz, g.moon.xz, g.sun.y < 0.0);
    let toward = light_xz / max(length(light_xz), 1e-3);
    let relief = 4.5 * (1.0 - smoothstep(16.0, 72.0, abs(in.rel.y)));
    let crest = clamp(1.0 + relief * dot(waves.slope, toward + vec2<f32>(0.25, -0.4)), 0.55, 1.7);
    let scatter = body * grain * glow * crest;

    if below {
        return water_from_below(in, view, dist, p, footprint, waves.slope, scatter, absorb);
    }

    let eta = 1.0 / 1.333;
    let level = refract(view, up, eta);
    let bent = normalize(view + (refract(view, normal, eta) - level) * 1.6 + (level - view) * 0.22);
    let bed = see_beyond(in, view, bent, false);
    var ground = bed.color;
    let deep = in.rel.y - bed.at.y;

    let sun = g.sun.xyz;
    let noon = smoothstep(0.08, 0.4, sun.y) * (1.0 - g.params.w) * outdoors;
    if noon > 0.01 && !bed.open && footprint < 0.5 {
        // Step to the texels of whatever face is there. Coming back a
        // little toward the eye keeps the point off the face itself.
        let world = bed.at - view * 0.01 + vec3<f32>(g.environment.z, -in.rel.y, g.environment.w);
        let q = (floor(world * 16.0) + 0.5) / 16.0;
        var lit = direct.g;
        if high { lit = sunlight(bed.at, up, in.light.x, in.light.y).g; }
        let sunlit = smoothstep(0.7, 1.0, lit);
        let fade = exp(-0.16 * deep) * smoothstep(0.0, 0.5, deep) * (1.0 - smoothstep(0.08, 0.5, footprint));
        ground *= 1.0 + 0.62 * caustics(q.xz - sun.xz / max(sun.y, 0.25) * q.y) * noon * sunlit * fade;
    }

    // Counted from a little over half a block, or a stream one block deep
    // would look like bare sand from above, and a block more for a
    // stream's churned water. Past six blocks down each block counts for
    // less, so a deep landmark seen from above still shows as a blue
    // shape, while a long slant through the water still hides the bed.
    let depth = bed.length + select(0.6, 1.6, flows);
    let down = max(deep, 0.0) + 0.6;
    let soft = min(down, 6.0) + 10.0 * (1.0 - exp(-max(down - 6.0, 0.0) / 10.0));
    // With no bed drawn there, nothing shows through.
    let seen = select(depth * soft / down, depth, bed.open);
    let through = exp(-absorb * seen);
    let depth_tone = 1.0 - exp(-0.24 * depth);
    var color = ground * through + scatter * (0.62 * depth_tone);

    let cosine = max(dot(normal, -view), 0.0);
    // Distant waves the pixel can't show turn some of the surface away.
    let fresnel = (0.02 + 0.98 * pow(clamp(1.0 - cosine, 0.0, 1.0), 5.0)) * (1.0 - min(2.0 * waves.rough, 0.3));
    var reflected = reflect(view, normal);
    reflected.y = max(reflected.y, 0.004);
    reflected = normalize(reflected);
    let mirror = fresnel * access;
    var image = reflected_bank(in.rel, reflected);
    image = vec4<f32>(image.rgb * vec3<f32>(0.90, 0.94, 0.98), image.a);
    if high && image.a < 0.98 && mirror > 0.015 {
        let found = traced(in.rel, reflected);
        image += vec4<f32>(found.rgb, 1.0) * (found.a * (1.0 - image.a));
    }
    let sky_reach = 1.0 - image.a;
    color = mix(color, mirrored_sky(reflected) * sky_reach + image.rgb, mirror);

    var foam = 0.26 * lip;
    if footprint < 0.16 {
        let near = 1.0 - smoothstep(0.06, 0.16, footprint);
        foam = max(foam, foam_at(in, p, footprint) * near * 0.42);
        if flows { foam = max(foam, flow_foam(p, a) * near * 0.22); }
    }
    if (data & 0xF0u) != 0u {
        foam = max(foam, landing_foam(data, p, footprint) * 0.9);
    }
    color = mix(color, vec3<f32>(0.80, 0.88, 0.92) * light, foam);
    if g.environment.x < 0.5 {
        // Broken water scatters the sun's path.
        let path = select(1.0, 0.35, flows);
        color += glint(in, view, waves, p, footprint) * access * sky_reach * (1.0 - g.params.w) * direct.g * path;
    }

    let haze = fog_value(dist);
    // Nothing tells how deep a translucent block lies, so one over a deep
    // bed still shows through a fair part of the water.
    let keep = max(dot(through, vec3<f32>(0.25, 0.5, 0.25)), 0.42) * (1.0 - mirror) * (1.0 - foam) * (1.0 - haze);
    return over_scene(in, apply_fog(color, dist, in.rel), keep);
}

// The sun's or moon's path on the water. Close up, single texels flash as
// they tilt into it. Where a texel is under a pixel, a wider, dimmer glow
// with the same total light takes over.
fn glint(in: VsOut, view: vec3<f32>, waves: Waves, p: vec2<f32>, footprint: f32) -> vec3<f32> {
    let moon = g.sun.y < 0.0;
    let dir = select(g.sun.xyz, g.moon.xyz, moon);
    let low = 1.0 - smoothstep(0.05, 0.45, dir.y);
    let warm = mix(vec3<f32>(1.0, 0.94, 0.80), vec3<f32>(1.0, 0.66, 0.36), low);
    let glow = select(warm, vec3<f32>(0.5, 0.65, 1.0) * 0.45, moon);
    let key = floor(p * 16.0) - 2048.0 * floor(p / 128.0);
    let h = hash2(key);
    let turn = (h + fract(g.sun.w * (900.0 + floor(h * 8.0) * 180.0) / 3600.0)) * TAU;
    let tilt = vec2<f32>(cos(turn), sin(turn)) * (0.03 + 0.08 * hash2(key + 17.0));
    let smooth_normal = normalize(vec3<f32>(-waves.slope.x, 1.0, -waves.slope.y));
    let facet = waves.slope + tilt;
    let sharp_normal = normalize(vec3<f32>(-facet.x, 1.0, -facet.y));
    let close = 1.0 - smoothstep(0.03, 0.09, footprint);
    let rise = smoothstep(0.0, 0.06, dir.y);
    let wide = pow(max(dot(reflect(view, smooth_normal), dir), 0.0), mix(300.0, 90.0, min(waves.rough * 9.0, 1.0)));
    let flash = pow(max(dot(reflect(view, sharp_normal), dir), 0.0), 1400.0);
    return glow * rise * (wide * 0.8 + flash * (1.5 + 6.0 * h) * close);
}

// From under water the whole sky sits in a round window overhead. Past its
// rim the surface mirrors the dark water below.
fn water_from_below(in: VsOut, view: vec3<f32>, dist: vec3<f32>, p: vec2<f32>, footprint: f32, slope: vec2<f32>, scatter: vec3<f32>, absorb: vec3<f32>) -> vec4<f32> {
    let normal = normalize(vec3<f32>(-slope.x, 1.0, -slope.y));
    let ragged = normalize(vec3<f32>(-2.5 * slope.x, 1.0, -2.5 * slope.y));
    // Seen from one point per texel, so the rim runs along whole texels.
    let middle = vec3<f32>(p.x - g.environment.z, in.rel.y, p.y - g.environment.w);
    let eye = normalize(mix(middle, in.rel, smoothstep(0.03, 0.08, footprint)) - eye_at());
    let cosine = clamp(dot(eye, ragged), 0.0, 1.0);
    // Snell's law gives the angle above water. Below 0 nothing gets out.
    let leaving = 1.0 - 1.777 * (1.0 - cosine * cosine);
    let window = smoothstep(0.0, 0.10, leaving) * (1.0 - pow(1.0 - sqrt(max(leaving, 0.0)), 5.0));
    let level = refract(eye, vec3<f32>(0.0, -1.0, 0.0), 1.333);
    let wave = refract(eye, -normal, 1.333);
    let leaves = dot(level, level) > 0.5 && dot(wave, wave) > 0.5;
    var bent = view;
    if leaves { bent = normalize(view + (wave - level) * 1.2 + (level - eye) * 0.2); }
    let air = see_beyond(in, view, bent, true);
    var outside = air.color;
    let access = curve(in.light).x;
    // The fog of an eye under water hides the sky. The window shows the
    // colour it has, and the sun or moon where the waves bend it to.
    if air.open && g.fog.x < -4.0 && g.environment.x < 0.5 {
        outside = mix(g.zenith_color.rgb, vec3<f32>(dot(g.zenith_color.rgb, vec3<f32>(0.2126, 0.7152, 0.0722))), 0.25) * access;
        if leaves {
            let moon = g.sun.y < 0.0;
            let at = max(dot(wave, select(g.sun.xyz, g.moon.xyz, moon)), 0.0);
            let tone = select(vec3<f32>(1.0, 0.94, 0.80), vec3<f32>(0.20, 0.26, 0.40), moon);
            outside += tone * (pow(at, 700.0) * 5.0 + pow(at, 30.0) * 0.35) * access * (1.0 - g.params.w);
        }
    }
    let overhead = outside * exp(-absorb * 1.5) + scatter * 0.20;
    let color = mix(scatter * 0.62, overhead, window);
    let haze = fog_value(dist);
    return over_scene(in, apply_fog(color, dist, in.rel), 0.6 * window * (1.0 - haze));
}
