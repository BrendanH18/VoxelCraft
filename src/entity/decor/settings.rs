//! Extra decoration data from commands. Ordinary hanging entities and
//! player-placed stands need no additional allocation or save fields.

use glam::{DVec3, Vec3};

use super::{Decor, EntityMesh, Kind};
use crate::entity::model::{self, PlayerAppearance, PlayerPose, PlayerTag};
use crate::entity::player_model::ModelParts;
use crate::inventory::{Stack, stack_from_str, stack_to_string};
use crate::nbt::{Compound, Tag};

const JOINTS: [&str; 6] = ["Head", "Body", "RightArm", "LeftArm", "RightLeg", "LeftLeg"];
pub(crate) const REST: [[f32; 3]; 6] =
    [[0.; 3], [0.; 3], [-15., 0., 10.], [-10., 0., -10.], [1., 0., 1.], [-1., 0., -1.]];
const POSES: [(&str, PlayerPose); 5] = [
    ("standing", PlayerPose::Standing),
    ("crouching", PlayerPose::Crouching),
    ("swimming", PlayerPose::Swimming),
    ("fall_flying", PlayerPose::FallFlying),
    ("sleeping", PlayerPose::Sleeping),
];

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub hands: [Option<Stack>; 2],
    pub small: bool,
    pub marker: bool,
    pub show_arms: bool,
    pub no_plate: bool,
    pub disabled_slots: i32,
    /// Head, torso, right arm, left arm, right leg, left leg, in degrees.
    pub joints: [[f32; 3]; 6],
    pub fixed: bool,
    pub drop_chance: f32,
    pub pose: PlayerPose,
    pub pitch: f32,
    pub left_handed: bool,
    pub layers: ModelParts,
    pub immovable: bool,
    pub hide_description: bool,
    pub description: Option<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            hands: [None; 2],
            small: false,
            marker: false,
            show_arms: false,
            no_plate: false,
            disabled_slots: 0,
            joints: REST,
            fixed: false,
            drop_chance: 1.,
            pose: PlayerPose::Standing,
            pitch: 0.,
            left_handed: false,
            layers: ModelParts::ALL,
            immovable: false,
            hide_description: false,
            description: None,
        }
    }
}

impl Settings {
    pub(crate) fn write(&self, kind: Kind, out: &mut Compound) {
        match kind {
            Kind::Stand => {
                out.put("Small", Tag::bool(self.small));
                out.put("ShowArms", Tag::bool(self.show_arms));
                out.put("NoBasePlate", Tag::bool(self.no_plate));
                out.put("DisabledSlots", Tag::Int(self.disabled_slots));
                if self.marker {
                    out.put("Marker", Tag::bool(true));
                }
                let mut pose = Compound::new();
                for (i, name) in JOINTS.iter().enumerate() {
                    if self.joints[i] != REST[i] {
                        pose.put(*name, Tag::floats(&self.joints[i]));
                    }
                }
                out.put("Pose", Tag::Compound(pose));
            }
            Kind::Frame { .. } => {
                out.put("Fixed", Tag::bool(self.fixed));
                out.put("ItemDropChance", Tag::Float(self.drop_chance));
            }
            Kind::Mannequin => {
                let name = POSES.iter().find(|p| p.1 == self.pose).map_or("standing", |p| p.0);
                out.put("pose", Tag::string(name));
                out.put("immovable", Tag::bool(self.immovable));
                out.put("main_hand", Tag::string(if self.left_handed { "left" } else { "right" }));
                let hidden = ModelParts::JAVA.into_iter().filter(|(bit, ..)| !self.layers.shows(*bit));
                out.put("hidden_layers", Tag::List(hidden.map(|(_, name, _)| Tag::string(name)).collect()));
                if self.hide_description {
                    out.put("hide_description", Tag::bool(true));
                } else if let Some(description) = &self.description {
                    out.put("description", Tag::string(description));
                }
            }
            Kind::Painting(_) => {}
        }
    }

    pub(crate) fn read(&mut self, kind: Kind, data: &Compound) {
        let flag = |key| data.boolean(key).unwrap_or(false);
        match kind {
            Kind::Stand => {
                self.small = flag("Small");
                self.marker = flag("Marker");
                self.show_arms = flag("ShowArms");
                self.no_plate = flag("NoBasePlate");
                self.disabled_slots = data.int("DisabledSlots").unwrap_or(0);
                self.joints = REST;
                if let Some(pose) = data.compound("Pose") {
                    for (i, name) in JOINTS.iter().enumerate() {
                        if let Some(xyz) = pose.vec3(name) {
                            self.joints[i] = xyz.map(|v| if v.is_finite() { (v % 360.) as f32 } else { 0. });
                        }
                    }
                }
            }
            Kind::Frame { .. } => {
                self.fixed = flag("Fixed");
                self.drop_chance =
                    data.number("ItemDropChance").filter(|x| x.is_finite()).unwrap_or(1.).clamp(0., 1.) as f32;
            }
            Kind::Mannequin => {
                self.pose =
                    POSES.iter().find(|p| Some(p.0) == data.string("pose")).map_or(PlayerPose::Standing, |p| p.1);
                self.immovable = flag("immovable");
                self.left_handed = data.string("main_hand") == Some("left");
                self.layers = ModelParts::ALL;
                for layer in data.list("hidden_layers").unwrap_or_default() {
                    if let Tag::String(name) = layer
                        && let Some(&(bit, ..)) = ModelParts::JAVA.iter().find(|p| p.1 == name)
                    {
                        self.layers.set(bit, false);
                    }
                }
                self.hide_description = flag("hide_description");
                self.description = data.text("description").map(|s| s.chars().take(256).collect());
            }
            Kind::Painting(_) => {}
        }
    }

