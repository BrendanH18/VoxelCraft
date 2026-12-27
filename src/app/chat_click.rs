//! v1.8 Track 5 (DEF-03): clicks and hovers on the open chat's styled text,
//! as Java's `ChatScreen.mouseClicked`, `handleComponentClicked`,
//! `Screen.defaultHandleGameClickEvent` and `GuiGraphicsExtractor
//! .componentHoverEffect` handle them, and the confirm screens a click can
//! open (`ConfirmLinkScreen`, `ClientPacketListener
//! .openSendConfirmationWindow`).
//!
//! v1.10 Track 2 (UX-03b): Web Links and Prompt on Links decide what an
//! `open_url` click does (`Screen.clickUrlAction`): nothing, open the page
//! at once, or Java's untrusted link screen (Yes, Copy to Clipboard, No).

use super::Game;
use super::console::{ChatView, chat_rows, draw_chat};
use super::gui::style;
use crate::render::ui::{Color, Ui, WHITE};
use voxelcraft::agent::PermissionLevel;
use voxelcraft::dialog::text::tr;
use voxelcraft::text::{ClickEvent, HoverEvent, Style, Text, YELLOW};

/// What a click on chat text does (`handleComponentClicked`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum ChatClick {
    /// Shift held: the style's insertion goes into the input at the caret.
    Insert(String),
    /// `run_command`, its leading `/` dropped (`Commands.trimOptionalPrefix`).
    Run(String),
    /// `suggest_command`: the input becomes the text.
    Suggest(String),
    CopyToClipboard(String),
    /// v1.14 Track 9: `open_file`, only ever from the game's own lines.
    OpenFile(std::path::PathBuf),
    /// `open_url`: the link screen.
    Link(String),
    /// `show_dialog`: a dialog's id, or its definition as JSON text.
    Dialog(String),
}

/// `ChatScreen.handleComponentClicked`: with Shift held, only an insertion
/// counts (a click event is ignored); without, the click event. A
/// `change_page` does nothing in the chat (`defaultHandleClickEvent` only
/// logs it), and `custom` needs the server's custom actions, which the chat
/// doesn't send. `show_dialog` opens the dialog (`showDialog`).
pub(super) fn click_action(style: &Style, shift: bool) -> Option<ChatClick> {
    if shift {
        return style.insertion.as_deref().map(|i| ChatClick::Insert(i.to_string()));
    }
    Some(match style.click.as_deref()? {
        ClickEvent::RunCommand(c) => ChatClick::Run(c.strip_prefix('/').unwrap_or(c).to_string()),
        ClickEvent::SuggestCommand(c) => ChatClick::Suggest(c.clone()),
        ClickEvent::CopyToClipboard(v) => ChatClick::CopyToClipboard(v.clone()),
        ClickEvent::OpenUrl(u) => ChatClick::Link(u.clone()),
        ClickEvent::ShowDialog(d) => ChatClick::Dialog(d.clone()),
        ClickEvent::OpenFile(path) => ChatClick::OpenFile(path.clone()),
        ClickEvent::ChangePage(_) | ClickEvent::Custom(..) => return None,
    })
}

/// `ChatScreen`'s finder: a style with a click event, or with Shift held
/// one with an insertion (`ClickableStyleFinder.includeInsertions`).
pub(super) fn clickable(style: &Style, shift: bool) -> bool {
    style.click.is_some() || (shift && style.insertion.is_some())
}

/// `ClientPacketListener.verifyCommand`'s outcomes for a clicked command.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum CommandCheck {
    NoIssues,
    /// It doesn't parse as a whole for this player (a command beyond their
    /// permission doesn't exist for them).
    ParseErrors,
    /// It sends chat in the player's name (`SignableCommand`: a
    /// `MessageArgument`, as `/msg`, `/say`, `/me` and `/teammsg` take).
    SignatureRequired,
    /// It parses, but not for a player without permissions.
    PermissionsRequired,
}

impl CommandCheck {
    /// The same warning is shown for a click in chat or in a dialog.
    pub(super) fn message_key(self) -> Option<&'static str> {
        match self {
            Self::NoIssues => None,
            Self::ParseErrors => Some("multiplayer.confirm_command.parse_errors"),
            Self::PermissionsRequired => Some("multiplayer.confirm_command.permissions_required"),
            Self::SignatureRequired => Some("multiplayer.confirm_command.signature_required"),
        }
    }
}

