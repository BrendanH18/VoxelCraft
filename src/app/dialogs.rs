//! v1.8 Track 7 (DEF-03): dialogs on screen. The model, its codec and the
//! registry are the library's ([`voxelcraft::dialog`]); this is the
//! client's half: `DialogScreen` and its kinds (`SimpleDialogScreen` for
//! notices and confirmations, `ButtonListDialogScreen` for the lists),
//! the controls of the inputs, the custom screen warning,
//! `WaitingForResponseScreen`, what a button's click event does
//! (`DialogScreen.handleDialogClickEvent` and the default handling), and
//! how a dialog arrives (`showDialog`, `clearDialog`).
//!
//! A dialog sits on the menu stack like any screen: one opened over play
//! frees the mouse, one opened from the pause menu goes back to it, and a
//! new dialog takes the place of one on top, as Java's `previousScreen`
//! makes it. The screens take the mouse, the keyboard and the controller
//! through the shared menu toolkit.

use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;
use std::time::Instant;

use serde_json::Value as Json;
use voxelcraft::dialog::answers::Answers;
use voxelcraft::dialog::{self, Action, AfterAction, Body, Button, ClickEvent, Control, Dialog, Kind, Registry, Value};
use voxelcraft::entity::PlayerId;
use winit::keyboard::KeyCode;

use super::Game;
use super::gui::{self, BUTTON_H, Clipboard, Confirm, Key, Look, Rect, Screen, Size, Step, TextField, Widget, style};
use super::menu::MenuAction;
use super::options::OptionsHost;
use crate::render::ui::{Ui, WHITE};

/// The one place the dialogs' (and the locator bar's) text goes from a
/// component to drawn text: v1.8 Track 5's styled text, so titles, labels
/// and message bodies keep their colours and styles. Button labels and
/// tooltips are widgets' plain strings.
pub(super) mod styled {
    use super::Json;
    use crate::render::ui::{Color, Ui};
    use voxelcraft::text::Text;

    /// A component's text, as one string.
    pub fn text(v: &Json) -> String {
        voxelcraft::dialog::text::plain(v)
    }

    /// The component with its styles (v1.8 Track 5's text); one that
    /// doesn't read as a component is its plain text.
    fn rich(v: &Json) -> Text {
        voxelcraft::text::from_json(v).unwrap_or_else(|| Text::plain(text(v)))
    }

    /// Its widest line, in UI pixels.
    pub fn width(v: &Json) -> f32 {
        voxelcraft::text::wrap(&rich(v), i32::MAX).iter().map(Ui::styled_width).fold(0.0, f32::max)
    }

    /// Its lines, wrapped to `width` (`Font.split`).
    pub fn lines(v: &Json, width: f32) -> Vec<Text> {
        voxelcraft::text::wrap(&rich(v), width.max(1.0) as i32)
    }

    /// One line of it at `x`, `y`, with a shadow; returns its width.
    pub fn draw(ui: &mut Ui, x: f32, y: f32, v: &Json, color: Color) -> f32 {
        let text = rich(v);
        if text.as_str().contains('\n') {
            return ui.text(x, y, &text.as_str().replace('\n', " "), color);
        }
        ui.styled(x, y, &text, color)
    }

    /// It wrapped to `width` from `top`, each line centred in `width` from
    /// `x` or from `x` itself, 9 pixels apart (`MultiLineTextWidget`).
    pub fn draw_block(ui: &mut Ui, x: f32, top: f32, width: f32, v: &Json, centred: bool, color: Color) {
        for (i, line) in lines(v, width).iter().enumerate() {
            let lx = if centred { x + ((width - Ui::styled_width(line)) / 2.0).floor() } else { x };
            ui.styled(lx, top + i as f32 * 9.0, line, color);
        }
    }
}

/// The dialogs this game knows, and one waiting for the screen on top.
#[derive(Default)]
pub(super) struct Dialogs {
    /// The registry: the host's from its data packs, a guest's copy of
    /// its host's.
    pub registry: Registry,
    /// What arrived while a dialog's screen was on top; that screen takes
    /// it on its next frame.
    incoming: Option<Incoming>,
    /// The menu stack is out of the game while a screen's own callback
    /// runs ([`Game::with_menu`]). A dialog shown or cleared meanwhile (a
    /// button's command ran `/dialog`) waits in `incoming` for the stack.
    pub(super) menu_out: bool,
    /// A guest: a dialog its host showed by an id its copy of the
    /// registry doesn't have yet (the copy is on its way).
    pending: Option<Json>,
    /// The custom click actions the host received, newest last (Java's
    /// server only logs them; kept for `/` tests and the log).
    pub custom_actions: Vec<(String, Option<Json>)>,
    /// v1.13 Track 4: the same, with who sent them, until the mods are told
    /// ([`Game::take_dialog_answers`]).
    answers: VecDeque<Answer>,
    /// v1.13 Track 13: the mod's dialog each player was shown last. One
    /// from a command, or a clear, takes it away.
    current: BTreeMap<PlayerId, Current>,
}

/// v1.13 Track 13: a mod's dialog on a player's screen. It stays here once
/// answered, since the screen that waits for the server's reply is the
/// mod's to close.
struct Current {
    /// The mod, and its number for the dialog.
    owner: (Arc<str>, u32),
    answers: Answers,
    answered: bool,
}

/// v1.13 Track 4: a player's custom click action, in a dialog or on a sign.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Answer {
    pub player: PlayerId,
    /// v1.13 Track 13: the mod whose dialog it answers, with its number;
    /// `None` when it was no mod's.
    pub dialog: Option<(Arc<str>, u32)>,
    /// The action's id, with its namespace.
    pub id: String,
    pub payload: Option<Json>,
}

/// The most answers waiting. The oldest that no mod hears go first, then
/// the player's own.
const MAX_ANSWERS: usize = 256;

/// v1.13 Track 4: whose dialog it is and what is under it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Place {
    /// Nothing is under the dialog (it opened over play).
    pub over_game: bool,
    /// The controller player whose view it is in; `None` for this
    /// computer's own player.
    pub seat: Option<Arc<str>>,
}

impl Place {
    fn seat(&self) -> Option<&str> {
        self.seat.as_deref()
    }
}

impl From<bool> for Place {
    fn from(over_game: bool) -> Self {
        Self { over_game, seat: None }
    }
}

/// What `/dialog` did to a player's screen.
pub(super) enum Incoming {
    Show(Arc<Dialog>),
    Clear,
}

impl Dialogs {
    pub fn new(registry: Registry) -> Self {
        Self { registry, ..Self::default() }
    }

    /// v1.13 Track 13: the mod's dialog that `player`'s custom action `id`
    /// answers, if one of its buttons sends that and it wasn't answered
    /// before. A dialog that stays open can be answered again.
    fn answered(&mut self, player: PlayerId, id: &str) -> Option<(Arc<str>, u32)> {
        let c = self.current.get_mut(&player).filter(|c| c.answers.has(id) && (c.answers.again || !c.answered))?;
        c.answered = true;
        Some(c.owner.clone())
    }
}

/// Where the screen goes after a button's click event: `DialogAction`
/// with the screen it names (`runAction`'s `screenToActivate`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum After {
    /// Back to the screen under the dialog.
    Close,
    /// The dialog stays.
    Stay,
    /// The waiting screen in the dialog's place.
    Wait,
}

impl After {
    fn of(a: AfterAction) -> Self {
        match a {
            AfterAction::Close => After::Close,
            AfterAction::None => After::Stay,
            AfterAction::WaitForResponse => After::Wait,
        }
    }

    /// `place`: the dialog's it follows.
    pub fn step(self, place: &Place) -> Step<Game> {
        match self {
            After::Close => Step::Pop,
            After::Stay => Step::Stay,
            After::Wait => Step::replace(Waiting::new(place.clone())),
        }
    }
}

/// What `ClientPacketListener.verifyCommand` finds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum CommandCheck {
    NoIssues,
    ParseErrors,
    SignatureRequired,
    PermissionsRequired,
}

