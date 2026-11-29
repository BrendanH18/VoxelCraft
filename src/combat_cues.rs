//! v1.0 second gap round R3: the combat sound events Java 26.3 plays that
//! VoxelCraft stood in for with one hit sound or left silent: the six
//! `Player.attack` sounds (`entity.player.attack.*`), a shield's block and
//! break (`BlocksAttacks.blockSound` and `disableSound`, the shield's
//! `BREAK_SOUND`) and the equip sounds `LivingEntity.onEquipItem` plays
//! from an item's `Equippable.equipSound` (`ArmorMaterials`, horse and
//! nautilus armor, and `item.armor.equip_generic` for every other
//! equippable item). The game draws these as original procedural sounds
//! (`audio::combat` in the client).

use crate::item::{ArmorMaterial, Item};
use crate::knockback::AttackSound;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Cue {
    AttackKnockback,
    AttackStrong,
    AttackWeak,
    AttackCrit,
    AttackSweep,
    AttackNoDamage,
    ShieldBlock,
    ShieldBreak,
    EquipGeneric,
    EquipLeather,
    EquipCopper,
    EquipChain,
    EquipIron,
    EquipGold,
    EquipDiamond,
    EquipTurtle,
    EquipNetherite,
    EquipWolf,
    EquipNautilus,
    HorseArmor,
}

impl Cue {
    pub const ALL: [Cue; 20] = [
        Cue::AttackKnockback,
        Cue::AttackStrong,
        Cue::AttackWeak,
        Cue::AttackCrit,
        Cue::AttackSweep,
        Cue::AttackNoDamage,
        Cue::ShieldBlock,
        Cue::ShieldBreak,
        Cue::EquipGeneric,
        Cue::EquipLeather,
        Cue::EquipCopper,
        Cue::EquipChain,
        Cue::EquipIron,
        Cue::EquipGold,
        Cue::EquipDiamond,
        Cue::EquipTurtle,
        Cue::EquipNetherite,
        Cue::EquipWolf,
        Cue::EquipNautilus,
        Cue::HorseArmor,
    ];

    /// The Java sound event.
    pub fn event(self) -> &'static str {
        match self {
            Cue::AttackKnockback => "entity.player.attack.knockback",
            Cue::AttackStrong => "entity.player.attack.strong",
            Cue::AttackWeak => "entity.player.attack.weak",
            Cue::AttackCrit => "entity.player.attack.crit",
            Cue::AttackSweep => "entity.player.attack.sweep",
            Cue::AttackNoDamage => "entity.player.attack.nodamage",
            Cue::ShieldBlock => "item.shield.block",
            Cue::ShieldBreak => "item.shield.break",
            Cue::EquipGeneric => "item.armor.equip_generic",
            Cue::EquipLeather => "item.armor.equip_leather",
            Cue::EquipCopper => "item.armor.equip_copper",
            Cue::EquipChain => "item.armor.equip_chain",
            Cue::EquipIron => "item.armor.equip_iron",
            Cue::EquipGold => "item.armor.equip_gold",
            Cue::EquipDiamond => "item.armor.equip_diamond",
            Cue::EquipTurtle => "item.armor.equip_turtle",
            Cue::EquipNetherite => "item.armor.equip_netherite",
            Cue::EquipWolf => "item.armor.equip_wolf",
            Cue::EquipNautilus => "item.armor.equip_nautilus",
            Cue::HorseArmor => "entity.horse.armor",
        }
    }

    /// The volume Java plays it at: `playServerSideSound`'s 1 for the
    /// attack sounds, `BlocksAttacks.onBlocked`'s 1, `disable`'s and
    /// `breakItem`'s 0.8 for the shield breaking, `onEquipItem`'s 1.
    pub fn volume(self) -> f32 {
        if self == Cue::ShieldBreak { 0.8 } else { 1.0 }
    }

    /// The pitch range: 1 for the attack and equip sounds, `0.8 +
    /// nextFloat() * 0.4` for the shield's (`onBlocked`, `disable`,
    /// `breakItem`).
    pub fn pitch(self) -> (f32, f32) {
        if matches!(self, Cue::ShieldBlock | Cue::ShieldBreak) { (0.8, 1.2) } else { (1.0, 1.0) }
    }

    /// The cue of one of `Player.attack`'s sounds.
    pub fn attack(sound: AttackSound) -> Cue {
        match sound {
            AttackSound::Knockback => Cue::AttackKnockback,
            AttackSound::Strong => Cue::AttackStrong,
            AttackSound::Weak => Cue::AttackWeak,
            AttackSound::Crit => Cue::AttackCrit,
            AttackSound::Sweep => Cue::AttackSweep,
            AttackSound::NoDamage => Cue::AttackNoDamage,
        }
    }

    /// `Equippable.equipSound` of `item`, when it has one and isn't the
    /// elytra's (`item.armor.equip_elytra`, played as a flight cue):
    /// player armor by its `ArmorMaterials` sound, the turtle shell's, wolf
    /// armor's, horse armor's `entity.horse.armor`, nautilus armor's, and
    /// `item.armor.equip_generic` for the other items with an `EQUIPPABLE`
    /// component a player wears or holds in the off-hand (the shield's
    /// `equippableUnswappable(OFFHAND)`, carved pumpkins and heads).
    pub fn equip(item: Item) -> Option<Cue> {
        if let Some((_, material)) = item.as_armor() {
            return Some(match material {
                ArmorMaterial::Leather => Cue::EquipLeather,
                ArmorMaterial::Iron => Cue::EquipIron,
                ArmorMaterial::Gold => Cue::EquipGold,
                ArmorMaterial::Diamond => Cue::EquipDiamond,
                ArmorMaterial::Netherite => Cue::EquipNetherite,
                ArmorMaterial::Turtle => Cue::EquipTurtle,
                ArmorMaterial::Copper => Cue::EquipCopper,
                ArmorMaterial::Chainmail => Cue::EquipChain,
            });
        }
        if item == Item::WOLF_ARMOR {
            return Some(Cue::EquipWolf);
        }
        match crate::equipment::body_armor(item) {
            Some((crate::equipment::BodyArmor::Horse, _)) => return Some(Cue::HorseArmor),
            Some((crate::equipment::BodyArmor::Nautilus, _)) => return Some(Cue::EquipNautilus),
            None => {}
        }
        (item == Item::SHIELD || item.wear_slot().is_some() && item != crate::content::elytra::ELYTRA)
            .then_some(Cue::EquipGeneric)
    }
}
