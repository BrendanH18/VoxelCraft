//! The form is a draft. No setting, block state or file changes until
//! the editor submits it. Local, split-screen and LAN all end at the same
//! authoritative server operation.

use glam::IVec3;
use serde_json::{Value, json};
use voxelcraft::commands::template::{Mirror, Rotation};
use voxelcraft::lan::Packet;
use voxelcraft::nbt;
use voxelcraft::world::command_block::Serial;
use voxelcraft::world::structure_block::{Action, Entity, Mode, TEXT_LIMIT};
use voxelcraft::world::terrain::Dimension;

use super::Game;
use super::command_block_edit::{Editor, game_master};
use super::gui::{Screen, Size, Step, TextField, Widget};
use crate::render::ui::Ui;

const TURNS: [Rotation; 4] =
    [Rotation::None, Rotation::Clockwise90, Rotation::Clockwise180, Rotation::Counterclockwise90];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Id {
    Name,
    Offset(usize),
    Size(usize),
    Integrity,
    Seed,
    Metadata,
    Mode,
    Show,
    Strict,
    Entities,
    Mirror,
    Turn(usize),
    Scan,
    Apply,
    Done,
    Cancel,
}

impl Id {
    fn field(self) -> Option<usize> {
        Some(match self {
            Self::Name => 0,
            Self::Offset(i) => 1 + i,
            Self::Size(i) => 4 + i,
            Self::Integrity => 7,
            Self::Seed => 8,
            Self::Metadata => 9,
            _ => return None,
        })
    }
}

#[derive(Clone, Copy)]
enum Source {
    Here(Serial),
    Remote(u32),
}

pub(super) struct StructureEdit {
    editor: Editor,
    cell: IVec3,
    dimension: Dimension,
    source: Source,
    draft: Entity,
    mode_index: i32,
    fields: [TextField; 10],
}

impl StructureEdit {
    fn new(editor: Editor, cell: IVec3, dimension: Dimension, source: Source, draft: Entity) -> Self {
        let number = |n: i32| TextField::with_text(&n.to_string(), 15);
        let mode_index = if draft.mode == Mode::Data { -1 } else { draft.mode as i32 };
        let mut integrity = format!("{:.4}", draft.integrity);
        while integrity.ends_with('0') && !integrity.ends_with(".0") {
            integrity.pop();
        }
        // Canonicalizing an unqualified id can take it over the input
        // limit. Never quietly point Save at a different, truncated name.
        let name = if draft.name.len() <= TEXT_LIMIT {
            &draft.name
        } else {
            draft.name.strip_prefix("minecraft:").filter(|s| s.len() <= TEXT_LIMIT).unwrap_or("")
        };
        let mut metadata = TextField::new(TEXT_LIMIT);
        metadata.set_unfiltered(&draft.metadata);
        let fields = [
            TextField::with_text(name, TEXT_LIMIT),
            number(draft.offset.x),
            number(draft.offset.y),
            number(draft.offset.z),
            number(draft.size.x),
            number(draft.size.y),
            number(draft.size.z),
            TextField::with_text(&integrity, 15),
            TextField::with_text(&draft.seed.to_string(), 31),
            metadata,
        ];
        Self { editor, cell, dimension, source, draft, mode_index, fields }
    }

    fn settings(&self) -> Entity {
        let text = |id: Id| self.fields[id.field().unwrap()].text();
        let vector = |id: fn(usize) -> Id| IVec3::from_array(std::array::from_fn(|i| text(id(i)).parse().unwrap_or(0)));
        Entity {
            name: text(Id::Name).to_string(),
            offset: vector(Id::Offset),
            size: vector(Id::Size),
            metadata: text(Id::Metadata).to_string(),
            integrity: text(Id::Integrity).parse::<f32>().ok().filter(|v| v.is_finite()).unwrap_or(1.0),
            seed: text(Id::Seed).parse().unwrap_or(0),
            ..self.draft.clone()
        }
    }

