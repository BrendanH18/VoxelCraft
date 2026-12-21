// Enhanced materials and wind for terrain. Classic and the passes without
// the effects keep every value they are given.
//
// The vertex shader looks a layer up once (`surface_kind`). The low four
// bits are its family, which the fragment shader reads back from
// `variant.w`, and the high four how it moves.

const WIND_TAU: f32 = 6.2831853;
// A texel of a block face, in blocks.
const TEXEL: f32 = 0.0625;

// Families. MATTE is any layer the table doesn't name, a pack's own
// textures included: relief and damp, never a highlight.
const MATTE: u32 = 0u;
const GROUND: u32 = 1u;
const POLISHED: u32 = 2u;
const CERAMIC: u32 = 3u;
const METAL: u32 = 4u;
const GEM: u32 = 5u;
const ICY: u32 = 6u;
const ORE: u32 = 7u;
const SOFT: u32 = 8u;
const LEAF: u32 = 9u;
const PLANT: u32 = 10u;
const WOODEN: u32 = 11u;
const TURF: u32 = 12u;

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

// Runs of layers: the first layer, then a byte of movement and family. A
// run lasts until the next. `render::surfaces` works the table out
// from the block registry and fails when this copy is out of date.
// SURFACE_KINDS begin
const SURFACE_RUN_COUNT: u32 = 337u;
const SURFACE_RUNS = array<u32, SURFACE_RUN_COUNT>(
    0x000001u, 0x00020Cu, 0x000401u, 0x000500u, 0x00060Bu, 0x0008A9u, 0x00090Bu, 0x000A01u, 0x000B03u, 0x000C01u,
    0x000E08u, 0x001001u, 0x001107u, 0x001400u, 0x001601u, 0x001900u, 0x001AA9u, 0x001B00u, 0x00291Au, 0x002A2Au,
    0x002C3Au, 0x002D0Au, 0x002E00u, 0x002F05u, 0x003008u, 0x00310Bu, 0x003300u, 0x003A0Bu, 0x003D0Cu, 0x003F2Au,
    0x00473Au, 0x004908u, 0x004D01u, 0x005100u, 0x00550Bu, 0x005800u, 0x00590Au, 0x005A00u, 0x00600Bu, 0x0068A9u,
    0x006B0Bu, 0x006F3Au, 0x007201u, 0x007B6Au, 0x007C0Bu, 0x00801Au, 0x00812Au, 0x008206u, 0x00830Cu, 0x0085A9u,
    0x00861Au, 0x00880Cu, 0x008AA9u, 0x008B1Au, 0x008D0Cu, 0x008FA9u, 0x00901Au, 0x00920Cu, 0x0094A9u, 0x00951Au,
    0x009701u, 0x009800u, 0x00990Au, 0x009C00u, 0x009E01u, 0x00A104u, 0x00A20Bu, 0x00A30Au, 0x00A400u, 0x00AA07u,
    0x00AB05u, 0x00AC0Bu, 0x00AE04u, 0x00B301u, 0x00B504u, 0x00B60Bu, 0x00BA01u, 0x00BB07u, 0x00C104u, 0x00C205u,
    0x00C301u, 0x00C402u, 0x00C501u, 0x00C602u, 0x00C701u, 0x00C802u, 0x00C901u, 0x00CB02u, 0x00CC01u, 0x00CE02u,
    0x00CF01u, 0x00D007u, 0x00D70Bu, 0x00EE00u, 0x00F401u, 0x00F502u, 0x00F901u, 0x00FC02u, 0x00FE01u, 0x00FF04u,
    0x010108u, 0x014900u, 0x014D08u, 0x015103u, 0x016101u, 0x017B02u, 0x018B03u, 0x01CB0Au, 0x01CD2Au, 0x01DD08u,
    0x01E001u, 0x01E308u, 0x01E500u, 0x01E60Bu, 0x01EC00u, 0x01F80Bu, 0x01FE01u, 0x02010Bu, 0x020701u, 0x020A04u,
    0x020D0Bu, 0x021102u, 0x021400u, 0x026103u, 0x029400u, 0x02C22Au, 0x02C300u, 0x02C405u, 0x02C500u, 0x02ED0Bu,
    0x02F4A9u, 0x02F73Au, 0x02F80Bu, 0x030300u, 0x030502u, 0x030601u, 0x030700u, 0x030902u, 0x030A01u, 0x030B00u,
    0x03110Au, 0x031601u, 0x03173Au, 0x03182Au, 0x031900u, 0x031A08u, 0x031C00u, 0x044C01u, 0x045C00u, 0x046201u,
    0x046304u, 0x04640Bu, 0x046500u, 0x046708u, 0x046800u, 0x047204u, 0x047300u, 0x047F0Bu, 0x048000u, 0x05140Au,
    0x051500u, 0x051B0Cu, 0x051F0Bu, 0x052908u, 0x052B00u, 0x052C0Au, 0x052E2Au, 0x05318Au, 0x053501u, 0x05360Au,
    0x053700u, 0x05390Bu, 0x053F00u, 0x057805u, 0x057900u, 0x05AA0Cu, 0x05AC01u, 0x05AE0Cu, 0x05B001u, 0x05B308u,
    0x05B506u, 0x05B601u, 0x05B70Au, 0x05C105u, 0x05CB02u, 0x05CC00u, 0x05D0A9u, 0x05D28Au, 0x05D60Au, 0x05D77Au,
    0x05D800u, 0x05DA0Au, 0x05DB4Au, 0x05DC5Au, 0x05DDEAu, 0x05DFBAu, 0x05E0CAu, 0x05E1DAu, 0x05E20Au, 0x05E608u,
    0x05E803u, 0x05EC08u, 0x05EE00u, 0x05FC0Au, 0x0610A9u, 0x06143Au, 0x06180Bu, 0x061F6Au, 0x06223Au, 0x06230Bu,
    0x062700u, 0x06288Au, 0x062A2Au, 0x06334Au, 0x06345Au, 0x06354Au, 0x06365Au, 0x06374Au, 0x06385Au, 0x06394Au,
    0x063A5Au, 0x063B4Au, 0x063C5Au, 0x063D4Au, 0x063E5Au, 0x063F00u, 0x06409Au, 0x06413Au, 0x064500u, 0x064808u,
    0x064C00u, 0x06D90Bu, 0x06DF00u, 0x06E104u, 0x06E30Bu, 0x06E508u, 0x06E600u, 0x06F00Bu, 0x07C100u, 0x07D002u,
    0x07D101u, 0x07D802u, 0x07DA01u, 0x07DB02u, 0x07E301u, 0x07EF05u, 0x07F103u, 0x07F200u, 0x07F302u, 0x07F400u,
    0x085104u, 0x087402u, 0x08980Au, 0x089900u, 0x096308u, 0x097400u, 0x098508u, 0x099800u, 0x0A1004u, 0x0A1400u,
    0x0A1508u, 0x0A1600u, 0x0A3C01u, 0x0A3E00u, 0x0A770Bu, 0x0A7B03u, 0x0A7E0Bu, 0x0A8404u, 0x0A9002u, 0x0A9C0Bu,
    0x0AA004u, 0x0AA402u, 0x0AA800u, 0x0AD108u, 0x0AE100u, 0x0B1008u, 0x0B1400u, 0x0B183Au, 0x0B1A1Au, 0x0B1B4Au,
    0x0B1C5Au, 0x0B1D0Au, 0x0B1E00u, 0x0BB00Au, 0x0BBC2Au, 0x0BC00Bu, 0x0BC808u, 0x0BC900u, 0x0D0004u, 0x0D0602u,
    0x0D0C00u, 0x0D2B01u, 0x0D2D2Au, 0x0D2F00u, 0x0D702Au, 0x0D7300u, 0x0D740Au, 0x0D7E4Au, 0x0D7F5Au, 0x0D8000u,
    0x0DB001u, 0x0DB800u, 0x0E1008u, 0x0E1600u, 0x0E500Bu, 0x0E5201u, 0x0E5500u, 0x0F1004u, 0x0F1300u, 0x0F690Bu,
    0x0F6A00u, 0x0FA006u, 0x0FA400u, 0x0FF00Au, 0x0FF400u, 0x101E2Au, 0x102600u, 0x10AB5Au, 0x10AE4Au, 0x10AF7Au,
    0x10B000u, 0x11000Cu, 0x1102A9u, 0x11031Au, 0x110500u, 0x157106u, 0x157308u, 0x157401u, 0x157702u, 0x157A01u,
    0x157B00u, 0x15B106u, 0x15BB00u, 0x15BD06u, 0x15C300u, 0x16110Bu, 0x161200u);
