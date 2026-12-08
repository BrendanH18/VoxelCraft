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
            let Some(a) = m.animal.as_mut() else { continue };
            use super::super::MobSound;
            use crate::event_cues::Cue as C;
            if m.kind == MobKind::Goat {
                a.ram_cooldown = (a.ram_cooldown - dt).max(0.0);
                // v1.0 gap Track 2g: `CountDownCooldownTicks` on
                // `LONG_JUMP_COOLDOWN_TICKS`, then the `LONG_JUMP` activity
                // (`LongJumpToRandomPos`, `LongJumpMidJump`) while it isn't
                // tempted, breeding, walking or ramming.
                a.jump_cooldown = (a.jump_cooldown - dt).max(0.0);
                let allowed = a.love == 0.0
                    && a.ramming == 0.0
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
                let baby = m.is_baby();
                let Some(a) = m.animal.as_mut() else { continue };
                if a.ramming > 0.0 {
                    a.ramming = (a.ramming - dt).max(0.0);
                    a.ram_prepare = (a.ram_prepare - dt).max(0.0);
                    if a.ram_prepare == 0.0
                        && let Some(goal) = a.ram_goal
                    {
                        let dir = ((goal - m.pos) * DVec3::new(1.0, 0.0, 1.0)).normalize_or(DVec3::X);
                        let ahead = (m.pos + dir * 0.8 + DVec3::Y * 0.5).floor().as_ivec3();
                        if w.block(ahead).is_some_and(Block::is_solid) {
                            // `RamTarget.hasRammedHornBreakingBlock`: the block
                            // ahead or the one above it; `Goat.dropHorn`: only
                            // adults, at the body with (±0.2, 0.3..0.7, ±0.2)
                            // a tick.
                            let snaps = w.block(ahead).is_some_and(horn_breaks_on)
                                || w.block(ahead + glam::IVec3::Y).is_some_and(horn_breaks_on);
                            // R16c: `RamTarget.tick`'s impact (1, 1), and the horn
                            // breaking off when one drops.
                            let impact = if a.screaming { C::GoatScreamingRamImpact } else { C::GoatRamImpact };
                            events.push(EntityEvent::Sound { sound: MobSound::Event(impact), pos: m.pos });
                            if a.horns > 0 && snaps && !baby {
                                events
                                    .push(EntityEvent::Sound { sound: MobSound::Event(C::GoatHornBreak), pos: m.pos });
                                a.horns -= 1;
                                let item = Item(Item::GOAT_HORN.0 + a.horn_kind as u16);
                                let r =
                                    |rng: &mut super::super::Rng, lo: f32, hi: f32| f64::from(rng.range(lo, hi)) * 20.0;
                                let vel = DVec3::new(
                                    r(&mut self.rng, -0.2, 0.2),
                                    r(&mut self.rng, 0.3, 0.7),
                                    r(&mut self.rng, -0.2, 0.2),
                                );
                                self.items.push(super::super::item::ItemEntity::new(
                                    Stack::new(item, 1),
                                    m.pos,
                                    vel,
                                    0.5,
                                    &mut self.rng,
                                ));
                            }
                            a.ramming = 0.0;
                        } else if let Some(t) =
                            ctx.players.iter().find(|t| t.targetable && t.pos.distance_squared(m.pos) < 2.25)
                        {
                            events.push(EntityEvent::PlayerHit {
                                java: None,
                                player: t.id,
                                damage: 2.0,
                                knockback: (dir * 18.0 + DVec3::Y * 4.0).as_vec3(),
                                // v1.0 final F8: `noAggroMobAttack(goat)`.
                                cause: crate::simulation::damage::Cause::GOAT_RAM
                                    .by(Some(crate::entity::trident::Owner::Mob(m.uid))),
                            });
                            let impact = if a.screaming { C::GoatScreamingRamImpact } else { C::GoatRamImpact };
                            events.push(EntityEvent::Sound { sound: MobSound::Event(impact), pos: m.pos });
                            a.ramming = 0.0;
                        }
                    }
                    if a.ramming == 0.0 {
                        a.ram_goal = None;
                        a.ram_cooldown =
                            if a.screaming { self.rng.range(5.0, 15.0) } else { self.rng.range(30.0, 300.0) };
                    }
                } else if a.ram_cooldown == 0.0
                    && !m.baby
                    && a.love == 0.0
                    && let Some(t) = ctx
                        .players
                        .iter()
                        .filter(|t| t.targetable && (16.0..=256.0).contains(&t.pos.distance_squared(m.pos)))
                        .min_by(|a, b| a.pos.distance_squared(m.pos).total_cmp(&b.pos.distance_squared(m.pos)))
                {
                    if a.ram_goal.is_some_and(|p| p.distance_squared(t.pos) < 0.01) {
                        a.stationary += dt;
                    } else {
                        a.ram_goal = Some(t.pos);
                        a.stationary = 0.0;
                    }
                    if a.stationary >= 1.0 && super::super::mob::line_of_sight(w, m.pos + DVec3::Y, t.pos + DVec3::Y) {
                        a.ramming = 5.0;
                        a.ram_prepare = 1.0;
                        a.stationary = 0.0;
                        // R16c: `PrepareRamNearestTarget`'s prepare sound as the
                        // ram target is set (1, the voice pitch).
                        let cue = if a.screaming { C::GoatScreamingPrepareRam } else { C::GoatPrepareRam };
                        let sound = m.voice_cue(cue);
                        events.push(EntityEvent::Sound { sound, pos: m.pos });
                    }
                }
            }
        }
    }
}
/// Seconds of `EatBlockGoal`'s 2-second animation left when the grass goes.
const EAT_AT: f32 = 0.2;

/// `BlockTags.SNAPS_GOAT_HORN` (26.3): `#overworld_natural_logs` (the ten
/// overworld woods' logs, any axis), stone, packed ice and iron, coal,
/// copper and emerald ore (v1.0 final Track F4 added coal ore and left
/// out stripped logs and nether stems).
fn horn_breaks_on(b: Block) -> bool {
    if let Some(v) = crate::datapack::game_tags::block(crate::datapack::game_tags::BlockTag::SnapsGoatHorn, b) {
        return v;
    }
    let base = b.base();
    matches!(
        base,
        Block::STONE
            | Block::IRON_ORE
            | Block::COAL_ORE
            | Block::COPPER_ORE
            | Block::EMERALD_ORE
            | crate::world::gadgets::PACKED_ICE
    ) || crate::world::block::Wood::ALL.iter().any(|w| w.log().base() == base)
}
