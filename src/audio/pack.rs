//! v1.6 Track 4 (DEF-05): resource packs' sounds. The packs' sound events
//! ([`voxelcraft::resource_pack::sounds`]) are matched to the game's sounds
//! by Java event ([`Sound::java_event`]); a play of a sound whose event a
//! pack changed picks one of the event's entries by weight
//! (`WeighedSoundEvents.getSound`): the game's own sound, or a pack's
//! `.ogg`, decoded once when the packs are applied and played by the mixer
//! from [`PackSounds::buffers`].

use std::collections::HashMap;
use std::sync::Arc;

use voxelcraft::resource_pack::sounds::{Pick, Registry};
use voxelcraft::resource_pack::stack::Stack;

use super::dsp::{RATE, Rng};
use super::sounds::Sound;

/// The longest a pack's sound may be, in seconds (Java streams music and
/// long sounds; the game decodes every file whole).
const MAX_SECONDS: f32 = 600.0;

/// The packs' sounds, as the game thread picks them.
#[derive(Default)]
pub struct PackSounds {
    registry: Registry,
    /// Per [`Sound::key`], the pack-changed event it plays.
    by_sound: Vec<Option<String>>,
    /// Each decoded file's buffer, by sound name.
    files: HashMap<String, u16>,
    /// The decoded files, mono at [`RATE`].
    pub buffers: Arc<Vec<Vec<f32>>>,
    /// Which apply these buffers come from (the mixer drops plays of an
    /// older one).
    pub generation: u32,
}

/// v1.7 Track 4: the events the music thread and the record decoders play
/// from the packs' files as they need them, rather than from buffers
/// decoded when packs are applied.
fn streamed(event: &str) -> bool {
    let path = event.strip_prefix("minecraft:").unwrap_or(event);
    path.starts_with("music.") || path.starts_with("music_disc.")
}

/// `SoundManager.EMPTY_SOUND`: nothing plays.
const SILENT: Choice = Choice::File { buf: u16::MAX, volume: 0.0, pitch: 1.0, attenuation: 16.0 };

/// What [`PackSounds::pick`] chose.
pub enum Choice {
    /// The game's own sound, its volume and pitch scaled.
    Own { volume: f32, pitch: f32 },
    /// A pack's file: its buffer, volume, pitch and attenuation distance.
    File { buf: u16, volume: f32, pitch: f32, attenuation: f32 },
}

impl PackSounds {
    /// The sounds `registry` changes, with every file they name decoded
    /// from `stack`.
    pub fn new(stack: &Stack, registry: Registry, generation: u32) -> Self {
        let mut by_sound = vec![None; Sound::COUNT];
        let mut changed = 0;
        for sound in Sound::all() {
            let Some(event) = sound.java_event() else { continue };
            let event = format!("minecraft:{event}");
            // v1.7 Track 4: music and records play from the music thread
            // and their own decoders ([`super::record`]), not from here.
            if streamed(&event) {
                continue;
            }
            let Some(r) = registry.events.get(&event) else { continue };
            let own_only = r.entries.len() == 1
                && matches!(r.entries[0], voxelcraft::resource_pack::sounds::Entry::Vanilla { .. });
            if !own_only {
                by_sound[sound.key()] = Some(event);
                changed += 1;
            }
        }
        // Decode each file any registration names, once.
        let mut files = HashMap::new();
        let mut buffers = Vec::new();
        for (event, r) in &registry.events {
            if streamed(event) {
                continue;
            }
            for e in &r.entries {
                let voxelcraft::resource_pack::sounds::Entry::File(s) = e else { continue };
                if files.contains_key(&s.name) || buffers.len() >= u16::MAX as usize {
                    continue;
                }
                let Some(bytes) = voxelcraft::resource_pack::sounds::file_bytes(stack, s) else { continue };
                match voxelcraft::resource_pack::sounds::decode_ogg(&bytes, RATE as u32, MAX_SECONDS) {
                    Ok(samples) if samples.len() >= 2 => {
                        files.insert(s.name.clone(), buffers.len() as u16);
                        buffers.push(samples);
                    }
                    Ok(_) => log::warn!("sound {} is empty", s.name),
                    Err(e) => log::warn!("can't decode sound {}: {e}", s.name),
                }
            }
        }
        if changed > 0 {
            log::info!("resource packs change {changed} of the game's sounds ({} files)", buffers.len());
        }
        PackSounds { registry, by_sound, files, buffers: Arc::new(buffers), generation }
    }

    /// What a play of `sound` plays, or `None` for the game's own as it is.
    pub fn pick(&self, sound: Sound, rng: &mut Rng) -> Option<Choice> {
        let event = self.by_sound.get(sound.key())?.as_deref()?;
        let Some(pick) = self.registry.pick(event, |n| rng.next_u32() % n.max(1)) else {
            // A pack's event with nothing to play (`"sounds": []`):
            // `WeighedSoundEvents.getSound` gives `EMPTY_SOUND`, silence.
            return self.registry.events.contains_key(event).then_some(SILENT);
        };
        match pick {
            Pick::Vanilla { volume, pitch, .. } => Some(Choice::Own { volume, pitch }),
            Pick::File(s) => match self.files.get(&s.name) {
                Some(&buf) => {
                    Some(Choice::File { buf, volume: s.volume, pitch: s.pitch, attenuation: s.attenuation as f32 })
                }
                // `SoundManager.EMPTY_SOUND`: a file that didn't decode plays nothing.
                None => Some(SILENT),
            },
        }
    }

    /// The packs' subtitle key for `sound`'s event when a pack registered
    /// it anew (`Some(None)`: none, so no caption), or `None` to keep the
    /// game's own caption.
    pub fn subtitle(&self, sound: Sound) -> Option<Option<&str>> {
        let event = self.by_sound.get(sound.key())?.as_deref()?;
        let r = self.registry.events.get(event)?;
        (!r.vanilla).then_some(r.subtitle.as_deref())
    }
}
