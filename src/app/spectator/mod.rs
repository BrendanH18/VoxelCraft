//! v1.14 Track 9: what a spectator's own screen does (Java 26.4.1's
//! `SpectatorGui` and `Camera.entity`); the rules are in
//! [`voxelcraft::spectating`].

use super::Game;
use voxelcraft::entity::MobKind;
use voxelcraft::entity::targets::Key;

/// `GameRenderer.checkEntityPostEffect`: how some mobs see.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in crate::app) enum Effect {
    Creeper,
    Spider,
    Invert,
}

impl Effect {
    fn of(kind: MobKind) -> Option<Self> {
        match kind {
            MobKind::Creeper => Some(Self::Creeper),
            MobKind::Spider | MobKind::CaveSpider => Some(Self::Spider),
            MobKind::Enderman => Some(Self::Invert),
            _ => None,
        }
    }

    /// The post effect's id.
    pub fn id(self) -> &'static str {
        match self {
            Self::Creeper => "minecraft:creeper",
            Self::Spider => "minecraft:spider",
            Self::Invert => "minecraft:invert",
        }
    }
}

impl Game {
    /// `Minecraft.getCameraEntity`, if it isn't the player or another one.
    pub(in crate::app) fn camera_entity(&self) -> Option<Key> {
        self.session.camera?.key(&self.mobs.entities)
    }

    /// The effect over the world now: in first person, through such a mob's
    /// eyes.
    pub(in crate::app) fn spectator_effect(&self) -> Option<Effect> {
        let Key::Mob(i) = self.camera_entity().filter(|_| self.camera.first_person())? else { return None };
        Effect::of(self.mobs.entities.mobs[i].kind)
    }
}
