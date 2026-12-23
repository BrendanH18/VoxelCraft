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
use voxelcraft::text::{Text, wrap};

/// A tooltip's lines from the title down, each with its colour.
pub(super) type Lines = Vec<Text>;

/// `Tooltip.MAX_WIDTH`.
const MAX_WIDTH: i32 = 170;

/// `Tooltip.splitTooltip` for one of the lines it joins: a line with nothing
/// on it stays one.
pub(super) fn split(line: Text) -> Lines {
    if line.as_str().is_empty() { vec![line] } else { wrap(&line, MAX_WIDTH) }
}

/// A tooltip as it is drawn: its lines, and how many of them the title
/// takes (`linesBeforeExtraSpace`), which have a gap under them.
pub(super) struct Tip {
    pub lines: Lines,
    pub title: usize,
}

impl Tip {
    /// `Tooltip.createForItem`: the title and what follows it, both wrapped
    /// unless the stack's `tooltip_display` has `split_lines` off.
    pub fn of_item(stack: &Stack, lines: Lines) -> Self {
        if stack.extra.is_some_and(|e| e.tooltip_display.as_ref().is_some_and(|t| t.whole_lines)) {
            return Self { lines, title: 1 };
        }
        let mut lines = lines.into_iter();
        let mut out = lines.next().map(split).unwrap_or_default();
        let title = out.len();
        out.extend(lines.flat_map(split));
        Self { lines: out, title }
    }

    /// The gap under the title, when something follows it.
    fn gap(&self) -> f32 {
        if (1..self.lines.len()).contains(&self.title) { 2.0 } else { 0.0 }
    }

    /// `GuiGraphicsExtractor.tooltip`'s size: ten pixels a line.
    pub fn size(&self) -> (f32, f32) {
        let w = self.lines.iter().map(Ui::styled_width).fold(0.0, f32::max);
        (w, 10.0 * self.lines.len() as f32 - 2.0 + self.gap())
    }

    /// The box and its lines with the text's corner at `(x, y)`.
    pub fn draw(&self, ui: &mut Ui, (x, y): (f32, f32)) {
        let (w, h) = self.size();
        style::tooltip_box(ui, x, y, w, h);
        for (i, line) in self.lines.iter().enumerate() {
            let gap = if i < self.title { 0.0 } else { self.gap() };
            ui.styled(x, y + 10.0 * i as f32 + gap, line, WHITE);
        }
    }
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

