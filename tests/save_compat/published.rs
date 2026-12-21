//! Coverage follows confirmed public downloads. A version bump, a local
//! tag, a draft or a bundled milestone cannot make a fixture due.

use super::*;
use releases::{ANCHOR, FAR, NEAR, Release};
use std::collections::BTreeSet;
use voxelcraft::world::chunk::chunk_of;

#[test]
fn every_published_update_has_its_tagged_fixture() {
    let mut pending: BTreeSet<_> = releases::RELEASES.iter().map(|r| r.tag).collect();
    let records = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("docs/delivery-records.md"))
        .expect("the published updates table");
    let rows = records
        .lines()
        .skip_while(|line| *line != "## Published updates")
        .skip_while(|line| !line.starts_with("| Public release |"))
        .skip(2)
        .take_while(|line| line.starts_with('|'));
    for row in rows {
        let mut fields = row.split('|').skip(1).map(str::trim);
        let link = fields.next().unwrap();
        let tag = link.split_once("/releases/tag/").unwrap().1.strip_suffix(')').unwrap();
        let short = fields.nth(1).unwrap().trim_matches('`');
        assert!(short.len() >= 8 && short.bytes().all(|c| c.is_ascii_hexdigit()), "{row}");
        assert!(
            LEGACY_RELEASES.contains(&tag) || pending.remove(tag),
            "{tag}: add the published save and its upgrade case (docs/saves.md)"
        );
        let m = manifest(&checked_in(), tag);
        assert_eq!(m["tag"], tag);
        let commit = m["commit"].as_str().unwrap();
        assert_eq!(commit.len(), 40, "{tag}");
        assert!(commit.starts_with(short) && commit.bytes().all(|c| c.is_ascii_hexdigit()), "{tag}: {commit}");
    }
    assert!(pending.is_empty(), "missing publication records for {pending:?}");
}

#[test]
fn tagged_region_fixtures_keep_their_original_files() {
    for &Release { tag, generation, nether, server, .. } in releases::RELEASES {
        let m = manifest(&checked_in(), tag);
        assert!(m["rustc"].as_str().is_some_and(|v| v.starts_with("rustc ")), "{tag}: writer's toolchain");
        assert_eq!(m["worldgen"], generation.number(), "{tag}");
        let mut files = vec!["world/level.txt", "world/region/r.0.0.vxr"];
        if server {
            files.extend(["server.properties", "ops.json", "whitelist.json"]);
        } else {
            files.push("options.txt");
        }
        if nether {
            files.extend(["world/nether/level.txt", "world/nether/region/r.0.0.vxr"]);
        }
        assert_eq!(m["sha256"].as_object().unwrap().len(), files.len());
        let mut size = 0;
        for file in files {
            let bytes =
                std::fs::read(checked_in().join(tag).join(file)).unwrap_or_else(|e| panic!("{tag}/{file}: {e}"));
            size += bytes.len();
            let digest = m["sha256"][file].as_str().unwrap();
            assert!(digest.len() == 64 && digest.bytes().all(|c| c.is_ascii_hexdigit()), "{tag}/{file}");
            // sha2 is the client's existing update dependency.
            #[cfg(feature = "client")]
            {
                use sha2::{Digest, Sha256};
                use std::fmt::Write;
                let mut actual = String::new();
                for byte in Sha256::digest(&bytes) {
                    write!(actual, "{byte:02x}").unwrap();
                }
                assert_eq!(actual, digest, "{tag}/{file}");
            }
        }
        assert!(size < 350_000, "{tag}: {size} bytes");
    }
}

#[test]
fn tagged_regions_open_and_reopen_after_an_unloaded_save() {
    for &release in releases::RELEASES {
        let Release { tag, generation, nether, server, scores } = release;
        let dir = copy_world(&checked_in(), tag, "regions");
        let storage = Storage::new(&dir);
        let level = storage.load_level().unwrap();
        let version = saving_version(tag).unwrap();
        assert_eq!(level.seed, 20261221, "{tag}");
        assert_eq!(level.props[VERSION_KEY], version, "{tag}");
        assert_eq!(level.props[Generation::KEY], generation.number().to_string(), "{tag}");
        assert_eq!(level.player.is_none(), server, "{tag}");
        assert_eq!(level.props.contains_key("inventory"), !server, "{tag}");
        assert_eq!(level.props.contains_key("scoreboard"), scores, "{tag}");
        assert!(!dir.join("chunks.bin").exists());
        let owned = World::parse_region_chunks(&level.props[REGION_KEY]);
        assert!(owned.contains(&chunk_of(NEAR)));
        assert!(!owned.contains(&chunk_of(FAR)));
        let (mut world, mut entities) = open_with_regions(&dir, level.seed, &level.props, Default::default(), false);
        let record = world.regions().unwrap().read(chunk_of(FAR)).unwrap();
        assert!(record.blocks.is_some() && record.state.iter().any(|(k, _)| k == "chests"));
        assert!(!record.entities.is_empty(), "{tag}: the unloaded cow and drop");
        releases::check_overworld(release, &mut world, &mut entities, 13);
        drop(world);
        if nether {
            let other = Storage::new(dir.join("nether"));
            assert_eq!(other.load_level().unwrap().props[VERSION_KEY], version);
            assert_eq!(block_at(&saved_chunks(&other), ANCHOR), Some(voxelcraft::world::utilities::respawn_anchor(3)));
        }
        let saved = save_unloaded(&storage, &level, tag);
        let (mut world, mut entities) = open_with_regions(&dir, saved.seed, &saved.props, Default::default(), false);
        releases::check_overworld(release, &mut world, &mut entities, 13);
        drop(world);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
