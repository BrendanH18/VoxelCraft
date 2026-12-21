//! A lectern may hold more than a snapshot, even a single inventory
//! transfer. The block state already carries the book model. Only a
//! reader in reach needs a page, whenever the shared index changes.

use glam::IVec3;
use voxelcraft::content::books;
use voxelcraft::inventory::Stack;
use voxelcraft::lan::Packet;
use voxelcraft::session::PlayerSession;
use voxelcraft::world::World;

#[derive(Default)]
pub(super) struct Sender {
    reading: Option<(IVec3, Stack)>,
    sent: Option<usize>,
}

impl Sender {
    pub(super) fn open(&mut self, pos: IVec3, world: &World) {
        self.reading = world.lectern_at(pos).map(|l| (pos, l.book));
        self.sent = None;
    }

    /// A button belongs to the book this guest was shown. The page may
    /// have changed under them, but a replacement book needs a new open.
    pub(super) fn reading(&self, pos: IVec3, world: &World) -> bool {
        self.sent.is_some()
            && self.reading.is_some_and(|(p, book)| p == pos && world.lectern_at(p).is_some_and(|l| l.book == book))
    }

    pub(super) fn next(&mut self, world: &World, reader: &PlayerSession) -> Option<Packet> {
        let (pos, book) = self.reading?;
        let Some(l) = world
            .lectern_at(pos)
            .filter(|l| l.book == book && !reader.vitals.is_dead() && reader.usable_lectern(world, pos).is_ok())
        else {
            self.reading = None;
            return Some(Packet::LecternPage { pos, open: false, page: 0, count: 0, text: String::new() });
        };
        if self.sent == Some(l.page) {
            return None;
        }
        let open = self.sent.replace(l.page).is_none();
        let pages = books::page_slice(&book);
        Some(Packet::LecternPage {
            pos,
            open,
            page: l.page as u32,
            count: pages.len().max(1) as u32,
            text: pages.get(l.page).cloned().unwrap_or_default(),
        })
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use voxelcraft::entity::PlayerId;
    use voxelcraft::inventory::components::{Payload, WrittenBook};
    use voxelcraft::lan::MAX_FRAME;
    use voxelcraft::world::block::Block;
    use voxelcraft::world::chunk::ChunkData;
    use voxelcraft::world::terrain::Generator;

    #[test]
    fn only_the_guest_reading_this_book_can_press_its_buttons() {
        use crate::app::server::tests::{join_player, open_test_server};
        use voxelcraft::world::workstations::LECTERN_BASE;

        let (mut game, dir) = open_test_server("lectern-buttons");
        let _alex = join_player(&mut game, "Alex");
        let mut peer = game.lan.peers.pop().unwrap();
        let pos = IVec3::new(7, 146, 4);
        let other = pos + IVec3::X;
        game.world = World::new_remote(game.world.generator.clone(), 2);
        game.world.receive_chunk(IVec3::new(0, 4, 0), Arc::new(ChunkData::Uniform(Block::AIR)));
        game.world_spawn = pos;
        game.agents.players.get_mut("Alex").unwrap().agent.session.player.pos = pos.as_dvec3();
        let book = |name: &str| {
            Stack::new(books::WRITTEN_BOOK, 1).with_payload(Payload::WrittenBook(WrittenBook {
                pages: vec![name.into(), "Two".into()],
                resolved: true,
                ..Default::default()
            }))
        };
        for p in [pos, other] {
            game.world.set_block(p, Block(LECTERN_BASE));
            assert!(game.world.place_lectern_book(p, book("One")));
        }
        let turn = "lectern 7 146 4 page 1";
        let take = "lectern 7 146 4 take";
        assert!(game.remote_command(&mut peer, take).is_err());
        peer.lectern.open(pos, &game.world);
        assert!(game.remote_command(&mut peer, turn).is_err());
        let show = |sender: &mut Sender, g: &crate::app::Game| {
            sender.open(pos, &g.world);
            assert!(sender.next(&g.world, &g.agents.players["Alex"].agent.session).is_some());
        };
        show(&mut peer.lectern, &game);
        assert!(game.remote_command(&mut peer, "lectern 8 146 4 take").is_err());
        let session = &mut game.agents.players.get_mut("Alex").unwrap().agent.session;
        let mode = session.mode;
        session.mode = crate::app::GameMode::Spectator;
        assert!(game.remote_command(&mut peer, take).is_err());
        let session = &mut game.agents.players.get_mut("Alex").unwrap().agent.session;
        session.mode = mode;
        session.player.pos = (pos + 40 * IVec3::X).as_dvec3();
        assert!(game.remote_command(&mut peer, turn).is_err());
        game.agents.players.get_mut("Alex").unwrap().agent.session.player.pos = pos.as_dvec3();
        game.remote_command(&mut peer, "lectern_close").unwrap();
        assert!(game.remote_command(&mut peer, take).is_err());
        show(&mut peer.lectern, &game);
        game.world.take_lectern_book(pos);
        assert!(game.world.place_lectern_book(pos, book("Replacement")));
        assert!(game.remote_command(&mut peer, take).is_err());
        show(&mut peer.lectern, &game);
        game.run_console_command("op Steve");
        for cmd in [take, turn] {
            assert!(game.remote_command(&mut peer, cmd).unwrap_err().contains("spawn protection"));
        }
        assert_eq!(game.world.lectern_at(pos).unwrap().page, 0);
        game.run_console_command("op Alex");
        game.remote_command(&mut peer, turn).unwrap();
        assert_eq!(game.world.lectern_at(pos).unwrap().page, 1);
        game.remote_command(&mut peer, take).unwrap();
        assert!(game.world.lectern_at(pos).is_none());
        assert!(game.world.lectern_at(other).is_some());
        assert!(game.remote_command(&mut peer, take).is_err());
        drop(game);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn only_the_current_page_crosses_the_wire_and_only_on_changes() {
        let mut world = World::new_remote(Arc::new(Generator::new(2)), 2);
        world.receive_chunk(IVec3::new(0, 4, 0), Arc::new(ChunkData::Uniform(Block::AIR)));
        let pos = IVec3::new(7, 146, 4);
        world.set_block(pos, Block(voxelcraft::world::workstations::LECTERN_BASE));
        let mut reader = PlayerSession::new(PlayerId(1), pos.as_dvec3());
        let mut pages = vec!["書".repeat(32765); 5];
        pages[4] = voxelcraft::text::styled_line(&voxelcraft::text::Text::colored("Alex", voxelcraft::text::RED));
        let book = Stack::new(books::WRITTEN_BOOK, 1).with_payload(Payload::WrittenBook(WrittenBook {
            pages,
            resolved: true,
            ..Default::default()
        }));
        assert!(world.place_lectern_book(pos, book));
        assert!(world.workstations_to_string().len() > MAX_FRAME);
        assert!(world.banners_near(reader.player.pos, 160.0).is_empty());
        let mut sender = Sender::default();
        sender.open(pos, &world);
        let encoded = sender.next(&world, &reader).unwrap().encode().unwrap();
        assert!(encoded.len() < MAX_FRAME);
        assert_eq!(encoded[4], 61);
        let Packet::LecternPage { open, page, count, text, .. } = Packet::decode(&encoded[4..]).unwrap() else {
            panic!("lectern");
        };
        assert_eq!((open, page, count), (true, 0, 5));
        assert_eq!(text, books::page_slice(&book)[0]);
        assert!(sender.next(&world, &reader).is_none());
        world.set_lectern_page(pos, 4);
        let encoded = sender.next(&world, &reader).unwrap().encode().unwrap();
        let Packet::LecternPage { open, page, count, text, .. } = Packet::decode(&encoded[4..]).unwrap() else {
            panic!("new page");
        };
        assert_eq!((open, page, count), (false, 4, 5));
        assert_eq!(text, books::page_slice(&book)[4]);
        assert!(sender.next(&world, &reader).is_none());
        reader.player.pos.x += 64.0;
        assert!(matches!(sender.next(&world, &reader), Some(Packet::LecternPage { count: 0, .. })));
        assert!(sender.next(&world, &reader).is_none());
        reader.player.pos = pos.as_dvec3();
        sender.open(pos, &world);
        assert!(matches!(sender.next(&world, &reader), Some(Packet::LecternPage { open: true, .. })));
        world.take_lectern_book(pos);
        assert!(matches!(sender.next(&world, &reader), Some(Packet::LecternPage { count: 0, .. })));
    }

    #[test]
    fn malformed_lectern_frames_are_refused() {
        let make = |page, count, text| Packet::LecternPage { pos: IVec3::ZERO, open: true, page, count, text };
        assert!(make(1, 1, "a".into()).encode().is_err());
        assert!(make(0, 0, String::new()).encode().is_err());
        assert!(make(0, 1, "a".repeat(32766)).encode().is_err());
        let bytes = make(0, 1, "a".into()).encode().unwrap();
        let mut corrupt = bytes[4..].to_vec();
        corrupt[13] = 2;
        assert!(Packet::decode(&corrupt).is_err());
        corrupt[13] = 1;
        corrupt[14] = 1;
        assert!(Packet::decode(&corrupt).is_err());
        assert!(Packet::decode(&bytes[4..bytes.len() - 1]).is_err());
    }
}
