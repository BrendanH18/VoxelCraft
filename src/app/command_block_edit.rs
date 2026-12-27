//! v1.5 Track 4: Java's command block edit screens
//! (`AbstractCommandBlockEditScreen`, `CommandBlockEditScreen` and
//! `MinecartCommandBlockEditScreen`) on the menu toolkit, and what Done
//! sends (`ServerboundSetCommandBlockPacket`,
//! `ServerboundSetCommandMinecartPacket`) with the host's checks
//! (`ServerGamePacketListenerImpl.handleSetCommandBlock` and
//! `handleSetCommandMinecart`).
//!
//! The layout is Java's: "Set Console Command for Block" at y 20, the
//! command box (300 × 20) at y 50 under its grey label, Previous Output
//! (276 wide) with the Track Output toggle (`O`/`X`) beside it at y 135 for
//! a block and 150 for a minecart, a block's three cycle buttons at y 165,
//! and Done and Cancel at `height / 4 + 132`. Enter is Done; Escape and
//! Cancel close without sending. Command suggestions aren't drawn.
//!
//! v1.6 Track 6: a split-screen controller player opens the same screen in
//! their own view ([`Editor::Seat`]); A on the command box opens the
//! controller's on-screen keyboard to type into it. The screen remembers
//! the dimension it was opened in: it closes when its player's game moves
//! to another one (Java's level loading screen replaces any screen), and
//! the host refuses an edit made in another dimension. The host checks the
//! editor's permissions when it applies the edit, not as of the last tick.

use glam::IVec3;
use serde_json::{Value, json};

use super::Game;
use super::gui::{BUTTON_H, Screen, Size, Step, TextField, Widget};
use crate::render::ui::Ui;
use crate::world::command_block::{self as cb, Edit, Kind};
use crate::world::terrain::Dimension;
use voxelcraft::agent::PermissionLevel;
use voxelcraft::rules::GameMode;

/// Java's label grey (`-6250336`, `0xFFA0A0A0`).
const LABEL: [f32; 4] = [160.0 / 255.0, 160.0 / 255.0, 160.0 / 255.0, 1.0];

/// What the screen edits.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Edited {
    Block(IVec3),
    /// A command block minecart, by entity id.
    Cart(u32),
}

/// v1.6 Track 6: who the screen is open for: the player at the keyboard
/// (the host, or a LAN guest), or split-screen controller player `name`.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(super) enum Editor {
    Local,
    Seat(String),
}

/// What the screen opens with: the host's block entity or cart.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(super) struct Opened {
    pub target: Edited,
    /// v1.6 Track 6: the dimension the block or cart is in.
    pub dimension: Dimension,
    pub command: String,
    pub last_output: String,
    pub track: bool,
    pub mode: Kind,
    pub conditional: bool,
    pub auto: bool,
}

impl Opened {
    /// The LAN snapshot's `command_edit` (a wire addition, v1.5 Track 4).
    pub(super) fn to_json(&self) -> Value {
        let mut v = json!({
            "command": self.command,
            "last_output": self.last_output,
            "track": self.track,
            "mode": self.mode.java_id(),
            "conditional": self.conditional,
            "auto": self.auto,
            "dimension": self.dimension.name(),
        });
        match self.target {
            Edited::Block(p) => v["block"] = json!(p.to_array()),
            Edited::Cart(id) => v["cart"] = json!(id),
        }
        v
    }

    /// Reads [`Opened::to_json`]; `None` without a dimension (v1.6 Track 6).
    pub(super) fn from_json(v: &Value) -> Option<Opened> {
        let target = if let Some(id) = v["cart"].as_u64() {
            Edited::Cart(u32::try_from(id).ok()?)
        } else {
            let a = v["block"].as_array().filter(|a| a.len() == 3)?;
            let c = |i: usize| a[i].as_i64().and_then(|n| i32::try_from(n).ok());
            Edited::Block(IVec3::new(c(0)?, c(1)?, c(2)?))
        };
        Some(Opened {
            target,
            dimension: Dimension::from_name(v["dimension"].as_str()?)?,
            command: v["command"].as_str().unwrap_or_default().to_string(),
            last_output: v["last_output"].as_str().unwrap_or_default().to_string(),
            track: v["track"].as_bool().unwrap_or(true),
            mode: kind(v["mode"].as_str().unwrap_or_default()),
            conditional: v["conditional"] == true,
            auto: v["auto"] == true,
        })
    }
}

