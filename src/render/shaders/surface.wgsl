// Enhanced materials and wind for terrain. Classic and the passes without
// the effects keep every value they are given. The families, their table
// and the weather and light every Surface Detail shader shares are in
// surface_common.wgsl.
//
// The vertex shader looks a layer up once (`surface_kind`). The low four
// bits are its family, which the fragment shader reads back from
// `variant.w`, and the high four how it moves.

const WIND_TAU: f32 = 6.2831853;
// A texel of a block face, in blocks.
const TEXEL: f32 = 0.0625;

// How a layer moves.
const SWAY_GRASS: u32 = 1u;
const SWAY_FLOWER: u32 = 2u;
const SWAY_BUSH: u32 = 3u;
const SWAY_LOWER: u32 = 4u;
const SWAY_UPPER: u32 = 5u;
const SWAY_STALK: u32 = 6u;
const SWAY_HANGING: u32 = 7u;
const SWAY_TRAILING: u32 = 8u;
const SWAY_VINE: u32 = 9u;
const SWAY_LEAVES: u32 = 10u;
const SWAY_SEAGRASS: u32 = 11u;
const SWAY_SEA_LOWER: u32 = 12u;
const SWAY_SEA_UPPER: u32 = 13u;
const SWAY_KELP: u32 = 14u;

// ---- Wind -------------------------------------------------------------

// 0 to 1: gusts cross the land downwind. World blocks; far out the
// precision drops, but equal columns always give equal gusts.
fn gust(column: vec2<f32>) -> f32 {
    let along = dot(column, g.wind.xy);
    let across = dot(column, vec2<f32>(-g.wind.y, g.wind.x));
    let t = g.sun.w;
    return 0.5 + 0.3 * sin(WIND_TAU * (along / 96.0 - t / 12.0)) + 0.2 * sin(WIND_TAU * (along / 61.0 + across / 140.0 - t / 7.5));
}

fn wind_hash(a: i32, b: i32) -> u32 {
    var h = bitcast<u32>(a) * 2654435769u ^ bitcast<u32>(b) * 3266489917u;
    h = (h ^ (h >> 15u)) * 2246822519u;
    return h ^ (h >> 13u);
}
fn lattice_phase(a: i32, b: i32) -> vec2<f32> {
    let h = wind_hash(a, b);
    return vec2<f32>(f32(h & 0xFFFFu), f32(h >> 16u)) / 32767.5 - 1.0;
}

// Leaf cubes merge into quads of any size, so a corner can meet the middle
// of a neighbour's edge. Such an edge stays closed when the movement
// across it is linear along it. Edges follow the axes, so each component
// may be any function of its own coordinate and must be linear in the other
// two. Values held at the chunk's corners, which no quad crosses, and
// interpolated between them give that.
fn leaf_sway(origin: vec3<i32>, local: vec3<f32>) -> vec3<f32> {
    let f = local / 32.0;
    let far = origin + 32;
    let x = vec2<f32>(f32(origin.x), f32(far.x));
    let z = vec2<f32>(f32(origin.z), f32(far.z));
    // Gusts at the four corners, as (x, z) of near and far.
    let nn = gust(vec2<f32>(x.x, z.x));
    let fnear = gust(vec2<f32>(x.y, z.x));
    let nf = gust(vec2<f32>(x.x, z.y));
    let ff = gust(vec2<f32>(x.y, z.y));
    let by_x = vec2<f32>(mix(nn, fnear, f.x), mix(nf, ff, f.x));
    let by_z = vec2<f32>(mix(nn, nf, f.z), mix(fnear, ff, f.z));
    let force = mix(by_x.x, by_x.y, f.z);
    // Scale each end by its own gust before interpolating. The product of
    // two interpolated values would bend the edge.
    let swing_x = 0.25 + 0.5 * by_x;
    let swing_z = 0.25 + 0.5 * by_z;
    let across_x = mix(
        mix(lattice_phase(origin.y, origin.z), lattice_phase(far.y, origin.z), f.y) * swing_x.x,
        mix(lattice_phase(origin.y, far.z), lattice_phase(far.y, far.z), f.y) * swing_x.y, f.z);
    let across_z = mix(
        mix(lattice_phase(origin.y, ~origin.x), lattice_phase(far.y, ~origin.x), f.y) * swing_z.x,
        mix(lattice_phase(origin.y, ~far.x), lattice_phase(far.y, ~far.x), f.y) * swing_z.y, f.x);
    let t = g.sun.w;
    let p = vec3<f32>(origin & vec3<i32>(127)) + local;
    let a = WIND_TAU * fract(p / vec3<f32>(8.0, 4.0, 8.0) - fract(t / vec3<f32>(3.0, 2.4, 3.6)));
    let flutter = vec3<f32>(
        dot(vec2<f32>(sin(a.x), cos(a.x)), across_x),
        0.45 * sin(a.y) * (0.25 + 0.5 * force),
        dot(vec2<f32>(sin(a.z), cos(a.z)), across_z));
    let lean = vec3<f32>(g.wind.x, 0.0, g.wind.y) * (0.75 * force);
    return (lean + flutter) * ((0.6 + 0.6 * g.wind.z) * TEXEL);
}

