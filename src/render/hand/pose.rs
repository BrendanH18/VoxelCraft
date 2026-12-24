//! v1.14 Track 7: where a held item goes in first person:
//! `FirstPersonHandsAndItemsRenderer.submitArmWithItem`, for the right
//! arm. The left hand's pass is mirrored, so a transform here has Java's
//! `invert` at 1; only the brush, whose left hand isn't the right one's
//! mirror, asks which it is.
//!
//! Matrices compose as Java's `PoseStack` calls do: first call outermost.

use std::f32::consts::PI;

use glam::{Mat4, Vec3};

use super::{Hand, rot_x, rot_y, rot_z, translate};
use crate::item::Item;
use voxelcraft::content::item_use::{UseAnimation, UsePose};

/// `applyItemArmTransform`.
fn placed(equip: f32) -> Mat4 {
    translate(0.56, -0.52 - equip * 0.6, -0.72)
}

/// `swingArmWithItem`: the `WHACK` swing.
fn swing(attack: f32) -> Mat4 {
    let root = attack.sqrt();
    translate(-0.4 * (root * PI).sin(), 0.2 * (root * 2.0 * PI).sin(), -0.2 * (attack * PI).sin())
        * rot_y(45.0 + (attack * attack * PI).sin() * -20.0)
        * rot_z((root * PI).sin() * -20.0)
        * rot_x((root * PI).sin() * -80.0)
        * rot_y(-45.0)
}

/// The arm at rest or swinging: a spear jabs, everything else is swung.
fn idle(hand: &Hand, item: Item) -> Mat4 {
    let attack = hand.swing.clamp(0.0, 1.0);
    let moved = if voxelcraft::weapons::is_spear(item) {
        voxelcraft::entity::spear_pose::first_person_attack(attack)
    } else {
        swing(attack)
    };
    placed(hand.equip) * moved
}

/// `applyEatTransform`: food and drink come up to the mouth and bob there
/// until the last fifth of the use.
fn eat(u: UsePose) -> Mat4 {
    let t = u.remaining;
    let left = t / u.duration;
    let bob = if left < 0.8 { ((t / 4.0 * PI).cos() * 0.1).abs() } else { 0.0 };
    let up = 1.0 - left.powi(27);
    translate(0.0, bob, 0.0)
        * translate(up * 0.6, up * -0.5, 0.0)
        * rot_y(up * 90.0)
        * rot_x(up * 10.0)
        * rot_z(up * 30.0)
}

/// `applyBrushTransform`: a stroke each ten ticks. `left` is the left
/// hand's own, given in the mirrored frame.
fn brush(u: UsePose, left: bool) -> Mat4 {
    let stroke = 1.0 - (u.remaining.rem_euclid(10.0)) / 10.0;
    let swipe = -15.0 + 75.0 * (stroke * 2.0 * PI).cos();
    if left {
        translate(-0.1, 0.83, 0.35) * rot_x(-80.0) * rot_y(90.0) * rot_x(swipe) * translate(0.3, 0.22, 0.35)
    } else {
        translate(-0.25, 0.22, 0.35) * rot_x(-80.0) * rot_y(90.0) * rot_x(swipe)
    }
}

/// What drawing back a bow, crossbow or trident adds: it shakes once past
/// a tenth of its power, is pulled back by `pull` and stretched.
fn drawn(power: f32, held: f32, pull: f32) -> Mat4 {
    let shake = if power > 0.1 { ((held - 0.1) * 1.3).sin() * (power - 0.1) } else { 0.0 };
    translate(0.0, shake * 0.004, 0.0)
        * translate(0.0, 0.0, power * pull)
        * Mat4::from_scale(Vec3::new(1.0, 1.0, 1.0 + power * 0.2))
        * rot_y(-45.0)
}

