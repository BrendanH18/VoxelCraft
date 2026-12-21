// The HDR image's alpha from the opaque world pass (round 2;
// docs/graphics.md#the-material-code): what screen reflections (T2) and
// contact and coloured shadows (T8) need to know about a pixel. Readers take
// it from the opaque copy (`scene_image`), since translucent blending changes
// the live image's alpha. Every fragment the opaque pass keeps writes
// `material_alpha`: terrain (`shaded` in chunk.wgsl), actors (entity.wgsl's
// `fs_main`), block models and hands (block_model.wgsl's `fs_main`), solid
// particles and the sky.
//
// 1.0 is plain. Otherwise the alpha is 2.0 + code, an integer 0 to 2045,
// which f16 holds exactly:
//
// - bits 0-3: the surface's reflective class, MATERIAL_* below, 0 for none;
// - bits 4-5: how much of that reflection the world pass already filled with
//   the sky, in thirds (`material_sky`). Screen reflections put the world in
//   its place, so the rest of the class's reflection is theirs to add;
// - bits 6-9: the sun share, 0 to 15 (T8), the part of the pixel's light
//   that is direct sun or moon light after the sun map's shadow;
// - bit 10: reserved.
//
// Plain must stay exactly 1.0 outside the world pass of an Enhanced view with
// screen reflections or contact or coloured shadows on: the same shaders draw
// in Classic, into the frame on a device without the effects, into the
// inventory portrait (whose alpha is its coverage) and, in entity.wgsl, the
// blended actors (whose alpha is a blend factor). The decoders give plain a
// mirror of 0, a roughness of 1 and no sun.

const MATERIAL_NONE: u32 = 0u;
// Dry terrain, by Surface Detail's family (surface_common.wgsl): polished stone,
// glazed and ceramic blocks, metal, gems and obsidian, ice.
const MATERIAL_POLISHED: u32 = 1u;
const MATERIAL_CERAMIC: u32 = 2u;
const MATERIAL_METAL: u32 = 3u;
const MATERIAL_GEM: u32 = 4u;
const MATERIAL_ICY: u32 = 5u;
// Rain's film on open ground, four strengths (MATERIAL_WETNESS), then a
// puddle covering a third, two thirds or all of a pixel.
const MATERIAL_WET: u32 = 6u;
const MATERIAL_PUDDLE: u32 = 10u;
// What another surface asks for with `material_alpha(mirror, rough, ...)`.
const MATERIAL_GENERIC: u32 = 13u;

// Per class: reflectance facing the viewer, what it gains toward a grazing
// view (times (1 - cos)^5), roughness, and how much of the reflection takes
// the surface's colour. The dry classes follow `family_gloss` in surface_common.wgsl
// (gloss.z, then (1 - gloss.z) * min(1, 2 * gloss.y) / 2, then gloss.w), the
// sky's reflection there, which screen reflections replace: a test reads both
// tables. Roughness is screen reflections' own.
const MATERIAL_CLASSES = array<vec4<f32>, 16>(
    vec4<f32>(0.0, 0.0, 1.0, 0.0), // none
    vec4<f32>(0.03, 0.194, 0.45, 0.0), // polished
    vec4<f32>(0.05, 0.475, 0.2, 0.0), // ceramic
    vec4<f32>(0.4, 0.3, 0.3, 1.0), // metal
    vec4<f32>(0.07, 0.465, 0.12, 0.6), // gem
    vec4<f32>(0.06, 0.47, 0.06, 0.0), // ice
    vec4<f32>(0.0, 0.0, 0.12, 0.0), vec4<f32>(0.0, 0.0, 0.12, 0.0), // wet
    vec4<f32>(0.0, 0.0, 0.12, 0.0), vec4<f32>(0.0, 0.0, 0.12, 0.0),
    vec4<f32>(0.0, 0.0, 0.03, 0.0), vec4<f32>(0.0, 0.0, 0.02, 0.0), // puddles
    vec4<f32>(0.0, 0.0, 0.0, 0.0),
    vec4<f32>(0.08, 0.46, 0.25, 0.0), // generic
    vec4<f32>(0.25, 0.37, 0.2, 0.0),
    vec4<f32>(0.6, 0.2, 0.25, 1.0));
// A wet class's FAMILY_BODY.z (surface_common.wgsl) times how open the ground is.
const MATERIAL_WETNESS = vec4<f32>(0.18, 0.4, 0.65, 0.87);

fn material_class_of(family: u32) -> u32 {
    switch family {
        case 2u: { return MATERIAL_POLISHED; } // POLISHED
        case 3u: { return MATERIAL_CERAMIC; } // CERAMIC
        case 4u: { return MATERIAL_METAL; } // METAL
        case 5u: { return MATERIAL_GEM; } // GEM
        case 6u: { return MATERIAL_ICY; } // ICY
        default: { return MATERIAL_NONE; }
    }
}

