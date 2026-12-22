//! v1.14 Track 6: drawing a stack's tooltip. The lines are the library's
//! (`voxelcraft::content::tooltip`), so the inventory, every container and
//! workstation, the creative screen, a controller player's menu, dialogs
//! and chat all show the same ones.

use super::gui::style;
use super::hud::SlotRef;
use super::{Game, item_title};
use crate::inventory::Stack;
use crate::render::ui::{Ui, WHITE};
use voxelcraft::content::tooltip::{Viewer, lines};
use voxelcraft::session::PlayerSession as Session;
use voxelcraft::text::Text;

/// A tooltip's lines from the title down, each with its colour.
pub(super) type Lines = Vec<Text>;

/// `GuiGraphicsExtractor.tooltip`'s size for lines of text: ten pixels
/// each, and two more under the title when something follows it.
pub(super) fn size(lines: &[Text]) -> (f32, f32) {
    let w = lines.iter().map(Ui::styled_width).fold(0.0, f32::max);
    (w, if lines.len() > 1 { 10.0 * lines.len() as f32 } else { 8.0 })
}

/// `DefaultTooltipPositioner`: 12 right of and 12 above `at`, on its left
/// when it would leave the screen, and above the screen's bottom.
pub(super) fn beside(at: (f32, f32), screen: (f32, f32), w: f32, h: f32) -> (f32, f32) {
    let mut x = (at.0 + 12.0).floor();
    if x + w > screen.0 {
        x = (at.0 - 24.0 - w).max(4.0).floor();
    }
    let mut y = (at.1 - 12.0).floor();
    if y + h + 3.0 > screen.1 {
        y = (screen.1 - h - 3.0).floor();
    }
    (x, y)
}

/// The box and its lines with the text's corner at `(x, y)`.
pub(super) fn draw(ui: &mut Ui, lines: &[Text], (x, y): (f32, f32)) {
    let (w, h) = size(lines);
    style::tooltip_box(ui, x, y, w, h);
    let mut at = y;
    for (i, line) in lines.iter().enumerate() {
        ui.styled(x, at, line, WHITE);
        at += if i == 0 { 12.0 } else { 10.0 };
    }
}

impl Game {
    /// The tooltip `session`'s player sees on `stack`: the title, `front`
    /// (`CreativeModeInventoryScreen`'s tabs and tags), then the stack's own
    /// lines. `creative` is the creative screen's.
    pub(super) fn tooltip_lines(&self, stack: &Stack, creative: bool, session: &Session, front: Lines) -> Lines {
        let viewer = Viewer {
            creative,
            advanced: self.settings.advanced_tooltips,
            bases: Some(["attack_damage", "attack_speed"].map(|id| session.vitals.attribute_base(id))),
            map: stack.map_id.and_then(|id| self.world.maps.maps.get(&id)),
            peaceful: self.world.rules.difficulty == 0,
        };
        let mut out = vec![item_title(stack).in_color(stack.rarity().color())];
        out.extend(front);
        // A line's key binds are this player's keys.
        let key = |name: &str| self.settings.keys.key_name(name);
        let own = lines(stack, &viewer).into_iter();
        out.extend(own.map(|l| l.text.with_keys(key).in_color(l.colour)));
        out
    }

    /// A stack's tooltip at the mouse, or beside the keyboard's focus
    /// (v1.8 Track 5: also a chat `show_item` hover's, with no slot).
    pub(super) fn stack_tooltip(&self, ui: &mut Ui, stack: Stack, hovered: Option<SlotRef>) {
        let creative = self.inventory_open && self.shows_palette();
        // v1.10 Track 7: `tooltip_display`'s `hide_tooltip` leaves no
        // tooltip outside the creative screen (`ItemStack.getTooltipLines`).
        if voxelcraft::inventory::extra::hides_tooltip(&stack) && !creative {
            return;
        }
        let front = self.creative_front_lines(&stack, hovered);
        let mut lines = self.tooltip_lines(&stack, creative, &self.session, front);
        // v1.9 Track 6: Java 26.4's `JukeboxScreen`, the chest screen of a
        // chest over a jukebox, adds "Playing Next" to the disc the
        // playlist plays next.
        if self.playing_next(hovered) {
            let line = voxelcraft::resource_pack::lang::text("record.playingNext", "Playing Next");
            lines.push(Text::plain(line));
        }
        // v1.0 gap track 6: a bundle's contents (`ClientBundleTooltip`).
        if voxelcraft::content::bundle::is_bundle(stack.item) {
            let selected = hovered.and_then(|h| self.bundle_selected_at(h));
            return self.bundle_tooltip(ui, stack, selected, &lines);
        }
        let (w, h) = size(&lines);
        let at = self.tooltip_origin(ui, w, h);
        draw(ui, &lines, at);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `GuiGraphicsExtractor.tooltip` and `DefaultTooltipPositioner`.
    #[test]
    fn tooltips_are_sized_and_placed_as_java_does() {
        let line = Text::plain("Diamond sword");
        assert_eq!(size(std::slice::from_ref(&line)).1, 8.0);
        assert_eq!(size(&[line.clone(), line.clone(), line]).1, 30.0);
        assert_eq!(beside((100.0, 100.0), (400.0, 300.0), 60.0, 30.0), (112.0, 88.0));
        assert_eq!(beside((350.0, 100.0), (400.0, 300.0), 60.0, 30.0), (266.0, 88.0));
        assert_eq!(beside((100.0, 290.0), (400.0, 300.0), 60.0, 30.0), (112.0, 267.0));
        assert_eq!(beside((20.0, 100.0), (60.0, 300.0), 60.0, 30.0).0, 4.0);
    }
}
