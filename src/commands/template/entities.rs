//! Entity capture and placement share the command codecs. The template
//! owns the local position and orientation. A copy gets a fresh identity.

use glam::{DVec3, IVec3};

use super::{EntityInfo, Mirror, Rotation, Server, Target, TemplateCmd, transform};
use crate::commands::carts;
use crate::entity::custom::{Summoned, full_id};
use crate::entity::decor::Kind;
use crate::entity::minecart::CartKind;
use crate::entity::objects::Object;
use crate::entity::passing::Passing;
use crate::entity::targets::Key;
use crate::knockback::wrap_degrees;
use crate::nbt::{Compound, Tag};

pub(super) fn capture(server: &Server<'_>, level: usize, key: Key, origin: IVec3, pos: DVec3) -> Option<EntityInfo> {
    // Lightning and leash knots have no saved form. The world's boss
    // stays with its fight. Summoned wild dragons are ordinary objects.
    if matches!(key, Key::Dragon | Key::Passing(Passing::Bolt(_) | Passing::Knot(_))) {
        return None;
    }
    let all = &*server.levels[level].entities;
    let mut out = server.entity_data(Target::Entity(level, key));
    let block_pos = match key {
        Key::Decor(i) if matches!(all.decor[i].kind, Kind::Painting(_)) => all.decor[i].cell.wrapping_sub(origin),
        _ => pos.floor().as_ivec3(),
    };
    let id = match key {
        Key::Mob(i) => all.mobs[i].custom_id().map(str::to_owned),
        _ => None,
    }
    .unwrap_or_else(|| full_id(&all.target_type(key)));
    out.put("id", Tag::String(id));
    Some(EntityInfo { pos, block_pos, nbt: out })
}

/// HangingEntity.rotate changes the direction that mirror then uses.
/// Item frames number all six faces, paintings just the horizontal ones.
fn turn_facing(data: &mut Compound, cmd: &TemplateCmd, field: &str, faces: &[IVec3]) {
    let n = data.int(field).unwrap_or(0).rem_euclid(faces.len() as i32) as usize;
    let turned = transform(faces[n], Mirror::None, cmd.rotation);
    let facing = transform(turned, cmd.mirror, Rotation::None);
    if let Some(i) = faces.iter().position(|&f| f == facing) {
        data.put(field, Tag::Byte(i as i8));
    }
}

impl Server<'_> {
    /// StructureTemplate.placeEntities after computing the new position
    /// and block_pos, also used by jigsaw pieces on uneven ground.
    pub(super) fn put_template_entity(&mut self, level: usize, at: DVec3, nbt: &Compound, cmd: &TemplateCmd) {
        let Some(id) = nbt.string("id") else { return };
        if self.summonable_at(level, at).is_err() {
            return;
        }
        let mut data = nbt.clone();
        data.remove("Pos");
        data.remove("UUID");
        data.remove("id");

        let [yaw, pitch] = data.vec2("Rotation").unwrap_or_default();
        let wrapped = wrap_degrees(yaw);
        let turned = wrapped + [0.0, 90.0, 180.0, 270.0][cmd.rotation.turns()];
        let mirrored = match cmd.mirror {
            Mirror::FrontBack => -wrapped,
            Mirror::LeftRight => 180.0 - wrapped,
            Mirror::None => wrapped,
        };
        data.put("Rotation", Tag::floats(&[turned + mirrored - yaw, pitch]));

        if let Some(kind) = crate::entity::display::Kind::from_id(id) {
            let all = &mut *self.levels[level].entities;
            let i = all.displays.len();
            all.spawn_display(kind, at);
            // Install the saved pose immediately, even for interpolated text.
            self.apply_display(level, i, &data, true);
        } else if let Some(mob) = Summoned::from_id(id) {
            let _ = self.summon_at(level, at, Some(mob), Some(&data));
        } else {
            let id = crate::datapack::bare(id);
            let Some(kind) = carts::from_id(id).map(Object::Vehicle).or_else(|| Object::from_id(id)) else { return };
            match kind {
                Object::Decor(Kind::Frame { .. }) => turn_facing(
                    &mut data,
                    cmd,
                    "Facing",
                    &[IVec3::NEG_Y, IVec3::Y, IVec3::NEG_Z, IVec3::Z, IVec3::NEG_X, IVec3::X],
                ),
                Object::Decor(Kind::Painting(_)) => {
                    turn_facing(&mut data, cmd, "facing", &[IVec3::Z, IVec3::NEG_X, IVec3::NEG_Z, IVec3::X])
                }
                Object::Vehicle(CartKind::Spawner) if crate::commands::spawner_nbt::wanted(&data).is_err() => return,
                _ => {}
            }
            let _ = self.summon_object_at(level, kind, at, Some(&data));
        }
    }
}
