//! Grazing, nesting and goat ramming run only for loaded living animals.
use super::*;
use crate::world::{block::Block, overworld_blocks as ob};

impl Entities {
    pub(crate) fn tick_animal_lifecycle<W: MobWorld + ?Sized>(
        &mut self,
        dt: f32,
        w: &W,
        ctx: &Ctx,
        events: &mut Vec<EntityEvent>,
    ) {
        for i in 0..self.mobs.len() {
            let m = &mut self.mobs[i];
            if !m.alive() || !w.entity_ticking(m.pos.floor().as_ivec3()) {
                continue;
            }
            let cell = m.pos.floor().as_ivec3();
            // `TurtleEggBlock.stepOn`'s 1/100 roll a tick; v1.2 Track 7
            // (PLY-03d): `canDestroyEgg` spares turtles and bats and lets
            // other mobs break eggs only under `mobGriefing`.
            if m.kind != MobKind::Turtle
                && m.kind != MobKind::Bat
                && self.villager_griefing
                && m.on_ground
                && let Some(b) = w.block(cell)
                && let Some(count) = ob::egg_count(b)
                && self.rng.chance(dt * 0.2)
            {
                events.push(EntityEvent::AnimalBlock {
                    cell,
                    from: b,
                    to: if count > 1 {
                        ob::turtle_eggs_stage(count - 1, ob::egg_stage(b).unwrap_or(0))
                    } else {
                        Block::AIR
                    },
                    by: None,
                });
            }
            // v1.2 Track 7 (PLY-03d): `SnowGolem.aiStep`: under `mobGriefing`
            // a layer of snow in each air cell a quarter block either way of
            // it at its feet, where snow can stand, posting `block_place`
            // from the golem.
            if m.kind == MobKind::SnowGolem && self.villager_griefing {
                let layer = ob::snow_layer(1);
                for i in 0..4 {
                    let x = (m.pos.x + f64::from((i % 2 * 2 - 1) as f32 * 0.25)).floor() as i32;
                    let z = (m.pos.z + f64::from((i / 2 % 2 * 2 - 1) as f32 * 0.25)).floor() as i32;
                    let at = IVec3::new(x, m.pos.y.floor() as i32, z);
                    let below = w.block(at - IVec3::Y).unwrap_or(Block::AIR);
                    if w.block(at) == Some(Block::AIR) && ob::can_stay_on(layer, below) == Some(true) {
                        events.push(EntityEvent::AnimalBlock {
                            cell: at,
                            from: Block::AIR,
                            to: layer,
                            by: Some(m.uid),
                        });
                    }
                }
            }
            let Some(a) = m.animal.as_mut() else { continue };
            // R10: `EatBlockGoal` starts in the sheep's goal selector
            // (`mob::registered`); its meal runs here.
            if m.kind == MobKind::Sheep && a.grazing > 0.0 {
                // `EatBlockGoal.tick`: the meal lands when 4 of its 40
                // ticks are left (`eatAnimationTick == adjustedTickDelay(4)`),
                // and the sheep stands until the animation ends.
                let before = a.grazing;
                a.grazing = (a.grazing - dt).max(0.0);
                if before > EAT_AT && a.grazing <= EAT_AT {
                    // R10: `#edible_for_sheep` (short grass, short and
                    // tall dry grass, fern) is destroyed; this game's tall
                    // dry grass has a top half, which goes with it.
                    let feet = w.block(cell);
                    let target = if crate::entity::mob::registered::edible_for_sheep(feet) {
                        let from = feet.unwrap_or(Block::AIR);
                        let top = cell + IVec3::Y;
                        if from == crate::world::biome_plants::TALL_DRY_GRASS
                            && w.block(top) == Some(crate::world::biome_plants::TALL_DRY_GRASS_TOP)
                            && self.villager_griefing
                        {
                            events.push(EntityEvent::AnimalBlock {
                                cell: top,
                                from: crate::world::biome_plants::TALL_DRY_GRASS_TOP,
                                to: Block::AIR,
                                by: None,
                            });
                        }
                        Some((cell, from, Block::AIR))
                    } else if w.block(cell - IVec3::Y) == Some(Block::GRASS) {
                        Some((cell - IVec3::Y, Block::GRASS, Block::DIRT))
                    } else {
                        None
                    };
                    if let Some((cell, from, to)) = target {
                        if self.villager_griefing {
                            events.push(EntityEvent::AnimalBlock { cell, from, to, by: None });
                        }
                        // `Mob.ate` from `EatBlockGoal`, griefing or not.
                        events.push(EntityEvent::Vibration {
                            pos: m.pos,
                            event: crate::world::vibration::GameEvent::Eat,
                            source: crate::world::vibration::EventSource::mob(m.uid),
                        });
                        m.sheared = false;
                        if m.age < 0 {
                            m.age = (m.age + 1200).min(0);
                            m.baby = m.age < 0;
                        }
                    }
                }
            }
            if m.kind == MobKind::Goat {
                // v1.13 Track 3: a goat a mod steers doesn't ram.
                if !m.steered() {
                    self.tick_goat_ram(i, dt, w, ctx, events);
                }
                let m = &mut self.mobs[i];
                let a = m.animal.as_mut().unwrap();
                // v1.0 gap Track 2g: `CountDownCooldownTicks` on
                // `LONG_JUMP_COOLDOWN_TICKS`, then the `LONG_JUMP` activity
                // (`LongJumpToRandomPos`, `LongJumpMidJump`) while it isn't
                // tempted, breeding, walking or ramming.
                a.jump_cooldown = (a.jump_cooldown - dt).max(0.0);
                let allowed = a.love == 0.0
                    && a.ram.is_none()
                    && m.goals.running.is_none()
                    && m.ai != crate::entity::mob::Ai::Panic;
                let screaming = a.screaming;
                let cue = match m.goat_long_jump(w, &mut self.rng, allowed) {
                    super::long_jump::Jumped::Launched if screaming => Some(super::long_jump::Cue::ScreamingLongJump),
                    super::long_jump::Jumped::Launched => Some(super::long_jump::Cue::LongJump),
                    super::long_jump::Jumped::Landed => Some(super::long_jump::Cue::Step),
                    super::long_jump::Jumped::None => None,
                };
                if let Some(cue) = cue {
                    events.push(EntityEvent::Sound { sound: super::super::MobSound::Goat(cue), pos: m.pos });
                }
            }
        }
    }
}
/// Seconds of `EatBlockGoal`'s 2-second animation left when the grass goes.
const EAT_AT: f32 = 0.2;
