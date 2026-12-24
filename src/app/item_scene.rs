//! v1.8 Track 3 (DEF-05): what a resource pack's item model properties read
//! of the world and the local player, gathered once a frame (Java reads
//! them from the `ClientLevel` and the `ItemOwner` as each stack is drawn).

use super::Game;
use voxelcraft::resource_pack::models::{Scene, Using, items_active, set_scene};

impl Game {
    /// Hands the item properties this frame's state. Nothing is gathered
    /// while no pack changes an item.
    pub(super) fn feed_item_scene(&self) {
        if !items_active() {
            return;
        }
        let session = &self.session;
        let selected = self.body.actions.selected;
        // `EnvironmentAttributes.SUN_ANGLE` (the Overworld's; 0 elsewhere).
        let ticks = (self.day_time.rem_euclid(1.0) * 24_000.0).floor() as u32;
        let overworld = self.dimension == crate::world::terrain::Dimension::Overworld;
        let sun_angle = if overworld { crate::simulation::lighting::sun_angle(ticks) } else { 0.0 };
        let viewer = self.lan.profile.as_str();
        set_scene(Scene {
            tick: self.clock.ticks(),
            dial: Some(self.dial_of(&session.player)),
            sun_angle,
            moon_phase: self.day_count.rem_euclid(8) as u8,
            selected: session.inventory.get(selected),
            offhand: session.inventory.offhand,
            carried: session.inventory.cursor,
            using: session.item_in_use(selected).map(|(stack, used, duration)| Using {
                stack,
                used,
                remaining: duration.saturating_sub(used),
            }),
            left_handed: self.settings.left_handed,
            shift: self.modifiers.shift_key(),
            fishing: self.mobs.entities.has_bobber(self.own_id()),
            team: self.scoreboard.team_of(viewer).and_then(|t| t.color).map(|c| c.rgb()),
            frozen: !self.tick_rate.runs_normally(),
            keys: Vec::new(),
            cooldowns: Vec::new(),
        });
    }
}