// Moves a vertex of a plant or leaf, in blocks. `base` is its cell in the
// chunk and `sky` the cell's sky light. Both halves of a tall plant and
// every cell of a stalk share a column, so they agree where they join.
fn sway(kind: u32, rel: vec3<f32>, origin: vec3<i32>, base: vec3<i32>, local: vec3<f32>, sky: f32) -> vec3<f32> {
    let motion = kind >> 4u;
    let t = g.sun.w;
    let cell = origin + base;
    let column = vec2<f32>(cell.xz);
    let own = f32(wind_hash(cell.x, cell.z) & 0xFFFFu) / 65536.0;
    let at = local - vec3<f32>(base);
    let h = clamp(at.y, 0.0, 1.0);
    let y = f32(cell.y) + at.y;

    if motion >= SWAY_SEAGRASS {
        // Water moves slowly, with or without daylight.
        let drift = vec2<f32>(
            sin(WIND_TAU * (t / 6.0 + column.x / 13.0 + 0.25 * own)),
            0.7 * cos(WIND_TAU * (t / 7.5 + column.y / 17.0 + 0.25 * own)));
        var reach = 1.7 * h;
        if motion == SWAY_SEA_LOWER { reach = 0.9 * h; }
        if motion == SWAY_SEA_UPPER { reach = 0.9 + 1.6 * h; }
        if motion == SWAY_KELP {
            let bend = WIND_TAU * (y / 11.0 - t / 6.0 + own);
            return vec3<f32>(sin(bend), 0.0, 0.8 * cos(0.8 * bend)) * (1.4 * TEXEL);
        }
        return vec3<f32>(drift.x, 0.0, drift.y) * (reach * TEXEL);
    }
    // No wind in the Nether and the End.
    if g.environment.x > 0.5 { return vec3<f32>(0.0); }
    if motion == SWAY_LEAVES { return leaf_sway(origin, local); }

    // Still indoors and in caves, and calmer where it is too far to see.
    let open = smoothstep(0.5, 0.85, sky) * (1.0 - smoothstep(48.0, 112.0, length(rel)));
    if open <= 0.0 { return vec3<f32>(0.0); }
    let strength = open * (0.6 + 0.6 * g.wind.z) * TEXEL;
    let force = gust(column + 0.5);
    if motion == SWAY_VINE {
        // Out from the wall it hangs on, never into it.
        let inside = step(vec3<f32>(0.002), at) * step(at, vec3<f32>(0.998));
        let out = inside * sign(0.5 - at);
        let wave = 0.5 + 0.5 * sin(WIND_TAU * (y / 5.0 + dot(column, vec2<f32>(0.11, 0.17)) - t / 3.0));
        return out * (strength * (0.2 + 0.9 * force * wave));
    }
    if motion == SWAY_STALK || motion == SWAY_TRAILING {
        // The cell doesn't say how far it is from the root, so a stalk
        // waves along its length and its foot moves under half a texel.
        let bend = WIND_TAU * (y / 14.0 - t / 4.0 + own);
        let reach = select(0.5, 0.75, motion == SWAY_TRAILING) * (0.4 + 0.6 * force);
        return vec3<f32>(sin(bend), 0.0, 0.6 * cos(bend)) * (strength * reach);
    }
    let along = dot(column, g.wind.xy);
    let ripple = sin(WIND_TAU * (along / 11.0 - t / 2.4 + 0.3 * own));
    let side = sin(WIND_TAU * (t / 3.6 + own));
    let push = g.wind.xy * (1.0 * force + 0.6 * ripple * (0.35 + 0.65 * force))
        + vec2<f32>(-g.wind.y, g.wind.x) * (0.35 * side);
    var reach = 1.5 * h;
    switch motion {
        case SWAY_FLOWER: { reach = 0.85 * h; }
        case SWAY_BUSH: { reach = 0.45 * h; }
        case SWAY_LOWER: { reach = 0.7 * h; }
        case SWAY_UPPER: { reach = 0.7 + 1.1 * h; }
        case SWAY_HANGING: { reach = 0.8 * (1.0 - h); }
        default: {}
    }
    return vec3<f32>(push.x, 0.0, push.y) * (strength * reach);
}

