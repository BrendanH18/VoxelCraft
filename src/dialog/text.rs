//! The text of a dialog's components, as the client shows them.
//!
//! v1.8 Track 7 draws dialogs and the locator bar's text as plain text:
//! every component goes through [`plain`], and the client's one drawing
//! helper (`app::dialog::text`) draws what it returns. Track 5's styled
//! text (colours, bold, click and hover events) replaces both in one
//! place when the tracks merge.
//!
//! A `translate` component reads the resource packs' language, then the
//! English text the game's dialogs need ([`ENGLISH`]), then its fallback
//! and key; `keybind` shows the default key's name; `score`, `selector`
//! and `nbt` (which a server resolves before it sends a chat line, but not
//! a dialog) show their source text, as an unresolved component does.

use serde_json::Value;

use crate::commands::text::{self, Arg, Component, Content};

/// Built-in English fallbacks for the Java keys used by dialogs and chat.
pub const ENGLISH: &[(&str, &str)] = &[
    ("gui.ok", "Ok"),
    ("gui.back", "Back"),
    ("gui.yes", "Yes"),
    ("gui.no", "No"),
    ("gui.cancel", "Cancel"),
    ("gui.proceed", "Proceed"),
    ("gui.entity_tooltip.type", "Type: %s"),
    ("menu.disconnect", "Disconnect"),
    ("menu.returnToMenu", "Save and Quit to Title"),
    ("menu.server_links", "Server Links..."),
    ("menu.server_links.title", "Server Links"),
    ("menu.custom_options", "Custom Options..."),
    ("menu.custom_options.title", "Custom Options"),
    (
        "menu.custom_options.tooltip",
        "Note: Custom options are provided by third-party servers and/or content.\nHandle with care!",
    ),
    ("menu.quick_actions", "Quick Actions..."),
    ("menu.quick_actions.title", "Quick Actions"),
    ("menu.custom_screen_info.title", "Note about custom screens"),
    (
        "menu.custom_screen_info.contents",
        "The contents of this screen are controlled by third-party servers and maps that are not owned, operated, or supervised by Mojang Studios or Microsoft.\n\nHandle with care! Always be careful when following links and never give away your personal information, including login details.\n\nIf this screen prevents you from playing, you can also disconnect from the current server by using the button below.",
    ),
    ("menu.custom_screen_info.tooltip", "This is a custom screen. Click here to learn more."),
    ("menu.custom_screen_info.disconnect", "Custom screen rejected"),
    ("options.generic_value", "%s: %s"),
    ("gui.waitingForResponse.title", "Waiting for Server"),
    ("gui.waitingForResponse.button.inactive", "Back (%ss)"),
    ("chat.link.confirm", "Open this website in your browser?"),
    ("chat.link.warning", "Only open links from people you trust."),
    ("chat.copy", "Copy to Clipboard"),
    ("multiplayer.confirm_command.title", "Confirm Command Execution"),
    (
        "multiplayer.confirm_command.parse_errors",
        "You are trying to execute an unrecognized or invalid command.\nAre you sure?\nCommand: %s",
    ),
    (
        "multiplayer.confirm_command.permissions_required",
        "You are trying to execute a command that requires elevated permissions.\nThis might negatively affect your game.\nAre you sure?\nCommand: %s",
    ),
    (
        "multiplayer.confirm_command.signature_required",
        "This command sends a chat message in your name.\nReview it before sending.\nCommand: %s",
    ),
    ("multiplayer.confirm_command.run_command", "Run Command"),
    ("multiplayer.confirm_command.suggest_command", "Copy to Chat Screen"),
    ("key.quickActions", "Quick Actions"),
    ("key.categories.misc", "Miscellaneous"),
    ("gamerule.locatorBar", "Enable player Locator Bar"),
    (
        "gamerule.locatorBar.description",
        "When enabled, a bar is shown on the screen to indicate the direction of players.",
    ),
    ("chat.coordinates.tooltip", "Click to teleport"),
];

/// `key`'s text: a pack's, else the English above, else `None`.
pub fn translation(key: &str) -> Option<String> {
    crate::resource_pack::lang::get(key).or_else(|| ENGLISH.iter().find(|(k, _)| *k == key).map(|(_, v)| v.to_string()))
}

/// `key`'s text, or the key.
pub fn tr(key: &str) -> String {
    translation(key).unwrap_or_else(|| key.to_string())
}

/// `key`'s text with `args` in its `%s` places.
pub fn tr_with(key: &str, args: &[String]) -> String {
    text::format(&tr(key), args)
}

/// The deepest nesting resolved (`ComponentUtils`' limit is 100; plain
/// text past it, as Java copies the rest).
const DEPTH: usize = 100;

fn resolve(c: &Component, depth: usize) -> String {
    if depth > DEPTH {
        return text::plain(c);
    }
    let mut out = match &c.content {
        Content::Text(t) => t.clone(),
        Content::Translate { key, fallback, with } => {
            let template = translation(key).or_else(|| fallback.clone()).unwrap_or_else(|| key.clone());
            let args: Vec<String> = with
                .iter()
                .map(|a| match a {
                    Arg::Plain(s) => s.clone(),
                    Arg::Component(c) => resolve(c, depth + 1),
                })
                .collect();
            text::format(&template, &args)
        }
        Content::Keybind(k) => text::keybind(k),
        Content::Object(Some(fallback)) => resolve(fallback, depth + 1),
        _ => text::plain(&Component { content: c.content.clone(), style: Default::default(), extra: Vec::new() }),
    };
    for e in &c.extra {
        out += &resolve(e, depth + 1);
    }
    out
}

/// A component's text, as one string (lines split at `\n`).
pub fn plain(v: &Value) -> String {
    match text::from_value(v, &[], 0) {
        Ok(c) => resolve(&c, 0),
        Err(_) => v.as_str().map_or_else(String::new, str::to_string),
    }
}

/// The first click event a component's styles carry, as the action name
/// the game's component reader keeps (`run_command`, `show_dialog`, …),
/// and its JSON object, for a message's click (Track 5 owns the per-span
/// handling).
pub fn first_click(v: &Value) -> Option<&serde_json::Map<String, Value>> {
    match v {
        Value::Object(o) => {
            o.get("click_event").and_then(Value::as_object).or_else(|| o.get("extra").and_then(first_click))
        }
        Value::Array(list) => list.iter().find_map(first_click),
        _ => None,
    }
}
