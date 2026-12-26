//! A camera and the resources sampled by its world, sun and reflected
//! passes. Each pass owns its uniform buffer. An attachment being written
//! is never in that pass's bind group, even behind a shader branch.

use super::{DEPTH_FORMAT, FrameParams, Frustum, Globals, Viewport};
use crate::entity::model::PoseVisibility;
use glam::{DVec3, Mat4, Vec3};
use wgpu::util::DeviceExt;

// Globals.shadows.w. Keep these entries in sync with passes.wgsl.
pub(super) const CASTER: f32 = 1.;
pub(super) const REFLECTION: f32 = 2.;
pub(super) const PORTRAIT: f32 = 3.;

pub(super) struct Camera {
    pub eye: DVec3,
    pub matrix: Mat4,
    pub forward: Vec3,
    pub frustum: Frustum,
}

impl Camera {
    /// Screen right and up after the final camera transform, including
    /// front view, sleeping rotation, hurt tilt and camera bob. Remove
    /// projection scale and avoid shearing billboards during distortion.
    pub fn billboard_axes(&self) -> [[f32; 4]; 2] {
        let right = self.matrix.row(0).truncate().normalize_or(Vec3::X);
        let up = right.cross(self.forward).normalize_or(Vec3::Y);
        [right.extend(0.0).to_array(), up.extend(0.0).to_array()]
    }

    fn projection(forward: Vec3, effect: Mat4, fov_y: f32, vp: Viewport) -> Mat4 {
        // Camera relative. DirectX-style NDC, reverse Z in [0, 1], Y up.
        let proj = glam::camera::rh::proj::directx::perspective_infinite_reverse(fov_y, vp.aspect(), 0.05);
        let view = glam::camera::rh::view::look_to_mat4(Vec3::ZERO, forward, Vec3::Y);
        proj * effect * view
    }

    pub fn new(p: &FrameParams, vp: Viewport) -> Self {
        let matrix = Self::projection(p.forward, p.view_effect, p.fov_y, vp);
        Self {
            eye: p.camera,
            matrix,
            forward: matrix.row(3).truncate().normalize_or(p.forward),
            frustum: Frustum::new(matrix),
        }
    }
}

/// Classify in-range poses after the tracking and fog tests. Keep
/// shadow casters even when they fall outside the camera frustum.
pub(crate) fn pose_filter(
    forward: Vec3,
    effect: Mat4,
    fov_y: f32,
    vp: Viewport,
    light: Option<(DVec3, Vec3)>,
) -> impl Fn(Vec3, Vec3) -> PoseVisibility {
    let frustum = Frustum::new(Camera::projection(forward, effect, fov_y, vp));
    let sun = light.map(|(eye, dir)| super::sun::Projection::new(eye, dir));
    move |lo, hi| {
        if frustum.intersects(lo, hi) {
            PoseVisibility::Camera
        } else if sun.as_ref().is_some_and(|p| p.intersects((lo + hi) * 0.5, (hi - lo) * 0.5)) {
            PoseVisibility::ShadowOnly
        } else {
            PoseVisibility::Culled
        }
    }
}

pub(super) struct Uniforms {
    pub buffer: wgpu::Buffer,
    pub group: wgpu::BindGroup,
}

impl Uniforms {
    pub fn write(&self, queue: &super::submission::Uploads, globals: &Globals) {
        queue.write_buffer(&self.buffer, 0, bytemuck::bytes_of(globals));
    }
}

struct Inputs {
    faces: wgpu::Buffer,
    compare: wgpu::Sampler,
    filter: wgpu::Sampler,
    fallback_depth: wgpu::TextureView,
    fallback_color: wgpu::TextureView,
    /// Present when the device has room for the effects' images.
    fallback_volume: Option<wgpu::TextureView>,
    layout: wgpu::BindGroupLayout,
}

/// What a view's passes sample. An absent image binds a 1 x 1 stand-in.
#[derive(Default, Clone, Copy)]
struct Images<'a> {
    sun: Option<&'a wgpu::TextureView>,
    actors: Option<&'a wgpu::TextureView>,
    water: Option<&'a wgpu::TextureView>,
    /// The opaque world's colour and depth, copied before anything
    /// translucent draws.
    scene: Option<&'a (wgpu::TextureView, wgpu::TextureView)>,
    hue: Option<&'a wgpu::TextureView>,
}