/// `verifyCommand` for `command` (no `/`) as a player at `level`.
pub(super) fn verify_command(command: &str, players: &[String], level: PermissionLevel) -> CommandCheck {
    let input = format!("/{command}");
    if !level.allows(&input) || !voxelcraft::commands::parses(&input, players) {
        return CommandCheck::ParseErrors;
    }
    let word = command.split_whitespace().next().unwrap_or("");
    if matches!(word, "msg" | "tell" | "w" | "say" | "me" | "teammsg" | "tm") {
        return CommandCheck::SignatureRequired;
    }
    if !PermissionLevel::All.allows(&input) {
        return CommandCheck::PermissionsRequired;
    }
    CommandCheck::NoIssues
}

/// v1.10 Track 2 (UX-03b): what an `open_url` click does
/// (`Screen.clickUrlAction`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum LinkAction {
    /// Web Links is off: the click does nothing.
    Ignore,
    /// Prompt on Links is off: the page opens at once.
    Open,
    /// The link screen asks first.
    Confirm,
}

/// `clickUrlAction`'s choice from Web Links (`chatLinks`) and Prompt on
/// Links (`chatLinksPrompt`).
pub(super) fn link_action(links: bool, prompt: bool) -> LinkAction {
    match (links, prompt) {
        (false, _) => LinkAction::Ignore,
        (true, false) => LinkAction::Open,
        (true, true) => LinkAction::Confirm,
    }
}

/// What a confirm screen's button does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Choice {
    /// Runs the command (the screen's accept for a command).
    Run(String),
    /// v1.10 Track 2: opens the page (`Blaze3D.openUri`).
    Open(String),
    CopyToClipboard(String),
    /// Back to the chat.
    Back,
}

/// Java's `ConfirmScreen` over the chat: a title, a centred message, an
/// optional warning and a row of buttons.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct ChatConfirm {
    pub title: Text,
    pub message: Text,
    /// `ConfirmLinkScreen.WARNING_TEXT`.
    pub warning: Option<Text>,
    /// Each button's label, width and choice.
    pub buttons: Vec<(String, f32, Choice)>,
}

impl ChatConfirm {
    /// `ConfirmLinkScreen(callback, uri, false)`: "chat.link.confirm" over
    /// the link, the warning in 0xFFCCCC, and Yes, Copy to Clipboard and
    /// No, 100 wide (v1.10 Track 2 adds Java's Yes, which opens the page).
    pub fn link(url: &str) -> Self {
        Self {
            title: Text::plain(tr("chat.link.confirm")),
            message: Text::plain(url),
            warning: Some(Text::colored(&tr("chat.link.warning"), 0xFFCCCC)),
            buttons: vec![
                (tr("gui.yes"), 100.0, Choice::Open(url.to_string())),
                (tr("chat.copy"), 100.0, Choice::CopyToClipboard(url.to_string())),
                (tr("gui.no"), 100.0, Choice::Back),
            ],
        }
    }

    /// `openSendConfirmationWindow`: "Confirm Command Execution", the
    /// check's message with the command in yellow, and 150-wide buttons:
    /// Run Command, or (a signed command from the chat screen) Copy to
    /// Clipboard of `/command`; then Back.
    pub fn command(command: &str, check: CommandCheck) -> Option<Self> {
        let message = tr(check.message_key()?);
        let (label, choice) = match check {
            CommandCheck::SignatureRequired => (tr("chat.copy"), Choice::CopyToClipboard(format!("/{command}"))),
            _ => (tr("multiplayer.confirm_command.run_command"), Choice::Run(command.to_string())),
        };
        Some(Self {
            title: Text::plain(tr("multiplayer.confirm_command.title")),
            message: Text::translate(&message, &[Text::colored(command, YELLOW)], &Style::default()),
            warning: None,
            buttons: vec![(label, 150.0, choice), (tr("gui.back"), 150.0, Choice::Back)],
        })
    }

