//! Map entities in the world view. The block model starts at its corner,
//! the item at its centre and the text one font pixel from bottom centre.
//! All three share the billboard frame and interpolated transformation.

use glam::{Mat4, Vec3};

use super::flying::Scene;
use super::{EntityMesh, HeldItemModel, Overlay, PlacedBlock, PoseVisibility, labels};
use crate::content::item_display::{self, Context};
#[cfg(feature = "client")]
use crate::entity::display::{Appearance, Lettering};
use crate::entity::display::{Billboard, DisplayEntity, Picture};
use crate::entity::targets::Key;
use crate::entity::{Entities, shadow};
use crate::resource_pack::models::{DisplayContext, Holder, View, enter};
use crate::world::block::Block;

#[derive(Clone, Copy)]
pub(super) enum Model {
    Block(usize),
    Item(usize),
}

impl Entities {
    /// F3's drawn and client counts. A marker stays on the server even
    /// in a local world. Keep the benchmark's mob-only counter separate.
    pub fn debug_entity_counts(&self) -> (usize, usize) {
        let markers = self.displays.iter().filter(|e| e.kind() == crate::entity::display::Kind::Marker).count();
        (self.rendered + self.mesh.drawn_displays, self.targets().count() - markers)
    }

    /// Accessibility's text background opacity and this player's picked
    /// interaction. The caller supplies 0.25 with chat-only backgrounds.
    pub fn set_display_view(&mut self, opacity: f32, pointed: Option<usize>) {
        self.mesh.display_background = Some(opacity.clamp(0.0, 1.0));
        self.mesh.pointed_interaction = pointed;
    }

    /// The active level's time, compass spawn and lost-needle wobble.
    pub fn set_display_dial(&mut self, dial: crate::item::Dial) {
        self.mesh.display_dial = dial;
    }
}

fn orientation(mode: Billboard, [yaw, pitch]: [f64; 2], forward: Vec3) -> Mat4 {
    // The facing of a display that looks back along the camera axis.
    let y = match mode {
        Billboard::Center | Billboard::Vertical => (-forward.x).atan2(-forward.z),
        _ => -yaw.to_radians() as f32,
    };
    let x = match mode {
        Billboard::Center | Billboard::Horizontal => forward.y.clamp(-1., 1.).asin(),
        _ => pitch.to_radians() as f32,
    };
    Mat4::from_rotation_y(y) * Mat4::from_rotation_x(x)
}

fn item_transform(context: DisplayContext, stack: &crate::inventory::Stack) -> Mat4 {
    use DisplayContext as C;
    let center = Mat4::from_translation(Vec3::splat(-0.5));
    let pair = match context {
        C::None => return center,
        C::Head => return super::worn_head::display(stack).matrix() * center,
        C::Fixed => Context::Fixed,
        C::Gui => Context::Gui,
        C::Ground => Context::Ground,
        C::OnShelf => Context::OnShelf,
        C::FirstPersonRightHand | C::FirstPersonLeftHand => Context::FirstPersonRightHand,
        C::ThirdPersonRightHand | C::ThirdPersonLeftHand => Context::ThirdPersonRightHand,
    };
    let model = match pair {
        Context::FirstPersonRightHand | Context::ThirdPersonRightHand => item_display::held(stack),
        _ => item_display::drawn(stack),
    };
    if context.left_hand() {
        // A resource pack has already selected the left-side transform
        // into the active hand slot in this view.
        let mut left = if crate::resource_pack::models::item_kind(stack) == crate::resource_pack::models::Kind::Own {
            item_display::left_hand(&model, pair)
        } else {
            model.transform(pair)
        };
        left.translation[0] *= -1.;
        left.rotation[1] *= -1.;
        left.rotation[2] *= -1.;
        left.matrix() * center
    } else {
        pair.matrix(&model)
    }
}

