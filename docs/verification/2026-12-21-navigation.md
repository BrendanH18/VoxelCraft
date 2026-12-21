# Navigation and combat movement follow-ups, 2026-12-21

This follows the [14 December mob AI record](2026-12-14-v1.12-track-5-mob-ai.md#still-open)
for MOB-02a and the Wither part of MOB-02d. The changes affect simulation.
They add no item, block, state, texture or protocol IDs. No persisted field
or enum order changed.

## Reference

I used the Java 26.4 server sources and data in the `voxelcraft-javaref`
Boat snapshot for behavior, including these classes and tags.

- Goat selection and movement use `Goat`, `GoatAi`, `PrepareRamNearestTarget`,
  `RamTarget`, `CountDownCooldownTicks`, `TemptingSensor`,
  `NearestLivingEntitySensor`, `TargetingConditions`, `WorldBorder`,
  `WalkTarget`, `BlockPosTracker`, `MoveToTargetSink`, `PathNavigation` and
  `WalkNodeEvaluator`.
- Impact and saving use `LivingEntity`, `ArmorStand.hurtServer`,
  `MemoryModuleType`, `#snaps_goat_horn`, `#no_anger` and
  `#can_break_armor_stand`.
- Nether decisions use `PiglinAi`, `PiglinBruteAi`, `HoglinAi`,
  `PiglinSpecificSensor`, `HoglinSpecificSensor`, `Zoglin`,
  `SetWalkTargetAwayFrom`, `BecomePassiveIfMemoryPresent`,
  `BackUpIfTooClose`, `SetWalkTargetFromAttackTargetIfTargetOutOfReach`,
  `BehaviorUtils`, `MeleeAttack`, `CrossbowAttack`, `CrossbowItem`,
  `MoveControl`, `#hoglin_repellents` and `#piglin_repellents`.
- Wither tracking follows `WitherBoss` and `RangedAttackGoal`.

I compared the main activities with 26.3 in the same snapshot. The run-up,
cooldown and movement ranges agree. For shields, 26.4 tests the presence of
a blocking result where 26.3 checked for positive blocked damage. The tests
cover an ordinary shield facing toward and away from the ram. No reference
source or assets are included here.

## Goat ram

[The activity](../../src/entity/animals/ram.rs) uses the existing ground
navigator, look target and brain walk sink. It replaces the stationary-player
timer and direct steering. The live target and both walks are transient.

- At acquisition, choose the nearest visible combat target. Check teams,
  visibility modifiers, difficulty for players, entity ticking and the full
  bounding box against the world border. Exclude goats and ghasts. Armor
  stands require mob griefing. Temptation, breeding, panic and a jump in
  flight prevent a new approach.
- From a stable target cell, scan up to seven cells north, east, south and
  west. Keep the last supported cell with zero path malus in each continuous
  lane of at least four steps. Try the ends in squared-distance order, keeping
  cardinal order for ties. A partial path cannot qualify. Reuse the first
  complete path for the approach at speed modifier 1.25.
- Track the same player or mob by identity during a detour, including when
  an obstacle hides it. A change of target cell restarts the choice and
  wind-up within the original 160-tick budget. At the start cell the goat
  lowers its head for 20 ticks. The prepare sound marks commitment.
- Walk at modifier 3.0 toward the far edge of the chosen target cell. The
  walk uses the floored block position. The shove uses the original edge
  and start block. A dodge can miss and another eligible body can intercept.
  Losing the walk or reaching the 200-tick charge limit ends the attempt.
- Body contact precedes the check for a horn-breaking block in the
  horizontal direction of travel, at foot or head height. An adult with
  a horn can lose one and drop its matching instrument. A hit applies
  no-aggro damage, then a separate shove even if the hurt cooldown refused
  the damage. Adult and baby base damage is 2 and 1 respectively. The
  shove scales with movement speed, Speed and Slowness, age, blocking
  direction and knockback resistance.
- New goats start at 600–6000 ticks. Failed preparation costs 600 ticks
  for ordinary goats or 100 for screamers. Once committed, a hit or miss
  rolls 600–6000 or 100–300 ticks respectively. The existing
  `ram_cooldown` field still stores seconds. At 20 Hz the countdown uses
  whole ticks. Reload keeps the horns, instrument, variant and cooldown,
  and discards any in-progress walk, head lowering and target.

[Goat tests](../../src/entity/animals/ram/tests.rs) run the entity update on
flat terrain, a detour, a trench and obstructed lanes. They also exercise
target movement, removal and index reuse, a streaming boundary, a box
straddling the border, shield angles, damage immunity, resistance, effects,
attribute changes, timeouts and save/reload during both phases and after
a horn breaks.

## Shared movement, Nether mobs and the Wither

- [MoveToTargetSink](../../src/entity/mob/brain_walk.rs) keeps the first
  unreachable timestamp while it follows partial paths. A complete plan
  clears it. Only the navigator's stuck result starts a retry delay.
- [Crossbow piglins](../../src/entity/mob/nether_ai.rs) use a tracked walk
  when occluded or at least seven blocks away. They can shoot strictly
  inside eight blocks in sight, including during the last block of approach.
  Inside five with sight and no walk target they face their aim and strafe
  backward at input −0.75. These are three-dimensional distances.
  The ground controller accepts only a `WALKABLE` strafe destination.
- [Nether sensing](../../src/entity/nether.rs) refreshes live combat and
  threat positions between scans. A missing mob cannot cause a victory
  walk. A dead target can. Melee needs sight. A zoglin filters hidden
  targets before choosing the nearest. Piglins distinguish the nearest
  visible zombified mob from a nemesis and respect the different priorities
  for adults, babies and brutes.
- Both repellent sensors search in Manhattan order within 8 blocks
  horizontally and 4 vertically. An unlit soul campfire does not repel.
  Hoglin pacification expires after 200 ticks and repeated sightings
  during that memory do not reset it.
- [Retreats](../../src/entity/nether/retreat.rs) use the latest visible adult
  counts. Outnumbered adult hoglins retreat when striking a piglin, baby
  hoglins when hurt, and outnumbered ordinary piglins when hit by a hoglin.
  Visible adult peers of the same species can join and choose a nearer
  threat. Brutes count for piglins but do not join the retreat. The walk
  tests cover the strict start distances, speed modifiers and interruption
  rules below. A walk can continue after the threat is gone.

| Walker | Avoids | Start inside (blocks) | Speed modifier | May replace a walk |
| --- | --- | ---: | ---: | --- |
| Piglin | Threat | 12 | 1.0 | Yes |
| Piglin | Repellent | 8 | 1.0 | No |
| Hoglin | Threat | 15 | 1.3 | No |
| Hoglin | Repellent | 8 | 1.0 | Yes |
| Idle adult hoglin | Adult piglin | 8 | 0.4 | No |

The [Wither ranged goal](../../src/entity/wither/goals.rs) can retain a
living target while navigation continues after the selector drops it.
It refreshes the mob by uid, aims at its current position and suppresses
shots at a lost, dead or inactive target.

## Targeted checks

The combined Boat run used `scripts/boat-check.sh --` with these commands
chained in order. The script fetched locked crates through `sfw` and kept
Cargo offline for the checks. Socket Firewall Free does not cover rustup.

```sh
cargo test --profile ci --locked --lib entity:: --quiet
cargo clippy --profile ci --locked --lib -- -D warnings
cargo clippy --profile ci --locked --no-default-features --lib -- -D warnings
cargo test --profile ci --locked --no-default-features --lib entity:: --quiet
cargo test --profile ci --locked --test mob_navigation --test mob_navigation_swim_fly --test java_knockback --test java_wither_beacon --test simulation_activity --test headless_simulation --quiet
```

| Check | Result |
| --- | --- |
| Default entity tests | 1,680 passed, 5 ignored |
| Headless entity tests | 1,679 passed, 4 ignored |
| Library Clippy in both configurations | Passed with warnings denied |
| Six integration targets | 69 passed, 3 ignored |

Local `cargo fmt --check`, `git diff --check` and
`python3 tools/check_doc_links.py` passed. The full cross-platform suite
remains the CI gate.

## Boundaries of the evidence

The checks exercise simulation and persistence. The owner's play and
client visuals remain unverified. The change keeps VoxelCraft's existing
sensor cadence, same-tick walk dispatch, collision model and projectile
timing. It does not replace all goat or Nether activities with a new brain
scheduler. Preparation rechecks target validity on every update and
recovery explicitly releases the walk. Simultaneous contact follows local
entity traversal order. Armor stands use their position as a tracker and
have no horizontal motion here. The elder guardian fatigue display and
the older record's non-navigating wander and inactive caravan paths are
outside this work.
