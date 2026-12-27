//! v1.0 second gap round R16b: wolves' and cats' sound sets and the calls
//! Java 26.3 plays from them (`Wolf`, `Cat`, `WolfSoundVariant`,
//! `CatSoundVariant`): the wolf's growl, pant and whine (`getAmbientSound`),
//! its shake when it dries off (`Wolf.aiStep` and `tick`), the cat's stray
//! call, purr and purreow (`getAmbientSound`), its hiss at a swooping
//! phantom (`PhantomSweepAttackGoal.canContinueToUse`), its begging while
//! tempted (`Cat.tick`) and its eating (`playEatingSound`).
use super::animals::FarmVoice;
use super::{Entities, EntityEvent, Mob, MobKind, MobSound, MobWorld};
use crate::event_cues::{Cue, PetCall, PetSet};
use glam::DVec3;

impl FarmVoice {
    /// The wolf's or cat's sound set this variant names.
    pub fn pet_set(self) -> Option<PetSet> {
        Some(match self {
            FarmVoice::WolfPuglin => PetSet::WolfPuglin,
            FarmVoice::WolfSad => PetSet::WolfSad,
            FarmVoice::WolfAngry => PetSet::WolfAngry,
            FarmVoice::WolfGrumpy => PetSet::WolfGrumpy,
            FarmVoice::WolfBig => PetSet::WolfBig,
            FarmVoice::WolfCute => PetSet::WolfCute,
            FarmVoice::CatRoyal => PetSet::CatRoyal,
            _ => return None,
        })
    }
}

/// `Wolf.tick`'s shake: the animation runs from 0 to 2 in 0.05 steps.
pub const SHAKE_END: f32 = 2.0;

impl Mob {
    /// R16b: the sound set this wolf or cat speaks with (`getSoundSet`: a
    /// baby's set whatever its variant).
    pub fn pet_set(&self) -> Option<PetSet> {
        let variant = self.animal.as_ref().and_then(|a| a.sound_variant).and_then(FarmVoice::pet_set);
        match self.kind {
            MobKind::Wolf if self.is_baby() => Some(PetSet::BabyWolf),
            MobKind::Cat if self.is_baby() => Some(PetSet::BabyCat),
            MobKind::Wolf => Some(variant.unwrap_or(PetSet::Wolf)),
            MobKind::Cat => Some(variant.unwrap_or(PetSet::Cat)),
            _ => None,
        }
    }

    /// R16b: this wolf's or cat's `call`, if its set has one.
    pub fn pet_cue(&self, call: PetCall) -> Option<Cue> {
        Cue::of_pet(self.pet_set()?, call)
    }

    /// R16b: `Wolf.getAmbientSound` (an angry wolf growls; otherwise one
    /// call in three is a pant, or a whine from a tame wolf under 20
    /// health) and `Cat.getAmbientSound` (a stray's own call; a tame cat
    /// purrs in love, else one call in four is a purreow). `None` for the
    /// set's plain ambient call, which plays as the other mobs' do.
    pub(crate) fn pet_ambient(&mut self) -> Option<MobSound> {
        let call = match self.kind {
            MobKind::Wolf => {
                let angry = self.provoked > 0.0 || self.wolf_angry_mob().is_some();
                let tame = self.animal.as_ref().is_some_and(|a| a.owner.is_some());
                if angry {
                    PetCall::Growl
                } else if self.sound_roll(3) == 0 {
                    if tame && self.health < 20.0 { PetCall::Whine } else { PetCall::Pant }
                } else {
                    return None;
                }
            }
            MobKind::Cat => {
                let a = self.animal.as_ref()?;
                if a.owner.is_none() {
                    PetCall::StrayAmbient
                } else if a.love > 0.0 {
                    PetCall::Purr
                } else if self.sound_roll(4) == 0 {
                    PetCall::Purreow
                } else {
                    return None;
                }
            }
            // R16b: the state's own calls.
            _ if let Some(cue) = self.state_ambient() => return Some(self.voice_cue(cue)),
            // `Enderman.getAmbientSound`: screams while it is after a player.
            MobKind::Enderman if self.angry_player.is_some() => return Some(MobSound::Event(Cue::EndermanScream)),
            // `Parrot.getAmbient`: off Peaceful, one call in 1000 imitates
            // any of the mobs it knows (at the call's volume, 1).
            MobKind::Parrot => {
                if self.difficulty == crate::simulation::difficulty::Difficulty::Peaceful || self.sound_roll(1000) != 0
                {
                    return None;
                }
                let all: Vec<_> = imitations().collect();
                let pick = all[self.sound_roll(all.len() as u32) as usize];
                // `getPitch`: `(r - r) × 0.2 + 1`.
                let spread = self.sound_roll(1000) as i32 - self.sound_roll(1000) as i32;
                let pitch = (1000 + spread / 5) as u16;
                return Some(MobSound::EventWith(pick, 1000, pitch));
            }
            _ => return None,
        };
        self.pet_cue(call).map(MobSound::Event)
    }

