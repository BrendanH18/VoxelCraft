//! Heads-up display: crosshair, hotbar, item name popup and the F3 debug
//! screen and optional FPS counter.

use std::time::Instant;

use crate::inventory::{HOTBAR_SLOTS, Stack};
use crate::item::{ArmorMaterial, ArmorPiece, Item};
use crate::render::ui::{Color, Ui, UiVertex, WHITE};
use crate::simulation::effects::{self, Effects};
use crate::simulation::experience::Experience;
use crate::world::block::tex;

use super::gui::style::{self, token};
use super::recipe_book::Rect;
use super::survival::{self, AIR_BUBBLES, MAX_AIR};
use super::{Container, Game, GameMode};
use voxelcraft::text::Text;

/// A clickable slot on the inventory screen.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum SlotRef {
    Inventory(usize),
    /// A filled creative cell (v0.18 Track 4: the stack, components and all).
    Palette(Stack),
    /// An empty creative cell: a click there drops the held stack
    /// (`CreativeModeInventoryScreen.slotClicked`).
    PaletteEmpty,
    /// The Survival Inventory tab's Destroy Item slot.
    Destroy,
    /// Crafting grid cell (row-major in the grid's own size).
    Craft(usize),
    CraftResult,
    FurnaceInput,
    FurnaceFuel,
    FurnaceOutput,
    /// Chest slot (row-major).
    Chest(usize),
    /// Brewing stand bottle (left, middle, right), ingredient and fuel.
    BrewBottle(usize),
    BrewIngredient,
    BrewFuel,
    /// The enchanting table's item and lapis slots, and its three offers.
    EnchantItem,
    EnchantLapis,
    EnchantOffer(usize),
    /// The anvil's two inputs and its result.
    AnvilLeft,
    AnvilRight,
    AnvilResult,
    /// Smithing template, base, addition and transform result.
    SmithTemplate,
    SmithBase,
    SmithAddition,
    SmithResult,
    /// An offer button of the merchant screen, by its index in the offer
    /// array (pressing it selects the offer).
    Trade(usize),
    /// v1.0 R17c: the merchant's two payment slots and its result
    /// (`MerchantMenu`'s slots 0, 1 and 2).
    TradePay(usize),
    TradeResult,
    /// v0.15 Track B: the stonecutter's input, result and recipe buttons.
    CutInput,
    CutResult,
    CutRecipe(usize),
    /// The loom's banner, dye and pattern slots, result and pattern buttons.
    LoomBanner,
    LoomDye,
    LoomPattern,
    LoomResult,
    LoomChoice(usize),
    /// The cartography table's map and additional slots and result.
    MapInput,
    MapExtra,
    MapResult,
    /// v0.16 Track C: the beacon's payment slot, its power buttons (five
    /// primaries, Regeneration, the primary's level II), Done and Cancel.
    BeaconPayment,
    BeaconPower(u8),
    BeaconDone,
    BeaconCancel,
    /// The off-hand slot (survival inventory).
    Offhand,
    /// Worn armor (survival inventory).
    Armor(ArmorPiece),
}

pub(super) const SLOT: f32 = 18.0;
const PANEL_W: f32 = 9.0 * SLOT + 14.0;
const PANEL_H: f32 = 4.0 * SLOT + 38.0;
/// Extra height for the crafting area above the inventory grid.
const CRAFT_H: f32 = 3.0 * SLOT + 14.0;
/// v0.18 Track 4: the survival inventory's top section, so its main grid
/// sits at Java's y 84 (`InventoryScreen`'s slots, frames a pixel up-left).
const SURVIVAL_TOP: f32 = 84.0 - 1.0 - 18.0;

/// v1.14 Track 7: the hotbar's top edge, from the bottom of the view.
const HOTBAR_TOP: f32 = 24.0;
/// Duration of the red screen flash after taking damage.
pub(super) const HURT_FLASH: f32 = 0.3;

/// Whose hotbar, health and hunger a HUD shows.
pub(super) struct HudPlayer<'a> {
    pub inventory: &'a crate::inventory::Inventory,
    /// `getArmorValue`, the equipment's own modifiers included.
    pub armor: u32,
    pub vitals: &'a survival::Vitals,
    pub selected: usize,
    pub survival: bool,
    pub underwater: bool,
    pub dial: crate::item::Dial,
    /// What the player rides, or the one a spectator sees through.
    pub vehicle: Option<u32>,
    /// Share of a disabled shield's cooldown left, 0..1.
    pub shield_cooldown: f32,
    /// v1.0 R2: the client's heart blink and tick count for this player.
    pub hearts: &'a super::hearts::Hearts,
    /// v1.0 R2: hardcore hearts (`LevelData.isHardcore`).
    pub hardcore: bool,
    /// v1.0 R17c: Main Hand is Left: the off-hand slot sits right of the
    /// hotbar (`Gui.extractItemHotbar`'s `getMainArm().getOpposite()`).
    pub left_handed: bool,
    /// v1.8 Track 7: this player's locator bar, when it has waypoints.
    pub locator: Option<super::locator::BarView<'a>>,
    /// v1.14 Track 9: a spectator's menu, which stands in for the hotbar.
    pub spectator: Option<&'a super::spectator::Bar>,
    /// v1.14 Track 7: the slots whose stacks have just arrived.
    pub pops: &'a super::view::Pops,
    /// v1.14 Track 19: what they use, for how its slot shows it.
    pub hand: &'a super::hand::HandAnim,
}

impl Game {
    /// The frame's UI, and where a blurring menu's vertices start (the
    /// HUD before them is blurred with the world; see `FrameParams::blur`).
    pub(super) fn build_ui(
        &mut self,
        now: Instant,
    ) -> (Vec<UiVertex>, Option<usize>, Option<crate::render::portrait::Request>) {
        let (w, h) = self.ui_size();
        let mut ui = Ui::with_scale(w as f32, h as f32, self.ui_scale());
        let (sw, sh) = ui.size();
        // v1.8 Track 5: `keybind` components show these keys.
        self.settings.keys.publish(self.mods.keys.list());

        // R16: `Hud.isHidden` (F1) leaves out the HUD itself; screens and
        // (over an in-game screen) captions still draw.
        let hud = self.show_hud;
        let captions = hud || self.inventory_open;
        let first_person = self.camera.first_person();
        // v1.14 Track 7: the block, water and fire before the eye, then the
        // HUD's own pictures over the view.
        let eye = self.view.eye.get();
        if let Some(eye) = eye {
            self.screen_effects_ui(&mut ui, &self.session, first_person, eye);
        }
        // v1.7 Track 5: `Hud.extractVignette`'s world border warning.
        let (x, z) = (self.session.player.pos.x, self.session.player.pos.z);
        super::world_border::border_warning_overlay(&mut ui, sw, sh, self.world.border.warning(x, z));
        if hud {
            let selected = self.body.actions.selected;
            self.camera_overlays_ui(&mut ui, &self.session, selected, &self.view, first_person, eye);
        }

        if let Some(t) = self.credits {
            self.toasts_frame(None);
            super::credits::panel(&mut ui, t, "Press Escape to skip");
            return (ui.verts, None, None);
        }
        // v1.0 gap track 6: `--item-review` labels its tiles and nothing else.
        if self.item_review_ui(&mut ui) {
            self.toasts_frame(None);
            return (ui.verts, None, None);
        }
        if self.arrival.is_some() {
            ui.rect(0.0, 0.0, sw, sh, [0.03, 0.0, 0.06, 1.0]);
            let msg = "Building terrain";
            ui.text(((sw - Ui::text_width(msg)) / 2.0).floor(), (sh / 2.0).floor(), msg, WHITE);
        }

        let hurt = self.session.vitals.since_damage();
        if hurt < HURT_FLASH {
            ui.rect(0.0, 0.0, sw, sh, [0.8, 0.0, 0.0, 0.35 * (1.0 - hurt / HURT_FLASH)]);
        }

        // Crosshair: `Hud.extractCrosshair` draws it, and its attack
        // indicator, in first person only (v1.0 Track 9), and the debug
        // text's axes in its place (v1.14 Track 9).
        let aims = self.session.mode != GameMode::Spectator || self.spectator_crosshair(&self.session, None);
        if hud && aims && !self.session.vitals.is_dead() && self.camera.first_person() && !self.axes_crosshair() {
            let (cx, cy) = ((sw / 2.0).floor(), (sh / 2.0).floor());
            ui.rect(cx - 5.0, cy - 0.5, 10.0, 1.0, [1.0, 1.0, 1.0, 0.85]);
            ui.rect(cx - 0.5, cy - 5.0, 1.0, 10.0, [1.0, 1.0, 1.0, 0.85]);
            if self.body.actions.eat_timer > 0.0 && !self.inventory_open && !self.menu.is_open() {
                eating_bar(&mut ui, cx, cy, (self.body.actions.eat_timer / super::EAT_TIME) as f32);
            }
            if let Some(power) = self.bow_power().filter(|_| !self.inventory_open && !self.menu.is_open()) {
                bow_bar(&mut ui, cx, cy, power);
            } else if !self.inventory_open
                && !self.menu.is_open()
                && self.session.mode != GameMode::Spectator
                && self.settings.attack_indicator == super::settings::AttackIndicator::Crosshair
            {
                let living =
                    self.mob_target().is_some() || self.lan_player_target(&super::lan::PlayerRef::Host).is_some();
                if let Some(indicator) = self.session.attack_indicator(self.body.actions.selected, living) {
                    attack_indicator(&mut ui, cx, cy, indicator);
                }
            }
        }

        if hud {
            self.hotbar_ui(&mut ui, now);
        }
        let mut bar_y = 12.0;
        if let Some(health) =
            self.mobs.entities.fight.as_ref().and_then(|f| f.boss_bar(self.session.player.pos)).filter(|_| hud)
        {
            boss_bar_ui(&mut ui, "Ender Dragon", health, sw);
            bar_y += 19.0;
        }
        // v0.16 Track C: each Wither in range (`BossBarColor.PURPLE`, `PROGRESS`).
        for progress in self.mobs.entities.wither_bars(self.session.player.pos).into_iter().filter(|_| hud) {
            super::wither::boss_bar_ui(&mut ui, progress, sw, bar_y);
            bar_y += 19.0;
        }
        // v0.15 Track E: the raid bar (`BossBarColor.RED`, `NOTCHED_10`),
        // under any other boss bar as Java stacks them.
        // A LAN guest's comes from the host (v1.0 final F6).
        let raid_bar = self.mobs.entities.raids.bar_for(self.session.id);
        if let Some(bar) = raid_bar.or(self.lan.client.as_ref().and(self.lan.raid_bar)).filter(|_| hud) {
            raid_bar_ui(&mut ui, &bar.title.text(), bar.progress, sw, bar_y);
            bar_y += 19.0;
        }
        // v1.5 Track 3: `/bossbar`'s bars, until the stack reaches a third
        // of the screen (`BossHealthOverlay`).
        if hud {
            let shown = self.custom_boss_bars();
            let fills = self.boss_bar_lerp.borrow_mut().at(&shown, now);
            super::boss_bars::custom_bars_ui(&mut ui, &shown, &fills, sw, sh, bar_y);
        }
        // v1.13 Track 10: mods' HUDs, over the game's own.
        self.mods_hud_ui(&mut ui, &self.lan.profile, || self.dial_of(&self.session.player));
        // v1.14 Track 4: Java draws the sleep overlay over the HUD and the
        // messages (`Hud.extractOverlayMessage`) over it.
        super::bed::sleep_ui(&mut ui, &self.session);
        if hud {
            self.action_bar_ui(&mut ui, &self.view.bar);
        }
        // v0.18 Track 9: Java draws captions under a menu screen and over
        // in-game screens such as the inventory.
        if captions && self.menu.is_open() {
            self.captions_ui(&mut ui);
        }
        // v0.18 Track 2: Java's death screen (`death.rs`); an immediate
        // respawn due next frame skips it.
        let mut blur_from = None;
        let mut container_open = false;
        if self.session.vitals.is_dead() && !self.respawn_due {
            self.death_ui(&mut ui);
        } else if self.menu.is_open() {
            // `Gui.extractRenderState`: the debug text is over every screen
            // but the one that edits it.
            if self.menu.top_is_debug_options() {
                self.debug_overlay_ui(&mut ui);
            }
            if self.menu.blurs() && self.settings.menu_blur > 0 {
                blur_from = Some(ui.verts.len());
            }
            self.menu_ui(&mut ui);
        } else if self.inventory_open {
            style::container_backdrop(&mut ui);
            container_open = true;
            self.inventory_ui(&mut ui);
        } else if self.debug.switching() {
            self.switcher_ui(&mut ui);
        } else if !self.console.open && !self.mouse_grabbed && self.screenshot.is_none() {
            ui.rect(0.0, 0.0, sw, sh, [0.0, 0.0, 0.0, 0.35]);
            let msg = "Click to play  -  Esc for the menu";
            ui.text((sw - Ui::text_width(msg)) / 2.0, sh / 2.0 - 24.0, msg, WHITE);
        }
        self.saving_ui(&mut ui);
        self.toasts_frame(Some((ui.size(), container_open)));
        // Java's toasts draw over every screen, and go with the HUD (F1).
        if hud {
            self.toasts_ui(&mut ui);
        }
        // v1.8 Track 4: a system toast (a pack copy failure), in the first
        // slot at the top right.
        if let Some(toast) = &self.system_toast {
            toast.draw(&mut ui, Instant::now());
        }
        self.lan_ui(&mut ui);
        if self.console.open {
            self.console_ui(&mut ui);
        }
        if captions && !self.menu.is_open() {
            self.captions_ui(&mut ui);
        }
        if !self.menu.top_is_debug_options() {
            self.debug_overlay_ui(&mut ui);
        }
        // v1.10 Track 2: the loading overlay over every screen.
        if let Some(opacity) = self.loading.and_then(|o| o.opacity(now)) {
            super::loading::draw(&mut ui, opacity, self.settings.monochrome_logo);
        }
        // F3 already includes the same FPS measurement. Draw last so the
        // compact counter stays readable above menus and screen effects.
        if self.settings.show_fps && self.show_hud && !self.debug_shows(super::debug::entries::Entry::FPS) {
            let text = if self.fps > 0.0 { format!("{:.0} FPS", self.fps) } else { "-- FPS".into() };
            ui.rect(3.0, 3.0, Ui::text_width(&text) + 6.0, 13.0, style::veil(0, 0.5));
            ui.text(6.0, 6.0, &text, WHITE);
        }
        (ui.verts, blur_from, ui.portrait)
    }