/// The commands whose message argument Java signs (`SignableCommand`):
/// one run from a dialog must be confirmed and can only go through chat.
fn signed(line: &str) -> bool {
    let mut words = line.split_whitespace();
    match words.next().unwrap_or("") {
        "say" | "me" => words.next().is_some(),
        "msg" | "tell" | "w" => words.nth(1).is_some(),
        "teammsg" | "tm" => words.next().is_some(),
        _ => false,
    }
}

impl Game {
    /// `ClientCommonPacketListenerImpl.showDialog`: a dialog on this
    /// screen, in the place of a dialog on top, else over the screen open
    /// (or over play).
    pub(super) fn show_dialog(&mut self, d: Arc<Dialog>) {
        if self.dialogs.menu_out || self.menu.top_is_dialog() {
            self.dialogs.incoming = Some(Incoming::Show(d));
            return;
        }
        if self.menu.is_open() {
            self.menu.open(DialogScreen::new(d, false));
        } else {
            self.open_menu_screen(DialogScreen::new(d, true));
        }
    }

    /// `clearDialog`: the dialog on top goes back to the screen under it.
    pub(super) fn clear_dialog(&mut self) {
        if self.dialogs.menu_out || self.menu.top_is_dialog() {
            self.dialogs.incoming = Some(Incoming::Clear);
        }
    }

    /// The menu stack is back from a screen's callback: a dialog shown
    /// meanwhile opens now unless a dialog's screen is on top to take it,
    /// and a `clearDialog` with no dialog left does nothing.
    pub(super) fn settle_dialogs(&mut self) {
        if self.menu.top_is_dialog() {
            return;
        }
        if let Some(Incoming::Show(d)) = self.dialogs.incoming.take() {
            self.show_dialog(d);
        }
    }

    /// The Quick Actions key (`Minecraft.handleKeybinds`): the tagged
    /// dialog, or the list of them. Whether there was one.
    pub(super) fn quick_actions(&mut self) -> bool {
        let Some(d) = self.dialogs.registry.quick_action() else { return false };
        // v1.13 Track 13: it takes a mod's place on this screen.
        self.note_dialog(PlayerId::HOST, None);
        self.show_dialog(d);
        true
    }

    /// A guest: the dialog its host showed it (LAN tag 31), or `None`
    /// to clear it.
    pub(super) fn receive_lan_dialog(&mut self, shown: Option<Json>) {
        let Some(v) = shown else {
            self.dialogs.pending = None;
            self.clear_dialog();
            return;
        };
        match voxelcraft::commands::dialog::Shown::from_lan(&v, &self.dialogs.registry) {
            Some(s) => {
                self.dialogs.pending = None;
                self.show_dialog(s.dialog);
            }
            // An id the registry copy hasn't got yet waits for it.
            None if v.get("id").is_some() => self.dialogs.pending = Some(v),
            None => log::warn!("Couldn't show the host's dialog: {v}"),
        }
    }

    /// A guest: the host's registry, whole (LAN tag 30).
    pub(super) fn receive_lan_dialogs(&mut self, v: &Json) {
        self.dialogs.registry = Registry::from_lan(v);
        if let Some(waiting) = self.dialogs.pending.take() {
            self.receive_lan_dialog(Some(waiting));
        }
    }

    /// This player's own command level, for a command a click would run:
    /// the host's, or a LAN guest's as the host last told it (an operator
    /// or not).
    pub(super) fn own_level(&self) -> voxelcraft::agent::PermissionLevel {
        if self.lan.client.is_none() {
            self.host_level()
        } else if self.lan.operator {
            voxelcraft::agent::PermissionLevel::Gamemasters
        } else {
            voxelcraft::agent::PermissionLevel::All
        }
    }

    /// `verifyCommand` against this player's own commands: the game reads
    /// it, it signs no chat, and a player without permissions could run it.
    /// v1.13 Track 4: `seat` is the controller player who clicked.
    pub(super) fn check_dialog_command(&self, seat: Option<&str>, line: &str) -> CommandCheck {
        let level = seat.map_or_else(|| self.own_level(), |name| self.player_level(name));
        if !level.allows(line) || !voxelcraft::commands::parses(line, &self.command_players()) {
            CommandCheck::ParseErrors
        } else if signed(line) {
            CommandCheck::SignatureRequired
        } else if !voxelcraft::agent::PermissionLevel::All.allows(line) {
            CommandCheck::PermissionsRequired
        } else {
            CommandCheck::NoIssues
        }
    }

    /// `ServerboundChatCommandPacket`: the command run as this player,
    /// its feedback in chat (a guest's host runs it).
    pub(super) fn run_dialog_command(&mut self, seat: Option<&str>, line: &str) {
        let line = format!("/{line}");
        match seat {
            Some(name) => self.run_pad_command(name, &line),
            None => self.execute_line(&line),
        }
    }

    /// `ServerboundCustomClickActionPacket`: Java's server only logs it; a
    /// guest sends it to its host (LAN tag 32), which logs it too.
    pub(super) fn send_custom_action(&mut self, seat: Option<&str>, id: String, payload: Option<Json>) {
        if self.lan.client.is_some() {
            self.lan_custom_action(&id, payload.as_ref());
        } else {
            self.received_custom_action(seat, id, payload);
        }
    }

    /// `ServerCommonPacketListenerImpl.handleCustomClickAction`.
    pub(super) fn received_custom_action(&mut self, from: Option<&str>, id: String, payload: Option<Json>) {
        let who = from.unwrap_or(&self.lan.profile);
        log::info!("Received custom click action {id} with payload {payload:?} from {who}");
        if self.dialogs.custom_actions.len() == 64 {
            self.dialogs.custom_actions.remove(0);
        }
        self.dialogs.custom_actions.push((id.clone(), payload.clone()));
        // v1.13 Track 4: and for the mods, with the player.
        let player = match from {
            Some(name) => self.online_bots().find(|(n, _)| *n == name).map(|(_, b)| b.id),
            None => Some(PlayerId::HOST),
        };
        if let Some(player) = player {
            let dialog = self.dialogs.answered(player, &id);
            let waiting = &mut self.dialogs.answers;
            if waiting.len() >= MAX_ANSWERS {
                let unheard = waiting.iter().position(|a| a.dialog.is_none());
                let Some(at) = unheard.or_else(|| waiting.iter().position(|a| a.player == player)) else { return };
                waiting.remove(at);
            }
            waiting.push_back(Answer { player, dialog, id, payload });
        }
    }

    /// v1.13 Track 4: the custom click actions since the last call, oldest
    /// first.
    pub(super) fn take_dialog_answers(&mut self) -> Vec<Answer> {
        self.dialogs.answers.drain(..).collect()
    }

    /// v1.13 Track 13: `player` is about to be shown this dialog, or to have
    /// theirs closed.
    pub(super) fn note_dialog(&mut self, player: PlayerId, shown: Option<&voxelcraft::commands::dialog::Shown>) {
        let mods = shown.and_then(|s| Some((s.owner.clone()?, &s.dialog)));
        match mods {
            Some((owner, dialog)) => {
                let answers = Answers::of(dialog, &self.dialogs.registry);
                self.dialogs.current.insert(player, Current { owner, answers, answered: false });
            }
            None => _ = self.dialogs.current.remove(&player),
        }
    }

    /// v1.13 Track 13: the mod's dialog each player was shown last. Those of
    /// players who left are forgotten.
    pub(super) fn mod_dialogs(&mut self, players: &[PlayerId]) -> BTreeMap<PlayerId, (Arc<str>, u32)> {
        self.dialogs.current.retain(|id, _| players.contains(id));
        self.dialogs.current.iter().map(|(&id, c)| (id, c.owner.clone())).collect()
    }

    /// v1.13 Track 13: takes a stopped mod's dialogs off the screens, one
    /// that waits for its reply included.
    pub(super) fn close_mod_dialogs(&mut self, owner: &str) {
        let of = self.dialogs.current.iter().filter(|(_, c)| *c.owner.0 == *owner);
        for player in of.map(|(&id, _)| id).collect::<Vec<_>>() {
            self.show_dialog_to(player, None);
        }
    }

