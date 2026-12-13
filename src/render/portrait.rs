//! A clipped inventory view of the actual player model. Use the existing
//! entity and held-model pipelines with independent depth, vertices and
//! uniforms. A stationary pointer usually costs just the UI image draw.

use glam::{DVec3, Mat4, Vec3};
use std::f32::consts::FRAC_PI_2;

use super::{DEPTH_FORMAT, Globals, RenderStats, Renderer, block_model::GLINT};
use crate::entity::model::PlayerPose;
use crate::entity::model::{EntityMesh, PlayerAppearance, build_player};
use crate::player::{Player, StuckInBody};
use bytemuck::Zeroable;

/// Copy just the inputs consumed by build_player. No world positions,
/// gameplay IDs or mutable simulation objects enter the portrait cache.
#[derive(Clone, Copy, Default, PartialEq)]
pub struct Stance {
    pub pose: PlayerPose,
    pub fall_flying: bool,
    riding: bool,
    crouching: bool,
    swim: f32,
    flight_ticks: u32,
    elytra_rot: [[f32; 3]; 2],
    spin_attack: bool,
    stuck: StuckInBody,
    walk: [f32; 2],
}

impl From<&Player> for Stance {
    fn from(p: &Player) -> Self {
        Self {
            pose: p.pose,
            fall_flying: p.fall_flying,
            riding: p.vehicle.is_some(),
            crouching: p.crouching,
            swim: p.swim_amount,
            flight_ticks: p.fall_fly_ticks.min(10),
            elytra_rot: p.elytra_rot,
            spin_attack: p.spin_attack,
            stuck: p.stuck,
            walk: [p.animation.position, p.animation.speed],
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
pub struct Pose {
    pub dimensions: [u32; 2],
    /// Model blocks to fractions of the preview box.
    pub scale: [f32; 2],
    pub offset_y: f32,
    pub yaw: f32,
    pub head_yaw: f32,
    pub pitch: f32,
    pub tilt: f32,
    pub appearance: PlayerAppearance,
    pub stance: Stance,
}

#[derive(Clone, Copy)]
pub struct Request {
    /// First vertex of the portrait quad in the caller's UI.
    pub first: u32,
    pub pose: Pose,
}

impl Pose {
    fn geometry(&self, time: f32) -> EntityMesh {
        let mut player = Player::new(DVec3::ZERO);
        let s = self.stance;
        player.pose = s.pose;
        player.fall_flying = s.fall_flying;
        player.vehicle = s.riding.then_some(0);
        player.crouching = s.crouching;
        player.swim_amount = s.swim;
        player.fall_fly_ticks = s.flight_ticks;
        player.elytra_rot = s.elytra_rot;
        player.spin_attack = s.spin_attack;
        player.stuck = s.stuck;
        player.animation.position = s.walk[0];
        player.animation.speed = s.walk[1];
        player.animation.previous_speed = s.walk[1];
        player.animation.body_yaw = FRAC_PI_2 + self.yaw;
        player.yaw = player.animation.body_yaw + self.head_yaw;
        player.pitch = self.pitch;
        let mut mesh = EntityMesh::flat();
        build_player(&player, DVec3::ZERO, DVec3::ZERO, (1., 0.), time, self.appearance, &mut mesh);
        mesh
    }

    /// GuiEntityRenderer translates by half the current bounding height
    /// plus the screen's offset, then rotates about the feet. +Z faces
    /// the viewer, hence a larger reverse depth.
    fn matrix(&self) -> Mat4 {
        Mat4::from_translation(Vec3::Z * 0.5)
            * Mat4::from_scale(Vec3::new(2. * self.scale[0], 2. * self.scale[1], 0.1))
            * Mat4::from_translation(-Vec3::Y * (self.stance.pose.height() as f32 * 0.5 + self.offset_y))
            * Mat4::from_rotation_x(-self.tilt)
    }
}

#[derive(Default)]
struct Content {
    pose: Option<Pose>,
    layers: Vec<u16>,
    glint: bool,
    tick: u32,
}

impl Content {
    fn changed_layers(&mut self, mut layers: impl Iterator<Item = u16>) {
        if layers.any(|l| self.layers.binary_search(&l).is_ok()) {
            self.pose = None;
        }
    }

    fn reusable(&self, pose: &Pose, tick: u32) -> bool {
        self.pose.as_ref() == Some(pose) && !self.glint && self.tick == tick
    }
}

pub(super) struct Cache {
    dimensions: [u32; 2],
    color: wgpu::TextureView,
    depth: wgpu::TextureView,
    pub(super) ui: wgpu::BindGroup,
    content: Content,
    buffer: wgpu::Buffer,
    item_offset: u64,
    actor: u32,
    opaque: u32,
    items: u32,
}

impl Cache {
    pub(super) fn changed_layers(&mut self, layers: impl Iterator<Item = u16>) {
        self.content.changed_layers(layers);
    }

    pub(super) fn changed_skin(&mut self, layer: u16) {
        if self.content.pose.is_some_and(|p| p.appearance.skin.layer == layer) {
            self.content.pose = None;
        }
    }

    fn vertices(device: &wgpu::Device, bytes: u64) -> wgpu::Buffer {
        device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("inventory player and equipment"),
            size: bytes.max(4).next_power_of_two(),
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        })
    }

    fn new(renderer: &Renderer, dimensions: [u32; 2]) -> Self {
        let device = &renderer.device;
        let texture = |format, usage| {
            device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some("inventory portrait"),
                    size: wgpu::Extent3d { width: dimensions[0], height: dimensions[1], depth_or_array_layers: 1 },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    texture_binding_view_dimension: None,
                    format,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT | usage,
                    view_formats: &[],
                })
                .create_view(&Default::default())
        };
        let color = texture(renderer.frame_format, wgpu::TextureUsages::TEXTURE_BINDING);
        let depth = texture(DEPTH_FORMAT, wgpu::TextureUsages::empty());
        // The overlay group normally contains the font and image atlas.
        // No glyphs are read during this six-vertex draw.
        let ui = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("portrait image"),
            layout: &renderer.ui_pipeline.get_bind_group_layout(2),
            entries: &[0, 1]
                .map(|binding| wgpu::BindGroupEntry { binding, resource: wgpu::BindingResource::TextureView(&color) }),
        });
        Self {
            dimensions,
            color,
            depth,
            ui,
            content: Content::default(),
            buffer: Self::vertices(device, 16 * 1024),
            item_offset: 0,
            actor: 0,
            opaque: 0,
            items: 0,
        }
    }

    fn upload(
        &mut self,
        device: &wgpu::Device,
        queue: &super::submission::Uploads,
        pose: Pose,
        mesh: &EntityMesh,
        mut items: super::block_model::ModelVertices,
    ) {
        self.actor = mesh.len() as u32;
        self.opaque = items.opaque.len() as u32;
        items.opaque.append(&mut items.translucent);
        self.items = items.opaque.len() as u32;
        let content = &mut self.content;
        content.pose = Some(pose);
        content.glint = pose.appearance.armor.iter().flatten().any(|a| a.glint);
        content.layers.clear();
        for tri in mesh.as_chunks::<3>().0 {
            let [_, material, lo, hi] = tri[0].torch;
            let layer = u16::from_le_bytes([lo, hi]);
            match material {
                2 | 6 | 8 | 10 => content.layers.push(layer),
                7 => content.layers.push(layer & 4095),
                _ => {}
            }
        }
        for tri in items.opaque.as_chunks::<3>().0 {
            let layer = tri[0].layer;
            content.glint |= layer & GLINT != 0;
            content.layers.push((layer & !GLINT) as u16);
        }
        content.layers.sort_unstable();
        content.layers.dedup();
        let actor = bytemuck::cast_slice(&mesh[..]);
        let equipment = bytemuck::cast_slice(&items.opaque);
        self.item_offset = actor.len() as u64;
        let bytes = self.item_offset + equipment.len() as u64;
        if bytes > self.buffer.size() {
            self.buffer = Self::vertices(device, bytes);
        }
        if !actor.is_empty() {
            queue.write_buffer(&self.buffer, 0, actor);
        }
        if !equipment.is_empty() {
            queue.write_buffer(&self.buffer, self.item_offset, equipment);
        }
    }
}

