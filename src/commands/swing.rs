//! v1.8 Track 6: `/swing` (`SwingCommand`): living targets swing an arm
//! (`LivingEntity.swing(hand, SwingAnimation, true)`), the command's runner
//! by default, with the main hand and `SwingAnimation.DEFAULT` (`whack`,
//! six ticks) unless it names a hand, an animation and a duration.
//!
//! A mob's swing runs for the duration given; a player's goes to their
//! screen ([`super::Output::Swing`]), where the game draws its own swing.

use super::reader::{Parse, Reader};
use super::selector::{ENTITIES, Selector};
use super::{Output, Server, Source, Target};
use crate::entity::targets::Key;

/// `SwingAnimationType`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Animation {
    None,
    Whack,
    Stab,
}

impl Animation {
    pub const NAMES: [&'static str; 3] = ["none", "whack", "stab"];

    pub fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "none" => Animation::None,
            "whack" => Animation::Whack,
            "stab" => Animation::Stab,
            _ => return None,
        })
    }
}

/// `SwingAnimation.DEFAULT`'s duration.
pub const DEFAULT_TICKS: i32 = 6;

#[derive(Clone, Debug)]
pub struct SwingCmd {
    /// `None`: the source's own entity (`getEntityOrException`).
    pub targets: Option<Selector>,
    pub off_hand: bool,
    pub animation: Animation,
    pub ticks: i32,
}

/// `/swing …`, after its word.
pub(super) fn parse(r: &mut Reader) -> Parse<SwingCmd> {
    let mut cmd = SwingCmd { targets: None, off_hand: false, animation: Animation::Whack, ticks: DEFAULT_TICKS };
    if !r.more()? {
        return Ok(cmd);
    }
    cmd.targets = Some(Selector::parse(r, ENTITIES)?);
    if !r.more()? {
        return Ok(cmd);
    }
    cmd.off_hand = r.literal(&["mainhand", "offhand"])? == "offhand";
    if !r.more()? {
        return Ok(cmd);
    }
    let at = r.at;
    r.suggest(at, Animation::NAMES);
    let name = r.unquoted();
    let Some(animation) = Animation::from_name(name) else {
        return r.error_at(at, format!("Unknown swing animation type: {name}"));
    };
    cmd.animation = animation;
    if r.more()? {
        cmd.ticks = r.time(1)?;
    }
    Ok(cmd)
}

impl Server<'_> {
    pub(super) fn swing(&mut self, source: &Source, cmd: &SwingCmd) -> Result<i32, String> {
        let targets = match &cmd.targets {
            Some(s) => self.targets(s, source)?,
            None => vec![source.entity.ok_or("An entity is required to run this command here")?],
        };
        let mut swung = Vec::new();
        for t in targets {
            match t {
                Target::Player(i) => {
                    let id = self.players[i].session.id;
                    self.outputs.push(Output::Swing(id, cmd.off_hand, cmd.animation, cmd.ticks));
                }
                Target::Entity(l, Key::Mob(m)) => {
                    let ticks = u8::try_from(cmd.ticks).unwrap_or(u8::MAX);
                    self.levels[l].entities.mobs[m].swing.start_if_able(ticks);
                }
                // The dragon is living, but has no arm to draw.
                Target::Entity(_, Key::Dragon) => {}
                // Items, arrows, carts and the rest aren't living.
                _ => continue,
            }
            swung.push(t);
        }
        // `CommandResponseTracker.sendFeedback`.
        match swung.as_slice() {
            [] => Err("No living entities were found to swing".into()),
            [one] => {
                let line = format!("Made {} swing an arm", self.display_name(*one));
                self.say(line);
                Ok(1)
            }
            all => {
                self.say(format!("Made {} entities swing their arms", all.len()));
                Ok(all.len() as i32)
            }
        }
    }
}
