// Heat haze and the view under water (round 2, T3). See post/haze.rs for
// the passes. `image` is the HDR image as the translucent world left it,
// `second` the heat (fs_mask) or the rays (haze_rays.wgsl) at their size,
// or a black pixel: heat or light in x, the distance it lies at in y.
//
// g.extra[EXTRA_WATER]: x the bend (Heat Haze times Distortion Effects),
// y whether the eye is in water, z the blocks up to its surface (0 for
// none), w the sky's light there. The next slot: the water's colour in
// linear light, and the eye's height less multiples of 128.

fn haze_bend() -> f32 {
    return g.extra[EXTRA_WATER].x;
}

// Blocks above the eye, 0 if no surface was found.
fn haze_surface() -> f32 {
    return g.extra[EXTRA_WATER].z;
}

// The view's ray through a pixel: the camera-relative point its depth
// gives and the distance to it, 1000 for the sky.
struct Sight {
    at: vec3<f32>,
    dir: vec3<f32>,
    distance: f32,
    open: bool,
};

fn sight(pixel: vec2<i32>) -> Sight {
    let uv = (vec2<f32>(pixel) + 0.5) / g.screen.zw;
    let depth = depth_at(pixel);
    let eye = eye_at();
    let at = position_at(uv, depth);
    let ray = at - eye;
    let open = depth <= 0.0;
    return Sight(at, normalize(ray), select(min(length(ray), 1000.0), 1000.0, open), open);
}

// A camera-relative point less multiples of 128 blocks on every axis, so
// patterns that fit 128 blocks are fixed to the world.
fn haze_world(rel: vec3<f32>) -> vec3<f32> {
    return rel + vec3<f32>(g.environment.z, g.extra[EXTRA_WATER + 1u].w, g.environment.w);
}

// A sine whose crests rise through the world: whole cycles in 128 blocks on
// each axis and whole turns an hour, as `swell` in water.wgsl has.
fn rising(p: vec3<f32>, cycles: vec3<f32>, turns: f32) -> f32 {
    return sin(fract(dot(p, cycles / 128.0) - fract(g.sun.w * turns / 3600.0)) * TAU);
}

// ---------------------------------------------------------------------
// Heat haze.

// How hot a colour looks, 0 to 1: lava, fire, campfires, magma. With Bloom
// only what gives light gets past display white; without it the hue and a
// bright red tell it.
fn hot(c: vec3<f32>) -> f32 {
    let r = max(c.r, 1e-4);
    if c.g > r || c.b > r { return 0.0; }
    let warm = smoothstep(0.72, 0.9, (r - c.b) / r) * (1.0 - smoothstep(0.78, 0.92, c.g / r));
    let white = select(0.72, 1.25, g.stages.y > 0.5);
    return warm * smoothstep(white, white + 0.35, r);
}

// Quarter size: what is hot at or below this place, as far as heat rises
// over it (2.5 blocks, up to a sixth of the view), and how far off it is
// times that heat, so a filtered read between a hot texel and a cold one
// still finds the hot one's distance. The Nether's air is a little hot
// everywhere.
@fragment
fn fs_mask(in: Full) -> @location(0) vec4<f32> {
    let cell = vec2<i32>(in.position.xy);
    let size = vec2<i32>(g.screen.zw);
    let pixel = min(cell * 4 + 2, size - 1);
    let here = sight(pixel);
    var heat = 0.0;
    var near = 0.0;
    let most = g.screen.w / 6.0;
    for (var i = 0; i <= 8; i++) {
        let x = f32(i) / 8.0;
        // Close taps nearer together.
        let rise = most * x * x;
        let p = vec2<i32>(pixel.x, min(pixel.y + i32(rise), size.y - 1));
        let depth = depth_at(p);
        if depth <= 0.0 { continue; }
        let s = sight(p);
        let c = textureSampleLevel(image, mirror_read, (vec2<f32>(p) + 0.5) / g.screen.zw, 0.0).rgb;
        // Heat over it rises 2.5 blocks, and lies in front of what is
        // behind it, not of what is in front.
        let reach = 2.5 / max(s.distance * g.effects.w, 1e-4);
        let h = hot(c) * (1.0 - smoothstep(0.6 * reach, reach, rise)) * step(s.distance - 1.5, here.distance);
        if h > heat {
            heat = h;
            near = s.distance;
        }
    }
    if g.environment.x > 0.5 && g.environment.x < 1.5 && g.ambient.w < 0.5 {
        let air = 0.35 * smoothstep(4.0, 12.0, here.distance);
        if air > heat {
            heat = air;
            near = min(here.distance, 24.0);
        }
    }
    return vec4<f32>(heat, near * heat, 0.0, 1.0);
}

