//! v1.7 Track 4 (DEF-05): records a resource pack changes. Java plays a
//! jukebox's song as one sound instance of its `music_disc.*` event
//! (`SimpleSoundInstance.forJukeboxSong`: volume 4, linear attenuation, in
//! `RECORDS`), which a pack's `sounds.json` can point at its own `.ogg`
//! (vanilla's entries say `"stream": true`). The game plays its records as
//! original tunes through the note voices; when a pack changes the song's
//! event and the pick is one of the pack's files, the file plays at the
//! jukebox instead, decoded on its own thread ([`Track`], streamed or whole
//! as the entry says) into a ring the mixer reads, and the tune's notes
//! stay silent. The record stops when the jukebox stops (its song's
//! length, the disc taken out or the jukebox gone), as level event 1011
//! stops Java's.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use std::time::Duration;

use voxelcraft::resource_pack::ogg::Track;
use voxelcraft::resource_pack::sounds::{Entry, Pick, Registry, Sound as PackSound, file_bytes};
use voxelcraft::resource_pack::stack::Stack;

use super::dsp::{RATE, Rng};

/// Samples the ring holds (about a third of a second).
const CAPACITY: usize = 16_384;

struct Ring {
    samples: Box<[AtomicU32]>,
    head: AtomicUsize,
    tail: AtomicUsize,
    /// The mixer still wants samples.
    running: AtomicBool,
    /// The decoder has written its last sample.
    done: AtomicBool,
}

/// The mixer's end of a playing record: mono samples at [`RATE`].
pub struct Feed {
    ring: Arc<Ring>,
}

impl Feed {
    /// The next sample, or `None` when none is ready.
    pub fn pop(&mut self) -> Option<f32> {
        let tail = self.ring.tail.load(Ordering::Relaxed);
        if tail == self.ring.head.load(Ordering::Acquire) {
            return None;
        }
        let s = f32::from_bits(self.ring.samples[tail % CAPACITY].load(Ordering::Relaxed));
        self.ring.tail.store(tail.wrapping_add(1), Ordering::Release);
        Some(s)
    }

    /// Whether the record has ended: decoded to its end and every sample
    /// taken.
    pub fn ended(&self) -> bool {
        self.ring.done.load(Ordering::Acquire)
            && self.ring.tail.load(Ordering::Relaxed) == self.ring.head.load(Ordering::Acquire)
    }
}

impl Drop for Feed {
    fn drop(&mut self) {
        self.ring.running.store(false, Ordering::Relaxed);
    }
}

/// v1.13 Track 4: the most decoders running at once. The mixer plays eight
/// feeds ([`super::mixer`]), and some decoders are still ending.
const MAX_DECODERS: usize = 16;

/// A decoder's place among [`MAX_DECODERS`], given up when dropped.
struct Place(Arc<AtomicUsize>);

impl Place {
    fn take(taken: &Arc<AtomicUsize>) -> Option<Place> {
        let more = |n| (n < MAX_DECODERS).then_some(n + 1);
        taken.try_update(Ordering::Relaxed, Ordering::Relaxed, more).ok().map(|_| Place(Arc::clone(taken)))
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Relaxed);
    }
}

/// Starts decoding `sound` from `stack` on a thread of its own; the mixer
/// plays the returned feed. With [`MAX_DECODERS`] of `running` already the
/// feed is empty.
fn start(stack: Arc<Stack>, sound: PackSound, running: &Arc<AtomicUsize>) -> Feed {
    let ring = Arc::new(Ring {
        samples: (0..CAPACITY).map(|_| AtomicU32::new(0)).collect(),
        head: AtomicUsize::new(0),
        tail: AtomicUsize::new(0),
        running: AtomicBool::new(true),
        done: AtomicBool::new(false),
    });
    let Some(place) = Place::take(running) else {
        log::debug!("too many records are playing for {}", sound.name);
        ring.done.store(true, Ordering::Release);
        return Feed { ring };
    };
    let writer = Arc::clone(&ring);
    let spawned = std::thread::Builder::new().name("record".into()).spawn(move || {
        let _place = place;
        // The mixer owns the complete instance × entry gain for both
        // jukeboxes and streamed events. Decode the file at unity.
        let opened = file_bytes(&stack, &sound)
            .ok_or_else(|| "missing".to_string())
            .and_then(|bytes| Track::open(bytes, sound.stream, RATE as u32, 1.0, sound.pitch));
        drop(stack);
        match opened {
            Ok(track) => decode(&writer, track),
            Err(e) => log::warn!("can't play record {}: {e}", sound.name),
        }
        writer.done.store(true, Ordering::Release);
    });
    if let Err(e) = spawned {
        log::warn!("can't start the record decoder: {e}");
        ring.done.store(true, Ordering::Release);
    }
    Feed { ring }
}

/// Writes `track`, mixed to mono, into the ring as the mixer frees room.
fn decode(ring: &Ring, mut track: Track) {
    let mut block = [[0.0f32; 2]; 1024];
    let mut head = 0usize;
    while ring.running.load(Ordering::Relaxed) && !track.finished() {
        let free = CAPACITY - head.wrapping_sub(ring.tail.load(Ordering::Acquire));
        let n = free.min(block.len());
        if n < 256 {
            std::thread::sleep(Duration::from_millis(5));
            continue;
        }
        block[..n].fill([0.0; 2]);
        track.render(&mut block[..n]);
        for f in &block[..n] {
            ring.samples[head % CAPACITY].store((0.5 * (f[0] + f[1])).to_bits(), Ordering::Relaxed);
            head = head.wrapping_add(1);
        }
        ring.head.store(head, Ordering::Release);
    }
}