pub(in crate::entity) fn build(
    entities: &[DisplayEntity],
    watched: Option<Key>,
    scene: &Scene<'_>,
    out: &mut EntityMesh,
) {
    #[cfg(feature = "client")]
    let mut text_passes: [Vec<_>; 2] = Default::default();
    for (i, entity) in entities.iter().enumerate() {
        if watched == Some(Key::Display(i)) || !scene.view.tracked(entity.pos, 10) {
            continue;
        }
        let mut label = |rel: Vec3, height: f32, light: [u8; 2]| {
            if !out.names_hidden
                && rel.length_squared() < 64. * 64.
                && let Some(name) = &entity.name
                && (entity.name_visible() || out.pointed_interaction == Some(i))
            {
                let tag = labels::Tag {
                    light: light.map(|v| f32::from(v) / 255.),
                    background: out.display_background.unwrap_or(0.25),
                    ..Default::default()
                };
                let at = rel + Vec3::Y * (height + labels::LIFT);
                tag.draw(name, at, scene.sight.forward, [255; 3], out);
                if entity.interaction().is_some() {
                    out.drawn_displays += 1;
                }
            }
        };
        let Some(d) = entity.display() else {
            if let Some(box_) = entity.interaction()
                && entity.name.is_some()
            {
                let rel = entity.pos - scene.camera;
                let size = f64::from((box_.width.abs() * 2. + box_.height.abs()) / 3.);
                if scene.view.renders(rel, size) {
                    label(rel.as_vec3(), box_.height, scene.sight.light_at(entity.pos));
                }
            }
            continue;
        };
        if d.view_range == 0. {
            continue;
        }
        let (pos, angles) = entity.location(scene.alpha);
        let far = pos - scene.camera;
        if !scene.view.renders(far, f64::from(d.view_range)) {
            continue;
        }
        let rel = far.as_vec3();
        // Either zero dimension disables frustum culling. The picture
        // may be translated far away from this entity's position.
        if d.width != 0.
            && d.height != 0.
            && let Some(visible) = scene.sight.visible
        {
            // EntityRenderer inflates the interpolated culling box by
            // half a block before testing the frustum.
            let span = Vec3::new(d.width.abs() * 0.5, 0., d.width.abs() * 0.5) + Vec3::splat(0.5);
            let other = rel + Vec3::Y * d.height;
            if visible(rel.min(other) - span, rel.max(other) + span) == PoseVisibility::Culled {
                continue;
            }
        }
        let appearance = d.at(scene.alpha);
        let pose = Mat4::from_translation(rel)
            * orientation(d.billboard, angles, scene.sight.forward)
            * appearance.transformation.matrix();
        if !pose.is_finite() {
            continue;
        }
        let light = d.brightness.map_or_else(|| scene.sight.light_at(pos), |levels| levels.map(|v| v * 17));
        label(rel, 0., light);
        out.drawn_displays += 1;
        let [sky_light, block_light] = light.map(|v| f32::from(v) / 255.);
        if appearance.shadow_radius > 0.
            && appearance.shadow_strength > 0.
            && far.length_squared() < shadow::FADE_DISTANCE_SQ
        {
            out.display_shadows.push(shadow::Caster {
                pos,
                radius: appearance.shadow_radius.min(shadow::MAX_RADIUS),
                strength: appearance.shadow_strength,
            });
        }
        let model = match &d.picture {
            Picture::Block(Block::AIR) | Picture::Item(None, _) => continue,
            Picture::Block(block) => {
                out.push_block(PlacedBlock {
                    block: *block,
                    transform: pose,
                    sky_light,
                    block_light,
                    overlay: Overlay::None,
                });
                Model::Block(out.blocks.len() - 1)
            }
            Picture::Item(Some(stack), context) => {
                // ItemDisplayRenderer uses the entity for compass and clock
                // properties, independently of its billboard transform.
                let yaw = (entity.rotation[0] as f32 + 90.).to_radians();
                let owner = out.display_dial.on_entity(entity.pos, yaw);
                let view = View::new(*context, Holder::Thing).of("item_display").at(owner);
                let _view = enter(view);
                let local = item_transform(*context, stack);
                out.push_held(HeldItemModel {
                    stack: *stack,
                    transform: pose * Mat4::from_rotation_y(std::f32::consts::PI) * local,
                    sky_light,
                    block_light,
                    block: None,
                    icon: stack.item.dial_layer(owner.for_stack(stack)),
                    tint: None,
                    view,
                });
                Model::Item(out.held.len() - 1)
            }
            Picture::Text(_text) => {
                #[cfg(feature = "client")]
                if let Some(plane) = text_plane(_text, appearance, pose, light, scene.sight, out.display_background) {
                    let pass = &mut text_passes[usize::from(!_text.see_through)];
                    pass.push(plane);
                    // Even a single plate costs a quad. Bound the sort
                    // storage on enormous maps, retaining the near half
                    // each time the candidate list fills up.
                    if pass.len() == 2 * MAX_TEXT_QUADS {
                        pass.sort_by(back_to_front);
                        pass.drain(..MAX_TEXT_QUADS);
                    }
                }
                continue;
            }
        };
        if entity.glowing {
            let color = match d.glow_color_override {
                -1 => out.outline_of(entity.uuid),
                c => [(c >> 16) as u8, (c >> 8) as u8, c as u8],
            };
            out.display_outlines.push((model, color));
        }
    }
    #[cfg(feature = "client")]
    for (mut planes, vertices) in text_passes.into_iter().zip(&mut out.names) {
        // Neither name pass writes depth. Spend its budget nearest first,
        // then reverse the order of whole labels for alpha blending. The
        // two reversals preserve each plate, shadow, ink and triangle, and
        // leave pre-existing name tags alone. Equal depths keep draw order.
        planes.sort_by(back_to_front);
        let reorder = planes.len() > 1;
        let start = vertices.len();
        let mut ink = Vec::new();
        for plane in planes.into_iter().rev() {
            if vertices.len() >= 6 * MAX_TEXT_QUADS {
                break;
            }
            let first = vertices.len();
            lettering(plane, vertices, &mut ink);
            if reorder {
                vertices[first..].reverse();
            }
        }
        if reorder {
            vertices[start..].reverse();
        }
    }
}

