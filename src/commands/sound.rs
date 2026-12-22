//! v1.13 Track 4: a sound event played by name, as `/playsound` plays it,
//! for the parts of the game that aren't a command (the mod host's
//! `effect.sound`). What a player's computer does with the name is
//! `Audio::play_named` in the app: a player whose game and resource packs
//! lack the event hears nothing.

use glam::DVec3;

use super::{Output, PlayedSound, SOUND_SOURCES, Server, Target};
use crate::entity::PlayerId;
use crate::world::terrain::Dimension;

/// The longest event id taken.
pub const MAX_ID: usize = 256;

/// A sound event to play, with `/playsound`'s arguments.
#[derive(Clone, Debug, PartialEq)]
pub struct NamedSound {
    /// Its id, `minecraft:` when it has no namespace.
    pub event: String,
    /// The category: its place in [`SOUND_SOURCES`].
    pub source: usize,
    /// 0 or more. Above 1 it carries farther, 16 blocks for each.
    pub volume: f32,
    /// 0 to 2; a player's game plays below 0.5 at 0.5.
    pub pitch: f32,
    /// 0 to 1: how loud a player too far away hears it, from two blocks
    /// away in its direction; at 0 such a player doesn't.
    pub min_volume: f32,
}

impl NamedSound {
    /// `event` in `source` at volume and pitch 1.
    pub fn new(event: &str, source: usize) -> Self {
        NamedSound { event: event.into(), source, volume: 1.0, pitch: 1.0, min_volume: 0.0 }
    }

    /// The id without `minecraft:`, or what is wrong with the sound.
    pub(crate) fn checked(&self) -> Result<String, String> {
        let id = self.event.strip_prefix("minecraft:").unwrap_or(&self.event);
        let (namespace, path) = crate::resource_pack::sounds::split(id);
        if id.len() > MAX_ID || !crate::resource_pack::stack::valid_location(namespace, path) {
            return Err("Invalid sound ID".into());
        }
        if self.source >= SOUND_SOURCES.len() {
            return Err("Unknown sound category".into());
        }
        let within = |v: f32, max: f32| (0.0..=max).contains(&v);
        if !within(self.volume, f32::MAX) || !within(self.pitch, 2.0) || !within(self.min_volume, 1.0) {
            return Err("Sound volume or pitch out of range".into());
        }
        Ok(id.to_owned())
    }
}

/// Where a player at `player` hears a sound at `pos` from, and how loud
/// (`PlaySoundCommand.playSound`); `None` when it is too far away.
pub(super) fn heard(player: DVec3, pos: DVec3, volume: f32, min: f32) -> Option<(DVec3, f32)> {
    // `SoundEvent.getRange` of a variable-range event.
    let range = 16.0 * f64::from(volume.max(1.0));
    let d = pos - player;
    if d.length_squared() <= range * range {
        return Some((pos, volume));
    }
    // Two blocks from the player, towards the sound.
    (min > 0.0).then(|| (player + d / d.length() * 2.0, min))
}

impl Server<'_> {
    /// Plays `sound` for `player`, or for everyone (`None`), at a place, or
    /// where each of them is (`None`). Returns how many heard it: at a
    /// place, those in its level and near enough.
    pub fn play_named(
        &mut self,
        player: Option<PlayerId>,
        at: Option<(Dimension, DVec3)>,
        sound: &NamedSound,
    ) -> Result<usize, String> {
        let id = sound.checked()?;
        if at.is_some_and(|(_, pos)| !pos.is_finite()) {
            return Err("Invalid sound position".into());
        }
        let mut count = 0;
        for i in 0..self.players.len() {
            let to = self.players[i].session.id;
            if player.is_some_and(|p| p != to) {
                continue;
            }
            let own = self.players[i].session.player.pos;
            let from = match at {
                None => Some((own, sound.volume)),
                Some((level, _)) if self.dimension_of(Target::Player(i)) != level => None,
                Some((_, pos)) => heard(own, pos, sound.volume, sound.min_volume),
            };
            let Some((pos, volume)) = from else { continue };
            let played = PlayedSound { sound: id.clone(), source: sound.source, pos, volume, pitch: sound.pitch };
            self.outputs.push(Output::Sound(to, played));
            count += 1;
        }
        Ok(count)
    }

    /// Stops, for `player` or for everyone (`None`), the sounds of a
    /// category ([`SOUND_SOURCES`]' place) and of an event, or all of them.
    pub fn stop_named(&mut self, player: Option<PlayerId>, source: Option<usize>, event: Option<&str>) {
        // Nothing with such a name can be playing.
        if event.is_some_and(|e| e.len() > MAX_ID) || source.is_some_and(|s| s >= SOUND_SOURCES.len()) {
            return;
        }
        for p in &self.players {
            if player.is_none_or(|id| id == p.session.id) {
                self.outputs.push(Output::StopSound(p.session.id, source, event.map(str::to_owned)));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sound_is_heard_from_its_place_or_two_blocks_away() {
        let me = DVec3::new(0.0, 64.0, 0.0);
        let at = |x: f64| DVec3::new(x, 64.0, 0.0);
        assert_eq!(heard(me, at(16.0), 1.0, 0.0), Some((at(16.0), 1.0)));
        assert_eq!(heard(me, at(17.0), 1.0, 0.0), None);
        assert_eq!(heard(me, at(17.0), 2.0, 0.0), Some((at(17.0), 2.0)));
        assert_eq!(heard(me, at(17.0), 0.1, 0.25), Some((at(2.0), 0.25)));
        assert_eq!(heard(me, me, 0.0, 0.0), Some((me, 0.0)));
    }

    #[test]
    fn hostile_sounds_are_refused() {
        let ok = NamedSound::new("mypack:boss/roar", 5);
        assert_eq!(ok.checked().as_deref(), Ok("mypack:boss/roar"));
        assert_eq!(NamedSound::new("minecraft:block.bell.use", 0).checked().as_deref(), Ok("block.bell.use"));
        for event in ["", ":", "a:", ":b", "a:b:c", "A", "a b", "a:../b", "a\u{0}", &"x".repeat(MAX_ID + 1)] {
            assert!(NamedSound::new(event, 0).checked().is_err(), "{event:?}");
        }
        for bad in [
            NamedSound { source: SOUND_SOURCES.len(), ..ok.clone() },
            NamedSound { source: usize::MAX, ..ok.clone() },
            NamedSound { volume: -1.0, ..ok.clone() },
            NamedSound { volume: f32::NAN, ..ok.clone() },
            NamedSound { volume: f32::INFINITY, ..ok.clone() },
            NamedSound { pitch: 2.5, ..ok.clone() },
            NamedSound { pitch: f32::NAN, ..ok.clone() },
            NamedSound { min_volume: 1.5, ..ok.clone() },
        ] {
            assert!(bad.checked().is_err(), "{bad:?}");
        }
    }
}
