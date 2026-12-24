//! What commands show: text components, `/title`'s timing (`Hud`) and
//! `/particle`'s types (`ParticleTypes`).

use glam::DVec3;
use serde_json::Value;

use super::TitleChange;
use super::blocks::BlockArg;
use super::parse::Particle;
use super::reader::{Parse, Reader};
use crate::particles::Kind;
use crate::text::Text;

/// `ComponentArgument` for a name the game keeps (a boss bar's, an
/// objective's, a team's prefix): the component as styled text. v1.8
/// Track 5: every content type and style reads; `score`, `selector` and
/// `nbt` contents, which Java resolves for the command's source, show
/// unresolved here ([`super::text::unresolved`]).
pub fn component(r: &mut Reader) -> Parse<Text> {
    Ok(super::text::unresolved(&super::text::parse_argument(r)?))
}

/// One player's titles and action bar, counted in ticks.
#[derive(Clone, Debug, PartialEq)]
pub struct Titles {
    pub title: Text,
    pub subtitle: Text,
    pub action_bar: Text,
    times: [i32; 3],
    left: i32,
    bar_left: i32,
}

impl Default for Titles {
    fn default() -> Self {
        Self {
            title: Text::new(),
            subtitle: Text::new(),
            action_bar: Text::new(),
            times: Self::TIMES,
            left: 0,
            bar_left: 0,
        }
    }
}

impl Titles {
    /// `Hud.resetTitleTimes`.
    const TIMES: [i32; 3] = [10, 70, 20];

    fn total(&self) -> i32 {
        self.times.iter().fold(0, |a, t| a.saturating_add(*t))
    }

    pub fn apply(&mut self, change: TitleChange) {
        match change {
            TitleChange::Clear | TitleChange::Reset => {
                self.title = Text::new();
                self.subtitle = Text::new();
                self.left = 0;
                if change == TitleChange::Reset {
                    self.times = Self::TIMES;
                }
            }
            TitleChange::Title(text) => {
                self.title = text;
                self.left = self.total();
            }
            TitleChange::Subtitle(text) => self.subtitle = text,
            TitleChange::ActionBar(text) => {
                self.action_bar = text;
                self.bar_left = 60;
            }
            TitleChange::Times(times) => {
                self.times = times;
                if self.left > 0 {
                    self.left = self.total();
                }
            }
        }
    }

    /// `Hud.tick`.
    pub fn tick(&mut self) {
        self.bar_left = (self.bar_left - 1).max(0);
        if self.left > 0 {
            self.left -= 1;
            if self.left == 0 {
                self.title = Text::new();
                self.subtitle = Text::new();
            }
        }
    }

    /// The title's opacity, `partial` of the way to the next tick.
    pub fn title_alpha(&self, partial: f32) -> f32 {
        if self.title.is_empty() || self.left <= 0 {
            return 0.0;
        }
        let [fade_in, stay, fade_out] = self.times.map(|t| t as f32);
        let t = self.left as f32 - partial;
        let alpha = if t > fade_out + stay {
            (fade_in + stay + fade_out - t) / fade_in
        } else if t <= fade_out && fade_out > 0.0 {
            t / fade_out
        } else {
            1.0
        };
        alpha.clamp(0.0, 1.0)
    }

    pub fn action_bar_alpha(&self, partial: f32) -> f32 {
        if self.action_bar.is_empty() { 0.0 } else { ((self.bar_left as f32 - partial) / 20.0).clamp(0.0, 1.0) }
    }
}