#[cfg(feature = "client")]
const MAX_TEXT_QUADS: usize = 65_536;

#[cfg(feature = "client")]
struct TextPlane<'a> {
    text: &'a Lettering,
    pose: Mat4,
    light: [u8; 2],
    background: [u8; 4],
    opacity: u8,
    depth: f32,
    width: f32,
    height: f32,
}

#[cfg(feature = "client")]
fn back_to_front(a: &TextPlane<'_>, b: &TextPlane<'_>) -> std::cmp::Ordering {
    b.depth.total_cmp(&a.depth)
}

#[cfg(feature = "client")]
fn text_plane<'a>(
    text: &'a Lettering,
    appearance: Appearance,
    pose: Mat4,
    light: [u8; 2],
    sight: super::MobView<'_>,
    default_background: Option<f32>,
) -> Option<TextPlane<'a>> {
    // Both name pipelines cull back faces. Don't let a reversed or
    // collapsed plane spend the budget before a visible one.
    let normal = pose.x_axis.truncate().cross(pose.y_axis.truncate());
    if normal.dot(pose.w_axis.truncate()) >= 0. {
        return None;
    }
    let [mut a, r, g, b] = if text.default_background {
        [(default_background.unwrap_or(0.25) * 255.) as u8, 0, 0, 0]
    } else {
        appearance.background.to_be_bytes()
    };
    if [r, g, b] == [0; 3] {
        a = labels::plate_alpha(f32::from(a) / 255.);
    }
    let opacity = labels::text_alpha(f32::from(appearance.text_opacity as u8) / 255.);
    if a == 0 && opacity == 0 {
        return None;
    }
    let lines = text.lines();
    let width = lines.iter().map(|l| l.1).max()? as f32;
    let height = (lines.len() * 10 - 1) as f32;
    // The half turn and the negative scale in DisplayRenderer cancel
    // along X and Z. Down the page is negative world Y.
    let pose = pose
        * Mat4::from_scale(Vec3::new(1., -1., 1.) * labels::PIXEL)
        * Mat4::from_translation(Vec3::new(1. - width * 0.5, -height, 0.));
    // Sort by the plate's camera-space depth, including the billboard
    // and the animated transform. Even an entity with no culling box
    // can have its entire label outside the view. Leave room for ink
    // overhang, italics and the one-pixel shadow.
    let center = pose.transform_point3(Vec3::new(width - 1., height - 1., 0.) * 0.5);
    let depth = center.dot(sight.forward);
    let padding = (crate::font::SHADOW_OFFSET - crate::font::TOP) as f32;
    let span = pose.x_axis.truncate().abs() * (width * 0.5 + padding)
        + pose.y_axis.truncate().abs() * (height * 0.5 + padding);
    if !depth.is_finite()
        || !span.is_finite()
        || sight.visible.map_or_else(
            || depth + span.dot(sight.forward.abs()) <= 0.,
            |visible| visible(center - span, center + span) != PoseVisibility::Camera,
        )
    {
        return None;
    }
    Some(TextPlane { text, pose, light, background: [r, g, b, a], opacity, depth, width, height })
}

