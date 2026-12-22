use super::*;
use crate::item::Item;
use crate::world::block::pillar_tex;

#[test]
fn pillars_lie_along_the_clicked_side() {
    for upright in [Block::DEEPSLATE, MUDDY_MANGROVE_ROOTS] {
        for (normal, want) in [(IVec3::Y, 0), (IVec3::NEG_X, 1), (IVec3::X, 1), (IVec3::Z, 2), (IVec3::NEG_Z, 2)] {
            let b = placed(upright, normal);
            assert_eq!(axis(b), Some(want), "{upright:?} {normal}");
            assert_eq!(b, along(upright, want));
            assert_eq!((b.base(), b.name(), plain(b)), (upright, upright.name(), upright));
            assert_eq!(b.hardness(), upright.hardness());
            assert_eq!(b.drop(), upright.drop());
            assert_eq!(b.best_tool(), upright.best_tool());
            assert_eq!(b.is_opaque(), upright.is_opaque());
            assert_eq!(b.with_facing(Facing::East), b, "a pillar has no front");
        }
    }
    assert_eq!(placed(Block::STONE, IVec3::X), Block::STONE);
    // The ends are on the axis.
    let x = along(Block::DEEPSLATE, 1).info().tex;
    assert_eq!([x[0], x[1]], [t::DEEPSLATE_TOP; 2]);
    assert!(x[2..].iter().all(|&l| l != t::DEEPSLATE_TOP));
    assert_eq!(x, pillar_tex(1, tex::DEEPSLATE, t::DEEPSLATE_TURNED, t::DEEPSLATE_TOP));
    assert_eq!(Block::DEEPSLATE.info().tex[2..4], [t::DEEPSLATE_TOP; 2]);
}

#[test]
fn an_open_barrel_is_the_same_barrel_with_its_top_open() {
    let mut facings = Vec::new();
    for shut in SHUT {
        let (open, facing) = barrel(shut).unwrap();
        assert!(!open);
        let opened = barrel_with(shut, true).unwrap();
        assert_eq!(barrel(opened), Some((true, facing)));
        assert_eq!(barrel_with(opened, false), Some(shut));
        assert_eq!(barrel_with(opened, true), Some(opened));
        assert_eq!((opened.base(), opened.name()), (Block::BARREL, "barrel"));
        assert_eq!(opened.drop(), Some(Item::from_block(Block::BARREL)));
        assert!(crate::world::chest::is_chest(opened), "it still holds its items");
        // Only the front changes (`barrel_open.json`).
        let (a, b) = (shut.info().tex, opened.info().tex);
        let front = (0..6).filter(|&f| a[f] != b[f]).collect::<Vec<_>>();
        let want = match facing {
            IVec3::Y => 2,
            IVec3::NEG_Y => 3,
            f => Facing::from_offset(f).unwrap().face(),
        };
        assert_eq!(front, [want], "{shut:?}");
        assert_eq!(b[want], crate::world::lids::BARREL_OPEN_TEX);
        facings.push(facing);
    }
    facings.sort_by_key(|f| f.to_array());
    facings.dedup();
    assert_eq!(facings.len(), 6);
    assert_eq!(barrel(Block::CHEST), None);
    assert_eq!(barrel_with(Block::CHEST, true), None);
}
