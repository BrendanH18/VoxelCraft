//! v1.7 Track 4 (DEF-05): animated pack textures, as Java 26.3 reads and
//! plays a texture's `.png.mcmeta` `animation` section.
//!
//! - **Reading** (`AnimationMetadataSection`, `AnimationFrame`,
//!   `SpriteResourceLoader`, `SpriteContents.createAnimatedTexture`):
//!   `frames` (a list of frame indices or `{"index", "time"}` objects),
//!   `width` and `height` (positive), `frametime` (positive, default 1) and
//!   `interpolate` (default false). The frame size is `calculateFrameSize`:
//!   both given, or the given one with the image's other side, or a square
//!   of the image's shorter side; an image whose sides aren't multiples of
//!   it isn't loaded. Frames are numbered across then down. Without
//!   `frames` every frame plays for `frametime`; with it, entries whose
//!   time isn't positive or whose index is past the last frame are dropped.
//!   One frame or none leaves the texture still, showing the top-left
//!   frame.
//! - **Playing** (`SpriteContents.AnimationState`, `TextureAtlas.tick`):
//!   each tick the sub-frame counter rises and, on reaching the frame's
//!   time, the next frame starts; a texture is drawn again when its frame
//!   index changed, or every tick when it interpolates, as the mix
//!   `mix(current, next, progress)` (`animate_sprite_interpolate.fsh`) with
//!   the progress `subFrame / time` cut to thousandths
//!   (`frameProgressAsInt`). Java advances the atlases once per client
//!   frame that ran at least one tick (`Minecraft.runTick`), paused or
//!   not, unless the level's tick rate is frozen.

use serde_json::Value;

/// One `animation` section, read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Meta {
    /// `frames`: index and time (`None`: `frametime`).
    pub frames: Option<Vec<(u32, Option<u32>)>>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub frametime: u32,
    pub interpolate: bool,
}

/// A positive integer (`ExtraCodecs.POSITIVE_INT`).
fn positive(v: &Value, field: &str) -> Result<Option<u32>, String> {
    match v.get(field) {
        None => Ok(None),
        Some(n) => match n.as_u64().filter(|&n| n > 0 && n <= i32::MAX as u64) {
            Some(n) => Ok(Some(n as u32)),
            None => Err(format!("Value must be positive: {n}")),
        },
    }
}

/// The texture's `.mcmeta` animation: `Ok(None)` without an `animation`
/// section, `Err` when the file or the section doesn't parse (Java then
/// doesn't load the texture).
pub fn parse(mcmeta: &[u8]) -> Result<Option<Meta>, String> {
    let root: Value = serde_json::from_slice(mcmeta).map_err(|e| e.to_string())?;
    let Some(anim) = root.get("animation") else { return Ok(None) };
    if !anim.is_object() {
        return Err("animation: not an object".into());
    }
    let frames = match anim.get("frames") {
        None => None,
        Some(Value::Array(list)) => {
            let mut frames = Vec::with_capacity(list.len());
            for f in list {
                let frame = match f {
                    Value::Number(n) => {
                        (n.as_u64().filter(|&n| n <= i32::MAX as u64).ok_or("Value must be non-negative")? as u32, None)
                    }
                    Value::Object(_) => {
                        let index = f
                            .get("index")
                            .and_then(Value::as_u64)
                            .filter(|&n| n <= i32::MAX as u64)
                            .ok_or("frame: no non-negative index")?;
                        (index as u32, positive(f, "time")?)
                    }
                    _ => return Err(format!("frame: {f}")),
                };
                frames.push(frame);
            }
            Some(frames)
        }
        Some(other) => return Err(format!("frames: {other}")),
    };
    let interpolate = match anim.get("interpolate") {
        None => false,
        Some(Value::Bool(b)) => *b,
        Some(other) => return Err(format!("interpolate: {other}")),
    };
    Ok(Some(Meta {
        frames,
        width: positive(anim, "width")?,
        height: positive(anim, "height")?,
        frametime: positive(anim, "frametime")?.unwrap_or(1),
        interpolate,
    }))
}

