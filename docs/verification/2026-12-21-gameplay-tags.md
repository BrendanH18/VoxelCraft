# DEF-05 gameplay tags, 2026-12-21

[Roadmap](../roadmap.md) · [Requirement inventory](../requirements.md) ·
[Track 7 open list](2026-12-10-v1.10-track-7-packs-loot.md)

**Implemented, unverified.** DEF-05 stays partial. This work changes specific
gameplay decisions from the Track 7 list. It adds 44 block keys after
`IceMeltsWhenDestroyedAbove` and 35 item keys after `FrostbitePreferredWeapons`
in [the behaviour tables](../../src/datapack/game_tags.rs). Those enum
positions are internal. No new content, saved identifiers, save fields,
packet types or protocol changes.

## Reference and how to read the evidence

The reference was the project's `voxelcraft-javaref` Boat snapshot, Java
26.4 server (SHA-1 `61082a6d523bb729ae1e775a0c3c74bdee576c27`),
its decompiled classes and tag data under `/home/user/java/26.4`.
No reference code or assets were imported. Class and method names below
identify the decisions compared. Built-in membership comes from the existing
[registry data](../../src/commands/tags.json).

The [integration tests](../../tests/gameplay_tags.rs) write replacement
tags into a pack and run each scenario four ways. They install it on a host,
reload vanilla, round-trip the host's resolved changes through the
`Packet::PackTags` codec into `Remote::set_tags` and clear the guest's tags.
Each scenario checks the changed and restored actions. This covers the
packet and guest installation in process. A live multiplayer session and
rendered or audible output were not checked. The
[existing pack tests](../../tests/pack_behaviour_tags.rs) also check that
vanilla and packs with no changed tags publish no overrides.

Only differences from built-in membership reach the compact lookup tables.
Unchanged entries use the game's existing decisions. Nested tags are
resolved before play, so a pack can override a parent independently of its
children. A tag alone cannot supply missing food effects, dye components,
block states, usable items or points of interest.

## Items and interactions

The evidence is in [gameplay_tags.rs](../../tests/gameplay_tags.rs) and
[the surface and movement cases](../../tests/gameplay_tags/surfaces.rs).

| Java decision | What the tests exercise |
| --- | --- |
| `AbstractHorse`, `Llama`, `Camel`, `CamelHusk`, `ZombieHorse` | `horse_food` for horses, donkeys and mules, `llama_food`, `camel_food`, `camel_husk_food` and `zombie_horse_food` gate mounting interactions, item consumption and existing feeding effects. Horse and llama love foods still need their specific effect. A tagged stick has no horse nutrition. The horse and llama, strider and zombie horse temptation checks follow their own resolved lists. |
| `AbstractNautilus`, `NautilusAi` | `nautilus_taming_items` gates attempts to tame a wild adult. `nautilus_food` controls feeding and `nautilus_bucket_food` controls the bucket result independently, including when a pack retains cod buckets as food but removes them from the bucket list. |
| `Dolphin`, `Tadpole`, `Sniffer`, `HappyGhast` | `fishes` changes a fed dolphin's growth, `frog_food` advances tadpole growth and `sniffer_food` in the offhand interrupts digging. `happy_ghast_food` for a ghastling or harnessed mount stays separate from `happy_ghast_tempt_items` for an unharnessed adult. |
| `Panda.canPickUpAndEat`, `Cat.mobInteract`, `Wolf.mobInteract` | `panda_eats_from_ground` changes pickup of the full stack with mob griefing enabled, independently of breeding. `cat_collar_dyes` and `wolf_collar_dyes` restrict the owner's recolouring action. A tagged stick still lacks a colour. |
| `Allay.mobInteract`, `CopperGolem.mobInteract` and `readyForShearing` | `duplicates_allays` checks dancing, consumption and cooldown. `axes` changes scraping and statue revival. `shearable_from_copper_golem` filters removal of the saved antenna stack, separate from equipping a poppy. The new item test uses a saved antenna slot. |
| `Drowned`, `AbstractSkeleton.wantsToPickUp`, `WitherSkeleton.canHoldItem` | `spears` changes actual pickup by drowned, skeletons, strays, bogged and wither skeletons. Zombies provide the control. Added `wither_skeleton_disliked_weapons` block that species' pickup. See the bow limitation below. |
| `Villager.wantsToPickUp`, `HarvestFarmland` | `villager_picks_up` and `villager_plantable_seeds` control separate decisions. Nutrition, profession requests and mob griefing still apply. A farmer loads inventory from a save and plants a pumpkin stem. A tagged stick cannot supply a crop. |
| `NoteBlock.useItemOn`, `LoomMenu` | `noteblock_top_instruments` passes a newly tagged top click to the item, including a thrown snowball and a placed torch. Removing a head loses that priority. The side still tunes. `loom_dyes` and `loom_patterns` gate slots and available results. The CLI test checks the banner, dye and pattern item after accepted and rejected uses. A pattern provider and dye colour are still required. |