    /// R16c: a piglin's call past its fighting, retreating, admiring and
    /// celebrating ones (`PiglinAi.getSoundForCurrentActivity`): jealous
    /// while it sees a player holding a loved item
    /// (`NEAREST_PLAYER_HOLDING_WANTED_ITEM`), else retreating near a
    /// repellent (`PiglinSpecificSensor.findNearestRepellent`: a
    /// `#piglin_repellents` block within 8 across and 4 up or down, a soul
    /// campfire only lit). The game's piglins don't flee repellents yet;
    /// this is only the call.
    pub(crate) fn piglin_mood<W: super::MobWorld + ?Sized>(&self, world: &W, ctx: &super::Ctx) -> Option<Cue> {
        if self.sees_loved_item_holder(world, ctx) {
            return Some(Cue::PiglinJealous);
        }
        let at = self.pos.floor().as_ivec3();
        for dy in -4..=4 {
            for dz in -8..=8 {
                for dx in -8..=8 {
                    let Some(b) = world.block(at + glam::IVec3::new(dx, dy, dz)) else { continue };
                    let lit = || crate::world::utilities::campfire_of(b).is_none_or(|c| c.lit);
                    let tagged =
                        crate::datapack::game_tags::block(crate::datapack::game_tags::BlockTag::PiglinRepellents, b);
                    let repels = match b.name() {
                        _ if tagged.is_some() => tagged == Some(true) && lit(),
                        "soul fire" | "soul torch" | "soul wall torch" | "soul lantern" => true,
                        "soul campfire" => crate::world::utilities::campfire_of(b).is_some_and(|c| c.lit),
                        _ => false,
                    };
                    if repels {
                        return Some(Cue::PiglinRetreat);
                    }
                }
            }
        }
        None
    }

    /// R16b: `cue` at its volume and this mob's `getVoicePitch` (`1 ± 0.2`
    /// triangular; a baby's 0.5 higher), from the mob's own sound stream.
    pub(crate) fn voice_cue(&mut self, cue: Cue) -> MobSound {
        let spread = self.sound_roll(1000) as i32 - self.sound_roll(1000) as i32;
        let pitch = 1000 + spread / 5 + if self.is_baby() { 500 } else { 0 };
        MobSound::EventWith(cue, (cue.volume() * 1000.0) as u16, pitch as u16)
    }

    /// R16b: the ambient call Java picks by this mob's state, where it
    /// isn't the plain one: a dolphin or drowned in water, a guardian, an
    /// axolotl or a nautilus out of it, a breeze in the air, a screaming
    /// goat, an angry zoglin, zombified piglin, piglin brute, piglin or
    /// hoglin, and a piglin or hoglin running away (or turning) and a
    /// piglin admiring gold or celebrating.
    pub(crate) fn state_ambient(&self) -> Option<Cue> {
        use Cue as C;
        let water = self.in_water;
        let n = self.nether.as_deref();
        let fighting = n.is_some_and(|n| n.foe.is_some());
        let retreating = n.is_some_and(|n| n.flee_left > 0.0 || n.zombify > 0.0);
        Some(match self.kind {
            MobKind::Dolphin if water => C::DolphinAmbientWater,
            MobKind::Drowned if water => C::DrownedAmbientWater,
            MobKind::Guardian if !water => C::GuardianAmbientLand,
            MobKind::ElderGuardian if !water => C::ElderGuardianAmbientLand,
            MobKind::Axolotl if !water => C::AxolotlIdleAir,
            MobKind::Breeze if !self.on_ground => C::BreezeIdleAir,
            MobKind::Goat if self.animal.as_ref().is_some_and(|a| a.screaming) => C::GoatScreamingAmbient,
            MobKind::Nautilus if !water && self.is_baby() => C::BabyNautilusAmbientLand,
            MobKind::Nautilus if !water => C::NautilusAmbientLand,
            MobKind::ZombieNautilus if !water => C::ZombieNautilusAmbientLand,
            MobKind::Zoglin if fighting => C::ZoglinAngry,
            MobKind::ZombifiedPiglin if self.angry_player.is_some() || self.provoked > 0.0 => C::ZombifiedPiglinAngry,
            MobKind::PiglinBrute if fighting => C::PiglinBruteAngry,
            MobKind::Piglin if fighting => C::PiglinAngry,
            MobKind::Piglin if retreating => C::PiglinRetreat,
            MobKind::Piglin if n.is_some_and(|n| n.is_admiring()) => C::PiglinAdmiringItem,
            MobKind::Piglin if n.is_some_and(|n| n.dancing) => C::PiglinCelebrate,
            MobKind::Hoglin if fighting => C::HoglinAngry,
            MobKind::Hoglin if retreating => C::HoglinRetreat,
            // R16c: `Villager.getAmbientSound` and the wandering trader's
            // while a player trades with them.
            MobKind::Villager if self.villager.as_ref().is_some_and(|v| v.trading) => C::VillagerTrade,
            MobKind::WanderingTrader if self.villager.as_ref().is_some_and(|v| v.trading) => C::WanderingTraderTrade,
            // `Panda.getAmbientSound` by its gene (R18: a bee has no call;
            // its loops are sound instances).
            MobKind::Panda if self.panda.as_ref().is_some_and(|s| s.variant() == super::panda::Gene::Aggressive) => {
                C::PandaAggressiveAmbient
            }
            MobKind::Panda if self.panda.as_ref().is_some_and(|s| s.variant() == super::panda::Gene::Worried) => {
                C::PandaWorriedAmbient
            }
            _ => return None,
        })
    }

