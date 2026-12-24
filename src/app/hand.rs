//! First-person hand animation: swings, lowering and raising on item
//! switches, and the bob of walking.

use crate::inventory::Inventory;
use crate::item::Item;
use crate::render::hand::Hand;
use voxelcraft::content::item_use::{UseAnimation, UsePose, Using};

/// A swing takes six ticks, like Minecraft's.
const SWING_TIME: f32 = 0.3;
/// The hand's height filter runs once per game tick, as Java's does.
const TICK: f32 = 0.05;

#[derive(Clone)]
pub(super) struct HandAnim {
    /// Seconds into the current swing.
    swing: Option<f32>,
    /// Java's `mainHandHeight` (1 raised .. 0 lowered) now and a tick ago,
    /// followed by the seconds into the current tick.
    height: f32,
    previous_height: f32,
    tick_time: f32,
    /// The item drawn in the hand: it only changes while lowered.
    shown: Option<Item>,
    /// v1.14 Track 7: the item in use, by either hand, for both views'
    /// poses; the ticks since a charged spear last hit
    /// (`ticksSinceKineticHitFeedback`); and Riptide's spin.
    using: Option<Using>,
    since_hit: Option<u32>,
    spin: bool,
    /// v1.14 Track 19: this player's line is out (`Player.fishing`).
    pub(super) fishing: bool,
    /// v1.0 second gap round R5: the off-hand's side
    /// (`FirstPersonHandsAndItems.offHandHeight`, `offHandItem`): the stack
    /// it holds now, the stack drawn (it only changes while lowered), its
    /// height now and a tick ago, and its own swing.
    off_held: Option<voxelcraft::inventory::Stack>,
    off_shown: Option<voxelcraft::inventory::Stack>,
    off_height: f32,
    off_previous_height: f32,
    off_swing: Option<f32>,
    /// The drawn crossbow's charge time.
    charge_ticks: f32,
    /// How long the swing under way takes, in seconds: the swung item's
    /// (`SwingAnimation.duration`), kept from its start.
    swing_length: f32,
    off_swing_length: f32,
}

impl Default for HandAnim {
    fn default() -> Self {
        Self {
            swing: None,
            height: 0.0,
            previous_height: 0.0,
            tick_time: 0.0,
            shown: None,
            using: None,
            since_hit: None,
            spin: false,
            fishing: false,
            off_held: None,
            off_shown: None,
            off_height: 0.0,
            off_previous_height: 0.0,
            off_swing: None,
            charge_ticks: 0.0,
            swing_length: SWING_TIME,
            off_swing_length: SWING_TIME,
        }
    }
}

/// `ItemStack.getSwingAnimation().duration()` in seconds: a spear's jab
/// takes its attack duration, everything else six ticks.
fn swing_length(item: Option<Item>) -> f32 {
    item.and_then(voxelcraft::weapons::spear_tier)
        .map_or(SWING_TIME, |tier| (voxelcraft::weapons::spear::stats(tier).attack_duration * 20.0).floor() * TICK)
}

impl HandAnim {
    /// A container shows both selected stacks immediately, independently
    /// of how far the first-person models have lowered during the switch.
    pub(super) fn selected(&self, main: Option<Item>, off: Option<crate::inventory::Stack>) -> Self {
        Self { shown: main, off_shown: off, ..self.clone() }
    }

    /// Swings the arm (breaking, hitting, placing). A swing already past
    /// halfway starts over, so holding the button keeps it going.
    /// Seconds into the current swing, for LAN clients to draw others' arms.
    pub(super) fn swing_time(&self) -> Option<f32> {
        self.swing
    }
    /// Mirrors a remote player's swing.
    pub(super) fn set_swing_time(&mut self, t: Option<f32>) {
        self.swing_length = swing_length(self.shown);
        self.swing = t.filter(|t| t.is_finite() && (0.0..self.swing_length).contains(t));
    }
    /// v1.3 Track 3 (UX-03c): seconds into the off-hand's current swing, for
    /// LAN clients to draw other players' off-hand swings.
    pub(super) fn off_swing_time(&self) -> Option<f32> {
        self.off_swing
    }
    /// Mirrors a remote player's off-hand swing.
    pub(super) fn set_off_swing_time(&mut self, t: Option<f32>) {
        self.off_swing_length = swing_length(self.off_shown.map(|s| s.item));
        self.off_swing = t.filter(|t| t.is_finite() && (0.0..self.off_swing_length).contains(t));
    }

