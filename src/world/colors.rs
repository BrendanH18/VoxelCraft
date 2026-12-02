//! Append-only colour states (560..=762). Legacy white wool, red beds and
//! badlands terracotta keep their original IDs.
use super::block::{Block, RenderKind, tex};
use crate::color::DyeColor;

impl Block {
    pub const GLASS_PANE: Self = Self(640);
    pub const fn wool(c: DyeColor) -> Self {
        if matches!(c, DyeColor::White) { Self::WOOL } else { Self(560 + c as u16) }
    }
    pub const fn carpet(c: DyeColor) -> Self {
        Self(576 + c as u16)
    }
    pub const fn colored_bed(c: DyeColor, head: bool) -> Self {
        if matches!(c, DyeColor::Red) {
            if head { Self::BED_HEAD } else { Self::BED_FOOT }
        } else {
            Self(592 + c as u16 * 2 + head as u16)
        }
    }
    pub const fn stained_glass(c: DyeColor) -> Self {
        Self(624 + c as u16)
    }
    pub const fn stained_pane(c: DyeColor) -> Self {
        Self(641 + c as u16)
    }
    /// Reuses badlands IDs 85..=90 for the six colours already in the world.
    pub const fn stained_terracotta(c: DyeColor) -> Self {
        const IDS: [u16; 16] = [89, 85, 657, 658, 86, 659, 660, 661, 90, 662, 663, 664, 88, 665, 87, 666];
        Self(IDS[c as usize])
    }
    pub const fn concrete_powder(c: DyeColor) -> Self {
        Self(667 + c as u16)
    }
    pub const fn concrete(c: DyeColor) -> Self {
        Self(683 + c as u16)
    }
    pub const fn glazed(c: DyeColor) -> Self {
        Self(699 + c as u16 * 4)
    }
    pub fn wool_color(self) -> Option<DyeColor> {
        if self == Self::WOOL {
            Some(DyeColor::White)
        } else {
            self.0.checked_sub(560).filter(|&i| (1..16).contains(&i)).map(|i| DyeColor::ALL[i as usize])
        }
    }
    pub fn carpet_color(self) -> Option<DyeColor> {
        self.0.checked_sub(576).filter(|&i| i < 16).map(|i| DyeColor::ALL[i as usize])
    }
    pub fn bed_color(self) -> Option<DyeColor> {
        // v1.2 Track 8: a bed half with its facing.
        if let Some((colour, _, _)) = super::bed_facing::decode(self) {
            return Some(colour);
        }
        if matches!(self, Self::BED_FOOT | Self::BED_HEAD) {
            Some(DyeColor::Red)
        } else {
            self.0.checked_sub(592).filter(|&i| i < 32 && i / 2 != 14).map(|i| DyeColor::ALL[i as usize / 2])
        }
    }
    pub fn is_bed_head(self) -> bool {
        if let Some((_, head, _)) = super::bed_facing::decode(self) {
            return head;
        }
        self == Self::BED_HEAD || self.bed_color().is_some() && self.0 % 2 == 1
    }
    pub fn stained_glass_color(self) -> Option<DyeColor> {
        self.0.checked_sub(624).filter(|&i| i < 16).map(|i| DyeColor::ALL[i as usize])
    }
    pub fn stained_pane_color(self) -> Option<DyeColor> {
        self.0.checked_sub(641).filter(|&i| i < 16).map(|i| DyeColor::ALL[i as usize])
    }
    pub fn is_glass_pane(self) -> bool {
        (640..=656).contains(&self.0)
    }
    pub fn stained_terracotta_color(self) -> Option<DyeColor> {
        DyeColor::ALL.into_iter().find(|&c| Self::stained_terracotta(c) == self)
    }
    pub fn concrete_powder_color(self) -> Option<DyeColor> {
        self.0.checked_sub(667).filter(|&i| i < 16).map(|i| DyeColor::ALL[i as usize])
    }
    pub fn concrete_color(self) -> Option<DyeColor> {
        self.0.checked_sub(683).filter(|&i| i < 16).map(|i| DyeColor::ALL[i as usize])
    }
    pub fn glazed_color(self) -> Option<DyeColor> {
        self.0.checked_sub(699).filter(|&i| i < 64).map(|i| DyeColor::ALL[(i / 4) as usize])
    }
}