// The bend at a point in the hot air, in pixels of a 1080-pixel view: about
// two at most. Rises at about a block a second.
fn shimmer(p: vec3<f32>, far: f32) -> vec2<f32> {
    let a = rising(p, vec3<f32>(40.0, 160.0, 24.0), 4500.0);
    let b = rising(p, vec3<f32>(-30.0, 224.0, 44.0), 7000.0);
    let c = rising(p, vec3<f32>(55.0, 190.0, -35.0), 5200.0);
    // The finest wave fades first, as it gets smaller than a few pixels.
    let fine = 1.0 - smoothstep(24.0, 64.0, far);
    return vec2<f32>(0.6 * a + 0.4 * b * fine, 0.5 * c);
}

@fragment
fn fs_heat(in: Full) -> @location(0) vec4<f32> {
    let pixel = vec2<i32>(in.position.xy);
    let here = textureLoad(image, pixel, 0);
    let mask = textureSampleLevel(second, mirror_read, in.uv, 0.0).xy;
    let near = mask.y / max(mask.x, 1e-4);
    let amount = mask.x * haze_bend() * (1.0 - smoothstep(32.0, 96.0, near));
    if amount < 0.002 { return here; }
    let s = sight(pixel);
    // Something in front of the heat isn't bent: the mask is a quarter
    // size, so its edges spread past what is hot.
    if s.distance < near - 1.5 { return here; }
    // The air the heat is in, just this side of what is hot.
    let air = min(s.distance, max(near - 0.5, 0.5));
    let bend = shimmer(haze_world(eye_at() + s.dir * air), air) * amount * (2.0 / 1080.0);
    let uv = in.uv + vec2<f32>(bend.x * g.screen.w / g.screen.z, bend.y);
    // Nothing nearer than the heat is drawn bent into it.
    let other = depth_at(vec2<i32>(uv * g.screen.zw));
    if other > 0.0 && length(position_at(uv, other) - eye_at()) < air - 1.0 { return here; }
    return vec4<f32>(textureSampleLevel(image, mirror_read, uv, 0.0).rgb, here.a);
}

// ---------------------------------------------------------------------
// The view under water.

// The way a block face looks, from the depth either side of a pixel: the
// axis that changes least.
fn face_normal(pixel: vec2<i32>, at: vec3<f32>, dir: vec3<f32>) -> vec3<f32> {
    let uv = (vec2<f32>(pixel) + 0.5) / g.screen.zw;
    let step = 1.0 / g.screen.zw;
    let right = position_at(uv + vec2<f32>(step.x, 0.0), depth_at(pixel + vec2<i32>(1, 0))) - at;
    let down = position_at(uv + vec2<f32>(0.0, step.y), depth_at(pixel + vec2<i32>(0, 1))) - at;
    let n = abs(cross(right, down));
    var axis = vec3<f32>(0.0, 1.0, 0.0);
    if n.x > n.y && n.x > n.z {
        axis = vec3<f32>(1.0, 0.0, 0.0);
    } else if n.z > n.y {
        axis = vec3<f32>(0.0, 0.0, 1.0);
    }
    return select(axis, -axis, dot(axis, dir) > 0.0);
}

// How water takes each colour per block, from the biome's colour: a blue
// water loses red first, a grey or brown one is murky. Light, as the
// game's own fog under water already hides the distance.
fn haze_absorb() -> vec3<f32> {
    let tint = g.extra[EXTRA_WATER + 1u].xyz;
    let pure = clamp(tint / max(max(tint.r, tint.g), max(tint.b, 1e-3)), vec3<f32>(0.03), vec3<f32>(1.0));
    let murk = min(pure.r, min(pure.g, pure.b));
    return -0.018 * log(pure) + 0.004 + 0.012 * murk;
}

// The light the sun's caustics add to ground `below` blocks under the
// surface, as `detailed_water` draws them from above.
fn caustic_light(s: Sight, normal: vec3<f32>, below: f32) -> f32 {
    let sun = g.sun.xyz;
    let open = smoothstep(0.5, 0.95, g.extra[EXTRA_WATER].w);
    let noon = smoothstep(0.08, 0.4, sun.y) * (1.0 - g.params.w) * open;
    let footprint = s.distance * g.effects.w / max(abs(dot(s.dir, normal)), 0.05);
    let fade = exp(-0.1 * below) * smoothstep(0.0, 0.5, below) * (1.0 - smoothstep(0.08, 0.5, footprint))
        * (1.0 - smoothstep(24.0, 48.0, s.distance));
    if noon * fade < 0.01 { return 0.0; }
    let world = s.at - s.dir * 0.01 + vec3<f32>(g.environment.z, -haze_surface(), g.environment.w);
    let q = (floor(world * 16.0) + 0.5) / 16.0;
    let sunlit = smoothstep(0.7, 1.0, sunlight(s.at, normal, 1.0, 0.0).g);
    // Ground facing up takes the most, and walls some.
    let facing = 0.35 + 0.65 * max(normal.y, 0.0);
    return 0.9 * caustics(q.xz - sun.xz / max(sun.y, 0.25) * q.y) * noon * sunlit * fade * facing;
}