    fn layout(&self, (sw, _): Size) -> Vec<Widget<Id>> {
        let center = (sw / 2.0).floor();
        let rect = |x: i32, y: i32, width: i32| [center + x as f32, y as f32, width as f32, 20.0];
        let field = |id, x, y, w| Widget::field(id, rect(x, y, w));
        let toggle = |id, y, enabled, help: &'static str| {
            Widget::button(id, rect(104, y, 50), if enabled { "On" } else { "Off" }).tooltip(help)
        };
        let e = &self.draft;
        let mut widgets = Vec::new();
        if e.mode == Mode::Data {
            widgets.push(field(Id::Metadata, -152, 120, 240));
        } else {
            widgets.push(field(Id::Name, -152, 40, 300));
        }
        if matches!(e.mode, Mode::Load | Mode::Save) {
            for i in 0..3 {
                widgets.push(field(Id::Offset(i), -152 + i as i32 * 80, 80, 80));
            }
            if e.mode == Mode::Save {
                widgets.push(toggle(Id::Show, 80, e.show_air, "Show Invisible Blocks"));
                for i in 0..3 {
                    widgets.push(field(Id::Size(i), -152 + i as i32 * 80, 120, 80));
                }
                widgets.push(
                    Widget::button(Id::Scan, rect(104, 120, 50), "Detect")
                        .tooltip("Detect Structure Size and Position"),
                );
            } else {
                widgets.push(toggle(Id::Show, 80, e.show_box, "Show Bounding Box"));
                widgets.push(field(Id::Integrity, -152, 120, 80));
                widgets.push(field(Id::Seed, -72, 120, 80));
                widgets.push(toggle(Id::Strict, 120, e.strict, "Strict Placement"));
            }
            widgets.push(toggle(Id::Entities, 160, !e.ignore_entities, "Include Entities"));
        }
        let mode = match e.mode {
            Mode::Load => "Load",
            Mode::Save => "Save",
            Mode::Corner => "Corner",
            Mode::Data => "Data",
        };
        let help = if matches!(self.editor, Editor::Seat(_)) {
            "Cycle through all four modes"
        } else {
            "Mode (hold Alt for Data)"
        };
        widgets.push(Widget::button(Id::Mode, rect(-154, 185, 50), mode).tooltip(help));
        if e.mode == Mode::Load {
            let label = match e.mirror {
                Mirror::None => "None",
                Mirror::LeftRight => "Z",
                Mirror::FrontBack => "X",
            };
            for (i, x) in [-102, -61, 21, 62].into_iter().enumerate() {
                widgets.push(
                    Widget::button(Id::Turn(i), rect(x, 185, 40), format!("{}°", i * 90))
                        .enabled(TURNS[i] != e.rotation),
                );
            }
            widgets.push(Widget::button(Id::Mirror, rect(-20, 185, 40), label).tooltip("Mirror axis"));
        }
        if matches!(e.mode, Mode::Load | Mode::Save) {
            widgets.push(Widget::button(Id::Apply, rect(104, 185, 50), mode).primary());
        }
        widgets.push(Widget::button(Id::Done, rect(-154, 210, 150), "Done"));
        widgets.push(Widget::button(Id::Cancel, rect(4, 210, 150), "Cancel"));
        widgets
    }

    fn cycle_mode(&mut self, alt: bool, back: bool) {
        let all = [Mode::Save, Mode::Load, Mode::Corner, Mode::Data];
        let n = if alt { 4 } else { 3 };
        self.mode_index = (self.mode_index + if back { -1 } else { 1 }).rem_euclid(n);
        self.draft.mode = all[self.mode_index as usize];
    }

    fn submit(&self, game: &mut Game, action: Action) {
        let edit = self.settings();
        let serial = match self.source {
            Source::Here(serial) => serial,
            Source::Remote(n) => {
                if game.lan.client.is_some() {
                    game.lan_send(Packet::StructureBlock(packet(n, action, &edit)));
                }
                return;
            }
        };
        let name = match &self.editor {
            Editor::Local => None,
            Editor::Seat(s) => Some(s.as_str()),
        };
        let target = Target { cell: self.cell, dimension: self.dimension, serial };
        if let Some(line) = game.apply_structure_edit(name, target, action, edit) {
            match name {
                None => game.chat_line(&line),
                Some(name) => game.pad_message(name, line),
            }
        }
    }
}

impl Screen<Game> for StructureEdit {
    type Id = Id;

