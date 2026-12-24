//! A scripted frame has one destination. A skipped frame keeps its request,
//! and a failed read or write stays failed until the event loop reports it.

use super::Renderer;
use std::path::{Path, PathBuf};

type Pixels = (u32, u32, Vec<u8>);

#[derive(Default)]
pub(super) enum Capture {
    #[default]
    Idle,
    Save(PathBuf),
    Read,
    Saved,
    Ready(Pixels),
    Failed(String),
}

impl Capture {
    pub(super) fn complete(&mut self, result: Result<Pixels, String>) {
        *self = match (&*self, result) {
            (Self::Save(path), Ok((w, h, pixels))) => match save_png(path, w, h, &pixels) {
                Ok(()) => {
                    log::info!("saved screenshot {}", path.display());
                    Self::Saved
                }
                Err(e) => Self::Failed(e),
            },
            (Self::Read, Ok(frame)) => Self::Ready(frame),
            (Self::Save(path), Err(e)) => Self::Failed(format!("Cannot capture {}: {e}", path.display())),
            (Self::Read, Err(e)) => Self::Failed(format!("Cannot read item review frame: {e}")),
            _ => unreachable!("only outstanding requests are completed"),
        };
    }
}

impl Renderer {
    pub fn capture_pending(&self) -> bool {
        matches!(self.capture, Capture::Save(_) | Capture::Read)
    }

    /// Only a completed PNG write can advance a screenshot or panorama.
    pub fn capture_saved(&self) -> bool {
        matches!(self.capture, Capture::Saved)
    }

    pub fn request_capture(&mut self, path: impl Into<PathBuf>) {
        self.capture = Capture::Save(path.into());
    }

    /// Read the next rendered frame as RGBA rows for the item review.
    pub fn request_readback(&mut self) {
        self.capture = Capture::Read;
    }

    pub fn take_readback(&mut self) -> Option<Pixels> {
        let Capture::Ready(frame) = &mut self.capture else { return None };
        let frame = std::mem::take(frame);
        self.capture = Capture::Idle;
        Some(frame)
    }

    pub fn fail_capture(&mut self, reason: String) {
        self.capture = Capture::Failed(reason);
    }
}

/// Finish the PNG and propagate buffered write errors before reporting success.
pub(crate) fn save_png(path: &Path, w: u32, h: u32, pixels: &[u8]) -> Result<(), String> {
    std::fs::File::create(path)
        .map_err(png::EncodingError::from)
        .and_then(|file| write_png(file, w, h, pixels))
        .map_err(|e| format!("Cannot save {}: {e}", path.display()))
}

pub(crate) fn write_png(file: std::fs::File, w: u32, h: u32, pixels: &[u8]) -> Result<(), png::EncodingError> {
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), w, h);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let mut writer = enc.write_header()?;
    writer.write_image_data(pixels)?;
    writer.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failed_read_or_write_cannot_complete_a_scripted_capture() {
        for mut request in [Capture::Read, Capture::Save("shot.png".into())] {
            request.complete(Err("map failed".into()));
            assert!(matches!(request, Capture::Failed(reason) if reason.contains("map failed")));
        }
        let mut save = Capture::Save(std::env::temp_dir());
        save.complete(Ok((1, 1, vec![255; 4])));
        assert!(matches!(save, Capture::Failed(_)));
        let mut read = Capture::Read;
        read.complete(Ok((1, 1, vec![255; 4])));
        assert!(matches!(read, Capture::Ready((1, 1, _))));
    }
}
