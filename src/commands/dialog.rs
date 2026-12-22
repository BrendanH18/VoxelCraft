//! v1.8 Track 7: `/dialog show <targets> <dialog>` and `/dialog clear
//! <targets>` (`DialogCommand`). The dialog is an id of the registry
//! ([`crate::dialog::Registry`]) or one written inline in SNBT; the
//! running game shows it on each target's screen (a LAN guest's over the
//! network) as an [`Output::Dialog`].

use std::sync::Arc;

use serde_json::Value as Json;

use super::items::{ArgOf, resource_or_id};
use super::reader::{Parse, Reader};
use super::selector::{PLAYERS, Selector};
use super::{Output, Server, Source, Target};
use crate::dialog::{self, Dialog, Registry};

#[derive(Clone, Debug)]
pub enum DialogCmd {
    Show(Selector, Box<ArgOf<(Json, Dialog)>>),
    Clear(Selector),
}

/// A dialog a command shows a player (`ClientboundShowDialogPacket`):
/// an id the player's registry has, or the dialog's JSON.
#[derive(Clone, Debug, PartialEq)]
pub struct Shown {
    pub id: Option<String>,
    pub inline: Option<Json>,
    pub dialog: Arc<Dialog>,
    /// v1.13 Track 13: the mod that shows it, which alone hears its answer,
    /// and the mod's number for it. Not sent to a guest.
    pub owner: Option<(Arc<str>, u32)>,
}

impl Shown {
    /// What a LAN guest is sent: `{"id": …}` or `{"inline": …}`.
    pub fn to_lan(&self) -> Json {
        match (&self.id, &self.inline) {
            (Some(id), _) => serde_json::json!({ "id": id }),
            (None, Some(v)) => serde_json::json!({ "inline": v }),
            (None, None) => Json::Null,
        }
    }

    /// The guest's side of [`Shown::to_lan`], against its registry copy.
    pub fn from_lan(v: &Json, registry: &Registry) -> Option<Self> {
        if let Some(id) = v["id"].as_str() {
            let dialog = registry.get(id)?.clone();
            return Some(Self { id: Some(id.to_string()), inline: None, dialog, owner: None });
        }
        let inline = v.get("inline")?;
        let dialog = dialog::parse(inline).ok()?;
        Some(Self { id: None, inline: Some(inline.clone()), dialog: Arc::new(dialog), owner: None })
    }
}

impl Server<'_> {
    /// v1.13 Track 13: the dialog a mod shows: a registry id, or Java's JSON.
    pub fn mod_dialog(&self, v: &Json, owner: (Arc<str>, u32)) -> Result<Shown, String> {
        let owner = Some(owner);
        if let Json::String(id) = v {
            let id = dialog::identifier(id)?;
            let own;
            let registry = match self.dialogs {
                Some(r) => r,
                None => {
                    own = Registry::current();
                    &own
                }
            };
            let dialog = registry.get(&id).ok_or_else(|| format!("there is no dialog \"{id}\""))?.clone();
            return Ok(Shown { id: Some(id), inline: None, dialog, owner });
        }
        let parsed = dialog::parse(v).map_err(|e| format!("the dialog can't be read: {e}"))?;
        Ok(Shown { id: None, inline: Some(v.clone()), dialog: Arc::new(parsed), owner })
    }
}

/// `/dialog …`, after its word.
pub(super) fn parse(r: &mut Reader) -> Parse<DialogCmd> {
    r.space()?;
    let show = r.literal(&["clear", "show"])? == "show";
    r.space()?;
    let targets = Selector::parse(r, PLAYERS)?;
    if !show {
        return Ok(DialogCmd::Clear(targets));
    }
    r.space()?;
    let known: Vec<String> = r.known.map(|k| k.dialogs.clone()).unwrap_or_default();
    r.suggest(r.at, known.iter().map(|id| super::stopwatch::short(id)));
    let arg = resource_or_id(r, |v| dialog::parse(v).map(|d| (v.clone(), d)))?;
    Ok(DialogCmd::Show(targets, Box::new(arg)))
}

impl Server<'_> {
    pub(super) fn dialog(&mut self, source: &Source, cmd: &DialogCmd) -> Result<i32, String> {
        let (targets, shown) = match cmd {
            DialogCmd::Clear(t) => (t, None),
            DialogCmd::Show(t, arg) => {
                let shown = match &**arg {
                    ArgOf::Id(id) => {
                        let id = dialog::identifier(id)?;
                        let owned;
                        let registry = match self.dialogs {
                            Some(r) => r,
                            None => {
                                owned = Registry::current();
                                &owned
                            }
                        };
                        let Some(d) = registry.get(&id) else {
                            return Err(format!("Can't find element '{id}' in registry 'minecraft:dialog'"));
                        };
                        Shown { id: Some(id.clone()), inline: None, dialog: d.clone(), owner: None }
                    }
                    ArgOf::Inline((v, d)) => {
                        Shown { id: None, inline: Some(v.clone()), dialog: Arc::new(d.clone()), owner: None }
                    }
                };
                (t, Some(shown))
            }
        };
        let found = self.targets(targets, source)?;
        let mut names = Vec::new();
        for t in &found {
            let Target::Player(i) = *t else { continue };
            let id = self.players[i].session.id;
            self.outputs.push(Output::Dialog(id, shown.clone()));
            names.push(self.display_name(*t));
        }
        let (verb, prep) = if shown.is_some() { ("Displayed", "to") } else { ("Cleared", "for") };
        let who = match &names[..] {
            [one] => one.clone(),
            _ => format!("{} players", names.len()),
        };
        self.say(format!("{verb} dialog {prep} {who}"));
        Ok(names.len() as i32)
    }
}
