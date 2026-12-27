# VoxelCraft documentation

[Project README](../README.md) · [Contributing](../CONTRIBUTING.md)

## Goals, status and planned changes

- [Roadmap](roadmap.md): authoritative scope, dependencies and completion criteria.
- [Worlds made by players](verification/2026-12-24-v1.15-integration.md)
  tracks the v1.15 work on custom dimensions, map making, entities
  and independent split-screen and CLI travel. The [combined results](verification/2026-12-25-v1.15-integration.md#combined-results)
  include rendering checks and the [upgrade from 1.14](verification/2026-12-25-v1.15-integration.md#bringing-a-114-world-into-115).
- The [code audit](verification/2026-12-26-code-audit.md) records eleven
  fixes and the code removed. The [first follow-up](verification/2026-12-26-v1.15-reliability.md)
  and [second follow-up](verification/2026-12-27-v1.15-audit.md) cover the
  individual findings. The second round includes the latest
  [save cycles](verification/2026-12-27-v1.15-audit.md#save-and-upgrade-checks),
  [screenshots](verification/2026-12-27-v1.15-audit.md#screenshots) and
  [targeted checks](verification/2026-12-27-v1.15-audit.md#combined-checks).
- The [three-month build](roadmap.md#three-month-build) and its
  [integration record](verification/2026-12-21-three-month-build.md)
  cover pack recovery, released saves, multiplayer and gameplay changes
  in 1.12.
- [v0.18 presentation and performance scope](roadmap.md#v020-scope-presentation-and-performance):
  the graphics/UI review, work order and validation needs within M7.
- [Requirement inventory](requirements.md): every core requirement as its own row,
  with state, owning release, evidence and acceptance cases.
- [Published updates](delivery-records.md#published-updates) lists when each
  version became available to players and which milestones shipped together.
  The [delivery records](delivery-records.md) include earlier assessments and
  the original scopes.
- [Restructuring plan](restructuring.md): planned verification, content, gameplay,
  asset and module changes, including how to retain pending v0.7 work.

Neither a planned task nor a historical release report establishes verified parity.

## Playing

- [Updating VoxelCraft](updates.md): the in-game updater (v0.10 and later)
  and upgrading by hand from older versions.
- [Saves and save compatibility](saves.md): the 1.0 policy, which saves open,
  the region files unloaded chunks live in, migration, unknown data, backups
  and recovering a damaged save.
- [Gameplay](gameplay.md) and [survival items](survival-items.md).
- [Custom dimensions](custom-dimensions.md) includes an example pack, a
  data-only mod, travel commands and how to restore a missing level.
- [Map making](map-making.md) shows how to mark out a room, save a
  structure and place it in another level.
- [Game rules](game-rules.md): every Java 26.3 rule with its type, default,
  legacy name and what VoxelCraft enforces.
- [Colours](colors.md), [bastions](bastions.md) and [Nether biomes](nether-biomes.md).
- [Overworld terrain](overworld-terrain.md), [structures](overworld-structures.md)
  and [aquatic mobs](aquatic-mobs.md).
- [Mob parity](mob-parity.md), [Nether mobs](nether-mobs.md) and [redstone](redstone.md).
- [Player rendering](player-rendering.md), [music](music.md) and [particles](particles.md).

Feature guides describe their documented implementation and limitations. Use the
roadmap and recorded checks to assess completeness against the current target.

## Engineering and delivery

- [Making a mod](modding.md): from an empty folder to a mod that runs.
- [Mods](mods.md): what a mod is, every event and operation, and the limits.
- [Agent instructions](../AGENTS.md) and [engineering guide](agent-guide.md).
- [Architecture](architecture.md), [development tools](development.md) and
  [hosted agents/commands](agents.md).
- [Release guide](releases.md).
- [Dated performance investigation](performance-2026-10-07.md).
- [Loading, ticks and drawing performance](verification/2026-12-16-loading-ticks-and-drawing.md):
  what made loading 6 to 16 times faster and frames 2 to 3 times, with the
  measurements, output checks and memory cost.
- [Launch, idle use and menus](verification/2026-12-17-launch-and-menus.md):
  a launch 2.8 times faster, a paused game ten times lighter, the plainer
  menus and where they differ from Java.
- [Art and UI guide](art-and-ui.md): v0.18's style contract (pixel grid,
  colour pipeline, palette and contrast, material patterns, glyph metrics,
  components and progress icons), with the
  [comparison scenes](development.md#comparison-scenes) and
  [screenshots on Boat](development.md#screenshots-on-boat) that check it.
- [Enhanced graphics](graphics.md): the effects and their settings, the HDR
  frame, shader inputs, device requirements and the rules an effect follows.
- Enhanced graphics records, [round 1](verification/2026-12-20-enhanced-graphics.md)
  and [round 2](verification/2026-12-21-enhanced-graphics-round-2.md): what
  each effect draws, Classic's unchanged pixels, GPU time per effect on a
  rented card, and what wasn't checked.
- [Graphics overhaul](verification/2026-12-13-graphics-overhaul.md)
  shows the changes to windows, hands, sunlight, rivers, characters and
  menus, with the settings, workload measurements and device checks.
- [Graphics and rendering audit](verification/2026-12-13-graphics-rendering-audit.md)
  covers the v1.11 frame, reproduced glass defects, geometry and texture
  limits, lighting experiments and proposed overhaul.
- [Earlier graphics and UI review](verification/2026-11-05-graphics-ui-review.md):
  source/scripted-scene observations, evidence limits and the v0.20 plan review.
- [Initial v0.7 assessment and first correctness fixes](verification/2026-10-12-v0.7-assessment.md):
  tested commits, reference failures, regression/save checks and remaining acceptance work.
- [Content and original asset integrations](verification/2026-10-12-content-and-assets.md):
  reference-backed building/plant fixes and embedded resource/restart evidence.
- [Turtle equipment and dual-effect potions](verification/2026-10-12-turtle-equipment.md):
  helmet, brewing, splash geometry and save compatibility; remaining player acceptance.
- [Complete fuel inventory](verification/2026-10-12-fuel-inventory.md):
  implemented fuel integrations and the explicit missing-registration inventory.
- [Shared player sessions and consumption](verification/2026-10-13-player-session.md):
  actor ownership, reference timing, interruption/death and persistence checks;
  remaining shared-action extraction and player acceptance.
- [Shared mining transactions](verification/2026-10-13-shared-mining.md):
  reference reach, progress, fatigue and ice support; input interruption,
  partner removal and process-restart evidence; remaining acceptance.
- [Shared block placement](verification/2026-10-13-shared-placement.md):
  actor-owned validation, paired blocks, low-cube targeting and process-restart
  checks; remaining shape/state and ordinary-player acceptance.
- [Shared melee](verification/2026-10-13-shared-combat.md): actor-owned attacks,
  Java attack-strength charging, reference reach and tool attributes, the
  crosshair attack indicator, and copper tools, armor and nuggets; spears and
  ordinary-player acceptance remain.
- [Bucket review fixes](verification/2026-10-13-review-bucket-fixes.md): shared
  use-priority ordering, Adventure denial and Java hit-face pouring.
- [Mining review fixes](verification/2026-10-13-review-mining-fixes.md): shared
  destroy delay, progress keys, door/plant drop rules, Creative egg/sword and Haste.
- [Stabilisation pass](verification/2026-11-09-stabilisation-pass.md): the
  first agent run of v0.14 to v0.16, with scripted captures of villages,
  outposts, cities, trial chambers and the new mobs.
- [Stabilisation captures](verification/2026-11-10-stabilisation-captures.md):
  bastions, Nether fossils, a desert well, buried treasure, a cold ocean
  ruin, cut-away trail ruins and the v0.16 items, with the defects they found.
- [Drawable waits, 2026-11-14](verification/2026-11-14-drawable-wait.md):
  GPU timing shows the gate's slow frames waiting 8–9 ms for a drawable
  with about 2 ms of GPU work, most likely on the macOS compositor;
  offscreen, the game's own frames pass in four scenes, and texture paging
  is not the regression.
- [v0.14 gate run, 2026-11-14](verification/2026-11-14-gate-run.md): at
  `1ee87eb1` every scene but streaming meets the 120 FPS, 8.33 ms p99 gate
  offscreen and has no frame over 50 ms windowed. Streaming's stalls were
  explorer maps drawn on the main thread, now drawn on workers.
- [v0.14 tag gate run, 2026-11-16](verification/2026-11-16-tag-gate-run.md):
  at `45870304` every scene, streaming included, meets the 120 FPS, 8.33 ms
  p99 gate offscreen and has no frame over 50 ms windowed.
- [Build-5000 campaign, from 2026-11-12](verification/2026-11-12-build-5000/README.md):
  how the owner's request for 5,000 features is cut into slices, checked
  against the Java reference and counted, with a record and ledger per slice.
- [Gate run, 2026-11-11](verification/2026-11-11-gate-run.md): hands-on
  play of the jukebox and save and reload, the effect-swirl fix, and a full
  windowed scene run that fails the 240 FPS gate on drawable waits.
- [Streaming biome queries and GEN-07](verification/2026-11-09-streaming-biomes-and-gen07.md):
  worker-retained terrain heights, city/trial order coverage, limited Terra play
  and short M5 comparison runs; performance acceptance remains open.
- [Gameplay skylight and cave spawning](verification/2026-10-13-lighting-spawning.md):
  propagated sky light, cave/torch/reference scenarios, clock/weather inputs and
  Overworld/End process-restart checks; remaining shape and spawn differences.
- [v0.7.0 play-test checklist](verification/2026-10-14-v0.7.0-playtest.md):
  the manual pass to run before tagging v0.7.0.
- [v0.7.0 defect inventory](verification/2026-10-13-v0.7-defect-inventory.md):
  the release checklist of every known defect and Java difference in existing
  features, with sizes and sources.
- [Shared right-click use chain](verification/2026-10-13-shared-use.md):
  one session use chain for desktop and CLI, outcome reporting, CLI and rider
  behavior changes and remaining Adventure-mode difference.
- [Lighting and spawning review fixes](verification/2026-10-13-review-lighting-fixes.md):
  spawn-point exclusion, thunder/rain thresholds, detectors, conductor start
  cells, incremental LAN replica relight with measured cost; End ambient gap.
- [World, lighting and structure fixes](verification/2026-10-13-world-fixes.md):
  growth light, igloo depth, entity/particle skylight and v0.7.0 follow-ups,
  each with its outstanding acceptance checks.
- [Amethyst geodes](verification/2026-10-13-amethyst-geodes.md):
  Java 26.3 geode feature parameters, wall bud states 2400–2415, layout/bud/
  chunk-order tests, benchmark and remaining differences.
- [Content review fixes](verification/2026-10-13-review-content-fixes.md):
  dark/pale oak 2x2 growth, complete reference fishing loot, sponge draining,
  armor reach and separate-process lock evidence; remaining differences.
- [M5 scene baseline](verification/2026-10-13-m5-baseline.md):
  first recording of all five initial scenes and its raw frame samples,
  corrected as invalid (paused, occluded-window and population-loss runs);
  it must be re-measured.
- [Benchmark harness review fixes](verification/2026-10-13-review-bench-fixes.md):
  pause/tick/presentation/population validity checks, input isolation, no saves,
  terrain-following cameras, telemetry and runner gate fixes; proposed roadmap text.
- [Mob ground navigation](verification/2026-10-14-mob-navigation.md) and
  [swimming, flying and climbing](verification/2026-10-14-mob-navigation-swim-fly.md):
  Java 26.3 evaluators, path search and recomputation, with benchmarks.
- [Strider lava paths](verification/2026-10-15-strider-lava-paths.md):
  `StriderPathNavigation`, `StriderGoToLavaGoal`, the half-block lava standing
  height and a generated-Nether scene.
- [Mob goals and movement](verification/2026-10-17-mob-goals-movement.md) and
  [swimmer and flyer movement](verification/2026-10-19-swimmer-flyer-movement.md):
  the goal selector and shared movement goals, then each swimmer's, the
  ghast's and the blaze's 26.3 move control, travel and goals, with timings.
- [Natural spawning](verification/2026-10-14-natural-spawning.md) and
  [spawn categories](verification/2026-10-15-spawn-categories.md): Java's
  `NaturalSpawner` ring, caps, despawning and biome spawn lists.
- [Block shapes, light and interaction](verification/2026-10-14-block-shapes-light-interaction.md):
  face-mask light occlusion, gameplay-light meshes and outline targeting.
- [Loaded-region activity and save integrity](verification/2026-10-14-simulation-activity-save-integrity.md):
  simulation distance tickets, sleeping work and saved delays.
- [M5 scene baseline, second run](verification/2026-10-15-m5-baseline.md):
  12 of 15 valid runs, uncapped presentation, streaming stalls, and the two
  harness defects it exposed.
- [M5 scene baseline](verification/2026-10-16-m5-baseline.md): the first
  valid reference baseline (15/15 runs); the gate fails in streaming, which
  stalls every 32 blocks.
- [Death, pause and mid-motion saves](verification/2026-10-15-death-pause-save-scenarios.md):
  the shared death and respawn step, the pause rule and cross-process piston
  and repeater saves.
- [In-game updater](verification/2026-10-22-in-game-updater.md): the v0.10
  updater's tests, a real Mac update and rollback, and what is unverified.
- [v0.11 menu frame time](verification/2026-10-24-v0.11-menu-frame-time.md):
  the menu and title benchmark scenes, a first run held to the display's
  120 Hz that doesn't count toward the gate, and a check that the cap isn't
  in the code.
- [v0.12 registry audit](verification/2026-10-23-v0.12-registry-audit.md):
  Java 26.3 blocks VoxelCraft lacks, sorted by release, and the state budget.
- [32,768-state capacity raise](verification/2026-10-25-state-capacity-32768.md):
  v0.12's item 0, with `VXC4` chunk files, 4096 texture layers and the
  benchmark comparison.
- [v0.12 wood](verification/2026-10-25-v0.12-wood.md): track 1's 112
  blocks (log axes, stripped logs and wood, switches, signs, shelves and
  the chiseled bookshelf), their IDs, Java rules and gaps.
- [v0.12 stone and minerals](verification/2026-10-25-v0.12-stone.md):
  track 2's 67 blocks, their IDs, recipes, slime and tinted glass
  behaviour, the retired invented blocks and what remains.
- [v0.12 copper](verification/2026-10-25-v0.12-copper.md): track 3's 57
  unwaxed copper blocks at four oxidation stages, scraping and bulbs.
- [v0.12 colour](verification/2026-10-25-v0.12-colour.md): track 4's 131
  blocks (wool and concrete stairs and slabs, candles, candle cakes,
  banners, the straw bed) and cushions, their IDs, sources and gaps.
- [v0.12 utilities and special blocks](verification/2026-10-25-v0.12-utilities.md):
  track 5's 55 blocks and the item frame, painting and armor stand
  entities, their IDs, Java rules, checks and what remains.
- [v0.12 data pass: recipes](verification/2026-10-27-v0.12-data-recipes.md):
  every crafting, cooking, stonecutting and smithing recipe compared with
  Java 26.3, the fixes and the allow-list.
- [v0.12 data pass: drops](verification/2026-10-27-v0.12-data-drops.md):
  every registered block's drops per state and tool against Java 26.3's
  loot tables, and what changed.
- [v0.12 data pass: mining, fuel, compost and repair](verification/2026-10-27-v0.12-data-blockdata.md):
  hardness, harvest rules and dig speed per state, fuel values, compost
  chances and repair materials against Java 26.3.
- [v0.12 explosions, frame signals, LAN decor and ender chests](verification/2026-10-27-v0.12-explosions.md):
  Java 26.3 explosion rays, blast resistance and explosion loot, item frame
  comparator output, LAN decorations and ender chests for every player kind.
- [v0.12 materials frame time](verification/2026-10-27-v0.12-materials-frame-time.md):
  the `materials` benchmark scene and a first run that doesn't count yet.
- [v0.12 double chests and explosions destroying drops](verification/2026-10-28-v0.12-double-chests.md):
  Java 26.3 chest pairing, the shared 54-slot container, copper pairs and
  blocked chests, and dropped items and orbs destroyed by explosions.
- [Finishing v0.12](verification/2026-10-29-v0.12-finish.md): sign editing
  on every input path, lodestone compasses, slime for mobs and items, arrows
  hitting vehicles and decorations, cauldrons putting out fires, the
  hidden-window memory fix, frame-time runs and profile, and what moved out
  of v0.12.
- [Entity drawing and tick frame time](verification/2026-11-09-entity-frame-time.md):
  what the slowest frames do, mob boxes drawn as GPU instances, random
  block ticks by table, and offscreen before/after runs that are not gate
  evidence.
- [v0.13 density terrain](verification/2026-10-30-v0.13-density.md):
  generation 2's 3D density field, surface rules, caves and aquifers.
- [v0.13 underground](verification/2026-10-30-v0.13-underground.md): glow
  lichen and the sculk blocks, the deep dark, springs and the ore pass.
- [v0.13 trees and features](verification/2026-10-30-v0.13-trees.md):
  giant spruce and jungle trees, the new plants and biome features.
- [v0.13 carried items](verification/2026-10-30-v0.13-carried.md): bubble
  columns, the flammability review, the off-hand, shields and totems.
- [v0.13 integration](verification/2026-10-30-v0.13-integration.md):
  save/reload of both generations, chunk generation speed and the owner's
  play.
- [v0.14 jigsaw villages](verification/2026-11-03-v0.14-jigsaw-villages.md):
  world generation 3, the jigsaw engine, template-built villages, the
  GEN-07 cross-order corpus and the generation 2 golden hash.
- [v0.14 outposts and bastions](verification/2026-11-03-v0.14-outposts-bastions.md):
  template-built pillager outposts and bastion remnants.
- [v0.14 ruined portals and buried treasure](verification/2026-11-03-v0.14-portals-treasure.md):
  Overworld and Nether ruined portals, beach treasure and their loot.
- [v0.14 fossils, wells and trail ruins](verification/2026-11-03-v0.14-fossils-wells-trail-ruins.md):
  Overworld and Nether fossils, desert wells and buried trail ruins.
- [v0.14 maps and loot](verification/2026-11-03-v0.14-maps.md): maps,
  explorer maps, cartographer trades and Java loot random sequences.
- [Game rules and difficulty](verification/2026-10-17-game-rules-difficulty.md):
  the 26.3 rule registry, damage-type rules, Peaceful regeneration and the
  difficulty effects checked against the reference.

## History

[Archived roadmaps and task briefs](archive/README.md) preserve earlier decisions,
allocations and review reports. They are superseded historical records, not
current instructions or a second roadmap.
