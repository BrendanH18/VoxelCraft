// Mob box models, camera-relative. Plain boxes arrive as instances and
// `vs_box` expands each into its six faces; textured, translucent and flat
// geometry arrives as vertices already transformed on the CPU (`vs_main`).
// Lighting matches the terrain shader (sky light x daylight, face shading,
// fog).

// Both textures on a burning entity use the same material. Their
// animation frames all emit light like the terrain's base fire layer.
const FLAME: u32 = 7u;
const FIRE_0: u32 = 89u;

// v1.0 final track F3: fire's second texture, as chunk.wgsl's
// `fire_1_color` decodes it (a flame is always fire's colours).
fn fire_1_color(texel: vec4<f32>, channel: u32) -> vec4<f32> {
    let v = clamp(texel[channel], 0.0, 1.0);
    let e = select(1.055 * pow(v, 1.0 / 2.4) - 0.055, v * 12.92, v <= 0.0031308) * 255.0;
    if e < 127.5 {
        return vec4<f32>(0.0);
    }
    let h = clamp((round(e) - 128.0) / 127.0, 0.0, 1.0);
    let c = vec3<f32>(255.0, 75.0 + 180.0 * h, 15.0 + 105.0 * h * h);
    return vec4<f32>(from_srgb(round(c) / 255.0), 1.0);
}
@group(1) @binding(0) var blocks: texture_2d_array<f32>;
@group(1) @binding(1) var blocks_sampler: sampler;
@group(1) @binding(2) var items: texture_2d_array<f32>;
@group(1) @binding(3) var blocks_1: texture_2d_array<f32>;
@group(1) @binding(4) var blocks_2: texture_2d_array<f32>;
@group(1) @binding(5) var blocks_3: texture_2d_array<f32>;
@group(1) @binding(6) var blocks_4: texture_2d_array<f32>;
@group(1) @binding(7) var blocks_5: texture_2d_array<f32>;
@group(1) @binding(8) var blocks_6: texture_2d_array<f32>;
@group(1) @binding(9) var blocks_7: texture_2d_array<f32>;
// Specialized at startup: one array when supported, portable pages otherwise.
const BLOCK_PAGING: bool = false;
const PAGE_LAYERS: u32 = 8192u;
// v1.0 second gap round R6b: Java's `stonecutter_saw` runs three frames of
// a tick each (`frametime` 1, no interpolation): the first is the saw's
// layer, the others SAW_FRAMES and the layer after (`content::model_art`).
const STONECUTTER_SAW: u32 = 4103u;
const SAW_FRAMES: u32 = 4139u;
fn saw_frame(layer: u32) -> u32 {
    if layer != STONECUTTER_SAW {
        return layer;
    }
    let frame = u32(g.sun.w * 20.0) % 3u;
    return select(SAW_FRAMES + frame - 1u, STONECUTTER_SAW, frame == 0u);
}
fn block_grad(uv: vec2<f32>, layer_in: u32, dx: vec2<f32>, dy: vec2<f32>) -> vec4<f32> {
    let layer = saw_frame(layer_in);
    if !BLOCK_PAGING { return textureSampleGrad(blocks, blocks_sampler, uv, layer, dx, dy); }
    let local = layer % PAGE_LAYERS;
    switch layer / PAGE_LAYERS {
        case 1u: { return textureSampleGrad(blocks_1, blocks_sampler, uv, local, dx, dy); }
        case 2u: { return textureSampleGrad(blocks_2, blocks_sampler, uv, local, dx, dy); }
        case 3u: { return textureSampleGrad(blocks_3, blocks_sampler, uv, local, dx, dy); }
        case 4u: { return textureSampleGrad(blocks_4, blocks_sampler, uv, local, dx, dy); }
        case 5u: { return textureSampleGrad(blocks_5, blocks_sampler, uv, local, dx, dy); }
        case 6u: { return textureSampleGrad(blocks_6, blocks_sampler, uv, local, dx, dy); }
        case 7u: { return textureSampleGrad(blocks_7, blocks_sampler, uv, local, dx, dy); }
        default: { return textureSampleGrad(blocks, blocks_sampler, uv, local, dx, dy); }
    }
}
@group(2) @binding(0) var skin: texture_2d_array<f32>;
// v1.2 Track 10: the mob atlas (`entity::model::skins`), read a texel at a
// time as Java's entity textures are (no filtering, no mipmaps).
@group(2) @binding(1) var mob_atlas: texture_2d<f32>;
const NO_SKIN: u32 = 0xffffffffu;

