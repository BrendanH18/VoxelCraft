//! v1.0 second gap round R15: the environment, workstation and redstone
//! sound events Java 26.3 plays that VoxelCraft left silent or stood in for
//! with a click or a place sound: bubble columns (`BubbleColumnBlock
//! .animateTick` and `BubbleColumnAmbientSoundHandler`), anvils (level
//! events 1029, 1030 and 1031), the enchanting table, grindstone and
//! smithing table (`ENCHANTMENT_TABLE_USE`, level events 1042 and 1044),
//! the stonecutter, loom and cartography table screens (`ui.*`), lecterns'
//! books (`ITEM_BOOK_PUT`, `ITEM_BOOK_PAGE_TURN`) and the lightning bolt's
//! impact (`LIGHTNING_BOLT_IMPACT`). The game draws these as original
//! procedural sounds (`audio::environment` in the client).

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Cue {
    BubbleUpwardsAmbient,
    BubbleUpwardsInside,
    WhirlpoolAmbient,
    WhirlpoolInside,
    AnvilUse,
    AnvilLand,
    AnvilDestroy,
    EnchantmentTableUse,
    GrindstoneUse,
    SmithingTableUse,
    StonecutterSelectRecipe,
    StonecutterTakeResult,
    LoomSelectPattern,
    LoomTakeResult,
    CartographyTakeResult,
    BookPut,
    BookPageTurn,
    LightningImpact,
    /// v1.0 second gap round R15c: level event 1502, a redstone torch
    /// burning out (`RedstoneTorchBlock.tick`).
    RedstoneTorchBurnout,
    /// v1.4 Track 3: toasts sliding in and out, and a challenge's
    /// (`Toast.Visibility`, `AdvancementToast.getSoundEvent`).
    ToastIn,
    ToastOut,
    ChallengeComplete,
}

impl Cue {
    pub const ALL: [Cue; 22] = [
        Cue::BubbleUpwardsAmbient,
        Cue::BubbleUpwardsInside,
        Cue::WhirlpoolAmbient,
        Cue::WhirlpoolInside,
        Cue::AnvilUse,
        Cue::AnvilLand,
        Cue::AnvilDestroy,
        Cue::EnchantmentTableUse,
        Cue::GrindstoneUse,
        Cue::SmithingTableUse,
        Cue::StonecutterSelectRecipe,
        Cue::StonecutterTakeResult,
        Cue::LoomSelectPattern,
        Cue::LoomTakeResult,
        Cue::CartographyTakeResult,
        Cue::BookPut,
        Cue::BookPageTurn,
        Cue::LightningImpact,
        Cue::RedstoneTorchBurnout,
        Cue::ToastIn,
        Cue::ToastOut,
        Cue::ChallengeComplete,
    ];

    /// The Java sound event.
    pub fn event(self) -> &'static str {
        match self {
            Cue::BubbleUpwardsAmbient => "block.bubble_column.upwards_ambient",
            Cue::BubbleUpwardsInside => "block.bubble_column.upwards_inside",
            Cue::WhirlpoolAmbient => "block.bubble_column.whirlpool_ambient",
            Cue::WhirlpoolInside => "block.bubble_column.whirlpool_inside",
            Cue::AnvilUse => "block.anvil.use",
            Cue::AnvilLand => "block.anvil.land",
            Cue::AnvilDestroy => "block.anvil.destroy",
            Cue::EnchantmentTableUse => "block.enchantment_table.use",
            Cue::GrindstoneUse => "block.grindstone.use",
            Cue::SmithingTableUse => "block.smithing_table.use",
            Cue::StonecutterSelectRecipe => "ui.stonecutter.select_recipe",
            Cue::StonecutterTakeResult => "ui.stonecutter.take_result",
            Cue::LoomSelectPattern => "ui.loom.select_pattern",
            Cue::LoomTakeResult => "ui.loom.take_result",
            Cue::CartographyTakeResult => "ui.cartography_table.take_result",
            Cue::BookPut => "item.book.put",
            Cue::BookPageTurn => "item.book.page_turn",
            Cue::LightningImpact => "entity.lightning_bolt.impact",
            Cue::RedstoneTorchBurnout => "block.redstone_torch.burnout",
            Cue::ToastIn => "ui.toast.in",
            Cue::ToastOut => "ui.toast.out",
            Cue::ChallengeComplete => "ui.toast.challenge_complete",
        }
    }

    /// Played by the client's screen with `SimpleSoundInstance.forUI` (the
    /// `UI` category, not positioned); the take sounds are the server's, at
    /// the block in `BLOCKS` (`StonecutterMenu`, `LoomMenu`,
    /// `CartographyTableMenu`).
    pub fn ui(self) -> bool {
        matches!(
            self,
            Cue::StonecutterSelectRecipe
                | Cue::LoomSelectPattern
                | Cue::ToastIn
                | Cue::ToastOut
                | Cue::ChallengeComplete
        )
    }
}

/// The volume and pitch range Java plays a cue at: the level events
/// (`LevelEventHandler`: 1029 anvil destroyed, 1030 used, 1031 landed at
/// 0.3, 1042 grindstone, 1043 page turn, 1044 smithing table) at pitch
/// `0.9 + 0.1 * nextFloat`, the enchanting table likewise
/// (`EnchantmentMenu.clickMenuButton`), the bolt's impact at volume 2 and
/// pitch `0.5 + 0.2 * nextFloat` (`LightningBolt.tick`), the bubble
/// columns' ambience at `0.2 + 0.2 * nextFloat` and `0.9 + 0.15 *
/// nextFloat`, and everything else at 1 and 1.
pub fn volume_pitch(cue: Cue) -> (f32, (f32, f32)) {
    match cue {
        Cue::AnvilLand => (0.3, (0.9, 1.0)),
        Cue::AnvilUse
        | Cue::AnvilDestroy
        | Cue::GrindstoneUse
        | Cue::SmithingTableUse
        | Cue::EnchantmentTableUse
        | Cue::BookPageTurn => (1.0, (0.9, 1.0)),
        Cue::LightningImpact => (2.0, (0.5, 0.7)),
        // Level event 1502: volume 0.5, pitch `2.6 + (nextFloat -
        // nextFloat) * 0.8`, which `SoundEngine.calculatePitch` clamps to
        // 2 except below its 3% tail.
        Cue::RedstoneTorchBurnout => (0.5, (2.0, 2.0)),
        // `0.2 + 0.2 * nextFloat` volume (its mean here), `0.9 + 0.15 *
        // nextFloat` pitch.
        Cue::BubbleUpwardsAmbient | Cue::WhirlpoolAmbient => (0.3, (0.9, 1.05)),
        _ => (1.0, (1.0, 1.0)),
    }
}
