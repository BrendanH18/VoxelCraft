//! v1.14 Track 7: what covers a view before its HUD: the block the eye is
//! in, water and fire right before it (`ScreenEffectRenderer`), then what
//! is worn over the eyes, frost, and a portal's or nausea's picture
//! (`Hud.extractCameraOverlays`). Java 26.4.1; every view has its own.
//!
//! Java draws the first three as squares two blocks wide, half a block
//! ahead of the eye, through the hands' projection. Here they are UI quads
//! put where that projection puts them.

use glam::{DVec3, Vec3};

use super::Game;
use super::view::View;
use crate::render::ui::{ADD, Color, Ui};
use crate::world::block::{Block, tex};
use voxelcraft::content::screen_art::{self, GRID, Picture};
use voxelcraft::entity::equipment::Slot;
use voxelcraft::inventory::Stack;
use voxelcraft::item::Item;
use voxelcraft::rules::GameMode;
use voxelcraft::session::PlayerSession;

/// The eye a view is drawn from this frame.
#[derive(Clone, Copy, Debug)]
pub(super) struct Eye {
    pub camera: DVec3,
    pub forward: Vec3,
    /// Vertical fields of view in degrees: the world's and the hands'.
    pub fov: f32,
    pub hud_fov: f32,
    /// Seconds, for the textures that move.
    pub time: f32,
    /// How far through the tick, 0 to 1.
    pub alpha: f32,
}

/// Places on the plane half a block ahead of the eye, in UI pixels.
#[derive(Clone, Copy)]
struct Plane {
    centre: [f32; 2],
    /// UI pixels per unit of x/z.
    scale: f32,
    /// Half the view's size on the plane.
    half: [f32; 2],
}

impl Plane {
    fn new((sw, sh): (f32, f32), hud_fov: f32) -> Self {
        let tan = (hud_fov.to_radians() / 2.0).tan();
        let scale = sh / 2.0 / tan;
        Self { centre: [sw / 2.0, sh / 2.0], scale, half: [sw / 2.0 / scale * 0.5, tan * 0.5] }
    }

    fn at(&self, p: Vec3) -> [f32; 2] {
        [self.centre[0] + p.x / -p.z * self.scale, self.centre[1] - p.y / -p.z * self.scale]
    }

    /// The square from -1 to 1 with a texture turned about, as `buildQuad`
    /// is given it (`u1, v1, u0, v0`), cut to what the view shows; `uv`
    /// gives the texture's place at 0 to 1 across and down the square.
    fn square(&self, ui: &mut Ui, uv: impl Fn(f32, f32) -> [f32; 2], layer: f32, color: Color) {
        let [hx, hy] = self.half;
        let corners = [(-hx, hy), (hx, hy), (hx, -hy), (-hx, -hy)];
        ui.quad(
            corners.map(|(x, y)| self.at(Vec3::new(x, y, -0.5))),
            // A view wider than the square shows its edge stretched on.
            corners.map(|(x, y)| uv((1.0 - x.clamp(-1.0, 1.0)) / 2.0, (1.0 - y.clamp(-1.0, 1.0)) / 2.0)),
            layer,
            color,
        );
    }
}

/// `Lightmap.getBrightness` in a dimension whose ambient light is `ambient`.
fn brightness(level: u8, ambient: f32) -> f32 {
    let v = f32::from(level) / 15.0;
    let curved = v / (4.0 - 3.0 * v);
    curved + (1.0 - curved) * ambient
}

/// The block's particle texture, darkened over the whole view. A grass
/// block's is its dirt.
fn block_overlay(ui: &mut Ui, plane: Plane, block: Block) {
    let shown = if block == Block::GRASS { Block::DIRT } else { block.base() };
    let dark = f32::from(0x19u8) / 255.0;
    plane.square(ui, |u, v| [u, v], f32::from(shown.info().tex[0]), [dark, dark, dark, 1.0]);
}

/// The water tile four times over, sliding as the player looks about.
fn water_overlay(ui: &mut Ui, plane: Plane, light: f32, yaw: f32, pitch: f32) {
    let (du, dv) = (-yaw / 64.0, pitch / 64.0);
    plane.square(
        ui,
        |u, v| [u * 4.0 + du, v * 4.0 + dv],
        f32::from(screen_art::UNDERWATER),
        [light, light, light, 0.1],
    );
}