impl Meta {
    /// `calculateFrameSize`.
    pub fn frame_size(&self, w: u32, h: u32) -> (u32, u32) {
        match (self.width, self.height) {
            (Some(fw), Some(fh)) => (fw, fh),
            (Some(fw), None) => (fw, h),
            (None, Some(fh)) => (w, fh),
            (None, None) => (w.min(h), w.min(h)),
        }
    }
}

/// A texture's frames as Java plays them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Layout {
    /// The frame size.
    pub w: u32,
    pub h: u32,
    /// Frames per row of the image.
    pub per_row: u32,
    /// The sequence: frame index and ticks. Two or more entries, or the
    /// texture is still.
    pub frames: Vec<(u32, u32)>,
    pub interpolate: bool,
}

impl Layout {
    /// The layout of a `w` × `h` image with `meta`: `Err` when the image
    /// isn't a whole number of frames (`SpriteResourceLoader`). The frames
    /// are empty when the texture is still.
    pub fn new(meta: &Meta, w: u32, h: u32) -> Result<Layout, String> {
        let (fw, fh) = meta.frame_size(w, h);
        if fw == 0 || fh == 0 || !w.is_multiple_of(fw) || !h.is_multiple_of(fh) {
            return Err(format!("size {w},{h} is not multiple of frame size {fw},{fh}"));
        }
        let (per_row, per_column) = (w / fw, h / fh);
        let total = per_row * per_column;
        let frames: Vec<(u32, u32)> = match &meta.frames {
            None => (0..total).map(|i| (i, meta.frametime)).collect(),
            Some(list) => list
                .iter()
                .map(|&(index, time)| (index, time.unwrap_or(meta.frametime)))
                .filter(|&(index, time)| time > 0 && index < total)
                .collect(),
        };
        let frames = if frames.len() <= 1 { Vec::new() } else { frames };
        Ok(Layout { w: fw, h: fh, per_row, frames, interpolate: meta.interpolate })
    }

    /// Whether the texture plays (`SpriteContents.isAnimated`).
    pub fn animated(&self) -> bool {
        self.frames.len() > 1
    }

    /// Where frame `index` starts in the image, in texels.
    pub fn origin(&self, index: u32) -> (u32, u32) {
        ((index % self.per_row) * self.w, (index / self.per_row) * self.h)
    }

    /// The distinct frame indices, in first-use order
    /// (`AnimatedTexture.uniqueFrames`).
    pub fn unique(&self) -> Vec<u32> {
        self.indexed().0
    }

    // Preserve first-use order even for sparse frame IDs. A long strip
    // should not search the preceding frames once per timeline entry.
    fn indexed(&self) -> (Vec<u32>, Vec<(usize, u32)>) {
        let mut seen = std::collections::HashMap::new();
        let mut out = Vec::new();
        let mut sequence = Vec::with_capacity(self.frames.len());
        for &(i, duration) in &self.frames {
            let slot = *seen.entry(i).or_insert_with(|| {
                out.push(i);
                out.len() - 1
            });
            sequence.push((slot, duration));
        }
        (out, sequence)
    }
}

/// What a tick asks to be drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Draw {
    /// The frame at this position of [`Layout::unique`].
    Frame(usize),
    /// `mix(a, b, thousandths / 1000)`, positions in [`Layout::unique`].
    Blend { a: usize, b: usize, thousandths: u32 },
}

/// One playing texture (`SpriteContents.AnimationState`). The sequence is
/// `(position in the unique frames, ticks)`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ticker {
    pub sequence: Vec<(usize, u32)>,
    pub interpolate: bool,
    frame: usize,
    sub: u32,
    dirty: bool,
}

impl Ticker {
    pub fn new(layout: &Layout) -> Ticker {
        Self::with_frames(layout).1
    }

    pub(super) fn with_frames(layout: &Layout) -> (Vec<u32>, Ticker) {
        let (frames, sequence) = layout.indexed();
        (frames, Ticker { sequence, interpolate: layout.interpolate, frame: 0, sub: 0, dirty: true })
    }