    /// v1.13 Track 4: shows `player` a dialog, or closes theirs, as
    /// `/dialog` does: on the host's screen, in a controller player's own
    /// view or on a guest's screen, in any level.
    pub(super) fn show_dialog_to(&mut self, player: PlayerId, shown: Option<voxelcraft::commands::dialog::Shown>) {
        self.command_outputs.push(voxelcraft::commands::Output::Dialog(player, shown));
        self.apply_command_outputs();
    }

    /// What waits for the dialog's screen on top of `seat`'s view, or of
    /// this computer's.
    fn take_incoming_dialog(&mut self, seat: Option<&str>) -> Option<Incoming> {
        match seat {
            Some(name) => self.pads.take_dialog(name),
            None => self.dialogs.incoming.take(),
        }
    }

    /// `DialogScreen.handleDialogClickEvent` and `defaultHandleClickEvent`:
    /// what a button's (or a message's) click event does, then the screen
    /// `after` names. `place` is the dialog's.
    pub(super) fn dialog_click(&mut self, event: Option<ClickEvent>, after: After, place: &Place) -> Step<Game> {
        let Some(event) = event else { return after.step(place) };
        match event {
            ClickEvent::RunCommand(command) => {
                let line = command.strip_prefix('/').unwrap_or(&command).to_string();
                let key = match self.check_dialog_command(place.seat(), &line) {
                    CommandCheck::NoIssues => {
                        self.run_dialog_command(place.seat(), &line);
                        return after.step(place);
                    }
                    CommandCheck::ParseErrors => "multiplayer.confirm_command.parse_errors",
                    CommandCheck::PermissionsRequired => "multiplayer.confirm_command.permissions_required",
                    CommandCheck::SignatureRequired => "multiplayer.confirm_command.signature_required",
                };
                let lines: Vec<String> =
                    dialog::text::tr_with(key, std::slice::from_ref(&line)).split('\n').map(str::to_string).collect();
                let title = dialog::text::tr("multiplayer.confirm_command.title");
                let back = dialog::text::tr("gui.back");
                let from = place.clone();
                // v1.13 Track 4: a controller player has no chat screen to
                // send it from, so once confirmed it runs.
                if key.ends_with("signature_required") && place.seat.is_none() {
                    // `openSignedCommandSendConfirmationWindow`: to the chat
                    // screen when the dialog closes onto play, else copied.
                    if after == After::Close && place.over_game {
                        let yes = dialog::text::tr("multiplayer.confirm_command.suggest_command");
                        return Step::push(
                            Confirm::new(title, lines, yes, move |g: &mut Game| {
                                g.open_console(false);
                                g.console.input = format!("/{line}");
                                Step::Close
                            })
                            .no(back),
                        );
                    }
                    let yes = dialog::text::tr("chat.copy");
                    return Step::push(
                        Confirm::new(title, lines, yes, move |_: &mut Game| {
                            gui::SystemClipboard.set(&format!("/{line}"));
                            after.step(&from)
                        })
                        .no(back),
                    );
                }
                let yes = dialog::text::tr("multiplayer.confirm_command.run_command");
                Step::push(
                    Confirm::new(title, lines, yes, move |g: &mut Game| {
                        g.run_dialog_command(from.seat(), &line);
                        after.step(&from)
                    })
                    .no(back),
                )
            }
            // A new dialog in this one's place, whatever the after action.
            ClickEvent::ShowDialog(r) => match self.dialogs.registry.resolve(&r) {
                Some(d) => Step::replace(DialogScreen::new(d, place.clone())),
                None => {
                    log::warn!("Failed to show dialog {r:?}");
                    after.step(place)
                }
            },
            ClickEvent::Custom { id, payload } => {
                self.send_custom_action(place.seat(), id, payload);
                after.step(place)
            }
            // `clickUrlAction` (v1.10 Track 2): with Web Links off nothing
            // happens and the dialog stays; with Prompt on Links off the
            // page opens and the dialog stays; else the link screen asks,
            // then goes to the after-action's screen.
            ClickEvent::OpenUrl(url) => {
                use super::chat_click::{LinkAction, link_action};
                match link_action(self.settings.chat_links, self.settings.chat_links_prompt) {
                    LinkAction::Ignore => Step::Stay,
                    LinkAction::Open => {
                        crate::update::install::open_url(&url);
                        Step::Stay
                    }
                    LinkAction::Confirm => {
                        let place = place.clone();
                        Step::push(LinkConfirm::new(url, move || after.step(&place)))
                    }
                }
            }
            // `insertText` into the screen the dialog goes to, which takes none.
            ClickEvent::SuggestCommand(_) => after.step(place),
            ClickEvent::CopyToClipboard(text) => {
                gui::SystemClipboard.set(&text);
                after.step(place)
            }
            ClickEvent::ChangePage(_) => {
                log::error!("Don't know how to handle {event:?}");
                after.step(place)
            }
        }
    }
}

// ---------------------------------------------------------------------------
// The dialog screen
// ---------------------------------------------------------------------------

/// `HeaderAndFooterLayout`'s 33-pixel header and footer, and the 30 the
/// contents keep below the header when they can.
const HEADER: f32 = 33.0;
const FOOTER: f32 = 33.0;
const CONTENT_MARGIN_TOP: f32 = 30.0;
/// The body's `LinearLayout` spacing and a list's grid spacing.
const BODY_SPACING: f32 = 10.0;
const GRID_SPACING: f32 = 2.0;
/// `FocusableTextWidget.DEFAULT_PADDING`.
const TEXT_PADDING: f32 = 4.0;
/// `Checkbox.getBoxSize` and its gap to the label.
const BOX: f32 = 17.0;
/// The warning button's size (`WARNING_BUTTON_SIZE`).
const WARNING: f32 = 20.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum DId {
    /// The custom screen warning button by the title.
    Warning,
    /// A body element (a message or an item).
    Body(usize),
    /// An input's control.
    Input(usize),
    /// A list's button.
    Action(usize),
    /// A footer button: notice's one, confirmation's two, a list's exit.
    Footer(usize),
    /// The warning screen's two buttons.
    WarnLeave,
    WarnBack,
}

/// One input control's state.
enum State {
    Text(TextField),
    Lines(MultiLine),
    Check(bool),
    Choice(usize),
    /// The slider's position, 0..1.
    Slider(f32),
}

pub(super) struct DialogScreen {
    dialog: Arc<Dialog>,
    controls: Vec<State>,
    place: Place,
    /// The warning screen is up (`WarningScreen`), with its return screen
    /// this dialog, or the screen under it once the dialog was cleared.
    warning: bool,
    cleared: bool,
    /// The focused control, for the multi-line box's keys.
    focused: Option<DId>,
}

/// One element of the body, placed before scrolling.
struct Elem {
    id: Option<DId>,
    rect: Rect,
    what: What,
}

enum What {
    /// A message (its index is the element's `DId::Body`).
    Message,
    Item(usize),
    /// A text input's label over its box.
    Label(Json),
    Input(usize),
    Action(usize),
}

struct Arranged {
    title_x: f32,
    warning: Rect,
    list: Rect,
    /// The footer's top: how far down the list may reach.
    footer_top: f32,
    body: Vec<Elem>,
    footer: Vec<(usize, Rect)>,
}

fn controls_of(d: &Dialog) -> Vec<State> {
    d.common
        .inputs
        .iter()
        .map(|input| match &input.control {
            Control::Text { initial, max_length, multiline: None, .. } => {
                State::Text(TextField::with_text(initial, *max_length as usize))
            }
            Control::Text { initial, max_length, multiline: Some((max_lines, _)), width, .. } => {
                State::Lines(MultiLine::new(initial, *max_length as usize, *max_lines, *width as f32))
            }
            Control::Boolean { initial, .. } => State::Check(*initial),
            Control::SingleOption { options, .. } => State::Choice(options.iter().position(|o| o.initial).unwrap_or(0)),
            Control::NumberRange { range, .. } => State::Slider(range.initial_slider()),
        })
        .collect()
}