// SURFACE_KINDS end
fn surface_kind(layer: u32) -> u32 {
    var lo = 0u;
    var hi = SURFACE_RUN_COUNT;
    for (var i = 0u; i < 9u; i++) {
        let mid = (lo + hi) / 2u;
        if (SURFACE_RUNS[mid] >> 8u) <= layer { lo = mid; } else { hi = mid; }
    }
    return SURFACE_RUNS[lo] & 255u;
}

// `variant.w` has bits 7 and 29 to 31 free.
fn family_bits(kind: u32) -> u32 {
    return ((kind & 7u) << 29u) | ((kind & 8u) << 4u);
}
fn family_of(variant: i32) -> u32 {
    let bits = bitcast<u32>(variant);
    return (bits >> 29u) | ((bits >> 4u) & 8u);
}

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

// Relief, how much rain darkens it, how much it shines wet, puddles.
const FAMILY_BODY = array<vec4<f32>, 16>(
    vec4<f32>(0.8, 0.22, 0.2, 0.0), // matte
    vec4<f32>(1.0, 0.36, 0.6, 1.0), // ground
    vec4<f32>(0.7, 0.2, 0.85, 1.0), // polished
    vec4<f32>(0.5, 0.08, 0.9, 0.0), // ceramic
    vec4<f32>(0.55, 0.0, 0.6, 0.0), // metal
    vec4<f32>(0.6, 0.0, 0.7, 0.0), // gem
    vec4<f32>(0.5, 0.0, 0.6, 0.0), // ice
    vec4<f32>(1.0, 0.32, 0.6, 1.0), // ore
    vec4<f32>(0.5, 0.0, 0.0, 0.0), // soft
    vec4<f32>(0.7, 0.0, 0.0, 0.0), // leaf
    vec4<f32>(0.0, 0.0, 0.0, 0.0), // plant
    vec4<f32>(0.85, 0.3, 0.4, 0.0), // wood
    vec4<f32>(0.65, 0.24, 0.16, 0.0), // turf
    vec4<f32>(0.0, 0.0, 0.0, 0.0), vec4<f32>(0.0, 0.0, 0.0, 0.0), vec4<f32>(0.0, 0.0, 0.0, 0.0));