/// The item's place in the view frame, before its own display transform.
/// `main`: this is the main hand; `left`: this pass is mirrored.
pub(super) fn arm(hand: &Hand, item: Item, main: bool, left: bool) -> Mat4 {
    let Some(u) = hand.use_pose else {
        // `isAutoSpinAttack`: Riptide holds the trident ahead.
        if hand.spin && item != Item::CROSSBOW && item != Item::CHARGED_CROSSBOW {
            return placed(hand.equip) * translate(-0.4, 0.8, 0.3) * rot_y(65.0) * rot_z(-85.0);
        }
        // A loaded crossbow in the main hand is held across, once still.
        let across = item == Item::CHARGED_CROSSBOW && main && hand.swing < 0.001;
        let held = if across { translate(-0.641_864, 0.0, 0.0) * rot_y(10.0) } else { Mat4::IDENTITY };
        return idle(hand, item) * held;
    };
    let held = u.held();
    let at = placed(hand.equip);
    match u.animation {
        UseAnimation::Eat | UseAnimation::Drink => eat(u) * at,
        UseAnimation::Bow => {
            let p = held / 20.0;
            let power = ((p * p + p * 2.0) / 3.0).min(1.0);
            at * translate(-0.278_568_2, 0.183_443_87, 0.157_315_31)
                * rot_x(-13.935)
                * rot_y(35.3)
                * rot_z(-9.785)
                * drawn(power, held, 0.04)
        }
        UseAnimation::Crossbow if matches!(item, Item::CROSSBOW | Item::CHARGED_CROSSBOW) => {
            let power = (held / hand.charge_ticks.max(1.0)).min(1.0);
            at * translate(-0.478_568_2, -0.094_387, 0.057_315_31)
                * rot_x(-11.935)
                * rot_y(65.3)
                * rot_z(-9.785)
                * drawn(power, held, 0.04)
        }
        UseAnimation::Trident => {
            at * translate(-0.5, 0.7, 0.1)
                * rot_x(-55.0)
                * rot_y(35.3)
                * rot_z(-9.785)
                * drawn((held / 10.0).min(1.0), held, 0.2)
        }
        UseAnimation::Brush => at * brush(u, left),
        UseAnimation::Bundle => at * swing(hand.swing.clamp(0.0, 1.0)),
        UseAnimation::Spear => {
            let charge = voxelcraft::weapons::spear_tier(item).map_or(Mat4::IDENTITY, |tier| {
                let kinetic = voxelcraft::weapons::spear::kinetic(tier);
                voxelcraft::entity::spear_pose::first_person_use(kinetic, held, hand.since_hit)
            });
            // Without the switch's dip: `submitArmWithItem` places it itself.
            placed(0.0) * charge
        }
        // What blocks without being a shield is laid across the view.
        UseAnimation::Block if item != Item::SHIELD => {
            at * translate(-0.141_421_36, 0.08, 0.141_421_36) * rot_x(-102.25) * rot_y(13.365) * rot_z(78.05)
        }
        // A shield, spyglass or horn is held still: its model while used
        // has a display transform of its own.
        UseAnimation::Block
        | UseAnimation::Crossbow
        | UseAnimation::Spyglass
        | UseAnimation::TootHorn
        | UseAnimation::None => at,
    }
}

