//! v1.5 Track 6 (DEF-04): custom player skins.
//!
//! A skin is Java's 64 × 64 RGBA image (`PlayerSkin.body`), drawn on the
//! player model with classic (4-pixel) or slim (3-pixel) arms
//! (`PlayerModelType`'s `WIDE` and `SLIM`, ids `wide` and `slim`). Images
//! are taken as Java 26.3's `SkinTextureDownloader.processLegacySkin` takes
//! them: 64 × 64, or the legacy 64 × 32 widened to 64 × 64 with the right
//! arm and leg copied, mirrored, to the left limbs' places; the base layer's
//! regions made opaque (`setNoAlpha`), and a legacy hat that is wholly
//! opaque made wholly clear (`doNotchTransparencyHack`). Anything else is
//! refused, as Java discards an "incorrectly sized" skin.
//!
//! Nothing here decodes files: the client reads PNGs (`app::skins`) and
//! hands the RGBA here, and a LAN peer sends the converted 64 × 64 RGBA
//! ([`PlayerSkin::encode`]), which the receiver checks again
//! ([`PlayerSkin::decode`]).

use std::sync::Arc;

/// The skin's width and height in pixels.
pub const SIZE: usize = 64;
/// The bytes of a 64 × 64 RGBA skin.
pub const BYTES: usize = SIZE * SIZE * 4;
/// The largest skin file the game reads (Java's skins are a few KB; this
/// bounds a mistaken or hostile file before decoding it).
pub const MAX_FILE_BYTES: u64 = 256 * 1024;

/// `PlayerModelType`: the arms the model is drawn with.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ArmModel {
    /// `WIDE` ("default" in older versions): 4-pixel arms.
    #[default]
    Classic,
    /// `SLIM`: 3-pixel arms (`PlayerModel.createMesh`).
    Slim,
}

impl ArmModel {
    /// Java's id (`PlayerModelType.getSerializedName`).
    pub fn id(self) -> &'static str {
        match self {
            Self::Classic => "wide",
            Self::Slim => "slim",
        }
    }

    /// The id read back; Java's older "default" is the wide model too.
    pub fn from_id(id: &str) -> Option<Self> {
        match id.trim_matches('"') {
            "wide" | "default" | "classic" => Some(Self::Classic),
            "slim" => Some(Self::Slim),
            _ => None,
        }
    }

    /// The name the Options screen shows.
    pub fn label(self) -> &'static str {
        match self {
            Self::Classic => "Classic",
            Self::Slim => "Slim",
        }
    }

    pub fn slim(self) -> bool {
        self == Self::Slim
    }
}

/// Why an image isn't a skin.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SkinError {
    /// Not 64 × 64 or 64 × 32 (`processLegacySkin`'s "incorrectly sized").
    Size(u32, u32),
    /// The pixel data doesn't match the size given.
    Data,
    /// The file couldn't be read or isn't a PNG (the reason).
    File(String),
    /// The file is larger than [`MAX_FILE_BYTES`].
    TooLarge(u64),
}

impl std::fmt::Display for SkinError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Size(w, h) => write!(f, "{w} x {h} pixels; a skin is 64 x 64 or 64 x 32"),
            Self::Data => write!(f, "the image data is incomplete"),
            Self::File(reason) => write!(f, "not a readable PNG ({reason})"),
            Self::TooLarge(n) => write!(f, "{} KB; a skin file is at most {} KB", n / 1024, MAX_FILE_BYTES / 1024),
        }
    }
}

/// A checked 64 × 64 RGBA skin, shared cheaply between the players and
/// views that draw it.
#[derive(Clone)]
pub struct SkinImage {
    pixels: Arc<[u8]>,
    hash: u64,
}

