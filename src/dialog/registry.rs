//! The dialog registry (`Registries.DIALOG`) and its tags: the three
//! built-in dialogs (`Dialogs.bootstrap`), the selected data packs'
//! `data/<namespace>/dialog/**.json` files over them, and the packs'
//! `tags/dialog` files, with the two tags the game reads,
//! `#minecraft:pause_screen_additions` and `#minecraft:quick_actions`,
//! empty in the built-in data.
//!
//! The host builds it from its packs; a LAN guest gets a copy
//! ([`Registry::to_lan`]), as Java's client is sent the synchronized
//! registry, so its pause menu and Quick Actions key show the host's.

use std::collections::BTreeMap;
use std::sync::Arc;

use serde_json::{Value as Json, json};

use super::{AfterAction, Button, Common, Dialog, DialogRef, DialogSet, Kind};
use crate::datapack::DataPacks;

pub const SERVER_LINKS: &str = "minecraft:server_links";
pub const CUSTOM_OPTIONS: &str = "minecraft:custom_options";
pub const QUICK_ACTIONS: &str = "minecraft:quick_actions";
/// `DialogTags`.
pub const PAUSE_SCREEN_ADDITIONS_TAG: &str = "minecraft:pause_screen_additions";
pub const QUICK_ACTIONS_TAG: &str = "minecraft:quick_actions";

/// `Dialogs.BIG_BUTTON_WIDTH`.
pub const BIG_BUTTON_WIDTH: u32 = 310;

#[derive(Clone, Debug, PartialEq)]
pub struct Registry {
    dialogs: BTreeMap<String, Arc<Dialog>>,
    /// The packs' files as read, for a guest's copy.
    files: BTreeMap<String, Json>,
    tags: BTreeMap<String, Vec<String>>,
}

impl Default for Registry {
    fn default() -> Self {
        Self::builtin()
    }
}

fn translated(key: &str) -> Json {
    json!({ "translate": key })
}

/// `Dialogs.bootstrap`'s lists: one column of wide buttons and a Back
/// button 200 wide.
fn list(title: &str, external: &str, kind: Kind) -> Dialog {
    Dialog {
        common: Common {
            title: translated(title),
            external_title: Some(translated(external)),
            can_close_with_escape: true,
            pause: true,
            after_action: AfterAction::Close,
            body: Vec::new(),
            inputs: Vec::new(),
        },
        kind,
    }
}

impl Registry {
    /// The built-in dialogs and tags.
    pub fn builtin() -> Self {
        let back = || Some(Button::plain("gui.back", 200));
        let mut dialogs = BTreeMap::new();
        dialogs.insert(
            SERVER_LINKS.to_string(),
            Arc::new(list(
                "menu.server_links.title",
                "menu.server_links",
                Kind::ServerLinks { exit_action: back(), columns: 1, button_width: BIG_BUTTON_WIDTH },
            )),
        );
        for (id, title, external, tag) in [
            (CUSTOM_OPTIONS, "menu.custom_options.title", "menu.custom_options", PAUSE_SCREEN_ADDITIONS_TAG),
            (QUICK_ACTIONS, "menu.quick_actions.title", "menu.quick_actions", QUICK_ACTIONS_TAG),
        ] {
            let kind = Kind::DialogList {
                dialogs: DialogSet::Tag(tag.to_string()),
                exit_action: back(),
                columns: 1,
                button_width: BIG_BUTTON_WIDTH,
            };
            dialogs.insert(id.to_string(), Arc::new(list(title, external, kind)));
        }
        let tags = [PAUSE_SCREEN_ADDITIONS_TAG, QUICK_ACTIONS_TAG].map(|t| (t.to_string(), Vec::new())).into();
        Self { dialogs, files: BTreeMap::new(), tags }
    }

    /// The built-in dialogs with the packs' files and tags over them.
    /// A file that doesn't parse is left out with an error in `warnings`.
    pub fn from_packs(packs: &DataPacks, warnings: &mut Vec<String>) -> Self {
        let mut files = BTreeMap::new();
        for (id, bytes) in packs.files("dialog") {
            match serde_json::from_slice::<Json>(&bytes) {
                Ok(v) => {
                    files.insert(id, v);
                }
                Err(e) => warnings.push(format!("Couldn't parse dialog {id}: {e}")),
            }
        }
        let raw_tags: BTreeMap<String, Vec<crate::datapack::TagValue>> = packs.tags("tags/dialog");
        let mut out = Self::from_files(files, BTreeMap::new(), warnings);
        let ids: Vec<String> = out.dialogs.keys().cloned().collect();
        let built = crate::datapack::files::resolve_tags(&raw_tags, |id| ids.iter().any(|d| d == id));
        for (tag, values) in built {
            out.tags.insert(tag, values);
        }
        out
    }

