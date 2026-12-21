//! Java's sign edit screen (`AbstractSignEditScreen`, `SignEditScreen` and
//! `HangingSignEditScreen`) on the menu toolkit: four lines on the sign's
//! board, each as wide as the sign allows (90 font pixels, 60 on hanging
//! signs), and Done. Up and Down move between lines, and so does Enter
//! (from the last line back to the first); Done or Escape keeps the text, as
//! Java's `onClose` sends it. It doesn't pause an unshared world.

use glam::IVec3;
use voxelcraft::color::DyeColor;

use super::Game;
use super::gui::{BUTTON_H, Screen, Size, Step, TextField, Widget};
use crate::render::ui::{Ui, WHITE};
use crate::world::wood::entities::MAX_LINE_CHARS;
use crate::world::wood::signs::{Sign, sign};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum SignId {
    Line(usize),
    Done,
}

pub(super) struct SignEdit {
    cell: IVec3,
    front: bool,
    /// The host's request that opened this guest screen.
    serial: Option<u32>,
    hanging: bool,
    /// v1.0 R17b: a wall sign shows only the board (`displayedHeight` 12),
    /// a standing one its post too (26).
    wall: bool,
    /// The board's texture: the wood's sign texture (v1.0 second gap
    /// round R6b; on the 32 × 32 page since v1.1 Track 7,
    /// `content::big_art::sign_layer`).
    board: u16,
    lines: [TextField; 4],
}

impl SignEdit {
    /// The board's text width in font pixels (`getMaxTextLineWidth`).
    fn max_width(&self) -> f32 {
        if self.hanging { 60.0 } else { 90.0 }
    }

    /// v1.0 R17b: `AbstractSignEditScreen.extractSign`'s centre height
    /// (`getSignYOffset`: 90, or 125 for hanging signs) and line spacing
    /// (`getTextLineHeight`: 10, 9 hanging).
    fn centre_y(&self) -> f32 {
        if self.hanging { 125.0 } else { 90.0 }
    }

    fn line_height(&self) -> f32 {
        if self.hanging { 9.0 } else { 10.0 }
    }

    /// The top of line `i`: `i * lineHeight - 2 * lineHeight` from the
    /// centre, scaled by the text scale (0.9765628 on standing and wall
    /// signs).
    fn line_y(&self, i: usize) -> f32 {
        let scale = if self.hanging { 1.0 } else { 0.976_562_8 };
        (self.centre_y() + (i as f32 - 2.0) * self.line_height() * scale).round()
    }

    /// The lines as typed, cut to the sign's width.
    fn text(&self) -> [String; 4] {
        std::array::from_fn(|i| self.lines[i].text().to_string())
    }
}

impl Screen<Game> for SignEdit {
    type Id = SignId;

    fn title(&self, _: &Game) -> String {
        if self.hanging { "Edit Hanging Sign Message".into() } else { "Edit Sign Message".into() }
    }

    /// `AbstractSignEditScreen`: the title centred at y 40.
    fn title_y(&self, _: Size, _: f32) -> f32 {
        40.0
    }

    fn widgets(&self, _: &Game, (sw, sh): Size) -> Vec<Widget<SignId>> {
        let cx = (sw / 2.0).floor();
        let w = self.max_width() + 8.0;
        // v1.0 R17b: each line on the board where Java draws it.
        let mut out: Vec<Widget<SignId>> = (0..4)
            .map(|i| {
                Widget::field(SignId::Line(i), [cx - (w / 2.0).floor(), self.line_y(i), w, self.line_height() - 1.0])
            })
            .collect();
        // Java: Done at (width / 2 - 100, height / 4 + 144).
        let y = ((sh / 4.0 + 144.0).min(sh - BUTTON_H - 8.0)).floor();
        out.push(Widget::button(SignId::Done, [cx - 100.0, y, 200.0, BUTTON_H], "Done"));
        out
    }

    fn activate(&mut self, game: &mut Game, id: SignId) -> Step<Game> {
        match id {
            SignId::Done => {
                game.finish_sign_edit(self);
                Step::Close
            }
            SignId::Line(_) => Step::Stay,
        }
    }

    fn back(&mut self, game: &mut Game) -> Step<Game> {
        game.finish_sign_edit(self);
        Step::Close
    }

    fn field(&mut self, id: SignId) -> Option<&mut TextField> {
        match id {
            SignId::Line(i) => self.lines.get_mut(i),
            SignId::Done => None,
        }
    }

    fn field_ref(&self, id: SignId) -> Option<&TextField> {
        match id {
            SignId::Line(i) => self.lines.get(i),
            SignId::Done => None,
        }
    }

