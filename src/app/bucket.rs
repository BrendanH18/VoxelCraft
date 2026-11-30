//! Client presentation for shared bucket and bottle actions.
use crate::audio::{Audio, SoundSource, sounds::Sound};
use glam::DVec3;
use crate::world::block::Block;
use voxelcraft::survival_items::bucket::Effect;

/// v1.0 second gap round R16: each Java event's own sound. A pickup is
/// `player.playSound`, at the player (`who`) in `PLAYERS`; pouring plays at
/// the block in `BLOCKS`, a creature's bucket in `NEUTRAL`.
pub(super) fn feedback(audio: &mut Audio, effect: Effect, who: DVec3) {
    use voxelcraft::event_cues::Cue as C;
    let snow = |fluid: Block| fluid == crate::world::scaffolding::POWDER_SNOW;
    let centre = |at: glam::IVec3| Some(at.as_dvec3() + DVec3::splat(0.5));
    match effect {
        Effect::Filled { fluid, .. } => {
            let cue = if fluid.is_lava() {
                C::BucketFillLava
            } else if snow(fluid) {
                C::BucketFillPowderSnow
            } else {
                C::BucketFill
            };
            audio.play_event(cue, Some(who), Some(SoundSource::Players));
        }
        Effect::Poured { at, fluid } => {
            let cue = if fluid.is_lava() {
                C::BucketEmptyLava
            } else if snow(fluid) {
                C::BucketEmptyPowderSnow
            } else {
                C::BucketEmpty
            };
            audio.play_event(cue, centre(at), Some(SoundSource::Blocks));
        }
        Effect::Released { at, bucket } => {
            if bucket == crate::entity::sulfur_cube::BUCKET {
                let sound = Sound::SulfurCube(crate::entity::sulfur_cube::Cue::BucketEmpty);
                audio.play_in(SoundSource::Neutral, sound, centre(at), 1.0, (1.0, 1.0));
                return;
            }
            let cue = match bucket {
                crate::item::Item::AXOLOTL_BUCKET => C::BucketEmptyAxolotl,
                crate::item::Item::TADPOLE_BUCKET => C::BucketEmptyTadpole,
                _ => C::BucketEmptyFish,
            };
            audio.play_event(cue, centre(at), Some(SoundSource::Neutral));
        }
        // `BucketItem.emptyContents` in an ultrawarm dimension:
        // `FIRE_EXTINGUISH` at 0.5 and `2.6 + (r - r) × 0.8`.
        Effect::Evaporated { at } => {
            let pitch = 2.6 + (audio.spread(0.8) - 1.0);
            let sound = Sound::Building(crate::audio::building::Cue::FireExtinguish);
            audio.play_in(SoundSource::Blocks, sound, centre(at), 0.5, (pitch, pitch));
        }
        // `BottleItem.use`: `player`-relative, at the player, `NEUTRAL`.
        Effect::BottleFilled { .. } => audio.play_event(C::BottleFill, Some(who), Some(SoundSource::Neutral)),
        Effect::Creature => {}
    }
}