/// What a record plays when it starts.
pub enum Choice {
    /// The game's own tune.
    Own,
    /// Nothing (`SoundManager.EMPTY_SOUND`): the tune stays silent too.
    Silent,
    /// One of a pack's files.
    File(PackSound),
}

/// The selected packs' `music_disc.*` events and where their files are.
pub struct Records {
    stack: Arc<Stack>,
    registry: Registry,
    /// How many of their decoders run.
    decoders: Arc<AtomicUsize>,
}

impl Records {
    pub fn new(stack: Arc<Stack>, registry: Registry) -> Self {
        Records { stack, registry, decoders: Arc::default() }
    }

    /// Starts decoding one of the packs' files ([`start`]).
    pub fn start(&self, sound: PackSound) -> Feed {
        start(Arc::clone(&self.stack), sound, &self.decoders)
    }

    /// What song `id`'s record (`music_disc.<id>`) plays this time.
    pub fn choose(&self, id: &str, rng: &mut Rng) -> Choice {
        let event = format!("minecraft:music_disc.{id}");
        let Some(r) = self.registry.events.get(&event) else { return Choice::Own };
        if r.entries.len() == 1 && matches!(r.entries[0], Entry::Vanilla { .. }) {
            return Choice::Own;
        }
        match self.registry.pick(&event, |n| rng.next_u32() % n.max(1)) {
            None => Choice::Silent,
            Some(Pick::Vanilla { .. }) => Choice::Own,
            Some(Pick::File(s)) => Choice::File(s),
        }
    }
}

impl Records {
    /// v1.8 Track 4: the subtitle key the packs give song `id`'s event
    /// (`SubtitleOverlay.onPlaySound` shows any played event's subtitle;
    /// the game's own `music_disc.*` events have none).
    pub fn subtitle(&self, id: &str) -> Option<&str> {
        let r = self.registry.events.get(&format!("minecraft:music_disc.{id}"))?;
        r.subtitle.as_deref().filter(|_| !r.vanilla)
    }
}

/// A record's sound instance id from its jukebox (`BlockPos.asLong`).
pub fn id(pos: glam::IVec3) -> u64 {
    ((pos.x as i64 as u64 & 0x3FF_FFFF) << 38)
        | ((pos.z as i64 as u64 & 0x3FF_FFFF) << 12)
        | (pos.y as i64 as u64 & 0xFFF)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_feed_ends_after_its_last_sample() {
        let ring = Arc::new(Ring {
            samples: (0..CAPACITY).map(|_| AtomicU32::new(0)).collect(),
            head: AtomicUsize::new(0),
            tail: AtomicUsize::new(0),
            running: AtomicBool::new(true),
            done: AtomicBool::new(false),
        });
        let mut feed = Feed { ring: Arc::clone(&ring) };
        assert_eq!(feed.pop(), None);
        assert!(!feed.ended(), "waiting for the decoder");
        ring.samples[0].store(0.25f32.to_bits(), Ordering::Relaxed);
        ring.head.store(1, Ordering::Release);
        ring.done.store(true, Ordering::Release);
        assert!(!feed.ended());
        assert_eq!(feed.pop(), Some(0.25));
        assert!(feed.ended());
        drop(feed);
        assert!(!ring.running.load(Ordering::Relaxed), "dropping the feed stops the decoder");
    }

    /// v1.13 Track 4: however many are asked for, only so many run.
    #[test]
    fn decoders_are_bounded_and_give_their_place_back() {
        let taken = Arc::default();
        let places: Vec<_> = (0..1000).filter_map(|_| Place::take(&taken)).collect();
        assert_eq!(places.len(), MAX_DECODERS);
        drop(places);
        assert!(Place::take(&taken).is_some());
    }

    #[test]
    fn a_missing_file_ends_at_once() {
        let mut s = PackSound::new("minecraft:records/none".into());
        s.stream = true;
        let feed = start(Arc::new(Stack::vanilla()), s, &Arc::default());
        let t = std::time::Instant::now();
        while !feed.ended() && t.elapsed() < Duration::from_secs(20) {
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(feed.ended());
    }

    /// v1.8 Track 4: only a pack's registration gives a record a subtitle.
    #[test]
    fn a_packs_subtitle_for_a_record_is_found() {
        use voxelcraft::resource_pack::sounds::Registration;
        let event = |subtitle: &str, vanilla| Registration {
            subtitle: Some(subtitle.to_string()),
            vanilla,
            entries: Vec::new(),
        };
        let mut registry = Registry::default();
        registry.events.insert("minecraft:music_disc.cat".into(), event("subtitles.test.cat", false));
        registry.events.insert("minecraft:music_disc.far".into(), event("subtitles.test.far", true));
        let records = Records::new(Arc::new(Stack::vanilla()), registry);
        assert_eq!(records.subtitle("cat"), Some("subtitles.test.cat"));
        assert_eq!(records.subtitle("far"), None, "the built-in pack registered it last");
        assert_eq!(records.subtitle("13"), None);
    }

    #[test]
    fn ids_are_block_pos_longs() {
        assert_eq!(id(glam::IVec3::new(0, 0, 0)), 0);
        assert_eq!(id(glam::IVec3::new(1, 2, 3)), (1 << 38) | (3 << 12) | 2);
        assert_ne!(id(glam::IVec3::new(-1, 64, 0)), id(glam::IVec3::new(0, 64, -1)));
    }
}
