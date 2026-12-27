//! Game-side glue for dropped items: turning world drops and inventory
//! spill into item entities, picking them up, throwing items (Q, clicking
//! off the inventory panel), dropping everything on death, and drawing them.

use glam::DVec3;

use crate::audio::sounds::Sound;
use crate::audio::{Audio, SoundSource};
use crate::render::BlockModel;
use crate::world::block::Block;

use super::{Container, Game};
use crate::entity::PlayerId;
use crate::entity::targets::Key;
use crate::inventory::Stack;

/// Dropped items farther away than this aren't drawn.
const DRAW_DIST: f64 = 64.0;

impl Game {
    /// The items and experience the world dropped become entities.
    pub(super) fn spawn_world_drops(&mut self) {
        for (cell, stack) in std::mem::take(&mut self.world.drops) {
            self.mobs.entities.drop_from_block(stack, cell);
        }
        // v1.9 Track 6: jukebox records popping out at Java's points.
        for (pos, stack) in self.world.take_item_pops() {
            self.mobs.entities.pop_item_at(stack, pos);
        }
        for (cell, xp) in std::mem::take(&mut self.world.xp_drops) {
            self.mobs.entities.spawn_xp(cell.as_dvec3() + DVec3::splat(0.5), xp);
        }
    }

    /// Level event 1035: `BREWING_STAND_BREW`, `BLOCKS`, 1, 1 (R16: its own
    /// event). v1.12 Track 1: in every level with players.
    pub(super) fn play_brews_done(&mut self) {
        for cell in std::mem::take(&mut self.world.brews_done) {
            let at = cell.as_dvec3() + DVec3::splat(0.5);
            self.audio.play_event(voxelcraft::event_cues::Cue::BrewingStandBrew, Some(at), None);
        }
    }

    /// Spawns what the world dropped and what didn't fit in the inventory,
    /// then picks up items the player is touching. Closes a furnace or chest
    /// screen whose block is gone.
    pub(super) fn update_items(&mut self) {
        self.spawn_world_drops();
        self.play_brews_done();
        // v1.11: a dedicated server's absent host neither spills nor picks
        // up anything.
        if self.has_host() {
            self.session.drop_overflow(&mut self.mobs.entities);
        }
        // A player watching the End credits isn't in the level to touch
        // items (v1.0 gap Track 8e).
        if self.has_host() && !self.session.vitals.is_dead() && self.credits.is_none() {
            self.pick_up_items();
        }
        if !self.inventory_open {
            return;
        }
        // Only the host lends its own Ender inventory to the world.
        let screen = match self.body.container {
            Container::Chest(pos) if self.world.lent_chest() == Some(pos) => Container::EnderChest(pos),
            other => other,
        };
        let missing = match self.body.container {
            Container::Chest(pos) => self.world.chest(pos).is_none(),
            Container::Furnace(pos) => self.world.furnace(pos).is_none(),
            Container::Brewing(pos) => self.world.brewing_stand(pos).is_none(),
            _ => false,
        };
        if missing || !screen.still_valid(&self.session, &self.world, &self.mobs.entities) {
            self.toggle_inventory();
        }
    }

    fn pick_up_items(&mut self) {
        let player = self.session.player.pos;
        let mut picked = self.session.pick_up_items(&mut self.mobs.entities);
        let (id, shape) = (self.session.id, self.session.player.collision_shape());
        let creative = self.session.mode.is_creative();
        let inventory = &mut self.session.inventory;
        picked |= self.mobs.entities.take_tridents(id, player, shape, creative, inventory);
        for stack in self.mobs.entities.take_arrow_stacks(id, player, creative, inventory) {
            picked = true;
            let left = self.session.inventory.add_stack(stack);
            if left > 0 {
                let mut stack = stack;
                stack.count = left;
                self.mobs.entities.scatter(stack, player);
            }
        }
        if picked {
            self.audio.play(Sound::Pop, None, 0.35, (0.8, 1.8));
        }
        if let Some(chime) = crate::entity::orb::absorb(
            &mut self.mobs.entities.orbs,
            player,
            &mut self.session.vitals.xp,
            &mut self.session.inventory,
            self.body.actions.selected,
        ) {
            xp_sounds(&mut self.audio, None, chime);
        }
    }