// ---- Materials --------------------------------------------------------

// A texel's height: its lightness, with a cutout's holes the lowest.
fn relief_height(uv: vec2<f32>, layer: u32) -> f32 {
    let c = sample_block_grad(uv, layer, vec2<f32>(0.0), vec2<f32>(0.0));
    return sqrt(dot(c.rgb, vec3<f32>(0.3, 0.59, 0.11))) * c.a;
}

// Noise over the ground, 0 to 1, repeating with the camera's 128 blocks.
fn ground_noise(p: vec2<f32>, size: f32) -> f32 {
    let q = p / size;
    let i = floor(q);
    let f = q - i;
    let u = f * f * (3.0 - 2.0 * f);
    let n = 128.0 / size;
    let a = i - n * floor(i / n);
    let b = (a + 1.0) - n * floor((a + 1.0) / n);
    return mix(mix(hash2(a + 0.5), hash2(vec2<f32>(b.x, a.y) + 0.5), u.x),
               mix(hash2(vec2<f32>(a.x, b.y) + 0.5), hash2(b + 0.5), u.x), u.y);
}

// Rings where drops land in a puddle, one at a time in each half block.
fn puddle_rings(p: vec2<f32>) -> f32 {
    let q = p * 2.0;
    let cell = floor(q) - 256.0 * floor(floor(q) / 256.0);
    let clock = g.sun.w / 1.2 + hash2(cell + 3.5);
    let life = fract(clock);
    let drop = floor(clock) - 60.0 * floor(clock / 60.0);
    let spot = 0.5 + 0.4 * (vec2<f32>(hash2(cell + 0.37 * drop), hash2(cell.yx + 0.61 * drop + 9.0)) - 0.5);
    let from_drop = length(fract(q) - spot);
    return (1.0 - smoothstep(0.0, 0.13, abs(from_drop - 0.55 * life))) * (1.0 - life) * (1.0 - life);
}

// High's relief. A texel lies below the face by up to RELIEF_DEEP texels:
// the art's dark texels sink and its light ones stay at the top, against
// `mean`, the layer's average height from its smallest mip. x: the depth,
// y: the texel's height.
const RELIEF_DEEP: f32 = 1.0;
fn relief_depth(cell: vec2<f32>, layer: u32, mean: f32, deep: f32) -> vec2<f32> {
    let h = relief_height((cell + 0.5) * TEXEL, layer);
    return vec2<f32>(deep * clamp((mean + 0.06 - h) * 5.0, 0.0, 1.0), h);
}

// Where the eye's ray meets the sunken art: a texel's floor, or the side
// of a raised texel, whose facing on the texture is `wall`. The ray walks
// the texel grid cell by cell, so what it finds stays pixel art. `start`
// is in texels and `ray` the texels it crosses for each texel it sinks.
struct Relief {
    cell: vec2<f32>,
    depth: f32,
    height: f32,
    wall: vec2<f32>,
};
fn relief_march(start: vec2<f32>, ray: vec2<f32>, layer: u32, mean: f32, deep: f32) -> Relief {
    var cell = floor(start);
    var here = relief_depth(cell, layer, mean, deep);
    let forward = ray >= vec2<f32>(0.0);
    let stride = select(vec2<f32>(-1.0), vec2<f32>(1.0), forward);
    let inv = 1.0 / max(abs(ray), vec2<f32>(1e-4));
    // The depths at which the ray crosses into the next column and row.
    var next = (select(cell, cell + 1.0, forward) - start) * stride * inv;
    for (var i = 0u; i < 5u; i++) {
        let exit = min(next.x, next.y);
        if here.x <= exit { break; }
        var side = vec2<f32>(0.0);
        if next.x < next.y {
            cell.x += stride.x;
            side.x = -stride.x;
            next.x += inv.x;
        } else {
            cell.y += stride.y;
            side.y = -stride.y;
            next.y += inv.y;
        }
        let there = relief_depth(cell, layer, mean, deep);
        if there.x < exit { return Relief(cell, exit, there.y, side); }
        here = there;
    }
    return Relief(cell, here.x, here.y, vec2<f32>(0.0));
}

