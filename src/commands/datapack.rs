//! v1.6 Track 1: `/datapack` (`DataPackCommand`) and `/reload`
//! (`ReloadCommand`) over the world's [`PackManager`](crate::datapack::PackManager).
//!
//! Check the candidate while we can still answer the command's caller.
//! The game commits the prepared data after the command finishes.

use super::reader::{Parse, Reader};
use super::{Server, Source};

/// Where `/datapack enable` puts the pack.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Place {
    /// The pack's default position (`Pack.Position.insert`).
    Default,
    First,
    Last,
    Before(String),
    After(String),
}

impl Place {
    fn insert(&self, list: &mut Vec<String>, p: &crate::datapack::Pack, repo: &crate::datapack::Repository) {
        match self {
            Self::Default => {
                crate::datapack::Pack::insert(list, p, false, |id| repo.pack(id).map(|q| (q.fixed, q.top)))
            }
            Self::First => list.insert(0, p.id.clone()),
            Self::Last => list.push(p.id.clone()),
            Self::Before(existing) | Self::After(existing) => {
                let at = list.iter().position(|s| s == existing).unwrap_or(list.len());
                let at = at + usize::from(matches!(self, Self::After(_)));
                list.insert(at.min(list.len()), p.id.clone());
            }
        }
    }
}

/// Which packs `/datapack list` lists.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Listed {
    All,
    Available,
    Enabled,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DataPackCmd {
    Enable(String, Place),
    Disable(String),
    List(Listed),
    /// `create <id> <description>` (level 4).
    Create(String, String),
    /// `/reload`.
    Reload,
}

/// `/datapack`, after its word.
pub fn parse(r: &mut Reader) -> Parse<DataPackCmd> {
    r.space()?;
    match r.literal(&["create", "disable", "enable", "list"])? {
        "enable" => {
            r.space()?;
            let name = r.string()?;
            if !r.more()? {
                return Ok(DataPackCmd::Enable(name, Place::Default));
            }
            let place = match r.literal(&["after", "before", "first", "last"])? {
                "first" => Place::First,
                "last" => Place::Last,
                word => {
                    r.space()?;
                    let existing = r.string()?;
                    if word == "after" { Place::After(existing) } else { Place::Before(existing) }
                }
            };
            Ok(DataPackCmd::Enable(name, place))
        }
        "disable" => {
            r.space()?;
            Ok(DataPackCmd::Disable(r.string()?))
        }
        "list" => {
            if !r.more()? {
                return Ok(DataPackCmd::List(Listed::All));
            }
            Ok(DataPackCmd::List(match r.literal(&["available", "enabled"])? {
                "available" => Listed::Available,
                _ => Listed::Enabled,
            }))
        }
        _ => {
            r.space()?;
            let id = r.string()?;
            r.space()?;
            Ok(DataPackCmd::Create(id, super::display::component(r)?.into_string()))
        }
    }
}

impl Server<'_> {
    pub(super) fn datapack(&mut self, _source: &Source, cmd: &DataPackCmd) -> Result<i32, String> {
        let Some(manager) = self.packs.as_deref_mut() else {
            return Err("Data packs aren't available here".into());
        };
        let repo = manager.command_repository();
        // `DataPackCommand.getPack`.
        let pack =
            |repo: &crate::datapack::Repository, id: &str, enabling: bool| -> Result<crate::datapack::Pack, String> {
                let pack = repo.pack(id).ok_or_else(|| format!("Unknown data pack '{id}'"))?.clone();
                let enabled = repo.is_selected(id);
                if enabling && enabled {
                    return Err(format!("Pack '{id}' is already enabled!"));
                }
                if !enabling && !enabled {
                    return Err(format!("Pack '{id}' is not enabled!"));
                }
                let missing = pack.missing_features();
                if !missing.is_empty() {
                    return Err(format!(
                        "Pack '{id}' cannot be enabled, since required flags are not enabled in this world: {}!",
                        missing.join(", ")
                    ));
                }
                Ok(pack)
            };
        match cmd {
            DataPackCmd::Enable(id, place) => {
                let p = pack(repo, id, true)?;
                let mut list = repo.selected_ids().to_vec();
                if let Place::Before(existing) | Place::After(existing) = place {
                    pack(repo, existing, false)?;
                }
                place.insert(&mut list, &p, repo);
                let n = list.len() as i32;
                manager.request_change(&list, |saved, current| {
                    saved.disabled.retain(|s| s != id);
                    // With no explicit position, a normally enabled pack
                    // belongs at the same priority after repair.
                    if !matches!(place, Place::Default) || !saved.enabled.contains(id) {
                        saved.enabled.retain(|s| s != id);
                        place.insert(&mut saved.enabled, &p, current);
                    }
                })?;
                self.say(format!("Enabling data pack {}", p.chat_link()));
                Ok(n)
            }
            DataPackCmd::Disable(id) => {
                let p = pack(repo, id, false)?;
                // v1.13 Track 8: a mod's data is on as long as the mod is.
                if p.source == crate::datapack::Source::Mod {
                    return Err(format!("Pack '{id}' belongs to a mod and can't be disabled!"));
                }
                let mut list = repo.selected_ids().to_vec();
                list.retain(|s| *s != p.id);
                let n = list.len() as i32;
                manager.request_change(&list, |saved, _| {
                    saved.enabled.retain(|s| s != id);
                    if !saved.disabled.contains(id) {
                        saved.disabled.push(id.clone());
                    }
                })?;
                self.say(format!("Disabling data pack {}", p.chat_link()));
                Ok(n)
            }
            DataPackCmd::List(which) => {
                repo.refresh_available();
                let mut lines = Vec::new();
                let mut total = 0;
                if matches!(which, Listed::All | Listed::Enabled) {
                    let enabled: Vec<String> = repo.selected().map(|p| p.chat_link()).collect();
                    lines.push(if enabled.is_empty() {
                        "There are no data packs enabled".to_string()
                    } else {
                        format!("There are {} data pack(s) enabled: {}", enabled.len(), enabled.join(", "))
                    });
                    total += enabled.len();
                }
                if matches!(which, Listed::All | Listed::Available) {
                    let available: Vec<String> = repo
                        .available()
                        .filter(|p| !repo.is_selected(&p.id) && p.missing_features().is_empty())
                        .map(|p| p.chat_link())
                        .collect();
                    lines.push(if available.is_empty() {
                        "There are no more data packs available".to_string()
                    } else {
                        format!("There are {} data pack(s) available: {}", available.len(), available.join(", "))
                    });
                    total += available.len();
                }
                for line in lines {
                    self.answer(line);
                }
                Ok(total as i32)
            }
            DataPackCmd::Create(id, description) => {
                manager.create(id, description).map_err(|e| e.message(id))?;
                self.say(format!("Created new empty pack with name '{id}'"));
                Ok(1)
            }
            DataPackCmd::Reload => {
                manager.request_reload(None)?;
                self.say("Reloading!".to_string());
                Ok(0)
            }
        }
    }
}
