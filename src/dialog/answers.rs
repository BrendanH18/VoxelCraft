//! v1.13 Track 13: what a dialog can send back, so that a mod's dialog is
//! answered only by its own buttons, and a bound on the text it shows.

use std::collections::BTreeSet;

use serde_json::Value as Json;

use super::text::translation;
use super::{Action, AfterAction, Body, Button, ClickEvent, Dialog, DialogRef, Kind, Registry, identifier};

/// The most dialogs followed from one, and the most ids kept.
const MOST_DIALOGS: usize = 256;
const MOST_IDS: usize = 4096;

/// The custom actions of a dialog and of those its buttons open.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Answers {
    ids: BTreeSet<String>,
    /// One of them stays open after a button's action (`after_action`
    /// `none`), so it can be answered again.
    pub again: bool,
    /// One of them waits for the server after a button's action.
    pub waits: bool,
}

impl Answers {
    pub fn of(dialog: &Dialog, registry: &Registry) -> Self {
        let mut walk = Walk { registry, seen: BTreeSet::new(), dialogs: 0, out: Self::default() };
        walk.dialog(dialog);
        walk.out
    }

    /// Whether a button (or a click in a message) sends this id.
    pub fn has(&self, id: &str) -> bool {
        self.ids.contains(id)
    }
}

struct Walk<'a> {
    registry: &'a Registry,
    seen: BTreeSet<String>,
    dialogs: usize,
    out: Answers,
}

impl Walk<'_> {
    fn dialog(&mut self, d: &Dialog) {
        self.dialogs += 1;
        if self.dialogs > MOST_DIALOGS {
            return;
        }
        self.out.again |= d.common.after_action == AfterAction::None;
        self.out.waits |= d.common.after_action == AfterAction::WaitForResponse;
        for body in &d.common.body {
            match body {
                Body::Message(m) => self.message(&m.contents),
                Body::Item { description: Some(m), .. } => self.message(&m.contents),
                Body::Item { .. } => {}
            }
        }
        let exit = match &d.kind {
            Kind::Notice { action } => Some(action),
            Kind::Confirmation { yes, no } => {
                self.button(yes);
                Some(no)
            }
            Kind::MultiAction { actions, exit_action, .. } => {
                actions.iter().for_each(|b| self.button(b));
                exit_action.as_ref()
            }
            Kind::ServerLinks { exit_action, .. } => exit_action.as_ref(),
            Kind::DialogList { dialogs, exit_action, .. } => {
                match dialogs {
                    super::DialogSet::Tag(tag) => {
                        let registry = self.registry;
                        registry.tag(tag).iter().for_each(|id| self.named(id));
                    }
                    super::DialogSet::List(list) => list.iter().for_each(|r| self.reference(r)),
                }
                exit_action.as_ref()
            }
        };
        exit.into_iter().for_each(|b| self.button(b));
    }

    fn named(&mut self, id: &str) {
        let registry = self.registry;
        if self.dialogs < MOST_DIALOGS
            && self.seen.insert(id.to_owned())
            && let Some(d) = registry.get(id)
        {
            self.dialog(d);
        }
    }

    fn reference(&mut self, r: &DialogRef) {
        match r {
            DialogRef::Id(id) => self.named(id),
            DialogRef::Inline(d) => self.dialog(d),
        }
    }

    fn button(&mut self, b: &Button) {
        match &b.action {
            Some(Action::Static(e)) => self.click(e),
            Some(Action::Custom { id, .. }) => self.id(id),
            Some(Action::RunTemplate(_)) | None => {}
        }
    }

    fn click(&mut self, e: &ClickEvent) {
        match e {
            ClickEvent::Custom { id, .. } => self.id(id),
            ClickEvent::ShowDialog(r) => self.reference(r),
            _ => {}
        }
    }

    fn id(&mut self, id: &str) {
        if self.out.ids.len() < MOST_IDS {
            self.out.ids.insert(id.to_owned());
        }
    }

    /// The click events of a message's text, wherever they are in it.
    fn message(&mut self, v: &Json) {
        match v {
            Json::Object(o) => {
                for (key, value) in o {
                    if key == "click_event"
                        && let Json::Object(e) = value
                        && let Some(kind) = e.get("action").and_then(Json::as_str).and_then(|a| identifier(a).ok())
                        && let Ok(click) = super::parse_click(e, &kind, 0)
                    {
                        self.click(&click);
                    } else {
                        self.message(value);
                    }
                }
            }
            Json::Array(list) => list.iter().for_each(|v| self.message(v)),
            _ => {}
        }
    }
}

