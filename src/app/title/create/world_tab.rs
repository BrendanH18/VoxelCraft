//! Create New World's World tab (`CreateWorldScreen.WorldTab` over
//! `WorldCreationUiState`): World Type with its Customize button, the seed,
//! Generate Structures and Bonus Chest.
//!
//! The choices are kept as the player made them. What Debug Mode and Hardcore
//! switch off is worked out where they are read ([`WorldTab::options`]), so
//! an earlier choice is back when the type or the mode changes again.

use std::cell::RefCell;
use std::rc::Rc;

use super::{Id, tr};
use crate::app::gui::{BUTTON_H, GREY, TextField, Widget, on_off, style};
use crate::render::ui::{Ui, WHITE};
use crate::world::world_type::{WorldKind, WorldOptions};

const SEED_MAX: usize = 32;
/// Java's grid: two 150-pixel columns 10 apart.
const W: f32 = 310.0;
/// `SwitchGrid`'s buttons, at the right of their rows.
const SWITCH_W: f32 = 44.0;
/// The two switches' rows.
const ROWS: [f32; 2] = [73.0, 97.0];
pub(super) const HEIGHT: f32 = 97.0 + BUTTON_H;

/// The world presets World Type goes through, in Java's order
/// (`WorldPresetTags.NORMAL`). Debug Mode is offered with Alt held alone
/// (`EXTENDED`).
const TYPES: [&str; 6] =
    ["normal", "flat", "large_biomes", "amplified", "single_biome_surface", "debug_all_block_states"];
const EVERYDAY: usize = TYPES.len() - 1;

/// `CycleButton.cycleValue`: the type `by` steps from `now`, as its preset
/// has it.
fn turned(now: &WorldKind, by: i32, alt: bool) -> WorldKind {
    let at = TYPES.iter().position(|id| *id == now.preset_name()).unwrap_or(0) as i32;
    let offered = if alt { TYPES.len() } else { EVERYDAY };
    WorldKind::preset(TYPES[(at + by).rem_euclid(offered as i32) as usize]).expect("a preset of the game's")
}

/// `generator.minecraft.*`.
fn type_name(kind: &WorldKind) -> String {
    let english = match kind {
        WorldKind::Default => "Default",
        WorldKind::Flat(_) => "Superflat",
        WorldKind::LargeBiomes => "Large Biomes",
        WorldKind::Amplified => "AMPLIFIED",
        WorldKind::SingleBiome(_) => "Single Biome",
        WorldKind::Debug => "Debug Mode",
    };
    tr(&format!("generator.minecraft.{}", kind.preset_name()), english)
}

pub(super) struct WorldTab {
    /// Shared with the screens Customize opens.
    pub options: Rc<RefCell<WorldOptions>>,
    pub bonus_chest: bool,
    pub seed: TextField,
}

impl WorldTab {
    pub fn new(options: WorldOptions, bonus_chest: bool, seed: &str) -> Self {
        Self {
            options: Rc::new(RefCell::new(options)),
            bonus_chest,
            seed: TextField::with_text(seed, SEED_MAX)
                .hint(tr("selectWorld.seedInfo", "Leave blank for a random seed")),
        }
    }

    pub fn is_debug(&self) -> bool {
        self.options.borrow().kind == WorldKind::Debug
    }

    /// `isBonusChest` and `isGenerateStructures`: no chest in Hardcore, and
    /// neither in a Debug world.
    pub fn options(&self, hardcore: bool) -> (WorldOptions, bool) {
        let debug = self.is_debug();
        let mut options = self.options.borrow().clone();
        options.structures &= !debug;
        (options, self.bonus_chest && !debug && !hardcore)
    }

    /// The next type, or the one before.
    pub fn turn(&mut self, by: i32, alt: bool) {
        let mut options = self.options.borrow_mut();
        options.kind = turned(&options.kind, by, alt);
    }