    /// `AnimationState.tick`.
    pub fn tick(&mut self) {
        if self.sequence.is_empty() {
            return;
        }
        self.sub += 1;
        self.dirty = false;
        let (old, time) = self.sequence[self.frame];
        if self.sub >= time {
            self.frame = (self.frame + 1) % self.sequence.len();
            self.sub = 0;
            if self.sequence[self.frame].0 != old {
                self.dirty = true;
            }
        }
    }

    /// What to draw now (`needsToDraw` and `drawToAtlas`), if anything.
    pub fn draw(&self) -> Option<Draw> {
        let &(a, time) = self.sequence.get(self.frame)?;
        if self.interpolate {
            let b = self.sequence[(self.frame + 1) % self.sequence.len()].0;
            // A repeated frame still needs its first upload when the
            // previous entry had a different image.
            if a == b {
                return self.dirty.then_some(Draw::Frame(a));
            }
            let thousandths = ((self.sub as f32 / time as f32) * 1000.0) as u32;
            return Some(Draw::Blend { a, b, thousandths });
        }
        self.dirty.then_some(Draw::Frame(a))
    }
}

/// The interpolation shader's `mix` on 8-bit channels (written back to
/// an 8-bit texture, so rounded).
pub fn mix(a: &[u8], b: &[u8], thousandths: u32) -> Vec<u8> {
    let mut out = Vec::new();
    mix_into(a, b, thousandths, &mut out);
    out
}

