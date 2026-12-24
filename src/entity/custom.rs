//! v1.13 Track 3 (custom mobs): what being one of `mods::mobs` changes about
//! a living mob. A mob keeps its `MobKind`, body, sounds and goals; the
//! definition replaces its name, health, attack, speed, follow range, loot
//! table, fire immunity and daylight burning.
//!
//! Every question here starts with [`Mob::custom_def`], one null test for a
//! mob that isn't a custom one.
//!
//! What follows the base, and what ends a custom mob:
//! - A conversion (a zombie that drowns, a pig struck by lightning, a cured
//!   zombie villager) makes a mob of another kind, which is Java's own. The
//!   custom mob is over, also when it later turns back.
//! - Growing up and taming keep it. The file's health holds wild or tame.
//! - Breeding two of the same custom mob gives a custom baby; any other pair
//!   gives the base's ([`Mob::inherit_custom`]).
//! - A cube's split gives custom pieces, and a zombie's call for help brings
//!   more of its own.
//! - An egg laid, spawn or roe hatches as the base, and a bucket doesn't pick
//!   a custom mob up, since neither can say what it holds.

use super::{Entities, Mob, MobKind};
use crate::mods::mobs::{self, Custom, Definition};

pub(super) mod spawning;

/// Why a mob can't be made a custom one ([`Entities::set_mob_variant`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VariantError {
    /// No mob has that UUID in this level.
    NoMob,
    /// No mod defines the id.
    Unknown(String),
    /// The custom mob is made from another kind than this mob's.
    Base { variant: String, base: MobKind, mob: MobKind },
}

impl std::fmt::Display for VariantError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            VariantError::NoMob => f.write_str("there is no such mob here"),
            VariantError::Unknown(id) => write!(f, "no custom mob is called {id}"),
            VariantError::Base { variant, base, mob } => {
                write!(f, "{variant} is made from a {}, and this mob is a {}", base.name(), mob.name())
            }
        }
    }
}

impl std::error::Error for VariantError {}

/// What `/summon` takes: one of the game's mobs or a mod's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Summoned {
    pub kind: MobKind,
    pub custom: Option<&'static Definition>,
}

impl Summoned {
    /// The mob an entity id names, with or without `minecraft:`.
    pub fn from_id(id: &str) -> Option<Self> {
        match mobs::find(id) {
            Some(def) => Some(Self { kind: def.base, custom: Some(def) }),
            None => MobKind::from_name(id).map(|kind| Self { kind, custom: None }),
        }
    }

    /// Every id [`Self::from_id`] takes, for a command's suggestions.
    pub fn ids() -> impl Iterator<Item = String> {
        let custom = mobs::all().into_iter().map(|d| d.id.clone());
        MobKind::ALL.iter().map(|k| k.name().replace(' ', "_")).chain(custom)
    }
}

/// An id as an error quotes it, in the `minecraft` namespace when it has none.
pub fn full_id(id: &str) -> String {
    if id.contains(':') { id.to_string() } else { format!("minecraft:{id}") }
}

impl Mob {
    /// What it carries of the custom mob it is, its mod installed or not.
    #[inline]
    pub fn custom(&self) -> Option<&Custom> {
        self.custom.as_deref().filter(|c| c.holds(self.kind))
    }

