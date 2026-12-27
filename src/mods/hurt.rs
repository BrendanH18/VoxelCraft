//! v1.13 Track 5: `before.entity.hurt` and `entity.hurt`. Mobs, the dragon
//! and players are hurt in one function each, far from the game's lists, so
//! each of them carries a [`Gate`] to the mods while a mod listens.
//!
//! A hit is asked about once, after everything the game itself refuses (the
//! hurt cooldown, creative mode, a charging Wither) and before anything has
//! changed. Some code looks first whether a hit would land and deals it
//! afterwards, so the answer is remembered for the hit it was about.

use std::fmt;
use std::sync::{Mutex, PoisonError};

use glam::DVec3;
use serde_json::{Value, json};

use super::events::{Event, level_name, place_json};
use super::{Mods, names::Who};
use crate::entity::trident::Owner;
use crate::simulation::damage::{Cause, DamageType};
use crate::world::terrain::Dimension;

/// What a hit is, as far as whoever deals it knows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Told {
    /// Java's id of the damage type, without `minecraft:`.
    pub cause: &'static str,
    pub by: Option<Owner>,
    /// The hit's strength, where the first look has another number.
    pub amount: Option<f32>,
}

impl Told {
    pub const fn new(cause: &'static str, by: Option<Owner>) -> Told {
        Told { cause, by, amount: None }
    }
}

impl From<Cause> for Told {
    fn from(cause: Cause) -> Told {
        Told::new(cause.kind.id(), crate::simulation::death_message::attacker(cause))
    }
}

/// The entity being hit.
pub struct Victim {
    pub uuid: String,
    pub kind: String,
    pub pos: DVec3,
}

/// The answer for the last hit asked about.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Asked {
    tick: u64,
    told: Told,
    refused: bool,
}

/// The way to the mods from something that can be hurt.
pub struct Gate {
    mods: Mods,
    level: Dimension,
    /// A player's UUID and where they stand; a mob knows its own.
    player: Option<(String, DVec3)>,
    /// What the code that is about to deal a hit knows of it.
    pub expected: Option<Told>,
    asked: Mutex<Option<Asked>>,
    /// Vetoes the player's shield or damage path acted on, including cached answers.
    player_vetoes: u32,
}

impl fmt::Debug for Gate {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "Gate({:?})", self.level)
    }
}

impl Clone for Gate {
    fn clone(&self) -> Self {
        Gate {
            mods: self.mods.clone(),
            level: self.level,
            player: self.player.clone(),
            expected: self.expected,
            asked: Mutex::new(*self.asked()),
            player_vetoes: self.player_vetoes,
        }
    }
}

impl Gate {
    pub fn new(mods: &Mods, level: Dimension) -> Gate {
        Gate { mods: mods.clone(), level, player: None, expected: None, asked: Mutex::new(None), player_vetoes: 0 }
    }

    pub fn of_player(mods: &Mods, who: Who, pos: DVec3) -> Gate {
        Gate { player: Some((who.uuid, pos)), ..Gate::new(mods, who.level) }
    }

    /// Whose this is and where they are now. The last answer is kept.
    pub fn move_player(&mut self, mods: &Mods, who: Who, pos: DVec3) {
        (self.mods, self.level, self.player) = (mods.clone(), who.level, Some((who.uuid, pos)));
    }

    pub fn level(&self) -> Dimension {
        self.level
    }

    fn asked(&self) -> std::sync::MutexGuard<'_, Option<Asked>> {
        self.asked.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn fields(&self, victim: Victim, amount: f32, told: Told) -> Value {
        json!({
            "level": level_name(self.level),
            "pos": place_json(victim.pos),
            "entity": victim.uuid,
            "type": victim.kind,
            "amount": amount,
            "cause": format!("minecraft:{}", told.cause),
            "attacker": self.mods.owner_json(self.level, told.by),
        })
    }

