//! Client presentation of the v0.12 utility block uses (pots, cauldrons,
//! campfires, respawn anchors), and the host's follow-up for anchors.

use glam::{DVec3, IVec3};

use super::Game;
use crate::audio::{Audio, SoundSource, sounds::Sound};
use voxelcraft::entity::decor;
use voxelcraft::world::utilities::interact::Effect;

/// The sound of a utility block use, in Java's `BLOCKS` source
/// (v1.0 second gap round R16: each Java event's own sound).
pub(super) fn feedback(audio: &mut Audio, cell: IVec3, effect: Effect) {
    use voxelcraft::event_cues::Cue as C;
    let at = Some(cell.as_dvec3() + DVec3::splat(0.5));
    let blocks = Some(SoundSource::Blocks);
    let cue = match effect {
        // `dyedItemIteration` plays no sound; `FlowerPotBlock` and
        // `CampfireBlockEntity.placeFood` none either; an ender chest's
        // lid plays its own open sound (`world::lids`).
        Effect::Consumed
        | Effect::AnchorExploded
        | Effect::Washed
        | Effect::PotPlanted
        | Effect::PotEmptied
        | Effect::FoodPlaced
        | Effect::EnderChest => return,
        // `0.7 + 0.5 × pitchBend`.
        Effect::PotFilled { bend } => {
            let pitch = 0.7 + 0.5 * f32::from(bend) / 100.0;
            audio.play_event_at(C::DecoratedPotInsert, at, blocks, pitch);
            return;
        }
        // `CauldronInteraction`: the bucket's or bottle's own event, in
        // `BLOCKS`, at 1 and 1.
        Effect::Cauldron { fill, lava, snow, bottle } => match (bottle, fill) {
            (true, true) => C::BottleEmpty,
            (true, false) => C::BottleFill,
            (false, true) if lava => C::BucketEmptyLava,
            (false, true) if snow => C::BucketEmptyPowderSnow,
            (false, true) => C::BucketEmpty,
            (false, false) if lava => C::BucketFillLava,
            (false, false) if snow => C::BucketFillPowderSnow,
            (false, false) => C::BucketFill,
        },
        Effect::Lit { charge: true } => C::FireChargeUse,
        Effect::Lit { charge: false } => C::FlintAndSteelUse,
        // `ShovelItem.useOn`: level event 1009 with 0, `FIRE_EXTINGUISH`
        // at 0.5 and `2.6 + (r - r) × 0.8`.
        Effect::Doused => {
            let pitch = 2.6 + (audio.spread(0.8) - 1.0);
            let sound = Sound::Building(crate::audio::building::Cue::FireExtinguish);
            audio.play_in(SoundSource::Blocks, sound, at, 0.5, (pitch, pitch));
            return;
        }
        Effect::AnchorCharged => C::RespawnAnchorCharge,
        Effect::AnchorSpawn => C::RespawnAnchorSetSpawn,
    };
    audio.play_event(cue, at, blocks);
}

/// Sounds of placing, using and breaking decorations: each Java event's
/// own (v1.0 second gap round R16), the hanging entities' in `BLOCKS` and
/// the armor stand's in its own `NEUTRAL`.
pub(super) fn decor_feedback(audio: &mut Audio, at: DVec3, effect: decor::Effect) {
    use decor::{Effect as E, Kind};
    use voxelcraft::event_cues::Cue as C;
    let frame = |glow: bool, cue: C| C::frame(glow, cue);
    let cue = match effect {
        E::Refused => return,
        E::HurtMannequin | E::Placed(Kind::Mannequin) | E::Broken(Kind::Mannequin) => return,
        E::Placed(Kind::Frame { glow }) => frame(glow, C::ItemFramePlace),
        E::Placed(Kind::Painting(_)) => C::PaintingPlace,
        E::Placed(Kind::Stand) => C::ArmorStandPlace,
        E::ItemAdded { glow } => frame(glow, C::ItemFrameAddItem),
        E::ItemRotated { glow } => frame(glow, C::ItemFrameRotateItem),
        E::ItemRemoved { glow } => frame(glow, C::ItemFrameRemoveItem),
        E::Broken(Kind::Frame { glow }) => frame(glow, C::ItemFrameBreak),
        E::Broken(Kind::Painting(_)) => C::PaintingBreak,
        E::Broken(Kind::Stand) => C::ArmorStandBreak,
        E::Wobbled => C::ArmorStandHit,
        // `LivingEntity.onEquipItem`: the new piece's equip sound, in the
        // stand's `NEUTRAL`; taking one off plays nothing.
        E::Equipped(item) => {
            if let Some(cue) = item.and_then(voxelcraft::combat_cues::Cue::equip) {
                audio.play_in(SoundSource::Neutral, Sound::Combat(cue), Some(at), cue.volume(), cue.pitch());
            }
            return;
        }
    };
    audio.play_event(cue, Some(at), None);
}