    /// A pearl landed at `pos`: its thrower (if alive, in this world)
    /// teleports there and takes 5 damage, like a fall.
    pub(super) fn pearl_landed(&mut self, owner: PlayerId, pos: DVec3) {
        if owner == PlayerId::HOST {
            if self.session.vitals.is_dead() || self.session.sleeping.is_some() {
                return;
            }
            self.session.stop_riding(&mut self.mobs.entities);
            self.session.player.pos = pos;
            self.session.player.vel = DVec3::ZERO;
            self.session.vitals.reset_fall_at(pos.y);
            self.previous_eye = self.session.player.eye();
            self.damage_player(crate::entity::pearl::DAMAGE, voxelcraft::simulation::damage::Cause::ENDER_PEARL);
        } else if let Some(bot) = self.agents.by_id_mut(owner)
            && bot.active
        {
            bot.agent.pearl_teleport(pos, &mut self.mobs.entities);
        }
        // `ThrownEnderpearl.playSound`: `PLAYER_TELEPORT` where it landed,
        // `PLAYERS`, 1, 1 (R16: its own event, once).
        self.audio.play_event(voxelcraft::event_cues::Cue::PlayerTeleport, Some(pos), None);
    }

    /// Q: drops one of the selected item, or the whole stack with Ctrl.
    /// With the inventory open, drops from the slot under the mouse.
    pub(super) fn drop_selected(&mut self, whole_stack: bool) {
        // v1.0 final track F1: a guest's drop key over a slot (`THROW`).
        if self.lan.client.is_some()
            && self.inventory_open
            && let Some(code) = self.slot_under_cursor().and_then(super::lan::encode_slot)
        {
            self.lan_command(&format!("slot_throw {code} {}", whole_stack as u8));
            return;
        }
        if self.lan.client.is_some() {
            self.lan_command(if whole_stack { "drop_stack" } else { "drop" });
            return;
        }
        let slot = if self.inventory_open {
            match self.slot_under_cursor() {
                Some(super::hud::SlotRef::Inventory(i)) => i,
                // v0.18 Track 4: `THROW` on a creative cell drops one, or a
                // full stack with the modifier, without touching the cell.
                Some(super::hud::SlotRef::Palette(s)) => {
                    let stack = Stack { count: if whole_stack { s.max() } else { 1 }, ..s };
                    if !self.session.refuses_drop(stack) {
                        voxelcraft::session::storage::toss(&mut self.session, &mut self.mobs.entities, stack);
                    }
                    return;
                }
                // v0.17 Track D2: over a storage slot the drop key throws
                // from it, with nothing held (`THROW`); v1.0 final track
                // F1: any slot of any screen.
                Some(s) => {
                    self.with_screen(|screen| screen.throw_slot(s, whole_stack));
                    return;
                }
                None => return,
            }
        } else {
            self.body.actions.selected
        };
        if voxelcraft::session::storage::drop_slot(&mut self.session, &mut self.mobs.entities, slot, whole_stack)
            .is_some()
            && slot == self.body.actions.selected
        {
            self.body.actions.reset();
            self.session.cancel_consumption();
        }
    }

    /// v0.17 Track D2: a number key over a slot of an open storage screen
    /// swaps that slot with hotbar slot `hotbar` (`SWAP`). Returns whether
    /// a slot was under the mouse.
    pub(super) fn swap_under_cursor(&mut self, hotbar: usize) -> bool {
        // v1.0 final track F1: every slot of every screen, for the host
        // and LAN guests (`clicks::swap_slot`).
        if self.slot_under_cursor().is_none() {
            return false;
        }
        self.swap_slot_under_cursor(Some(hotbar));
        true
    }