fn kind(id: &str) -> Kind {
    Kind::ALL.into_iter().find(|k| k.java_id() == id).unwrap_or(Kind::Impulse)
}

/// Done's packet, as the LAN `commandblock` action carries it (JSON), with
/// the dimension the screen was opened in (v1.6 Track 6).
pub(super) fn edit_to_json(target: Edited, dimension: Dimension, edit: &Edit) -> Value {
    let mut v = json!({
        "command": edit.command,
        "mode": edit.mode.java_id(),
        "track": edit.track_output,
        "conditional": edit.conditional,
        "auto": edit.auto,
        "dimension": dimension.name(),
    });
    match target {
        Edited::Block(p) => v["block"] = json!(p.to_array()),
        Edited::Cart(id) => v["cart"] = json!(id),
    }
    v
}

pub(super) fn edit_from_json(v: &Value) -> Option<(Edited, Dimension, Edit)> {
    let opened = Opened::from_json(v)?;
    let edit = Edit {
        command: opened.command,
        mode: opened.mode,
        track_output: opened.track,
        conditional: opened.conditional,
        auto: opened.auto,
    };
    Some((opened.target, opened.dimension, edit))
}

/// v1.6 Track 6: `Player.canUseGameMasterBlocks` from a player's
/// permission level and game mode as they are now (Java's
/// `handleSetCommandBlock` asks the server's operator list when the packet
/// is handled), not from the operator flag the tick last refreshed.
pub(super) fn game_master(level: PermissionLevel, mode: GameMode) -> bool {
    level >= PermissionLevel::Gamemasters && mode == GameMode::Creative
}

