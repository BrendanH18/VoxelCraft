//! One encoder per view, plus an encoder for indirect presentation when
//! needed. Count what we submit, including split draws and empty passes.
//! Keep the counter and timestamp boundaries together so a new pass
//! cannot silently disappear from only one of them.

use super::{
    RenderStats,
    gpu_timer::{self, GpuTimer},
};
use std::fmt;
use std::ops::{Deref, DerefMut, Range};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

/// Count the bytes the renderer stages, including mesh and resource
/// updates before begin_frame and view-specific writes between submits.
/// Buffer initialization by the driver and GPU-only copies are separate.
pub(super) struct Uploads {
    queue: wgpu::Queue,
    buffer: AtomicU64,
    texture: AtomicU64,
}

impl Uploads {
    pub fn new(queue: wgpu::Queue) -> Self {
        Self { queue, buffer: AtomicU64::new(0), texture: AtomicU64::new(0) }
    }
    pub fn write_buffer(&self, buffer: &wgpu::Buffer, offset: u64, data: &[u8]) {
        self.buffer.fetch_add(data.len() as u64, Relaxed);
        self.queue.write_buffer(buffer, offset, data);
    }
    pub fn write_texture(
        &self,
        target: wgpu::TexelCopyTextureInfo<'_>,
        data: &[u8],
        layout: wgpu::TexelCopyBufferLayout,
        size: wgpu::Extent3d,
    ) {
        self.texture.fetch_add(data.len() as u64, Relaxed);
        self.queue.write_texture(target, data, layout, size);
    }
    pub fn take_bytes(&self) -> (u64, u64) {
        (self.buffer.swap(0, Relaxed), self.texture.swap(0, Relaxed))
    }
}

impl Deref for Uploads {
    type Target = wgpu::Queue;
    fn deref(&self) -> &Self::Target {
        &self.queue
    }
}

macro_rules! phases {
    ($($name:ident),+ $(,)?) => {
        #[derive(Clone,Copy,Debug,PartialEq,Eq)]
        #[repr(usize)]
        pub(super) enum Phase {$($name),+}
        const ALL:&[Phase]=&[$(Phase::$name),+];
    };
}

phases! {
    Sun,ActorShadows,Reflection,Portrait,Mask,Opaque,Cutout,Cross,
    Actors,Models,Particles,Sky,Selection,Translucent,Clouds,Weather,
    Border,DebugLines,Outline,Names,Edges,Hands,SpectatorView,Hud,Blur,Menu,Title,Present,
    Occlusion,Shafts,Bloom,Resolve,
    // Round 2's stages (post/), in their order.
    Contact,Tint,Reflections,CloudVolume,Mist,Haze,Temporal,Focus,Motion,
    Exposure,Lens
}

/// Vertices (or index references) multiplied by the number of instances.
/// This is submitted work, not a count of vertex shader invocations.
#[derive(Clone, Copy, bytemuck::Zeroable)]
pub(super) struct Work {
    pub visible: usize,
    pub mobs: [usize; 2],
    pub shadow_only: usize,
    pub models: usize,
    pub passes: u32,
    pub draws: usize,
    pub vertices: u64,
    pub pipelines: u32,
    pub pages: u32,
    counts: [u32; ALL.len()],
}

// A derived `Default` stops at arrays of 32, and there are more phases.
impl Default for Work {
    fn default() -> Self {
        bytemuck::Zeroable::zeroed()
    }
}

impl Work {
    fn record(&mut self, phase: Phase, vertices: u32, instances: u32) {
        self.draws += 1;
        self.vertices += u64::from(vertices) * u64::from(instances);
        self.counts[phase as usize] += 1;
    }

    pub fn count(&self, phase: Phase) -> usize {
        self.counts[phase as usize] as usize
    }
}

impl fmt::Display for Work {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "visible={} passes={} draws={} vertices={} pipeline_binds={} page_binds={}",
            self.visible, self.passes, self.draws, self.vertices, self.pipelines, self.pages
        )?;
        write!(
            f,
            " loaded_mobs={} mob_images={} shadow_only={} models={}",
            self.mobs[0], self.mobs[1], self.shadow_only, self.models
        )?;
        for &phase in ALL {
            let n = self.count(phase);
            if n != 0 {
                write!(f, " {phase:?}={n}")?;
            }
        }
        Ok(())
    }
}

pub(super) struct Recording {
    pub commands: wgpu::CommandEncoder,
    first: u32,
    clock: Option<(wgpu::QuerySet, usize)>,
    pub work: Work,
}