    /// v1.0 gap track 6: shows `item` raised at once, with no swing (the
    /// item review's held models).
    pub(super) fn show_now(&mut self, item: Option<Item>) {
        self.shown = item;
        self.height = 1.0;
        self.previous_height = 1.0;
        self.swing = None;
    }

    pub(super) fn swing(&mut self) {
        if self.swing.is_none_or(|t| t >= self.swing_length * 0.5) {
            self.swing = Some(0.0);
            self.swing_length = swing_length(self.shown);
        }
    }

    /// v1.14 Track 7: takes back a swing begun for the click that turned
    /// out to start using an item: `Item.use` consumes the click without
    /// swinging (a shield, spyglass, horn, brush, bow or drink).
    pub(super) fn take_back_swing(&mut self) {
        for swing in [&mut self.swing, &mut self.off_swing] {
            if *swing == Some(0.0) {
                *swing = None;
            }
        }
    }

    /// v1.0 second gap round R5: the off-hand's own swing
    /// (`swing(InteractionHand.OFF_HAND)`), when its use took the click.
    /// A main-hand swing begun for the same click is taken back.
    pub(super) fn swing_off(&mut self) {
        if self.swing == Some(0.0) {
            self.swing = None;
        }
        if self.off_swing.is_none_or(|t| t >= self.off_swing_length * 0.5) {
            self.off_swing = Some(0.0);
            self.off_swing_length = swing_length(self.off_shown.map(|s| s.item));
        }
    }

    /// v1.2 Track 7 (UX-03c): `FirstPersonHandsAndItems.itemUsed`: the
    /// hand (`off`: the off-hand) drops to its lowest at once and rises
    /// again at the next ticks (its height a tick ago stays, so the drop
    /// shows within the tick).
    pub(super) fn item_used(&mut self, off: bool) {
        if off {
            self.off_height = 0.0;
        } else {
            self.height = 0.0;
        }
    }

    /// What `session`'s hands hold and do this frame, with the hotbar slot
    /// `selected`: the off-hand's stack, the item in use and a drawn
    /// crossbow's charge time (`CrossbowItem.getChargeDuration`).
    pub(super) fn follow(&mut self, session: &voxelcraft::session::PlayerSession, selected: usize) {
        self.off_held = session.inventory.offhand;
        self.using = session.using(selected);
        let used = if self.using.is_some_and(|u| u.off) { self.off_held } else { session.inventory.get(selected) };
        let charge = voxelcraft::session::ranged::crossbow_charge_ticks(
            used.map_or(Default::default(), |s| s.active_enchants()),
        );
        self.charge_ticks = charge.max(1) as f32;
        self.since_hit = session.ticks_since_kinetic_hit();
        self.spin = session.player.spin_attack;
    }

    /// Advances equip/swing animation. Walking bob is shared with the camera.
    /// `swap_scale` is the session's `getItemSwapScale`: the hand dips on an
    /// item switch and after every attack or miss, rising as the charge returns.
    /// v1.0 R15b: `busy` (`isHandsBusy`, steering a boat) takes both hands
    /// down at 0.4 a tick.
    pub(super) fn update(&mut self, dt: f32, held: Option<Item>, swap_scale: f32, busy: bool) {
        for (swing, length) in [(&mut self.swing, self.swing_length), (&mut self.off_swing, self.off_swing_length)] {
            if let Some(t) = swing {
                *t += dt;
                if *t >= length {
                    *swing = None;
                }
            }
        }
        // Java `FirstPersonHandsAndItems.tick`: ease toward the cubed charge,
        // or all the way down while the item shown differs, at most 0.4 a tick.
        self.tick_time += dt;
        while self.tick_time >= TICK {
            self.tick_time -= TICK;
            self.previous_height = self.height;
            let target = if busy || held != self.shown { 0.0 } else { swap_scale * swap_scale * swap_scale };
            self.height += (target - self.height).clamp(-0.4, 0.4);
            if self.height < 0.1 {
                self.shown = held;
            }
            // v1.0 second gap round R5: the off-hand eases toward 1, or down
            // while the item shown differs, with no attack charge.
            self.off_previous_height = self.off_height;
            let same = self.off_held.map(|s| s.item) == self.off_shown.map(|s| s.item);
            self.off_height += (if same && !busy { 1.0 } else { 0.0 } - self.off_height).clamp(-0.4, 0.4);
            if self.off_height < 0.1 || same {
                self.off_shown = self.off_held;
            }
        }
    }