impl SkinImage {
    /// A skin from `width` × `height` RGBA pixels, row by row, converted as
    /// `processLegacySkin` converts it.
    pub fn from_rgba(width: u32, height: u32, rgba: &[u8]) -> Result<Self, SkinError> {
        if width != SIZE as u32 || (height != 64 && height != 32) {
            return Err(SkinError::Size(width, height));
        }
        if rgba.len() != width as usize * height as usize * 4 {
            return Err(SkinError::Data);
        }
        let legacy = height == 32;
        let mut image = Image(vec![0; BYTES]);
        image.0[..rgba.len()].copy_from_slice(rgba);
        if legacy {
            // `fillRect(0, 32, 64, 32, 0)`: the new lower half starts clear.
            image.0[BYTES / 2..].fill(0);
            // The right leg's and arm's faces to the left limbs' places,
            // each mirrored across its own width (`copyRect(..., true, false)`).
            for (x, y, dx, dy, w, h) in LEGACY_COPIES {
                image.copy_rect(x, y, dx, dy, w, h);
            }
        }
        image.set_no_alpha(0, 0, 32, 16);
        if legacy {
            image.notch_transparency_hack(32, 0, 64, 32);
        }
        image.set_no_alpha(0, 16, 64, 32);
        image.set_no_alpha(16, 48, 48, 64);
        Ok(Self::new(image.0))
    }

    fn new(pixels: Vec<u8>) -> Self {
        // FNV-1a: a stable key for sharing a texture slot and for LAN.
        let hash =
            pixels.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, &b| (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3));
        Self { pixels: pixels.into(), hash }
    }

    /// The 64 × 64 RGBA pixels.
    pub fn pixels(&self) -> &[u8] {
        &self.pixels
    }

    /// A digest of the pixels: equal skins share it.
    pub fn hash(&self) -> u64 {
        self.hash
    }

    /// The texel at (`x`, `y`).
    pub fn texel(&self, x: usize, y: usize) -> [u8; 4] {
        let i = (y.min(SIZE - 1) * SIZE + x.min(SIZE - 1)) * 4;
        [self.pixels[i], self.pixels[i + 1], self.pixels[i + 2], self.pixels[i + 3]]
    }
}

impl PartialEq for SkinImage {
    fn eq(&self, other: &Self) -> bool {
        self.hash == other.hash && self.pixels == other.pixels
    }
}

impl Eq for SkinImage {}

impl std::fmt::Debug for SkinImage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "SkinImage({:016x})", self.hash)
    }
}

/// `processLegacySkin`'s twelve `copyRect` calls: source corner, offset
/// to the destination, size; all mirrored across x.
const LEGACY_COPIES: [(usize, usize, isize, isize, usize, usize); 12] = [
    (4, 16, 16, 32, 4, 4),
    (8, 16, 16, 32, 4, 4),
    (0, 20, 24, 32, 4, 12),
    (4, 20, 16, 32, 4, 12),
    (8, 20, 8, 32, 4, 12),
    (12, 20, 16, 32, 4, 12),
    (44, 16, -8, 32, 4, 4),
    (48, 16, -8, 32, 4, 4),
    (40, 20, 0, 32, 4, 12),
    (44, 20, -8, 32, 4, 12),
    (48, 20, -16, 32, 4, 12),
    (52, 20, -8, 32, 4, 12),
];

/// A 64 × 64 RGBA image being converted (`NativeImage`'s operations).
struct Image(Vec<u8>);

impl Image {
    fn index(x: usize, y: usize) -> usize {
        (y * SIZE + x) * 4
    }

    /// `NativeImage.copyRect(srcX, srcY, offsetX, offsetY, w, h, true, false)`.
    fn copy_rect(&mut self, x: usize, y: usize, dx: isize, dy: isize, w: usize, h: usize) {
        for row in 0..h {
            for col in 0..w {
                let from = Self::index(x + col, y + row);
                let to_x = (x as isize + dx) as usize + (w - 1 - col);
                let to_y = (y as isize + dy) as usize + row;
                let to = Self::index(to_x, to_y);
                let texel: [u8; 4] = self.0[from..from + 4].try_into().unwrap();
                self.0[to..to + 4].copy_from_slice(&texel);
            }
        }
    }

    /// `setNoAlpha`: the rectangle made opaque.
    fn set_no_alpha(&mut self, x0: usize, y0: usize, x1: usize, y1: usize) {
        for y in y0..y1 {
            for x in x0..x1 {
                self.0[Self::index(x, y) + 3] = 255;
            }
        }
    }

    /// `doNotchTransparencyHack`: a rectangle with no texel under half
    /// alpha is made wholly clear (old skins filled the hat with colour).
    fn notch_transparency_hack(&mut self, x0: usize, y0: usize, x1: usize, y1: usize) {
        let opaque = (y0..y1).all(|y| (x0..x1).all(|x| self.0[Self::index(x, y) + 3] >= 128));
        if opaque {
            for y in y0..y1 {
                for x in x0..x1 {
                    self.0[Self::index(x, y) + 3] = 0;
                }
            }
        }
    }
}

