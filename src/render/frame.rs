//! A view's world passes, up to its interface. Classic draws into the
//! frame. `post` draws the same parts into an HDR image.

use super::{
    CROSS, CUTOUT, FrameParams, OPAQUE, Phase, RenderStats, Renderer, TRANSLUCENT, blend,
    draws::Eye,
    edges, face_runs,
    post::WorldView,
    submission::{Pass, Recording},
};

impl Renderer {
    /// Terrain, actors, models and solid particles, then the sky behind
    /// them. Nothing here reads the scene images.
    pub(super) fn draw_solid(&self, pass: &mut Pass<'_>, stats: &mut RenderStats) {
        pass.set_bind_group(0, &self.views.world.group, &[]);
        pass.set_bind_group(1, &self.blocks_bg, &[]);
        pass.set_index_buffer(self.quad_indices.slice(..), wgpu::IndexFormat::Uint32);
        pass.set_vertex_buffer(0, self.instances.slice(..));
        for (phase, pipeline, kind) in [
            (Phase::Opaque, &self.world.opaque, OPAQUE),
            (Phase::Cutout, &self.world.cutout, CUTOUT),
            (Phase::Cross, &self.world.cross, CROSS),
        ] {
            pass.phase = phase;
            pass.set_pipeline(pipeline);
            stats.quads += self.draws.draw(Eye::View, kind, pass, &self.terrain.arena);
        }
        pass.phase = Phase::Actors;
        self.entities.draw(pass);
        pass.phase = Phase::Models;
        self.block_models.draw_world(pass);
        pass.phase = Phase::Particles;
        self.particles.draw(pass);

        // Sky after terrain so early-z skips covered pixels.
        pass.phase = Phase::Sky;
        pass.set_pipeline(&self.world.sky);
        pass.draw(0..3, 0..1);
    }

    /// The selection, then everything translucent in order. `group` is the
    /// view group these sample, with or without the scene images.
    pub(super) fn draw_over(
        &self,
        pass: &mut Pass<'_>,
        stats: &mut RenderStats,
        group: &wgpu::BindGroup,
        world: &WorldView<'_>,
    ) {
        let order: &blend::Order = &self.blends[world.slot];
        pass.set_bind_group(0, group, &[]);
        pass.set_bind_group(1, &self.blocks_bg, &[]);
        pass.set_index_buffer(self.quad_indices.slice(..), wgpu::IndexFormat::Uint32);
        if world.lines > 0 {
            pass.phase = Phase::Selection;
            pass.set_pipeline(&self.world.line);
            pass.set_vertex_buffer(0, self.line_buf.slice(..));
            pass.draw(0..world.lines, 0..1);
        }

        self.entities.draw_water_patches(pass);
        pass.set_vertex_buffer(0, self.instances.slice(..));
        // The sections past the sorted faces' budget, farthest first.
        pass.phase = Phase::Translucent;
        pass.set_pipeline(&self.world.translucent);
        let mut page = None;
        for i in (order.coarse_from..self.visible.len()).rev() {
            let v = &self.visible[i];
            let mesh = &self.terrain.meshes[v.mesh];
            let offsets = &mesh.offsets[TRANSLUCENT * 6..TRANSLUCENT * 6 + 7];
            face_runs(offsets, mesh.mask(v.faces, TRANSLUCENT), |first_quad, quads| {
                if page != Some(mesh.alloc.page) {
                    pass.page(self.terrain.arena.bind_group(mesh.alloc.page));
                    page = Some(mesh.alloc.page);
                }
                let base = (mesh.alloc.offset + first_quad) * 4;
                pass.draw_indexed(0..quads * 6, base as i32, i as u32..i as u32 + 1);
                stats.quads += quads as u64;
                stats.coarse_blends += 1;
            });
        }
        self.draw_blends(pass, stats, order);
        pass.phase = Phase::Border;
        self.border.draw(pass);
        pass.phase = Phase::DebugLines;
        self.debug_lines.draw(pass);

        if world.glowing
            && let Some(mask) = self.outline.bind_group()
        {
            pass.phase = Phase::Outline;
            pass.set_pipeline(&self.outline.pipeline);
            pass.set_bind_group(0, mask, &[]);
            pass.draw(0..3, 0..1);
        }
        pass.phase = Phase::Names;
        pass.set_bind_group(0, group, &[]);
        pass.set_bind_group(1, &self.blocks_bg, &[]);
        self.entities.draw_names(pass);
    }

    pub(super) fn draw_held(&self, pass: &mut Pass<'_>) {
        pass.set_bind_group(0, &self.views.world.group, &[]);
        pass.set_bind_group(1, &self.blocks_bg, &[]);
        pass.phase = Phase::Hands;
        self.block_models.draw_hands(pass);
    }

    /// The world straight into the output, in one pass unless the edges are
    /// smoothed. Classic, and Enhanced on a device without the effects.
    pub(super) fn draw_plain(
        &mut self,
        encoder: &mut Recording,
        stats: &mut RenderStats,
        p: &FrameParams,
        world: WorldView<'_>,
    ) {
        if let Some(post) = &mut self.post {
            post.release();
            self.views.set_scene(&self.device, None);
        }
        let WorldView { vp, output, load, clear, .. } = world;
        let smoothing = p.enhanced_graphics && p.edge_smoothing;
        let scene = if smoothing {
            self.edges
                .get_or_insert_with(|| edges::Edges::new(&self.device, self.world_format))
                // Every view is a part of one window-sized image.
                .prepare(&self.device, &self.queue, 0, output, &self.depth, vp)
                .clone()
        } else {
            if let Some(edges) = &mut self.edges {
                edges.release();
            }
            output.clone()
        };
        let mut pass = encoder.begin(
            Phase::Opaque,
            wgpu::RenderPassDescriptor {
                label: Some("main"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &scene,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations { load: if smoothing { clear } else { load }, store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.depth,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(0.0),
                        store: if smoothing { wgpu::StoreOp::Store } else { wgpu::StoreOp::Discard },
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            },
        );
        // Scale reversed depth by a power of two. A surface can
        // reach the near plane even indoors or during camera bob.
        // The upper half lets hands share this pass without a clear.
        // Smoothing samples world depth first and clears it for hands.
        let world_max = if p.hand.is_some() { 0.5 } else { 1. };
        let range = |pass: &mut Pass<'_>, lo, hi| {
            pass.set_viewport(vp.x as f32, vp.y as f32, vp.width as f32, vp.height as f32, lo, hi);
        };
        range(&mut pass, 0.0, world_max);
        pass.set_scissor_rect(vp.x, vp.y, vp.width, vp.height);
        self.draw_solid(&mut pass, stats);
        self.draw_over(&mut pass, stats, &self.views.world.group, &world);
        let hands = if smoothing {
            drop(pass);
            let depth = p.hand.as_ref().map(|_| &self.depth);
            self.edges.as_ref().unwrap().finish(encoder, 0, output, depth, vp, load)
        } else {
            p.hand.as_ref().map(|_| pass)
        };
        if let Some(mut pass) = hands {
            range(&mut pass, world_max, 1.);
            self.draw_held(&mut pass);
        }
    }
}