/// `BuiltInRegistries.PARTICLE_TYPE`. v1.9 Track 3: Java 26.4 removed
/// `item_snowball` (snowballs break into `item` particles of the snowball)
/// and added `freezing`.
pub const PARTICLES: [&str; 118] = [
    "angry_villager",
    "block",
    "bubble",
    "sulfur_bubbles",
    "noxious_gas",
    "noxious_gas_cloud",
    "geyser",
    "cloud",
    "copper_fire_flame",
    "crit",
    "damage_indicator",
    "dragon_breath",
    "dripping_lava",
    "falling_lava",
    "landing_lava",
    "dripping_water",
    "falling_water",
    "dust",
    "effect",
    "elder_guardian",
    "enchanted_hit",
    "enchant",
    "end_rod",
    "explosion_emitter",
    "explosion",
    // v1.9 Track 3: Java 26.4's `FreezingParticle`.
    "freezing",
    "gust",
    "small_gust",
    "gust_emitter_large",
    "gust_emitter_small",
    "sonic_boom",
    "firework",
    "fishing",
    "flame",
    "infested",
    "cherry_leaves",
    "pale_oak_leaves",
    "red_poplar_leaves",
    "orange_poplar_leaves",
    "yellow_poplar_leaves",
    "sculk_soul",
    "sculk_charge_pop",
    "soul_fire_flame",
    "soul",
    "flash",
    "happy_villager",
    "composter",
    "heart",
    "item",
    "trail",
    "pause_mob_growth",
    "reset_mob_growth",
    "item_slime",
    "item_cobweb",
    "large_smoke",
    "lava",
    "mycelium",
    "note",
    "poof",
    "portal",
    "rain",
    "smoke",
    "white_smoke",
    "sneeze",
    "spit",
    "squid_ink",
    "sweep_attack",
    "totem_of_undying",
    "underwater",
    "splash",
    "witch",
    "bubble_pop",
    "current_down",
    "bubble_column_up",
    "nautilus",
    "dolphin",
    "campfire_cosy_smoke",
    "campfire_signal_smoke",
    "dripping_honey",
    "falling_honey",
    "landing_honey",
    "falling_nectar",
    "falling_spore_blossom",
    "ash",
    "crimson_spore",
    "warped_spore",
    "spore_blossom_air",
    "dripping_obsidian_tear",
    "falling_obsidian_tear",
    "landing_obsidian_tear",
    "reverse_portal",
    "white_ash",
    "small_flame",
    "snowflake",
    "dripping_dripstone_lava",
    "falling_dripstone_lava",
    "dripping_dripstone_water",
    "falling_dripstone_water",
    "glow_squid_ink",
    "glow",
    "wax_on",
    "wax_off",
    "electric_spark",
    "scrape",
    "egg_crack",
    "dust_plume",
    "trial_spawner_detection",
    "trial_spawner_detection_ominous",
    "vault_connection",
    "ominous_spawning",
    "raid_omen",
    "trial_omen",
    "firefly",
    "sulfur_cube_goo",
    // v1.12 Track 6: the block state options read now.
    "block_marker",
    "falling_dust",
    "dust_pillar",
    "block_crumble",
];

/// The other particle types, most of which need options ([`detailed`]).
pub const OPTIONS: [&str; 11] = [
    "dust_color_transition",
    "entity_effect",
    "geyser_base",
    "geyser_plume",
    "geyser_poof",
    "instant_effect",
    "sculk_charge",
    "shriek",
    "tinted_leaves",
    "trail",
    "vibration",
];

