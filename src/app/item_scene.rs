//! v1.8 Track 3 (DEF-05): what a resource pack's item model properties read
//! of the world and the local player, gathered once a frame (Java reads
//! them from the `ClientLevel` and the `ItemOwner` as each stack is drawn).

use super::Game;
use voxelcraft::resource_pack::models::{Scene, Using, items_active, set_scene};

impl Game {
    /// Hands the item properties this frame's state. Nothing is gathered
    /// while no pack changes an item.
    pub(super) fn feed_item_scene(&self) {
        self.feed_player_items(&self.session, self.body.actions.selected, &self.lan.profile, self.settings.left_handed);
    }

    pub(super) fn feed_player_items(
        &self,
        session: &voxelcraft::session::PlayerSession,
        selected: usize,
        viewer: &str,
        left_handed: bool,
    ) {
        if !items_active() {
            return;
        }
        // Both properties use the same dimension attributes as the sky.
        let ticks = (self.day_time.rem_euclid(1.0) * 24_000.0).floor() as u32;
        let sun_angle = self.dimension.visual_sun_angle(ticks);
        let host = std::ptr::eq(session, &self.session);
        set_scene(Scene {
            tick: self.clock.ticks(),
            dial: Some(self.dial_of(&session.player)),
            sun_angle,
            moon_phase: self.dimension.visual_moon_phase(self.day_count),
            selected: session.inventory.get(selected),
            offhand: session.inventory.offhand,
            carried: session.inventory.cursor,
            using: session.item_in_use(selected).map(|(stack, used, duration)| Using {
                stack,
                used,
                remaining: duration.saturating_sub(used),
            }),
            left_handed,
            shift: host && self.modifiers.shift_key(),
            fishing: self.mobs.entities.has_bobber(if host { self.own_id() } else { session.id }),
            team: self.scoreboard.team_of(viewer).and_then(|t| t.color).map(|c| c.rgb()),
            frozen: !self.tick_rate.runs_normally(),
            keys: Vec::new(),
            cooldowns: Vec::new(),
        });
    }
}