/// The buttons of a list dialog's body, and its footer's.
fn list_buttons(d: &Dialog, registry: &Registry) -> (Vec<Button>, Option<Button>) {
    match &d.kind {
        Kind::MultiAction { actions, exit_action, .. } => (actions.clone(), exit_action.clone()),
        // This game has no server links (`ServerLinks.EMPTY`).
        Kind::ServerLinks { exit_action, .. } => (Vec::new(), exit_action.clone()),
        Kind::DialogList { dialogs, exit_action, button_width, .. } => {
            let buttons = registry
                .set(dialogs)
                .into_iter()
                .map(|sub| Button {
                    label: sub.external_title().clone(),
                    tooltip: None,
                    width: *button_width,
                    action: Some(Action::Static(ClickEvent::ShowDialog(dialog::DialogRef::Inline(Box::new(
                        (*sub).clone(),
                    ))))),
                })
                .collect();
            (buttons, exit_action.clone())
        }
        Kind::Notice { .. } | Kind::Confirmation { .. } => (Vec::new(), None),
    }
}

fn columns(d: &Dialog) -> usize {
    match &d.kind {
        Kind::MultiAction { columns, .. } | Kind::ServerLinks { columns, .. } | Kind::DialogList { columns, .. } => {
            (*columns).max(1) as usize
        }
        _ => 1,
    }
}

/// The footer's buttons: `SimpleDialog.mainActions`, or a list's exit.
fn footer_buttons(d: &Dialog, exit: Option<Button>) -> Vec<Button> {
    match &d.kind {
        Kind::Notice { action } => vec![action.clone()],
        Kind::Confirmation { yes, no } => vec![yes.clone(), no.clone()],
        _ => exit.into_iter().collect(),
    }
}

/// `NumberRangeInput.computeLabel`.
fn number_label(label: &Json, format: &str, value: f32) -> String {
    dialog::text::tr_with(format, &[styled::text(label), dialog::number_text(value)])
}

impl DialogScreen {
    pub fn new(dialog: Arc<Dialog>, place: impl Into<Place>) -> Self {
        let place = place.into();
        Self { controls: controls_of(&dialog), dialog, place, warning: false, cleared: false, focused: None }
    }

    /// The inputs' values by key (`DialogControlSet.valueGetters`).
    fn values(&self) -> Vec<(String, Value)> {
        self.dialog
            .common
            .inputs
            .iter()
            .zip(&self.controls)
            .map(|(input, state)| {
                let v = match (&input.control, state) {
                    (_, State::Text(f)) => Value::Text(f.text().to_string()),
                    (_, State::Lines(m)) => Value::Text(m.text.clone()),
                    (Control::Boolean { on_true, on_false, .. }, State::Check(on)) => {
                        Value::Boolean { on: *on, text: if *on { on_true.clone() } else { on_false.clone() } }
                    }
                    (Control::SingleOption { options, .. }, State::Choice(i)) => {
                        Value::Choice(options.get(*i).map_or_else(String::new, |o| o.id.clone()))
                    }
                    (Control::NumberRange { range, .. }, State::Slider(t)) => Value::Number(range.scaled(*t)),
                    _ => Value::Text(String::new()),
                };
                (input.key.clone(), v)
            })
            .collect()
    }

    /// `runAction`: the action's click event, then `after`.
    fn run(&mut self, game: &mut Game, action: Option<&Action>, after: After) -> Step<Game> {
        let event = action.and_then(|a| a.click_event(&self.values()));
        game.dialog_click(event, after, &self.place)
    }

    fn arrange(&self, registry: &Registry, (sw, sh): Size) -> Arranged {
        let d = &self.dialog;
        // The header: the title and the warning button, 10 apart, centred.
        let tw = styled::width(&d.common.title).floor();
        let total = tw + 10.0 + WARNING;
        let title_x = ((sw - total) / 2.0).floor();
        let header_y = ((HEADER - WARNING) / 2.0).floor();
        let mut warning = [title_x + tw + 10.0, header_y, WARNING, WARNING];
        // `makeSureWarningButtonIsInBounds`.
        if warning[0] < 0.0 || warning[1] < 0.0 || warning[0] > sw - WARNING || warning[1] > sh - WARNING {
            warning[0] = (sw - 40.0).max(0.0);
            warning[1] = 5.0_f32.min(sh);
        }
        // The body, top down from 0.
        let mut body = Vec::new();
        let mut y = 0.0;
        let centre = |w: f32| ((sw - w) / 2.0).floor();
        // The items first, so they are placed before `y` moves on.
        let add = |body: &mut Vec<Elem>, items: Vec<Elem>, h: f32, y: &mut f32| {
            body.extend(items);
            *y += h + BODY_SPACING;
        };
        for (i, b) in d.common.body.iter().enumerate() {
            match b {
                Body::Message(m) => {
                    let w = m.width as f32;
                    let h = styled::lines(&m.contents, w - 2.0 * TEXT_PADDING).len() as f32 * 9.0 + 2.0 * TEXT_PADDING;
                    let elem = Elem { id: Some(DId::Body(i)), rect: [centre(w), y, w, h], what: What::Message };
                    add(&mut body, vec![elem], h, &mut y);
                }
                Body::Item { width, height, description, .. } => {
                    let (iw, ih) = (*width as f32, *height as f32);
                    let (w, h) = match description {
                        Some(m) => {
                            let dw = m.width as f32;
                            let dh = styled::lines(&m.contents, dw - 2.0 * TEXT_PADDING).len() as f32 * 9.0
                                + 2.0 * TEXT_PADDING;
                            (iw + 2.0 + dw, ih.max(dh))
                        }
                        None => (iw, ih),
                    };
                    let elem = Elem { id: Some(DId::Body(i)), rect: [centre(w), y, w, h], what: What::Item(i) };
                    add(&mut body, vec![elem], h, &mut y);
                }
            }
        }
        for (i, input) in d.common.inputs.iter().enumerate() {
            let id = Some(DId::Input(i));
            match &input.control {
                Control::Text { width, label, label_visible, multiline, .. } => {
                    let w = *width as f32;
                    let bh = match multiline {
                        None => BUTTON_H,
                        Some((max_lines, height)) => match height {
                            Some(h) => *h as f32,
                            None => max_lines.unwrap_or(4).saturating_mul(9).saturating_add(8).min(512) as f32,
                        },
                    };
                    if *label_visible {
                        let lw = styled::width(label);
                        let x = centre(w.max(lw));
                        let elems = vec![
                            Elem { id: None, rect: [x, y, lw, 9.0], what: What::Label(label.clone()) },
                            Elem { id, rect: [x, y + 13.0, w, bh], what: What::Input(i) },
                        ];
                        add(&mut body, elems, 13.0 + bh, &mut y);
                    } else {
                        add(
                            &mut body,
                            vec![Elem { id, rect: [centre(w), y, w, bh], what: What::Input(i) }],
                            bh,
                            &mut y,
                        );
                    }
                }
                Control::Boolean { label, .. } => {
                    let w = BOX + 4.0 + styled::width(label);
                    add(&mut body, vec![Elem { id, rect: [centre(w), y, w, BOX], what: What::Input(i) }], BOX, &mut y);
                }
                Control::SingleOption { width, .. } | Control::NumberRange { width, .. } => {
                    let w = *width as f32;
                    add(
                        &mut body,
                        vec![Elem { id, rect: [centre(w), y, w, BUTTON_H], what: What::Input(i) }],
                        BUTTON_H,
                        &mut y,
                    );
                }
            }
        }
        // A list's buttons: full rows in a grid of columns as wide as
        // their widest, the rest in a centred row (`packControlsIntoColumns`).
        let (buttons, exit) = list_buttons(d, registry);
        if !buttons.is_empty() {
            // No more columns than buttons: a dialog may ask for any number.
            let n = columns(d).min(buttons.len());
            let full = buttons.len() / n * n;
            let col_w: Vec<f32> =
                (0..n).map(|c| (c..full).step_by(n).map(|i| buttons[i].width as f32).fold(0.0, f32::max)).collect();
            let grid_w = if full > 0 { col_w.iter().sum::<f32>() + (n - 1) as f32 * GRID_SPACING } else { 0.0 };
            let last_w: f32 = buttons[full..].iter().map(|b| b.width as f32).sum::<f32>()
                + buttons[full..].len().saturating_sub(1) as f32 * GRID_SPACING;
            let width = grid_w.max(last_w);
            let left = centre(width);
            let rows = full / n + usize::from(full < buttons.len());
            let mut elems = Vec::new();
            for (i, b) in buttons.iter().enumerate() {
                let bw = b.width as f32;
                let (row, x) = if i < full {
                    let c = i % n;
                    let cell = left + col_w[..c].iter().sum::<f32>() + c as f32 * GRID_SPACING;
                    (i / n, cell + ((col_w[c] - bw) / 2.0).floor())
                } else {
                    let before: f32 = buttons[full..i].iter().map(|b| b.width as f32 + GRID_SPACING).sum();
                    (full / n, left + ((width - last_w) / 2.0).floor() + before)
                };
                let ry = y + row as f32 * (BUTTON_H + GRID_SPACING);
                elems.push(Elem { id: Some(DId::Action(i)), rect: [x, ry, bw, BUTTON_H], what: What::Action(i) });
            }
            let h = rows as f32 * BUTTON_H + rows.saturating_sub(1) as f32 * GRID_SPACING;
            add(&mut body, elems, h, &mut y);
        }
        let content_h = (y - BODY_SPACING).max(0.0);
        // The footer: the simple dialogs' buttons 8 apart, or a list's exit
        // (a list without one has a 5-pixel footer).
        let footer_list = footer_buttons(d, exit);
        let footer_h = if footer_list.is_empty() && !matches!(d.kind, Kind::Notice { .. } | Kind::Confirmation { .. }) {
            5.0
        } else {
            FOOTER
        };
        let row_w: f32 =
            footer_list.iter().map(|b| b.width as f32).sum::<f32>() + footer_list.len().saturating_sub(1) as f32 * 8.0;
        let fy = sh - footer_h + ((footer_h - BUTTON_H) / 2.0).floor();
        let mut fx = centre(row_w);
        let footer = footer_list
            .iter()
            .enumerate()
            .map(|(i, b)| {
                let r = [fx, fy, b.width as f32, BUTTON_H];
                fx += b.width as f32 + 8.0;
                (i, r)
            })
            .collect();
        // The contents below the header, as low as the footer lets them
        // be (`HeaderAndFooterLayout.arrangeElements`), scrolling when
        // they don't fit (`ScrollableLayout`).
        let room = (sh - HEADER - footer_h).max(0.0);
        let shown = content_h.min(room);
        let top = (HEADER + CONTENT_MARGIN_TOP).min(sh - footer_h - shown).floor();
        for e in &mut body {
            e.rect[1] += top;
        }
        Arranged { title_x, warning, list: [0.0, top, sw, shown], footer_top: sh - footer_h, body, footer }
    }