fn kind(id: &str) -> Option<Kind> {
    Some(match id {
        "smoke" => Kind::Smoke,
        "large_smoke" => Kind::LargeSmoke,
        "rain" => Kind::Rain,
        "flame" => Kind::Flame,
        "crit" => Kind::Crit,
        "enchanted_hit" => Kind::MagicCrit,
        "poof" => Kind::Poof,
        "lava" => Kind::Lava,
        "dripping_lava" => Kind::LavaDrip,
        "splash" => Kind::Splash,
        "bubble" => Kind::Bubble,
        "portal" => Kind::Portal,
        "enchant" => Kind::Glyph,
        "effect" => Kind::Effect,
        "dragon_breath" => Kind::DragonBreath,
        "heart" => Kind::Heart,
        "angry_villager" => Kind::Angry,
        "crimson_spore" => Kind::CrimsonSpore,
        "warped_spore" => Kind::WarpedSpore,
        "ash" => Kind::Ash,
        "white_ash" => Kind::WhiteAsh,
        "soul_fire_flame" => Kind::SoulFlame,
        "note" => Kind::Note,
        "firework" => Kind::FireworkSpark,
        "end_rod" => Kind::EndRod,
        "totem_of_undying" => Kind::Totem,
        "nautilus" => Kind::Nautilus,
        "soul" => Kind::Soul,
        "dripping_dripstone_water" => Kind::WaterDrip,
        "happy_villager" => Kind::HappyVillager,
        "composter" => Kind::Composter,
        "sweep_attack" => Kind::SweepAttack,
        "egg_crack" => Kind::EggCrack,
        "squid_ink" => Kind::SquidInk,
        "glow_squid_ink" => Kind::GlowSquidInk,
        "gust" => Kind::Gust,
        "freezing" => Kind::Freezing,
        // v1.14 Track 8. A dripstone's drops differ only in their sound.
        "dripping_dripstone_lava" => Kind::LavaDrip,
        "falling_dripstone_lava" => Kind::FallingLava,
        "falling_dripstone_water" => Kind::FallingWater,
        "cloud" => Kind::Cloud,
        "copper_fire_flame" => Kind::CopperFlame,
        "damage_indicator" => Kind::DamageIndicator,
        "falling_lava" => Kind::FallingLava,
        "landing_lava" => Kind::LandingLava,
        "dripping_water" => Kind::DrippingWater,
        "falling_water" => Kind::FallingWater,
        "small_gust" => Kind::SmallGust,
        "sonic_boom" => Kind::SonicBoom,
        "fishing" => Kind::Fishing,
        "infested" => Kind::Infested,
        "sculk_soul" => Kind::SculkSoul,
        "sculk_charge_pop" => Kind::SculkChargePop,
        "pause_mob_growth" => Kind::PauseGrowth,
        "reset_mob_growth" => Kind::ResetGrowth,
        "mycelium" => Kind::Mycelium,
        "white_smoke" => Kind::WhiteSmoke,
        "sneeze" => Kind::Sneeze,
        "spit" => Kind::Spit,
        "underwater" => Kind::Underwater,
        "witch" => Kind::Witch,
        "bubble_pop" => Kind::BubblePop,
        "dolphin" => Kind::Dolphin,
        "campfire_cosy_smoke" => Kind::CampfireSmoke,
        "campfire_signal_smoke" => Kind::SignalSmoke,
        "dripping_honey" => Kind::DrippingHoney,
        "falling_honey" => Kind::FallingHoney,
        "landing_honey" => Kind::LandingHoney,
        "falling_nectar" => Kind::FallingNectar,
        "falling_spore_blossom" => Kind::SporeFall,
        "spore_blossom_air" => Kind::SporeAir,
        "dripping_obsidian_tear" => Kind::ObsidianTear,
        "falling_obsidian_tear" => Kind::FallingTear,
        "landing_obsidian_tear" => Kind::LandingTear,
        "reverse_portal" => Kind::ReversePortal,
        "small_flame" => Kind::SmallFlame,
        "snowflake" => Kind::Snowflake,
        "glow" => Kind::Glow,
        "wax_on" => Kind::WaxOn,
        "wax_off" => Kind::WaxOff,
        "electric_spark" => Kind::ElectricSpark,
        "scrape" => Kind::Scrape,
        "dust_plume" => Kind::DustPlume,
        "trial_spawner_detection" => Kind::TrialDetection,
        "trial_spawner_detection_ominous" => Kind::OminousDetection,
        "vault_connection" => Kind::VaultConnection,
        "ominous_spawning" => Kind::OminousSpawning,
        "raid_omen" => Kind::RaidOmen,
        "trial_omen" => Kind::TrialOmen,
        "sulfur_bubbles" => Kind::SulfurBubble,
        "noxious_gas" => Kind::NoxiousGas,
        "firefly" => Kind::Firefly,
        _ => return None,
    })
}

