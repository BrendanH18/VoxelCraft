//! v1.13 Track 3: which of the atlas's textures are a mob's coat, for a
//! custom mob's own texture to take the place of (`mods::mobs::textures`).

use super::*;
use crate::entity::MobKind;

/// What a texture is to the mob drawn with it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layer {
    /// The body's own texture, in one of its climates, colours or moods.
    Coat { baby: bool },
    /// A horse's markings or a tropical fish's pattern, part of its coat but
    /// painted over it.
    Marking { baby: bool },
    /// Something worn or shining over the coat: clothes, a collar, a saddle,
    /// armour, wool, an outer layer, glowing eyes.
    Over,
}

/// What texture `t` is.
pub fn layer(t: Tex) -> Layer {
    let within = |first: Tex, n: Tex| (first..first + n).contains(&t);
    match t {
        t if land_air::contains(t) => land_air::layer(t),
        t if water::has(t) => water::layer_of(t),
        // No mob's.
        t if projectiles::has(t) => Layer::Over,
        t if flying::has(t) => Layer::Over,
        // v1.14 Track 19: no mob's, or shining over a creeper.
        t if standing::has(t) => Layer::Over,
        VILLAGER | ZOMBIE_VILLAGER => Layer::Coat { baby: false },
        // The villagers' clothes, professions and badges.
        t if t < RABBIT => Layer::Over,
        VILLAGER_BABY | ZOMBIE_VILLAGER_BABY => Layer::Coat { baby: true },
        t if (VILLAGER_BABY_TYPE..NAUTILUS_BABY).contains(&t) => Layer::Over,
        WOLF_COLLAR
        | WOLF_COLLAR_BABY
        | CAMEL_SADDLE
        | CAMEL_HUSK_SADDLE
        | NAUTILUS_SADDLE
        | PIG_SADDLE
        | SPIDER_EYES
        | UNDERCOAT
        | WOOL
        | LAMB_WOOL
        | STRAY_OVERLAY
        | BOGGED_OVERLAY
        | DROWNED_OUTER_LAYER
        | DROWNED_OUTER_LAYER_BABY
        | FROSTBITE_OUTER_LAYER
        | TRADER_LLAMA
        | TRADER_LLAMA_BABY
        | ENDERMAN_EYES
        | STRIDER_SADDLE
        | SULFUR_CUBE_OUTER
        | SULFUR_CUBE_OUTER_SMALL
        | PHANTOM_EYES
        | SHULKER_SPARK
        | BREEZE_EYES
        | BREEZE_WIND
        | CREAKING_EYES
        | WITHER_ARMOR => Layer::Over,
        _ if within(IRON_GOLEM_CRACKS, 3) || within(COPPER_GOLEM_EYES, 4) => Layer::Over,
        // The warden's glowing layers.
        t if (WARDEN_BIOLUMINESCENT..WITHER).contains(&t) => Layer::Over,
        // The dragon is no mob of its own kind here.
        t if (DRAGON..=DRAGON_EXPLODING).contains(&t) => Layer::Over,
        _ if within(NAUTILUS_ARMOR, 5) || within(EQUINE_SADDLE, 5) => Layer::Over,
        _ if within(HORSE_ARMOR, 7) || within(LLAMA_CARPET, 16) => Layer::Over,
        _ if within(HORSE_MARKINGS, 4) => Layer::Marking { baby: false },
        _ if within(HORSE_MARKINGS_BABY, 4) => Layer::Marking { baby: true },
        _ => {
            let baby = matches!(
                t,
                NAUTILUS_BABY
                    | RABBIT_TOAST_BABY
                    | RABBIT_EVIL_BABY
                    | CAMEL_BABY
                    | LAMB
                    | ZOMBIE_BABY
                    | HUSK_BABY
                    | DROWNED_BABY
                    | FROSTBITE_BABY
                    | DONKEY_BABY
                    | MULE_BABY
                    | SKELETON_HORSE_BABY
                    | ZOMBIE_HORSE_BABY
                    | PIGLIN_BABY
                    | ZOMBIFIED_PIGLIN_BABY
                    | HOGLIN_BABY
                    | ZOGLIN_BABY
                    | STRIDER_BABY
                    | STRIDER_COLD_BABY
                    | SULFUR_CUBE_INNER_SMALL
            ) || within(RABBIT_BABY, 6)
                || within(WOLF_BABY, 27)
                || within(PIG_BABY, 3)
                || within(CALF, 3)
                || within(FUNGAL_CALF, 2)
                || within(CHICK, 3)
                || within(HORSE_BABY, 7)
                || within(LLAMA_BABY, 4);
            Layer::Coat { baby }
        }
    }
}

