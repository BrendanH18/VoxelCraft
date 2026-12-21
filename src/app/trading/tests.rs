use super::*;
use crate::audio::Audio;
use crate::entity::villager::{Offer, Profession};
use crate::entity::{Entities, MobKind, PlayerId};
use crate::item::Item;
use crate::world::World;
use crate::world::block::Block;
use glam::{DVec3, IVec3};
use std::sync::Arc;
use voxelcraft::world::{chunk::ChunkData, terrain::Generator};

fn offer(cost: Stack, output: Stack, max_uses: u8) -> Offer {
    Offer { cost, second: None, output, uses: 0, max_uses, xp: 2, demand: 0, multiplier: 0.05 }
}

/// A farmer beside the player with two offers: 2 emeralds for 6 bread and
/// 20 wheat for an emerald.
fn setup() -> (PlayerSession, World, Entities, u64) {
    setup_for(PlayerId::HOST)
}

fn setup_for(customer: PlayerId) -> (PlayerSession, World, Entities, u64) {
    let mut world = World::new_remote(Arc::new(Generator::new(17)), 2);
    world.receive_chunk(IVec3::new(0, 4, 0), Arc::new(ChunkData::Uniform(Block::AIR)));
    let mut entities = Entities::new(17);
    entities.spawn(MobKind::Villager, DVec3::new(1.5, 64.0, 0.5));
    let m = entities.mobs.last_mut().unwrap();
    m.age = 0;
    let v = m.villager.as_mut().unwrap();
    v.profession = Profession::Farmer;
    v.map_variant = Some("plains".into());
    v.offers = [None; 10];
    v.offers[0] = Some(offer(Stack::new(Item::EMERALD, 2), Stack::new(Item::BREAD, 6), 16));
    v.offers[1] = Some(offer(Stack::new(Item::WHEAT, 20), Stack::new(Item::EMERALD, 1), 16));
    let id = v.id;
    let mut session = PlayerSession::new(customer, DVec3::new(0.5, 64.0, 0.5));
    assert!(session.begin_trade(&mut entities, id));
    (session, world, entities, id)
}

fn with_screen<R>(
    session: &mut PlayerSession,
    world: &mut World,
    entities: &mut Entities,
    id: u64,
    f: impl FnOnce(&mut Screen) -> R,
) -> R {
    let mut audio = Audio::new(true, 0., "");
    let mut container = Container::Trading(id);
    let mut craft = crate::crafting::Grid::new(2);
    let mut screen = Screen {
        session,
        container: &mut container,
        craft: &mut craft,
        world,
        entities,
        audio: &mut audio,
        requests: Vec::new(),
        limited_crafting: false,
    };
    f(&mut screen)
}

fn villager(entities: &Entities, id: u64) -> &Villager {
    entities.merchant(id).unwrap().villager.as_ref().unwrap()
}

#[test]
fn a_second_screen_cannot_claim_the_same_merchant_between_ticks() {
    let (mut first, _, mut entities, id) = setup();
    let mut next = PlayerSession::new(PlayerId(12), first.player.pos);
    assert!(first.begin_trade(&mut entities, id));
    assert_eq!(villager(&entities, id).customer, Some(first.id));
    assert!(first.can_trade_with(&entities, id));
    assert!(!next.begin_trade(&mut entities, id));
    assert!(!next.can_trade_with(&entities, id));
    assert_eq!(villager(&entities, id).customer, Some(first.id));
}