impl Inputs {
    fn bind(&self, device: &wgpu::Device, uniforms: &wgpu::Buffer, images: Images<'_>) -> wgpu::BindGroup {
        let Images { sun, actors, water, scene, hue } = images;
        let mut resources = vec![
            uniforms.as_entire_binding(),
            self.faces.as_entire_binding(),
            wgpu::BindingResource::TextureView(sun.unwrap_or(&self.fallback_depth)),
            wgpu::BindingResource::Sampler(&self.compare),
            wgpu::BindingResource::TextureView(water.unwrap_or(&self.fallback_color)),
            wgpu::BindingResource::Sampler(&self.filter),
            wgpu::BindingResource::TextureView(actors.unwrap_or(&self.fallback_depth)),
        ];
        if let Some(volume) = &self.fallback_volume {
            resources.extend([
                wgpu::BindingResource::TextureView(scene.map_or(&self.fallback_color, |s| &s.0)),
                wgpu::BindingResource::TextureView(scene.map_or(&self.fallback_depth, |s| &s.1)),
                wgpu::BindingResource::TextureView(hue.unwrap_or(volume)),
            ]);
        }
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("view inputs"),
            layout: &self.layout,
            entries: &resources
                .into_iter()
                .enumerate()
                .map(|(i, resource)| wgpu::BindGroupEntry { binding: i as u32, resource })
                .collect::<Vec<_>>(),
        })
    }
}

pub(super) struct Bindings {
    inputs: Inputs,
    pub world: Uniforms,
    /// `world`'s uniforms with the opaque scene's images. For passes that
    /// draw over the finished opaque world, never for the one drawing it.
    pub scene: wgpu::BindGroup,
    /// One per sun map, nearest first.
    pub casters: [Uniforms; 3],
    pub mirror: Uniforms,
    pub portrait: Uniforms,
    sun: Option<wgpu::TextureView>,
    actors: Option<wgpu::TextureView>,
    water: Option<wgpu::TextureView>,
    scene_images: Option<(wgpu::TextureView, wgpu::TextureView)>,
    hue: Option<wgpu::TextureView>,
}

impl Bindings {
    pub fn layout(&self) -> &wgpu::BindGroupLayout {
        &self.inputs.layout
    }