// v1.2 Track 10: `ModelPart.Cube`'s texture net (`skins::skin_uv`): the
// texel of the point at fractions `t` along this game's x, y and z of a
// box on face `face` (-X, +X, -Y, +Y, -Z, +Z), from `texOffs` and the
// `addBox` size (net.xyz; net.w: mirrored). -X shows Java's west, +X east
// (swapped when mirrored), -Y up, +Y down, -Z south and +Z north.
fn skin_uv(face: u32, t: vec3<f32>, net: vec4<f32>, offs: vec2<f32>) -> vec2<f32> {
    let w = net.x;
    let h = net.y;
    let d = net.z;
    let mirror = net.w > 0.5;
    let fx = select(t.x, 1.0 - t.x, mirror);
    let fy = 1.0 - t.y;
    let fz = 1.0 - t.z;
    let u1 = offs.x + d;
    let u2 = u1 + w;
    let v1 = offs.y + d;
    var f = face;
    if mirror && face < 2u {
        f = 1u - face;
    }
    switch f {
        case 0u: { return vec2<f32>(u1 - fz * d, v1 + fy * h); }
        case 1u: { return vec2<f32>(u2 + fz * d, v1 + fy * h); }
        case 2u: { return vec2<f32>(u2 + fx * w, v1 - fz * d); }
        case 3u: { return vec2<f32>(u1 + fx * w, offs.y + t.z * d); }
        case 4u: { return vec2<f32>(u2 + d + w - fx * w, v1 + fy * h); }
        default: { return vec2<f32>(u1 + fx * w, v1 + fy * h); }
    }
}

// The texel at `uv` of a box's layered textures (each layer's atlas
// origin `x | y << 16`, bottom first): the last layer with an opaque
// texel there wins, as Java's cutout layers drawn over one another do.
// A flat-path vertex (no layers) carries its atlas texel itself.
// v1.14 Track 11: with bit 4 of the colour's alpha (SKIN_DISSOLVE), the
// last layer is a mask instead, and texels where its alpha passes the
// colour's red are gone (`entity.fsh`'s DISSOLVE: a dying Ender Dragon).
const SKIN_DISSOLVE: u32 = 16u;
// v1.14 Track 13: the low byte of `wrap` is the texture's width for a net
// that runs past its edge (`TexBox::wrap`), 0 for the rest; the next, its
// left edge in the atlas in 16s (the flat path's; an instance's texels
// count from its texture's own edge). `actor_sheen` reads what is above.
fn skin_texel(uv: vec2<f32>, skins: vec4<u32>, color: vec4<f32>, wrap: u32) -> vec4<f32> {
    var local = vec2<i32>(floor(uv));
    let width = i32(wrap & 255u);
    if width != 0 {
        let left = i32((wrap >> 8u) & 255u) * 16;
        local.x = left + (local.x - left + width) % width;
    }
    let tint = pow(color.rgb, vec3<f32>(2.2));
    if skins.x == NO_SKIN {
        return textureLoad(mob_atlas, local, 0) * vec4<f32>(tint, 1.0);
    }
    let tint_layers = u32(round(color.a * 255.0));
    var out = vec4<f32>(0.0);
    var dyed = false;
    var layers = 4u;
    if (tint_layers & SKIN_DISSOLVE) != 0u {
        layers = 3u;
        let s = skins.w;
        let mask = textureLoad(mob_atlas, local + vec2<i32>(i32(s & 0xffffu), i32(s >> 16u)), 0);
        if mask.a > color.r { return vec4<f32>(0.0); }
    }
    for (var i = 0u; i < layers; i++) {
        let s = skins[i];
        if s == NO_SKIN {
            break;
        }
        let texel = textureLoad(mob_atlas, local + vec2<i32>(i32(s & 0xffffu), i32(s >> 16u)), 0);
        // `entityCutout`'s threshold.
        if texel.a >= 0.1 {
            out = texel;
            dyed = (tint_layers & (1u << i)) != 0u;
        }
    }
    return select(out, out * vec4<f32>(tint, 1.0), dyed);
}

// v1.14 Track 19: flags above a textured box's highlight (`skins::GLINT`,
// `skins::ONE_SIDED`).
const SKIN_GLINT: u32 = 64u;
const SKIN_ONE_SIDED: u32 = 128u;
// The glint a held item takes, `glint` in block_model.wgsl: `uv` runs 0..1
// across 16 texels.
fn skin_glint(uv: vec2<f32>) -> vec3<f32> {
    let a = uv.x * 0.985 + uv.y * 0.174;
    let b = uv.y * 0.985 - uv.x * 0.174;
    let s1 = 0.5 + 0.5 * sin(6.2832 * (a * 0.7 - g.sun.w / 27.5) + b * 2.0);
    let s2 = 0.5 + 0.5 * sin(6.2832 * (a * 1.3 + b * 0.6 + g.sun.w / 7.5));
    return vec3<f32>(0.5, 0.25, 0.8) * (0.16 + (pow(s1, 6.0) * 0.55 + pow(s2, 8.0) * 0.45) * 0.7);
}

