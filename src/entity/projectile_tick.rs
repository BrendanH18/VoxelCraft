use super::{Ctx, EntityEvent, Mob, Rng};

/// What a projectile's tick reads and changes, built once per tick by the
/// entity update and handed to each projectile's `update`.
pub(super) struct ProjectileTick<'a, W: ?Sized> {
    pub(super) dt: f64,
    pub(super) world: &'a W,
    pub(super) ctx: &'a Ctx,
    pub(super) mobs: &'a mut [Mob],
    pub(super) boss: &'a super::dragon::Boxes,
    pub(super) rng: &'a mut Rng,
    pub(super) events: &'a mut Vec<EntityEvent>,
    pub(super) pvp: bool,
    pub(super) thundering: bool,
}

#[cfg(test)]
impl<'a, W: ?Sized> ProjectileTick<'a, W> {
    /// A 0.05 s tick with PvP and thunder off.
    pub(super) fn at(
        world: &'a W,
        ctx: &'a Ctx,
        mobs: &'a mut [Mob],
        boss: &'a super::dragon::Boxes,
        rng: &'a mut Rng,
        events: &'a mut Vec<EntityEvent>,
    ) -> Self {
        Self { dt: 0.05, world, ctx, mobs, boss, rng, events, pvp: false, thundering: false }
    }
}