    /// The layout in a `w` x `h` screen (`ConfirmScreen.init`: a column
    /// spaced 8 apart, centred; the message wrapped to `w - 50`, at most 15
    /// rows; the buttons 4 apart under 16 more): the message's rows, where
    /// the column starts, and each button's rectangle.
    pub fn layout(&self, w: f32, h: f32) -> (Vec<Text>, f32, Vec<[f32; 4]>) {
        let rows: Vec<Text> = self
            .message
            .as_str()
            .split('\n')
            .scan(0, |at, line| {
                let start = *at;
                *at += line.len() + 1;
                Some(self.message.slice(start, start + line.len()))
            })
            .flat_map(|line| {
                let wrapped = voxelcraft::text::wrap(&line, (w - 50.0) as i32);
                if wrapped.is_empty() { vec![Text::new()] } else { wrapped }
            })
            .take(15)
            .collect();
        let warning = if self.warning.is_some() { 9.0 + 8.0 } else { 0.0 };
        let height = 9.0 + 8.0 + 9.0 * rows.len() as f32 + 8.0 + warning + 16.0 + 20.0;
        let top = ((h - height) / 2.0).floor();
        let row_w: f32 = self.buttons.iter().map(|b| b.1).sum::<f32>() + 4.0 * (self.buttons.len() as f32 - 1.0);
        let mut x = ((w - row_w) / 2.0).floor();
        let y = top + height - 20.0;
        let buttons = self
            .buttons
            .iter()
            .map(|b| {
                let r = [x, y, b.1, 20.0];
                x += b.1 + 4.0;
                r
            })
            .collect();
        (rows, top, buttons)
    }

    /// The button under (`x`, `y`), if any.
    pub fn button_at(&self, (w, h): (f32, f32), (x, y): (f32, f32)) -> Option<&Choice> {
        let (_, _, rects) = self.layout(w, h);
        rects
            .iter()
            .zip(&self.buttons)
            .find(|(r, _)| x >= r[0] && x < r[0] + r[2] && y >= r[1] && y < r[1] + r[3])
            .map(|(_, b)| &b.2)
    }

    fn draw(&self, ui: &mut Ui, mouse: (f32, f32)) {
        let (w, h) = ui.size();
        style::container_backdrop(ui);
        let (rows, top, rects) = self.layout(w, h);
        let centred = |ui: &mut Ui, y: f32, t: &Text, c: Color| {
            ui.styled(((w - Ui::styled_width(t)) / 2.0).floor(), y, t, c);
        };
        centred(ui, top, &self.title, WHITE);
        let mut y = top + 17.0;
        for row in &rows {
            centred(ui, y, row, WHITE);
            y += 9.0;
        }
        if let Some(warning) = &self.warning {
            centred(ui, y + 8.0, warning, WHITE);
        }
        for (r, (label, _, _)) in rects.iter().zip(&self.buttons) {
            let hovered = mouse.0 >= r[0] && mouse.0 < r[0] + r[2] && mouse.1 >= r[1] && mouse.1 < r[1] + r[3];
            let look = super::gui::Look { hovered, focused: false, enabled: true, editing: false };
            super::gui::draw_button(ui, *r, label, look);
        }
    }
}

/// `HoverEvent.ShowItem`'s stack: the item with its components, as an
/// item argument reads them.
fn hover_stack(id: &str, count: i32, components: Option<&str>) -> Option<crate::inventory::Stack> {
    let components = components.and_then(|c| serde_json::from_str(c).ok());
    let mut stack = voxelcraft::agent::item_argument::display_item(id, components.as_ref())
        .or_else(|_| voxelcraft::agent::item_argument::parse(id))
        .ok()?;
    stack.count = count.clamp(1, 99) as u8;
    Some(stack)
}

/// `EntityType.getDescription` uses `Util.makeDescriptionId` for the
/// language key. A pack can name either a built-in type or a mod's.
fn entity_type_name(kind: &str) -> String {
    use voxelcraft::entity::targets::{title_case, type_name};
    let (ns, path) = kind.split_once(':').unwrap_or(("minecraft", kind));
    let key = format!("entity.{ns}.{}", path.replace('/', "."));
    voxelcraft::resource_pack::lang::get(&key).unwrap_or_else(|| {
        if ns == "minecraft" {
            type_name(path)
        } else {
            voxelcraft::mods::mobs::find(kind).map_or_else(|| title_case(path), |mob| mob.name.clone())
        }
    })
}

/// `HoverEvent.EntityTooltipInfo.getTooltipLines`: the name, "Type: %s",
/// then the UUID.
pub(super) fn entity_lines(kind: &str, uuid: &str, name: Option<&Text>) -> Vec<Text> {
    let mut lines: Vec<Text> = name.cloned().into_iter().collect();
    let kind = Text::from(entity_type_name(kind));
    lines.push(Text::translate(&tr("gui.entity_tooltip.type"), &[kind], &Style::default()));
    lines.push(Text::plain(uuid));
    lines
}

