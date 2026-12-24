//! Client-only dimension sounds. These belong to the listener, so they
//! never enter the host's LAN sound tap or the world's entity loops.

use glam::{DVec3, IVec3};

use super::instances::{Instance, Kind};
use super::{Audio, Sound, SoundSource, World, pack};
use crate::world::{nether_biome::NetherBiome, terrain::Dimension};

/// The existing sound bank has no separate recordings for these Java
/// events. Reuse VoxelCraft's original ambient voices. Other names go
/// through the usual sound registry.
pub(super) fn fallback(event: &str) -> Option<Sound> {
    if event == "ambient.cave" {
        return Some(Sound::Cave);
    }
    let (name, kind) = event.strip_prefix("ambient.")?.split_once('.')?;
    let biome = NetherBiome::from_name(name)?;
    match kind {
        "loop" if matches!(biome, NetherBiome::SoulSandValley | NetherBiome::WarpedForest) => Some(Sound::Wind),
        "loop" | "mood" => Some(Sound::Cave),
        "additions" => Some(Sound::Drip),
        _ => None,
    }
}

#[derive(Default)]
pub(super) struct State {
    dimension: Option<Dimension>,
    listener: Option<crate::entity::PlayerId>,
    mood: f32,
    event: Option<&'static str>,
    active: Option<Sound>,
    fading: Vec<(Sound, u8)>,
}

const FADE: u8 = 40;

impl State {
    /// The same loop resumes its fade if the listener crosses back. At
    /// most one new loop can enter per tick, and it fades for 40 ticks.
    fn loops(&mut self, event: Option<&'static str>, eye: DVec3, wanted: &mut Vec<Instance>) {
        if self.event != event {
            self.event = event;
            self.active = event.and_then(|id| pack::own(&voxelcraft::resource_pack::sounds::full(id)));
            if let Some(sound) = self.active
                && !self.fading.iter().any(|&(s, _)| s == sound)
            {
                self.fading.push((sound, 0));
            }
        }
        self.fading.retain_mut(|(sound, fade)| {
            *fade = if Some(*sound) == self.active { (*fade + 1).min(FADE) } else { fade.saturating_sub(1) };
            if *fade == 0 {
                return false;
            }
            let gain = f32::from(*fade) / f32::from(FADE);
            let mut instance = Instance::looping(
                self.dimension.unwrap_or_default(),
                Kind::Ambience,
                sound.key() as u64,
                *sound,
                eye,
                gain,
                1.0,
            );
            instance.source = SoundSource::Ambient;
            instance.linear = false;
            // Two listeners sharing a biome hear one loop in the common
            // mix. Keep the louder of their two fades when they separate.
            if let Some(old) = wanted.iter_mut().find(|i| i.id == instance.id) {
                if instance.volume > old.volume {
                    *old = instance;
                }
            } else {
                wanted.push(instance);
            }
            true
        });
    }

    /// BiomeAmbientSoundsHandler samples one nearby cell each tick.
    /// Daylight drains the accumulated mood, as does block light above 1.
    fn mood_tick(&mut self, sky: u8, block: u8, delay: u32) -> bool {
        if sky > 0 {
            self.mood -= f32::from(sky) / 15.0 * 0.001;
        } else {
            self.mood += (1.0 - f32::from(block)) / delay as f32;
        }
        self.mood = self.mood.max(0.0);
        if self.mood < 1.0 {
            return false;
        }
        self.mood = 0.0;
        true
    }
}

fn sound_position(eye: DVec3, cell: IVec3, offset: f64) -> DVec3 {
    let center = cell.as_dvec3() + DVec3::splat(0.5);
    center + (center - eye).normalize_or_zero() * offset
}

impl Audio {
    /// Once per client tick, alongside the other looping sound instances.
    pub fn dimension_ambience(
        &mut self,
        slot: usize,
        listener: crate::entity::PlayerId,
        eye: DVec3,
        world: &World,
        wanted: &mut Vec<Instance>,
    ) {
        let dimension = world.generator.dimension;
        if self.suppressed || !self.listens_to(dimension) {
            return;
        }
        let state = &mut self.dimension_ambience[slot];
        if state.dimension != Some(dimension) || state.listener != Some(listener) {
            *state = State { dimension: Some(dimension), listener: Some(listener), ..State::default() };
        }
        if !matches!(dimension, Dimension::Custom(_)) {
            return;
        }
        let old = std::mem::replace(&mut self.level, dimension);
        self.ambient_events(slot, eye, world, wanted);
        self.level = old;
    }