    fn label_of(&self, i: usize) -> String {
        let input = &self.dialog.common.inputs[i];
        match (&input.control, &self.controls[i]) {
            (Control::SingleOption { options, label, label_visible, .. }, State::Choice(c)) => {
                let value = options.get(*c).map_or_else(String::new, |o| match &o.display {
                    Some(d) => styled::text(d),
                    None => o.id.clone(),
                });
                if *label_visible {
                    dialog::text::tr_with("options.generic_value", &[styled::text(label), value])
                } else {
                    value
                }
            }
            (Control::NumberRange { label, label_format, range, .. }, State::Slider(t)) => {
                number_label(label, label_format, range.scaled(*t))
            }
            _ => String::new(),
        }
    }

    /// The warning screen (`ConfirmScreen` with `menu.custom_screen_info`).
    fn warning_widgets(&self, game: &Game, (sw, sh): Size) -> Vec<Widget<DId>> {
        let lines = warning_lines(sw);
        let top = warning_top(lines.len(), sh);
        let y = top + 10.0 + 8.0 + lines.len() as f32 * 10.0 + 12.0;
        let leave = match self.place.seat {
            // v1.13 Track 4: as their pause menu's.
            Some(_) => super::pad_menu::LEAVE.to_string(),
            None if game.lan.client.is_some() => dialog::text::tr("menu.disconnect"),
            None => dialog::text::tr("menu.returnToMenu"),
        };
        let x = (sw / 2.0).floor();
        vec![
            Widget::button(DId::WarnLeave, [x - 150.0 - 4.0, y, 150.0, BUTTON_H], leave),
            Widget::button(DId::WarnBack, [x + 4.0, y, 150.0, BUTTON_H], dialog::text::tr("gui.back")),
        ]
    }

    /// The registry or warning brought by `showDialog` or `clearDialog`.
    fn take_incoming(&mut self, game: &mut Game) -> Step<Game> {
        match game.take_incoming_dialog(self.place.seat()) {
            // `WarningScreen.updateReturnScreen`: the warning stays, over
            // the new dialog.
            Some(Incoming::Show(d)) if self.warning => {
                *self = Self { warning: true, ..Self::new(d, self.place.clone()) };
                Step::Stay
            }
            Some(Incoming::Show(d)) => Step::replace(Self::new(d, self.place.clone())),
            Some(Incoming::Clear) if self.warning => {
                self.cleared = true;
                Step::Stay
            }
            Some(Incoming::Clear) => Step::Pop,
            None => Step::Stay,
        }
    }
}

/// The click event a body's text carries. A component names its action
/// without a namespace (`run_command`); a dialog action's type has one.
/// This is the keyboard's (`FocusableTextWidget.keyPressed`: the first
/// style with a click event); the mouse's is [`span_click`].
fn body_click(contents: &Json) -> Option<ClickEvent> {
    let o = dialog::text::first_click(contents)?;
    parse_body_click(o)
}

fn parse_body_click(o: &serde_json::Map<String, Json>) -> Option<ClickEvent> {
    let ty = dialog::identifier(o.get("action").and_then(Json::as_str)?).ok()?;
    dialog::parse_click(o, &ty, 0).ok()
}

/// v1.10 Track 6 (DEF-03): the click event of the span under the mouse
/// at `at` in a message drawn centred in `width` from its top left
/// (`AbstractStringWidget.onClick` with `ActiveTextCollector`'s
/// `ClickableStyleFinder`); none where no span with one is under it.
fn span_click(contents: &Json, width: f32, at: (f32, f32)) -> Option<ClickEvent> {
    let (x, y) = at;
    if y < 0.0 {
        return None;
    }
    let lines = styled::lines(contents, width);
    let row = (y / 9.0).floor() as usize;
    let line = lines.get(row)?;
    let left = ((width - Ui::styled_width(line)) / 2.0).floor();
    let style = voxelcraft::text::style_at_point(line, x - left, y - row as f32 * 9.0, |s| s.click.is_some())?;
    let Json::Object(o) = style.click.as_ref()?.to_json() else { return None };
    parse_body_click(&o)
}

fn warning_lines(sw: f32) -> Vec<String> {
    dialog::text::tr("menu.custom_screen_info.contents")
        .split('\n')
        .flat_map(|l| gui::wrap(l, (sw - 50.0).min(300.0)))
        .collect()
}

fn warning_top(lines: usize, sh: f32) -> f32 {
    let total = 10.0 + 8.0 + lines as f32 * 10.0 + 12.0 + BUTTON_H;
    ((sh - total) / 2.0).floor().max(4.0)
}

impl Screen<Game> for DialogScreen {
    type Id = DId;

    fn title(&self, _: &Game) -> String {
        // Drawn by `draw`, beside the warning button.
        String::new()
    }