    /// R16b: a hurt or death cry Java picks by state: a screaming goat's,
    /// and a nautilus's out of water.
    pub(crate) fn state_cry(&mut self, sound: MobSound) -> MobSound {
        use Cue as C;
        let water = self.in_water;
        let screaming = self.animal.as_ref().is_some_and(|a| a.screaming);
        let cue = match sound {
            MobSound::Hurt(MobKind::Goat) if screaming => C::GoatScreamingHurt,
            // R16c: `Creaking.getHurtSound` while bound to its heart.
            MobSound::Hurt(MobKind::Creaking) if self.creaking.as_ref().is_some_and(|s| s.home.is_some()) => {
                C::CreakingSway
            }
            // `Armadillo.getHurtSound` rolled up.
            MobSound::Hurt(MobKind::Armadillo) if self.armadillo.as_deref().is_some_and(|s| s.scared()) => {
                C::ArmadilloHurtReduced
            }
            MobSound::Death(MobKind::Goat) if screaming => C::GoatScreamingDeath,
            MobSound::Hurt(MobKind::Nautilus) if !water && self.is_baby() => C::BabyNautilusHurtLand,
            MobSound::Death(MobKind::Nautilus) if !water && self.is_baby() => C::BabyNautilusDeathLand,
            MobSound::Hurt(MobKind::Nautilus) if !water => C::NautilusHurtLand,
            MobSound::Death(MobKind::Nautilus) if !water => C::NautilusDeathLand,
            MobSound::Hurt(MobKind::ZombieNautilus) if !water => C::ZombieNautilusHurtLand,
            MobSound::Death(MobKind::ZombieNautilus) if !water => C::ZombieNautilusDeathLand,
            other => return other,
        };
        self.voice_cue(cue)
    }

    /// R16b: a wolf's or cat's hurt or death cry in its sound variant
    /// (`getSoundSet().hurtSound()`, `deathSound()`); the classic and baby
    /// sets keep their voices.
    pub(crate) fn pet_voiced(&self, sound: MobSound) -> MobSound {
        let call = match sound {
            MobSound::Ambient(k) if k == self.kind => PetCall::Ambient,
            MobSound::Hurt(k) if k == self.kind => PetCall::Hurt,
            MobSound::Death(k) if k == self.kind => PetCall::Death,
            other => return other,
        };
        match self.pet_set() {
            None | Some(PetSet::Wolf | PetSet::Cat | PetSet::BabyWolf | PetSet::BabyCat) => sound,
            Some(set) => Cue::of_pet(set, call).map_or(sound, MobSound::Event),
        }
    }

    /// R16b: how far through its shake this wolf is (`getShakeAnim`), or
    /// `None` while it isn't shaking.
    pub fn wolf_shake(&self) -> Option<f32> {
        let a = self.animal.as_ref().filter(|_| self.kind == MobKind::Wolf)?;
        a.shaking.then_some(a.shake)
    }

    /// R16b: `WolfRenderState.getBodyRollAngle(offset)`: the body's roll
    /// while the wolf shakes itself dry.
    pub fn wolf_roll(&self, offset: f32) -> f32 {
        let Some(shake) = self.wolf_shake() else { return 0.0 };
        let progress = ((shake + offset) / 1.8).clamp(0.0, 1.0);
        let pi = std::f32::consts::PI;
        (progress * pi).sin() * (progress * pi * 11.0).sin() * 0.15 * pi
    }