/// Retain the interpolation buffer when a playing sprite changes every tick.
pub fn mix_into(a: &[u8], b: &[u8], thousandths: u32, out: &mut Vec<u8>) {
    let t = thousandths as f32 / 1000.0;
    out.clear();
    out.extend(a.iter().zip(b).map(|(&x, &y)| {
        let (x, y) = (f32::from(x) / 255.0, f32::from(y) / 255.0);
        ((x * (1.0 - t) + y * t) * 255.0).round().clamp(0.0, 255.0) as u8
    }));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn meta(json: &str) -> Meta {
        parse(json.as_bytes()).unwrap().unwrap()
    }

    #[test]
    fn entering_a_repeated_interpolated_frame_uploads_it_once() {
        let mut ticker =
            Ticker::new(&Layout { w: 16, h: 16, per_row: 1, frames: vec![(0, 1), (1, 2), (1, 1)], interpolate: true });
        ticker.tick();
        assert_eq!(ticker.draw(), Some(Draw::Frame(1)));
        ticker.tick();
        assert_eq!(ticker.draw(), None);
        ticker.tick();
        assert_eq!(ticker.draw(), Some(Draw::Blend { a: 1, b: 0, thousandths: 0 }));
    }

    #[test]
    fn mcmeta_reads_as_javas_codec() {
        assert_eq!(parse(br#"{"texture":{"blur":true}}"#), Ok(None));
        let m = meta(r#"{"animation":{}}"#);
        assert_eq!((m.frames.clone(), m.width, m.height, m.frametime, m.interpolate), (None, None, None, 1, false));
        let m = meta(r#"{"animation":{"frametime":3,"interpolate":true,"frames":[2,{"index":0,"time":7},1]}}"#);
        assert_eq!(m.frames, Some(vec![(2, None), (0, Some(7)), (1, None)]));
        assert_eq!((m.frametime, m.interpolate), (3, true));
        // Non-positive numbers, a bad frame and bad JSON don't load.
        assert!(parse(br#"{"animation":{"frametime":0}}"#).is_err());
        assert!(parse(br#"{"animation":{"width":-2}}"#).is_err());
        assert!(parse(br#"{"animation":{"frames":[-1]}}"#).is_err());
        assert!(parse(br#"{"animation":{"frames":[{"time":2}]}}"#).is_err());
        assert!(parse(br#"{"animation":{"frames":[{"index":1,"time":0}]}}"#).is_err());
        assert!(parse(br#"{"animation":{"interpolate":1}}"#).is_err());
        assert!(parse(b"{oops").is_err());
    }

    #[test]
    fn frame_sizes_follow_calculate_frame_size() {
        assert_eq!(meta(r#"{"animation":{}}"#).frame_size(16, 64), (16, 16));
        assert_eq!(meta(r#"{"animation":{}}"#).frame_size(64, 16), (16, 16));
        assert_eq!(meta(r#"{"animation":{"width":8}}"#).frame_size(16, 64), (8, 64));
        assert_eq!(meta(r#"{"animation":{"height":8}}"#).frame_size(16, 64), (16, 8));
        assert_eq!(meta(r#"{"animation":{"width":8,"height":32}}"#).frame_size(16, 64), (8, 32));
        // Frames across then down; a size that doesn't divide fails.
        let l = Layout::new(&meta(r#"{"animation":{"width":8,"height":8}}"#), 16, 16).unwrap();
        assert_eq!((l.per_row, l.frames.len(), l.origin(1), l.origin(2)), (2, 4, (8, 0), (0, 8)));
        assert!(Layout::new(&meta(r#"{"animation":{"height":12}}"#), 16, 32).is_err());
    }

    #[test]
    fn frame_lists_drop_bad_entries_and_one_frame_is_still() {
        let l = Layout::new(
            &meta(r#"{"animation":{"frametime":2,"frames":[0,{"index":9,"time":1},3,{"index":1,"time":5}]}}"#),
            16,
            64,
        )
        .unwrap();
        assert_eq!(l.frames, vec![(0, 2), (3, 2), (1, 5)]);
        assert_eq!(l.unique(), vec![0, 3, 1]);
        let still = Layout::new(&meta(r#"{"animation":{"frames":[2]}}"#), 16, 64).unwrap();
        assert!(!still.animated());
        assert!(!Layout::new(&meta(r#"{"animation":{}}"#), 16, 16).unwrap().animated());
    }

    #[test]
    fn ticks_follow_animation_state() {
        // Frames 0 (2 ticks), 1 (1 tick), 0 again (1 tick).
        let l = Layout::new(&meta(r#"{"animation":{"frames":[{"index":0,"time":2},1,0]}}"#), 16, 32).unwrap();
        let mut t = Ticker::new(&l);
        assert_eq!(t.sequence, vec![(0, 2), (1, 1), (0, 1)]);
        // Loading draws the first frame.
        assert_eq!(t.draw(), Some(Draw::Frame(0)));
        let mut seen = Vec::new();
        for _ in 0..8 {
            t.tick();
            seen.push(t.draw());
        }
        use Draw::Frame;
        // Tick 1: still frame 0; tick 2: frame 1; tick 3: frame 0; tick 4:
        // the sequence's first entry, the same index, so nothing; then again.
        assert_eq!(seen, vec![None, Some(Frame(1)), Some(Frame(0)), None, None, Some(Frame(1)), Some(Frame(0)), None]);
    }

    #[test]
    fn interpolation_draws_every_tick_with_progress_in_thousandths() {
        let l = Layout::new(&meta(r#"{"animation":{"frametime":3,"interpolate":true}}"#), 16, 32).unwrap();
        let mut t = Ticker::new(&l);
        assert_eq!(t.draw(), Some(Draw::Blend { a: 0, b: 1, thousandths: 0 }));
        t.tick();
        assert_eq!(t.draw(), Some(Draw::Blend { a: 0, b: 1, thousandths: 333 }));
        t.tick();
        assert_eq!(t.draw(), Some(Draw::Blend { a: 0, b: 1, thousandths: 666 }));
        t.tick();
        assert_eq!(t.draw(), Some(Draw::Blend { a: 1, b: 0, thousandths: 0 }));
        assert_eq!(mix(&[0, 255, 100, 255], &[255, 0, 100, 0], 333), vec![85, 170, 100, 170]);
        assert_eq!(mix(&[10], &[20], 0), vec![10]);
    }
}