#[test]
fn selecting_an_offer_returns_the_payments_and_fills_them_from_the_inventory() {
    let (mut session, mut world, mut entities, id) = setup();
    session.inventory.slots[2] = Some(Stack::new(Item::EMERALD, 10));
    session.inventory.slots[10] = Some(Stack::new(Item::EMERALD, 64));
    session.inventory.slots[20] = Some(Stack::new(Item::WHEAT, 30));
    session.inventory.slots[30] = Some(Stack::new(Item::WHEAT, 50));
    session.work[0] = Some(Stack::new(Item::STICK, 1));
    with_screen(&mut session, &mut world, &mut entities, id, |s| s.merchant_click(SlotRef::Trade(1), false));
    // The stick goes back (hotbar from the right), then the wheat fills
    // the first payment slot from the main grid on until it's full.
    assert_eq!(session.inventory.slots[8], Some(Stack::new(Item::STICK, 1)));
    assert_eq!(session.work[0], Some(Stack::new(Item::WHEAT, 64)));
    assert_eq!(session.inventory.slots[20], None);
    assert_eq!(session.inventory.slots[30], Some(Stack::new(Item::WHEAT, 16)));
    assert_eq!(session.work_choice, Some(1));
    with_screen(&mut session, &mut world, &mut entities, id, |s| s.merchant_click(SlotRef::Trade(0), false));
    // The wheat merges back onto its stack, then the emeralds come from
    // the main grid first.
    assert_eq!(session.inventory.slots[30], Some(Stack::new(Item::WHEAT, 64)));
    assert_eq!(session.inventory.slots[7], Some(Stack::new(Item::WHEAT, 16)));
    assert_eq!(session.work[0], Some(Stack::new(Item::EMERALD, 64)));
    assert_eq!(session.inventory.slots[10], None);
    assert_eq!(session.inventory.slots[2], Some(Stack::new(Item::EMERALD, 10)));
    assert_eq!(session.work_choice, Some(0));
}

#[test]
fn selecting_needs_room_for_both_old_payments_and_a_still_valid_screen() {
    let (mut session, mut world, mut entities, id) = setup_for(PlayerId(21));
    session.work_choice = Some(1);
    session.work = [Some(Stack::new(Item::WHEAT, 20)), Some(Stack::new(Item::BOOK, 1)), None];
    session.inventory.slots.fill(Some(Stack::new(Item::EMERALD, 64)));
    session.inventory.slots[7] = None;
    let before = (session.inventory.clone(), session.work);
    with_screen(&mut session, &mut world, &mut entities, id, |s| {
        s.click_slot(SlotRef::Trade(0), false);
        assert_eq!(s.session.inventory, before.0);
        assert_eq!(s.session.work, before.1);
        assert_eq!(s.session.work_choice, Some(1));
        s.session.inventory.slots[6] = None;
        s.click_slot(SlotRef::Trade(0), false);
        assert_eq!(s.session.work_choice, Some(0));
        assert_eq!(s.session.work, [Some(Stack::new(Item::EMERALD, 64)), None, None]);
        assert_eq!(s.trade_shown(), Some(Stack::new(Item::BREAD, 6)));

        let before = (s.session.inventory.clone(), s.session.work);
        s.entities.mobs[0].villager.as_mut().unwrap().set_customer(Some(PlayerId::HOST));
        s.quick_move(SlotRef::TradePay(0));
        s.click_slot(SlotRef::TradeResult, false);
        s.quick_move(SlotRef::TradeResult);
        assert_eq!(s.session.inventory, before.0);
        assert_eq!(s.session.work, before.1);
        assert_eq!(villager(s.entities, id).offers[0].unwrap().uses, 0);
        assert!(s.entities.orbs.is_empty());

        // A cancelled trade (e.g. a raid) is no longer a valid menu
        // even if another customer hasn't taken the merchant yet.
        s.entities.mobs[0].villager.as_mut().unwrap().set_customer(None);
        s.click_slot(SlotRef::TradeResult, false);
        s.quick_move(SlotRef::TradeResult);
        assert_eq!(s.session.inventory, before.0);
        assert_eq!(s.session.work, before.1);
        assert_eq!(villager(s.entities, id).offers[0].unwrap().uses, 0);
        assert!(s.session.begin_trade(s.entities, id));
        s.click_slot(SlotRef::TradeResult, true);
        assert_eq!(s.session.inventory.cursor, Some(Stack::new(Item::BREAD, 6)));
        assert_eq!(s.session.work[0], Some(Stack::new(Item::EMERALD, 62)));
        assert_eq!(villager(s.entities, id).reputation_of(s.session.id), 2);
        assert_eq!(villager(s.entities, id).reputation_of(PlayerId::HOST), 0);
    });
}

