//! v1.0 R17b: Skin Customization, Java 26.3's `SkinCustomizationScreen`:
//! an ON/OFF button per `PlayerModelPart` in Java's order, saved under
//! `modelPart_<id>`, hiding that outer layer of the player's model.
//!
//! Left out: Cape (VoxelCraft's skins have no cape, so the toggle would
//! change nothing). v1.0 R17c: Main Hand (`mainHand`) ends the list, as in
//! Java, a cycle button between Right and Left.
//!
//! v1.5 Track 6 (DEF-04): Java takes the skin from the player's account
//! (`PlayerSkin`), which VoxelCraft doesn't have, so the skin is chosen
//! here: Choose Skin... lists the PNG files in the `skins` folder of
//! the data folder ([`ChooseSkin`], which makes the folder if it's missing), Arm Model picks classic or slim arms
//! (`PlayerModelType`), and Reset Skin goes back to the default skin with
//! classic arms. They are saved as `skin` and `skinModel`.

use super::{OptionsHost, change, close};
use crate::app::gui::{OptionList, Rect, Screen, Size, Step, Widget, on_off};
use crate::app::settings::SkinFile;
use voxelcraft::entity::player_model::ModelParts;
use voxelcraft::entity::player_skin::{self, ArmModel};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in crate::app) enum Id {
    /// A part, by its `ModelParts` bit.
    Part(u8),
    /// v1.0 R17c: Main Hand.
    MainHand,
    /// v1.5 Track 6 (DEF-04): Choose Skin..., Arm Model, Reset Skin and the
    /// chosen skin's name.
    ChooseSkin,
    ArmModel,
    ResetSkin,
    Current,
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
                .chain(skin_widgets(host))
                .collect(),
        );
        list.wide(Widget::label(Id::Current, [0.0; 4], current_label(host)));
        list.done(Widget::button(Id::Done, [0.0; 4], "Done"), size)
    }

    fn activate(&mut self, host: &mut H, id: Id) -> Step<H> {
        match id {
            Id::Part(bit) => change(host, |s| {
                let on = s.model_parts.shows(bit);
                s.model_parts.set(bit, !on);
            }),
            Id::MainHand => change(host, |s| s.left_handed = !s.left_handed),
            Id::ChooseSkin => return Step::push(ChooseSkin::new(host)),
            Id::ArmModel => {
                change(host, |s| s.skin_model = if s.skin_model.slim() { ArmModel::Classic } else { ArmModel::Slim })
            }
            Id::ResetSkin => change(host, |s| (s.skin, s.skin_model) = Default::default()),
            Id::Current => {}
            Id::Done => return close(host),
        }
        Step::Stay
    }

    fn back(&mut self, host: &mut H) -> Step<H> {
        close(host)
    }
}

/// v1.5 Track 6 (DEF-04): Choose Skin..., Arm Model and Reset Skin (only
/// while the skin or arms aren't the default).
fn skin_widgets<H: OptionsHost>(host: &H) -> [Widget<Id>; 3] {
    let s = host.settings();
    let custom = !s.skin.is_default() || s.skin_model != ArmModel::default();
    [
        Widget::button(Id::ChooseSkin, [0.0; 4], "Choose Skin...")
            .tooltip("Pick a 64 x 64 or 64 x 32 PNG from the skins folder."),
        Widget::button(Id::ArmModel, [0.0; 4], format!("Arm Model: {}", s.skin_model.label()))
            .tooltip("Classic arms are 4 pixels wide, Slim arms 3."),
        Widget::button(Id::ResetSkin, [0.0; 4], "Reset Skin").enabled(custom),
    ]
}

/// The chosen skin's name, for the line under the buttons (`--skin`'s
/// file while one is worn for the session).
pub(in crate::app) fn current_label<H: OptionsHost>(host: &H) -> String {
    if let Some(name) = host.session_skin() {
        return format!("Skin: {name} (this session only)");
    }
    let skin = host.settings().skin;
    if skin.is_default() { "Skin: Default".into() } else { format!("Skin: {}", skin.name()) }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in crate::app) enum ChooseId {
    /// The lines saying where skins go, or that there are none.
    Note(u8),
    Default,
    File(usize),
    Done,
}

