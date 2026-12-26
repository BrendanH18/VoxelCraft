//! v1.5 Track 6 (DEF-04): the players' skins on this computer: the local
//! player's chosen file (the `skin` option, a PNG in the `skins` folder of the
//! data folder, beside `saves/`, or `--skin` for a session), and the custom skin layers of
//! the entity texture array, shared by every player in view whose skin is
//! the same ([`SkinSlots`]).

use std::path::{Path, PathBuf};

use voxelcraft::entity::player_model::{SKIN_SLOT_LAYER, SKIN_SLOTS, SkinRef};
use voxelcraft::entity::player_skin::{self, ArmModel, PlayerSkin, SkinImage};

use super::settings::{SEAT_SKINS, Settings, SkinFile, seat_skin_index};

/// The skins folder for options saved at `options` (`<data>/saves/options.txt`):
/// `<data>/skins`.
pub(super) fn folder(options: &Path) -> Option<PathBuf> {
    options.parent()?.parent().map(|d| d.join(player_skin::FOLDER))
}

/// The local player's skin, read when the option changes.
#[derive(Default)]
pub(super) struct LocalSkin {
    /// The skins folder (none for scripted runs, which save no options).
    folder: Option<PathBuf>,
    /// `--skin`: a file used for this session in place of the option.
    session: Option<PathBuf>,
    /// The file and model last read, so a change reads again.
    read: Option<(SkinFile, ArmModel)>,
    pub skin: PlayerSkin,
}

impl LocalSkin {
    pub fn new(folder: Option<PathBuf>, session: Option<PathBuf>) -> Self {
        Self { folder, session, ..Default::default() }
    }

    /// The `--skin` file's name, when one is worn for this session.
    pub fn session_name(&self) -> Option<String> {
        self.session.as_deref().map(|p| p.file_name().unwrap_or(p.as_os_str()).to_string_lossy().into_owned())
    }

    /// Follows the options: a newly chosen file is read, and one that
    /// can't be (gone, or not a skin) falls back to the default skin,
    /// logging why.
    pub fn refresh(&mut self, settings: &Settings) {
        self.refresh_to(settings.skin, settings.skin_model);
    }

    /// v1.6 Track 6: the next refresh reads the chosen file again, even if
    /// it's the one read last (Choose Skin chose it again: it may have
    /// been fixed since it failed, or changed).
    pub fn reread(&mut self) {
        self.read = None;
    }

    /// [`LocalSkin::refresh`] for skin file `file` with arms `model`.
    pub fn refresh_to(&mut self, file: SkinFile, model: ArmModel) {
        let wanted = (file, model);
        if self.read == Some(wanted) {
            return;
        }
        let file_changed = self.read.is_none_or(|(file, _)| file != wanted.0);
        self.read = Some(wanted);
        self.skin.model = wanted.1;
        if !file_changed {
            return;
        }
        let path = match (&self.session, &self.folder) {
            (Some(path), _) => Some(path.clone()),
            (None, Some(folder)) if !wanted.0.is_default() => Some(folder.join(wanted.0.name())),
            _ => None,
        };
        self.skin.image = path.and_then(|path| match read(&path) {
            Ok(image) => Some(image),
            Err(e) => {
                log::warn!("Skin {} not used: {e}", path.display());
                None
            }
        });
    }
}

fn read(path: &Path) -> Result<SkinImage, player_skin::SkinError> {
    player_skin::read(path)
}

/// The custom skin layers: each holds one skin, found by its digest, kept
/// while it's drawn and given to another skin once it hasn't been for a
/// frame. Skins that don't fit draw the default skin, with their arms.
#[derive(Default)]
pub(super) struct SkinSlots {
    /// Each slot's skin digest (0: empty) and the frame it was last used.
    slots: [(u64, u64); SKIN_SLOTS as usize],
    frame: u64,
    /// Slots to write before the frame is drawn.
    pending: Vec<(u16, SkinImage)>,
}

impl SkinSlots {
    /// A new frame: slots not used in it may be reused.
    pub fn begin_frame(&mut self) {
        self.frame += 1;
    }

    /// Where `skin` draws from this frame.
    pub fn resolve(&mut self, skin: &PlayerSkin) -> SkinRef {
        let slim = skin.model.slim();
        let Some(image) = &skin.image else { return SkinRef { layer: 0, slim } };
        let frame = self.frame;
        let hash = image.hash().max(1);
        let slot = match self.slots.iter().position(|&(h, _)| h == hash) {
            Some(slot) => slot,
            None => {
                // The empty or least recently used slot not drawn this frame.
                let Some(slot) = (0..self.slots.len())
                    .filter(|&i| self.slots[i].1 < frame || self.slots[i].0 == 0)
                    .min_by_key(|&i| (self.slots[i].0 != 0, self.slots[i].1))
                else {
                    return SkinRef { layer: 0, slim };
                };
                self.slots[slot].0 = hash;
                self.pending.push((slot as u16, image.clone()));
                slot
            }
        };
        self.slots[slot].1 = frame;
        SkinRef { layer: SKIN_SLOT_LAYER + slot as u16, slim }
    }