    /// v0.18 Track 9: `SubtitleOverlay`'s captions, stacked up from 35
    /// pixels above the bottom-right corner, each centred on a backing as
    /// wide as the widest caption plus room for both arrows.
    fn captions_ui(&self, ui: &mut Ui) {
        if self.captions.is_empty() {
            return;
        }
        let (sw, sh) = ui.size();
        let widest = self.captions.iter().map(|c| Ui::text_width(&c.text)).fold(0.0f32, f32::max);
        let width = widest + Ui::text_width("<") + Ui::text_width(" ") + Ui::text_width(">") + Ui::text_width(" ");
        let half = (width / 2.0).floor();
        // `font.lineHeight` is 9: half of it, rounded down, above and below.
        let (height, half_height) = (9.0, 4.0);
        let backing = [0.0, 0.0, 0.0, self.settings.background_opacity(0.8)];
        for (row, c) in self.captions.iter().enumerate() {
            let cx = (sw - half - 2.0).floor();
            let cy = (sh - 35.0 - row as f32 * (height + 1.0)).floor();
            ui.rect(cx - half - 1.0, cy - half_height - 1.0, 2.0 * half + 2.0, 2.0 * half_height + 2.0, backing);
            let grey = f32::from(c.brightness) / 255.0;
            let colour = [grey, grey, grey, 1.0];
            let top = cy - half_height;
            match c.arrow {
                crate::audio::subtitles::Arrow::Right => {
                    ui.text(cx + half - Ui::text_width(">"), top, ">", colour);
                }
                crate::audio::subtitles::Arrow::Left => {
                    ui.text(cx - half, top, "<", colour);
                }
                crate::audio::subtitles::Arrow::None => {}
            }
            ui.text(cx - (Ui::text_width(&c.text) / 2.0).floor(), top, &c.text, colour);
        }
    }

    fn hotbar_ui(&self, ui: &mut Ui, now: Instant) {
        let hud = HudPlayer {
            inventory: &self.session.inventory,
            armor: self.session.armor().0,
            vitals: &self.session.vitals,
            selected: self.body.actions.selected,
            survival: self.session.mode.is_survival(),
            underwater: self.session.player.head_in_water(&self.world),
            dial: self.dial_of(&self.session.player),
            vehicle: self.view_vehicle(&self.session),
            shield_cooldown: self.session.shield_cooldown_fraction(),
            hearts: &self.hearts,
            hardcore: self.hardcore,
            left_handed: self.settings.left_handed,
            locator: Some(self.host_bar_view()),
            spectator: (self.session.mode == GameMode::Spectator).then(|| self.spectator_bar()),
            pops: &self.view.pops,
            hand: &self.hand,
        };
        let y0 = self.bar_ui(ui, &hud, now);
        let sw = ui.size().0;
        // v1.0 Track 9: `Hud.extractItemHotbar`'s attack indicator, beside
        // the hotbar on the main hand's side, while the charge is below full.
        if self.settings.attack_indicator == super::settings::AttackIndicator::Hotbar
            && self.session.mode != GameMode::Spectator
        {
            let scale = self.session.attack_strength(self.body.actions.selected, 0.0);
            if scale < 1.0 {
                // v1.0 R17c: on the left for a left-handed player (the
                // off-hand's slot takes the right).
                let left = ((sw - HOTBAR_WIDTH) / 2.0).floor();
                let x = if self.settings.left_handed { left - 22.0 } else { left + HOTBAR_WIDTH + 6.0 };
                hotbar_attack_indicator(ui, x, y0 + 2.0, scale);
            }
        }

        // v1.5 Track 2: the scoreboard's sidebar.
        self.draw_sidebar(ui, &self.lan.profile);
        // v1.4 Track 5: `/title`.
        super::server_commands::draw(&self.titles, ui, self.clock.alpha() as f32);

        // `Hud.extractItemHotbar`: a spectator holds nothing up.
        if self.session.mode != GameMode::Spectator {
            self.held_name_ui(ui, &self.view.name, self.session.mode.is_survival());
        }
    }

    /// Hotbar plus, in survival, health, armor, hunger and air. Returns the
    /// hotbar's top edge.
    pub(super) fn bar_ui(&self, ui: &mut Ui, hud: &HudPlayer, now: Instant) -> f32 {
        let (sw, sh) = ui.size();
        let slot = 20.0;
        let total = slot * 9.0 + 2.0;
        let (x0, y0) = (((sw - total) / 2.0).floor(), sh - HOTBAR_TOP);
        // v1.14 Track 9: `Hud.extractHotbarAndDecorations` for a spectator:
        // its menu, no hearts and only the locator bar.
        if let Some(menu) = hud.spectator {
            if let Some(view) = &hud.locator
                && Game::contextual_bar(view, false, false, self.client_ticks as i64)
                    == voxelcraft::waypoints::Contextual::Locator
            {
                self.locator_bar_ui(ui, view, y0 - 7.0);
            }
            // `extractVehicleHealth` asks no game mode.
            self.mount_hearts_ui(ui, hud, x0 + total, y0 - 17.0);
            // A controller seat has no number keys to show.
            let keys = std::ptr::eq(menu, self.spectator_bar());
            self.spectator_bar_ui(ui, menu, (x0, y0), keys, now);
            effects_ui(ui, &hud.vitals.effects);
            return y0;
        }
        // v0.18 Track 2: a dark strip in a black frame, each slot in its
        // own grey frame so the slots stay apart over any scene.
        hotbar_strip(ui, x0, y0, total, slot + 2.0);
        for i in 0..HOTBAR_SLOTS {
            let sx = x0 + 1.0 + i as f32 * slot;
            style::outline(ui, [sx, y0 + 1.0, slot, slot], style::veil(token::SLOT, 0.6));
        }
        for i in 0..HOTBAR_SLOTS {
            let sx = x0 + 1.0 + i as f32 * slot;
            if let Some(stack) = hud.inventory.get(i) {
                self.slot_ui(ui, hud, i, (sx + 1.0, y0 + 2.0), stack);
            }
        }
        // The selected slot's 24 x 24 frame, over its neighbours' frames.
        let sel = x0 + 1.0 + hud.selected as f32 * slot;
        hotbar_selection(ui, sel - 2.0, y0 - 1.0);
        // The off-hand slot sits left of the hotbar, as Java's does on the
        // left; v1.0 R17c: right of it for a left-handed player.
        if let Some(stack) = hud.inventory.offhand {
            let sx = if hud.left_handed { x0 + total + 2.0 } else { x0 - slot - 4.0 };
            hotbar_strip(ui, sx, y0, slot + 2.0, slot + 2.0);
            style::outline(ui, [sx + 1.0, y0 + 1.0, slot, slot], style::veil(token::SLOT, 0.6));
            self.slot_ui(ui, hud, super::view::Pops::OFFHAND, (sx + 2.0, y0 + 2.0), stack);
        }
        // v1.8 Track 7: `Hud.nextContextualInfoState` chooses the strip
        // above the hotbar: the jump bar, the experience bar or the
        // locator bar; the level shows over any of them.
        let jump = hud
            .vehicle
            .and_then(|id| self.mobs.entities.mount(id))
            .filter(|m| crate::entity::mounts::jumps(m.kind))
            .and_then(|m| m.mount.as_deref());
        let contextual = match &hud.locator {
            Some(view) => Game::contextual_bar(view, jump.is_some(), hud.survival, self.client_ticks as i64),
            None => voxelcraft::waypoints::contextual(false, jump.is_some(), false, hud.survival, false),
        };
        match (contextual, jump, &hud.locator) {
            (voxelcraft::waypoints::Contextual::JumpableVehicle, Some(s), _) => {
                ui.rect(x0, y0 - 7., total, 5., [0.15, 0.15, 0.2, 1.]);
                ui.rect(x0 + 1., y0 - 6., (total - 2.) * s.jump_charge, 3., [0.3, 0.6, 1., 1.]);
            }
            (voxelcraft::waypoints::Contextual::Experience, ..) => xp_bar_ui(ui, hud.vitals.xp, x0, y0 - 7.0, total),
            (voxelcraft::waypoints::Contextual::Locator, _, Some(view)) => self.locator_bar_ui(ui, view, y0 - 7.0),
            _ => {}
        }
        if hud.survival {
            xp_level_ui(ui, hud.vitals.xp.level, x0, y0 - 7.0, total);
            self.vitals_ui(ui, hud, x0, x0 + total, y0 - 17.0, now);
        }
        effects_ui(ui, &hud.vitals.effects);
        y0
    }

    /// v1.14 Track 7: `Hud.extractSlot`: the stack in a hotbar slot, squashed
    /// for a moment when it arrives; its count and bar stay still.
    fn slot_ui(&self, ui: &mut Ui, hud: &HudPlayer, slot: usize, (x, y): (f32, f32), stack: Stack) {
        let start = ui.verts.len();
        let of = (slot != super::view::Pops::OFFHAND).then_some(slot);
        let used = hud.hand.slot_icon(hud.inventory, hud.selected, of);
        draw_slot_model(ui, (x, y), stack, hud.dial, used);
        hud.pops.squash(slot, self.clock.alpha() as f32, ui, start, (x + 1.0, y + 1.0));
        let cooldown = item_cooldown(hud.vitals, hud.shield_cooldown, &stack);
        draw_decorations_with_cooldown(ui, x, y, stack, hud.survival, cooldown);
    }

    /// v1.14 Track 7: `extractSelectedItemName`: 37 pixels over the hotbar,
    /// lower without hearts. `Hud`'s `textWithBackdrop` draws both lines.
    pub(super) fn held_name_ui(&self, ui: &mut Ui, name: &super::view::HeldName, can_be_hurt: bool) {
        let Some((text, opacity)) = name.shown() else { return };
        let (sw, sh) = ui.size();
        let y = sh - HOTBAR_TOP - if can_be_hurt { 37.0 } else { 23.0 };
        let x = ((sw - Ui::styled_width(&text)) / 2.0).floor();
        self.backed_text(ui, x, y, &text, [1.0, 1.0, 1.0, opacity]);
    }

    /// v1.14 Track 7: `extractOverlayMessage`: the action bar, over the
    /// item's name.
    pub(super) fn action_bar_ui(&self, ui: &mut Ui, bar: &super::view::ActionBar) {
        let Some((text, color)) = bar.shown(self.clock.alpha() as f32) else { return };
        let (sw, sh) = ui.size();
        let width = Ui::styled_width(text);
        self.backed_text(ui, (sw / 2.0).floor() - (width / 2.0).floor(), sh - HOTBAR_TOP - 50.0, text, color);
    }

    /// `GuiGraphicsExtractor.textWithBackdrop`: a backing behind it when the
    /// Text Background option is on everywhere.
    pub(super) fn backed_text(&self, ui: &mut Ui, x: f32, y: f32, text: &voxelcraft::text::Text, color: Color) {
        let backing = self.settings.background_opacity(0.0);
        if backing > 0.0 {
            ui.rect(x - 2.0, y - 2.0, Ui::styled_width(text) + 4.0, 13.0, [0.0, 0.0, 0.0, backing * color[3]]);
        }
        ui.styled(x, y, text, color);
    }

    /// `Hud.extractVehicleHealth`: a living mount's hearts, right to left in
    /// the place of the hunger, ten to a row. Returns the rows; none
    /// without a mount.
    fn mount_hearts_ui(&self, ui: &mut Ui, hud: &HudPlayer, right: f32, y: f32) -> u32 {
        const ICON: f32 = 9.0;
        const STEP: f32 = 8.0;
        let Some(m) = hud.vehicle.and_then(|id| self.mobs.entities.mount(id)) else { return 0 };
        // `getVehicleMaxHearts`.
        let hearts = ((m.max_health() + 0.5) as u32 / 2).min(30);
        for i in 0..hearts {
            let layer = match (m.health.ceil() as u32).saturating_sub(i * 2) {
                0 => tex::HEART_EMPTY,
                1 => tex::HEART_HALF,
                _ => tex::HEART_FULL,
            };
            let (x, up) = (right - 1. - ICON - (i % 10) as f32 * STEP, (i / 10) as f32 * 10.);
            ui.icon(x, y - up, ICON, layer, [1., 0.75, 0.55, 1.]);
        }
        hearts.div_ceil(10)
    }

    /// Hearts above the left half of the hotbar and air bubbles above the
    /// right half, like Minecraft. v1.0 R2: the hearts follow Java's
    /// `Hud.extractHearts` ([`super::hearts`]): their style, the blink after
    /// a change of health, Regeneration's bump and the low-health jitter.
    fn vitals_ui(&self, ui: &mut Ui, hud: &HudPlayer, left: f32, right: f32, y: f32, now: Instant) {
        const ICON: f32 = 9.0;
        const STEP: f32 = 8.0;
        let v = hud.vitals;
        // Re-roll the food jitter 20 times a second.
        let tick = ((now - self.started).as_secs_f32() * 20.0) as u32;
        let layout = hud.hearts.layout(super::hearts::Body {
            health: v.health,
            max_health: v.max_health(),
            absorption: v.effects.absorption(),
            poisoned: v.effects.has(effects::Effect::Poison),
            withered: v.effects.has(effects::Effect::Wither),
            frozen: v.ticks_frozen >= 140,
            regenerating: v.effects.has(effects::Effect::Regeneration),
        });
        let rows = layout.rows;
        let row_step = layout.row_step as f32;
        for s in &layout.sprites {
            let hx = left + 1.0 + s.column as f32 * STEP;
            let hy = y - s.row as f32 * row_step + s.dy as f32;
            heart_sprite(ui, hx, hy, ICON, *s, hud.hardcore);
        }

        // Armor points sit above the hearts: a full chestplate per two
        // points, a dim one for an odd point.
        let armor = hud.armor;
        if armor > 0 {
            let layer = Item::armor(ArmorPiece::Chestplate, ArmorMaterial::Iron).icon_layer().unwrap_or(0);
            let armor_y = y - (rows - 1) as f32 * row_step - 10.0;
            for i in 0..10 {
                let color = match armor.saturating_sub(i * 2) {
                    0 => [0.0, 0.0, 0.0, 0.35],
                    1 => [0.55, 0.55, 0.55, 1.0],
                    _ => WHITE,
                };
                ui.icon(left + 1.0 + i as f32 * STEP, armor_y, ICON, layer, color);
            }
        }

        let mount_rows = self.mount_hearts_ui(ui, hud, right, y);
        if mount_rows == 0 {
            // Hunger, right to left; drumsticks shiver when nearly empty.
            let half_food = v.hunger.food.ceil() as u32;
            let starving = v.hunger.food <= 0.0;
            for i in 0..(survival::MAX_FOOD as u32 / 2) {
                let layer = match half_food.saturating_sub(i * 2) {
                    0 => tex::FOOD_EMPTY,
                    1 => tex::FOOD_HALF,
                    _ => tex::FOOD_FULL,
                };
                let jitter = if half_food <= 6 || starving { (hash(i + 50, tick) % 3) as f32 - 1.0 } else { 0.0 };
                ui.icon(right - 1.0 - ICON - i as f32 * STEP, y + jitter, ICON, layer, WHITE);
            }
        }

        // Air bubbles sit above the hunger bar, or all of the mount's rows
        // (`Hud.getAirBubbleYLine`).
        if hud.underwater || v.air < MAX_AIR {
            let air_y = y - mount_rows.max(1) as f32 * 10.0;
            for i in 0..v.bubbles().min(AIR_BUBBLES) {
                ui.icon(right - 1.0 - ICON - i as f32 * STEP, air_y, ICON, tex::BUBBLE, WHITE);
            }
        }
    }

