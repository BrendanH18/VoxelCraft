//! v1.6 Track 4 (DEF-05): resource packs' sounds. The packs' sound events
//! ([`voxelcraft::resource_pack::sounds`]) are matched to the game's sounds
//! by Java event ([`Sound::java_event`]); a play of a sound whose event a
//! pack changed picks one of the event's entries by weight
//! (`WeighedSoundEvents.getSound`): the game's own sound, or a pack's
//! `.ogg`, decoded once when the packs are applied and played by the mixer
//! from [`PackSounds::buffers`].

use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

use voxelcraft::resource_pack::sounds::{Entry, Pick, Registry, Sound as PackSound};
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
    /// v1.13 Track 4: each event's number, by which the mixer knows the
    /// plays of one the game has no sound for.
    names: HashMap<String, u32>,
    /// Each decoded file's buffer, by sound name; `None` for one that
    /// can't be decoded.
    files: HashMap<String, Option<u16>>,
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

/// v1.13 Track 4: the game's sound for `event` (`namespace:path`).
pub fn own(event: &str) -> Option<Sound> {
    static SOUNDS: OnceLock<HashMap<String, Sound>> = OnceLock::new();
    let sounds = SOUNDS.get_or_init(|| {
        let mut out = HashMap::new();
        for sound in Sound::all() {
            if let Some(event) = sound.java_event() {
                out.entry(event).or_insert(sound);
            }
        }
        // LivingEntity and Player use different event names for small and
        // big falls. Give both our synthesized landings, letting a pack
        // replace each event independently.
        out.entry("entity.generic.big_fall".into()).or_insert(Sound::Land);
        out.entry("entity.generic.small_fall".into())
            .or_insert(Sound::Event(voxelcraft::event_cues::Cue::PlayerSmallFall));
        out
    });
    let java = event.strip_prefix("minecraft:")?;
    sounds.get(java).copied().or_else(|| super::ambience::fallback(java))
}

/// What [`PackSounds::pick`] chose.
#[derive(Debug, PartialEq)]
pub enum Choice {
    /// One of the game's sounds, its volume and pitch scaled. v1.13 Track
    /// 4: another event's when the pack's entry names that event.
    Own { sound: Sound, volume: f32, pitch: f32 },
    /// A pack's file: its buffer, volume, pitch and attenuation distance.
    File { buf: u16, volume: f32, pitch: f32, attenuation: f32 },
    /// v1.13 Track 4: a pack's file decoded as it plays ([`super::record`]).
    Stream(PackSound),
}

/// `AbstractSoundInstance.getVolume` then `Sound.getAttenuationDistance`.
/// The mixer clamps the gain only after the full volume has set the range.
pub(super) fn level(volume: f32, scale: f32, distance: f32) -> (f32, f32) {
    let loudness = volume * scale;
    (loudness, loudness.max(1.0) * distance)
}

impl Choice {
    /// The built-in entry's modifiers, separate from the instance pitch
    /// sent to guests. A replacement file supplies its own instead.
    pub(super) fn own(sound: Sound, volume: f32, pitch: f32, rng: &mut Rng) -> Self {
        use crate::weapons::Cue as Weapon;
        use voxelcraft::event_cues::Cue;
        let (sound, scale, rate) = match sound {
            Sound::Weapon(Weapon::TridentReturn) => (sound, 0.8, [0.8, 1.0, 1.2][rng.next_u32() as usize % 3]),
            Sound::Weapon(Weapon::TridentHitGround) => (sound, 0.9, 1.0),
            Sound::Weapon(Weapon::WindBurst) => (sound, 1.0, 1.25),
            Sound::Event(Cue::BubbleColumnUpwardsAmbient | Cue::BubbleColumnWhirlpoolAmbient) => (sound, 0.6, 1.0),
            _ => super::pet_sounds::imitation_source(sound).unwrap_or((sound, 1.0, 1.0)),
        };
        Self::Own { sound, volume: volume * scale, pitch: pitch * rate }
    }

    pub(super) fn level(&self, instance: f32) -> (f32, f32) {
        match self {
            Self::Own { sound, volume, .. } => level(instance, *volume, sound.attenuation_distance()),
            Self::File { volume, attenuation, .. } => level(instance, *volume, *attenuation),
            Self::Stream(file) => level(instance, file.volume, file.attenuation as f32),
        }
    }
}

