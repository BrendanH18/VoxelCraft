//! v1.14 Track 12: the textures of the land and air mobs that were still
//! boxes: the felines, the fox, the parrot, the goat, the bee and its
//! stinger, the bat, the polar bear, the panda, the armadillo, the allay,
//! the sniffer, the happy ghast with its harnesses and ropes, and wolf
//! armour. Their indices, sizes, Java paths and what each is to its mob
//! live here; [`super`] reaches them through [`LAND_AIR`] alone, so the
//! whole run moves with that one number. Each is counted from there, not
//! from the one before it: a longer chain of constants passes the
//! compiler's recursion limit.

use super::{DYE_NAMES, LAND_AIR, Layer, Skin, Tex};
use crate::entity::MobKind;

/// The coats in this game's `animal.variant` order (`mob::feline`): all
/// black, tabby, black (tuxedo), red, siamese, british shorthair, calico,
/// persian, ragdoll, white, jellie; then the kittens' the same way.
pub const CAT: Tex = LAND_AIR;
pub const CATS: Tex = 11;
pub const CAT_BABY: Tex = LAND_AIR + 11;
pub const CAT_COLLAR: Tex = LAND_AIR + 22;
pub const CAT_COLLAR_BABY: Tex = LAND_AIR + 23;
pub const OCELOT: Tex = LAND_AIR + 24;
pub const OCELOT_BABY: Tex = LAND_AIR + 25;
/// Red, red asleep, snow, snow asleep; then the kits'.
pub const FOX: Tex = LAND_AIR + 26;
pub const FOX_BABY: Tex = LAND_AIR + 30;
/// `Parrot.Variant` order: red and blue, blue, green, yellow and blue, grey.
pub const PARROT: Tex = LAND_AIR + 34;
pub const GOAT: Tex = LAND_AIR + 39;
pub const GOAT_BABY: Tex = LAND_AIR + 40;
/// Plain, angry, with nectar, angry with nectar; then the babies'.
pub const BEE: Tex = LAND_AIR + 41;
pub const BEE_BABY: Tex = LAND_AIR + 45;
/// The stinger left in a player (`BeeStingerLayer`).
pub const BEE_STINGER: Tex = LAND_AIR + 49;
pub const BAT: Tex = LAND_AIR + 50;
pub const POLAR_BEAR: Tex = LAND_AIR + 51;
pub const POLAR_BEAR_BABY: Tex = LAND_AIR + 52;
/// `Panda.Gene` order: normal, lazy, worried, playful, brown, weak,
/// aggressive; then the cubs'.
pub const PANDA: Tex = LAND_AIR + 53;
pub const PANDA_BABY: Tex = LAND_AIR + 60;
pub const ARMADILLO: Tex = LAND_AIR + 67;
pub const ARMADILLO_BABY: Tex = LAND_AIR + 68;
pub const ALLAY: Tex = LAND_AIR + 69;
pub const SNIFFER: Tex = LAND_AIR + 70;
pub const SNIFFLET: Tex = LAND_AIR + 71;
pub const HAPPY_GHAST: Tex = LAND_AIR + 72;
pub const HAPPY_GHAST_BABY: Tex = LAND_AIR + 73;
pub const HAPPY_GHAST_ROPES: Tex = LAND_AIR + 74;
/// The 16 harnesses, in `DyeColor` order.
pub const HARNESS: Tex = LAND_AIR + 75;
/// `wolf_body/armadillo_scute`, the overlay the armour's dye tints, and
/// the low, medium and high cracks.
pub const WOLF_ARMOR: Tex = LAND_AIR + 91;
pub const WOLF_ARMOR_OVERLAY: Tex = LAND_AIR + 92;
pub const WOLF_ARMOR_CRACKS: Tex = LAND_AIR + 93;
/// The first index after these.
pub const END: Tex = LAND_AIR + 96;

/// Whether `t` is one of these.
pub const fn contains(t: Tex) -> bool {
    t >= LAND_AIR && t < END
}

/// Each texture's size, its file's in Java. The happy ghast's, its ropes'
/// and its harnesses' are drawn at twice their `LayerDefinition`s' 64 × 64,
/// so their boxes' nets are doubled to match (`jtex2`).
pub const fn size(t: Tex) -> [usize; 2] {
    if t < CAT_BABY || t == CAT_COLLAR || t == OCELOT || t >= WOLF_ARMOR {
        [64, 32]
    } else if t < FOX || t >= FOX_BABY && t < GOAT {
        [32, 32]
    } else if t < FOX_BABY {
        [48, 32]
    } else if t == BEE_STINGER {
        [16, 16]
    } else if t >= BEE_BABY && t <= BAT || t == ALLAY {
        [32, 32]
    } else if t == POLAR_BEAR {
        [128, 64]
    } else if t == SNIFFER {
        [192, 192]
    } else if t >= SNIFFLET && t != HAPPY_GHAST_BABY {
        [128, 128]
    } else {
        [64, 64]
    }
}

/// The coats' file names, in [`CAT`]'s order.
const COATS: [&str; CATS as usize] = crate::entity::cat_spawner::VARIANTS;
const PARROTS: [&str; 5] = ["red_blue", "blue", "green", "yellow_blue", "grey"];
const GENES: [&str; 7] = ["", "lazy", "worried", "playful", "brown", "weak", "aggressive"];