    /// Facing, spawn and time for compass and clock icons.
    pub(super) fn dial_of(&self, player: &crate::player::Player) -> crate::item::Dial {
        // The recovery compass reads its holder's own last death.
        let death = if std::ptr::eq(player, &self.session.player) {
            self.session.last_death
        } else {
            self.agents
                .players
                .values()
                .find(|b| std::ptr::eq(&b.agent.session.player, player))
                .and_then(|b| b.agent.session.last_death)
        };
        crate::item::Dial {
            death,
            yaw: player.yaw,
            x: player.pos.x,
            z: player.pos.z,
            spawn_x: self.world_spawn.x as f64 + 0.5,
            spawn_z: self.world_spawn.z as f64 + 0.5,
            spawn_dimension: self.world_spawn_dimension,
            dimension: self.dimension,
            lodestone: None,
            day_time: self.day_time as f32,
            spin: self.lost_dials().0,
            clock_spin: self.lost_dials().1,
        }
    }

    /// Wobbling turns of a compass and a clock outside the Overworld. Like Java's client,
    /// each steps once per game tick toward a fresh random target.
    pub(super) fn lost_dials(&self) -> (f32, f32) {
        let tick = self.clock.ticks();
        let (mut compass, mut clock) = self.dial_wobble.get();
        let turns = (
            compass.update(tick, crate::item::visual_random()) as f32,
            clock.update(tick, crate::item::visual_random()) as f32,
        );
        self.dial_wobble.set((compass, clock));
        turns
    }

    /// A filled map `session`'s player carries, with their own marker
    /// added while it tracks them in this dimension (`tickCarriedBy`; in
    /// the Nether the marker spins).
    pub(super) fn carried_map(
        &self,
        session: &voxelcraft::session::PlayerSession,
        stack: Option<Stack>,
    ) -> Option<crate::world::maps::MapData> {
        let stack = stack.filter(|s| s.item.is_map() && s.item != Item::MAP)?;
        let mut map = self.world.maps.maps.get(&stack.map_id?)?.clone();
        if map.tracking && map.dimension == self.dimension {
            let rotation = if self.dimension == crate::world::terrain::Dimension::Nether {
                let tick = (self.world.maps.game_ticks / 10) as i32;
                ((tick.wrapping_mul(tick).wrapping_mul(34187121).wrapping_add(tick.wrapping_mul(121)) >> 15) & 15)
                    as f32
                    * 22.5
            } else {
                session.player.yaw.to_degrees() - 90.0
            };
            map.decorations.push(crate::world::maps::Decoration {
                kind: "player".into(),
                x: session.player.pos.x,
                z: session.player.pos.z,
                rotation,
                name: Default::default(),
            });
        }
        Some(map)
    }

    pub(super) fn map_hand(
        &self,
        session: &voxelcraft::session::PlayerSession,
        selected: usize,
        mut hand: crate::render::hand::Hand,
    ) -> crate::render::hand::Hand {
        let main = session.inventory.get(selected);
        hand.tint = main.map(voxelcraft::entity::wolf_armor::item_tint_bytes);
        let held = main.filter(|s| Some(s.item) == hand.item);
        hand.block = held.and_then(voxelcraft::world::copper_golem_statue::item_model);
        hand.glint = held.is_some_and(|s| s.has_foil());
        hand.translucent = held.as_ref().is_some_and(crate::item::translucent);
        // v1.8 Track 3: the renderer asks a resource pack's model for the
        // hand it draws in; here any stack a pack draws may be a mesh.
        // v1.14 Track 6: and so is a potion in a colour of its own.
        let packed = |s: &Stack| {
            voxelcraft::resource_pack::models::item_kind(s) != voxelcraft::resource_pack::models::Kind::Own
                || voxelcraft::content::potion_icons::colour(s).is_some()
        };
        hand.mesh = held.filter(|s| {
            packed(s)
                || voxelcraft::content::item_models::has_mesh(s.item)
                || voxelcraft::content::item_models::has_in_hand_mesh(s.item)
        });
        hand.stack = held;
        let image = |stack: Option<Stack>| self.carried_map(session, stack).map(Box::new);
        hand.map = image(main);
        hand.off_map = image(session.inventory.offhand);
        hand.map_small = session.inventory.offhand.is_some();
        hand.invisible = session.vitals.effects.has(effects::Effect::Invisibility);
        // v1.0 final track F1: the off-hand's stack, drawn on the left
        // (`ItemInHandRenderer.renderHandsWithItems`), raised.
        // v1.0 second gap round R5: the off-hand's own swing, height and
        // draw, and the stack it shows until it is lowered out of view.
        // v1.14 Track 7: and what it is used for.
        let moving = hand.off.take().map(|o| *o).unwrap_or_default();
        hand.off = moving.stack.filter(|_| hand.off_map.is_none()).map(|off| {
            Box::new(crate::render::hand::Hand {
                item: Some(off.item),
                block: voxelcraft::world::copper_golem_statue::item_model(off),
                sky_light: hand.sky_light,
                block_light: hand.block_light,
                tint: Some(voxelcraft::entity::wolf_armor::item_tint_bytes(off)),
                glint: off.has_foil(),
                translucent: crate::item::translucent(&off),
                mesh: Some(off).filter(|s| {
                    packed(s)
                        || voxelcraft::content::item_models::has_mesh(s.item)
                        || voxelcraft::content::item_models::has_in_hand_mesh(s.item)
                }),
                stack: Some(off),
                ..moving
            })
        });
        hand
    }

    pub(super) fn stamp_hand(
        dial: crate::item::Dial,
        mut hand: crate::render::hand::Hand,
    ) -> crate::render::hand::Hand {
        hand.icon = hand.item.and_then(|item| item.dial_layer(dial)).or(hand.icon);
        hand
    }

    pub(super) fn stamp_look(
        dial: crate::item::Dial,
        mut look: crate::entity::model::PlayerAppearance,
    ) -> crate::entity::model::PlayerAppearance {
        look.held_icon = look.held.and_then(|item| item.dial_layer(dial)).or(look.held_icon);
        look
    }

    /// v1.14 Track 19: what this player's hand is using, in its own slot of
    /// the open screen.
    fn used_slot_icon(&self, slot: SlotRef) -> Option<u16> {
        let slot = match slot {
            SlotRef::Inventory(i) => Some(i),
            SlotRef::Offhand => None,
            _ => return None,
        };
        self.hand.slot_icon(&self.session.inventory, self.body.actions.selected, slot)
    }

    /// Item icon, durability bar and stack count in an 18x18 slot at (x, y).
    pub(super) fn stack_ui(&self, ui: &mut Ui, x: f32, y: f32, stack: Stack) {
        draw_stack(ui, x, y, stack, self.session.mode.is_survival(), self.dial_of(&self.session.player));
    }
}

/// Minecraft's experience bar: a thin green fill across the hotbar's
/// width at `y`, with the level in outlined green text over its middle.
/// The brewing stand's gauges: blaze fuel left under the fuel slot, the
/// brew's progress as an arrow down beside the ingredient and rising
/// bubbles on its other side while it brews.
/// v1.1 Track 5: the display name a lock's "… is locked!" names
/// (`getDisplayName`: the custom name, else the block entity's default).
pub(super) fn locked_name(world: &crate::world::World, p: glam::IVec3) -> &'static str {
    use crate::world::furnace::{FurnaceKind, is_furnace};
    let default = match world.get_block(p) {
        Some(b) if is_furnace(b) => match FurnaceKind::of(b) {
            FurnaceKind::Normal => "Furnace",
            FurnaceKind::Smoker => "Smoker",
            FurnaceKind::Blast => "Blast Furnace",
        },
        Some(b) if b.is_brewing_stand() => "Brewing Stand",
        Some(crate::world::beacon::BEACON) => "Beacon",
        b => container_title(b),
    };
    world.container_display_name(p, default)
}

/// Java's screen title for a slot container block.
pub(super) fn container_title(block: Option<crate::world::block::Block>) -> &'static str {
    use crate::world::redstone_blocks::{self as r, Component};
    match block {
        Some(b) if b.base() == crate::world::block::Block::BARREL => "Barrel",
        // `container.shulkerBox`.
        Some(b) if crate::world::shulker_box::owns(b.0) => "Shulker Box",
        // v0.17 Track C1: `container.crafter`.
        Some(b) if crate::world::crafter::owns(b.0) => "Crafter",
        Some(b) if crate::world::utilities::ender_chest_of(b).is_some() => "Ender Chest",
        Some(b) => match r::component(b) {
            Some(Component::Hopper { .. }) => "Item Hopper",
            Some(Component::Dispenser { dropper: true, .. }) => "Dropper",
            Some(Component::Dispenser { .. }) => "Dispenser",
            _ => "Chest",
        },
        None => "Chest",
    }
}

fn brewing_ui(ui: &mut Ui, b: &crate::world::brewing::BrewingStand, px: f32, py: f32, frame: u32) {
    use crate::world::brewing::FUEL_USES;
    let dark = style::srgb(token::PROGRESS_EMPTY);
    // Blaze fuel left, under the fuel slot (Java's 18 x 4 bar).
    style::gauge(ui, px + 16.0, py + 39.0, 18.0, 4.0, b.fuel_left as f32 / FUEL_USES as f32, 0xF09020);
    // Pipes from the ingredient down to the three bottles.
    ui.rect(px + 86.0, py + 38.0, 2.0, 21.0, dark);
    ui.rect(px + 63.0, py + 41.0, 48.0, 2.0, dark);
    ui.rect(px + 63.0, py + 41.0, 2.0, 11.0, dark);
    ui.rect(px + 109.0, py + 41.0, 2.0, 11.0, dark);
    // Progress: Java's 9 x 28 arrow filling downward right of the ingredient.
    style::arrow_down(ui, px + 98.0, py + 16.0, if b.is_brewing() { b.brew_progress() } else { 0.0 });
    if b.is_brewing() {
        // Bubbles rising on the left of the ingredient.
        for i in 0..3u32 {
            let y = py + 34.0 - ((frame + i * 6) % 17) as f32;
            ui.rect(px + 64.0 + i as f32 * 4.0, y, 2.0, 2.0, style::srgb(0xD8E4FF));
        }
    }
}

/// Where enchanting offer `i`'s button sits (x, y, width, height) on a
/// panel whose top section starts at `(px, py)`.
pub(super) fn enchant_offer_rect(px: f32, py: f32, i: usize) -> (f32, f32, f32, f32) {
    (px + 60.0, py + 14.0 + 19.0 * i as f32, 108.0, 19.0)
}

/// Java's status effect icons in the top right corner
/// ([`effects::hud_layout`]): beneficial ones in the first row, harmful and
/// neutral ones below (`isBeneficial`), in reverse `compareTo` order,
/// without hidden icons, blinking in their last 10 seconds unless ambient.
fn effects_ui(ui: &mut Ui, effects: &Effects) {
    let sw = ui.size().0;
    for (a, column, row) in effects::hud_layout(effects) {
        let (x, y) = (sw - 25.0 * column as f32, row as f32 * 26.0 + 1.0);
        style::effect_background(ui, (x, y, 24.0, 24.0), a.ambient, 1.0);
        ui.icon(x + 3.0, y + 3.0, 18.0, crate::item::effect_icon_layer(a.effect), [1.0, 1.0, 1.0, a.hud_alpha()]);
    }
}

/// Java's effect panels beside the inventory (`EffectsInInventory`), in
/// `compareTo` order: icon, name and level, and time left; just icons when
/// the screen is too narrow.
pub(super) fn effect_list_ui(ui: &mut Ui, effects: &Effects, right: f32, top: f32) {
    let label = effects::list_label;
    let sorted = effects.sorted();
    let text_w = sorted.iter().map(|a| Ui::text_width(&label(a))).fold(0.0, f32::max);
    let full = (text_w + 34.0).max(120.0);
    let wide = right >= full + 4.0;
    let w = if wide { full } else { 32.0 };
    let x = (right - w - 4.0).max(0.0);
    for (i, a) in sorted.iter().enumerate() {
        let y = top + i as f32 * 33.0;
        style::effect_background(ui, (x, y, w, 32.0), a.ambient, 1.0);
        ui.icon(x + 7.0, y + 7.0, 18.0, crate::item::effect_icon_layer(a.effect), WHITE);
        if wide {
            ui.text(x + 28.0, y + 7.0, &label(a), WHITE);
            ui.text(x + 28.0, y + 18.0, &effects::duration_text(a.ticks), style::srgb(0x7F7F7F));
        }
    }
}

/// Java's boss bar: the name over a 182-pixel pink bar, top centre.
pub(super) fn boss_bar_ui(ui: &mut Ui, name: &str, health: f32, sw: f32) {
    const PINK: [f32; 4] = [0.93, 0.22, 0.73, 1.0];
    let (w, x, y) = (182.0, ((sw - 182.0) / 2.0).floor(), 12.0);
    ui.text(((sw - Ui::text_width(name)) / 2.0).floor(), y - 9.0, name, WHITE);
    ui.rect(x, y, w, 5.0, [0.0, 0.0, 0.0, 0.8]);
    ui.rect(x + 1.0, y + 1.0, w - 2.0, 3.0, [0.3, 0.08, 0.24, 0.9]);
    let fill = ((w - 2.0) * health.clamp(0.0, 1.0)).round();
    if fill > 0.0 {
        ui.rect(x + 1.0, y + 1.0, fill, 3.0, PINK);
        ui.rect(x + 1.0, y + 1.0, fill, 1.0, [1.0, 0.6, 0.9, 1.0]);
    }
}

/// The raid's red boss bar with ten notches, at `y`.
pub(super) fn raid_bar_ui(ui: &mut Ui, name: &str, progress: f32, sw: f32, y: f32) {
    const RED: [f32; 4] = [0.9, 0.12, 0.12, 1.0];
    let (w, x) = (182.0, ((sw - 182.0) / 2.0).floor());
    ui.text(((sw - Ui::text_width(name)) / 2.0).floor(), y - 9.0, name, WHITE);
    ui.rect(x, y, w, 5.0, [0.0, 0.0, 0.0, 0.8]);
    ui.rect(x + 1.0, y + 1.0, w - 2.0, 3.0, [0.3, 0.05, 0.05, 0.9]);
    let fill = ((w - 2.0) * progress.clamp(0.0, 1.0)).round();
    if fill > 0.0 {
        ui.rect(x + 1.0, y + 1.0, fill, 3.0, RED);
        ui.rect(x + 1.0, y + 1.0, fill, 1.0, [1.0, 0.5, 0.45, 1.0]);
    }
    for k in 1..10 {
        let nx = (x + 1.0 + (w - 2.0) * k as f32 / 10.0).round();
        ui.rect(nx, y + 1.0, 1.0, 3.0, [0.0, 0.0, 0.0, 0.5]);
    }
}

/// v0.18 Track 2: the experience bar, 182 x 5 in Java's colours: a dark
/// outlined trough and a green fill with a lighter top row, filled in whole
/// pixels (`(int)(progress * 183)`), the level outlined above it.
fn xp_bar_ui(ui: &mut Ui, xp: Experience, x: f32, y: f32, w: f32) {
    ui.rect(x, y, w, 5.0, style::srgb(token::XP_EDGE));
    ui.rect(x + 1.0, y + 1.0, w - 2.0, 3.0, style::srgb(token::XP_BACK));
    let fill = ((w + 1.0) * xp.progress()).floor().min(w);
    if fill > 0.0 {
        ui.rect(x, y, fill, 5.0, style::srgb(0x081C11));
        ui.rect(x + 1.0, y + 1.0, (fill - 2.0).max(1.0), 3.0, style::srgb(token::XP_FILL));
        ui.rect(x + 1.0, y + 1.0, (fill - 2.0).max(1.0), 1.0, style::srgb(token::XP_LIGHT));
    }
}

