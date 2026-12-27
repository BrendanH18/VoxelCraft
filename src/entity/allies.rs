//! v1.12 Track 5: `Entity.isAlliedTo` between two entities (Java 26.4
//! `Entity.isAlliedTo(Entity)`, `considersEntityAsAlly`, `isAlliedTo(Team)`,
//! `PlayerTeam.isAlliedTo`, and the overrides in `TamableAnimal` and
//! `Allay`): `a` and `b` are allies when either considers the other one.
//! An entity considers another an ally when both are on one scoreboard
//! team; a tame animal whose owner is in the level answers as its owner
//! does (the owner itself, or the owner's team), and an allay also
//! considers its liked player one. Combat targeting
//! (`TargetingConditions.forCombat`, `Sensor.isEntityAttackable`) refuses
//! an ally.
use super::mob::goals::Foe;
use super::{Ctx, Mob, MobKind, PlayerId, Target};

/// What `considersEntityAsAlly` reads of one side.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Ally {
    /// `getTeam`: its place among the scoreboard's teams.
    pub team: Option<u16>,
    /// The player this is, if it is one.
    pub player: Option<PlayerId>,
    /// `TamableAnimal.getRootOwner` while the owner is in the level, with
    /// the owner's team.
    pub owner: Option<(PlayerId, Option<u16>)>,
    /// `Allay`'s `LIKED_PLAYER`.
    pub liked: Option<PlayerId>,
}

fn same_team(a: Option<u16>, b: Option<u16>) -> bool {
    a.is_some() && a == b
}

impl Ally {
    /// A player's side.
    pub(crate) fn of_player(t: &Target) -> Self {
        Self { team: t.team.map(|(i, _)| i), player: Some(t.id), ..Self::default() }
    }

    /// `considersEntityAsAlly(other)`.
    fn considers(self, other: Self) -> bool {
        if other.player.is_some() && self.liked == other.player {
            return true;
        }
        if let Some((owner, owner_team)) = self.owner {
            return other.player == Some(owner) || same_team(owner_team, other.team);
        }
        same_team(self.team, other.team)
    }
}

/// `a.isAlliedTo(b)` (symmetric).
pub(crate) fn allied(a: Ally, b: Ally) -> bool {
    a.considers(b) || b.considers(a)
}

/// `TargetingConditions` checks alliances when picking a target, whereas
/// `TargetGoal.canContinueToUse` compares only the two `getTeam()` results.
/// A tame animal inherits its owner's team only if it has no team of its own.
pub(crate) fn allied_for_target(a: Ally, b: Ally, continuing: bool) -> bool {
    if !continuing {
        return allied(a, b);
    }
    let team = |side: Ally| side.team.or(side.owner.and_then(|(_, team)| team));
    same_team(team(a), team(b))
}

impl Mob {
    /// This mob's side of [`allied`], with `ctx` telling whether a tame
    /// animal's owner is in the level.
    pub(crate) fn ally(&self, ctx: &Ctx) -> Ally {
        let tamable = matches!(self.kind, MobKind::Wolf | MobKind::Cat | MobKind::Parrot);
        let owner = self
            .animal
            .as_ref()
            .and_then(|a| a.owner)
            .filter(|_| tamable)
            .and_then(|id| ctx.players.iter().find(|t| t.id == id))
            .map(|t| (t.id, t.team.map(|(i, _)| i)));
        Ally { team: self.team, player: None, owner, liked: self.allay.as_ref().and_then(|s| s.player) }
    }

    /// `isAlliedTo` a player.
    pub(crate) fn allied_to_player(&self, ctx: &Ctx, t: &Target) -> bool {
        allied(self.ally(ctx), Ally::of_player(t))
    }

    /// `isAlliedTo` another mob.
    pub(crate) fn allied_to_mob(&self, ctx: &Ctx, other: &Mob) -> bool {
        allied(self.ally(ctx), other.ally(ctx))
    }
}

impl From<super::nether::Foe> for Foe {
    fn from(f: super::nether::Foe) -> Self {
        match f {
            super::nether::Foe::Player(id) => Foe::Player(id),
            super::nether::Foe::Mob(uid) => Foe::Mob(uid),
        }
    }
}

impl super::Entities {
    /// `foe`'s side of [`allied`]: a player in `ctx`, or a mob by uid.
    pub(crate) fn foe_ally(&self, foe: impl Into<Foe>, ctx: &Ctx) -> Option<Ally> {
        match foe.into() {
            Foe::Player(id) => ctx.players.iter().find(|t| t.id == id).map(Ally::of_player),
            Foe::Mob(uid) => self.mobs.iter().find(|m| m.uid == uid).map(|m| m.ally(ctx)),
        }
    }

    /// Whether mob `i` `isAlliedTo` `foe`.
    pub(crate) fn allied_to_foe(&self, i: usize, foe: impl Into<Foe>, ctx: &Ctx) -> bool {
        self.foe_ally(foe, ctx).is_some_and(|o| allied(self.mobs[i].ally(ctx), o))
    }

    /// `TargetGoal.canContinueToUse`'s team check: `foe` is on mob `i`'s
    /// scoreboard team (`getTeam`, the team itself rather than
    /// `isAlliedTo`).
    pub(crate) fn teammate(&self, i: usize, foe: impl Into<Foe>, ctx: &Ctx) -> bool {
        let team = self.mobs[i].team;
        team.is_some() && self.foe_ally(foe, ctx).is_some_and(|o| o.team == team)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn teams_owners_and_liked_players_make_allies() {
        let p = |id: u32, team: Option<u16>| Ally { team, player: Some(PlayerId(id)), ..Ally::default() };
        let m = |team: Option<u16>| Ally { team, ..Ally::default() };
        // No team: nobody's ally.
        assert!(!allied(m(None), m(None)));
        assert!(!allied(m(None), p(1, None)));
        // One team.
        assert!(allied(m(Some(2)), m(Some(2))));
        assert!(allied(m(Some(2)), p(1, Some(2))));
        assert!(!allied(m(Some(2)), m(Some(3))));
        // A tame wolf answers as its owner: the owner, and the owner's
        // team, not its own.
        let wolf = Ally { team: Some(5), owner: Some((PlayerId(1), Some(2))), ..Ally::default() };
        assert!(allied(wolf, p(1, None)));
        assert!(allied(wolf, m(Some(2))));
        assert!(allied(wolf, p(7, Some(2))));
        // `other.considersEntityAsAlly(this)`: a mob on the wolf's own
        // team still counts it as an ally.
        assert!(allied(wolf, m(Some(5))));
        assert!(!allied(wolf, m(Some(9))));
        // An allay considers its liked player an ally.
        let allay = Ally { liked: Some(PlayerId(4)), ..Ally::default() };
        assert!(allied(allay, p(4, None)));
        assert!(!allied(allay, p(5, None)));
    }
}
