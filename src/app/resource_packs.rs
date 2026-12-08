//! v1.6 Track 4 (DEF-05): the selected resource packs, applied to the
//! renderer, the audio and the game's text. Java's `Options`
//! (`loadSelectedResourcePacks`, `updateResourcePacks`) and
//! `Minecraft.reloadResourcePacks`, which reads every selected pack again;
//! here the reload runs on the main thread, without Java's loading overlay.

use std::path::{Path, PathBuf};

use voxelcraft::resource_pack::{self, Loaded, PackList, PackOptions, Repository, SelectionModel, Stack};

use super::settings::Settings;
use crate::audio::Audio;
use crate::render::Renderer;

/// The packs the game knows and has selected.
pub(crate) struct Packs {
    pub repo: Repository,
    /// The ids of `--resource-pack`'s packs: selected above the saved
    /// selection for this session, and never saved.
    session: Vec<String>,
    /// How many times packs were applied (the audio thread drops sounds
    /// of an older apply).
    generation: u32,
}

impl Packs {
    /// The packs folder beside `options.txt` (none for scripted runs) and
    /// `session`'s packs, with the selection `settings` saved, which is
    /// pruned as Java's `loadSelectedResourcePacks` prunes it.
    pub fn load(settings_path: Option<&Path>, session: &[PathBuf], settings: &mut Settings) -> Packs {
        let mut repo = Repository { dir: settings_path.and_then(resource_pack::folder), ..Default::default() };
        repo.extra = session.to_vec();
        repo.reload();
        let mut options = PackOptions {
            resource_packs: settings.resource_packs.ids(),
            incompatible: settings.incompatible_resource_packs.ids(),
        };
        repo.load_selected(&mut options);
        store(settings, &options);
        let session: Vec<String> =
            session.iter().filter_map(|p| resource_pack::repository::detect(p)).map(|p| p.id).collect();
        if !session.is_empty() {
            let mut ids = repo.selected.clone();
            ids.retain(|id| !session.contains(id));
            ids.extend(session.iter().cloned());
            repo.set_selected(&ids);
        }
        Packs { repo, session, generation: 0 }
    }

    /// The Resource Packs screen's Done (`PackSelectionScreen.onClose` and
    /// `Options.updateResourcePacks`): `repo` (the screen's copy, read
    /// again while it was open) with the screen's lists as the selection,
    /// saved in `settings`' lists. Returns whether the selection
    /// changed, which is when the packs are applied again.
    pub fn commit(&mut self, repo: Repository, model: &SelectionModel, settings: &mut Settings) -> bool {
        let before = std::mem::replace(&mut self.repo, repo).selected;
        model.commit(&mut self.repo);
        let mut options = PackOptions::default();
        self.repo.update_options(&mut options);
        options.resource_packs.retain(|id| !self.session.contains(id));
        options.incompatible.retain(|id| !self.session.contains(id));
        store(settings, &options);
        self.repo.selected != before
    }

    /// Reads the selected packs and hands their textures, sounds and text
    /// to the game.
    pub fn apply(&mut self, renderer: &mut Renderer, audio: &mut Audio) {
        let started = std::time::Instant::now();
        let stack = Stack::open(&self.repo);
        let loaded = Loaded::read(&stack);
        loaded.apply_text();
        renderer.set_pack_textures(&loaded.textures);
        // v1.7 Track 4: the colour maps (a world in play meshes again).
        resource_pack::colormap::apply(&loaded.colormaps);
        self.generation = self.generation.wrapping_add(1);
        audio.set_pack_sounds(crate::audio::pack::PackSounds::new(&stack, loaded.sounds.clone(), self.generation));
        let has_packs = stack.has_packs();
        // v1.7 Track 4: music and records, streamed from the packs' files.
        audio.set_pack_streams(stack, loaded.sounds);
        if has_packs || self.generation > 1 {
            log::info!(
                "applied resource packs [{}] in {:?}: {} textures replaced",
                self.repo.selected.join(", "),
                started.elapsed(),
                loaded.textures.len()
            );
        }
    }
}

fn store(settings: &mut Settings, options: &PackOptions) {
    settings.resource_packs = PackList::new(&options.resource_packs);
    settings.incompatible_resource_packs = PackList::new(&options.incompatible);
}