/// A player's skin: their image (`None`: the game's own default skin) and
/// arm model.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PlayerSkin {
    pub image: Option<SkinImage>,
    pub model: ArmModel,
}

impl PlayerSkin {
    /// A stable key for the skin's look: its image's digest (0 for the
    /// default) and model.
    pub fn key(&self) -> (u64, ArmModel) {
        (self.image.as_ref().map_or(0, SkinImage::hash), self.model)
    }

    /// The bytes a LAN peer sends: the model (0 classic, 1 slim), a flag
    /// for an image, then its 64 × 64 RGBA. At most `2 + BYTES` bytes.
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(2 + self.image.as_ref().map_or(0, |_| BYTES));
        out.push(u8::from(self.model.slim()));
        match &self.image {
            Some(image) => {
                out.push(1);
                out.extend_from_slice(image.pixels());
            }
            None => out.push(0),
        }
        out
    }

    /// [`Self::encode`]'s bytes read back. The image is converted again
    /// (its base layer made opaque), so a peer can't send an invisible or
    /// see-through body. Anything else is refused.
    pub fn decode(bytes: &[u8]) -> Result<Self, SkinError> {
        let (&[model, flag], rest) = bytes.split_first_chunk::<2>().ok_or(SkinError::Data)?;
        let model = match model {
            0 => ArmModel::Classic,
            1 => ArmModel::Slim,
            _ => return Err(SkinError::Data),
        };
        let image = match (flag, rest.len()) {
            (0, 0) => None,
            (1, BYTES) => Some(SkinImage::from_rgba(64, 64, rest)?),
            _ => return Err(SkinError::Data),
        };
        Ok(Self { image, model })
    }
}

/// The folder in the data folder (beside `saves/`, as Java keeps
/// `resourcepacks/` beside `saves/`) that skins are chosen from. Not under
/// `saves/`, where a world called "skins" could take the name and its
/// 64 × 64 `icon.png` would be offered as a skin.
pub const FOLDER: &str = "skins";
/// The most files the Choose Skin list shows.
pub const MAX_LISTED: usize = 256;

/// Whether `name` is a skin file the game offers: a plain file name (no
/// folder, not hidden) ending in `.png`, at most 64 bytes.
pub fn valid_file_name(name: &str) -> bool {
    name.len() <= 64
        && !name.starts_with('.')
        && !name.contains(['/', '\\', ':', '\0'])
        && name.len() > 4
        && name.get(name.len() - 4..).is_some_and(|ext| ext.eq_ignore_ascii_case(".png"))
}

/// The skin files in `dir`, sorted by name (case-insensitively): plain
/// files with [`valid_file_name`] names, at most [`MAX_LISTED`]. A missing
/// folder lists nothing.
pub fn list(dir: &std::path::Path) -> Vec<String> {
    try_list(dir).unwrap_or_default()
}

/// [`list`], or why the folder can't be read (v1.6 Track 6: Choose Skin
/// shows it).
pub fn try_list(dir: &std::path::Path) -> std::io::Result<Vec<String>> {
    let entries = std::fs::read_dir(dir)?;
    let mut names: Vec<String> = entries
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| valid_file_name(n))
        .collect();
    names.sort_by_key(|n| n.to_lowercase());
    names.truncate(MAX_LISTED);
    Ok(names)
}

/// Reads the skin file at `path`: a regular file (not a link) of at most
/// [`MAX_FILE_BYTES`], decoded and converted ([`decode_png`]).
#[cfg(feature = "client")]
pub fn read(path: &std::path::Path) -> Result<SkinImage, SkinError> {
    let meta = std::fs::symlink_metadata(path).map_err(|e| SkinError::File(e.to_string()))?;
    if !meta.is_file() {
        return Err(SkinError::File("not a file".into()));
    }
    if meta.len() > MAX_FILE_BYTES {
        return Err(SkinError::TooLarge(meta.len()));
    }
    let bytes = std::fs::read(path).map_err(|e| SkinError::File(e.to_string()))?;
    decode_png(&bytes)
}

