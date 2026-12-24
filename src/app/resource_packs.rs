//! v1.6 Track 4 (DEF-05): the selected resource packs, applied to the
//! renderer, the audio and the game's text. Java's `Options`
//! (`loadSelectedResourcePacks`, `updateResourcePacks`) and
//! `Minecraft.reloadResourcePacks`, which reads every selected pack again;
//! here the reload runs on the main thread, without Java's loading overlay.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use voxelcraft::mods::Mod;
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
    /// v1.7 Track 3: whether the applied packs take block or item models
    /// over.
    models: bool,
    /// v1.8 Track 4: the selected language when the applied packs name it
    /// but hold no file for it (`EmptyTranslationsException`).
    pub empty_language: Option<String>,
    /// v1.13 Track 8: the mods of this launch, whose `assets/` lie under
    /// the player's packs. Empty on a dedicated server.
    mods: Vec<Arc<Mod>>,
}

impl super::Shell {
    /// v1.13 Track 8: whether the mods' assets count from now on. A world
    /// opened in Safe Mode goes without them.
    pub(super) fn show_mod_assets(&mut self, on: bool) {
        if self.packs.use_mods(on) {
            self.packs.apply(&mut self.renderer, &mut self.audio);
        }
    }
}

impl Packs {
    /// The packs folder beside `options.txt` (none for scripted runs) and
    /// `session`'s packs, with the selection `settings` saved, which is
    /// pruned as Java's `loadSelectedResourcePacks` prunes it.
    pub fn load(
        settings_path: Option<&Path>,
        session: &[PathBuf],
        settings: &mut Settings,
        mods: &[Arc<Mod>],
    ) -> Packs {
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
        repo.mods = mods.to_vec();
        Packs { repo, session, generation: 0, models: false, empty_language: None, mods: mods.to_vec() }
    }

    /// Changes each time packs are applied.
    pub fn generation(&self) -> u32 {
        self.generation
    }

    /// v1.13 Track 8: puts the mods' assets under the packs or takes them
    /// away. Returns whether that changed anything, when the packs are to
    /// be applied again.
    pub(super) fn use_mods(&mut self, on: bool) -> bool {
        let mods = if on { self.mods.as_slice() } else { &[] };
        let changed = self.repo.mods != mods;
        if changed {
            self.repo.mods = mods.to_vec();
        }
        changed
    }

    /// What [`Packs::apply`] does for those who keep packs open, for the
    /// games of tests, which have no renderer.
    #[cfg(test)]
    pub(super) fn note_applied(&mut self) {
        self.generation = self.generation.wrapping_add(1);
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

    /// Reads the selected packs and hands their textures, sounds, text
    /// and (v1.7 Track 3) block and item models to the game. Returns
    /// whether the models drawn changed, when a world's chunks are meshed
    /// again.
    pub fn apply(&mut self, renderer: &mut Renderer, audio: &mut Audio) -> bool {
        let started = std::time::Instant::now();
        let stack = Stack::open(&self.repo);
        let loaded = Loaded::read(&stack);
        loaded.apply_text();
        self.empty_language = loaded.empty_language.clone();
        let models = &loaded.models;
        for w in &models.warnings {
            log::warn!("Resource pack models: {w}");
        }
        let mut textures = loaded.textures.clone();
        textures.extend(models.textures.iter().cloned());
        // v1.13 Track 8: the pictures of the mods' blocks, items and mobs.
        textures.extend(resource_pack::mods::load(&stack, &crate::render::textures::OWN));
        // v1.8 Track 7: the packs' waypoint styles and the locator bar's art.
        let styles = voxelcraft::waypoints::art::load_styles(&stack);
        textures.extend(voxelcraft::waypoints::art::load_textures(&stack, &styles));
        voxelcraft::waypoints::art::install(styles);
        // v1.14 Track 7: the pictures laid over a view (the pumpkin's, nausea's).
        voxelcraft::content::screen_art::install(voxelcraft::content::screen_art::load(&stack));
        // v1.8 Track 4: the grass-tinted items read the grass colour map.
        let grass_item = voxelcraft::content::grass_items::colour(loaded.colormaps[0].as_deref());
        renderer.set_pack_textures(&textures, grass_item);
        // v1.7 Track 4: the colour maps (a world in play meshes again).
        resource_pack::colormap::apply(&loaded.colormaps);
        renderer.set_pack_faces(&models.blocks.gpu_words());
        let had_models = std::mem::replace(&mut self.models, !models.is_empty());
        resource_pack::models::install(Some(models.clone()));
        self.generation = self.generation.wrapping_add(1);
        audio.set_pack_sounds(crate::audio::pack::PackSounds::new(&stack, loaded.sounds.clone(), self.generation));
        let has_packs = stack.has_packs();
        // v1.7 Track 4: music and records, streamed from the packs' files.
        audio.set_pack_streams(stack, loaded.sounds);
        if has_packs || self.generation > 1 {
            log::info!(
                "applied resource packs [{}] in {:?}: {} textures replaced, {} block states ({} blocks) and {} items \
                 reshaped, {} model faces, {} model textures",
                self.repo.selected.join(", "),
                started.elapsed(),
                loaded.textures.len(),
                models.blocks.state.iter().filter(|&&s| s != 0).count(),
                models.blocks.ids.len(),
                models.items.by_item.len(),
                models.blocks.faces.len(),
                models.textures.len()
            );
        }
        had_models || self.models
    }
}

fn store(settings: &mut Settings, options: &PackOptions) {
    settings.resource_packs = PackList::new(&options.resource_packs);
    settings.incompatible_resource_packs = PackList::new(&options.incompatible);
}