    /// R16b: `Wolf.getWetShade`: a wet wolf's fur darkens to 0.75, and
    /// lightens again as it shakes.
    pub fn wolf_wet_shade(&self) -> f32 {
        match self.animal.as_ref().filter(|_| self.kind == MobKind::Wolf) {
            Some(a) if a.wet => (0.75 + a.shake / 2.0 * 0.25).min(1.0),
            _ => 1.0,
        }
    }
}

impl Entities {
    /// R16b: one tick of the wolves' shaking (`Wolf.aiStep`: a wet wolf on
    /// the ground, not following a path, starts to shake; `Wolf.tick`: in
    /// water or rain it is wet and stops shaking, otherwise the shake runs
    /// on, playing `entity.wolf.shake` as it starts, and leaves it dry),
    /// and the cats' begging (`Cat.tick`: an untamed cat whose tempt goal
    /// runs begs every 100 ticks).
    pub(super) fn pets_upkeep<W: MobWorld + ?Sized>(&mut self, dt: f64, world: &W, events: &mut Vec<EntityEvent>) {
        let ticks = ((dt / 0.05).round() as u32).max(1);
        for m in &mut self.mobs {
            if !m.alive() {
                continue;
            }
            let start = events.len();
            match m.kind {
                MobKind::Wolf => {
                    // Its armor's crack or break.
                    if let Some(cue) = m.wolf_armor.as_mut().and_then(|s| s.cue.take()) {
                        events.push(EntityEvent::Sound { sound: MobSound::Event(cue), pos: m.pos + DVec3::Y });
                        // v1.14 Track 8: and twenty bits of scute.
                        self.particles.extend(super::wolf_armor::chips(m.pos + DVec3::Y, m.uid.into()));
                    }
                    let shape = m.shape();
                    let idle = m.nav.is_done();
                    let on_ground = m.on_ground;
                    let pos = m.pos;
                    for _ in 0..ticks {
                        let wet_now = super::projectile::in_water_or_rain(world, pos, shape.half_width, shape.height);
                        let Some(a) = m.animal.as_mut() else { break };
                        if a.wet && !a.shaking && idle && on_ground {
                            a.shaking = true;
                            a.shake = 0.0;
                        }
                        if wet_now {
                            a.wet = true;
                            a.shaking = false;
                            a.shake = 0.0;
                        } else if a.shaking {
                            if a.shake == 0.0 {
                                events.push(EntityEvent::Sound {
                                    sound: MobSound::Event(Cue::WolfShake),
                                    pos: pos + DVec3::Y * (shape.height * 0.8),
                                });
                            }
                            let before = a.shake;
                            a.shake += 0.05;
                            if before >= SHAKE_END {
                                a.wet = false;
                                a.shaking = false;
                                a.shake = 0.0;
                            }
                        }
                    }
                }
                MobKind::Cat => {
                    let tempted = m.animal.as_ref().is_some_and(|a| a.owner.is_none()) && cat_tempted(m);
                    // R11c: `Cat.handleLieDown` purrs every fifth tick while
                    // the cat lies or relaxes (`mob::feline`).
                    let purring = m.cat_lying() || m.cat_relax_one();
                    for _ in 0..ticks {
                        let Some(a) = m.animal.as_mut() else { break };
                        a.pet_ticks = a.pet_ticks.wrapping_add(1);
                        let t = a.pet_ticks;
                        let beg = tempted && t.is_multiple_of(100);
                        if beg && let Some(cue) = m.pet_cue(PetCall::Beg) {
                            events
                                .push(EntityEvent::Sound { sound: MobSound::Event(cue), pos: m.pos + DVec3::Y * 0.5 });
                        }
                        if purring
                            && t.is_multiple_of(5)
                            && let Some(cue) = m.pet_cue(PetCall::Purr)
                        {
                            // R11e: `handleLieDown`'s volume, `0.6 + 0.4 ×
                            // (r - r)`, at pitch 1.
                            let volume = 0.6 + 0.4 * (self.rng.next_f32() - self.rng.next_f32());
                            let sound = MobSound::EventWith(cue, (volume * 1000.0).round() as u16, 1000);
                            events.push(EntityEvent::Sound { sound, pos: m.pos + DVec3::Y * 0.5 });
                        }
                    }
                }
                // R16b + v1.3 Track 1: `Rabbit.startJumping`'s `RABBIT_JUMP` as
                // a hop begins (in `HOSTILE` for the killer bunny).
                MobKind::Rabbit if m.rabbit_started_jumping() => {
                    let sound = if m.is_killer_bunny() {
                        MobSound::KillerBunny { baby: m.is_baby(), cry: None }
                    } else {
                        MobSound::Event(Cue::RabbitJump)
                    };
                    events.push(EntityEvent::Sound { sound, pos: m.pos });
                }
                _ => {}
            }
            m.filter_sounds(events, start);
        }
    }

