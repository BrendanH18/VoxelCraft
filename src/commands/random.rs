//! v1.6 Track 3: `/random` (`RandomCommand`): a value or a roll from a
//! range, drawn from the level random or a named random sequence, and the
//! sequences' resets.

use super::reader::{Parse, Range, Reader};
use super::{Server, Source};
use crate::loot_data::full_id;

/// A reset's `<seed> [<includeWorldSeed>] [<includeSequenceId>]`.
pub type Defaults = (i32, bool, bool);

#[derive(Clone, Debug, PartialEq)]
pub enum RandomCmd {
    /// `value|roll <range> [<sequence>]`.
    Sample { roll: bool, min: Option<i32>, max: Option<i32>, sequence: Option<String> },
    /// `reset * [<seed> …]`.
    ResetAll(Option<Defaults>),
    /// `reset <sequence> [<seed> …]`.
    Reset(String, Option<Defaults>),
}

impl RandomCmd {
    /// Whether the form needs `LEVEL_GAMEMASTERS`: a named sequence or a
    /// reset (`value`/`roll` alone are for everyone).
    pub fn needs_gamemaster(&self) -> bool {
        !matches!(self, RandomCmd::Sample { sequence: None, .. })
    }
}

pub fn parse(r: &mut Reader) -> Parse<RandomCmd> {
    r.space()?;
    let word = r.literal(&["reset", "roll", "value"])?;
    r.space()?;
    if word == "reset" {
        r.suggest(r.at, ["*"]);
        if r.eat('*') {
            return Ok(RandomCmd::ResetAll(defaults(r)?));
        }
        let id = full_id(r.id()?);
        return Ok(RandomCmd::Reset(id, defaults(r)?));
    }
    let range = Range::parse(r, true)?;
    let sequence = if r.more()? { Some(full_id(r.id()?)) } else { None };
    Ok(RandomCmd::Sample {
        roll: word == "roll",
        min: range.min.map(|n| n as i32),
        max: range.max.map(|n| n as i32),
        sequence,
    })
}

fn defaults(r: &mut Reader) -> Parse<Option<Defaults>> {
    if !r.more()? {
        return Ok(None);
    }
    let seed = r.int(i32::MIN, i32::MAX)?;
    let world = if r.more()? { r.bool()? } else { true };
    let id = if r.more()? { r.bool()? } else { true };
    Ok(Some((seed, world, id)))
}

impl Server<'_> {
    pub(super) fn random(&mut self, source: &Source, cmd: &RandomCmd) -> Result<i32, String> {
        match cmd {
            RandomCmd::Sample { roll, min, max, sequence } => {
                let (min, max) = (min.unwrap_or(i32::MIN), max.unwrap_or(i32::MAX));
                let span = i64::from(max) - i64::from(min);
                if span == 0 {
                    return Err("The range of the random value must be at least 1".into());
                }
                if span >= i64::from(i32::MAX) {
                    return Err("The range of the random value must be at most 2147483647".into());
                }
                let bound = (span + 1) as u32;
                // `Mth.randomBetweenInclusive`: `nextInt(max - min + 1) + min`.
                let drawn = match sequence {
                    Some(key) => {
                        let level = self.sequence_level()?;
                        let world = &mut *self.levels[level].world;
                        world.loot_sequences.get(world.generator.seed, key).next_int(bound)
                    }
                    None => self.rng.next_int(bound),
                };
                let value = (i64::from(min) + i64::from(drawn)) as i32;
                if *roll {
                    let mut line = match source.entity {
                        Some(t) => crate::text::Text::plain(self.name(t)),
                        None => self.source_display(source),
                    };
                    line.push(&format!(" rolled {value} (from {min} to {max})"), &crate::text::EMPTY);
                    self.tell_all(line);
                } else {
                    self.answer(format!("Randomized value: {value}"));
                }
                Ok(value)
            }
            RandomCmd::ResetAll(defaults) => {
                let level = self.sequence_level()?;
                let sequences = &mut self.levels[level].world.loot_sequences;
                if let Some((salt, world, id)) = *defaults {
                    sequences.set_defaults(salt, world, id);
                }
                let count = sequences.clear();
                self.answer(format!("Reset {count} random sequence(s)"));
                Ok(count as i32)
            }
            RandomCmd::Reset(key, defaults) => {
                let level = self.sequence_level()?;
                let world = &mut *self.levels[level].world;
                let seed = world.generator.seed;
                match *defaults {
                    Some((salt, iws, isi)) => world.loot_sequences.reset_with(seed, key, salt, iws, isi),
                    None => world.loot_sequences.reset(seed, key),
                }
                self.answer(format!("Reset random sequence {key}"));
                Ok(1)
            }
        }
    }

    /// The level whose world keeps the random sequences: the one the
    /// players are in, where the game keeps them.
    pub(super) fn sequence_level(&self) -> Result<usize, String> {
        self.level_of(self.dimension).ok_or_else(|| "That level isn't loaded".to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parsed(line: &str) -> Result<RandomCmd, String> {
        let mut r = Reader::new(line, &[]);
        r.literal(&["random"]).map_err(|e| e.message.clone())?;
        let out = parse(&mut r).map_err(|e| e.message.clone())?;
        if !r.done() {
            return Err("trailing".into());
        }
        Ok(out)
    }

    #[test]
    fn forms_parse() {
        assert_eq!(
            parsed("random value 1..6").unwrap(),
            RandomCmd::Sample { roll: false, min: Some(1), max: Some(6), sequence: None }
        );
        assert_eq!(
            parsed("random roll ..10 foo:bar").unwrap(),
            RandomCmd::Sample { roll: true, min: None, max: Some(10), sequence: Some("foo:bar".into()) }
        );
        assert_eq!(parsed("random reset *").unwrap(), RandomCmd::ResetAll(None));
        assert_eq!(parsed("random reset * 5 false").unwrap(), RandomCmd::ResetAll(Some((5, false, true))));
        assert_eq!(
            parsed("random reset dice 1 true false").unwrap(),
            RandomCmd::Reset("minecraft:dice".into(), Some((1, true, false)))
        );
        assert!(parsed("random value 1.5..2").is_err());
        assert!(!parsed("random value 1..6").unwrap().needs_gamemaster());
        assert!(parsed("random value 1..6 dice").unwrap().needs_gamemaster());
        assert!(parsed("random reset *").unwrap().needs_gamemaster());
    }
}