    /// Clicking off the inventory panel throws the held stack (or one of
    /// it with the right button). Returns whether the click was used.
    pub(super) fn throw_cursor(&mut self, one: bool) -> bool {
        if !self.cursor_off_panel() {
            return false;
        }
        self.toss_cursor(one)
    }

    /// Throws the held stack (or one item of it), as a click outside the screen does.
    pub(super) fn toss_cursor(&mut self, one: bool) -> bool {
        voxelcraft::session::storage::toss_cursor(&mut self.session, &mut self.mobs.entities, one)
    }

    /// The free-standing model pass shares the entity outline mask.
    pub(super) fn model_outline(
        &self,
        data: crate::entity::flags::MapData,
        uuid: crate::entity::holder::Uuid,
    ) -> Option<[u8; 3]> {
        data.has(crate::entity::flags::Flag::Glowing)
            .then(|| if uuid.is_some() { self.scoreboard.outline_rgb(&uuid.to_string()) } else { [255; 3] })
    }

    /// Spinning, bobbing models for nearby dropped items: a small cube for
    /// blocks, a flat icon for everything else, with extra copies for
    /// bigger stacks.
    pub(super) fn item_models(
        &self,
        alpha: f64,
        camera: DVec3,
        dial: crate::item::Dial,
        through: Option<Key>,
    ) -> Vec<BlockModel> {
        let mut out = Vec::new();
        for (i, item) in self.mobs.entities.items.iter().enumerate() {
            let far = item.pos.distance_squared(camera) > DRAW_DIST * DRAW_DIST;
            if far || through == Some(Key::Item(i)) {
                continue;
            }
            let pos = item.previous_pos.lerp(item.pos, alpha);
            // `ItemEntityRenderer`: `sin(ageInTicks / 10 + bobOffs) * 0.1 + 0.1`.
            let bob = 0.1 + 0.1 * (item.age * 2.0 + item.phase).sin() as f64;
            let light = pos + DVec3::Y * 0.25;
            let start = out.len();
            let spin = item.age + item.phase;
            // ItemEntity.getVisualRotationYInDegrees samples the turn
            // halfway through the tick, measured back from Java's 180°.
            let yaw = -std::f32::consts::FRAC_PI_2 - (spin + 0.5 / 20.);
            let owner = dial.on_entity(item.pos, yaw);
            self.dropped_models(item.stack, pos, spin, bob, camera, Some(owner), light, &mut out);
            if let Some(rgb) = self.model_outline(item.map_data, item.uuid) {
                for model in &mut out[start..] {
                    model.outline = Some(rgb);
                }
            }
        }
        // R14 (PRO-07): `VaultRenderer`: the display item at (0.5, 0.4, 0.5)
        // of the vault, turning 10 degrees a tick (`VaultClientData`).
        let spin = (self.started.elapsed().as_secs_f64() * 200.0).to_radians().rem_euclid(std::f64::consts::TAU) as f32;
        for (p, stack) in self.world.vault_displays() {
            let pos = p.as_dvec3() + DVec3::new(0.5, 0.4, 0.5);
            if pos.distance_squared(camera) <= DRAW_DIST * DRAW_DIST {
                // Lit as the vault's block is (`lightCoords`): from the open
                // cell above, not the vault's own solid cell.
                let light = p.as_dvec3() + DVec3::new(0.5, 1.5, 0.5);
                // VaultRenderer passes no item owner. NeedleDirectionHelper
                // supplies a constant zero rather than a player's bearing.
                self.dropped_models(stack, pos, spin, 0.0, camera, None, light, &mut out);
            }
        }
        // v1.0 gap track 6: `--item-review`'s staged item, at rest.
        if let Some((stack, pos, spin)) = self.item_review_drop() {
            self.dropped_models(stack, pos, spin, 0.0, camera, Some(dial), pos + DVec3::Y * 0.25, &mut out);
        }
        out
    }