/// Two flames, one turned in from each side of the lower view.
fn fire_overlay(ui: &mut Ui, plane: Plane, frame: u32) {
    // Strips keep a turned square's texture straight.
    const STRIPS: usize = 8;
    let layer = (u32::from(tex::FIRE_0) + frame % u32::from(tex::FIRE_FRAMES)) as f32;
    for side in [1.0f32, -1.0] {
        let turn = glam::Mat3::from_rotation_y(-side * 10f32.to_radians());
        let at = |x: f32, y: f32| plane.at(Vec3::new(side * 0.24, -0.3, 0.0) + turn * Vec3::new(x, y, -0.5));
        for i in 0..STRIPS {
            let (a, b) = (i as f32 / STRIPS as f32, (i + 1) as f32 / STRIPS as f32);
            ui.quad(
                [at(a - 0.5, 0.5), at(b - 0.5, 0.5), at(b - 0.5, -0.5), at(a - 0.5, -0.5)],
                [[1.0 - a, 0.0], [1.0 - b, 0.0], [1.0 - b, 1.0], [1.0 - a, 1.0]],
                layer,
                [1.0, 1.0, 1.0, 229.0 / 255.0],
            );
        }
    }
}

/// `Hud.extractPortalOverlay`: the portal's own texture over the view. It
/// moves as the block's does (`chunk.wgsl`'s `portal_step`): two copies
/// sliding apart, the second half over the first.
fn portal_overlay(ui: &mut Ui, intensity: f32, time: f32) {
    let alpha = if intensity < 1.0 { intensity.powi(4) * 0.8 + 0.2 } else { 1.0 };
    let step = ((time * 20.0) as u32 % 32 / 2) as f32 / 16.0;
    let (sw, sh) = ui.size();
    for (du, alpha) in [(step, alpha), (-step, alpha * 0.5)] {
        ui.quad(
            [[0.0, 0.0], [sw, 0.0], [sw, sh], [0.0, sh]],
            [[du, step], [1.0 + du, step], [1.0 + du, 1.0 + step], [du, 1.0 + step]],
            f32::from(tex::PORTAL),
            [1.0, 1.0, 1.0, alpha],
        );
    }
}

/// `Hud.extractConfusionOverlay`: light added to the view, its picture
/// closing in from twice the size as it grows stronger.
fn nausea_overlay(ui: &mut Ui, strength: f32) {
    let points = screen_art::points(Picture::Nausea);
    ui.picture(&points, GRID, 2.0 - strength, ADD, [0.2 * strength, 0.4 * strength, 0.2 * strength, 1.0]);
}

/// What a `camera_overlay` is drawn as.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Overlay {
    Picture(Picture),
    /// `misc/powder_snow_outline`.
    Frost,
}

/// What `stack` in `slot` lays over its holder's eyes: the `camera_overlay`
/// of its own `minecraft:equippable`, or of its item's, which only the carved
/// pumpkin's has. A texture the game has no picture of shows nothing.
fn camera_overlay(stack: &Stack, slot: Slot) -> Option<Overlay> {
    let Some(own) = stack.equippable() else {
        let pumpkin = slot == Slot::Head && stack.item == Item::from_block(Block::CARVED_PUMPKIN);
        return (pumpkin && !stack.removes("equippable")).then_some(Overlay::Picture(Picture::Pumpkin));
    };
    let texture = own.camera_overlay.as_deref().filter(|_| own.slot == slot)?.strip_prefix("minecraft:")?;
    let path = format!("textures/{texture}.png");
    match Picture::ALL.into_iter().find(|p| p.path() == path) {
        Some(picture) => Some(Overlay::Picture(picture)),
        None => (texture == "misc/powder_snow_outline").then_some(Overlay::Frost),
    }
}

/// The overlays of everything the player holds and wears, in
/// `EquipmentSlot.values()` order.
fn camera_overlays(s: &PlayerSession, selected: usize) -> impl Iterator<Item = Overlay> {
    let held = move |slot: Slot| match slot {
        Slot::MainHand => s.inventory.get(selected),
        Slot::OffHand => s.inventory.offhand,
        _ => slot.piece().and_then(|piece| s.inventory.armor[piece as usize]),
    };
    Slot::ALL.into_iter().filter_map(move |slot| camera_overlay(&held(slot)?, slot))
}

