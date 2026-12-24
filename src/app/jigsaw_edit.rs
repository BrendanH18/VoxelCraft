//! The jigsaw editor is shared by desktop and split screen. A LAN guest
//! receives the host's settings once and sends a single edit, optionally
//! asking to generate with the *new* settings.

use glam::IVec3;
use serde_json::{Value, json};

use super::Game;
use super::command_block_edit::{Editor, game_master};
use super::gui::{Screen, Size, Step, TextField, Widget};
use crate::render::ui::Ui;
use crate::world::block::Block;
use crate::world::jigsaw_block::{self, Entity, ID_LENGTH, Joint, MAX_LEVELS, STATE_LENGTH, identifier};
use crate::world::terrain::Dimension;
use voxelcraft::lan::Packet;

/// The host retains this much of an open editor. Only this player may
/// submit it, once, even if the next editor happens to be at the same cell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Target {
    serial: u32,
    // Never accepted from the wire. A ticket binds the serial shown to
    // the guest to this exact live block entity on the server.
    block: voxelcraft::world::command_block::Serial,
    cell: IVec3,
    dimension: Dimension,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Edit {
    pub target: Target,
    data: Entity,
    generate: Option<(u8, bool)>,
}

/// The UI counts UTF-16 code units. Keep guest packets within the same
/// limit even if an NBT import contains a longer string.
fn state_field(s: &str) -> String {
    let mut units = 0;
    s.chars()
        .take_while(|c| {
            units += c.len_utf16();
            units <= STATE_LENGTH
        })
        .collect()
}

impl Edit {
    pub fn to_json(&self) -> Value {
        json!({
            "serial": self.target.serial,
            "pos": self.target.cell.to_array(),
            "dimension": self.target.dimension.name(),
            "data": self.data.to_json(),
            "generate": self.generate,
        })
    }

    pub fn from_json(v: &Value) -> Option<Self> {
        let target = Target {
            block: Default::default(),
            serial: v["serial"].as_u64()?.try_into().ok()?,
            dimension: Dimension::from_name(v["dimension"].as_str()?)?,
            cell: IVec3::from_array(serde_json::from_value(v["pos"].clone()).ok()?),
        };
        let data = Entity::from_json(&v["data"])?;
        let generate: Option<(u8, bool)> = serde_json::from_value(v.get("generate")?.clone()).ok()?;
        if generate.is_some_and(|(n, _)| n > MAX_LEVELS)
            || data.final_state.encode_utf16().count() > STATE_LENGTH
            || [&data.name, &data.target, &data.pool]
                .iter()
                .any(|id| id.strip_prefix("minecraft:").unwrap_or(id).len() > ID_LENGTH)
        {
            return None;
        }
        Some(Self { target, data, generate })
    }