impl PackSounds {
    /// The sounds `registry` changes, with every file they name decoded
    /// from `stack`.
    pub fn new(stack: &Stack, mut registry: Registry, generation: u32) -> Self {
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
            // The fixture folds each event's built-in entries into one
            // weight. Restore these references when the source changes so
            // even a pack appending to either event gets the new weights.
            if let Some((source, volume, pitch)) = super::pet_sounds::imitation_source(sound)
                && let Some(name) = source.java_event()
                && registry
                    .events
                    .get(&format!("minecraft:{name}"))
                    .is_some_and(|r| !matches!(r.entries.as_slice(), [Entry::Vanilla { .. }]))
                && let Some(r) = registry.events.get_mut(&event)
            {
                for entry in &mut r.entries {
                    if matches!(entry, Entry::Vanilla { .. }) {
                        *entry = Entry::Event(PackSound { volume, pitch, ..PackSound::new(name.clone()) });
                    }
                }
            }
            let Some(r) = registry.events.get(&event) else { continue };
            let own_only = r.entries.len() == 1 && matches!(r.entries[0], Entry::Vanilla { .. });
            if !own_only {
                by_sound[sound.key()] = Some(event);
                changed += 1;
            }
        }
        // Decode each file any registration names, once.
        let mut files = HashMap::new();
        let mut buffers = Vec::new();
        // v1.13 Track 8: in order, so which of the mods' sounds fit is the
        // same each time.
        let mut events: Vec<_> = registry.events.iter().collect();
        events.sort_by_key(|(event, _)| *event);
        let mut mods_left = voxelcraft::mods::limits::ASSET_SOUND_SECONDS;
        for (event, r) in events {
            if streamed(event) {
                continue;
            }
            for e in &r.entries {
                let Entry::File(s) = e else { continue };
                if files.contains_key(&s.name) || buffers.len() >= u16::MAX as usize {
                    continue;
                }
                // v1.13 Track 4: a file to stream, of an event the game has
                // no sound for, is decoded as it plays.
                if s.stream && own(event).is_none() {
                    continue;
                }
                let Some(bytes) = voxelcraft::resource_pack::sounds::file_bytes(stack, s) else { continue };
                let of_mod = s.file().is_some_and(|(ns, path)| stack.is_mods(&ns, &path));
                if of_mod && mods_left < 1.0 {
                    log::warn!("sound {} is left out: the mods' sounds together are too long to keep", s.name);
                    files.insert(s.name.clone(), None);
                    continue;
                }
                let most = if of_mod { MAX_SECONDS.min(mods_left) } else { MAX_SECONDS };
                let buf = match voxelcraft::resource_pack::sounds::decode_ogg(&bytes, RATE as u32, most) {
                    Ok(samples) if samples.len() >= 2 => {
                        if of_mod {
                            mods_left -= samples.len() as f32 / RATE;
                        }
                        buffers.push(samples);
                        Some(buffers.len() as u16 - 1)
                    }
                    Ok(_) => {
                        log::warn!("sound {} is empty", s.name);
                        None
                    }
                    Err(e) => {
                        log::warn!("can't decode sound {}: {e}", s.name);
                        None
                    }
                };
                files.insert(s.name.clone(), buf);
            }
        }
        if changed > 0 {
            log::info!("resource packs change {changed} of the game's sounds ({} files)", buffers.len());
        }
        let names = registry.events.keys().cloned().zip(0..).collect();
        PackSounds { registry, by_sound, names, files, buffers: Arc::new(buffers), generation }
    }

    /// What a play of `sound` plays, or `None` for the game's own as it is.
    pub fn pick(&self, sound: Sound, rng: &mut Rng) -> Option<Choice> {
        let event = self.by_sound.get(sound.key())?.as_deref()?;
        self.choose(event, Some(sound), rng)
    }

    /// v1.13 Track 4: what a play of `event` by name plays, or `None` when
    /// neither the game nor a pack has the event.
    pub fn pick_named(&self, event: &str, rng: &mut Rng) -> Option<Choice> {
        self.choose(event, own(event), rng)
    }

    /// An entry of `event`, for which the game plays `sound`.
    fn choose(&self, event: &str, sound: Option<Sound>, rng: &mut Rng) -> Option<Choice> {
        let Some(pick) = self.registry.pick(event, |n| rng.next_u32() % n.max(1)) else {
            // A pack's event with nothing to play (`"sounds": []`):
            // `WeighedSoundEvents.getSound` gives `EMPTY_SOUND`, silence.
            return self.registry.events.contains_key(event).then_some(SILENT);
        };
        Some(match pick {
            // v1.13 Track 4: an entry naming another event plays that one's.
            Pick::Vanilla { event: from, volume, pitch } => match if from == event { sound } else { own(&from) } {
                Some(sound) => Choice::own(sound, volume, pitch, rng),
                None => SILENT,
            },
            Pick::File(s) => match self.files.get(&s.name) {
                Some(&Some(buf)) => {
                    Choice::File { buf, volume: s.volume, pitch: s.pitch, attenuation: s.attenuation as f32 }
                }
                // `SoundManager.EMPTY_SOUND`: a file that didn't decode plays nothing.
                Some(None) => SILENT,
                None => Choice::Stream(s),
            },
        })
    }

    /// v1.13 Track 4: `event`'s number.
    pub fn number(&self, event: &str) -> Option<u32> {
        self.names.get(event).copied()
    }

    /// v1.13 Track 4: [`PackSounds::subtitle`] for an event by name.
    pub fn subtitle_named(&self, event: &str) -> Option<Option<&str>> {
        let r = self.registry.events.get(event)?;
        (!r.vanilla).then_some(r.subtitle.as_deref())
    }

    /// The packs' subtitle key for `sound`'s event when a pack registered
    /// it anew (`Some(None)`: none, so no caption), or `None` to keep the
    /// game's own caption.
    pub fn subtitle(&self, sound: Sound) -> Option<Option<&str>> {
        self.subtitle_named(self.by_sound.get(sound.key())?.as_deref()?)
    }
}
