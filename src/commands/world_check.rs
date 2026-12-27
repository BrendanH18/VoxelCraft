//! v1.6 Track 5: the verdict on a world command before it goes to the game.
//!
//! The older world commands (`difficulty`, `gamerule`, `time` and the rest)
//! can defer effects to the game until after the command server is done,
//! so a command the game would turn down used to count as a success: a
//! command block's success count, `/execute store success` and `if`
//! chains saw 1. Java's commands fail inside the dispatcher, so the ones
//! the game can refuse are judged here first, the same way the game will:
//! `/difficulty` (`DifficultyCommand.setDifficulty`: the difficulty already
//! set fails, any other succeeds with result 0, and Hardcore stays on Hard)
//! and `/gamerule` (an unknown rule, invalid value or unchanged setting fails).

use super::{Output, Server, WorldCommand};
use crate::agent::Command;
use crate::entity::PlayerId;
use crate::rules::{GameRules, RuleValue};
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
        Command::GameRule { name, value } => {
            let value = match value {
                Some(text) => {
                    let value = server.rules.to_mut().set_by_command(&name, &text)?;
                    // Only the write needs replaying on the game. Report
                    // now to the right source, including command blocks.
                    server.outputs.push(Output::SilentWorld(caller, WorldCommand(line)));
                    server.say(format!("Set {name} to {value}"));
                    value
                }
                None => {
                    let value = server.rules.get(&name).ok_or_else(|| GameRules::unknown(&name))?;
                    server.answer(format!("{name} = {value}"));
                    value
                }
            };
            // Java 26.4.1 GameRuleCommand.setRule and queryRule both
            // return GameRule.getCommandResult. A zero is still a success.
            return Ok(match value {
                RuleValue::Bool(on) => i32::from(on),
                RuleValue::Int(n) => n,
            });
        }
        _ => 1,
    };
    let line = WorldCommand(line);
    // A mod's commands and a function's body give no world-command feedback.
    let quiet = server.allowance.is_some() || server.exec.silent;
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