    /// The off-hand's 0 raised .. 1 lowered, interpolated within the tick.
    fn off_equip(&self) -> f32 {
        let t = (self.tick_time / TICK).min(1.0);
        1.0 - (self.off_previous_height + (self.off_height - self.off_previous_height) * t)
    }

    /// The part of the current tick gone by.
    fn partial(&self) -> f32 {
        (self.tick_time / TICK).min(1.0)
    }

    /// The item in use in this hand, within the tick.
    fn use_pose(&self, off: bool) -> Option<UsePose> {
        self.using.filter(|u| u.off == off).map(|u| UsePose::new(u, self.partial()))
    }

    /// v1.1 Track 7: the pulling sprite (`item::pulling_layer`) of the bow
    /// or crossbow being drawn in the main hand (`off`: the off-hand), from
    /// the whole ticks it has been used, as Java's item model reads
    /// `use_duration`; `None` when that hand isn't drawing one.
    /// v1.14 Track 19: or the cast rod in the hand that holds the line
    /// (`FishingHookRenderer.getHoldingArm`: the off-hand only when the
    /// main hand has no rod).
    fn pull_icon(&self, off: bool) -> Option<u16> {
        let item = if off { self.off_shown.map(|s| s.item) } else { self.shown }?;
        self.used_icon(item, self.shown, off)
    }

    /// The same for `item` in that hand while the main hand has `main`.
    fn used_icon(&self, item: Item, main: Option<Item>, off: bool) -> Option<u16> {
        if item == Item::FISHING_ROD {
            let holds_line = self.fishing && !(off && main == Some(item));
            return holds_line.then(crate::item::cast_rod_layer);
        }
        let u = self.using.filter(|u| u.off == off)?;
        crate::item::pulling_layer(item, u.ticks, self.charge_ticks as u32)
    }

    /// v1.14 Track 19: what `slot` (`None`: the off-hand's) of this
    /// player's `inventory` shows while they use what is in it: Java's
    /// `fishing_rod/cast` and `using_item` ask whose stack it is, wherever
    /// that is drawn (`Hud.extractSlot`, `AbstractContainerScreen
    /// .extractSlot`). A resource pack's own model asks for itself.
    pub(super) fn slot_icon(&self, inventory: &Inventory, selected: usize, slot: Option<usize>) -> Option<u16> {
        use voxelcraft::resource_pack::models::{Kind, item_kind};
        if slot.is_some_and(|s| s != selected) {
            return None;
        }
        let main = inventory.get(selected);
        let held = if slot.is_some() { main } else { inventory.offhand }?;
        let icon = self.used_icon(held.item, main.map(|s| s.item), slot.is_none())?;
        (item_kind(&held) == Kind::Own).then_some(icon)
    }

    /// Progress of the main or off-hand's swing, 0 to 1.
    fn swing_progress(&self, off: bool) -> f32 {
        let (t, length) = if off { (self.off_swing, self.off_swing_length) } else { (self.swing, self.swing_length) };
        t.map_or(0.0, |t| t / length)
    }

    /// 0 raised .. 1 lowered, interpolated within the tick.
    fn equip(&self) -> f32 {
        1.0 - (self.previous_height + (self.height - self.previous_height) * (self.tick_time / TICK).min(1.0))
    }