### Sulfur cubes

`SulfurCube` consumes `sulfur_cube_food` as a baby and tests
`sulfur_cube_swallowable` for an adult's body item. The selectors under
`sulfur_cube_archetype/` are `bouncy`, `cold`, `explosive`, `fast_flat`,
`fast_sliding`, `high_resistance`, `hot`, `light`, `regular`, `slow_bouncy`,
`slow_flat`, `slow_sliding` and `sticky`. The tests swap an item into and
out of each selector, check the resulting body physics, ignite and reload
an explosive body, observe the cold body's Frost Walker event and shear
out a worn tool without losing its damage.

The 13 built-in types can overlap after replacement.
`ResourceManagerRegistryLoadTask.registerElements` and
`SulfurCube.collectEquipmentChanges` give the ordering and combination
rules. Resistance and bounce add before clamping, friction and drag
multiply, buoyancy combines, special effects persist and later push
settings take precedence. The tests combine effects on a book and check
an independently swallowable tool with neutral physics. This covers
item selectors for existing types. Custom archetype definitions and the
damage-type tag `sulfur_cube_with_block_immune_to` remain outside this work.

## Blocks

[Block and sensor tests](../../tests/gameplay_tags/blocks.rs) exercise the
following decisions.

| Java decision | What changes |
| --- | --- |
| `VibrationSystem`, `SculkSensorBlock.tryResonateVibration` | `occludes_vibration_signals` blocks travel between a source and listener. `vibration_resonators` re-emits the received frequency at a neighbour. The tests check a listener beyond the original signal. Dampening at source or listener stays separate. |
| `Entity` and `Player` step sounds, `Camel` and `CamelHusk` | `combination_step_sound_blocks` gives a primary step plus muffled ground, ahead of `inside_step_sound_blocks` which selects only the upper surface. `crystal_sound_blocks` selects the ground chime. `camel_sand_step_sound_blocks` changes the sand cue for both kinds. Tests inspect the decisions the audio client consumes. |
| `SnifferEggBlock`, `BeeGrowCropGoal`, `ZombieVillager` | `sniffer_egg_hatch_boost` changes the scheduled delay, including the saved tick. Removing wheat from `bee_growables` prevents bee growth while a retained crop grows. Unsupported additions stay inert. `speeds_up_zombie_villager_curing` changes the bonus from nearby blocks after loading a villager. |
| `WitherSkullBlock`, `Strider.tick` | `wither_summon_base_blocks` gates both dispenser preflight and the three-skull summon. `strider_warm_blocks` changes ridden speed. Actual lava contact still warms a strider, and a dry warm block does not become lava for navigation. |
| `BubbleColumnBlock.getColumnState`, `PotentSulfurBlock` | `enables_bubble_column_push_up` and `enables_bubble_column_drag_down` change generation seeds, propagation and collapse. Existing columns extend first and push wins on overlap. `causes_continuous_geyser_eruptions` and `causes_periodic_geyser_eruptions` change the water-covered state, with continuous first and fluid sources still required. |