/// v1.14 Track 8: the particle types whose options say how each particle
/// looks or flies, as their codecs read them (`DustParticleOptions.CODEC`
/// and the like); `None` for any other type.
fn detailed(id: &str, options: Option<&Value>) -> Option<Result<Particle, String>> {
    use crate::particles::{DUST_SCALE, Detail, Event, leaf_data};
    let get = |key: &str| options.and_then(|o| o.get(key));
    let need = |key: &str| get(key).ok_or_else(|| format!("No key {key}"));
    let number = |key: &str| need(key)?.as_f64().ok_or_else(|| format!("Not a number: {key}"));
    // `ExtraCodecs.RGB_COLOR_CODEC`: 0xRRGGBB, or three shares of 1.
    let colour = |v: &Value| -> Result<[f32; 3], String> {
        if let Some(rgb) = v.as_i64() {
            return Ok([16, 8, 0].map(|shift| (rgb >> shift & 0xff) as f32 / 255.0));
        }
        match v.as_array().map(Vec::as_slice) {
            Some([r, g, b]) => match (r.as_f64(), g.as_f64(), b.as_f64()) {
                (Some(r), Some(g), Some(b)) => Ok([r, g, b].map(|c| c.clamp(0.0, 1.0) as f32)),
                _ => Err("Not a number".into()),
            },
            _ => Err(format!("Not a color: {v}")),
        }
    };
    // `ColorParticleOption`: 0xAARRGGBB, or four shares of 1.
    let argb = |v: &Value| -> Result<[f32; 4], String> {
        match (v.as_i64(), v.as_array().map(Vec::as_slice)) {
            (Some(argb), _) => Ok([16, 8, 0, 24].map(|shift| (argb >> shift & 0xff) as f32 / 255.0)),
            (None, Some([r, g, b, a])) => match [r, g, b, a].map(Value::as_f64) {
                [Some(r), Some(g), Some(b), Some(a)] => Ok([r, g, b, a].map(|c| c.clamp(0.0, 1.0) as f32)),
                _ => Err("Not a number".into()),
            },
            _ => Err(format!("Not a color: {v}")),
        }
    };
    let scale = || {
        let scale = number("scale")? as f32;
        if (DUST_SCALE.0..=DUST_SCALE.1).contains(&scale) {
            Ok(scale)
        } else {
            Err(format!("Value must be within range [0.01;4.0]: {scale:?}"))
        }
    };
    let ticks = |key: &str| number(key).map(|t| t.clamp(0.0, 1200.0) as u16);
    let place = |v: &Value| -> Result<DVec3, String> {
        let at = |i: usize| v.get(i).and_then(Value::as_f64).filter(|c| c.is_finite());
        match (at(0), at(1), at(2)) {
            (Some(x), Some(y), Some(z)) => Ok(DVec3::new(x, y, z)),
            _ => Err("Input is not a list of 3 numbers".into()),
        }
    };
    let read = || -> Result<Option<Particle>, String> {
        let power = || get("power").and_then(Value::as_f64).unwrap_or(1.0) as f32;
        Ok(Some(match id {
            "dust" => {
                let color = colour(need("color")?)?;
                Particle::Detailed(Kind::Dust, Detail::Dust { color, to: None, scale: scale()? }, None)
            }
            "dust_color_transition" => {
                let (color, to) = (colour(need("from_color")?)?, colour(need("to_color")?)?);
                Particle::Detailed(Kind::DustTransition, Detail::Dust { color, to: Some(to), scale: scale()? }, None)
            }
            "sculk_charge" => Particle::Detailed(Kind::SculkCharge, Detail::Roll(number("roll")? as f32), None),
            "shriek" => Particle::Detailed(Kind::Shriek, Detail::Delay(ticks("delay")?), None),
            "trail" => {
                let [r, g, b] = colour(need("color")?)?;
                let detail = Detail::Target { to: place(need("target")?)?, ticks: ticks("duration")?.max(1) };
                Particle::Detailed(Kind::Trail, detail, Some([r, g, b, 1.0]))
            }
            // `BlockPositionSource`; an entity's place isn't followed here.
            "vibration" => {
                let to = need("destination")?;
                let pos = to.get("pos").ok_or("No key pos")?;
                let detail = Detail::Target {
                    to: place(pos)?.floor() + DVec3::splat(0.5),
                    ticks: ticks("arrival_in_ticks")?.max(1),
                };
                Particle::Detailed(Kind::Vibration, detail, None)
            }
            // `SpellParticleOption` and `PowerParticleOption`: both options
            // have defaults.
            "effect" | "instant_effect" => {
                let kind = if id == "effect" { Kind::Effect } else { Kind::InstantEffect };
                let [r, g, b] = get("color").map(colour).transpose()?.unwrap_or([1.0; 3]);
                Particle::Detailed(kind, Detail::Power(power()), Some([r, g, b, 1.0]))
            }
            "entity_effect" => {
                let color = argb(need("color")?)?;
                Particle::Detailed(Kind::Effect, Detail::Power(1.0), Some(color))
            }
            // `GeyserParticleOptions` and `GeyserBaseParticleOptions`.
            "geyser" | "geyser_plume" | "geyser_base" | "geyser_poof" => {
                let water = need("water_blocks")?.as_i64().ok_or("Not a number: water_blocks")?;
                if water < 1 {
                    return Err(format!("Value must be positive: {water}"));
                }
                let water = water.min(64) as u8;
                match id {
                    "geyser" => Particle::Event(Event::Geyser, water.into()),
                    "geyser_plume" => Particle::Detailed(Kind::GeyserPlume, Detail::Geyser { water, burst: 0.0 }, None),
                    _ => {
                        let burst = (number("burst_impulse_base")? as f32).clamp(-16.0, 16.0);
                        Particle::Detailed(Kind::GeyserBase, Detail::Geyser { water, burst }, None)
                    }
                }
            }
            "flash" => {
                let color = argb(need("color")?)?;
                Particle::Detailed(Kind::FireworkFlash, Detail::Power(1.0), Some(color))
            }
            "current_down" => {
                let radius = number("radius")? as f32;
                if radius < 0.0 {
                    return Err(format!("Value must be non-negative: {radius:?}"));
                }
                Particle::Detailed(Kind::CurrentDown, Detail::Radius(radius.min(64.0)), None)
            }
            "bubble_column_up" => {
                let chance = get("pop_chance").and_then(Value::as_f64).unwrap_or(0.0) as f32;
                if !(0.0..=1.0).contains(&chance) {
                    return Err(format!("Value must be within range [0.0;1.0]: {chance:?}"));
                }
                Particle::Detailed(Kind::BubbleColumnUp, Detail::Pop(chance), None)
            }
            // `ColorParticleOption`; the leaf keeps its own opacity.
            "tinted_leaves" => {
                let [r, g, b, _] = argb(need("color")?)?.map(|c| (c * 255.0).round() as u32);
                Particle::Event(Event::Leaf, leaf_data(5, r << 16 | g << 8 | b))
            }
            "dragon_breath" if options.is_some() => {
                Particle::Detailed(Kind::DragonBreath, Detail::Power(power()), None)
            }
            _ => return Ok(None),
        }))
    };
    read().transpose()
}