    fn widgets(&self, game: &Game, size: Size) -> Vec<Widget<DId>> {
        if self.warning {
            return self.warning_widgets(game, size);
        }
        let a = self.arrange(&game.dialogs.registry, size);
        let mut out = Vec::new();
        for e in &a.body {
            let Some(id) = e.id else { continue };
            let w = match &e.what {
                What::Message => Widget::custom(id, e.rect),
                What::Item(i) => {
                    let mut w = Widget::custom(id, e.rect);
                    if let Body::Item { item, show_tooltip: true, description: None, .. } = &self.dialog.common.body[*i]
                    {
                        // v1.14 Track 6: the item's whole tooltip.
                        let hidden = voxelcraft::inventory::extra::hides_tooltip(item);
                        let lines = game.tooltip_lines(item, false, &game.session, Vec::new());
                        let lines: Vec<String> = lines.iter().map(voxelcraft::text::styled_line).collect();
                        w = w.tooltip(if hidden { String::new() } else { lines.join("\n") });
                    }
                    w
                }
                What::Input(i) => match (&self.dialog.common.inputs[*i].control, &self.controls[*i]) {
                    (_, State::Text(_)) => Widget::field(id, e.rect),
                    (_, State::Lines(_) | State::Check(_)) => Widget::custom(id, e.rect),
                    (_, State::Choice(_)) => Widget::button(id, e.rect, self.label_of(*i)),
                    (Control::NumberRange { width, .. }, State::Slider(t)) => {
                        Widget::slider(id, e.rect, self.label_of(*i), *t, width.saturating_sub(8).max(1))
                    }
                    _ => Widget::custom(id, e.rect),
                },
                What::Action(i) => {
                    let (buttons, _) = list_buttons(&self.dialog, &game.dialogs.registry);
                    let b = &buttons[*i];
                    let w = Widget::button(id, e.rect, styled::text(&b.label));
                    match &b.tooltip {
                        Some(t) => w.tooltip(styled::text(t)),
                        None => w,
                    }
                }
                What::Label(_) => continue,
            };
            out.push(w.scrolling());
        }
        let (_, exit) = list_buttons(&self.dialog, &game.dialogs.registry);
        let footer = footer_buttons(&self.dialog, exit);
        for (i, rect) in a.footer {
            let b = &footer[i];
            let w = Widget::button(DId::Footer(i), rect, styled::text(&b.label));
            out.push(match &b.tooltip {
                Some(t) => w.tooltip(styled::text(t)),
                None => w,
            });
        }
        // `setTabOrderGroup(-10)`: last in Tab order here, as the toolkit
        // orders by the list.
        out.push(Widget::custom(DId::Warning, a.warning).tooltip(dialog::text::tr("menu.custom_screen_info.tooltip")));
        out
    }

    /// v1.10 Track 6: a message's mouse click runs the clicked span's
    /// event (`PlainMessageHandler`'s `setComponentClickHandler`), and a
    /// click on no such span does nothing.
    fn click_point(&mut self, game: &mut Game, id: DId, at: (f32, f32)) -> Step<Game> {
        let DId::Body(i) = id else { return self.click(game, id) };
        let (x, y) = at;
        let event = match &self.dialog.common.body[i] {
            Body::Message(m) => {
                let w = m.width as f32;
                span_click(&m.contents, w - 2.0 * TEXT_PADDING, (x - TEXT_PADDING, y - TEXT_PADDING))
            }
            Body::Item { width, height, description: Some(m), .. } => {
                // Laid out as `draw_custom` draws it.
                let (iw, ih, dw) = (*width as f32, *height as f32, m.width as f32);
                let lines = styled::lines(&m.contents, dw - 2.0 * TEXT_PADDING).len() as f32;
                let dh = lines * 9.0 + 2.0 * TEXT_PADDING;
                let dy = ((ih.max(dh) - dh) / 2.0).floor();
                let local = (x - iw - 2.0 - TEXT_PADDING, y - dy - TEXT_PADDING);
                span_click(&m.contents, dw - 2.0 * TEXT_PADDING, local)
            }
            Body::Item { .. } => None,
        };
        match event {
            Some(e) => game.dialog_click(Some(e), After::of(self.dialog.common.after_action), &self.place),
            None => Step::Stay,
        }
    }

    fn activate(&mut self, game: &mut Game, id: DId) -> Step<Game> {
        let after = After::of(self.dialog.common.after_action);
        match id {
            DId::Warning => {
                self.warning = true;
                Step::Stay
            }
            DId::WarnLeave => Step::Out(MenuAction::Quit),
            DId::WarnBack if self.cleared => Step::Pop,
            DId::WarnBack => {
                self.warning = false;
                Step::Stay
            }
            DId::Body(i) => {
                // A message's click event (`runActionOnParent`).
                let contents = match &self.dialog.common.body[i] {
                    Body::Message(m) => Some(&m.contents),
                    Body::Item { description: Some(m), .. } => Some(&m.contents),
                    Body::Item { .. } => None,
                };
                match contents.and_then(body_click) {
                    Some(e) => game.dialog_click(Some(e), after, &self.place),
                    None => Step::Stay,
                }
            }
            DId::Input(i) => {
                match (&self.dialog.common.inputs[i].control, &mut self.controls[i]) {
                    // v1.13 Track 4: a controller player's keyboard.
                    (_, State::Text(_) | State::Lines(_)) => {
                        if let Some(name) = self.place.seat() {
                            game.open_pad_keys(name);
                        }
                    }
                    (_, State::Check(on)) => *on = !*on,
                    (Control::SingleOption { options, .. }, State::Choice(c)) => *c = (*c + 1) % options.len().max(1),
                    _ => {}
                }
                Step::Stay
            }
            DId::Action(i) => {
                let (buttons, _) = list_buttons(&self.dialog, &game.dialogs.registry);
                let action = buttons.get(i).and_then(|b| b.action.clone());
                self.run(game, action.as_ref(), after)
            }
            DId::Footer(i) => {
                let (_, exit) = list_buttons(&self.dialog, &game.dialogs.registry);
                let action = footer_buttons(&self.dialog, exit).get(i).and_then(|b| b.action.clone());
                self.run(game, action.as_ref(), after)
            }
        }
    }

    fn focus(&mut self, _: &mut Game, id: DId) {
        self.focused = Some(id);
    }

    fn slide(&mut self, _: &mut Game, id: DId, t: f32) {
        if let DId::Input(i) = id
            && let Some(State::Slider(v)) = self.controls.get_mut(i)
        {
            *v = t.clamp(0.0, 1.0);
        }
    }

    fn field(&mut self, id: DId) -> Option<&mut TextField> {
        match (id, self.warning) {
            (DId::Input(i), false) => match self.controls.get_mut(i) {
                Some(State::Text(f)) => Some(f),
                _ => None,
            },
            _ => None,
        }
    }

    fn field_ref(&self, id: DId) -> Option<&TextField> {
        match (id, self.warning) {
            (DId::Input(i), false) => match self.controls.get(i) {
                Some(State::Text(f)) => Some(f),
                _ => None,
            },
            _ => None,
        }
    }

    fn typed_text(&self, id: DId) -> Option<&str> {
        match id {
            DId::Input(i) if !self.warning => match self.controls.get(i)? {
                State::Lines(m) => Some(&m.text),
                _ => self.field_ref(id).map(TextField::text),
            },
            _ => None,
        }
    }

    /// Escape: `shouldCloseOnEsc`, then `onClose`: the cancel action, and
    /// back to the screen under the dialog.
    fn back(&mut self, game: &mut Game) -> Step<Game> {
        if self.warning {
            return self.activate(game, DId::WarnBack);
        }
        if !self.dialog.common.can_close_with_escape {
            return Step::Stay;
        }
        let action = self.dialog.cancel_action().cloned();
        self.run(game, action.as_ref(), After::Close)
    }

    fn typed(&mut self, _: &mut Game, key: &Key) -> bool {
        if self.warning {
            return false;
        }
        let Some(DId::Input(i)) = self.focused else { return false };
        match self.controls.get_mut(i) {
            Some(State::Lines(m)) if !matches!(key.code, KeyCode::Escape | KeyCode::Tab) => {
                m.key(key);
                true
            }
            _ => false,
        }
    }

    fn tick(&mut self, game: &mut Game) -> Step<Game> {
        self.take_incoming(game)
    }

    fn list(&self, game: &Game, size: Size) -> Option<Rect> {
        // The toolkit scrolls to `GAP` below the last widget; contents
        // that fit get that room, so they don't scroll.
        (!self.warning).then(|| {
            let a = self.arrange(&game.dialogs.registry, size);
            let [x, top, w, h] = a.list;
            [x, top, w, (h + gui::GAP).min(a.footer_top - top).max(h)]
        })
    }

