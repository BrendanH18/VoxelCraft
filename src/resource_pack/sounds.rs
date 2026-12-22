//! Sound events (`SoundManager.prepare`, `SoundEventRegistrationSerializer`,
//! `WeighedSoundEvents`): each namespace's `sounds.json` from the selected
//! packs, bottom first. An event a file names is registered anew when it is
//! new or the entry says `replace`; its `sounds` are then added to it. The
//! built-in pack registers every Java 26.3 event the game plays with one
//! entry standing for the game's own synthesized sound, weighted as Java's
//! vanilla sounds for that event together
//! (`resource_packs.json`'s `sound_weights`), so a pack that adds a file
//! without `replace` plays it as often as Java would.

use std::collections::HashMap;

use serde_json::Value;

use super::stack::{Found, Stack};

/// One `sounds` entry of a registration.
#[derive(Clone, Debug, PartialEq)]
pub enum Entry {
    /// The game's own sound for the event, with Java's vanilla weight.
    Vanilla { weight: u32 },
    /// A pack's `.ogg` file (`Sound.Type.FILE`).
    File(Sound),
    /// Another event's sounds (`Sound.Type.SOUND_EVENT`), with this entry's
    /// volume, pitch and weight.
    Event(Sound),
}

/// `Sound`: a location and how it plays.
#[derive(Clone, Debug, PartialEq)]
pub struct Sound {
    /// `namespace:path`; a file is `assets/<namespace>/sounds/<path>.ogg`.
    pub name: String,
    pub volume: f32,
    pub pitch: f32,
    pub weight: u32,
    pub stream: bool,
    pub attenuation: u32,
}

impl Sound {
    /// An entry for `name` with the codec's defaults.
    pub fn new(name: String) -> Self {
        Sound { name, volume: 1.0, pitch: 1.0, weight: 1, stream: false, attenuation: 16 }
    }

    /// The file's namespace and path inside it.
    pub fn file(&self) -> Option<(String, String)> {
        let (ns, path) = split(&self.name);
        Some((ns.to_string(), format!("sounds/{path}.ogg"))).filter(|(ns, p)| super::stack::valid_location(ns, p))
    }
}

/// `Identifier.parse`: `minecraft` when there is no namespace.
pub fn split(id: &str) -> (&str, &str) {
    id.split_once(':').unwrap_or(("minecraft", id))
}

/// `WeighedSoundEvents`: a registered event.
#[derive(Clone, Debug, PartialEq)]
pub struct Registration {
    /// The `subtitle` key of the file that registered it; `None` with the
    /// built-in registration means the game's own caption.
    pub subtitle: Option<String>,
    /// Whether the built-in pack registered it last.
    pub vanilla: bool,
    pub entries: Vec<Entry>,
}

/// `SoundEventRegistrationSerializer.deserialize` for one entry.
fn registration(v: &Value) -> Result<(bool, Option<String>, Vec<Entry>), String> {
    let o = v.as_object().ok_or("Expected entry to be a JsonObject")?;
    let replace = o.get("replace").map(|v| v.as_bool().ok_or("replace is a boolean")).transpose()?.unwrap_or(false);
    let subtitle =
        o.get("subtitle").map(|v| v.as_str().map(str::to_string).ok_or("subtitle is a string")).transpose()?;
    let mut entries = Vec::new();
    for s in o.get("sounds").map(|v| v.as_array().ok_or("sounds is a list")).transpose()?.into_iter().flatten() {
        if let Some(name) = s.as_str() {
            entries.push(Entry::File(Sound::new(name.to_string())));
            continue;
        }
        let s = s.as_object().ok_or("Expected sound to be a JsonObject")?;
        let name = s.get("name").and_then(Value::as_str).ok_or("a sound has no name")?.to_string();
        let float =
            |k: &str| s.get(k).map(|v| v.as_f64().map(|f| f as f32).ok_or(format!("{k} is a number"))).transpose();
        let volume = float("volume")?.unwrap_or(1.0);
        let pitch = float("pitch")?.unwrap_or(1.0);
        let weight = s.get("weight").map(|v| v.as_i64().ok_or("weight is a number")).transpose()?.unwrap_or(1);
        if volume <= 0.0 || volume.is_nan() {
            return Err("Invalid volume".into());
        }
        if pitch <= 0.0 || pitch.is_nan() {
            return Err("Invalid pitch".into());
        }
        if weight <= 0 {
            return Err("Invalid weight".into());
        }
        let flag = |k: &str| s.get(k).map(|v| v.as_bool().ok_or(format!("{k} is a boolean"))).transpose();
        let stream = flag("stream")?.unwrap_or(false);
        let _preload = flag("preload")?;
        let attenuation = s.get("attenuation_distance").and_then(Value::as_i64).unwrap_or(16).max(0) as u32;
        let sound = Sound { name, volume, pitch, weight: weight.min(u32::MAX as i64) as u32, stream, attenuation };
        match s.get("type").and_then(Value::as_str).unwrap_or("file") {
            "file" => entries.push(Entry::File(sound)),
            "event" => entries.push(Entry::Event(sound)),
            t => return Err(format!("Invalid type {t}")),
        }
    }
    Ok((replace, subtitle, entries))
}

