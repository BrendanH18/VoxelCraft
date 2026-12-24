// Clouds (v0.18 Track 8): one packed face per instance, expanded to a
// 12 x 4 x 12 cell face. Java 26.3's `clouds.vsh` shades faces by
// direction and fades them out with distance (`clouds.fsh`); the colour is
// the environment's cloud colour, an sRGB value like Java's. Detailed Sky
// lights the same boxes instead (`lit_cloud`).

struct VsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) color: vec4<f32>,
    @location(1) dist: f32,
    // Camera-relative, and 0 to 1 across the cell. For `lit_cloud`.
    @location(2) rel: vec3<f32>,
    @location(3) local: vec3<f32>,
    @location(4) @interpolate(flat) face: u32,
};

const CELL: vec3<f32> = vec3<f32>(12.0, 4.0, 12.0);
// `clouds.vsh`'s face colours: down, up, north, south, west, east.
const SHADES = array<f32, 6>(0.7, 1.0, 0.8, 0.8, 0.9, 0.9);

// Unit-cube corners of face `dir`, counter-clockwise seen from outside.
fn corner(dir: u32, i: u32) -> vec3<f32> {
    // Two triangles: 0 1 2, 2 3 0.
    let k = array<u32, 6>(0u, 1u, 2u, 2u, 3u, 0u)[i];
    let a = f32(k == 1u || k == 2u);
    let b = f32(k >= 2u);
    switch dir {
        case 0u: { return vec3<f32>(a, 0.0, b); }
        case 1u: { return vec3<f32>(b, 1.0, a); }
        case 2u: { return vec3<f32>(b, a, 0.0); }
        case 3u: { return vec3<f32>(a, b, 1.0); }
        case 4u: { return vec3<f32>(0.0, b, a); }
        default: { return vec3<f32>(1.0, a, b); }
    }
}

@vertex
fn vs_main(@builtin(vertex_index) vi: u32, @location(0) face: u32) -> VsOut {
    let x = f32(i32(face & 1023u) - 512);
    let z = f32(i32((face >> 10u) & 1023u) - 512);
    let dir = (face >> 20u) & 7u;
    let inside = (face & (1u << 23u)) != 0u;
    let top_colour = (face & (1u << 24u)) != 0u;
    // Inside faces wind the other way so they face into the cell.
    let i = select(vi, 5u - vi, inside);
    let local = corner(dir, i);
    let pos = local * CELL + vec3<f32>(x, 0.0, z) * CELL + g.clouds.xyz;
    var out: VsOut;
    out.clip = g.view_proj * vec4<f32>(pos, 1.0);
    let shade = select(SHADES[dir], 1.0, top_colour);
    out.color = vec4<f32>(g.cloud_color.rgb * shade, g.cloud_color.a);
    out.dist = length(pos);
    out.rel = pos;
    out.local = local;
    out.face = face;
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let fade = 1.0 - clamp(in.dist / max(g.fog_ends.y, 1e-3), 0.0, 1.0);
    // The colour is sRGB like Java's; the target encodes linear values.
    let c = max(in.color.rgb, vec3<f32>(0.0));
    let lin = select(pow((c + 0.055) / 1.055, vec3<f32>(2.4)), c / 12.92, c <= vec3<f32>(0.04045));
    if g.stages.w > 0.0 {
        let lit = lit_cloud(in);
        // Solid, so no star shines through, until the last of its range.
        let gone = (1.0 - fade) * (1.0 - fade);
        return vec4<f32>(mix(lin, lit, g.stages.w), mix(in.color.a * fade, 1.0 - gone * gone, g.stages.w));
    }
    return vec4<f32>(lin, in.color.a * fade);
}