/// v1.5 Track 6 (DEF-04): Choose Skin: the default skin, then each PNG in
/// the skins folder, read when the screen opens. A file that isn't a skin
/// (Java's sizes, 64 × 64 or the legacy 64 × 32) is listed with the reason
/// and can't be chosen. Choosing one goes back to Skin Customization.
pub(in crate::app) struct ChooseSkin {
    folder: Option<String>,
    /// Each file and, if it can't be used, why.
    files: Vec<(String, Option<String>)>,
}

impl ChooseSkin {
    pub(in crate::app) fn new<H: OptionsHost>(host: &H) -> Self {
        let folder = host.skins_dir();
        if let Some(dir) = &folder {
            // As Java makes `resourcepacks/` when its screen opens, so the
            // folder the screen names is there to put files in.
            let _ = std::fs::create_dir_all(dir);
        }
        let files = folder.as_deref().map_or_else(Vec::new, |dir| {
            player_skin::list(dir)
                .into_iter()
                .map(|name| {
                    let problem = player_skin::read(&dir.join(&name)).err().map(|e| e.to_string());
                    (name, problem)
                })
                .collect()
        });
        Self { folder: folder.map(|f| f.display().to_string()), files }
    }

    /// The label of file `i`: its name, the reason it can't be used, or
    /// that it's the one chosen.
    fn file_label(&self, i: usize, chosen: SkinFile) -> String {
        let (name, problem) = &self.files[i];
        match problem {
            Some(problem) => format!("{name}: {problem}"),
            None if chosen.name() == name => format!("{name} (chosen)"),
            None => name.clone(),
        }
    }
}

impl<H: OptionsHost> Screen<H> for ChooseSkin {
    type Id = ChooseId;

    fn title(&self, _: &H) -> String {
        "Choose Skin".into()
    }

    fn list(&self, _: &H, size: Size) -> Option<Rect> {
        Some(OptionList::<ChooseId>::rect(size))
    }

    fn widgets(&self, host: &H, size: Size) -> Vec<Widget<ChooseId>> {
        let chosen = host.settings().skin;
        let mut list = OptionList::new(size);
        match &self.folder {
            Some(folder) => {
                list.wide(Widget::label(ChooseId::Note(0), [0.0; 4], "Skin files (PNG, 64 x 64 or 64 x 32) go in:"));
                list.wide(Widget::label(ChooseId::Note(1), [0.0; 4], folder.as_str()));
            }
            None => list.wide(Widget::label(ChooseId::Note(0), [0.0; 4], "This session saves no options.")),
        }
        let default = if chosen.is_default() { "Default Skin (chosen)" } else { "Default Skin" };
        list.wide(Widget::button(ChooseId::Default, [0.0; 4], default));
        for (i, (_, problem)) in self.files.iter().enumerate() {
            let label = self.file_label(i, chosen);
            let mut widget = Widget::button(ChooseId::File(i), [0.0; 4], label.clone()).enabled(problem.is_none());
            if problem.is_some() {
                widget = widget.tooltip(label);
            }
            list.wide(widget);
        }
        if self.files.is_empty() && self.folder.is_some() {
            list.wide(Widget::label(ChooseId::Note(2), [0.0; 4], "No skin files there yet."));
        }
        list.done(Widget::button(ChooseId::Done, [0.0; 4], "Done"), size)
    }

    fn activate(&mut self, host: &mut H, id: ChooseId) -> Step<H> {
        let skin = match id {
            ChooseId::Default => SkinFile::default(),
            ChooseId::File(i) if self.files.get(i).is_some_and(|(_, problem)| problem.is_none()) => {
                SkinFile::new(&self.files[i].0)
            }
            ChooseId::Done => return close(host),
            _ => return Step::Stay,
        };
        change(host, |s| s.skin = skin);
        close(host)
    }

    fn back(&mut self, host: &mut H) -> Step<H> {
        close(host)
    }
}