/// v1.8 Track 7: `ContextualBar.extractExperienceLevel`, over whichever
/// bar shows (the bar's top at `y`).
fn xp_level_ui(ui: &mut Ui, level: u32, x: f32, y: f32, w: f32) {
    if level > 0 {
        let text = level.to_string();
        let (tx, ty) = ((x + (w - Ui::text_width(&text)) / 2.0).floor(), y - 6.0);
        for (dx, dy) in [(-1.0, 0.0), (1.0, 0.0), (0.0, -1.0), (0.0, 1.0)] {
            ui.text_flat(tx + dx, ty + dy, &text, [0.0, 0.0, 0.0, 1.0]);
        }
        ui.text_flat(tx, ty, &text, style::srgb(token::XP_TEXT));
    }
}

/// The hotbar's backing: a translucent dark strip in a black frame.
fn hotbar_strip(ui: &mut Ui, x: f32, y: f32, w: f32, h: f32) {
    ui.rect(x, y, w, h, style::veil(0x101010, 0.55));
    style::outline(ui, [x, y, w, h], style::veil(0, 0.8));
}

/// The selected hotbar slot: Java's 24 x 24 frame, two white pixels thick
/// inside a black edge, so the selection shows without colour.
fn hotbar_selection(ui: &mut Ui, x: f32, y: f32) {
    style::outline(ui, [x, y, 24.0, 24.0], style::srgb(token::OUTLINE));
    let white = style::srgb(token::SELECTION);
    style::outline(ui, [x + 1.0, y + 1.0, 22.0, 22.0], white);
    style::outline(ui, [x + 2.0, y + 2.0, 20.0, 20.0], white);
}

/// v1.14 Track 9: the hotbar's strip and selection for a spectator's menu,
/// which fades.
pub(super) fn spectator_strip(ui: &mut Ui, x: f32, y: f32, selected: Option<usize>, alpha: f32) {
    let first = ui.verts.len();
    hotbar_strip(ui, x, y, 182.0, 22.0);
    for i in 0..HOTBAR_SLOTS {
        style::outline(ui, [x + 1.0 + i as f32 * 20.0, y + 1.0, 20.0, 20.0], style::veil(token::SLOT, 0.6));
    }
    if let Some(slot) = selected {
        hotbar_selection(ui, x - 1.0 + slot as f32 * 20.0, y - 1.0);
    }
    ui.verts[first..].iter_mut().for_each(|v| v.color[3] *= alpha);
}

/// `Hud.extractSlot` uses the same decoration for both hands. The simulation
/// keeps item timers and component groups separately. Draw a single veil.
fn item_cooldown(vitals: &survival::Vitals, shield: f32, stack: &Stack) -> f32 {
    use voxelcraft::content::{chorus, goat_horn};
    let own = match stack.item {
        Item::ENDER_PEARL => vitals.pearl_cooldown / crate::entity::pearl::COOLDOWN,
        crate::world::trial::WIND_CHARGE => {
            vitals.wind_charge_cooldown
                / (crate::entity::wind::COOLDOWN_TICKS as f32 * crate::simulation::TICK_SECONDS as f32)
        }
        chorus::CHORUS_FRUIT => vitals.chorus_cooldown / chorus::COOLDOWN,
        Item::SHIELD => shield,
        item if goat_horn::instrument(item).is_some() => vitals.horn_cooldown / goat_horn::cooldown_seconds(),
        _ => 0.0,
    };
    own.max(vitals.cooldowns.share(stack)).clamp(0.0, 1.0)
}

/// The player viewing a menu supplies the timers, even for a shared chest.
pub(super) struct MenuItems<'a> {
    pub session: &'a voxelcraft::session::PlayerSession,
    pub container: Container,
    pub dial: crate::item::Dial,
}

impl MenuItems<'_> {
    fn cooldown(&self, slot: Option<SlotRef>, stack: &Stack) -> f32 {
        // The catalogue, offers and recipe buttons are pictures. A mod
        // can also use a chest slot as a picture or a button.
        if matches!(
            slot,
            Some(SlotRef::Palette(_) | SlotRef::Trade(_) | SlotRef::CutRecipe(_) | SlotRef::LoomChoice(_))
        ) {
            return 0.0;
        }
        let cooldown = item_cooldown(&self.session.vitals, self.session.shield_cooldown_fraction(), stack);
        if cooldown > 0.0
            && let (Container::Mod(id), Some(SlotRef::Chest(i))) = (self.container, slot)
            && !self.session.mod_menu_as(id).and_then(|m| m.rule(i)).is_some_and(|rule| rule.may_pickup())
        {
            return 0.0;
        }
        cooldown
    }

    /// Java 26.4.1's `SlotWidget` decorates the displayed stack, including
    /// a drag preview. `extractFloatingItem` does the same for the cursor
    /// (`slot` is `None`).
    pub(super) fn draw(
        &self,
        ui: &mut Ui,
        (x, y): (f32, f32),
        slot: Option<SlotRef>,
        stack: Stack,
        counts: bool,
        used: Option<u16>,
    ) {
        draw_slot_model(ui, (x, y), stack, self.dial, used);
        draw_decorations_with_cooldown(ui, x, y, stack, counts, self.cooldown(slot, &stack));
    }
}

fn draw_slot_model(ui: &mut Ui, (x, y): (f32, f32), stack: Stack, dial: crate::item::Dial, used: Option<u16>) {
    match used {
        Some(layer) => draw_flat(ui, (x, y), 16.0, &stack, layer),
        None => draw_model(ui, x, y, stack, dial),
    }
}

/// Item icon, durability bar and (when `counts`) stack size in an 18x18
/// slot at (x, y).
pub(super) fn draw_stack(ui: &mut Ui, x: f32, y: f32, stack: Stack, counts: bool, dial: crate::item::Dial) {
    draw_model(ui, x, y, stack, dial);
    draw_decorations(ui, x, y, stack, counts);
}

/// A stack's model in a slot at `(x, y)`: its block icon or flat icon, with
/// the glint and banner patterns.
pub(super) fn draw_model(ui: &mut Ui, x: f32, y: f32, stack: Stack, dial: crate::item::Dial) {
    draw_model_sized(ui, x, y, 16.0, stack, dial);
    if !voxelcraft::content::item_models::has_mesh_for(&stack) {
        super::patterns::draw_icon_patterns(ui, x, y, &stack);
    }
}

/// [`draw_model`] `size` pixels across (16 in a slot), without the banner
/// patterns.
pub(super) fn draw_model_sized(ui: &mut Ui, x: f32, y: f32, size: f32, stack: Stack, dial: crate::item::Dial) {
    let layer = crate::item::own_dial_layer(&stack, dial).or_else(|| crate::item::stack_flat_layer(&stack));
    let px = size / 16.0;
    // v1.0 gap track 6b: beds, banners, the shield and two plants in 3D.
    // v1.0 gap track 6c: 3D items in Java's GUI orientation, with the glint.
    if let Some(mesh) = voxelcraft::content::item_models::mesh(&stack) {
        ui.item_mesh(x + px, y + px, size, &mesh, stack.has_foil());
        return;
    }
    match (crate::item::model_block(&stack), layer) {
        (Some(block), _) => ui.block_icon(x + px, y + px, size, block, stack.has_foil()),
        (None, Some(layer)) => draw_flat(ui, (x, y), size, &stack, layer),
        (None, None) => {}
    }
}

/// [`draw_model_sized`] of a flat item that shows `layer`.
pub(super) fn draw_flat(ui: &mut Ui, (x, y): (f32, f32), size: f32, stack: &Stack, layer: u16) {
    let px = size / 16.0;
    // A flat item's GUI transform only moves it (the amethyst buds sit two
    // pixels up).
    let t = voxelcraft::content::item_display::of(stack).gui.translation;
    let (x, y) = (x + px + t[0] * px, y + px - t[1] * px);
    ui.icon(x, y, size, layer, crate::entity::wolf_armor::item_tint(*stack));
    if stack.has_foil() {
        glint(ui, x, y, size, layer);
    }
}

/// A stack's bars and count over its model (`GuiGraphics.itemDecorations`).
pub(super) fn draw_decorations(ui: &mut Ui, x: f32, y: f32, stack: Stack, counts: bool) {
    draw_decorations_with_cooldown(ui, x, y, stack, counts, 0.0);
}

/// `ChatFormatting.YELLOW`, for a drag's counts cut to a slot's limit.
const YELLOW: crate::render::ui::Color = [1.0, 1.0, 0.33, 1.0];

/// `GuiGraphicsExtractor.itemDecorations` puts the cooldown over the
/// durability bar and under the count.
fn draw_decorations_with_cooldown(ui: &mut Ui, x: f32, y: f32, stack: Stack, counts: bool, cooldown: f32) {
    if let Some(wear) = stack.wear() {
        // Minecraft's bar: green when new, through yellow to red.
        let w = (13.0 * wear).round().max(1.0);
        let color = [(2.0 - 2.0 * wear).min(1.0), (2.0 * wear).min(1.0), 0.0, 1.0];
        ui.rect(x + 2.0, y + 14.0, 13.0, 2.0, [0.0, 0.0, 0.0, 1.0]);
        ui.rect(x + 2.0, y + 14.0, w, 1.0, color);
    }
    if let Some(w) = voxelcraft::content::bundle::bar_width(&stack) {
        // `BundleItem`'s fullness bar, drawn where the durability bar goes.
        let [r, g, b] = voxelcraft::content::bundle::bar_rgb(&stack);
        ui.rect(x + 2.0, y + 14.0, 13.0, 2.0, [0.0, 0.0, 0.0, 1.0]);
        ui.rect(x + 2.0, y + 14.0, w as f32, 1.0, [r, g, b, 1.0]);
    }
    draw_cooldown(ui, x, y, cooldown);
    if counts && stack.count > 1 {
        let digits = [b'0' + stack.count / 100, b'0' + stack.count / 10 % 10, b'0' + stack.count % 10];
        let start = if stack.count >= 100 {
            0
        } else if stack.count >= 10 {
            1
        } else {
            2
        };
        let n = std::str::from_utf8(&digits[start..]).expect("decimal digits");
        ui.text(x + 17.0 - Ui::text_width(n), y + 9.0, n, WHITE);
    }
}

fn draw_cooldown(ui: &mut Ui, x: f32, y: f32, cooldown: f32) {
    if cooldown > 0.0 {
        let top = (16.0 * (1.0 - cooldown)).floor();
        let height = (16.0 * cooldown).ceil();
        ui.rect(x + 1.0, y + 1.0 + top, 16.0, height, [1.0, 1.0, 1.0, 127.0 / 255.0]);
    }
}

/// The enchantment glint: a faint purple sheen over the icon's shape with
/// a brighter band sweeping down it.
fn glint(ui: &mut Ui, x: f32, y: f32, size: f32, layer: u16) {
    let t = crate::render::ui::glint_clock();
    ui.icon_shape(x, y, size, layer, [0.0, 0.0, 1.0, 1.0], [0.55, 0.25, 1.0, 0.3]);
    let band = 0.3;
    let top = (t * 0.6).fract() * (1.0 + band) - band;
    let (v0, v1) = (top.max(0.0), (top + band).min(1.0));
    if v1 > v0 {
        ui.icon_shape(x, y, size, layer, [0.0, v0, 1.0, v1], [0.8, 0.6, 1.0, 0.35]);
    }
}

impl Game {
    /// Whether the screen has a top section (crafting grid or furnace)
    /// above the inventory; only the creative inventory doesn't.
    fn has_top_section(&self) -> bool {
        !self.session.mode.is_creative() || self.body.container != Container::Inventory
    }

    /// Whether the middle grid shows the creative palette instead of the
    /// main inventory.
    fn shows_armor(&self) -> bool {
        !self.session.mode.is_creative() && self.body.container == Container::Inventory
    }

    /// Height of the top section: room for the four armor slots in the
    /// survival inventory, three rows of slots otherwise.
    fn top_h(&self) -> f32 {
        // v1.0 R17c: `MerchantMenu`'s inventory at y 84.
        if let Container::Trading(_) = self.body.container {
            return super::trading::TOP_H;
        }
        // v1.0 gap Track 3b: a mount's screen has the survival
        // inventory's height (`imageHeight` 166, the inventory at y 84).
        if self.mount_screen().is_some() {
            return SURVIVAL_TOP;
        }
        // R14 (PRO-06): `BeaconMenu`'s inventory at y 137.
        if let Container::Beacon(_) = self.body.container {
            return super::beacon::TOP_H;
        }
        // v1.13 Track 4: a mod's menu has 1 to 6 rows (`ChestMenu`).
        if let Some(rows) = self.mod_menu_rows() {
            return rows as f32 * SLOT + 14.0;
        }
        match self.open_container_count() {
            5 => return SLOT + 14.0,
            // A double chest's six rows (`ContainerScreen`, 54 slots).
            54 => return 6.0 * SLOT + 14.0,
            _ => {}
        }
        match (self.has_top_section(), self.shows_armor()) {
            (false, _) => 0.0,
            // v0.18 Track 4: `InventoryScreen`'s main grid starts at y 84.
            (true, true) => SURVIVAL_TOP,
            (true, false) => CRAFT_H,
        }
    }

    /// v1.0 gap Track 3b: the open mount's screen layout (Java's
    /// `HorseInventoryScreen` or `NautilusInventoryScreen`).
    pub(super) fn mount_screen(&self) -> Option<crate::entity::mounts::MountScreen> {
        match self.body.container {
            Container::Minecart(id) => self.mobs.entities.mount_screen(id),
            _ => None,
        }
    }

    /// Vertical offset of the top section's middle row of slots.
    fn top_mid(&self) -> f32 {
        if self.shows_armor() { 1.5 * SLOT } else { SLOT }
    }

    pub(super) fn shows_palette(&self) -> bool {
        self.session.mode.is_creative() && self.body.container == Container::Inventory
    }

    /// Whether the search bar shows: on the inventory and storage screens,
    /// not on workstations where it would only add clutter.
    pub(super) fn shows_search(&self) -> bool {
        matches!(self.body.container, Container::Inventory | Container::Chest(_)) && !self.shows_palette()
    }

    pub(super) fn search_h(&self) -> f32 {
        if self.shows_search() { super::search::HEIGHT } else { 0.0 }
    }

    /// R14 (PRO-06): the panel's drawn left edge and width for a panel at
    /// `px`: the standard width, or the beacon's 230-wide image drawn
    /// around it so its inventory lines up (`BeaconScreen`).
    fn panel_span(&self, px: f32) -> (f32, f32) {
        if let Container::Beacon(_) = self.body.container {
            (px - super::beacon::JAVA_X, super::beacon::WIDTH)
        } else if let Container::Trading(_) = self.body.container {
            (px - super::trading::JAVA_X, super::trading::WIDTH)
        } else {
            (px, PANEL_W)
        }
    }