/// `ParticleArgument.readParticle`, `id` already read.
pub fn particle(r: &mut Reader, start: usize, id: &str) -> Parse<Particle> {
    // `{…}`: the options, as SNBT.
    let options = match r.peek() {
        Some('{') => match crate::agent::item_argument::snbt(r.rest()) {
            Ok((v, length)) => {
                r.at += length;
                Some(v)
            }
            Err(e) => return r.error_at(start, format!("Can't parse particle options: {e}")),
        },
        _ => None,
    };
    match particle_options(id, options.as_ref()) {
        Ok(p) => Ok(p),
        Err(e) => r.error_at(start, e),
    }
}

/// Shared by the command's SNBT and the dimension type's JSON providers.
pub(crate) fn particle_options(id: &str, options: Option<&Value>) -> Result<Particle, String> {
    let option = |key: &str| options?.get(key);
    use crate::particles::{Event, leaf_data};
    if let Some(result) = detailed(id, options) {
        return result.map_err(|e| format!("Can't parse particle options: {e}"));
    }
    Ok(match id {
        "explosion" => Particle::Explosion(false),
        "explosion_emitter" => Particle::Explosion(true),
        // v1.14 Track 8.
        "gust_emitter_large" => Particle::GustEmitter(true),
        "gust_emitter_small" => Particle::GustEmitter(false),
        "noxious_gas_cloud" => Particle::Event(Event::GasCloud, 0),
        "sulfur_cube_goo" => Particle::Event(Event::Goo, 0),
        "cherry_leaves" => Particle::Event(Event::Leaf, leaf_data(0, 0)),
        "pale_oak_leaves" => Particle::Event(Event::Leaf, leaf_data(1, 0)),
        "red_poplar_leaves" => Particle::Event(Event::Leaf, leaf_data(2, 0)),
        "orange_poplar_leaves" => Particle::Event(Event::Leaf, leaf_data(3, 0)),
        "yellow_poplar_leaves" => Particle::Event(Event::Leaf, leaf_data(4, 0)),
        "item_slime" => Particle::Item(crate::item::Item::SLIME_BALL),
        "item_cobweb" => Particle::Item(crate::item::Item::from_block(crate::world::block::Block::COBWEB)),
        // v1.12 Track 6: every `BlockParticleOption` type reads its
        // `block_state` with Java 26.4's `BlockState.CODEC`.
        "block" | "block_marker" | "falling_dust" | "dust_pillar" | "block_crumble" => {
            let block = match option("block_state").map(|v| super::blocks::state_codec(v, "block_state")) {
                Some(Ok(block)) => block,
                Some(Err(e)) => return Err(format!("Can't parse particle options: {e}")),
                None => return Err("Can't parse particle options: No key block_state".into()),
            };
            use crate::particles::BlockOption;
            match id {
                "block" => Particle::Block(BlockArg(block)),
                "falling_dust" => Particle::FallingDust(block),
                "block_marker" => Particle::BlockOption(BlockOption::Marker, block),
                "dust_pillar" => Particle::BlockOption(BlockOption::Pillar, block),
                _ => Particle::BlockOption(BlockOption::Crumble, block),
            }
        }
        "item" => {
            let id = match option("item") {
                Some(Value::String(id)) => id.as_str(),
                Some(Value::Object(o)) => o.get("id").and_then(Value::as_str).unwrap_or_default(),
                _ => return Err("Can't parse particle options: No key item".into()),
            };
            // Some Java IDs differ from VoxelCraft's item names, e.g.
            // slime_ball is registered here as "slimeball".
            let name = &crate::java_registry::registry_names()["items"][crate::datapack::bare(id)];
            match crate::java_registry::item(id, name.as_str().unwrap_or_default()) {
                Some(item) => Particle::Item(item),
                None => return Err(format!("Can't parse particle options: Unknown item '{id}'")),
            }
        }
        _ => match kind(id) {
            Some(kind) => Particle::Plain(kind),
            None if PARTICLES.contains(&id) || OPTIONS.contains(&id) => {
                return Err(format!("The game doesn't draw minecraft:{id} particles yet"));
            }
            None => return Err(format!("Unknown particle: minecraft:{id}")),
        },
    })
}