    /// R16b: `Cat.hiss` for each cat within the box, grown by 16, of a
    /// phantom whose swoop a cat just ended
    /// (`PhantomSweepAttackGoal.canContinueToUse`).
    pub(super) fn cats_hiss(&mut self, events: &mut Vec<EntityEvent>) {
        let mut scared = Vec::new();
        for m in &mut self.mobs {
            if let Some(p) = m.phantom.as_mut()
                && std::mem::take(&mut p.cat_scare)
            {
                scared.push(m.pos);
            }
        }
        if scared.is_empty() {
            return;
        }
        for m in self.mobs.iter().filter(|m| m.kind == MobKind::Cat && m.alive() && !m.silent()) {
            if scared.iter().any(|p| (m.pos - *p).abs().max_element() < 16.0)
                && let Some(cue) = m.pet_cue(PetCall::Hiss)
            {
                let pos = m.pos + DVec3::Y * (m.shape().height * 0.8);
                events.push(EntityEvent::Sound { sound: MobSound::Event(cue), pos });
            }
        }
    }

    /// R16b: an event at `pos` (for callers outside the entities: milking
    /// at the player).
    pub fn play_cue_at(&mut self, cue: Cue, pos: DVec3) {
        self.pending_sounds.push(EntityEvent::Sound { sound: MobSound::Event(cue), pos });
    }

    /// R16c: any entity sound at `pos`, reported with the next update's.
    pub fn play_sound_at(&mut self, sound: MobSound, pos: DVec3) {
        self.pending_sounds.push(EntityEvent::Sound { sound, pos });
    }

    /// R16b: `playEatingSound` for an animal fed by hand (`Animal.mobInteract`
    /// and `TamableAnimal.feed`): the cat's set's `eat`, the pig's, goat's,
    /// sniffer's, armadillo's, nautiluses' and the sulfur cube's own; the
    /// other animals eat silently in Java.
    pub(crate) fn eating_sound(&mut self, index: usize) {
        let Some(m) = self.mobs.get(index).filter(|m| !m.silent()) else { return };
        let Some(cue) = eating_cue(m) else { return };
        let pos = m.pos + DVec3::Y * (m.shape().height * 0.8);
        self.pending_sounds.push(EntityEvent::Sound { sound: MobSound::Event(cue), pos });
    }

    /// 26.4.1 `Parrot.imitateNearbyMobs`, for birds both on and off a
    /// shoulder. Each mob whose box overlaps the caller's expanded box
    /// gets one chance. Dragons live outside the ordinary mob list.
    pub(super) fn nearby_imitations(&self, (lo, hi): (DVec3, DVec3)) -> Vec<Cue> {
        let (lo, hi) = (lo - DVec3::splat(20.0), hi + DVec3::splat(20.0));
        let overlaps = |(a, b): (DVec3, DVec3)| a.cmplt(hi).all() && lo.cmplt(b).all();
        let mobs = self
            .mobs
            .iter()
            .filter(|m| m.alive() && !m.silent() && overlaps(m.shape().aabb(m.pos)))
            .filter_map(|m| imitation(m.kind));
        let dragons = self
            .fight
            .as_ref()
            .and_then(|f| f.dragon.as_ref())
            .into_iter()
            .chain(self.wild_dragons.dragons.iter().map(|w| &w.dragon))
            .filter(|d| {
                d.health > 0.0
                    && !d.map_data.has(super::flags::Flag::Silent)
                    && overlaps(super::dragon::WILD_SHAPE.aabb(d.pos))
            })
            .map(|_| Cue::ParrotImitateEnderDragon);
        mobs.chain(dragons).collect()
    }
}

/// 26.4.1 `Parrot.MOB_SOUND_MAP` has no happy ghast entry. Both spiders
/// use the same imitation.
pub fn imitation(kind: MobKind) -> Option<Cue> {
    // Resolve Java ids once. Some display names contain spaces (e.g.
    // "elder guardian"), and a parrot can check many neighbours per call.
    static MAP: std::sync::OnceLock<[Option<Cue>; MobKind::ALL.len()]> = std::sync::OnceLock::new();
    let map = MAP.get_or_init(|| {
        let mut map = [None; MobKind::ALL.len()];
        for k in MobKind::ALL {
            let id = super::draw_distance::java_name(k);
            map[k as usize] = Cue::from_event(&format!("entity.parrot.imitate.{id}"));
        }
        map[MobKind::CaveSpider as usize] = Some(Cue::ParrotImitateSpider);
        map
    });
    map[kind as usize]
}