/// A PNG's pixels as a skin: any colour type and bit depth, expanded to
/// RGBA, then [`SkinImage::from_rgba`] (Java's `NativeImage.read`, then
/// `processLegacySkin`).
#[cfg(feature = "client")]
pub fn decode_png(bytes: &[u8]) -> Result<SkinImage, SkinError> {
    let bad = |e: &dyn std::fmt::Display| SkinError::File(e.to_string());
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().map_err(|e| bad(&e))?;
    let (w, h) = (reader.info().width, reader.info().height);
    // The size is checked before the pixels are decoded.
    if w != SIZE as u32 || (h != 64 && h != 32) {
        return Err(SkinError::Size(w, h));
    }
    let mut buf = vec![0; reader.output_buffer_size().ok_or_else(|| bad(&"image too large"))?];
    let info = reader.next_frame(&mut buf).map_err(|e| bad(&e))?;
    let pixels = &buf[..info.buffer_size()];
    let rgba: Vec<u8> = match info.color_type {
        png::ColorType::Rgba => pixels.to_vec(),
        png::ColorType::Rgb => pixels.as_chunks::<3>().0.iter().flat_map(|p| [p[0], p[1], p[2], 255]).collect(),
        png::ColorType::GrayscaleAlpha => {
            pixels.as_chunks::<2>().0.iter().flat_map(|p| [p[0], p[0], p[0], p[1]]).collect()
        }
        png::ColorType::Grayscale => pixels.iter().flat_map(|&g| [g, g, g, 255]).collect(),
        png::ColorType::Indexed => return Err(bad(&"unexpanded palette")),
    };
    SkinImage::from_rgba(w, h, &rgba)
}

/// A PNG of `width` × `height` RGBA pixels (for tests and captures that
/// make their own skins).
#[cfg(feature = "client")]
pub fn encode_png(width: u32, height: u32, rgba: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, width, height);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        let mut writer = enc.write_header().expect("PNG header");
        writer.write_image_data(rgba).expect("PNG data");
        writer.finish().expect("PNG end");
    }
    out
}

