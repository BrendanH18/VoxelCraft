// Material families, and what weather and light do to a surface, for
// Surface Detail (docs/graphics.md). Terrain (surface.wgsl), actors
// (entity.wgsl) and block models (block_model.wgsl) share it. Everything
// here is called only with Surface Detail on (g.detail.y).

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

// Runs of layers: the first layer, then a byte of movement and family. A
// run lasts until the next. `render::surfaces` works the table out
// from the block registry and fails when this copy is out of date.
// SURFACE_KINDS begin
const SURFACE_RUN_COUNT: u32 = 342u;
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
    0x046304u, 0x04640Bu, 0x046500u, 0x046708u, 0x046800u, 0x047204u, 0x047300u, 0x047F0Bu, 0x048000u, 0x050A0Bu,
    0x050B00u, 0x05140Au, 0x051500u, 0x051B0Cu, 0x051F0Bu, 0x052908u, 0x052B00u, 0x052C0Au, 0x052E2Au, 0x05318Au,
    0x053501u, 0x05360Au, 0x053700u, 0x05390Bu, 0x053F00u, 0x057805u, 0x057900u, 0x05AA0Cu, 0x05AC01u, 0x05AE0Cu,
    0x05B001u, 0x05B308u, 0x05B506u, 0x05B601u, 0x05B70Au, 0x05C105u, 0x05CB02u, 0x05CC00u, 0x05D0A9u, 0x05D28Au,
    0x05D60Au, 0x05D77Au, 0x05D800u, 0x05DA0Au, 0x05DB4Au, 0x05DC5Au, 0x05DDEAu, 0x05DFBAu, 0x05E0CAu, 0x05E1DAu,
    0x05E20Au, 0x05E608u, 0x05E803u, 0x05EC08u, 0x05EE00u, 0x05FC0Au, 0x0610A9u, 0x06143Au, 0x06180Bu, 0x061F6Au,
    0x06223Au, 0x06230Bu, 0x062700u, 0x06288Au, 0x062A2Au, 0x06334Au, 0x06345Au, 0x06354Au, 0x06365Au, 0x06374Au,
    0x06385Au, 0x06394Au, 0x063A5Au, 0x063B4Au, 0x063C5Au, 0x063D4Au, 0x063E5Au, 0x063F00u, 0x06409Au, 0x06413Au,
    0x064500u, 0x064808u, 0x064C00u, 0x06D90Bu, 0x06DF00u, 0x06E104u, 0x06E30Bu, 0x06E508u, 0x06E600u, 0x06F00Bu,
    0x07C100u, 0x07D002u, 0x07D101u, 0x07D802u, 0x07DA01u, 0x07DB02u, 0x07E301u, 0x07EF05u, 0x07F103u, 0x07F200u,
    0x07F302u, 0x07F400u, 0x085104u, 0x087402u, 0x08980Au, 0x089900u, 0x096308u, 0x097400u, 0x098508u, 0x099800u,
    0x0A1004u, 0x0A1400u, 0x0A1508u, 0x0A1600u, 0x0A3C01u, 0x0A3E00u, 0x0A770Bu, 0x0A7B03u, 0x0A7E0Bu, 0x0A8404u,
    0x0A9002u, 0x0A9C0Bu, 0x0AA004u, 0x0AA402u, 0x0AA800u, 0x0AD108u, 0x0AE100u, 0x0B1008u, 0x0B1400u, 0x0B183Au,
    0x0B1A1Au, 0x0B1B4Au, 0x0B1C5Au, 0x0B1D0Au, 0x0B1E00u, 0x0BB00Au, 0x0BBC2Au, 0x0BC00Bu, 0x0BC808u, 0x0BC900u,
    0x0D0004u, 0x0D0602u, 0x0D0C00u, 0x0D2B01u, 0x0D2D2Au, 0x0D2F00u, 0x0D702Au, 0x0D7300u, 0x0D740Au, 0x0D7E4Au,
    0x0D7F5Au, 0x0D8000u, 0x0DB001u, 0x0DB800u, 0x0E1008u, 0x0E1600u, 0x0E500Bu, 0x0E5201u, 0x0E5500u, 0x0F1004u,
    0x0F1300u, 0x0F690Bu, 0x0F6A00u, 0x0FA006u, 0x0FA400u, 0x0FF00Au, 0x0FF400u, 0x101E2Au, 0x102600u, 0x10AB5Au,
    0x10AE4Au, 0x10AF7Au, 0x10B000u, 0x11000Cu, 0x1102A9u, 0x11031Au, 0x110500u, 0x157106u, 0x157308u, 0x157401u,
    0x157702u, 0x157A01u, 0x157B00u, 0x15B106u, 0x15BB00u, 0x15BD06u, 0x15C300u, 0x16110Bu, 0x161200u, 0x162801u,
    0x162A0Bu, 0x162C00u);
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