    /// Match the numbered screen actually sent to this guest, including
    /// dimension and position. A later command block screen supersedes it.
    pub fn submitted(json: &str, ticket: &mut Option<Target>, sent: Option<u32>) -> Option<Self> {
        let mut edit = Self::from_json(&serde_json::from_str::<Value>(json).ok()?)?;
        if sent != Some(edit.target.serial)
            || *ticket != Some(edit.target)
            || !(-99..=999).contains(&edit.data.placement_priority)
            || !(-99..=999).contains(&edit.data.selection_priority)
        {
            return None;
        }
        edit.target = ticket.take()?;
        Some(edit)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Id {
    Field(usize),
    Joint,
    Levels,
    Keep,
    Generate,
    Done,
    Cancel,
}

const LABELS: [&str; 6] =
    ["Target Pool:", "Name:", "Target Name:", "Turns Into:", "Selection Priority:", "Placement Priority:"];

struct JigsawEdit {
    editor: Editor,
    target: Target,
    fields: [TextField; 6],
    vertical: bool,
    joint: Joint,
    levels: u8,
    keep: bool,
}

impl JigsawEdit {
    fn new(opened: Edit, vertical: bool, editor: Editor) -> Self {
        let data = opened.data;
        let field = |s: &str, length| {
            let mut f = TextField::new(length);
            f.set_unfiltered(s);
            f
        };
        Self {
            editor,
            target: opened.target,
            fields: [
                field(&data.pool, ID_LENGTH),
                field(&data.name, ID_LENGTH),
                field(&data.target, ID_LENGTH),
                field(&data.final_state, STATE_LENGTH),
                field(&data.selection_priority.to_string(), 3),
                field(&data.placement_priority.to_string(), 3),
            ],
            vertical,
            joint: data.joint,
            levels: 0,
            keep: true,
        }
    }

    fn edit(&self, generate: bool) -> Option<Edit> {
        let text = |i: usize| self.fields[i].text();
        let data = Entity {
            pool: identifier(text(0))?,
            name: identifier(text(1))?,
            target: identifier(text(2))?,
            final_state: state_field(text(3)),
            selection_priority: text(4).parse().unwrap_or(0),
            placement_priority: text(5).parse().unwrap_or(0),
            joint: self.joint,
        };
        Some(Edit { target: self.target, data, generate: generate.then_some((self.levels, self.keep)) })
    }

    fn controls(&self, (w, _): Size) -> Vec<Widget<Id>> {
        let x = (w / 2.0).floor();
        let valid = self.edit(false).is_some();
        let mut out = Vec::new();
        for i in 0..4 {
            out.push(Widget::field(Id::Field(i), [x - 153.0, 20.0 + 35.0 * i as f32, 300.0, 20.0]));
        }
        out.push(
            Widget::field(Id::Field(4), [x - 153.0, 160.0, 98.0, 20.0])
                .tooltip("Higher values connect first within this piece. Ties are random."),
        );
        out.push(
            Widget::field(Id::Field(5), [x - 50.0, 160.0, 98.0, 20.0])
                .tooltip("Higher values expand the next piece sooner. Ties follow placement order."),
        );
        if self.vertical {
            let joint = match self.joint {
                Joint::Rollable => "Rollable",
                Joint::Aligned => "Aligned",
            };
            out.push(Widget::button(Id::Joint, [x + 54.0, 160.0, 100.0, 20.0], joint));
        }
        out.push(Widget::slider(
            Id::Levels,
            [x - 154.0, 185.0, 100.0, 20.0],
            format!("Levels: {}", self.levels),
            f32::from(self.levels) / f32::from(MAX_LEVELS),
            u32::from(MAX_LEVELS),
        ));
        let keep = if self.keep { "ON" } else { "OFF" };
        out.push(Widget::button(Id::Keep, [x - 50.0, 185.0, 100.0, 20.0], format!("Keep Jigsaws: {keep}")));
        out.push(Widget::button(Id::Generate, [x + 54.0, 185.0, 100.0, 20.0], "Generate").enabled(valid));
        out.push(Widget::button(Id::Done, [x - 154.0, 210.0, 150.0, 20.0], "Done").enabled(valid));
        out.push(Widget::button(Id::Cancel, [x + 4.0, 210.0, 150.0, 20.0], "Cancel"));
        out
    }
}

impl Screen<Game> for JigsawEdit {
    type Id = Id;

    fn title(&self, _: &Game) -> String {
        String::new()
    }

    fn widgets(&self, _: &Game, size: Size) -> Vec<Widget<Id>> {
        self.controls(size)
    }

    fn draw(&self, _: &Game, ui: &mut Ui, (w, _): Size, _: f32) {
        let x = (w / 2.0).floor() - 153.0;
        let grey = [160.0 / 255.0, 160.0 / 255.0, 160.0 / 255.0, 1.0];
        for (i, label) in LABELS.iter().enumerate() {
            let column = if i == 5 { x + 103.0 } else { x };
            ui.text(column, 10.0 + 35.0 * i.min(4) as f32, label, grey);
        }
        if self.vertical {
            ui.text(x + 206.0, 150.0, "Joint Type:", grey);
        }
    }

    fn field(&mut self, id: Id) -> Option<&mut TextField> {
        let Id::Field(i) = id else { return None };
        self.fields.get_mut(i)
    }

    fn field_ref(&self, id: Id) -> Option<&TextField> {
        let Id::Field(i) = id else { return None };
        self.fields.get(i)
    }

    fn initial_focus(&self) -> Option<Id> {
        Some(Id::Field(0))
    }

    fn slide(&mut self, _: &mut Game, _: Id, t: f32) {
        self.levels = (t.clamp(0.0, 1.0) * f32::from(MAX_LEVELS)).floor() as u8;
    }

    fn activate(&mut self, game: &mut Game, id: Id) -> Step<Game> {
        match id {
            Id::Field(_) if let Editor::Seat(name) = &self.editor => game.open_pad_keys(name),
            Id::Field(_) | Id::Done | Id::Generate => {
                if let Some(edit) = self.edit(id == Id::Generate) {
                    game.finish_jigsaw(&self.editor, edit);
                    return Step::Close;
                }
            }
            Id::Keep => self.keep = !self.keep,
            Id::Joint => {
                self.joint = match self.joint {
                    Joint::Aligned => Joint::Rollable,
                    Joint::Rollable => Joint::Aligned,
                }
            }
            Id::Levels => {}
            Id::Cancel => return Step::Close,
        }
        Step::Stay
    }

    fn pauses(&self) -> bool {
        true
    }

    fn back(&mut self, _: &mut Game) -> Step<Game> {
        Step::Close
    }

    fn tick(&mut self, game: &mut Game) -> Step<Game> {
        let present = if game.lan.client.is_some() {
            // Only the server knows the block serial behind a LAN ticket.
            game.world.get_block(self.target.cell).is_some_and(Block::is_jigsaw)
        } else {
            game.world.jigsaw_serial(self.target.cell).is_some_and(|s| s.is(self.target.block))
        };
        if self.target.dimension == game.dimension && present { Step::Stay } else { Step::Close }
    }
}

impl Game {
    pub(super) fn jigsaw_data(&self, cell: IVec3, serial: u32) -> Option<Edit> {
        let target = Target { cell, serial, block: self.world.jigsaw_serial(cell)?, dimension: self.dimension };
        let mut data = self.world.jigsaw_block(cell)?.clone();
        // A command can have supplied longer strings than a screen can
        // display. Clip only the editor's copy, including its LAN snapshot.
        for id in [&mut data.pool, &mut data.name, &mut data.target] {
            id.truncate(id.floor_char_boundary(ID_LENGTH));
        }
        data.final_state = state_field(&data.final_state);
        Some(Edit { target, data, generate: None })
    }

    fn jigsaw_editor(&self, opened: Edit, editor: Editor) -> Option<JigsawEdit> {
        if opened.target.dimension != self.dimension {
            return None;
        }
        let (front, _) = jigsaw_block::axes(self.world.get_block(opened.target.cell)?)?;
        Some(JigsawEdit::new(opened, front.y != 0, editor))
    }

    pub(super) fn open_jigsaw(&mut self, cell: IVec3) {
        if let Some(opened) = self.jigsaw_data(cell, 0) {
            self.show_jigsaw(opened);
        }
    }

    pub(super) fn show_jigsaw(&mut self, opened: Edit) {
        if let Some(screen) = self.jigsaw_editor(opened, Editor::Local) {
            self.open_block_editor(screen);
        }
    }

    pub(super) fn open_pad_jigsaw(&mut self, name: &str, cell: IVec3) {
        if let Some(opened) = self.jigsaw_data(cell, 0)
            && let Some(screen) = self.jigsaw_editor(opened, Editor::Seat(name.to_owned()))
        {
            self.open_pad_editor(name, screen);
        }
    }

    fn finish_jigsaw(&mut self, editor: &Editor, edit: Edit) {
        if self.lan.client.is_some() {
            self.lan_send(Packet::Jigsaw(edit.to_json().to_string()));
            return;
        }
        let player = match editor {
            Editor::Local => None,
            Editor::Seat(name) => Some(name.as_str()),
        };
        if let Err(message) = self.apply_jigsaw(player, edit) {
            match player {
                Some(name) => self.pad_message(name, message),
                None => self.chat_line(&message),
            }
        }
    }

    /// The live permission and level checks apply to both Done and Generate.
    /// Saving precedes generation, including when no piece matches the target.
    pub(super) fn apply_jigsaw(&mut self, player: Option<&str>, edit: Edit) -> Result<(), String> {
        let allowed = match player {
            Some(name) => self.game_master_now(name),
            None => game_master(self.host_level(), self.session.mode),
        };
        if !allowed {
            return Err("Must be an opped player in creative mode".into());
        }
        let Target { cell, dimension, block, .. } = edit.target;
        let session = match player {
            Some(name) => &self.agents.players.get(name).ok_or("No player was found")?.agent.session,
            None => &self.session,
        };
        if session.vitals.is_dead()
            || session.sleeping.is_some()
            || !session.can_keep_using_block(cell)
            || !self.world.border.contains_block(cell)
            || dimension != self.dimension
            || !self.world.jigsaw_serial(cell).is_some_and(|s| s.is(block))
            || !self.world.set_jigsaw(cell, edit.data)
        {
            return Err("That jigsaw is no longer here".into());
        }
        if let Some((levels, keep)) = edit.generate {
            self.with_command_server(player, |server, _| server.generate_from_jigsaw(cell, levels, keep))
                .ok_or("No player was found")??;
        }
        Ok(())
    }
}

#[cfg(test)]
mod loopback;

#[cfg(test)]
mod tests {
    use super::*;

    fn ready() -> Edit {
        Edit {
            target: Target {
                serial: 12,
                block: Default::default(),
                cell: IVec3::new(-3, 72, 9),
                dimension: Dimension::Overworld,
            },
            data: Entity { name: "demo:door".into(), joint: Joint::Aligned, ..Entity::default() },
            generate: None,
        }
    }

    #[test]
    fn jigsaw_vertical_controls_and_identifier_validation_are_shared_with_seats() {
        for editor in [Editor::Local, Editor::Seat("Bo".into())] {
            for vertical in [false, true] {
                let mut screen = JigsawEdit::new(ready(), vertical, editor.clone());
                let widgets = screen.controls((420.0, 240.0));
                assert_eq!(screen.initial_focus(), Some(Id::Field(0)));
                assert_eq!(widgets[0].rect, [57.0, 20.0, 300.0, 20.0]);
                assert!(widgets[4].tooltip.is_some() && widgets[5].tooltip.is_some());
                assert_eq!(widgets.iter().any(|w| w.id == Id::Joint), vertical);
                assert_eq!(screen.edit(false), Some(ready()));
                assert_eq!(screen.edit(true).unwrap().generate, Some((0, true)));
                for i in 0..3 {
                    screen.fields[i].set("Bad location");
                    assert!(screen.edit(true).is_none());
                    assert!(
                        screen
                            .controls((420.0, 240.0))
                            .iter()
                            .filter(|w| matches!(w.id, Id::Generate | Id::Done))
                            .all(|w| !w.enabled)
                    );
                    screen.fields[i].set("door");
                }
                screen.fields[3].set("unknown");
                screen.fields[4].set("-19");
                screen.fields[5].set("bad");
                let edited = screen.edit(false).unwrap();
                assert_eq!(edited.data.pool, "minecraft:door");
                assert_eq!(edited.data.selection_priority, -19);
                assert_eq!(edited.data.placement_priority, 0);
                assert_eq!(edited.data.final_state, "unknown");
            }
        }
    }

    #[test]
    fn jigsaw_lan_edit_matches_the_single_host_open_even_when_generating() {
        assert_eq!(state_field(&"😀".repeat(129)), "😀".repeat(128));
        for generate in [None, Some((20, false))] {
            let mut edit = ready();
            edit.generate = generate;
            let mut ticket = Some(edit.target);
            let text = edit.to_json().to_string();
            assert_eq!(Edit::submitted(&text, &mut ticket, None), None);
            assert_eq!(Edit::submitted(&text, &mut ticket, Some(13)), None);
            for (field, bad) in [
                ("serial", json!(13)),
                ("dimension", json!(Dimension::Nether.name())),
                ("pos", json!([-3, 73, 9])),
                ("generate", json!([21, true])),
                ("generate", json!([1, 1])),
            ] {
                let mut value = edit.to_json();
                value[field] = bad;
                assert_eq!(Edit::submitted(&value.to_string(), &mut ticket, Some(12)), None);
            }
            for (field, bad) in [
                ("name", json!("../unsafe")),
                ("joint", json!("loose")),
                ("selection_priority", json!(-100)),
                ("placement_priority", json!(1000)),
                ("selection_priority", json!(i64::MAX)),
                ("final_state", json!("x".repeat(257))),
                ("target", json!("a".repeat(129))),
            ] {
                let mut value = edit.to_json();
                value["data"][field] = bad;
                assert_eq!(Edit::submitted(&value.to_string(), &mut ticket, Some(12)), None);
            }
            assert_eq!(Edit::submitted(&text, &mut ticket, Some(12)), Some(edit));
            assert_eq!(Edit::submitted(&text, &mut ticket, Some(12)), None);
        }
    }
}