    /// The models of a dropped `stack` lying at `pos`, turned `spin` and
    /// raised `bob` (with copies for bigger stacks). As Java's
    /// `ItemEntityRenderer` places them, the model's lowest point (its
    /// bounding box's) hovers 1/16 above the item's feet before the bob.
    #[allow(clippy::too_many_arguments)]
    fn dropped_models(
        &self,
        stack: Stack,
        pos: DVec3,
        spin: f32,
        bob: f64,
        camera: DVec3,
        dial: Option<crate::item::Dial>,
        light: DVec3,
        out: &mut Vec<BlockModel>,
    ) {
        // v1.8 Track 3: a resource pack's model for a stack on the ground,
        // held by its item entity (`ItemEntityRenderer`).
        use voxelcraft::resource_pack::models as pack;
        let view = match dial {
            Some(owner) => pack::View::new(pack::DisplayContext::Ground, pack::Holder::Thing).of("item").at(owner),
            None => pack::View::new(pack::DisplayContext::Ground, pack::Holder::None),
        };
        let _view = pack::enter(view);
        let packed = pack::item_kind(&stack) == pack::Kind::Flat;
        // v1.0 gap track 6b: beds, banners, the shield and two plants
        // drawn with their 3D model's ground transform.
        let mesh = voxelcraft::content::item_models::mesh(&stack)
            .map(|m| m.lowest(voxelcraft::content::item_models::Context::Ground) as f64);
        let block = crate::item::model_block(&stack);
        let icon = match block {
            Some(_) => None,
            None => crate::item::own_dial_layer(&stack, dial).or_else(|| crate::item::stack_flat_layer(&stack)),
        };
        let size = if block.is_some() { 1.0 } else { 0.5 };
        // v1.0 gap track 6d: a block item through its whole `ground`
        // transform, raised so its lowest point (`getModelBoundingBox`)
        // hovers `ITEM_MIN_HOVER_HEIGHT` over the feet.
        // v1.8 Track 3: a pack's flat sprite takes its model's own `ground`
        // transform the same way.
        let ground = (mesh.is_none() && (block.is_some() || packed)).then(|| {
            let local = voxelcraft::content::item_display::Context::Ground
                .matrix(&voxelcraft::content::item_display::drawn(&stack));
            (local, crate::render::extent_y(&stack, block, local).0 as f64)
        });
        // `ITEM_MIN_HOVER_HEIGHT` (a flat icon's quad starts at its bottom edge).
        let lift = HOVER;
        let sky_light = crate::entity::sky_light(&self.world, light);
        let block_light = self.torch_light(light);
        let copies = match stack.count {
            1 => 1,
            2..=16 => 2,
            17..=32 => 3,
            _ => 4,
        };
        for i in 0..copies {
            // Copies sit a little apart, the same way every frame.
            let k = i as f64;
            let offset = DVec3::new((k * 2.3).sin(), 0.0, (k * 1.7).cos()) * 0.06 * k.min(1.0);
            let mut min = pos + offset + DVec3::new(-size / 2.0, lift + bob + k * 0.03, -size / 2.0);
            if let Some(lowest) = mesh.or(ground.map(|g| g.1)) {
                // The model's origin, its lowest point hovering.
                min = pos + offset + DVec3::new(0.0, HOVER - lowest + bob + k * 0.03, 0.0);
            }
            let transform = ground.map(|(local, _)| {
                glam::Mat4::from_translation((min - camera).as_vec3()) * glam::Mat4::from_rotation_y(-spin) * local
            });
            out.push(BlockModel {
                outline: None,
                loose: None,
                patterns: None,
                lid: None,
                swing: None,
                min,
                size: if mesh.is_some() { 1.0 } else { size as f32 },
                block: block.unwrap_or(Block::AIR),
                sky_light,
                block_light,
                yaw: spin,
                icon,
                orient: None,
                tint: voxelcraft::entity::wolf_armor::item_tint_bytes(stack),
                glint: stack.has_foil(),
                translucent: crate::item::translucent(&stack),
                mesh: mesh.map(|_| (stack, voxelcraft::content::item_models::Context::Ground, view)),
                transform,
            });
        }
    }
}