// ---- Weather by biome ---------------------------------------------------

// T7's two `extra` slots (render/surface.rs): [0].x packs how wet open
// ground is and how white snowfall has made it, 6 bits each, then the
// last cell's code; [0].y is the eye's height in blocks; [0].zw and [1]
// hold the other cells, four 6-bit codes a float. The cells are 32 blocks
// square, 5 x 5 round the eye's, aligned to the world.
const WEATHER_CELL: f32 = 32.0;
// A cell's code: 0 to 59 snows from height 64 + 4 code up and rains
// below, then these.
const SNOW_EVERYWHERE: u32 = 60u;
const RAIN_ONLY: u32 = 61u;
const DRY: u32 = 62u;

fn weather_code(cell: vec2<i32>) -> u32 {
    let c = clamp(cell, vec2<i32>(0), vec2<i32>(4));
    let n = u32(c.y * 5 + c.x);
    if n == 24u { return (u32(g.extra[EXTRA_SURFACES].x) >> 12u) & 63u; }
    let word = n / 4u + 2u;
    return (u32(g.extra[EXTRA_SURFACES + word / 4u][word % 4u]) >> (6u * (n % 4u))) & 63u;
}

// Rain (x) and snow (y) falling on a cell at world height `y`.
fn weather_kind(cell: vec2<i32>, y: f32) -> vec2<f32> {
    let code = weather_code(cell);
    if code == DRY { return vec2<f32>(0.0); }
    if code == RAIN_ONLY { return vec2<f32>(1.0, 0.0); }
    if code == SNOW_EVERYWHERE || y >= 64.5 + 4.0 * f32(code) { return vec2<f32>(0.0, 1.0); }
    return vec2<f32>(1.0, 0.0);
}

// How wet (x) and how snowy (y) the weather has made open surfaces at a
// camera-relative point, 0 to 1. The cells blend over 32 blocks, so a
// biome's edge is soft and never jumps as the eye moves.
fn surface_weather(rel: vec3<f32>) -> vec2<f32> {
    let packed = u32(g.extra[EXTRA_SURFACES].x);
    let amount = vec2<f32>(f32(packed & 63u), f32((packed >> 6u) & 63u)) / 63.0;
    if amount.x + amount.y <= 0.0 { return vec2<f32>(0.0); }
    // The eye's place in its cell, from its place in the 128 blocks.
    let m = g.environment.zw - WEATHER_CELL * floor(g.environment.zw / WEATHER_CELL);
    let s = (rel.xz + m) / WEATHER_CELL + 1.5;
    let i = vec2<i32>(floor(s));
    let f = s - floor(s);
    let y = rel.y + g.extra[EXTRA_SURFACES].y;
    let near = mix(weather_kind(i, y), weather_kind(i + vec2<i32>(1, 0), y), f.x);
    let far = mix(weather_kind(i + vec2<i32>(0, 1), y), weather_kind(i + vec2<i32>(1, 1), y), f.x);
    return mix(near, far, f.y) * amount;
}

// ---- Light that makes highlights ----------------------------------------

// The sun, or the moon by night: the way to it, its colour, and how much of
// it reaches open ground (none in rain, below the horizon, in the Nether
// and the End).
struct Beam {
    dir: vec3<f32>,
    color: vec3<f32>,
    reach: f32,
};
fn sky_beam() -> Beam {
    let moon = g.sun.y < 0.0;
    let dir = select(g.sun.xyz, -g.sun.xyz, moon);
    let dusk = 1.0 - smoothstep(0.05, 0.45, dir.y);
    var color = mix(vec3<f32>(1.0, 0.96, 0.86), vec3<f32>(1.1, 0.72, 0.42), dusk);
    if moon { color = vec3<f32>(0.16, 0.21, 0.32); }
    var reach = smoothstep(0.0, 0.12, dir.y) * (1.0 - g.params.w);
    if g.environment.x > 0.5 { reach = 0.0; }
    return Beam(dir, color, reach);
}