    /// Top-left corner and height of the inventory panel.
    pub(super) fn panel(&self, screen: (f32, f32)) -> (f32, f32, f32) {
        let h = PANEL_H + self.top_h() + self.search_h();
        // v1.0 R17c: the merchant's 276-wide image is centred
        // (`leftPos = (width - imageWidth) / 2`).
        if let Container::Trading(_) = self.body.container {
            let x = ((screen.0 - super::trading::WIDTH) / 2.0).floor() + super::trading::JAVA_X;
            return (x, ((screen.1 - h) / 2.0).floor(), h);
        }
        // v0.18 Track 5: beside an open recipe book, as Java moves the menu.
        (self.panel_left(screen.0), ((screen.1 - h) / 2.0).floor(), h)
    }

    pub(super) fn search_bounds(&self, screen: (f32, f32)) -> (f32, f32, f32) {
        let (x, y, _) = self.panel(screen);
        (x + 7.0, y + 4.0, PANEL_W - 14.0)
    }

    /// Screen positions of every slot on the inventory screen: the open
    /// container's slots (a crafting grid and its result outside creative, a
    /// furnace or a chest), a 3x9 grid (main inventory, or the block palette
    /// in creative) and the hotbar.
    pub(super) fn inventory_slots(&self, screen: (f32, f32)) -> Vec<(SlotRef, f32, f32)> {
        if self.shows_palette() {
            return self.creative_slots(screen);
        }
        let (px, py, _) = self.panel(screen);
        let py = py + self.search_h();
        let mut out = Vec::with_capacity(46);
        let top = if let Container::Trading(_) = self.body.container {
            // v1.0 R17c: `MerchantMenu`'s payment slots and result; the
            // offer buttons aren't slots (`trade_button_at`).
            use super::trading::{PAY, RESULT};
            out.push((SlotRef::TradePay(0), px + PAY[0].0, py + PAY[0].1));
            out.push((SlotRef::TradePay(1), px + PAY[1].0, py + PAY[1].1));
            out.push((SlotRef::TradeResult, px + RESULT.0, py + RESULT.1));
            self.top_h()
        } else if let Container::Chest(p) = self.body.container
            && super::crafter::is_crafter(&self.world, p)
        {
            // v0.17 Track C1: `CrafterMenu`'s grid (the result is drawn, not a slot).
            for i in 0..crate::world::crafter::SLOTS {
                let (x, y) = super::crafter::grid_slot(i);
                out.push((SlotRef::Chest(i), px + x, py + y));
            }
            self.top_h()
        } else if let Some(screen) = self.mount_screen() {
            // v1.0 gap Track 3b: `HorseInventoryMenu`'s and
            // `NautilusInventoryMenu`'s slots (frames a pixel up and left of
            // Java's corners): saddle and body down the left, the chest's
            // columns right of the mount.
            for (i, x, y) in screen.slots() {
                out.push((SlotRef::Chest(i), px + x - 1.0, py + y - 1.0));
            }
            self.top_h()
        } else if let Container::Mod(_) = self.body.container {
            for i in 0..self.open_container_count() {
                let (col, row) = ((i % 9) as f32, (i / 9) as f32);
                out.push((SlotRef::Chest(i), px + 7.0 + col * SLOT, py + 18.0 + row * SLOT));
            }
            self.top_h()
        } else if matches!(self.body.container, Container::Chest(_) | Container::Minecart(_)) {
            let count = self.open_container_count();
            let cols = if count == 9 { 3 } else { 9 };
            let offset = if count == 9 {
                3.0 * SLOT
            } else if count == 5 {
                2.0 * SLOT
            } else {
                0.0
            };
            for i in 0..count {
                out.push((
                    SlotRef::Chest(i),
                    px + 7.0 + offset + (i % cols) as f32 * SLOT,
                    py + 18.0 + (i / cols) as f32 * SLOT,
                ));
            }
            self.top_h()
        } else if let Container::Furnace(_) = self.body.container {
            // Input over fuel (with the flame between), the output past the arrow.
            let x = px + 7.0 + 3.0 * SLOT;
            out.push((SlotRef::FurnaceInput, x, py + 18.0));
            out.push((SlotRef::FurnaceFuel, x, py + 18.0 + 2.0 * SLOT));
            out.push((SlotRef::FurnaceOutput, px + 7.0 + 6.0 * SLOT, py + 18.0 + SLOT));
            CRAFT_H
        } else if let Container::Enchanting(_) = self.body.container {
            // Java's layout: item and lapis bottom left, offers to the right
            // (drawn as buttons; see `enchant_offer_rect`).
            out.push((SlotRef::EnchantItem, px + 14.0, py + 44.0));
            out.push((SlotRef::EnchantLapis, px + 34.0, py + 44.0));
            CRAFT_H
        } else if let Container::Anvil(_) | Container::Grindstone(_) = self.body.container {
            // Java's layout: input + input -> result (`AnvilMenu`'s slots at
            // y 47, frames a pixel up and left), under the name box.
            out.push((SlotRef::AnvilLeft, px + 26.0, py + 46.0));
            out.push((SlotRef::AnvilRight, px + 75.0, py + 46.0));
            out.push((SlotRef::AnvilResult, px + 133.0, py + 46.0));
            CRAFT_H
        } else if let Container::Smithing(_) = self.body.container {
            // Java 1.21: template, base, addition -> result.
            out.push((SlotRef::SmithTemplate, px + 15.0, py + 48.0));
            out.push((SlotRef::SmithBase, px + 33.0, py + 48.0));
            out.push((SlotRef::SmithAddition, px + 51.0, py + 48.0));
            out.push((SlotRef::SmithResult, px + 105.0, py + 48.0));
            CRAFT_H
        } else if super::workstations::is_workstation(self.body.container) {
            self.workstation_slots(px, py, &mut out);
            // R14 (PRO-06): `BeaconMenu`'s inventory sits lower, at y 137.
            if let Container::Beacon(_) = self.body.container { super::beacon::TOP_H } else { CRAFT_H }
        } else if let Container::Brewing(_) = self.body.container {
            // Java's layout: fuel top left, the ingredient over three
            // bottles in a fan.
            out.push((SlotRef::BrewFuel, px + 16.0, py + 18.0));
            out.push((SlotRef::BrewIngredient, px + 78.0, py + 18.0));
            for (i, (x, y)) in [(55.0, 52.0), (78.0, 59.0), (101.0, 52.0)].into_iter().enumerate() {
                out.push((SlotRef::BrewBottle(i), px + x, py + y));
            }
            CRAFT_H
        } else if self.shows_armor() {
            // v0.18 Track 4: `InventoryMenu`'s positions (Java's slot
            // corners; frames sit a pixel up and left): armor down the
            // left, the off-hand under the player preview, the 2x2 grid
            // and its result to the right.
            let at = |x: f32, y: f32| (px + x - 1.0, py + y - 1.0);
            for (i, piece) in ArmorPiece::ALL.into_iter().enumerate() {
                let (x, y) = at(8.0, 8.0 + i as f32 * SLOT);
                out.push((SlotRef::Armor(piece), x, y));
            }
            let (x, y) = at(77.0, 62.0);
            out.push((SlotRef::Offhand, x, y));
            for i in 0..4 {
                let (x, y) = at(98.0 + (i % 2) as f32 * SLOT, 18.0 + (i / 2) as f32 * SLOT);
                out.push((SlotRef::Craft(i), x, y));
            }
            let (x, y) = at(154.0, 28.0);
            out.push((SlotRef::CraftResult, x, y));
            self.top_h()
        } else if self.has_top_section() {
            let n = self.craft.size;
            // The grid sits left of centre, the result to its right past an
            // arrow; worn armor runs down the left edge.
            let gx = px + 7.0 + if n == 3 { SLOT } else { 2.0 * SLOT };
            let gy = py + 18.0 + self.top_mid() - (n - 1) as f32 * SLOT / 2.0;
            for i in 0..n * n {
                out.push((SlotRef::Craft(i), gx + (i % n) as f32 * SLOT, gy + (i / n) as f32 * SLOT));
            }
            out.push((SlotRef::CraftResult, px + 7.0 + 6.0 * SLOT, py + 18.0 + self.top_mid()));
            self.top_h()
        } else {
            0.0
        };
        let py = py + top;
        let grid = |i: usize| (px + 7.0 + (i % 9) as f32 * SLOT, py + 18.0 + (i / 9) as f32 * SLOT);
        for i in 0..27 {
            let (x, y) = grid(i);
            out.push((SlotRef::Inventory(HOTBAR_SLOTS + i), x, y));
        }
        for i in 0..HOTBAR_SLOTS {
            out.push((SlotRef::Inventory(i), px + 7.0 + i as f32 * SLOT, py + 18.0 + 3.0 * SLOT + 6.0));
        }
        out
    }

    /// Whether the mouse is off the inventory panel and the recipe book:
    /// clicking there throws the held stack out, like Minecraft.
    pub(super) fn cursor_off_panel(&self) -> bool {
        if self.shows_palette() {
            return self.creative_off_panel();
        }
        let scale = self.ui_scale();
        let (w, h) = self.ui_size();
        let screen = (w as f32 / scale, h as f32 / scale);
        let pointer = self.pointer_px();
        let mouse = (pointer.0 / scale, pointer.1 / scale);
        let (x, y, h) = self.panel(screen);
        // `AbstractRecipeBookScreen.hasClickedOutside`: the book and its
        // tabs aren't outside.
        let on_book = self.book_control().is_some();
        let (x, w) = self.panel_span(x);
        !Rect { x, y, w, h }.contains(mouse) && !on_book && !self.book_covers_menu()
    }

    pub(super) fn slot_under_cursor(&self) -> Option<SlotRef> {
        let scale = self.ui_scale();
        let (w, h) = self.ui_size();
        let pointer = self.pointer_px();
        let (mx, my) = (pointer.0 / scale, pointer.1 / scale);
        if self.shows_palette() {
            return self.creative_slot_at((w as f32 / scale, h as f32 / scale), (mx, my));
        }
        // A narrow screen's open recipe book covers the menu.
        if self.book_covers_menu() {
            return None;
        }
        if super::workstations::is_workstation(self.body.container) {
            let (px, py, _) = self.panel((w as f32 / scale, h as f32 / scale));
            if let Some(button) = self.work_button_at(px, py + self.search_h(), mx, my) {
                return Some(button);
            }
        }
        if let Container::Trading(_) = self.body.container {
            let (px, py, _) = self.panel((w as f32 / scale, h as f32 / scale));
            if let Some(button) = self.trade_button_at(px, py, mx, my) {
                return Some(button);
            }
        }
        if let Container::Enchanting(_) = self.body.container {
            let (px, py, _) = self.panel((w as f32 / scale, h as f32 / scale));
            for i in 0..3 {
                let (x, y, bw, bh) = enchant_offer_rect(px, py + self.search_h(), i);
                if mx >= x && mx < x + bw && my >= y && my < y + bh {
                    return Some(SlotRef::EnchantOffer(i));
                }
            }
        }
        self.inventory_slots((w as f32 / scale, h as f32 / scale))
            .into_iter()
            .find(|&(_, x, y)| mx >= x && mx < x + SLOT && my >= y && my < y + SLOT)
            .map(|(r, _, _)| r)
    }

    /// Right and top edges of the open screen, including the creative
    /// tabs. The recipe book sits at the left and moves the panel right.
    pub(super) fn notification_panel(&self, size: (f32, f32)) -> (f32, f32) {
        if self.shows_palette() {
            let (x, y) = self.creative_origin(size);
            return (x + super::creative::W, y - super::creative::TAB_RISE);
        }
        let (x, y, _) = self.panel(size);
        let (x, w) = self.panel_span(x);
        (x + w, y)
    }

