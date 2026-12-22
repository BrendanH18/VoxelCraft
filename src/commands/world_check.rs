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

use super::{Output, Server, WorldCommand};
use crate::agent::Command;
use crate::entity::PlayerId;
use crate::simulation::difficulty::set_by_command;

/// Check `line`, queue what the game still has to do, and return Java's result.
pub(super) fn run(server: &mut Server, caller: PlayerId, line: String) -> Result<i32, String> {
    let result = match Command::parse(&line)? {
        Command::Difficulty(wanted) => {
            if let Some(current) = server.difficulty {
                let (now, message) = set_by_command(current, wanted, server.hardcore)?;
                if let Some(set) = &mut server.set_difficulty {
                    set(now)?;
                }
                // A later command in the same run sees the change.
                server.difficulty = Some(now);
                server.peaceful = now == crate::simulation::difficulty::Difficulty::Peaceful;
                if server.set_difficulty.is_some() {
                    server.say(message);
                    return Ok(0);
                }
            }
            0
        }
        Command::GameRule { name, value: None } => {
            server.rules.get(&name).ok_or_else(|| crate::rules::GameRules::unknown(&name))?;
            1
        }
        Command::GameRule { name, value: Some(text) } => {
            server.rules.clone().set(&name, &text)?;
            1
        }
        _ => 1,
    };
    let line = WorldCommand(line);
    // v1.13 Track 7: a mod's own reports to nobody.
    let quiet = server.allowance.is_some();
    server.outputs.push(if quiet { Output::SilentWorld(caller, line) } else { Output::World(caller, line) });
    Ok(result)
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