impl Game {
    /// The open chat's style under the mouse that passes `want`.
    fn chat_style_under(&self, want: impl Fn(&Style) -> bool) -> Option<Style> {
        let scale = self.ui_scale();
        let (_, h) = self.ui_size();
        let mouse = (self.cursor_px.0 / scale, self.cursor_px.1 / scale);
        let rows = chat_rows(&self.console, &self.settings.chat, &|k| self.settings.keys.key_name(k));
        super::console::style_under(&rows, &self.settings, self.console.scroll, h as f32 / scale, mouse, want)
    }

    /// A left click with the chat open (`ChatScreen.mouseClicked` for
    /// `MOUSE_BUTTON_LEFT`), or on a confirm screen's button.
    pub(super) fn chat_click(&mut self) {
        let scale = self.ui_scale();
        let (w, h) = self.ui_size();
        let mouse = (self.cursor_px.0 / scale, self.cursor_px.1 / scale);
        if let Some(confirm) = &self.console.confirm {
            if let Some(choice) = confirm.button_at((w as f32 / scale, h as f32 / scale), mouse).cloned() {
                self.audio.ui_click();
                self.console.confirm = None;
                self.chat_choice(choice);
            }
            return;
        }
        if let Some(row) = self.suggestion_under_mouse() {
            self.console.pick_suggestion(row);
            return;
        }
        if self.click_leave_bed() {
            return;
        }
        let shift = self.modifiers.shift_key();
        let Some(style) = self.chat_style_under(|s| clickable(s, shift)) else { return };
        if let Some(action) = click_action(&style, shift) {
            self.chat_act(action);
        }
    }

    /// Carries out a chat click.
    pub(super) fn chat_act(&mut self, action: ChatClick) {
        use super::gui::{Clipboard, SystemClipboard};
        self.console.clear_suggestions();
        match action {
            ChatClick::Insert(text) => self.console_insert(&text),
            ChatClick::Suggest(text) => self.console.input = text,
            ChatClick::CopyToClipboard(text) => SystemClipboard.set(&text),
            ChatClick::OpenFile(path) => self.open_written(&path),
            // v1.10 Track 2: `clickUrlAction` under Web Links and Prompt on Links.
            ChatClick::Link(url) => match link_action(self.settings.chat_links, self.settings.chat_links_prompt) {
                LinkAction::Ignore => {}
                LinkAction::Open => crate::update::install::open_url(&url),
                LinkAction::Confirm => self.console.confirm = Some(ChatConfirm::link(&url)),
            },
            // `ClientCommonPacketListenerImpl.showDialog`: the dialog by its
            // id in the registry (a guest's is its host's), or inline.
            ChatClick::Dialog(dialog) => {
                let value = match serde_json::from_str(&dialog) {
                    Ok(inline @ serde_json::Value::Object(_)) => inline,
                    _ => serde_json::Value::String(dialog),
                };
                let shown =
                    voxelcraft::dialog::parse_ref(&value, 0).ok().and_then(|r| self.dialogs.registry.resolve(&r));
                if let Some(d) = shown {
                    self.show_dialog(d);
                }
            }
            ChatClick::Run(command) => {
                let check = verify_command(&command, &self.command_players(), self.own_level());
                match ChatConfirm::command(&command, check) {
                    Some(confirm) => self.console.confirm = Some(confirm),
                    None => self.execute_line(&format!("/{command}")),
                }
            }
        }
    }

    fn chat_choice(&mut self, choice: Choice) {
        use super::gui::{Clipboard, SystemClipboard};
        match choice {
            Choice::Run(command) => self.execute_line(&format!("/{command}")),
            Choice::Open(url) => crate::update::install::open_url(&url),
            Choice::CopyToClipboard(text) => SystemClipboard.set(&text),
            Choice::Back => {}
        }
    }

    /// `EditBox.insertText` at the end of the input (the console's caret
    /// is always there), within its 256 characters.
    fn console_insert(&mut self, text: &str) {
        for c in text.chars().filter(|c| voxelcraft::text::allowed_chat_character(*c)) {
            if self.console.input.chars().count() >= 256 {
                break;
            }
            self.console.input.push(c);
        }
    }