    /// The slots to write into the texture array before drawing.
    pub fn take_pending(&mut self) -> Vec<(u16, SkinImage)> {
        std::mem::take(&mut self.pending)
    }
}

/// Everything this computer knows of players' skins.
#[derive(Default)]
pub(super) struct Skins {
    pub local: LocalSkin,
    /// v1.6 Track 6: each split-screen profile's skin, `Player2` to
    /// `Player8` (`Settings::seat_skins`), read from the same folder.
    pub seats: [LocalSkin; SEAT_SKINS],
    pub slots: SkinSlots,
    /// The local player's layer this frame.
    pub local_ref: SkinRef,
}

impl Skins {
    /// Every skin follows the options.
    pub fn refresh(&mut self, settings: &Settings) {
        self.local.refresh(settings);
        for (seat, &(file, model)) in self.seats.iter_mut().zip(&settings.seat_skins) {
            if seat.folder.is_none() {
                seat.folder.clone_from(&self.local.folder);
            }
            seat.refresh_to(file, model);
        }
    }

    /// v1.6 Track 6: Choose Skin chose a file for the local player (`None`)
    /// or a split-screen profile: read it again.
    pub fn reread(&mut self, seat: Option<usize>) {
        match seat {
            None => self.local.reread(),
            Some(i) => {
                if let Some(seat) = self.seats.get_mut(i) {
                    seat.reread();
                }
            }
        }
    }
}

/// v1.6 Track 6: the skin player `name` wears: a LAN player's as sent,
/// else a split-screen profile's own, else the default.
fn other_skin<'a>(
    lan: &'a std::collections::BTreeMap<String, PlayerSkin>,
    seats: &'a [LocalSkin],
    name: &str,
) -> &'a PlayerSkin {
    static DEFAULT: std::sync::OnceLock<PlayerSkin> = std::sync::OnceLock::new();
    lan.get(name)
        .or_else(|| seat_skin_index(name).and_then(|i| seats.get(i)).map(|s| &s.skin))
        .unwrap_or_else(|| DEFAULT.get_or_init(PlayerSkin::default))
}

impl super::Game {
    /// v1.5 Track 6 (DEF-04): once a frame, before any view is built: the
    /// local skin follows the options, every player in view gets a skin
    /// layer, and new skins are written to the GPU.
    pub(super) fn update_skins(&mut self) {
        self.skins.refresh(&self.settings);
        self.skins.slots.begin_frame();
        self.skins.local_ref = self.skins.slots.resolve(&self.skins.local.skin);
        let others = self.levels.iter_mut().filter(|l| !l.world.is_background()).flat_map(|l| &mut l.players);
        for (name, bot) in self.agents.players.iter_mut().chain(others) {
            bot.skin_ref = self.skins.slots.resolve(other_skin(&self.lan.skins, &self.skins.seats, name));
        }
        for (slot, image) in self.skins.slots.take_pending() {
            self.renderer.set_skin_slot(slot, image.pixels());
        }
    }