/// v1.13 Track 4: the weights one pick has added up, by event and depth.
/// Events naming events that name events would otherwise be added up again
/// for every path to them, which a pack can make take for ever.
type Weights = HashMap<(String, u8), u32>;

/// The registered events, by `namespace:path`.
#[derive(Clone, Debug, Default)]
pub struct Registry {
    pub events: HashMap<String, Registration>,
}

impl Registry {
    /// The built-in pack's events: every event with a vanilla weight.
    fn vanilla(&mut self) {
        for (event, weight) in super::fixture()["sound_weights"].as_object().into_iter().flatten() {
            let weight = weight.as_u64().unwrap_or(1) as u32;
            let r = self.events.entry(format!("minecraft:{event}")).or_insert(Registration {
                subtitle: None,
                vanilla: true,
                entries: Vec::new(),
            });
            r.entries.push(Entry::Vanilla { weight });
        }
    }

    /// `Preparations.handleRegistration`; a file entry whose `.ogg` no pack
    /// holds is left out (`validateSoundResource`).
    fn handle(
        &mut self,
        event: String,
        (replace, subtitle, entries): (bool, Option<String>, Vec<Entry>),
        stack: &Stack,
    ) {
        if replace || !self.events.contains_key(&event) {
            self.events.insert(event.clone(), Registration { subtitle, vanilla: false, entries: Vec::new() });
        }
        let r = self.events.get_mut(&event).expect("registered above");
        for e in entries {
            if let Entry::File(s) = &e
                && s.file().is_none_or(|(ns, path)| stack.get_pack_file(&ns, &path).is_none())
            {
                log::warn!("File {} does not exist, cannot add it to event {event}", s.name);
                continue;
            }
            r.entries.push(e);
        }
    }

    /// `WeighedSoundEvents.getWeight` (an event entry weighs the events it
    /// names, at most a few deep).
    pub fn weight(&self, event: &str) -> u32 {
        self.weight_at(event, 0, &mut Weights::new())
    }

    fn weight_at(&self, event: &str, depth: u8, known: &mut Weights) -> u32 {
        let Some(r) = self.events.get(event) else { return 0 };
        r.entries.iter().map(|e| self.entry_weight(e, depth, known)).fold(0u32, u32::saturating_add)
    }

    fn entry_weight(&self, e: &Entry, depth: u8, known: &mut Weights) -> u32 {
        match e {
            Entry::Vanilla { weight } => *weight,
            Entry::File(s) => s.weight,
            Entry::Event(s) if depth < 8 => {
                let key = (full(&s.name), depth + 1);
                if let Some(&weight) = known.get(&key) {
                    return weight;
                }
                let weight = self.weight_at(&key.0, depth + 1, known);
                known.insert(key, weight);
                weight
            }
            Entry::Event(_) => 0,
        }
    }

    /// `WeighedSoundEvents.getSound`: an entry picked by weight with
    /// `roll(total)` (`nextInt`), an event entry resolved to one of its
    /// event's, its volume and pitch multiplied in. `None` when nothing is
    /// registered or every weight is 0.
    pub fn pick(&self, event: &str, mut roll: impl FnMut(u32) -> u32) -> Option<Pick> {
        self.pick_at(event, &mut roll, 0, &mut Weights::new())
    }