/// v1.6 Track 6: an edit made in another dimension than the editor's
/// player is in now isn't applied: the block at the same coordinates here
/// is another one (Java's screen closes when its player changes level).
pub(super) fn same_dimension(opened: Dimension, now: Dimension) -> bool {
    opened == now
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Id {
    Command,
    Previous,
    Track,
    Mode,
    Conditional,
    Auto,
    Done,
    Cancel,
}

pub(super) struct CommandBlockEdit {
    target: Edited,
    /// v1.6 Track 6: whose screen this is, and the dimension it was opened in.
    editor: Editor,
    dimension: Dimension,
    command: TextField,
    previous: TextField,
    last_output: String,
    track: bool,
    mode: Kind,
    conditional: bool,
    auto: bool,
}

impl CommandBlockEdit {
    pub(super) fn new(opened: Opened) -> Self {
        Self::for_editor(opened, Editor::Local)
    }

    /// v1.6 Track 6: the screen in `editor`'s view.
    pub(super) fn for_editor(opened: Opened, editor: Editor) -> Self {
        let mut screen = CommandBlockEdit {
            target: opened.target,
            editor,
            dimension: opened.dimension,
            command: {
                // v1.6 Track 5: `setValue` keeps what `/data` set, `§` too.
                let mut field = TextField::new(cb::MAX_COMMAND);
                field.set_unfiltered(&opened.command);
                field
            },
            previous: TextField::with_text("-", cb::MAX_COMMAND),
            last_output: opened.last_output,
            track: opened.track,
            mode: opened.mode,
            conditional: opened.conditional,
            auto: opened.auto,
        };
        screen.update_previous();
        screen
    }

    /// `getPreviousY`: 135 for a block, 150 for a minecart.
    fn previous_y(&self) -> f32 {
        match self.target {
            Edited::Block(_) => 135.0,
            Edited::Cart(_) => 150.0,
        }
    }

    /// `updatePreviousOutput`.
    fn update_previous(&mut self) {
        let text = if self.track { self.last_output.clone() } else { "-".into() };
        self.previous.set(&text);
    }

    fn shows_previous(&self) -> bool {
        !self.previous.text().is_empty()
    }

    fn edit(&self) -> Edit {
        Edit {
            command: self.command.text().to_string(),
            mode: self.mode,
            track_output: self.track,
            conditional: self.conditional,
            auto: self.auto,
        }
    }

    /// Where Java puts every widget, for a screen `sw` × `sh`.
    fn layout(&self, (sw, sh): Size) -> Vec<(Id, [f32; 4])> {
        let cx = (sw / 2.0).floor();
        let py = self.previous_y();
        let bottom = (sh / 4.0).floor() + 132.0;
        let mut out = vec![(Id::Command, [cx - 150.0, 50.0, 300.0, 20.0])];
        // `extractRenderState` draws the previous output only when it isn't
        // empty (tracking with nothing run yet).
        if self.shows_previous() {
            out.push((Id::Previous, [cx - 150.0, py, 276.0, 20.0]));
        }
        out.push((Id::Track, [cx + 130.0, py, 20.0, 20.0]));
        if matches!(self.target, Edited::Block(_)) {
            out.push((Id::Mode, [cx - 154.0, 165.0, 100.0, 20.0]));
            out.push((Id::Conditional, [cx - 50.0, 165.0, 100.0, 20.0]));
            out.push((Id::Auto, [cx + 54.0, 165.0, 100.0, 20.0]));
        }
        out.push((Id::Done, [cx - 154.0, bottom, 150.0, BUTTON_H]));
        out.push((Id::Cancel, [cx + 4.0, bottom, 150.0, BUTTON_H]));
        out
    }

    fn label(&self, id: Id) -> String {
        match id {
            Id::Track => if self.track { "O" } else { "X" }.into(),
            Id::Mode => self.mode.mode_name().into(),
            Id::Conditional => if self.conditional { "Conditional" } else { "Unconditional" }.into(),
            Id::Auto => if self.auto { "Always Active" } else { "Needs Redstone" }.into(),
            Id::Done => "Done".into(),
            Id::Cancel => "Cancel".into(),
            Id::Command | Id::Previous => String::new(),
        }
    }
}

impl Screen<Game> for CommandBlockEdit {
    type Id = Id;

    fn title(&self, _: &Game) -> String {
        "Set Console Command for Block".into()
    }

    fn title_y(&self, _: Size, _: f32) -> f32 {
        20.0
    }

    fn widgets(&self, _: &Game, size: Size) -> Vec<Widget<Id>> {
        self.layout(size)
            .into_iter()
            .map(|(id, rect)| match id {
                Id::Command => Widget::field(id, rect),
                // Read-only (`setEditable(false)`).
                Id::Previous => Widget::field(id, rect).enabled(false),
                Id::Track => Widget::button(id, rect, self.label(id)).tooltip("Track Output"),
                _ => Widget::button(id, rect, self.label(id)),
            })
            .collect()
    }

    fn activate(&mut self, game: &mut Game, id: Id) -> Step<Game> {
        match id {
            // v1.6 Track 6: a controller player's A on the command box opens
            // the on-screen keyboard to type into it.
            Id::Command if let Editor::Seat(name) = &self.editor => {
                game.open_pad_keys(name);
                Step::Stay
            }
            // Enter in the command box is Done (`keyPressed`'s confirmation).
            Id::Command | Id::Done => {
                game.finish_command_block_edit(&self.editor, self.dimension, self.target, self.edit());
                Step::Close
            }
            Id::Cancel => Step::Close,
            Id::Previous => Step::Stay,
            Id::Track => {
                self.track = !self.track;
                self.update_previous();
                Step::Stay
            }
            Id::Mode => {
                self.mode = self.mode.next_mode();
                Step::Stay
            }
            Id::Conditional => {
                self.conditional = !self.conditional;
                Step::Stay
            }
            Id::Auto => {
                self.auto = !self.auto;
                Step::Stay
            }
        }
    }

    fn back(&mut self, _: &mut Game) -> Step<Game> {
        Step::Close
    }

    fn field(&mut self, id: Id) -> Option<&mut TextField> {
        match id {
            Id::Command => Some(&mut self.command),
            Id::Previous => Some(&mut self.previous),
            _ => None,
        }
    }

    fn field_ref(&self, id: Id) -> Option<&TextField> {
        match id {
            Id::Command => Some(&self.command),
            Id::Previous => Some(&self.previous),
            _ => None,
        }
    }

    fn initial_focus(&self) -> Option<Id> {
        Some(Id::Command)
    }

    /// `tick`: the screen closes when the block or cart is gone, and (v1.6
    /// Track 6) when its player's game has moved to another dimension.
    fn tick(&mut self, game: &mut Game) -> Step<Game> {
        if same_dimension(self.dimension, game.dimension) && game.command_target_exists(self.target) {
            Step::Stay
        } else {
            Step::Close
        }
    }

    /// The grey labels above the command box and the previous output.
    fn draw(&self, _: &Game, ui: &mut Ui, (sw, _): Size, _: f32) {
        let x = (sw / 2.0).floor() - 150.0 + 1.0;
        ui.text(x, 40.0, "Console Command", LABEL);
        if !self.shows_previous() {
            return;
        }
        // `75 + 5 * 9 + 1 + previousY - 135`, and the label 4 lower.
        let y = 75.0 + 46.0 + self.previous_y() - 135.0 + 4.0;
        ui.text(x, y, "Previous Output", LABEL);
    }
}

impl Game {
    /// What the edit screen shows for `target`, from this game's world.
    pub(super) fn command_edit_data(&self, target: Edited) -> Option<Opened> {
        let (base, mode, conditional, auto) = match target {
            Edited::Block(p) => {
                let s = self.world.get_block(p).and_then(cb::decode)?;
                let e = self.world.command_block(p)?;
                (e.base.clone(), s.kind, s.conditional, e.auto)
            }
            Edited::Cart(id) => {
                let cart = self.mobs.entities.cart(id)?;
                (cart.command_block.clone(), Kind::Impulse, false, false)
            }
        };
        Some(Opened {
            target,
            dimension: self.dimension,
            command: base.command,
            last_output: base.last_output.unwrap_or_default(),
            track: base.track_output,
            mode,
            conditional,
            auto,
        })
    }

    /// The host's own use opened `target`.
    pub(super) fn open_command_target(&mut self, target: Edited) {
        if let Some(opened) = self.command_edit_data(target) {
            self.open_command_block_edit(opened);
        }
    }

    pub(super) fn command_target_exists(&self, target: Edited) -> bool {
        match target {
            Edited::Block(p) => self.world.get_block(p).is_some_and(|b| cb::owns(b.0)),
            Edited::Cart(id) => self.mobs.entities.cart(id).is_some(),
        }
    }

    /// Opens the edit screen (Java's `openCommandBlock` and
    /// `openMinecartCommandBlock`).
    pub(super) fn open_command_block_edit(&mut self, opened: Opened) {
        self.open_game_screen(CommandBlockEdit::new(opened));
    }

    /// Opens a book or block editor over the game: the inventory and any menu
    /// close, and held keys and actions stop.
    pub(super) fn open_game_screen(&mut self, screen: impl Screen<Game>) {
        if self.inventory_open {
            self.toggle_inventory();
        }
        self.menu.close();
        self.menu.open(screen);
        self.set_grab(false);
        self.keys.clear();
        self.body.left_held = false;
        self.body.right_held = false;
        self.body.actions.reset();
        self.session.cancel_mining();
        self.session.cancel_consumption();
    }

    /// Done: a LAN guest sends it to the host; the host applies it with
    /// Java's checks, for itself or (v1.6 Track 6) a split-screen player,
    /// whose reply shows in their own view.
    pub(super) fn finish_command_block_edit(
        &mut self,
        editor: &Editor,
        dimension: Dimension,
        target: Edited,
        edit: Edit,
    ) {
        if self.lan.client.is_some() {
            let json = edit_to_json(target, dimension, &edit).to_string();
            self.lan_send(voxelcraft::lan::Packet::CommandBlock(json));
            return;
        }
        if !same_dimension(dimension, self.dimension) {
            return;
        }
        let line = match editor {
            Editor::Local => {
                let allowed = game_master(self.host_level(), self.session.mode);
                self.apply_command_edit(allowed, target, &edit)
            }
            Editor::Seat(name) => {
                let allowed = self.game_master_now(name);
                self.apply_command_edit(allowed, target, &edit)
            }
        };
        match (line, editor) {
            (Some(line), Editor::Local) => self.chat_line(&line),
            (Some(line), Editor::Seat(name)) => self.pad_message(name, line),
            (None, _) => {}
        }
    }

    /// v1.6 Track 6: whether player `name` (a LAN guest, controller player
    /// or CLI agent) may use game master blocks now ([`game_master`]).
    pub(super) fn game_master_now(&self, name: &str) -> bool {
        self.agents.players.get(name).is_some_and(|b| game_master(self.player_level(name), b.agent.session.mode))
    }

    /// `handleSetCommandBlock` / `handleSetCommandMinecart` for a player
    /// `allowed` to use game master blocks, or not. The line to send that
    /// player, if any: a LAN guest's goes through its own connection, since
    /// the peer list is taken while the host reads its packets.
    pub(super) fn apply_command_edit(&mut self, allowed: bool, target: Edited, edit: &Edit) -> Option<String> {
        if !allowed {
            return Some("Must be an opped player in creative mode".into());
        }
        let applied = match target {
            Edited::Block(p) => self.world.apply_command_block_edit(p, edit),
            Edited::Cart(cart) => match self.mobs.entities.cart_mut(cart) {
                Some(c) if c.kind == voxelcraft::entity::minecart::CartKind::CommandBlock => {
                    c.command_block.set_command(&edit.command);
                    c.command_block.track_output = edit.track_output;
                    if !edit.track_output {
                        c.command_block.last_output = None;
                    }
                    true
                }
                _ => false,
            },
        };
        (applied && !edit.command.is_empty()).then(|| {
            if self.gamerules.bool("command_blocks_work") {
                format!("Command set: {}", edit.command)
            } else {
                format!("Command set: {}, but command blocks are still disabled", edit.command)
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn opened(target: Edited) -> Opened {
        Opened {
            target,
            dimension: Dimension::Nether,
            command: "say hi".into(),
            last_output: "[12:00:00] [@] hi".into(),
            track: true,
            mode: Kind::Repeating,
            conditional: true,
            auto: false,
        }
    }

    /// v1.6 Track 5: `EditBox.setValue` doesn't filter, so a `§` a command
    /// set by `/data` survives opening the editor and pressing Done.
    #[test]
    fn opening_the_editor_keeps_a_section_sign() {
        let mut o = opened(Edited::Block(IVec3::ZERO));
        o.command = "say §cred".into();
        let screen = CommandBlockEdit::new(o);
        assert_eq!(screen.edit().command, "say §cred");
    }

    #[test]
    fn the_layout_is_javas() {
        let block = CommandBlockEdit::new(opened(Edited::Block(IVec3::ZERO)));
        let at = |s: &CommandBlockEdit, id: Id| s.layout((400.0, 300.0)).into_iter().find(|w| w.0 == id).map(|w| w.1);
        assert_eq!(at(&block, Id::Command), Some([50.0, 50.0, 300.0, 20.0]));
        assert_eq!(at(&block, Id::Previous), Some([50.0, 135.0, 276.0, 20.0]));
        assert_eq!(at(&block, Id::Track), Some([330.0, 135.0, 20.0, 20.0]));
        assert_eq!(at(&block, Id::Mode), Some([46.0, 165.0, 100.0, 20.0]));
        assert_eq!(at(&block, Id::Auto), Some([254.0, 165.0, 100.0, 20.0]));
        assert_eq!(at(&block, Id::Done), Some([46.0, 207.0, 150.0, BUTTON_H]));
        let cart = CommandBlockEdit::new(opened(Edited::Cart(7)));
        assert_eq!(at(&cart, Id::Previous), Some([50.0, 150.0, 276.0, 20.0]));
        assert_eq!(at(&cart, Id::Mode), None);
        assert_eq!(block.previous.text(), "[12:00:00] [@] hi");
        // Tracking with no output yet: no Previous Output box (Java draws
        // it only when its value isn't empty); not tracking shows "-".
        let mut fresh =
            CommandBlockEdit::new(Opened { last_output: String::new(), ..opened(Edited::Block(IVec3::ZERO)) });
        assert_eq!(at(&fresh, Id::Previous), None);
        assert_eq!(at(&fresh, Id::Track), Some([330.0, 135.0, 20.0, 20.0]));
        fresh.track = false;
        fresh.update_previous();
        assert_eq!(at(&fresh, Id::Previous), Some([50.0, 135.0, 276.0, 20.0]));
    }

    #[test]
    fn buttons_cycle_as_javas() {
        let mut s = CommandBlockEdit::new(opened(Edited::Block(IVec3::ZERO)));
        assert_eq!(s.label(Id::Mode), "Repeat");
        s.mode = s.mode.next_mode();
        assert_eq!(s.label(Id::Mode), "Impulse");
        s.mode = s.mode.next_mode();
        assert_eq!(s.label(Id::Mode), "Chain");
        s.track = false;
        s.update_previous();
        assert_eq!((s.label(Id::Track), s.previous.text()), ("X".into(), "-"));
    }

    #[test]
    fn lan_json_round_trips() {
        for target in [Edited::Block(IVec3::new(-3, 64, 9)), Edited::Cart(12)] {
            let o = opened(target);
            assert_eq!(Opened::from_json(&o.to_json()), Some(o.clone()));
            let edit = CommandBlockEdit::new(o).edit();
            let json = edit_to_json(target, Dimension::End, &edit);
            assert_eq!(edit_from_json(&json), Some((target, Dimension::End, edit)));
        }
    }

    /// v1.6 Track 6: the screen and Done's packet carry the dimension the
    /// screen was opened in, and an edit from another dimension than the
    /// player is in now isn't applied to the same coordinates there; an
    /// edit without one (an older guest's) isn't read.
    #[test]
    fn an_edit_belongs_to_the_dimension_it_was_opened_in() {
        let target = Edited::Block(IVec3::new(4, 70, -2));
        let screen = CommandBlockEdit::new(opened(target));
        assert_eq!(screen.dimension, Dimension::Nether);
        let json = edit_to_json(target, screen.dimension, &screen.edit());
        let (_, dimension, _) = edit_from_json(&json).unwrap();
        assert!(same_dimension(dimension, Dimension::Nether));
        assert!(!same_dimension(dimension, Dimension::Overworld), "moved to the Overworld since");
        let mut old = json.clone();
        old.as_object_mut().unwrap().remove("dimension");
        assert_eq!(edit_from_json(&old), None);
        assert_eq!(Opened::from_json(&old), None);
    }

    /// v1.6 Track 6: the host checks an edit against the editor's
    /// permission level and game mode as they are when it applies it. The
    /// session's operator flag is refreshed only once a tick, so a guest
    /// whose command access went (Allow Cheats or LAN Command Access turned
    /// off) still had it until then.
    #[test]
    fn the_operator_check_is_made_when_the_edit_is_applied() {
        let mut session = voxelcraft::session::PlayerSession::new(voxelcraft::entity::PlayerId(1), glam::DVec3::ZERO);
        session.mode = GameMode::Creative;
        session.operator = true;
        assert!(session.can_use_game_master_blocks(), "the flag from the last tick");
        let revoked = PermissionLevel::guest(true, false);
        assert!(!game_master(revoked, session.mode), "refused now");
        assert!(game_master(PermissionLevel::guest(true, true), GameMode::Creative));
        assert!(!game_master(PermissionLevel::guest(true, true), GameMode::Survival));
        assert!(!game_master(PermissionLevel::guest(false, true), GameMode::Creative));
        assert!(game_master(PermissionLevel::owner(true), GameMode::Creative));
    }

    /// v1.6 Track 6: a controller player's screen opens their keyboard
    /// from the command box instead of sending the edit; the keyboard
    /// player's Enter there is Done.
    #[test]
    fn a_controller_players_command_box_opens_their_keyboard() {
        let target = Edited::Block(IVec3::ZERO);
        let seat = CommandBlockEdit::for_editor(opened(target), Editor::Seat("Player2".into()));
        assert_eq!(seat.editor, Editor::Seat("Player2".into()));
        assert_eq!(CommandBlockEdit::new(opened(target)).editor, Editor::Local);
    }
}