    /// One optional last field. Hex keeps commas and semicolons in names,
    /// poses and stacks apart from the record and list separators.
    pub(super) fn append(&self, kind: Kind, record: &mut String) {
        use std::fmt::Write;
        if self == &Self::default() {
            return;
        }
        let mut data = Compound::new();
        self.write(kind, &mut data);
        data.put("pitch", Tag::Float(self.pitch));
        for (key, hand) in ["main", "off"].into_iter().zip(self.hands) {
            if hand.is_some() {
                data.put(key, Tag::string(stack_to_string(hand)));
            }
        }
        record.push_str(",options=");
        for byte in Tag::Compound(data).to_snbt().bytes() {
            let _ = write!(record, "{byte:02x}");
        }
    }

    pub(super) fn from_record(kind: Kind, field: &str) -> Option<Box<Self>> {
        let bytes: Option<Vec<u8>> =
            (0..field.len()).step_by(2).map(|i| u8::from_str_radix(field.get(i..i + 2)?, 16).ok()).collect();
        let Tag::Compound(data) = crate::nbt::parse(std::str::from_utf8(&bytes?).ok()?).ok()? else { return None };
        let mut s = Self::default();
        s.read(kind, &data);
        s.pitch = data.number("pitch").filter(|x| x.is_finite()).unwrap_or(0.).clamp(-90., 90.) as f32;
        s.hands = ["main", "off"].map(|k| data.string(k).and_then(stack_from_str).flatten());
        Some(Box::new(s))
    }
}

impl Decor {
    pub fn settings(&self) -> &Settings {
        static DEFAULT: std::sync::LazyLock<Settings> = std::sync::LazyLock::new(Settings::default);
        self.options.as_deref().unwrap_or(&DEFAULT)
    }

    pub(crate) fn settings_mut(&mut self) -> &mut Settings {
        self.options.get_or_insert_with(Box::default)
    }

    pub fn living_shape(&self) -> crate::physics::Shape {
        if self.kind == Kind::Mannequin {
            return self.settings().pose.shape();
        }
        if self.settings().marker {
            return crate::physics::Shape::new(0., 0.);
        }
        if self.settings().small {
            return crate::physics::Shape::new(0.25 / 2., 1.975 / 2.);
        }
        super::STAND_SHAPE
    }

    pub(crate) fn eye_height(&self) -> f64 {
        match self.kind {
            Kind::Mannequin => self.settings().pose.eye_height(),
            Kind::Stand => self.living_shape().height * 0.9,
            _ => 0.,
        }
    }

    /// Mannequins use the game's avatar limbs, clothing layers, armor,
    /// held-item models and pose dimensions. No player session is created.
    pub(super) fn build_mannequin(&self, pos: DVec3, camera: DVec3, forward: Vec3, out: &mut EntityMesh) {
        let s = self.settings();
        let mut p = crate::player::Player::new(pos);
        p.yaw = crate::entity::portal_travel::yaw_of_java(self.yaw);
        p.animation.body_yaw = p.yaw;
        p.pitch = -s.pitch.to_radians();
        p.pose = s.pose;
        p.crouching = p.pose == PlayerPose::Crouching;
        p.sneaking = p.crouching;
        p.swimming = p.pose == PlayerPose::Swimming;
        p.swim_amount = if p.swimming { 1. } else { 0. };
        p.fall_flying = p.pose == PlayerPose::FallFlying;
        p.fall_fly_ticks = if p.fall_flying { 10 } else { 0 };
        let appearance = PlayerAppearance {
            armor: crate::entity::armor::from_stacks(&self.armor),
            head: model::worn_head::worn_item(self.armor[0]),
            elytra: self.armor[1].is_some_and(|s| s.item == crate::content::elytra::ELYTRA),
            left_handed: s.left_handed,
            model_parts: s.layers,
            held: s.hands[0].map(|s| s.item),
            held_stack: s.hands[0],
            off_stack: s.hands[1],
            hurt: self.wobble > 0,
            ..Default::default()
        };
        let light = (self.sky_light, self.block_light);
        model::build_player(&p, pos, camera, light, 0., appearance, out);
        if !s.hide_description {
            let tag = PlayerTag {
                name: s.description.as_deref().unwrap_or("NPC"),
                color: [255; 3],
                below: None,
                background: 0.25,
                distances: crate::entity::attributes::NAME_DISTANCES,
            };
            model::build_player_name(&p, pos, tag, (camera, forward), light, out);
        }
    }
}