#[test]
fn taking_the_result_pays_for_the_trade_and_shift_trades_until_the_payment_runs_out() {
    let (mut session, mut world, mut entities, id) = setup();
    session.work[0] = Some(Stack::new(Item::EMERALD, 7));
    let shown = with_screen(&mut session, &mut world, &mut entities, id, |s| s.trade_shown());
    assert_eq!(shown, Some(Stack::new(Item::BREAD, 6)));
    with_screen(&mut session, &mut world, &mut entities, id, |s| s.merchant_click(SlotRef::TradeResult, false));
    assert_eq!(session.inventory.cursor, Some(Stack::new(Item::BREAD, 6)));
    assert_eq!(session.work[0], Some(Stack::new(Item::EMERALD, 5)));
    assert_eq!(villager(&entities, id).offers[0].unwrap().uses, 1);
    assert_eq!(villager(&entities, id).xp, 2);
    // A held stack of the result takes another trade while it fits.
    with_screen(&mut session, &mut world, &mut entities, id, |s| s.merchant_click(SlotRef::TradeResult, true));
    assert_eq!(session.inventory.cursor, Some(Stack::new(Item::BREAD, 12)));
    assert_eq!(session.work[0], Some(Stack::new(Item::EMERALD, 3)));
    session.inventory.cursor = None;
    // Shift: trade on while the slots pay (one more, 1 emerald left over).
    with_screen(&mut session, &mut world, &mut entities, id, |s| s.merchant_quick_move(SlotRef::TradeResult));
    assert_eq!(session.work[0], Some(Stack::new(Item::EMERALD, 1)));
    assert_eq!(session.inventory.slots[8], Some(Stack::new(Item::BREAD, 6)));
    assert_eq!(villager(&entities, id).offers[0].unwrap().uses, 3);
    // Shift on a payment slot empties it into the main grid first.
    with_screen(&mut session, &mut world, &mut entities, id, |s| s.merchant_quick_move(SlotRef::TradePay(0)));
    assert_eq!(session.work[0], None);
    assert_eq!(session.inventory.slots[9], Some(Stack::new(Item::EMERALD, 1)));
}

#[test]
fn an_offer_out_of_stock_shows_no_result_and_the_payment_can_sit_in_either_slot() {
    let (mut session, mut world, mut entities, id) = setup();
    // The second slot alone pays as the first (`updateSellItem`).
    session.work[1] = Some(Stack::new(Item::EMERALD, 2));
    let shown = with_screen(&mut session, &mut world, &mut entities, id, |s| s.trade_shown());
    assert_eq!(shown, Some(Stack::new(Item::BREAD, 6)));
    entities.mobs.last_mut().unwrap().villager.as_mut().unwrap().offers[0].as_mut().unwrap().uses = 16;
    let shown = with_screen(&mut session, &mut world, &mut entities, id, |s| s.trade_shown());
    assert_eq!(shown, None);
    with_screen(&mut session, &mut world, &mut entities, id, |s| s.merchant_click(SlotRef::TradeResult, false));
    assert_eq!(session.inventory.cursor, None);
    assert_eq!(session.work[1], Some(Stack::new(Item::EMERALD, 2)));
}

#[test]
fn the_layout_is_merchant_screens() {
    // `MerchantMenu`'s slots and `MerchantScreen`'s buttons, as Java x
    // from the 276-wide image.
    assert_eq!(PAY[0].0 + JAVA_X + 1.0, 136.0);
    assert_eq!(PAY[1].0 + JAVA_X + 1.0, 162.0);
    assert_eq!(RESULT.0 + JAVA_X + 1.0, 220.0);
    assert_eq!((PAY[0].1 + 1.0, RESULT.1 + 1.0), (37.0, 37.0));
    assert_eq!(BUTTON.0 + JAVA_X, 5.0);
    assert_eq!(TOP_H + 1.0 + 18.0, 84.0);
    assert!(!can_scroll(7) && can_scroll(8));
}
