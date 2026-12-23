//! Heads-up display: crosshair, hotbar, item name popup and the F3 debug
//! screen and optional FPS counter.

use std::time::Instant;

use crate::inventory::{HOTBAR_SLOTS, Stack};
use crate::item::{ArmorMaterial, ArmorPiece, Item};
use crate::render::ui::{Color, Ui, UiVertex, WHITE};
use crate::simulation::effects::{self, Effects};
use crate::simulation::experience::Experience;
use crate::world::block::tex;
use crate::world::chunk::{chunk_of, local_of};

use super::gui::style::{self, token};
use super::recipe_book::Rect;
use super::survival::{self, AIR_BUBBLES, MAX_AIR, MAX_HEALTH};
use super::{Container, Game, GameMode, item_title};
use voxelcraft::text::Text;

thread_local! {
    /// Lines under the name shared by every tooltip kind, including the
    /// creative screen's tabs and tags and a waiting loot table's line.
    static FRONT_LINES: std::cell::RefCell<Vec<(String, Color)>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Shared details directly under the name, before the item's own lines.
pub(super) fn set_tooltip_front(stack: &Stack, mut lines: Vec<(String, Color)>) {
    if let Some(line) = voxelcraft::inventory::extra::container_loot_line(stack) {
        lines.push((line, WHITE));
    }
    FRONT_LINES.set(lines);
}

/// Append the item's own lines and take the result for this tooltip.
pub(super) fn with_front(lines: &[(String, Color)]) -> Vec<(String, Color)> {
    let mut out = FRONT_LINES.take();
    out.extend_from_slice(lines);
    out
}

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

const DEBUG_TEXT: Color = [0.88, 0.88, 0.88, 1.0];
const HIGHLIGHT: Color = [1.0, 1.0, 0.6, 1.0];
/// v1.14 Track 7: the hotbar's top edge, from the bottom of the view.
const HOTBAR_TOP: f32 = 24.0;
/// Duration of the red screen flash after taking damage.
pub(super) const HURT_FLASH: f32 = 0.3;

/// Whose hotbar, health and hunger a HUD shows.
pub(super) struct HudPlayer<'a> {
    pub inventory: &'a crate::inventory::Inventory,
    pub vitals: &'a survival::Vitals,
    pub selected: usize,
    pub survival: bool,
    pub underwater: bool,
    pub dial: crate::item::Dial,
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
    /// v1.14 Track 7: the slots whose stacks have just arrived.
    pub pops: &'a super::view::Pops,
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
            self.camera_overlays_ui(&mut ui, &self.session, &self.view, first_person, eye);
        }

        if let Some(t) = self.credits {
            self.toasts_frame(None);
            self.credits_ui(&mut ui, t);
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
        // indicator, in first person only (v1.0 Track 9).
        if hud && !self.session.vitals.is_dead() && self.camera.first_person() {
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
        if hud && self.show_debug {
            self.debug_ui(&mut ui);
        }
        if let Some(t) = self.session.sleeping {
            // Falling asleep: the screen fades to black.
            let k = (t / super::bed::SLEEP_TIME).min(1.0);
            ui.rect(0.0, 0.0, sw, sh, [0.0, 0.0, 0.02, 0.97 * k]);
            let (asleep, players) = self.sleep_count();
            if k >= 1.0 && asleep < players {
                let msg = format!("{asleep}/{players} players sleeping");
                ui.text(((sw - Ui::text_width(&msg)) / 2.0).floor(), (sh / 2.0 - 10.0).floor(), &msg, WHITE);
                let hint = "Jump to leave the bed";
                ui.text(((sw - Ui::text_width(hint)) / 2.0).floor(), (sh / 2.0 + 4.0).floor(), hint, WHITE);
            }
        }
        // v1.14 Track 7: over the dark of falling asleep, as Java orders them.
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
            if self.menu.blurs() && self.settings.menu_blur > 0 {
                blur_from = Some(ui.verts.len());
            }
            self.menu_ui(&mut ui);
        } else if self.inventory_open {
            style::container_backdrop(&mut ui);
            container_open = true;
            self.inventory_ui(&mut ui);
        } else if !self.console.open && !self.mouse_grabbed && self.screenshot.is_none() {
            ui.rect(0.0, 0.0, sw, sh, [0.0, 0.0, 0.0, 0.35]);
            let msg = "Click to play  -  Esc for the menu";
            ui.text((sw - Ui::text_width(msg)) / 2.0, sh / 2.0 - 24.0, msg, WHITE);
        }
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
        // v1.10 Track 2: the loading overlay over every screen.
        if let Some(opacity) = self.loading.and_then(|o| o.opacity(now)) {
            super::loading::draw(&mut ui, opacity, self.settings.monochrome_logo);
        }
        // F3 already includes the same FPS measurement. Draw last so the
        // compact counter stays readable above menus and screen effects.
        if self.settings.show_fps && self.show_hud && !self.show_debug {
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
            vitals: &self.session.vitals,
            selected: self.body.actions.selected,
            survival: self.session.mode.is_survival(),
            underwater: self.session.player.head_in_water(&self.world),
            dial: self.dial_of(&self.session.player),
            vehicle: self.session.player.vehicle,
            shield_cooldown: self.session.shield_cooldown_fraction(),
            hearts: &self.hearts,
            hardcore: self.hardcore,
            left_handed: self.settings.left_handed,
            locator: Some(self.host_bar_view()),
            pops: &self.view.pops,
        };
        let y0 = self.bar_ui(ui, &hud, now);
        let survival = hud.survival;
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

        self.held_name_ui(ui, &self.view.name, survival);
    }

    /// Hotbar plus, in survival, health, armor, hunger and air. Returns the
    /// hotbar's top edge.
    pub(super) fn bar_ui(&self, ui: &mut Ui, hud: &HudPlayer, now: Instant) -> f32 {
        let (sw, sh) = ui.size();
        let slot = 20.0;
        let total = slot * 9.0 + 2.0;
        let (x0, y0) = (((sw - total) / 2.0).floor(), sh - HOTBAR_TOP);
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
                // Java's item cooldown: a pale veil that drains downward.
                let cooling = if stack.item == crate::world::trial::WIND_CHARGE {
                    hud.vitals.wind_charge_cooldown / (voxelcraft::entity::wind::COOLDOWN_TICKS as f32 * 0.05)
                } else if stack.item == voxelcraft::content::chorus::CHORUS_FRUIT {
                    hud.vitals.chorus_cooldown / voxelcraft::content::chorus::COOLDOWN
                } else if voxelcraft::content::goat_horn::instrument(stack.item).is_some() {
                    hud.vitals.horn_cooldown / voxelcraft::content::goat_horn::cooldown_seconds()
                } else {
                    hud.vitals.pearl_cooldown / crate::entity::pearl::COOLDOWN
                };
                if (matches!(
                    stack.item,
                    Item::ENDER_PEARL | crate::world::trial::WIND_CHARGE | voxelcraft::content::chorus::CHORUS_FRUIT
                ) || voxelcraft::content::goat_horn::instrument(stack.item).is_some())
                    && cooling > 0.0
                {
                    let h = (16.0 * cooling).ceil();
                    ui.rect(sx + 2.0, y0 + 3.0 + 16.0 - h, 16.0, h, [1.0, 1.0, 1.0, 0.5]);
                }
                shield_veil(ui, stack, hud.shield_cooldown, sx + 2.0, y0 + 3.0);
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
            shield_veil(ui, stack, hud.shield_cooldown, sx + 3.0, y0 + 3.0);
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
        draw_model(ui, x, y, stack, hud.dial);
        hud.pops.squash(slot, self.clock.alpha() as f32, ui, start, (x + 1.0, y + 1.0));
        draw_decorations(ui, x, y, stack, hud.survival);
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
        let armor = hud.inventory.armor_points();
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

        if let Some(m) = hud.vehicle.and_then(|id| self.mobs.entities.mount(id))
            && crate::entity::mounts::equine(m.kind)
            && let Some(s) = &m.mount
        {
            for i in 0..(s.max_health / 2.).floor() as u32 {
                let layer = match (m.health.ceil() as u32).saturating_sub(i * 2) {
                    0 => tex::HEART_EMPTY,
                    1 => tex::HEART_HALF,
                    _ => tex::HEART_FULL,
                };
                ui.icon(
                    right - 1. - ICON - (i % 10) as f32 * STEP,
                    y - (i / 10) as f32 * 10.,
                    ICON,
                    layer,
                    [1., 0.75, 0.55, 1.],
                );
            }
        } else {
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

        // Air bubbles sit above the hunger bar.
        if hud.underwater || v.air < MAX_AIR {
            for i in 0..v.bubbles().min(AIR_BUBBLES) {
                ui.icon(right - 1.0 - ICON - i as f32 * STEP, y - 10.0, ICON, tex::BUBBLE, WHITE);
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
        let packed =
            |s: &Stack| voxelcraft::resource_pack::models::item_kind(s) != voxelcraft::resource_pack::models::Kind::Own;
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

/// `text` cut to fit `width` UI pixels.
fn clip_text(text: &str, width: f32) -> String {
    let mut out = String::new();
    for c in text.chars() {
        out.push(c);
        if Ui::text_width(&out) > width {
            out.pop();
            break;
        }
    }
    out
}

/// Where enchanting offer `i`'s button sits (x, y, width, height) on a
/// panel whose top section starts at `(px, py)`.
pub(super) fn enchant_offer_rect(px: f32, py: f32, i: usize) -> (f32, f32, f32, f32) {
    (px + 60.0, py + 13.0 + 19.0 * i as f32, 108.0, 19.0)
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

/// Item icon, durability bar and (when `counts`) stack size in an 18x18
/// slot at (x, y).
/// A disabled shield's cooldown: the pale veil that drains downward.
fn shield_veil(ui: &mut Ui, stack: Stack, cooldown: f32, x: f32, y: f32) {
    if stack.item == Item::SHIELD && cooldown > 0.0 {
        let h = (16.0 * cooldown).ceil();
        ui.rect(x, y + 16.0 - h, 16.0, h, [1.0, 1.0, 1.0, 0.5]);
    }
}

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
        (None, Some(layer)) => {
            // A flat item's GUI transform only moves it (the amethyst buds
            // sit two pixels up).
            let t = voxelcraft::content::item_display::of(&stack).gui.translation;
            let (x, y) = (x + px + t[0] * px, y + px - t[1] * px);
            ui.icon(x, y, size, layer, crate::entity::wolf_armor::item_tint(stack));
            if stack.has_foil() {
                glint(ui, x, y, size, layer);
            }
        }
        (None, None) => {}
    }
}

/// A stack's bars and count over its model (`GuiGraphics.itemDecorations`).
pub(super) fn draw_decorations(ui: &mut Ui, x: f32, y: f32, stack: Stack, counts: bool) {
    draw_decorations_coloured(ui, x, y, stack, counts, WHITE);
}

/// `ChatFormatting.YELLOW`, for a drag's counts cut to a slot's limit.
const YELLOW: crate::render::ui::Color = [1.0, 1.0, 0.33, 1.0];

/// [`draw_decorations`] with the count in `colour`.
fn draw_decorations_coloured(
    ui: &mut Ui,
    x: f32,
    y: f32,
    stack: Stack,
    counts: bool,
    colour: crate::render::ui::Color,
) {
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
        ui.text(x + 17.0 - Ui::text_width(n), y + 9.0, n, colour);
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
        self.session.mode.is_survival() || self.body.container != Container::Inventory
    }

    /// Whether the middle grid shows the creative palette instead of the
    /// main inventory.
    fn shows_armor(&self) -> bool {
        self.session.mode.is_survival() && self.body.container == Container::Inventory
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
            (Container::Trading(_) | Container::Mod(_), _) => "",
            (Container::Inventory, GameMode::Survival) => "Inventory",
            (Container::Inventory, GameMode::Creative) => "Creative",
            (Container::Inventory, GameMode::Adventure) => "Adventure Inventory",
            (Container::Inventory, GameMode::Spectator) => "Spectator",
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
                    let dial = self.dial_of(&self.session.player);
                    super::bundles::draw_open_bundle(ui, x, y, stack, chosen, dial);
                } else if matches!(self.body.container, Container::Trading(_)) {
                    draw_stack(ui, x, y, stack, true, self.dial_of(&self.session.player));
                } else if dragged.is_some_and(|(.., full)| *full) {
                    // v1.0 second gap round R5: a share cut to the slot's
                    // limit shows its count in yellow (`renderSlot`).
                    draw_model(ui, x, y, stack, self.dial_of(&self.session.player));
                    draw_decorations(ui, x, y, stack, false);
                    let n = stack.count.to_string();
                    ui.text(x + 17.0 - Ui::text_width(&n), y + 9.0, &n, YELLOW);
                } else if matches!(self.body.container, Container::Mod(_)) {
                    // v1.13 Track 4: its counts can be prices, so they show
                    // in Creative too.
                    draw_stack(ui, x, y, stack, true, self.dial_of(&self.session.player));
                } else {
                    self.stack_ui(ui, x, y, stack);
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
            for (k, line) in hint.lines().enumerate() {
                if k == 0 {
                    self.tooltip(ui, line);
                } else {
                    let (ox, oy) = self.tooltip_origin(ui, Ui::text_width(line), 8.0);
                    let (x, y) = (ox, oy + 12.0 * k as f32);
                    style::tooltip_box(ui, x, y, Ui::text_width(line), 8.0);
                    ui.text(x, y, line, style::srgb(token::GREY_TEXT));
                }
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
            let (x, y) = self.carried_origin(ui.scale);
            self.stack_ui(ui, x, y, stack);
        } else if let (Some(held), Some((_, 0))) = (self.session.inventory.cursor, &self.screen_mouse.preview) {
            // v1.0 second gap round R5: a drag that uses the whole stack
            // leaves the cursor's item with a yellow "0" (`render`).
            let (x, y) = self.carried_origin(ui.scale);
            draw_model(ui, x, y, held, self.dial_of(&self.session.player));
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

    /// A stack's tooltip at the mouse, by its kind (v1.8 Track 5: also a
    /// chat `show_item` hover's, with no slot).
    pub(super) fn stack_tooltip(&self, ui: &mut Ui, stack: Stack, hovered: Option<SlotRef>) {
        // v1.10 Track 7: `tooltip_display`'s `hide_tooltip` leaves no
        // tooltip outside the creative screen (`ItemStack.getTooltipLines`).
        if voxelcraft::inventory::extra::hides_tooltip(&stack) && !(self.inventory_open && self.shows_palette()) {
            return;
        }
        set_tooltip_front(&stack, self.creative_front_lines(&stack, hovered));
        self.kind_tooltip(ui, stack, hovered);
        // A tooltip that drew none of them leaves none for the next.
        FRONT_LINES.take();
    }

    /// [`Self::stack_tooltip`]'s tooltip of each kind.
    fn kind_tooltip(&self, ui: &mut Ui, stack: Stack, hovered: Option<SlotRef>) {
        // v1.9 Track 6: Java 26.4's `JukeboxScreen`, the chest screen of a
        // chest over a jukebox, adds "Playing Next" to the disc the
        // playlist plays next.
        if self.playing_next(hovered) {
            let colour = if stack.item.is_rare() {
                [0.33, 1.0, 1.0, 1.0]
            } else if stack.item.is_uncommon() {
                [1.0, 1.0, 0.33, 1.0]
            } else {
                WHITE
            };
            let line = voxelcraft::resource_pack::lang::text("record.playingNext", "Playing Next").into_owned();
            return self.item_tooltip_with(ui, stack, colour, (line, WHITE));
        }
        match stack
            .item
            .as_potion()
            .or(stack.item.as_splash_potion())
            .or(stack.lingering_contents())
            .or(stack.arrow_potion())
        {
            Some(potion) => self.potion_tooltip(ui, stack, potion),
            // v1.0 gap track 6: a bundle's contents (`ClientBundleTooltip`).
            None if voxelcraft::content::bundle::is_bundle(stack.item) => {
                let selected = hovered.and_then(|h| self.bundle_selected_at(h));
                let colour = if stack.enchants.is_empty() { WHITE } else { [0.33, 1.0, 1.0, 1.0] };
                self.bundle_tooltip(ui, stack, selected, colour)
            }
            // v0.15 Track D: armor trims and trim templates.
            None if stack.trim.is_some() || voxelcraft::content::trim::template_pattern(stack.item).is_some() => {
                self.trim_tooltip(ui, stack)
            }
            // v0.16 Track B: shulker box contents, fireworks, epic elytra.
            None if stack.item.is_epic()
                || voxelcraft::content::shulker_box::is_shulker_box(stack.item)
                || !voxelcraft::world::utilities::pots::tooltip_lines(&stack).is_empty()
                || matches!(
                    stack.item,
                    voxelcraft::content::fireworks::FIREWORK_ROCKET | voxelcraft::content::fireworks::FIREWORK_STAR
                ) =>
            {
                self.flight_tooltip(ui, stack)
            }
            // v1.0 second gap round R7b: a filled map's id, lock and scale
            // (`MapId.addToTooltip`).
            None if voxelcraft::world::maps::has_map_id(&stack) && stack.enchants.is_empty() => {
                self.map_tooltip(ui, stack)
            }
            None if !stack.enchants.is_empty() => self.enchant_tooltip(ui, stack),
            // Java's `Rarity.RARE` names are aqua.
            None if stack.item.is_rare() => self.item_tooltip(ui, stack, [0.33, 1.0, 1.0, 1.0]),
            // `Rarity.UNCOMMON` names are yellow.
            None if stack.item.is_uncommon() => self.item_tooltip(ui, stack, [1.0, 1.0, 0.33, 1.0]),
            None => self.item_tooltip(ui, stack, WHITE),
        }
    }

    pub(super) fn tooltip(&self, ui: &mut Ui, text: &str) {
        self.tooltip_coloured(ui, &Text::plain(capitalize(text)), WHITE);
    }

    /// v1.0 gap track 6b: the lines Java's advanced tooltips (F3+H) end a
    /// stack's tooltip with, when they are on (`content::advanced_tooltip`).
    pub(super) fn advanced_lines(&self, stack: &Stack) -> Vec<(String, Color)> {
        // v1.12 Track 6: the lore (`ItemLore`), after the item's own lines
        // and before `can_break` and `can_place_on`, styled.
        let purple = [0.67, 0.0, 0.67, 1.0];
        let mut out: Vec<(String, Color)> = voxelcraft::inventory::extra::lore_lines(stack)
            .iter()
            .map(|line| {
                (voxelcraft::text::styled_line(&line.with_keys(|key| self.settings.keys.key_name(key))), purple)
            })
            .collect();
        // v1.1 Track 5: `can_break` and `can_place_on` come just before the
        // advanced lines (`ItemStack.addDetailsToTooltip`), on every tooltip.
        out.extend(
            voxelcraft::inventory::extra::tooltip_lines(stack)
                .into_iter()
                .map(|(line, dark)| (line, if dark { [0.33, 0.33, 0.33, 1.0] } else { [0.67, 0.67, 0.67, 1.0] })),
        );
        if !self.settings.advanced_tooltips {
            return out;
        }
        out.extend(voxelcraft::content::advanced_tooltip::lines(stack).into_iter().map(|(line, c)| {
            let [r, g, b] = c.rgb().map(|v| f32::from(v) / 255.0);
            (line, [r, g, b, 1.0])
        }));
        out
    }

    /// v1.0 second gap round R7b: a filled map's name with Java's grey
    /// `MapId` lines under it, then the advanced lines.
    fn map_tooltip(&self, ui: &mut Ui, stack: Stack) {
        let data = stack.map_id.and_then(|id| self.world.maps.maps.get(&id));
        let grey = [0.67, 0.67, 0.67, 1.0];
        let mut lines: Vec<(String, Color)> =
            voxelcraft::world::maps::tooltip_lines(&stack, data, self.settings.advanced_tooltips)
                .into_iter()
                .map(|l| (l, grey))
                .collect();
        lines.extend(self.advanced_lines(&stack));
        let colour = if stack.item.is_uncommon() { [1.0, 1.0, 0.33, 1.0] } else { WHITE };
        if lines.is_empty() {
            return self.tooltip_coloured(ui, &item_title(&stack), colour);
        }
        self.lines_tooltip(ui, &item_title(&stack), colour, &lines);
    }

    /// A stack's name in `colour` (its rarity's), with the advanced lines
    /// under it when they are on.
    /// v1.9 Track 6: whether `hovered` is the chest slot the jukebox under
    /// the open chest plays next (`JukeboxScreen.createSlotTooltip`; the
    /// screen opens for a single chest's own menu, `ChestBlockEntity
    /// .createMenu`, over any jukebox).
    fn playing_next(&self, hovered: Option<SlotRef>) -> bool {
        let (Container::Chest(p), Some(SlotRef::Chest(i))) = (self.body.container, hovered) else { return false };
        let single = self
            .world
            .get_block(p)
            .and_then(crate::world::double_chest::state)
            .is_some_and(|s| s.ty == crate::world::double_chest::ChestType::Single);
        single && self.world.jukebox_playing_next(p - glam::IVec3::Y) == Some(i)
    }

    /// [`Self::item_tooltip`] with one more line after the rest.
    fn item_tooltip_with(&self, ui: &mut Ui, stack: Stack, colour: Color, extra: (String, Color)) {
        let grey = [0.67, 0.67, 0.67, 1.0];
        let mut lines: Vec<(String, Color)> =
            voxelcraft::content::banner_patterns::layer_lines(&stack).into_iter().map(|l| (l, grey)).collect();
        lines.extend(self.advanced_lines(&stack));
        lines.push(extra);
        self.lines_tooltip(ui, &item_title(&stack), colour, &lines);
    }

    fn item_tooltip(&self, ui: &mut Ui, stack: Stack, colour: Color) {
        // R15c (AUT-04c): a banner's or shield's layers, grey
        // (`BannerPatternLayers.addToTooltip`), before the advanced lines.
        let grey = [0.67, 0.67, 0.67, 1.0];
        let mut lines: Vec<(String, Color)> =
            voxelcraft::content::banner_patterns::layer_lines(&stack).into_iter().map(|l| (l, grey)).collect();
        lines.extend(self.advanced_lines(&stack));
        if lines.is_empty() {
            return self.tooltip_coloured(ui, &item_title(&stack), colour);
        }
        self.lines_tooltip(ui, &item_title(&stack), colour, &lines);
    }

    /// A title over lines of text, each in its own colour.
    fn lines_tooltip(&self, ui: &mut Ui, title: &Text, colour: Color, lines: &[(String, Color)]) {
        let lines = &with_front(lines);
        let w = lines.iter().map(|(l, _)| Ui::text_width(l)).fold(Ui::styled_width(title), f32::max);
        let h = 14.0 + 11.0 * lines.len() as f32;
        let (sw, sh) = ui.size();
        let (ox, oy) = self.tooltip_origin(ui, w, h);
        let x = ox.min(sw - w - 6.0).max(3.0);
        let y = oy.clamp(3.0, (sh - h + 3.0).max(3.0));
        style::tooltip_box(ui, x.floor(), y.floor(), w, h - 6.0);
        ui.styled(x, y, title, colour);
        for (i, (line, c)) in lines.iter().enumerate() {
            ui.text(x, y + 11.0 * (i + 1) as f32, line, *c);
        }
    }

    /// [`Self::tooltip`] with the name in `colour` (an item's rarity
    /// colour) wherever its own styles set none (v1.8 Track 5).
    fn tooltip_coloured(&self, ui: &mut Ui, text: &Text, colour: Color) {
        if FRONT_LINES.with_borrow(|front| !front.is_empty()) {
            return self.lines_tooltip(ui, text, colour, &[]);
        }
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
        let hovered = self.slot_under_cursor();
        for (i, offer) in offers.into_iter().enumerate() {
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
            let words = super::enchanting::rune_words(self.session.vitals.xp.seed, i);
            let ink = if usable { [0.42, 0.36, 0.25, 1.0] } else { [0.4, 0.37, 0.33, 1.0] };
            ui.text_flat(x + 20.0, y + 6.0, &clip_text(&words, w - 44.0), ink);
            let cost = offer.cost.to_string();
            let colour = if usable { [0.5, 1.0, 0.13, 1.0] } else { [0.25, 0.4, 0.13, 1.0] };
            ui.text(x + w - 3.0 - Ui::text_width(&cost), y + 9.0, &cost, colour);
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

    /// An enchanted item's name (aqua; an enchanted book's yellow) with a
    /// grey line per enchantment, curses in red, like Java.
    pub(super) fn enchant_tooltip(&self, ui: &mut Ui, stack: Stack) {
        let title = item_title(&stack);
        let mut lines: Vec<(String, Color)> = enchant_lines(&stack)
            .into_iter()
            .map(|(line, curse)| (line, if curse { [1.0, 0.33, 0.33, 1.0] } else { [0.67, 0.67, 0.67, 1.0] }))
            .collect();
        lines.extend(self.advanced_lines(&stack));
        let colour = if stack.item == Item::ENCHANTED_BOOK { [1.0, 1.0, 0.33, 1.0] } else { [0.33, 1.0, 1.0, 1.0] };
        self.lines_tooltip(ui, &title, colour, &lines);
    }

    /// v0.15 Track D: a trimmed piece of armor (`ArmorTrim.addToTooltip`:
    /// "Upgrade:", then the pattern and material in the material's colour,
    /// before any enchantments) or a trim template
    /// (`SmithingTemplateItem.appendHoverText`), named in its rarity's colour.
    fn trim_tooltip(&self, ui: &mut Ui, stack: Stack) {
        let rgb = |c: [u8; 3]| [f32::from(c[0]) / 255.0, f32::from(c[1]) / 255.0, f32::from(c[2]) / 255.0, 1.0];
        let title = item_title(&stack);
        let colour = match voxelcraft::content::trim::title_colour(stack.item) {
            Some(c) => rgb(c),
            None if !stack.enchants.is_empty() => [0.33, 1.0, 1.0, 1.0],
            None => WHITE,
        };
        let mut lines: Vec<(String, Color)> =
            voxelcraft::content::trim::tooltip_lines(&stack).into_iter().map(|(l, c)| (l, rgb(c))).collect();
        for (line, curse) in enchant_lines(&stack) {
            lines.push((line, if curse { [1.0, 0.33, 0.33, 1.0] } else { [0.67, 0.67, 0.67, 1.0] }));
        }
        lines.extend(self.advanced_lines(&stack));
        self.lines_tooltip(ui, &title, colour, &lines);
    }

    /// v0.16 Track B: a shulker box's contents
    /// (`ItemContainerContents.addToTooltip`, the "more" line italic in
    /// Java), a firework's flight and stars in grey (`Fireworks` and
    /// `FireworkExplosion.addToTooltip`), a decorated pot's sides in grey
    /// (`PotDecorations.addToTooltip`), then enchantments; epic items
    /// (the elytra) are named in light purple.
    fn flight_tooltip(&self, ui: &mut Ui, stack: Stack) {
        let title = item_title(&stack);
        let colour = if stack.item.is_epic() {
            [1.0, 0.33, 1.0, 1.0]
        } else if !stack.enchants.is_empty() {
            [0.33, 1.0, 1.0, 1.0]
        } else {
            WHITE
        };
        let grey = [0.67, 0.67, 0.67, 1.0];
        let mut lines: Vec<(String, Color)> =
            voxelcraft::content::shulker_box::tooltip_lines(&stack).into_iter().map(|l| (l, WHITE)).collect();
        lines.extend(voxelcraft::content::fireworks::tooltip_lines(&stack).into_iter().map(|l| (l, grey)));
        // v1.0 second gap round R5: a decorated pot's sides.
        lines.extend(
            voxelcraft::world::utilities::pots::tooltip_lines(&stack).into_iter().map(|l| (capitalize(&l), grey)),
        );
        for (line, curse) in stack.enchants.lines() {
            lines.push((line, if curse { [1.0, 0.33, 0.33, 1.0] } else { grey }));
        }
        lines.extend(self.advanced_lines(&stack));
        self.lines_tooltip(ui, &title, colour, &lines);
    }

    /// A potion's name with Java's effect line under it: blue for good
    /// effects, red for harmful, grey for none.
    fn potion_tooltip(&self, ui: &mut Ui, stack: Stack, potion: voxelcraft::potion::Potion) {
        let effects: Vec<_> = potion.effects().collect();
        let mut lines: Vec<(String, Color)> = potion
            .describe_lines()
            .into_iter()
            .enumerate()
            .map(|(i, detail)| {
                let colour = match effects.get(i) {
                    None => [0.6, 0.6, 0.6, 1.0],
                    Some((e, _, _)) if e.is_harmful() => [1.0, 0.33, 0.33, 1.0],
                    Some(_) => [0.33, 0.33, 1.0, 1.0],
                };
                (detail, colour)
            })
            .collect();
        // v1.0 gap track 6b: the advanced lines (F3+H) after the effects.
        lines.extend(self.advanced_lines(&stack));
        self.lines_tooltip(ui, &item_title(&stack), WHITE, &lines);
    }

    /// Draw F3 world/player statistics, including completed gameplay ticks and offline pause state.
    fn debug_ui(&self, ui: &mut Ui) {
        let p = self.session.player.pos;
        let b = p.floor().as_ivec3();
        let c = chunk_of(b);
        let l = local_of(b);
        let f = self.session.player.forward();
        let facing = if f.x.abs() > f.z.abs() {
            if f.x > 0.0 { "east (+X)" } else { "west (-X)" }
        } else if f.z > 0.0 {
            "south (+Z)"
        } else {
            "north (-Z)"
        };
        let hours = (self.day_time * 24.0 + 6.0) % 24.0;
        let s = self.renderer.stats;
        let biome = self.world.generator.column(b.x, b.z).biome;
        let target = self
            .target()
            .and_then(|(pos, _)| self.world.get_block(pos).map(|blk| (pos, blk)))
            .map(|(pos, blk)| format!("Looking at: {} @ {} {} {}", blk.name(), pos.x, pos.y, pos.z))
            .unwrap_or_else(|| "Looking at: nothing".into());

        // v1.10 Track 6 (PLY-03d): each line with whether
        // `reduced_debug_info` keeps it ([`debug_lines`]).
        let left = [
            (true, format!("VoxelCraft {}", env!("CARGO_PKG_VERSION"))),
            (
                true,
                format!(
                    "{:.0} fps ({:.2} ms cpu){}",
                    self.fps,
                    self.cpu_ms,
                    if self.renderer.vsync() { " vsync" } else { "" }
                ),
            ),
            (true, String::new()),
            (false, format!("XYZ: {:.3} / {:.3} / {:.3}", p.x, p.y, p.z)),
            (false, format!("Block: {} {} {}", b.x, b.y, b.z)),
            (false, format!("Chunk: {} {} {} in {} {} {}", l.x, l.y, l.z, c.x, c.y, c.z)),
            (
                false,
                format!(
                    "Facing: {facing} ({:.1} / {:.1})",
                    self.session.player.yaw.to_degrees(),
                    self.session.player.pitch.to_degrees()
                ),
            ),
            (
                false,
                match self.dimension {
                    crate::world::terrain::Dimension::Overworld => format!("Biome: {biome:?}"),
                    d if let Some(nether) = self.world.generator.nether_biome_at(b) => {
                        format!("Biome: minecraft:{} ({})", nether.name(), d.name())
                    }
                    d => format!("Dimension: {}", d.name()),
                },
            ),
            (
                false,
                format!(
                    "Weather: {} ({:.0} s left)",
                    if self.weather.raining { "rain" } else { "clear" },
                    self.weather.timer
                ),
            ),
            (true, format!("Game mode: {}", self.session.mode.name())),
            (
                true,
                format!(
                    "Health: {:.1} / {}, air: {:.1} / {}{}",
                    self.session.vitals.health,
                    MAX_HEALTH,
                    self.session.vitals.air,
                    MAX_AIR,
                    if self.session.vitals.is_dead() { " (dead)" } else { "" }
                ),
            ),
            (false, format!("Time: {:02}:{:02}", hours as u32, (hours.fract() * 60.0) as u32)),
            (
                true,
                format!(
                    "Tick: {} (20 Hz{})",
                    self.clock.ticks(),
                    if (self.menu.is_open() || self.console.open) && self.agents.host.is_none() {
                        ", paused"
                    } else {
                        ""
                    }
                ),
            ),
            (
                false,
                format!(
                    "Mode: {}{}{}",
                    if self.session.player.flying { "flying" } else { "walking" },
                    if self.session.player.on_ground { ", on ground" } else { "" },
                    if self.session.player.in_water { ", swimming" } else { "" },
                ),
            ),
            (true, String::new()),
            (false, target),
        ];
        let terrain = s.coverage[0];
        let right = [
            (true, self.renderer.gpu_name.clone()),
            (
                true,
                format!(
                    "Render distance: {} chunks ({} blocks)",
                    self.world.render_distance(),
                    self.world.render_distance() * 32
                ),
            ),
            (
                true,
                format!("Chunks: {} loaded, {} meshed, {} visible", self.world.loaded_chunks(), s.meshes, s.visible),
            ),
            (true, format!("Draws: {} in {} passes, {:.2}M quads", s.draw_calls, s.passes, s.quads as f64 / 1e6)),
            (
                true,
                format!(
                    "Terrain: {}/{} columns, {:.0}/{:.0} blocks",
                    terrain.complete, terrain.columns, terrain.resident, terrain.requested
                ),
            ),
            (
                true,
                format!(
                    "Quad memory: {:.1} MB used, {:.1} MB reserved",
                    s.gpu_used_bytes as f64 / 1e6,
                    s.gpu_bytes as f64 / 1e6
                ),
            ),
            (
                true,
                format!(
                    "Uploads: {:.1} KiB, {} discarded meshes since load",
                    (s.buffer_uploads + s.texture_uploads) as f64 / 1024.,
                    self.world.mesh_stats().discarded
                ),
            ),
            (true, format!("Workers: {}, jobs in flight: {}", self.world.worker_threads(), self.world.pending_jobs())),
            (
                true,
                format!("Water: {} active, last tick {:.2} ms", self.world.active_fluids(), self.world.fluid_tick_ms()),
            ),
        ];
        let [mobs, falling] = self.mobs_debug_lines();
        let right = right.into_iter().chain([
            (true, mobs),
            (true, falling),
            (false, format!("Seed: {}", self.world.generator.seed)),
        ]);
        let reduced = self.gamerules.bool("reduced_debug_info");
        // v1.13 Track 3: a mod's mob under the crosshair.
        let left = debug_lines(left.into_iter().chain(self.custom_mob_line().map(|l| (false, l))), reduced);
        let right = debug_lines(right, reduced);

        for (i, line) in left.iter().enumerate() {
            if !line.is_empty() {
                let color = if i == 0 { HIGHLIGHT } else { DEBUG_TEXT };
                ui.label(2.0, 2.0 + i as f32 * 10.0, line, color);
            }
        }
        let sw = ui.size().0;
        let left_ends: Vec<f32> =
            left.iter().map(|l| if l.is_empty() { 0.0 } else { 2.0 + Ui::text_width(l) }).collect();
        let mut row = 0;
        for line in right {
            let x = sw - Ui::text_width(&line) - 2.0;
            row = debug_right_row(&left_ends, row, x);
            ui.label(x, 2.0 + row as f32 * 10.0, &line, DEBUG_TEXT);
            row += 1;
        }
    }
}

/// v1.10 Track 6 (PLY-03d): the F3 lines to draw, each given with whether
/// `reduced_debug_info` keeps it. Java's `DebugScreenEntryList` shows only
/// the entries whose `isAllowed(showOnlyReducedInfo)` holds: the version,
/// frame rate, tick rate, memory, system specs and render statistics stay;
/// position, facing, biome, light, day, environment attributes, speed and
/// the block or entity looked at go. The seed goes with them, and lines
/// Java has no entry for follow what they show (game mode, health and the
/// tick count stay; time of day, weather and movement go).
fn debug_lines(lines: impl IntoIterator<Item = (bool, String)>, reduced: bool) -> Vec<String> {
    lines.into_iter().filter(|(kept, _)| *kept || !reduced).map(|(_, line)| line).collect()
}

/// The first row at or after `row` where a right-column line starting at
/// `x` clears the left column's text (`left_ends`, the right edge of each
/// left line, 0 for a blank one) by a small gap, so a narrow window moves
/// the line down instead of drawing it over the left column.
fn debug_right_row(left_ends: &[f32], mut row: usize, x: f32) -> usize {
    const GAP: f32 = 6.0;
    while left_ends.get(row).is_some_and(|&end| end > 0.0 && x < end + GAP) {
        row += 1;
    }
    row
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

fn capitalize(s: &str) -> String {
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

/// A stack's enchantment lines, unless `tooltip_display` hides its
/// `enchantments` (`stored_enchantments` on a book; v1.10 Track 7).
fn enchant_lines(stack: &Stack) -> Vec<(String, bool)> {
    let id = if stack.item == Item::ENCHANTED_BOOK { "stored_enchantments" } else { "enchantments" };
    if voxelcraft::inventory::extra::shows(stack, id) { stack.enchants.lines() } else { Vec::new() }
}

#[cfg(test)]
mod tests {
    use super::{debug_lines, debug_right_row};

    /// v1.10 Track 6 (PLY-03d): `reduced_debug_info` drops the lines
    /// Java's `isAllowed(true)` refuses and keeps the rest in order.
    #[test]
    fn reduced_debug_info_keeps_only_the_allowed_lines() {
        let lines = || [(true, "VoxelCraft"), (false, "XYZ: 1 / 2 / 3"), (true, "Tick: 4"), (false, "Seed: 5")];
        let all = debug_lines(lines().map(|(k, l)| (k, l.to_owned())), false);
        assert_eq!(all, ["VoxelCraft", "XYZ: 1 / 2 / 3", "Tick: 4", "Seed: 5"]);
        let reduced = debug_lines(lines().map(|(k, l)| (k, l.to_owned())), true);
        assert_eq!(reduced, ["VoxelCraft", "Tick: 4"]);
    }

    #[test]
    fn f3_right_column_moves_down_past_wide_left_lines() {
        // Rows 0 and 1 reach x 300; row 2 is blank; row 3 reaches x 100.
        let left = [300.0, 300.0, 0.0, 100.0];
        assert_eq!(debug_right_row(&left, 0, 400.0), 0, "room beside a left line");
        assert_eq!(debug_right_row(&left, 0, 250.0), 2, "skips both overlapping rows");
        assert_eq!(debug_right_row(&left, 3, 104.0), 4, "too close to row 3's text");
        assert_eq!(debug_right_row(&left, 3, 106.0), 3, "clears row 3 by the gap");
        assert_eq!(debug_right_row(&left, 9, 0.0), 9, "below the left column");
    }
}
