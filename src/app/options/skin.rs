//! v1.0 R17b: Skin Customization, Java 26.3's `SkinCustomizationScreen`:
//! an ON/OFF button per `PlayerModelPart` in Java's order, saved under
//! `modelPart_<id>`, hiding that outer layer of the player's model.
//!
//! Left out: Cape (VoxelCraft's one skin has no cape, so the toggle would
//! change nothing). v1.0 R17c: Main Hand (`mainHand`) ends the list, as in
//! Java, a cycle button between Right and Left.

use super::{OptionsHost, change, close};
use crate::app::gui::{OptionList, Rect, Screen, Size, Step, Widget, on_off};
use voxelcraft::entity::player_model::ModelParts;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in crate::app) enum Id {
    /// A part, by its `ModelParts` bit.
    Part(u8),
    /// v1.0 R17c: Main Hand.
    MainHand,
    Done,
}

/// The parts the screen offers: Java's, without the cape.
pub(in crate::app) fn parts() -> impl Iterator<Item = (u8, &'static str)> {
    ModelParts::JAVA.into_iter().filter(|&(bit, _, _)| bit != ModelParts::CAPE).map(|(bit, _, label)| (bit, label))
}

pub(in crate::app) struct SkinCustomization;

impl<H: OptionsHost> Screen<H> for SkinCustomization {
    type Id = Id;

    fn title(&self, _: &H) -> String {
        "Skin Customization".into()
    }

    fn list(&self, _: &H, size: Size) -> Option<Rect> {
        Some(OptionList::<Id>::rect(size))
    }

    fn widgets(&self, host: &H, size: Size) -> Vec<Widget<Id>> {
        let shown = host.settings().model_parts;
        let mut list = OptionList::new(size);
        let hand = if host.settings().left_handed { "Left" } else { "Right" };
        list.pairs(
            parts()
                .map(|(bit, label)| {
                    Widget::button(Id::Part(bit), [0.0; 4], format!("{label}: {}", on_off(shown.shows(bit))))
                })
                .chain(std::iter::once(Widget::button(Id::MainHand, [0.0; 4], format!("Main Hand: {hand}"))))
                .collect(),
        );
        list.done(Widget::button(Id::Done, [0.0; 4], "Done"), size)
    }

    fn activate(&mut self, host: &mut H, id: Id) -> Step<H> {
        match id {
            Id::Part(bit) => change(host, |s| {
                let on = s.model_parts.shows(bit);
                s.model_parts.set(bit, !on);
            }),
            Id::MainHand => change(host, |s| s.left_handed = !s.left_handed),
            Id::Done => return close(host),
        }
        Step::Stay
    }

    fn back(&mut self, host: &mut H) -> Step<H> {
        close(host)
    }
}
