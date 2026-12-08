//! v1.0 R17b: the UI blends sRGB values as Java's GUI does, measured on a
//! GPU. Each case is one pixel: the scene's sRGB value is written straight
//! into an sRGB texture, a UI fill is drawn over it with the game's own UI
//! shader and pipeline ([`super::create_ui_pipeline`]), and the pixel is
//! read back. Three rows:
//!
//! 0. this track: the UI view (the texture's non-sRGB view, `SRGB_UI`);
//! 1. the fallback for adapters without that view (`SRGB_UI` off, the sRGB
//!    view, the shader imitating Java's blend as `style::veil` did);
//! 2. before this track: the colour converted to linear on the CPU, with
//!    `style::veil`'s compensation as it was, blended in linear light.
//!
//! Java's result is `round(src * a + dst * (1 - a))` on the bytes. The test
//! needs an adapter (Boat's lavapipe, Metal, DX12); without one it says so
//! and passes.

use super::ui::{Color, Ui};

/// (name, scene sRGB bytes, Java's packed `0xAARRGGBB` fill).
const CASES: [(&str, [u8; 3], u32); 10] = [
    ("menu veil over 200", [200; 3], 0x4000_0000),
    ("black 50% over 255", [255; 3], 0x8000_0000),
    ("black 75% over 60", [60; 3], 0xC000_0000),
    ("list backing over 128", [128; 3], 0x7000_0000),
    ("container veil over 120", [120; 3], 0xC010_1010),
    ("death veil over 128", [128; 3], 0xA080_3030),
    ("death veil over sky", [120, 165, 255], 0xA080_3030),
    ("white 50% over black", [0; 3], 0x80FF_FFFF),
    ("slot highlight over slot", [139; 3], 0x80FF_FFFF),
    ("tooltip over grass", [95, 159, 53], 0xF010_0010),
];

/// Java's GUI result for one case.
fn java(scene: [u8; 3], packed: u32) -> [u8; 3] {
    let a = (packed >> 24) as f32 / 255.0;
    std::array::from_fn(|i| {
        let c = (packed >> (16 - 8 * i) & 255) as f32;
        (c * a + f32::from(scene[i]) * (1.0 - a)).round() as u8
    })
}

/// The fill as the UI is given it now: sRGB with Java's alpha.
fn fill(packed: u32) -> Color {
    let c = |shift: u32| (packed >> shift & 255) as f32 / 255.0;
    [c(16), c(8), c(0), (packed >> 24) as f32 / 255.0]
}

fn srgb_to_linear(v: f32) -> f32 {
    if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
}
fn linear_to_srgb(v: f32) -> f32 {
    if v <= 0.003_130_8 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 }
}

/// The vertex colour the UI drew before this track: `style::veil` (alpha
/// raised to `1 - (1 - a)^2.2`, the colour chosen to match Java over mid
/// grey), then `render::ui::linear`.
fn before(packed: u32) -> Color {
    let a = (packed >> 24) as f32 / 255.0;
    let la = 1.0 - (1.0 - a).powf(2.2);
    let c = |shift: u32| {
        let byte = (packed >> shift & 255) as f32;
        let java = srgb_to_linear(byte / 255.0 * a + 0.5 * (1.0 - a));
        let srgb = linear_to_srgb(((java - srgb_to_linear(0.5) * (1.0 - la)) / la).clamp(0.0, 1.0));
        srgb_to_linear(srgb)
    };
    [c(16), c(8), c(0), la]
}