// The same boxes lit by the sun or moon and the sky. Java's cloud colour
// stays the base, for the hour and the weather. Light is linear, and only
// the rim against the sun passes the display's white.
fn lit_cloud(in: VsOut) -> vec3<f32> {
    let dir = (in.face >> 20u) & 7u;
    let inside = (in.face & (1u << 23u)) != 0u;
    let base = from_srgb(g.cloud_color.rgb);
    let rain = g.params.w;
    let clear = 1.0 - rain;
    let h = g.sun.y;
    let view = normalize(in.rel);
    let mu = dot(view, g.sun.xyz);

    // How near this point is to the cloud's border, blended from the cell's
    // corners (`open_corners`), and which way the border lies.
    let open = vec4<f32>((vec4<u32>(in.face) >> vec4<u32>(25u, 26u, 27u, 28u)) & vec4<u32>(1u));
    let at = in.local.xz;
    let near = mix(open.x, open.y, at.x);
    let far = mix(open.w, open.z, at.x);
    let border = mix(near, far, at.y);
    let slope = vec2<f32>(mix(open.y - open.x, open.z - open.w, at.y), far - near);

    // Soft daylight from above, thinner under a cloud's middle.
    let under = dir == 0u;
    var height = 1.0;
    var normal = vec3<f32>(0.0, 1.0, 0.0);
    if under {
        height = mix(0.10, 0.62, border);
        normal = normalize(vec3<f32>(0.55 * slope.x, -1.0, 0.55 * slope.y));
    } else if dir >= 2u {
        height = 0.36 + 0.46 * in.local.y;
        normal = array<vec3<f32>, 4>(vec3<f32>(0.0, 0.0, -1.0), vec3<f32>(0.0, 0.0, 1.0),
                                     vec3<f32>(-1.0, 0.0, 0.0), vec3<f32>(1.0, 0.0, 0.0))[dir - 2u];
    }
    if inside { normal = -normal; }
    height *= mix(1.0, mix(0.35, 0.95, height), rain);
    var light = mix(vec3<f32>(0.38, 0.45, 0.57), vec3<f32>(0.76, 0.80, 0.86), height);

    // The sun still reaches the deck a little after it sets on the ground.
    let shining = smoothstep(-0.16, 0.05, h) * clear;
    let sun = sky_sunlight(h + 0.03) * shining;
    let facing = dot(normal, g.sun.xyz);
    light += sun * (0.30 * max(facing, 0.0) + 0.10 * clamp(0.5 + 0.5 * facing, 0.0, 1.0));
    var color = base * light * mix(vec3<f32>(1.0), vec3<f32>(0.50, 0.55, 0.62), rain);
    // Night's deck is a cool shape against the stars.
    color *= mix(vec3<f32>(1.0), vec3<f32>(0.55, 0.78, 1.05), smoothstep(0.1, 0.4, -h));

    let glow = sky_sunset();
    if glow.w > 0.0 {
        // Low light catches the undersides, fiery toward the sun and rose
        // away from it.
        let toward = clamp(0.5 + 0.5 * mu, 0.0, 1.0);
        let fire = mix(vec3<f32>(0.56, 0.20, 0.30), glow.rgb, toward * toward);
        let catches = select(0.30 + 0.55 * max(facing, 0.0), 0.30 + 0.50 * border + 1.2 * max(facing, 0.0), under);
        let last = smoothstep(-0.36, -0.06, h);
        color = mix(color, fire * (0.35 + 0.9 * toward * toward * toward), glow.w * last * clamp(catches, 0.0, 0.9));
    }
    // Moonlight on tops and borders, so the night deck has a shape.
    // The moon lights them by its phase (T4; full, the default, is 1).
    let moon = clear * smoothstep(0.02, 0.30, g.moon.y) * (1.0 - 0.95 * (1.0 - moon_bright()));
    color += vec3<f32>(0.011, 0.015, 0.026) * (moon * (0.35 + 0.65 * max(dot(normal, g.moon.xyz), 0.0)) * (0.4 + 0.6 * border));

    // Thin borders let light straight through: a bright rim round the sun
    // and a fainter one round the moon.
    let thin = select(border * border * border, 0.55 * border + 0.25, dir >= 2u);
    let through = exp(-(1.0 - mu) * vec2<f32>(9.0, 60.0));
    color += sun * (thin * (0.16 * through.x + 1.1 * through.y));
    color += vec3<f32>(0.10, 0.13, 0.19) * (moon * thin * exp(-(1.0 - dot(view, g.moon.xyz)) * 70.0));

    color += vec3<f32>(0.42, 0.48, 0.68) * (g.end_flash.w * (0.35 + 0.65 * border));
    // Java's clouds let a fifth of the sky through. Night Vision brightens
    // the sky alone, so without its light they would be black there.
    let air = air_color(in.rel);
    color = mix(color, air, 0.2 * g.effects.x);
    // Far clouds sink into the sky behind them.
    let reach = in.dist / 620.0;
    return root_mix(color, air, 1.0 - exp(-reach * reach));
}
