//! What a spectator's use button opens (`ServerPlayerGameMode.useItemOn`
//! and `Player.interactOn` of Java 26.4.1), and what it must not.

use glam::{DVec3, IVec3};

use super::{A, HOST, SEAT, World};
use crate::app::hud::SlotRef;
use crate::app::pad_menu::{Menu, Nav, Tab};
use crate::app::{Container as C, GameMode};
use crate::inventory::Stack;
use crate::item::Item;
use crate::world::block::Block;
use voxelcraft::entity::MobKind;
use voxelcraft::entity::minecart::CartKind;
use voxelcraft::world::{redstone_blocks, utilities, workstations};

/// The cell a player at `HOST` or `SEAT` looks at.
fn ahead(seat: bool) -> IVec3 {
    (if seat { SEAT } else { HOST } + DVec3::new(2.0, 1.0, 0.0)).floor().as_ivec3()
}

/// The screen the use button opened, which is closed again.
#[derive(Debug, PartialEq)]
pub(super) enum Opened {
    Nothing,
    Slots(C),
    Lectern,
}

impl World {
    pub(super) fn use_ahead(&mut self, seat: bool) -> Opened {
        if !seat {
            self.game.press(A::Use);
            if self.game.inventory_open {
                return Opened::Slots(self.game.body.container);
            }
            return if self.game.menu.is_open() { Opened::Lectern } else { Opened::Nothing };
        }
        self.game.press_pad(false, true);
        self.game.press_pad(false, false);
        self.game.drive_pads(0.05);
        match self.game.pads.screen_of(&self.seat) {
            None => Opened::Nothing,
            Some(Menu::Book { lectern: Some(_), .. }) => Opened::Lectern,
            Some(Menu::Items { tab: Tab::Crafting, .. }) => Opened::Slots(C::CraftingTable(None)),
            Some(Menu::Items { tab, .. }) => Opened::Slots(tab.container()),
            Some(menu) => panic!("{menu:?}"),
        }
    }

    pub(super) fn close(&mut self, seat: bool) {
        if seat {
            self.game.pads.close_screen_of(&self.seat);
        } else if self.game.inventory_open {
            self.game.toggle_inventory();
        } else {
            self.game.menu.close();
        }
        self.game.mouse_grabbed = true;
    }
}

/// Every block with a `MenuProvider` in Java, for the host and a seat.
#[test]
fn a_spectator_looks_into_every_block_with_a_menu() {
    let mut w = World::new("opens");
    for seat in [false, true] {
        let p = ahead(seat);
        // For the anvil.
        assert!(w.game.world.set_block(p - IVec3::Y, Block::STONE));
        for (block, screen) in [
            (Block::CRAFTING_TABLE, C::CraftingTable((!seat).then_some(p))),
            (Block::FURNACE, C::Furnace(p)),
            (Block::SMOKER, C::Furnace(p)),
            (Block::BLAST_FURNACE, C::Furnace(p)),
            (Block::BREWING_STAND, C::Brewing(p)),
            (Block::ENCHANTING_TABLE, C::Enchanting(p)),
            (Block::ANVIL, C::Anvil(p)),
            (Block::GRINDSTONE, C::Grindstone(p)),
            (Block::SMITHING_TABLE, C::Smithing(p)),
            (Block::STONECUTTER, C::Stonecutter(p)),
            (Block::LOOM, C::Loom(p)),
            (Block::CARTOGRAPHY_TABLE, C::Cartography(p)),
            (crate::world::beacon::BEACON, C::Beacon(p)),
            (Block::CHEST, C::Chest(p)),
            (Block::BARREL, C::Chest(p)),
            (redstone_blocks::HOPPER, C::Chest(p)),
            (redstone_blocks::DISPENSER, C::Chest(p)),
            (redstone_blocks::DROPPER, C::Chest(p)),
            (crate::world::crafter::CRAFTER, C::Chest(p)),
        ] {
            assert!(w.game.world.set_block(p, block), "{block:?}");
            let who = w.seat.clone();
            let looks = |w: &World| {
                let session = if seat { &w.game.agents.players[&who].agent.session } else { &w.game.session };
                w.game.spectator_crosshair(session, seat.then_some(who.as_str()))
            };
            assert!(looks(&w), "a crosshair on {block:?}");
            assert_eq!(w.use_ahead(seat), Opened::Slots(screen), "{seat} {block:?}");
            // It stays open while it is in reach.
            w.game.tick();
            w.game.drive_pads(0.05);
            let open = if seat { w.game.pads.screen_of(&who).is_some() } else { w.game.inventory_open };
            assert!(open, "{seat} {block:?} stays");
            w.close(seat);
        }
    }
}