/// v1.5 Track 6 (DEF-04): an original test skin, made in code for tests and
/// captures (no third-party art): a plain head with two-tone eyes, a
/// striped shirt, plain trousers and boots, bright sleeves and a hat band
/// in the second layer, so classic and slim arms and the layers are easy
/// to tell apart. `legacy` gives the 64 × 32 form (no second layer below).
pub fn test_pattern(legacy: bool) -> Vec<u8> {
    let height = if legacy { 32 } else { 64 };
    let mut out = vec![0u8; 64 * height * 4];
    let mut fill = |x0: usize, y0: usize, x1: usize, y1: usize, colour: &dyn Fn(usize, usize) -> [u8; 4]| {
        for y in y0..y1.min(height) {
            for x in x0..x1 {
                let i = (y * 64 + x) * 4;
                out[i..i + 4].copy_from_slice(&colour(x, y));
            }
        }
    };
    // Head (0, 0): tan, with eyes on the front (8..16, 8..16).
    fill(0, 0, 32, 16, &|x, y| match (x, y) {
        (10 | 13, 12) => [30, 90, 200, 255],
        (9 | 14, 12) => [250, 250, 250, 255],
        (11 | 12, 14) => [150, 70, 60, 255],
        (_, 8 | 9) if (8..16).contains(&x) => [60, 30, 20, 255],
        _ if y < 8 => [60, 30, 20, 255],
        _ => [214, 160, 120, 255],
    });
    // Hat band (32, 0): a red ring round the head's second layer.
    fill(32, 0, 64, 16, &|_, y| if y == 13 { [200, 30, 40, 255] } else { [0, 0, 0, 0] });
    // Legs (0, 16): blue trousers, dark boots.
    fill(0, 16, 16, 32, &|_, y| if y >= 29 { [40, 32, 30, 255] } else { [40, 70, 150, 255] });
    // Body (16, 16): a green and white striped shirt.
    fill(16, 16, 40, 32, &|_, y| if y % 3 == 0 { [235, 235, 225, 255] } else { [40, 150, 80, 255] });
    // Right arm (40, 16): skin at the hand, shirt above.
    fill(40, 16, 56, 32, &|_, y| if y >= 28 { [214, 160, 120, 255] } else { [40, 150, 80, 255] });
    if !legacy {
        // Left leg and arm (16, 48), (32, 48): as the right ones, so each
        // arm's own colours show (the left hand a little darker).
        fill(16, 48, 32, 64, &|_, y| if y >= 61 { [40, 32, 30, 255] } else { [40, 70, 150, 255] });
        fill(32, 48, 48, 64, &|_, y| if y >= 60 { [190, 140, 100, 255] } else { [40, 150, 80, 255] });
        // Sleeves (40, 32), (48, 48): orange cuffs near the shoulder.
        fill(40, 32, 56, 48, &|_, y| if (36..39).contains(&y) { [240, 140, 30, 255] } else { [0, 0, 0, 0] });
        fill(48, 48, 64, 64, &|_, y| if (52..55).contains(&y) { [240, 140, 30, 255] } else { [0, 0, 0, 0] });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A test image: each texel's colour says where it came from (x, y)
    /// and its alpha is `alpha(x, y)`.
    fn image(height: usize, alpha: impl Fn(usize, usize) -> u8) -> Vec<u8> {
        let mut out = Vec::with_capacity(64 * height * 4);
        for y in 0..height {
            for x in 0..64 {
                out.extend_from_slice(&[x as u8, y as u8, 7, alpha(x, y)]);
            }
        }
        out
    }

    #[test]
    fn only_javas_two_sizes_are_skins() {
        for (w, h) in [(64, 64), (64, 32)] {
            assert!(SkinImage::from_rgba(w, h, &vec![0; (w * h * 4) as usize]).is_ok());
        }
        for (w, h) in [(32, 32), (128, 128), (64, 48), (63, 64), (0, 0), (64, 16)] {
            let err = SkinImage::from_rgba(w, h, &vec![0; (w * h * 4) as usize]).unwrap_err();
            assert_eq!(err, SkinError::Size(w, h));
            assert!(err.to_string().contains("64 x 64 or 64 x 32"), "{err}");
        }
        assert_eq!(SkinImage::from_rgba(64, 64, &[0; 100]).unwrap_err(), SkinError::Data);
    }

    /// `processLegacySkin` on a 64 × 32 skin: the lower half is new, its
    /// left leg and arm are the right ones' faces mirrored, the rest of
    /// the lower half stays clear.
    #[test]
    fn a_legacy_skin_gets_mirrored_left_limbs() {
        let skin = SkinImage::from_rgba(64, 32, &image(32, |_, _| 255)).unwrap();
        // The top half is kept (the hat aside, see below).
        assert_eq!(skin.texel(20, 20), [20, 20, 7, 255]);
        // The left leg's front (20..24, 52..64) is the right leg's front
        // (4..8, 20..32) mirrored: its first column is the source's last.
        assert_eq!(skin.texel(20, 52), [7, 20, 7, 255]);
        assert_eq!(skin.texel(23, 63), [4, 31, 7, 255]);
        // Its sides swap: 24..28 from 0..4, 16..20 from 8..12.
        assert_eq!(skin.texel(24, 52), [3, 20, 7, 255]);
        assert_eq!(skin.texel(16, 52), [11, 20, 7, 255]);
        // Its top (20..24, 48..52) from the right leg's top (4..8, 16..20).
        assert_eq!(skin.texel(20, 48), [7, 16, 7, 255]);
        // The left arm's front (36..40, 52..64) from the right arm's (44..48, 20..32).
        assert_eq!(skin.texel(36, 52), [47, 20, 7, 255]);
        assert_eq!(skin.texel(39, 52), [44, 20, 7, 255]);
        // The arm's back (44..48) from the right arm's (52..56).
        assert_eq!(skin.texel(44, 60), [55, 28, 7, 255]);
        // Its sides: 40..44 from 40..44 and 32..36 from 48..52.
        assert_eq!(skin.texel(40, 52), [43, 20, 7, 255]);
        assert_eq!(skin.texel(32, 52), [51, 20, 7, 255]);
        // Outside the copies the new lower half is clear: the second
        // layer's left sleeve and pants have nothing in them.
        assert_eq!(skin.texel(52, 56)[3], 0);
        assert_eq!(skin.texel(4, 56)[3], 0);
        assert_eq!(skin.texel(4, 36)[3], 0);
    }

    /// `doNotchTransparencyHack`: an old skin's hat filled with colour is
    /// cleared; one with any see-through texel is kept. A 64 × 64 skin's
    /// hat is never touched.
    #[test]
    fn a_legacy_hat_that_is_all_opaque_is_cleared() {
        let filled = SkinImage::from_rgba(64, 32, &image(32, |_, _| 255)).unwrap();
        assert!((32..64).all(|x| (0..16).all(|y| filled.texel(x, y)[3] == 0)), "the hat area is cleared");
        // The rows below it are the body's and arm's, made opaque again.
        assert_eq!(filled.texel(44, 20)[3], 255);
        let holed = SkinImage::from_rgba(64, 32, &image(32, |x, y| if (x, y) == (40, 10) { 0 } else { 255 })).unwrap();
        assert_eq!(holed.texel(41, 10)[3], 255);
        assert_eq!(holed.texel(40, 10)[3], 0);
        let modern = SkinImage::from_rgba(64, 64, &image(64, |_, _| 255)).unwrap();
        assert_eq!(modern.texel(40, 8)[3], 255);
    }

    /// `setNoAlpha`: the head, body, arms and legs of the base layer are
    /// made opaque whatever the file says; the second layer keeps its alpha.
    #[test]
    fn the_base_layer_is_made_opaque() {
        let skin = SkinImage::from_rgba(64, 64, &image(64, |_, _| 0)).unwrap();
        for (x, y) in [(0, 0), (31, 15), (0, 16), (63, 31), (16, 48), (47, 63)] {
            assert_eq!(skin.texel(x, y)[3], 255, "({x}, {y})");
        }
        // The hat, jacket, sleeves and pants: left alone.
        for (x, y) in [(40, 8), (20, 36), (44, 36), (4, 36), (4, 52), (52, 52)] {
            assert_eq!(skin.texel(x, y)[3], 0, "({x}, {y})");
        }
        // The colour is kept where only the alpha changes.
        assert_eq!(&skin.texel(31, 15)[..3], &[31, 15, 7]);
    }

    /// The client reads skins from PNG files: 64 × 64 and legacy 64 × 32
    /// of any colour type; other sizes, other data and oversized files are
    /// refused with their reason.
    #[cfg(feature = "client")]
    #[test]
    fn skin_files_are_read_from_pngs_and_checked() {
        let modern = encode_png(64, 64, &test_pattern(false));
        let skin = decode_png(&modern).unwrap();
        assert_eq!(skin.pixels(), SkinImage::from_rgba(64, 64, &test_pattern(false)).unwrap().pixels());
        let legacy = decode_png(&encode_png(64, 32, &test_pattern(true))).unwrap();
        // The legacy right arm's front, mirrored onto the left arm's.
        assert_eq!(legacy.texel(39, 53), legacy.texel(44, 21));
        assert_eq!(decode_png(&encode_png(32, 32, &[0; 32 * 32 * 4])).unwrap_err(), SkinError::Size(32, 32));
        assert_eq!(decode_png(&encode_png(128, 128, &[0; 128 * 128 * 4])).unwrap_err(), SkinError::Size(128, 128));
        assert!(matches!(decode_png(b"not a png").unwrap_err(), SkinError::File(_)));
        // Grey and RGB PNGs expand to opaque RGBA.
        let mut grey = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut grey, 64, 64);
            enc.set_color(png::ColorType::Grayscale);
            let mut w = enc.write_header().unwrap();
            w.write_image_data(&[90; 64 * 64]).unwrap();
            w.finish().unwrap();
        }
        assert_eq!(decode_png(&grey).unwrap().texel(50, 10), [90, 90, 90, 255]);
        // Files: read, listed by name, links and big files refused.
        let dir = std::env::temp_dir().join(format!("voxelcraft-skins-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        assert!(list(&dir).is_empty(), "no folder lists nothing");
        std::fs::create_dir_all(dir.join("folder.png")).unwrap();
        std::fs::write(dir.join("b.png"), &modern).unwrap();
        std::fs::write(dir.join("A.PNG"), &modern).unwrap();
        std::fs::write(dir.join("notes.txt"), "x").unwrap();
        std::fs::write(dir.join(".hidden.png"), &modern).unwrap();
        std::fs::write(dir.join("big.png"), vec![0; MAX_FILE_BYTES as usize + 1]).unwrap();
        assert_eq!(list(&dir), ["A.PNG", "b.png", "big.png"]);
        assert_eq!(read(&dir.join("b.png")).unwrap(), skin);
        assert!(matches!(read(&dir.join("big.png")).unwrap_err(), SkinError::TooLarge(_)));
        assert!(matches!(read(&dir.join("missing.png")).unwrap_err(), SkinError::File(_)));
        assert!(matches!(read(&dir.join("folder.png")).unwrap_err(), SkinError::File(_)));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Not a check: writes the generated test skin as `test-skin.png`
    /// (64 × 64) and `test-skin-legacy.png` (64 × 32) into the folder
    /// `VC_TEST_SKIN_DIR` names, for captures (`--skin`). Run on Boat with
    /// `VC_TEST_SKIN_DIR=/home/user/skins cargo test --profile ci --locked
    /// --lib player_skin::tests::write_capture_skins -- --ignored`.
    #[cfg(feature = "client")]
    #[test]
    #[ignore = "writes files for captures"]
    fn write_capture_skins() {
        let dir = std::path::PathBuf::from(std::env::var("VC_TEST_SKIN_DIR").expect("VC_TEST_SKIN_DIR"));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("test-skin.png"), encode_png(64, 64, &test_pattern(false))).unwrap();
        std::fs::write(dir.join("test-skin-legacy.png"), encode_png(64, 32, &test_pattern(true))).unwrap();
    }

    #[test]
    fn skin_file_names_are_plain_pngs() {
        for good in ["steve.png", "My Skin.PNG", "a.png"] {
            assert!(valid_file_name(good), "{good}");
        }
        for bad in ["", ".png", "skin", "skin.jpg", "../x.png", "a/b.png", "a\\b.png", ".hidden.png", "c:x.png"] {
            assert!(!valid_file_name(bad), "{bad}");
        }
        assert!(!valid_file_name(&format!("{}.png", "x".repeat(61))));
    }

    #[test]
    fn the_arm_model_uses_javas_ids() {
        assert_eq!(ArmModel::default(), ArmModel::Classic);
        assert_eq!((ArmModel::Classic.id(), ArmModel::Slim.id()), ("wide", "slim"));
        for model in [ArmModel::Classic, ArmModel::Slim] {
            assert_eq!(ArmModel::from_id(model.id()), Some(model));
        }
        assert_eq!(ArmModel::from_id("default"), Some(ArmModel::Classic));
        assert_eq!(ArmModel::from_id("\"slim\""), Some(ArmModel::Slim));
        assert_eq!(ArmModel::from_id("thin"), None);
    }

    /// The LAN form: the model and the 64 × 64 RGBA, checked and
    /// converted again on the way in.
    #[test]
    fn the_lan_form_round_trips_and_refuses_anything_else() {
        let image = SkinImage::from_rgba(64, 64, &image(64, |x, _| x as u8 * 4)).unwrap();
        let skin = PlayerSkin { image: Some(image.clone()), model: ArmModel::Slim };
        let bytes = skin.encode();
        assert_eq!(bytes.len(), 2 + BYTES);
        assert_eq!(PlayerSkin::decode(&bytes).unwrap(), skin);
        let default = PlayerSkin::default();
        assert_eq!(default.encode(), vec![0, 0]);
        assert_eq!(PlayerSkin::decode(&[0, 0]).unwrap(), default);
        assert_eq!(PlayerSkin::decode(&[1, 0]).unwrap().model, ArmModel::Slim);
        // Too short, too long, a bad model or flag, an image with no flag.
        for bad in [&bytes[..1], &bytes[..bytes.len() - 1], &[2, 0][..], &[0, 2][..], &[0, 0, 1][..]] {
            assert!(PlayerSkin::decode(bad).is_err(), "{} bytes", bad.len());
        }
        let mut long = bytes.clone();
        long.push(0);
        assert!(PlayerSkin::decode(&long).is_err());
        // A see-through body is made opaque on arrival.
        let mut clear = bytes.clone();
        clear[2 + 3] = 0;
        let arrived = PlayerSkin::decode(&clear).unwrap();
        assert_eq!(arrived.image.unwrap().texel(0, 0)[3], 255);
        assert_eq!(skin.key().1, ArmModel::Slim);
        assert_ne!(skin.key().0, 0);
        assert_eq!(default.key(), (0, ArmModel::Classic));
    }
}