/// `ItemEntityRenderer.ITEM_MIN_HOVER_HEIGHT`: how far a dropped item's
/// model floats above its feet at the bottom of its bob.
const HOVER: f64 = 1.0 / 16.0;

/// The orb pickup ding (Java's random pitch around 0.9) and, every five
/// levels, the level-up fanfare. `at` is `None` for the local player.
pub(super) fn xp_sounds(audio: &mut Audio, at: Option<DVec3>, chime: Option<f32>) {
    audio.play(Sound::Orb, at, 0.3, (0.55, 1.25));
    if let Some(volume) = chime {
        audio.play(Sound::LevelUp, at, volume, (1.0, 1.0));
    }
}

/// A bow or crossbow being loaded or loosed (shared by every input path).
pub(super) fn shot_sound(audio: &mut Audio, ranged: voxelcraft::session::ranged::Ranged) {
    use voxelcraft::session::ranged::Ranged;
    match ranged {
        Ranged::Drawing => {}
        // R16c: `CrossbowItem.onUseTick`'s charging sounds (`PLAYERS`, 0.5, 1).
        Ranged::CrossbowCharging { from, quick, middle } => {
            use voxelcraft::event_cues::Cue as C;
            let cue = match (middle, quick) {
                (true, _) => C::CrossbowLoadingMiddle,
                (false, 1) => C::CrossbowQuickCharge1,
                (false, 2) => C::CrossbowQuickCharge2,
                (false, 3) => C::CrossbowQuickCharge3,
                _ => C::CrossbowLoadingStart,
            };
            audio.play_event(cue, Some(from), None);
        }
        // R16: `CrossbowItem`'s own events: the loading end at 1 and
        // `1 / (r × 0.5 + 1) + 0.2`, the shot at 1 and `getShotPitch`
        // (`1 / (r × 0.5 + 1.8) + 0.53` for the middle arrow).
        Ranged::CrossbowLoaded { from } => {
            let pitch = voxelcraft::event_cues::Pitch::Ratio(1.0, 0.5, 1.0).roll(audio.uniform(), 0.0) + 0.2;
            let sound = Sound::Illager(crate::entity::illager::Cue::CrossbowLoaded);
            audio.play_in(SoundSource::Players, sound, Some(from), 1.0, (pitch, pitch));
        }
        Ranged::CrossbowFired { from } => {
            let pitch = voxelcraft::event_cues::Pitch::Ratio(1.0, 0.5, 1.8).roll(audio.uniform(), 0.0) + 0.53;
            let sound = Sound::Illager(crate::entity::illager::Cue::CrossbowShoot);
            audio.play_in(SoundSource::Players, sound, Some(from), 1.0, (pitch, pitch));
        }
        Ranged::ArrowShot { from, power } => {
            let pitch = (1.0 + 0.2 * (1.0 - power), 1.1 + 0.2 * (1.0 - power));
            audio.play(Sound::Bow, Some(from), 0.8, pitch);
        }
        Ranged::Charging { from, cue: Some(cue) } | Ranged::WeaponCue { from, cue: Some(cue) } => {
            weapon_sound(audio, cue, from);
        }
        Ranged::Charging { cue: None, .. } | Ranged::WeaponCue { cue: None, .. } => {}
    }
}

/// v1.0 gap track 6: one of the bundle sounds at Java's volume and pitch.
pub(super) fn bundle_sound(audio: &mut Audio, cue: voxelcraft::content::bundle::Cue, at: Option<DVec3>) {
    let (volume, pitch) = cue.volume_pitch();
    audio.play(Sound::Bundle(cue), at, volume, pitch);
}

