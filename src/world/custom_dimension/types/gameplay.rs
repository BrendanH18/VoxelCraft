//! The dimension layer of Java 26.4.1's environment attributes. A
//! modifier's input here is the registry default. Biome, timeline and
//! weather layers are applied by the corresponding simulation systems.
use std::borrow::Cow;
use std::collections::BTreeSet;

use glam::IVec3;
use serde_json::Value;

use super::{Dimension, bare, float};
use crate::entity::villager::Activity;
use crate::world::terrain::Biome;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum When {
    Always,
    Dark,
    Never,
}

impl When {
    fn parse(v: &Value, key: &str) -> Result<Self, String> {
        match v[key].as_str() {
            Some("always") => Ok(Self::Always),
            Some("when_dark") => Ok(Self::Dark),
            Some("never") => Ok(Self::Never),
            _ => Err(format!("{key}: expected always, when_dark or never")),
        }
    }

    fn test(self, dark: bool) -> bool {
        self == Self::Always || (self == Self::Dark && dark)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct BedRule {
    sleep: When,
    spawn: When,
    pub destroy_on_use: bool,
    pub destroy_on_leave: bool,
    pub error_message: Option<Cow<'static, str>>,
    // Loot compares components, including their translation key and
    // style. Two different components can render the same English line.
    error_component: Option<BedError>,
}

#[derive(Clone, Debug, PartialEq)]
enum BedError {
    NotDark,
    Other(Box<Value>),
}

/// Compare the component's own style, including explicit false flags.
/// Only follow component children. Translation arguments can be numbers,
/// and click events can carry arbitrary data with keys such as `bold`.
fn component_flags(value: &mut Value, read_bool: fn(&Value) -> Option<bool>) -> Result<(), String> {
    if let Some(parts) = value.as_array_mut() {
        return parts.iter_mut().try_for_each(|part| component_flags(part, read_bool));
    }
    let Some(o) = value.as_object_mut() else { return Ok(()) };
    for key in ["bold", "italic", "underlined", "strikethrough", "obfuscated"] {
        if let Some(flag) = o.get_mut(key) {
            *flag = Value::Bool(read_bool(flag).ok_or_else(|| format!("error_message.{key}: expected a boolean"))?);
        }
    }
    let nested = match crate::commands::text::content_type(o)? {
        "translatable" => Some("with"),
        "selector" | "nbt" => Some("separator"),
        "object" => Some("fallback"),
        _ => None,
    };
    for key in std::iter::once("extra").chain(nested) {
        if let Some(child) = o.get_mut(key) {
            component_flags(child, read_bool)?;
        }
    }
    if let Some(hover) = o.get_mut("hover_event") {
        let child = match hover["action"].as_str() {
            Some("show_text") => hover.get_mut("value"),
            Some("show_entity") => hover.get_mut("name"),
            _ => None,
        };
        if let Some(child) = child {
            component_flags(child, read_bool)?;
        }
    }
    Ok(())
}

impl BedRule {
    const fn builtin(straw: bool, destroy: bool) -> Self {
        Self {
            sleep: if destroy { When::Never } else { When::Dark },
            spawn: if destroy || straw { When::Never } else { When::Always },
            destroy_on_use: destroy,
            destroy_on_leave: straw && !destroy,
            error_message: if destroy {
                None
            } else {
                Some(Cow::Borrowed(crate::simulation::sleep::BedProblem::NotDark.message()))
            },
            error_component: if destroy { None } else { Some(BedError::NotDark) },
        }
    }

    pub(crate) fn parse(v: &Value, read_bool: fn(&Value) -> Option<bool>) -> Result<Self, String> {
        let flag =
            |key: &str| v.get(key).map_or(Some(false), read_bool).ok_or_else(|| format!("{key}: expected a boolean"));
        let (error_message, error_component) = match v.get("error_message") {
            None => (None, None),
            Some(msg) => {
                let mut msg = msg.clone();
                component_flags(&mut msg, read_bool)?;
                let text = crate::text::from_json(&msg).ok_or("invalid error_message component")?;
                if let Some(obj) = msg.as_object_mut() {
                    obj.remove("type");
                    if obj.len() == 1
                        && let Some(s) = obj.get("text")
                    {
                        msg = s.clone();
                    }
                }
                if msg == serde_json::json!({"translate":"block.minecraft.bed.no_sleep"}) {
                    (
                        Some(Cow::Borrowed(crate::simulation::sleep::BedProblem::NotDark.message())),
                        Some(BedError::NotDark),
                    )
                } else {
                    (Some(Cow::Owned(text.into_string())), Some(BedError::Other(Box::new(msg))))
                }
            }
        };
        Ok(Self {
            sleep: When::parse(v, "can_sleep")?,
            spawn: When::parse(v, "can_set_spawn")?,
            destroy_on_use: flag("destroy_on_use")?,
            destroy_on_leave: flag("destroy_on_leave")?,
            error_message,
            error_component,
        })
    }

    pub fn can_sleep(&self, dark: bool) -> bool {
        self.sleep.test(dark)
    }

    pub fn can_set_spawn(&self, dark: bool) -> bool {
        self.spawn.test(dark)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Gameplay {
    pub bed_rule: BedRule,
    pub straw_bed_rule: BedRule,
    pub respawn_anchor_works: bool,
    pub can_start_raid: bool,
    pub water_evaporates: bool,
    pub fast_lava: bool,
    /// Unclamped layer result. A later day multiplier or weather blend can
    /// bring an out-of-range modifier result back into 0..=15.
    pub sky_light_level: f32,
    pub snow_golem_melts: bool,
    pub piglins_zombify: bool,
    pub nether_portal_spawns_piglin: bool,
    pub increased_fire_burnout: bool,
    pub eyeblossom_open: Option<bool>,
    pub turtle_egg_hatch_chance: f32,
    pub creaking_active: bool,
    pub surface_slime_spawn_chance: f32,
    pub cat_waking_up_gift_chance: f32,
    pub bees_stay_in_hive: bool,
    pub monsters_burn: bool,
    pub can_pillager_patrol_spawn: bool,
    pub villager_activity: Activity,
    pub baby_villager_activity: Activity,
}

impl Gameplay {
    /// `None` gives the attribute registry's defaults for an inline type.
    /// Only the named built-ins have the extra values of their data files.
    pub(crate) const fn new(d: Option<Dimension>) -> Self {
        let nether = matches!(d, Some(Dimension::Nether));
        let destroy = nether || matches!(d, Some(Dimension::End));
        Self {
            bed_rule: BedRule::builtin(false, destroy),
            straw_bed_rule: BedRule::builtin(true, destroy),
            respawn_anchor_works: nether,
            can_start_raid: !nether,
            water_evaporates: nether,
            fast_lava: nether,
            sky_light_level: if nether { 4.0 } else { 15.0 },
            snow_golem_melts: nether,
            piglins_zombify: !nether,
            nether_portal_spawns_piglin: matches!(d, Some(Dimension::Overworld)),
            increased_fire_burnout: false,
            eyeblossom_open: None,
            turtle_egg_hatch_chance: 0.002,
            creaking_active: false,
            surface_slime_spawn_chance: 0.0,
            cat_waking_up_gift_chance: 0.0,
            bees_stay_in_hive: false,
            monsters_burn: false,
            can_pillager_patrol_spawn: true,
            villager_activity: Activity::Idle,
            baby_villager_activity: Activity::Idle,
        }
    }

    pub(super) fn parse(attributes: Option<&Value>) -> Result<Self, String> {
        let mut out = Self::new(None);
        let Some(attrs) = attributes else { return Ok(out) };
        let mut seen = BTreeSet::new();
        for (name, value) in attrs.as_object().ok_or("attributes: expected an object")? {
            let id = bare(name);
            if !seen.insert(id) {
                return Err(format!("attributes: duplicate environment attribute {name:?}"));
            }
            if id.starts_with("visual/") || id.starts_with("audio/") {
                continue;
            }
            let key = id
                .strip_prefix("gameplay/")
                .ok_or_else(|| format!("attributes: unknown environment attribute {name:?}"))?;
            out.apply(key, value).map_err(|e| format!("attributes.{name}: {e}"))?;
        }
        Ok(out)
    }

    fn apply(&mut self, key: &str, entry: &Value) -> Result<(), String> {
        let (op, v) = match entry.get("modifier") {
            None => ("override", entry),
            Some(op) => {
                (op.as_str().ok_or("expected a modifier name")?, entry.get("argument").ok_or("missing argument")?)
            }
        };
        let flag = |value: &mut bool| -> Result<(), String> {
            let b = v.as_bool().ok_or("expected a boolean")?;
            *value = match op {
                "override" => b,
                "or" => *value || b,
                "nor" => !(*value || b),
                "and" => *value && b,
                "nand" => !(*value && b),
                "xor" => *value != b,
                "xnor" => *value == b,
                _ => return Err(format!("unknown boolean modifier {op:?}")),
            };
            Ok(())
        };
        // The only later tracks affecting probabilities take the maximum
        // with another probability, which commutes with clamping to 0..=1.
        let chance = |value| number(value, op, v, 1.0).map(|x| x.clamp(0.0, 1.0));
        match key {
            "respawn_anchor_works" => flag(&mut self.respawn_anchor_works)?,
            "can_start_raid" => flag(&mut self.can_start_raid)?,
            "water_evaporates" => flag(&mut self.water_evaporates)?,
            "fast_lava" => flag(&mut self.fast_lava)?,
            "snow_golem_melts" => flag(&mut self.snow_golem_melts)?,
            "piglins_zombify" => flag(&mut self.piglins_zombify)?,
            "nether_portal_spawns_piglin" => flag(&mut self.nether_portal_spawns_piglin)?,
            "increased_fire_burnout" => flag(&mut self.increased_fire_burnout)?,
            "creaking_active" => flag(&mut self.creaking_active)?,
            "bees_stay_in_hive" => flag(&mut self.bees_stay_in_hive)?,
            "monsters_burn" => flag(&mut self.monsters_burn)?,
            "can_pillager_patrol_spawn" => flag(&mut self.can_pillager_patrol_spawn)?,
            "sky_light_level" => self.sky_light_level = number(self.sky_light_level, op, v, 15.0)?,
            "turtle_egg_hatch_chance" => self.turtle_egg_hatch_chance = chance(self.turtle_egg_hatch_chance)?,
            "cat_waking_up_gift_chance" => self.cat_waking_up_gift_chance = chance(self.cat_waking_up_gift_chance)?,
            "surface_slime_spawn_chance" => self.surface_slime_spawn_chance = chance(self.surface_slime_spawn_chance)?,
            "natural_mob_spawns" | "creature_world_gen_spawn_probability" => {
                return Err("custom biome spawn tables and world generation probabilities are unsupported".into());
            }
            _ if op != "override" => return Err(format!("unsupported attribute modifier {op:?}")),
            "bed_rule" => self.bed_rule = BedRule::parse(v, Value::as_bool)?,
            "straw_bed_rule" => self.straw_bed_rule = BedRule::parse(v, Value::as_bool)?,
            "villager_activity" => self.villager_activity = activity(v)?,
            "baby_villager_activity" => self.baby_villager_activity = activity(v)?,
            "eyeblossom_open" => {
                self.eyeblossom_open = match v.as_str() {
                    Some("default") => None,
                    Some("true") => Some(true),
                    Some("false") => Some(false),
                    _ => Some(v.as_bool().ok_or("expected true, false or default")?),
                }
            }
            _ => return Err("unsupported gameplay attribute".into()),
        }
        Ok(())
    }
}

fn activity(v: &Value) -> Result<Activity, String> {
    match v.as_str().map(bare) {
        Some("idle") => Ok(Activity::Idle),
        Some("work") => Ok(Activity::Work),
        Some("meet") => Ok(Activity::Meet),
        Some("rest") => Ok(Activity::Rest),
        Some("play") => Ok(Activity::Play),
        _ => Err(format!("unsupported villager activity {v}")),
    }
}

/// `OverrideModifier` takes the attribute's range-checked value codec.
/// `FloatModifier` uses a plain float, including `FloatWithAlpha.value`.
/// Only the alpha and the result after all layers are range constrained.
fn number(base: f32, op: &str, v: &Value, max: f32) -> Result<f32, String> {
    if op == "alpha_blend" && v.is_object() {
        let alpha = v.get("alpha").map(float).transpose()?.unwrap_or(1.0);
        if !(0.0..=1.0).contains(&alpha) {
            return Err("alpha must be in 0..=1".into());
        }
        return Ok(base + alpha * (float(&v["value"])? - base));
    }
    let x = float(v)?;
    let value = match op {
        "override" if !(0.0..=max).contains(&x) => return Err(format!("expected a value in 0..={max}")),
        "override" => x,
        "alpha_blend" => base + (x - base),
        "add" => base + x,
        "subtract" => base - x,
        "multiply" => base * x,
        "minimum" => base.min(x),
        "maximum" => base.max(x),
        _ => return Err(format!("unknown float modifier {op:?}")),
    };
    Ok(value)
}

impl Dimension {
    pub fn gameplay(self) -> &'static Gameplay {
        static OVERWORLD: Gameplay = Gameplay::new(Some(Dimension::Overworld));
        static NETHER: Gameplay = Gameplay::new(Some(Dimension::Nether));
        static END: Gameplay = Gameplay::new(Some(Dimension::End));
        match self {
            Self::Overworld => &OVERWORLD,
            Self::Nether => &NETHER,
            Self::End => &END,
            Self::Custom(d) => &d.definition().rules.gameplay,
        }
    }

    pub fn water_evaporates(self) -> bool {
        self.gameplay().water_evaporates
    }

    pub fn fast_lava(self) -> bool {
        self.gameplay().fast_lava
    }

    pub fn respawn_anchor_works(self) -> bool {
        self.gameplay().respawn_anchor_works
    }

    pub fn bed_rule(self, straw: bool) -> &'static BedRule {
        let rules = self.gameplay();
        if straw { &rules.straw_bed_rule } else { &rules.bed_rule }
    }

    /// Java's `Level.isBrightOutside` and `isDarkOutside` both return
    /// false at fixed time, even when the sky is lit or fully darkened.
    pub fn is_bright_outside(self, sky_darken: u8) -> bool {
        !self.has_fixed_time() && sky_darken < 4
    }

    pub fn is_dark_outside(self, sky_darken: u8) -> bool {
        !self.has_fixed_time() && sky_darken >= 4
    }

    /// Whether a saved bed might be valid, before the level and block load.
    pub fn bed_works(self) -> bool {
        [false, true].into_iter().any(|straw| self.bed_rule(straw).spawn != When::Never)
    }

    /// `ServerPlayer.findRespawnAndUseSpawnBlock` rechecks the actual bed's
    /// spawn rule at the time of respawn, including `when_dark`.
    pub fn can_respawn_at_bed(self, straw: bool, sky_darken: u8) -> bool {
        self.bed_rule(straw).can_set_spawn(self.is_dark_outside(sky_darken))
    }

    pub fn cat_gift_chance(self, ticks: u32) -> f32 {
        let base = self.gameplay().cat_waking_up_gift_chance;
        if self.has_day_timeline() && crate::simulation::sleep::cats_bring_gifts(ticks) { base.max(0.7) } else { base }
    }

    pub fn monsters_burn(self, ticks: u32) -> bool {
        self.gameplay().monsters_burn || (self.has_day_timeline() && !(12542..23460).contains(&(ticks % 24000)))
    }

    pub fn turtle_hatch_chance(self, ticks: u32) -> f32 {
        let base = self.gameplay().turtle_egg_hatch_chance;
        if self.has_day_timeline() {
            base.max(if (21062..21905).contains(&(ticks % 24000)) { 1.0 } else { 0.002 })
        } else {
            base
        }
    }

    pub fn villager_activity(self, tick: u32, baby: bool) -> Activity {
        if self.timelines().villagers {
            crate::entity::villager::schedule_activity(tick, baby)
        } else if baby {
            self.gameplay().baby_villager_activity
        } else {
            self.gameplay().villager_activity
        }
    }
}

impl crate::world::World {
    /// Only Overworld-family biomes contribute these two attributes.
    /// Ignore the Overworld climate sampler on other terrain, but honor
    /// explicit biome edits in any level.
    fn overworld_attribute_biome(&self, p: IVec3) -> Option<Biome> {
        if let Some(id) = self.biome_edits.get(p) {
            return Biome::from_name(id);
        }
        (self.generator.shape == Dimension::Overworld).then(|| self.generated_biome(p))
    }

    pub(crate) fn increased_fire_burnout_at(&self, p: IVec3) -> bool {
        self.generator.dimension.gameplay().increased_fire_burnout
            || self.overworld_attribute_biome(p).is_some_and(Biome::increased_fire_burnout)
    }

    pub(crate) fn snow_golem_melts_at(&self, p: IVec3) -> bool {
        self.generator.dimension.gameplay().snow_golem_melts
            || self.overworld_attribute_biome(p).is_some_and(Biome::snow_golem_melts)
    }
}