/// `Parrot.getAmbient` chooses among all entries, even without a mob nearby.
pub fn imitations() -> impl Iterator<Item = Cue> {
    MobKind::ALL.into_iter().filter_map(imitation).chain([Cue::ParrotImitateEnderDragon])
}

/// R16b: the event a mob's `playEatingSound` plays, if any.
pub fn eating_cue(m: &Mob) -> Option<Cue> {
    use crate::event_cues::Cue as C;
    let baby = m.is_baby();
    Some(match m.kind {
        MobKind::Cat => return m.pet_cue(PetCall::Eat),
        MobKind::Pig if baby => C::BabyPigEat,
        MobKind::Pig => match m.animal.as_ref().and_then(|a| a.sound_variant) {
            Some(FarmVoice::PigBig) => C::PigBigEat,
            Some(FarmVoice::PigMini) => C::PigMiniEat,
            _ => C::PigEat,
        },
        MobKind::Frog => C::FrogEat,
        // `Parrot.mobInteract`, taming it with seeds.
        MobKind::Parrot => C::ParrotEat,
        MobKind::Goat if m.animal.as_ref().is_some_and(|a| a.screaming) => C::GoatScreamingEat,
        MobKind::Goat => C::GoatEat,
        MobKind::Sniffer => C::SnifferEat,
        MobKind::Armadillo => C::ArmadilloEat,
        MobKind::Nautilus if baby => C::BabyNautilusEat,
        MobKind::Nautilus => C::NautilusEat,
        MobKind::ZombieNautilus => C::ZombieNautilusEat,
        // R16c: `Strider.mobInteract`'s `STRIDER_EAT` (1, `1 ± 0.2`).
        MobKind::Strider => C::StriderEat,
        _ => return None,
    })
}