impl Game {
    /// Items in item frames, as free-standing block models: a small block,
    /// or the item's icon flat in the frame. Only frames `view` draws from
    /// `camera` show their item (Java draws it with the frame), and not the
    /// one that view is `through`.
    pub(super) fn decor_models<'a>(
        &'a self,
        camera: DVec3,
        dial: crate::item::Dial,
        view: &'a voxelcraft::entity::draw_distance::DrawDistance,
        through: Option<voxelcraft::entity::targets::Key>,
    ) -> impl Iterator<Item = crate::render::BlockModel> + 'a {
        // A filled map whose data exists is drawn as its image instead
        // (`entity::decor`), as Java's renderer does.
        let maps = &self.world.maps;
        let shows_map = move |s: &voxelcraft::inventory::Stack| {
            voxelcraft::world::maps::has_map_id(s) && s.map_id.is_some_and(|id| maps.maps.contains_key(&id))
        };
        decor::framed_items(&self.mobs.entities.decor, through, camera, view).filter(move |f| !shows_map(&f.2)).map(
            move |(centre, orient, stack, sky, torch, frame)| {
                let outline = self.model_outline(frame.map_data, frame.uuid);
                // v1.8 Track 3: a resource pack's model for a framed stack
                // (`ItemFrameRenderer`: `fixed`, held by the frame).
                use voxelcraft::resource_pack::models as pack;
                let owner = frame.frame_dial(dial);
                let view = pack::View::new(pack::DisplayContext::Fixed, pack::Holder::Thing).of("item_frame").at(owner);
                let _view = pack::enter(view);
                let packed = pack::item_kind(&stack) == pack::Kind::Flat;
                let block = crate::item::model_block(&stack);
                // v1.0 gap track 6b: a 3D item mesh, at Java's frame scale
                // (0.5) and `fixed` transform; the frame's turn faces model
                // +Z out of the wall where Java's faces -Z, so it turns once
                // more.
                if voxelcraft::content::item_models::has_mesh_for(&stack) {
                    return crate::render::BlockModel {
                        outline,
                        loose: None,
                        patterns: None,
                        lid: None,
                        swing: None,
                        min: centre,
                        size: 0.5,
                        block: voxelcraft::world::block::Block::AIR,
                        sky_light: sky,
                        block_light: torch,
                        yaw: 0.0,
                        icon: None,
                        orient: Some(orient * glam::Quat::from_rotation_y(std::f32::consts::PI)),
                        tint: [255; 4],
                        glint: stack.has_foil(),
                        translucent: false,
                        mesh: Some((stack, voxelcraft::content::item_models::Context::Fixed, view)),
                        transform: None,
                    };
                }
                // v1.0 gap track 6d: a block item through `ItemFrameRenderer`'s
                // chain and its whole `fixed` transform (`block/block`: half
                // size; chests and heads turned half about y, fences, walls
                // and anvils a quarter): Java's model +Z points into the
                // wall, and its plane is 7/16 out from the cell's centre.
                // v1.8 Track 3: a pack's flat sprite goes through the same
                // chain with its model's own `fixed` transform.
                if block.is_some() || packed {
                    let at = centre - camera;
                    let local = voxelcraft::content::item_display::Context::Fixed
                        .matrix(&voxelcraft::content::item_display::drawn(&stack));
                    let transform = glam::Mat4::from_translation(at.as_vec3())
                        * glam::Mat4::from_quat(orient * glam::Quat::from_rotation_y(std::f32::consts::PI))
                        * glam::Mat4::from_scale(glam::Vec3::splat(0.5))
                        * local;
                    return crate::render::BlockModel {
                        outline,
                        loose: None,
                        patterns: None,
                        lid: None,
                        swing: None,
                        min: DVec3::ZERO,
                        size: 1.0,
                        block: block.unwrap_or(voxelcraft::world::block::Block::AIR),
                        sky_light: sky,
                        block_light: torch,
                        yaw: 0.0,
                        icon: if block.is_none() { crate::item::stack_flat_layer(&stack) } else { None },
                        orient: None,
                        tint: voxelcraft::entity::wolf_armor::item_tint_bytes(stack),
                        glint: stack.has_foil(),
                        translucent: crate::item::translucent(&stack),
                        mesh: None,
                        transform: Some(transform),
                    };
                }
                let size = 0.5;
                let icon = crate::item::own_dial_layer(&stack, owner).or_else(|| crate::item::stack_flat_layer(&stack));
                crate::render::BlockModel {
                    outline,
                    loose: None,
                    patterns: None,
                    lid: None,
                    swing: None,
                    min: centre - DVec3::splat(size / 2.0),
                    size: size as f32,
                    block: voxelcraft::world::block::Block::AIR,
                    sky_light: sky,
                    block_light: torch,
                    yaw: 0.0,
                    icon,
                    orient: Some(orient),
                    tint: voxelcraft::entity::wolf_armor::item_tint_bytes(stack),
                    glint: stack.has_foil(),
                    translucent: crate::item::translucent(&stack),
                    mesh: None,
                    transform: None,
                }
            },
        )
    }

    /// `--decor`: places a decoration as its item would, then fills a
    /// frame or dresses a stand with `held`: the one it placed, or one that
    /// is there already. An End crystal may be placed on anything.
    pub(super) fn place_scripted_decor(
        &mut self,
        pos: IVec3,
        face: IVec3,
        item: voxelcraft::item::Item,
        held: Option<voxelcraft::item::Item>,
    ) {
        let yaw = voxelcraft::knockback::java_yaw_degrees(self.session.player.yaw);
        let entities = &mut self.mobs.entities;
        let foot = (pos + face).as_dvec3() + glam::DVec3::new(0.5, 0.0, 0.5);
        if item == voxelcraft::entity::crystal::END_CRYSTAL {
            entities.crystals.spawn(foot, None, false, true);
            return;
        }
        let stand = |d: &decor::Decor| d.kind == decor::Kind::Stand && d.pos.distance_squared(foot) < 0.01;
        let there = entities.decor.iter().position(stand);
        if there.is_none() && !matches!(entities.place_decor(&self.world, item, pos, face, yaw, &[]), Some(Some(_))) {
            log::warn!("--decor {pos}: {} doesn't fit there", item.name());
            return;
        }
        let there = there.unwrap_or(entities.decor.len() - 1);
        let (Some(d), Some(held)) = (entities.decor.get_mut(there), held) else { return };
        let stack = voxelcraft::inventory::Stack::new(held, 1);
        match decor::stand_slot(&stack) {
            Some(piece) if d.kind == decor::Kind::Stand => d.armor[piece as usize] = Some(stack),
            _ if matches!(d.kind, decor::Kind::Frame { .. }) => d.item = Some(stack),
            _ => log::warn!("--decor {pos}: a {} can't hold {}", item.name(), held.name()),
        }
    }

    /// Respawn anchors any player used outside the Nether explode like a bed
    /// (`RespawnAnchorBlock.explode`, power 5).
    pub(super) fn explode_anchors(&mut self) {
        for cell in self.world.take_anchor_blasts() {
            self.explode(
                cell.as_dvec3() + DVec3::splat(0.5),
                5.0,
                voxelcraft::simulation::damage::Cause::BAD_RESPAWN_POINT,
                false,
            );
        }
    }

    /// The host's part of a utility use.
    pub(super) fn present_utility(&mut self, cell: IVec3, effect: Effect) {
        match effect {
            Effect::EnderChest => self.open_ender_chest(cell),
            Effect::AnchorSpawn => self.tell_spawn_set(&super::lan::PlayerRef::Host),
            _ => {}
        }
    }

    /// The ender chest at `pos` shows this player's ender inventory, lent
    /// to the world's chest table while the screen is open.
    fn open_ender_chest(&mut self, pos: IVec3) {
        if self.inventory_open {
            return;
        }
        self.world.lend_chest(pos, self.session.ender);
        self.open_chest(pos);
    }

    /// Closing a chest screen: an ender chest's contents go back to the player.
    pub(super) fn close_ender_chest(&mut self, pos: IVec3) {
        if let Some(contents) = self.world.take_lent_chest(pos) {
            self.session.ender = contents;
        }
    }

    /// The ender inventory as it stands, including an open ender chest's.
    pub(super) fn ender_for_save(&self) -> voxelcraft::world::chest::Chest {
        match self.body.container {
            super::Container::Chest(pos) if self.inventory_open && self.world.lent_chest() == Some(pos) => {
                self.world.chest(pos).copied().unwrap_or(self.session.ender)
            }
            _ => self.session.ender,
        }
    }
}
