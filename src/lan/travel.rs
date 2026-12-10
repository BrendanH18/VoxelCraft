//! v1.10 Track 1: each LAN player in a level of their own, as Java's
//! `ServerPlayer`s are. The rules the desktop host and the headless harness
//! share: a player's own portal count and cooldown, where a portal takes
//! them, the level their respawn is in, and the level a saved profile names.
//! See `docs/verification/2026-12-10-v1.10-track-1-per-player-dimensions.md`.

use glam::IVec3;

use crate::world::portal::{PortalKind, PortalProcessor};
use crate::world::terrain::Dimension;

/// `Player.getDimensionChangingDelay`: 10 ticks.
pub const PLAYER_PORTAL_COOLDOWN: u32 = 10;

/// The profile key of the level a player is in (Java's player data
/// `Dimension`). Profiles saved before v1.10 have it too: the host's
/// dimension, which every player shared then.
pub const DIMENSION_KEY: &str = "dimension";

/// The profile key of `ServerPlayer.seenCredits`, written once a player has
/// seen the End credits.
pub const SEEN_CREDITS_KEY: &str = "seen_credits";

/// One player's `Entity.portalProcess` and `portalCooldown`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PlayerPortal {
    count: PortalProcessor,
    cooldown: u32,
}

impl PlayerPortal {
    /// `Entity.setAsInsidePortal`, from the portal block the player's box
    /// is in after its move (`entityInside`; an End gateway only when it
    /// let them in): on cooldown it only restarts the cooldown, otherwise
    /// the count for `kind` is marked inside at `cell`.
    pub fn inside(&mut self, kind: PortalKind, cell: IVec3) {
        if self.cooldown > 0 {
            self.cooldown = PLAYER_PORTAL_COOLDOWN;
        } else {
            self.count.enter(kind, cell);
        }
    }

    /// `Entity.handlePortal` at the start of the player's tick: the
    /// cooldown runs down, and the count counts the tick the player was
    /// last marked inside, or runs down 4. `delay` is a Nether portal's
    /// `getPortalTransitionTime` (80 ticks for a survivor); End portals and
    /// gateways take none. Returns the portal and the cell it was entered
    /// at when the player goes, the cooldown set again
    /// (`processPortalCooldown`, `setPortalCooldown`).
    pub fn process(&mut self, allowed: bool, delay: u32) -> Option<(PortalKind, IVec3)> {
        self.cooldown = self.cooldown.saturating_sub(1);
        let (kind, entry) = (self.count.kind(), self.count.entry());
        let delay = if kind == PortalKind::Nether { delay } else { 0 };
        if !self.count.process(allowed, delay) {
            return None;
        }
        self.cooldown = PLAYER_PORTAL_COOLDOWN;
        Some((kind, entry))
    }

    /// Arrived somewhere new (a trip, a respawn): Java's new `ServerPlayer`
    /// or teleport keeps the cooldown it set and drops a count running.
    pub fn arrived(&mut self) {
        self.count = PortalProcessor::default();
        self.cooldown = self.cooldown.max(PLAYER_PORTAL_COOLDOWN);
    }

    /// `portalTime`: ticks counted, 0 with no count running.
    pub fn time(&self) -> u32 {
        self.count.time()
    }
}

/// The level a portal of `kind` takes a player to from `from`:
/// `NetherPortalBlock.getPortalDestination` (the Nether from anywhere but
/// the Nether, R9), `EndPortalBlock.getPortalDestination` (out of the End
/// to the Overworld respawn, else into the End); `None` for an End
/// gateway, which keeps the player in the End.
pub fn destination(kind: PortalKind, from: Dimension) -> Option<Dimension> {
    match kind {
        PortalKind::Nether => Some(from.other()),
        PortalKind::End if from == Dimension::End => Some(Dimension::Overworld),
        PortalKind::End => Some(Dimension::End),
        PortalKind::Gateway => None,
    }
}