struct VsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
    // x: sky light, y: face shade (-1 uses the visible face's normal),
    // z: hurt, w: emissive
    @location(2) light: vec4<f32>,
    @location(3) dist: vec3<f32>,
    @location(5) rel: vec3<f32>,
    @location(4) torch: f32,
    @location(6) @interpolate(flat) material: u32,
    @location(7) @interpolate(flat) layer: u32,
    // v1.2 Track 10: a textured box's layers' atlas origins (`NO_SKIN`: none).
    @location(8) @interpolate(flat) skins: vec4<u32>,
};

// Both kinds of instance and the flat mesh use the same geometric
// normal in entity_color, including the back of a two-sided cutout.
fn model_shade(baked: f32) -> f32 {
    return select(baked, -1.0, g.ambient.w > 0.5 && g.shadows.w != PASS_PORTRAIT);
}

@vertex
fn vs_main(
    @location(0) pos: vec3<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) color: vec4<f32>,
    @location(3) light: vec4<f32>,
    @location(4) torch: vec4<f32>,
) -> VsOut {
    var out: VsOut;
    out.torch = torch.x;
    out.material = u32(round(torch.y * 255.0));
    let high = u32(round(torch.w * 255.0));
    out.layer = u32(round(torch.z * 255.0)) + high * 256u;
    out.clip = g.view_proj * vec4<f32>(pos, 1.0);
    out.uv = uv;
    out.color = color;
    out.light = light;
    // Plain geometry and blended layers opt in (EntityVertex::torch).
    // Ropes, sign lettering, maps, cloud motes (4), wind and energy
    // swirls keep their own shade. The high byte is separate from the
    // blend mode.
    let tagged = out.material == 0u || out.material == BLENDED;
    if tagged { out.layer &= 255u; }
    let camera_up = (out.material == 11u || out.material == BLENDED) && high == 255u;
    if camera_up || out.material == FLAME {
        // A hook, orb or dragon fireball uses the camera's up axis.
        // Flames turn only about Y, so their normal stays straight up.
        if g.ambient.w > 0.5 && g.shadows.w != PASS_PORTRAIT {
            let up = select(vec3<f32>(0.0, 1.0, 0.0), normalize(g.inv_view_proj[1].xyz), camera_up);
            out.light.y = level_diffuse(up);
        }
    } else if (tagged && high != 0u) || (out.material >= 1u && out.material <= 3u)
        || out.material == 6u || out.material == 11u {
        out.light.y = model_shade(light.y);
    }
    out.dist = fog_distances(pos);
    out.rel = pos;
    out.skins = vec4<u32>(NO_SKIN);
    return out;
}

// One vertex of a box instance (`BoxInstance` in entity/model.rs, whose
// `vertex` mirrors this): 36 per box, faces in -X, +X, -Y, +Y, -Z, +Z order,
// each two triangles wound counter-clockwise seen from outside.
@vertex
fn vs_box(
    @builtin(vertex_index) index: u32,
    // Rows of the affine map from box space to camera-relative blocks.
    @location(0) row0: vec4<f32>,
    @location(1) row1: vec4<f32>,
    @location(2) row2: vec4<f32>,
    // Box corners; w: the face-noise offsets along a face's two axes.
    @location(3) lo: vec4<f32>,
    @location(4) hi: vec4<f32>,
    @location(5) color: vec4<f32>,
    // x: sky light, y: block light, z: hurt, w: emissive
    @location(6) light: vec4<f32>,
    // Face shades: -X, +X, -Y, +Y, then -Z, +Z.
    @location(7) shade_xy: vec4<f32>,
    @location(8) shade_z: vec4<f32>,
) -> VsOut {
    let face = index / 6u;
    let corner = index % 6u;
    let axis = face / 2u;
    let positive = (face & 1u) == 1u;
    // Corner parameters along the face's two in-plane axes, one bit per
    // corner: (0,0) (1,0) (1,1) (0,0) (1,1) (0,1) on a + face and
    // (0,0) (1,1) (1,0) (0,0) (0,1) (1,1) on a - face.
    let a = f32((select(38u, 22u, positive) >> corner) & 1u);
    let b = f32((select(50u, 52u, positive) >> corner) & 1u);
    let size = hi.xyz - lo.xyz;
    let along = select(lo.xyz, hi.xyz, positive);
    var p: vec3<f32>;
    var face_uv: vec2<f32>;
    var shade: f32;
    if axis == 0u {
        p = vec3<f32>(along.x, lo.y + size.y * a, lo.z + size.z * b);
        face_uv = p.yz;
        shade = select(shade_xy.x, shade_xy.y, positive);
    } else if axis == 1u {
        p = vec3<f32>(lo.x + size.x * b, along.y, lo.z + size.z * a);
        face_uv = p.zx;
        shade = select(shade_xy.z, shade_xy.w, positive);
    } else {
        p = vec3<f32>(lo.x + size.x * a, lo.y + size.y * b, along.z);
        face_uv = p.xy;
        shade = select(shade_z.x, shade_z.y, positive);
    }
    let pos = vec3<f32>(dot(row0.xyz, p) + row0.w, dot(row1.xyz, p) + row1.w, dot(row2.xyz, p) + row2.w);
    var out: VsOut;
    out.torch = light.y;
    // v0.18 Track 6: a box's material pattern (byte 6 of its shades) draws
    // from block layer 1279 + pattern as material 6. v1.9 Track 4: pattern
    // 11, the frostbite's frost crust, is layer 5617 (`model::FROST_TEX`).
    let pattern = u32(round(shade_z.z * 255.0));
    out.material = select(0u, 6u, pattern > 0u);
    out.layer = select(0u, select(1279u + pattern, 5617u, pattern == 11u), pattern > 0u);
    out.clip = g.view_proj * vec4<f32>(pos, 1.0);
    out.uv = face_uv + vec2<f32>(lo.w + f32(axis) * 31.0 + f32(face & 1u) * 17.0, hi.w);
    out.color = color;
    out.light = vec4<f32>(light.x, model_shade(shade), light.z, light.w);
    out.dist = fog_distances(pos);
    out.rel = pos;
    // Surface Detail: w is the box's highlight (`SHEEN_`, shade byte 7).
    out.skins = vec4<u32>(NO_SKIN, NO_SKIN, NO_SKIN, u32(round(shade_z.w * 255.0)));
    return out;
}