    fn pick_at(&self, event: &str, roll: &mut impl FnMut(u32) -> u32, depth: u8, known: &mut Weights) -> Option<Pick> {
        let r = self.events.get(event)?;
        let total = self.weight_at(event, depth, known);
        if total == 0 {
            return None;
        }
        let mut at = roll(total) % total;
        for e in &r.entries {
            let w = self.entry_weight(e, depth, known);
            if at >= w {
                at -= w;
                continue;
            }
            return match e {
                Entry::Vanilla { .. } => Some(Pick::Vanilla { event: event.to_string(), volume: 1.0, pitch: 1.0 }),
                Entry::File(s) => Some(Pick::File(s.clone())),
                Entry::Event(s) => {
                    self.pick_at(&full(&s.name), roll, depth + 1, known).map(|p| p.scaled(s.volume, s.pitch))
                }
            };
        }
        None
    }
}

/// `id` with its namespace, `minecraft` when it has none.
pub fn full(id: &str) -> String {
    let (ns, path) = split(id);
    format!("{ns}:{path}")
}

/// What a play of an event plays.
#[derive(Clone, Debug, PartialEq)]
pub enum Pick {
    /// The game's own sound for `event`.
    Vanilla {
        event: String,
        volume: f32,
        pitch: f32,
    },
    File(Sound),
}

impl Pick {
    fn scaled(self, v: f32, p: f32) -> Pick {
        match self {
            Pick::Vanilla { event, volume, pitch } => Pick::Vanilla { event, volume: volume * v, pitch: pitch * p },
            Pick::File(mut s) => {
                s.volume *= v;
                s.pitch *= p;
                Pick::File(s)
            }
        }
    }
}

/// The selected packs' events.
pub fn load(stack: &Stack) -> Registry {
    let mut reg = Registry::default();
    for ns in stack.namespaces() {
        for found in stack.stack(&ns, "sounds.json") {
            match found {
                Found::Vanilla => {
                    if ns == "minecraft" {
                        reg.vanilla();
                    }
                }
                Found::Pack { id, bytes } => {
                    let parsed = serde_json::from_slice::<Value>(&bytes).map_err(|e| e.to_string()).and_then(|v| {
                        let obj = v.as_object().ok_or("sounds.json is an object")?;
                        obj.iter()
                            .map(|(k, v)| registration(v).map(|r| (k.clone(), r)))
                            .collect::<Result<Vec<_>, String>>()
                    });
                    match parsed {
                        Ok(regs) => {
                            for (event, r) in regs {
                                reg.handle(format!("{ns}:{event}"), r, stack);
                            }
                        }
                        Err(e) => log::warn!("Invalid sounds.json in resourcepack: '{id}': {e}"),
                    }
                }
            }
        }
    }
    reg
}

/// `stack`'s `.ogg` file for `sound`.
pub fn file_bytes(stack: &Stack, sound: &Sound) -> Option<Vec<u8>> {
    let (ns, path) = sound.file()?;
    stack.get_pack_file(&ns, &path)
}