[Teleport tests](../../tests/gameplay_tags/teleport.rs) cover
`LivingEntity.randomTeleport` and `Shulker.teleportSomewhere`.
`entities_can_teleport_to` chooses the first landing under the target.
`consumable_does_not_teleport_to`, `cat_does_not_teleport_to` and
`enderman_does_not_teleport_to` reject the floor or a block intersecting the
body. A rejected landing ends that attempt. The consumable helper serves
players and foxes, and the tag has no built-in file in 26.4. The tests
exercise chorus fruit, a cat's morning gift, an enderman escaping and
`shulker_does_not_teleport_to` on the actual attachment face. Liquid and
entity collision checks remain in place.

[Surface and movement tests](../../tests/gameplay_tags/surfaces.rs) cover
these additional uses.

| Java decision | What changes |
| --- | --- |
| `BlockTransformers`, `ReplaceDisk`, `SnowyBlock` | `air` above a target affects hoe, shovel and Frost Walker predicates. Glass in that tag still collides. `snow` controls the snowy state on grass, podzol and mycelium during neighbour changes. |
| `MinecartItem`, `PlaceMinecartDispenseBehavior`, `BaseRailBlock`, `MinecartTNT` | `rails` permits item placement and dispensing on a newly tagged flat base, protects it and its support from a primed cart and filters track following and connections. Travel still requires a rail shape. |
| `CampfireBlock`, `CandleBlock`, `CandleCakeBlock`, `AbstractThrownPotion` | `campfires`, `candles` and `candle_cakes` filter ignition and splash-water dousing of the supported states. `campfires` also changes hive smoke detection for lit campfires, candles and furnaces. `douses_campfires` controls hand use and one durability point on a damageable tool. Empty-hand candle use remains independent. |
| `VillagerGoalPackages`, `SleepInBed`, `JumpOnBed`, `CatSitOnBlockGoal` | `villagers_can_sleep_on_bed` filters home claims and sleeping, while `villager_babies_can_jump_on_bed` filters play. Adding stone does not create a bed POI. `beds` controls the head-half exception when a cat may sit on a bed explicitly named in `cats_can_sit_on`. |
| `DolphinJumpGoal`, `MoveControl`, `LocalPlayer.suffocatesAt` | Adding water to `blocks_dolphin_jump` prevents the leap while allowing swimming. `doors` and `fences` control jumping out of collision during steering. `causes_suffocation` affects the player's push toward open space, with collision still required. |
| `Block.isExceptionForConnection`, `AnvilMenu`, `FallingBlockEntity` | `shulker_boxes` changes fence, pane and wall connections and fence collision. `anvil` controls menu validity, wear after use and landing wear, independently of impact damage. It cannot give a new block a menu or gravity. |
| `ParrotWanderGoal`, `Ocelot.checkSpawnObstruction` | `logs` changes which perch a parrot flies toward. Actual leaf blocks remain a separate option. `leaves` changes ocelot spawning on jungle floors. |
| `EntityType.isBlockDangerous`, `NaturalSpawner`, `DismountHelper` | `fire` and `default_immune_to` change player dismount and spawn-cell safety. `fox_immune_to`, `polar_bear_immune_to`, `snow_golem_immune_to`, `stray_immune_to`, `wither_immune_to` and `wither_skeleton_immune_to` select separate exemptions in the spawn-cell check. A species with its own list does not inherit the default list. Fluids and full collisions remain independent. |

## Still open

- **Unwired Track 7 keys.** VoxelCraft's creeper has a proximity fuse but
  lacked Java's persistent player-ignition action; v1.14 Track 5 added it and
  `creeper_igniters` ([record](2026-12-22-v1.14-track-5-small-mob-rules.md)). `cauldrons` still does not raise path nodes in
  `PathNavigation.trimPath`. The vehicle-in-portal dismount fallback for
  `portals` and the separate world-generation tag consumers remain open.
  The two tree tags above cover only parrot flight and ocelot spawning.