// v1.2 Track 10: one vertex of a textured box (`SkinnedBox` in
// entity/model/skins.rs, whose `vertex` mirrors this): the box placed as
// `vs_box` places it, its UV from Java's texture net, drawn without culling
// (`entityCutoutNoCull`) so the inside shows through cut-outs.
@vertex
fn vs_skinned(
    @builtin(vertex_index) index: u32,
    @location(0) row0: vec4<f32>,
    @location(1) row1: vec4<f32>,
    @location(2) row2: vec4<f32>,
    // Box corners; w: `texOffs` u and v.
    @location(3) lo: vec4<f32>,
    @location(4) hi: vec4<f32>,
    // The `addBox` size; w: 1 when mirrored, plus twice the wrap width.
    @location(5) net: vec4<f32>,
    @location(6) skins: vec4<u32>,
    @location(7) color: vec4<f32>,
    @location(8) light: vec4<f32>,
    @location(9) shade_xy: vec4<f32>,
    @location(10) shade_z: vec4<f32>,
) -> VsOut {
    let face = index / 6u;
    let corner = index % 6u;
    let axis = face / 2u;
    let positive = (face & 1u) == 1u;
    let a = f32((select(38u, 22u, positive) >> corner) & 1u);
    let b = f32((select(50u, 52u, positive) >> corner) & 1u);
    let side = select(0.0, 1.0, positive);
    var t: vec3<f32>;
    var shade: f32;
    if axis == 0u {
        t = vec3<f32>(side, a, b);
        shade = select(shade_xy.x, shade_xy.y, positive);
    } else if axis == 1u {
        t = vec3<f32>(b, side, a);
        shade = select(shade_xy.z, shade_xy.w, positive);
    } else {
        t = vec3<f32>(a, b, side);
        shade = select(shade_z.x, shade_z.y, positive);
    }
    let p = lo.xyz + (hi.xyz - lo.xyz) * t;
    var pos = vec3<f32>(dot(row0.xyz, p) + row0.w, dot(row1.xyz, p) + row1.w, dot(row2.xyz, p) + row2.w);
    let flags = u32(round(shade_z.w * 255.0));
    // v1.14 Track 13: a box without thickness (a fin, a gill) is often
    // painted on one face and seen from both sides. It takes the shade of
    // the side the eye is on, as `entity.fsh` picks `vertexPerFaceColorBack`
    // for the back of a polygon (`PER_FACE_LIGHTING`).
    if lo[axis] == hi[axis] {
        var normal = vec3<f32>(row0[axis], row1[axis], row2[axis]);
        normal = select(-normal, normal, positive);
        let at = vec3<f32>(dot(row0.xyz, lo.xyz) + row0.w, dot(row1.xyz, lo.xyz) + row1.w, dot(row2.xyz, lo.xyz) + row2.w);
        if dot(normal, at) > 0.0 {
            // v1.14 Track 19: or isn't drawn from behind at all
            // (`entityCutoutCull`): its corners fall on one point.
            if (flags & SKIN_ONE_SIDED) != 0u { pos = at; }
            if axis == 0u {
                shade = select(shade_xy.y, shade_xy.x, positive);
            } else if axis == 1u {
                shade = select(shade_xy.w, shade_xy.z, positive);
            } else {
                shade = select(shade_z.y, shade_z.x, positive);
            }
        }
    }
    var out: VsOut;
    out.torch = light.y;
    out.material = 11u;
    // The net's wrap width (`skin_texel`), above its mirror bit, and from
    // bit 16 `SkinnedBox::shade[7]`: Surface Detail's highlight and the
    // `SKIN_` flags.
    let wrap = floor(net.w * 0.5);
    out.layer = u32(wrap) | (flags << 16u);
    out.clip = g.view_proj * vec4<f32>(pos, 1.0);
    out.uv = skin_uv(face, t, vec4<f32>(net.xyz, net.w - 2.0 * wrap), vec2<f32>(lo.w, hi.w));
    out.color = color;
    out.light = vec4<f32>(light.x, model_shade(shade), light.z, light.w);
    out.dist = fog_distances(pos);
    out.rel = pos;
    out.skins = skins;
    return out;
}