    fn inventory_ui(&self, ui: &mut Ui) {
        let (sw, sh) = ui.size();
        if self.shows_palette() {
            self.creative_ui(ui);
            return;
        }
        let (px, py, panel_h) = self.panel((sw, sh));
        // v1.0 R17c: left of the drawn image (the merchant's and beacon's
        // are wider than the standard panel).
        let (bg_x, bg_w) = self.panel_span(px);
        effect_list_ui(ui, &self.session.vitals.effects, bg_x, py);
        style::panel(ui, bg_x, py, bg_w, panel_h);
        if self.shows_search() {
            self.search_ui(ui);
        }
        let py = py + self.search_h();
        let top_py = py;
        // v1.0 gap Track 3b: Java titles a mount's screen with its name.
        let mount_name = match self.body.container {
            Container::Minecart(id) if self.mount_screen().is_some() => self.mobs.entities.mount_name(id),
            _ => None,
        };
        let title = match (self.body.container, self.session.mode) {
            _ if mount_name.is_some() => mount_name.as_deref().unwrap_or_default(),
            (Container::CraftingTable(_), _) => "Crafting",
            // v1.1 Track 5: a block entity's custom name titles its screen
            // (`getDisplayName`; a double chest's halves in Java's order).
            (Container::Furnace(p), _) => self.world.container_display_name(p, "Furnace"),
            (Container::Chest(p), _) => self.world.container_display_name(p, container_title(self.world.get_block(p))),
            (Container::EnderChest(_), _) => "Ender Chest",
            (Container::Minecart(id), _) => self.mobs.entities.vehicle_title(id),
            (Container::Brewing(p), _) => self.world.container_display_name(p, "Brewing Stand"),
            (Container::Enchanting(p), _) => self.world.container_display_name(p, "Enchant"),
            // `container.repair`.
            (Container::Anvil(_), _) => "Repair & Name",
            (Container::Grindstone(_), _) => "Repair & Disenchant",
            (Container::Smithing(_), _) => "Upgrade Gear",
            (Container::Stonecutter(_) | Container::Loom(_) | Container::Cartography(_) | Container::Beacon(_), _) => {
                self.workstation_title()
            }
            // A mod's styled title is drawn below.
            // The inventory only labels its crafting grid.
            (Container::Trading(_) | Container::Mod(_) | Container::Inventory, _) => "",
        };
        if self.shows_armor() {
            // `InventoryScreen`: only the crafting grid is labelled, at (97, 8).
            style::title(ui, px + 97.0, py + 7.0, "Crafting");
        } else if let Container::Anvil(_) = self.body.container {
            // `AnvilScreen`'s title sits right of the hammer, at x 60.
            style::title(ui, px + 60.0, py + 6.0, title);
        } else if let Container::Cartography(_) = self.body.container {
            // v1.0 R17b: `CartographyTableScreen` raises its title 2 pixels.
            style::title(ui, px + 8.0, py + 4.0, title);
        } else if let Container::Beacon(_) = self.body.container {
            // R14: `BeaconScreen.extractLabels` draws only its two power
            // labels, no title.
        } else if let Container::Mod(id) = self.body.container {
            let title = self.session.mod_menu_as(id).map(|m| m.title()).unwrap_or_default();
            let title = super::mod_menus::title_line(&title, PANEL_W as i32 - 16);
            ui.styled_with(px + 8.0, py + 6.0, &title, style::srgb(token::TITLE_TEXT), false, 1.0);
        } else {
            style::title(ui, px + 8.0, py + 6.0, title);
        }
        if let Container::Trading(_) = self.body.container {
            self.trading_ui(ui, px, py);
        } else if let Container::Brewing(p) = self.body.container
            && let Some(b) = self.world.brewing_stand(p)
        {
            brewing_ui(ui, b, px, py, (self.started.elapsed().as_secs_f32() * 8.0) as u32);
        } else if let Container::Enchanting(_) = self.body.container {
            self.enchanting_ui(ui, px, py);
        } else if let Container::Anvil(_) | Container::Grindstone(_) = self.body.container {
            self.anvil_ui(ui, px, py);
        } else if let Container::Smithing(_) = self.body.container {
            self.smithing_ui(ui, px, py);
        } else if super::workstations::is_workstation(self.body.container) {
            self.workstation_ui(ui, px, py);
        } else if self.has_top_section()
            && !matches!(self.body.container, Container::Chest(_) | Container::Minecart(_) | Container::Mod(_))
        {
            // v0.18 Track 2: the arrow toward the result (Java's 24 x 16,
            // the survival inventory's smaller), filling with a furnace's
            // progress, and the furnace's flame between input and fuel.
            let furnace = match self.body.container {
                Container::Furnace(p) => self.world.furnace(p).cloned(),
                _ => None,
            };
            let progress = furnace.as_ref().map_or(0.0, |f| f.cook_progress());
            if self.shows_armor() {
                // Between Java's 2x2 grid and its result.
                style::arrow_sized(ui, (px + 135.0, py + 29.0, 16, 13), 0.0);
            } else {
                let result_y = py + 18.0 + self.top_mid();
                style::arrow(ui, px + 7.0 + 4.0 * SLOT + 6.0, result_y + 1.0, progress);
            }
            if let Some(f) = furnace {
                let (fx, fy) = (px + 7.0 + 3.0 * SLOT + 2.0, py + 18.0 + SLOT + 2.0);
                style::flame(ui, fx, fy, f.burn_progress());
            }
        }
        let py = py + self.top_h();
        if matches!(self.body.container, Container::Chest(_) | Container::Minecart(_) | Container::Mod(_)) {
            style::title(ui, px + 8.0, py + 6.0, "Inventory");
        }
        if self.shows_armor() {
            // v0.18 Track 4: `InventoryScreen`'s player, turning toward the pointer.
            let mouse = (self.cursor_px.0 / ui.scale, self.cursor_px.1 / ui.scale);
            ui.rect(px + 25.0, top_py + 7.0, 50.0, 71.0, style::srgb(token::OUTLINE));
            let bounds = (px + 26.0, top_py + 8.0, px + 75.0, top_py + 78.0);
            super::preview::player(
                ui,
                bounds,
                30.0,
                0.0625,
                mouse,
                self.inventory_appearance(),
                crate::render::portrait::Stance::from(&self.session.player),
            );
        }
        if let (Some(_), Container::Minecart(id)) = (self.mount_screen(), self.body.container) {
            // v1.0 gap Track 3b: `AbstractMountInventoryScreen`'s mount in
            // the dark box (26, 18) to (78, 70), size 17, turning toward the
            // pointer.
            let mouse = (self.cursor_px.0 / ui.scale, self.cursor_px.1 / ui.scale);
            ui.rect(px + 25.0, top_py + 17.0, 54.0, 54.0, style::srgb(token::OUTLINE));
            ui.rect(px + 26.0, top_py + 18.0, 52.0, 52.0, style::srgb(0x000000));
            if let Some(m) = self.mobs.entities.mount(id) {
                super::preview::mob(ui, m, (px + 26.0, top_py + 18.0, px + 78.0, top_py + 70.0), 17.0, 0.25, mouse);
            }
        }
        self.slots_ui(ui, px, top_py);
    }

    /// Every slot of the open screen with its stack, the hover highlight,
    /// the hovered stack's tooltip and the stack on the cursor (shared by
    /// the container screens and the creative screen).
    pub(super) fn slots_ui(&self, ui: &mut Ui, px: f32, top_py: f32) {
        let (sw, sh) = ui.size();
        let hovered = self.slot_under_cursor();
        let mount = self.mount_screen();
        let items = MenuItems {
            session: &self.session,
            container: self.body.container,
            dial: self.dial_of(&self.session.player),
        };
        for (r, x, y) in self.inventory_slots((sw, sh)) {
            // v0.18 Track 2: Java's slot frame, and the bigger frame of a
            // crafting or furnace result.
            // v1.0 R17b: the cartography table's result too.
            if matches!(r, SlotRef::CraftResult | SlotRef::FurnaceOutput | SlotRef::MapResult) && !self.shows_armor() {
                style::big_slot(ui, x, y);
            }
            style::slot(ui, x, y);
            // v1.0 final track F1: a dragged slot shows what it will hold
            // over Java's white highlight (`renderSlot` while quick crafting).
            let dragged = self.screen_mouse.preview.as_ref().and_then(|(p, _)| p.iter().find(|(s, ..)| *s == r));
            if dragged.is_some() {
                ui.rect(x + 1.0, y + 1.0, 16.0, 16.0, [1.0, 1.0, 1.0, 0.5]);
            }
            let stack = dragged.map(|(_, s, _)| *s).or_else(|| self.slot_stack(r));
            // Faint outline of what goes in an empty armor or lapis slot.
            let outline = match (r, stack) {
                // v1.0 gap Track 3b: a mount's saddle and body slots
                // (`container/slot/saddle`, `horse_armor`, `llama_armor`,
                // `nautilus_armor_inventory`).
                (SlotRef::Chest(i @ (0 | 1)), None) if mount.is_some() => mount_slot_sprite(mount, i),
                (SlotRef::Armor(p), None) => Item::armor(p, ArmorMaterial::Iron).icon_layer(),
                (SlotRef::Offhand, None) => Item::SHIELD.icon_layer(),
                (SlotRef::EnchantLapis, None) => Item::LAPIS_LAZULI.icon_layer(),
                (SlotRef::SmithTemplate, None) => Item::NETHERITE_UPGRADE.icon_layer(),
                (SlotRef::SmithBase, None) => Item::armor(ArmorPiece::Chestplate, ArmorMaterial::Diamond).icon_layer(),
                (SlotRef::SmithAddition, None) => Item::NETHERITE_INGOT.icon_layer(),
                (s, None) => Self::workstation_outline(s),
                _ => None,
            };
            if let Some(layer) = outline {
                slot_hint(ui, x + 1.0, y + 1.0, layer);
            }
            if let Some(stack) = stack {
                // v1.0 gap track 6: a hovered bundle holds up its selection.
                let chosen = (hovered == Some(r)).then(|| self.bundle_selected_stack(r, &stack)).flatten();
                if let Some(chosen) = chosen {
                    super::bundles::draw_open_bundle(ui, x, y, stack, chosen, items.dial);
                    draw_cooldown(ui, x, y, items.cooldown(Some(r), &stack));
                } else if dragged.is_some_and(|(.., full)| *full) {
                    // v1.0 second gap round R5: a share cut to the slot's
                    // limit shows its count in yellow (`renderSlot`).
                    items.draw(ui, (x, y), Some(r), stack, false, None);
                    let n = stack.count.to_string();
                    ui.text(x + 17.0 - Ui::text_width(&n), y + 9.0, &n, YELLOW);
                } else {
                    let used = if dragged.is_none() { self.used_slot_icon(r) } else { None };
                    // Merchant and mod menu counts can be prices, even in Creative.
                    let counts = used.is_some()
                        || self.session.mode.is_survival()
                        || matches!(self.body.container, Container::Trading(_) | Container::Mod(_));
                    items.draw(ui, (x, y), Some(r), stack, counts, used);
                }
            }
            if self.shows_search()
                && !self.search.query.trim().is_empty()
                && let Some(stack) = stack
            {
                if stack.item.matches_query(&self.search.query) {
                    ui.rect(x, y, SLOT, 1.0, [1.0, 0.85, 0.2, 1.0]);
                } else {
                    ui.rect(x + 1.0, y + 1.0, SLOT - 2.0, SLOT - 2.0, style::veil(0x101010, 0.7));
                }
            }

            if hovered == Some(r) {
                style::slot_highlight(ui, x, y);
            }
        }
        // v0.17 Track C1: the crafter's slot covers, indicator and preview.
        let crafter = match self.body.container {
            Container::Chest(p) if super::crafter::is_crafter(&self.world, p) => Some(p),
            _ => None,
        };
        if let Some(p) = crafter {
            self.crafter_ui(ui, p, px, top_py);
        }
        if hovered == Some(SlotRef::Destroy) {
            self.tooltip(ui, "Destroy Item");
        }
        let hovered_stack = hovered.and_then(|h| self.slot_stack(h));
        // v0.18 Track 5: the recipe book, its button and the ghost recipe.
        let recipe_hint = self
            .recipe_book_ui(ui, Instant::now())
            .or_else(|| hovered_stack.is_none().then(|| self.ghost_tooltip(hovered)).flatten());
        self.keyboard_focus_ui(ui);
        if let Some(hint) = recipe_hint {
            match hint {
                super::recipe_book::Hint::Text(text) => self.tooltip(ui, text),
                super::recipe_book::Hint::Item(stack, more) => self.recipe_tooltip(ui, stack, more),
            }
        } else if let (Some(p), Some(SlotRef::Chest(i)), None, None) =
            (crafter, hovered, hovered_stack, self.session.inventory.cursor)
            && !self.world.crafter_slot_disabled(p, i)
        {
            // `CrafterScreen`: `gui.togglable_slot`.
            self.tooltip(ui, "Click to disable slot");
        } else if let Some(SlotRef::EnchantOffer(i)) = hovered {
            self.offer_tooltip(ui, i);
        } else if let (Some(SlotRef::LoomChoice(i)), Container::Loom(_)) = (hovered, self.body.container)
            && let Some(text) = super::workstations::loom_choice_tooltip(&self.session, i)
        {
            // R15c (AUT-04c): `LoomScreen`: the hovered pattern in the dye's
            // colour (`<pattern>.<colour>`, white without a dye).
            self.tooltip(ui, &text);
        } else if hovered.is_none() && self.trade_restock_tooltip() {
            // v1.0 R17c: `merchant.deprecated` over the out-of-stock cross.
            self.tooltip(ui, "Villagers restock up to two times per day.");
        } else if let (Container::Beacon(_), Some(text)) =
            (self.body.container, hovered.and_then(|h| super::beacon::tooltip(&self.session, h)))
        {
            // R14: the power buttons' and Done/Cancel's tooltips.
            self.tooltip(ui, &text);
        } else if let Some(stack) = hovered_stack.filter(|s| {
            // v1.0 gap track 6b: `AbstractContainerScreen.extractTooltip`
            // shows a hovered stack's tooltip only with nothing held, or
            // when its tooltip image asks to (`showTooltipWithItemInHand`:
            // only the bundle's does).
            self.session.inventory.cursor.is_none() || voxelcraft::content::bundle::is_bundle(s.item)
        }) {
            self.stack_tooltip(ui, stack, hovered);
        }
        // The held stack follows the mouse.
        // v1.0 final track F1: during a drag it shows what will be left.
        let cursor = match &self.screen_mouse.preview {
            Some((_, left)) => {
                self.session.inventory.cursor.and_then(|c| (*left > 0).then_some(Stack { count: *left, ..c }))
            }
            None => self.session.inventory.cursor,
        };
        // v1.9 Track 8: eased toward the keyboard focus while the keyboard is in use.
        if let Some(stack) = cursor {
            items.draw(ui, self.carried_origin(ui.scale), None, stack, self.session.mode.is_survival(), None);
        } else if let (Some(held), Some((_, 0))) = (self.session.inventory.cursor, &self.screen_mouse.preview) {
            // Keep the yellow "0" hint. Java 26.4.1's `extractCarriedItem`
            // passes an empty stack at zero, so there are no decorations.
            let (x, y) = self.carried_origin(ui.scale);
            draw_model(ui, x, y, held, items.dial);
            ui.text(x + 17.0 - Ui::text_width("0"), y + 9.0, "0", YELLOW);
        }
    }

    /// The stack a slot of the open screen shows.
    pub(super) fn slot_stack(&self, slot: SlotRef) -> Option<Stack> {
        match slot {
            SlotRef::Inventory(i) => self.session.inventory.get(i),
            SlotRef::Palette(stack) => Some(stack),
            SlotRef::PaletteEmpty | SlotRef::Destroy => None,
            SlotRef::Craft(i) => self.craft.cells[i],
            SlotRef::CraftResult => super::screen::crafting_result(
                &self.craft,
                &self.world,
                &self.session,
                self.gamerules.bool("limited_crafting"),
            ),
            SlotRef::Armor(p) => self.session.inventory.armor[p as usize],
            SlotRef::Offhand => self.session.inventory.offhand,
            f => self.container_slot(f),
        }
    }

    /// Contents of a furnace or chest slot on the open screen.
    fn container_slot(&self, slot: SlotRef) -> Option<Stack> {
        // v1.0 R17c: an offer button shows the stack under the pointer
        // (its tooltip's), the payment slots the player's work slots.
        if let Container::Trading(_) = self.body.container {
            match slot {
                SlotRef::Trade(i) => return self.trade_tooltip_stack(i),
                SlotRef::TradePay(i) => return self.session.work[i],
                SlotRef::TradeResult => return self.trade_result(),
                _ => {}
            }
        }
        if let (Container::Minecart(id), SlotRef::Chest(i)) = (self.body.container, slot) {
            return self.mobs.entities.vehicle_slots(id)?.get(i).copied().flatten();
        }
        if let (Container::Chest(p), SlotRef::Chest(i)) = (self.body.container, slot) {
            return self.world.chest_slot(p, i);
        }
        if let (Container::Mod(id), SlotRef::Chest(i)) = (self.body.container, slot) {
            return self.session.mod_menu_as(id)?.stack(i);
        }
        if super::workstations::is_workstation_slot(slot) {
            return self.workstation_slot(slot);
        }
        match slot {
            SlotRef::EnchantItem => return self.session.work[0],
            SlotRef::EnchantLapis | SlotRef::AnvilRight => return self.session.work[1],
            SlotRef::AnvilLeft => return self.session.work[0],
            SlotRef::AnvilResult => return self.anvil_preview().map(|(r, _)| r.output),
            SlotRef::SmithTemplate => return self.session.work[0],
            SlotRef::SmithBase => return self.session.work[1],
            SlotRef::SmithAddition => return self.session.work[2],
            SlotRef::SmithResult => return self.smithing_result(),
            _ => {}
        }
        if let Container::Brewing(p) = self.body.container {
            let b = self.world.brewing_stand(p)?;
            return match slot {
                SlotRef::BrewBottle(i) => b.bottles[i],
                SlotRef::BrewIngredient => b.ingredient,
                SlotRef::BrewFuel => b.fuel,
                _ => None,
            };
        }
        let Container::Furnace(p) = self.body.container else { return None };
        let f = self.world.furnace(p)?;
        match slot {
            SlotRef::FurnaceInput => f.input,
            SlotRef::FurnaceFuel => f.fuel,
            SlotRef::FurnaceOutput => f.output,
            _ => None,
        }
    }

