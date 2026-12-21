// Light a surface gives off beyond its lit texel, in linear HDR, so it
// blooms: glowstone, lava, lit lamps, eyes. `layer` is a block texture
// layer (NO_LAYER for a skin or paint), `block` the block light on the
// surface, 0 to 1. Called only with Bloom on (g.stages.y). Return 0 for a
// surface that only reflects light.
const NO_LAYER: u32 = 0xFFFFFFFFu;

// How a light's texture splits into the part that shines and the rest.
// x: what its brightest texels gain, as a multiple of their colour.
// y: the brightness (largest channel, linear) where texels start to shine.
// z: how much colour a texel needs, 0 to 1, so a flame shines and the pale
//    stone or iron round it doesn't.
// A test in post/bloom.rs keeps these in step with the blocks that give
// light. A layer that an unlit block also draws can't be here.
fn lamp(layer: u32) -> vec3<f32> {
    switch layer {
        // Glowstone, redstone lamp, shroomlight.
        case 25u, 1121u: { return vec3<f32>(1.6, 0.3, 0.2); }
        case 1323u: { return vec3<f32>(1.4, 0.5, 0.2); }
        // Sea lantern, froglights, beacon, conduit, End rod.
        case 1515u, 708u, 709u, 989u, 532u: { return vec3<f32>(1.2, 0.55, 0.0); }
        case 3137u, 3138u, 3139u, 3140u, 3141u, 3142u, 3143u, 3144u, 3145u: { return vec3<f32>(1.2, 0.45, 0.0); }
        // Fire, soul fire, torches, lit candle wicks.
        case 89u, 1300u: { return vec3<f32>(1.5, 0.4, 0.1); }
        case 45u, 1334u, 1116u, 4108u: { return vec3<f32>(2.0, 0.35, 0.1); }
        // Lanterns. Copper is nearly as bright as the light it holds: copper
        // lanterns and torches, and lit copper bulbs.
        case 1761u, 1762u: { return vec3<f32>(2.2, 0.35, 0.2); }
        case 2141u, 2159u, 2177u, 2195u, 2200u: { return vec3<f32>(3.0, 0.76, 0.2); }
        case 2133u, 2135u, 2151u, 2153u, 2169u, 2171u, 2187u, 2189u: { return vec3<f32>(1.8, 0.82, 0.2); }
        // Lit furnace, smoker and blast furnace fronts, jack o'lantern,
        // campfire embers.
        case 52u, 497u, 503u, 526u: { return vec3<f32>(2.5, 0.55, 0.5); }
        case 2630u, 2631u, 2632u, 2636u, 2637u, 2638u, 4105u, 4106u: { return vec3<f32>(2.5, 0.5, 0.4); }
        // Lava, in a cauldron too: all of it shines, far off as well, where
        // its texels blend to a darker orange. Magma only in its cracks.
        case 46u, 2580u: { return vec3<f32>(2.6, 0.15, 0.5); }
        case 254u: { return vec3<f32>(1.4, 0.45, 0.5); }
        // Nether portal, End portal and gateway, crying obsidian.
        case 81u: { return vec3<f32>(2.6, 0.2, 0.3); }
        case 168u, 1400u: { return vec3<f32>(1.8, 0.28, 0.3); }
        // A respawn anchor's charges.
        case 2623u, 2624u, 2625u, 2626u, 2628u: { return vec3<f32>(2.0, 0.6, 0.4); }
        // Glow berries, glow lichen, sea pickles, amethyst, ice crystals.
        case 1491u, 1493u: { return vec3<f32>(2.0, 0.6, 0.5); }
        case 2768u, 1506u, 1507u, 1508u, 1509u, 4259u: { return vec3<f32>(0.9, 0.5, 0.3); }
        case 1477u, 1478u, 1481u, 1482u, 5565u, 5566u: { return vec3<f32>(0.5, 0.6, 0.2); }
        // Trial spawners and vaults in use.
        case 3761u, 3763u, 3767u, 3769u: { return vec3<f32>(1.8, 0.45, 0.5); }
        case 3773u, 3774u, 3780u, 3781u, 4298u, 4299u: { return vec3<f32>(1.6, 0.74, 0.3); }
        // Sculk: a catalyst's specks and an active sensor's tendrils.
        case 2771u, 2772u, 2773u, 2774u, 2778u, 2779u, 3602u, 3603u: { return vec3<f32>(1.2, 0.35, 0.6); }
        default: { return vec3<f32>(0.0); }
    }
}

// Darkness closes in on lamps as it does on everything they light.
fn shining() -> f32 {
    return clamp(1.0 - 1.5 * g.effects.z, 0.0, 1.0);
}

fn saturation(c: vec3<f32>) -> f32 {
    let peak = max(c.r, max(c.g, c.b));
    return (peak - min(c.r, min(c.g, c.b))) / max(peak, 1e-3);
}

fn emission(layer: u32, albedo: vec3<f32>, block: f32) -> vec3<f32> {
    let kind = lamp(layer);
    if kind.x <= 0.0 { return vec3<f32>(0.0); }
    let peak = max(albedo.r, max(albedo.g, albedo.b));
    let hot = smoothstep(kind.y, min(kind.y + 0.45, 1.0), peak)
        * smoothstep(kind.z - 0.12, kind.z + 0.12, saturation(albedo));
    return albedo * (kind.x * hot * shining());
}

// The same for a texel the world's light does not reach: a mob's eyes, a
// beam, a flame. Its ordinary colour is already drawn at full light. Pale
// ones are name tags and signs, which have to stay readable.
fn own_light(albedo: vec3<f32>) -> vec3<f32> {
    return albedo * (1.5 * smoothstep(0.25, 0.7, saturation(albedo)) * shining());
}

// Lit redstone ore draws the unlit ore's layers, so the table can't name
// it. With Surface Detail and Coloured Light on, surface.wgsl asks the
// light volume whether the ore's cell gives light and adds this. A test in
// post/bloom.rs keeps the layers the ores'.
fn redstone_ore(layer: u32) -> bool {
    return layer == 188u || layer == 211u;
}
fn lit_ore_emission(albedo: vec3<f32>) -> vec3<f32> {
    let kind = vec3<f32>(1.6, 0.4, 0.55);
    let peak = max(albedo.r, max(albedo.g, albedo.b));
    let hot = smoothstep(kind.y, min(kind.y + 0.45, 1.0), peak)
        * smoothstep(kind.z - 0.12, kind.z + 0.12, saturation(albedo));
    return albedo * (kind.x * hot * shining());
}