/// The Java path of each.
pub fn java_path(t: Tex) -> String {
    let i = |first: Tex| usize::from(t - first);
    let fox = |first: Tex| ["fox", "fox_sleep", "fox_snow", "fox_snow_sleep"][i(first)];
    let bee = |first: Tex| ["bee", "bee_angry", "bee_nectar", "bee_angry_nectar"][i(first)];
    match t {
        t if t < CAT_BABY => format!("cat/cat_{}", COATS[i(CAT)]),
        t if t < CAT_COLLAR => format!("cat/cat_{}_baby", COATS[i(CAT_BABY)]),
        CAT_COLLAR => "cat/cat_collar".into(),
        CAT_COLLAR_BABY => "cat/cat_collar_baby".into(),
        OCELOT => "cat/ocelot".into(),
        OCELOT_BABY => "cat/ocelot_baby".into(),
        t if t < FOX_BABY => format!("fox/{}", fox(FOX)),
        t if t < PARROT => format!("fox/{}_baby", fox(FOX_BABY)),
        t if t < GOAT => format!("parrot/parrot_{}", PARROTS[i(PARROT)]),
        GOAT => "goat/goat".into(),
        GOAT_BABY => "goat/goat_baby".into(),
        t if t < BEE_BABY => format!("bee/{}", bee(BEE)),
        t if t < BEE_STINGER => format!("bee/{}_baby", bee(BEE_BABY)),
        BEE_STINGER => "bee/bee_stinger".into(),
        BAT => "bat/bat".into(),
        POLAR_BEAR => "bear/polarbear".into(),
        POLAR_BEAR_BABY => "bear/polarbear_baby".into(),
        PANDA => "panda/panda".into(),
        t if t < PANDA_BABY => format!("panda/panda_{}", GENES[i(PANDA)]),
        PANDA_BABY => "panda/panda_baby".into(),
        t if t < ARMADILLO => format!("panda/{}_panda_baby", GENES[i(PANDA_BABY)]),
        ARMADILLO => "armadillo/armadillo".into(),
        ARMADILLO_BABY => "armadillo/armadillo_baby".into(),
        ALLAY => "allay/allay".into(),
        SNIFFER => "sniffer/sniffer".into(),
        SNIFFLET => "sniffer/snifflet".into(),
        HAPPY_GHAST => "ghast/happy_ghast".into(),
        HAPPY_GHAST_BABY => "ghast/happy_ghast_baby".into(),
        HAPPY_GHAST_ROPES => "ghast/happy_ghast_ropes".into(),
        t if t < WOLF_ARMOR => format!("equipment/happy_ghast_body/{}_harness", DYE_NAMES[i(HARNESS)]),
        WOLF_ARMOR => "equipment/wolf_body/armadillo_scute".into(),
        WOLF_ARMOR_OVERLAY => "equipment/wolf_body/armadillo_scute_overlay".into(),
        _ => format!("wolf/wolf_armor_crackiness_{}", ["low", "medium", "high"][i(WOLF_ARMOR_CRACKS)]),
    }
}

/// What texture `t` is to its mob.
pub(super) fn layer(t: Tex) -> Layer {
    match t {
        CAT_COLLAR | CAT_COLLAR_BABY | BEE_STINGER | HAPPY_GHAST_ROPES => Layer::Over,
        t if t >= HARNESS => Layer::Over,
        OCELOT_BABY | GOAT_BABY | POLAR_BEAR_BABY | ARMADILLO_BABY | SNIFFLET | HAPPY_GHAST_BABY => {
            Layer::Coat { baby: true }
        }
        t => {
            let within = |first: Tex, n: Tex| (first..first + n).contains(&t);
            let baby = within(CAT_BABY, CATS) || within(FOX_BABY, 4) || within(BEE_BABY, 4) || within(PANDA_BABY, 7);
            Layer::Coat { baby }
        }
    }
}

/// The first of a kind's coats, its adult's and its young's.
pub(super) fn coats(kind: MobKind) -> Option<(Tex, Option<Tex>)> {
    use MobKind as K;
    Some(match kind {
        K::Cat => (CAT, Some(CAT_BABY)),
        K::Ocelot => (OCELOT, Some(OCELOT_BABY)),
        K::Fox => (FOX, Some(FOX_BABY)),
        K::Parrot => (PARROT, None),
        K::Goat => (GOAT, Some(GOAT_BABY)),
        K::Bee => (BEE, Some(BEE_BABY)),
        K::Bat => (BAT, None),
        K::PolarBear => (POLAR_BEAR, Some(POLAR_BEAR_BABY)),
        K::Panda => (PANDA, Some(PANDA_BABY)),
        K::Armadillo => (ARMADILLO, Some(ARMADILLO_BABY)),
        K::Allay => (ALLAY, None),
        K::Sniffer => (SNIFFER, Some(SNIFFLET)),
        K::HappyGhast => (HAPPY_GHAST, Some(HAPPY_GHAST_BABY)),
        _ => return None,
    })
}

/// Whether `skin` is all something the mob wears: a harness with its
/// goggles, the ropes or wolf armour, which show on an invisible mob.
pub fn worn(skin: Skin) -> bool {
    let first = skin.0[0];
    contains(first) && (first == HAPPY_GHAST_ROPES || first >= HARNESS)
}

/// The layers of `skin` a dye tints (bit i for layer i): the collar over a
/// cat's coat and the overlay over wolf armour; `None` for any other skin.
pub fn tint_layers(skin: Skin) -> Option<u8> {
    let dyed = |t: Tex| matches!(t, CAT_COLLAR | CAT_COLLAR_BABY | WOLF_ARMOR_OVERLAY);
    let mask = skin.0.iter().enumerate().filter(|(_, t)| dyed(**t)).fold(0, |m, (i, _)| m | 1 << i);
    (mask != 0).then_some(mask)
}