    /// `AbstractSignEditScreen.keyPressed`: Enter moves to the next line,
    /// from the last back to the first (`line + 1 & 3`).
    fn enter_focus(&self, id: SignId) -> Option<SignId> {
        match id {
            SignId::Line(i) => Some(SignId::Line((i + 1) & 3)),
            SignId::Done => None,
        }
    }

    fn initial_focus(&self) -> Option<SignId> {
        Some(SignId::Line(0))
    }

    /// v1.0 gap Track 8c: `AbstractSignEditScreen.isPauseScreen` is false,
    /// so a Nether portal closes it, keeping the text; and (Track 8d) an
    /// unshared world goes on while it is open.
    fn pauses(&self) -> bool {
        false
    }

    /// The screen closes if the sign goes. (Each line refuses typing past
    /// the sign's width, as Java's `TextFieldHelper` does, but keeps a
    /// wider line it was opened with.)
    fn tick(&mut self, game: &mut Game) -> Step<Game> {
        let open = match self.serial {
            // Movement on a guest can be predicted. The server checks
            // reach and revokes the serial when the editor is no longer
            // valid. A local prediction must not strand a remote editor.
            Some(serial) => game.lan.client.is_some() && game.lan.sign_serial == Some(serial),
            None => {
                game.session.can_keep_editing_sign(self.cell)
                    && game.world.editing_sign(game.session.id, self.cell, self.front)
                    && game.world.sign_at(self.cell).is_some_and(|(_, e)| !e.waxed && e.side(self.front).editable())
            }
        };
        if !open {
            return Step::Close;
        }
        Step::Stay
    }

    /// v1.0 R17b: `extractSignBackground`: the sign at Java's size and
    /// place, drawn with its wood's sign texture at the sign texture's density.
    /// A standing or wall sign (`SignEditScreen`) is 24 x 12 texels scaled
    /// 3.9 times, its top 50.7 pixels above y 117, with the 2-texel post 14
    /// texels long below a standing sign's board; a hanging sign
    /// (`HangingSignEditScreen`) is 16 x 16 texels scaled 4.5 times around
    /// y 112.
    fn background(&self, _: &Game, ui: &mut Ui, size: Size) {
        self.background_parts(ui, size);
    }
}

impl SignEdit {
    /// [`Screen::background`] without the game: the veil and the sign.
    fn background_parts(&self, ui: &mut Ui, (sw, sh): Size) {
        ui.rect(0.0, 0.0, sw, sh, [0.0, 0.0, 0.0, 0.45]);
        let cx = sw / 2.0;
        // v1.0 second gap round R6b: Java's `gui/signs/<wood>` and
        // `gui/hanging_signs/<wood>` show the wood's own sign: here its
        // block texture's regions (the board's front, the post, the chains)
        // at the GUI texture's size.
        let quad = |ui: &mut Ui, x: f32, y: f32, texels: (f32, f32), k: f32, uv: [f32; 4]| {
            let (w, h) = (texels.0 * k, texels.1 * k);
            let [u0, v0, u1, v1] = uv.map(|c| c / 16.0);
            ui.quad(
                [[x, y], [x + w, y], [x + w, y + h], [x, y + h]],
                [[u0, v0], [u1, v0], [u1, v1], [u0, v1]],
                f32::from(self.board),
                WHITE,
            );
        };
        if self.hanging {
            let (x, y, k) = (cx - 36.0, 125.0 - 13.0 - 36.0, 4.5);
            quad(ui, x, y, (16.0, 6.0), k, [10.0, 0.0, 16.0, 3.0]);
            quad(ui, x, y + 6.0 * k, (16.0, 10.0), k, [1.0, 8.0, 8.0, 13.0]);
            return;
        }
        let top = 90.0 + 27.0 - 13.0 * 3.9;
        quad(ui, cx - 12.0 * 3.9, top, (24.0, 12.0), 3.9, [0.0, 1.0, 12.0, 7.0]);
        if !self.wall {
            quad(ui, cx - 3.9, top + 12.0 * 3.9, (2.0, 14.0), 3.9, [14.0, 0.0, 15.0, 7.0]);
        }
    }
}