    fn ambient_events(&mut self, slot: usize, eye: DVec3, world: &World, wanted: &mut Vec<Instance>) {
        let dimension = world.generator.dimension;
        let cell = eye.floor().as_ivec3();
        let biome = NetherBiome::from_name(world.biome_name_at(cell));
        let sounds = dimension.visuals().ambient_sounds.in_biome(biome);
        self.dimension_ambience[slot].loops(sounds.loop_event.as_deref(), eye, wanted);
        for (event, chance) in &sounds.additions {
            if f64::from(self.rng.f32()) < *chance {
                self.play_named(SoundSource::Ambient, event, None, 1.0, 1.0);
            }
        }
        let Some(mood) = &sounds.mood else { return };
        let span = (mood.extent * 2 + 1) as u32;
        let mut offset = || (self.rng.next_u32() % span) as i32 - mood.extent;
        let p = cell.saturating_add(IVec3::new(offset(), offset(), offset()));
        // Missing lighting data while a column streams in says nothing
        // about the darkness of the cave.
        if !world.is_loaded(p) {
            return;
        }
        let Some(sky) = world.sky_light(p) else { return };
        if self.dimension_ambience[slot].mood_tick(sky, world.block_light(p), mood.tick_delay) {
            let pos = sound_position(eye, p, mood.offset);
            self.play_named(SoundSource::Ambient, &mood.sound, Some(pos), 1.0, 1.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changing_biomes_fades_local_loops_in_both_directions() {
        let mut state = State::default();
        let mut wanted = Vec::new();
        let mut tick = |event| {
            wanted.clear();
            state.loops(event, DVec3::Y, &mut wanted);
            wanted
                .iter()
                .map(|w| {
                    assert_eq!(w.source, SoundSource::Ambient);
                    assert!(!w.linear && w.looping);
                    (w.sound, (w.volume * 40.0).round() as u8)
                })
                .collect::<Vec<_>>()
        };
        let a = Some("ambient.nether_wastes.loop");
        let b = Some("ambient.soul_sand_valley.loop");
        for i in 1..=40 {
            assert_eq!(tick(a), [(Sound::Cave, i)]);
        }
        assert_eq!(tick(b), [(Sound::Cave, 39), (Sound::Wind, 1)]);
        assert_eq!(tick(a), [(Sound::Cave, 40)]);
        for _ in 0..39 {
            assert!(!tick(None).is_empty());
        }
        assert!(tick(None).is_empty());
    }

    #[test]
    fn listeners_fade_independently_but_share_the_mix_in_one_level() {
        use crate::entity::PlayerId;
        use crate::player::Player;
        use crate::world::{custom_dimension::Registry, terrain::Generator, world_type::WorldKind};
        use serde_json::json;
        use std::sync::Arc;

        let mut ty: serde_json::Value = serde_json::from_str(include_str!(
            "../../examples/mods/high_meadow/data/high_meadow/dimension_type/moonrise.json"
        ))
        .unwrap();
        ty["attributes"]["audio/ambient_sounds"] = json!({
            "loop":"ambient.cave",
            "mood":{"sound":"ambient.cave","tick_delay":8,"block_search_extent":0,"offset":2}
        });
        let level = json!({"type":ty, "generator":WorldKind::Flat(Default::default()).to_json()});
        let levels = Registry::from_text(&json!({"a:one":level,"b:two":level}).to_string()).unwrap();
        let [a, b] = [levels.custom()[0], levels.custom()[1]];
        let make = |d| World::new_headless(Arc::new(Generator::new(1).sibling(d)), Default::default(), 2);
        let (first, second) = (make(a), make(b));
        let mut audio = Audio::silent();
        let player = Player::new(DVec3::Y * 64.0);
        let eye = player.eye();
        audio.listen([(a, &player), (b, &player)]);
        audio.set_level(a);
        let mut wanted = Vec::new();
        for i in 1..=3 {
            wanted.clear();
            audio.dimension_ambience(0, PlayerId::HOST, eye, &first, &mut wanted);
            audio.dimension_ambience(1, PlayerId(1), eye, &second, &mut wanted);
            assert_eq!(audio.level, a);
            assert_eq!(audio.dimension_ambience[0].mood, 0.0, "unloaded cells are not darkness");
            assert_eq!(wanted.len(), 2);
            assert_eq!((wanted[0].id.0, wanted[1].id.0), (a, b));
            assert!(wanted.iter().all(|v| v.volume == i as f32 / 40.0));
        }
        audio.listen([(a, &player), (a, &player)]);
        wanted.clear();
        audio.dimension_ambience(0, PlayerId::HOST, eye, &first, &mut wanted);
        audio.dimension_ambience(1, PlayerId(1), eye, &first, &mut wanted);
        assert_eq!(wanted.len(), 1);
        assert_eq!(wanted[0].volume, 4.0 / 40.0);
        audio.listen([(a, &player)]);
        assert_eq!(audio.dimension_ambience[1].dimension, None);
    }

    #[test]
    fn lights_reset_the_mood_and_offset_extends_away_from_the_listener() {
        let mut state = State::default();
        assert!(!state.mood_tick(0, 0, 2));
        assert!(!state.mood_tick(15, 0, 2));
        assert!(!state.mood_tick(0, 0, 2));
        assert!(!state.mood_tick(0, 15, 2));
        assert_eq!(state.mood, 0.0);
        assert!(!state.mood_tick(0, 0, 2));
        assert!(state.mood_tick(0, 0, 2));
        assert_eq!(state.mood, 0.0);
        let eye = DVec3::splat(0.5);
        assert_eq!(sound_position(eye, IVec3::X, 2.0), eye + DVec3::X * 3.0);
        assert_eq!(sound_position(eye, IVec3::ZERO, 2.0), eye);
    }
}