    pub(super) fn tooltip(&self, ui: &mut Ui, text: &str) {
        self.tooltip_coloured(ui, &Text::plain(capitalize(text)), WHITE);
    }

    /// v1.9 Track 6: whether `hovered` is the chest slot the jukebox under
    /// the open chest plays next (`JukeboxScreen.createSlotTooltip`; the
    /// screen opens for a single chest's own menu, `ChestBlockEntity
    /// .createMenu`, over any jukebox).
    pub(super) fn playing_next(&self, hovered: Option<SlotRef>) -> bool {
        let (Container::Chest(p), Some(SlotRef::Chest(i))) = (self.body.container, hovered) else { return false };
        let single = self
            .world
            .get_block(p)
            .and_then(crate::world::double_chest::state)
            .is_some_and(|s| s.ty == crate::world::double_chest::ChestType::Single);
        single && self.world.jukebox_playing_next(p - glam::IVec3::Y) == Some(i)
    }

    /// [`Self::tooltip`] with the name in `colour` (an item's rarity
    /// colour) wherever its own styles set none (v1.8 Track 5).
    fn tooltip_coloured(&self, ui: &mut Ui, text: &Text, colour: Color) {
        let (sw, sh) = ui.size();
        let w = Ui::styled_width(text);
        let (ox, oy) = self.tooltip_origin(ui, w, 8.0);
        let x = ox.min(sw - w - 6.0).max(4.0).floor();
        let y = oy.clamp(4.0, (sh - 12.0).max(4.0)).floor();
        style::tooltip_box(ui, x, y, w, 8.0);
        ui.styled(x, y, text, colour);
    }

    /// The enchanting table's offers: rune words, a lapis count badge and
    /// the level cost (green if affordable); greyed out when it can't be
    /// taken. Hovering one shows its clue and price.
    fn enchanting_ui(&self, ui: &mut Ui, px: f32, py: f32) {
        let offers = self.enchant_offers();
        let names = super::enchanting::rune_words(self.session.vitals.xp.seed, offers);
        let hovered = self.slot_under_cursor();
        for (i, (offer, name)) in offers.into_iter().zip(names).enumerate() {
            let (x, y, w, h) = enchant_offer_rect(px, py, i);
            let usable = self.can_take_offer(i, offer);
            let lit = usable && hovered == Some(SlotRef::EnchantOffer(i));
            let face = match (offer.cost > 0, usable, lit) {
                (false, _, _) => [0.55, 0.5, 0.5, 1.0],
                (true, false, _) => [0.6, 0.55, 0.5, 1.0],
                (true, true, false) => [0.72, 0.66, 0.55, 1.0],
                (true, true, true) => [0.82, 0.76, 0.6, 1.0],
            };
            ui.rect(x, y, w, h, [0.3, 0.3, 0.3, 1.0]);
            ui.rect(x + 1.0, y + 1.0, w - 2.0, h - 2.0, face);
            if offer.cost == 0 {
                continue;
            }
            // The lapis price: a dark badge with 1-3 pips.
            ui.rect(x + 2.0, y + 2.0, 15.0, 15.0, if usable { [0.16, 0.3, 0.7, 1.0] } else { [0.3, 0.3, 0.35, 1.0] });
            for p in 0..=i {
                ui.rect(x + 4.0 + 4.0 * p as f32, y + 8.0, 3.0, 3.0, [0.85, 0.9, 1.0, 1.0]);
            }
            super::enchanting::draw_label(ui, (x, y), &name, offer.cost, usable);
        }
    }

    /// The anvil's plus and arrow, and Java's cost line: green "Enchantment
    /// Cost: n" (red if short of levels) or "Too Expensive!".
    fn anvil_ui(&self, ui: &mut Ui, px: f32, py: f32) {
        // v0.18 Track 2: a plus between the inputs and an arrow to the
        // result, at Java's offsets (the slots' row is 46 down).
        style::plus(ui, px + 53.0, py + 49.0);
        style::arrow(ui, px + 101.0, py + 47.0, 0.0);
        let grindstone = matches!(self.body.container, Container::Grindstone(_));
        if !grindstone {
            self.anvil_name_ui(ui, px, py);
        }
        let Some((result, too_expensive)) = self.anvil_preview() else {
            // `extractErrorIcon`: an input but nothing to take.
            if self.session.work[0].is_some() || self.session.work[1].is_some() {
                style::error_cross(ui, px + 99.0, py + 45.0);
            }
            return;
        };
        if grindstone || result.cost == 0 {
            return;
        }
        // `AnvilScreen.extractLabels`: green, or red when too expensive or
        // short of levels, on a dark backing to the panel's right edge.
        let (text, colour) = if too_expensive {
            ("Too Expensive!".to_string(), token::COST_TEXT_SHORT)
        } else if self.session.mode.is_survival() && self.session.vitals.xp.level < result.cost {
            (format!("Enchantment Cost: {}", result.cost), token::COST_TEXT_SHORT)
        } else {
            (format!("Enchantment Cost: {}", result.cost), token::COST_TEXT)
        };
        let x = (px + PANEL_W - 8.0 - Ui::text_width(&text) - 2.0).floor();
        ui.rect(x - 2.0, py + 67.0, px + PANEL_W - 8.0 - (x - 2.0), 12.0, style::argb(0x4F00_0000));
        ui.text(x, py + 69.0, &text, style::srgb(colour));
    }

    /// Smithing's arrow and invalid-recipe cross. Slot outlines explain the
    /// template/base/addition order without reproducing Java's full artwork.
    fn smithing_ui(&self, ui: &mut Ui, px: f32, py: f32) {
        style::arrow(ui, px + 76.0, py + 49.0, 0.0);
        if self.session.work.iter().all(Option::is_some) && self.smithing_result().is_none() {
            style::error_cross(ui, px + 74.0, py + 46.0);
        }
    }

    /// Java's offer tooltip: the clue enchantment with "...?", then the
    /// lapis and levels it costs (red when short).
    pub(super) fn offer_tooltip(&self, ui: &mut Ui, i: usize) {
        let offer = self.enchant_offers()[i];
        let Some((e, level)) = offer.clue else { return };
        let creative = self.session.mode.is_creative();
        let mut lines = vec![(format!("{} . . . ?", e.describe(level)), WHITE)];
        if !creative {
            let lapis = self.session.work[1].map_or(0, |s| s.count) as usize;
            let red = [1.0, 0.33, 0.33, 1.0];
            let grey = [0.67, 0.67, 0.67, 1.0];
            if self.session.vitals.xp.level < offer.cost {
                lines.push((format!("Enchantment Level Requirement: {}", offer.cost), red));
            } else {
                let n = i + 1;
                let plural = |s: &str| if n == 1 { s.to_string() } else { format!("{s}s") };
                lines.push((format!("{n} {}", plural("Lapis Lazuli")), if lapis > i { grey } else { red }));
                lines.push((format!("{n} {}", plural("Enchantment Level")), grey));
            }
        }
        let w = lines.iter().map(|(l, _)| Ui::text_width(l)).fold(0.0, f32::max);
        let h = 3.0 + 11.0 * lines.len() as f32;
        let (sw, sh) = ui.size();
        let (ox, oy) = self.tooltip_origin(ui, w, h);
        let x = ox.min(sw - w - 6.0).max(3.0);
        let y = oy.clamp(3.0, (sh - h).max(3.0));
        style::tooltip_box(ui, x.floor(), y.floor(), w, h - 3.0);
        for (n, (line, colour)) in lines.iter().enumerate() {
            ui.text(x, y + 11.0 * n as f32, line, *colour);
        }
    }
}

/// Small integer hash for HUD jitter.
/// v1.0 R2: one `Hud.HeartType` sprite (`getSprite(isHardcore, isHalf,
/// isBlink)`) in the game's own heart art, which has no separate textures
/// for most of Java's 48 sprites: poisoned and withered hearts recolour the
/// frozen heart (each with its own highlight), a blinking sprite is the
/// heart washed white, and a hardcore heart carries a second highlight on
/// its right lobe.
fn heart_sprite(ui: &mut Ui, x: f32, y: f32, size: f32, s: super::hearts::Sprite, hardcore: bool) {
    use super::hearts::HeartType as H;
    let frozen = if s.half { tex::HEART_FROZEN_HALF } else { tex::HEART_FROZEN_FULL };
    // (layer, tint, highlight colour)
    let (layer, tint, highlight): (u16, [f32; 3], [f32; 3]) = match s.kind {
        H::Container => (tex::HEART_EMPTY, [1.0; 3], [0.55, 0.3, 0.3]),
        H::Normal => (if s.half { tex::HEART_HALF } else { tex::HEART_FULL }, [1.0; 3], [1.0, 0.67, 0.67]),
        H::Frozen => (frozen, [1.0; 3], [0.86, 0.99, 1.0]),
        H::Absorbing => {
            (if s.half { tex::HEART_ABSORBING_HALF } else { tex::HEART_ABSORBING_FULL }, [1.0; 3], [1.0, 0.96, 0.67])
        }
        // Frozen's blue (93, 190, 233) to a sickly green (120, 150, 30).
        H::Poisoned => (frozen, [1.29, 0.79, 0.13], [0.85, 0.95, 0.35]),
        // To a dark grey (75, 75, 75), with a light grey highlight.
        H::Withered => (frozen, [0.81, 0.39, 0.32], [0.67, 0.67, 0.67]),
    };
    let [r, g, b] = tint;
    ui.icon(x, y, size, layer, [r, g, b, 1.0]);
    // The texture's highlight sits at x 0..6, y 3..6 of 16; a half heart's
    // fill is its left half.
    let [hr, hg, hb] = highlight;
    if matches!(s.kind, H::Withered | H::Poisoned) {
        ui.icon_shape(x, y, size, layer, [0.0, 3.0 / 16.0, 6.0 / 16.0, 6.0 / 16.0], [hr, hg, hb, 1.0]);
    }
    if hardcore && s.kind != H::Container && !s.half {
        ui.icon_shape(x, y, size, layer, [9.0 / 16.0, 3.0 / 16.0, 12.0 / 16.0, 5.0 / 16.0], [hr, hg, hb, 1.0]);
    }
    if s.blinking {
        let right = if s.half && s.kind != H::Container { 0.5 } else { 1.0 };
        ui.icon_shape(x, y, size, layer, [0.0, 0.0, right, 1.0], [1.0, 1.0, 1.0, 0.55]);
    }
}

fn hash(a: u32, b: u32) -> u32 {
    let mut h = a.wrapping_mul(0x9E37_79B9) ^ b.wrapping_mul(0x85EB_CA6B);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^ (h >> 12)
}

/// v1.0 gap Track 3b: the empty sprite of a mount screen's saddle (`slot`
/// 0) or body slot (1). v1.12 Track 4: Java's `container/slot/saddle`,
/// `horse_armor` and `llama_armor` sprites (this game's own art); the
/// nautilus's body slot keeps its armor icon's shape.
pub(super) fn mount_slot_sprite(screen: Option<crate::entity::mounts::MountScreen>, slot: usize) -> Option<u16> {
    use crate::entity::mounts::MountArmor;
    use voxelcraft::content::mount_slots;
    match (slot, screen?.armor) {
        (0, _) => Some(mount_slots::SADDLE),
        (_, Some(MountArmor::Horse)) => Some(mount_slots::HORSE_ARMOR),
        (_, Some(MountArmor::Llama)) => Some(mount_slots::LLAMA_ARMOR),
        (_, Some(MountArmor::Nautilus)) => voxelcraft::equipment::IRON_NAUTILUS_ARMOR.icon_layer(),
        (_, None) => None,
    }
}

/// The guide's hint in an empty slot at (x, y): the expected piece's
/// silhouette at half alpha, pale on the slot's grey. v1.12 Track 4: a
/// mount's slot sprites are drawn as they are (`blitSprite`).
pub(super) fn slot_hint(ui: &mut Ui, x: f32, y: f32, layer: u16) {
    if voxelcraft::content::mount_slots::is_sprite(layer) {
        ui.icon(x, y, 16.0, layer, WHITE);
    } else {
        ui.icon_shape(x, y, 16.0, layer, [0.0, 0.0, 1.0, 1.0], style::srgba(0xE0E0E0, 0.5));
    }
}

pub(super) fn capitalize(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}

/// "Eating" and the bite's progress, below the crosshair at (cx, cy).
pub(super) fn eating_bar(ui: &mut Ui, cx: f32, cy: f32, progress: f32) {
    ui.text(cx - Ui::text_width("Eating") / 2.0, cy + 14.0, "Eating", WHITE);
    ui.rect(cx - 30.0, cy + 25.0, 60.0, 5.0, [0.0, 0.0, 0.0, 0.7]);
    ui.rect(cx - 29.0, cy + 26.0, 58.0 * progress.clamp(0.0, 1.0), 3.0, [0.96, 0.72, 0.3, 1.0]);
}

/// Java's crosshair attack indicator, 16 pixels wide just below the
/// crosshair at (cx, cy): a bar filling in 17ths, or a small full mark.
pub(super) fn attack_indicator(ui: &mut Ui, cx: f32, cy: f32, indicator: voxelcraft::session::combat::AttackIndicator) {
    use voxelcraft::session::combat::AttackIndicator;
    let (x, y) = (cx - 8.0, cy + 9.0);
    match indicator {
        AttackIndicator::Charging(scale) => {
            let filled = (scale * 17.0).floor().min(16.0);
            ui.rect(x, y, 16.0, 4.0, [0.15, 0.15, 0.15, 0.7]);
            ui.rect(x, y, filled, 4.0, [1.0, 1.0, 1.0, 0.85]);
        }
        AttackIndicator::Full => {
            // Original mark: a short bar with a raised centre.
            ui.rect(x + 2.0, y + 2.0, 12.0, 2.0, [1.0, 1.0, 1.0, 0.85]);
            ui.rect(x + 7.0, y - 1.0, 2.0, 3.0, [1.0, 1.0, 1.0, 0.85]);
        }
    }
}

/// The hotbar's width: nine 20-pixel slots and the frame.
const HOTBAR_WIDTH: f32 = 20.0 * 9.0 + 2.0;

/// v1.0 Track 9: Java's hotbar attack indicator, an 18-pixel square at
/// (x, y) filling from the bottom in 19ths of the charge (original art).
pub(super) fn hotbar_attack_indicator(ui: &mut Ui, x: f32, y: f32, scale: f32) {
    let progress = (scale * 19.0).floor().clamp(0.0, 18.0);
    ui.rect(x, y, 18.0, 18.0, [0.0, 0.0, 0.0, 0.6]);
    ui.rect(x + 1.0, y + 18.0 - progress, 16.0, progress, [1.0, 1.0, 1.0, 0.85]);
}

/// Bow draw strength under the crosshair at (cx, cy); gold when full.
pub(super) fn bow_bar(ui: &mut Ui, cx: f32, cy: f32, power: f32) {
    let full = power >= 1.0;
    ui.rect(cx - 12.0, cy + 12.0, 24.0, 4.0, [0.0, 0.0, 0.0, 0.7]);
    let colour = if full { [1.0, 0.95, 0.5, 1.0] } else { [0.85, 0.85, 0.85, 1.0] };
    ui.rect(cx - 11.0, cy + 13.0, 22.0 * power, 2.0, colour);
}