- **Differences in the existing defaults.** The spear refusal still
  excludes the parched. Wither skeletons can already pick up bows and
  crossbows, so removing those built-in dislikes has no observable
  effect. The spawn-cell checks previously rejected the usual berry-bush,
  wither-rose and powder-snow hazards even for their exempt species.
  This change covers added exemptions and their removal on reload.
  It leaves the earlier result
  for unchanged entries and does not change contact damage, mob freezing
  or Breeze long jumps. These tests call the spawn-cell predicate. They
  do not show that each species spawns by that route. For example, natural
  fox spawning skips the ground-placement predicate. The player
  suffocation check here is the push out of collision, with no new damage
  source. Only additions to `blocks_dolphin_jump` alter the existing
  water check. It still needs water and two clear spaces above it.
- **Item and block capabilities.** There is no new per-item nutrition
  table. The ordinary horse's missing carrot effect came with v1.14 Track 5.
  `bee_growables` can suppress existing crop growth. It cannot provide
  growth steps for additions.
  The game still requires a plantable item, a crop with a growth step,
  a real bed POI, or a provider with a pattern or colour where those are
  needed. Trader llamas have no mount feeding action here.
  The existing limit on dousing a campfire from below remains. Other
  blocks with a `lit` property do not acquire lighting, extinguishing,
  cooking or smoke behaviour merely from a tag. The `fire` checks here
  are for hazard decisions. Ordinary fire spreading and water bottles
  destroying fire cells still use the physical block.
- **Timing and presentation.** A tag reload changes the next decision
  that reads it. It does not globally rescan or retick loaded blocks,
  replace already scheduled hatch delays or regenerate terrain. The
  existing step-sound fallbacks, teleport bounds and shape rules remain.
  The work does not change the set of built-in head items, add note
  instruments or replace the ordinary note-block placement fallback.
- The Track 7 limits for `fall_damage_resetting` and
  `washed_away_by_fluids` still apply. Loot, validation, commands, goat
  ramming and the separate tag publication and memory work are outside
  this change.

## Checks

The following reproduces the targeted Linux checks in the project's Boat
sandbox with Rust 1.100.0. The wrapper fetches locked crates through
Socket Firewall and runs Cargo offline. Socket Firewall Free does not
cover rustup.

```bash
targets=( gameplay_tags pack_behaviour_tags pack_tags_26_4
  pack_dispense_behavior shared_use shared_placement minecarts mount_placement
  mounts_and_water mounts_and_water_3b copper_golem_survival bees anvil_naming
  mob_navigation mob_navigation_swim_fly workstations java_workstations
  game_events java_wither_beacon java_mob_equipment lan_loopback
  java_dyed_items)
filters=( entity::animals:: entity::panda:: entity::mounts:: entity::nautilus::
  entity::happy_ghast:: entity::frog:: entity::fox:: entity::sniffer::
  entity::sulfur_cube:: entity::villager entity::zombie_villager::
  entity::wither:: entity::shulker:: entity::nether:: entity::mob_combat::
  entity::monster_spawns:: entity::spawn_rules:: entity::mob_steps::
  entity::mob:: entity::path:: entity::minecart:: entity::copper_golem::
  world::bubble:: world::potent_sulfur:: world::sniffer_egg::
  world::vibration:: world::sculk:: world::bees:: world::rails:: world::snowy::
  world::shape:: world::frosted_ice:: world::dismount:: world::fire::
  world::utilities:: world::colour_blocks:: world::dispensing::
  world::explosion:: world::falling:: player::travel::
  content::banner_patterns:: content::chorus:: content::interaction::
  session::allay:: session::copper_golem:: session::interact:: enchant::
  datapack::game_tags:: physics:: world::block:: world::minecart::
  world::redstone:: agent::)
printf -v tests ' --test %s' "${targets[@]}"
ci="--profile ci --locked"
changed="--test gameplay_tags --test pack_behaviour_tags"
headless="--no-default-features"
scripts/boat-check.sh -- "\
cargo clippy $ci --lib --bin voxelcraft $changed -- -D warnings &&
cargo test $ci $tests -- --quiet &&
cargo test $ci --lib -- --quiet ${filters[*]} &&
cargo test $ci --bin voxelcraft -- --quiet audio:: app::workstations:: app::items:: app::pad_menu:: &&
cargo clippy $ci $headless --lib $changed -- -D warnings &&
cargo test $ci $headless $tests -- --quiet &&
cargo test $ci $headless --lib -- --quiet ${filters[*]}"
```