    /// The confirm screen over the chat, or the hover text under the mouse.
    pub(super) fn chat_overlay_ui(&self, ui: &mut Ui) {
        let mouse = (self.cursor_px.0 / ui.scale, self.cursor_px.1 / ui.scale);
        if let Some(confirm) = &self.console.confirm {
            confirm.draw(ui, mouse);
            return;
        }
        let Some(style) = self.chat_style_under(|s| s.hover.is_some()) else { return };
        match style.hover.as_deref() {
            Some(HoverEvent::ShowText(text)) => {
                let width = (ui.size().0 / 2.0).max(200.0) as i32;
                hover_tooltip(ui, voxelcraft::text::wrap(text, width), mouse);
            }
            Some(HoverEvent::ShowItem { id, count, components }) => {
                if let Some(stack) = hover_stack(id, *count, components.as_deref()) {
                    self.chat_item_tooltip(ui, stack);
                }
            }
            // Java shows an entity's lines with advanced tooltips only.
            Some(HoverEvent::ShowEntity { kind, uuid, name }) if self.settings.advanced_tooltips => {
                hover_tooltip(ui, entity_lines(kind, uuid, name.as_ref()), mouse);
            }
            _ => {}
        }
    }

    /// The unfocused chat behind a confirm screen.
    pub(super) fn chat_behind_confirm(&self, ui: &mut Ui) {
        let rows = chat_rows(&self.console, &self.settings.chat, &|k| self.settings.keys.key_name(k));
        let view = ChatView { focused: false, scroll: 0, new_since_scroll: false, queued: self.console.queue.len() };
        draw_chat(ui, &self.settings, &rows, &view);
    }
}

