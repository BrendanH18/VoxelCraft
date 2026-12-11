//! Music & Sound Options: Java's `SoundOptionsScreen`. Master Volume
//! across the full width, then a slider for every other sound category, two
//! to a row in Java's order.
//!
//! v0.18 Track 9: Closed Captions sits where Java's does, after the output
//! device, alone in its row. v1.0 final F6 adds Java's Narrator/Voice slider
//! between Ambient/Environment and UI (`soundCategory_voice`; only Java's
//! narrator plays in it, and VoxelCraft has none). v1.0 R17b adds Java's
//! output Device across the full width before it (`soundDevice`: System
//! Default, then each output device; a press moves to the next, as
//! `CycleButton` does). v1.10 Track 2 adds Directional Audio beside Closed
//! Captions, as Java 26.4's `SoundOptionsScreen` pairs them
//! (`directionalAudio`; the mixer's binaural cues stand in for OpenAL's
//! HRTF). Left out: Music Frequency and the Now Playing toast.

use super::{OptionsHost, change, close, percent_label};
use crate::app::gui::{OptionList, Rect, Screen, Size, Step, Widget, on_off};
use crate::app::settings::SoundDevice;
use crate::audio::SoundSource;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in crate::app) enum Id {
    Volume(SoundSource),
    Voice,
    Device,
    Subtitles,
    Directional,
    Done,
}

/// v1.10 Track 2: `options.directionalAudio.on.tooltip` and `.off.tooltip`
/// (Java's tooltip follows the value).
pub(in crate::app) fn directional_tooltip(on: bool) -> &'static str {
    if on {
        "Uses HRTF-based directional audio to improve the simulation of 3D sound. Requires HRTF-compatible audio \
         hardware, and is best experienced with headphones."
    } else {
        "Classic stereo sound."
    }
}

/// `options.audioDevice` with its value: `options.audioDevice.default`
/// for the empty name.
pub(in crate::app) fn device_label(name: &str) -> String {
    format!("Device: {}", if name.is_empty() { "System Default" } else { name })
}

/// The device after `current` in Java's list (System Default, then each
/// device), back to System Default after the last; a device no longer
/// there goes to System Default.
pub(in crate::app) fn next_device(current: &str, devices: &[String]) -> String {
    let values: Vec<&str> = std::iter::once("").chain(devices.iter().map(String::as_str)).collect();
    let next = values.iter().position(|&v| v == current).map_or(0, |i| (i + 1) % values.len());
    values[next].to_string()
}

pub(in crate::app) struct MusicAndSounds;

impl<H: OptionsHost> Screen<H> for MusicAndSounds {
    type Id = Id;

    fn title(&self, _: &H) -> String {
        "Music & Sound Options".into()
    }

    fn list(&self, _: &H, size: Size) -> Option<Rect> {
        Some(OptionList::<Id>::rect(size))
    }

    fn widgets(&self, host: &H, size: Size) -> Vec<Widget<Id>> {
        let s = host.settings();
        let slider = |source: SoundSource| {
            let v = s.sound_volume(source);
            Widget::slider(Id::Volume(source), [0.0; 4], percent_label(source.label(), v), v, 100)
        };
        let mut list = OptionList::new(size);
        list.wide(slider(SoundSource::Master));
        // Java's `SoundSource` order puts Voice before UI.
        let mut others: Vec<_> = SoundSource::ALL[1..].iter().map(|&source| slider(source)).collect();
        let voice = s.voice_volume;
        others.insert(
            others.len() - 1,
            Widget::slider(Id::Voice, [0.0; 4], percent_label("Narrator/Voice", voice), voice, 100),
        );
        list.pairs(others);
        list.wide(Widget::button(Id::Device, [0.0; 4], device_label(s.sound_device.name())));
        list.pair(
            Widget::button(Id::Subtitles, [0.0; 4], format!("Closed Captions: {}", on_off(s.show_subtitles)))
                .tooltip("Enables captions for sounds played in the game."),
            Some(
                Widget::button(
                    Id::Directional,
                    [0.0; 4],
                    format!("Directional Audio: {}", on_off(s.directional_audio)),
                )
                .tooltip(directional_tooltip(s.directional_audio)),
            ),
        );
        list.done(Widget::button(Id::Done, [0.0; 4], "Done"), size)
    }

    fn activate(&mut self, host: &mut H, id: Id) -> Step<H> {
        match id {
            Id::Done => close(host),
            Id::Subtitles => {
                change(host, |s| s.show_subtitles = !s.show_subtitles);
                Step::Stay
            }
            // Java reloads the sound engine with HRTF on or off; the mixer
            // switches at its next block (`apply_settings`).
            Id::Directional => {
                change(host, |s| s.directional_audio = !s.directional_audio);
                Step::Stay
            }
            Id::Device => {
                let next = next_device(host.settings().sound_device.name(), &host.sound_devices());
                change(host, |s| s.sound_device = SoundDevice::new(&next));
                Step::Stay
            }
            Id::Volume(_) | Id::Voice => Step::Stay,
        }
    }

    fn slide(&mut self, host: &mut H, id: Id, t: f32) {
        let t = (t * 100.0).round() / 100.0;
        match id {
            Id::Volume(source) => change(host, |s| s.set_sound_volume(source, t)),
            Id::Voice => change(host, |s| s.voice_volume = t),
            _ => {}
        }
    }

    fn back(&mut self, host: &mut H) -> Step<H> {
        close(host)
    }
}