// Surface Detail's highlights on actors (surface_common.wgsl's
// `actor_surface`): a plain or textured box's from its shade byte 7 (the
// golems, `entity::model::SHEEN_*`), armour's from its sheet. NONE is cloth, skin
// and leather.
const SHEEN_NONE: u32 = 0u;
const SHEEN_IRON: u32 = 1u;
const SHEEN_GOLD: u32 = 2u;
const SHEEN_DIAMOND: u32 = 3u;
const SHEEN_NETHERITE: u32 = 4u;
const SHEEN_COPPER: u32 = 5u;
const SHEEN_SHELL: u32 = 6u;
const SHEEN_POLISH: u32 = 7u;
// Each armour sheet's highlight, four bits a layer. `render::surfaces`
// works it out from `entity::armor` and fails when this copy is out of date.
// ARMOUR_SHEEN begin
const ARMOUR_SHEEN = array<u32, 8>(0x21111000u, 0x60044332u, 0x77777556u, 0x77777777u, 0x77777777u, 0x77777777u, 0x07777777u, 0x05643211u);
// ARMOUR_SHEEN end
fn armour_sheen(layer: u32) -> u32 {
    let at = min(layer, 63u);
    return (ARMOUR_SHEEN[at / 8u] >> (4u * (at % 8u))) & 15u;
}
fn actor_sheen(in: VsOut) -> u32 {
    if in.material == 3u { return armour_sheen(in.layer); }
    if in.material == 11u { return (in.layer >> 16u) & 15u; }
    if (in.material == 0u || in.material == 6u) && in.skins.w <= SHEEN_POLISH { return in.skins.w; }
    return SHEEN_NONE;
}
// A highlight's sharpness and strength, an unused place, and how much it
// takes the surface's colour, as `family_gloss`.
fn sheen_gloss(sheen: u32) -> vec4<f32> {
    switch sheen {
        case SHEEN_IRON: { return vec4<f32>(44.0, 0.8, 0.0, 0.3); }
        case SHEEN_GOLD: { return vec4<f32>(60.0, 1.0, 0.0, 1.0); }
        case SHEEN_DIAMOND: { return vec4<f32>(140.0, 0.9, 0.0, 0.6); }
        case SHEEN_NETHERITE: { return vec4<f32>(36.0, 0.6, 0.0, 0.3); }
        case SHEEN_COPPER: { return vec4<f32>(44.0, 0.8, 0.0, 1.0); }
        case SHEEN_SHELL: { return vec4<f32>(60.0, 0.35, 0.0, 0.0); }
        case SHEEN_POLISH: { return vec4<f32>(24.0, 0.25, 0.0, 0.3); }
        default: { return vec4<f32>(1.0, 0.0, 0.0, 0.0); }
    }
}

// v1.14 Track 11: material 12, a textured mob's blended layer
// (`skins::blended`): what its layer byte asks for. The texture's own
// alpha times the vertex's; light added to what's behind, with a texture
// (the wither's armour) or without (a dying dragon's rays); and a layer
// Glowing doesn't outline.
const BLENDED: u32 = 12u;
// v1.14 Track 7: material 13, a name tag's plate or ink.
const LABEL: u32 = 13u;
const BLEND_MIX: u32 = 0u;
const BLEND_ADD: u32 = 1u;
const BLEND_RAY: u32 = 2u;
fn blended_texel(in: VsOut) -> vec4<f32> {
    // Java blends these in gamma space. This target blends in linear
    // light, where a faint glow over something dark needs a smaller share
    // to look the same.
    let tint = pow(in.color.rgb, vec3<f32>(2.2));
    if in.layer == BLEND_RAY { return vec4<f32>(tint, pow(in.color.a, 2.2)); }
    let tex = textureLoad(mob_atlas, vec2<i32>(floor(in.uv)), 0);
    if tex.a < 0.1 { return vec4<f32>(0.0); }
    if in.layer == BLEND_ADD { return vec4<f32>(tex.rgb * tint, 1.0); }
    let a = tex.a * in.color.a;
    return vec4<f32>(tex.rgb * tint, select(a, pow(a, 2.2), in.light.w > 0.5));
}