    pub(super) fn appearance(
        &self,
        vitals: &crate::simulation::survival::Vitals,
        alpha: f64,
        worn: [Option<crate::inventory::Stack>; 4],
        held: Option<crate::inventory::Stack>,
        offhand: Option<crate::inventory::Stack>,
    ) -> crate::entity::model::PlayerAppearance {
        // v1.2 Track 7 (UX-03c): the swing is the off-hand's when it swung
        // last (Java keeps one `currentSwing`, which `swing(hand)` replaces).
        let swing_off = match (self.swing, self.off_swing) {
            (Some(main), Some(off)) => off < main,
            (None, Some(_)) => true,
            _ => false,
        };
        let (aim, aim_off) = self.aims();
        crate::entity::model::PlayerAppearance {
            held: self.shown,
            swing: self.swing_progress(swing_off),
            aim_off,
            swing_off,
            using: self.using,
            since_hit: self.since_hit.map(|t| t as f32 + self.partial()),
            hurt: vitals.since_damage() < 0.5,
            invisible: vitals.effects.has(crate::simulation::effects::Effect::Invisibility),
            death: vitals.death_time(),
            alpha: alpha as f32,
            armor: crate::entity::armor::from_stacks(&worn),
            // v1.1 Track 7: a drawn bow's or crossbow's pulling sprite.
            held_icon: self.pull_icon(false),
            off_icon: self.pull_icon(true),
            held_statue: held
                .filter(|s| Some(s.item) == self.shown)
                .and_then(crate::world::copper_golem_statue::item_model),
            held_tint: held
                .filter(|s| Some(s.item) == self.shown)
                .and_then(|s| voxelcraft::inventory::components::icon_tint(&s)),
            held_stack: held.filter(|s| Some(s.item) == self.shown),
            off_stack: offhand,
            aim,
            glowing: vitals.effects.glowing() && vitals.death_time().is_none(),
            // Set where the player's name is known (`getTeamColor`).
            outline: None,
            // Set where the player's game mode is.
            ghost: false,
            elytra: voxelcraft::content::elytra::shows_wings(worn[1]),
            burning: vitals.burning(),
            view: glam::Vec3::ZERO,
            // The host's own come from its settings where its model is drawn.
            model_parts: Default::default(),
            // v1.0 R17c: likewise Main Hand (`Bot::dress` for others).
            left_handed: false,
            // R11f: likewise the shoulder parrots.
            shoulders: [None; 2],
            // v1.1 Track 5 (PRO-06): a worn head or skull; v1.14 Track 6: or
            // anything else the head slot shows as an item.
            head: crate::entity::model::worn_head::worn_item(worn[0]),
            // v1.5 Track 6 (DEF-04): likewise the skin (`Game::update_skins`).
            skin: Default::default(),
        }
    }

    /// v1.2 Track 7 (UX-03c): the use pose and whether it is the
    /// off-hand's (`AvatarRenderer.getArmPose` for each hand): an item the
    /// off-hand draws poses the off arm; a charged crossbow is held out
    /// from whichever hand holds it while nothing swings (the main hand's
    /// first).
    fn aims(&self) -> (crate::entity::model::Aim, bool) {
        use crate::entity::model::Aim;
        let off_item = self.off_shown.map(|s| s.item);
        let swinging = self.swing.is_some() || self.off_swing.is_some();
        let hold = |item: Option<Item>| item == Some(Item::CHARGED_CROSSBOW) && !swinging;
        // The main hand's two-handed pose leaves the off-hand none.
        if hold(self.shown) {
            return (Aim::CrossbowHold, false);
        }
        match self.using {
            Some(u) => (self.aim_with(u, if u.off { off_item } else { self.shown }), u.off),
            None if hold(off_item) => (Aim::CrossbowHold, true),
            None => (Aim::None, false),
        }
    }

    /// Java's `HumanoidModel.ArmPose` for `item` while it is used. Food and
    /// drinks have none: they are held as any item.
    fn aim_with(&self, u: Using, item: Option<Item>) -> crate::entity::model::Aim {
        use crate::entity::model::Aim;
        match u.animation {
            UseAnimation::Block => Aim::Block,
            UseAnimation::Bow => Aim::Bow,
            UseAnimation::Crossbow => Aim::CrossbowCharge((u.ticks as f32 / self.charge_ticks.max(1.0)).min(1.0)),
            UseAnimation::Trident => Aim::Trident,
            UseAnimation::Spyglass => Aim::Spyglass,
            UseAnimation::TootHorn => Aim::TootHorn,
            UseAnimation::Brush => Aim::Brush(u.remaining()),
            // v1.0 round 2 R1: a charging spear's `ArmPose.SPEAR`. Another
            // item used like one has no `kinetic_weapon` to move by: it is
            // held out as a spear at rest, which is the same for each.
            UseAnimation::Spear => {
                use voxelcraft::weapons::{spear::kinetic, spear_tier};
                match item.and_then(spear_tier) {
                    Some(tier) => Aim::Spear(UsePose::new(u, self.partial()).held(), kinetic(tier)),
                    None => Aim::Spear(0.0, kinetic(crate::item::Tier::Wood)),
                }
            }
            UseAnimation::None | UseAnimation::Eat | UseAnimation::Drink | UseAnimation::Bundle => Aim::None,
        }
    }