#[cfg(feature = "client")]
fn lettering(plane: TextPlane<'_>, vertices: &mut Vec<super::EntityVertex>, ink: &mut Vec<crate::font::Ink>) {
    use crate::entity::display::Alignment;
    use crate::font::{obfuscated_pick, styled_ink};
    let TextPlane { text, pose, light: [sky, block], background, opacity, width, height, .. } = plane;
    let room = MAX_TEXT_QUADS - vertices.len() / 6;
    let at = |x, y| pose.transform_point3(Vec3::new(x, y, 0.)).to_array();
    let mut quad = |p: [[f32; 3]; 4], color: [u8; 4]| {
        if color[3] == 0 {
            return true;
        }
        for i in [0, 3, 2, 0, 2, 1] {
            vertices.push(super::EntityVertex {
                pos: p[i],
                uv: [0.; 2],
                color,
                light: [sky, 255, 0, 0],
                torch: [block, labels::MATERIAL, 0, 0],
            });
        }
        vertices.len() < 6 * MAX_TEXT_QUADS
    };
    if !quad([at(-1., -1.), at(width, -1.), at(width, height), at(-1., height)], background) || opacity == 0 {
        return;
    }
    for (index, (line, advance)) in text.lines().iter().enumerate() {
        let gap = width - *advance as f32;
        let start = match text.alignment {
            Alignment::Left => 0.,
            Alignment::Center => gap * 0.5,
            Alignment::Right => gap,
        };
        let top = (index * 10) as f32;
        // Cache this line's ink once so the shadow of an obfuscated
        // character belongs to the very glyph that is drawn over it.
        ink.clear();
        styled_ink(line, obfuscated_pick, |rect| {
            if ink.len() < room {
                ink.push(rect);
            }
        });
        for shadow in [true, false].into_iter().filter(|&s| !s || text.shadow) {
            let offset = if shadow { 1. } else { 0. };
            for rect in ink.iter() {
                let color = rect.color.unwrap_or(0xffffff);
                let [_, r, g, b] = color.to_be_bytes();
                let rgb = [r, g, b].map(|v| if shadow { v / 4 } else { v });
                let x = start + rect.x + offset;
                let y = top + rect.y + offset;
                if !quad(
                    [
                        at(x + rect.top_shift, y),
                        at(x + rect.top_shift + rect.w, y),
                        at(x + rect.bottom_shift + rect.w, y + rect.h),
                        at(x + rect.bottom_shift, y + rect.h),
                    ],
                    [rgb[0], rgb[1], rgb[2], opacity],
                ) {
                    return;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entity::display::Kind;
    use crate::entity::draw_distance::DrawDistance;
    use crate::entity::model::MobView;
    use crate::nbt::{self, Tag};
    use glam::DVec3;

    fn add(e: &mut Entities, kind: Kind, pos: DVec3, data: &str) -> Key {
        let key = e.spawn_display(kind, pos);
        let Tag::Compound(data) = nbt::parse(data).unwrap() else { panic!() };
        e.displays.last_mut().unwrap().apply(&data, None, true);
        key
    }

    #[test]
    fn displayed_dials_use_the_items_level_and_facing_even_on_a_billboard() {
        use crate::item::{Dial, Item};
        let mut e = Entities::new(31);
        let pos = DVec3::new(4.5, 65., 8.5);
        for name in ["compass", "recovery_compass", "clock"] {
            add(&mut e, Kind::Item, pos, &format!(r#"{{item:{{id:"minecraft:{name}"}},billboard:"center"}}"#));
        }
        e.displays[0].rotation = [-90., 0.];
        let dial = Dial {
            spawn_x: 17.5,
            spawn_z: 8.5,
            day_time: 0.5,
            spin: 0.25,
            death: Some((glam::IVec3::new(17, 65, 8), Default::default())),
            ..Default::default()
        };
        e.set_display_dial(dial);
        let owner = dial.on_entity(pos, 0.);
        assert_eq!(owner.compass_frame(), 0);
        assert_eq!(owner.recovery_frame(), 8);
        for forward in [Vec3::X, Vec3::NEG_Z] {
            let camera = pos - forward.as_dvec3() * 4.;
            let mesh = e.mesh(&Default::default(), camera, forward, 64., 0., 1.);
            let [compass, recovery, clock] = mesh.held_items() else { panic!() };
            let packed = compass.view.dial.unwrap();
            assert_eq!((packed.x, packed.z, packed.yaw), (pos.x, pos.z, 0.));
            assert!(recovery.view.dial.unwrap().death.is_none());
            assert_eq!(compass.icon, Item::COMPASS.dial_layer(owner));
            assert_eq!(recovery.icon, Item::RECOVERY_COMPASS.dial_layer(owner));
            assert_eq!(clock.icon, Item::CLOCK.dial_layer(owner));
        }
    }

    #[test]
    fn head_and_hand_contexts_use_their_own_transform_about_the_center() {
        let apple = crate::inventory::Stack::new(crate::item::Item::APPLE, 1);
        let core = Vec3::splat(0.5);
        let at = |context| item_transform(context, &apple).transform_point3(core);
        assert_eq!(at(DisplayContext::None), Vec3::ZERO);
        assert!(at(DisplayContext::Head).abs_diff_eq(Vec3::new(0., 13., 7.) / 16., 1e-6));
        let left = at(DisplayContext::FirstPersonLeftHand);
        let right = at(DisplayContext::FirstPersonRightHand);
        assert!(right.x > 0. && left.abs_diff_eq(right * Vec3::new(-1., 1., 1.), 1e-6));
        for context in DisplayContext::ALL {
            assert!(item_transform(context, &apple).is_finite(), "{context:?}");
        }
    }

    #[test]
    fn poses_are_camera_relative_and_model_outlines_follow_the_resolved_order() {
        let camera = DVec3::new(15_000_000., 71., -4.);
        let rel = DVec3::new(0.25, 1., -4.);
        let mut e = Entities::new(2);
        add(
            &mut e,
            Kind::Block,
            camera + rel,
            r#"{block_state:"minecraft:glowstone",brightness:{sky:6,block:12},Glowing:true,glow_color_override:1193046,shadow_radius:0.5f,shadow_strength:0.8f,transformation:[2f,0f,0f,1f,0f,1f,0f,0f,0f,0f,1f,0f,0f,0f,0f,1f]}"#,
        );
        add(&mut e, Kind::Item, camera + rel, r#"{item:{id:"minecraft:diamond"},Glowing:true,billboard:"center"}"#);
        add(&mut e, Kind::Item, camera + rel, r#"{item:{id:"minecraft:apple"},item_display:"ground"}"#);
        add(&mut e, Kind::Marker, camera + rel, "{CustomName:Hidden,CustomNameVisible:true}");
        add(&mut e, Kind::Interaction, camera + rel, "{width:5f,height:5f}");
        e.set_outline_colors(vec![(e.displays[1].uuid, [1, 2, 3])]);
        let sight = MobView { forward: Vec3::NEG_Z, visible: None, light: Some(&|_| [119, 34]) };
        let mesh = e.mesh(&Default::default(), camera, sight, 64., 0., 0.5);
        assert_eq!((mesh.placed_blocks().len(), mesh.held_items().len()), (1, 2));
        let b = mesh.placed_blocks()[0];
        assert_eq!(b.block, Block::GLOWSTONE);
        assert_eq!((b.sky_light, b.block_light), (6. / 15., 12. / 15.));
        assert_eq!(b.transform.transform_point3(Vec3::ZERO), rel.as_vec3() + Vec3::X);
        assert_eq!(b.transform.transform_point3(Vec3::X), rel.as_vec3() + 3. * Vec3::X);
        let [item, ground] = mesh.held_items() else { panic!() };
        assert_eq!(item.stack.item, crate::item::Item::DIAMOND);
        assert_eq!(item.view.entity, Some("item_display"));
        assert_eq!((item.sky_light, item.block_light), (7. / 15., 2. / 15.));
        assert!(item.transform.transform_point3(Vec3::splat(0.5)).abs_diff_eq(rel.as_vec3(), 1e-5));
        assert_eq!(ground.view.context, DisplayContext::Ground);
        assert!(ground.transform.transform_point3(Vec3::splat(0.5)).abs_diff_eq(rel.as_vec3() + Vec3::Y * 0.125, 1e-5));
        assert_eq!(mesh.outlined_models().collect::<Vec<_>>(), [(2, [0x12, 0x34, 0x56]), (0, [1, 2, 3])]);
        assert_eq!(mesh.display_shadows, [shadow::Caster { pos: camera + rel, radius: 0.5, strength: 0.8 }]);
        assert!(mesh.names().iter().all(Vec::is_empty));
        assert_eq!(e.debug_entity_counts(), (3, 4));
        e.displays.clear();
        let gone = e.mesh(&Default::default(), camera, sight, 64., 0., 1.);
        assert_eq!(gone.outlined_models().count(), 0);
        assert!(gone.display_shadows.is_empty() && gone.held_items().is_empty() && gone.placed_blocks().is_empty());
    }

    #[test]
    fn billboard_axes_have_independent_camera_and_entity_rotations() {
        let forward = Vec3::new(0.6, -0.8, 0.);
        let at = |mode| orientation(mode, [30., 15.], forward);
        let entity_y = Mat4::from_rotation_y(-30f32.to_radians());
        let entity_x = Mat4::from_rotation_x(15f32.to_radians());
        let camera_y = Mat4::from_rotation_y(-std::f32::consts::FRAC_PI_2);
        let camera_x = Mat4::from_rotation_x((-0.8f32).asin());
        assert!(at(Billboard::Fixed).abs_diff_eq(entity_y * entity_x, 1e-6));
        assert!(at(Billboard::Horizontal).abs_diff_eq(entity_y * camera_x, 1e-6));
        assert!(at(Billboard::Vertical).abs_diff_eq(camera_y * entity_x, 1e-6));
        assert!(at(Billboard::Center).transform_vector3(Vec3::Z).abs_diff_eq(-forward, 1e-6));
    }

    #[test]
    fn culling_box_is_opt_in_and_independent_of_the_interaction_box_and_range() {
        let mut e = Entities::new(1);
        let pos = DVec3::new(0., 0., -5.);
        let shown = add(&mut e, Kind::Block, pos, r#"{block_state:"stone",width:3f}"#);
        add(&mut e, Kind::Block, pos, r#"{block_state:"stone",width:3f,height:1.5f}"#);
        add(&mut e, Kind::Block, pos, r#"{block_state:"stone",view_range:0f}"#);
        add(&mut e, Kind::Block, pos * 15., r#"{block_state:"stone",view_range:0.1f}"#);
        add(&mut e, Kind::Block, pos * 40., r#"{block_state:"stone",view_range:50f}"#);
        let classify = |lo, hi| {
            assert_eq!(lo, Vec3::new(-2., -0.5, -7.));
            assert_eq!(hi, Vec3::new(2., 2., -3.));
            PoseVisibility::Culled
        };
        let sight = MobView { forward: Vec3::NEG_Z, visible: Some(&classify), light: None };
        let scene = Scene {
            camera: DVec3::ZERO,
            sight,
            view: DrawDistance::new(DVec3::ZERO, 10, 512., 512.),
            time: 0.,
            alpha: 0.,
        };
        let mut mesh = EntityMesh::default();
        build(&e.displays, None, &scene, &mut mesh);
        assert_eq!(mesh.placed_blocks().len(), 1);
        assert_eq!(e.target_placement(shown).unwrap().aabb, (pos, pos));
        mesh.clear();
        build(&e.displays, Some(shown), &scene, &mut mesh);
        assert!(mesh.placed_blocks().is_empty());
    }

    #[cfg(feature = "client")]
    #[test]
    fn only_a_visible_or_pointed_at_interaction_has_a_nameplate() {
        let mut e = Entities::new(1);
        let pos = DVec3::new(0., 0., -2.);
        add(&mut e, Kind::Interaction, pos, "{CustomName:Door,height:2f}");
        add(&mut e, Kind::Marker, pos, "{CustomName:Secret,CustomNameVisible:true}");
        let view = Default::default();
        let mesh = e.mesh(&view, DVec3::ZERO, Vec3::NEG_Z, 64., 0., 0.);
        assert!(mesh.names().iter().all(Vec::is_empty));
        assert_eq!(e.debug_entity_counts(), (0, 1));
        e.set_display_view(0.25, Some(0));
        let mesh = e.mesh(&view, DVec3::ZERO, Vec3::NEG_Z, 64., 0., 0.);
        assert!(!mesh.names()[1].is_empty());
        assert!(mesh.names().iter().flatten().all(|v| v.pos[1] > 2.));
        assert_eq!(e.debug_entity_counts(), (1, 1));
        e.set_display_view(0.25, None);
        add(&mut e, Kind::Interaction, pos, "{CustomName:Switch,CustomNameVisible:true}");
        let mesh = e.mesh(&view, DVec3::ZERO, Vec3::NEG_Z, 64., 0., 0.);
        assert!(!mesh.names()[1].is_empty());
        assert!(mesh.names().iter().flatten().all(|v| v.pos[1] < 2.));
    }

    #[cfg(feature = "client")]
    #[test]
    fn text_passes_draw_transformed_labels_back_to_front_from_each_camera() {
        let mut e = Entities::new(1);
        let camera = DVec3::new(15_000_000., 71., -4.);
        for through in [false, true] {
            for (z, shift) in [(-2., 0.), (-4., 0.), (-9., 6.)] {
                let data = format!(
                    r#"{{text:"A",billboard:"center",background:-65536,shadow:true,see_through:{through},transformation:[1f,0f,0f,0f,0f,1f,0f,0f,0f,0f,1f,{shift}f,0f,0f,0f,1f]}}"#
                );
                add(&mut e, Kind::Text, camera + DVec3::Z * z, &data);
            }
        }
        for (eye, forward, depths) in
            [(camera, Vec3::NEG_Z, [-4., -3., -2.]), (camera - DVec3::Z * 20., Vec3::Z, [18., 16., 5.])]
        {
            let mesh = e.mesh(&Default::default(), eye, forward, 64., 0., 0.);
            for pass in mesh.names() {
                let mut groups = pass.chunk_by(|a, b| (a.pos[2] - b.pos[2]).abs() < 1e-5);
                for z in depths {
                    let group = groups.next().unwrap();
                    assert!(group.iter().all(|v| (v.pos[2] - z).abs() < 1e-5));
                    assert!(group[..6].iter().all(|v| v.color == [255, 0, 0, 255]));
                    let (shadow, ink) = group[6..].split_at((group.len() - 6) / 2);
                    assert!(!ink.is_empty());
                    assert!(shadow.iter().all(|v| v.color == [63, 63, 63, 255]));
                    assert!(ink.iter().all(|v| v.color == [255; 4]));
                    for tri in group.as_chunks::<3>().0 {
                        let [a, b, c] = [0, 1, 2].map(|i| Vec3::from_array(tri[i].pos));
                        assert!((b - a).cross(c - a).dot(forward) < 0., "triangle still faces this camera");
                    }
                }
                assert!(groups.next().is_none());
            }
        }
    }

    #[cfg(feature = "client")]
    #[test]
    fn projected_plate_centers_sort_tilted_and_off_axis_text_without_moving_other_names() {
        let mut e = Entities::new(1);
        // The first label's base is furthest away. Tilting it towards
        // the camera puts its center closer than either other label.
        add(
            &mut e,
            Kind::Text,
            DVec3::NEG_Z * 6.,
            r#"{text:"A",text_opacity:0b,background:-16776961,Rotation:[0f,45f],transformation:[1f,0f,0f,0f,0f,32f,0f,0f,0f,0f,1f,0f,0f,0f,0f,1f]}"#,
        );
        add(
            &mut e,
            Kind::Text,
            DVec3::new(6., 0., -4.),
            r#"{text:"A",text_opacity:0b,background:-16711936,transformation:[100f,0f,0f,0f,0f,1f,0f,0f,0f,0f,1f,0f,0f,0f,0f,1f]}"#,
        );
        add(&mut e, Kind::Text, DVec3::NEG_Z * 5., r#"{text:"A",text_opacity:0b,background:-65536}"#);
        add(&mut e, Kind::Text, DVec3::Z, r#"{text:"Behind the camera"}"#);
        add(&mut e, Kind::Interaction, DVec3::NEG_Z, "{CustomName:Box,CustomNameVisible:true}");
        let mesh = e.mesh(&Default::default(), DVec3::ZERO, Vec3::NEG_Z, 64., 0., 0.);
        let pass = &mesh.names()[1];
        assert_eq!(pass.len(), 4 * 6);
        assert!(pass[..6].iter().all(|v| v.pos[2] == -1.));
        let colors: Vec<_> = pass[6..].as_chunks::<6>().0.iter().map(|quad| quad[0].color).collect();
        assert_eq!(colors, [[255, 0, 0, 255], [0, 255, 0, 255], [0, 0, 255, 255]]);
    }

    #[cfg(feature = "client")]
    #[test]
    fn a_far_wall_of_text_cannot_spend_the_near_labels_quad_budget() {
        let mut e = Entities::new(1);
        let wall = format!(r#"{{text:"{}",shadow:true}}"#, "W".repeat(2048));
        for z in [8., 7., 6.] {
            add(&mut e, Kind::Text, DVec3::NEG_Z * z, &wall);
        }
        let back = format!(r#"{{text:"{}",shadow:true,Rotation:[180f,0f]}}"#, "W".repeat(2048));
        add(&mut e, Kind::Text, DVec3::NEG_Z, &back);
        add(&mut e, Kind::Text, DVec3::NEG_Z * 2., r#"{text:"A",text_opacity:0b,background:-65536}"#);
        let mesh = e.mesh(&Default::default(), DVec3::ZERO, Vec3::NEG_Z, 64., 0., 0.);
        let pass = &mesh.names()[1];
        assert_eq!(pass.len(), 6 * 65_536);
        let (far, near) = pass.split_at(pass.len() - 6);
        assert!(far.iter().all(|v| v.pos[2] <= -6.));
        assert!(near.iter().all(|v| v.pos[2] == -2. && v.color == [255, 0, 0, 255]));
    }

    #[cfg(feature = "client")]
    #[test]
    fn styled_text_wraps_in_pixels_with_depth_plate_shadow_and_alpha() {
        let mut e = Entities::new(1);
        let pos = DVec3::new(0., 0., -4.);
        add(
            &mut e,
            Kind::Text,
            pos,
            r#"{text:{text:"AB",color:"red"},line_width:6,shadow:true,background:0,brightness:{sky:1,block:15}}"#,
        );
        add(&mut e, Kind::Text, pos, r#"{text:"AB",see_through:true,default_background:true,text_opacity:0b}"#);
        e.set_display_view(0.5, None);
        let mesh = e.mesh(&Default::default(), DVec3::ZERO, Vec3::NEG_Z, 64., 0., 0.5);
        let [through, before] = mesh.names();
        assert_eq!(through.len(), 6);
        assert!(through.iter().all(|v| v.color == [0, 0, 0, labels::plate_alpha(127. / 255.)]));
        assert!(before.iter().all(|v| v.light[0] == 17 && v.torch == [255, labels::MATERIAL, 0, 0]));
        assert!(before.iter().any(|v| v.color == [255, 85, 85, 255]));
        assert!(before.iter().any(|v| v.color == [63, 21, 21, 255]));
        let ink = before.iter().filter(|v| v.color[0] == 255);
        assert!(ink.clone().any(|v| v.pos[1] > 0.25) && ink.clone().any(|v| v.pos[1] < 0.2));
        assert!(ink.clone().all(|v| v.pos[2] == -4.));
    }
}