impl Game {
    /// `ScreenEffectRenderer.submit` for the player `s` looking from `eye`.
    /// F1 doesn't hide these; sleeping does.
    pub(super) fn screen_effects_ui(&self, ui: &mut Ui, s: &PlayerSession, first_person: bool, eye: Eye) {
        if s.sleeping.is_some() {
            return;
        }
        let plane = Plane::new(ui.size(), eye.hud_fov);
        let (sw, sh) = ui.size();
        let spectator = s.mode == GameMode::Spectator;
        if !s.player.noclip {
            let fov = eye.fov.max(self.settings.fov).to_radians();
            let covering =
                voxelcraft::world::view_blocking::covering(&self.world, eye.camera, eye.forward, fov, sw / sh);
            if let Some(block) = covering {
                block_overlay(ui, plane, block);
            }
        }
        if !first_person || spectator {
            return;
        }
        if s.player.head_in_water(&self.world) {
            let cell = s.player.eye().floor().as_ivec3();
            let level = self.world.raw_brightness(cell, self.world.sky_darken()).unwrap_or(0);
            let (yaw, pitch) = s.player.java_rotation();
            water_overlay(ui, plane, brightness(level, self.dimension.ambient_light()), yaw, pitch);
        }
        if s.vitals.burning() {
            fire_overlay(ui, plane, (eye.time * 10.0) as u32);
        }
    }

    /// The host's view with the HUD hidden and no screen open: what is right
    /// before the eye, and the dark of a sleep it is waking from
    /// (`Hud.extractSleepOverlay` doesn't go with the HUD).
    pub(super) fn bare_view_ui(&self) -> Vec<crate::render::ui::UiVertex> {
        let (w, h) = self.ui_size();
        let mut ui = Ui::with_scale(w as f32, h as f32, self.ui_scale());
        if let Some(eye) = self.view.eye.get() {
            self.screen_effects_ui(&mut ui, &self.session, self.camera.first_person(), eye);
        }
        super::bed::sleep_ui(&mut ui, &self.session);
        ui.verts
    }