// 1 where a raised texel hides a sunken floor from the light, up to three
// texels toward it. `ray` is the texels crossed for each texel risen.
fn relief_shade(start: vec2<f32>, depth: f32, ray: vec2<f32>, layer: u32, mean: f32, deep: f32) -> f32 {
    var cell = floor(start);
    let forward = ray >= vec2<f32>(0.0);
    let stride = select(vec2<f32>(-1.0), vec2<f32>(1.0), forward);
    let inv = 1.0 / max(abs(ray), vec2<f32>(1e-4));
    var next = (select(cell, cell + 1.0, forward) - start) * stride * inv;
    for (var i = 0u; i < 3u; i++) {
        let rise = min(next.x, next.y);
        if rise >= depth { break; }
        if next.x < next.y {
            cell.x += stride.x;
            next.x += inv.x;
        } else {
            cell.y += stride.y;
            next.y += inv.y;
        }
        if relief_depth(cell, layer, mean, deep).x < depth - rise { return 1.0; }
    }
    return 0.0;
}

// Which way a normal quad's block light grows across the face, in world
// axes, up to 1.5 long: from its corners' levels at (0,0), (w,0), (w,h)
// and (0,h) of the face's axes. terrain_vertex keeps it in an untinted
// quad's `tint.xyz` for lamp highlights.
fn lamp_side(w2: u32, w3: u32, face: u32, size: vec2<u32>) -> vec3<f32> {
    var level = vec4<f32>(0.0);
    for (var c = 0u; c < 4u; c++) {
        level[c] = f32((w2 >> (8u * c + 4u)) & 15u) + f32((w3 >> (4u * c + 2u)) & 3u) / 4.0;
    }
    let d = face >> 1u;
    var side = vec3<f32>(0.0);
    side[(d + 1u) % 3u] = (level.y + level.z - level.x - level.w) / (2.0 * f32(size.x));
    side[(d + 2u) % 3u] = (level.z + level.w - level.x - level.y) / (2.0 * f32(size.y));
    return side * min(1.0, 1.5 / max(length(side), 1e-3));
}

// The way to the lamps that light a face: off the face toward where its
// block light grows, or straight out where it doesn't.
fn lamp_way(in: VsOut) -> vec3<f32> {
    if in.tint.w != 0.0 { return in.normal; }
    return normalize(in.normal + in.tint.xyz);
}

// Their light, in Coloured Light's hue when it is on.
fn lamp_shine(in: VsOut) -> vec3<f32> {
    var lamp = lamp_light(in.light.y);
    if g.detail.w > 0.5 { lamp *= block_hue(in.rel, in.normal, in.light.x, in.light.y); }
    return lamp;
}

// Snow as it settles on open ground, linear.
const SNOW_ALBEDO: vec3<f32> = vec3<f32>(0.86, 0.9, 0.95);