    fn title(&self, _: &Game) -> String {
        "Structure Block".into()
    }

    fn title_y(&self, _: Size, _: f32) -> f32 {
        10.0
    }

    fn widgets(&self, _: &Game, size: Size) -> Vec<Widget<Id>> {
        self.layout(size)
    }

    fn field(&mut self, id: Id) -> Option<&mut TextField> {
        self.fields.get_mut(id.field()?)
    }

    fn field_ref(&self, id: Id) -> Option<&TextField> {
        self.fields.get(id.field()?)
    }

    fn initial_focus(&self) -> Option<Id> {
        Some(if self.draft.mode == Mode::Data { Id::Metadata } else { Id::Name })
    }

    fn pauses(&self) -> bool {
        true
    }

    fn tick(&mut self, game: &mut Game) -> Step<Game> {
        let present = match self.source {
            Source::Here(serial) => game.world.structure_serial(self.cell).is_some_and(|s| s.is(serial)),
            Source::Remote(_) => {
                game.lan.client.is_some() && game.world.get_block(self.cell).is_some_and(|b| b.is_structure_block())
            }
        };
        if present && game.dimension == self.dimension { Step::Stay } else { Step::Close }
    }

    fn back(&mut self, game: &mut Game) -> Step<Game> {
        if let Source::Remote(serial) = self.source
            && game.lan.client.is_some()
        {
            game.lan_send(Packet::StructureBlock(json!({"serial":serial,"action":"cancel"}).to_string()));
        }
        Step::Close
    }

    fn activate(&mut self, game: &mut Game, id: Id) -> Step<Game> {
        match id {
            Id::Cancel => return self.back(game),
            // A second player cannot use the host's Alt key. Always
            // include Data on a controller and ignore the host's Shift.
            Id::Mode if matches!(self.editor, Editor::Seat(_)) => self.cycle_mode(true, false),
            Id::Mode => self.cycle_mode(game.modifiers.alt_key(), game.modifiers.shift_key()),
            Id::Show if self.draft.mode == Mode::Save => self.draft.show_air ^= true,
            Id::Show => self.draft.show_box ^= true,
            Id::Entities => self.draft.ignore_entities ^= true,
            Id::Strict => self.draft.strict ^= true,
            Id::Mirror => {
                self.draft.mirror = match self.draft.mirror {
                    Mirror::None => Mirror::LeftRight,
                    Mirror::LeftRight => Mirror::FrontBack,
                    Mirror::FrontBack => Mirror::None,
                }
            }
            Id::Turn(i) => self.draft.rotation = TURNS[i],
            id if id.field().is_some()
                && let Editor::Seat(name) = &self.editor =>
            {
                game.open_pad_keys(name)
            }
            _ => {
                let action = match id {
                    Id::Scan => Action::Scan,
                    Id::Apply if self.draft.mode == Mode::Save => Action::Save,
                    Id::Apply => Action::Load,
                    _ => Action::Update,
                };
                self.submit(game, action);
                return Step::Close;
            }
        }
        Step::Stay
    }

    fn draw(&self, _: &Game, ui: &mut Ui, (sw, _): Size, _: f32) {
        let cx = (sw / 2.0).floor();
        let left = cx - 153.0;
        let grey = [0.65, 0.65, 0.65, 1.0];
        let mode = self.draft.mode;
        if mode != Mode::Data {
            ui.text(left, 30.0, "Structure Name", grey);
        }
        if matches!(mode, Mode::Save | Mode::Load) {
            ui.text(left, 70.0, "Relative Position", grey);
            let show = if mode == Mode::Save { "Show Invisible Blocks:" } else { "Show Bounding Box:" };
            ui.text(cx + 154.0 - Ui::text_width(show), 70.0, show, grey);
            ui.text(
                left,
                110.0,
                if mode == Mode::Save { "Structure Size" } else { "Structure Integrity and Seed" },
                grey,
            );
            let action = if mode == Mode::Save { "Detect Structure Size and Position:" } else { "Strict Placement:" };
            ui.text(cx + 154.0 - Ui::text_width(action), 110.0, action, grey);
            let include = "Include Entities:";
            ui.text(cx + 154.0 - Ui::text_width(include), 150.0, include, grey);
        } else if mode == Mode::Data {
            ui.text(left, 110.0, "Custom Data Tag Name", grey);
        }
        let hint = match mode {
            Mode::Save => "Save Mode - Write to file",
            Mode::Load => "Load Mode - Load from file",
            Mode::Corner => "Corner Mode - Placement and size marker",
            Mode::Data => "Data Mode - Game logic marker",
        };
        ui.text(left, 174.0, hint, grey);
    }
}