    /// `Hud.extractCameraOverlays`, which goes with the HUD.
    pub(super) fn camera_overlays_ui(
        &self,
        ui: &mut Ui,
        s: &PlayerSession,
        selected: usize,
        view: &View,
        first_person: bool,
        eye: Option<Eye>,
    ) {
        let (sw, sh) = ui.size();
        if first_person {
            if let Some(ticks) = s.view_scoping_ticks(selected) {
                super::hud::spyglass_overlay(ui, sw, sh, ticks);
            } else {
                for overlay in camera_overlays(s, selected) {
                    match overlay {
                        Overlay::Picture(picture) => {
                            ui.picture(&screen_art::points(picture), GRID, 1.0, crate::render::ui::SOLID, [1.0; 4]);
                        }
                        Overlay::Frost => super::hud::frozen_overlay(ui, sw, sh, u16::MAX),
                    }
                }
            }
        }
        super::hud::frozen_overlay(ui, sw, sh, s.vitals.ticks_frozen);
        let (alpha, time) = eye.map_or((1.0, 0.0), |e| (e.alpha, e.time));
        let portal = view.distortion.portal(alpha);
        if portal > 0.0 {
            portal_overlay(ui, portal, time);
        } else {
            let strength = view.distortion.overlay(alpha, self.settings.distortion);
            if strength > 0.0 {
                nausea_overlay(ui, strength);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::ui::UiVertex;

    fn pixel(ui: &Ui, v: &UiVertex) -> [f32; 2] {
        let (w, h) = ui.size();
        [(v.pos[0] + 1.0) / 2.0 * w, (1.0 - v.pos[1]) / 2.0 * h]
    }

    /// Half a block ahead at 70 degrees the view is 0.35 up and, at 16:9,
    /// 0.62 to the side: the middle third of the block's texture, turned
    /// about as `buildQuad` turns it.
    #[test]
    fn a_blocks_texture_covers_the_whole_view_darkened() {
        let mut ui = Ui::with_scale(1600.0, 900.0, 1.0);
        let plane = Plane::new(ui.size(), 70.0);
        block_overlay(&mut ui, plane, Block::STONE);
        assert_eq!(ui.verts.len(), 6);
        assert_eq!((pixel(&ui, &ui.verts[0]), pixel(&ui, &ui.verts[2])), ([0.0, 0.0], [1600.0, 900.0]));
        let tan = 35f32.to_radians().tan();
        let [u, v] = ui.verts[0].uv;
        assert!((u - (1.0 + 0.5 * tan * 16.0 / 9.0) / 2.0).abs() < 1e-5, "{u}");
        assert!((v - (1.0 - 0.5 * tan) / 2.0).abs() < 1e-5, "{v}");
        let dark = 25.0 / 255.0;
        assert!(ui.verts.iter().all(|v| v.layer == f32::from(tex::STONE) && v.color == [dark, dark, dark, 1.0]));
        // A very wide view is still covered.
        let mut wide = Ui::with_scale(4000.0, 900.0, 1.0);
        block_overlay(&mut wide, Plane::new((4000.0, 900.0), 70.0), Block::GRASS);
        assert_eq!(pixel(&wide, &wide.verts[2]), [4000.0, 900.0]);
        assert_eq!(wide.verts[0].uv[0], 1.0);
        assert_eq!(wide.verts[0].layer, f32::from(tex::DIRT));
    }

    #[test]
    fn water_slides_with_the_look_and_fire_stands_low_on_both_sides() {
        let mut ui = Ui::with_scale(1600.0, 900.0, 1.0);
        let plane = Plane::new(ui.size(), 70.0);
        water_overlay(&mut ui, plane, 0.5, 0.0, 0.0);
        let still = ui.verts[0].uv;
        assert_eq!((ui.verts[0].layer, ui.verts[0].color), (5690.0, [0.5, 0.5, 0.5, 0.1]));
        ui.verts.clear();
        water_overlay(&mut ui, plane, 0.5, 64.0, 32.0);
        assert!((ui.verts[0].uv[0] - still[0] + 1.0).abs() < 1e-5 && (ui.verts[0].uv[1] - still[1] - 0.5).abs() < 1e-5);
        ui.verts.clear();
        fire_overlay(&mut ui, plane, 9);
        assert_eq!(ui.verts.len(), 2 * 8 * 6);
        assert!(ui.verts.iter().all(|v| v.layer == f32::from(tex::FIRE_0) + 2.0));
        let farthest = |quads: &[UiVertex]| quads.iter().map(|v| pixel(&ui, v)[0]).fold(0.0, f32::max);
        assert!(farthest(&ui.verts[..48]) > farthest(&ui.verts[48..]), "one to the right, one to the left");
        // Their tops are 0.2 up at about half a block: 193 pixels from the
        // top, give or take the turn.
        let top = ui.verts.iter().map(|v| pixel(&ui, v)[1]).fold(f32::MAX, f32::min);
        assert!((100.0..193.0).contains(&top), "{top}");
    }

    #[test]
    fn lights_darken_the_water_as_the_lightmap_does() {
        assert_eq!(brightness(15, 0.0), 1.0);
        assert_eq!(brightness(0, 0.0), 0.0);
        assert!((brightness(7, 0.0) - 7.0 / 39.0).abs() < 1e-6);
        assert!((brightness(0, 0.1) - 0.1).abs() < 1e-6);
    }

    #[test]
    fn portals_and_nausea_draw_their_pictures() {
        let mut ui = Ui::with_scale(320.0, 240.0, 1.0);
        portal_overlay(&mut ui, 0.5, 0.0);
        assert_eq!(ui.verts.len(), 12);
        assert_eq!(ui.verts[0].layer, f32::from(tex::PORTAL));
        assert!((ui.verts[0].color[3] - 0.25).abs() < 1e-6, "0.5^4 x 0.8 + 0.2");
        ui.verts.clear();
        nausea_overlay(&mut ui, 1.0);
        assert_eq!(ui.verts.len(), GRID[0] * GRID[1] * 6);
        assert!(ui.verts.iter().all(|v| v.layer == ADD && v.color[1] <= 0.4 && v.color[1] >= v.color[0]));
        let pumpkin = Stack::new(Item::from_block(Block::CARVED_PUMPKIN), 1);
        let picture = |slot| camera_overlay(&pumpkin, slot);
        assert_eq!((picture(Slot::Head), picture(Slot::MainHand)), (Some(Overlay::Picture(Picture::Pumpkin)), None));
        let snowy = "stick[equippable={slot:\"mainhand\",camera_overlay:\"misc/powder_snow_outline\"}]";
        let snowy = voxelcraft::agent::item_argument::parse(snowy).unwrap();
        assert_eq!(camera_overlay(&snowy, Slot::MainHand), Some(Overlay::Frost));
        assert_eq!(camera_overlay(&snowy, Slot::OffHand), None);
    }

    /// `Hud.extractCameraOverlays`: what each slot's stack says in its own
    /// `equippable`, in place of its item's.
    #[test]
    fn a_stacks_own_camera_overlay_covers_the_view() {
        let own = |text: &str| Some(voxelcraft::agent::item_argument::parse(text).unwrap());
        let (mut game, dir) = crate::app::server::tests::open_test_server("camera-overlay");
        game.agents.insert("Alex".into(), voxelcraft::agent::Agent::new(DVec3::new(0.5, 300.0, 0.5)));
        let mut covered = |slot: usize, text: &str| {
            let s = &mut game.agents.players.get_mut("Alex").unwrap().agent.session;
            s.inventory = Default::default();
            // The off-hand, or an armor slot from the head down.
            match slot {
                4 => s.inventory.offhand = own(text),
                piece => s.inventory.armor[piece] = own(text),
            }
            let bot = &game.agents.players["Alex"];
            let camera = bot.agent.session.player.eye();
            bot.view.eye.set(Some(Eye { camera, forward: Vec3::X, fov: 70.0, hud_fov: 70.0, time: 0.0, alpha: 1.0 }));
            let ui = game.follower_ui("Alex", bot, (640, 480), std::time::Instant::now());
            // The pumpkin's grid has far more quads than the HUD.
            ui.len() / 6 > 1000
        };
        const PUMPKIN: &str = "camera_overlay:\"minecraft:misc/pumpkinblur\"";
        assert!(covered(0, "carved_pumpkin"));
        assert!(covered(0, &format!("stick[equippable={{slot:\"head\",{PUMPKIN}}}]")));
        assert!(covered(2, &format!("stick[equippable={{slot:\"legs\",{PUMPKIN}}}]")));
        assert!(covered(4, &format!("stick[equippable={{slot:\"offhand\",{PUMPKIN}}}]")));
        assert!(!covered(0, "stick[equippable={slot:\"head\"}]"));
        assert!(!covered(0, "carved_pumpkin[equippable={slot:\"head\"}]"));
        assert!(!covered(0, "carved_pumpkin[!equippable]"));
        assert!(!covered(4, &format!("stick[equippable={{slot:\"head\",{PUMPKIN}}}]")), "in the wrong slot");
        assert!(!covered(4, "carved_pumpkin"));
        drop(game);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Two players on a split screen: a pumpkin over one's eyes and fire
    /// before the other's each cover only that one's view, and F1 takes the
    /// pumpkin away but not the fire.
    #[test]
    fn a_split_screen_view_is_covered_only_by_its_own_players_things() {
        const NAMES: [&str; 2] = ["Alex", "Bo"];
        fn session<'a>(game: &'a mut Game, name: &str) -> &'a mut PlayerSession {
            &mut game.agents.players.get_mut(name).unwrap().agent.session
        }
        let (mut game, dir) = crate::app::server::tests::open_test_server("view-overlays");
        for name in NAMES {
            game.agents.insert(name.into(), voxelcraft::agent::Agent::new(DVec3::new(0.5, 300.0, 0.5)));
        }
        let quads = |game: &Game| {
            NAMES.map(|name| {
                let bot = &game.agents.players[name];
                let camera = bot.agent.session.player.eye();
                let eye = Eye { camera, forward: Vec3::X, fov: 70.0, hud_fov: 70.0, time: 0.0, alpha: 1.0 };
                bot.view.eye.set(Some(eye));
                game.follower_ui(name, bot, (640, 480), std::time::Instant::now()).len() / 6
            })
        };
        let [alex, bo] = quads(&game);
        let pumpkin = voxelcraft::inventory::Stack::new(Item::from_block(Block::CARVED_PUMPKIN), 1);
        session(&mut game, NAMES[0]).inventory.armor[voxelcraft::item::ArmorPiece::Helmet as usize] = Some(pumpkin);
        session(&mut game, NAMES[1]).vitals.ignite(5.0);
        let [alexs, bos] = quads(&game);
        assert!(alexs - alex > 100, "{alexs} after {alex}");
        // Two flames of eight strips.
        assert_eq!(bos - bo, 16);
        game.show_hud = false;
        assert_eq!(quads(&game), [0, 16]);
        drop(game);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// `Hud.extractCameraOverlays`: every slot's stack is asked for its
    /// `equippable`, its own before its item's, and lays its
    /// `camera_overlay` over the eyes only in the slot it names.
    #[test]
    fn a_worn_stacks_own_camera_overlay_covers_the_view() {
        use voxelcraft::item::ArmorPiece;
        let (game, dir) = crate::app::server::tests::open_test_server("view-own-overlay");
        let quads = |piece: ArmorPiece, text: &str| {
            let stack = voxelcraft::agent::item_argument::parse(text).unwrap();
            let mut s = PlayerSession::new(voxelcraft::entity::PlayerId::HOST, DVec3::ZERO);
            s.inventory.armor[piece as usize] = Some(stack);
            let mut ui = Ui::with_scale(640.0, 480.0, 1.0);
            game.camera_overlays_ui(&mut ui, &s, 0, &View::default(), true, None);
            ui.verts.len() / 6
        };
        let pumpkin = quads(ArmorPiece::Helmet, "carved_pumpkin");
        assert!(pumpkin > 100);
        let blur = "camera_overlay:\"minecraft:misc/pumpkinblur\"";
        for (piece, text, covers) in [
            (ArmorPiece::Helmet, format!("stick[equippable={{slot:\"head\",{blur}}}]"), true),
            (ArmorPiece::Chestplate, format!("diamond_chestplate[equippable={{slot:\"chest\",{blur}}}]"), true),
            (ArmorPiece::Helmet, "carved_pumpkin[equippable={slot:\"head\"}]".into(), false),
            (ArmorPiece::Helmet, "carved_pumpkin[!equippable]".into(), false),
            (ArmorPiece::Helmet, "iron_helmet".into(), false),
            (ArmorPiece::Chestplate, format!("stick[equippable={{slot:\"head\",{blur}}}]"), false),
        ] {
            let want = if covers { pumpkin } else { 0 };
            assert_eq!(quads(piece, &text), want, "{piece:?}: {text}");
        }
        drop(game);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// `Hud.extractSleepOverlay` stays with the HUD hidden, as the button of
    /// a player in bed does (`InBedChatScreen` is a screen): the host's view
    /// and a controller player's darken as they fall asleep and clear as
    /// they get up.
    #[test]
    fn falling_asleep_darkens_the_view_with_the_hud_hidden() {
        let (mut game, dir) = crate::app::server::tests::open_test_server("view-asleep");
        game.virtual_pad("none");
        let seat = game.pads.names().next().unwrap().to_owned();
        game.show_hud = false;
        let views = |game: &Game| {
            let bot = &game.agents.players[&seat];
            let follower = game.follower_ui(&seat, bot, (640, 480), std::time::Instant::now());
            [game.bare_view_ui(), follower].map(|v| (v.len() / 6, v.first().map(|v| v.color[3])))
        };
        assert_eq!(views(&game), [(0, None); 2]);
        let asleep = |game: &mut Game, sleeping, waking| {
            (game.session.sleeping, game.session.waking) = (sleeping, waking);
            let s = &mut game.agents.players.get_mut(&seat).unwrap().agent.session;
            (s.sleeping, s.waking) = (sleeping, waking);
        };
        asleep(&mut game, Some(5.0), 0);
        let dark = Some(220.0 / 255.0);
        let [host, follower] = views(&game);
        assert_eq!(host, (1, dark));
        assert!(follower.0 > 1 && follower.1 == dark, "with its button: {follower:?}");
        asleep(&mut game, None, 5);
        assert_eq!(views(&game), [(1, Some(110.0 / 255.0)); 2], "clearing");
        drop(game);
        let _ = std::fs::remove_dir_all(dir);
    }
}
