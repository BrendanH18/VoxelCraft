//! First-person hand animation: swings, lowering and raising on item
//! switches, and the bob of walking.

use crate::item::Item;
use crate::render::hand::Hand;

/// A swing takes six ticks, like Minecraft's.
const SWING_TIME: f32 = 0.3;
/// The hand's height filter runs once per game tick, as Java's does.
const TICK: f32 = 0.05;

#[derive(Default, Clone)]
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
    /// Ticks the bow or crossbow has been drawn (third-person arm pose).
    draw: Option<u32>,
    /// v1.0 second gap round R5: the off-hand's side
    /// (`FirstPersonHandsAndItems.offHandHeight`, `offHandItem`): the stack
    /// it holds now, the stack drawn (it only changes while lowered), its
    /// height now and a tick ago, and its own swing.
    off_held: Option<voxelcraft::inventory::Stack>,
    off_shown: Option<voxelcraft::inventory::Stack>,
    off_height: f32,
    off_previous_height: f32,
    off_swing: Option<f32>,
    /// Whether the draw is the off-hand's, and a crossbow's charge time.
    off_drawing: bool,
    charge_ticks: f32,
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
        self.swing = t.filter(|t| t.is_finite() && (0.0..SWING_TIME).contains(t));
    }
    /// v1.3 Track 3 (UX-03c): seconds into the off-hand's current swing, for
    /// LAN clients to draw other players' off-hand swings.
    pub(super) fn off_swing_time(&self) -> Option<f32> {
        self.off_swing
    }
    /// Mirrors a remote player's off-hand swing.
    pub(super) fn set_off_swing_time(&mut self, t: Option<f32>) {
        self.off_swing = t.filter(|t| t.is_finite() && (0.0..SWING_TIME).contains(t));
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
        if self.swing.is_none_or(|t| t >= SWING_TIME * 0.5) {
            self.swing = Some(0.0);
        }
    }

    /// v1.0 second gap round R5: the off-hand's own swing
    /// (`swing(InteractionHand.OFF_HAND)`), when its use took the click.
    /// A main-hand swing begun for the same click is taken back.
    pub(super) fn swing_off(&mut self) {
        if self.swing == Some(0.0) {
            self.swing = None;
        }
        if self.off_swing.is_none_or(|t| t >= SWING_TIME * 0.5) {
            self.off_swing = Some(0.0);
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

    /// v1.0 second gap round R5: what the off-hand holds this frame,
    /// whether the bow or crossbow being drawn is the off-hand's, and the
    /// drawn crossbow's charge time in ticks (`CrossbowItem.getChargeDuration`).
    pub(super) fn set_off(&mut self, held: Option<voxelcraft::inventory::Stack>, drawing: bool, charge_ticks: u32) {
        self.off_held = held;
        self.off_drawing = drawing;
        self.charge_ticks = charge_ticks.max(1) as f32;
    }

    /// Advances equip/swing animation. Walking bob is shared with the camera.
    /// `swap_scale` is the session's `getItemSwapScale`: the hand dips on an
    /// item switch and after every attack or miss, rising as the charge returns.
    /// v1.0 R15b: `busy` (`isHandsBusy`, steering a boat) takes both hands
    /// down at 0.4 a tick.
    pub(super) fn update(&mut self, dt: f32, held: Option<Item>, swap_scale: f32, draw: Option<u32>, busy: bool) {
        self.draw = draw;
        for swing in [&mut self.swing, &mut self.off_swing] {
            if let Some(t) = swing {
                *t += dt;
                if *t >= SWING_TIME {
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

    /// Ticks the drawn bow or crossbow has been held, within the tick
    /// (`useDuration - (remaining - partialTicks + 1)`).
    fn held_ticks(&self) -> Option<f32> {
        self.draw.map(|ticks| (ticks as f32 + self.tick_time / TICK - 1.0).max(0.0))
    }

    /// v1.1 Track 7: the pulling sprite (`item::pulling_layer`) of the bow
    /// or crossbow being drawn in the main hand (`off`: the off-hand), from
    /// the whole ticks it has been used, as Java's item model reads
    /// `use_duration`; `None` when that hand isn't drawing one.
    fn pull_icon(&self, off: bool) -> Option<u16> {
        if self.off_drawing != off {
            return None;
        }
        let ticks = self.draw?;
        let item = if off { self.off_shown.map(|s| s.item) } else { self.shown }?;
        crate::item::pulling_layer(item, ticks, self.charge_ticks as u32)
    }

    /// v1.0 second gap round R5: the off-hand's animation for
    /// [`crate::render::hand::Hand::off`]: the stack it shows, its swing,
    /// its height and a bow or crossbow it draws.
    pub(super) fn off_view(&self) -> (Option<voxelcraft::inventory::Stack>, f32, f32, Option<f32>) {
        let drawn = self.held_ticks().filter(|_| self.off_drawing);
        (self.off_shown, self.off_swing.map_or(0.0, |t| t / SWING_TIME), self.off_equip(), drawn)
    }

    /// 0 raised .. 1 lowered, interpolated within the tick.
    fn equip(&self) -> f32 {
        1.0 - (self.previous_height + (self.height - self.previous_height) * (self.tick_time / TICK).min(1.0))
    }

    pub(super) fn appearance(
        &self,
        vitals: &crate::simulation::survival::Vitals,
        eating: f32,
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
        let swing = if swing_off { self.off_swing } else { self.swing };
        let (aim, aim_off) = self.aims();
        crate::entity::model::PlayerAppearance {
            held: self.shown,
            swing: swing.map_or(0.0, |t| t / SWING_TIME),
            aim_off,
            swing_off,
            using: eating,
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
            elytra: worn[1].is_some_and(|s| s.item == voxelcraft::content::elytra::ELYTRA),
            burning: vitals.burning(),
            view: glam::Vec3::ZERO,
            // The host's own come from its settings where its model is drawn.
            model_parts: Default::default(),
            // v1.0 R17c: likewise Main Hand (`Bot::dress` for others).
            left_handed: false,
            // R11f: likewise the shoulder parrots.
            shoulders: [None; 2],
            // v1.1 Track 5 (PRO-06): a worn head or skull, or (v1.14
            // Track 5) a pumpkin.
            head: worn[0].filter(|s| {
                crate::world::skulls::kind_of_item(s.item).is_some() || crate::world::pumpkin_blocks::worn(s.item)
            }),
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
        if self.off_drawing && self.draw.is_some() {
            return (self.aim_with(off_item), true);
        }
        let swinging = self.swing.is_some() || self.off_swing.is_some();
        match self.aim_with(self.shown) {
            Aim::CrossbowHold if swinging => (Aim::None, false),
            Aim::None if off_item == Some(Item::CHARGED_CROSSBOW) && !swinging => (Aim::CrossbowHold, true),
            aim => (aim, false),
        }
    }

    /// Java's `HumanoidModel.ArmPose` for `item` in the drawing hand: a
    /// drawn bow, a crossbow being loaded, or a loaded crossbow held out.
    fn aim_with(&self, item: Option<Item>) -> crate::entity::model::Aim {
        use crate::entity::model::Aim;
        match (item, self.draw) {
            (Some(Item::BOW), Some(_)) => Aim::Bow,
            (Some(Item::CROSSBOW), Some(ticks)) => {
                Aim::CrossbowCharge((ticks as f32 / voxelcraft::session::ranged::CROSSBOW_CHARGE_TICKS as f32).min(1.0))
            }
            (Some(Item::CHARGED_CROSSBOW), _) => Aim::CrossbowHold,
            (Some(voxelcraft::weapons::TRIDENT), Some(_)) => Aim::Trident,
            // v1.0 round 2 R1: a charging spear's `ArmPose.SPEAR`.
            (Some(item), Some(_)) if voxelcraft::weapons::spear_tier(item).is_some() => {
                voxelcraft::weapons::spear_tier(item).map_or(Aim::None, |tier| {
                    Aim::Spear(self.held_ticks().unwrap_or(0.0), voxelcraft::weapons::spear::kinetic(tier))
                })
            }
            _ => Aim::None,
        }
    }

    /// The hand to draw; `eating` is chewing progress 0..1.
    pub(super) fn view(&self, eating: f32, sky_light: f32, block_light: f32) -> Hand {
        Hand {
            item: self.shown,
            block: None,
            swing: self.swing.map_or(0.0, |t| t / SWING_TIME),
            equip: self.equip(),
            eating,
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
            // v1.0 gap track 6e: ticks the trident has been charged, within
            // the tick (Java's `useDuration - (remaining - partialTicks + 1)`).
            trident_charge: self
                .draw
                .filter(|_| !self.off_drawing && self.shown == Some(voxelcraft::weapons::TRIDENT))
                .map(|ticks| (ticks as f32 + self.tick_time / TICK - 1.0).max(0.0)),
            // v1.0 second gap round R5: a main-hand bow or crossbow drawn.
            draw_ticks: self.held_ticks().filter(|_| !self.off_drawing),
            charge_ticks: self.charge_ticks,
            // v1.5 Track 6 (DEF-04): the default skin; the view's player's
            // own is set where the view is built.
            skin: None,
            slim: false,
            // The off-hand's animation; `Game::map_hand` dresses it.
            off: Some(Box::new({
                let (stack, swing, equip, draw_ticks) = self.off_view();
                // v1.3 Track 3 (PRO-07): an off-hand trident's first-person charge.
                let trident_charge = self
                    .draw
                    .filter(|_| self.off_drawing && stack.is_some_and(|s| s.item == voxelcraft::weapons::TRIDENT))
                    .map(|ticks| (ticks as f32 + self.tick_time / TICK - 1.0).max(0.0));
                Hand {
                    stack,
                    swing,
                    equip,
                    draw_ticks,
                    trident_charge,
                    icon: self.pull_icon(true),
                    ..Default::default()
                }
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
            h.update(TICK, held, scale, None, false);
        }
    }

    #[test]
    fn switching_items_lowers_then_raises_the_hand() {
        let mut h = HandAnim::default();
        let stick = Some(Item::STICK);
        run(&mut h, 6, None, 1.0);
        assert_eq!((h.shown, h.height), (None, 1.0), "raised, empty");
        // 0.4 a tick down; the item changes once the hand is below 0.1.
        run(&mut h, 2, stick, 0.0);
        assert_eq!(h.view(0.0, 1.0, 0.0).item, None, "still lowering the empty hand");
        run(&mut h, 1, stick, 0.0);
        assert_eq!(h.shown, stick);
        run(&mut h, 10, stick, 1.0);
        assert_eq!((h.height, h.equip()), (1.0, 0.0));
        h.swing();
        assert!(h.view(0.0, 1.0, 0.0).swing == 0.0);
        h.update(0.15, stick, 1.0, None, false);
        assert!((h.view(0.0, 1.0, 0.0).swing - 0.5).abs() < 1e-5);
        h.update(0.2, stick, 1.0, None, false);
        assert_eq!(h.view(0.0, 1.0, 0.0).swing, 0.0, "done");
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
        h.set_off(Some(torch), false, 25);
        run(&mut h, 5, None, 0.0);
        let (shown, _, equip, _) = h.off_view();
        assert_eq!(shown, Some(torch), "from nothing the item shows at once");
        assert_eq!(equip, 0.0, "the main hand's attack charge doesn't lower it");
        let bow = Stack::new(Item::BOW, 1);
        h.set_off(Some(bow), false, 25);
        run(&mut h, 2, None, 1.0);
        assert_eq!(h.off_view().0, Some(torch), "still lowering the old item");
        assert!((h.off_view().2 - 0.4).abs() < 1e-6, "0.4 a tick down");
        run(&mut h, 1, None, 1.0);
        assert_eq!(h.off_view().0, Some(bow));
        run(&mut h, 4, None, 1.0);
        assert_eq!(h.off_view().2, 0.0);
        // A swing of its own takes back the main hand's fresh swing.
        h.swing();
        h.swing_off();
        assert_eq!(h.view(0.0, 1.0, 0.0).swing, 0.0);
        h.update(0.15, None, 1.0, Some(5), false);
        assert!((h.off_view().1 - 0.5).abs() < 1e-5);
        // Drawing from the off-hand: its view carries the draw, not the main's.
        h.set_off(Some(bow), true, 25);
        h.update(TICK, None, 1.0, Some(6), false);
        assert!(h.off_view().3.is_some());
        assert!(h.view(0.0, 1.0, 0.0).draw_ticks.is_none());
        assert!(h.view(0.0, 1.0, 0.0).off.unwrap().draw_ticks.is_some());
        // v1.1 Track 7: the off-hand's bow shows its pulling sprite, in
        // first and third person; the main hand shows none.
        let six = crate::item::pulling_layer(Item::BOW, 6, 25);
        assert_eq!(h.view(0.0, 1.0, 0.0).off.unwrap().icon, six);
        assert_eq!(h.view(0.0, 1.0, 0.0).icon, None);
        let look = h.appearance(&Default::default(), 0.0, 1.0, [None; 4], None, Some(bow));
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
        assert_eq!(h.view(0.0, 1.0, 0.0).icon, None);
        for (ticks, stage) in [(0, 0), (12, 0), (13, 1), (18, 2)] {
            h.update(TICK, bow, 1.0, Some(ticks), false);
            let want = crate::item::pulling_layer(Item::BOW, ticks, 25);
            assert_eq!(
                want.map(|l| voxelcraft::world::block::tex::item_index(l).unwrap() - crate::item::track7_icon_base()),
                Some(stage)
            );
            assert_eq!(h.view(0.0, 1.0, 0.0).icon, want, "{ticks} ticks");
            let stack = voxelcraft::inventory::Stack::new(Item::BOW, 1);
            let look = h.appearance(&Default::default(), 0.0, 1.0, [None; 4], Some(stack), None);
            assert_eq!((look.held_icon, look.off_icon), (want, None), "{ticks} ticks");
        }
        h.update(TICK, bow, 1.0, None, false);
        assert_eq!(h.view(0.0, 1.0, 0.0).icon, None, "released");
    }

    /// v1.2 Track 7 (UX-03c): `itemUsed` drops the used hand to its lowest
    /// at once (shown within the tick, from where it was), and it rises 0.4
    /// a tick after; the other hand stays.
    #[test]
    fn an_item_use_dips_that_hand_and_it_rises_again() {
        use voxelcraft::inventory::Stack;
        let mut h = HandAnim::default();
        let stick = Some(Item::STICK);
        h.set_off(Some(Stack::new(Item::STICK, 1)), false, 25);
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
        let look = preview.appearance(&Default::default(), 0., 1., [None; 4], None, Some(stack));
        assert!(look.aim_off && matches!(look.aim, crate::entity::model::Aim::CrossbowHold));
        assert!(hand.off_shown.is_none());
    }

    /// v1.2 Track 7 (UX-03c): the third-person pose follows the hand that
    /// swung last and the hand that draws.
    #[test]
    fn third_person_follows_the_off_hands_swing_and_draw() {
        use voxelcraft::inventory::Stack;
        let mut h = HandAnim::default();
        h.set_off(Some(Stack::new(Item::BOW, 1)), true, 25);
        run(&mut h, 6, Some(Item::STICK), 1.0);
        h.swing_off();
        let vitals = crate::simulation::survival::Vitals::default();
        let look = h.appearance(&vitals, 0.0, 1.0, [None; 4], None, Some(Stack::new(Item::BOW, 1)));
        assert!(look.swing_off, "the off-hand swung");
        h.update(TICK, Some(Item::STICK), 1.0, Some(3), false);
        let look = h.appearance(&vitals, 0.0, 1.0, [None; 4], None, Some(Stack::new(Item::BOW, 1)));
        assert_eq!((look.aim, look.aim_off), (crate::entity::model::Aim::Bow, true));
        h.swing();
        let look = h.appearance(&vitals, 0.0, 1.0, [None; 4], None, None);
        assert!(!look.swing_off, "the main hand swung last");
    }

    /// v1.3 Track 3 (PRO-07 & UX-03c): charging a trident in the off-hand sets
    /// `trident_charge` on the off-hand's first-person `Hand` (not the main
    /// hand's), and `off_swing_time` / `set_off_swing_time` round-trip.
    #[test]
    fn off_hand_trident_charges_in_first_person_and_off_swing_mirrors() {
        use voxelcraft::inventory::Stack;
        let trident = Stack::new(voxelcraft::weapons::TRIDENT, 1);
        let mut h = HandAnim::default();
        h.set_off(Some(trident), true, 25);
        run(&mut h, 6, Some(voxelcraft::weapons::TRIDENT), 1.0);
        h.update(TICK, Some(voxelcraft::weapons::TRIDENT), 1.0, Some(8), false);
        let view = h.view(0.0, 1.0, 0.0);
        assert!(view.trident_charge.is_none(), "main hand is not charging");
        assert!(view.off.as_ref().unwrap().trident_charge.is_some(), "off-hand trident charges in first person");
        h.set_off_swing_time(Some(0.15));
        assert_eq!(h.off_swing_time(), Some(0.15));
        h.set_off_swing_time(Some(9.0));
        assert_eq!(h.off_swing_time(), None);
    }
}