impl Renderer {
    pub(super) fn prepare_portrait(
        &mut self,
        encoder: &mut super::submission::Recording,
        req: Option<&Request>,
        view: usize,
        globals: &Globals,
        stats: &mut RenderStats,
    ) {
        self.portrait_at = req.map(|r| r.first);
        let Some(&Request { pose, .. }) = req else {
            // Only the local player's view owns a container screen. Do
            // not evict its image when drawing a split-screen follower.
            if view == 0 {
                self.portrait = None;
            }
            return;
        };
        if self.portrait.as_ref().is_none_or(|p| p.dimensions != pose.dimensions) {
            self.portrait = Some(Cache::new(self, pose.dimensions));
        }
        let image = self.portrait.as_mut().unwrap();
        let tick = (globals.sun[3] * 20.).floor() as u32;
        if image.content.reusable(&pose, tick) {
            stats.portrait_hits += 1;
            return;
        }
        let matrix = pose.matrix();
        // Java extracts the inventory state at a whole simulation tick.
        // Tick the idle pose, fire and saw, but scroll glint every frame.
        if image.content.pose.as_ref() != Some(&pose) || image.content.tick != tick {
            let mesh = pose.geometry(tick as f32 * 0.05);
            let forward = -matrix.row(2).truncate().normalize();
            let items = self.block_models.portrait_geometry(&mesh, forward);
            image.upload(&self.device, &self.queue, pose, &mesh, items);
        }
        image.content.tick = tick;

        let mut g = Globals::zeroed();
        g.sun = [0., 1., 0., globals.sun[3]];
        g.view_proj = matrix.to_cols_array_2d();
        g.fog = [1000., 1200., 1000., 1200.];
        g.shadows[3] = super::view::PORTRAIT;
        self.views.portrait.write(&self.queue, &g);
        let mut pass = encoder.begin(
            super::submission::Phase::Portrait,
            wgpu::RenderPassDescriptor {
                label: Some("inventory portrait"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &image.color,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &image.depth,
                    depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(0.), store: wgpu::StoreOp::Discard }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            },
        );
        pass.set_bind_group(0, &self.views.portrait.group, &[]);
        pass.set_bind_group(1, &self.blocks_bg, &[]);
        if image.actor > 0 {
            self.entities.portrait_pipeline(&mut pass);
            pass.set_vertex_buffer(0, image.buffer.slice(..image.item_offset));
            pass.draw(0..image.actor, 0..1);
        }
        if image.items > 0 {
            pass.set_vertex_buffer(0, image.buffer.slice(image.item_offset..));
            for (range, blended) in [(0..image.opaque, false), (image.opaque..image.items, true)] {
                if !range.is_empty() {
                    self.block_models.portrait_pipeline(&mut pass, blended);
                    pass.draw(range, 0..1);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entity::{
        armor::{ArmorKind, Worn},
        player_model::{ModelParts, SKIN_SLOT_LAYER, SkinRef},
    };
    use crate::inventory::Stack;
    use crate::item::Item;

    fn front() -> Pose {
        Pose {
            dimensions: [147, 210],
            scale: [30. / 49., 30. / 70.],
            offset_y: 0.0625,
            yaw: 0.,
            head_yaw: 0.,
            pitch: 0.,
            tilt: 0.,
            appearance: PlayerAppearance::default(),
            stance: Stance::default(),
        }
    }

    #[test]
    fn front_view_fits_and_hands_are_nearer_than_the_back() {
        let pose = front();
        let view = pose.matrix();
        assert!(view.transform_point3(Vec3::Z).z > view.transform_point3(-Vec3::Z).z);
        let mut top = f32::MIN;
        let mut feet = f32::MAX;
        for v in pose.geometry(0.).iter() {
            let p = view.transform_point3(Vec3::from(v.pos));
            assert!(p.x.abs() < 1. && p.y.abs() < 1. && (0.0..1.0).contains(&p.z));
            top = top.max(p.y);
            feet = feet.min(p.y);
        }
        assert!(top > 0.75 && feet < -0.75);
        let mut tilted = pose;
        tilted.tilt = 0.35;
        let feet = |p: Pose| p.matrix().transform_point3(Vec3::ZERO);
        assert!((feet(tilted) - feet(pose)).length() < 1e-5);
        assert!((feet(tilted).y + 2. * (0.9 + 0.0625) * 30. / 70.).abs() < 1e-5);
    }

    #[test]
    fn pointer_moves_the_front_of_the_head_toward_it() {
        let mut p = front();
        let normal = |p: Pose| {
            let mesh = p.geometry(0.);
            let face = |i: usize| mesh[i..i + 6].iter().map(|v| Vec3::from(v.pos)).sum::<Vec3>() / 6.;
            (face(30) - face(24)).normalize()
        };
        assert!(normal(p).z > 0.99);
        p.yaw = 0.25;
        p.head_yaw = 0.25;
        p.pitch = 0.20;
        let n = normal(p);
        assert!(n.x < -0.4 && n.y > 0.15 && n.z > 0.8, "{n:?}");
    }

    #[test]
    fn posture_changes_geometry_and_reference_height() {
        let mut player = Player::new(DVec3::ZERO);
        let mut p = front();
        let upright = p.geometry(0.);
        for pose in [PlayerPose::Crouching, PlayerPose::Swimming, PlayerPose::FallFlying] {
            player.pose = pose;
            player.swim_amount = f32::from(pose == PlayerPose::Swimming);
            player.fall_flying = pose == PlayerPose::FallFlying;
            player.fall_fly_ticks = 12;
            p.stance = Stance::from(&player);
            assert!(p.geometry(0.)[..] != upright[..]);
            assert!(p.matrix().transform_point3(Vec3::ZERO).y > front().matrix().transform_point3(Vec3::ZERO).y);
        }
        p = front();
        p.stance.riding = true;
        assert!(p.geometry(0.)[..] != upright[..]);
        p = front();
        p.appearance.hurt = true;
        p.appearance.burning = true;
        let hurt = p.geometry(1.);
        assert!(hurt.len() > upright.len() && hurt.iter().any(|v| v.light[2] > 0));
    }

    #[test]
    fn world_skin_arms_clothing_armor_and_both_stacks() {
        let mut pose = front();
        let width = |p: &Pose| p.geometry(0.).iter().map(|v| v.pos[0].abs()).fold(0., f32::max);
        let regular = width(&pose);
        pose.appearance.skin = SkinRef { layer: SKIN_SLOT_LAYER + 3, slim: true };
        let slim = pose.geometry(0.);
        assert!(width(&pose) < regular);
        assert!(
            slim.iter().all(|v| v.torch[1] == 1 && u16::from_le_bytes([v.torch[2], v.torch[3]]) == SKIN_SLOT_LAYER + 3)
        );
        pose.appearance.model_parts = ModelParts(0);
        assert_eq!(pose.geometry(0.).len() * 2, slim.len());
        pose.appearance.armor[1] = Some(Worn { kind: ArmorKind::Iron, glint: true, dye: None, trim: None });
        pose.appearance.held = Some(Item::APPLE);
        pose.appearance.off_stack = Some(Stack::new(Item::BREAD, 2));
        let dressed = pose.geometry(0.);
        assert!(dressed.iter().any(|v| v.torch[1] == 3 && v.color[3] > 127));
        assert_eq!(dressed.held_items().len(), 2);
        let centre = |m: &EntityMesh| m.held_items()[0].transform.transform_point3(Vec3::splat(0.5)).x;
        pose.appearance.left_handed = true;
        assert!(centre(&dressed) * centre(&pose.geometry(0.)) < 0.);
    }

    #[test]
    fn redraw_only_for_changed_appearance_pose_art_or_glint_tick() {
        let pose = front();
        let mut c = Content { pose: Some(pose), layers: vec![12, 15], ..Default::default() };
        c.changed_layers([11, 18].into_iter());
        assert!(c.reusable(&pose, 0));
        assert!(!c.reusable(&pose, 4));
        assert!(!c.reusable(&Pose { yaw: 0.5, ..pose }, 0));
        let mut equipped = pose;
        equipped.appearance.off_stack = Some(Stack::new(Item::APPLE, 1));
        assert!(!c.reusable(&equipped, 0));
        c.glint = true;
        assert!(!c.reusable(&pose, 0));
        assert!(!c.reusable(&pose, 4));
        c.glint = false;
        c.changed_layers([11, 15, 18].into_iter());
        assert!(!c.reusable(&pose, 0));
    }
}