    fn list_edges(&self) -> bool {
        false
    }

    fn pauses(&self) -> bool {
        self.dialog.common.pause
    }

    fn is_dialog(&self) -> bool {
        true
    }

    fn draw(&self, game: &Game, ui: &mut Ui, size: Size, scroll: f32) {
        if self.warning {
            let lines = warning_lines(size.0);
            let top = warning_top(lines.len(), size.1);
            let title = dialog::text::tr("menu.custom_screen_info.title");
            ui.text(((size.0 - Ui::text_width(&title)) / 2.0).floor(), top, &title, WHITE);
            for (i, line) in lines.iter().enumerate() {
                let y = top + 18.0 + i as f32 * 10.0;
                ui.text(((size.0 - Ui::text_width(line)) / 2.0).floor(), y, line, gui::GREY);
            }
            return;
        }
        let a = self.arrange(&game.dialogs.registry, size);
        let ty = ((HEADER - 9.0) / 2.0).floor() + 1.0;
        styled::draw(ui, a.title_x, ty, &self.dialog.common.title, WHITE);
        let [_, top, _, h] = a.list;
        for e in &a.body {
            if let What::Label(label) = &e.what {
                let y = e.rect[1] - scroll;
                if y >= top - 0.5 && y + e.rect[3] <= top + h + 0.5 {
                    styled::draw(ui, e.rect[0], y, label, WHITE);
                }
            }
        }
    }

    fn draw_custom(&self, game: &Game, ui: &mut Ui, id: DId, rect: Rect, look: Look) {
        let [x, y, w, h] = rect;
        match id {
            DId::Warning => draw_warning_button(ui, rect, look),
            DId::Body(i) => match &self.dialog.common.body[i] {
                Body::Message(m) => {
                    styled::draw_block(
                        ui,
                        x + TEXT_PADDING,
                        y + TEXT_PADDING,
                        w - 2.0 * TEXT_PADDING,
                        &m.contents,
                        true,
                        WHITE,
                    );
                    if look.focused {
                        style::outline(ui, rect, WHITE);
                    }
                }
                Body::Item { item, description, show_decorations, width, height, .. } => {
                    let (iw, ih) = (*width as f32, *height as f32);
                    let iy = y + ((h - ih) / 2.0).floor();
                    let (ix, iy) = (x + ((iw - 16.0) / 2.0).floor(), iy + ((ih - 16.0) / 2.0).floor());
                    let seated = self.place.seat().and_then(|name| game.agents.players.get(name));
                    let dial = game.dial_of(seated.map_or(&game.session.player, |b| &b.agent.session.player));
                    if *show_decorations {
                        super::hud::draw_stack(ui, ix, iy, *item, true, dial);
                    } else {
                        super::hud::draw_model(ui, ix, iy, *item, dial);
                    }
                    if let Some(m) = description {
                        let dw = m.width as f32;
                        let lines = styled::lines(&m.contents, dw - 2.0 * TEXT_PADDING).len() as f32;
                        let dh = lines * 9.0 + 2.0 * TEXT_PADDING;
                        let dy = y + ((h - dh) / 2.0).floor();
                        styled::draw_block(
                            ui,
                            x + iw + 2.0 + TEXT_PADDING,
                            dy + TEXT_PADDING,
                            dw - 2.0 * TEXT_PADDING,
                            &m.contents,
                            true,
                            WHITE,
                        );
                    }
                }
            },
            DId::Input(i) => match (&self.dialog.common.inputs[i].control, &self.controls[i]) {
                (Control::Boolean { label, .. }, State::Check(on)) => {
                    let by = y + ((h - BOX) / 2.0).floor();
                    style::outline(ui, [x, by, BOX, BOX], if look.hot() { WHITE } else { style::srgb(0xA0A0A0) });
                    ui.rect(x + 1.0, by + 1.0, BOX - 2.0, BOX - 2.0, style::srgb(0x000000));
                    if *on {
                        let tick = voxelcraft::waypoints::art::TICK;
                        ui.icon(x, by, 16.0, tick, WHITE);
                    }
                    styled::draw(ui, x + BOX + 4.0, y + ((h - 8.0) / 2.0).floor(), label, style::srgb(0xE0E0E0));
                }
                (_, State::Lines(m)) => m.draw(ui, rect, look.focused),
                _ => {}
            },
            _ => {}
        }
    }
}

/// The warning button: a 20-pixel button with the warning sign.
fn draw_warning_button(ui: &mut Ui, rect: Rect, look: Look) {
    style::menu_button(ui, rect, look.state(), false);
    ui.icon(rect[0] + 2.0, rect[1] + 2.0, 16.0, voxelcraft::waypoints::art::WARNING, WHITE);
}

// ---------------------------------------------------------------------------
// The waiting screen and the link prompt
// ---------------------------------------------------------------------------

/// `WaitingForResponseScreen`: a Back button that shows after a second
/// and works after five, counting down.
pub(super) struct Waiting {
    opened: Instant,
    place: Place,
}

impl Waiting {
    pub fn new(place: impl Into<Place>) -> Self {
        Self { opened: Instant::now(), place: place.into() }
    }

    fn seconds(&self) -> u64 {
        self.opened.elapsed().as_secs().min(5)
    }

    /// What `showDialog` or `clearDialog` does to it.
    fn answer(&self, incoming: Option<Incoming>) -> Step<Game> {
        match incoming {
            Some(Incoming::Show(d)) => Step::replace(DialogScreen::new(d, self.place.clone())),
            Some(Incoming::Clear) => Step::Pop,
            None => Step::Stay,
        }
    }
}

impl Screen<Game> for Waiting {
    type Id = ();

    fn title(&self, _: &Game) -> String {
        dialog::text::tr("gui.waitingForResponse.title")
    }

    fn widgets(&self, _: &Game, (sw, sh): Size) -> Vec<Widget<()>> {
        let s = self.seconds();
        if s < 1 {
            return Vec::new();
        }
        let label = if s >= 5 {
            dialog::text::tr("gui.back")
        } else {
            dialog::text::tr_with("gui.waitingForResponse.button.inactive", &[(5 - s).to_string()])
        };
        // The title over the button, centred together.
        let y = ((sh - (HEADER + BUTTON_H)) / 2.0).floor() + HEADER;
        vec![Widget::button((), [((sw - 200.0) / 2.0).floor(), y, 200.0, BUTTON_H], label).enabled(s >= 5)]
    }

    fn activate(&mut self, _: &mut Game, _: ()) -> Step<Game> {
        if self.seconds() >= 5 { Step::Pop } else { Step::Stay }
    }

    fn back(&mut self, _: &mut Game) -> Step<Game> {
        if self.seconds() >= 5 { Step::Pop } else { Step::Stay }
    }

    /// The answer it waits for: the next dialog in its place, or
    /// `clearDialog` back to the screen under it.
    fn tick(&mut self, game: &mut Game) -> Step<Game> {
        self.answer(game.take_incoming_dialog(self.place.seat()))
    }

    fn title_y(&self, (_, sh): Size, _: f32) -> f32 {
        ((sh - (HEADER + BUTTON_H)) / 2.0).floor() + ((HEADER - 9.0) / 2.0).floor()
    }

    fn pauses(&self) -> bool {
        false
    }

    fn is_dialog(&self) -> bool {
        true
    }
}

/// `ConfirmLinkScreen(..., uri, false)`, as `clickUrlAction` opens it:
/// open the address (Yes), copy it, or not (No). v1.13 Track 9: over any
/// host, for a mod's homepage on the title screen too.
pub(super) struct LinkConfirm<H: OptionsHost> {
    url: String,
    /// What comes once it is answered.
    then: Option<Box<dyn FnOnce() -> Step<H>>>,
}

impl<H: OptionsHost> LinkConfirm<H> {
    pub fn new(url: String, then: impl FnOnce() -> Step<H> + 'static) -> Self {
        Self { url, then: Some(Box::new(then)) }
    }