/// The host keeps this target. Only the editor serial and form contents
/// travel back, so a guest cannot choose coordinates or another level.
#[derive(Clone, Copy)]
pub(super) struct Target {
    cell: IVec3,
    dimension: Dimension,
    serial: Serial,
}

pub(super) struct Request {
    pub target: Target,
    pub serial: u32,
    pub pending: Option<Value>,
}

impl Request {
    pub(super) fn new(game: &Game, cell: IVec3, serial: u32) -> Option<Self> {
        let target = Target { cell, serial: game.world.structure_serial(cell)?, dimension: game.dimension };
        let pending = Some(json!({
            "cell":cell.to_array(), "dimension":game.dimension.name(), "serial":serial,
            "settings":game.world.structure_block(cell)?.to_snbt()
        }));
        Some(Self { target, serial, pending })
    }

    pub(super) fn valid(
        &self,
        viewer: &voxelcraft::session::PlayerSession,
        world: &voxelcraft::world::World,
        dimension: Dimension,
    ) -> bool {
        viewer.can_use_game_master_blocks()
            && !viewer.vitals.is_dead()
            && viewer.sleeping.is_none()
            && viewer.can_keep_using_block(self.target.cell)
            && self.target.dimension == dimension
            && world.structure_serial(self.target.cell).is_some_and(|s| s.is(self.target.serial))
    }
}

pub(super) fn packet(serial: u32, action: Action, settings: &Entity) -> String {
    let action = match action {
        Action::Update => "update",
        Action::Load => "load",
        Action::Save => "save",
        Action::Scan => "scan",
    };
    json!({"serial":serial,"action":action,"settings":settings.to_snbt()}).to_string()
}

#[derive(Debug, PartialEq)]
pub(super) enum Answer {
    Cancel,
    Edit(Action, Entity),
}

pub(super) fn decode_packet(text: &str, serial: u32) -> Option<Answer> {
    if text.len() > voxelcraft::lan::MAX_STRUCTURE_EDIT {
        return None;
    }
    let packet: Value = serde_json::from_str(text).ok()?;
    if packet["serial"].as_u64()? != u64::from(serial) {
        return None;
    }
    let action = match packet["action"].as_str()? {
        "cancel" => return Some(Answer::Cancel),
        "update" => Action::Update,
        "load" => Action::Load,
        "save" => Action::Save,
        "scan" => Action::Scan,
        _ => return None,
    };
    let tag = nbt::parse_saved(packet["settings"].as_str()?, 4).ok()?;
    let data = tag.as_compound()?;
    let name = data.string("name")?;
    if name.encode_utf16().count() > TEXT_LIMIT
        || data.string("metadata")?.encode_utf16().count() > TEXT_LIMIT
        || !matches!(data.string("mode")?, "LOAD" | "SAVE" | "CORNER" | "DATA")
    {
        return None;
    }
    let mut edit = Entity::load(data);
    edit.name = name.to_owned();
    Some(Answer::Edit(action, edit))
}

impl Game {
    pub(super) fn structure_screen(&self, cell: IVec3, editor: Editor) -> Option<StructureEdit> {
        let allowed = match &editor {
            Editor::Local => game_master(self.host_level(), self.session.mode),
            Editor::Seat(name) => self.game_master_now(name),
        };
        if !allowed || self.lan.client.is_some() {
            return None;
        }
        let source = Source::Here(self.world.structure_serial(cell)?);
        Some(StructureEdit::new(editor, cell, self.dimension, source, self.world.structure_block(cell)?.clone()))
    }

    pub(super) fn open_structure_block(&mut self, p: IVec3) {
        if let Some(screen) = self.structure_screen(p, Editor::Local) {
            self.show_structure_editor(screen);
        }
    }