/// The first of the coats a mob of `kind` or its baby is drawn with, which
/// has the size of them all; `None` for the baby of a kind that has none.
pub fn coat(kind: MobKind, baby: bool) -> Option<Tex> {
    use MobKind as K;
    let (adult, child) = match kind {
        K::Villager => (VILLAGER, Some(VILLAGER_BABY)),
        K::ZombieVillager => (ZOMBIE_VILLAGER, Some(ZOMBIE_VILLAGER_BABY)),
        K::WanderingTrader => (WANDERING_TRADER, None),
        K::Rabbit => (RABBIT, Some(RABBIT_BABY)),
        K::Nautilus => (NAUTILUS, Some(NAUTILUS_BABY)),
        K::ZombieNautilus => (ZOMBIE_NAUTILUS, None),
        K::Wolf => (WOLF, Some(WOLF_BABY)),
        K::Camel => (CAMEL, Some(CAMEL_BABY)),
        K::CamelHusk => (CAMEL_HUSK, None),
        K::Pig => (PIG, Some(PIG_BABY)),
        K::Creeper => (CREEPER, None),
        K::Spider => (SPIDER, None),
        K::CaveSpider => (CAVE_SPIDER, None),
        K::Cow => (COW, Some(CALF)),
        K::Mooshroom => (FUNGAL, Some(FUNGAL_CALF)),
        K::Chicken => (CHICKEN, Some(CHICK)),
        K::Sheep => (SHEEP, Some(LAMB)),
        K::Skeleton => (SKELETON, None),
        K::WitherSkeleton => (WITHER_SKELETON, None),
        K::Stray => (STRAY, None),
        K::Bogged => (BOGGED, None),
        K::Parched => (PARCHED, None),
        K::Zombie => (ZOMBIE, Some(ZOMBIE_BABY)),
        K::Giant => (ZOMBIE, None),
        K::Husk => (HUSK, Some(HUSK_BABY)),
        K::Drowned => (DROWNED, Some(DROWNED_BABY)),
        K::Frostbite => (FROSTBITE, Some(FROSTBITE_BABY)),
        K::Horse => (HORSE, Some(HORSE_BABY)),
        K::Donkey => (DONKEY, Some(DONKEY_BABY)),
        K::Mule => (MULE, Some(MULE_BABY)),
        K::SkeletonHorse => (SKELETON_HORSE, Some(SKELETON_HORSE_BABY)),
        K::ZombieHorse => (ZOMBIE_HORSE, Some(ZOMBIE_HORSE_BABY)),
        K::Llama | K::TraderLlama => (LLAMA, Some(LLAMA_BABY)),
        K::Enderman => (ENDERMAN, None),
        K::Endermite => (ENDERMITE, None),
        K::Blaze => (BLAZE, None),
        K::Ghast => (GHAST, None),
        K::MagmaCube => (MAGMA_CUBE, None),
        K::Piglin => (PIGLIN, Some(PIGLIN_BABY)),
        K::PiglinBrute => (PIGLIN_BRUTE, None),
        K::ZombifiedPiglin => (ZOMBIFIED_PIGLIN, Some(ZOMBIFIED_PIGLIN_BABY)),
        K::Hoglin => (HOGLIN, Some(HOGLIN_BABY)),
        K::Zoglin => (ZOGLIN, Some(ZOGLIN_BABY)),
        K::Strider => (STRIDER, Some(STRIDER_BABY)),
        K::IronGolem => (IRON_GOLEM, None),
        K::SnowGolem => (SNOW_GOLEM, None),
        K::CopperGolem => (COPPER_GOLEM, None),
        K::Witch => (WITCH, None),
        K::Pillager => (PILLAGER, None),
        K::Vindicator => (VINDICATOR, None),
        K::Evoker => (EVOKER, None),
        K::Illusioner => (ILLUSIONER, None),
        K::Vex => (VEX, None),
        K::Ravager => (RAVAGER, None),
        K::Slime => (SLIME, None),
        K::SulfurCube => (SULFUR_CUBE_INNER, Some(SULFUR_CUBE_INNER_SMALL)),
        K::Silverfish => (SILVERFISH, None),
        K::Phantom => (PHANTOM, None),
        K::Guardian => (GUARDIAN, None),
        K::ElderGuardian => (GUARDIAN_ELDER, None),
        K::Shulker => (SHULKER, None),
        K::Breeze => (BREEZE, None),
        K::Creaking => (CREAKING, None),
        K::Warden => (WARDEN, None),
        K::Wither => (WITHER, None),
        _ => land_air::coats(kind).or_else(|| water::coat_of(kind))?,
    };
    if baby { child } else { Some(adult) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entity::Mob;
    use crate::entity::model::pose;

    /// The table says what the models draw: every kind's adult and baby,
    /// posed, show coats of its size and nothing else but layers over them.
    #[test]
    fn the_table_names_the_coats_the_models_draw() {
        for kind in MobKind::ALL {
            for baby in [false, true] {
                let mut m = Mob::new(kind, glam::DVec3::ZERO, 0.0);
                m.baby = baby;
                if baby {
                    m.age = -24000;
                }
                if kind == MobKind::SulfurCube {
                    m.set_sulfur_size(if baby { 1 } else { 2 });
                }
                let worn: Vec<Tex> = pose(&m, 0.0, 1.0).iter().flat_map(|p| p.skin.textures()).collect();
                let coats: Vec<Tex> =
                    worn.iter().copied().filter(|&t| matches!(layer(t), Layer::Coat { .. })).collect();
                let Some(first) = coat(kind, baby) else {
                    // A kind with no baby may still draw its adult's when told
                    // to be one.
                    let ok = coats.is_empty() || baby && coats.iter().all(|&t| layer(t) == Layer::Coat { baby: false });
                    assert!(ok, "{kind:?} baby {baby} draws {coats:?}");
                    continue;
                };
                assert_eq!(layer(first), Layer::Coat { baby }, "{kind:?} baby {baby}");
                assert!(!coats.is_empty(), "{kind:?} baby {baby} draws no coat");
                for t in coats {
                    assert_eq!(layer(t), Layer::Coat { baby }, "{kind:?} baby {baby}: {}", java_path(t));
                    assert_eq!(size(t), size(first), "{kind:?} baby {baby}: {}", java_path(t));
                }
            }
        }
    }

    /// Java's own names agree with what each texture is taken for.
    #[test]
    fn layers_follow_javas_paths() {
        for t in 0..COUNT as Tex {
            let path = java_path(t);
            const OVER: [&str; 22] = [
                "equipment/",
                "/type/",
                "/profession",
                "/baby/",
                "collar",
                "eyes",
                "overlay",
                "_outer",
                "wool",
                "crackiness",
                "spark",
                "_wind",
                "warden/warden_",
                "wither_armor",
                "enderdragon/",
                "stinger",
                "projectiles/",
                "ropes",
                "trident/",
                "llama_spit",
                "fishing/",
                "experience/",
            ];
            // v1.14 Track 19: and what no mob wears.
            let over = standing::has(t) || OVER.iter().any(|s| path.contains(s));
            let baby = path.ends_with("_baby") || path.ends_with("_small") || path == "sniffer/snifflet";
            let want = if over {
                Layer::Over
            } else if path.contains("markings") || path.contains("_pattern_") {
                Layer::Marking { baby }
            } else {
                Layer::Coat { baby }
            };
            assert_eq!(layer(t), want, "{path}");
        }
    }
}