/// Original frost at the screen edge, opacity follows Java's percentFrozen.
pub(super) fn frozen_overlay(ui: &mut Ui, w: f32, h: f32, ticks: u16) {
    let k = f32::from(ticks.min(140)) / 140.0;
    if k == 0.0 {
        return;
    }
    for i in 0..8 {
        let t = i as f32;
        let color = [0.76, 0.90, 0.98, k * (0.12 - t * 0.012)];
        ui.rect(t * 2.0, t * 2.0, w - t * 4.0, 2.0, color);
        ui.rect(t * 2.0, h - (t + 1.0) * 2.0, w - t * 4.0, 2.0, color);
        ui.rect(t * 2.0, 16.0, 2.0, (h - 32.0).max(0.0), color);
        ui.rect(w - (t + 1.0) * 2.0, 16.0, 2.0, (h - 32.0).max(0.0), color);
    }
}

/// `Hud.extractSpyglassOverlay`: the scope, a square `min(width, height)`
/// times `scopeScale` on a side, with black around it. `scopeScale` eases
/// from 0.5 toward 1.125 by half the distance a tick, approximated here
/// from the ticks the spyglass has been up. The scope art is original: a
/// dark ring and a faint crosshair.
pub(super) fn spyglass_overlay(ui: &mut Ui, sw: f32, sh: f32, ticks: u32) {
    use voxelcraft::content::spyglass::{SCOPE_EASE_PER_TICK, SCOPE_START, SCOPE_TARGET};
    let scale = SCOPE_TARGET - (SCOPE_TARGET - SCOPE_START) * (-SCOPE_EASE_PER_TICK * ticks as f32).exp();
    let side = (sw.min(sh) * scale).floor();
    let (left, top) = (((sw - side) / 2.0).floor(), ((sh - side) / 2.0).floor());
    let black = [0.0, 0.0, 0.0, 1.0];
    ui.rect(0.0, 0.0, sw, top.max(0.0), black);
    ui.rect(0.0, top + side, sw, (sh - top - side).max(0.0), black);
    ui.rect(0.0, top, left.max(0.0), side, black);
    ui.rect(left + side, top, (sw - left - side).max(0.0), side, black);
    // The lens: black outside a circle, drawn as horizontal spans.
    let r = side / 2.0;
    let (cx, cy) = (left + r, top + r);
    let rows = side.max(1.0) as i32;
    for i in 0..rows {
        let y = top + i as f32;
        let dy = (y + 0.5 - cy) / r;
        let half = if dy.abs() < 1.0 { r * (1.0 - dy * dy).sqrt() } else { 0.0 };
        ui.rect(left, y, (r - half).max(0.0), 1.0, black);
        ui.rect(cx + half, y, (r - half).max(0.0), 1.0, black);
    }
    let faint = [0.0, 0.0, 0.0, 0.35];
    ui.rect(cx - r * 0.25, cy, r * 0.5, 1.0, faint);
    ui.rect(cx, cy - r * 0.25, 1.0, r * 0.5, faint);
}

#[cfg(test)]
mod tests {
    use super::*;
    use voxelcraft::content::chorus::CHORUS_FRUIT;
    use voxelcraft::world::trial::WIND_CHARGE;

    /// Bounds of cooldown quads in UI pixels, with a 512 by 256 HUD.
    fn veils(draw: impl FnOnce(&mut Ui)) -> Vec<[f32; 4]> {
        let mut ui = Ui::with_scale(512.0, 256.0, 1.0);
        draw(&mut ui);
        let x = |v: &UiVertex| (1.0 + v.pos[0]) * 256.0;
        let y = |v: &UiVertex| (1.0 - v.pos[1]) * 128.0;
        let (quads, _) = ui.verts.as_chunks::<6>();
        quads
            .iter()
            .filter(|q| q[0].layer == crate::render::ui::SOLID && q[0].color == [1.0, 1.0, 1.0, 127.0 / 255.0])
            .map(|q| [x(&q[0]), y(&q[0]), x(&q[2]), y(&q[2])])
            .collect()
    }

    #[test]
    fn both_hands_show_the_items_own_timer_on_either_side_of_the_hotbar() {
        let (mut game, dir) = crate::app::server::tests::open_test_server("hud-cooldowns");
        game.server = None;
        game.session.inventory = Default::default();
        let bar = |game: &Game| veils(|ui| game.hotbar_ui(ui, Instant::now()));
        game.session.vitals.pearl_cooldown = 0.5;
        game.session.vitals.wind_charge_cooldown = 0.125;
        game.session.vitals.chorus_cooldown = 1.0;
        game.session.vitals.horn_cooldown = 5.25;
        for (item, height) in [
            (Item::ENDER_PEARL, 8.0),
            (WIND_CHARGE, 4.0),
            (CHORUS_FRUIT, 16.0),
            (Item::GOAT_HORN, 12.0),
            (Item(Item::GOAT_HORN.0 + 7), 12.0),
        ] {
            let stack = Some(Stack::new(item, 1));
            game.session.inventory.slots[0] = stack;
            game.session.inventory.offhand = stack;
            for (left, off) in [(false, 144.0), (true, 352.0)] {
                game.settings.left_handed = left;
                let top = 251.0 - height;
                assert_eq!(bar(&game), [[168.0, top, 184.0, 251.0], [off, top, off + 16.0, 251.0]], "{item:?}");
            }
        }
        let stick = Stack::new(Item::STICK, 1);
        game.session.inventory.slots[0] = None;
        game.session.inventory.offhand = Some(stick);
        assert!(bar(&game).is_empty());
        game.session.vitals.cooldowns.start(&stick, 20);
        game.session.vitals.cooldowns.tick(0.5);
        assert_eq!(bar(&game), [[352.0, 243.0, 368.0, 251.0]]);
        game.session.vitals.cooldowns.tick(0.5);
        assert!(bar(&game).is_empty());

        // A shared group and the pearl's own timer can overlap. Draw one
        // veil for the larger fraction, rounding a partial row up.
        let pearl = Stack::new(Item::ENDER_PEARL, 3);
        game.session.inventory.offhand = Some(pearl);
        game.session.vitals.cooldowns.start(&pearl, 20);
        game.session.vitals.cooldowns.tick(0.4);
        assert_eq!(bar(&game), [[352.0, 241.0, 368.0, 251.0]]);
        game.session.vitals.cooldowns.tick(0.5);
        assert_eq!(bar(&game), [[352.0, 243.0, 368.0, 251.0]]);
        let shield = Stack::new(Item::SHIELD, 1);
        assert_eq!(item_cooldown(&game.session.vitals, 0.75, &shield), 0.75);
        drop(game);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn offhand_in_each_open_inventory_uses_its_own_players_timer() {
        let (mut game, dir) = crate::app::server::tests::open_test_server("inventory-cooldowns");
        game.server = None;
        game.session.mode = GameMode::Survival;
        game.session.inventory = Default::default();
        game.session.inventory.offhand = Some(Stack::new(Item::ENDER_PEARL, 3));
        game.session.vitals.pearl_cooldown = 0.5;
        game.body.container = Container::Inventory;
        game.toggle_inventory();
        let (x, y, _) = game.panel((512.0, 256.0));
        let y = y + game.search_h();
        let hands = veils(|ui| game.slots_ui(ui, x, y));
        assert_eq!(hands, [[x + 77.0, y + 70.0, x + 93.0, y + 78.0]]);

        // Split screen copies the inventory here, but each seat has its own
        // timers. The host's active cooldown mustn't reach the other view.
        game.lan.profile = "Host".into();
        game.virtual_pad("inventory");
        let name = game.pads.names().next().unwrap().to_owned();
        let menu = game.pad_menu(&name).unwrap();
        let seat = |game: &Game| veils(|ui| game.pad_menu_ui(ui, &name, menu));
        assert!(seat(&game).is_empty());
        game.agents.players.get_mut(&name).unwrap().agent.session.vitals.pearl_cooldown = 0.25;
        let hands = seat(&game);
        assert_eq!(hands.len(), 1);
        let [_, top, _, bottom] = hands[0];
        assert_eq!(bottom - top, 4.0);
        drop(game);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn chest_drag_and_carried_stacks_keep_the_viewers_cooldown() {
        use crate::app::clicks::ScreenDrag;
        use crate::app::pad_menu::{Menu, Tab};
        use crate::inventory::clicks::Drag;
        use crate::world::block::Block;

        let (mut game, dir) = crate::app::server::tests::open_test_server("chest-cooldowns");
        game.server = None;
        game.session.mode = GameMode::Survival;
        game.session.inventory = Default::default();
        game.session.player.pos = glam::DVec3::new(4.5, 64.0, 6.5);
        let chest = glam::IVec3::new(4, 64, 4);
        game.world.load_test_column(glam::IVec2::ZERO, 63);
        assert!(game.world.set_block(chest, Block::CHEST));
        let pearls = |n| Some(Stack::new(Item::ENDER_PEARL, n));
        assert!(game.world.set_chest_slot(chest, 0, pearls(15)));
        game.open_chest(chest);
        game.cursor_px = (80.0, 60.0);
        game.session.inventory.cursor = pearls(5);
        game.session.vitals.pearl_cooldown = 0.5;
        let (x, y, _) = game.panel((512.0, 256.0));
        let y = y + game.search_h();
        let stored = [x + 8.0, y + 27.0, x + 24.0, y + 35.0];
        let carried = [72.0, 60.0, 88.0, 68.0];
        assert_eq!(veils(|ui| game.slots_ui(ui, x, y)), [stored, carried]);

        // The two shares are capped at 16 in the chest and uncapped in
        // the inventory. The two pearls left on the cursor still cool.
        game.screen_mouse.drag = Some(ScreenDrag {
            button: winit::event::MouseButton::Left,
            kind: Drag::Even,
            slots: vec![SlotRef::Chest(0), SlotRef::Inventory(9)],
        });
        game.screen_mouse.preview = game.drag_preview();
        let dragged = veils(|ui| {
            game.slots_ui(ui, x, y);
            let veil = ui.verts.iter().position(|v| v.color == [1.0, 1.0, 1.0, 127.0 / 255.0]).unwrap();
            let yellow = ui.verts.iter().position(|v| v.color == YELLOW).unwrap();
            assert!(veil < yellow, "the capped count must be on top");
        });
        let inventory = [x + 8.0, y + 95.0, x + 24.0, y + 103.0];
        assert_eq!(dragged, [stored, inventory, carried]);
        game.session.inventory.cursor = pearls(2);
        game.screen_mouse.preview = game.drag_preview();
        assert_eq!(veils(|ui| game.slots_ui(ui, x, y)), [stored, inventory], "empty cursor");

        // The same chest and a copy of the cursor in the other view.
        game.lan.profile = "Host".into();
        game.virtual_pad("none");
        let name = game.pads.names().next().unwrap().to_owned();
        let menu = Menu::Items { tab: Tab::Chest(chest), col: 1, row: 0 };
        let seat = |game: &Game| veils(|ui| game.pad_menu_ui(ui, &name, menu));
        assert!(seat(&game).is_empty());
        game.agents.players.get_mut(&name).unwrap().agent.session.vitals.pearl_cooldown = 0.25;
        assert_eq!(seat(&game), [[176.0, 79.0, 192.0, 83.0], [200.0, 85.0, 216.0, 89.0]]);
        drop(game);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_trading_screen_keeps_a_capped_inventory_share_yellow_over_its_cooldown() {
        use crate::app::clicks::ScreenDrag;
        use crate::app::server::tests::{open_test_server, test_merchant};
        use crate::inventory::clicks::Drag;

        let (mut game, dir) = open_test_server("trading-drag");
        game.server = None;
        game.session.mode = GameMode::Survival;
        game.session.inventory = Default::default();
        let id = test_merchant(&mut game.mobs.entities, game.session.player.pos + glam::DVec3::X);
        game.open_merchant(id);
        assert!(matches!(game.body.container, Container::Trading(_)));
        game.cursor_px = (20., 20.);
        game.session.inventory.slots[9] = Some(Stack::new(Item::ENDER_PEARL, 15));
        game.session.inventory.cursor = Some(Stack::new(Item::ENDER_PEARL, 5));
        game.session.vitals.pearl_cooldown = 0.5;
        game.screen_mouse.drag = Some(ScreenDrag {
            button: winit::event::MouseButton::Left,
            kind: Drag::Even,
            slots: vec![SlotRef::Inventory(9), SlotRef::Inventory(10)],
        });
        game.screen_mouse.preview = game.drag_preview();
        let (x, y, _) = game.panel((512., 256.));
        let overlays = veils(|ui| {
            game.slots_ui(ui, x, y + game.search_h());
            let veil = ui.verts.iter().position(|v| v.color == [1., 1., 1., 127. / 255.]).unwrap();
            let count = ui.verts.iter().position(|v| v.color == YELLOW).unwrap();
            assert!(veil < count);
        });
        assert_eq!(overlays.len(), 3, "both shares and the cursor");
        drop(game);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn mod_menu_items_show_group_cooldowns_but_buttons_and_pictures_do_not() {
        use voxelcraft::entity::PlayerId;
        use voxelcraft::session::menus::{MenuSpec, Rule, Slot};

        let (mut game, dir) = crate::app::server::tests::open_test_server("mod-menu-cooldowns");
        game.server = None;
        game.session.inventory = Default::default();
        game.lan.profile = "Host".into();
        game.virtual_pad("none");
        let name = game.pads.names().next().unwrap().to_owned();
        let id = game.agents.players[&name].id;
        let stick = Stack::new(Item::STICK, 1);
        let slots = Rule::ALL.map(|rule| Slot::new(rule, stick)).to_vec();
        let spec = MenuSpec { owner: "shop".into(), name: "shop".into(), rows: 1, slots, ..Default::default() };
        let menu = game.mod_menus.create(spec).unwrap();
        game.open_mod_menu(id, menu).unwrap();
        let seat = game.pad_menu(&name).unwrap();
        let timers = &mut game.agents.players.get_mut(&name).unwrap().agent.session.vitals.cooldowns;
        timers.start(&stick, 20);
        timers.tick(0.75);
        let items = veils(|ui| game.pad_menu_ui(ui, &name, seat));
        assert_eq!(items, [[176.0, 97.0, 192.0, 101.0], [194.0, 97.0, 210.0, 101.0]]);

        game.open_mod_menu(PlayerId::HOST, menu).unwrap();
        game.session.vitals.cooldowns.start(&stick, 20);
        let (x, y, _) = game.panel((512.0, 256.0));
        let items = veils(|ui| game.slots_ui(ui, x, y));
        assert_eq!(items, [[x + 8.0, y + 19.0, x + 24.0, y + 35.0], [x + 26.0, y + 19.0, x + 42.0, y + 35.0]]);
        assert!(veils(|ui| game.stack_ui(ui, 0.0, 0.0, stick)).is_empty(), "decorative icons");
        drop(game);
        let _ = std::fs::remove_dir_all(dir);
    }
}