// The finished colour of an opaque or cutout face before emission and fog.
// `dx` and `dy` are the derivatives of `uv`, `px` and `py` of the position.
// `albedo` has its biome colour and cracks. Called only with Surface Detail
// on (g.detail.y). Each texel of the art gets one tilt and one highlight,
// so the detail stays pixel art, and it fades before texels reach a pixel.
fn surface_detail(in: VsOut, albedo_in: vec3<f32>, uv: vec2<f32>, layer: u32, dx: vec2<f32>, dy: vec2<f32>,
                  px: vec3<f32>, py: vec3<f32>) -> vec3<f32> {
    let family = family_of(in.variant.w);
    let body = FAMILY_BODY[family];
    let gloss = family_gloss(family);
    let n = in.normal;
    let sky = in.light.x;
    let shadow = sunlight(in.rel, n, sky, in.light.y);
    var light = base_lighting(in) * shadow;
    if g.switches.x > 0.5 { light += dynamic_light(in.rel, n, sky, in.light.y); }

    // The light that moves: the sun or the moon, where it reaches.
    let sun = sky_beam();
    let dir = sun.dir;
    let reach = smoothstep(0.8, 1.0, sky) * sun.reach;
    let visible = reach * smoothstep(0.7, 0.97, shadow.r);
    let facing = smoothstep(0.0, 0.25, dot(n, dir));

    // Directions of the texture on the face, one block long on a whole one.
    let det = dx.x * dy.y - dx.y * dy.x;
    var pu = vec3<f32>(0.0);
    var pv = vec3<f32>(0.0);
    let footprint = 16.0 * max(length(dx), length(dy));
    var near = 1.0 - smoothstep(0.3, 0.8, footprint);
    if near > 0.0 && abs(det) > 1e-14 {
        pu = (px * dy.y - py * dx.y) / det;
        pv = (py * dx.x - px * dy.x) / det;
    }
    let spans = vec2<f32>(dot(pu, pu), dot(pv, pv));
    if any(spans < vec2<f32>(0.6)) || any(spans > vec2<f32>(1.6)) { near = 0.0; }
    let start = floor(uv * 16.0);
    let eye = eye_at();

    // The weather, where the face is open to the sky: rain wets the ground
    // and, less, walls; snowfall whitens the ground. Both follow the biome.
    let up = smoothstep(0.7, 0.95, n.y);
    let weather = surface_weather(in.rel) * smoothstep(0.94, 0.99, sky);
    let wet = weather.x * mix(0.35, 1.0, up) * step(-0.5, n.y);
    let pond = weather.x * up;
    let snow = weather.y * up;
    var puddle = 0.0;
    var damp = 0.0;
    var rings = 0.0;
    if pond > 0.0 && body.w > 0.5 {
        let own = in.rel + (pu * ((start.x + 0.5) * TEXEL - uv.x) + pv * ((start.y + 0.5) * TEXEL - uv.y)) * near;
        let p = (floor((own.xz + g.environment.zw) * 16.0) + 0.5) * TEXEL;
        let level = 0.68 * ground_noise(p, 4.0) + 0.32 * ground_noise(p, 1.0);
        let line = mix(0.95, 0.53, pond);
        // Crisp up close, softer where a texel nears a pixel.
        puddle = smoothstep(line, line + mix(0.03, 0.008, near), level);
        damp = smoothstep(line - 0.06, line, level);
        // Drops land only while it rains.
        if puddle > 0.0 && near > 0.0 { rings = puddle_rings(p) * puddle * near * pond * g.params.w; }
    }

    // The art is lit as it was painted, from above and its top left, and
    // by the sun or the moon where they shine.
    let toward = vec3<f32>(0.2, 0.62, 0.26) - (pu + pv) * 0.3 + dir * (0.8 * visible * facing);
    var hit = (start + 0.5) * TEXEL;
    var tilt = vec3<f32>(0.0);
    var gain = 1.0;
    // How far the texel seen lies below the rest of the art, 0 to 1.
    var low = 0.0;
    var albedo = albedo_in;
    let sight = normalize(eye - in.rel);
    // Whole faces of full blocks only: a model's face shows part of its
    // texture, and leaves and plants are cut out.
    let whole = (in.variant.w & 512) == 0 && ((in.variant.w >> 4) & 7) < 6 && family != LEAF && family != PLANT;
    // Water and snow fill the relief, and it flattens out with distance
    // and at a glancing angle.
    var deep = RELIEF_DEEP * body.x * near * (1.0 - smoothstep(0.18, 0.45, footprint))
        * smoothstep(0.12, 0.35, dot(sight, n)) * (1.0 - puddle) * (1.0 - snow);
    if g.detail.y > 1.5 && whole && deep > 0.02 {
        // High: the eye's ray sinks into the art.
        let m = sample_block_grad(hit, layer, vec2<f32>(1.0, 0.0), vec2<f32>(0.0, 1.0));
        let mean = sqrt(dot(m.rgb, vec3<f32>(0.3, 0.59, 0.11))) * m.a;
        let ray = -vec2<f32>(dot(sight, pu) / spans.x, dot(sight, pv) / spans.y) / max(dot(sight, n), 0.05);
        // Never more than four and a half texels sideways.
        deep = min(deep, 4.5 / max(length(ray), 1e-3));
        let r = relief_march(uv * 16.0, ray, layer, mean, deep);
        hit = (r.cell + 0.5) * TEXEL;
        if any(r.cell != start) {
            let c = sample_block_grad(hit, layer, dx, dy);
            if c.a >= 0.5 { albedo = damaged(in, apply_tint(c.rgb, in.tint)); }
        }
        low = r.depth / RELIEF_DEEP;
        if any(r.wall != vec2<f32>(0.0)) {
            // The side of a raised texel faces across the face.
            let side = normalize(pu * r.wall.x + pv * r.wall.y);
            tilt = side * 0.7;
            gain = clamp(1.0 + dot(tilt, toward), 0.55, 1.35);
            gain *= 1.0 - 0.35 * visible * facing * (1.0 - smoothstep(0.0, 0.2, dot(side, dir)));
        } else {
            let u = vec2<f32>(TEXEL, 0.0);
            let v = vec2<f32>(0.0, TEXEL);
            let slope = vec2<f32>(
                relief_height(hit + u, layer) - relief_height(hit - u, layer),
                relief_height(hit + v, layer) - relief_height(hit - v, layer));
            tilt = -(pu * slope.x + pv * slope.y) * (1.3 * body.x * near);
            tilt /= sqrt(1.0 + dot(tilt, tilt));
            gain = clamp(1.0 + dot(tilt, toward), 0.7, 1.35);
            if visible * facing > 0.02 && r.depth > 0.05 {
                let to_sun = vec2<f32>(dot(dir, pu) / spans.x, dot(dir, pv) / spans.y) / max(dot(dir, n), 0.05);
                let floor_at = uv * 16.0 + ray * r.depth;
                gain *= 1.0 - 0.4 * visible * facing * relief_shade(floor_at, r.depth, to_sun, layer, mean, deep);
            }
        }
        // Sunken texels see less of the sky.
        gain *= 1.0 - 0.3 * low;
    } else if near * body.x > 0.0 {
        let u = vec2<f32>(TEXEL, 0.0);
        let v = vec2<f32>(0.0, TEXEL);
        let own = relief_height(hit, layer);
        let east = relief_height(hit + u, layer);
        let west = relief_height(hit - u, layer);
        let south = relief_height(hit + v, layer);
        let north = relief_height(hit - v, layer);
        tilt = -(pu * (east - west) + pv * (south - north)) * (1.3 * body.x * near);
        tilt /= sqrt(1.0 + dot(tilt, tilt));
        // A texel below its neighbours is a crevice, darker the deeper it is;
        // one above them a bump, a little brighter.
        let cavity = 0.25 * (east + west + south + north) - own;
        low = clamp(4.0 * cavity, 0.0, 1.0);
        gain = clamp(1.0 + dot(tilt, toward), 0.7, 1.35) * (1.0 - near * body.x * clamp(1.3 * cavity, -0.12, 0.3));
        if g.detail.y > 1.5 && visible * facing > 0.02 {
            // High, where the parallax doesn't reach: higher texels toward
            // the sun shade the ones behind.
            let on_face = vec2<f32>(dot(dir, pu), dot(dir, pv));
            let widest = max(max(abs(on_face.x), abs(on_face.y)), 1e-3);
            let march = on_face * (TEXEL / widest);
            let rise = 0.1 * dot(dir, n) / widest;
            var hidden = 0.0;
            for (var i = 1.0; i < 3.5; i += 1.0) {
                hidden = max(hidden, relief_height(hit + march * i, layer) - own - rise * i);
            }
            gain *= 1.0 - 0.3 * near * body.x * visible * facing * smoothstep(0.01, 0.14, hidden);
        }
    }

    // One view direction for a whole texel up close, so a highlight lights
    // texels rather than sliding across them.
    let seat = in.rel + (pu * (hit.x - uv.x) + pv * (hit.y - uv.y)) * near;
    let view = normalize(eye - seat);
    let grain = normalize(n + 0.6 * tilt);

    // Snow settles texel by texel, on the art's low texels first, and far
    // off whitens the ground evenly. It is a dusting: at its deepest a
    // seventh of the texels stay bare. Texels are counted in the world, on
    // the camera's 128 blocks, so the pattern never moves.
    var white = 0.0;
    if snow > 0.0 {
        let world = vec3<f32>(seat.x + g.environment.z, seat.y + g.extra[EXTRA_SURFACES].y - 0.5 * n.y, seat.z + g.environment.w);
        let at = vec3<i32>(floor(world * vec3<f32>(16.0, 1.0, 16.0)));
        let need = 0.1 + 0.9 * texel_hash(at.x & 2047, at.z & 2047, at.y) - 0.3 * low;
        let cover = 0.86 * snow;
        white = mix(cover, step(need, cover), near);
    }

    var base = albedo * gain;
    base *= (1.0 - 0.25 * pond * damp) * (1.0 - body.y * wet);
    // Water fills the relief.
    base = mix(base, albedo * (1.0 - body.y * wet) * 0.5, puddle);
    base = mix(base, SNOW_ALBEDO * mix(1.0, gain, 0.5), white);
    var color = base * light;

    // Reflected sky: polish, metal and water, each at its own strength.
    let flat_n = normalize(mix(grain, n, max(puddle, 0.5 * wet)));
    let facing_view = max(dot(flat_n, view), 0.0);
    let grazing = pow(1.0 - facing_view, 5.0);
    var mirror = gloss.z + (1.0 - gloss.z) * grazing * min(1.0, 2.0 * gloss.y) * select(0.0, 0.5, gloss.z > 0.0);
    // Dark art would vanish under a bright sky, so it reflects less.
    mirror *= mix(0.3, 1.0, smoothstep(0.02, 0.25, dot(albedo, vec3<f32>(0.3, 0.59, 0.11))));
    mirror = max(mirror, wet * body.z * (0.05 + 0.75 * pow(1.0 - facing_view, 3.0)));
    mirror = mix(mirror, 0.34 + 0.62 * pow(1.0 - facing_view, 3.0), puddle);
    mirror *= 1.0 - white;
    let access = smoothstep(0.55, 1.0, sky) * clamp(in.shade, 0.0, 1.0);
    // Screen reflections replace this sky with the world where they find it.
    material_note(family, wet * body.z, puddle, select(0.0, mirror * access, mirror * access > 0.004 && g.environment.x < 0.5), n, normalize(eye_at() - in.rel), in.clip.xy);
    if mirror * access > 0.004 && g.environment.x < 0.5 {
        let away = reflect(-view, flat_n);
        // Below the horizon is ground, which is darker than the sky there.
        var image = sky_at(vec3<f32>(away.x, abs(away.y), away.z)) * mix(0.3, 1.0, smoothstep(-0.2, 0.15, away.y))
            * (1.0 + 1.6 * rings);
        // After dark, wet ground by a lamp mirrors its light, not only a black
        // sky. `light` includes daylight, so by day the sky is all it mirrors.
        let lamp = in.light.y * (1.0 - smoothstep(0.3, 0.55, sky * g.params.z));
        image = max(image, light * (0.45 * wet * lamp));
        // Metal keeps its own hue: a blue sky would turn gold green.
        let colored = gloss.w * (1.0 - puddle);
        image = mix(image, vec3<f32>(1.5 * dot(image, vec3<f32>(0.3, 0.59, 0.11))), colored);
        let tint = mix(vec3<f32>(1.0), albedo * 1.3, colored);
        // A coloured reflection keeps the art's own contrast.
        color = mix(color, image * tint, mirror * access);
    }

    // Highlights of the sun or the moon, and of lamps: the material's own,
    // and a sharper one from a film of water.
    var strength = gloss.y * (1.0 - white);
    if family == ORE {
        // The stone around a gem stays matte.
        let most = max(max(albedo.r, albedo.g), albedo.b);
        let least = min(min(albedo.r, albedo.g), albedo.b);
        strength *= smoothstep(0.3, 0.6, (most - least) / max(most, 0.02));
    }
    let film = max(puddle, 0.7 * wet * body.z) * (1.0 - white);
    let tint = mix(vec3<f32>(1.0), albedo * 1.4, gloss.w);
    // Only metal, ice and water may outshine the display.
    let bright = select(film, 1.0, family == METAL || family == ICY);
    let room = mix(max(vec3<f32>(0.95) - color, vec3<f32>(0.0)), vec3<f32>(1.0), bright);
    if (strength + film) * visible > 0.0 {
        let shine = tint * (highlight(grain, dir, view, gloss.x) * strength) + highlight(flat_n, dir, view, 260.0) * (1.2 * film);
        color += sun.color * shine * (visible * room);
    }
    if strength + film > 0.0 && in.light.y > 0.05 {
        let l = lamp_way(in);
        let shine = tint * (highlight(grain, l, view, max(0.5 * gloss.x, 8.0)) * strength) + highlight(flat_n, l, view, 90.0) * (1.2 * film);
        color += lamp_shine(in) * shine * room;
    }

    if family == LEAF || family == PLANT {
        // Looking toward the sun, thin leaves pass its light on.
        let toward_sun = max(dot(-view, dir), 0.0);
        let through = 0.1 + 0.9 * toward_sun * toward_sun * toward_sun * toward_sun;
        var open = visible;
        if family == LEAF {
            // A leaf cube shades its own far side, so ask just past it
            // toward the light instead: a wall or more leaves there keep it
            // dark, and only a crown's rim glows.
            open = reach;
            if open * through > 0.02 {
                let inside = in.local - floor(in.local - n * 0.5);
                let ahead = select(inside, 1.0 - inside, dir > vec3<f32>(0.0)) / max(abs(dir), vec3<f32>(1e-4));
                let past = min(ahead.x, min(ahead.y, ahead.z)) + 0.25;
                open *= smoothstep(0.7, 0.97, sunlight(in.rel + dir * past, dir, sky, in.light.y).r);
            }
        }
        color += albedo * vec3<f32>(1.15, 1.05, 0.35) * sun.color * (0.75 * through * open) * max(vec3<f32>(1.0) - color, vec3<f32>(0.0));
    }

    // Lit redstone ore draws the unlit ore's layers, but Coloured Light's
    // volume knows its cell gives light. The volume wraps 48 blocks out.
    if g.stages.y > 0.5 && g.detail.w > 0.5 && redstone_ore(layer) && dot(in.rel, in.rel) < 1600.0
        && hue_lamp_at(in.rel, n) {
        color += lit_ore_emission(albedo);
    }
    return color;
}

