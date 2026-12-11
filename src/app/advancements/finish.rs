//! v1.4: what happens when a player completes an advancement.

use crate::app::Game;
use voxelcraft::advancement::{self, AdvancementId};

impl Game {
    /// Takes the advancements every player this game runs completed since the
    /// last tick (`Progress::take_completed`): the one place that does, so
    /// chat lines and toasts both start here.
    pub(in crate::app) fn finish_advancements(&mut self) {
        // v1.11 Track 0: a dedicated server has no host to finish any for.
        self.finish_advancements_of(self.has_host());
    }

    /// v1.10 Track 1: [`Game::finish_advancements`] for a background level
    /// the guests play in without the host: their announcements and
    /// rewards, in their own level, leaving the host's to its level.
    pub(in crate::app) fn finish_guest_advancements(&mut self) {
        self.finish_advancements_of(false);
    }

    fn finish_advancements_of(&mut self, host: bool) {
        // A LAN guest's progress is its host's to run.
        if self.lan.client.is_some() {
            return;
        }
        let mut completed: Vec<(String, AdvancementId)> = Vec::new();
        if host {
            for id in self.session.advancements.take_completed() {
                self.show_advancement_toast(id);
                completed.push((self.lan.profile.clone(), id));
            }
        }
        let host_count = completed.len();
        for (name, bot) in &mut self.agents.players {
            for id in bot.agent.session.advancements.take_completed() {
                completed.push((name.clone(), id));
            }
        }
        // v1.5 Track 5: a split-screen player's toast, in their own view.
        for (name, id) in &completed[host_count..] {
            self.show_split_advancement_toast(name, *id);
        }
        // v1.8 Track 6: `PlayerAdvancements.award` announces from the
        // holder it was given, so a reward function that reloads the packs
        // (which renumbers the registry) can't change the line. The lines
        // are written before the rewards run and sent after them, Java's
        // order (`rewards().grant`, then `broadcastSystemMessage`), with
        // the rule as it stood on completion.
        let show = self.gamerules.bool("show_advancement_messages");
        // v1.8 Track 5: the player's display name and the advancement's,
        // with their styles.
        let lines = advancement::announcement_lines(&completed, show, |name| {
            voxelcraft::commands::player_display(&self.scoreboard, name)
        });
        // v1.7 Track 1: the loot and function rewards the sessions left
        // for the game (`AdvancementRewards.grant`).
        self.give_advancement_rewards(host);
        for line in lines {
            // v1.11 Track 1: a dedicated server logs it as its chat.
            if !self.console.echo {
                log::info!("{line}");
            }
            self.broadcast_chat(line);
        }
    }

    /// Rolls the loot and runs the function of every advancement a player
    /// of this game completed with such rewards, as that player.
    fn give_advancement_rewards(&mut self, host: bool) {
        let mut due: Vec<(String, AdvancementId)> = Vec::new();
        if host {
            due.extend(self.session.advancements.take_deferred().into_iter().map(|id| (self.lan.profile.clone(), id)));
        }
        for (name, bot) in self.agents.players.iter_mut().filter(|(_, b)| b.active) {
            due.extend(bot.agent.session.advancements.take_deferred().into_iter().map(|id| (name.clone(), id)));
        }
        if due.is_empty() {
            return;
        }
        let order = self.command_players();
        // v1.8 Track 6: each advancement's rewards are read before any
        // reward function runs: one that reloads the packs leaves the ids
        // of the rest naming other advancements.
        let due: Vec<(String, advancement::Rewards)> =
            due.into_iter().map(|(name, id)| (name, advancement::get(id).rewards.clone())).collect();
        self.run_as_server(|server| {
            for (name, rewards) in &due {
                if let Some(i) = order.iter().position(|n| n == name) {
                    server.advancement_rewards(i, rewards);
                }
            }
        });
        self.apply_command_outputs();
    }
}
