// Motion blur (round 2, T1), the stage in post/motion.rs.
//
// `image` is a copy of the view's image at its full size. Each pixel finds
// where its point was when the shutter opened, from the opaque depth and the
// last frame's view-projection, and averages the picture along that way.
//
// g.extra[EXTRA_TEMPORAL + 1]: z the share of the last frame's movement the
// shutter saw (0 for none), w the longest streak, in pixels of the view.
// g.extra[EXTRA_TEMPORAL].xy is this frame's jitter (temporal.wgsl).

@fragment
fn fs_motion(in: Full) -> @location(0) vec4<f32> {
    let size = vec2<f32>(textureDimensions(image));
    let middle = textureLoad(image, vec2<i32>(in.position.xy), 0);
    let share = g.extra[EXTRA_TEMPORAL + 1].z;
    // The opaque depth is at Render Scale's size.
    let drawn = vec2<i32>(textureDimensions(scene_depth));
    let depth = textureLoad(scene_depth, clamp(vec2<i32>(in.uv * vec2<f32>(drawn)), vec2<i32>(0), drawn - 1), 0);
    let ndc = vec2<f32>(2.0 * in.uv.x - 1.0, 1.0 - 2.0 * in.uv.y);
    let now = vec4<f32>(ndc, max(depth, 1e-7), 1.0);
    let past = g.prev_view_proj * (g.inv_view_proj * (now + vec4<f32>(g.extra[EXTRA_TEMPORAL].xy, 0.0, 0.0)));
    // `now` and `past` share their scale, so the shutter's share of the way
    // between them holds for a frame that turned far, even behind the camera.
    let open = mix(now, past, share);
    if open.w <= 0.0 || share <= 0.0 { return middle; }
    let open_uv = open.xy / open.w * vec2<f32>(0.5, -0.5) + 0.5;
    var streak = (in.uv - open_uv) * size;
    let reach = length(streak);
    if reach < 0.5 { return middle; }
    streak *= min(1.0, g.extra[EXTRA_TEMPORAL + 1].w / reach);
    // Evenly along the streak, centred on the pixel, each read bilinear so
    // the steps stay under about two pixels.
    let count = select(8, 16, g.camera.y > 1.5);
    var sum = vec3<f32>(0.0);
    for (var i = 0; i < count; i += 1) {
        let t = (f32(i) + 0.5) / f32(count) - 0.5;
        sum += textureSampleLevel(image, mirror_read, (in.position.xy + streak * t) / size, 0.0).rgb;
    }
    return vec4<f32>(sum / f32(count), middle.a);
}