fn held_texel(uv: vec2<f32>, layer: u32, dx: vec2<f32>, dy: vec2<f32>) -> vec4<f32> {
    if layer >= 8192u { return icon_grad(uv, layer - 8192u, dx, dy); }
    return block_grad(uv, layer, dx, dy);
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    return entity_color(in);
}

// v1.14 Track 11: the blended list, its colour already times its alpha, so
// that a layer that only adds light covers nothing.
@fragment
fn fs_blended(in: VsOut) -> @location(0) vec4<f32> {
    let c = entity_color(in);
    let adds = in.material == BLENDED && (in.layer == BLEND_ADD || in.layer == BLEND_RAY);
    return vec4<f32>(c.rgb * c.a, select(c.a, 0.0, adds));
}

fn entity_color(in: VsOut) -> vec4<f32> {
    let area_normal = cross(dpdx(in.rel), dpdy(in.rel));
    let length_sq = dot(area_normal, area_normal);
    var face_normal = vec3<f32>(0.0, 1.0, 0.0);
    if length_sq > 1e-20 {
        face_normal = area_normal * inverseSqrt(length_sq);
    }
    let normal = select(face_normal, -face_normal, dot(face_normal, -in.rel) < 0.0);
    // Per-texel brightness noise gives the flat colours a pixel-art texture.
    let n = hash2(floor(in.uv) + 0.5) - 0.5;
    // Colours are authored in sRGB, like the block textures.
    var base = pow(in.color.rgb, vec3<f32>(2.2)) * (1.0 + n * in.color.a);

    // Compute gradients before branching. Most fragments use only
    // skin or paint and never need a block or item lookup.
    let dx = dpdx(in.uv) * texel_scale();
    let dy = dpdy(in.uv) * texel_scale();
    let texel = clamp(vec2<i32>(floor(in.uv)), vec2<i32>(0), vec2<i32>(63));
    // v0.18 Track 6: a ground shadow (`entity/shadow.rs`). The uv runs 0..1
    // across the shadow's diameter; alpha is the piece's strength. The disc
    // is drawn on a 16-step pixel grid with a soft rim, black, fogged out.
    if in.material == 5u {
        let cell = (floor(in.uv * 16.0) + 0.5) / 16.0;
        let d = length(cell - vec2<f32>(0.5)) * 2.0;
        let disc = 1.0 - smoothstep(0.55, 1.0, d);
        // Faded by Track 8's fog (Java's spherical and cylindrical distances).
        let fog = fog_value(in.dist);
        // Java blends in gamma space, darkening the on-screen colour by
        // (1 - a); this target blends in linear light, where that is (1 - a)^2.2.
        let contact = 1.0 - 0.68 * g.shadows.z * sun_fade(in.rel);
        let a = disc * in.color.a * (1.0 - fog) * contact;
        return vec4<f32>(0.0, 0.0, 0.0, 1.0 - pow(1.0 - a, 2.2));
    }
    // v1.14 Track 7: a name tag's plate or ink (`text.fsh`): its own alpha,
    // the light map's light with no shading, and fog; where it glows it is
    // the part seen through walls, which takes neither.
    if in.material == LABEL {
        let ink = pow(in.color.rgb, vec3<f32>(2.2));
        if in.light.w > 0.5 { return vec4<f32>(ink, in.color.a); }
        let light = from_srgb(sample_lightmap(in.torch * 15.0, in.light.x * 15.0));
        return vec4<f32>(object_fog(ink * light, in.dist, in.rel), in.color.a);
    }
    var blend = vec4<f32>(0.0);
    if in.material == 1u {
        // v1.5 Track 6 (DEF-04): the player's skin layer (0, the default).
        let tex = textureLoad(skin, texel, i32(in.layer), 0);
        if tex.a < 0.5 { discard; }
        base = tex.rgb;
    } else if in.material == 3u {
        // Armor sheet. Vertex colour is the leather dye (white for the rest).
        let tex = textureLoad(skin, texel, i32(in.layer), 0);
        if tex.a < 0.5 { discard; }
        base = tex.rgb * pow(in.color.rgb, vec3<f32>(2.2));
    } else if in.material == 11u {
        // v1.2 Track 10: a textured box's layers from the mob atlas,
        // tinted by the vertex colour (white for none).
        let tex = skin_texel(in.uv, in.skins, in.color, in.layer);
        if tex.a < 0.1 { discard; }
        base = tex.rgb;
    } else if in.material == BLENDED {
        blend = blended_texel(in);
        if blend.a <= 0.0 { discard; }
        base = blend.rgb;
    } else if in.material == 6u {
        // v0.18 Track 6: the pattern is a grey modulation, neutral at linear 0.5.
        let pattern = block_grad(in.uv / 16.0, in.layer, dx / 16.0, dy / 16.0);
        base = pow(in.color.rgb, vec3<f32>(2.2)) * pattern.rgb * 2.0;
    } else if in.material == FLAME {
        // flame_layer: 0..2 select fire_1's packed heat channel, 3
        // is fire_0's ordinary RGBA texture.
        let channel = (in.layer >> 12u) & 3u;
        var tex = block_grad(in.uv, in.layer & 4095u, dx, dy);
        if channel != 3u { tex = fire_1_color(tex, channel); }
        if tex.a < 0.5 { discard; }
        base = tex.rgb;
    } else if in.material == 2u || in.material == 8u || in.material == 10u {
        // Block layers are below tex::ITEM_BASE (8192); icons are at and above it.
        // v1.0 second gap round R8b: material 8 is a beam's glow, the block
        // atlas blended at the vertex alpha (`BeaconRenderer`'s glow quads).
        // v1.0 second gap round R8c: material 10 is a beam's solid part, the
        // block atlas as material 2.
        let tex = held_texel(in.uv, in.layer, dx, dy);
        if tex.a < 0.5 { discard; }
        // Vertex colour is the item's `minecraft:dye` tint (white for the
        // rest), authored in sRGB like the armor sheet's.
        base = tex.rgb * pow(in.color.rgb, vec3<f32>(2.2));
    }

    // v1.0 R15b: the lightmap at the entity's light (entity.vsh's
    // `sample_lightmap`), converted once for the sRGB target, times the
    // face shade and the sun-facing tint.
    let sky_level = in.light.x * 15.0;
    let block_level = in.torch * 15.0;
    let light_map = from_srgb(sample_lightmap(block_level, sky_level));
    let sun = sunlight(in.rel, normal, in.light.x, in.torch);
    let shade = visible_shade(in.light.y, normal);
    let shaded = light_map * shade * sun_tint(block_level, sky_level, normal) * sun;
    // Neutral light in the inventory retains each face's orientation.
    let lit = mix(select(shaded, vec3<f32>(shade), g.shadows.w == PASS_PORTRAIT), vec3<f32>(1.0), in.light.w);
    var c = base * lit;
    // Hurt (v1.0 gap Track 7): Java's `OverlayTexture` red row is
    // (255, 0, 0) at alpha 0xB2, and entity.fsh mixes it in sRGB over the
    // face-shaded texel before the light map: `mix(red, texel * shade,
    // 178 / 255) * light`. Track 7b: the red takes the light map's colour
    // alone; the texel keeps all of this game's face lighting (the shade
    // and the sun-facing tint, `lit` over the light map's colour).
    if in.light.z > 0.0 {
        let light = mix(light_map, vec3<f32>(1.0), select(in.light.w, 1.0, g.shadows.w == PASS_PORTRAIT));
        let face = lit / max(light, vec3<f32>(1e-3));
        // v1.14 Track 11: below a half it is the overlay's other row, white
        // by twice this much (a lit creeper's or sulfur cube's flash).
        let white = in.light.z < 0.5;
        let over = select(vec3<f32>(1.0, 0.0, 0.0), vec3<f32>(1.0), white);
        let keep = select(178.0 / 255.0, 1.0 - 2.0 * in.light.z, white);
        let mixed = from_srgb(mix(over, to_srgb(base * face), keep));
        c = mix(c, mixed * light, select(in.light.z, 1.0, white));
    }
    var hue = vec3<f32>(1.0);
    if g.detail.w > 0.5 && g.shadows.w != PASS_PORTRAIT {
        hue = actor_hue(in.rel, normal, in.light.x, in.torch);
        c *= mix(hue, vec3<f32>(1.0), in.light.w);
    }
    let sunny = c * (1.0 - in.light.w);
    if g.switches.x > 0.5 && g.shadows.w != PASS_PORTRAIT {
        c += base * dynamic_light(in.rel, normal, in.light.x, in.torch) * (1.0 - in.light.w);
    }
    if g.detail.y > 0.5 && g.shadows.w != PASS_PORTRAIT && in.light.w < 0.5
        && ((in.material < 7u && in.material != 4u) || in.material == 11u) {
        // Surface Detail: rain and highlights on boxes, textured mobs,
        // armour and held things, not on slime, flames or beams. Each texel
        // of the art leans its own way a little, so metal glints texel by
        // texel.
        let sheen = actor_sheen(in);
        let lean = vec3<f32>(hash2(floor(in.uv) + 0.25), hash2(floor(in.uv) + 7.5), hash2(floor(in.uv) + 3.75)) - 0.5;
        c = actor_surface(c, base, normalize(normal + 0.3 * lean), in.rel, vec2<f32>(in.light.x, in.torch), sun.r,
                          sheen_gloss(sheen), select(0.25, 0.06, sheen != SHEEN_NONE), hue);
    }
    if g.stages.y > 0.5 {
        let block = in.material == 2u || in.material == 8u || in.material == 10u;
        let layer = select(select(NO_LAYER, in.layer, block), FIRE_0, in.material == FLAME);
        c += emission(layer, base, in.torch) + own_light(base) * in.light.w;
    }
    // Enchantment glint: a scrolling band, cheap enough to stay in this pass.
    if in.material == 3u && in.color.a > 0.5 {
        let stripe = abs(fract(in.uv.x * 0.11 - in.uv.y * 0.11 + g.sun.w * 0.35) - 0.5);
        c += vec3<f32>(0.55, 0.42, 0.9) * smoothstep(0.40, 0.50, 0.5 - stripe);
    }
    // v1.14 Track 19: and an enchanted trident in flight.
    if in.material == 11u && ((in.layer >> 16u) & SKIN_GLINT) != 0u {
        c += skin_glint(in.uv / 16.0);
    }
    // Material 4 (slime shell) is drawn blended; everything else is opaque
    // (shadows, material 5, returned above).
    var alpha = select(material_alpha(0.0, 1.0, sun_share(sunny, c)), 0.62, in.material == 4u);
    // v1.14 Track 9: and a skin given an alpha, a spectator's faint head.
    if in.material == 8u || (in.material == 1u && in.color.a > 0.0) {
        alpha = in.color.a;
    }
    // v1.0 second gap round R8b: material 9, a model faded to the alpha in
    // its layer byte (the elder guardian's curse).
    if in.material == 9u {
        alpha = f32(in.layer & 255u) / 255.0;
    }
    if in.material == BLENDED {
        alpha = blend.a;
    }
    // v1.0 second gap round R8c: a beam (materials 8 and 10) is fogged by
    // each fragment's own view depth, as `rendertype_beacon_beam.fsh` does
    // (`1.0 / gl_FragCoord.w` for both distances): its quads run hundreds of
    // blocks up and down, so distances interpolated from their far corners
    // would fog all of it.
    // The portrait's body pass is unblended, with binary coverage.
    // Held translucent equipment is composed separately over this image.
    if g.shadows.w == PASS_PORTRAIT { return vec4(c, 1.0); }
    if in.material == BLENDED && (in.layer == BLEND_ADD || in.layer == BLEND_RAY) {
        // Fog hides added light instead of colouring it.
        return vec4<f32>(c * (1.0 - fog_value(in.dist)), alpha);
    }
    let beam = in.material == 8u || in.material == 10u;
    let depth = (g.view_proj * vec4<f32>(in.rel, 1.0)).w;
    let dist = select(in.dist, vec3<f32>(depth, depth, length(in.rel.xz)), beam);
    return vec4<f32>(object_fog(c, dist, in.rel), alpha);
}