impl Particle {
    /// One instance of the decoded provider. Dimension particles use this
    /// directly. The command can additionally spread multiple instances.
    pub(crate) fn request(&self, pos: DVec3, vel: DVec3) -> Option<crate::particles::Request> {
        use crate::particles::{Burst, Request, dust_color};
        let mut burst = match self {
            Self::Plain(kind) => Burst::new(*kind, pos, 1),
            Self::Detailed(kind, detail, color) => {
                Burst { detail: Some(*detail), color: *color, ..Burst::new(*kind, pos, 1) }
            }
            Self::FallingDust(b) => {
                // FallingDustParticle.Provider skips invisible states except air.
                if *b != crate::world::block::Block::AIR
                    && (*b == crate::world::redstone_blocks::MOVING || b.is_fluid())
                {
                    return None;
                }
                Burst { color: Some(dust_color(*b)), ..Burst::new(Kind::FallingDust, pos, 1) }
            }
            Self::Explosion(large) => return Some(Request::Explosion { pos, large: *large }),
            Self::GustEmitter(large) => return Some(Request::GustEmitter { pos, large: *large }),
            Self::Event(event, data) => return Some(Request::Event { pos, event: *event, data: *data }),
            Self::Item(item) => return Some(Request::Item { pos, vel, item: *item }),
            Self::Block(b) => return Some(Request::Sprint { pos, vel, cell: pos.floor().as_ivec3(), block: b.0 }),
            Self::BlockOption(kind, block) => {
                return Some(Request::BlockOption { kind: *kind, pos, vel, block: *block });
            }
        };
        burst.velocity = vel;
        Some(Request::Burst(burst))
    }
}

/// v1.13 Track 7: a particle as `/particle` names it, with its options.
pub(crate) fn particle_named(text: &str) -> Result<Particle, String> {
    let mut r = Reader::new(text, &[]);
    let named = r.id().map(str::to_owned).and_then(|id| particle(&mut r, 0, &id)).map_err(|e| e.message)?;
    if r.done() { Ok(named) } else { Err(format!("\"{text}\" isn't a particle")) }
}

/// Sound events, for completion.
pub fn sounds() -> impl Iterator<Item = &'static str> {
    crate::event_cues::Cue::ALL.iter().map(|c| c.event())
}