    pub fn widgets(&self, cx: f32, top: f32, hardcore: bool) -> Vec<Widget<Id>> {
        let left = cx - W / 2.0;
        let (options, chest) = self.options(hardcore);
        let debug = self.is_debug();
        let label = format!("{}: {}", tr("selectWorld.mapType", "World Type"), type_name(&options.kind));
        let mut kind = Widget::button(Id::WorldType, [left, top, 150.0, BUTTON_H], label).option();
        if options.kind == WorldKind::Amplified {
            kind = kind
                .tooltip(tr("generator.minecraft.amplified.info", "Notice: Just for fun! Requires a beefy computer."));
        }
        let customizable = matches!(options.kind, WorldKind::Flat(_) | WorldKind::SingleBiome(_));
        let switch = |id, y: f32, on| {
            Widget::button(id, [left + W - SWITCH_W, top + y, SWITCH_W, BUTTON_H], on_off(on)).enabled(!debug)
        };
        vec![
            kind,
            Widget::button(
                Id::Customize,
                [left + 160.0, top, 150.0, BUTTON_H],
                tr("selectWorld.customizeType", "Customize"),
            )
            .enabled(customizable),
            Widget::field(Id::Seed, [cx - 154.0, top + 41.0, 308.0, BUTTON_H]),
            switch(Id::Structures, ROWS[0], options.structures)
                .tooltip(tr("selectWorld.mapFeatures.info", "Villages, Shipwrecks, etc.")),
            switch(Id::BonusChest, ROWS[1], chest).enabled(!debug && !hardcore),
        ]
    }

    pub fn draw(&self, ui: &mut Ui, cx: f32, top: f32, hardcore: bool) {
        ui.text(cx - 153.0, top + 28.0, &tr("selectWorld.enterSeed", "Seed for the world generator"), GREY);
        let debug = self.is_debug();
        for (y, name, on) in [
            (ROWS[0], tr("selectWorld.mapFeatures", "Generate Structures"), !debug),
            (ROWS[1], tr("selectWorld.bonusItems", "Bonus Chest"), !debug && !hardcore),
        ] {
            let colour = if on { WHITE } else { style::srgb(style::token::DISABLED_TEXT) };
            ui.text(cx - 153.0, top + y + 6.0, &name, colour);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::world_type::{BiomeName, FlatSettings};

    /// `CreateWorldScreen.WorldTab`'s button over the tags `normal` and
    /// `extended` of Java 26.4.1's data (`world_types.json`, `world_presets`),
    /// and `AbstractCycleButton.cycleValue`'s way through them.
    #[test]
    fn world_types_turn_as_javas() {
        let around = |from: WorldKind, by: i32, alt: bool, steps: usize| -> Vec<String> {
            let mut kind = from;
            (0..steps)
                .map(|_| {
                    kind = turned(&kind, by, alt);
                    type_name(&kind)
                })
                .collect()
        };
        let forwards = ["Superflat", "Large Biomes", "AMPLIFIED", "Single Biome", "Default"];
        assert_eq!(around(WorldKind::Default, 1, false, 5), forwards);
        let backwards = ["Single Biome", "AMPLIFIED", "Large Biomes", "Superflat", "Default"];
        assert_eq!(around(WorldKind::Default, -1, false, 5), backwards);
        assert_eq!(around(WorldKind::Default, -1, true, 2), ["Debug Mode", "Single Biome"]);
        assert_eq!(around(WorldKind::preset("single_biome_surface").unwrap(), 1, true, 2), ["Debug Mode", "Default"]);
        // Debug Mode is the sixth of the longer list, and the button counts on
        // from there in the shorter one.
        assert_eq!(around(WorldKind::Debug, 1, false, 1), ["Superflat"]);
        assert_eq!(around(WorldKind::Debug, -1, false, 1), ["Single Biome"]);
        // Each type comes as its preset has it.
        assert_eq!(turned(&WorldKind::Default, 1, false), WorldKind::Flat(FlatSettings::default()));
        assert_eq!(turned(&WorldKind::Default, -1, false), WorldKind::SingleBiome(BiomeName::PLAINS));
    }
}
