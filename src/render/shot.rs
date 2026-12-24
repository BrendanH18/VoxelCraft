//! v1.14 Track 9: a player's screenshot (`Screenshot.takeScreenshot`). The
//! frame is copied into a buffer with the frame's own commands; waiting for
//! the GPU, reading the pixels and writing the PNG are the caller's, on a
//! thread of its own, so the game never waits. Unlike a scripted capture
//! ([`super::capture`]), a failed one is only reported.

use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};
use std::time::{Duration, Instant};

use super::{Renderer, presentation};

/// How long a copy may take before the screenshot is given up.
const PATIENCE: Duration = Duration::from_secs(20);

/// A frame on its way from the GPU.
pub struct Shot {
    device: wgpu::Device,
    buffer: wgpu::Buffer,
    width: u32,
    height: u32,
    row: u32,
    bgra: bool,
    /// A dumped texture keeps its transparency; the window has none.
    alpha: bool,
    /// 0 while the GPU works, 1 once the buffer can be read, 2 if it can't.
    state: Arc<AtomicU8>,
}

impl Shot {
    /// Waits for the copy: width, height and opaque RGBA rows.
    pub fn pixels(self) -> Result<(u32, u32, Vec<u8>), String> {
        let started = Instant::now();
        while self.state.load(Ordering::Acquire) == 0 {
            // The next frame's submission completes the copy too; a window
            // that draws none needs this.
            let _ = self.device.poll(wgpu::PollType::Poll);
            if started.elapsed() > PATIENCE {
                return Err("the graphics card didn't return the frame".into());
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        if self.state.load(Ordering::Acquire) != 1 {
            return Err("the frame couldn't be read back".into());
        }
        let mapped = self.buffer.slice(..).get_mapped_range().map_err(|e| e.to_string())?;
        let pixels = unpad(&mapped, self.width, self.row, self.bgra, self.alpha);
        drop(mapped);
        self.buffer.unmap();
        Ok((self.width, self.height, pixels))
    }
}

/// Rows of `width` pixels without the padding a copy needs, as RGBA, opaque
/// unless `alpha`.
fn unpad(padded: &[u8], width: u32, row: u32, bgra: bool, alpha: bool) -> Vec<u8> {
    let line = width as usize * 4;
    let mut pixels = Vec::with_capacity(padded.len() / row as usize * line);
    for padded in padded.chunks_exact(row as usize) {
        for px in padded[..line].as_chunks::<4>().0 {
            let a = if alpha { px[3] } else { 255 };
            pixels.extend_from_slice(&if bgra { [px[2], px[1], px[0], a] } else { [px[0], px[1], px[2], a] });
        }
    }
    pixels
}

/// The renderer's part: asked for, then ready to be taken.
#[derive(Default)]
pub(super) enum Request {
    #[default]
    None,
    Asked,
    Taken(Result<Shot, String>),
}

impl Renderer {
    /// Copies the next frame, the whole window with every view and menu,
    /// for [`Renderer::take_shot`].
    pub fn request_shot(&mut self) {
        self.shot = Request::Asked;
    }

    pub(super) fn shot_asked(&self) -> bool {
        matches!(self.shot, Request::Asked)
    }

    /// The copied frame, once drawn.
    pub fn take_shot(&mut self) -> Option<Result<Shot, String>> {
        match std::mem::take(&mut self.shot) {
            Request::Taken(shot) => Some(shot),
            waiting => {
                self.shot = waiting;
                None
            }
        }
    }

    pub(super) fn copy_shot(&mut self, texture: &wgpu::Texture) {
        self.shot = Request::Taken(self.start_shot(texture, false));
    }

    /// F3+S: copies the textures this game changes while it runs or puts
    /// together itself, each with the file name it is saved under. A
    /// texture's layers follow one another down the picture.
    pub fn dump_textures(&mut self) -> Vec<(&'static str, Result<Shot, String>)> {
        let [skins, mobs] = self.entities.sheets();
        let textures = [("ui_images", self.ui_images.clone()), ("player_skins", skins), ("mob_atlas", mobs)];
        textures.map(|(name, texture)| (name, self.start_shot(&texture, true))).into()
    }

    fn start_shot(&mut self, texture: &wgpu::Texture, alpha: bool) -> Result<Shot, String> {
        let (width, layers) = (texture.width(), texture.depth_or_array_layers());
        let rows = texture.height();
        let height = rows.checked_mul(layers).ok_or("the texture is too large to read")?;
        let (row, size) = presentation::read_layout(width, height, self.device.limits().max_buffer_size)?;
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("screenshot"),
            size,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = self.device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(
            texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: Some(rows) },
            },
            wgpu::Extent3d { width, height: rows, depth_or_array_layers: layers },
        );
        self.last_submission = self.queue.submit([encoder.finish()]);
        let state = Arc::new(AtomicU8::new(0));
        let done = state.clone();
        buffer.slice(..).map_async(wgpu::MapMode::Read, move |r| {
            done.store(if r.is_ok() { 1 } else { 2 }, Ordering::Release);
        });
        Ok(Shot {
            device: self.device.clone(),
            buffer,
            width,
            height,
            row,
            bgra: presentation::bgra(texture.format()),
            alpha,
            state,
        })
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn rows_lose_their_padding_and_become_opaque_rgba() {
        // Two rows of one pixel each, padded to 8 bytes, in BGRA.
        let padded = [1, 2, 3, 0, 9, 9, 9, 9, 4, 5, 6, 7, 9, 9, 9, 9];
        assert_eq!(super::unpad(&padded, 1, 8, true, false), [3, 2, 1, 255, 6, 5, 4, 255]);
        assert_eq!(super::unpad(&padded, 1, 8, false, false), [1, 2, 3, 255, 4, 5, 6, 255]);
        // A dumped texture keeps what is see-through.
        assert_eq!(super::unpad(&padded, 1, 8, false, true), [1, 2, 3, 0, 4, 5, 6, 7]);
    }
}