/// `evaluateWhichHandsToRender`: whether the main and the off-hand are
/// drawn. A bow or crossbow in use, or loaded in the main hand, is drawn
/// alone.
pub(super) fn shown(hand: &Hand) -> [bool; 2] {
    let crossbow = |i: Option<Item>| matches!(i, Some(Item::CROSSBOW | Item::CHARGED_CROSSBOW));
    let ranged = |i: Option<Item>| crossbow(i) || i == Some(Item::BOW);
    let off = hand.off.as_deref();
    let off_item = off.and_then(|o| o.item);
    if !ranged(hand.item) && !ranged(off_item) {
        return [true; 2];
    }
    match (hand.use_pose, off.and_then(|o| o.use_pose)) {
        (None, None) => [true, hand.item != Some(Item::CHARGED_CROSSBOW)],
        (Some(_), _) => [true, !ranged(hand.item) && off_item != Some(Item::CHARGED_CROSSBOW)],
        (_, Some(_)) => [!ranged(off_item), true],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use voxelcraft::content::item_use::{LONGEST, Using};

    fn using(item: Item, ticks: u32, duration: u32) -> Hand {
        let stack = voxelcraft::inventory::Stack::new(item, 1);
        Hand {
            item: Some(item),
            use_pose: Using::new(&stack, false, ticks, duration).map(|u| UsePose::new(u, 1.0)),
            charge_ticks: 25.0,
            // A swing under way doesn't show while an item is used.
            swing: 0.3,
            ..Default::default()
        }
    }

    fn near(a: Mat4, b: Mat4) -> bool {
        a.abs_diff_eq(b, 1e-4)
    }

    /// `submitArmWithItem`: `BLOCK` for a shield, `SPYGLASS` and
    /// `TOOT_HORN` place the arm and nothing more.
    #[test]
    fn a_raised_shield_spyglass_and_horn_are_held_still() {
        for item in [Item::SHIELD, Item::SPYGLASS, Item::GOAT_HORN] {
            for left in [false, true] {
                assert!(near(arm(&using(item, 3, 140), item, true, left), translate(0.56, -0.52, -0.72)), "{item:?}");
            }
        }
    }

    /// `submitArmWithItem`: a sword that blocks isn't a `ShieldItem`; bread
    /// with a crossbow's animation isn't a crossbow.
    #[test]
    fn what_blocks_and_is_no_shield_is_held_across() {
        let sword = Item::tool(voxelcraft::item::ToolKind::Sword, voxelcraft::item::Tier::Iron);
        let held = |animation, item| {
            let u = Using { animation, off: false, ticks: 3, duration: LONGEST };
            let hand = Hand { item: Some(item), use_pose: Some(UsePose::new(u, 1.0)), ..Default::default() };
            arm(&hand, item, true, false)
        };
        let across = translate(-0.141_421_36, 0.08, 0.141_421_36) * rot_x(-102.25) * rot_y(13.365) * rot_z(78.05);
        assert!(near(held(UseAnimation::Block, sword), placed(0.0) * across));
        assert!(near(held(UseAnimation::Block, Item::SHIELD), placed(0.0)));
        assert!(near(held(UseAnimation::Crossbow, Item::BREAD), placed(0.0)));
    }

    /// `applyBrushTransform` at the start, a quarter and half of a stroke:
    /// `-15 + 75 cos` of a full turn, about x after the brush is laid over.
    #[test]
    fn a_brush_swipes_once_every_ten_ticks() {
        let at = |ticks| arm(&using(Item::BRUSH, ticks, 200), Item::BRUSH, true, false);
        let laid = placed(0.0) * translate(-0.25, 0.22, 0.35) * rot_x(-80.0) * rot_y(90.0);
        // `UsePose` at a whole tick: `remaining - 1 + 1`.
        assert!(near(at(0), laid * rot_x(60.0)));
        assert!(near(at(5), laid * rot_x(-90.0)));
        assert!(near(at(10), at(0)) && near(at(13), at(3)) && !near(at(3), at(0)));
        // The left hand's is its own, not the mirror.
        let left = arm(&using(Item::BRUSH, 0, 200), Item::BRUSH, true, true);
        let mirror = Mat4::from_scale(Vec3::new(-1.0, 1.0, 1.0));
        let java = translate(-0.56, -0.52, -0.72)
            * translate(0.1, 0.83, 0.35)
            * rot_x(-80.0)
            * rot_y(-90.0)
            * rot_x(60.0)
            * translate(-0.3, 0.22, 0.35);
        assert!(near(mirror * left * mirror, java));
    }

    /// `applyEatTransform` for bread (32 ticks): it comes up within the
    /// first fifth, and is fully up and bobbing after.
    #[test]
    fn food_comes_up_to_the_mouth_and_bobs() {
        let at = |ticks| arm(&using(Item::BREAD, ticks, 32), Item::BREAD, true, false);
        assert!(near(at(0), placed(0.0)));
        let up = translate(0.6, -0.5, 0.0) * rot_y(90.0) * rot_x(10.0) * rot_z(30.0) * placed(0.0);
        // 16 ticks left: `|cos(4π)| × 0.1` up; 14 left: `|cos(3.5π)|` is 0.
        assert!(near(at(16), translate(0.0, 0.1, 0.0) * up));
        assert!(near(at(18), up));
    }

    #[test]
    fn a_ranged_weapon_in_use_is_drawn_alone() {
        let held = |item: Item, used: bool| {
            if used { using(item, 5, LONGEST) } else { Hand { item: Some(item), ..Default::default() } }
        };
        let both = |main: Hand, off: Hand| shown(&Hand { off: Some(Box::new(off)), ..main });
        use Item as I;
        for (main, off, want) in [
            ((I::BOW, false), (I::STICK, false), [true, true]),
            ((I::BOW, true), (I::STICK, false), [true, false]),
            ((I::STICK, false), (I::BOW, true), [false, true]),
            ((I::CHARGED_CROSSBOW, false), (I::STICK, false), [true, false]),
            ((I::STICK, false), (I::CHARGED_CROSSBOW, false), [true, true]),
            ((I::BREAD, true), (I::CHARGED_CROSSBOW, false), [true, false]),
            ((I::BREAD, true), (I::BOW, false), [true, true]),
            ((I::STICK, false), (I::SHIELD, true), [true, true]),
        ] {
            assert_eq!(both(held(main.0, main.1), held(off.0, off.1)), want, "{main:?} {off:?}");
        }
    }

    /// Riptide's `isAutoSpinAttack` pose, and a spear's jab in place of the
    /// swing.
    #[test]
    fn riptide_and_a_spears_jab_have_their_own_poses() {
        let trident = voxelcraft::weapons::TRIDENT;
        let spin = Hand { item: Some(trident), spin: true, ..Default::default() };
        let java = placed(0.0) * translate(-0.4, 0.8, 0.3) * rot_y(65.0) * rot_z(-85.0);
        assert!(near(arm(&spin, trident, true, false), java));
        let spear = voxelcraft::weapons::spear(voxelcraft::item::Tier::Iron);
        let jab = Hand { item: Some(spear), swing: 0.2, ..Default::default() };
        let want = placed(0.0) * voxelcraft::entity::spear_pose::first_person_attack(0.2);
        assert!(near(arm(&jab, spear, true, false), want));
    }

    /// `BLOCK` turns anything but a `ShieldItem` across the view, whose own
    /// model a shield has; a crossbow's pull is the crossbow's
    /// (`Items.CROSSBOW`), not that of another item with its animation.
    #[test]
    fn a_stick_that_blocks_is_held_across_the_view() {
        let used = |text: &str| {
            let stack = voxelcraft::agent::item_argument::parse(text).unwrap();
            let use_pose = Using::new(&stack, false, 3, LONGEST).map(|u| UsePose::new(u, 1.0));
            Hand { item: Some(stack.item), use_pose, charge_ticks: 25.0, ..Default::default() }
        };
        let across = translate(-0.141_421_36, 0.08, 0.141_421_36) * rot_x(-102.25) * rot_y(13.365) * rot_z(78.05);
        for text in ["stick[blocks_attacks={}]", "stick[consumable={animation:\"block\"}]"] {
            for left in [false, true] {
                assert!(near(arm(&used(text), Item::STICK, true, left), placed(0.0) * across), "{text}");
            }
        }
        for animation in ["crossbow", "spyglass", "toot_horn", "none"] {
            let hand = used(&format!("stick[consumable={{animation:\"{animation}\"}}]"));
            assert!(near(arm(&hand, Item::STICK, true, false), placed(0.0)), "{animation}");
        }
    }
}