/// What has no `MenuProvider`: an ender chest, an empty lectern, a jukebox,
/// a shelf's books, a bed, a door and a chest with a block on its lid.
#[test]
fn a_spectator_opens_nothing_else() {
    let mut w = World::new("closed");
    for seat in [false, true] {
        let p = ahead(seat);
        for block in [
            utilities::ENDER_CHEST,
            Block(workstations::LECTERN_BASE),
            crate::world::jukebox::JUKEBOX,
            utilities::DECORATED_POT,
            Block::STONE,
        ] {
            assert!(w.game.world.set_block(p, block), "{block:?}");
            assert_eq!(w.use_ahead(seat), Opened::Nothing, "{seat} {block:?}");
        }
        assert!(w.game.world.set_block(p, Block::CHEST));
        assert!(w.game.world.set_block(p + IVec3::Y, Block::STONE));
        assert_eq!(w.use_ahead(seat), Opened::Nothing, "the lid can't lift");
        assert!(w.game.world.set_block(p + IVec3::Y, Block::AIR));
        // A player in front of it takes the click.
        let other = w.session(!seat);
        let back = other.player.pos;
        other.set_mode(GameMode::Creative);
        other.player.pos = p.as_dvec3() + DVec3::new(-0.6, -1.0, 0.5);
        assert_eq!(w.use_ahead(seat), Opened::Nothing, "{seat}: a player stands before it");
        let other = w.session(!seat);
        other.set_mode(GameMode::Spectator);
        assert_eq!(w.use_ahead(seat), Opened::Slots(C::Chest(p)), "{seat}: a spectator isn't there");
        w.session(!seat).player.pos = back;
        w.close(seat);
    }
}

/// `Player.interactOn` for a spectator: only an entity that is a
/// `MenuProvider`. A donkey's chest and a villager's trades aren't.
#[test]
fn a_spectator_looks_into_carts_and_boats_and_no_animal() {
    let mut w = World::new("vehicles");
    for seat in [false, true] {
        let feet = if seat { SEAT } else { HOST };
        let at = feet + DVec3::X * 2.0;
        w.session(seat).player.pitch = -0.5;
        // Something to look into behind them, which the entity hides.
        let behind = (feet + DVec3::new(3.0, 0.0, 0.0)).floor().as_ivec3();
        assert!(w.game.world.set_block(behind, Block::BARREL));
        for kind in [CartKind::Chest, CartKind::Hopper, CartKind::Boat { wood: 0, chest: true }] {
            let id = w.game.mobs.entities.spawn_cart(kind, at);
            w.game.mobs.entities.cart_mut(id).unwrap().slots[0] = Some(Stack::new(Item::DIAMOND, 3));
            assert_eq!(w.use_ahead(seat), Opened::Slots(C::Minecart(id)), "{seat} {kind:?}");
            w.close(seat);
            w.game.mobs.entities.minecarts.clear();
        }
        for kind in [CartKind::Rideable, CartKind::Furnace, CartKind::Boat { wood: 0, chest: false }] {
            w.game.mobs.entities.spawn_cart(kind, at);
            assert_eq!(w.use_ahead(seat), Opened::Nothing, "{seat} {kind:?}");
            w.game.mobs.entities.minecarts.clear();
        }
        for kind in [MobKind::Donkey, MobKind::Llama, MobKind::Villager] {
            w.game.mobs.entities.spawn(kind, at);
            if let Some(mount) = &mut w.game.mobs.entities.mobs[0].mount {
                (mount.tame, mount.chest) = (true, true);
            }
            assert_eq!(w.use_ahead(seat), Opened::Nothing, "{seat} {kind:?}");
            assert_eq!(w.session(seat).player.vehicle, None);
            w.game.mobs.entities.mobs.clear();
        }
        assert_eq!(w.use_ahead(seat), Opened::Slots(C::Chest(behind)));
        w.close(seat);
    }
}

/// The inventory key: `InventoryScreen`, as for everybody without infinite
/// materials, with the recipe book's button and nothing to move.
#[test]
fn a_spectator_opens_its_own_inventory() {
    let mut w = World::new("own");
    let stone = Some(Stack::new(Item::STICK, 5));
    w.game.session.inventory.slots[0] = stone;
    w.game.press(A::Inventory);
    assert!(w.game.inventory_open);
    assert_eq!(w.game.body.container, C::Inventory);
    let slots: Vec<SlotRef> = w.game.inventory_slots((640.0, 360.0)).into_iter().map(|s| s.0).collect();
    assert!(slots.contains(&SlotRef::Offhand) && slots.contains(&SlotRef::CraftResult), "{slots:?}");
    for slot in slots {
        w.game.click_slot(slot, false);
        w.game.quick_move(slot, false);
    }
    assert_eq!(w.game.session.inventory.slots[0], stone);
    assert!(w.game.session.inventory.cursor.is_none());
    assert!(w.game.book_toggle_rect((640.0, 360.0)).is_some());
    w.game.press(A::Inventory);
    assert!(!w.game.inventory_open);
}

