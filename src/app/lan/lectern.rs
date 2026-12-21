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