// v0.15 Track D: Glowing. Glowing entities are drawn again, without depth,
// into a mask that `outline.wgsl` traces round. Skin and armor cutouts keep
// their holes so the outline hugs the drawn silhouette. v1.6 Track 5: the
// mask keeps the outline's colour (the team colour, which the glow copies
// carry as their vertex colour) at full alpha, as Java's
// `OutlineBufferSource` draws each entity in `getTeamColor`.
fn mask_coverage(in: VsOut) {
    let texel = clamp(vec2<i32>(floor(in.uv)), vec2<i32>(0), vec2<i32>(63));
    if in.material == 1u {
        if textureLoad(skin, texel, i32(in.layer), 0).a < 0.5 { discard; }
    } else if in.material == 3u {
        if textureLoad(skin, texel, i32(in.layer), 0).a < 0.5 { discard; }
    } else if in.material == 11u {
        if skin_texel(in.uv, in.skins, vec4<f32>(vec3<f32>(1.0), 15.0 / 255.0), in.layer).a < 0.1 { discard; }
    } else if in.material == BLENDED {
        // Layers over a body, wind and added light have no outline of
        // their own.
        if in.layer != BLEND_MIX || textureLoad(mob_atlas, vec2<i32>(floor(in.uv)), 0).a < 0.1 { discard; }
    }
}

@fragment
fn fs_shadow(in: VsOut) {
    // Retain the holes in skins, armour, held sprites and atlas layers.
    let dx = dpdx(in.uv);
    let dy = dpdy(in.uv);
    if in.material == 2u && held_texel(in.uv, in.layer, dx, dy).a < 0.5 { discard; }
    if in.material >= 7u && in.material != 11u { discard; }
    mask_coverage(in);
}

@fragment
fn fs_mask(in: VsOut) -> @location(0) vec4<f32> {
    // v1.14 Track 19: a mooshroom's mushrooms.
    if in.material == 2u && held_texel(in.uv, in.layer, vec2<f32>(0.0), vec2<f32>(0.0)).a < 0.5 { discard; }
    mask_coverage(in);
    return vec4<f32>(in.color.rgb, 1.0);
}