pub(super) fn palette_ids() -> impl Iterator<Item = u16> {
    // Wool (white stays Block::WOOL) and carpets. Beds are items, not block halves.
    // 624..=666: stained glass, panes, remaining terracotta.
    (561..592).chain(624..699).chain((699..763).step_by(4))
}

/// v1.0 gap track 6e: the quarter turns (clockwise) of a glazed
/// terracotta's pattern on each face (+X, -X, +Y, -Y, +Z, -Z) by facing
/// (south, north, east, west), the layers `tex::GLAZED + colour * 4 + turn`
/// hold. Java's `template_glazed_terracotta` turns its north face 90
/// degrees, south 270 and east 180, and its blockstate turns the whole model
/// (`y` 0, 180, 270, 90) without `uvlock`, so the top and bottom turn with
/// the facing and each side keeps its model face's turn.
const GLAZED_FACE_TURNS: [[u16; 6]; 4] =
    [[2, 0, 0, 0, 3, 1], [0, 2, 2, 2, 1, 3], [3, 1, 3, 1, 0, 2], [1, 3, 1, 3, 2, 0]];

pub(super) const fn definition(id: u16) -> Option<(&'static str, RenderKind, [u16; 6])> {
    const WOOL: [&str; 16] = [
        "white wool",
        "orange wool",
        "magenta wool",
        "light blue wool",
        "yellow wool",
        "lime wool",
        "pink wool",
        "gray wool",
        "light gray wool",
        "cyan wool",
        "purple wool",
        "blue wool",
        "brown wool",
        "green wool",
        "red wool",
        "black wool",
    ];
    const CARPET: [&str; 16] = [
        "white carpet",
        "orange carpet",
        "magenta carpet",
        "light blue carpet",
        "yellow carpet",
        "lime carpet",
        "pink carpet",
        "gray carpet",
        "light gray carpet",
        "cyan carpet",
        "purple carpet",
        "blue carpet",
        "brown carpet",
        "green carpet",
        "red carpet",
        "black carpet",
    ];
    const BEDS: [[&str; 2]; 16] = [
        ["white bed foot", "white bed head"],
        ["orange bed foot", "orange bed head"],
        ["magenta bed foot", "magenta bed head"],
        ["light blue bed foot", "light blue bed head"],
        ["yellow bed foot", "yellow bed head"],
        ["lime bed foot", "lime bed head"],
        ["pink bed foot", "pink bed head"],
        ["gray bed foot", "gray bed head"],
        ["light gray bed foot", "light gray bed head"],
        ["cyan bed foot", "cyan bed head"],
        ["purple bed foot", "purple bed head"],
        ["blue bed foot", "blue bed head"],
        ["brown bed foot", "brown bed head"],
        ["green bed foot", "green bed head"],
        ["red bed foot", "red bed head"],
        ["black bed foot", "black bed head"],
    ];
    const GLASS: [&str; 16] = [
        "white stained glass",
        "orange stained glass",
        "magenta stained glass",
        "light blue stained glass",
        "yellow stained glass",
        "lime stained glass",
        "pink stained glass",
        "gray stained glass",
        "light gray stained glass",
        "cyan stained glass",
        "purple stained glass",
        "blue stained glass",
        "brown stained glass",
        "green stained glass",
        "red stained glass",
        "black stained glass",
    ];
    const PANE: [&str; 16] = [
        "white stained glass pane",
        "orange stained glass pane",
        "magenta stained glass pane",
        "light blue stained glass pane",
        "yellow stained glass pane",
        "lime stained glass pane",
        "pink stained glass pane",
        "gray stained glass pane",
        "light gray stained glass pane",
        "cyan stained glass pane",
        "purple stained glass pane",
        "blue stained glass pane",
        "brown stained glass pane",
        "green stained glass pane",
        "red stained glass pane",
        "black stained glass pane",
    ];
    const EXTRA_TERRACOTTA: [&str; 10] = [
        "magenta terracotta",
        "light blue terracotta",
        "lime terracotta",
        "pink terracotta",
        "gray terracotta",
        "cyan terracotta",
        "purple terracotta",
        "blue terracotta",
        "green terracotta",
        "black terracotta",
    ];
    const POWDER: [&str; 16] = [
        "white concrete powder",
        "orange concrete powder",
        "magenta concrete powder",
        "light blue concrete powder",
        "yellow concrete powder",
        "lime concrete powder",
        "pink concrete powder",
        "gray concrete powder",
        "light gray concrete powder",
        "cyan concrete powder",
        "purple concrete powder",
        "blue concrete powder",
        "brown concrete powder",
        "green concrete powder",
        "red concrete powder",
        "black concrete powder",
    ];
    const CONCRETE: [&str; 16] = [
        "white concrete",
        "orange concrete",
        "magenta concrete",
        "light blue concrete",
        "yellow concrete",
        "lime concrete",
        "pink concrete",
        "gray concrete",
        "light gray concrete",
        "cyan concrete",
        "purple concrete",
        "blue concrete",
        "brown concrete",
        "green concrete",
        "red concrete",
        "black concrete",
    ];
    const GLAZED: [&str; 16] = [
        "white glazed terracotta",
        "orange glazed terracotta",
        "magenta glazed terracotta",
        "light blue glazed terracotta",
        "yellow glazed terracotta",
        "lime glazed terracotta",
        "pink glazed terracotta",
        "gray glazed terracotta",
        "light gray glazed terracotta",
        "cyan glazed terracotta",
        "purple glazed terracotta",
        "blue glazed terracotta",
        "brown glazed terracotta",
        "green glazed terracotta",
        "red glazed terracotta",
        "black glazed terracotta",
    ];
    match id {
        561..=575 => Some((WOOL[(id - 560) as usize], RenderKind::Opaque, [tex::COLORED_WOOL + id - 560; 6])),
        576..=591 => Some((CARPET[(id - 576) as usize], RenderKind::Cutout, [tex::COLORED_WOOL + id - 576; 6])),
        592..=619 | 622..=623 => {
            let color = (id - 592) / 2;
            let head = (id - 592) % 2;
            let side = tex::COLORED_BED + color * 4 + 2 + head;
            let top = tex::COLORED_BED + color * 4 + head;
            Some((BEDS[color as usize][head as usize], RenderKind::Cutout, [side, side, top, tex::PLANKS, side, side]))
        }
        624..=639 => Some((GLASS[(id - 624) as usize], RenderKind::Translucent, [tex::STAINED_GLASS + id - 624; 6])),
        640 => Some(("glass pane", RenderKind::Shaped, [tex::GLASS; 6])),
        641..=656 => Some((PANE[(id - 641) as usize], RenderKind::Shaped, [tex::STAINED_GLASS + id - 641; 6])),
        657..=666 => {
            Some((EXTRA_TERRACOTTA[(id - 657) as usize], RenderKind::Opaque, [tex::STAINED_TERRACOTTA + id - 657; 6]))
        }
        667..=682 => Some((POWDER[(id - 667) as usize], RenderKind::Opaque, [tex::CONCRETE_POWDER + id - 667; 6])),
        683..=698 => Some((CONCRETE[(id - 683) as usize], RenderKind::Opaque, [tex::CONCRETE + id - 683; 6])),
        699..=762 => {
            let i = id - 699;
            let rot = GLAZED_FACE_TURNS[(i % 4) as usize];
            let base = tex::GLAZED + i / 4 * 4;
            let tex = [base + rot[0], base + rot[1], base + rot[2], base + rot[3], base + rot[4], base + rot[5]];
            Some((GLAZED[(i / 4) as usize], RenderKind::Opaque, tex))
        }
        _ => None,
    }
}

