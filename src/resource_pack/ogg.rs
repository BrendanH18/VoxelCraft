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
        let reader = OggStreamReader::new(Cursor::new(bytes)).map_err(|e| e.to_string())?;
        let channels = usize::from(reader.ident_hdr.audio_channels.max(1));
        let source_rate = reader.ident_hdr.audio_sample_rate.max(1);
        let step = source_rate as f64 * f64::from(pitch.clamp(0.5, 2.0)) / f64::from(rate.max(1));
        let mut track =
            Track { reader: Some(reader), channels, buf: Vec::new(), pos: 0.0, step, gain: volume.clamp(0.0, 1.0) };
        if !stream {
            let limit = (MAX_WHOLE_SECONDS * source_rate as f32) as usize;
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
        let used = self.pos as usize;
        if self.reader.is_some() && used >= 8192 {
            self.buf.drain(..used);
            self.pos -= used as f64;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_track_that_isnt_ogg_fails_to_open() {
        assert!(Track::open(b"not ogg".to_vec(), true, 24_000, 1.0, 1.0).is_err());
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