/// At least as many bytes as all the text components in `v` show. A
/// translation can repeat its arguments (`%1$s%1$s`), so a few nested ones
/// can stand for far more text than they are.
pub fn text_bound(v: &Json) -> usize {
    match v {
        Json::String(s) => s.len(),
        Json::Array(list) => list.iter().fold(0, |n, v| n.saturating_add(text_bound(v))),
        Json::Object(o) => {
            // Each value is read once: a second look at `with` would double
            // the work at every level of a nested translation.
            let (mut n, mut longest) = (0usize, 0);
            for (key, value) in o {
                match value {
                    Json::Array(list) if key == "with" => {
                        for arg in list {
                            let arg = text_bound(arg);
                            longest = longest.max(arg);
                            n = n.saturating_add(arg);
                        }
                    }
                    _ => n = n.saturating_add(text_bound(value)),
                }
            }
            if let Some(Json::String(key)) = o.get("translate") {
                let fallback = o.get("fallback").and_then(Json::as_str);
                let template = translation(key);
                let template = template.as_deref().or(fallback).unwrap_or(key);
                let places = template.bytes().filter(|&b| b == b'%').count();
                n = n.saturating_add(template.len()).saturating_add(places.saturating_mul(longest));
            }
            n
        }
        // A number or a boolean in `with` is written out.
        _ => 24,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn answers(v: Json) -> Answers {
        Answers::of(&super::super::parse(&v).unwrap(), &Registry::builtin())
    }

    #[test]
    fn every_custom_action_of_a_dialog_is_found() {
        let custom = |id: &str| json!({"label": id, "action": {"type": "custom", "id": id}});
        let inner = json!({"type": "notice", "title": "In", "after_action": "wait_for_response",
            "action": {"label": "x", "action": {"type": "dynamic/custom", "id": "a:inner"}}});
        let a = answers(json!({
            "type": "multi_action", "title": "Out",
            "body": [
                {"type": "plain_message", "contents": {"text": "", "extra": [
                    {"text": "here", "click_event": {"action": "custom", "id": "a:text"}},
                    {"text": "there", "click_event": {"action": "run_command", "command": "a:command"}}
                ]}},
                {"type": "item", "item": {"id": "minecraft:stone"}, "description":
                    {"text": "d", "click_event": {"action": "custom", "id": "a:item"}}}
            ],
            "actions": [
                custom("plain"),
                {"label": "more", "action": {"type": "show_dialog", "dialog": inner}},
                {"label": "gone", "action": {"type": "show_dialog", "dialog": "a:no_such_dialog"}}
            ],
            "exit_action": custom("a:exit")
        }));
        let ids: Vec<_> = a.ids.iter().map(String::as_str).collect();
        assert_eq!(ids, ["a:exit", "a:inner", "a:item", "a:text", "minecraft:plain"]);
        assert!(a.has("a:exit") && !a.has("a:command") && !a.again && a.waits);
        let yes_no = answers(json!({"type": "confirmation", "title": "?", "after_action": "none", "pause": false,
            "yes": custom("a:yes"), "no": custom("a:no")}));
        assert!(yes_no.has("a:yes") && yes_no.has("a:no") && yes_no.again && !yes_no.waits);
    }

    #[test]
    fn a_text_that_repeats_itself_is_bounded_before_it_is_made() {
        assert_eq!(text_bound(&json!("four")), 4);
        let mut v = json!("0123456789");
        for _ in 0..60 {
            v = json!({"translate": "%1$s%1$s%1$s%1$s", "with": [v]});
        }
        assert_eq!(text_bound(&v), usize::MAX);
        let shown = |v: &Json| crate::text::from_json(v).unwrap().len();
        for v in [
            json!({"translate": "%s and %s", "with": ["one", {"text": "two", "extra": [" more"]}]}),
            json!({"translate": "no.such.key", "fallback": "%2$s%1$s%2$s", "with": [1, true]}),
            json!(["a", {"translate": "gui.ok"}, {"text": "b"}]),
        ] {
            assert!(text_bound(&v) >= shown(&v), "{v}");
        }
    }
}