/// Nothing a spectator does on a screen changes anything
/// (`handleContainerClick`, `handleContainerButtonClick`), and the beacon's
/// Cancel still closes it.
#[test]
fn a_spectator_changes_nothing() {
    let mut w = World::new("changes");
    let p = ahead(false);
    w.game.session.inventory.slots[1] = Some(Stack::new(Item::COAL, 9));
    w.game.world.set_block(p, Block::FURNACE);
    w.game.world.furnace_mut(p).unwrap().output = Some(Stack::new(Item::IRON_INGOT, 4));
    assert_eq!(w.use_ahead(false), Opened::Slots(C::Furnace(p)));
    assert_eq!(w.game.slot_stack(SlotRef::FurnaceOutput), Some(Stack::new(Item::IRON_INGOT, 4)), "it is seen");
    for slot in [SlotRef::FurnaceOutput, SlotRef::Inventory(1), SlotRef::FurnaceFuel] {
        w.game.click_slot(slot, false);
        w.game.quick_move(slot, false);
    }
    assert_eq!(w.game.world.furnace(p).unwrap().output, Some(Stack::new(Item::IRON_INGOT, 4)));
    assert!(w.game.world.furnace(p).unwrap().fuel.is_none());
    assert!(w.game.session.inventory.cursor.is_none());
    w.close(false);

    w.game.world.set_block(p, crate::world::beacon::BEACON);
    assert_eq!(w.use_ahead(false), Opened::Slots(C::Beacon(p)));
    w.game.click_slot(SlotRef::BeaconCancel, false);
    assert!(!w.game.inventory_open);

    // A lectern: its book can be read where it is open, and only there.
    use voxelcraft::content::books;
    use voxelcraft::inventory::components::{Payload, WrittenBook};
    let pages = vec!["One".into(), "Two".into(), "Three".into()];
    let written = WrittenBook { pages, resolved: true, ..Default::default() };
    let book = Stack::new(books::WRITTEN_BOOK, 1).with_payload(Payload::WrittenBook(written));
    for seat in [false, true] {
        let p = ahead(seat);
        w.game.world.set_block(p, Block(workstations::LECTERN_BASE));
        assert!(w.game.world.place_lectern_book(p, book));
        w.game.world.set_lectern_page(p, 1);
        assert_eq!(w.use_ahead(seat), Opened::Lectern, "{seat}");
        w.game.world.page_turns.clear();
        if seat {
            let who = w.seat.clone();
            for nav in [Nav::Right, Nav::A] {
                w.game.pad_nav(&who, nav);
            }
        } else {
            w.game.lectern_page(p, 2);
            w.game.lectern_take(p);
        }
        let lectern = w.game.world.lectern_at(p).expect("the book stays");
        assert_eq!(lectern.page, 1);
        assert!(w.game.world.page_turns.is_empty());
        w.close(seat);
    }
}

/// `ContainerEntity.stopOpen` and `CONTAINER_OPEN`: nothing hears a
/// spectator, and no lid lifts for one.
#[test]
fn nobody_hears_a_spectator_look() {
    let mut w = World::new("quiet");
    for seat in [false, true] {
        let p = ahead(seat);
        w.game.world.set_block(p, Block::CHEST);
        assert_eq!(w.use_ahead(seat), Opened::Slots(C::Chest(p)));
        w.game.tick();
        assert!(w.game.world.take_lid_cues().is_empty(), "{seat}: no lid");
        w.close(seat);
        w.game.world.set_block(p, Block::AIR);
        let feet = if seat { SEAT } else { HOST };
        let id = w.game.mobs.entities.spawn_cart(CartKind::Chest, feet + DVec3::new(2.0, 1.2, 0.0));
        assert_eq!(w.use_ahead(seat), Opened::Slots(C::Minecart(id)));
        w.game.tick();
        assert!(w.game.viewed_vehicles().is_empty(), "{seat}: nobody opened it");
        w.session(seat).set_mode(GameMode::Survival);
        assert_eq!(w.game.viewed_vehicles(), [id], "{seat}: as anybody else would");
        w.session(seat).set_mode(GameMode::Spectator);
        w.close(seat);
        w.game.mobs.entities.minecarts.clear();
        w.session(seat).player.pitch = 0.0;
    }
}