// The share of the view a class mirrors, where `cos` is the cosine between
// the face's normal and the way to the eye and `up` the normal's height.
// For the sky Surface Detail works the same out per texel (`mirror` in
// surface_detail), and the two must agree, or the world would come in
// stronger or weaker than the sky it replaces.
fn material_share(kind: u32, cos: f32, up: f32) -> f32 {
    let x = 1.0 - clamp(cos, 0.0, 1.0);
    let x3 = x * x * x;
    let c = MATERIAL_CLASSES[kind & 15u];
    if kind >= MATERIAL_WET && kind < MATERIAL_GENERIC {
        // Rain on ground that faces the sky: `wet` in surface_detail.
        let film = g.wind.w * smoothstep(0.7, 0.95, up) * (0.05 + 0.75 * x3);
        if kind < MATERIAL_PUDDLE { return MATERIAL_WETNESS[kind - MATERIAL_WET] * film; }
        let puddle = f32(kind - MATERIAL_PUDDLE + 1u) / 3.0;
        return mix(0.6 * film, 0.34 + 0.62 * x3, puddle);
    }
    return c.x + c.y * x3 * x * x;
}

// How rough a class is, 0 sharp to 1 dull.
fn material_roughness(kind: u32) -> f32 {
    return MATERIAL_CLASSES[kind & 15u].z;
}

// How much of a class's reflection takes the surface's colour.
fn material_tint(kind: u32) -> f32 {
    return MATERIAL_CLASSES[kind & 15u].w;
}

// What terrain's surface_detail noted for this fragment (`material_note`):
// the class and the sky's thirds, 0 for nothing.
var<private> material_noted: u32 = 0u;

fn material_codes() -> bool {
    return (g.levels.x > 0.0 || g.switches.z > 0.0 || g.switches.w > 0.0) && g.shadows.w == 0.0;
}

// Surface Detail's reflection of the sky, for screen reflections. `family`
// is the texel's family, `wet` how wet it is (`wet * body.z`), `puddle` how
// much of it a puddle covers, `sky` the share of its colour that became the
// sky (`mirror * access`, 0 where none did), `view` the way from the
// fragment to the eye and `pixel` its place in the view, for the dither.
// Only axis-aligned faces: screen reflections find their normal from depth.
fn material_note(family: u32, wet: f32, puddle: f32, sky: f32, normal: vec3<f32>, view: vec3<f32>, pixel: vec2<f32>) {
    if g.levels.x <= 0.0 || g.shadows.w != 0.0 { return; }
    if max(abs(normal.x), max(abs(normal.y), abs(normal.z))) < 0.99 { return; }
    let cos = dot(normal, view);
    var kind = material_class_of(family);
    if puddle > 1.0 / 6.0 {
        kind = MATERIAL_PUDDLE + min(u32(puddle * 3.0 + 0.5), 3u) - 1u;
    } else if wet > 0.0 {
        // How open the ground is, in the stage's own terms: it knows the
        // rain and the face, not the sky light.
        let open = wet / max(g.wind.w * smoothstep(0.7, 0.95, normal.y), 1e-3);
        var level = 0u;
        for (var i = 1u; i < 4u; i++) {
            if open > 0.5 * (MATERIAL_WETNESS[i - 1u] + MATERIAL_WETNESS[i]) { level = i; }
        }
        let film = MATERIAL_WET + level;
        if material_share(film, cos, normal.y) > material_share(kind, cos, normal.y) { kind = film; }
    }
    if kind == MATERIAL_NONE { return; }
    let share = material_share(kind, cos, normal.y);
    if share <= 0.001 { return; }
    // Thirds, dithered over the pixels: the stage averages four of them.
    let dither = fract(52.9829189 * fract(dot(pixel, vec2<f32>(0.06711056, 0.00583715))));
    let thirds = min(u32(clamp(sky / share, 0.0, 1.0) * 3.0 + dither), 3u);
    material_noted = kind | (thirds << 4u);
}

// The alpha for a fragment of the opaque world pass. `mirror` is the share
// of light a surface reflects facing the viewer, 0 to 1, and `rough` how far
// it spreads it, for a surface without terrain's own classes (none uses it
// yet): it takes the nearest generic class, whose sky nothing has drawn.
// `sun` is the share of its light that is direct sun or moon light, 0 to 1
// (T8). Terrain's class comes from `material_note`.
fn material_alpha(mirror: f32, rough: f32, sun: f32) -> f32 {
    if !material_codes() { return 1.0; }
    var code = material_noted;
    if code == 0u && mirror > 0.0 && g.levels.x > 0.0 {
        code = MATERIAL_GENERIC + select(select(0u, 1u, mirror > 0.16), 2u, mirror > 0.45);
    }
    code |= u32(clamp(round(sun * 15.0), 0.0, 15.0)) << 6u;
    if code == 0u { return 1.0; }
    return 2.0 + f32(code);
}

// The code of an alpha from the opaque copy, 0 for plain.
fn material_code(a: f32) -> u32 {
    if a < 1.5 { return 0u; }
    return u32(a - 1.5);
}

fn material_class(a: f32) -> u32 {
    return material_code(a) & 15u;
}

// The share of the class's reflection the world pass gave the sky, 0 to 1.
fn material_sky(a: f32) -> f32 {
    return f32((material_code(a) >> 4u) & 3u) / 3.0;
}

// How much the surface mirrors facing the viewer, 0 for plain.
fn material_mirror(a: f32) -> f32 {
    let kind = material_class(a);
    if kind == MATERIAL_NONE { return 0.0; }
    return material_share(kind, 1.0, 1.0);
}

// How rough it is, 1 for plain.
fn material_rough(a: f32) -> f32 {
    return material_roughness(material_class(a));
}

// The share of the pixel's light that is direct sun or moon light, 0 for
// plain (T8).
fn material_sun(a: f32) -> f32 {
    return f32((material_code(a) >> 6u) & 15u) / 15.0;
}
