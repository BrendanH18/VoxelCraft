//! v1.4: what happens when a player completes an advancement.

use crate::app::Game;
use voxelcraft::advancement::{self, AdvancementId};

impl Game {
    /// Takes the advancements every player this game runs completed since the
    /// last tick (`Progress::take_completed`): the one place that does, so
    /// chat lines and toasts both start here.
    pub(in crate::app) fn finish_advancements(&mut self) {
        // A LAN guest's progress is its host's to run.
        if self.lan.client.is_some() {
            return;
        }
        let mut completed: Vec<(String, AdvancementId)> = Vec::new();
        for id in self.session.advancements.take_completed() {
            self.show_advancement_toast(id);
            completed.push((self.lan.profile.clone(), id));
        }
        for (name, bot) in &mut self.agents.players {
            for id in bot.agent.session.advancements.take_completed() {
                completed.push((name.clone(), id));
            }
        }
        let show = self.gamerules.bool("show_advancement_messages");
        for (name, id) in completed {
            let advancement = advancement::get(id);
            if advancement.announce && show {
                let line = advancement.announcement(&name);
                log::info!("{line}");
                self.broadcast_chat(&line);
            }
        }
    }
}