    /// The hands to draw in first person.
    pub(super) fn view(&self, sky_light: f32, block_light: f32) -> Hand {
        Hand {
            item: self.shown,
            block: None,
            swing: self.swing_progress(false),
            equip: self.equip(),
            use_pose: self.use_pose(false),
            since_hit: self.since_hit.map(|t| t as f32 + self.partial()),
            spin: self.spin,
            sky_light,
            block_light,
            // v1.1 Track 7: a drawn bow's or crossbow's pulling sprite (a
            // compass or clock frame is stamped over it by `stamp_hand`).
            icon: self.pull_icon(false),
            tint: None,
            map: None,
            off_map: None,
            map_small: false,
            invisible: false,
            glint: false,
            translucent: false,
            mesh: None,
            stack: None,
            charge_ticks: self.charge_ticks,
            // The view fills these in (`View::hands`).
            fov: None,
            warp: glam::Mat4::IDENTITY,
            activation: None,
            // v1.5 Track 6 (DEF-04): the default skin; the view's player's
            // own is set where the view is built.
            skin: None,
            slim: false,
            // The off-hand's animation; `Game::map_hand` dresses it.
            off: Some(Box::new(Hand {
                stack: self.off_shown,
                swing: self.swing_progress(true),
                equip: self.off_equip(),
                use_pose: self.use_pose(true),
                charge_ticks: self.charge_ticks,
                since_hit: self.since_hit.map(|t| t as f32 + self.partial()),
                spin: self.spin,
                icon: self.pull_icon(true),
                ..Default::default()
            })),
            // v1.0 R17c: set from Main Hand where the host's view is built.
            left_handed: false,
            // v1.2 Track 7: likewise Skin Customization's sleeves.
            hide_sleeves: [false; 2],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(h: &mut HandAnim, ticks: u32, held: Option<Item>, scale: f32) {
        for _ in 0..ticks {
            h.update(TICK, held, scale, false);
        }
    }

    /// `item` used for `ticks` ticks of an endless use.
    fn used(item: Item, off: bool, ticks: u32) -> Option<Using> {
        Using::new(&voxelcraft::inventory::Stack::new(item, 1), off, ticks, voxelcraft::content::item_use::LONGEST)
    }

    #[test]
    fn switching_items_lowers_then_raises_the_hand() {
        let mut h = HandAnim::default();
        let stick = Some(Item::STICK);
        run(&mut h, 6, None, 1.0);
        assert_eq!((h.shown, h.height), (None, 1.0), "raised, empty");
        // 0.4 a tick down; the item changes once the hand is below 0.1.
        run(&mut h, 2, stick, 0.0);
        assert_eq!(h.view(1.0, 0.0).item, None, "still lowering the empty hand");
        run(&mut h, 1, stick, 0.0);
        assert_eq!(h.shown, stick);
        run(&mut h, 10, stick, 1.0);
        assert_eq!((h.height, h.equip()), (1.0, 0.0));
        h.swing();
        assert!(h.view(1.0, 0.0).swing == 0.0);
        h.update(0.15, stick, 1.0, false);
        assert!((h.view(1.0, 0.0).swing - 0.5).abs() < 1e-5);
        h.update(0.2, stick, 1.0, false);
        assert_eq!(h.view(1.0, 0.0).swing, 0.0, "done");
    }

    #[test]
    fn the_hand_dips_with_the_cubed_attack_charge_and_rises_again() {
        let mut h = HandAnim::default();
        let sword = Some(Item::STICK);
        run(&mut h, 10, sword, 1.0);
        assert_eq!(h.equip(), 0.0);
        // An attack restarts the swap scale at 0: the target is zero, but the
        // item stays because it is the one held.
        run(&mut h, 1, sword, 0.0);
        assert!((h.height - 0.6).abs() < 1e-6);
        run(&mut h, 3, sword, 0.0);
        assert_eq!((h.height, h.shown), (0.0, sword));
        // Half the charge is an eighth of the height; the hand eases up by at most 0.4 a tick.
        run(&mut h, 1, sword, 0.5);
        assert!((h.height - 0.125).abs() < 1e-6);
        run(&mut h, 1, sword, 1.0);
        assert!((h.height - 0.525).abs() < 1e-6);
    }

    /// v1.0 second gap round R5: the off-hand lowers and raises on its own
    /// when its item changes (`offHandHeight`, no attack charge), swings
    /// on its own, and a bow it draws is the off-hand's.
    #[test]
    fn the_off_hand_has_its_own_height_swing_and_draw() {
        use voxelcraft::inventory::Stack;
        let mut h = HandAnim::default();
        let torch = Stack::new(Item::STICK, 1);
        h.off_held = Some(torch);
        h.charge_ticks = 25.0;
        run(&mut h, 5, None, 0.0);
        assert_eq!(h.off_shown, Some(torch), "from nothing the item shows at once");
        assert_eq!(h.off_equip(), 0.0, "the main hand's attack charge doesn't lower it");
        let bow = Stack::new(Item::BOW, 1);
        h.off_held = Some(bow);
        run(&mut h, 2, None, 1.0);
        assert_eq!(h.off_shown, Some(torch), "still lowering the old item");
        assert!((h.off_equip() - 0.4).abs() < 1e-6, "0.4 a tick down");
        run(&mut h, 1, None, 1.0);
        assert_eq!(h.off_shown, Some(bow));
        run(&mut h, 4, None, 1.0);
        assert_eq!(h.off_equip(), 0.0);
        // A swing of its own takes back the main hand's fresh swing.
        h.swing();
        h.swing_off();
        assert_eq!(h.view(1.0, 0.0).swing, 0.0);
        h.update(0.15, None, 1.0, false);
        assert!((h.swing_progress(true) - 0.5).abs() < 1e-5);
        // Drawing from the off-hand: its view carries the draw, not the main's.
        h.using = used(Item::BOW, true, 6);
        h.update(TICK, None, 1.0, false);
        assert!(h.view(1.0, 0.0).use_pose.is_none());
        assert_eq!(h.view(1.0, 0.0).off.unwrap().use_pose.unwrap().animation, UseAnimation::Bow);
        // v1.1 Track 7: the off-hand's bow shows its pulling sprite, in
        // first and third person; the main hand shows none.
        let six = crate::item::pulling_layer(Item::BOW, 6, 25);
        assert_eq!(h.view(1.0, 0.0).off.unwrap().icon, six);
        assert_eq!(h.view(1.0, 0.0).icon, None);
        let look = h.appearance(&Default::default(), 1.0, [None; 4], None, Some(bow));
        assert_eq!((look.held_icon, look.off_icon), (None, six));
    }

    /// v1.1 Track 7 (UX-03c): a bow drawn in the main hand shows Java's
    /// pulling sprite for the whole ticks drawn, in the first-person hand
    /// and on the third-person model, and the plain bow once released.
    #[test]
    fn a_drawn_bow_shows_its_pulling_sprite() {
        let mut h = HandAnim::default();
        let bow = Some(Item::BOW);
        run(&mut h, 10, bow, 1.0);
        assert_eq!(h.view(1.0, 0.0).icon, None);
        h.charge_ticks = 25.0;
        for (ticks, stage) in [(0, 0), (12, 0), (13, 1), (18, 2)] {
            h.using = used(Item::BOW, false, ticks);
            h.update(TICK, bow, 1.0, false);
            let want = crate::item::pulling_layer(Item::BOW, ticks, 25);
            assert_eq!(
                want.map(|l| voxelcraft::world::block::tex::item_index(l).unwrap() - crate::item::track7_icon_base()),
                Some(stage)
            );
            assert_eq!(h.view(1.0, 0.0).icon, want, "{ticks} ticks");
            let stack = voxelcraft::inventory::Stack::new(Item::BOW, 1);
            let look = h.appearance(&Default::default(), 1.0, [None; 4], Some(stack), None);
            assert_eq!((look.held_icon, look.off_icon), (want, None), "{ticks} ticks");
        }
        h.using = None;
        h.update(TICK, bow, 1.0, false);
        assert_eq!(h.view(1.0, 0.0).icon, None, "released");
    }

    /// v1.14 Track 19: while the line is out, the hand that holds it shows
    /// the cast rod in both views: the off-hand only when the main hand has
    /// no rod.
    #[test]
    fn a_rod_whose_line_is_out_shows_cast() {
        let rod = voxelcraft::inventory::Stack::new(Item::FISHING_ROD, 1);
        let cast = Some(crate::item::cast_rod_layer());
        for (main, off, fishing, want) in [
            (Some(rod), None, false, (None, None)),
            (Some(rod), None, true, (cast, None)),
            (Some(rod), Some(rod), true, (cast, None)),
            (None, Some(rod), true, (None, cast)),
        ] {
            let mut h = HandAnim { off_held: off, fishing, ..Default::default() };
            run(&mut h, 10, main.map(|s| s.item), 1.0);
            let look = h.appearance(&Default::default(), 1.0, [None; 4], main, off);
            assert_eq!((look.held_icon, look.off_icon), want);
            let view = h.view(1.0, 0.0);
            assert_eq!((view.icon, view.off.unwrap().icon), want);
        }
    }

    /// v1.2 Track 7 (UX-03c): `itemUsed` drops the used hand to its lowest
    /// at once (shown within the tick, from where it was), and it rises 0.4
    /// a tick after; the other hand stays.
    #[test]
    fn an_item_use_dips_that_hand_and_it_rises_again() {
        use voxelcraft::inventory::Stack;
        let mut h = HandAnim::default();
        let stick = Some(Item::STICK);
        h.off_held = Some(Stack::new(Item::STICK, 1));
        run(&mut h, 10, stick, 1.0);
        assert_eq!((h.equip(), h.off_equip()), (0.0, 0.0));
        h.item_used(false);
        assert_eq!(h.height, 0.0);
        assert_eq!(h.off_equip(), 0.0, "the off-hand stays up");
        run(&mut h, 1, stick, 1.0);
        assert!((h.height - 0.4).abs() < 1e-6 && h.shown == stick);
        run(&mut h, 2, stick, 1.0);
        assert_eq!(h.height, 1.0);
        h.item_used(true);
        run(&mut h, 1, stick, 1.0);
        assert!((h.off_height - 0.4).abs() < 1e-6 && h.height == 1.0);
    }

    #[test]
    fn inventory_uses_the_actual_off_hand_while_it_is_lowering() {
        let hand = HandAnim::default();
        let stack = crate::inventory::Stack::new(Item::CHARGED_CROSSBOW, 1);
        let preview = hand.selected(None, Some(stack));
        let look = preview.appearance(&Default::default(), 1., [None; 4], None, Some(stack));
        assert!(look.aim_off && matches!(look.aim, crate::entity::model::Aim::CrossbowHold));
        assert!(hand.off_shown.is_none());
    }

    /// v1.2 Track 7 (UX-03c): the third-person pose follows the hand that
    /// swung last and the hand that draws.
    #[test]
    fn third_person_follows_the_off_hands_swing_and_draw() {
        use voxelcraft::inventory::Stack;
        let mut h = HandAnim { off_held: Some(Stack::new(Item::BOW, 1)), ..Default::default() };
        run(&mut h, 6, Some(Item::STICK), 1.0);
        h.swing_off();
        let vitals = crate::simulation::survival::Vitals::default();
        let look = h.appearance(&vitals, 1.0, [None; 4], None, Some(Stack::new(Item::BOW, 1)));
        assert!(look.swing_off, "the off-hand swung");
        h.using = used(Item::BOW, true, 3);
        h.update(TICK, Some(Item::STICK), 1.0, false);
        let look = h.appearance(&vitals, 1.0, [None; 4], None, Some(Stack::new(Item::BOW, 1)));
        assert_eq!((look.aim, look.aim_off), (crate::entity::model::Aim::Bow, true));
        h.swing();
        let look = h.appearance(&vitals, 1.0, [None; 4], None, None);
        assert!(!look.swing_off, "the main hand swung last");
    }

    /// v1.3 Track 3 (PRO-07 & UX-03c): charging a trident in the off-hand
    /// poses the off-hand in first person (not the main hand), and
    /// `off_swing_time` / `set_off_swing_time` round-trip.
    #[test]
    fn off_hand_trident_charges_in_first_person_and_off_swing_mirrors() {
        use voxelcraft::inventory::Stack;
        let trident = voxelcraft::weapons::TRIDENT;
        let mut h = HandAnim { off_held: Some(Stack::new(trident, 1)), ..Default::default() };
        run(&mut h, 6, Some(trident), 1.0);
        h.using = used(trident, true, 8);
        h.update(TICK, Some(trident), 1.0, false);
        let view = h.view(1.0, 0.0);
        assert!(view.use_pose.is_none(), "main hand is not charging");
        assert!(view.off.as_ref().unwrap().use_pose.is_some(), "off-hand trident charges in first person");
        h.set_off_swing_time(Some(0.15));
        assert_eq!(h.off_swing_time(), Some(0.15));
        h.set_off_swing_time(Some(9.0));
        assert_eq!(h.off_swing_time(), None);
    }

    /// v1.14 Track 7: each use has its `HumanoidModel.ArmPose` for the hand
    /// that uses the item, food and drink none, and a click that turned out
    /// to raise something swings no arm.
    #[test]
    fn items_in_use_pose_the_hand_that_uses_them() {
        use crate::entity::model::Aim;
        for (item, aim) in [
            (Item::SHIELD, Aim::Block),
            (Item::SPYGLASS, Aim::Spyglass),
            (Item::GOAT_HORN, Aim::TootHorn),
            (Item::BRUSH, Aim::Brush(voxelcraft::content::item_use::LONGEST - 7)),
            (Item::BREAD, Aim::None),
            (Item::HONEY_BOTTLE, Aim::None),
        ] {
            for off in [false, true] {
                let off_held = off.then(|| voxelcraft::inventory::Stack::new(item, 1));
                let mut h = HandAnim { off_held, ..Default::default() };
                let main = (!off).then_some(item);
                run(&mut h, 6, main, 1.0);
                h.swing();
                h.using = used(item, off, 7);
                h.take_back_swing();
                let look = h.appearance(&Default::default(), 1.0, [None; 4], None, h.off_held);
                assert_eq!((look.aim, look.aim_off, look.swing), (aim, off, 0.0), "{item:?}");
                let view = h.view(1.0, 0.0);
                let (main, other) = (view.use_pose, view.off.unwrap().use_pose);
                assert_eq!((main.is_some(), other.is_some()), (!off, off), "{item:?}");
            }
        }
    }

    /// `SwingAnimation.duration`: a diamond spear jabs for 21 ticks
    /// (`(int)(1.05F * 20.0F)`), everything else swings for six.
    #[test]
    fn a_spear_jabs_for_its_attack_duration() {
        let spear = Some(voxelcraft::weapons::spear(crate::item::Tier::Diamond));
        let mut h = HandAnim::default();
        run(&mut h, 6, spear, 1.0);
        h.swing();
        run(&mut h, 20, spear, 1.0);
        assert!(h.swing_time().is_some());
        run(&mut h, 2, spear, 1.0);
        assert!(h.swing_time().is_none());
    }

    /// `SpearAnimations.thirdPersonHandUse` without a `kinetic_weapon`: a
    /// stick whose own `consumable` is used like a spear is held out as one
    /// at rest, however long it takes.
    #[test]
    fn a_stick_eaten_like_a_spear_is_held_out_like_one() {
        use crate::entity::model::Aim;
        let stick = voxelcraft::agent::item_argument::parse("stick[consumable={animation:\"spear\"}]").unwrap();
        for off in [false, true] {
            let mut h = HandAnim { off_held: off.then_some(stick), ..Default::default() };
            run(&mut h, 6, (!off).then_some(stick.item), 1.0);
            h.using = Using::new(&stick, off, 20, 32);
            let look = h.appearance(&Default::default(), 1.0, [None; 4], None, h.off_held);
            assert!(matches!(look.aim, Aim::Spear(0.0, _)) && look.aim_off == off, "off hand: {off}");
        }
    }
}