    /// Whether a mod refuses a hit that would land. `/kill` can't be
    /// refused, so it isn't asked about.
    pub fn refuses(&self, amount: f32, told: Told, victim: impl FnOnce() -> Victim) -> bool {
        if !self.mods.wants_before(Event::EntityHurt) || told.cause == DamageType::GenericKill.id() {
            return false;
        }
        let amount = told.amount.unwrap_or(amount);
        let told = Told { amount: Some(amount), ..told };
        let tick = self.mods.tick();
        if let Some(a) = self.asked().filter(|a| a.tick == tick && a.told == told) {
            return a.refused;
        }
        // It is whoever hits that does too much, not who is hit.
        let _by = self.mods.acting_owner(told.by);
        let refused = self.mods.ask(Event::EntityHurt, || self.fields(victim(), amount, told));
        *self.asked() = Some(Asked { tick, told, refused });
        refused
    }

    /// Forgets an answer that was yes: its hit is dealt, or was stopped by
    /// a shield, and the next one is another.
    pub fn done(&self) {
        let mut asked = self.asked();
        if asked.is_some_and(|a| !a.refused) {
            *asked = None;
        }
    }

    /// A hit landed: `amount` before armour, `dealt` what it took.
    pub fn landed(&self, amount: f32, dealt: f32, told: Told, victim: impl FnOnce() -> Victim) {
        self.done();
        if told.cause == DamageType::GenericKill.id() {
            return;
        }
        let _by = self.mods.acting_owner(told.by);
        self.mods.post(Event::EntityHurt, || {
            let mut fields = self.fields(victim(), amount, told);
            fields["dealt"] = dealt.into();
            fields
        });
    }

    /// The player this belongs to, as the one being hit.
    pub fn player(&self) -> Victim {
        let (uuid, pos) = self.player.clone().unwrap_or_default();
        Victim { uuid, kind: "minecraft:player".into(), pos }
    }
}

impl Mods {
    /// Whether anything that can be hurt needs a [`Gate`]: a death is told
    /// with what the last hit was.
    #[inline]
    pub fn wants_hurt(&self) -> bool {
        self.is_on()
            && (self.wants(Event::EntityHurt) || self.wants_before(Event::EntityHurt) || self.wants(Event::EntityDied))
    }

    /// The server's ticks since the world opened, 0 without mods.
    pub fn tick(&self) -> u64 {
        self.0.as_ref().map_or(0, |s| s.tick())
    }
}

/// The start of one damage attempt, before a shield can change the amount.
pub struct HurtCheck(u32);

/// The player's side, for `Vitals::hurt` and the shield.
impl crate::simulation::survival::Vitals {
    /// The gate may first be installed during this hit.
    pub fn begin_hurt_check(&self) -> HurtCheck {
        HurtCheck(self.gate.as_ref().map_or(0, |g| g.player_vetoes))
    }

    /// A spear still pushes through a shield or the hurt cooldown. Only a
    /// veto used during this attempt cancels the push, whatever the amount.
    pub fn mod_refused_player_hit(&self, start: HurtCheck) -> bool {
        self.gate.as_ref().is_some_and(|g| g.player_vetoes != start.0)
    }

    /// Whether a mod refuses this hit of `amount`.
    pub(crate) fn mods_refuse(&mut self, amount: f32, told: impl Into<Told>) -> bool {
        let Some(g) = &mut self.gate else { return false };
        let refused = g.refuses(amount, told.into(), || g.player());
        if refused {
            g.player_vetoes = g.player_vetoes.wrapping_add(1);
        }
        refused
    }

    /// Whether a mod refuses a hit a shield is about to stop, by what the
    /// caller said of it ([`crate::session::PlayerSession::expect_hit`]).
    pub(crate) fn mods_refuse_expected(&mut self, amount: f32) -> bool {
        let Some(told) = self.gate.as_ref().and_then(|g| g.expected) else { return false };
        let refused = self.mods_refuse(amount, told);
        if !refused && let Some(g) = &self.gate {
            g.done();
        }
        refused
    }

    /// Tells the mods of a hit that landed.
    pub(crate) fn mods_hear_hit(&self, amount: f32, dealt: f32, cause: Cause) {
        if let Some(g) = &self.gate {
            g.landed(amount, dealt, cause.into(), || g.player());
        }
    }
}
