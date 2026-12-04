//! What commands show: text components, `/title`'s timing (`Hud`) and
//! `/particle`'s types (`ParticleTypes`).

use serde_json::Value;

use super::TitleChange;
use super::blocks::BlockArg;
use super::parse::Particle;
use super::reader::{Parse, Reader};
use crate::particles::Kind;

/// `ComponentArgument`: the component's text. Colours and other styles are
/// read and not drawn.
pub fn component(r: &mut Reader) -> Parse<String> {
    let start = r.at;
    if r.done() {
        return r.incomplete();
    }
    let (value, length) = match crate::agent::item_argument::snbt(r.rest()) {
        Ok(v) => v,
        Err(e) => return r.error_at(start, format!("Invalid chat component: {e}")),
    };
    let text = match text(&value, 0) {
        Ok(t) => t,
        Err(e) => return r.error_at(start, format!("Invalid chat component: {e}")),
    };
    r.at += length;
    Ok(text)
}

fn text(v: &Value, depth: usize) -> Result<String, String> {
    // `ComponentSerialization`'s lists and `extra`s nest no deeper in play.
    if depth > 16 {
        return Err("Too many nested components".into());
    }
    match v {
        Value::String(s) => Ok(s.clone()),
        Value::Number(_) | Value::Bool(_) => Err(format!("Not a text component: {v}")),
        Value::Array(parts) if !parts.is_empty() => parts.iter().map(|p| text(p, depth + 1)).collect(),
        Value::Object(o) => {
            let Some(own) = o.get("text").and_then(Value::as_str) else {
                let kind = ["translate", "selector", "score", "nbt", "keybind", "object"]
                    .into_iter()
                    .find(|k| o.contains_key(*k));
                return Err(match kind {
                    Some(kind) => format!("'{kind}' components aren't supported yet"),
                    None => format!("No key text in {v}"),
                });
            };
            let mut out = own.to_string();
            if let Some(extra) = o.get("extra") {
                out += &text(extra, depth + 1)?;
            }
            Ok(out)
        }
        _ => Err(format!("Not a text component: {v}")),
    }
}

/// One player's titles and action bar, counted in ticks.
#[derive(Clone, Debug, PartialEq)]
pub struct Titles {
    pub title: String,
    pub subtitle: String,
    pub action_bar: String,
    times: [i32; 3],
    left: i32,
    bar_left: i32,
}

impl Default for Titles {
    fn default() -> Self {
        Self {
            title: String::new(),
            subtitle: String::new(),
            action_bar: String::new(),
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
                self.title.clear();
                self.subtitle.clear();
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
                self.title.clear();
                self.subtitle.clear();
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

/// `BuiltInRegistries.PARTICLE_TYPE`.
pub const PARTICLES: [&str; 114] = [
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
    "item_snowball",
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
];

/// Particle types needing options this module doesn't read.
const OPTIONS: [&str; 11] = [
    "dust",
    "dust_color_transition",
    "block_marker",
    "falling_dust",
    "dust_pillar",
    "block_crumble",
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
        "flash" => Kind::FireworkFlash,
        "end_rod" => Kind::EndRod,
        "nautilus" => Kind::Nautilus,
        "soul" => Kind::Soul,
        "dripping_dripstone_water" => Kind::WaterDrip,
        "happy_villager" => Kind::HappyVillager,
        "composter" => Kind::Composter,
        "sweep_attack" => Kind::SweepAttack,
        "bubble_column_up" => Kind::BubbleColumnUp,
        "current_down" => Kind::CurrentDown,
        "egg_crack" => Kind::EggCrack,
        "squid_ink" => Kind::SquidInk,
        "glow_squid_ink" => Kind::GlowSquidInk,
        "gust" => Kind::Gust,
        _ => return None,
    })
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
    let option = |key: &str| options.as_ref()?.get(key);
    Ok(match id {
        "explosion" => Particle::Explosion(false),
        "explosion_emitter" => Particle::Explosion(true),
        "block" => {
            let id = match option("block_state") {
                Some(Value::String(id)) => id.clone(),
                Some(Value::Object(o)) => o.get("Name").and_then(Value::as_str).unwrap_or_default().to_string(),
                _ => return r.error_at(start, "Can't parse particle options: No key block_state"),
            };
            match BlockArg::parse(&mut Reader::new(&id, &[])) {
                Ok(block) => Particle::Block(block),
                Err(e) => return r.error_at(start, format!("Can't parse particle options: {}", e.message)),
            }
        }
        "item" => {
            let id = match option("item") {
                Some(Value::String(id)) => id.as_str(),
                Some(Value::Object(o)) => o.get("id").and_then(Value::as_str).unwrap_or_default(),
                _ => return r.error_at(start, "Can't parse particle options: No key item"),
            };
            match crate::java_registry::item(id, "") {
                Some(item) => Particle::Item(item),
                None => return r.error_at(start, format!("Can't parse particle options: Unknown item '{id}'")),
            }
        }
        _ => match kind(id) {
            Some(kind) => Particle::Plain(kind),
            None if PARTICLES.contains(&id) || OPTIONS.contains(&id) => {
                return r.error_at(start, format!("The game doesn't draw minecraft:{id} particles yet"));
            }
            None => return r.error_at(start, format!("Unknown particle: minecraft:{id}")),
        },
    })
}

/// Sound events, for completion.
pub fn sounds() -> impl Iterator<Item = &'static str> {
    crate::event_cues::Cue::ALL.iter().map(|c| c.event())
}