Both Clippy commands passed with warnings denied. All 22 integration
targets passed in both configurations, with 236 passes and two ignored
navigation probes per run. The 40 gameplay cases above are included.
The six existing LAN loopback tests check the transport separately from
the in-process gameplay scenarios.

The library selection passed 1,100 tests in each configuration. The
client binary selection passed 68 tests. The four library timing probes
and the two audio timing and memory probes are marked ignored.

The additional packet and receiver checks passed (two client and 37
library tests). The initial generated-terrain probes both hit their
60-second streaming deadline before navigation began. Cargo stopped
after the Overworld failure, so the Nether probe was run separately.

```bash
scripts/boat-check.sh -- 'cargo test --profile ci --locked --bin voxelcraft -- --quiet app::lan::pack_parts:: &&
cargo test --profile ci --locked --lib -- --quiet lan:: datapack::active:: &&
cargo test --profile ci --locked --no-default-features --test mob_navigation --test mob_navigation_swim_fly -- --ignored --nocapture'
scripts/boat-check.sh -- 'cargo test --profile ci --locked --no-default-features --test mob_navigation_swim_fly -- --ignored --nocapture'
```

The [Overworld](../../tests/mob_navigation.rs) and
[Nether](../../tests/mob_navigation_swim_fly.rs) fixtures polled
`World::is_idle`, which includes active fluids, without ever advancing
the generated water, lava or bubble column queues. They now tick fluids
during streaming as [the headless simulation](../../tests/headless_simulation.rs)
does. The timeouts, worlds, actor logic and navigation checks are unchanged.

```bash
nav="--test mob_navigation --test mob_navigation_swim_fly"
ci="--profile ci --locked"
headless="--no-default-features"
scripts/boat-check.sh -- "\
cargo clippy $ci $headless $nav -- -D warnings &&
cargo test $ci $headless --no-fail-fast $nav -- --include-ignored --nocapture &&
cargo clippy $ci $nav -- -D warnings &&
cargo test $ci --no-fail-fast $nav -- --include-ignored --nocapture"
```

Clippy and all 12 tests, including both previously ignored probes, passed
in both configurations. In each seed 7 run, eight of the 15 zombies
spawned on dry ground reached the player. Of 40 striders, 20 started
ashore and 20 on the sea. After 30 simulated seconds 35 were in lava.
These are observations of the generated terrain, with no timing threshold.

```bash
scripts/boat-check.sh -- 'cargo test --profile ci --locked --no-default-features --test headless_simulation --test entity_storage --test save_compat -- --quiet'
```

The extra headless run passed five simulation tests, four entity storage
tests and four save compatibility tests. The manual chunk-sync timing
test and live game save cycle stayed ignored.

Local `cargo fmt --check`, `git diff --cached --check` and
`python3 tools/check_doc_links.py docs/verification/2026-12-21-gameplay-tags.md`
passed. The Java reference sandbox was deleted after the comparison and
`scripts/boat-check.sh --done` deleted the Rust sandbox. Full CI runs on
the integrated change. Owner play, the Mac client and physical audio
output remain unverified.
