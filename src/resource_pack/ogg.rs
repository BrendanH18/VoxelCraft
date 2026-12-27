//! v1.7 Track 4 (DEF-05): a resource pack's long `.ogg` file played as a
//! track: background music and records. Java plays a sound whose
//! `sounds.json` entry says `"stream": true` from the file as it reads it
//! (`SoundEngine.play` → `SoundBufferLibrary.getStream`, a
//! `JOrbisAudioStream` read a buffer at a time), and any other sound from
//! a buffer it decodes whole first (`getCompleteBuffer`). [`Track`] does
//! the same: a streamed track decodes one Vorbis packet when it needs more
//! samples, a whole one decodes the file when it opens. Either way the
//! samples come out as stereo frames at the caller's rate (a mono file in
//! both channels, a file with more than two channels by its first two),
//! with the entry's pitch (`SoundEngine.calculatePitch`: 0.5 to 2) as a
//! rate change.

use std::io::Cursor;

use lewton::inside_ogg::OggStreamReader;

/// The longest a whole (unstreamed) file is decoded, in seconds.
pub const MAX_WHOLE_SECONDS: f32 = 600.0;

/// The highest sample rate a file may declare. Its header is the pack's,
/// so [`frame_limit`] counts no faster than [`LIMIT_RATE`].
pub const MAX_SAMPLE_RATE: u32 = 192_000;

/// The fastest rate decode limits count seconds at, whatever the file
/// declares (a 96 kHz file decodes half as long).
pub const LIMIT_RATE: u32 = 48_000;

/// The most frames of a `source_rate` Hz file a decode limited to
/// `seconds` keeps: never more than `seconds` long, nor more than
/// `seconds` at [`LIMIT_RATE`].
pub fn frame_limit(seconds: f32, source_rate: u32) -> usize {
    (seconds.max(0.0) * source_rate.min(LIMIT_RATE) as f32) as usize
}

/// Opens an Ogg Vorbis file, refusing a sample rate of 0 or above
/// [`MAX_SAMPLE_RATE`].
pub fn open_reader<T: AsRef<[u8]>>(bytes: T) -> Result<OggStreamReader<Cursor<T>>, String> {
    let reader = OggStreamReader::new(Cursor::new(bytes)).map_err(|e| e.to_string())?;
    let rate = reader.ident_hdr.audio_sample_rate;
    if !(1..=MAX_SAMPLE_RATE).contains(&rate) {
        return Err(format!("unsupported sample rate {rate} Hz"));
    }
    Ok(reader)
}

/// A playing file.
pub struct Track {
    /// The decoder while the file has packets left (streamed tracks).
    reader: Option<OggStreamReader<Cursor<Vec<u8>>>>,
    channels: usize,
    /// Decoded frames at the file's rate; `buf[0]` is frame `start`.
    buf: Vec<[f32; 2]>,
    /// The read position in `buf`, in file frames.
    pos: f64,
    /// File frames per output frame.
    step: f64,
    gain: f32,
}

impl Track {
    /// Opens `bytes` for output at `rate` Hz, decoding it whole unless
    /// `stream`; `volume` and `pitch` are the entry's.
    pub fn open(bytes: Vec<u8>, stream: bool, rate: u32, volume: f32, pitch: f32) -> Result<Track, String> {
        Track::open_limited(bytes, stream, rate, volume, pitch, MAX_WHOLE_SECONDS)
    }

    /// [`Track::open`], decoding a whole file to at most `max_seconds`.
    fn open_limited(
        bytes: Vec<u8>,
        stream: bool,
        rate: u32,
        volume: f32,
        pitch: f32,
        max_seconds: f32,
    ) -> Result<Track, String> {
        let reader = open_reader(bytes)?;
        let channels = usize::from(reader.ident_hdr.audio_channels.max(1));
        let source_rate = reader.ident_hdr.audio_sample_rate;
        let step = source_rate as f64 * f64::from(pitch.clamp(0.5, 2.0)) / f64::from(rate.max(1));
        let mut track =
            Track { reader: Some(reader), channels, buf: Vec::new(), pos: 0.0, step, gain: volume.clamp(0.0, 1.0) };
        if !stream {
            let limit = frame_limit(max_seconds, source_rate);
            while track.buf.len() < limit && track.decode() {}
            track.buf.truncate(limit);
            track.reader = None;
        }
        Ok(track)
    }