impl Recording {
    pub fn new(device: &wgpu::Device, timer: Option<&GpuTimer>, first: u32) -> Self {
        Self {
            commands: device.create_command_encoder(&Default::default()),
            clock: timer.and_then(GpuTimer::recording),
            first,
            work: Work::default(),
        }
    }

    pub fn begin(&mut self, phase: Phase, desc: wgpu::RenderPassDescriptor<'_>) -> Pass<'_> {
        let index = self.first + self.work.passes;
        self.work.passes += 1;
        let writes = self.clock.as_ref().filter(|_| index < gpu_timer::MAX_PASSES).map(|(query_set, slot)| {
            let (start, end) = gpu_timer::pass_queries(*slot, index);
            wgpu::RenderPassTimestampWrites {
                query_set,
                beginning_of_pass_write_index: Some(start),
                end_of_pass_write_index: Some(end),
            }
        });
        let inner = self.commands.begin_render_pass(&wgpu::RenderPassDescriptor { timestamp_writes: writes, ..desc });
        Pass { inner, work: &mut self.work, phase }
    }

    pub fn finish(mut self, stats: &mut RenderStats, view: Option<(usize, usize)>) -> wgpu::CommandBuffer {
        if let Some((slot, visible)) = view {
            self.work.visible = visible;
            if let Some(w) = stats.per_view.get_mut(slot) {
                *w = self.work;
            }
        }
        debug_assert_eq!(self.first, stats.passes);
        stats.passes += self.work.passes;
        stats.draw_calls += self.work.draws;
        stats.vertices += self.work.vertices;
        stats.ui_draws += self.work.count(Phase::Hud) + self.work.count(Phase::Menu);
        stats.presentation_draws += self.work.count(Phase::Present);
        stats.portrait_draws += self.work.count(Phase::Portrait);
        stats.actor_shadow_draws += self.work.count(Phase::ActorShadows);
        stats.terrain_shadow_draws += self.work.count(Phase::Sun);
        stats.reflection_draws += self.work.count(Phase::Reflection);
        self.commands.finish()
    }
}

pub(super) struct Pass<'a> {
    inner: wgpu::RenderPass<'a>,
    work: &'a mut Work,
    pub phase: Phase,
}

impl<'a> Deref for Pass<'a> {
    type Target = wgpu::RenderPass<'a>;
    fn deref(&self) -> &Self::Target {
        &self.inner
    }
}

impl DerefMut for Pass<'_> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.inner
    }
}

impl Pass<'_> {
    pub fn set_pipeline(&mut self, pipeline: &wgpu::RenderPipeline) {
        self.work.pipelines += 1;
        self.inner.set_pipeline(pipeline);
    }
    pub fn page(&mut self, group: &wgpu::BindGroup) {
        self.work.pages += 1;
        self.inner.set_bind_group(2, group, &[]);
    }
    pub fn draw(&mut self, vertices: Range<u32>, instances: Range<u32>) {
        self.work.record(self.phase, vertices.len() as u32, instances.len() as u32);
        self.inner.draw(vertices, instances);
    }
    /// The draws at `offset` of an indirect buffer, whose index counts are
    /// `indices`. Each still counts as a draw.
    pub fn multi_draw_indexed(
        &mut self,
        buffer: &wgpu::Buffer,
        offset: u64,
        indices: impl ExactSizeIterator<Item = u32>,
    ) {
        let count = indices.len() as u32;
        for n in indices {
            self.work.record(self.phase, n, 1);
        }
        self.inner.multi_draw_indexed_indirect(buffer, offset, count);
    }
    pub fn draw_indexed(&mut self, indices: Range<u32>, base: i32, instances: Range<u32>) {
        self.work.record(self.phase, indices.len() as u32, instances.len() as u32);
        self.inner.draw_indexed(indices, base, instances);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn count_instances_and_split_calls_at_the_draw_boundary() {
        let mut w = Work::default();
        w.record(Phase::Opaque, 98_304 * 6, 1);
        w.record(Phase::Opaque, 3 * 6, 1);
        w.record(Phase::Actors, 36, 21);
        w.record(Phase::Sky, 3, 1);
        assert_eq!((w.draws, w.vertices), (4, 98_307 * 6 + 36 * 21 + 3));
        assert_eq!(w.count(Phase::Opaque), 2);
        assert!(w.to_string().contains("Sky=1"));
        assert!(!w.to_string().contains("Hud="));
    }
}