impl super::World {
    /// The other half of the bed half `half` at `pos`: for a bed with its
    /// facing (v1.2 Track 8), the cell that facing gives, if it holds the
    /// other half of the same colour; for the original states, which keep
    /// no facing, a neighbouring other half of the same colour.
    pub fn bed_partner(&self, pos: glam::IVec3, half: Block) -> Option<glam::IVec3> {
        let colour = half.bed_color()?;
        let head = half.is_bed_head();
        let other = |p: glam::IVec3| {
            self.get_block(p).is_some_and(|b| b.bed_color() == Some(colour) && b.is_bed_head() != head)
        };
        if let Some(f) = super::bed_facing::facing(half) {
            let p = if head { pos - f.offset() } else { pos + f.offset() };
            return other(p).then_some(p);
        }
        super::block::Facing::ALL.into_iter().map(|f| pos + f.offset()).find(|&p| other(p))
    }
    /// Places a `color` bed with its foot at `at` and its head `direction`
    /// of it, both halves keeping that facing (v1.2 Track 8).
    pub fn place_colored_bed(&mut self, at: glam::IVec3, direction: glam::IVec3, color: DyeColor) -> bool {
        let Some(facing) = super::block::Facing::from_offset(direction) else {
            return false;
        };
        let head = at + direction;
        let fits = |p| {
            self.get_block(p).is_some_and(|b| b.is_replaceable())
                && self.get_block(p - glam::IVec3::Y).is_some_and(|b| b.is_opaque())
        };
        if !fits(at) || !fits(head) {
            return false;
        }
        self.set_block(at, super::bed_facing::bed(color, false, facing));
        self.set_block(head, super::bed_facing::bed(color, true, facing));
        true
    }
    /// Removes the other half of a bed broken at `pos`. With `drops` it is
    /// destroyed with its own loot, as Java's `updateShape` removal does: the
    /// head drops the bed, the foot nothing.
    pub fn break_bed_partner(&mut self, pos: glam::IVec3, half: Block, drops: bool) {
        let Some(other) = self.bed_partner(pos, half) else { return };
        let Some(partner) = self.get_block(other) else { return };
        if self.set_block(other, Block::AIR) {
            // v1.0 R15b (AUT-01b): `BedBlock.updateShape`'s air is
            // `updateOrDestroy`'s `destroyBlock`.
            self.post_destroyed(other, partner);
        }
        if drops {
            self.spill_block(other, partner);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::{item::Item, world::block::Facing};
    #[test]
    fn colored_wool_carpets_and_beds_keep_legacy_ids() {
        assert_eq!(Block::wool(DyeColor::White), Block::WOOL);
        assert_eq!(DyeColor::Red.bed(), Item::BED);
        for c in DyeColor::ALL {
            let wool = Block::wool(c);
            assert_eq!(wool.wool_color(), Some(c));
            assert_eq!(wool.hardness(), 0.8);
            assert_eq!(wool.fire_odds(), (30, 60));
            assert_eq!(Block::from_name(&format!("{}_wool", c.dye_name().trim_end_matches(" dye"))), Some(wool));
            let carpet = Block::carpet(c);
            assert_eq!(carpet.height(), 1.0 / 16.0);
            assert!(!carpet.can_stay_on(Block::AIR) && !carpet.can_stay_on(Block::WATER));
            assert!(carpet.can_stay_on(Block::STONE));
            let foot = Block::colored_bed(c, false);
            let head = Block::colored_bed(c, true);
            assert_eq!(foot.bed_color(), Some(c));
            assert!(head.is_bed_head() && !foot.is_bed_head());
            assert_eq!(foot.drop(), None);
            assert_eq!(head.drop(), Some(c.bed()));
            assert_eq!(foot.with_facing(Facing::East), foot);
            assert_eq!(Item::from_name(c.bed_name()), Some(c.bed()));
            assert_eq!(c.bed().max_stack(), 1);
            assert!(Item::creative_palette().any(|p| p == Item::from_block(wool)));
            assert!(Item::creative_palette().any(|p| p == Item::from_block(carpet)));
            assert!(Item::creative_palette().any(|p| p == c.bed()));
        }
        assert_eq!(Item::from_name("shears"), Some(Item::SHEARS));
        assert!(Item::creative_palette().any(|p| p == Item::SHEARS));
    }

    #[test]
    fn stained_glass_panes_and_terracotta_keep_badlands_ids() {
        use crate::world::block::RenderKind;
        assert_eq!(Block::stained_terracotta(DyeColor::Orange), Block::terracotta(1));
        assert_eq!(Block::stained_terracotta(DyeColor::White), Block(89));
        assert_eq!(Block::GLASS_PANE.shaped(), Some(crate::world::block::Shaped::Pane));
        assert!(Block::GLASS_PANE.is_solid() && Block::GLASS_PANE.hardness() == 0.3);
        assert_eq!(Item::from_name("glass pane"), Some(Item::from_block(Block::GLASS_PANE)));
        for c in DyeColor::ALL {
            let glass = Block::stained_glass(c);
            assert_eq!(glass.kind(), RenderKind::Translucent);
            assert!(glass.is_solid() && glass.info().self_cull);
            assert_eq!(glass.drop(), None);
            assert_eq!(glass.hardness(), 0.3);
            assert_eq!(Block::from_name(&format!("{} stained glass", c.adjective())), Some(glass));
            let pane = Block::stained_pane(c);
            assert!(pane.is_glass_pane() && pane.hardness() == 0.3);
            assert_eq!(pane.drop(), None);
            let terracotta = Block::stained_terracotta(c);
            assert_eq!(terracotta.stained_terracotta_color(), Some(c));
            assert_eq!(terracotta.hardness(), 1.25);
            assert_eq!(terracotta.harvest_level(), Some(0));
            assert_eq!(Block::from_name(&format!("{} terracotta", c.adjective())), Some(terracotta));
            for b in [glass, pane, terracotta, Block::GLASS_PANE] {
                assert!(Item::creative_palette().any(|p| p == Item::from_block(b)), "{}", b.name());
            }
        }
    }

    #[test]
    fn concrete_and_glazed_terracotta_face_and_name() {
        for c in DyeColor::ALL {
            let powder = Block::concrete_powder(c);
            assert!(powder.has_gravity());
            assert_eq!(powder.hardness(), 0.5);
            assert_eq!(Block::concrete(c).hardness(), 1.8);
            let south = Block::glazed(c);
            let east = south.with_facing(Facing::East);
            assert_eq!(east.glazed_color(), Some(c));
            assert_eq!(east.base(), south);
            assert_eq!(east.drop(), Some(Item::from_block(south)));
            assert_eq!(Block::from_name(&format!("{} concrete powder", c.adjective())), Some(powder));
            assert_eq!(Block::from_name(&format!("{} concrete", c.adjective())), Some(Block::concrete(c)));
            assert_eq!(Block::from_name(&format!("{} glazed terracotta", c.adjective())), Some(south));
            for b in [powder, Block::concrete(c), south] {
                assert!(Item::creative_palette().any(|p| p == Item::from_block(b)), "{}", b.name());
            }
            assert_eq!(
                crate::world::furnace::smelt(Item::from_block(Block::stained_terracotta(c))),
                Some(Item::from_block(south))
            );
        }
    }
}
