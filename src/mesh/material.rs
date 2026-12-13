//! Surface coverage shared by meshing, resource-pack baking and the client.
//! Sidedness, emission, biome tint and animation remain independent. The
//! enum discriminants are the existing compact terrain pass numbers.

use crate::world::block::{Block, RenderKind};

#[derive(Clone, Copy, Debug, Default, Eq, Ord, PartialEq, PartialOrd)]
#[repr(u8)]
pub enum Coverage {
    #[default]
    Opaque = super::OPAQUE as u8,
    Cutout = super::CUTOUT as u8,
    Blend = super::TRANSLUCENT as u8,
}

impl Coverage {
    /// A single intermediate alpha value requires continuous blending.
    /// Across frames the most permissive coverage wins.
    pub fn pixels(pixels: &[[u8; 4]]) -> Self {
        let mut coverage = Self::Opaque;
        for p in pixels {
            match p[3] {
                255 => {}
                0 => coverage = Self::Cutout,
                _ => return Self::Blend,
            }
        }
        coverage
    }

    /// A baked model can refer to a built-in sprite with no pack pixels.
    /// Keep the block's original item and world translucency in that case.
    pub fn block(b: Block) -> Self {
        if b.kind() == RenderKind::Translucent || b.item_translucent() {
            Self::Blend
        } else if b.kind() == RenderKind::Opaque {
            Self::Opaque
        } else {
            Self::Cutout
        }
    }

    /// Detailed boxes use the block state for their coverage. These can
    /// have a shaped render kind even when their pixels require blending.
    pub(super) fn shaped(b: Block) -> Self {
        if b.is_nether_portal() || b.stained_pane_color().is_some() || b == Block::HONEY_BLOCK {
            return Self::Blend;
        }
        let see_through = b.kind() == RenderKind::Cutout
            || matches!(
                crate::world::redstone_blocks::component(b),
                Some(crate::world::redstone_blocks::Component::Trapdoor { .. })
            )
            || b.is_ladder()
            || crate::world::overworld_blocks::is_vine(b)
            || b.is_door()
            || b.is_rail()
            || b == crate::world::frog_blocks::FROGSPAWN
            || b == Block::IRON_BARS
            || b.is_brewing_stand()
            || crate::world::copper::see_through(b)
            || crate::world::overworld_blocks::bud_facing(b).is_some()
            || crate::world::ice_blocks::crystal_of(b).is_some()
            || crate::world::ice_blocks::icicle_of(b).is_some()
            || crate::world::overworld_blocks::bamboo_leaf_planes(b).is_some()
            || crate::world::utilities::see_through(b)
            || b == crate::world::beacon::BEACON
            || crate::world::overworld_blocks::cocoa_of(b).is_some()
            || crate::world::cave_blocks::see_through(b)
            || matches!(b.shaped(), Some(crate::world::block::Shaped::Frame { .. }));
        if see_through || b.is_glass_pane() { Self::Cutout } else { Self::Opaque }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alpha_is_a_surface_property() {
        assert_eq!(Coverage::pixels(&[[0; 4], [255; 4]]), Coverage::Cutout);
        assert_eq!(Coverage::pixels(&[[255; 4], [1; 4], [0; 4]]), Coverage::Blend);
        assert_eq!(Coverage::pixels(&[[255; 4]]), Coverage::Opaque);
        assert_eq!(Coverage::shaped(Block::GLASS_PANE), Coverage::Cutout);
        for dye in crate::color::DyeColor::ALL {
            let pane = Block::stained_pane(dye);
            assert_eq!(Coverage::block(pane), Coverage::Blend);
            assert_eq!(Coverage::shaped(pane), Coverage::Blend);
            assert!(pane.item_translucent());
        }
    }
}