    /// A stack's tooltip at the mouse, or beside the keyboard's focus.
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
        self.draw_item_tip(ui, stack, hovered, &Tip::of_item(&stack, lines));
    }

    /// v1.8 Track 5: the tooltip of a chat `show_item` hover, whose lines
    /// aren't wrapped (`GuiGraphicsExtractor.componentHoverEffect`).
    pub(super) fn chat_item_tooltip(&self, ui: &mut Ui, stack: Stack) {
        if !voxelcraft::inventory::extra::hides_tooltip(&stack) {
            let lines = self.tooltip_lines(&stack, false, &self.session, Vec::new());
            self.draw_item_tip(ui, stack, None, &Tip { lines, title: 1 });
        }
    }

    /// The tooltip of an item the recipe book shows, a recipe's button or a
    /// ghost (`RecipeButton.createTooltip`, `GhostSlots.getTooltip`), with
    /// `more` after the item's own lines.
    pub(super) fn recipe_tooltip(&self, ui: &mut Ui, stack: Stack, more: Option<&str>) {
        let tip = self.recipe_tip(&stack, more);
        if !tip.lines.is_empty() {
            self.draw_item_tip(ui, stack, None, &tip);
        }
    }

    fn recipe_tip(&self, stack: &Stack, more: Option<&str>) -> Tip {
        let hidden = voxelcraft::inventory::extra::hides_tooltip(stack);
        let mut lines = if hidden { Vec::new() } else { self.tooltip_lines(stack, false, &self.session, Vec::new()) };
        lines.extend(more.map(Text::plain));
        Tip::of_item(stack, lines)
    }

    fn draw_item_tip(&self, ui: &mut Ui, stack: Stack, hovered: Option<SlotRef>, tip: &Tip) {
        // v1.0 gap track 6: a bundle's contents (`ClientBundleTooltip`).
        if voxelcraft::content::bundle::is_bundle(stack.item) {
            let selected = hovered.and_then(|h| self.bundle_selected_at(h));
            return self.bundle_tooltip(ui, stack, selected, tip);
        }
        let (w, h) = tip.size();
        let at = self.tooltip_origin(ui, w, h);
        tip.draw(ui, at);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `GuiGraphicsExtractor.tooltip` and `DefaultTooltipPositioner`.
    #[test]
    fn tooltips_are_sized_and_placed_as_java_does() {
        let line = Text::plain("Diamond sword");
        let tall = |lines: usize, title| Tip { lines: vec![line.clone(); lines], title }.size().1;
        assert_eq!((tall(1, 1), tall(3, 1), tall(3, 2)), (8.0, 30.0, 30.0));
        // Only a title with something under it has a gap.
        assert_eq!((tall(2, 2), tall(3, 0)), (18.0, 28.0));
        assert_eq!(beside((100.0, 100.0), (400.0, 300.0), 60.0, 30.0), (112.0, 88.0));
        assert_eq!(beside((350.0, 100.0), (400.0, 300.0), 60.0, 30.0), (266.0, 88.0));
        assert_eq!(beside((100.0, 290.0), (400.0, 300.0), 60.0, 30.0), (112.0, 267.0));
        assert_eq!(beside((20.0, 100.0), (60.0, 300.0), 60.0, 30.0).0, 4.0);
    }

    /// `Tooltip.toCharSequence`: an item's title and its other lines wrap at
    /// 170 pixels, a blank line stays, and the gap comes under the whole
    /// title; with `split_lines` off nothing wraps.
    #[test]
    fn long_item_tooltips_wrap_as_java_wraps_them() {
        use voxelcraft::agent::item_argument::parse;
        let title = "The quick brown fox jumps over the lazy dog";
        let lines = || vec![Text::plain(title), Text::plain(""), Text::plain("Sharp")];
        assert!(Ui::text_width(title) > 170.0);
        let shown = |stack: &str| {
            let tip = Tip::of_item(&parse(stack).unwrap(), lines());
            assert_eq!(tip.size().1, 10.0 * tip.lines.len() as f32);
            (tip.lines.iter().map(|l| l.as_str().to_owned()).collect::<Vec<_>>(), tip.title)
        };
        let (wrapped, rows) = shown("stick");
        assert_eq!((rows, wrapped.len()), (2, 4));
        assert_eq!(wrapped[..2].join(" "), title);
        assert!(wrapped.iter().all(|l| Ui::text_width(l) <= 170.0));
        assert_eq!(wrapped[2..], ["", "Sharp"]);
        let (whole, rows) = shown("stick[tooltip_display={split_lines:false}]");
        assert_eq!((whole, rows), (vec![title.to_owned(), String::new(), "Sharp".to_owned()], 1));
    }

    /// `RecipeButton.createTooltip` and `GhostSlots.getTooltip`: the whole
    /// tooltip of what a recipe makes or needs, and the button's own line.
    #[test]
    fn recipes_show_whole_tooltips() {
        use crate::app::recipe_book::Hint;
        use crate::app::server::tests::start_test_server;
        use crate::item::Item;
        use voxelcraft::crafting::book::{MORE_RECIPES, RecipeId};
        let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target/test-servers")
            .join(format!("recipe-tips-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut game = start_test_server(&dir);
        let sword = voxelcraft::agent::item_argument::parse("iron_sword").unwrap();
        let words = |tip: Tip| tip.lines.iter().map(|l| l.words().into_owned()).collect::<Vec<_>>();
        let own = ["Iron sword", "", "When in Main Hand:", " 6 Attack Damage", " 1.6 Attack Speed"];
        assert_eq!(words(game.recipe_tip(&sword, None)), own);
        let many = words(game.recipe_tip(&sword, Some(MORE_RECIPES)));
        assert_eq!(many[..5], own);
        assert_eq!(many[5..], ["Right-Click for More"]);

        // The ghosts of a stick's recipe on the inventory's grid.
        game.server = None;
        game.inventory_open = true;
        game.recipe_book.ghost = RecipeId::from_builtin_name("stick");
        let ghost = |slot| match game.ghost_tooltip(Some(slot)) {
            Some(Hint::Item(stack, None)) => Some(stack.item),
            _ => None,
        };
        assert_eq!(ghost(SlotRef::CraftResult), Some(Item::STICK));
        assert!(ghost(SlotRef::Craft(0)).is_some_and(|i| i.name().contains("planks")));
        drop(game);
        let _ = std::fs::remove_dir_all(dir);
    }
}