    /// Bindings 0 to 6 exist everywhere. The `effects` images need three
    /// more fragment textures than the 16 every device has.
    pub fn entries(shadows: bool, effects: bool) -> Vec<wgpu::BindGroupLayoutEntry> {
        let entry = |binding, visibility, ty| wgpu::BindGroupLayoutEntry { binding, visibility, ty, count: None };
        let buffer = |ty| wgpu::BindingType::Buffer { ty, has_dynamic_offset: false, min_binding_size: None };
        let texture = |sample_type| wgpu::BindingType::Texture {
            sample_type,
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        };
        let fragment = wgpu::ShaderStages::FRAGMENT;
        let mut entries = vec![
            entry(0, wgpu::ShaderStages::VERTEX_FRAGMENT, buffer(wgpu::BufferBindingType::Uniform)),
            entry(1, wgpu::ShaderStages::VERTEX, buffer(wgpu::BufferBindingType::Storage { read_only: true })),
            entry(2, fragment, texture(wgpu::TextureSampleType::Depth)),
            entry(
                3,
                fragment,
                wgpu::BindingType::Sampler(if shadows {
                    wgpu::SamplerBindingType::Comparison
                } else {
                    wgpu::SamplerBindingType::Filtering
                }),
            ),
            entry(4, fragment, texture(wgpu::TextureSampleType::Float { filterable: true })),
            entry(5, fragment, wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering)),
            entry(6, fragment, texture(wgpu::TextureSampleType::Depth)),
        ];
        if effects {
            let volume = wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                view_dimension: wgpu::TextureViewDimension::D3,
                multisampled: false,
            };
            entries.extend([
                entry(7, fragment, texture(wgpu::TextureSampleType::Float { filterable: true })),
                entry(8, fragment, texture(wgpu::TextureSampleType::Depth)),
                entry(9, fragment, volume),
            ]);
        }
        entries
    }

    pub fn new(device: &wgpu::Device, shadows: bool, effects: bool) -> Self {
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("view layout"),
            entries: &Self::entries(shadows, effects),
        });
        let placeholder = |format, dimension| {
            device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some("unused view input"),
                    size: wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: 1 },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension,
                    format,
                    usage: wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                    texture_binding_view_dimension: None,
                })
                .create_view(&Default::default())
        };
        let sampler = |compare| {
            device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("view sampler"),
                compare,
                min_filter: wgpu::FilterMode::Linear,
                mag_filter: wgpu::FilterMode::Linear,
                ..Default::default()
            })
        };
        let inputs = Inputs {
            layout,
            faces: device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("java model faces"),
                contents: bytemuck::cast_slice(&crate::mesh::java_face_words()),
                usage: wgpu::BufferUsages::STORAGE,
            }),
            compare: sampler(shadows.then_some(wgpu::CompareFunction::LessEqual)),
            filter: sampler(None),
            fallback_depth: placeholder(DEPTH_FORMAT, wgpu::TextureDimension::D2),
            fallback_color: placeholder(wgpu::TextureFormat::Rgba8Unorm, wgpu::TextureDimension::D2),
            fallback_volume: effects.then(|| placeholder(wgpu::TextureFormat::Rgba8Unorm, wgpu::TextureDimension::D3)),
        };
        let make = |label| {
            let buffer = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: std::mem::size_of::<Globals>() as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            Uniforms { group: inputs.bind(device, &buffer, Images::default()), buffer }
        };
        let world = make("world");
        Self {
            scene: inputs.bind(device, &world.buffer, Images::default()),
            world,
            casters: [make("sun"), make("sun, middle"), make("sun, far")],
            mirror: make("reflection"),
            portrait: make("inventory portrait"),
            inputs,
            sun: None,
            actors: None,
            water: None,
            scene_images: None,
            hue: None,
        }
    }

    pub fn set_faces(&mut self, device: &wgpu::Device, faces: wgpu::Buffer) {
        self.inputs.faces = faces;
        for caster in &mut self.casters {
            caster.group = self.inputs.bind(device, &caster.buffer, Images::default());
        }
        self.portrait.group = self.inputs.bind(device, &self.portrait.buffer, Images::default());
        self.rebind(device);
    }

    pub fn set_sun(
        &mut self,
        device: &wgpu::Device,
        view: Option<&wgpu::TextureView>,
        actors: Option<&wgpu::TextureView>,
    ) {
        if self.sun.as_ref() == view && self.actors.as_ref() == actors {
            return;
        }
        self.sun = view.cloned();
        self.actors = actors.cloned();
        self.rebind(device);
    }

    pub fn set_water(&mut self, device: &wgpu::Device, view: Option<&wgpu::TextureView>) {
        self.water = view.cloned();
        self.rebind_world(device);
    }

    /// The opaque scene's colour and depth copies, for [`Bindings::scene`].
    pub fn set_scene(&mut self, device: &wgpu::Device, images: Option<&(wgpu::TextureView, wgpu::TextureView)>) {
        if self.scene_images.as_ref() != images {
            self.scene_images = images.cloned();
            self.rebind_world(device);
        }
    }

    /// The volume of block light's hue round the eye.
    pub fn set_hue(&mut self, device: &wgpu::Device, volume: Option<&wgpu::TextureView>) {
        if self.hue.as_ref() != volume {
            self.hue = volume.cloned();
            self.rebind(device);
        }
    }

    fn rebind_world(&mut self, device: &wgpu::Device) {
        let images = Images {
            sun: self.sun.as_ref(),
            actors: self.actors.as_ref(),
            water: self.water.as_ref(),
            hue: self.hue.as_ref(),
            scene: None,
        };
        self.world.group = self.inputs.bind(device, &self.world.buffer, images);
        let images = Images { scene: self.scene_images.as_ref(), ..images };
        self.scene = self.inputs.bind(device, &self.world.buffer, images);
    }

    fn rebind(&mut self, device: &wgpu::Device) {
        self.rebind_world(device);
        let images = Images {
            sun: self.sun.as_ref(),
            actors: self.actors.as_ref(),
            hue: self.hue.as_ref(),
            ..Default::default()
        };
        self.mirror.group = self.inputs.bind(device, &self.mirror.buffer, images);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn camera_and_sun_keep_different_poses() {
        use PoseVisibility::*;
        let classify = |view: &dyn Fn(Vec3, Vec3) -> PoseVisibility, center: Vec3, extent| {
            let half = Vec3::splat(extent);
            view(center - half, center + half)
        };
        let vp = Viewport::full((120, 90));
        let behind = Vec3::Z * 14.;
        let side = Vec3::new(70., 0., -4.);
        let daylight = Some((DVec3::new(100., 70., -63.), Vec3::new(0., 0.3, 1.).normalize()));
        let ordinary = pose_filter(-Vec3::Z, Mat4::IDENTITY, 1., vp, None);
        let lit = pose_filter(-Vec3::Z, Mat4::IDENTITY, 1., vp, daylight);
        let zoom = pose_filter(-Vec3::Z, Mat4::IDENTITY, 0.1, vp, None);
        assert_eq!(classify(&ordinary, behind, 3.), Culled);
        assert_eq!(classify(&lit, behind, 3.), ShadowOnly);
        assert_eq!(classify(&lit, side, 3.), Culled);
        assert_eq!(classify(&ordinary, Vec3::new(12., 0., -32.), 2.), Camera);
        assert_eq!(classify(&zoom, Vec3::new(12., 0., -32.), 2.), Culled);
        assert_eq!(classify(&zoom, Vec3::new(3., 0., -32.), 2.), Camera);
        let rolled = pose_filter(-Vec3::Z, Mat4::from_rotation_z(std::f32::consts::FRAC_PI_2), 1., vp, None);
        let point = Vec3::new(21., 0., -32.);
        assert_eq!(classify(&ordinary, point, 1.), Camera);
        assert_eq!(classify(&rolled, point, 1.), Culled);
    }

    #[test]
    fn shadow_only_poses_do_not_count_as_visible_or_request_an_outline() {
        use crate::entity::{Mob, MobKind, model};
        let mut cow = Mob::new(MobKind::Cow, DVec3::new(0., 0., 24.), 0.);
        cow.name = crate::inventory::StackName::new("Moss").unwrap();
        cow.effects.add(crate::simulation::effects::Effect::Glowing, 0, 200);
        let mut mesh = model::EntityMesh::default();
        let light = (DVec3::ZERO, Vec3::new(0., 0.3, 1.).normalize());
        for sun in [Some(light), None] {
            mesh.clear();
            let visible = pose_filter(-Vec3::Z, Mat4::IDENTITY, 1., Viewport::full((160, 90)), sun);
            let view = model::MobView { forward: -Vec3::Z, visible: Some(&visible), light: None };
            assert_eq!(model::build(std::slice::from_ref(&cow), DVec3::ZERO, view, 64., 1., &mut mesh), 0);
            assert_eq!(mesh.shadow_only, usize::from(sun.is_some()));
            assert_eq!(mesh.skinned().is_empty(), sun.is_none());
            assert!(mesh.glow_skinned().is_empty() && mesh.glow_boxes().is_empty() && mesh.glow_verts().is_empty());
        }
    }

    #[test]
    fn wide_labels_active_beams_and_scaled_wings_extend_the_body_bounds() {
        use crate::entity::{Mob, MobKind, flags::Flag, model};
        let visible = pose_filter(-Vec3::Z, Mat4::IDENTITY, 0.2, Viewport::full((160, 160)), None);
        let view = model::MobView { forward: -Vec3::Z, visible: Some(&visible), light: None };
        let mut mesh = model::EntityMesh::default();
        let mut draw = |m: &Mob| {
            mesh.clear();
            model::build(std::slice::from_ref(m), DVec3::ZERO, view, 80., 1., &mut mesh)
        };
        let mut chicken = Mob::new(MobKind::Chicken, DVec3::new(6., -0.75, -7.), 0.);
        // The chicken is off the crosshair. Only a visible label can
        // extend its bounds into the camera.
        chicken.flags.set(Flag::CustomNameVisible, true);
        chicken.name = crate::inventory::StackName::new("Hen").unwrap();
        assert_eq!(draw(&chicken), 0);
        chicken.name = crate::inventory::StackName::new(&"W".repeat(144)).unwrap();
        assert_eq!(draw(&chicken), 1);
        chicken.flags.set(Flag::CustomNameVisible, false);
        assert_eq!(draw(&chicken), 0);

        let pos = DVec3::new(14., 0., -7.);
        let mut guardian = Mob::new(MobKind::Guardian, pos, 0.);
        guardian.aquatic.as_mut().unwrap().beam = Some(DVec3::new(0., 0., -8.));
        assert_eq!(draw(&guardian), 0);
        guardian.aquatic.as_mut().unwrap().charge = 1.;
        assert_eq!(draw(&guardian), 1);
        let mut phantom = Mob::new(MobKind::Phantom, pos, 0.);
        assert_eq!(draw(&phantom), 0);
        phantom.phantom.as_mut().unwrap().size = 40;
        assert_eq!(draw(&phantom), 1);
    }

    #[test]
    fn billboards_keep_screen_handedness_in_front_and_rolled_views() {
        let projection = glam::camera::rh::proj::directx::perspective_infinite_reverse(1.2, 1.6, 0.05);
        for forward in [Vec3::Z, -Vec3::Z, Vec3::new(1.0, -0.6, 1.0).normalize()] {
            let view = glam::camera::rh::view::look_to_mat4(Vec3::ZERO, forward, Vec3::Y);
            for roll in [0.0, 0.2, std::f32::consts::FRAC_PI_2] {
                let matrix = projection * Mat4::from_rotation_z(roll) * view;
                let camera = Camera { eye: DVec3::ZERO, matrix, forward, frustum: Frustum::new(matrix) };
                let [right, up] = camera.billboard_axes().map(glam::Vec4::from_array);
                let x = matrix * right;
                let y = matrix * up;
                assert!(x.x > 0.0 && x.y.abs() < 1e-5);
                assert!(y.y > 0.0 && y.x.abs() < 1e-5);
                assert!(right.dot(up).abs() < 1e-5);
            }
        }
    }
}