/// A tooltip of styled lines at the mouse, as Java's
/// `DefaultTooltipPositioner` places one: 12 right of and 12 above the
/// mouse, flipped left when it would leave the screen, kept above its
/// bottom.
pub(super) fn hover_tooltip(ui: &mut Ui, lines: Vec<Text>, mouse: (f32, f32)) {
    if lines.is_empty() {
        return;
    }
    let tip = super::tooltips::Tip { lines, title: 0 };
    let (w, h) = tip.size();
    tip.draw(ui, super::tooltips::beside(mouse, ui.size(), w, h));
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    fn clicking(click: ClickEvent) -> Style {
        Style { click: Some(Arc::new(click)), ..Style::default() }
    }

    #[test]
    fn item_hovers_keep_json_numbers_and_fall_back_on_invalid_components() {
        let hover = |parts| hover_stack("stick", 2, Some(parts)).unwrap();
        let stack = hover(r#"{"custom_name":"Key","custom_data":{"id":2147483648}}"#);
        assert_eq!(stack.count, 2);
        assert_eq!(stack.name.as_str(), Some("Key"));
        let data = stack.extra.unwrap().custom_data().unwrap();
        assert_eq!(data.get("id"), Some(&voxelcraft::nbt::Tag::Long(2147483648)));
        assert_eq!(hover(r#"{"custom_name":"Key","unknown":{}}"#).name.as_str(), None);
    }

    /// `handleComponentClicked`'s dispatch.
    #[test]
    fn clicks_do_what_javas_chat_screen_does() {
        let run = clicking(ClickEvent::RunCommand("/time set day".into()));
        assert_eq!(click_action(&run, false), Some(ChatClick::Run("time set day".into())), "the / is trimmed");
        let bare = clicking(ClickEvent::RunCommand("say hi".into()));
        assert_eq!(click_action(&bare, false), Some(ChatClick::Run("say hi".into())));
        let suggest = clicking(ClickEvent::SuggestCommand("/tell Ada ".into()));
        assert_eq!(click_action(&suggest, false), Some(ChatClick::Suggest("/tell Ada ".into())));
        let copy = clicking(ClickEvent::CopyToClipboard("seed".into()));
        assert_eq!(click_action(&copy, false), Some(ChatClick::CopyToClipboard("seed".into())));
        let url = clicking(ClickEvent::OpenUrl("https://example.org".into()));
        assert_eq!(click_action(&url, false), Some(ChatClick::Link("https://example.org".into())));
        assert_eq!(click_action(&clicking(ClickEvent::ChangePage(2)), false), None, "pages turn only in books");
        let dialog = clicking(ClickEvent::ShowDialog("minecraft:quick_actions".into()));
        assert_eq!(click_action(&dialog, false), Some(ChatClick::Dialog("minecraft:quick_actions".into())));
        // Shift: the insertion, and never the click event.
        let both = Style { insertion: Some(Arc::from("Ada")), ..run.clone() };
        assert_eq!(click_action(&both, true), Some(ChatClick::Insert("Ada".into())));
        assert_eq!(click_action(&run, true), None);
        assert!(
            clickable(&run, false) && !clickable(&Style { insertion: Some(Arc::from("x")), ..Style::default() }, false)
        );
        assert!(clickable(&Style { insertion: Some(Arc::from("x")), ..Style::default() }, true));
    }

    /// `verifyCommand`: a level-0 command runs; others ask first.
    #[test]
    fn clicked_commands_are_checked_as_javas_are() {
        let players = vec!["Ada".to_string()];
        let owner = PermissionLevel::Owners;
        assert_eq!(verify_command("help", &players, owner), CommandCheck::NoIssues);
        assert_eq!(verify_command("time set day", &players, owner), CommandCheck::PermissionsRequired);
        assert_eq!(verify_command("say hi", &players, owner), CommandCheck::SignatureRequired);
        assert_eq!(verify_command("msg Ada hi", &players, owner), CommandCheck::SignatureRequired);
        assert_eq!(verify_command("nonsense", &players, owner), CommandCheck::ParseErrors);
        assert_eq!(
            verify_command("time set day", &players, PermissionLevel::All),
            CommandCheck::ParseErrors,
            "a command beyond the player doesn't exist for them"
        );
        let confirm = ChatConfirm::command("time set day", CommandCheck::PermissionsRequired).unwrap();
        assert_eq!(confirm.buttons[0].2, Choice::Run("time set day".into()));
        assert!(confirm.message.ends_with("Command: time set day"));
        assert_eq!(confirm.message.style_at(confirm.message.len() - 1).color, Some(YELLOW));
        let signed = ChatConfirm::command("say hi", CommandCheck::SignatureRequired).unwrap();
        assert_eq!(signed.buttons[0].2, Choice::CopyToClipboard("/say hi".into()));
        assert!(ChatConfirm::command("help", CommandCheck::NoIssues).is_none());
    }

    /// `ConfirmLinkScreen(..., false)`: the link, Java's warning, then Yes,
    /// Copy to Clipboard and No.
    #[test]
    fn the_link_screen_offers_to_open_or_copy() {
        let link = ChatConfirm::link("https://example.org/a");
        assert_eq!(link.message, "https://example.org/a");
        assert_eq!(link.warning.as_ref().unwrap().style_at(0).color, Some(0xFFCCCC));
        let labels: Vec<_> = link.buttons.iter().map(|b| (b.0.as_str(), b.1)).collect();
        assert_eq!(labels, [("Yes", 100.0), ("Copy to Clipboard", 100.0), ("No", 100.0)]);
        // 320 x 240: title, one message row, the warning, then the buttons
        // 16 under it, centred with 4 between.
        let (rows, top, rects) = link.layout(320.0, 240.0);
        assert_eq!(rows.len(), 1);
        let height = 9.0 + 8.0 + 9.0 + 8.0 + 17.0 + 36.0;
        assert_eq!(top, ((240.0 - height) / 2.0_f32).floor());
        assert_eq!(rects[0], [6.0, top + height - 20.0, 100.0, 20.0]);
        assert_eq!((rects[1][0], rects[2][0]), (110.0, 214.0));
        let y = rects[0][1] + 1.0;
        assert_eq!(link.button_at((320.0, 240.0), (10.0, y)), Some(&Choice::Open("https://example.org/a".into())));
        assert_eq!(
            link.button_at((320.0, 240.0), (112.0, y)),
            Some(&Choice::CopyToClipboard("https://example.org/a".into()))
        );
        assert_eq!(link.button_at((320.0, 240.0), (108.0, y)), None, "the gap");
        assert_eq!(link.button_at((320.0, 240.0), (300.0, y)), Some(&Choice::Back));
    }

    #[test]
    fn confirmation_text_from_a_pack_keeps_the_action_and_the_command_style() {
        if !crate::app::isolated_pack_test() {
            return;
        }
        voxelcraft::resource_pack::lang::set(
            [
                ("chat.link.confirm".into(), "Visit this site?".into()),
                ("chat.link.warning".into(), "Check the address.".into()),
                ("chat.copy".into(), "Copy".into()),
                ("multiplayer.confirm_command.signature_required".into(), "Send %1$s? (100%%)".into()),
            ]
            .into(),
        );
        let url = "https://example.org/a%20b";
        let link = ChatConfirm::link(url);
        assert_eq!(link.title, "Visit this site?");
        assert_eq!(link.message, url);
        assert_eq!(link.warning.unwrap(), "Check the address.");
        assert_eq!(link.buttons[0].0, "Yes");
        assert_eq!(link.buttons[1].0, "Copy");
        assert_eq!(link.buttons[1].2, Choice::CopyToClipboard(url.into()));

        let signed = ChatConfirm::command("me waves 50%", CommandCheck::SignatureRequired).unwrap();
        assert_eq!(signed.message, "Send me waves 50%? (100%)");
        assert_eq!(signed.message.style_at("Send ".len()).color, Some(YELLOW));
        assert_eq!(signed.buttons[0].0, "Copy");
        assert_eq!(signed.buttons[0].2, Choice::CopyToClipboard("/me waves 50%".into()));
    }

    /// v1.10 Track 2: `clickUrlAction`: Web Links off ignores the click,
    /// Prompt on Links off opens at once, both on ask first.
    #[test]
    fn web_links_and_prompt_on_links_choose_what_a_link_does() {
        assert_eq!(link_action(true, true), LinkAction::Confirm);
        assert_eq!(link_action(true, false), LinkAction::Open);
        assert_eq!(link_action(false, true), LinkAction::Ignore);
        assert_eq!(link_action(false, false), LinkAction::Ignore);
    }

    #[test]
    fn entity_hovers_list_name_type_and_uuid() {
        let name = Text::colored("Bob", YELLOW);
        let lines = entity_lines("minecraft:wandering_trader", "1-2", Some(&name));
        assert_eq!(lines, [name, Text::plain("Type: Wandering Trader"), Text::plain("1-2")]);
        for (kind, expected) in [
            ("minecraft:tnt", "Primed TNT"),
            ("minecraft:egg", "Thrown Egg"),
            ("minecraft:ender_pearl", "Thrown Ender Pearl"),
            ("minecraft:experience_bottle", "Thrown Bottle o' Enchanting"),
            ("minecraft:breeze_wind_charge", "Wind Charge"),
            ("minecraft:eye_of_ender", "Eye of Ender"),
            ("minecraft:spawner_minecart", "Minecart with Monster Spawner"),
            ("minecraft:tnt_minecart", "Minecart with TNT"),
            ("minecraft:command_block_minecart", "Minecart with Command Block"),
            ("minecraft:dark_oak_chest_boat", "Dark Oak Boat with Chest"),
            ("minecraft:bamboo_chest_raft", "Bamboo Raft with Chest"),
            ("demo:egg", "Egg"),
        ] {
            assert_eq!(
                entity_lines(kind, "1-2", None),
                [Text::plain(format!("Type: {expected}")), Text::plain("1-2")],
                "{kind}"
            );
        }
    }

    #[test]
    fn entity_hover_translates_the_label_and_the_type_separately() {
        if !crate::app::isolated_pack_test() {
            return;
        }
        voxelcraft::mods::mobs::register("demo", "wolf", r#"{"name":"Ember Wolf","base":"wolf"}"#).unwrap();
        assert_eq!(entity_lines("demo:wolf", "1-2", None)[0], "Type: Ember Wolf");
        voxelcraft::resource_pack::lang::set(
            [
                ("gui.entity_tooltip.type".into(), "%1$s (kind)".into()),
                ("entity.minecraft.tnt".into(), "Explosive".into()),
                ("entity.demo.rare.egg".into(), "Spotted Egg".into()),
                ("entity.demo.wolf".into(), "Ash Wolf".into()),
            ]
            .into(),
        );
        assert_eq!(entity_lines("minecraft:tnt", "1-2", None)[0], "Explosive (kind)");
        assert_eq!(entity_lines("demo:rare/egg", "1-2", None)[0], "Spotted Egg (kind)");
        assert_eq!(entity_lines("demo:wolf", "1-2", None)[0], "Ash Wolf (kind)");
        assert_eq!(entity_lines("ender_pearl", "1-2", None)[0], "Thrown Ender Pearl (kind)");
    }
}