impl SignEdit {
    /// Only the display data for the granted side is needed. The guest
    /// may still be missing the chunk or the optional wood snapshot.
    pub(super) fn from_lan(serial: u32, edit: &serde_json::Value) -> Option<Self> {
        let cell = IVec3::from_array(serde_json::from_value(edit["pos"].clone()).ok()?);
        let front = edit["front"].as_bool()?;
        let block = crate::world::block::Block(u16::try_from(edit["block"].as_u64()?).ok()?);
        let color = *DyeColor::ALL.get(usize::try_from(edit["color"].as_u64()?).ok()?)?;
        let lines: [String; 4] = serde_json::from_value(edit["lines"].clone()).ok()?;
        if lines.iter().any(|s| s.encode_utf16().count() > MAX_LINE_CHARS) {
            return None;
        }
        Some(Self::new(cell, front, Some(serial), sign(block)?, color, &lines))
    }

    fn new(cell: IVec3, front: bool, serial: Option<u32>, sign: Sign, color: DyeColor, text: &[String; 4]) -> Self {
        // v1.0 R17b: the board in the wood's sign texture (R6b), the text
        // in the side's dye colour (`DyeColor.getTextColor`).
        let board = voxelcraft::content::big_art::sign_layer(sign.kind as u8, sign.hanging());
        let colour = crate::world::wood::entities::text_color(color).map(|c| f32::from(c) / 255.0);
        let colour = [colour[0], colour[1], colour[2], 1.0];
        let width = sign.max_line_width() as i32;
        // v1.0 R17c: `SignEditScreen.TEXT_SCALE` (a hanging sign's is 1).
        let scale = if sign.hanging() { 1.0 } else { 0.976_562_8 };
        let lines = std::array::from_fn(|i| {
            TextField::with_text(&text[i], MAX_LINE_CHARS).max_width(width).on_sign(colour).sign_scale(scale)
        });
        let wall = matches!(sign.mount, crate::world::wood::signs::Mount::Wall { .. });
        Self { cell, front, serial, hanging: sign.hanging(), wall, board, lines }
    }
}

impl Game {
    /// Java's `openTextEdit` for the host or scripted editor.
    pub(super) fn open_sign_editor(&mut self, cell: IVec3, front: bool) {
        if self.lan.client.is_some() || !self.session.open_sign_for_edit(&mut self.world, cell, front) {
            return;
        }
        let Some((sign, entity)) = self.world.sign_at(cell) else { return };
        let side = entity.side(front);
        self.show_sign_editor(SignEdit::new(cell, front, None, sign, side.color, &side.lines));
    }

    pub(super) fn show_sign_editor(&mut self, editor: SignEdit) {
        if self.inventory_open {
            self.toggle_inventory();
        }
        self.menu.close();
        self.menu.open(editor);
        self.set_grab(false);
        self.keys.clear();
        self.body.left_held = false;
        self.body.right_held = false;
        self.body.actions.reset();
        self.session.cancel_mining();
        self.session.cancel_consumption();
    }

    /// The edit screen closed: the text goes to the sign through the
    /// shared session rule (reach and build checks).
    fn finish_sign_edit(&mut self, editor: &SignEdit) {
        let (cell, front, lines) = (editor.cell, editor.front, editor.text());
        if let Some(serial) = editor.serial {
            self.lan_send(voxelcraft::lan::Packet::SignUpdate { serial, lines });
            return;
        }
        if let Err(e) = self.session.edit_sign(&mut self.world, cell, front, lines) {
            log::info!("sign edit at {cell} not applied: {e}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn editor(hanging: bool, wall: bool) -> SignEdit {
        let lines = std::array::from_fn(|_| TextField::with_text("Hi", MAX_LINE_CHARS).on_sign(WHITE));
        SignEdit { cell: IVec3::ZERO, front: true, serial: None, hanging, wall, board: 0, lines }
    }

    /// v1.0 R17b: the lines sit where `extractSignText` puts them: around
    /// y 90 at 10 pixels scaled by 0.9765628 on standing and wall signs,
    /// around y 125 at 9 on hanging signs.
    #[test]
    fn sign_lines_sit_where_java_draws_them() {
        let standing = editor(false, false);
        assert_eq!((0..4).map(|i| standing.line_y(i)).collect::<Vec<_>>(), [70.0, 80.0, 90.0, 100.0]);
        let hanging = editor(true, false);
        assert_eq!((0..4).map(|i| hanging.line_y(i)).collect::<Vec<_>>(), [107.0, 116.0, 125.0, 134.0]);
        // The board: a standing sign's post adds a quad a wall sign hasn't.
        let quads = |e: &SignEdit| {
            let mut ui = Ui::with_scale(400.0, 300.0, 1.0);
            let before = ui.verts.len();
            let size = (400.0, 300.0);
            // The veil, then the board.
            e.background_parts(&mut ui, size);
            (ui.verts.len() - before) / 6
        };
        assert_eq!(quads(&standing), quads(&editor(false, true)) + 1);
    }
}