/// 26.4.1 weapon instance pitches. Only the drowned throw, a trident
/// hitting a block and the Wind Burst explosion roll their own pitch.
pub(super) fn weapon_sound(audio: &mut Audio, cue: voxelcraft::weapons::Cue, at: DVec3) {
    use voxelcraft::{event_cues::Pitch, weapons::Cue};
    let pitch = match cue {
        Cue::DrownedShoot => Pitch::Shot.roll(audio.uniform(), 0.0),
        Cue::TridentHitGround => Pitch::Ratio(1.2, 0.2, 0.9).roll(audio.uniform(), 0.0),
        Cue::WindBurst => audio.spread(0.2) * 0.7,
        _ => 1.0,
    };
    // Tap the rolled pitch so LAN listeners hear the same attack.
    audio.play(Sound::Weapon(cue), Some(at), 1.0, (pitch, pitch));
}

/// Java's eye launch whoosh, pitched down like a thrown pearl.
/// v1.0 final Track F4: `InstrumentItem.play`, the instrument's sound at
/// the player in `RECORDS`, volume `range / 16` (Java clamps the gain to 1
/// and hears it linearly to 256 blocks, [`Sound::java_range`]), pitch 1.
pub(super) fn horn_sound(audio: &mut Audio, instrument: u8, from: DVec3) {
    // `playSound(player, player, ...)` plays at the player's feet.
    audio.play_in(SoundSource::Records, Sound::Horn(instrument), Some(from), 1.0, (1.0, 1.0));
}

/// R16: `EnderEyeItem.use`'s `ENDER_EYE_LAUNCH`, `NEUTRAL`, 1,
/// `lerp(r, 0.33, 0.5)`.
pub(super) fn eye_thrown_sound(audio: &mut Audio, from: DVec3) {
    audio.play_event(voxelcraft::event_cues::Cue::EnderEyeLaunch, Some(from), None);
}

/// An eye settling into the frame at `pos`, and the portal opening.
pub(super) fn frame_filled_sounds(audio: &mut Audio, pos: glam::IVec3, opened: bool) {
    audio.play(Sound::FrameFill, Some(pos.as_dvec3() + DVec3::splat(0.5)), 1.0, (0.9, 1.1));
    if opened {
        // Java plays this to everyone in the world, wherever they are.
        audio.play(Sound::PortalSpawn, None, 1.0, (1.0, 1.0));
    }
}

#[test]
fn weapon_pitches_are_fixed_unless_java_rolls_the_instance() {
    use voxelcraft::weapons::Cue;
    let mut audio = Audio::silent();
    audio.tap = Some(Vec::new());
    let at = DVec3::new(12., 63., 17.);
    for cue in Cue::ALL {
        let (min, max) = match cue {
            Cue::DrownedShoot => (1.0 / 1.2, 1.0 / 0.8),
            Cue::TridentHitGround => (1.2 / 1.1, 1.2 / 0.9),
            Cue::WindBurst => (0.56, 0.84),
            _ => (1.0, 1.0),
        };
        let mut pitches = Vec::new();
        for _ in 0..32 {
            weapon_sound(&mut audio, cue, at);
            let (sound, pos, gain, (lo, hi), source, hurt) = audio.tap.as_mut().unwrap().pop().unwrap();
            assert_eq!(hurt, None);
            assert_eq!((sound, pos, gain, source), (Sound::Weapon(cue), Some(at), 1.0, sound.source()));
            assert_eq!(lo, hi, "{cue:?} rerolls for each listener");
            assert!((min..=max).contains(&lo), "{cue:?} at {lo}");
            pitches.push(lo);
        }
        assert_eq!(pitches.iter().any(|&p| p != pitches[0]), min != max, "{cue:?}");
    }
}