/// Draws one row of fills over the scene through `view` with `pipeline`.
#[allow(clippy::too_many_arguments)]
fn draw_row(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    pipeline: &wgpu::RenderPipeline,
    groups: &[wgpu::BindGroup; 3],
    view: &wgpu::TextureView,
    row: u32,
    colours: &[Color],
    width: u32,
) {
    let mut ui = Ui::with_scale(width as f32, 3.0, 1.0);
    for (x, &c) in colours.iter().enumerate() {
        ui.rect(x as f32, row as f32, 1.0, 1.0, c);
    }
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("ui blend vertices"),
        size: std::mem::size_of_val(ui.verts.as_slice()) as u64,
        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    queue.write_buffer(&buffer, 0, bytemuck::cast_slice(&ui.verts));
    let mut encoder = device.create_command_encoder(&Default::default());
    {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("ui blend"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_pipeline(pipeline);
        for (i, group) in groups.iter().enumerate() {
            pass.set_bind_group(i as u32, group, &[]);
        }
        pass.set_vertex_buffer(0, buffer.slice(..));
        pass.draw(0..ui.verts.len() as u32, 0..1);
    }
    queue.submit([encoder.finish()]);
}

#[test]
fn the_ui_blends_srgb_values_like_java_on_the_gpu() {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let Ok(adapter) = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default())) else {
        eprintln!("ui blend: no GPU adapter here, nothing measured");
        return;
    };
    let flags = adapter.get_downlevel_capabilities().flags;
    let Some(ui_format) = super::srgb_ui_format(wgpu::TextureFormat::Rgba8UnormSrgb, flags) else {
        eprintln!("ui blend: {} has no non-sRGB texture views, nothing measured", adapter.get_info().name);
        return;
    };
    let (device, queue) =
        pollster::block_on(adapter.request_device(&Default::default())).expect("a device from the adapter");
    eprintln!("ui blend: {} ({:?})", adapter.get_info().name, adapter.get_info().backend);

    // The bind groups the UI shader reads: one texel of everything.
    let texture = |label, format, layers, dimension| {
        let t = device.create_texture(&wgpu::TextureDescriptor {
            label: Some(label),
            size: wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: layers },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        t.create_view(&wgpu::TextureViewDescriptor { dimension: Some(dimension), ..Default::default() })
    };
    let array = texture("blocks", wgpu::TextureFormat::Rgba8UnormSrgb, 1, wgpu::TextureViewDimension::D2Array);
    let font = texture("font", wgpu::TextureFormat::R8Unorm, 1, wgpu::TextureViewDimension::D2);
    let images = texture("images", wgpu::TextureFormat::Rgba8UnormSrgb, 1, wgpu::TextureViewDimension::D2);
    let globals_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: None,
        entries: &[wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        }],
    });
    let entries = super::blocks_layout_entries();
    let blocks_layout =
        device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: None, entries: &entries });
    let plain = |binding| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    };
    let font_layout = device
        .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: None, entries: &[plain(0), plain(1)] });
    let globals = device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: std::mem::size_of::<super::Globals>() as u64,
        usage: wgpu::BufferUsages::UNIFORM,
        mapped_at_creation: false,
    });
    let sampler = device.create_sampler(&Default::default());
    let block_entries: Vec<_> = entries
        .iter()
        .map(|e| wgpu::BindGroupEntry {
            binding: e.binding,
            resource: if e.binding == 1 {
                wgpu::BindingResource::Sampler(&sampler)
            } else {
                wgpu::BindingResource::TextureView(&array)
            },
        })
        .collect();
    let groups = [
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &globals_layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: globals.as_entire_binding() }],
        }),
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &blocks_layout,
            entries: &block_entries,
        }),
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &font_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&font) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&images) },
            ],
        }),
    ];
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: None,
        bind_group_layouts: &[Some(&globals_layout), Some(&blocks_layout), Some(&font_layout)],
        immediate_size: 0,
    });
    let frame_format = wgpu::TextureFormat::Rgba8UnormSrgb;
    let srgb_pipeline = super::create_ui_pipeline(&device, &layout, None, true, ui_format);
    let fallback_pipeline = super::create_ui_pipeline(&device, &layout, None, false, frame_format);
    // Fragments passed through as they are, onto the sRGB view: the
    // pipeline before this track.
    let before_pipeline = super::create_ui_pipeline(&device, &layout, None, true, frame_format);

    // The scene: three rows of the cases' sRGB bytes, written as stored.
    let width = CASES.len() as u32;
    let target = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("ui blend target"),
        size: wgpu::Extent3d { width, height: 3, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: frame_format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC | wgpu::TextureUsages::COPY_DST,
        view_formats: &[ui_format],
        texture_binding_view_dimension: None,
    });
    let scene: Vec<u8> = (0..3).flat_map(|_| CASES.iter().flat_map(|c| [c.1[0], c.1[1], c.1[2], 255])).collect();
    queue.write_texture(
        target.as_image_copy(),
        &scene,
        wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(width * 4), rows_per_image: Some(3) },
        wgpu::Extent3d { width, height: 3, depth_or_array_layers: 1 },
    );
    let frame_view = target.create_view(&Default::default());
    let ui_view = target.create_view(&wgpu::TextureViewDescriptor { format: Some(ui_format), ..Default::default() });
    let now: Vec<Color> = CASES.iter().map(|c| fill(c.2)).collect();
    let old: Vec<Color> = CASES.iter().map(|c| before(c.2)).collect();
    draw_row(&device, &queue, &srgb_pipeline, &groups, &ui_view, 0, &now, width);
    draw_row(&device, &queue, &fallback_pipeline, &groups, &frame_view, 1, &now, width);
    draw_row(&device, &queue, &before_pipeline, &groups, &frame_view, 2, &old, width);

    // Read the three rows back.
    let row = (width * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("ui blend readback"),
        size: u64::from(row * 3),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&Default::default());
    encoder.copy_texture_to_buffer(
        target.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: Some(3) },
        },
        wgpu::Extent3d { width, height: 3, depth_or_array_layers: 1 },
    );
    queue.submit([encoder.finish()]);
    buffer.slice(..).map_async(wgpu::MapMode::Read, |r| r.expect("map the readback"));
    device.poll(wgpu::PollType::wait_indefinitely()).expect("poll the device");
    let mapped = buffer.slice(..).get_mapped_range().expect("read the readback");
    let pixel = |y: u32, x: u32| -> [u8; 3] {
        let at = (y * row + x * 4) as usize;
        [mapped[at], mapped[at + 1], mapped[at + 2]]
    };
    let worst = |a: [u8; 3], b: [u8; 3]| (0..3).map(|i| a[i].abs_diff(b[i])).max().unwrap_or(0);
    eprintln!("ui blend: case | Java | UI view (R17b) | sRGB fallback | before R17b");
    let mut off = Vec::new();
    for (x, &(name, scene, packed)) in CASES.iter().enumerate() {
        let expected = java(scene, packed);
        let [now, fallback, old] = [0, 1, 2].map(|y| pixel(y, x as u32));
        eprintln!(
            "ui blend: {name} | {expected:?} | {now:?} ({}) | {fallback:?} ({}) | {old:?} ({})",
            worst(now, expected),
            worst(fallback, expected),
            worst(old, expected)
        );
        if worst(now, expected) > 1 {
            off.push(format!("{name}: {now:?} vs Java's {expected:?}"));
        }
    }
    assert!(off.is_empty(), "the UI view blends as Java does within a byte: {off:?}");
}