// The light lamps give a surface at block light `block` (0 to 1), linear:
// the lightmap's block term alone.
fn lamp_light(block: f32) -> vec3<f32> {
    let p = (2.0 * block - 1.0) * (2.0 * block - 1.0);
    let c = mix(g.block_tint.rgb, vec3<f32>(1.0), 0.9 * p) * (light_brightness(block) * g.lightmap.x);
    return from_srgb(lightmap(c)) * smoothstep(0.02, 0.2, block);
}

// A highlight of sharpness `sharp` on a surface facing `n`, lit from `l`
// and seen from `v`, all unit vectors. It fades out as the light grazes.
fn highlight(n: vec3<f32>, l: vec3<f32>, v: vec3<f32>, sharp: f32) -> f32 {
    let h = normalize(l + v);
    return pow(max(dot(n, h), 0.0), sharp) * smoothstep(0.0, 0.2, dot(n, l));
}

// A whole number per texel, from two integer coordinates.
fn texel_hash(a: i32, b: i32, c: i32) -> f32 {
    var h = bitcast<u32>(a) * 73856093u ^ bitcast<u32>(b) * 19349663u ^ bitcast<u32>(c) * 83492791u;
    h = (h ^ (h >> 13u)) * 1274126177u;
    h = h ^ (h >> 16u);
    return f32(h & 0xFFFFu) / 65535.0;
}

// ---- Actors and block models ---------------------------------------------

// Rain and highlights on a mob, a player, armour or a block model
// (entity.wgsl, block_model.wgsl), which have no relief or puddles. Rain
// darkens the colour by up to `soak` and leaves a sharp sheen, and the
// material (`gloss`, as family_gloss gives it) catches the sun, the moon
// and lamps. `color` is lit, `albedo` the surface's own colour, `n` its
// facing with the texel's own lean, `light` its sky and block light, 0 to
// 1, `seen` how much sun reaches it (`sunlight`), and `hue` Coloured
// Light's for lamps.
fn actor_surface(color: vec3<f32>, albedo: vec3<f32>, n: vec3<f32>, rel: vec3<f32>, light: vec2<f32>, seen: f32,
                 gloss: vec4<f32>, soak: f32, hue: vec3<f32>) -> vec3<f32> {
    let wet = surface_weather(rel).x * smoothstep(0.9, 0.99, light.x) * (0.6 + 0.4 * smoothstep(0.0, 0.9, n.y))
        * step(-0.5, n.y);
    var c = color * (1.0 - soak * wet);
    let film = 0.6 * wet;
    if gloss.y + film <= 0.0 { return c; }
    // The eye, as scene.wgsl's `eye_at` finds it, so mirrors see it right.
    let eye = g.inv_view_proj[2];
    let view = normalize(eye.xyz / eye.w - rel);
    let tint = mix(vec3<f32>(1.0), albedo * 1.4, gloss.w);
    // Metal may outshine the display, and so may water.
    let room = mix(max(vec3<f32>(0.95) - c, vec3<f32>(0.0)), vec3<f32>(1.0), max(film, select(0.0, 1.0, gloss.y >= 0.6)));
    let sky = sky_beam();
    let visible = smoothstep(0.8, 1.0, light.x) * sky.reach * smoothstep(0.7, 0.97, seen);
    if visible > 0.0 {
        let shine = tint * (highlight(n, sky.dir, view, gloss.x) * gloss.y) + highlight(n, sky.dir, view, 200.0) * film;
        c += sky.color * shine * (visible * room);
    }
    if light.y > 0.05 {
        // Lamps are most often above and to the side.
        let l = normalize(n + vec3<f32>(0.0, 0.7, 0.0));
        let shine = tint * (highlight(n, l, view, max(0.5 * gloss.x, 8.0)) * gloss.y) + highlight(n, l, view, 90.0) * film;
        c += lamp_light(light.y) * hue * shine * room;
    }
    return c;
}