    /// The definition of the custom mob it is, when its mod is installed.
    #[inline]
    pub fn custom_def(&self) -> Option<&'static Definition> {
        self.custom()?.definition()
    }

    /// `mod_id:name` of the custom mob it is, its mod installed or not.
    pub fn custom_id(&self) -> Option<&str> {
        self.custom().map(Custom::id)
    }

    /// The name of its type: a custom mob's own, else the kind's Java name.
    /// v1.13 Track 8: a language file's `entity.<mod>.<mob>` before the one
    /// in its definition.
    pub fn type_name(&self) -> String {
        let translated = |c: &Custom| crate::resource_pack::lang::get(&format!("entity.{}", c.id().replace(':', ".")));
        match self.custom().and_then(|c| translated(c).or_else(|| c.name().map(str::to_string))) {
            Some(name) => name,
            None => crate::simulation::death_message::mob_name(self.kind),
        }
    }

    /// `Entity.getName` as plain text: a name tag's name, else its type's.
    pub fn shown_name(&self) -> String {
        self.name.as_str().map_or_else(|| self.type_name(), str::to_string)
    }

    /// Makes it the custom mob `def`, or its base with `None`, keeping its
    /// share of health. False when `def` is made from another kind.
    pub fn set_custom(&mut self, def: Option<&'static Definition>) -> bool {
        if def.is_some_and(|d| d.base != self.kind) {
            return false;
        }
        let share = self.health / self.max_health().max(f32::MIN_POSITIVE);
        self.custom = def.map(|d| Box::new(Custom::new(d)));
        if self.alive() {
            self.health = (self.max_health() * share.clamp(0.0, 1.0)).max(f32::MIN_POSITIVE);
        }
        if self.fire_immune() {
            self.extinguish();
        }
        true
    }

    /// Ends a custom mob whose kind a conversion changed.
    #[inline]
    pub(super) fn drop_outgrown_custom(&mut self) {
        if self.custom.as_deref().is_some_and(|c| !c.holds(self.kind)) {
            self.custom = None;
        }
    }

    /// The `max_health` base a definition gives: a cube's pieces keep Java's
    /// proportions (health by the square of the size), and a leader zombie
    /// its bonus.
    pub(super) fn custom_health(&self) -> Option<f32> {
        let health = self.custom_def()?.health?;
        Some(match self.kind {
            MobKind::SulfurCube => (health * self.size_share()).max(1.0),
            MobKind::Slime | MobKind::MagmaCube => (health * self.size_share().powi(2)).max(1.0),
            _ => self.leader_max_health(health),
        })
    }

    /// Its size over the one a definition's numbers are for.
    fn size_share(&self) -> f32 {
        f32::from(self.size) / f32::from(super::mob::speed::full_size(self.kind))
    }

    /// Its attack before weapons, effects and difficulty: `game`, the kind's
    /// own, or the definition's.
    pub(super) fn attack_base(&self, game: f32) -> f32 {
        match self.custom_def().and_then(|d| d.attack) {
            None => game,
            Some(a) if matches!(self.kind, MobKind::Slime | MobKind::MagmaCube) => a as f32 * self.size_share(),
            Some(a) => a as f32,
        }
    }

    /// How far it looks for a target: `game`, or the definition's.
    #[inline]
    pub(super) fn target_range(&self, game: f64) -> f64 {
        self.custom_def().and_then(|d| d.follow_range).unwrap_or(game)
    }

    /// `Entity.fireImmune`.
    pub fn fire_immune(&self) -> bool {
        self.custom_def().and_then(|d| d.fire_immune).unwrap_or_else(|| self.kind.fire_immune())
    }

    /// Whether direct sunlight sets it alight (`#burn_in_daylight`).
    pub(super) fn burns_in_sun(&self) -> bool {
        self.custom_def().and_then(|d| d.burns_in_daylight).unwrap_or_else(|| self.kind.burns_in_sun())
    }

    /// Whether a custom mob's own immunity refuses the hit being applied
    /// (`Entity.isInvulnerableToBase`: `fireImmune` and `#is_fire`). Kinds
    /// Java makes immune are never handed a fire hit in the first place.
    pub(super) fn custom_refuses_hit(&self) -> bool {
        self.custom.is_some()
            && self.hit_cause.is_some_and(|c| c.is(crate::simulation::damage::DamageTag::IsFire))
            && self.custom_def().and_then(|d| d.fire_immune) == Some(true)
    }

    /// What a save writes: the id alone, so an update to the mod changes the
    /// mobs already in a world.
    pub(super) fn save_custom(&self, v: &mut serde_json::Value) {
        if let Some(id) = self.custom_id() {
            v["custom"] = serde_json::json!(id);
        }
    }

    /// Reads [`Self::save_custom`]. An id no installed mod defines stays on
    /// the mob, which is its base until the mod is back.
    pub(super) fn load_custom(&mut self, v: &serde_json::Value) {
        self.custom = v["custom"].as_str().and_then(|id| Custom::named(id, self.kind)).map(Box::new);
    }

    /// What a LAN guest is told: the id and the name, so one without the mod
    /// shows the base under the right name.
    pub(super) fn custom_look(&self, v: &mut serde_json::Value) {
        if let Some(c) = self.custom() {
            v["custom"] = serde_json::json!({"id": c.id(), "name": c.name()});
        }
    }

    /// Applies [`Self::custom_look`] on a guest.
    pub(super) fn apply_custom_look(&mut self, v: &serde_json::Value) {
        let c = &v["custom"];
        let Some(id) = c["id"].as_str() else {
            self.custom = None;
            return;
        };
        // The look comes once a second: keep what is there when it's the same.
        if self
            .custom()
            .is_some_and(|now| now.id() == id && (now.definition().is_some() || now.name() == c["name"].as_str()))
        {
            return;
        }
        self.custom = Custom::from_host(id, c["name"].as_str(), self.kind).map(Box::new);
    }
}