    /// Decodes the next packet into `buf`; `false` at the end (or on a
    /// decoding error, which ends the track as Java's stream ends).
    fn decode(&mut self) -> bool {
        let Some(reader) = &mut self.reader else { return false };
        match reader.read_dec_packet_itl() {
            Ok(Some(packet)) => {
                let ch = self.channels;
                self.buf.extend(packet.chunks_exact(ch).map(|f| {
                    let l = f32::from(f[0]) / 32768.0;
                    let r = if ch > 1 { f32::from(f[1]) / 32768.0 } else { l };
                    [l, r]
                }));
                true
            }
            Ok(None) => {
                self.reader = None;
                false
            }
            Err(e) => {
                log::warn!("can't read sound stream: {e}");
                self.reader = None;
                false
            }
        }
    }

    /// Whether every sample has played.
    pub fn finished(&self) -> bool {
        self.reader.is_none() && self.pos as usize + 1 >= self.buf.len()
    }

    /// Adds the next `out.len()` frames to `out` (silence once finished).
    pub fn render(&mut self, out: &mut [[f32; 2]]) {
        for o in out.iter_mut() {
            let i = self.pos as usize;
            while i + 1 >= self.buf.len() && self.decode() {}
            if i + 1 >= self.buf.len() {
                break;
            }
            let f = (self.pos - i as f64) as f32;
            let (a, b) = (self.buf[i], self.buf[i + 1]);
            o[0] += (a[0] + (b[0] - a[0]) * f) * self.gain;
            o[1] += (a[1] + (b[1] - a[1]) * f) * self.gain;
            self.pos += self.step;
        }
        // A streamed track keeps only what it hasn't played.
        // The last step may have gone past what is decoded so far.
        let used = (self.pos as usize).min(self.buf.len());
        if self.reader.is_some() && used >= 8192 {
            self.buf.drain(..used);
            self.pos -= used as f64;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::resource_pack::sounds::decode_ogg;

    /// 0.1 s of a 440 Hz mono tone at 48 kHz (4,800 frames).
    const TONE: &[u8] = include_bytes!("../../tests/fixtures/sounds/tone.ogg");

    /// [`TONE`] with its header declaring `rate` Hz (and its first page's
    /// checksum redone).
    fn tone_at(rate: u32) -> Vec<u8> {
        let mut f = TONE.to_vec();
        let p = f.windows(7).position(|w| w == b"\x01vorbis").unwrap();
        f[p + 12..p + 16].copy_from_slice(&rate.to_le_bytes());
        let segments = usize::from(f[26]);
        let len = 27 + segments + f[27..27 + segments].iter().map(|&s| usize::from(s)).sum::<usize>();
        f[22..26].fill(0);
        let mut crc = 0u32;
        for &b in &f[..len] {
            crc ^= u32::from(b) << 24;
            for _ in 0..8 {
                crc = if crc & 0x8000_0000 != 0 { (crc << 1) ^ 0x04c1_1db7 } else { crc << 1 };
            }
        }
        f[22..26].copy_from_slice(&crc.to_le_bytes());
        f
    }

    #[test]
    fn a_file_decodes_whole_and_streamed() {
        let whole = Track::open(TONE.to_vec(), false, 48_000, 1.0, 1.0).unwrap();
        assert!(whole.reader.is_none() && (4_000..=6_000).contains(&whole.buf.len()), "{}", whole.buf.len());
        let mut streamed = Track::open(tone_at(48_000), true, 48_000, 1.0, 1.0).unwrap();
        let mut out = [[0.0; 2]; 2_400];
        streamed.render(&mut out);
        let peak = out.iter().map(|f| f[0].abs()).fold(0.0, f32::max);
        assert!(peak > 0.05 && out.iter().all(|f| f[0] == f[1]), "{peak}");
        assert!(!streamed.finished());
        let mono = decode_ogg(TONE, 48_000, MAX_WHOLE_SECONDS).unwrap();
        assert_eq!(mono.len(), whole.buf.len());
    }

    #[test]
    fn a_header_rate_past_the_maximum_is_refused() {
        for rate in [0, MAX_SAMPLE_RATE + 1, u32::MAX] {
            let bytes = tone_at(rate);
            assert!(Track::open(bytes.clone(), false, 48_000, 1.0, 1.0).is_err(), "{rate}");
            assert!(Track::open(bytes.clone(), true, 48_000, 1.0, 1.0).is_err(), "{rate}");
            assert!(decode_ogg(&bytes, 48_000, MAX_WHOLE_SECONDS).is_err(), "{rate}");
        }
    }

    #[test]
    fn the_decode_limit_ignores_the_header_rate() {
        assert_eq!(frame_limit(MAX_WHOLE_SECONDS, u32::MAX), 28_800_000);
        // 0.005 s is 240 frames at the limit's 48 kHz, whatever the file
        // says: a file claiming 192 kHz doesn't get four times as many.
        for rate in [48_000, MAX_SAMPLE_RATE] {
            let mono = decode_ogg(&tone_at(rate), rate, 0.005).unwrap();
            assert_eq!(mono.len(), 240, "{rate}");
        }
        // A low-rate file resampled up stays within the seconds too.
        for rate in [1, 8_000] {
            let mono = decode_ogg(&tone_at(rate), 48_000, 0.005).unwrap();
            assert!(mono.len() <= 240, "{rate}: {}", mono.len());
        }
        // A whole track is cut at the limit the same way.
        for (rate, frames) in [(48_000, 240), (MAX_SAMPLE_RATE, 240), (8_000, 40)] {
            let whole = Track::open_limited(tone_at(rate), false, 48_000, 1.0, 1.0, 0.005).unwrap();
            assert!(whole.reader.is_none());
            assert_eq!(whole.buf.len(), frames, "{rate}");
        }
    }

    #[test]
    fn a_track_that_isnt_ogg_fails_to_open() {
        assert!(Track::open(b"not ogg".to_vec(), true, 24_000, 1.0, 1.0).is_err());
    }

    /// A fast track's last step may pass the end of what is decoded.
    #[test]
    fn a_streamed_track_can_step_past_its_buffer() {
        let mut t = Track::open(tone_at(96_000), true, 24_000, 1.0, 1.0).unwrap();
        t.buf = vec![[0.0; 2]; 9000];
        t.pos = 8998.0;
        t.render(&mut [[0.0; 2]; 1]);
        assert_eq!((t.pos, t.buf.len()), (2.0, 0));
        let mut out = [[0.0; 2]; 64];
        t.render(&mut out);
        assert!(out.iter().any(|f| f[0] != 0.0), "it plays on");
    }

    #[test]
    fn frames_resample_with_pitch_and_gain() {
        // A track over decoded frames: 4 frames of a ramp at the output
        // rate, pitch 2 skips every other one.
        let mut t = Track { reader: None, channels: 2, buf: Vec::new(), pos: 0.0, step: 2.0, gain: 0.5 };
        t.buf = (0..6).map(|i| [i as f32, -(i as f32)]).collect();
        let mut out = [[0.0; 2]; 4];
        t.render(&mut out);
        assert_eq!(out, [[0.0, 0.0], [1.0, -1.0], [2.0, -2.0], [0.0, 0.0]]);
        assert!(t.finished());
        let mut half =
            Track { reader: None, channels: 1, buf: vec![[0.0; 2], [1.0; 2]], pos: 0.0, step: 0.5, gain: 1.0 };
        let mut out = [[0.0; 2]; 3];
        half.render(&mut out);
        assert_eq!(out, [[0.0; 2], [0.5; 2], [0.0; 2]]);
        assert!(half.finished());
    }
}
