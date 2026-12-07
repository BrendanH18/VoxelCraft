//! v1.6 Track 5: the verdict on a world command before it goes to the game.
//!
//! The older world commands (`difficulty`, `gamerule`, `time` and the rest)
//! run on the game after the command server is done ([`super::Output::World`]),
//! so a command the game would turn down used to count as a success: a
//! command block's success count, `/execute store success` and `if`
//! chains saw 1. Java's commands fail inside the dispatcher, so the ones
//! the game can refuse are judged here first, the same way the game will:
//! `/difficulty` (`DifficultyCommand.setDifficulty`: the difficulty already
//! set fails, any other succeeds with result 0, and Hardcore stays on Hard)
//! and `/gamerule` (an unknown rule or a value the rule can't take fails).

use super::Server;
use crate::agent::Command;
use crate::simulation::difficulty::set_by_command;

/// Whether `line` succeeds, and Java's result for it.
pub(super) fn check(server: &mut Server, line: &str) -> Result<i32, String> {
    match Command::parse(line)? {
        Command::Difficulty(wanted) => {
            let Some(current) = server.difficulty else { return Ok(0) };
            let (now, _) = set_by_command(current, wanted, server.hardcore)?;
            // A later command in the same run sees the change.
            server.difficulty = Some(now);
            server.peaceful = now == crate::simulation::difficulty::Difficulty::Peaceful;
            Ok(0)
        }
        Command::GameRule { name, value: None } => {
            server.rules.get(&name).ok_or_else(|| crate::rules::GameRules::unknown(&name))?;
            Ok(1)
        }
        Command::GameRule { name, value: Some(text) } => {
            server.rules.clone().set(&name, &text)?;
            Ok(1)
        }
        _ => Ok(1),
    }
}

#[cfg(test)]
mod tests {
    use crate::simulation::difficulty::{Difficulty, set_by_command};

    #[test]
    fn difficulty_commands_fail_as_javas_do() {
        // The difficulty already set fails.
        assert_eq!(
            set_by_command(Difficulty::Normal, Difficulty::Normal, false),
            Err("The difficulty did not change; it is already set to Normal".into())
        );
        assert_eq!(
            set_by_command(Difficulty::Normal, Difficulty::Easy, false),
            Ok((Difficulty::Easy, "The difficulty has been set to Easy".into()))
        );
        // Hardcore: `/difficulty hard` fails, another succeeds and stays Hard.
        assert!(set_by_command(Difficulty::Hard, Difficulty::Hard, true).is_err());
        assert_eq!(
            set_by_command(Difficulty::Hard, Difficulty::Peaceful, true),
            Ok((Difficulty::Hard, "The difficulty has been set to Peaceful".into()))
        );
    }
}
