// Lava with Water Detail (g.detail.z, round 2, T3): plates of crust that
// cool and melt again, drift with the flow and run down falls, with bright
// cracks round them and a little relief. Java's lava texture stays the
// base. Every pattern is worked out at the middle of its texel on the
// world's 16-texel grid, so it moves a texel at a time and never crawls.
// Molten lava and the cracks are brighter than display white, so Bloom
// catches them.

// The plates' cells are 1.6 blocks wide and their ids wrap at 80, so the
// pattern repeats every 128 blocks, as the camera's position does.
fn lava_jitter(cell: vec2<f32>) -> vec2<f32> {
    let k = cell - 80.0 * floor(cell / 80.0);
    return vec2<f32>(hash2(k + 3.0), hash2(k.yx + 17.0));
}

struct Plates {
    // Blocks to the plate's middle, and about how far to its border.
    middle: f32,
    edge: f32,
    // The plate's cell, less multiples of 80.
    key: vec2<f32>,
};

fn lava_plates(q: vec2<f32>) -> Plates {
    // Borders that wander a texel or two either way, not straight lines.
    let warp = vec2<f32>(drift(q, vec2<f32>(101.0, 67.0), 0.0, 0.0), drift(q, vec2<f32>(-71.0, 97.0), 0.0, 0.0));
    let s = (q + 0.1 * warp) * 0.625;
    let base = floor(s);
    var first = 9.0;
    var second = 9.0;
    var id = base;
    for (var j = -1; j <= 1; j++) {
        for (var i = -1; i <= 1; i++) {
            let cell = base + vec2<f32>(f32(i), f32(j));
            let d = length(s - cell - 0.15 - 0.7 * lava_jitter(cell));
            if d < first {
                second = first;
                first = d;
                id = cell;
            } else if d < second {
                second = d;
            }
        }
    }
    return Plates(first * 1.6, (second - first) * 1.6, id - 80.0 * floor(id / 80.0));
}

// How cooled a plate is, 0 molten to 1 crust. Each cools and melts again in
// two to four minutes: 15, 20, 25 or 30 times an hour.
fn lava_crust(key: vec2<f32>) -> f32 {
    let turns = 15.0 + 5.0 * floor(hash2(key + 47.0) * 4.0);
    let phase = hash2(key + 31.0);
    let cycle = 0.5 + 0.5 * sin((fract(g.sun.w * turns / 3600.0) + phase) * TAU);
    return smoothstep(0.5, 0.9, cycle);
}

// The place on the face the plates are drawn at, in blocks. A top's plates
// drift with its flow, 128 blocks every half hour on each axis it runs
// along (0.07 blocks a second, as `fluid_shift` moves its texture), and a
// still top's wander in slow eddies. A side's are drawn taller than wide;
// they run down a fall at 0.44 blocks a second (eight times 128 of their
// rows an hour) and stand still elsewhere.
fn lava_place(in: VsOut, data: u32) -> vec2<f32> {
    let o = vec2<f32>(vec2<i32>(in.variant.x, in.variant.z) & vec2<i32>(127));
    let world = vec3<f32>(o.x + in.local.x, f32(in.variant.y) + in.local.y, o.y + in.local.z);
    let texel = (floor(world * 16.0) + 0.5) / 16.0;
    // A top, or the underside of lava overhead.
    if abs(in.normal.y) > 0.5 {
        let q = texel.xz;
        if (data & FLUID_FLOWS) != 0u {
            return q - flow_steps(data) * 128.0 * fract(g.sun.w / 1800.0);
        }
        let eddy = vec2<f32>(drift(q, vec2<f32>(5.0, 3.0), 40.0, 0.0), drift(q, vec2<f32>(-3.0, 4.0), -30.0, 1.3));
        return q + 0.8 * eddy;
    }
    let across = dot(texel.xz, vec2<f32>(-in.normal.z, in.normal.x));
    var down = texel.y * 0.64;
    if (data & FLUID_FALL) != 0u {
        down += 128.0 * fract(g.sun.w * 8.0 / 3600.0);
    }
    return vec2<f32>(across, down);
}

// Lava's colour in HDR: `lit` is its texel lit as the older blend lights
// it and `glow` what Bloom adds to that (0 with Bloom off).
fn lava_surface(in: VsOut, lit: vec3<f32>, glow: vec3<f32>) -> vec3<f32> {
    let data = fluid_data(in);
    let plate = lava_plates(lava_place(in, data));
    // A fall is churned, so less of it cools. On a top the same bit says a
    // fall lands beside it, which leaves the top as it is.
    let fall = abs(in.normal.y) < 0.5 && (data & FLUID_FALL) != 0u;
    let share = select(1.0, 0.55, fall);
    let crust = lava_crust(plate.key) * share;
    let lum = dot(lit, vec3<f32>(0.2126, 0.7152, 0.0722));
    let bloom = select(0.0, shining(), g.stages.y > 0.5);
    let molten = lit + glow * 1.15;
    // Crust keeps the texture's brightest streaks glowing through it.
    let cooled = (lit * (0.45 + 0.8 * lum * lum) + glow * (0.15 * lum)) * vec3<f32>(1.0, 0.62, 0.45);
    var color = mix(molten, cooled, crust);
    // Texels smaller than a pixel: the cracks and relief go first, as their
    // average, and the plates, a few pixels wide, further out.
    let footprint = fog_distances(in.rel).x * g.effects.w
        / max(abs(dot(normalize(in.rel - eye_at()), in.normal)), 0.05);
    let fine = 1.0 - smoothstep(0.04, 0.1, footprint);
    // A cooled plate is domed: lighter in its middle, darker at its rim.
    color *= 1.0 + crust * fine * (0.22 * (1.0 - smoothstep(0.2, 1.0, plate.middle)) - 0.25 * (1.0 - smoothstep(0.1, 0.3, plate.edge)));
    // The crack round a cooled plate, a texel or two wide, shows the
    // hottest lava under it.
    let cracked = smoothstep(0.15, 0.6, crust);
    let crack = mix(0.1 * cracked, (1.0 - smoothstep(0.04, 0.11, plate.edge)) * cracked, fine);
    color = mix(color, vec3<f32>(1.0, 0.56, 0.16) * (1.1 + 2.2 * bloom), crack);
    let far = mix(molten, cooled, 0.37 * share) + vec3<f32>(0.10, 0.05, 0.01) * (1.0 + 2.0 * bloom) * share;
    return mix(color, far, smoothstep(0.12, 0.4, footprint));
}