// The highlight's sharpness and strength, reflectance facing the viewer,
// and how much of the reflection takes the surface's colour.
fn family_gloss(family: u32) -> vec4<f32> {
    switch family {
        case POLISHED: { return vec4<f32>(36.0, 0.2, 0.03, 0.0); }
        case CERAMIC: { return vec4<f32>(110.0, 0.5, 0.05, 0.0); }
        case METAL: { return vec4<f32>(44.0, 0.8, 0.4, 1.0); }
        case GEM: { return vec4<f32>(140.0, 0.85, 0.07, 0.6); }
        case ICY: { return vec4<f32>(170.0, 1.5, 0.06, 0.0); }
        case ORE: { return vec4<f32>(48.0, 0.9, 0.0, 0.6); }
        case LEAF: { return vec4<f32>(12.0, 0.07, 0.0, 0.5); }
        default: { return vec4<f32>(1.0, 0.0, 0.0, 0.0); }
    }
}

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

// The finished colour of an opaque or cutout face before emission and fog.
// `dx` and `dy` are the derivatives of `uv`, `px` and `py` of the position.
// `albedo` has its biome colour and cracks. Called only with Surface Detail
// on (g.detail.y). Each texel of the art gets one tilt and one highlight,
// so the detail stays pixel art, and it fades before texels reach a pixel.
fn surface_detail(in: VsOut, albedo: vec3<f32>, uv: vec2<f32>, layer: u32, dx: vec2<f32>, dy: vec2<f32>,
                  px: vec3<f32>, py: vec3<f32>) -> vec3<f32> {
    let family = family_of(in.variant.w);
    let body = FAMILY_BODY[family];
    let gloss = family_gloss(family);
    let n = in.normal;
    let sky = in.light.x;
    let shadow = sunlight(in.rel, n, sky, in.light.y);
    var light = base_lighting(in) * shadow;
    if g.switches.x > 0.5 { light += dynamic_light(in.rel, n); }

    // The light that moves: the sun or the moon, where it reaches.
    let moon = g.sun.y < 0.0;
    let dir = select(g.sun.xyz, -g.sun.xyz, moon);
    let dusk = 1.0 - smoothstep(0.05, 0.45, dir.y);
    var beam = mix(vec3<f32>(1.0, 0.96, 0.86), vec3<f32>(1.1, 0.72, 0.42), dusk);
    if moon { beam = vec3<f32>(0.10, 0.14, 0.22); }
    var reach = smoothstep(0.8, 1.0, sky) * smoothstep(0.0, 0.12, dir.y) * (1.0 - g.params.w);
    if g.environment.x > 0.5 { reach = 0.0; }
    let visible = reach * smoothstep(0.7, 0.97, shadow.r);

    // Directions of the texture on the face, one block long on a whole one.
    let det = dx.x * dy.y - dx.y * dy.x;
    var pu = vec3<f32>(0.0);
    var pv = vec3<f32>(0.0);
    var near = 1.0 - smoothstep(0.3, 0.8, 16.0 * max(length(dx), length(dy)));
    if near > 0.0 && abs(det) > 1e-14 {
        pu = (px * dy.y - py * dx.y) / det;
        pv = (py * dx.x - px * dy.x) / det;
    }
    let spans = vec2<f32>(dot(pu, pu), dot(pv, pv));
    if any(spans < vec2<f32>(0.6)) || any(spans > vec2<f32>(1.6)) { near = 0.0; }
    let center = (floor(uv * 16.0) + 0.5) * TEXEL;

    var tilt = vec3<f32>(0.0);
    var gain = 1.0;
    if near * body.x > 0.0 {
        let u = vec2<f32>(TEXEL, 0.0);
        let v = vec2<f32>(0.0, TEXEL);
        let slope = vec2<f32>(
            relief_height(center + u, layer) - relief_height(center - u, layer),
            relief_height(center + v, layer) - relief_height(center - v, layer));
        tilt = -(pu * slope.x + pv * slope.y) * (1.3 * body.x * near);
        tilt /= sqrt(1.0 + dot(tilt, tilt));
        // Open sky above gives every face some form, as painted art is lit
        // from above, and the sun adds its own direction.
        let facing = smoothstep(0.0, 0.25, dot(n, dir));
        let toward = vec3<f32>(0.2, 0.62, 0.26) + dir * (0.8 * visible * facing);
        gain = clamp(1.0 + dot(tilt, toward), 0.7, 1.35);
        if g.detail.y > 1.5 && visible * facing > 0.02 {
            // High: higher texels toward the sun shade the ones behind.
            let on_face = vec2<f32>(dot(dir, pu), dot(dir, pv));
            let widest = max(max(abs(on_face.x), abs(on_face.y)), 1e-3);
            let march = on_face * (TEXEL / widest);
            let rise = 0.1 * dot(dir, n) / widest;
            let own = relief_height(center, layer);
            var hidden = 0.0;
            for (var i = 1.0; i < 3.5; i += 1.0) {
                hidden = max(hidden, relief_height(center + march * i, layer) - own - rise * i);
            }
            gain *= 1.0 - 0.3 * near * body.x * visible * facing * smoothstep(0.01, 0.14, hidden);
        }
    }

    // One view direction for a whole texel up close, so a highlight lights
    // texels rather than sliding across them.
    let seat = in.rel + (pu * (center.x - uv.x) + pv * (center.y - uv.y)) * near;
    let view = normalize(eye_at() - seat);
    let grain = normalize(n + 0.6 * tilt);

    var base = albedo * gain;
    // Rain on ground that sees the whole sky.
    let wet = g.wind.w * smoothstep(0.7, 0.95, n.y) * smoothstep(0.94, 0.99, sky);
    var puddle = 0.0;
    var rings = 0.0;
    if wet > 0.0 {
        let p = (floor((seat.xz + g.environment.zw) * 16.0) + 0.5) * TEXEL;
        if body.w > 0.5 {
            let level = 0.68 * ground_noise(p, 4.0) + 0.32 * ground_noise(p, 1.0);
            let line = mix(0.95, 0.53, wet);
            // Crisp up close, softer where a texel nears a pixel.
            puddle = smoothstep(line, line + mix(0.03, 0.008, near), level);
            base *= 1.0 - 0.25 * wet * smoothstep(line - 0.06, line, level);
            if puddle > 0.0 && near > 0.0 { rings = puddle_rings(p) * puddle * near * wet; }
        }
        base *= 1.0 - body.y * wet;
        // Water fills the relief.
        base = mix(base, albedo * (1.0 - body.y * wet) * 0.5, puddle);
    }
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

    var strength = gloss.y;
    if family == ORE {
        // The stone around a gem stays matte.
        let most = max(max(albedo.r, albedo.g), albedo.b);
        let least = min(min(albedo.r, albedo.g), albedo.b);
        strength *= smoothstep(0.3, 0.6, (most - least) / max(most, 0.02));
    }
    if strength * visible > 0.0 {
        let lit = smoothstep(0.0, 0.2, dot(n, dir));
        let halfway = normalize(dir + view);
        let shine = pow(max(dot(grain, halfway), 0.0), gloss.x) * strength * lit * visible;
        let tint = mix(vec3<f32>(1.0), albedo * 1.4, gloss.w);
        let glint = beam * tint * shine;
        // Only metal and ice may outshine the display.
        let room = select(max(vec3<f32>(0.95) - color, vec3<f32>(0.0)), vec3<f32>(1.0), family == METAL || family == ICY);
        color += glint * room;
    }

    if family == LEAF || family == PLANT {
        // Looking toward the sun, thin leaves pass its light on.
        let toward = max(dot(-view, dir), 0.0);
        let through = 0.1 + 0.9 * toward * toward * toward * toward;
        var open = reach * smoothstep(0.7, 0.97, shadow.r);
        if family == LEAF {
            // A leaf cube shades its own far side. Ask past the crown's edge
            // instead, so its rim glows and its heart stays dark.
            open = reach;
            if open * through > 0.02 {
                open *= smoothstep(0.7, 0.97, sunlight(in.rel + dir * 2.4, dir, sky, in.light.y).r);
            }
        }
        color += albedo * vec3<f32>(1.15, 1.05, 0.35) * beam * (0.75 * through * open) * max(vec3<f32>(1.0) - color, vec3<f32>(0.0));
    }
    return color;
}