    fn close(&mut self) -> Step<H> {
        Step::Pop.then(self.then.take().map_or(Step::Stay, |then| then()))
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum LinkId {
    Open,
    Copy,
    No,
}

impl<H: OptionsHost> Screen<H> for LinkConfirm<H> {
    type Id = LinkId;

    fn title(&self, _: &H) -> String {
        dialog::text::tr("chat.link.confirm")
    }

    fn widgets(&self, _: &H, (sw, sh): Size) -> Vec<Widget<LinkId>> {
        let y = (sh / 2.0 + 20.0).floor();
        let x = (sw / 2.0).floor();
        vec![
            Widget::button(LinkId::Open, [x - 50.0 - 105.0, y, 100.0, BUTTON_H], dialog::text::tr("gui.yes")),
            Widget::button(LinkId::Copy, [x - 50.0, y, 100.0, BUTTON_H], dialog::text::tr("chat.copy")),
            Widget::button(LinkId::No, [x + 55.0, y, 100.0, BUTTON_H], dialog::text::tr("gui.no")),
        ]
    }

    fn activate(&mut self, host: &mut H, id: LinkId) -> Step<H> {
        match id {
            LinkId::Open => host.open_link(&self.url),
            LinkId::Copy => gui::SystemClipboard.set(&self.url),
            LinkId::No => {}
        }
        self.close()
    }

    fn back(&mut self, _: &mut H) -> Step<H> {
        self.close()
    }

    fn title_y(&self, (_, sh): Size, _: f32) -> f32 {
        (sh / 2.0 - 30.0).floor()
    }

    fn draw(&self, _: &H, ui: &mut Ui, (sw, sh): Size, _: f32) {
        let url = gui::fit(&self.url, sw - 20.0);
        ui.text(((sw - Ui::text_width(&url)) / 2.0).floor(), (sh / 2.0 - 15.0).floor(), &url, WHITE);
        let warn = dialog::text::tr("chat.link.warning");
        ui.text(((sw - Ui::text_width(&warn)) / 2.0).floor(), (sh / 2.0).floor(), &warn, style::srgb(0xFFCCCC));
    }
}

// ---------------------------------------------------------------------------
// The multi-line text box
// ---------------------------------------------------------------------------

/// `MultiLineEditBox`: text with line breaks, wrapped to the box, typed
/// at a caret, up to a length and a number of lines.
pub(super) struct MultiLine {
    pub text: String,
    /// A byte index on a character boundary.
    caret: usize,
    max_chars: usize,
    max_lines: Option<u32>,
    width: f32,
}

impl MultiLine {
    pub fn new(initial: &str, max_chars: usize, max_lines: Option<u32>, width: f32) -> Self {
        let text: String = initial.chars().take(max_chars).collect();
        Self { caret: text.len(), text, max_chars, max_lines, width }
    }

    /// The wrapped lines' byte spans (`Font.split` at the box's inner width).
    fn spans(&self) -> Vec<(usize, usize)> {
        let inner = (self.width - 8.0).max(1.0);
        let mut out = Vec::new();
        let mut start = 0;
        for para in self.text.split('\n') {
            let end_of_para = start + para.len();
            let mut s = start;
            while s < end_of_para {
                let mut e = s;
                let mut last_space = None;
                for (i, c) in self.text[s..end_of_para].char_indices() {
                    let next = s + i + c.len_utf8();
                    if Ui::text_width(&self.text[s..next]) > inner && e > s {
                        break;
                    }
                    if c == ' ' {
                        last_space = Some(next);
                    }
                    e = next;
                }
                if e < end_of_para
                    && let Some(sp) = last_space
                {
                    e = sp;
                }
                out.push((s, e));
                s = e;
            }
            if para.is_empty() {
                out.push((start, start));
            }
            start = end_of_para + 1;
        }
        out
    }

    fn fits(&self, text: &str) -> bool {
        if text.chars().count() > self.max_chars {
            return false;
        }
        let Some(max) = self.max_lines else { return true };
        let probe =
            Self { text: text.to_string(), caret: 0, max_chars: self.max_chars, max_lines: None, width: self.width };
        probe.spans().len() <= max as usize
    }

    fn insert(&mut self, s: &str) {
        for c in s.chars().filter(|&c| c == '\n' || voxelcraft::font::allowed(c)) {
            let mut next = self.text.clone();
            next.insert(self.caret, c);
            if self.fits(&next) {
                self.text = next;
                self.caret += c.len_utf8();
            }
        }
    }

    fn line_of(&self, spans: &[(usize, usize)]) -> usize {
        spans.iter().rposition(|&(s, _)| s <= self.caret).unwrap_or(0)
    }

    pub fn key(&mut self, key: &Key) {
        let prev = |t: &str, at: usize| t[..at].char_indices().next_back().map_or(0, |(i, _)| i);
        let next = |t: &str, at: usize| t[at..].chars().next().map_or(at, |c| at + c.len_utf8());
        match key.code {
            KeyCode::Enter | KeyCode::NumpadEnter => self.insert("\n"),
            KeyCode::Backspace if self.caret > 0 => {
                let p = prev(&self.text, self.caret);
                self.text.replace_range(p..self.caret, "");
                self.caret = p;
            }
            KeyCode::Delete if self.caret < self.text.len() => {
                let n = next(&self.text, self.caret);
                self.text.replace_range(self.caret..n, "");
            }
            KeyCode::ArrowLeft => self.caret = prev(&self.text, self.caret),
            KeyCode::ArrowRight => self.caret = next(&self.text, self.caret),
            KeyCode::Home => {
                let spans = self.spans();
                self.caret = spans.get(self.line_of(&spans)).map_or(0, |s| s.0);
            }
            KeyCode::End => {
                let spans = self.spans();
                self.caret = spans.get(self.line_of(&spans)).map_or(self.text.len(), |s| s.1);
            }
            KeyCode::ArrowUp | KeyCode::ArrowDown => {
                let spans = self.spans();
                let i = self.line_of(&spans);
                let (s, _) = spans[i];
                let x = Ui::text_width(&self.text[s..self.caret]);
                let target = if key.code == KeyCode::ArrowDown { i + 1 } else { i.wrapping_sub(1) };
                self.caret = match spans.get(target) {
                    None if key.code == KeyCode::ArrowDown => self.text.len(),
                    None => 0,
                    Some(&(ts, te)) => {
                        let mut at = ts;
                        while at < te && Ui::text_width(&self.text[ts..next(&self.text, at)]) <= x {
                            at = next(&self.text, at);
                        }
                        at
                    }
                };
            }
            KeyCode::KeyV if key.command => {
                if let Some(t) = gui::SystemClipboard.get() {
                    self.insert(&t);
                }
            }
            _ => {
                if let Some(t) = &key.text {
                    self.insert(t);
                }
            }
        }
    }

    fn draw(&self, ui: &mut Ui, [x, y, w, h]: Rect, focused: bool) {
        style::outline(ui, [x, y, w, h], if focused { WHITE } else { style::srgb(0xA0A0A0) });
        ui.rect(x + 1.0, y + 1.0, w - 2.0, h - 2.0, style::srgb(0x000000));
        let spans = self.spans();
        let visible = ((h - 8.0) / 9.0).floor().max(1.0) as usize;
        let caret_line = self.line_of(&spans);
        let first = (caret_line + 1).saturating_sub(visible);
        for (row, &(s, e)) in spans.iter().enumerate().skip(first).take(visible) {
            let ly = y + 4.0 + (row - first) as f32 * 9.0;
            ui.text(x + 4.0, ly, &self.text[s..e], style::srgb(0xE0E0E0));
            if focused && row == caret_line {
                let millis =
                    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis());
                if (millis / 300).is_multiple_of(2) {
                    let cx = x + 4.0 + Ui::text_width(&self.text[s..self.caret.clamp(s, e)]);
                    ui.rect(cx, ly - 1.0, 1.0, 10.0, style::srgb(0xD0D0D0));
                }
            }
        }
        // `MultiLineEditBox`'s character count when it has a limit.
        let count = format!("{}/{}", self.text.chars().count(), self.max_chars);
        ui.text(x + w - Ui::text_width(&count), y + h + 2.0, &count, style::srgb(0xA0A0A0));
    }
}

#[cfg(test)]
mod tests;