/// The level a saved profile is in ([`DIMENSION_KEY`]); `default` (the
/// host's) when it names none or one this game doesn't know. As Java's
/// `PlayerList.placeNewPlayer`, which puts a player whose level is gone in
/// the Overworld, a profile is never lost to a bad name.
pub fn profile_dimension(profile: &serde_json::Value, default: Dimension) -> Dimension {
    profile[DIMENSION_KEY].as_str().and_then(Dimension::from_name).unwrap_or(default)
}

/// `ServerPlayer.findRespawnPositionAndUseSpawnBlock`'s level: a respawn
/// anchor is in the Nether; a bed, a set spawn point and the world spawn
/// are in the Overworld.
pub fn respawn_dimension(anchor: bool) -> Dimension {
    if anchor { Dimension::Nether } else { Dimension::Overworld }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_player_goes_through_a_nether_portal_after_its_delay_and_cools_down() {
        let mut portal = PlayerPortal::default();
        let cell = IVec3::new(3, 70, -2);
        // A survivor stands in the portal: the count goes on the tick it
        // reaches the delay, the 81st marked tick.
        for tick in 0..80 {
            portal.inside(PortalKind::Nether, cell);
            assert_eq!(portal.process(true, 80), None, "tick {tick}");
        }
        portal.inside(PortalKind::Nether, cell);
        assert_eq!(portal.process(true, 80), Some((PortalKind::Nether, cell)));
        // Arrived in the exit portal: standing in it restarts the cooldown
        // rather than counting.
        portal.arrived();
        for _ in 0..30 {
            portal.inside(PortalKind::Nether, cell);
            assert_eq!(portal.process(true, 0), None);
        }
        // Out of it for the cooldown, then in again: a creative player's
        // delay of 0 takes them on the next tick.
        for _ in 0..PLAYER_PORTAL_COOLDOWN {
            assert_eq!(portal.process(true, 0), None);
        }
        portal.inside(PortalKind::Nether, cell);
        assert_eq!(portal.process(true, 0), Some((PortalKind::Nether, cell)));
    }

    #[test]
    fn stepping_out_runs_the_count_down_and_a_sleeper_stays() {
        let mut portal = PlayerPortal::default();
        let cell = IVec3::ZERO;
        for _ in 0..40 {
            portal.inside(PortalKind::Nether, cell);
            portal.process(true, 80);
        }
        assert_eq!(portal.time(), 40);
        portal.process(true, 80);
        assert_eq!(portal.time(), 36, "4 off a tick outside");
        // Not allowed (riding, dead or asleep): the count doesn't go.
        let mut end = PlayerPortal::default();
        end.inside(PortalKind::End, cell);
        assert_eq!(end.process(false, 80), None);
        end.inside(PortalKind::End, cell);
        assert_eq!(end.process(true, 80), Some((PortalKind::End, cell)), "an End portal takes no delay");
    }

    #[test]
    fn portals_lead_where_javas_do() {
        use Dimension::{End, Nether, Overworld};
        assert_eq!(destination(PortalKind::Nether, Overworld), Some(Nether));
        assert_eq!(destination(PortalKind::Nether, Nether), Some(Overworld));
        assert_eq!(destination(PortalKind::Nether, End), Some(Nether));
        assert_eq!(destination(PortalKind::End, Overworld), Some(End));
        assert_eq!(destination(PortalKind::End, End), Some(Overworld));
        assert_eq!(destination(PortalKind::Gateway, End), None);
        assert_eq!(respawn_dimension(true), Nether);
        assert_eq!(respawn_dimension(false), Overworld);
    }

    #[test]
    fn a_profile_names_its_level_and_old_or_bad_ones_take_the_hosts() {
        use Dimension::{End, Nether, Overworld};
        let p = serde_json::json!({"name": "Alex", "dimension": "nether"});
        assert_eq!(profile_dimension(&p, Overworld), Nether);
        assert_eq!(profile_dimension(&serde_json::json!({"name": "Alex"}), End), End);
        assert_eq!(profile_dimension(&serde_json::json!({"dimension": "the_moon"}), Overworld), Overworld);
    }
}