/// Decodes an Ogg Vorbis file to mono samples at `rate` Hz (channels
/// averaged, resampled linearly), at most
/// `max_seconds` long (see [`frame_limit`](super::ogg::frame_limit)).
#[cfg(feature = "client")]
pub fn decode_ogg(bytes: &[u8], rate: u32, max_seconds: f32) -> Result<Vec<f32>, String> {
    let mut reader = super::ogg::open_reader(bytes)?;
    let channels = usize::from(reader.ident_hdr.audio_channels.max(1));
    let source_rate = reader.ident_hdr.audio_sample_rate;
    let limit = super::ogg::frame_limit(max_seconds, source_rate);
    let mut mono: Vec<f32> = Vec::new();
    while let Some(packet) = reader.read_dec_packet_itl().map_err(|e| e.to_string())? {
        for frame in packet.chunks_exact(channels) {
            mono.push(frame.iter().map(|&s| f32::from(s) / 32768.0).sum::<f32>() / channels as f32);
        }
        if mono.len() > limit {
            mono.truncate(limit);
            break;
        }
    }
    if source_rate == rate || mono.len() < 2 {
        return Ok(mono);
    }
    let step = source_rate as f64 / rate as f64;
    let n = ((mono.len() - 1) as f64 / step) as usize + 1;
    Ok((0..n)
        .map(|i| {
            let p = i as f64 * step;
            let j = p as usize;
            let f = (p - j as f64) as f32;
            let a = mono[j];
            let b = *mono.get(j + 1).unwrap_or(&a);
            a + (b - a) * f
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entries_parse_and_validate() {
        let (replace, subtitle, e) = registration(&serde_json::json!({
            "replace": true, "subtitle": "subtitles.x",
            "sounds": ["a:b", {"name": "c", "volume": 0.5, "pitch": 2, "weight": 3, "attenuation_distance": 8},
                       {"name": "block.stone.break", "type": "event"}]
        }))
        .unwrap();
        assert!(replace && subtitle.as_deref() == Some("subtitles.x"));
        assert_eq!(e.len(), 3);
        assert!(matches!(&e[1], Entry::File(s) if s.weight == 3 && s.attenuation == 8 && s.volume == 0.5));
        assert!(matches!(&e[2], Entry::Event(_)));
        for bad in [
            serde_json::json!({"sounds": [{"name": "x", "weight": 0}]}),
            serde_json::json!({"sounds": [{"name": "x", "volume": 0}]}),
            serde_json::json!({"sounds": [{"name": "x", "type": "music"}]}),
            serde_json::json!([]),
        ] {
            assert!(registration(&bad).is_err(), "{bad}");
        }
        assert_eq!(Sound::new("dig/stone1".into()).file(), Some(("minecraft".into(), "sounds/dig/stone1.ogg".into())));
        assert_eq!(Sound::new("x:../up".into()).file(), None);
    }

    #[test]
    fn picks_follow_the_weights() {
        let mut reg = Registry::default();
        let file = |w| Entry::File(Sound { weight: w, ..Sound::new("p:a".into()) });
        reg.events.insert(
            "minecraft:e".into(),
            Registration { subtitle: None, vanilla: false, entries: vec![Entry::Vanilla { weight: 4 }, file(1)] },
        );
        assert_eq!(reg.weight("minecraft:e"), 5);
        assert!(matches!(reg.pick("minecraft:e", |_| 3), Some(Pick::Vanilla { .. })));
        assert!(matches!(reg.pick("minecraft:e", |_| 4), Some(Pick::File(_))));
        reg.events.insert(
            "minecraft:f".into(),
            Registration {
                subtitle: None,
                vanilla: false,
                entries: vec![Entry::Event(Sound { volume: 0.5, ..Sound::new("e".into()) })],
            },
        );
        assert_eq!(reg.weight("minecraft:f"), 5);
        assert_eq!(
            reg.pick("minecraft:f", |_| 0),
            Some(Pick::Vanilla { event: "minecraft:e".into(), volume: 0.5, pitch: 1.0 })
        );
    }

    /// v1.13 Track 4: a pack whose events each name the next many times
    /// over has more paths than could ever be walked; each event is added
    /// up once at each depth. An event that names itself ends too.
    #[test]
    fn events_naming_events_are_weighed_once() {
        let mut reg = Registry::default();
        let event = |name: String, times| Registration {
            subtitle: None,
            vanilla: false,
            entries: vec![Entry::Event(Sound::new(name)); times],
        };
        for i in 0..8 {
            reg.events.insert(format!("p:e{i}"), event(format!("p:e{}", i + 1), 200));
        }
        reg.events.insert(
            "p:e8".into(),
            Registration { subtitle: None, vanilla: false, entries: vec![Entry::File(Sound::new("p:a".into()))] },
        );
        assert_eq!(reg.weight("p:e7"), 200);
        assert_eq!(reg.weight("p:e6"), 40_000);
        assert_eq!(reg.weight("p:e0"), u32::MAX, "200 to the 8th, kept within the number");
        assert!(matches!(reg.pick("p:e0", |n| n - 1), Some(Pick::File(_))));
        reg.events.insert("p:self".into(), event("p:self".into(), 200));
        assert_eq!((reg.weight("p:self"), reg.pick("p:self", |_| 0)), (0, None));
    }
}