    pub(super) fn open_remote_structure(&mut self, data: &Value) -> Option<()> {
        let serial = u32::try_from(data["serial"].as_u64()?).ok()?;
        let p = IVec3::from_array(serde_json::from_value(data["cell"].clone()).ok()?);
        if p.as_i64vec3().abs().max_element() > 30_000_000 {
            return None;
        }
        let settings = Entity::from_snbt(data["settings"].as_str()?)?;
        if Dimension::from_name(data["dimension"].as_str()?)? != self.dimension {
            return None;
        }
        self.show_structure_editor(StructureEdit::new(
            Editor::Local,
            p,
            self.dimension,
            Source::Remote(serial),
            settings,
        ));
        Some(())
    }

    fn show_structure_editor(&mut self, screen: StructureEdit) {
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

    pub(super) fn apply_structure_edit(
        &mut self,
        player: Option<&str>,
        target: Target,
        action: Action,
        edit: Entity,
    ) -> Option<String> {
        if self.lan.client.is_some()
            || target.dimension != self.dimension
            || !self.world.structure_serial(target.cell)?.is(target.serial)
        {
            return None;
        }
        let permission = player.map_or_else(|| self.host_level(), |name| self.player_level(name));
        self.with_command_server(player, |server, index| {
            server.edit_structure(index, permission, target.dimension, target.cell, action, edit)
        })
        .flatten()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn structure_block_controller_uses_its_own_editor_keyboard_and_permissions() {
        use crate::app::pad_menu::Menu;
        use crate::world::block::Block;
        use glam::{DVec3, IVec2};
        use voxelcraft::rules::GameMode;

        let (mut game, root) = crate::app::server::tests::open_test_server("structure-pad");
        game.server = None;
        game.lan.profile = "Host".into();
        game.allow_commands = true;
        game.agents.cheats = true;
        game.virtual_pad("");
        let name = "Player2";
        let s = &mut game.agents.players.get_mut(name).unwrap().agent.session;
        s.set_mode(GameMode::Creative);
        s.player.pos = DVec3::new(8.5, 200., 8.5);
        (s.player.yaw, s.player.pitch) = (0., 0.);
        game.sync_operators();
        game.world.load_test_column(IVec2::ZERO, 64);
        let p = IVec3::new(11, 201, 8);
        game.world.set_block(p, Block::STRUCTURE_BLOCK);
        game.press_pad(false, true);
        game.drive_pads(0.05);
        assert!(matches!(game.pad_menu(name), Some(Menu::Screens)));
        assert!(!game.menu.is_open());
        let mut draft = game.structure_screen(p, Editor::Seat(name.into())).unwrap();
        game.modifiers = winit::keyboard::ModifiersState::SHIFT;
        for mode in [Mode::Corner, Mode::Data, Mode::Save, Mode::Load] {
            draft.activate(&mut game, Id::Mode);
            assert_eq!(draft.draft.mode, mode);
        }
        game.modifiers = Default::default();
        draft.activate(&mut game, Id::Name);
        assert!(matches!(game.pad_menu(name), Some(Menu::Keys { .. })));
        draft.field(Id::Name).unwrap().set("demo:seat");
        draft.activate(&mut game, Id::Cancel);
        assert!(game.world.structure_block(p).unwrap().name.is_empty());
        let mut draft = game.structure_screen(p, Editor::Seat(name.into())).unwrap();
        draft.field(Id::Name).unwrap().set("demo:seat");
        draft.activate(&mut game, Id::Strict);
        draft.activate(&mut game, Id::Done);
        let saved = game.world.structure_block(p).unwrap().clone();
        assert!(saved.strict);
        assert_eq!(saved.name, "demo:seat");
        let mut draft = game.structure_screen(p, Editor::Seat(name.into())).unwrap();
        game.agents.cheats = false;
        draft.field(Id::Name).unwrap().set("demo:denied");
        draft.activate(&mut game, Id::Done);
        assert_eq!(game.world.structure_block(p), Some(&saved));
        assert!(game.structure_screen(p, Editor::Seat(name.into())).is_none());
        drop(game);
        let _ = std::fs::remove_dir_all(root);
    }

    fn screen(mode: Mode) -> StructureEdit {
        StructureEdit::new(
            Editor::Local,
            IVec3::ZERO,
            Dimension::Overworld,
            Source::Remote(9),
            Entity { mode, name: "example:house".into(), metadata: "§c展".into(), ..Entity::default() },
        )
    }

    #[test]
    fn each_mode_shows_its_fields_and_only_alt_reaches_data() {
        let form = |s: &StructureEdit, id| s.layout((400., 300.)).into_iter().find(|w| w.id == id).map(|w| w.rect);
        let mut s = screen(Mode::Load);
        assert_eq!(s.initial_focus(), Some(Id::Name));
        assert_eq!(form(&s, Id::Name), Some([48., 40., 300., 20.]));
        assert_eq!(form(&s, Id::Seed), Some([128., 120., 80., 20.]));
        assert_eq!(form(&s, Id::Strict), Some([304., 120., 50., 20.]));
        assert_eq!(form(&s, Id::Mirror), Some([180., 185., 40., 20.]));
        assert_eq!(form(&s, Id::Turn(3)), Some([262., 185., 40., 20.]));
        assert_eq!(form(&s, Id::Scan), None);
        s.cycle_mode(false, false);
        assert_eq!(s.draft.mode, Mode::Corner);
        assert_eq!(form(&s, Id::Offset(1)), None);
        assert_eq!(form(&s, Id::Apply), None);
        s.cycle_mode(false, false);
        assert_eq!(s.draft.mode, Mode::Save);
        assert_eq!(form(&s, Id::Size(2)), Some([208., 120., 80., 20.]));
        assert_eq!(form(&s, Id::Scan), Some([304., 120., 50., 20.]));
        assert_eq!(form(&s, Id::Entities), Some([304., 160., 50., 20.]));
        assert_eq!(form(&s, Id::Mirror), None);
        s.cycle_mode(true, true);
        assert_eq!(s.draft.mode, Mode::Data);
        assert_eq!(s.initial_focus(), Some(Id::Metadata));
        assert_eq!(form(&s, Id::Metadata), Some([48., 120., 240., 20.]));
        assert_eq!(form(&s, Id::Name), None);
        assert_eq!(s.settings().metadata, "§c展");
        s.cycle_mode(false, false);
        assert_eq!(s.draft.mode, Mode::Load);
        let mut initial_data = screen(Mode::Data);
        initial_data.cycle_mode(false, false);
        assert_eq!(initial_data.draft.mode, Mode::Save);
    }

    #[test]
    fn draft_isolated_until_confirmed_and_wire_is_tied_to_the_open_editor() {
        let mut s = screen(Mode::Load);
        let old = s.draft.clone();
        s.field(Id::Size(0)).unwrap().set("-5");
        s.field(Id::Offset(1)).unwrap().set("bad");
        s.field(Id::Offset(2)).unwrap().set("99999999999999999999");
        s.field(Id::Integrity).unwrap().set("NaN");
        s.field(Id::Seed).unwrap().set(&i64::MIN.to_string());
        let settings = s.settings();
        assert_eq!(s.draft, old);
        assert_eq!(settings.offset, IVec3::ZERO);
        assert_eq!(settings.size.x, -5);
        assert_eq!(settings.seed, i64::MIN);
        assert_eq!(settings.integrity, 1.0);
        for action in [Action::Update, Action::Load, Action::Save, Action::Scan] {
            let text = packet(39, action, &settings);
            assert_eq!(decode_packet(&text, 40), None);
            let Answer::Edit(got, e) = decode_packet(&text, 39).unwrap() else { panic!("expected an edit") };
            assert_eq!(got, action);
            assert_eq!(e, Entity { size: IVec3::ZERO, ..settings.clone() });
        }
        for bad in ["", "null", r#"{"serial":39,"action":"load","settings":"{}"}"#] {
            assert!(decode_packet(bad, 39).is_none());
        }
        for metadata in ["a".repeat(TEXT_LIMIT + 1), "🏡".repeat(65)] {
            let text = packet(39, Action::Update, &Entity { metadata, ..settings.clone() });
            assert!(decode_packet(&text, 39).is_none());
        }
    }
}