// A gentle sway of everything seen, fixed to the water a few blocks out.
fn wobble(s: Sight) -> vec2<f32> {
    let p = haze_world(eye_at() + s.dir * min(s.distance, 5.0));
    let a = rising(p, vec3<f32>(16.0, 24.0, 10.0), 600.0);
    let b = rising(p, vec3<f32>(-12.0, 20.0, 18.0), -720.0);
    return vec2<f32>(a, b) * (1.5 / 1080.0);
}

// The rays at this pixel: nine half-size reads, those at its distance
// first. Their weights cover the march's 2 x 2 stagger evenly.
fn rays_here(pixel: vec2<i32>, distance: f32) -> f32 {
    let edge = vec2<i32>(textureDimensions(second)) - 1;
    let middle = pixel / 2;
    var sum = 0.0;
    var weight = 0.0;
    for (var i = 0; i < 9; i++) {
        let o = vec2<i32>(i % 3 - 1, i / 3 - 1);
        let s = textureLoad(second, clamp(middle + o, vec2<i32>(0), edge), 0).xy;
        let box = select(1.0, 0.5, o.x != 0) * select(1.0, 0.5, o.y != 0);
        let w = box * (0.02 + 1.0 / (1.0 + abs(s.y - distance) / (0.05 * distance + 0.2)));
        sum += s.x * w;
        weight += w;
    }
    return sum / weight;
}

@fragment
fn fs_water(in: Full) -> @location(0) vec4<f32> {
    let pixel = vec2<i32>(in.position.xy);
    let here = textureLoad(image, pixel, 0);
    let s = sight(pixel);
    var color = here.rgb;
    if haze_bend() > 0.0 {
        let uv = in.uv + wobble(s) * haze_bend() * vec2<f32>(g.screen.w / g.screen.z, 1.0);
        color = textureSampleLevel(image, mirror_read, uv, 0.0).rgb;
    }
    if g.detail.z < 0.5 { return vec4<f32>(color, here.a); }

    let surface = haze_surface();
    // What the view crosses of the water: up to the surface where it
    // rises through it.
    var path = min(s.distance, 48.0);
    if surface > 0.0 && s.dir.y > 1e-3 { path = min(path, (surface - eye_at().y) / s.dir.y); }

    // Caustics on what lies below the surface.
    if surface > 0.0 && !s.open {
        let below = surface - s.at.y;
        if below > 0.0 {
            let normal = face_normal(pixel, s.at, s.dir);
            color *= 1.0 + caustic_light(s, normal, below);
        }
    }

    // The game's fog under water already hides the distance, so the water
    // only filters what it lets through: red goes first, then green, as
    // the biome's colour says. Light that has come from deeper, about the
    // middle of the view's path, is darker and bluer.
    let absorb = haze_absorb();
    let through = exp(-absorb * path);
    color *= min(through / max(dot(through, vec3<f32>(0.2126, 0.7152, 0.0722)), 1e-3), vec3<f32>(1.0));
    let deep = select(8.0, max(surface - s.dir.y * path * 0.5, 0.0), surface > 0.0);
    color *= exp(-absorb * deep * 0.35);
    let tint = g.extra[EXTRA_WATER + 1u].xyz;

    // Light falling through the surface.
    let sun = select(g.sun.xyz, g.moon.xyz, g.sun.y < 0.0);
    let warm = mix(vec3<f32>(1.0, 0.62, 0.32), vec3<f32>(1.0, 0.95, 0.85), smoothstep(0.05, 0.5, sun.y));
    let tone = select(warm, vec3<f32>(0.28, 0.36, 0.55), g.sun.y < 0.0);
    let light = rays_here(pixel, min(s.distance, 1000.0));
    let water = tint / max(max(tint.r, tint.g), max(tint.b, 1e-3));
    color += light * tone * mix(water, vec3<f32>(1.0), 0.35);
    return vec4<f32>(color, here.a);
}