// Clear ice, in the translucent pass: highlights of the sun, the moon and
// lamps, the sky it mirrors, and a sheen and a little darkening when rain
// wets it. What it adds is light, so where it shines it hides more of what
// lies behind. Every other translucent layer keeps its colour.
fn clear_surface(in: VsOut, color: vec3<f32>, alpha: f32) -> vec4<f32> {
    if family_of(in.variant.w) != ICY { return vec4<f32>(color, alpha); }
    let n = in.normal;
    let sky = in.light.x;
    let view = normalize(eye_at() - in.rel);
    let sun = sky_beam();
    let visible = smoothstep(0.8, 1.0, sky) * sun.reach * smoothstep(0.7, 0.97, sunlight(in.rel, n, sky, in.light.y).r);
    let up = smoothstep(0.7, 0.95, n.y);
    let wet = (surface_weather(in.rel).x * smoothstep(0.94, 0.99, sky)) * mix(0.35, 1.0, up) * step(-0.5, n.y);
    var add = vec3<f32>(0.0);
    if g.environment.x < 0.5 {
        let away = reflect(-view, n);
        let fresnel = 0.04 + 0.96 * pow(1.0 - max(dot(n, view), 0.0), 5.0);
        add += sky_at(vec3<f32>(away.x, abs(away.y), away.z)) * mix(0.3, 1.0, smoothstep(-0.2, 0.15, away.y))
            * (fresnel * (0.6 + 0.4 * wet) * smoothstep(0.55, 1.0, sky));
    }
    add += sun.color * (highlight(n, sun.dir, view, 170.0) * 1.5 * visible);
    if in.light.y > 0.05 {
        add += lamp_shine(in) * (highlight(n, lamp_way(in), view, 90.0) * (0.9 + 0.6 * wet));
    }
    let shown = clamp(max(add.r, max(add.g, add.b)), 0.0, 1.0);
    let a = alpha + (1.0 - alpha) * shown;
    return vec4<f32>((color * (1.0 - 0.1 * wet) * alpha + add) / max(a, 1e-3), a);
}