    /// v1.5 Track 6 (DEF-04): the skin player `name` wears: the local
    /// player's for this computer's own name, a LAN player's as sent, (v1.6
    /// Track 6) a split-screen profile's own, and the default for everyone
    /// else.
    pub(super) fn skin_of(&self, name: Option<&str>) -> &PlayerSkin {
        match name {
            None => &self.skins.local.skin,
            Some(name) => other_skin(&self.lan.skins, &self.skins.seats, name),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn skin(seed: u8, model: ArmModel) -> PlayerSkin {
        let mut rgba = player_skin::test_pattern(false);
        rgba[0] = seed;
        PlayerSkin { image: Some(SkinImage::from_rgba(64, 64, &rgba).unwrap()), model }
    }

    /// The default skin is layer 0; custom skins share a slot by digest,
    /// written once; a slot not drawn for a frame goes to a new skin; when
    /// every slot is in use this frame the extra skin draws the default,
    /// keeping its arms.
    #[test]
    fn skin_slots_are_shared_reused_and_bounded() {
        let mut slots = SkinSlots::default();
        slots.begin_frame();
        assert_eq!(slots.resolve(&PlayerSkin::default()), SkinRef { layer: 0, slim: false });
        let slim_default = PlayerSkin { image: None, model: ArmModel::Slim };
        assert_eq!(slots.resolve(&slim_default), SkinRef { layer: 0, slim: true });
        let a = skin(1, ArmModel::Classic);
        let first = slots.resolve(&a);
        assert_eq!(first.layer, SKIN_SLOT_LAYER);
        let same_image = PlayerSkin { model: ArmModel::Slim, ..a.clone() };
        assert_eq!(slots.resolve(&same_image), SkinRef { layer: first.layer, slim: true });
        assert_eq!(slots.take_pending().len(), 1, "one write for one image");
        // Fill every slot this frame; one more falls back to the default.
        for seed in 2..=SKIN_SLOTS as u8 {
            assert_ne!(slots.resolve(&skin(seed, ArmModel::Classic)).layer, 0);
        }
        assert_eq!(slots.take_pending().len(), SKIN_SLOTS as usize - 1);
        let extra = skin(200, ArmModel::Slim);
        assert_eq!(slots.resolve(&extra), SkinRef { layer: 0, slim: true });
        // Next frame, only `a` is drawn again: the extra skin takes the
        // least recently used other slot, and `a` keeps its own.
        slots.begin_frame();
        assert_eq!(slots.resolve(&a).layer, first.layer);
        let taken = slots.resolve(&extra).layer;
        assert!(taken > SKIN_SLOT_LAYER && taken < SKIN_SLOT_LAYER + SKIN_SLOTS);
        assert_eq!(slots.take_pending().len(), 1);
    }

    /// The skins folder is the data folder's, beside `saves/` (not in it,
    /// where a world folder could take the name).
    #[test]
    fn the_skins_folder_is_beside_the_saves() {
        let options = Path::new("data").join("saves").join("options.txt");
        assert_eq!(folder(&options), Some(Path::new("data").join("skins")));
    }

    /// The local skin follows the options: a chosen file is read from the
    /// skins folder; a missing or bad file, or the default, draws the
    /// default skin; the arm model always applies; `--skin` wins.
    #[test]
    fn the_local_skin_follows_the_options() {
        let dir = std::env::temp_dir().join(format!("voxelcraft-local-skin-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let png = player_skin::encode_png(64, 64, &player_skin::test_pattern(false));
        std::fs::write(dir.join("mine.png"), &png).unwrap();
        std::fs::write(dir.join("small.png"), player_skin::encode_png(32, 32, &[9; 32 * 32 * 4])).unwrap();
        let mut local = LocalSkin::new(Some(dir.clone()), None);
        let mut settings = Settings::default();
        local.refresh(&settings);
        assert_eq!(local.skin, PlayerSkin::default());
        settings.skin = SkinFile::new("mine.png");
        settings.skin_model = ArmModel::Slim;
        local.refresh(&settings);
        assert!(local.skin.image.is_some() && local.skin.model == ArmModel::Slim);
        settings.skin = SkinFile::new("small.png");
        local.refresh(&settings);
        assert_eq!(local.skin, PlayerSkin { image: None, model: ArmModel::Slim }, "refused: the default");
        settings.skin = SkinFile::new("gone.png");
        local.refresh(&settings);
        assert!(local.skin.image.is_none());
        let mut session = LocalSkin::new(Some(dir.clone()), Some(dir.join("mine.png")));
        session.refresh(&Settings::default());
        assert!(session.skin.image.is_some(), "--skin ignores the option");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// v1.6 Track 6: a file that failed is read again when chosen again
    /// (after being fixed), and only then: the same choice alone doesn't
    /// read it every frame.
    #[test]
    fn a_failed_skin_is_read_again_when_chosen_again() {
        let dir = std::env::temp_dir().join(format!("voxelcraft-reread-skin-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("fix me.png"), player_skin::encode_png(32, 32, &[9; 32 * 32 * 4])).unwrap();
        let mut skins = Skins { local: LocalSkin::new(Some(dir.clone()), None), ..Default::default() };
        let settings = Settings { skin: SkinFile::new("fix me.png"), ..Settings::default() };
        skins.refresh(&settings);
        assert!(skins.local.skin.image.is_none(), "not a skin yet");
        std::fs::write(dir.join("fix me.png"), player_skin::encode_png(64, 64, &player_skin::test_pattern(false)))
            .unwrap();
        skins.refresh(&settings);
        assert!(skins.local.skin.image.is_none(), "not read again unasked");
        skins.reread(None);
        skins.refresh(&settings);
        assert!(skins.local.skin.image.is_some(), "chosen again: read again");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// v1.6 Track 6: a split-screen profile wears its own skin and arms
    /// from the same folder; a LAN player's skin wins for a LAN name; other
    /// names wear the default.
    #[test]
    fn split_screen_profiles_wear_their_own_skins() {
        let dir = std::env::temp_dir().join(format!("voxelcraft-seat-skin-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("alex.png"), player_skin::encode_png(64, 64, &player_skin::test_pattern(false)))
            .unwrap();
        let mut skins = Skins { local: LocalSkin::new(Some(dir.clone()), None), ..Default::default() };
        let mut settings = Settings::default();
        settings.seat_skins[1] = (SkinFile::new("alex.png"), ArmModel::Slim);
        skins.refresh(&settings);
        let lan = std::collections::BTreeMap::new();
        let player3 = other_skin(&lan, &skins.seats, "Player3");
        assert!(player3.image.is_some() && player3.model == ArmModel::Slim);
        assert_eq!(other_skin(&lan, &skins.seats, "Player2"), &PlayerSkin::default());
        assert_eq!(other_skin(&lan, &skins.seats, "Steve"), &PlayerSkin::default());
        assert!(skins.local.skin.image.is_none(), "the local player's is apart");
        let guest = std::collections::BTreeMap::from([("Player3".to_string(), PlayerSkin::default())]);
        assert_eq!(other_skin(&guest, &skins.seats, "Player3"), &PlayerSkin::default(), "a LAN player's own");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