    /// The registry from dialog files by id and resolved tags (a guest's
    /// copy, and [`Registry::from_packs`]).
    fn from_files(
        files: BTreeMap<String, Json>,
        tags: BTreeMap<String, Vec<String>>,
        warnings: &mut Vec<String>,
    ) -> Self {
        let mut out = Self::builtin();
        for (id, v) in &files {
            match super::parse(v) {
                Ok(d) => {
                    out.dialogs.insert(id.clone(), Arc::new(d));
                }
                Err(e) => warnings.push(format!("Couldn't parse dialog {id}: {e}")),
            }
        }
        out.files = files.into_iter().filter(|(id, _)| out.dialogs.contains_key(id)).collect();
        out.tags.extend(tags);
        out
    }

    /// The registry of the installed data packs (the built-in one with
    /// none).
    pub fn current() -> Self {
        match crate::datapack::active::active() {
            Some(a) => Self::from_packs(&a.packs, &mut Vec::new()),
            None => Self::builtin(),
        }
    }

    pub fn get(&self, id: &str) -> Option<&Arc<Dialog>> {
        self.dialogs.get(id)
    }

    pub fn ids(&self) -> impl Iterator<Item = &str> {
        self.dialogs.keys().map(String::as_str)
    }

    /// A tag's dialogs' ids, in order.
    pub fn tag(&self, id: &str) -> &[String] {
        self.tags.get(id).map_or(&[], Vec::as_slice)
    }

    pub fn tag_ids(&self) -> impl Iterator<Item = &str> {
        self.tags.keys().map(String::as_str)
    }

    /// A reference's dialog (`None` for an id the registry lacks).
    pub fn resolve(&self, r: &DialogRef) -> Option<Arc<Dialog>> {
        match r {
            DialogRef::Id(id) => self.get(id).cloned(),
            DialogRef::Inline(d) => Some(Arc::new((**d).clone())),
        }
    }

    /// A holder set's dialogs, in order.
    pub fn set(&self, s: &DialogSet) -> Vec<Arc<Dialog>> {
        match s {
            DialogSet::Tag(t) => self.tag(t).iter().filter_map(|id| self.get(id).cloned()).collect(),
            DialogSet::List(list) => list.iter().filter_map(|r| self.resolve(r)).collect(),
        }
    }

    /// `PauseScreen.getCustomAdditions`: one tagged dialog shows itself,
    /// several the Custom Options list; without any, the Server Links
    /// dialog when the server has links.
    pub fn pause_addition(&self, has_server_links: bool) -> Option<Arc<Dialog>> {
        let tagged = self.tag(PAUSE_SCREEN_ADDITIONS_TAG);
        match tagged.len() {
            0 if has_server_links => self.get(SERVER_LINKS).cloned(),
            0 => None,
            1 => self.get(&tagged[0]).cloned(),
            _ => self.get(CUSTOM_OPTIONS).cloned(),
        }
    }

    /// The Quick Actions key's dialog (`Minecraft.handleKeybinds`): one
    /// tagged dialog itself, several the Quick Actions list, none nothing.
    pub fn quick_action(&self) -> Option<Arc<Dialog>> {
        let tagged = self.tag(QUICK_ACTIONS_TAG);
        match tagged.len() {
            0 => None,
            1 => self.get(&tagged[0]).cloned(),
            _ => self.get(QUICK_ACTIONS).cloned(),
        }
    }

    /// What a LAN guest needs: the packs' files and every tag.
    pub fn to_lan(&self) -> Json {
        json!({ "files": self.files, "tags": self.tags })
    }

    /// A guest's copy from [`Registry::to_lan`].
    pub fn from_lan(v: &Json) -> Self {
        let files: BTreeMap<String, Json> =
            v["files"].as_object().map(|o| o.iter().map(|(k, v)| (k.clone(), v.clone())).collect()).unwrap_or_default();
        let tags: BTreeMap<String, Vec<String>> = v["tags"]
            .as_object()
            .map(|o| {
                o.iter()
                    .map(|(k, list)| {
                        let ids = list.as_array().into_iter().flatten().filter_map(Json::as_str).map(str::to_string);
                        (k.clone(), ids.collect())
                    })
                    .collect()
            })
            .unwrap_or_default();
        Self::from_files(files, tags, &mut Vec::new())
    }
}