/// Whether a cat's tempt goal is the one running (`CatTemptGoal`).
fn cat_tempted(m: &Mob) -> bool {
    use super::mob::goals::{Goal, table};
    m.goals.running.is_some_and(|r| table(m.kind).get(r as usize).is_some_and(|e| matches!(e.goal, Goal::Tempt)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::physics::test_util::Grid;
    use crate::world::block::Block;
    use glam::IVec3;

    fn cue_of(events: &[EntityEvent]) -> Vec<Cue> {
        events
            .iter()
            .filter_map(|e| match e {
                EntityEvent::Sound { sound: MobSound::Event(c), .. } => Some(*c),
                _ => None,
            })
            .collect()
    }

    /// `Wolf` and `Cat.finalizeSpawn` pick any of their sound variants; the
    /// variant is saved under its name (only when set) and read back by
    /// kind, so a wolf's `big` stays a wolf's.
    #[test]
    fn wolves_and_cats_pick_sound_variants_that_survive_save_and_reload() {
        for (kind, n) in [(MobKind::Wolf, 210), (MobKind::Cat, 80)] {
            let mut e = Entities::new(5);
            for i in 0..n {
                e.spawn(kind, DVec3::new(i as f64 * 1.37, 64.0, i as f64 * 0.91));
            }
            for v in FarmVoice::of(kind) {
                let count = e.mobs.iter().filter(|m| m.animal.as_ref().unwrap().sound_variant == *v).count();
                assert!(count > n / FarmVoice::of(kind).len() / 3, "{kind:?} {v:?}: {count} of {n}");
            }
        }
        let mut wolf = Mob::new(MobKind::Wolf, DVec3::ZERO, 0.0);
        let classic = crate::entity::nether::save_mob(&wolf);
        assert!(classic["animal"].get("sound_variant").is_none(), "written only when set");
        wolf.animal.as_mut().unwrap().sound_variant = Some(FarmVoice::WolfBig);
        let v = crate::entity::nether::save_mob(&wolf);
        assert_eq!(v["animal"]["sound_variant"], "big");
        let back = crate::entity::nether::load_mob(&v).unwrap();
        assert_eq!(back.animal.as_ref().unwrap().sound_variant, Some(FarmVoice::WolfBig));
        assert_eq!(back.pet_set(), Some(PetSet::WolfBig));
        let older = crate::entity::nether::load_mob(&classic).unwrap();
        assert_eq!(older.animal.as_ref().unwrap().sound_variant, None, "an older save is classic");
        let mut pig = Mob::new(MobKind::Pig, DVec3::ZERO, 0.0);
        pig.animal.as_mut().unwrap().sound_variant = Some(FarmVoice::PigBig);
        let v = crate::entity::nether::save_mob(&pig);
        assert_eq!(crate::entity::nether::load_mob(&v).unwrap().animal.unwrap().sound_variant, Some(FarmVoice::PigBig));
        let mut cat = Mob::new(MobKind::Cat, DVec3::ZERO, 0.0);
        cat.animal.as_mut().unwrap().sound_variant = Some(FarmVoice::CatRoyal);
        let v = crate::entity::nether::save_mob(&cat);
        assert_eq!(v["animal"]["sound_variant"], "royal");
        assert_eq!(crate::entity::nether::load_mob(&v).unwrap().pet_set(), Some(PetSet::CatRoyal));
        assert_eq!(FarmVoice::for_kind(MobKind::Pig, "royal"), None);
    }

    /// The sets' calls: a variant's hurt and death are its own, babies use
    /// the baby set whatever their variant, an angry wolf growls, a tame
    /// wolf under 20 health whines where another pants, a stray cat makes
    /// its stray call and a tame cat in love purrs.
    #[test]
    fn wolves_and_cats_call_from_their_sound_sets() {
        let mut wolf = Mob::new(MobKind::Wolf, DVec3::ZERO, 0.0);
        wolf.animal.as_mut().unwrap().sound_variant = Some(FarmVoice::WolfPuglin);
        assert_eq!(wolf.voiced(MobSound::Hurt(MobKind::Wolf)), MobSound::Event(Cue::WolfPuglinHurt));
        assert_eq!(wolf.voiced(MobSound::Death(MobKind::Wolf)), MobSound::Event(Cue::WolfPuglinDeath));
        assert_eq!(wolf.voiced(MobSound::Ambient(MobKind::Wolf)), MobSound::Event(Cue::WolfPuglinAmbient));
        wolf.provoked = 5.0;
        assert_eq!(wolf.pet_ambient(), Some(MobSound::Event(Cue::WolfPuglinGrowl)));
        wolf.provoked = 0.0;
        let calls: Vec<_> = (0..60).filter_map(|_| wolf.pet_ambient()).collect();
        assert!(calls.iter().all(|c| *c == MobSound::Event(Cue::WolfPuglinPant)));
        assert!((10..=35).contains(&calls.len()), "one call in three: {}", calls.len());
        wolf.animal.as_mut().unwrap().owner = Some(crate::entity::PlayerId(1));
        wolf.health = 12.0;
        assert!((0..30).filter_map(|_| wolf.pet_ambient()).all(|c| c == MobSound::Event(Cue::WolfPuglinWhine)));
        wolf.baby = true;
        wolf.age = -24000;
        assert_eq!(wolf.pet_set(), Some(PetSet::BabyWolf));
        assert_eq!(wolf.voiced(MobSound::Hurt(MobKind::Wolf)), MobSound::Hurt(MobKind::Wolf), "the baby voice");
        wolf.provoked = 5.0;
        assert_eq!(wolf.pet_ambient(), Some(MobSound::Event(Cue::BabyWolfGrowl)));
        let mut cat = Mob::new(MobKind::Cat, DVec3::ZERO, 0.0);
        assert_eq!(cat.pet_ambient(), Some(MobSound::Event(Cue::CatStrayAmbient)));
        cat.animal.as_mut().unwrap().owner = Some(crate::entity::PlayerId(1));
        cat.animal.as_mut().unwrap().love = 10.0;
        assert_eq!(cat.pet_ambient(), Some(MobSound::Event(Cue::CatPurr)));
        cat.animal.as_mut().unwrap().love = 0.0;
        cat.animal.as_mut().unwrap().sound_variant = Some(FarmVoice::CatRoyal);
        let calls: Vec<_> = (0..80).filter_map(|_| cat.pet_ambient()).collect();
        assert!(calls.iter().all(|c| *c == MobSound::Event(Cue::CatRoyalPurreow)) && (8..=35).contains(&calls.len()));
        assert_eq!(cat.voiced(MobSound::Death(MobKind::Cat)), MobSound::Event(Cue::CatRoyalDeath));
        assert_eq!(cat.pet_cue(PetCall::Hiss), Some(Cue::CatRoyalHiss));
        assert_eq!(eating_cue(&cat), Some(Cue::CatRoyalEat));
        let mut pig = Mob::new(MobKind::Pig, DVec3::ZERO, 0.0);
        pig.animal.as_mut().unwrap().sound_variant = Some(FarmVoice::PigMini);
        assert_eq!(eating_cue(&pig), Some(Cue::PigMiniEat));
        assert_eq!(eating_cue(&Mob::new(MobKind::Sheep, DVec3::ZERO, 0.0)), None, "a sheep eats silently");
    }

    /// `Wolf.tick`: a wolf in water is wet; out of it, on the ground and
    /// standing, it shakes for 2 / 0.05 ticks, playing its shake as it
    /// starts, and is dry after; back in water it stops.
    #[test]
    fn wet_wolves_shake_themselves_dry() {
        let mut w = Grid::flat(0);
        w.set(IVec3::new(0, 0, 0), Block::WATER);
        let mut e = Entities::new(2);
        e.spawn(MobKind::Wolf, DVec3::new(0.5, 0.0, 0.5));
        e.mobs[0].on_ground = true;
        let mut ev = vec![];
        e.pets_upkeep(0.05, &w, &mut ev);
        let a = e.mobs[0].animal.as_ref().unwrap();
        assert!(a.wet && !a.shaking);
        assert!(cue_of(&ev).is_empty());
        e.mobs[0].pos = DVec3::new(5.5, 0.0, 0.5);
        let mut shook = 0;
        for _ in 0..60 {
            ev.clear();
            e.pets_upkeep(0.05, &w, &mut ev);
            if e.mobs[0].wolf_shake().is_some() {
                shook += 1;
            }
            if shook == 1 {
                assert_eq!(cue_of(&ev), [Cue::WolfShake]);
            }
        }
        assert_eq!(shook, 41, "0 to 2 in steps of 0.05, ending once past 2");
        assert!(!e.mobs[0].animal.as_ref().unwrap().wet);
        assert_eq!(e.mobs[0].wolf_wet_shade(), 1.0);
    }

    /// `PhantomSweepAttackGoal`: the cats near a phantom whose swoop a cat
    /// ended hiss.
    #[test]
    fn cats_hiss_at_a_phantom_they_scare_off() {
        let mut e = Entities::new(3);
        e.spawn(MobKind::Phantom, DVec3::new(0.0, 10.0, 0.0));
        e.spawn(MobKind::Cat, DVec3::new(4.0, 0.0, 0.0));
        e.spawn(MobKind::Cat, DVec3::new(40.0, 0.0, 0.0));
        e.mobs[0].phantom.as_mut().unwrap().cat_scare = true;
        e.mobs[1].animal.as_mut().unwrap().sound_variant = None;
        let mut ev = vec![];
        e.cats_hiss(&mut ev);
        assert_eq!(cue_of(&ev), [Cue::CatHiss]);
        ev.clear();
        e.cats_hiss(&mut ev);
        assert!(ev.is_empty(), "once");
    }

    /// Wolf armor: the hit it absorbs sounds as the armor's own, a hit
    /// that wears it a step further cracks it, and its break sounds.
    #[test]
    fn wolf_armor_absorbs_cracks_and_breaks_with_its_sounds() {
        let mut m = Mob::new(MobKind::Wolf, DVec3::ZERO, 0.0);
        let mut rng = crate::entity::Rng::new(1);
        m.wolf_armor.as_mut().unwrap().armor = Some(crate::inventory::Stack::new(crate::item::Item::WOLF_ARMOR, 1));
        assert_eq!(m.absorb_wolf_armor(2.0, &mut rng), 0.0);
        let s = m.wolf_armor.as_mut().unwrap();
        assert!(s.absorbed && s.cue.is_none());
        assert_eq!(m.absorb_wolf_armor(4.0, &mut rng), 0.0);
        assert_eq!(m.wolf_armor.as_mut().unwrap().cue.take(), Some(Cue::WolfArmorCrack));
        assert_eq!(m.absorb_wolf_armor(100.0, &mut rng), 0.0);
        assert_eq!(m.wolf_armor.as_mut().unwrap().cue.take(), Some(Cue::WolfArmorBreak));
        // v1.14 Track 8: with twenty bits of scute about its middle.
        let mut e = Entities::new(1);
        m.wolf_armor.as_mut().unwrap().cue = Some(Cue::WolfArmorCrack);
        m.pos = DVec3::new(8.5, 20.0, 8.5);
        e.mobs.push(m);
        let mut ev = vec![];
        e.pets_upkeep(0.05, &Grid::flat(-64), &mut ev);
        let bits: Vec<_> = e.particles.drain().collect();
        assert_eq!(bits.len(), 20);
        for bit in bits {
            let crate::particles::Request::Item { pos, vel, item } = bit else { panic!("{bit:?}") };
            assert_eq!(item, crate::item::Item::ARMADILLO_SCUTE);
            assert!(pos.distance(DVec3::new(8.5, 21.0, 8.5)) < 1.5 && vel.length() < 0.7, "{pos} {vel}");
        }
        e.pets_upkeep(0.05, &Grid::flat(-64), &mut ev);
        assert!(e.particles.is_empty(), "once");
    }
}