impl Mob {
    /// Makes this baby its parents' custom mob when both are the same one,
    /// their mod installed or not. Any other pair has the base's baby.
    pub(super) fn inherit_custom(&mut self, a: &Mob, b: &Mob) {
        let (Some(first), Some(second)) = (a.custom(), b.custom()) else { return };
        if first.id() == second.id() && first.holds(self.kind) {
            self.custom = a.custom.clone();
            self.health = self.max_health();
        }
    }
}

/// The kind whose built-in drops a table id names (`minecraft:entities/…`).
pub(super) fn drops_of(table: &str) -> Option<MobKind> {
    let path = table.strip_prefix("minecraft:entities/")?;
    MobKind::ALL.into_iter().find(|&k| super::draw_distance::java_name(k) == path)
}

impl Entities {
    /// Makes the mob just spawned at the end of the list the custom mob
    /// `def`, at full health.
    pub fn dress_last(&mut self, def: &'static Definition) {
        self.dress(self.mobs.len().wrapping_sub(1), def);
    }

    /// [`Entities::dress_last`] for mob `idx`.
    pub fn dress(&mut self, idx: usize, def: &'static Definition) {
        if let Some(m) = self.mobs.get_mut(idx).filter(|m| m.kind == def.base) {
            m.custom = Some(Box::new(Custom::new(def)));
            m.health = m.max_health();
        }
    }

    /// Spawns the custom mob `def` at `pos` as `/summon` spawns its base, and
    /// returns its place in `mobs`.
    pub fn spawn_custom(&mut self, def: &'static Definition, pos: glam::DVec3) -> usize {
        self.spawn(def.base, pos);
        self.dress_last(def);
        self.mobs.len() - 1
    }

    /// `mob.variant`: makes the mob with this UUID the custom mob `id`, or
    /// its base with `None`. It keeps its share of health.
    pub fn set_mob_variant(&mut self, uuid: super::holder::Uuid, id: Option<&str>) -> Result<(), VariantError> {
        let def = match id {
            None => None,
            Some(id) => Some(mobs::find(id).ok_or_else(|| VariantError::Unknown(id.chars().take(97).collect()))?),
        };
        let m =
            self.mobs.iter_mut().find(|m| uuid.is_some() && m.uuid == uuid && m.alive()).ok_or(VariantError::NoMob)?;
        if m.set_custom(def) {
            return Ok(());
        }
        let d = def.expect("only a definition is refused");
        Err(VariantError::Base { variant: d.id.clone(), base: d.base, mob: m.kind })
    }

    /// The loot table the dead mob of `kind` at `pos` has as a custom mob.
    pub(super) fn custom_loot_table(&self, kind: MobKind, pos: glam::DVec3) -> Option<&'static str> {
        if !mobs::any() {
            return None;
        }
        let i = self.dead_mob_at(kind, pos)?;
        self.mobs[i].custom_def()?.loot_table.as_deref()
    }

    /// The mob that just died there: of the dead mobs of its kind at `pos`,
    /// the one dead the shortest time, the latest on a tie (an earlier corpse
    /// may still lie there).
    pub(super) fn dead_mob_at(&self, kind: MobKind, pos: glam::DVec3) -> Option<usize> {
        self.mobs
            .iter()
            .enumerate()
            .filter(|(_, m)| m.kind == kind && !m.alive() && m.pos.distance_squared(pos) < 0.01)
            .min_by(|(a, x), (b, y)| {
                let (x, y) = (x.dying.unwrap_or(0.0), y.dying.unwrap_or(0.0));
                x.total_cmp(&y).then(b.cmp(a))
            })
            .map(|(i, _)| i)
    }
}

#[cfg(test)]
pub(super) mod tests;
