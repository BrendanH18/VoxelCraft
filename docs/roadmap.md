# VoxelCraft roadmap

[← Back to VoxelCraft](../README.md) · [Documentation index](README.md) · [Contributing](../CONTRIBUTING.md) · [Architecture](architecture.md) · [Development](development.md)

**What can players download?** [Latest public release](https://github.com/BrendanH18/VoxelCraft/releases/latest)
· [Publication times and bundled versions](delivery-records.md#published-updates)
· [Implementation and play evidence](#release-plan)

## Current plan — updated 2026-11-13

Build a faithful recreation of modern Minecraft Java single-player gameplay
in Rust. Version 1.0 must deliver complete core survival, building,
exploration and progression, with very high quality and performance.
Match Java's mechanics, terrain generation and structure layouts as exactly
as practical. Multiplayer follows the single-player 1.0 milestone.

Reference hardware is an M5 MacBook Pro. The performance requirement
is **120 FPS minimum at 1920 x 1080 physical pixels and a 256-block view
distance** (Java's 16 chunks; VoxelCraft's current `--rd 8`), measured on
the game's own frames (owner, 2026-11-14; it was 240 FPS before, see
[§6.1](#61-reference-configuration-and-frame-time-gate)). Also measure
native-resolution performance; a native-resolution numerical gate is not yet
specified. Since 2026-11-27 this is no longer measured for each release
(owner; see below).

Original handmade textures, models, sounds and music are allowed when they
improve quality. Keep procedural generation where it is useful. All
implementation and shipped assets remain original or appropriately licensed.

A feature is complete only after correctness checks, player testing and
save/reload checks; the owner's play covers its performance (owner,
2026-11-27). Dates remain flexible.
Milestones follow dependencies and acceptance evidence, not a fixed release
calendar or the number of implementation tasks completed.

Immediate order:

1. M0: establish the reference version, requirement inventory and test/benchmark fixtures.
2. M1: correct the simulation, player, lighting, spawning, navigation and save foundations.
3. M2: complete block/item families and their gameplay integrations.
4. M3: match Java terrain, features, structures and exploration.
5. M4: complete mobs, animals, villages, farming, travel and weather interactions.
6. M5: verify the entire survival and equipment progression.
7. M6: complete core automation, workstation and storage behavior.
8. M7: finish presentation, usability, stability and the 1.0 acceptance pass.

Releases follow the [release plan](#release-plan): small, themed versions from
v0.8 to v1.0, taken in order with no dates. Work on the earliest unreleased
version; v1.0 is everything in this roadmap.

**Performance (owner, 2026-11-27): no more frame-time runs.** The owner
is happy with the game's performance and dropped the benchmark runs from
releases. No release, v1.0 included, waits for the offscreen or windowed
suites on the reference Mac, and the runs v0.16, v0.17 and v0.18 left
owed to v1.0 (with PERF-03 and the v0.11 and v0.12 runs they carried) are
dropped rather than run. Performance problems are reported as
[GitHub issues](https://github.com/BrendanH18/VoxelCraft/issues) and
measured and fixed when they come in; the benchmark tools and CI's
headless benchmark stay for that. PERF-01 to PERF-03 stay Verified on
their recorded runs. This replaces the audit's rule that every release
records a run ([§6.1](#61-reference-configuration-and-frame-time-gate),
[§7](#7-feature-completion-and-release-policy)).

**Partial rows (owner, 2026-11-27): close them before 1.0.** Asked
whether to tag `1.0` with the 22 Partial rows as known limitations, as
v0.16 to v0.18 were tagged, the owner chose to close their gaps first. No
1.0 paperwork (version bump, release notes) starts until they are closed;
the proposed [gap-closing build](#v10-gap-plan-2026-11-27) is below the
v1.0 plan.

**1.0 prepared 2026-11-28 and published 2026-12-02 UTC.** The gap-closing build
and a final wave of tracks closed every Partial row but BLD-05c (block
models still being drawn to Java's layouts); the version is 1.0.0, the
release notes and the [delivery record](delivery-records.md#39-v10-delivery-record--2026-11-28)
are written, and [#128](https://github.com/BrendanH18/VoxelCraft/pull/128)
carries it with CI. The owner approved every look merged overnight on
2026-11-28 ("all looks good"), and chose to close
[FE-05](#14-what-can-follow-10) (one running dimension) rather than
accept it: final Track F11, merged the same day, makes the other
dimensions run as Java's do. The owner played the build at `1d3d4b2` on
2026-11-29 and reported that it plays well; by the §2 rule that moved 18
rows to Verified (21 in all), and 103 stay Implemented, unverified for
the remaining Java differences their records name. The M7 exit asks for
every mandatory row Verified, so tagging with those 103 open is the
owner's call. The owner chose to close them first: the
[second gap round](#v10-round-2-2026-11-29)'s 18 tracks and 24
follow-ups merged by 2026-11-30, and the inventory was refreshed from the
integration head `b138a314`. 42 of the 104 rows now have nothing open, 62
still name items (several of them owner decisions, listed with the
round), and BLD-05c is no longer Partial. The owner accepted the 62
known gaps for [1.0](https://github.com/BrendanH18/VoxelCraft/releases/tag/1.0).

**1.15 was tagged on 2026-12-27 UTC.** The owner asked to keep the
[release](delivery-records.md#115-release-preparation) as a private draft
for review. The [tag](https://github.com/BrendanH18/VoxelCraft/tree/1.15)
at `00372d2b5` includes all three parts of [Worlds made by players](#v115-proposal)
and the eleven fixes from the [initial code audit](verification/2026-12-26-code-audit.md).
[Try a workshop or a moonlit observatory](custom-dimensions.md)
to explore a new level. The [combined checks](verification/2026-12-25-v1.15-integration.md#combined-results)
cover input, travel, rendering and saves. [Checks during review](verification/2026-12-25-v1.15-integration.md#checks-during-pr-review)
also cover silent goat jumps, the view through barriers and personal respawns.
Owner play remains open.

The December 26 audit removed about 50,000 lines of unused code and
data. It also flagged 182 more possible bugs.

**Changes beyond the 1.15 tag.** The [first follow-up](verification/2026-12-26-v1.15-reliability.md)
addresses 41 of them in saved worlds, map data and play across levels.
Those fixes keep nearby golems and trader llamas distinct on reload,
preserve a dragon's flight and scheduled sculk updates, and prevent
partial writes from replacing an unreadable chunk. A map can give items
with typed data and direct rewards and sounds to the player's current
level. [Live save checks](verification/2026-12-26-v1.15-reliability.md#live-saves-and-the-book-editor)
reopened all 85 saved chunks and restored two players in separate
levels.

The [second round](verification/2026-12-27-v1.15-audit.md) addresses
140 of the other 141 findings. The [enchanting text](verification/2026-12-27-v1.15-audit.md#menus-and-enchanting)
follows the reference's word counts and sequence of draws. Its words
and glyphs remain original, so that finding is partial. Other changes
cover the difference between a mace smash and Wind Burst, which sounds
reach an allay, and how an open LAN world counts its host in `/list`.
New worlds use [generation 13](verification/2026-12-27-v1.15-audit.md#generation-and-heightmaps)
for mansion stairs and heightmap placement. A pack reload leaves the
terrain generator's height and support rules intact. Existing worlds
retain their generation. The [fresh save checks](verification/2026-12-27-v1.15-audit.md#save-and-upgrade-checks)
reopened all 81 records in the first run and all 86 in each repeat.
Workshop and High Meadow restored both players' inventories even
when they rejoined in reverse order. The 1.14 upgrade kept the
Overworld build, player inventory and generation 12 across two opens.

After a read error, [saving again before a chunk loads](verification/2026-12-27-v1.15-audit.md#interrupted-reads-and-repeated-saves)
kept its saved chest and inhabitants. Recovery restored a falling
block once, with its newer motion, after a second interruption.
Editing regenerated blocks can still replace unread terrain, and
items put in a temporary container can disappear on reload.
All 182 [sampled outputs](verification/2026-12-27-v1.15-audit.md#output-digests)
matched the updated expectations. The [targeted Linux runs](verification/2026-12-27-v1.15-audit.md#combined-checks)
passed 6,751 client tests and 5,401 headless tests, with Clippy
clean in both configurations. The [screenshots](verification/2026-12-27-v1.15-audit.md#screenshots)
use software rendering. [Full CI](https://github.com/BrendanH18/VoxelCraft/actions/runs/52135377501)
passed on `e3efcf9a7`. Owner play remains open.

**1.14 was tagged on 2026-12-24.** The owner asked for a new release.
The [tag](https://github.com/BrendanH18/VoxelCraft/tree/1.14) at `9ae5c4f8`
bundles [1.13's mods](#v113-plan-2026-12-22) with
[1.14's world types, textured mobs and survival changes](#v114-plan-2026-12-22).
The owner asked to keep the [release](delivery-records.md#114-release-preparation)
as a private draft for review. No requirement changed state.

**1.12 was published on 2026-12-24 UTC.** The
[public release](https://github.com/BrendanH18/VoxelCraft/releases/tag/1.12)
at `af4618ba` carries the [v1.12 plan](#v112-plan-2026-12-14), the
[graphics overhaul](#graphics-overhaul-2026-12-13), faster
[loading](verification/2026-12-16-loading-ticks-and-drawing.md) and
[launch](verification/2026-12-17-launch-and-menus.md),
[command discovery](#v112-command-discovery), both rounds of
[Enhanced graphics](#enhanced-graphics-2026-12-20) and the
[three-month build](#three-month-build). The [delivery record](delivery-records.md#published-updates)
tracks publication separately from play. No requirement moved to Verified.

**1.11 was published on 2026-12-12 UTC.** The [public release](https://github.com/BrendanH18/VoxelCraft/releases/tag/1.11)
at `0b4b511e` includes the dedicated server and the
[reliability follow-up](#v111-server-reliability). The owner waived the
1.11 playtest on December 11. The [delivery record](delivery-records.md#published-updates)
covers the package checks. No requirement moved to Verified.

**1.10 was approved on 2026-12-11 and published on 2026-12-12 UTC.**
The tag at `ea24cb59` produced a draft on December 11. The updater
offered 1.8 until [1.10](https://github.com/BrendanH18/VoxelCraft/releases/tag/1.10)
went public at 01:20:17 UTC on December 12. It carries v1.9 and
v1.10 with the fixes and speed-ups merged since `1.8`
([#157](https://github.com/BrendanH18/VoxelCraft/pull/157) to
[#164](https://github.com/BrendanH18/VoxelCraft/pull/164), [#173](https://github.com/BrendanH18/VoxelCraft/pull/173) and
[#174](https://github.com/BrendanH18/VoxelCraft/pull/174)), which the release notes list under Fixes. The owner hasn't played v1.9 or v1.10,
so their rows stay Implemented, unverified (an owner exception, recorded
in the [release plan](#release-plan)), as 1.8's did.

**1.8 was approved on 2026-12-08 and published on 2026-12-09 UTC.**
[1.8](https://github.com/BrendanH18/VoxelCraft/releases/tag/1.8) carries v1.1 to v1.8 with
the hardening merged since ([#148](https://github.com/BrendanH18/VoxelCraft/pull/148)
to [#156](https://github.com/BrendanH18/VoxelCraft/pull/156)), which the
release notes list under Fixes. The first tag build's macOS job hit its
90-minute limit (tests alone took 73 minutes), so the limit became 150
minutes and the unpublished `1.8` tag moved to that merge, as `v0.17`'s
did. The owner hasn't played v1.1 to v1.8, so
their rows stay Implemented, unverified (an owner exception, recorded in
the [release plan](#release-plan)).

**Plan (owner, 2026-12-10): v1.10 is per-player dimensions and known
gaps, round 4.** v1.9 was the last version planned. The owner approved
the [v1.10 plan](#v110-plan-2026-12-10): LAN players travel between
dimensions on their own, and seven tracks close known-gap items. A
dedicated server followed in v1.11, and MC-311780 stays out. All eight tracks
were integrated the same day as version 1.10.0.

**Plan (owner, 2026-12-14): v1.12 is a shared world and known gaps,
round 5.** The owner approved the [v1.12 plan](#v112-plan-2026-12-14):
commands, selectors and the Tab list see players in every dimension,
the dedicated server's leftovers, two rounds of textured mobs, mob AI,
text, command and block polish, owner decisions 6 and 13 turned into
work, and CI issues #184 and #193, in nine tracks. All nine were
integrated the same day as version 1.12.0.

**v1.12 command discovery follow-up (owner, 2026-12-19).** The owner
approved [three improvements](#v112-command-discovery) for the unreleased
build. Hosts, guests and the dedicated server console get help for the
commands they can use, chat offers a choice of completions, and clicking
coordinates prepares a teleport for the player to confirm.

**Plan (2026-12-22): v1.13 is mods.** The release plan ended at v1.12,
which was awaiting the owner's play. The owner asked for "the next big
thing", built by many agents at once, and left the choice open. The
integrator chose mod support (DEF-06), the only side feature of
[§1.4](#14-what-can-follow-10) with nothing built, and wrote the
[v1.13 plan](#v113-plan-2026-12-22) and the [design](mods.md). The owner
hasn't reviewed either yet. The plan also takes in Java 26.4.1, released
on 2026-12-17 ([§1.2](#12-reference-version-policy)).

**Plan (2026-12-22): v1.14 is everyday Java, world types and textured
mobs.** With v1.13 merged, the owner asked for the next big steps and left
the choice open. A [gap audit](verification/2026-12-22-gap-audit.md) that
started from Java's own lists found everyday things missing that no row
tracked, so the integrator put those first in the
[v1.14 plan](#v114-plan-2026-12-22), and wrote down what would follow as a
[v1.15 proposal](#v115-proposal). Work on that proposal began December 24.

**Next three months (owner request, 2026-12-21).** The
[three milestones](#three-month-build) pick up the open work on the
then-unreleased 1.12 build. The release plan has no calendar dates, so the
months group work by dependency. They set no publication date.

**Plan (owner, 2026-12-11): v1.11 is a dedicated server.** The owner
approved the [v1.11 plan](#v111-plan-2026-12-11): the real game runs with
no window and no local player (`voxelcraft --server`), with Java's
`server.properties`, console, operator, whitelist and ban files and
commands, and a saved server list on the Multiplayer screen. A foundation
track came first and three tracks built on it in parallel. All four
were integrated the same day as version 1.11.0.

**v1.11 server reliability (owner, 2026-12-11).** The owner approved a
[follow-up to the dedicated server](#v111-server-reliability) covering
guest profiles past the 32nd visitor, a server-wide `/list`, status
privacy settings and keeping difficulty changes across restarts.

**Play (owner, 2026-11-27): v1.0 plays really well.** The owner played
the v1.0 build on `main` and reported that it plays really well. The
[final acceptance record](#8-final-acceptance-record-for-10) covers the
later play, gap fixes and package checks.

**Release (owner, 2026-11-23): v0.16 is released.** The owner played
v0.16 and asked for it to be tagged and released, then for v0.17 to be
built. That play covers the v0.14 and v0.15 content the v0.16 build
carries, so the stabilisation gate's owed play is done. `v0.16` was tagged
at `0848508` ([#113](https://github.com/BrendanH18/VoxelCraft/pull/113))
without its offscreen frame-time run, which needs the reference Mac (an
owner exception, recorded in the [release plan](#release-plan)); its
packages built, their checksums were checked, and the release was
published the same day as the latest. The v0.14 release was also published
that day, a little earlier; the v0.15 tag has no release. Rows stay
Implemented, unverified.

**Release (owner, 2026-11-23): v0.17 is released.** The owner played the
v0.17 build ([#115](https://github.com/BrendanH18/VoxelCraft/pull/115),
ten parallel tracks, [scope](#v017-scope-redstone-and-automation)) and
reported that it plays well. Like v0.16, it was released without its
offscreen frame-time run, which needs the reference Mac (an owner
exception, recorded in the [release plan](#release-plan)). The first tag
build's Windows job hit its 45-minute limit, so the limit became 90 minutes
([#117](https://github.com/BrendanH18/VoxelCraft/pull/117)) and the
unpublished `v0.17` tag moved to that merge, `d5c1fee`. Its packages built,
their checksums and signature were checked, and it was published as the
latest release on 2026-11-24 (UTC). Rows stay Implemented, unverified.

**v0.18 was published on 2026-11-25.** The owner played the
v0.18 build ([#118](https://github.com/BrendanH18/VoxelCraft/pull/118),
eleven parallel tracks, [scope](#v020-scope-presentation-and-performance))
and asked for it to be shipped. At first the owner found performance at
higher render distances worse than v0.17's. A measurement on the
reference Mac was attempted but never ran, because the remote task
couldn't create its worktree. The owner then judged the game fine and
asked for it to ship. Like v0.16 and v0.17, it is tagged from the merge of
its release notes without its frame-time runs, which need the reference
Mac (an owner exception, recorded in the [release plan](#release-plan)).
v0.18's exit, rows Verified, is not met, so its rows stay Implemented,
unverified or Partial. The frame-time runs it carried move to v1.0's
acceptance pass. The next version is v1.0 (acceptance); the owner
approved its plan on 2026-11-25 ([v1.0 plan](#v10-plan-2026-11-25)).

**Versions (owner, 2026-11-13): the next release is v0.14.** The owner
asked for everything built since v0.13 to ship as one release, v0.14,
rather than tagging v0.14, v0.15 and v0.16 one by one. v0.14 therefore
carries the planned v0.14 (structures), v0.15 (wildlife) and v0.16 (deep
dark and trials) scopes and the v0.17 groundwork merged by the build-5000
campaign's first wave. Later versions move down two: villages and raids is
now v0.15, the End and the Wither v0.16, redstone and automation v0.17, and
polish and performance v0.18, before 1.0. Records, commits, pull requests
and code comments written before 2026-11-13 use the old numbers: their
v0.15 and v0.16 are parts of v0.14, and their v0.17 to v0.20 are v0.15 to
v0.18. The owner also dropped the campaign's 5,000-item target the same
day: its first wave is merged and no further waves are planned.

**Priority (owner, 2026-11-12): building resumes.** The owner asked for
building to continue, with a target of 5,000 new features or improvements
(dropped on 2026-11-13) split across agents and merged without waiting for review. That lifts the
content freeze of the [stabilisation gate](#stabilisation-gate-before-v017):
v0.15 starts now, while the gate's exit stays owed (the owner's play of a
generation 3 world, a frame-time run that passes or an owner decision on
the drawable wait, and the `v0.14` tag). The integrator read the size of
the request as also lifting [§7](#7-feature-completion-and-release-policy)'s
limit of one waiting version for this push, so work continues into later
versions in release-plan order once v0.15's scope is implemented. That
reading is the owner's to change. Nothing else is relaxed: each piece is
checked against the Java 26.3 reference, rows stay Implemented, unverified until
the owner has played, and nothing is tagged. The
[campaign record](verification/2026-11-12-build-5000/README.md) says how
the work is cut up, checked and counted.

**Priority (audit, 2026-11-09): stabilise before more content.** The
[2026-11-09 audit](verification/2026-11-09-project-audit.md) found v0.14,
v0.14's three parts merged to `main` without anyone having run them, the
frame-time gate failing and unmeasured since 2026-10-29, Java 26.3 content
that no release owned, and a stale requirement inventory. The owner asked
for every finding to be fixed. Until the
[stabilisation gate](#stabilisation-gate-before-v017) passed, no new
content was to start: v0.15 waited for the owner's play of v0.14
and for one tag that carries them (the owner lifted that freeze on
2026-11-12, above; the play and the tag are still owed). From now on every release records a frame-time
run ([§6.1](#61-reference-configuration-and-frame-time-gate)) and every Java 26.3
registry name the game lacks has a release that owns it
([§2](#2-status-and-tracking-rules)). The audit also had an agent run each
version hands-on before it was offered to the owner; the owner removed that
step on 2026-11-14 ([§7](#7-feature-completion-and-release-policy)).

**Priority (owner, 2026-10-22): updates and menus before more content.**
Releases will be frequent, so players must be able to upgrade easily. v0.10
is the stepping stone: it ships the in-game updater ([design](updates.md))
as soon as it works, and every player installs it by hand once. From then on
the game updates itself where it was installed from a release package on
Windows x64 or an Apple Silicon Mac, in a folder the player can change.
Other copies (Intel Mac and Linux source builds, a Mac app run from the disk
image or a read-only folder, a Windows copy not from the installer) show the
release page instead and upgrade by hand ([updates](updates.md)). v0.11
polishes the title screen, world management and options, and content
resumes with v0.12. This pulls those parts of M7
forward; the later releases moved up two numbers (building materials is now
v0.12, polish and performance v0.18).

Work can overlap where dependencies permit. Bring existing working features
up to the acceptance standard; do not rebuild them merely because this
roadmap is new.

Existing multiplayer, split-screen, controller and CLI-agent capabilities
receive maintenance and integration fixes, not new feature expansion ahead
of the single-player goal.

Retain the pending v0.7.0 branch and assess its useful single-player work before
integration. The [restructuring plan](restructuring.md) records that assessment
and six concrete architecture/verification tasks. Those code and asset tasks
are planned, not implemented by the documentation migration.

This tracked document is the authoritative project roadmap. Update it with
the code as scope or verified behavior changes. Milestones and performance
figures below are acceptance targets unless explicitly recorded as measured
results; they are not promises that the current release already meets them.

## 1. Product target and scope

### 1.1 The experience version 1.0 must deliver

A player can install the game, create a world, survive the first night,
explore recognizable modern Java biomes and structures, build with complete
material families, farm and keep animals, trade with villagers, travel
through all three dimensions, brew and enchant, upgrade equipment, defeat
the bosses and continue playing in a durable world. Ordinary building,
resource gathering, transport, storage and automation work as an experienced
Java player expects.

The game feels finished in routine use: readable interfaces, responsive
controls, coherent visuals and audio, correct collision, dependable saves,
smooth terrain streaming and predictable mechanics. A feature with a name,
texture or creative-menu entry but no survival acquisition or function does
not satisfy this target.

Creative mode is required as a building mode and validation tool. Survival
and its difficulty settings are the primary acceptance path. Preserve
existing Hardcore, Adventure and Spectator behavior; deeper mode-specific
scope is assessed in the requirement inventory rather than assumed complete.

### 1.2 Reference-version policy

Research baseline as of 2026-10-12: **Minecraft Java Edition 26.3**, released
2026-09-15. The 26.4 development line is still snapshots at this review.
Use stable released behavior, not snapshot experiments, as the parity target.

Sources:

- [Java 26.3 released notes](https://feedback.minecraft.net/hc/en-us/articles/48913133328013-Minecraft-Java-Edition-26-3).
- [Java 26.4 Snapshot 3](https://www.minecraft.net/de-de/article/minecraft-26-4-snapshot-3).

Record the exact reference version in each behavioral fixture, recipe/loot
inventory and comparison report. Older source or data may help explain a
mechanic but cannot override changed behavior in the selected reference
version. Distinguish Java from Bedrock rules.

Rechecked 2026-12-04 for the v1.5 plan: 26.3 is still the latest stable
release; 26.4 ("Deep Freeze") is in pre-release, planned for about
2026-12-08, and becomes the target of v1.6 once released.
Rechecked 2026-12-06 for the v1.6 plan: 26.4 is still not a stable
release, so the owner moved it to v1.7 and approved side features, round
3 as v1.6 ([v1.6 plan](#v16-plan-2026-12-06)).
Rechecked 2026-12-07 for the v1.7 plan: Mojang announced 26.4 for
2026-12-08 ([Minecraft Wiki](https://minecraft.wiki/w/Java_Edition_26.4)),
so it was still not stable; the owner approved packs and commands, round 4
as v1.7 and moved 26.4 to v1.8 ([v1.7 plan](#v17-plan-2026-12-07)).
Rechecked later on 2026-12-07 for the v1.8 plan: 26.4 was at
[Release Candidate 1](https://www.minecraft.net/en-us/article/minecraft-26-4-release-candidate-1),
still not a stable release; the owner approved finishing packs and
commands as v1.8 and moved 26.4 to v1.9 ([v1.8 plan](#v18-plan-2026-12-07)).
Rechecked 2026-12-08 for the v1.9 plan: Mojang's version manifest lists
26.4 as a release (2026-12-08T09:55:40Z), so **Java 26.4 is the reference
version from v1.9**. Its client jar is `4c2bf9e2…` and its server jar
`61082a6d…`; `tools/compare_java_versions.py` lists every registry entry,
block state and data or asset file 26.4 changes
(`tests/fixtures/java/26.4/version_diff.json`), and 26.3's fixtures stay
the reference for everything that list doesn't name
([v1.9 plan](#v19-plan-2026-12-08)).

Rechecked 2026-12-22 for the v1.13 plan: Mojang's version manifest lists
26.4.1 as a release (2026-12-17T14:36:40Z), so **Java 26.4.1 is the
reference version from v1.13**. Its client jar is `c51ee711…` and its
server jar `20079a47…`. A comparison of every file in both jars
(`tests/fixtures/java/26.4.1/version_diff.json`) shows no change to a
registry, block state, recipe, tag, loot table, model, texture or sound,
so 26.3's and 26.4's fixtures stay the reference. One change applied here:
the field of view stops at 135 degrees after effects (MC-313903). The
[v1.13 Track 2 record](verification/2026-12-22-v1.13-track-2-java-26-4-1.md)
lists every change with its decision.

Recheck the latest stable Java version at milestone planning and before 1.0.
Record new released core features as explicit scope changes with their
dependencies and acceptance checks. Resolve those changes before calling
1.0 equivalent to the current core game. Do not silently freeze the target
at Java 1.21 or move all modern content after 1.0.

### 1.3 Fidelity policy

Java gameplay is the default contract: recipes, acquisition, drops,
durability, combat, movement, lighting, spawning, AI, fluids, growth,
redstone, containers, world generation and structures.

For terrain, pursue matching algorithms, seed behavior, biome placement,
large terrain features, structure starts and structure layouts. Matching
Java names or approximate distributions alone is insufficient. Validate
block-level reference fixtures where practical, including negative
coordinates and chunk borders. The existing original heightmap and compact
structure layouts are partial implementations under this target.

Engine internals may differ: 32-cube chunks, compact storage, GPU packing,
caches, threading and rendering techniques are implementation choices.
They must preserve observable gameplay and generation behavior.
Original art and audio can reproduce the recognizable style and feedback
without duplicating Java's asset files.

Document every intentional observable difference with its reason, affected
requirements and player impact. A fidelity exception is a scope decision
for the maintainer, not something an implementation agent may hide under
"performance," "simplification" or "practical." Optimize the matching
behavior first; do not silently remove simulation work or content to hit FPS.

### 1.4 What can follow 1.0

Multiplayer hosting/joining, dedicated servers, internet services and
independent multiplayer dimensions follow 1.0. Existing implementations are
preserved and regression-checked when shared code changes.

Candidates for later side-feature work include the full advancement/
statistics interface, archaeology-specific interactions, the complete
command/selector language, custom skins, resource/data-pack compatibility,
and mod/plugin APIs. They are deferred under the maintainer's allowance
for less-used side features, not blanket exclusions of associated core
content. M0 must record the exact boundary: for example, a loot-bearing
structure still needs a playable exploration/reward loop even if its
archaeology mechanics are deferred.

**M0 boundary — approved by the owner on 2026-10-19** (proposed 2026-10-17).
These deferrals are the `Deferred` rows DEF-01..06 of the
[requirement inventory](requirements.md#deferred-side-features); everything
in the right-hand column stays mandatory for 1.0.

| Side feature | Deferred past 1.0 | Stays in 1.0 core |
|---|---|---|
| Advancements and statistics | The advancement and statistics screens, toasts and criteria; built in [v1.4](#v14-plan-2026-12-03), with split-screen players in [v1.5](#v15-plan-2026-12-04) | Recipe unlocking and the recipe book (UX, v0.18); the dragon/Wither progression itself (v0.16) |
| Archaeology | Decorated pots and sherd patterns, and archaeology in structures other than ocean ruins (narrowed by the owner on 2026-11-05); built in v1.0 (trail ruins) and [v1.4](#v14-plan-2026-12-03) | Trail ruins, desert wells and ocean ruins as explorable structures with their loot (v0.14); suspicious sand and gravel, brushing them, and the sherds the ocean-ruin tables name, as plain items (v0.14), so warm ocean ruins give sniffer eggs the Java way |
| Commands | The full command and selector language; selectors, `/execute` and more built in [v1.4](#v14-plan-2026-12-03), scoreboards, teams, `/data`, boss bars and command blocks in [v1.5](#v15-plan-2026-12-04); functions, `/execute on` and the `predicate` option in [v1.6](#v16-plan-2026-12-06); the world border and more commands in [v1.7](#v17-plan-2026-12-07); styled text, the locator bar, dialogs and the command leftovers in [v1.8](#v18-plan-2026-12-07) | The cheat console's testing commands (game mode, rules, time, weather, teleport, give, kill, difficulty, spawn point) |
| Custom skins | Skin selection and loading; built in [v1.5](#v15-plan-2026-12-04) Track 6 ([record](verification/2026-12-04-v1.5-track-6-custom-skins.md)): 64 × 64 and legacy 64 × 32 PNGs from the data folder's `skins/`, classic or slim arms, saved with the options and sent to LAN peers | The default player models |
| Resource and data packs | Loading packs; built in [v1.6](#v16-plan-2026-12-06), [v1.7](#v17-plan-2026-12-07) and [v1.8](#v18-plan-2026-12-07) (worldgen files excepted under FE-01 and FE-02) | The built-in Java 26.3 recipes, loot tables and tags they would replace |
| Mod and plugin APIs | All of it; planned as [v1.13](#v113-plan-2026-12-22) ([design](mods.md)) | — |

**Fidelity exception FE-01 — original terrain noise (owner, 2026-10-30).**
The Overworld keeps VoxelCraft's own noise and terrain algorithms; Java's
generator is not ported, so a seed does not reproduce Java's world. GEN-01
to GEN-03 are accepted on the gameplay behaviours they list (biome and
landform variety, overhangs, cave and aquifer types, ore bands, features
and their continuity across chunk borders), checked by VoxelCraft fixtures
and play rather than Java seed/coordinate fixtures. Player impact: Java
seeds and coordinates from guides don't carry over. FE-02 below is the
other approved exception. The owner extended FE-01 to the Nether on
2026-11-20: the Nether's density and biome noise stay original (GEN-04a),
while its biomes, features and structure placement follow Java as for the
Overworld. One thing still leans on it without the owner having ruled on
it: the 2026-11-09 terrain blending converts VoxelCraft's block-distance density
to Java's units where a structure's beard applies
([record](verification/2026-11-09-structure-terrain-blending.md)).

**Fidelity exception FE-02 — original structure templates (proposed by
the audit on 2026-11-09, approved by the owner on 2026-11-10).** v0.14 build
structures from original templates because Java's template files are
Mojang's work and the project ships only original or licensed assets
([v0.14 scope](#v014-scope-structures)). Until 2026-11-10 no exception
was recorded, so the GEN-05 rows read as if a block-for-block Java layout
were coming. FE-02 records what is already true and says what the templates are held
to instead:

- **Excepted:** block-for-block Java layouts. A Java seed does not
  reproduce a Java village, outpost, bastion, ancient city or trial
  chamber. Player impact: structure guides that rely on exact layouts
  don't carry over.
- **Still required (the catalogue contract):** Java's placement grids,
  biome rules, start pools, pool names and weights, depth and distance
  limits, terrain adaptation, residents, spawn overrides, loot tables and
  maps; and a template catalogue that covers Java's piece *kinds* at
  comparable sizes. A village needs its profession buildings with fixed
  job sites, meeting point, streets, farms, pens, lamps, decorations and
  an abandoned variant; a trial chamber its corridor, chamber, spawner,
  vault and reward-room kinds; an ancient city its centre, walls,
  structures and hidden rooms.

Agents work to the catalogue contract, and the GEN-05 layout rows read
"original templates (FE-02)". The catalogues that fall short of it are
listed under [content assigned by the audit](#content-assigned-by-the-2026-11-09-audit).
New structures (woodland mansions in v0.15, End cities in v0.16) are drawn
as original templates to the same contract.

**Fidelity exception FE-03 — no Force Unicode Font (owner, 2026-11-27).**
VoxelCraft's original font covers ASCII, Latin-1 and Latin Extended-A
with Java 26.3's advances and metrics, and has no Unicode font to switch
to, so Java's Force Unicode Font option is left out (UX-03f). Player
impact: the option is missing from Language settings, and text outside
those ranges is not drawn.

**Fidelity exception FE-04 — overlapping Nether decoration regions
(owner, 2026-11-27).** Java decorates each chunk over its 3 × 3
neighbourhood, so where two neighbourhoods overlap its result depends on
which chunk the server decorated first, that is on how the player moved.
Generation 7 follows Java's decoration order exactly within each
neighbourhood; where two overlap, neither sees the other's features and
the first by z then x keeps a block both changed (GEN-04a,
[v1.0 gap Track 5](verification/2026-11-27-v1.0-gap-track-05-nether-portals.md)).
Following one Java load order would mean decorating about 16 chunks out
around every chunk. Player impact: none visible beyond Java's own
load-order variation. In the overlap a structure's block wins over a
neighbouring chunk's feature (v1.0 gap Track 5b, the same rule). The owner extended FE-04 to the End on 2026-11-27:
where two chunks' chorus plants meet, generation 7 decorates west to east,
then north to south (GEN-04b,
[v1.0 gap Track 4b](verification/2026-11-27-v1.0-gap-track-04b-end-leftovers.md);
140 of the 148 such test chunks match Java's run, the rest of the 2,312 all
do).

**FE-05 — one running dimension (proposed 2026-11-28, closed the same
day; not an exception).** The 1.0 build ran only the dimension the player
(or the LAN host) was in, so anything sent to another dimension waited
there unchanged. The owner chose to close it rather than accept it, and
[v1.0 final Track F11](verification/2026-11-28-v1.0-final-f11-dimensions.md)
runs every dimension on Java 26.3's chunk tickets: an arrival through a
portal moves under its 300-tick `PORTAL` ticket, a pearl flies on under
its `ENDER_PEARL` tickets and brings its owner across, and a level with
nothing keeping it active stops its entities after 300 ticks, as Java's
`ServerLevel.tick` does. Its remaining differences (asynchronous loading,
other players' pearls, the pearl's endermite) are listed in the record.

The End's islands are not covered by FE-01: the owner chose on 2026-11-27
to port Java's `EndIslandFunction` for new worlds
([gap-closing plan](#v10-gap-plan-2026-11-27)).

Modern biomes, building materials, mobs, equipment and travel mechanics
belong in 1.0 when they participate in the chosen core loops. Being introduced
in a recent release does not make a feature optional.

New split-screen polish, agent-specific features, graphics modes unrelated
to Java fidelity, mobile/console/web ports and vanilla network/save-format
interoperability are outside the current core milestone unless the maintainer
explicitly changes the scope. Internal save stability is required; importing
Minecraft saves is a separate compatibility project.

## 2. Status and tracking rules

Use one current record per requirement, kept in the
[requirement inventory](requirements.md), with these fields:
`ID | scope/reference | state | dependencies | code/asset evidence |
acceptance cases/results | known differences | next action`.

States:
- **Unassessed:** no current comparison against the selected Java reference.
- **Missing:** no functional implementation.
- **Partial:** implementation exists but content, behavior or integration is incomplete.
- **Implemented, unverified:** behavior is implemented but required acceptance evidence is incomplete.
- **Verified:** all applicable completion checks passed for the recorded commit and scope.
- **Deferred:** explicitly outside the current milestone, with a reason and destination.

How a row reaches Verified (owner, 2026-11-27): when the owner plays a
build and reports it plays well, that play verifies every row the build
carries whose record has its Java-reference evidence and its save/reload
evidence for that commit, except rows the owner names as not covered. The
integrator records the play, the commit and the rows it moved. A row with
an open gap, or without those records, stays where it is.

Track publication separately from completion. A tag starts the package
build and a successful build creates a draft. Record the [public release
and its UTC publication time](delivery-records.md#published-updates)
after [checking what the updater receives](releases.md#confirm-publication).
Passing tests and publishing a release leave verification states unchanged
until the evidence above is complete. Record desktop, headless, controller
and agent evidence separately when applicable.

A group below contains multiple requirements; split it into individual
rows in M0 before claiming the entire group Verified. Every missing member
of a material family, recipe, loot pool or mob behavior remains visible.
Never mark a whole group done because its first feature landed.

Evidence must identify the tested commit, Java reference, fixture or manual
steps, platform and result. Preserve failed acceptance cases until resolved.
After an integration change, recheck the affected behavior and its dependent
systems. Don't erase a defect by changing its test to match the wrong behavior.

Three rules were added by the 2026-11-09 audit, which found content and rows
that had fallen through:

- **Every missing registry name has an owner.**
  `tests/fixtures/java/26.3/registry_gaps.json` lists each Java 26.3 block,
  item and potion the game doesn't register, with the release that owns it
  (`v0.15` to `v0.18`, `deferred`, or `none` for technical and creative-only
  names). `tests/java_registry.rs` fails when a missing name isn't listed,
  when a listed name has been registered, or when a release isn't one of
  those values, so the list can't drift. Moving a name to another release is
  an edit to that file, made with the scope change here.
- **Name-keyed tables don't skip silently.** Villager and wandering-trader
  trades and loot tables refer to items by name. The same test fails when a
  name neither resolves nor is listed as a gap, so a typo no longer looks
  like missing content. Brewing is compared both ways with Java in
  `tests/java_brewing.rs`.
- **A row can't keep a release that has shipped.** When a version is
  implemented, each of its rows in the [inventory](requirements.md) is
  either moved to Implemented, unverified or given the later release that
  owns what remains, in the same change. The inventory is refreshed against
  `main` before each tag.

Keep the active roadmap focused on present scope, dependencies, status and
next work. History lives in the [delivery records](delivery-records.md). Keep implementation details and benchmark reports in the development
documentation; release notes describe only delivered behavior.

## 3. Delivery records

What each version delivered, the 0.6 starting inventory and the dated
assessment follow-ups are in the [delivery records](delivery-records.md).
See [published updates](delivery-records.md#published-updates) for the full
history since v0.10. Earlier scopes and tag dates follow.

- **v0.7.0**, tagged 2026-10-14: [delivery record](delivery-records.md#33-v070-delivery-record--2026-10-14),
  with the [0.6 starting inventory](delivery-records.md#3-starting-inventory--evidence-not-a-new-completion-claim)
  and the [assessment follow-ups](delivery-records.md#assessment-follow-ups-2026-10-13-to-2026-10-16).
- **v0.8**, tagged `v0.8.0` 2026-10-20: [delivery record](delivery-records.md#34-v080-delivery-record--2026-10-20)
  and [scope](delivery-records.md#v08-scope-finish-m0-and-m1).
- **v0.9**, tagged 2026-10-22: [delivery record](delivery-records.md#35-v09-delivery-record--2026-10-22).
- **v0.10**, tagged 2026-10-22: [scope and record](delivery-records.md#v010-scope-updates).
- **v0.11**, tagged 2026-10-25: [scope and record](delivery-records.md#v011-scope-menus-and-settings).
- **v0.12**, tagged 2026-10-29: [scope and record](delivery-records.md#v012-scope-building-materials).
- **v0.13**, tagged 2026-10-31: [scope and record](delivery-records.md#v013-scope-terrain).
- **v0.14** shipped [structures](#v014-scope-structures),
  [wildlife](#v015-scope-wildlife) and
  [deep dark and trials](#v016-scope-deep-dark-and-trials). See the
  [final integration record](verification/2026-11-06-v0.15-final-integration.md).
  The [trials integration record](verification/2026-11-07-v0.16-integration.md)
  uses the previous numbering.

## 4. Core requirement catalogue

The dated assessment follow-ups that opened this section are in the
[delivery records](delivery-records.md#assessment-follow-ups-2026-10-13-to-2026-10-16).

All groups are in scope unless an individual requirement is explicitly
deferred or has an maintainer-approved fidelity exception. IDs are stable tracking
keys, not release versions or block/item ID allocations.

### PLY — Player, simulation and controls

- **PLY-01:** authoritative 20 Hz gameplay, correct random/scheduled ticking,
  render interpolation, loaded-region activity and pause behavior. No
  duplicate ticks, frame-rate-dependent outcomes or render-dependent rules.
- **PLY-02:** Java movement, acceleration, collision, step-up, sneaking,
  sprinting, jumping, swimming/crawling and appropriate poses/hitboxes.
  Climbing, fluid movement, fall/void damage and environment interactions
  work with every applicable block state.
- **PLY-03:** health, hunger/saturation/exhaustion, air, regeneration, damage
  immunity, status effects, death/respawn, XP, beds, difficulty and gamerules.
- **PLY-04:** one consistent action contract for building, mining, combat,
  item use and containers. Desktop is the primary player path; relevant
  existing controller and CLI paths remain functional when shared features change.
- **PLY-05:** equipment, armor/offhand/shields, attack timing, criticals,
  sweeping, projectiles, enchantment effects and all core weapon families.
  Correct tool wear, item remainders and attribution of hits/loot/XP.
- **PLY-06:** keyboard/mouse bindings, sensitivity/FOV, first/third-person
  cameras, view bobbing, interaction reach, targeting and clear feedback.

### BLD — Blocks, items, crafting and building

- **BLD-01:** complete in-scope wood, stone, metal, color and modern material
  families. Include their Java-supported shapes, orientations and recipes;
  don't invent counterparts Java lacks or omit functional family members.
- **BLD-02:** survival acquisition and complete crafting/smelting/fuel paths,
  yields, remainders, repair materials, compost eligibility and trading uses.
  Recipes accept exactly the appropriate alternatives.
- **BLD-03:** hardness, harvest/tool rules, drops, Fortune/Silk Touch,
  gravity, burning/explosion behavior, support removal and persistence.
- **BLD-04:** top/bottom/double slabs, normal/upside-down/corner stairs,
  doors/hinges, gates, trapdoors, walls, fences, panes, bars, ladders,
  wall-mounted blocks and waterlogging. Collision, lighting, culling,
  placement and neighbor updates agree on the actual state/shape.
- **BLD-05:** functional storage and ordinary building utilities, including
  double chests, barrels, signs, beds, lights and relevant decorative items.
  Inventory icons, held/dropped models and world geometry are consistent.
- **BLD-06:** sufficient registry capacity and versioned state encoding for
  the selected modern catalogue. Preserve existing IDs/migrations; do not
  silently reuse retired IDs or let unregistered states masquerade as features.

### GEN — Terrain, dimensions and exploration

- **GEN-01:** matching climate/biome/density generation, terrain heights,
  surfaces, rivers, mountains, oceans and dimension bounds. Same seeds and
  coordinates reproduce the selected Java reference behavior in fixtures.
- **GEN-02:** Java caves/carvers/aquifers, ore distributions and exposure
  rules, deepslate, geodes, springs and lush/dripstone/deep-dark content.
- **GEN-03:** correct trees, flora, fungi, reefs, ocean vegetation, ice,
  snow and other biome features; deterministic feature interactions and
  continuation across chunk borders.
- **GEN-04:** Nether and End biome/terrain/features, portal placement and
  travel, arrival safety, dimension-specific rules and separated persistence.
- **GEN-05:** all structures needed for core exploration/progression, with
  Java placement rules, terrain alignment, traps, block entities,
  residents, spawners and appropriate loot. Layouts are original templates
  held to the [FE-02](#14-what-can-follow-10) catalogue contract (Java's
  piece kinds at comparable sizes), not block-for-block Java layouts.
  Includes villages/dungeons/mineshafts, temples/huts/igloos/outposts,
  shipwrecks/ruins/monuments/buried treasure, strongholds, fortresses/
  bastions, End cities/ships, mansions, ancient cities and trial chambers.
  Include relevant structures from the selected newer stable releases.
- **GEN-06:** maps/compasses/clocks and exploration rewards needed to find
  and use core content. Loot acquisition is meaningful without cheat commands.
- **GEN-07:** generation independent of chunk request order, unloading,
  parallelism and cache eviction. No clipped structures, border mismatches,
  floating unsupported features or respawned looted containers/residents.

### MOB — Spawning, AI and the living world

- **MOB-01:** actual sky/block light, biome/dimension/structure tables,
  category caps, spawn surfaces/volumes, activation distance, despawning,
  persistence and difficulty rules.
- **MOB-02:** navigation and line of sight that respect block shapes,
  hazards, doors, vertical routes, water and unloaded regions. Correct
  targets, cooldowns, attacks, equipment and observable Java behaviors.
- **MOB-03:** relevant passive/aquatic mobs, ages, breeding/feeding, wool
  regrowth, egg laying, taming/companions, buckets, leads, naming and persistence.
- **MOB-04:** relevant hostile/neutral mobs, illagers, guardians, boss-adjacent
  mobs and modern core roster; complete drops and associated resource loops.
- **MOB-05:** villagers, jobs/POIs, schedules, all required professions,
  workstation behavior, trading/restocking, reputation, breeding, golems,
  zombie conversion/cures, wandering traders and raids.
- **MOB-06:** matching models, animations, effects and sounds. Displayed
  attack state, movement and equipment agree with simulation; death and
  conversion preserve or drop inventory according to the reference.

### FOO — Food, farming and travel

- **FOO-01:** core crops/foods, stem crops, mushrooms, berries, cocoa,
  cooking, milk/stews/cake/pie, bees/honey and related acquisition.
- **FOO-02:** Java growth, bone meal, support/light/water conditions, soil,
  trees/propagules, harvesting, yields and renewable farming loops.
- **FOO-03:** fishing behavior, open-water rules, complete relevant loot,
  rod enchantments, wear and XP.
- **FOO-04:** boats/chest boats and rafts, carts/rails, saddles, mounts,
  steering, storage, dismount safety and matching travel physics.
  Modern core travel content is included when selected in M0.

### PRO — Survival and equipment progression

- **PRO-01:** a fresh survival world can reach the Nether, acquire blaze/
  pearl ingredients, find a stronghold, activate its portal, defeat the
  dragon, return through the exit and continue safely without cheats.
- **PRO-02:** brewable in-scope potions, ingredient acquisition, effects,
  drink/splash/lingering delivery, tipped arrows and related item use.
- **PRO-03:** XP awards/pickup/death loss, enchanting offers/bookshelves/
  lapis, all required enchantment behaviors, repair/renaming/grindstones.
- **PRO-04:** ancient debris/scrap/ingots, bastion templates, Netherite
  upgrades and correct metadata/durability/repair/fire behavior.
- **PRO-05:** End crystals/dragon respawn, gateways, outer-End rewards,
  shulkers/boxes, elytra and fireworks.
- **PRO-06:** Wither summoning/fight, Nether stars, beacons and their
  acquisition, construction, range and effect rules.
- **PRO-07:** core modern progression/equipment/encounters, including trial
  content and new weapon/material families in the selected reference.
  Each must be obtainable and useful in survival, not creative-only.

### ENV — Environmental systems

- **ENV-01:** fluid flow, source formation, waterlogging, lava/water
  reactions, buckets, bubble columns and appropriate entity/item behavior.
- **ENV-02:** fire/lava ignition, spread, extinguishing, burning,
  explosions/TNT and block/entity/item resistance.
- **ENV-03:** rain/snow/thunder/lightning, weather exposure, accumulation/
  melting/freezing and difficulty-dependent environmental interactions.
- **ENV-04:** functional special blocks: sponges, dripstone/dripping/falling,
  dripleaf tilt, mud and other in-scope cave/ocean/biome interactions.
- **ENV-05:** authoritative skylight/block light and shape-aware
  propagation/occlusion for gameplay, rendering, spawning and growth.

### AUT — Automation, workstations and storage

- **AUT-01:** Java redstone signal rules, dust/connectivity, switches/
  plates/torches, repeaters/comparators, timing, update order, lighting,
  targets/daylight/tripwire and applicable modern sensors.
- **AUT-02:** pistons/sticky pistons, observers, moving collision/entity
  displacement, block reactions and Java-relevant contraption behavior.
- **AUT-03:** dispensers/droppers/hoppers, all in-scope special dispensing,
  sided transfers, composters, automatic crafting and related devices.
- **AUT-04:** furnaces/smokers/blast furnaces, brewing, enchanting, anvils,
  smithing, grindstones, stonecutters and other core workstation interfaces.
  Job-site registration alone does not make a workstation functional.
- **AUT-05:** storage, container metadata, carts/boats and interaction
  transactions without duplication, deletion or missed comparator updates.
- **AUT-06:** representative Java farms, clocks, sorting, transport and
  manufacturing work after unload/reload and save/restart.

### UX — Presentation, usability and distribution

- **UX-01:** coherent original textures/models/icons, readable states and
  appropriate animation. Original handmade assets can replace weak
  procedural ones; document asset provenance and runtime/memory costs.
- **UX-02:** clear sound cues, music, particles, weather/lighting and
  combat/item feedback. Verify trigger, timing, visual density and audio
  quality through gameplay, not only synthetic-output tests.
- **UX-03:** title/world management, seed entry/display/copy, settings,
  key rebinding, GUI scaling/accessibility/subtitles, inventory/search,
  recipe discovery and every core container/workstation interface.
- **UX-04:** install/start/save/quit/reopen/update behavior on the existing
  supported desktop platforms, including an in-game update check and
  install from a published release ([design](updates.md)). M5 macOS is the
  performance reference; Windows and Linux retain correctness/build
  regression coverage.
- **UX-05:** graceful errors, world backups/migration, recovery guidance
  and a clearly documented 1.0 save-compatibility policy.

## 5. Dependency-ordered milestones

Each milestone stays open until its exit checks pass. Reuse working code and
land focused changes; a milestone is not permission for a blanket rewrite.

### Release plan

Adopted by the owner on 2026-10-15. Each release is a small, themed slice of
the milestones below, taken in this order. There are no dates: a version
ships when its own scope passes the checks in [§7](#7-feature-completion-and-release-policy).
Unfinished work moves to a later version instead of holding a release open or
shipping half-done. Patch releases (0.8.1 and so on) carry fixes only.
There are no release candidates or pre-releases (owner, 2026-10-17): a version
is tagged only once its scope is Verified, and testers get that release.
Tags are two-part (owner, 2026-10-22): `v0.9` or `1.0`, not `v0.9.0`
([releases](releases.md)).
Exception (owner, 2026-10-20): v0.8 was declared done with its implementation
complete but its player acceptance and streaming budget not yet passed; those
checks moved to later versions (see its status and the
[delivery record](delivery-records.md#34-v080-delivery-record--2026-10-20)).
Exception (owner, 2026-10-25): v0.11 is tagged without its exit checks,
the owner's play and the idle-machine menu frame-time run. The frame-time
run moved to v0.18 and the rows stay Implemented, unverified.
Exception (owner, 2026-10-22): v0.10 is tagged once merged, before its exit
check, because the owner wants players on the updater as soon as possible
and the check (updating a real v0.10 install) needs a later release to update
to. The rows stay Implemented, unverified until it passes.
Exception (owner, 2026-10-29): v0.12 is tagged after the owner's play,
without its frame-time gate: the three-run `materials` set moved to v0.18
with the gate, and the rows stay Implemented, unverified until it passes.
Exception (owner, 2026-10-31): v0.13 is tagged after the owner's play,
without a frame-time gate: the 240 FPS check stays with v0.18, and the rows
stay Implemented, unverified until it passes.
Exception (owner, 2026-11-23): v0.16 is to be tagged and released after the
owner's play, without its offscreen frame-time run, which needs the
reference Mac. The run is still owed (with v0.17's, or at the latest the
v0.18 gate), and the rows stay Implemented, unverified until it passes.
Exception (owner, 2026-11-23): v0.17 is to be tagged and released after the
owner's play, without its offscreen frame-time run, which needs the
reference Mac. It is owed with v0.16's, at the latest at the v0.18 gate
(superseded by the 2026-11-25 exception below, which moves it to v1.0),
and the rows stay Implemented, unverified until it passes.
Exception (owner, 2026-11-25): v0.18 is to be tagged and released after the
owner's play, without any frame-time run. The offscreen and windowed suites
for v0.16, v0.17 and v0.18 are still owed, along with the runs v0.18
carried (PERF-03's streaming budget, v0.11's menu and title run and v0.12's
`materials` runs). They move to v1.0's acceptance pass, listed in the
[final acceptance record](#8-final-acceptance-record-for-10), and the rows stay
Implemented, unverified until they pass. The owner's report that higher
render distances ran slower than in v0.17 was not measured; the suspects
are listed in the [delivery record](delivery-records.md#38-v018-delivery-record--2026-11-25).
Change (owner, 2026-11-27): the frame-time runs the exceptions above moved
to v1.0 are dropped, and releases no longer record one
([current plan](#current-plan--updated-2026-11-13)).

The owner approved these releases before playing them. The approval dates
below are separate from the [publication times](delivery-records.md#published-updates).
These exceptions leave each requirement's verification state unchanged.

- **2026-12-08** — 1.8, including v1.1 through v1.8 and the hardening from
  [#148](https://github.com/BrendanH18/VoxelCraft/pull/148) through
  [#156](https://github.com/BrendanH18/VoxelCraft/pull/156).
- **2026-12-11** — 1.10, including v1.9, v1.10 and the fixes from
  [#157](https://github.com/BrendanH18/VoxelCraft/pull/157) through
  [#164](https://github.com/BrendanH18/VoxelCraft/pull/164),
  [#173](https://github.com/BrendanH18/VoxelCraft/pull/173) and
  [#174](https://github.com/BrendanH18/VoxelCraft/pull/174).
- **2026-12-11** — 1.11, including the [dedicated server](#v111-plan-2026-12-11)
  and [reliability fixes](#v111-server-reliability). This waiver applies
  to the owner's 1.11 playtest only.

Work on the earliest unreleased version. Start a later one early only where
its dependencies allow and it doesn't stall the current one. Version 1.0 is
every mandatory requirement in this roadmap, Verified; nothing in it is
optional for 1.0 unless the owner records a deferral or fidelity exception.

| Version | Theme | Milestones | Main content | Status |
|---|---|---|---|---|
| v0.8 | Foundations | Finish M0, M1 | Valid M5 baseline and the per-requirement inventory; mob pathfinding, Java spawn categories, shape-aware light, simulation distance; pause/death/save scenarios on every input path | Done (owner, 2026-10-20), tagged `v0.8.0` at `58b547b`. Rows stay Implemented, unverified: player acceptance moved to v0.9 and the streaming budget (PERF-03) to v0.18; [delivery record](delivery-records.md#34-v080-delivery-record--2026-10-20) |
| v0.9 | Block states | M2: BLD-04, BLD-06 | Top and double slabs, waterlogging, door hinges, floor/ceiling buttons and levers, wall grindstones, corner-stair light; reserved state ranges for later content | Done (owner, 2026-10-22), tagged `v0.9`. Rows stay Implemented, unverified: the windowed performance check moved to v0.18; [delivery record](delivery-records.md#35-v09-delivery-record--2026-10-22) |
| v0.10 | Updates | M7 early: UX-04b, part of UX-05a | In-game update check, signed download, pre-update world backup and install on Windows and Apple Silicon Macs ([design](updates.md)); worlds whose level file can't be read are no longer started fresh. See [v0.10 scope](#v010-scope-updates) | Tagged `v0.10` on 2026-10-22 before its exit check (owner exception). Rows stay Implemented, unverified until the owner updates a real v0.10 install; [record](delivery-records.md#v010-scope-updates) |
| v0.11 | Menus and settings | M7 early: UX-03a/b, UX-05a | Java's title screen, world list and Edit World screen; Java-style options screens, key rebinding, GUI scale and per-category volume; consistent menu navigation and error screens. See [v0.11 scope](#v011-scope-menus-and-settings) | Done (owner, 2026-10-25), tagged `v0.11` from `ec74556` without its exit checks. Rows stay Implemented, unverified: the menu and title frame-time run moved to v0.18; [record](delivery-records.md#v011-scope-menus-and-settings) |
| v0.12 | Building materials | Close M2 | Missing wood, stone, copper and colour family members, the unregistered reference fuel items, signs, banners, item frames, cauldrons and campfires; coral wall fans; falling and dripping dripstone, tilting dripleaf. See [v0.12 scope](#v012-scope-building-materials) | Done (owner, 2026-10-29), tagged `v0.12` ([#55](https://github.com/BrendanH18/VoxelCraft/pull/55)). Rows stay Implemented, unverified: the `materials` frame-time gate moved to v0.18; [record](delivery-records.md#v012-scope-building-materials) |
| v0.13 | Terrain | M3: GEN-01..03 | Density terrain with overhangs from the climate noise (original noise, FE-01); caves and aquifers fitted to it, springs, glow lichen and an ore pass; deep-dark terrain with sculk; giant spruce and jungle trees and the remaining biome features; bubble columns, fire spread, offhand and shields carried from v0.12. See [v0.13 scope](#v013-scope-terrain) | Done (owner, 2026-10-31), tagged `v0.13` ([#57](https://github.com/BrendanH18/VoxelCraft/pull/57)). Rows stay Implemented, unverified until the frame-time check in v0.18; [record](delivery-records.md#v013-scope-terrain) |
| v0.14 | Structures | M3: GEN-05..07 | A Java structure-template (jigsaw) system; villages, outposts, bastions, fossils, shipwrecks, ocean ruins and monuments built from it; buried treasure and explorer maps; Java loot random sequences. See [v0.14 scope](#v014-scope-structures) | In progress (2026-11-03): scope approved with original templates (no fidelity exception yet); all of items 0–7 implemented, unverified: world generation 3, the jigsaw engine and villages ([record](verification/2026-11-03-v0.14-jigsaw-villages.md)), outposts and bastions ([record](verification/2026-11-03-v0.14-outposts-bastions.md)), ruined portals and buried treasure ([record](verification/2026-11-03-v0.14-portals-treasure.md)), fossils, desert wells and trail ruins ([record](verification/2026-11-03-v0.14-fossils-wells-trail-ruins.md)), maps, explorer maps and Java loot sequences ([record](verification/2026-11-03-v0.14-maps.md)); terrain blending for villages and outposts added on 2026-11-09 ([record](verification/2026-11-09-structure-terrain-blending.md)). Tagged `v0.14` on 2026-11-16 after the [tag gate run](verification/2026-11-16-tag-gate-run.md); its release was published on 2026-11-23. Done (owner, 2026-11-23): the owner played the v0.16 build, which also carries it |
| v0.14 (planned as v0.15) | Wildlife | M4: MOB-03/04, FOO, ENV-03 | Bats, frogs, pandas, polar bears, armadillos, mooshrooms, strays, bogged, phantoms and zombie horses (with lightning); drowned conversion and the cat spawner; melon, pumpkin and beetroot crops; animal and mount acceptance. See [v0.14 scope](#v015-scope-wildlife) | Implemented, unverified (2026-11-04): started early while v0.14 waits for the owner's play; four tracks (lightning and undead mounts, crops and bees, passive mobs, hostiles) merged and council-reviewed ([integration](verification/2026-11-04-v0.15-integration.md)); copper golems (2026-11-05), then creaking and resin, allays, sniffers and ocean ruins with suspicious blocks (2026-11-06, [integration](verification/2026-11-06-v0.15-final-integration.md)) complete the scope. Published in [v0.14](delivery-records.md#published-updates) and played by the owner in the v0.16 build (2026-11-23) |
| v0.14 (planned as v0.16) | Deep dark and trials | M3 + M4 + PRO-07 | Ancient cities with sculk and the warden; trial chambers with breezes, trial spawners, vaults and the mace; tridents, spears and the other modern weapon families; a jukebox with music discs. See [v0.14 scope](#v016-scope-deep-dark-and-trials) | Implemented, unverified (2026-11-07): scope approved by the owner on 2026-11-06; four tracks (sculk and the warden, ancient cities and music, trial chambers, weapons) merged and integrated ([integration](verification/2026-11-07-v0.16-integration.md)). Published in [v0.14](delivery-records.md#published-updates) and played by the owner in the v0.16 build (2026-11-23) |
| — | Stabilisation | Gate before the v0.14 tag | No new content: the entity frame-time fix and a full scene run, terrain blending for generation 3 structures, the audit's data fixes, the owner's play, and one tag for v0.14. See the [stabilisation gate](#stabilisation-gate-before-v017) | In progress (2026-11-09). The owner lifted its content freeze on 2026-11-12; the frame-time gate passed and v0.14 was tagged on 2026-11-16 ([record](verification/2026-11-16-tag-gate-run.md)). Done (owner, 2026-11-23): the owner played the v0.16 build, which carries generation 3's structures, and asked for v0.16 to be released |
| v0.15 | Villages and raids | Close M4 | Working lecterns, looms, cartography tables and stonecutters; illagers, woodland mansions, raids; remaining villager behaviour; the M4 exit checks. Added by the 2026-11-09 audit ([list](#content-assigned-by-the-2026-11-09-audit)): the remaining Java 26.3 mobs (happy ghasts, nautiluses, camel husks, parched), mobs holding and picking up equipment, chainmail, books, bundles, spyglasses, armor trims, the remaining status effects and potions, and the village template catalogue | Implemented, unverified (2026-11-18): scope approved by the owner, all eight tracks merged and checked together ([v0.15 scope](#v015-scope-villages-and-raids), [integration](verification/2026-11-18-v0.15-integration.md)); the offscreen frame-time suite passes ([run](verification/2026-11-18-v0.15-frame-time.md)); the owner played it in the v0.16 build on 2026-11-23, and it reaches players in the v0.16 release. Tagged `v0.15` at `b16fe0b5` on 2026-11-18, but its release build stopped at the version check because `Cargo.toml` still said 0.14.0, so that build produced no draft. Version 0.15.0 and its release notes followed at `53194210`, the final tag target. There was no separate v0.15 download. Part of its list was built early by [build-5000 wave 1](verification/2026-11-12-build-5000/wave-1.md) and ships in v0.14 (see the [assigned content](#content-assigned-by-the-2026-11-09-audit)) |
| v0.16 | The End and the Wither | Close M3; M5 | End cities and ships (the last GEN-05 structures, then the M3 exit checks), shulkers and shulker boxes, elytra and fireworks, dragon respawn; Wither summoning, Nether stars and beacons; the no-cheat progression playthrough. Added by the 2026-11-09 audit ([list](#content-assigned-by-the-2026-11-09-audit)): poplar, cinnabar and sulfur with their terrain and the sulfur cube, abandoned camps, mob heads, infested blocks, nether gold ore, conduits, and the reassessment of dungeons, mineshafts, strongholds, shipwrecks and monuments | Released (owner, 2026-11-23): played by the owner, tagged `v0.16` at `0848508` ([#113](https://github.com/BrendanH18/VoxelCraft/pull/113)) and published as the latest release, without its offscreen frame-time run (owner exception above). Rows stay Implemented, unverified. Implemented (2026-11-21): scope approved by the owner, eight tracks in two waves, all merged and integrated: wave 1 (Outer End, flight and storage, Wither and beacons, generation 5 Overworld) on 2026-11-20, wave 2 (classic and ocean structures, dragon respawn and the M5 audit, wave 1 leftovers, the M3 exit audit) on 2026-11-21. The owner dropped the frame-time run on 2026-11-27. See the [v0.16 scope](#v016-scope-the-end-and-the-wither) |
| v0.17 | Redstone and automation | M6 | Java update order, pistons with entity push and slime/honey, the crafter, remaining sensors and workstations; reference farms, clocks and sorters across save/reload. Added by the 2026-11-09 audit: the furnace minecart | Released (owner, 2026-11-23): played by the owner, tagged `v0.17` at `d5c1fee` after [#116](https://github.com/BrendanH18/VoxelCraft/pull/116) and [#117](https://github.com/BrendanH18/VoxelCraft/pull/117) and published as the latest release, without its offscreen frame-time run (owner exception above). Rows stay Implemented, unverified. Implemented (2026-11-23): scope approved by the owner; all ten tracks merged and integrated ([#115](https://github.com/BrendanH18/VoxelCraft/pull/115)), and every reference contraption matches Java. The offscreen frame-time run remains. See the [v0.17 scope](#v017-scope-redstone-and-automation) |
| v0.18 | Polish and performance | M7: UX, §6 | Typography/contrast, material and mob art, inventory/recipe navigation, HUD/workstations, title/world identity, atmosphere and accessibility ([scope](#v020-scope-presentation-and-performance)); subtitles, asset and sound review in play (including the v0.12 blocks' own sounds), and menu fixes found since v0.11; the 120 FPS gate in every scene, including v0.8's streaming budget (PERF-03), and the performance check for the v0.8 and v0.9 rows, v0.11's menu and title frame-time run and v0.12's `materials` runs, which moved here unverified ([v0.12 profile](verification/2026-10-29-v0.12-finish.md#frame-time)). The per-frame entity model rebuild that profile found was removed on 2026-11-09 ([record](verification/2026-11-09-entity-frame-time.md)); the streaming route's main-thread terrain column rebuilds from mob biome queries were addressed in the [streaming follow-up](verification/2026-11-09-streaming-biomes-and-gen07.md); the remaining tick work and per-frame sign text are still owed, and the gate was to be measured again here (v0.14 passed it on 2026-11-16, [record](verification/2026-11-16-tag-gate-run.md)). The performance runs in this scope moved to v1.0 and were dropped by the owner on 2026-11-27 | Played by the owner and [published](delivery-records.md#published-updates) on 2026-11-25 without its frame-time runs (owner exception above), which moved to v1.0 with v0.18's unmet exit and were dropped on 2026-11-27. Rows stay Implemented, unverified or Partial. Implemented, unverified (2026-11-24): the owner approved an eleven-track plan ([v0.18 plan](#v018-plan-2026-11-23)); all eleven tracks are merged and integrated, every art round's look approved by the owner and the code reviewed. Presentation scope expanded by the owner on 2026-11-05. Each release then recorded its own frame-time run ([§6.1](#61-reference-configuration-and-frame-time-gate)), so what stayed here was the final gate (dropped with all release runs on 2026-11-27) |
| v1.0 | Acceptance | M7 exit, §8 | Every mandatory row Verified; fresh-world and long-session playthroughs; save-compatibility policy; installer and update checks; current stable Java scope reconciled | In progress (2026-11-25): the owner approved a ten-track acceptance build ([v1.0 plan](#v10-plan-2026-11-25)); Java 26.3 is still the current stable release. Implemented, unverified (2026-11-26): all ten tracks and five follow-ups merged and integrated. Played by the owner (2026-11-27), who reported that it plays really well; the frame-time runs were dropped by the owner the same day. The owner chose to close the Partial rows first (2026-11-27); the gap-closing tracks and the final wave (2026-11-27 to 2026-11-28) closed them but BLD-05c, the version is 1.0.0 and the release notes are written ([gap plan](#v10-gap-plan-2026-11-27)). The owner approved the overnight looks and chose to close FE-05 (final Track F11) on 2026-11-28. F11 merged the same day. Played by the owner at `1d3d4b2` (2026-11-29), which verified 18 more rows (21 Verified, 103 Implemented, unverified, 1 Partial); the owner reviewed the 103 remaining rows. The owner chose to close them first ([second gap round](#v10-round-2-2026-11-29), 2026-11-29): its 18 tracks and 24 follow-ups merged by 2026-11-30 and the inventory was refreshed (21 Verified, 104 Implemented, unverified, none Partial; 42 rows with nothing open, 62 with items left). The owner accepted the 62 known gaps on 2026-11-30. [1.0](delivery-records.md#published-updates) shipped on 2026-12-02 UTC |
| v1.1 | Known gaps, round 1 | Post-1.0 | The known-gap items of the 62 rows `1.0` shipped with that need no owner decision, in seven tracks, and issue [#129](https://github.com/BrendanH18/VoxelCraft/issues/129); a second texture page for 32 × 32 art (decision 9, approved). See the [v1.1 plan](#v11-plan-2026-12-01) | Implemented, unverified (2026-12-02): plan approved by the owner on 2026-12-01; all seven tracks merged and integrated ([integration](#v11-plan-2026-12-01)); 8 of the 62 known-gap rows have nothing open, 54 still name items. New worlds use generation 8; LAN protocol 9. Included in [1.8](delivery-records.md#published-updates) before the owner's play |
| v1.2 | Known gaps, round 2 | Post-1.0 | The remaining known-gap items that need no owner decision, and four decisions the owner turned into work: block-state additions (decisions 3, 4 and 10, kelp and cave vine ages), Biome Blend (decision 12), a textured mob renderer (decision 11) and quarter-level smooth lighting (decision 8), in ten tracks. See the [v1.2 plan](#v12-plan-2026-12-02) | Implemented, unverified (2026-12-02): plan approved by the owner on 2026-12-02; all ten tracks and two follow-ups (2b, 2c) merged and integrated ([integration](#v12-plan-2026-12-02)); 9 more of the 54 known-gap rows have nothing open, 45 still name items. New worlds use generation 9; LAN protocol 10. Included in [1.8](delivery-records.md#published-updates) before the owner's play |
| v1.3 | Known gaps, round 3 | Post-1.0 | Textured mob renderer round 2 and remaining worn heads, mob fluid/flying movement and AI edge cases, left-hand models/poses/particles/LAN & block polish, and smooth-light partial-face blending, colour-family art, dispensing and combat stats, in four tracks. See the [v1.3 plan](#v13-plan-2026-12-02) | Implemented, unverified (2026-12-03): all four tracks merged and integrated ([record](verification/2026-12-03-v1.3-known-gaps-round-3.md)); LAN protocol 11. Included in [1.8](delivery-records.md#published-updates) before the owner's play |
| v1.4 | Advancements, statistics, archaeology and commands | Post-1.0 | The deferred side features DEF-01 (advancements and statistics), DEF-02 (the rest of archaeology) and part of DEF-03 (target selectors and more commands), in five tracks, with a 1.4.0 version and release notes covering v1.1 to v1.4. See the [v1.4 plan](#v14-plan-2026-12-03) | Implemented, unverified (2026-12-04): all five tracks merged ([records](#v14-plan-2026-12-03)). Included in [1.8](delivery-records.md#published-updates) before the owner's play |
| v1.5 | Side features, round 2 | Post-1.0 | Wolf coats (Java's nine variants) so The Whole Pack can be earned; scoreboards and teams; NBT paths, `/data`, `/execute store`, `/summon` with NBT and boss bars; command blocks; split-screen and LAN parity for v1.4's advancements and statistics; custom skins (DEF-04), in six tracks. See the [v1.5 plan](#v15-plan-2026-12-04) | Implemented, unverified (2026-12-05): plan approved by the owner on 2026-12-04; all six tracks merged and integrated ([records](#v15-plan-2026-12-04)); version 1.5.0, LAN protocol 13. Included in [1.8](delivery-records.md#published-updates) before the owner's play |
| v1.6 | Data packs and functions | Post-1.0 | Side features, round 3: data packs and resource packs (DEF-05), functions, `/execute on` and predicates (the rest of DEF-03), item modifiers, `/item`, `/loot` and `/random`, and the v1.5 follow-ups, in six tracks. See the [v1.6 plan](#v16-plan-2026-12-06) | Implemented, unverified (2026-12-06): plan approved by the owner on 2026-12-06; all six tracks merged and integrated ([records](#v16-plan-2026-12-06)); version 1.6.0, LAN protocol 14. Included in [1.8](delivery-records.md#published-updates) before the owner's play |
| v1.7 | Packs and commands | Post-1.0 | Side features, round 4: the rest of DEF-05 (pack recipes, loot, tags and advancement rewards; resource pack models, animated and high-resolution textures, colour maps, music, the pack screens) and the rest of DEF-03 (world border, `/tick`, `/forceload`, `/fillbiome`, `/place`, `/spreadplayers`, `/attribute`, `/ride`, `/spectate`, chat commands, `/stopsound`, `/stopwatch` and the deferred `execute` conditions), in six tracks. See the [v1.7 plan](#v17-plan-2026-12-07) | Implemented, unverified (2026-12-07): plan approved by the owner on 2026-12-07; all six tracks merged and integrated ([records](#v17-plan-2026-12-07)); version 1.7.0, LAN protocol 15; DEF-03 and DEF-05 stay Partial for the gaps the records name. Included in [1.8](delivery-records.md#published-updates) before the owner's play |
| v1.8 | Finish packs and commands | Post-1.0 | Side features, round 5: what DEF-05 (packs) and DEF-03 (commands) still name. Loot context and the gameplay loot tables, tags in block, mob and item behaviour, pack models for neighbour-shaped blocks and item model properties, high-resolution art in the world and pack languages, styled text with click and hover events, the attributes the game doesn't read yet and the other command leftovers, and the locator bar and dialogs with `/waypoint` and `/dialog`, in seven tracks, with issue [#142](https://github.com/BrendanH18/VoxelCraft/issues/142). See the [v1.8 plan](#v18-plan-2026-12-07) | Implemented, unverified (2026-12-08): plan approved by the owner on 2026-12-07; all seven tracks merged and integrated ([records](#v18-plan-2026-12-07)); version 1.8.0, LAN protocol 16; DEF-03 and DEF-05 stay Partial for the narrower gaps the records name. [1.8](delivery-records.md#published-updates) shipped on 2026-12-09 UTC with v1.1 through v1.7 and fixes from #148 to #156. The owner waived pre-release play |
| v1.9 | Java 26.4 | Post-1.0 | Java 26.4 ("Deep Freeze") parity once it is released as a stable version (ice caves, icicles, frostbites, the Freezing effect and the rest of its changes); planned after its release, not from pre-releases (§1.2). Chosen by the owner on 2026-12-04 as v1.6, moved to v1.7 on 2026-12-06, to v1.8 on 2026-12-07 and to v1.9 later that day, while 26.4 was still a release candidate. See the [v1.9 plan](#v19-plan-2026-12-08) | Implemented, unverified (2026-12-09): plan approved by the owner on 2026-12-08; all eight tracks merged and integrated ([records](#v19-plan-2026-12-08)); version 1.9.0, LAN protocol 17, new worlds on generation 11; MC-311780's trigonometry is the one 26.4 change not followed. Included in [1.10](delivery-records.md#published-updates) before the owner's play |
| v1.10 | Per-player dimensions and known gaps, round 4 | Post-1.0 | LAN players travel between dimensions on their own (the first multiplayer work after 1.0), issue [#147](https://github.com/BrendanH18/VoxelCraft/issues/147), and the known-gap items that need no owner decision: LAN and UI, mob AI, textured mobs, block and sound polish, commands, packs and loot, and world generation, in eight tracks. See the [v1.10 plan](#v110-plan-2026-12-10) | Implemented, unverified (2026-12-10): plan approved by the owner on 2026-12-10; all eight tracks merged and integrated ([records](#v110-plan-2026-12-10)); version 1.10.0, LAN protocol 18, new worlds on generation 12. [1.10](delivery-records.md#published-updates) shipped on 2026-12-12 UTC with v1.9, fixes from #157 to #164, #173 and #174, and a playtest waiver |
| v1.11 | Dedicated server | Post-1.0 | The whole game run with no window and no local player (`voxelcraft --server`); Java's `server.properties`, console, logs, autosave and clean stop; operators, whitelist and bans with their commands and permission levels; the Multiplayer screen's saved server list with a status ping. See the [v1.11 plan](#v111-plan-2026-12-11) | Implemented, unverified (2026-12-11): plan approved by the owner on 2026-12-11; all four tracks merged and integrated ([records](#v111-plan-2026-12-11)); version 1.11.0, LAN protocol 19. [1.11](delivery-records.md#published-updates) shipped on 2026-12-12 UTC with the [server reliability follow-up](#v111-server-reliability) and a playtest waiver |
| v1.12 | A shared world and known gaps, round 5 | Post-1.0 | Commands, selectors and the Tab list across dimensions; dedicated server leftovers (`/locate`, tab completion, Windows console shutdown); textured Nether, End and equine mobs; mob AI, text, command and block polish leftovers; owner decisions 6 and 13; CI issues #184 and #193, in nine tracks. See the [v1.12 plan](#v112-plan-2026-12-14) | Implemented, unverified (2026-12-14): plan approved by the owner on 2026-12-14; all nine tracks merged and integrated ([records](#v112-plan-2026-12-14)); version 1.12.0. The [command discovery follow-up](#v112-command-discovery) introduced protocol 21. The [three-month build](#three-month-build) uses LAN protocol 22. The owner asked for the release on 2026-12-22 and [1.12](delivery-records.md#published-updates) shipped on 2026-12-24 UTC |
| v1.13 | Mods | Post-1.0 | Mod support (DEF-06): sandboxed WebAssembly mods with events, world, entity and player operations, commands, custom blocks, items and mobs, screens, HUD and keys, bundled data and resource packs, multiplayer checks, a Mods screen, a Rust SDK and example mods; and Java 26.4.1, in fifteen tracks. See the [v1.13 plan](#v113-plan-2026-12-22) | Implemented, unverified (2026-12-22): chosen by the integrator at the owner's request; the owner hasn't reviewed the [design](mods.md). All fifteen tracks merged and integrated, with two reviews ([record](verification/2026-12-22-v1.13-integration.md)); version 1.13.0, LAN protocol 23. Included in the [1.14 tag](delivery-records.md#114-release-preparation) |
| v1.14 | Everyday Java, world types and textured mobs | Post-1.0 | What the [gap audit](verification/2026-12-22-gap-audit.md) found missing in ordinary play: torches on walls, leaves that stay, cactus, suffocation, the void, Java's bed rules, attribute tooltips, held-item poses, particles, screenshots and the F3 keys; World Type (Superflat, Large Biomes, Amplified, Single Biome, Debug Mode), Generate Structures and Bonus Chest; textures for the 45 mob kinds, the dragon and the boats that were still plain boxes, and for everything else that flies, rolls or stands, in twenty tracks. See the [v1.14 plan](#v114-plan-2026-12-22) | Implemented, unverified (2026-12-23): all twenty tracks merged and integrated ([record](verification/2026-12-23-v1.14-integration.md)); version 1.14.0, LAN protocol 24. Tagged [1.14](delivery-records.md#114-release-preparation) at `9ae5c4f8` on 2026-12-24 with v1.13. Publication and the owner's play remain separate |
| v1.15 | Worlds made by players | Post-1.0 | [Custom dimensions](custom-dimensions.md) for packs and mods, [map-making tools](map-making.md), entities and independent levels for local controllers and CLI players. See the [plan](#v115-proposal). | Implemented, unverified. Version 1.15.0, LAN protocol 25. [Integration record](verification/2026-12-24-v1.15-integration.md) and [combined results](verification/2026-12-25-v1.15-integration.md#combined-results). Tagged [1.15](delivery-records.md#115-release-preparation) at `00372d2b5` for private review. DEF-03 and DEF-05 remain Partial. |

Notes:

- v0.10 and v0.11 were inserted on 2026-10-22 (owner priority: updates and
  menus before content). Releases planned as v0.10–v0.18 before that date are
  now v0.12–v0.20, and the documents were renumbered to match; older commits
  and pull requests use the old numbers.
- v0.14 and v0.15 interleave M3 and M4 because structures need their residents:
  ancient cities need the warden, trial chambers breezes and bogged, mansions
  and raids the illagers. M4's exit checks run at v0.15; M3's run at v0.16,
  once End cities and ships (GEN-05) exist alongside shulkers and elytra.
- M2 comes before structures because Java templates use the full set of block
  states (waterlogged stairs, top slabs, hinged doors).
- v0.13's terrain-noise decision was made on 2026-10-30: original noise,
  recorded as fidelity exception FE-01 in [§1.4](#14-what-can-follow-10).
- Recheck the latest stable Java release when planning each version (§1.2) and
  slot new core content into an unreleased version as an explicit scope change.
- When a version ships, set its status here, add a delivery record to the
  [delivery records](delivery-records.md) like
  [v0.7.0's](delivery-records.md#33-v070-delivery-record--2026-10-14) and list
  its unfinished members in the release notes. Moving an item to another version is an edit to this
  table, recorded with the reason.
- The 2026-11-09 audit slotted every piece of Java 26.3 content that had no
  release into v0.15 to v0.18 (see
  [content assigned by the audit](#content-assigned-by-the-2026-11-09-audit)).
  These are the audit's assignments, made on the owner's instruction to fix
  its findings; the owner may move any of them. v0.15 and v0.16 are now the
  two largest releases in the plan and are the natural ones to split.
- Performance no longer waits for v0.18. Each release records a frame-time
  run and may not make a scene worse without a recorded reason
  ([§6.1](#61-reference-configuration-and-frame-time-gate)); v0.18 keeps the
  final gate and the presentation work. (Superseded 2026-11-27: releases
  no longer record a run; problems come in as GitHub issues.)
- After 1.0: multiplayer (dedicated servers, per-player LAN and split-screen
  dimensions) and the side features in [§1.4](#14-what-can-follow-10) get their
  own v1.x roadmap.

<a id="stabilisation-gate-before-v017"></a>

#### Stabilisation gate: before the v0.14 tag

Added by the [2026-11-09 audit](verification/2026-11-09-project-audit.md).
v0.14's three parts (planned as v0.14, v0.15 and v0.16) were merged
without being run, so the next release
is a gate, not a version: it adds no blocks, items, mobs or structures, and
v0.15 was not to start until it passed; on 2026-11-12 the owner asked for
building to continue, which lifts that freeze and leaves the exit below
owed. Work items:

1. **Data fixes.** *Implemented, unverified (2026-11-09,
   [record](verification/2026-11-09-audit-data-fixes.md)).* Brewing is
   compared both ways with a fixture extracted from the 26.3 server jar
   (279 recipes: 259 match, 20 wait for the four trial potions); fermented
   spider eye, the golden carrot, rabbit's foot and corruption mixes and
   Invisibility were added. Eight villager offers and one wandering-trader
   offer that named items wrongly are restored. Every missing registry name
   has a release in `registry_gaps.json` (122 blocks, 309 items, 5 potions),
   checked by `tests/java_registry.rs`.
2. **Entity frame time.** *Implemented; the gate run is still owed
   (2026-11-09, [record](verification/2026-11-09-entity-frame-time.md)).*
   Plain mob boxes are drawn as GPU instances and random block ticks look
   their rule up in a table. Offscreen comparison runs, one a side, moved
   the five simulation scenes' 1% low from 201–226 to 263–300 FPS and p99
   from 3.8–4.4 to 2.5–2.9 ms. They are not gate evidence: the machine was
   on battery and in use, so no windowed run was valid. Streaming
   failed its budget in that run (p99 11.5 ms against 8.33 ms). The
   [streaming follow-up](verification/2026-11-09-streaming-biomes-and-gen07.md)
   retains worker-computed original terrain heights with loaded columns so
   gameplay biome queries no longer rebuild evicted density fields. Three
   short offscreen comparisons per build reduced p99 to 3.635–4.157 ms and
   the slowest 1%'s mean tick phase to 2.722–3.046 ms. These remain ineligible:
   other desktop workloads were active, some repeats missed tick tolerance
   and both builds had unexplained outliers. The gate remains unverified.
   *Full windowed run (2026-11-11,
   [record](verification/2026-11-11-gate-run.md#scene-run)):* all 24
   runs were valid and the gate fails. Most world-scene runs have a 1% low
   near 110–115 FPS with p99 at one 120 Hz refresh (8.3–8.6 ms); their
   slowest frames wait 7–8 ms to acquire a drawable while the game's own
   work stays near 1 ms. *Cause found (2026-11-14,
   [record](verification/2026-11-14-drawable-wait.md)):* with GPU timing,
   frames that wait for a drawable have about 2 ms of render-pass GPU
   work, and the slowest 1% of offscreen frames, which wait for the GPU,
   averaged 2.7–3.3 ms in a repeated pass, so
   the macOS compositor most likely holds the drawables. Frame latency 1
   improves but doesn't fix it and exclusive fullscreen is pinned to
   120 FPS. Offscreen, the game's own frames reach a 1% low of 307–368 FPS
   and p99 2.1–3.0 ms in building, entities, automation and survival, and
   texture paging measures within noise of an unpaged build; the
   steady-state drop from the 2026-10-16 baseline most likely lies in the
   wait, though the baseline build wasn't profiled. These were short runs
   with the machine in use, not gate evidence.
3. **Terrain blending for generation 3 villages and outposts.**
   *Implemented, unverified (2026-11-09,
   [record](verification/2026-11-09-structure-terrain-blending.md)).* A
   first attempt with Java's `beard_thin` kernel alone failed: pieces stood
   up to 19 blocks from the surrounding ground and the kernel reaches 12.
   The delivered version first chooses each rigid piece's floor so the
   ground around it is within reach, rejecting pieces (and starts) that
   can't fit, then applies the Java-shaped kernel before surface rules and
   features. Pillars and hillside cuts are gone in the tested fixtures (at
   most 1 foundation block, 3 blocks of ring error and a 3-block step,
   against 19 before). The cost is availability on steep ground: over 2,025
   placement cells on each of three seeds, village starts fell from 996 to
   791 and outposts from 146 to 100, and the mean village lost about three
   pieces. Generations 1 and 2 are unchanged. Ancient cities, trail ruins
   and trial chambers keep their older approximations of `beard_box`,
   `bury` and `encapsulate`.
4. **An agent run of v0.14.** *Scripted captures done; limited
   hands-on play now reached (2026-11-09,
   [record](verification/2026-11-09-stabilisation-pass.md)).* Villages,
   an outpost, a ruined portal, trail ruins, a warm ocean ruin, an ancient
   city, a trial chamber and 17 of the v0.14 mob kinds were drawn
   from the merged build and looked at. Bastions, Nether fossils, desert
   wells, buried treasure, cold ocean ruins and the other content that
   record lists were not captured. Two
   hands-on sessions through computer use played for zero minutes: a bare
   executable isn't visible to it (fixed by `scripts/test-app.sh`), and
   the owner's screen was locked, which leaves no window to attach to.
   A later GPT-6.1 Terra session in the [streaming follow-up](verification/2026-11-09-streaming-biomes-and-gen07.md)
   created a survival world, moved along the shoreline and into the ocean,
   used inventory and pause menus, saved and reopened. It also inspected
   city and trial-chamber captures. *Further captures and play
   (2026-11-10, [record](verification/2026-11-10-stabilisation-captures.md)):*
   bastions of all four kinds, Nether fossils, a desert well, buried
   treasure dug out with its loot, a cold ocean ruin, trail ruins cut away,
   the v0.14 blocks, brushing and the v0.14 items were drawn and
   looked at. Three defects were found and fixed: Nether fossils now
   apply Java's `beard_thin`, generation 3 swamp shores get grass and
   Java's swamp water pools instead of bare dirt, and the F3 columns no
   longer overlap. A Terra session reached a village, the new mobs, a
   trident, a trial chamber and an ancient city before the screen locked.
   It found Java's `@s` target rejected by `/effect` and `/enchant`
   (fixed). *Look after the fixes (2026-11-11,
   [record](verification/2026-11-10-stabilisation-captures.md#look-after-the-fixes-2026-11-11)):*
   seed 9's Nether fossil now rests on a bearded shelf and generation 3
   swamp shores are grass with pools. A further Terra session lost the
   window to the screen lock before playing anything. *Hands-on play
   (2026-11-11, [record](verification/2026-11-11-gate-run.md#hands-on-play)):*
   with the owner at the machine, Terra played the jukebox (pass) and a
   save and reload (position, inventory, weather, time, effects and the
   jukebox's disc survived). It couldn't turn the camera reliably, so
   trading, brewing, the mace, the trident, spawner waves, vaults,
   shriekers and the warden, lightning, a bastion and brushing by hand
   were reached at most and remain unverified. Its one defect, the
   player's own effect swirls spawning at twice Java's rate in blended
   colours, is fixed. For the next pass, Java's aiming commands were added
   (2026-11-11): `/tp @s x y z yaw pitch`, `/tp … facing …` and `/rotate`.
5. **Documentation.** *Done (2026-11-09).* History moved to the
   [delivery records](delivery-records.md), the
   [inventory](requirements.md) refreshed against `main` and its 26
   stranded rows given releases, and `tools/check_doc_links.py` added to
   CI.
6. **Still owed before the tag.** The owner's play of a new generation 3
   world. (The agent hands-on pass of the encounters item 4 couldn't
   finish was dropped by the owner on 2026-11-14: the owner's play covers
   them, and they stay unverified until then.) Cargo is at 0.14.0 (0.16.0 until the owner's renumbering on 2026-11-13),
   and `packaging/RELEASE-NOTES.md` covers all of v0.14 with its known gaps.
   The frame-time gate (PERF-02/03) is done. The 2026-11-11 run had three
   valid windowed runs of every scene and failed what was then a 240 FPS
   gate ([record](verification/2026-11-11-gate-run.md#scene-run)) on a
   drawable wait. The [2026-11-14 record](verification/2026-11-14-drawable-wait.md)
   ran the experiment matrix and profiled the steady-state drop: the wait
   most likely belongs to the macOS compositor, none of the presentation
   options tried removes it, and the game's own frames pass offscreen in
   the four scenes measured. The owner then set the gate to 120 FPS
   on the game's own frames, measured offscreen, with the windowed run
   failing only on stalls over 50 ms (2026-11-14,
   [§6.1](#61-reference-configuration-and-frame-time-gate)). Both suites
   ran at `1ee87eb1` on the idle M5 the same day
   ([record](verification/2026-11-14-gate-run.md)): every scene passes in
   both except streaming, whose two stalls per run were explorer maps rolled
   on the main thread; workers roll them now. Both suites ran again at
   `45870304`, the tag candidate, on 2026-11-16 and pass in every scene,
   streaming included ([record](verification/2026-11-16-tag-gate-run.md)). ([FE-02](#14-what-can-follow-10) was approved by the owner on
   2026-11-10.)
   Ancient cities and trial chambers now run in the GEN-07 order corpus
   ([record](verification/2026-11-09-streaming-biomes-and-gen07.md)).
   Then the tag.

**Exit:** the owner has played a generation 3 world built from the merged
tree and reported the result; problems found are fixed or listed in the
release notes; the scene suite has a valid run recorded for the tagged
commit; `v0.14` is tagged from a commit whose Cargo version and release
notes cover all three parts of v0.14 together. One tag is the audit's
recommendation, because generation 3 has only ever existed with all three
versions' structures in it; the owner may still tag them separately from
the older merge commits.

#### Content assigned by the 2026-11-09 audit

Java 26.3 content that no release owned, and rows left behind when their
release was implemented. `tests/fixtures/java/26.3/registry_gaps.json`
carries the same assignments name by name and is checked by
`tests/java_registry.rs`; this table is the summary. Each line is an
explicit scope change under [§1.2](#12-reference-version-policy), made by
the audit on the owner's instruction, and the owner may move it.

| Content | Release | Rows | Why there |
|---|---|---|---|
| Happy ghasts, dried ghasts and harnesses; nautiluses, zombie nautiluses and nautilus armor; camel husks; parched; copper and netherite horse armor | v0.15 | MOB-03e, MOB-04b, FOO-04c | M4 (the living world) closes at v0.15, so every remaining mob has to exist by then |
| Mobs holding weapons and tools, wearing and picking up equipment; jockeys; zombie reinforcements; endermites | v0.15 | MOB-02d, MOB-04a, MOB-04b | Illagers and raid captains need held weapons and banners anyway |
| Chainmail armor, experience bottles, writable and written books, the globe and other banner patterns | v0.15 | MOB-05a, PLY-05b, AUT-04c | Each is a villager trade that is listed as a gap today; books go with the lectern, patterns with the loom |
| Bundles, spyglasses, spectral arrows, armor trims and their templates, dyed leather armor, blue and brown eggs, frosted ice from Frost Walker | v0.15 | BLD-05b, PLY-05c, PRO-03, PRO-04 | General items with no dependency on later content; trims and dyes go with the smithing table and cauldron work in this release |
| Glowing, Levitation, Health Boost, Hero of the Village, Raid Omen, Wind Charged, Weaving, Oozing and Infested, with the four potions that need them; Luck stays without a potion recipe, as in Java | v0.15 | PLY-03b, PRO-02 | Raids need the omen and hero effects; the trial potions were left out of v0.14 |
| The village template catalogue (profession buildings with fixed job sites, decorations, animals in pens, abandoned villages), and the trial chamber and ancient city catalogues, to the [FE-02 contract](#14-what-can-follow-10) | v0.15 | GEN-05b, GEN-05j | Villages are v0.15's subject, and mansions use the same engine |
| Poplar wood, leaves and saplings; shrubs; cinnabar and sulfur families, sulfur springs and caves, sulfur spikes, the sulfur cube and its bucket; golden dandelions and shelf mushrooms | v0.16 | BLD-01a, BLD-01b, GEN-03, MOB-04b | Promised for v0.13 and dropped. They change Overworld generation, so they wait for the next world generation, which v0.16 opens when M3 closes |
| Abandoned camps with their chests and the explorer maps only they give | v0.16 | GEN-05f, GEN-06 | The last Overworld structure of 26.3; closes with M3 |
| Dungeons, mineshafts and strongholds piece by piece (with infested blocks); shipwrecks and monuments (with conduits and Conduit Power); fortresses | v0.16 | GEN-05c, GEN-05e, GEN-05g, MOB-01c | Targeted at v0.14 and left unchanged; M3's exit checks need them |
| Mob heads and skulls, wither roses, nether gold ore, and the End blocks already planned (purpur, chorus, end rods, shulker boxes) | v0.16 | BLD-01b, BLD-05a, PRO-06 | The Wither needs wither skeleton skulls; the rest is End or Nether terrain |
| Explorer maps for structures that exist (desert pyramid, warm ocean ruins, buried mineshaft, buried ancient city) and the woodland mansion map | v0.15 | GEN-06 | Cartographer trades, with the cartography table |
| Furnace minecart | v0.17 | FOO-04b | With rails and carts |
| Spawn eggs | v0.18 | UX-03c | Creative inventory work |
| Pottery sherds beyond the seven the ocean ruins give | v1.0 (trail ruins) and v1.4 | DEF-02 | Archaeology, finished by [v1.4 Track 4](verification/2026-12-03-v1.4-track-4-archaeology.md) |
| Command blocks and their minecart | v1.5 | DEF-03 | [Command blocks](verification/2026-12-04-v1.5-track-4-command-blocks.md) |
| Barrier, light, structure block, structure void, jigsaw and debug stick | v1.15 | DEF-03, UX-03c | [Map making](map-making.md) |
| Test blocks, knowledge book, petrified oak slab, air variants | None | — | Technical or creative-only, with no survival role |

Build-5000 wave 1 ([record](verification/2026-11-12-build-5000/wave-1.md))
delivered part of this list early, and it ships in v0.14, Implemented,
unverified: mob equipment slots and drops, zombie reinforcements, endermites,
chainmail armor, experience bottles, copper and netherite horse armor,
nautilus armor (the item), harnesses, bundles, dyed leather armor, and the
eleven missing status effects. What remains of those rows stays with v0.15.

### M0 — Reference, inventory and verification tools

Deliver the per-feature catalogue against the selected current stable
reference, classify existing main and pending-branch work, and make every
required acquisition/use/drop path explicit. Resolve proposed side-feature
deferrals and deliberate fidelity exceptions.

Create repeatable Java comparison fixtures and representative M5 benchmark
worlds/routes. Establish reliable frame-time, simulation, streaming, memory
and generation measurements. Identify registry/state capacity limits before
adding further content.

Exit: every core requirement has a state and acceptance cases; no unresolved
"modern," "basic" or "done" labels hide its scope. The performance suite runs
on the reference machine and records a reproducible baseline, whether or not
that baseline yet passes the gate.

### M1 — Correct single-player foundations

Close PLY and ENV-05 foundation gaps, particularly lighting, block-shape
interaction, spawn rules, navigation, loaded-region activity, action
consistency and save integrity. Diagnose architectural performance issues
before adding more expensive systems.

Exit: indoor/cave spawning and torch suppression match Java fixtures;
representative mobs navigate terrain and hazards; collision/light queries
agree with placed states; pause/load/unload/death/save tests preserve state;
simulation outcomes don't change with render frame rate. Existing headless,
controller and agent regression paths remain functional.

#### v0.8 scope: finish M0 and M1

Done (owner, 2026-10-20), tagged `v0.8.0`: the M5 baseline, the inventory, Java
navigation and spawning, shape-aware light, simulation distance and save
scenarios, Implemented, unverified. Player acceptance moved to v0.9 and the
streaming budget (PERF-03) to v0.18. [Full scope](delivery-records.md#v08-scope-finish-m0-and-m1).

### M2 — Complete materials and interactions

Close BLD, the confirmed 0.6 integration defects and relevant ENV/FOO block
rules. Complete family members, states, acquisition, recipes, tool/loot/fuel/
compost/repair integration and ordinary building utilities.

Exit: sample every required family through survival acquisition, crafting,
placement, interaction, mining and save/reload. Sponges drain water;
supported fuels burn; compostables compost; buds/trees/cocoa drop and grow
correctly. A builder can use all required orientation/shape/waterlogging
states with consistent collision and lighting.

#### v0.12 scope: building materials

Done (owner, 2026-10-29), tagged `v0.12`: the 32,768-state raise, the wood,
stone, copper, colour and utilities tracks and the 26.3 data pass, Implemented,
unverified. Unready rows moved to v0.13 and later releases; the blocks' sounds
and `materials` frame-time runs to v0.18. [Full scope](delivery-records.md#v012-scope-building-materials).

### M3 — Java terrain and exploration

Close GEN. Replace observable approximations that fail the selected
reference fixtures. Implement missing cave/biome/features and core structure
families with correct layouts, residents and loot. Preserve edited worlds
through an explicit generation-version migration strategy.

Exit: a documented seed/coordinate corpus matches Java biome, terrain,
feature and structure fixtures to the agreed fidelity contract.
Generate neighboring chunks in different orders/threads and across cache
evictions; compare outputs and inspect borders. Explore each core biome/
structure family without cheats, obtain its rewards, and prove cleared
containers/residents stay cleared after restart.

*M3 exit assessment (v0.16, 2026-11-21):* every exit criterion except the
owner's play now has automated evidence, and every GEN row has its code,
tests and fixtures listed in the
[audit table](verification/2026-11-21-v0.16-m3-exit.md#audit-of-the-gen-rows),
but M3 does not close yet. Under FE-01 no Java seed reproduces a Java world,
so the documented corpus (`world::terrain::m3_corpus`, two seeds) pins
VoxelCraft's coordinates for all 26 structure families of generation 5 and
checks each against the jar's data (`m3_corpus.json`): Java's random-spread
start chunk, frequency reducers, the outposts' exclusion zone, the 128
stronghold rings, the feature counts and rarities, every container's loot
table, and the residents and spawners. Whole generation 5 structures
generate identically in any order, on six threads and across cache
evictions in all three dimensions, and cleared chests, broken spawners and
killed residents stay cleared after a save and reload on a fresh
generator. The audit fixed monuments that never got their elder guardians
(an elder reaching into a wall held back the whole monument). Still open:
the owner's exploration of each family without cheats; GEN-04a's Nether
biome and feature parity, GEN-04b and GEN-04c (Track G); and, with
releases the audit proposes for the owner to approve, mineshaft chest
minecarts (v0.17), the stronghold ring biome search and the bastion pool
catalogue (v0.18). Every row stays Implemented, unverified or Partial until
the owner has played it.

#### v0.13 scope: terrain

Done (owner, 2026-10-31), tagged `v0.13`: generation 2 density terrain (FE-01),
underground and deep dark, giant trees and features, and the items carried
from v0.12, Implemented, unverified; the frame-time check is with v0.18.
[Full scope](delivery-records.md#v013-scope-terrain).

#### v0.14 scope: structures

Approved by the owner on 2026-11-03. Templates are original VoxelCraft
designs: the jigsaw algorithm, pools, placement, loot and residents follow
Java, but no Minecraft template file or block-for-block layout is copied.
No fidelity exception was recorded for this on 2026-11-03. The owner
approved [FE-02](#14-what-can-follow-10) on 2026-11-10, so the GEN-05
layout rows now read "original templates (FE-02)".

0. **Decision and IDs.** The template decision above; v0.14's state,
   item and texture ranges split per track in the
   [architecture reservations](architecture.md#v014-track-reservations).
1. **World generation 3.** New structure layouts change untouched
   terrain, so they apply to new worlds only: `worldgen=3`, with
   generation 2's terrain. Generation 1 and 2 output stays pinned by
   golden chunk hashes.
2. **Template and jigsaw engine** (GEN-05a). A text template format
   (blocks, style roles, connectors, beds), weighted pools with
   fallbacks, and Java's `JigsawPlacement` expansion: breadth-first
   connectors, depth and distance limits, free-space checks, rigid and
   terrain-following pieces ([design](villages.md#generation-3-jigsaw-villages)).
3. **Villages on templates** (GEN-05b). The five village styles built
   from original town centres, streets, houses, farms, pens and lamps.
4. **Outposts and bastions on templates** (GEN-05e, GEN-05g).
5. **New structures** (GEN-05f). Fossils, desert wells, ruined portals,
   trail ruins (without archaeology, DEF-02) and buried treasure.
6. **Explorer maps** (GEN-06) from loot and cartographers; Java loot
   random sequences for chest loot.
7. **Checks.** Chunks identical whatever order, thread or cache state
   generates them (GEN-07); save/reload of generation 3 worlds; looted
   chests stay looted; chunk generation time before and after.

Items 0–3 and the GEN-07 check land first, in one change; items 4–6
follow in later changes.

Status (2026-11-03): items 0–7 are implemented, unverified. Items 0–3
and the GEN-07 check ([record](verification/2026-11-03-v0.14-jigsaw-villages.md))
landed first; items 4–6 followed in four parallel tracks, each with its
record:

- 4: [outposts and bastions](verification/2026-11-03-v0.14-outposts-bastions.md).
  Generation 3 outposts and bastions are jigsaw-built with Java's start
  pools, pool names and weights (bastions use a compact pool graph) and
  `bastion_generic_degradation`; residents come from template markers
  with Java's mob-pool weights.
- 5a: [ruined portals and buried treasure](verification/2026-11-03-v0.14-portals-treasure.md).
  Java's placement grid, seven settings (Nether too), vertical placements
  and processors; buried treasure on beaches; `/locate` for both.
- 5b: [fossils, wells and trail ruins](verification/2026-11-03-v0.14-fossils-wells-trail-ruins.md).
  Overworld and Nether fossils, desert wells and buried trail ruins.
- 6: [maps and loot](verification/2026-11-03-v0.14-maps.md). Empty and
  filled maps with Java's update and colours, explorer maps from chests
  and 26.3 cartographer trades (buried treasure maps included), and
  Java's `LootTable.fill` with per-world random sequences for structure
  chests.

Loot isn't terrain, so it isn't held to the generation number: chests
generated from now on in worlds of any generation fill with Java's
`LootTable.fill`, including the cartographer table for village
cartographer chests and explorer maps. Chests already saved keep their
contents, and the blocks of generations 1 and 2 stay pinned by their
golden hashes.

Gaps found: Java 26.3's abandoned camp (already a recorded gap) isn't
in this scope, so the explorer maps only it gives stay absent, as do the
mansion, trial chamber and ancient city maps until those structures
exist. No allays (the outpost allay cage stays empty), dried ghasts
(Nether fossils), archaeology (DEF-02), recovery compasses, map scaling
or locking UI, item-frame map images or LAN map image sync. The
expansion hack isn't modelled, and decoration randomness uses VoxelCraft
streams, not Java's. The beardifier wasn't modelled either, so pieces stood
on pillars and in hillside cuts; since 2026-11-09 villages and outposts
choose floors the ground can meet and blend the terrain around them
([record](verification/2026-11-09-structure-terrain-blending.md)).
Generation 3 chunk generation measured within 1% of generation 2 near
outposts, bastions, deserts, swamps and trail ruins, and 8% slower next
to a ruined portal (0.626 against 0.579 ms per chunk).

<a id="v015-scope-wildlife"></a>

#### v0.14 scope, wildlife part (planned as v0.15)

Approved by the owner on 2026-11-04, started before v0.14's play because
it doesn't touch structure generation. Mobs, blocks and items follow Java
26.3's behaviour, drops, spawn rules and timers; models, textures and
sounds are original. Four tracks run in parallel, each with its own IDs
in the [architecture reservations](architecture.md#v015-track-reservations):

0. **Decision and IDs.** This scope and the per-track ranges.
1. **Lightning and undead mounts** (ENV-03, FOO-04c). Lightning in
   thunderstorms with Java's per-chunk odds and lightning-rod attraction;
   fire (the existing `lightning_fire`), charged creepers, pigs to
   zombified piglins, villagers to witches, copper de-oxidation, the
   rod's redstone pulse; skeleton-horse traps, skeleton and zombie
   horses; snow piling up in snowfall with `max_snow_accumulation_height`;
   zombies turning into drowned underwater and husks into zombies.
   **Implemented, unverified (2026-11-04)** in track 1: strikes, flashes,
   original thunder, conversions, charged creepers, unwaxed copper cleaning,
   powered rods, skeleton traps, saved rideable undead horses and natural
   zombie-horse riders, snow gamerule and underwater conversion timers.
   [Evidence and parity gaps](verification/2026-11-04-v0.15-lightning.md):
   integrator mooshroom/waxed-root hooks, jockey spears, trap enchantments,
   exact underwater horse travel and visual/ordinary-play evidence remain.

2. **Crops and bees** (FOO-01, FOO-02, BLD-01c). Melon and pumpkin stems
   and attached stems, beetroots; bees, bee nests and hives, pollination
   and crop boosts, honey bottles and honeycomb, honeycomb blocks;
   honeycomb waxing of the 56 waxed copper blocks and of signs, and
   candles in survival. **Crop slice implemented, unverified (2026-11-04):**
   the 28 crop states, soil/spacing growth formula, beetroot's Java 2/3
   tick gate and divided bone-meal gain, fruit attachment/release, seed
   planting and drops, melon yields, seed/soup recipes, beetroot in the
   existing village palette and farmer harvest/replant recognition.
   **Bee slice implemented, unverified:** nests/hives with saved occupants,
   natural and flower-adjacent sapling nests, nectar/pollination/crop boosts,
   breeding, anger/stinging, smoke-aware harvesting, honeycomb and Silk Touch
   transport. **Waxing implemented, unverified:** 56 copper blocks, wax/unwax
   transactions and recipes, oxidation protection and sign edit protection.
   **Candles obtainable, unverified:** string above honeycomb crafts the
   existing plain candle; dyeing and candle-cake uses supply the remaining
   survival variants ([evidence](verification/2026-11-04-v0.15-crops-bees.md)).
3. **Passive mobs** (MOB-03). Bats; frogs, tadpoles, frogspawn and the
   three froglights; pandas with their genes; polar bears; armadillos,
   scutes and wolf armor; mooshrooms and suspicious stew; ocelots; the cat
   spawner in villages and swamp huts.
   *Implemented, unverified (track 3, 2026-11-04):* mooshrooms (red/brown,
   cow goals and wheat breeding, variant mutation, milk/stew, stored flower
   effects, shearing, lightning conversion hook) and ambient bats (26.3
   spawning, ceiling resting, flight). Suspicious stew is craftable and
   edible with flower-specific effects, including Saturation. Original
   models, save/reload and shared player actions are covered by focused
   tests; see the [record](verification/2026-11-04-v0.15-passive-mobs.md)
   for source discrepancies and remaining parity gaps. Frogs/tadpoles,
   pregnancy and frogspawn hatching, biome-tag variants, tongue predation,
   axis-oriented froglights and tadpole buckets are also implemented,
   unverified. CatSpawner now implements the five-occupied-bed/five-cat
   village rule, periodic hut attempts and the once-only black hut resident,
   also unverified. Polar bears now have cub groups/defence, neutral anger,
   standing attacks, swimming and fish loot (implemented, unverified).
   Pandas now have inherited genes and mutations, bamboo breeding, snacks,
   sneezes, rolls, thunder fear and retaliation (implemented, unverified).
   Armadillos now roll around threats, shed scutes and can be brushed;
   owner-equipped wolf armor absorbs damage, repairs, dyes and washes
   (implemented, unverified). Jungle ocelots now flee, trust fish-feeding
   players, breed, hunt chickens/baby land turtles and persist trust
   (implemented, unverified).
4. **Hostiles** (MOB-04, PRO-02). Strays, bogged and phantoms (insomnia,
   `spawn_phantoms`, membranes), and tipped arrows. *Implemented, unverified
   (2026-11-04): natural variants, conversion/shearing, original models, loot,
   saved rest and phantom state, phantom custom spawning/circle/swoop flight,
   Slow Falling brewing, breath collection, lingering clouds and tipped-arrow
   crafting; shared bows/crossbows retain potion components. Skeleton and
   phantom AI scheduling, armor/chainmail parity, graphical evidence and
   performance acceptance remain open. See
   [track evidence](verification/2026-11-04-v0.15-hostiles.md).*
5. **Integration and checks.** Cross-track pieces (lightning turning
   mooshrooms), spawn tables together, save/reload of every new mob and
   block, and per-track verification records. *Implemented, unverified
   (2026-11-04): all four tracks merged, a three-provider council review
   (three rounds) fixed nine bugs, and checks and the headless benchmark pass; ordinary
   play remains. See the [integration record](verification/2026-11-04-v0.15-integration.md).*

Moved to later v0.14 changes (owner, 2026-11-04): the creaking and
resin, allays and sniffers. Copper golems and statues were approved next
on 2026-11-05, as recorded below.

**Copper golems and statues — approved 2026-11-05.** The next v0.14
slice completes their survival loop against the pinned Java 26.3 reference:
player construction, item transport from copper chests, oxidation,
waxing and axe scraping, conversion to statues and reactivation, original
models and sounds, and persistent mob, carried-item and statue state.
Shared player actions cover the existing input adapters. Automated
reference, save/reload and performance checks accompany an agent hands-on
run (dropped by the owner on 2026-11-14: the owner's ordinary play is the
hands-on evidence); the owner's ordinary play remains separate evidence. This work may
proceed while v0.14 awaits that play. Creaking/resin, allays and sniffers
remain subsequent slices. *Implemented, unverified (2026-11-05):* construction
replaces the source copper block with a matching copper chest; golems transport
component-bearing stacks, weather independently of day-time commands, wax/scrape,
wear a shearable poppy, and become named pose-bearing statues. Statues preserve
name and pose through placement, mining, saves and held-item rendering; axe
reactivation creates a fresh named golem after all oxidation/wax is removed.
Original models, textures and synthesized golem action sounds are included.
Four council rounds approved the result; mounted item use at statues is covered
by the shared-action regression. Documented navigation, pattern, generic
mounted-block and LAN edge cases remain follow-ups.
See the [integration evidence and remaining gaps](verification/2026-11-05-v0.15-copper-golems.md)
and [identifier allocations](architecture.md#v015-copper-golem-reservations).
This does not close the remaining wildlife scope or establish owner play.

**Creaking, allays, sniffers and ocean ruins — approved 2026-11-05.** The
owner approved the last three wildlife slices as four parallel tracks
against the pinned Java 26.3 reference, with original models, textures,
sounds and templates, IDs in the
[architecture reservations](architecture.md#v015-final-slice-reservations):

- **A. Creaking and resin.** Creaking hearts (axis, uprooted/dormant/awake,
  natural) in generated pale oak trees, the creaking (frozen while watched,
  bound to and protected by its heart, damaged only through it), resin
  clumps, the resin block, resin bricks with stairs, slab, wall and
  chiseled bricks, and eyeblossoms that open at night and close by day.
  Track A (2026-11-05/06): hearts and protectors, the resin family,
  eyeblossoms (with pots, dyes and stew) and generation 3 pale garden hearts
  and eyeblossom patches are **Implemented, unverified**. See
  [the implementation record](verification/2026-11-05-v0.15-creaking.md) for
  checks and the remaining brain, presentation and lifecycle differences.
- **B. Allays.** Item gifting, liking and collection, note-block
  preference, jukebox dancing and amethyst duplication, and allays in the
  outpost allay cage. *Implemented, unverified (2026-11-05):* flying allays,
  shared gifting/return and Java-equality collection/delivery, saved
  player/note memories, note vibrations and two persistent generation-3
  cage residents. Original model, procedural skin and synthesized sounds;
  summon and LAN index 70. Dancing state and duplication callback are
  present, but survival dancing/duplication remains a gap because this
  checkout has no jukebox/music-disc playback. Mansion allays remain a gap.
  See the [sources, checks and differences](verification/2026-11-05-v0.15-allays.md).
- **C. Sniffers.** Sniffer eggs and hatching (faster on moss), sniffing and
  digging up torchflower seeds and pitcher pods, breeding, and the
  torchflower and pitcher crops, plants and recipes.
  Implemented, unverified (2026-11-05): crop/flower states, growth, bone meal,
  pots, dyes, compost and stew; saved sniffers, digging gifts and explored memory,
  seed breeding/temptation, egg laying and scheduled moss-boosted hatching,
  with original sniff, search, dig, egg crack/hatch/plop cues and digging and
  egg particles. Search/navigation and animation remain partial; survival egg acquisition
  requires Track D. [Track C evidence](verification/2026-11-05-v0.15-sniffers.md).
- **D. Ocean ruins and suspicious blocks.** Warm and cold ocean ruins (the
  remaining v0.14 GEN-05 structure) with Java's placement, variants and
  chest loot, drowned residents, and their suspicious sand and gravel.
  This narrows DEF-02 (owner, 2026-11-05): suspicious sand and gravel and
  brushing them are now core, so sniffer eggs come from warm ocean ruins
  the Java way. The pottery sherds those loot tables name exist only as
  items; decorated pots and their patterns stay deferred.
  Track D status (2026-11-05): **Implemented, unverified** suspicious blocks,
  shared brushing, seven plain sherds and generation-3 original-template
  warm/cold clustered ruins with chest loot and drowned. Since integration
  (2026-11-06) the warm table's 1-in-15 slot yields `Item::SNIFFER_EGG`, so
  sniffers are obtainable in survival. Brushing shows Java's dust particles and
  emerging reward (2026-11-06); dedicated brush sounds, LAN replication of
  the emerging reward and full reference random-stream/layout fidelity
  remain gaps. See [evidence](verification/2026-11-05-v0.15-ocean-ruins.md).


New generation (creaking hearts, eyeblossoms, ocean ruins, outpost
allays) applies to generation 3 only, which hasn't been tagged; the
golden hashes of generations 1 and 2 stay unchanged.

*Integrated, implemented, unverified (2026-11-06):* the four tracks merged
in order A, C, D, B with the cross-track pieces wired (sniffer eggs in warm
ruins; mob, icon, sound and texture orderings reconciled). Codex reached its
usage limit mid-round, so Claude Opus 5.5 finished every track, and builds ran
on Namespace instances. The owner's play remains. See the
[integration record](verification/2026-11-06-v0.15-final-integration.md).

<a id="v016-scope-deep-dark-and-trials"></a>

#### v0.14 scope, deep dark and trials part (planned as v0.16)

Approved by the owner on 2026-11-06, started while v0.14's structures and wildlife wait
for the owner's play. Blocks, items, mobs and structures follow Java
26.3's behaviour, loot tables, spawn rules and timers; models, textures,
sounds, music and structure templates are original (no fidelity exception
yet). New structures generate in generation 3, which hasn't been tagged;
the golden hashes of generations 1 and 2 stay unchanged. Four tracks run
in parallel, each with its own IDs in the
[architecture reservations](architecture.md#v016-track-reservations):

0. **Decision and IDs.** This scope and the per-track ranges.
1. **A. Sculk and the warden** (MOB-04, GEN-02). Game events and
   vibrations with Java's frequencies, ranges and wool occlusion; sculk
   sensors and calibrated sculk sensors (redstone output and phases);
   catalysts spreading sculk and veins from mob deaths with their XP;
   shrieker warning levels, Darkness and warden summoning; the warden
   (emerging, sniffing, per-entity anger, melee, sonic boom, digging back
   down, its loot); the `spawn_wardens` rule.
   Implemented, unverified (2026-11-06): game events and vibrations with
   Java's frequencies, radii, wool occlusion and sneaking (`world::vibration`,
   `emit_game_event`), active sensors and calibrated sensors (power by
   distance, comparator frequency, amethyst resonance, the crafted
   calibrated sensor), shriekers with per-player warning levels, Darkness
   and summoning, catalysts taking death experience and spreading sculk,
   and the warden (brain, anger, melee, sonic boom, emerging, digging,
   Darkness pulses, loot, saves). Gaps: Java's random sequences, some
   event sources (mounting, buckets, shearing, teleports), lightmap
   darkness; see the [record](verification/2026-11-06-v0.16-sculk-warden.md).
2. **B. Ancient cities, loot and music** (GEN-05, PRO-07). Ancient cities
   from the jigsaw engine in deep-dark biomes, with summoning shriekers,
   reinforced deepslate, the portal-frame centrepiece and Java's
   `ancient_city` and `ancient_city_ice_box` chest tables; echo shards and
   the recovery compass; Swift Sneak; disc fragments and disc 5; a jukebox
   playing music discs (original tunes, redstone output, allay dancing and
   duplication); ancient city maps where their loot names them.
   *Implemented, unverified (2026-11-06):* generation 3 ancient cities from
   the jigsaw engine with Java's placement (24/8, salt 20083232, deep-dark
   stub check, depth 7, distance 116, empty spawn overrides) and original
   templates under Java's pool names; reinforced deepslate (55 hardness, no
   drop, immovable), summoning shriekers and sculk patches; both chest
   tables; echo shards, disc fragments, disc 5, the recovery compass (saved
   per player) and Swift Sneak; the jukebox with all 22 Java 26.3 discs
   (Java lengths and comparator outputs, original procedural tunes,
   redstone, hoppers, allay dancing, save/reload) and creeper discs.
   Gaps: skulls, armor trims and experience bottles in the loot, the
   shorter record hearing range (24 blocks, Java 64), music ducking and the template geometry are
   recorded in the [track B record](verification/2026-11-06-v0.16-ancient-cities.md).
3. **C. Trial chambers** (GEN-05, MOB-04, PRO-07). Trial chambers from the
   jigsaw engine with Java's placement; trial spawners (normal and ominous,
   per-player scaling, detection and cooldowns); vaults and ominous vaults
   with trial keys and their reward tables; Bad Omen to Trial Omen and
   ominous bottles; the breeze, breeze rods and wind charges; bogged and
   other chamber spawner residents; trial chamber maps.
   *Implemented, unverified (2026-11-06):* generation 3 trial chambers
   with Java's placement and pool topology on an original, reduced template
   catalogue; trial spawners (all six states, per-player scaling and
   detection, 30-minute cooldown, Java's 14 configurations and reward
   tables, ominous conversion and ominous item spawners); vaults and ominous
   vaults with per-player rewards; trial keys, ominous bottles, Bad Omen to
   Trial Omen; the breeze with its jump/shoot/slide brain, deflection and rod
   drops; wind charges and the shared `entity::wind::wind_burst`; the
   cartographer's trial explorer map. Gaps (decorated pots, the potions the
   ominous drop table names, swords on ominous zombies, presentation) are in
   the [Track C record](verification/2026-11-06-v0.16-trial-chambers.md).
4. **D. Weapons** (PRO-07, ENV-04). The heavy core and the mace (smash
   attack, fall-damage reset, Density, Breach, Wind Burst); tridents
   (throwing, Loyalty, Riptide, Channeling, Impaling, drowned drops,
   breaking pointed dripstone); spears of every Java tier (charge and
   lunge attacks, the Lunge enchantment); the spear entries already
   named in bastion and temple loot.
   Implemented, unverified (2026-11-06): the heavy core block, the mace
   (smash, fall-damage impulse, area knockback, Density, Breach, Wind
   Burst's launch), tridents (charge, saved thrown entity, Loyalty,
   Riptide, Channeling, Impaling, pickup, dripstone breaking, drowned
   that spawn with, throw and drop them), all seven spears (recipes,
   smithing, jab, charged attack, Lunge), enchanting/anvil rules and the
   loot entries, on every input path
   ([record](verification/2026-11-06-v0.16-weapons.md)). Open: mob spear
   use, Java's held-item poses, Wind Burst's block interaction (Track C
   hook) and the mace recipe's breeze rod (Track C).
5. **Integration and checks.** Cross-track pieces (Wind Burst on wind
   charges, summoning shriekers in ancient cities, discs in vault loot),
   spawn tables together, save/reload of every new mob, block and item,
   a council review, the Namespace checks and per-track verification
   records.
   *Integrated, implemented, unverified (2026-11-07):* the four tracks
   merged, their append-only orderings made contiguous (warden 72, breeze
   73; Swift Sneak 40, Wind Burst 41), the duplicated impulse fall rule
   reconciled, and the jukebox, trident, Wind Burst, breeze rod and trial
   loot links wired. The owner's play remains. See the
   [integration record](verification/2026-11-07-v0.16-integration.md).

#### v0.15 scope: villages and raids

Approved by the owner on 2026-11-18, while v0.14 (tagged 2026-11-16) waits
for the owner's play. Mechanics, loot tables, spawn rules, trades and
timers follow Java 26.3, checked against fixtures extracted from the
server jar; models, textures, sounds and structure templates are original
(templates to the [FE-02 contract](#14-what-can-follow-10)). Content that
changes terrain or structures generates in a new generation 4; generations
1 to 3 stay pinned by golden hashes. Eight tracks run in two waves of four,
each in its own worktree with IDs from the
[architecture reservations](architecture.md#v015-villages-and-raids-track-reservations).

*Generation 4 added (2026-11-18):* new worlds save `worldgen=4`;
generation 3 is pinned by `generation_3_chunk_hashes_stay_identical`
(blocks and structure features around the nearest village, outpost, trail
ruins, ancient city and trial chamber on two seeds), alongside the
generation 1 and 2 pins.

Wave 1 (independent):

1. **A. Illagers** (MOB-04b, MOB-02d). Vindicators, evokers (fangs, vex
   summoning, turning blue sheep red), vexes, ravagers and illusioners
   (commands only, as in Java); pillagers brought to Java's crossbow AI;
   held weapons drawn on mobs and counted in their attack damage.
   *Implemented, unverified (2026-11-18):* the five mobs, the pillager's
   crossbow goal, held weapons, worn mob armor and `CanPickUpLoot`, with
   the raid hook Track E attaches to; see the
   [Track A record](verification/2026-11-18-v0.15-illagers.md).
2. **B. Workstations** (AUT-04c, BLD-01d, BLD-05b, GEN-06, PLY-05b). The
   stonecutter screen; the loom with the banner patterns and their items,
   shield patterns, banner washing in cauldrons and the ominous banner;
   the cartography table (copy, zoom out, lock) with map scaling and
   locking; book and quill, written books and the lectern (reading,
   page turning, comparator output); the spyglass.
   *Implemented, unverified (2026-11-18)*: all five parts on desktop, with
   controller workstation tabs, LAN and CLI commands; differences (no
   creeper pattern recipe until creeper heads, original pattern art, no
   dedicated sounds) in the
   [Track B record](verification/2026-11-18-v0.15-workstations.md).
3. **C. New mobs** (MOB-03, MOB-04b, FOO-04c). Happy ghasts grown from
   dried ghasts, ridden with harnesses; nautiluses and zombie nautiluses
   with nautilus armor; camel husks and parched. *Implemented, unverified
   (2026-11-18): all five mobs and the dried ghast, with their spawning,
   riding, saves and LAN looks; differences (Java brains, sounds and
   particles, the nautilus inventory screen) are in the
   [record](verification/2026-11-18-v0.15-new-mobs.md).*
4. **D. Items and effects** (PLY-03b, PRO-02, PRO-04, PRO-03). Spectral
   arrows; blue and brown eggs; armor trims, their 18 templates, trim
   materials and drawing; frosted ice and Frost Walker; the behaviour of
   Glowing, Levitation, Health Boost, Wind Charged, Weaving, Oozing and
   Infested, and the four potions with their brewing recipes.
   *Implemented, unverified (2026-11-18)*, with warm and cold chickens,
   cows and pigs; brewing matches all 279 recipes
   ([record](verification/2026-11-18-v0.15-items-effects.md)).

Wave 2 (after wave 1 is integrated):

5. **E. Raids** (MOB-05d). Bad Omen from captains, Raid Omen, raids with
   Java's waves per difficulty, the raid bar, captains and patrols,
   villagers hiding at the bell, Hero of the Village and its discounts.
   *Implemented, unverified (2026-11-18):* raids saved per dimension with
   Java's waves, bonus wave, riders, raid buffs, bar, victory and defeat;
   Bad Omen (from the pillager captain's ominous bottle, as in 26.3) to
   Raid Omen; patrols and captains; villagers sheltering, bell glow, Hero
   of the Village with its price cut and gifts; the `raids` and
   `spawn_patrols` rules. Differences (no LAN raid bar, no statistics,
   witches don't heal raiders) are in the
   [Track E record](verification/2026-11-18-v0.15-raids.md).
6. **F. Woodland mansions** (GEN-05i, GEN-06). Java's room-grid layout in
   generation 4 with its residents and loot; the mansion map and the
   desert pyramid, warm ocean ruin, buried mineshaft and buried ancient
   city maps. *Implemented, unverified (2026-11-18):* placement, layout
   (golden-pinned), original rooms of Java's kinds, residents, loot,
   foundation, `/locate` and the five maps with `skip_existing_chunks`;
   see the [Track F record](verification/2026-11-18-v0.15-mansions.md).
7. **G. Template catalogues** (GEN-05b, GEN-05j). Profession buildings
   with fixed job sites, decorations, animal pens and abandoned villages,
   and the trial chamber and ancient city catalogues, in generation 4.
   *Implemented, unverified (2026-11-18):* Java's pools, weights,
   connector graph, residents, processors and loot for all three
   structures, checked both ways against a jar fixture, with an original
   template for every one of Java's 727 template locations; differences in
   the [Track G record](verification/2026-11-18-v0.15-catalogues.md).
8. **H. Villager parity** (MOB-05a/b/c). A trade fixture from the jar
   (prices, uses, restocks, experience), schedules and POIs, gossip and
   cures, the wandering trader, and the M4 exit audit.
   *Implemented, unverified (2026-11-18):* every 26.3 default trade (391
   entries, the trade-rebalance pack excluded) in a fixture-tested table,
   Java's offer draw, prices, immediate levelling, restocks with demand
   catch-up, the 26.3 schedules with meeting bells, `GossipContainer`
   gossip, golem and cure timings, and the wandering trader's 26.3 sets
   and spawn roll; see the
   [Track H record](verification/2026-11-18-v0.15-villagers.md), which also
   holds the [M4 exit audit](verification/2026-11-18-v0.15-villagers.md#m4-exit-assessment).

Then integration: the orderings made contiguous, spawn tables together,
save/reload of every new mob, block and item, the Namespace checks, the
requirement inventory and `registry_gaps.json` refreshed, and a
frame-time run of the offscreen suite. Rows stay Implemented, unverified
until the owner has played them.
*Integrated (2026-11-18):* all eight tracks merged and checked together
on Namespace. The orderings are contiguous, Hero of the Village prices go
through one formula, and `registry_gaps.json` lists nothing for v0.15. The
offscreen frame-time suite passes in every scene
([run](verification/2026-11-18-v0.15-frame-time.md)); the owner's play
remains. See the [integration record](verification/2026-11-18-v0.15-integration.md).

#### v0.16 scope: the End and the Wither

Approved by the owner on 2026-11-20, while v0.15 waits for the owner's
play. Mechanics, loot tables, spawn rules and timers follow Java 26.3,
checked against fixtures extracted from the server jar; models, textures,
sounds and structure templates are original (templates to the
[FE-02 contract](#14-what-can-follow-10)). The owner extended FE-01 to the
Nether's terrain noise the same day (GEN-04a). Content that changes terrain
or structures generates in a new generation 5; generations 1 to 4 stay
pinned by golden hashes. Seven tracks run in two waves, at most four at
once, each in its own worktree with IDs from the
[architecture reservations](architecture.md#v016-the-end-and-the-wither-track-reservations).
Every v0.16 entry in `tests/fixtures/java/26.3/registry_gaps.json` belongs
to one track.

*Generation 5 added (2026-11-20):* new worlds save `worldgen=5`;
generation 4 is pinned by `generation_4_chunk_hashes_stay_identical`
(Overworld blocks and structure features around spawn and the nearest
village, outpost, trail ruins, ancient city, trial chamber, mansion,
stronghold and mineshaft; Nether around spawn, the nearest fortress and
bastion; End on the central island and an outer stretch; two seeds).

Wave 1 (independent):

1. **A. Outer End** (GEN-05h, GEN-04b, MOB-04b, BLD-01b). End cities and
   End ships on the outer islands (Java's placement and piece rules, the
   `end_city_treasure` loot, the elytra in the ship's item frame and the
   dragon head on its bow); chorus plants, flowers and fruit with
   teleporting and popped chorus fruit; the purpur family and End rods;
   shulkers (bullets, Levitation, peeking, teleporting, 26.3 duplication)
   and shulker shells.
   *Implemented, unverified (2026-11-20):* generation 5's End has Java's
   End biome rules over the original islands, chorus plants in the
   highlands, and End cities and ships placed and assembled by Java's rules
   from original templates, with `end_city_treasure` chests, shulkers and
   `/locate`; the purpur family, End rods, chorus plants, flowers and fruit,
   popped chorus fruit and shulker shells; shulkers with bullets,
   Levitation, peeking, armor, teleporting and duplication. The ship's
   elytra frame and dragon head wait for Tracks B and C at integration
   ([record](verification/2026-11-20-v0.16-outer-end.md)).
2. **B. Flight and storage** (PRO-05, BLD-05a, PLY-05c). The 17 shulker
   boxes: contents kept when broken, dyeing and cauldron washing,
   comparator output, no nesting; elytra gliding with Java's flight
   physics, durability, phantom membrane repair and fall/wall damage;
   firework stars and rockets (crafting, shapes, colours, fades, trails,
   twinkles, explosion damage), the elytra boost and crossbow firing.
   *Implemented, unverified (2026-11-20):* all three, checked against
   `flight.json` from the server jar; the shulker box recipe waits for
   Track A's shulker shell and the creeper star shape for Track C's heads
   ([record](verification/2026-11-20-v0.16-flight-storage.md)).
3. **C. Wither and beacons** (PRO-06, BLD-05a, BLD-01b). Every mob head
   and skull with floor and wall states (skeleton, wither skeleton,
   zombie, creeper, piglin, dragon, player); wither skeleton skull drops
   and charged creeper head drops; wearing heads; the creeper banner
   pattern recipe; Wither summoning, its phases, skulls, armor and
   regeneration, block breaking and wither roses; the Nether star; beacons
   with pyramid levels, range, primary and secondary effects, the beam and
   the beacon screen on every input path.
   *Implemented, unverified (2026-11-20):* all seven heads (16 floor
   rotations, 4 wall facings, `powered` piglin and dragon heads that
   animate), worn heads lowering their mob's detection, note block head
   sounds, skull and charged creeper head drops, the creeper banner
   pattern; wither roses; Wither summoning by Java's block pattern in any
   orientation, its charge-up, three heads, skulls, armor phase, block
   breaking, boss bar, Nether star and roses; beacons with pyramids,
   coloured beams, Java's cadence, ranges and powers and the beacon screen
   on desktop, controller, LAN and CLI, all saved; checked against a new
   jar fixture. Differences and gaps (only piglin and dragon heads store
   `powered`, simplified Wither goal timing and flight, unsaved skulls,
   no dispenser placement, the dragon head found on End ships since
   integration) are in the
   [record](verification/2026-11-20-v0.16-wither-beacons.md).
4. **D. Generation 5 Overworld** (BLD-01a, BLD-01b, GEN-03, GEN-05f,
   MOB-04b, GEN-04a). The poplar wood family with boats, leaves in their
   three colours and saplings; shrubs, golden dandelions and shelf
   mushrooms; the cinnabar and sulfur families, sulfur springs and caves,
   sulfur spikes and potent sulfur; the sulfur cube and its bucket; nether
   gold ore; abandoned camps with their chests and the abandoned camp map.
   *Implemented, unverified (2026-11-20):* poplar wood with boats, leaves,
   saplings and trees; dappled forests and sulfur caves in generation 5;
   cinnabar, sulfur, potent sulfur and sulfur spikes; red shrubs, golden
   dandelions and shelf mushrooms; nether gold ore. Later the same day:
   the sulfur cube and its bucket, generation 5 abandoned camps with their
   loot and the abandoned camp map, and shelf mushrooms' fall reduction and
   bone meal. Potent sulfur's gas and geysers, spike behaviour and sulfur
   springs remain ([record](verification/2026-11-20-v0.16-generation-5-overworld.md)).

*Wave 1 integrated (2026-11-20):* the four tracks landed in the order B,
C, A, D, with their orderings made contiguous
([architecture](architecture.md#v016-the-end-and-the-wither-track-reservations)).
Integration placed what the tracks left to it: End ships hang an item
frame with Track B's elytra and carry Track C's dragon wall head on the
bow, so both are obtainable in survival, and Track B's shulker box recipe
and creeper star shape resolve now that Track A's shell and Track C's heads
exist ([integration](verification/2026-11-20-v0.16-wave-1-integration.md)).

Wave 2 (after wave 1 is integrated). The owner asked on 2026-11-20 for
that push to build wave 1 only, then approved wave 2 on 2026-11-21 with an
added Track H for what wave 1 left. *Integrated (2026-11-21):* Tracks E,
F, H and G and the M3 exit audit, which split from Track G once E and F
had merged
([integration](verification/2026-11-21-v0.16-wave-2-integration.md)).

5. **E. Classic structures piece by piece** (GEN-05c, GEN-05g, MOB-01c).
   Dungeons, mineshafts, strongholds and fortresses rebuilt to Java's
   piece rules in generation 5; infested blocks and silverfish behaviour;
   structure spawn overrides using Java's piece bounds.
   *Implemented, unverified (2026-11-21):* the seven infested blocks
   (half their host's mining time, Silk Touch drops the host, silverfish
   released when broken or blown up), `ore_infested` in the ten mountain
   biomes and infested stone bricks in stronghold walls (generation 5);
   silverfish merging into host blocks and waking friends; generation 5
   fortresses, strongholds and mineshafts (normal and mesa) laid out by
   Java's piece generators over Java's random sequence, checked piece by
   piece against vectors the 26.3 jar printed, with Java's fortress
   bridge ends, stronghold filler corridors and ring math, and mineshaft
   `legacy_type_3` placement and biomes; fortress mobs on nether bricks
   anywhere in the fortress's box. Dungeons already matched
   `MonsterRoomFeature`. Mineshaft chest minecarts and the stronghold
   ring biome search remain
   ([record](verification/2026-11-21-v0.16-classic-structures.md)).
6. **F. Ocean structures** (GEN-05e). Shipwrecks and ocean monuments
   reassessed against Java's templates, placement and residents in
   generation 5; the conduit with its frame, Conduit Power and its attack.
   *Implemented, unverified (2026-11-21):* generation 5 shipwrecks follow
   Java's set, both structures' biome rules, the 20 ocean and 11 beached
   template lists, the pivot, heights, eight wood palettes and the three
   chests, with original templates of Java's sizes and markers; generation
   5 monuments are a port of `OceanMonumentPieces` (room graph and pieces
   pinned against Java's own output, each chunk's `postProcess` with its
   decoration random), with the three elder guardians and the guardian
   spawn override over the building's box; elder guardians skip players
   who already have their curse; the conduit (block, recipe, frame,
   Conduit Power with water breathing, mining speed and underwater vision,
   the hunt, sounds, particles, model, save and LAN animation). Original
   templates, model and sounds, and the unsaved conduit target, are listed
   in the [record](verification/2026-11-21-v0.16-ocean-structures.md).
7. **G. Dragon respawn and the exit audits** (PRO-01, PRO-05, GEN-04b,
   GEN-04c, GEN-07). Placeable End crystals and the respawn ritual; a
   gateway and portal-forcer parity check; the M3 exit corpus and the M5
   progression audit.
   *Implemented, unverified (2026-11-21):* End crystals as one entity in
   every dimension (the fight's pillar crystals included), crafted and
   placed on obsidian or bedrock by Java's rules, blowing up at power 6,
   saved; the respawn ritual with Java's stages and timings, pillar
   rebuilds, abort and save mid-way, and later kills' 500 experience and
   gateways; the dragon now appears at y 128; generation 5's End uses
   Java's spikes, gateway order and podium height; the gateway exit
   search, its island and arrivals, and the Nether portal forcer (search
   radius, spiral site choice, axis) follow Java, checked against a new jar
   fixture. The M5 audit table found ghast tears dropping only to players
   (fixed); the remaining gaps are in the
   [record](verification/2026-11-21-v0.16-dragon-respawn.md). The M3 exit
   corpus was built as its own audit once Tracks E and F had merged
   (2026-11-21, [record](verification/2026-11-21-v0.16-m3-exit.md)).
8. **H. Wave 1 leftovers** (BLD-01b, GEN-03, PRO-06, MOB-04b; approved by
   the owner on 2026-11-21). What Tracks C and D left: potent sulfur's
   states, gas and geysers; sulfur spike growth and thickness updates;
   sulfur springs in generation 5's sulfur caves; the Wither's saved
   skulls, goal cadence, `HurtByTargetGoal` against mobs, flying
   navigation and hover flight, and dispensers placing skulls; the
   dispenser's block-into-sulfur-cube behaviour.
   *Implemented, unverified (2026-11-21):* potent sulfur's
   `validBlockState`, Nausea gas, countdowns from Java's positional random
   (checked against the jar's draws), eruptions lifting entities, bubbles,
   plume and original sounds, all saved; `SpeleothemBlock`'s thickness
   updates (shared with pointed dripstone), placement thickness and sulfur
   spike growth, and tridents breaking spikes (sulfur spikes hurt nothing
   that lands on them, as in Java); generation 5 sulfur springs placed by
   Java's `rooted_sulfur_spring` rules from ten original templates, each a
   dormant geyser over a sulfur root column; the Wither's skulls saved with
   `dangerous`, its selectors on Java's every-other-tick cadence with
   `HurtByTargetGoal` against mobs, `FlyingPathNavigation` pursuit and
   `HoverRandomPos` idle flight; dispensers setting wither skulls where
   `canSpawnMob` allows and feeding blocks to sulfur cubes. No new ids.
   Differences and gaps (dripstone growth and landing damage, original
   particles, LAN plumes, dispensers equipping entities) are in the
   [record](verification/2026-11-21-v0.16-wave-1-leftovers.md).

Then integration: the orderings made contiguous, spawn tables together,
save/reload of every new mob, block and item, the Namespace checks, the
requirement inventory and `registry_gaps.json` refreshed (nothing left for
v0.16), and a frame-time run of the offscreen suite. Rows stay Implemented,
unverified until the owner has played them.
*Integrated (2026-11-21):* all of v0.16's tracks are merged and checked
together in Boat; `registry_gaps.json` lists nothing for v0.16 and the
requirement inventory is refreshed. The offscreen frame-time run, which
needs the reference Mac, and the owner's play remain
([integration](verification/2026-11-21-v0.16-wave-2-integration.md)).
*Released (owner, 2026-11-23):* the owner played v0.16; it was tagged at
`0848508` and published. The frame-time run is still owed (release plan
exception).

*Stabilization (owner-approved, 2026-11-21):* the generation 5 [golden
test](../src/world/terrain/golden_v5.rs) pins block IDs, structure locations
and features in 3,377 chunks across two seeds and all three dimensions
(GEN-07). The Overworld, Nether and End contribute 663, 377 and 628 chunks
on seed 12345, and 720, 317 and 672 on seed 42. The
[dragon fight](../src/entity/dragon.rs) saves a pending ritual
start after the fourth End crystal is placed. After reload it waits for the
podium chunks before closing the portal and starting the ritual (PRO-05).
The save regression covers shared item placement through reload and portal
closure. Saves that already lost the request still need a crystal placement
to queue another check.

#### v0.17 scope: redstone and automation

Approved by the owner on 2026-11-23, after the v0.16 release. Behaviour,
constants, tables and timings follow Java 26.3, checked against fixtures
extracted from the pinned server jar; models, textures and sounds are
original. No terrain changes, so no new world generation. Ten tracks ran
in parallel, each in its own worktree with IDs from the
[architecture reservations](architecture.md#v017-redstone-and-automation-track-reservations)
(the owner asked for more agents than the four first proposed). Every v0.17
entry in `tests/fixtures/java/26.3/registry_gaps.json` belongs to one
track. Rows stay Implemented, unverified until the owner has played them
and a frame-time run is recorded.

1. **A. Java update order** (AUT-01a). *Implemented, unverified
   (2026-11-23):* Java's depth-first neighbour update stack and its
   direction orders, `setBlock`'s side effects, the default wire
   evaluator's update set, diode and comparator priorities, `LevelTicks`
   collection and deduplicated end-of-tick block events, pinned by seven
   modelled contraptions; the saved `redstone` property is v2
   ([record](verification/2026-11-23-v0.17-update-order.md)).
2. **B. Pistons** (AUT-02). *Implemented, unverified (2026-11-23):*
   `moving_piston` as a saved block entity, Java's structure resolver with
   slime and honey and every block's push reaction from the jar, entity
   push, slime launch and honey carry, short-pulse spitting, and Track A's
   block-event arbitration with moves finishing in the block-entity phase
   ([record](verification/2026-11-23-v0.17-pistons.md)).
3. **C1. The crafter** (AUT-03). *Implemented, unverified (2026-11-23):*
   states, placement, slot toggles, hopper fill order, the 4-tick craft
   with ejected remainders, comparator count, screens on every input path
   and saves ([record](verification/2026-11-23-v0.17-crafter.md)).
4. **C2. Dispensing and sided transfers** (AUT-03, AUT-04a). *Implemented,
   unverified (2026-11-23):* Java's dispense table compared both ways (588
   items), every container's faces, and hopper pickup through Java's
   pickup box ([record](verification/2026-11-23-v0.17-dispensing.md)).
5. **D1. Carts** (FOO-04b). *Implemented, unverified (2026-11-23):* the
   furnace minecart, Java's cart and entity collisions, carts in
   waterlogged rails, the TNT cart's rail protection, burning projectiles
   and rolling sounds ([record](verification/2026-11-23-v0.17-d1-carts.md)).
6. **D2. Storage transactions** (AUT-05). *Implemented, unverified
   (2026-11-23):* a seeded fuzz over 19 storage stations through the
   shared click code, with save and reload mid-sequence; it found and
   fixed four losses or missed comparator updates
   ([record](verification/2026-11-23-v0.17-storage-fuzz.md)).
7. **E1. Game events** (AUT-01b). *Implemented, unverified (2026-11-23):*
   Java's 61 game events compared both ways, and redstone, block, item,
   projectile and player actions post them
   ([record](verification/2026-11-23-v0.17-sculk-game-events.md)).
8. **E2. Redstone components** (AUT-01a/b). *Implemented, unverified
   (2026-11-23):* all 237 Java components compared with the game's roles
   both ways; comparator outputs and fire-age observers fixed
   ([record](verification/2026-11-23-v0.17-components.md)).
9. **F. Reference contraptions** (AUT-06, the M6 exit). *Implemented,
   unverified (2026-11-23):* sixteen builds run headless through unload,
   save and restart, and mid-motion interruptions, and all match Java,
   several checked tick by tick against the vanilla 26.3 server run
   headless. The T flip-flop was redesigned (the first design doesn't
   toggle in Java either), and the farms exposed a sugar cane growth bug,
   now fixed with Java's age states
   ([record](verification/2026-11-23-v0.17-reference-contraptions.md)).
10. **G. Workstations** (AUT-04a/b). *Implemented, unverified
    (2026-11-23):* furnaces, brewing stands, enchanting tables, anvils,
    grindstones and smithing against jar-derived cases
    ([record](verification/2026-11-23-v0.17-workstations.md)).

*Integration (2026-11-23):* all ten tracks merged in
`v017-redstone-automation`: A, F, G, C2, D1, E2, C1, E1 and D2, then B on
Track A's block-event queue. Where tracks met, the crafter joins C2's
container sides, E1's game events moved into A's engine and C2's dispense
table, E2's fire-age observer check uses A's shape updates, C1's and G's
screen rules moved into D2's shared storage module, and moving pistons and
hoppers tick in Java's block-entity phase. Track F's corpus then drove
follow-ups, each checked against the vanilla server where it could be:
redstone components are no longer re-checked on chunk load (A), the
autocrafter build faced the wrong way (C1), rails stand on hoppers and
hoppers drain carts every 8 ticks (D1), and hoppers tick as block entities
with Java's cooldown counter, moving items with carts in their own tick
(C2), sugar cane ages as in Java and the rig loads the columns a farm
needs for sky light, and the T flip-flop was redesigned to one that toggles
in Java. Clippy passes on every target with and without default features,
the full suite passes, and all 29 contraption checks pass.
*Release approved (owner, 2026-11-23):* the owner played v0.17 and
reported that it plays well; it is tagged and released like v0.16, and the
frame-time run is still owed (release plan exception).

### M4 — A complete living world

Close MOB, FOO and relevant ENV rules: animals and companions, villagers/
raids, aquatic/hostile mobs, crops/trees/fishing, mounts/travel and weather.

Exit: play renewable farming, breeding/taming, trading/cure/raid, fishing,
travel and environmental scenarios. Validate creature category caps and
behavior in day/night, lit caves, Peaceful and all dimensions.
Persistent mobs, ages, carried items, homes/jobs and mount/storage state
survive unloading and restart without continuing unloaded-only timers.

*M4 exit assessment (v0.15 Track H, 2026-11-18):* each exit criterion and
each MOB, FOO and ENV row released in v0.15 has code and automated tests
(the [audit table](verification/2026-11-18-v0.15-villagers.md#m4-exit-assessment)
lists them), but M4 does not close yet. Every row is Implemented, unverified
or Partial until the owner plays the scenarios above; raids (MOB-05d) wait
for Track E. The remaining parity gaps are owned by v0.15's other tracks
(raids, mansions, templates), v0.16 (structure spawn bounds, shulkers),
v0.17 (minecarts) and v0.18 (polish): mob armor against fire and falls,
older farm animal and companion parity, leash physics, boat physics tick by
tick, farmland moisture and low-light crop removal, and lightning on items
and vehicles. Track H fixed what it found in its own rows: gossip decay
no longer multiplies over days spent unloaded, and cures grant Strength
and Nausea.

### M5 — Complete survival progression

Close PRO using the correctly generated/acquired content from prior
milestones. Recheck existing End progression rather than presume it remains
valid after terrain, AI, combat and lighting changes.

Exit: a fresh-world, no-cheat playthrough covers first-night survival,
equipment progression, Nether access, potion/enchantment/upgrades, the
stronghold/dragon/return path, post-dragon End travel, Wither/beacons and
the selected modern progression. Separate repeatable scenarios cover
dragon respawn, elytra/fireworks, shulker storage and difficult encounters.
Record failed or impractically unreliable acquisition paths as defects.

### M6 — Dependable building and automation

Close AUT and remaining core utility UI. Match Java contraption behavior;
do not label queued propagation or approximate pistons sufficient by default.

Exit: reference clocks, doors, piston mechanisms, sorting/hopper systems,
farms, rail/storage transport and crafting/processing fixtures work with
Java timing and resource accounting. Repeat after chunk unload, save/
restart and interruption during scheduled/moving updates. No duplication,
inventory loss or dead scheduled machinery.

### M7 — Quality, performance and 1.0 acceptance

Close UX, finish all requirement records and run the full completion matrix.
Polish textures/models, movement/feedback, sound, menus and accessibility
where actual play exposes problems. Optimize feature-heavy terrain, AI,
lighting, simulation and rendering without weakening the parity contract.
The updater comes first, in v0.10, then menus and settings in v0.11 (owner,
2026-10-22); the rest of M7 follows the content releases.

The owner added the graphics and UI review to this plan on 2026-11-05.
Its eight work areas are part of the [v0.18 scope](#v020-scope-presentation-and-performance)
below, with their existing requirement owners. This plans presentation work;
it does not mark it implemented, reopen shipped releases or change the
earliest-unreleased-version rule.

#### v0.10 scope: updates

Tagged `v0.10` on 2026-10-22 before its exit check (owner exception): the
signed in-game updater for Windows and Apple Silicon Macs and safe level-file
failures, Implemented, unverified until a real v0.10 install updates.
[Full scope](delivery-records.md#v010-scope-updates).

#### v0.11 scope: menus and settings

Done (owner, 2026-10-25), tagged `v0.11` without its exit checks: Java's title,
world and options screens, key rebinding, GUI scale and sound categories,
Implemented, unverified; the menu and title frame-time run moved to v0.18.
[Full scope and known gaps](delivery-records.md#v011-scope-menus-and-settings).

<a id="v020-scope-presentation-and-performance"></a>

#### v0.18 scope: presentation and performance

**Planned; added by the owner on 2026-11-05.** Complete the graphics and UI
work below alongside the existing sound review, subtitles, recipe discovery,
menu fixes and carried performance work. Preserve familiar Java layouts,
block and mob silhouettes, pixel art and distinct biome/dimension palettes.
Use original or appropriately licensed assets. FE-01's original Overworld
terrain remains in scope as approved; this review does not authorize a
generator replacement, different gameplay rules or unrelated graphics modes.

The [2026-11-05 visual review](verification/2026-11-05-graphics-ui-review.md)
records the observations, source evidence and limits behind this scope.
Scripted captures establish appearance, not ordinary-play or performance
acceptance. No requirement is promoted by this plan addition.

Start with a short tracked guide at `docs/art-and-ui.md` and reproducible
comparison scenes; the guide is a planned deliverable, not yet written.
The guide should define pixel density, palette/contrast ranges, natural versus
manufactured material patterns, glyph metrics, spacing, borders, slots,
focus/selection/disabled states and progress icons. Reuse the existing
[asset pipeline](restructuring.md#str-04--original-asset-pipeline),
[menu toolkit](../src/app/gui/mod.rs), item rendering and animation systems.
This is focused improvement of working components, not an engine or UI rewrite.

Use Java 26.3 reference fixtures for observable layouts, visual behavior and
settings; original artwork does not waive that contract. As each visual lands,
add its functioning Java option instead of leaving the corresponding v0.11
omission in place. Cover Entity Shadows, Clouds, Mipmap Levels, menu-background
blur, panorama speed, text-background opacity and sky-flash suppression under
UX-03f, checking exact labels, ranges and defaults against the selected client.
Assess the loading-screen Monochrome Logo option where original branding has
an applicable loading screen; it is not a title-wordmark color switch. Do not
add inert controls. Record any remaining in-scope omission explicitly.

Work items, with priority within v0.18:

1. **Typography, contrast and label fit — highest priority (UX-01,
   UX-03f).** Adopt a cleaner original or appropriately licensed pixel font
   with measured glyph widths and consistent baselines. Make ordinary labels and values
   readable at rest through sensible metrics, wording and layout; retain
   overflow handling for genuinely long content. Distinguish panel, text,
   active, focused and disabled colors. Audit the intended palette and the
   flat-color path in [the UI shader](../src/render/shaders/overlay.wgsl)
   against the sRGB render target before retuning colors; the review identified
   a question to investigate, not a proved color-conversion defect. Coordinate
   this work with item 8 so larger scales and accented text are supported by
   the same font/layout system.

2. **Core material art — highest priority (UX-01, BLD-05c).** Redraw natural
   stone and its ore backgrounds first, then dirt, grass, leaves, sand and
   common woods. Use
   deliberate pixel clusters, recognizable material patterns and controlled
   contrast; reduce overpowering greens while preserving biome differences.
   Keep 16 × 16 block textures and useful procedural generation. Review
   tiling over large walls, cave ceilings and hillsides as well as individual
   tiles, inventory icons and held/dropped models. Existing mipmaps and
   shape-aware icons are foundations to retain, not missing systems to rebuild.
   Record provenance and runtime/memory costs through the asset manifest.

3. **Inventory and recipe discovery — high priority (UX-03c).** Match Java
   26.3's creative tabs, item ordering, grid dimensions and scrolling behavior,
   recorded in layout fixtures at supported GUI scales; keep search readily
   available. Build the already-planned Java recipe discovery flow: unlocking, searchable
   categories/results, craftable filtering, ingredient availability and recipe
   selection into the crafting grid with Java's transaction rules. Use the
   shared recipe/action data; do not duplicate recipes in the UI or create
   items through a presentation shortcut. Clarify equipment grouping and
   silhouettes, add a default-player preview and make the recipe control
   discoverable in survival. Custom skin selection remains deferred. Functional
   workstation/container work stays with AUT-04 and its owning releases;
   v0.18 improves and verifies those screens after their behavior is present.
   Add backward-compatible per-player storage for known/highlighted recipes
   and book/filter state, keyed by stable recipe identifiers rather than list
   indices. New players follow Java's initial state. Legacy players lacking
   recipe data start from that state and re-evaluate Java's unlock criteria
   using their saved inventory and any supported persisted progression evidence.
   Do not invent unrecorded historical unlocks or grant every recipe. Preserve
   explicitly saved world rules, use Java's default book/filter settings where
   absent, and test normal discovery after migration, including worlds with
   limited crafting enabled; old players must retain a playable acquisition path.
   Implement `limited_crafting` (`doLimitedCrafting`) with the same shared
   transaction rules, as already assigned to UX-03c in [game rules](game-rules.md).
   Save/restart and legacy-player migration are explicit parts of this row.

4. **Mob artwork, grounding and motion — high priority (MOB-06, UX-01,
   BLD-05c).** Preserve cuboid construction and improve original faces,
   markings, fur/wool patterns and
   material contrast. Add inexpensive ground shadows for mobs and dropped
   items using Java's per-entity radius, height fading and visibility rules,
   controlled by Entity Shadows (UX-03f). Respect supporting terrain without
   changing hitboxes or simulation light. Use the existing model/animation
   systems and review motion separately for readable poses, interpolation and Java action
   timing. The screenshots did not establish an animation defect. Asset format
   support must grow with any new resource type: the existing static box-model
   format is not an animated-entity skin pipeline. Profile entity submission
   and resolve the recorded per-frame model rebuild bottleneck before adding
   per-frame detail/shadow cost, or record measurements showing it no longer
   applies. (Resolved on 2026-11-09: plain mob boxes are GPU instances,
   [record](verification/2026-11-09-entity-frame-time.md). Textured, flat and
   translucent parts still build on the CPU each frame, so measure any new
   per-frame detail against that record.) Preserve simulation correctness while reducing that render cost.

5. **HUD, workstations and secondary screens — high priority (UX-01,
   UX-03c/g).** Apply the shared style to menus, inventory/recipe panels,
   HUD and death/pause/error screens: consistent borders, spacing, text
   hierarchy, focus, selection and disabled states. Improve slot separation
   and pixel icons for flames, progress arrows, equipment hints and status
   effects. Match Java's background darkening and menu-blur behavior, with the
   working blur control under UX-03f. Default the FPS counter off only when
   no saved preference exists; keep existing saved true/false values and the
   debug tools. Use Java's death actions: Respawn/Title Screen normally and
   Spectate World/Title Screen in Hardcore, including the reference button
   delay and quit confirmation. Preserve immediate-respawn, pause and session
   ownership rules (PLY-01c), including existing split-screen/LAN behavior.
   Apply shared component fixes to updater and error dialogs without altering their
   confirmations, recovery guidance or signed-update behavior.

6. **Title identity and world recognition — medium priority (UX-01,
   UX-03e).** Create an original pixel-art wordmark and a composed, pre-rendered
   cubemap panorama of VoxelCraft terrain and structures with Java's panorama
   behavior. Preserve the familiar menu arrangement, version and update status. Add real world
   thumbnails and a useful empty-list message; match the reference icon size,
   first-join capture/refresh behavior and Edit World's Reset Icon action.
   Record those details in fixtures rather than requiring vanilla save-format
   compatibility. Thumbnail creation/loading needs bounded cost and a safe
   fallback for old saves or missing images;
   it must not block loading a valid world or change its gameplay data.

7. **Atmosphere and visibility — medium to high priority (UX-01/02).** Match
   Java 26.3's fog ranges, shape, colors and transitions by dimension, biome,
   weather, fluid and status effect using reference fixtures; do not assume a
   historical render-distance fraction or adopt snapshot fog changes. Compare
   ground-level and elevated views, reduce rain's near-camera
   visual weight, and refine water's surface pattern and clarity using its
   existing waves, Fresnel response and sky reflection. Match Java's flat and
   volumetric block-shaped cloud modes and underside shading, with the
   corresponding Clouds control (UX-03f). Refine ambient darkness,
   warm torchlight and contact shading in interiors. Preserve biome/weather/
   dimension distinctions, underwater readability and authoritative gameplay
   light levels; spawning, detection and other mechanics must not change with
   visual settings. Retain the Nether's strong palette as a useful reference
   and evaluate the End separately. Measure changes within existing graphics
   modes before adopting them; no photorealistic rendering overhaul is implied.

8. **Accessibility throughout the visual work — required before 1.0
   (UX-03d/f, UX-02).** Retain GUI scaling and motion controls. Complete the
   planned directional subtitles from sound events, with readable text
   backgrounds. Improve keyboard/controller focus and selection cues without
   relying on color alone. Replace the font renderer's `?` substitution for
   ordinary accented characters in world names, signs, name tags and other
   user-entered text, including text shown with maps or held items where
   supported. Audit UI, sign and entity-label renderers and text entry together;
   make measurement, cursor movement, selection, clipping and saved text agree.
   Existing sign text must load unchanged and must not be silently truncated
   when font metrics change; retain Java's line-width rules for new edits.
   This is text support, not a new commitment to a full translated-language
   catalogue or resource packs. Large GUI scales must keep routine labels
   and actions usable. Apply these requirements from the first typography/
   component changes, not as a separate final reskin.

**Sequence and dependencies.** Establish the guide and comparison scenes,
then typography/shared UI contrast and core materials. Inventory/recipe and
workstation presentation follows its shared layout and gameplay dependencies.
New per-frame mob/shadow work follows resolution of the measured entity cost.
Title identity and atmospheric refinement follow the material/style decisions.
Accessibility is part of each step. Existing sound/music/particle review,
the v0.12 blocks' own sounds and carried visual gaps (including container
opening/lid animation) remain in this release; these graphics findings do
not replace them. Keep all carried performance work from v0.8/v0.9, v0.11
menus/title, v0.12 materials and later unverified content, including PERF-03.

**Evidence for implementation.** First extend the capture harness with an
explicit GUI-scale override (scripted runs currently ignore saved options)
and deterministic recipe-book and Hardcore-death setup. Reuse existing menu,
inventory and `--open-block` workstation capture; add only missing states.
Use the existing [scripted-scene tools](development.md#screenshots-and-scripted-scenes) for
repeatable before/after material, mob/item shadow, inventory/workstation,
title/world-list and dimension-appropriate day/dusk/night/weather scenes
covering all three dimensions.
Record commit, seed/generation, pose, placements, entities, time/weather,
resolution and GUI/graphics settings; include 1920 × 1080 and 1280 × 720
layouts with automatic and large supported scales. Keep artifacts under
ignored `target/` and record methods/results in tracked verification notes.
Inspect ground contact on uneven terrain and check visibility underwater and
in torch-lit interiors. Rendered scenes establish appearance only. Interactive
changes need the existing automated controller/CLI adapter coverage and
relevant save/restart checks; the owner's ordinary play supplies player
evidence, without a new formal acceptance checklist or physical-controller
session. Agent observations remain separate from that evidence.

Measure renderer, asset and UI changes in the relevant existing M5 scenes,
including entities, menus/title and materials. Add reproducible weather,
underwater and Nether benchmark fixtures under §6.2 before atmospheric tuning;
those scenes are not in the current runner. Update the title scene for the
panorama and compare its cost against the old sky-only baseline. Record
startup, memory and cache costs where applicable. The unchanged
[§6 gate](#6-performance-acceptance) requires 1% low at least 120 FPS and p99
at most 8.33 ms on the game's own frames (the offscreen scene suite) at
1920 × 1080 physical pixels and 256-block view range, and no windowed frame
over 50 ms (owner, 2026-11-14; it was 240 FPS and 4.17 ms when this was
written). FPS displayed in a screenshot or a passing build does not satisfy it. Update the existing
[requirement rows](requirements.md#ux--presentation-usability-and-distribution)
as work lands; none is promoted by this plan addition.

<a id="v018-plan-2026-11-23"></a>

**v0.18 plan (owner, 2026-11-23).** The owner approved eleven parallel
tracks, each in its own worktree with IDs from the
[architecture reservations](architecture.md#v018-polish-and-performance-track-reservations).
The art tracks (3, 6 and 7) show the owner before-and-after captures and
merge only once the owner approves the look.

0. **Foundation** (first): `docs/art-and-ui.md`, the capture harness's
   GUI-scale override and recipe-book and Hardcore-death set-ups, and
   screenshots rendered on Boat with a software GPU so agents can see their
   visual changes (appearance only, never performance).
1. **Typography** (items 1 and 8): an original pixel font with measured
   glyphs, accented user text, and signs that load unchanged.
2. **Shared UI, HUD and screens** (item 5): one component style, Java's
   death actions, the FPS counter default, and the anvil's rename box left
   from v0.17.
3. **Core material art** (item 2), with Mipmap Levels.
4. **Creative inventory** (item 3): Java's tabs, ordering and scrolling,
   and spawn eggs.
5. **Recipe book** (item 3): unlocking, search, craftable filter, grid
   fill, `limited_crafting`, per-player storage and migration.
6. **Mobs** (item 4): art, ground shadows and Entity Shadows.
7. **Title and worlds** (item 6): wordmark, panorama and world thumbnails.
8. **Atmosphere** (item 7): fog, clouds, water, rain, interior light, and
   the weather, underwater and Nether benchmark scenes.
9. **Sound and subtitles** (item 8 and the carried sound review):
   directional subtitles, the v0.12 blocks' own sounds and container lids.
10. **Performance code**: the remaining tick work, per-frame sign text and
    PERF-03 streaming stalls, profiled headless on Boat. The gate itself
    is the owner's run on the reference Mac.

Tracks 4, 5, 9 and 10 don't depend on the foundation's guide, so they start
with it; the visual tracks start once it lands.

*Integration (2026-11-23 to 2026-11-24):* all eleven tracks are merged in
`v018-polish-performance` and every one is implemented, unverified
(records: [foundation](verification/2026-11-23-v0.18-foundation.md),
[typography](verification/2026-11-23-v0.18-typography.md),
[shared UI](verification/2026-11-23-v0.18-shared-ui.md),
[materials](verification/2026-11-23-v0.18-materials.md),
[creative](verification/2026-11-23-v0.18-creative.md),
[recipe book](verification/2026-11-23-v0.18-recipe-book.md),
[mobs](verification/2026-11-23-v0.18-mobs.md),
[title](verification/2026-11-23-v0.18-title.md),
[atmosphere](verification/2026-11-23-v0.18-atmosphere.md),
[sound](verification/2026-11-23-v0.18-sound.md),
[performance](verification/2026-11-23-v0.18-performance.md)). The owner
approved the looks of materials (two rounds), mobs (two rounds), the title
and the atmosphere; for the atmosphere the owner asked for the underwater
colour to be fixed first, and it now matches Java's computed fog colour.
At the owner's request materials went on for five rounds (bricks and
tiles, terracotta, copper, quartz, purpur, the dyed blocks, ore blocks, the
Nether and End blocks, fixtures, Nether wood, ice, snow and the
workstations; 472 tiles in all) and mobs for four (hand detail on every
mob), each round's look approved before it merged. A four-round review by
GPT-6.2 Sol ended in approval: it found the recipe book's page arrows
resetting, spawn eggs firing before blocks that take the click,
`limited_crafting` missing a restored agent's first request, the eggs
shifting the LAN palette, and three world-icon capture gaps, all fixed;
two placement findings were declined as Java 26.3's own behaviour. Where tracks met: Track 1's single sRGB path replaced a second
conversion in Track 2's components; Track 7's panorama blur follows Track
2's Menu Background Blur; entity shadows fade with Track 8's fog
distances; the capture flags open Track 5's book and Track 4's tabs; the
options file keeps every new key. Open decisions for the owner: the
startup sound bank grew by 44 MB with the blocks' own sounds; the Ender
Dragon spawn egg stays unregistered (the dragon is the End boss only);
growth light still flushes the whole light queue on the first crop check
after chunks arrive (Track 10 left it, as bounding it changes what growth
reads). The frame-time runs for v0.16, v0.17 and v0.18 and the owner's
play remain.
*Release approved (owner, 2026-11-25):* the owner played v0.18 and asked
for it to ship. It is tagged and released like v0.16 and v0.17, without
its frame-time runs, which move to v1.0 (release plan exception). The
three open decisions above stay open: v0.18 ships with the larger sound
bank, no Ender Dragon spawn egg and the growth light flush as built.

**v0.18 exit:** UX-01/02, UX-03c–g, MOB-06 and BLD-05c meet their recorded
scope, with the owner's ordinary-play evidence and applicable reference,
adapter and persistence checks. Close the carried v0.11 menu/title checks for
UX-03a/b. (The carried performance runs, including PERF-03, were dropped by
the owner on 2026-11-27.) Rows reach Verified; any unfinished work requires an explicit
owner-approved move under the release policy, not a silent deferral past 1.0.

#### v1.0 scope: acceptance

<a id="v10-plan-2026-11-25"></a>

**v1.0 plan (owner, 2026-11-25).** Rows reach Verified only through the
owner's play and the frame-time runs on the reference Mac, so agents can't
finish v1.0 alone. The owner approved a ten-track acceptance build that
closes every remaining Partial gap agents can close, so that those two
steps are what remains. (On 2026-11-27 the owner dropped the frame-time
runs, leaving the owner's play as the step agents can't take;
[current plan](#current-plan--updated-2026-11-13).) Java 26.3 is still the current stable release
(checked 2026-11-25: 26.4 is at its first pre-release), so the reference
and the core scope are unchanged ([§1.2](#12-reference-version-policy)).
Each track works in its own worktree with IDs from the
[architecture reservations](architecture.md#v10-acceptance-track-reservations),
checks on Boat and writes a verification record; the integrator applies
the requirement inventory changes. Track 10 merges only once the owner
approves its look.

1. **Save compatibility** (UX-05b, UX-04a): a written 1.0 save policy;
   save fixtures from every tagged release v0.8 to v0.18, made on Boat,
   with load and migration tests for each; interrupted-save tests.
2. **Render-distance performance**: the v0.18 suspects (entities, beams
   and conduits built to `Fog::end()` instead of Java's distance, Fancy
   cloud cost, the chunk shader's sRGB and fog math), growth light bounded
   instead of flushing the whole light queue (owner, 2026-11-25), headless
   profiles on Boat, and a one-command v0.17 against v1.0 comparison for
   the reference Mac.
3. **Long-session soak**: a headless multi-hour session that wanders,
   streams and saves, checking memory, queues, caches and entity counts;
   the startup sound bank's extra 44 MB cut (owner, 2026-11-25).
4. **Farming and weather** (FOO-01a, FOO-02, ENV-03): farmland moisture
   0–7, low-light crop removal, sapling-grown pale oaks, 26.3 food values
   against the jar; lightning on items, vehicles and decorations, snow
   pushing, Java's weather random.
5. **Enchanting, loot and damage** (PRO-03, PRO-04, MOB-02d, PLY-03b):
   Soul Speed; trail-ruin archaeology, End city and mansion loot; mob
   armor against fire, lava and fall damage; mobs slowed by cobwebs.
6. **Companions and villages** (MOB-03a/b/d, MOB-01c, MOB-05d): taming,
   following and teleporting; leads and fence knots; farm-animal parity;
   structure spawn overrides on Java's piece bounds; witch healing, bell
   ringing, villager fireworks and raid statistics.
7. **Hostiles and mounts** (MOB-04a/c, FOO-04a/c): remaining hostile
   parity, zombie-jockey spears, trap enchantments, equine travel, boats
   tick by tick; the Ender Dragon spawn egg with a free-roaming dragon
   (owner, 2026-11-25).
8. **Generation** (GEN-04a, GEN-05g, BLD-05b/c): Nether biome, feature
   and placement parity; Java's full bastion pool catalogue; maps in item
   frames; amethyst bud wall states.
9. **Controls and sculk** (PLY-06a, AUT-01b): Auto-Jump, Attack/Use
   Toggle, camera and view-bobbing parity; the game events still not
   posted.
10. **Final art round** (UX-01, MOB-06): wooden doors, trapdoors and
    chests, the dirt path, hay bale, bell, anvil, TNT and plants, and hand
    detail for the remaining pattern-only mobs.

What stayed for the owner: play of the build (done on 2026-11-27, below). The frame-time runs this
release carried (the offscreen and windowed suites, PERF-03, v0.11's menu
and title run and v0.12's `materials` runs) were dropped by the owner on
2026-11-27 ([current plan](#current-plan--updated-2026-11-13)).

*Integration (2026-11-25 to 2026-11-26):* all ten tracks and five
follow-ups are merged in `t3/v1.0-acceptance-build` and implemented,
unverified (records: [saves](verification/2026-11-25-v1.0-track-01-saves.md),
[performance](verification/2026-11-25-v1.0-track-02-performance.md),
[soak](verification/2026-11-25-v1.0-soak.md),
[region storage](verification/2026-11-26-v1.0-track-03b-region-storage.md),
[farming and weather](verification/2026-11-25-v1.0-farming-weather.md),
[enchanting and loot](verification/2026-11-25-v1.0-track-05-enchant-loot.md),
[companions and villages](verification/2026-11-25-v1.0-track-06-companions-villages.md),
[hostiles and mounts](verification/2026-11-25-v1.0-track-07-hostiles-mounts.md),
[End fight and seats](verification/2026-11-25-v1.0-track-07b-end-fight-seats.md),
[generation](verification/2026-11-25-v1.0-track-08-generation.md),
[controls and sculk](verification/2026-11-25-v1.0-track-09-controls-sculk.md),
[art](verification/2026-11-25-v1.0-track-10-art.md),
[art, second round](verification/2026-11-26-v1.0-track-10b-art.md)).
The follow-ups: 1b brought Track 1's live save cycle and fixture tools onto region files (the cycle passed on Boat); 7b moved the End fight's dragon onto Java's path nodes and
route-finding and minecart riders onto Java's seats (Track 7's open
questions, answered the Java way); 10b is the further art round the owner
asked for when approving Track 10's look; 3b is Java-style chunk storage
on unload with incremental background autosave, which the owner chose on
2026-11-26 after Track 3's soak found memory growing about 450 MB an hour
in fast travel. The owner approved both art rounds' looks. Generation 6
(Track 8: the Nether's 37 placed features and Java's full bastion
catalogue) is the new worlds' generation; the integrator limited Track 5's
trail-ruin suspicious gravel to it, because it changed generations 3 to 5,
whose golden chunk hashes must not move. Where tracks met: Track 4's and
Track 9's farmland paths became one `World::farmland_to_dirt` posting the
trampler's game event; Track 7's boats and Track 6's boat leads share the
boat code, and mobs taken aboard drop their lead and sit at Track 7b's
seats; Track 2's entity draw distances carry Track 8's framed maps; the
item icons run spawn eggs, the Ender Dragon's egg, then Track 5's sherds;
the soak applies Track 4's block pushes; and two navigation tests give
their mob a line of sight, which Track 7 made Java's zombies and spiders
need. Owner decisions taken in the plan: growth light bounded (Track 2),
the sound bank built lazily (Track 3), the Ender Dragon spawn egg added
(Track 7). Defaults the tracks took and recorded: Auto-Jump off, weather
spells seeded from the world seed (Java seeds from the clock), the egg in
no creative tab (as in Java), unknown block states kept as placeholders
rather than air (Track 1, safer for downgrades), and a saved
`cloudRange=128` kept for players who had it. The integrator also accepted Track 3b's
villager, golem and trader llama mob ids inside the existing `villagers`
key before the 1.0 save policy's new-keys rule took effect.
The owner played the build on 2026-11-27 and reported that it plays
really well; the release's frame-time runs were dropped the same day.

The v1.0 maintenance fixes keep Select World icon slots that are already
referenced by the current frame safe from eviction
([#119](https://github.com/BrendanH18/VoxelCraft/issues/119)).
The LAN guest's inventory, cursor and crafting grid travel in bounded updates alongside
the regular tick stream, so carrying full books leaves movement
acknowledgments flowing
([#104](https://github.com/BrendanH18/VoxelCraft/issues/104)).
The Windows packaging timeout fix is verified in the
[delivery record](delivery-records.md#38-v018-delivery-record--2026-11-25)
([#101](https://github.com/BrendanH18/VoxelCraft/issues/101)).

<a id="v10-gap-plan-2026-11-27"></a>

**v1.0 gap-closing plan (approved by the owner, 2026-11-27).** The owner
chose to close the 22 Partial rows before tagging `1.0`
([current plan](#current-plan--updated-2026-11-13)) and approved this
plan the same day. Read against
the [requirement inventory](requirements.md) at `ceadfc2`, they fall in
two groups.

*Partial only on paper.* Six rows have nothing left but the owner's play
or review, or record a gap that has since closed: BLD-01b (its "missing
stonecutter screen" shipped in v0.15), BLD-01d, MOB-04b, PRO-02, UX-02
(nobody has listened to the sounds yet) and UX-03c. The integrator moves
them to Implemented, unverified in the inventory refresh, with no code.
UX-03f joins them, its Force Unicode Font recorded as
[FE-03](#14-what-can-follow-10).

*Code gaps,* in seven parallel tracks, each in its own worktree with IDs
from the [gap-closing reservations](architecture.md#v10-gap-closing-track-reservations),
taken from what `examples/id_map.rs` showed free at `ceadfc2`. They branch
from and merge into `t3/prep-release-1-0`. Each track checks its
behaviour against the Java 26.3 jar, runs its targeted checks on Boat and
writes a verification record; the integrator applies the inventory
changes. Generation changes go into a new world generation, so the golden
chunk hashes of generations 3 to 6 don't move. Tracks 6 and 7 merge only
once the owner approves their look (Track 7's and Track 6's approved on 2026-11-27; for the items Java
draws differently, flat or 3D, the owner chose to match Java the same day).
Follow-up looks approved by the owner on 2026-11-27: Tracks 5c (portal
plane, Night Vision), 6b (item drawing) and 7b (mob animations). Owner
decisions the same day, all to match Java unless noted: spectators can't
use portals (Java's `noPhysics`); bamboo gets sub-texel terrain geometry;
slot icons take Java's orientation; controller seats pick bundle stacks
with the right stick (Java has no gamepad support; owner's choice).
Track 7c's look approved by the owner on 2026-11-27, with the adult
nautilus to be turned to Java's shell-first facing.
Overnight (owner, 2026-11-27): the owner, unavailable until morning,
asked for the build to be completely finished by 10:00 on 2026-11-28.
The integrator merges the remaining tracks, including those whose look
the owner hasn't approved (each one merge commit, recorded as awaiting
approval and reverted if the owner rejects it; the owner approved them
all on 2026-11-28), resolves fidelity
questions by matching Java and approves no exception, then prepares
1.0.0's version, notes, inventory and §8 in a pull request with CI green.
Merging to `main`, tagging and publishing wait for the owner's play.
On 2026-11-28 an audit of 0.18's known limitations against the merged
build found Java differences outside the 22 rows (portal travel for
entities, inventory drag and double-click, the off-hand item, goat horns,
random block variants, mob voices, structure details, options); following
the match-Java rule, the integrator started a final wave of seven tracks
(F1–F7) for them, each due by 06:45, and F8–F10 followed for what they
left. On 2026-11-28 the owner approved every look merged overnight and
asked for FE-05 to be closed: final Track F11
([record](verification/2026-11-28-v1.0-final-f11-dimensions.md)) runs the
dimensions the player isn't in on Java's chunk tickets.

1. **Effects and mob damage** (PLY-03b, MOB-02d): Darkness darkening the
   lightmap, not only the fog; Smite and Bane of Arthropods on mobs'
   weapons; a creeper's fall adding to its fuse; pointed dripstone's
   doubled fall damage; mobs' fall distance saved.
2. **Hostile AI** (MOB-04a, MOB-04c, and the spear part of MOB-02d and
   FOO-04c): zombies breaking doors (`BreakDoorGoal`; `CanBreakDoors` is
   already saved), mobs using spears (`SpearUseGoal`), Java's goal
   scheduling for the shared chase; baby piglins riding baby hoglins
   (`babySometimesRideBabyHoglin`) and the piglin stacking rule; a ridden
   strider steered by its zombified piglin.
3. **Mounts and water** (FOO-04c, MOB-03c): camels' own ride (dash,
   sitting, the two seats) and horses' ride in water on Java's
   `travelRidden`; the nautilus inventory screen; baby dolphins, guardians
   targeting squid and axolotls, and water currents pushing swimmers, as
   [aquatic mobs](aquatic-mobs.md) lists.
4. **The End** (PRO-05, GEN-04b): the dragon landing on Java's scanning
   perch, a creative player no longer ending its strafe the wrong way, and
   its death flight to the portal; gateway cooldowns and beams; and Java's
   `EndIslandFunction` for new worlds' End islands (owner, 2026-11-27; the
   End isn't covered by FE-01).
5. **Nether generation and portals** (GEN-04a, GEN-04c): Nether features
   placed in Java's decoration order on decorated terrain, rather than
   first write wins; the gravel and lava edges of floors by the lava sea;
   the relative position inside the exit portal and the world border in
   portal search; portal linking and arrival added to the generation
   corpus.
6. **Items and utilities** (BLD-05b, BLD-05c): bundle sounds, dropping a
   bundle's contents and its contents tooltip; a captured review of every
   registered item's icon, held and dropped model on Boat
   (`scripts/boat-capture.sh`), fixing each mismatch with world geometry.
7. **Art and motion** (UX-01, MOB-06): amethyst buds' and the potted
   bamboo's own art, bamboo leaves as crossed planes; mob walk cycles, the
   death topple, hurt flash and attack swings against Java's client
   (`WalkAnimationState` and the models' animations).

Owner decisions taken with the plan (2026-11-27): port Java's End island
function; leave out Force Unicode Font ([FE-03](#14-what-can-follow-10));
and the owner's play of the finished build verifies every row with its
reference and save/reload records, unless the owner names exceptions
([§2](#2-status-and-tracking-rules)). After the tracks merge and the
owner plays the build, the integrator applies that rule, refreshes the
inventory and §8, bumps the version to 1.0.0 and writes the release notes.

<a id="v10-round-2-2026-11-29"></a>

**v1.0 second gap round (owner, 2026-11-29).** After the owner's play of
`1d3d4b2` verified 18 rows (21 in all), 103 rows stayed Implemented,
unverified because their records name remaining Java differences, and
BLD-05c stayed Partial. Asked whether to tag with them listed, the owner
chose to close them first. Each track closes every remaining difference
its rows and their linked records name, matching Java 26.3, adds the
save/reload evidence a row lacks, and corrects stale row text.
Generation 7 hasn't shipped, so its output may change; generations 1–6
must not. PLY-04b, UX-04a and UX-04b have no Java counterpart: their own
records and checks are their evidence (the integrator's reading, for the
owner to overrule). IDs are reserved in
[architecture](architecture.md#v10-second-gap-round-reservations).

| Track | Rows | What it closed | Record | State |
| --- | --- | --- | --- | --- |
| R1. Player movement and poses | PLY-01b, PLY-01c, PLY-02a, PLY-02b, PLY-02c, PLY-05d, PLY-06a | sleeping, elytra and spin poses; `Mth.sin`; flight toggle; entity and border collision; Sprint Window; the sleeping camera; maces and spears on LAN players; saved falls; unloaded projectiles in region records | [R1](verification/2026-11-29-v1.0-r2-r1-movement.md) | Merged |
| R2. Player damage, effects and rules | PLY-03a, PLY-03b, PLY-03c, PLY-03d, PLY-04a, PLY-04b | Poison and Wither through the hurt path; Java's hearts and Glowing outline; the saved spawn angle; block and entity drops, cramming and projectile rules; the delayed destroy | [R2](verification/2026-11-29-v1.0-r2-r2-damage-rules.md) | Merged |
| R3. Combat | PLY-05a, PLY-05b, PLY-05c | attack sounds; the sweep particle; Java's knockback sources; axes disabling shields; armor equip sounds; loaded crossbow icons | [R3](verification/2026-11-29-v1.0-r2-r3-combat.md) | Merged |
| R4. Building blocks | BLD-01a, BLD-01c, BLD-01d, BLD-03a, BLD-03b, BLD-04d, BLD-04e, BLD-04f, BLD-05a, ENV-02 | fire odds, connections and waterlogging checked against the jar; copper and block sounds; the splash-water hook; cats keeping chests shut | [R4](verification/2026-11-29-v1.0-r2-r4-blocks.md) | Merged |
| R5. Crafting and container screens | BLD-02a, AUT-03, BLD-05b, UX-03c | grid repair and sherd pots (empty allow-list); the crafter; decorated pot sides; the off-hand's swing and bow; controller slot keys | [R5](verification/2026-11-29-v1.0-r2-r5-crafting-screens.md) | Merged |
| R6. Models and art | BLD-05c, UX-01, MOB-06 | 21 block families on Java's baked models; guardian, horse, armadillo, sniffer and camel models | [R6](verification/2026-11-29-v1.0-r2-r6-models-art.md) | Merged |
| R6b (follow-up) | BLD-05c, UX-01, MOB-06 | beds, brewing stand bottles, anvil facings, the saw; signs and the other explicit-UV models; foal markings | [R6b](verification/2026-11-29-v1.0-r2-r6b-models-art.md) | Merged |
| R6c (follow-up) | UX-01, MOB-06 | dripleaf facings; the baby armor mesh | [R6c](verification/2026-11-30-v1.0-r2-r6c-models-art.md) | Merged |
| R7. Overworld terrain and features | GEN-02a, GEN-02b, GEN-02c, GEN-03, GEN-06 | generation 7 ores, disks, springs, geodes, plant placement and icebergs; LAN map images | [R7](verification/2026-11-29-v1.0-r2-r7-terrain.md) | Merged |
| R7b (follow-up) | GEN-02b, GEN-02c, GEN-03, GEN-06 | Java's trees, lush, dripstone and deep-dark features, reefs, bamboo and ice spikes; map tooltips | [R7b](verification/2026-11-29-v1.0-r2-r7b-features.md) | Merged |
| R7c (follow-up) | GEN-02c, GEN-03, GEN-06 | features in Java's per-chunk order; ceiling vines; saplings grow Java's trees; the dappled forest's tint; held map poses | [R7c](verification/2026-11-30-v1.0-r2-r7c-features.md) | Merged |
| R8. Structures I | GEN-05a, GEN-05b, GEN-05c, GEN-05d, GEN-05e | generation 7 pyramids and huts as Java's pieces; village door woods, bed colours and armor stands; ocean ruins and monuments; template priorities | [R8](verification/2026-11-29-v1.0-r2-r8-structures.md) | Merged |
| R8b (follow-up) | GEN-04a, GEN-04b, GEN-04c, GEN-05a, GEN-05b, GEN-05e, GEN-05j | portals for every entity kind; gateway beams; the fuzzy biome zoom; the village start biome; spawner and vault displays; the elder's curse | [R8b](verification/2026-11-29-v1.0-r2-r8b-structures.md) | Merged |
| R8c (follow-up) | GEN-04b, GEN-04c, GEN-05a to GEN-05e, GEN-05j | `beard_box` and `encapsulate`; village patches, residents and panes; the conduit model; the lever puzzle test; silverfish goals | [R8c](verification/2026-11-29-v1.0-r2-r8c-structures.md) | Merged |
| R9. Structures II, Nether, End and portals | GEN-05f, GEN-05g, GEN-05h, GEN-05i, GEN-05j, GEN-04a, GEN-04b, GEN-04c | saved portal cooldowns; trail ruins' `bury`; mansion foundations, allays and infested blocks; fortress chest seeds; city loot | [R9](verification/2026-11-29-v1.0-r2-r9-structures-dimensions.md) | Merged |
| R10. Mob movement and AI | MOB-01a, MOB-01c, MOB-02a, MOB-02b, MOB-02c, MOB-02d | Java's `GoalSelector` with whole goal tables; cramming; boat pushes; structure spawn boxes | [R10](verification/2026-11-29-v1.0-r2-r10-mob-ai.md) | Merged |
| R11. Animals, farming and mounts | MOB-03a, MOB-03b, MOB-03c, MOB-03d, MOB-03e, FOO-01b, FOO-02, FOO-04a, FOO-04b, FOO-04c | the wolf's target selector and leap; farmland trampling; lead sounds; mount effects | [R11](verification/2026-11-29-v1.0-r2-r11-animals-mounts.md) | Merged |
| R11b (follow-up) | MOB-03a, MOB-03b, MOB-03d, FOO-04b | horse, llama and polar bear tables; variant models and sound variants; leads on boats; textured cargo | [R11b](verification/2026-11-29-v1.0-r2-r11b-animals.md) | Merged |
| R11c (follow-up) | MOB-03b, MOB-03d, MOB-03e, FOO-04c | cat, ocelot, rabbit and parrot tables; trader llamas spitting | [R11c](verification/2026-11-29-v1.0-r2-r11c-animals.md) | Merged |
| R11d (follow-up) | MOB-03e, FOO-01b, FOO-04c | bees' goal table and `SnifferAi`; hive rules; camel details | [R11d](verification/2026-11-30-v1.0-r2-r11d-bees-sniffer.md) | Merged |
| R11e (follow-up) | MOB-03b | fox, turtle, panda, fish and squid tables | [R11e](verification/2026-11-30-v1.0-r2-r11e-animals.md) | Merged |
| R11f (follow-up) | MOB-03b | parrot flight and shoulder storage; rabbit hops; feline models | [R11f](verification/2026-11-30-v1.0-r2-r11f-animals.md) | Merged |
| R12. Hostile and Nether mobs, the End fight | MOB-04a, MOB-04b, MOB-04c, PRO-05 | fleeing the sun; spider leaps; saved shulker bullets; piglin armor; the dragon's wings | [R12](verification/2026-11-29-v1.0-r2-r12-hostiles-end.md) | Merged |
| R12b (follow-up) | MOB-04a, MOB-04c, PRO-05 | the zombie family's tables; piglin weapon stacks; the dragon's own random | [R12b](verification/2026-11-29-v1.0-r2-r12b-hostile-goals.md) | Merged |
| R12c (follow-up) | MOB-04a, MOB-04b, MOB-04c, PRO-05 | skeleton, creeper, spider and silverfish goal and target tables | [R12c](verification/2026-11-29-v1.0-r2-r12c-hostile-goals.md) | Merged |
| R12d (follow-up) | MOB-04a, MOB-04b, MOB-04c | endermen with carried blocks; slimes, magma cubes, blazes, ghasts; witches' throws | [R12d](verification/2026-11-30-v1.0-r2-r12d-hostile-goals.md) | Merged |
| R12e (follow-up) | MOB-04a, MOB-04c, MOB-05d | drowned and witch tables; cubes in water and lava | [R12e](verification/2026-11-30-v1.0-r2-r12e-hostile-goals.md) | Merged |
| R13. Villagers, raids and loot | MOB-05a, MOB-05b, MOB-05c, MOB-05d, FOO-03 | trade and fishing random sequences; `AcquirePoi`; game-time schedules; golem placement; the trader's home | [R13](verification/2026-11-29-v1.0-r2-r13-villagers-loot.md) | Merged |
| R13b (follow-up) | MOB-05a, MOB-05d, MOB-04a | offers drawn at `getOffers`; bell and other-dimension tickets; raid heroes and raider goals; captains' banners | [R13b](verification/2026-11-30-v1.0-r2-r13b-villagers-raids.md) | Merged |
| R14. Progression | PRO-01, PRO-02, PRO-03, PRO-04, PRO-06, PRO-07 | splash water; mobs' Soul Speed and Frost Walker; the beacon screen and beam; a progression save test | [R14](verification/2026-11-29-v1.0-r2-r14-progression.md) | Merged |
| R15. Environment and redstone | ENV-01a, ENV-01b, ENV-03, ENV-05, AUT-01a, AUT-01b, AUT-02, AUT-04a, AUT-04b, AUT-04c, AUT-05 | bubble column sounds and boat wobble; `/weather`; falling anvils; stored repeater locks; workstation sounds; controller lecterns | [R15](verification/2026-11-29-v1.0-r2-r15-environment-redstone.md) | Merged |
| R15b (follow-up) | ENV-01a, ENV-01b, ENV-03, ENV-05, AUT-01b, AUT-03, AUT-04a, AUT-04b, AUT-04c | Java's lightmap texels; carts and projectiles in columns; `destroyBlock` events; orb merging | [R15b](verification/2026-11-29-v1.0-r2-r15b-environment-redstone.md) | Merged |
| R15c (follow-up) | AUT-01a, AUT-01b, AUT-02, AUT-04c, ENV-01a, ENV-01b, ENV-03, ENV-05 | Java's update order and burnout; piston arms; loom and map banners; the End's clock | [R15c](verification/2026-11-30-v1.0-r2-r15c-redstone.md) | Merged |
| R15d (follow-up) | AUT-01a, AUT-01b, AUT-02, AUT-04c, ENV-01b, ENV-05 | tripwire `calculateState`; the lectern's book; listener timing; switching vehicles | [R15d](verification/2026-11-30-v1.0-r2-r15d-redstone.md) | Merged |
| R16. Sound and captions | UX-02, UX-03d | Java's step and swim sounds; stand-ins as their own events; block ambience; Notification Time | [R16](verification/2026-11-29-v1.0-r2-r16-sound.md) | Merged |
| R16b (follow-up) | UX-02, UX-03d | wolf and cat sound variants; the pufferfish's puff; falling-leaf sprites (823 subtitles) | [R16b](verification/2026-11-29-v1.0-r2-r16b-sound.md) | Merged |
| R16c (follow-up) | UX-02, UX-03d | redstone, block and mob action sounds (967 of 977 subtitles) | [R16c](verification/2026-11-30-v1.0-r2-r16c-sound.md) | Merged |
| R17. Screens, options, installers and saves | UX-03a, UX-03b, UX-03e, UX-03f, UX-03g, UX-04a, UX-04b, UX-05a, UX-05b | Optimize World; the panorama blur; Windows rollback; options failure prompts; a Nether and End save fixture | [R17](verification/2026-11-29-v1.0-r2-r17-screens-saves.md) | Merged |
| R17b (follow-up) | UX-03a, UX-03b, UX-03f, UX-03g, UX-05a | toasts; Skin Customization and sound Device; sRGB UI blending; cartography, book and sign screens; Command-Q | [R17b](verification/2026-11-29-v1.0-r2-r17b-options-screens.md) | Merged |
| R17c (follow-up) | UX-03b, UX-03g | Main Hand; the merchant screen; World Options' game mode and rules | [R17c](verification/2026-11-29-v1.0-r2-r17c-screens-options.md) | Merged |
| R17d (follow-up) | UX-03b, UX-05b | Allow Cheats per world; default game mode; permission levels | [R17d](verification/2026-11-30-v1.0-r2-r17d-commands.md) | Merged |
| R18. Engine: sound instances and inhabited time | UX-02, MOB-03e, FOO-01b, FOO-04b, FOO-04c, PLY-03d, PLY-05c, PRO-05 | Java's looping sound instances; chunk inhabited time; stingers and arrows drawn on players | [R18](verification/2026-11-30-v1.0-r2-r18-engine.md) | Merged |

Every track and follow-up is merged into `t3/prep-release-1-0`; this
section and the [inventory](requirements.md) were refreshed on 2026-11-30
from the integration head `b138a314` (all 42 records merged). Follow-ups
took over the remaining items of earlier tracks for the same rows, so the
inventory names only what is still open. The round moved no row to
Verified: 42 rows have nothing open and wait only for the owner's play,
62 still name items (each with its record), and BLD-05c moved from
Partial to Implemented, unverified.

**Owner, 2026-11-30: 1.0 ships with the 62 rows as known gaps.** The gap
rounds stop; the rows' remaining items, and the decisions below, are
post-1.0 work ([requirements](requirements.md)). The owner approved the
round's looks the same day.

**Decisions moved after 1.0** (raised by the round's records; none is an
approved exception):

1. **Decoration randomness inside the original templates**: porting
   Java's per-chunk decoration draws onto FE-02's templates changes which
   numbers are used but can't reproduce Java's blocks; covered by FE-01 and
   FE-02, or ported with Java's templates? Includes bastion chest
   randomness and stronghold and mineshaft interiors (GEN-04a, GEN-05c,
   GEN-05f, GEN-05g; [R8b](verification/2026-11-29-v1.0-r2-r8b-structures.md#for-the-owner-decoration-randomness-inside-original-templates),
   [R9](verification/2026-11-29-v1.0-r2-r9-structures-dimensions.md#remaining-differences)).
2. **The jigsaw and village random sequences**, the same question for
   assembly: Java's draws reproduce its layouts only over Java's connector
   positions (GEN-05a, GEN-05b, GEN-05j; [R8c](verification/2026-11-29-v1.0-r2-r8c-structures.md#for-the-owner-with-decoration-randomness)).
3. **Igloo bed facing**: needs 96 bed states reserved (GEN-05d;
   [R8c](verification/2026-11-29-v1.0-r2-r8c-structures.md)).
4. **Snowy podzol and mycelium states**: an enderman putting either under
   snow places the plain block; adding the states is block and model work
   ([R12e](verification/2026-11-30-v1.0-r2-r12e-hostile-goals.md#remaining-differences)).
5. **Wire and tripwire stored connections**: Java's 1,296 wire and 128
   tripwire states are beyond every reservation, so connections stay
   derived (AUT-01a; [R15c](verification/2026-11-30-v1.0-r2-r15c-redstone.md#remaining-differences),
   [R15d](verification/2026-11-30-v1.0-r2-r15d-redstone.md#remaining-differences)).
6. **The piston reload rule**: Java's `progressO` reload repeats a moving
   block's last step, which breaks AUT-06's tick-exact resume tests; follow
   Java and change the corpus, or keep the exact resume (AUT-02;
   [R15c](verification/2026-11-30-v1.0-r2-r15c-redstone.md#remaining-differences),
   [R15d](verification/2026-11-30-v1.0-r2-r15d-redstone.md#remaining-differences)).
7. **Block effects along pushes** (`applyEffectsFromBlocks` on a pushed
   body's path): needs a movement list on every entity kind (AUT-02;
   [R15d](verification/2026-11-30-v1.0-r2-r15d-redstone.md#remaining-differences)).
8. **Smooth-lighting quad size**: Java's quarter light levels at corners
   need a fourth quad word (16-byte quads, a third more vertex memory) and
   a meshing benchmark (ENV-05; [R15d](verification/2026-11-30-v1.0-r2-r15d-redstone.md#remaining-differences)).
9. **32 × 32 sign art**: 78 more block texture layers or a 32 × 32 array
   page (UX-01; [R6c](verification/2026-11-30-v1.0-r2-r6c-models-art.md#remaining-differences)).
   The same layer budget holds the conduit wind's 22 frames (264 layers,
   GEN-05e; [R8c](verification/2026-11-29-v1.0-r2-r8c-structures.md)),
   per-potion tipped arrow and lingering icons (PRO-02;
   [R14](verification/2026-11-29-v1.0-r2-r14-progression.md#remaining-differences))
   and the tripwire's attached and detached textures (FOO-04b;
   [R11b](verification/2026-11-29-v1.0-r2-r11b-animals.md#remaining-differences)).
10. **Vines on several faces**: vine states for the face combinations and
    Java's spreading (UX-01, GEN-02c; [R6b](verification/2026-11-29-v1.0-r2-r6b-models-art.md#remaining-differences),
    [R6c](verification/2026-11-30-v1.0-r2-r6c-models-art.md#remaining-differences),
    [R7c](verification/2026-11-30-v1.0-r2-r7c-features.md#remaining-differences)).
11. **A textured mob renderer** for the details Java paints as textures
    (nautilus cut-outs, profession clothes; MOB-06;
    [R6b](verification/2026-11-29-v1.0-r2-r6b-models-art.md#remaining-differences),
    [R6c](verification/2026-11-30-v1.0-r2-r6c-models-art.md#remaining-differences)).
12. **Biome Blend**: needs each biome's Java colours, a per-block tint in
    the chunk mesh and the shader (UX-03b; [R17b](verification/2026-11-29-v1.0-r2-r17b-options-screens.md#remaining-differences),
    [R17c](verification/2026-11-29-v1.0-r2-r17c-screens-options.md#remaining-differences)).
    With it, UX-03b's other options left out, each with its reason:
    Directional Audio (HRTF), Web Links and Prompt on Links, Cape,
    Language, Resource Packs, Monochrome Logo and Restrictions: work or
    exceptions.
13. **Allow Commands on old worlds**: worlds saved before R17d open with
    commands on (Java's default for a new Survival world is off); confirm
    (UX-03b, UX-05b; [R17d](verification/2026-11-30-v1.0-r2-r17d-commands.md)).
14. **Open to LAN and Force Game Mode**: Java 26.3 puts LAN, the port,
    Command Access and Force Game Mode in World Options' Multiplayer
    section; the game keeps its Open to LAN screen, and Force Game Mode is
    always on (UX-03b; [R17d](verification/2026-11-30-v1.0-r2-r17d-commands.md#remaining-differences)).
15. **The POI insertion order**: matching Java's ties between POIs in one
    hash bucket needs a saved per-section POI order, a save-format change
    (MOB-05a; [R13b](verification/2026-11-30-v1.0-r2-r13b-villagers-raids.md#remaining-differences)).
16. **The tick hot spot and the desktop harness**: the soak's slow ticks
    at seed 12345 don't reproduce in the tick bench; the next step is a
    `perf` run of the soak's third leg (about an hour on Boat). A headless
    desktop-adapter harness means splitting `Game` from its renderer
    (PLY-01b, PLY-01c; [R1](verification/2026-11-29-v1.0-r2-r1-movement.md#the-hot-spot)).
17. **Loaded chunks' state and scheduling in the level file** (region
    storage's open decisions 1 and 2, left by Track 3b; PLY-01b;
    [R1](verification/2026-11-29-v1.0-r2-r1-movement.md#remaining-differences)).
18. **Can't-match items** to accept as recorded: Java's clock-seeded level
    random (ENV-03, AUT-04a), identity-hashed orders (AUT-04a, AUT-04b;
    [R15b](verification/2026-11-29-v1.0-r2-r15b-environment-redstone.md))
    and the dragon's unseeded random (PRO-05;
    [R12b](verification/2026-11-29-v1.0-r2-r12b-hostile-goals.md#remaining-differences)).
19. **The heart art** is original, a licence matter (PLY-03a;
    [R2](verification/2026-11-29-v1.0-r2-r2-damage-rules.md#remaining-differences)).
20. **Rows with no Java counterpart** (PLY-04b, UX-04a, UX-04b) rest on
    their own records and checks: the integrator's reading, for the owner
    to overrule ([R2](verification/2026-11-29-v1.0-r2-r2-damage-rules.md),
    [R17](verification/2026-11-29-v1.0-r2-r17-screens-saves.md)).

**Captures (approved by the owner, 2026-11-30).** Rendered on Boat with software
Vulkan (appearance only). Each record's Captures section has the
before/after pairs, what to look for and the command that made them. Only
three tracks' worktrees still exist on this machine (checked
2026-11-30); the others were removed after merging, so their captures are
gone and their records' commands render them again.

- On disk:
  - R2 hearts and Glowing, before and after:
    `/home/pi/.t3/worktrees/VoxelCraft/t3-39cf9f58-449a4b13704a6af3/target/captures/r2-before/`
    and `…/r2-after-1/` (`hearts-hardcore-poison.png`,
    `hearts-wither.png`, `glow.png`).
  - R7c dappled forest, dark forest, sulfur caves, lush cave and four
    held maps, before and after:
    `/home/pi/.t3/worktrees/VoxelCraft/t3-add7cf57-31664c26251c8a4b/target/captures/r7c-before/`
    and `…/r7c-after/`.
  - R11f felines and shoulder parrots:
    `/home/pi/.t3/worktrees/VoxelCraft/t3-94699e53-a6decb1950e431c4/target/captures/r11f-before/r11f-felines.png`,
    `…/r11f-after/r11f-felines.png` and
    `…/r11f-after-shoulders/r11f-shoulder-parrots.png`.
- Removed with their worktrees (paths as recorded):
  - R6 block families and mobs:
    `/home/pi/.t3/worktrees/VoxelCraft/t3-edcba851-32ad7434d28502d5/target/captures/r6-before/`
    and `…/r6-after/`.
  - R6b beds, anvils, signs and explicit-UV models:
    `/home/pi/.t3/worktrees/VoxelCraft/t3-0a5fd5fd-f22fb7225a3a2062/target/captures/r6b-before/`
    and `…/r6b-after/`.
  - R6c dripleaves and baby armor:
    `/home/pi/.t3/worktrees/VoxelCraft/t3-0bcc26e0-e098d47c071e61fc/target/captures/r6c-before/`,
    `…/r6c-before-armor/` and `…/r6c-after/`.
  - R8b vault and spawner displays:
    `/home/pi/.t3/worktrees/VoxelCraft/t3-51eefc88-44ec946b1554561a/target/captures-r8b/before/`
    and `…/after/`.
  - R8c conduit, gateway beam, village flower patch and ancient city:
    `/home/pi/.t3/worktrees/VoxelCraft/t3-2e2b0f9b-f6f0bdab7800490c/target/captures-r8c/`
    (`before/`, `before2/`, `after/`, `after2/`, `after4/`).
  - R12d endermen carrying blocks:
    `/home/pi/.t3/worktrees/VoxelCraft/t3-959c7769-765f5e25dcd52228/target/captures/r12d/enderman-carried-blocks.png`.
  - R13b raid captains' banners:
    `/home/pi/.t3/worktrees/VoxelCraft/t3-ca4f5008-0ece39a2bf675b0f/target/captures/dafada3510a2/raid-captain-banners.png`.
  - R14 beacon screen and vault:
    `/home/pi/.t3/worktrees/VoxelCraft/t3-b711d75b-0b9e4b9a80e13152/target/captures/r14-before/`
    and `…/r14-after/`.
  - R15d lectern books:
    `/home/pi/.t3/worktrees/VoxelCraft/t3-93b39cd7-0975504ec7320792/target/captures/r15d/before/`
    and `…/after/`.
  - R17 world list, Create New World and workstation lists:
    `/home/pi/.t3/worktrees/VoxelCraft/t3-9b48989f-6dcf9cf4afd0c892/target/captures/r17-before/`
    and `…/r17-after/`.
  - R17b screens, skin settings and cartography:
    `/home/pi/.t3/worktrees/VoxelCraft/t3-84b0245e-fe7a29e535b93ae3/target/captures/r17b-before/`,
    `…/r17b-after/`, `…/r17b-after-extra/` and `…/r17b-before-extra/`.
  - R17c merchant screen, book, sign editor and left hand:
    `/home/pi/.t3/worktrees/VoxelCraft/t3-434fe352-550976ed9039d5e3/target/captures/r17c-before/`,
    `…/r17c-after/` and `…/r17c-after-hand/`.
  - R17d Create New World and World Options:
    `/home/pi/.t3/worktrees/VoxelCraft/t3-842790e0-dd6917d22b469f4d/target/captures/r17d-before/`
    and `…/r17d-after/`.
  - Recorded relative to their own worktrees, also removed: R3 crossbow
    icons and sweep (`target/r3-captures/crossbows_and_sweep.png`), R4
    fences (`target/captures/r4/`), R5 decorated pots
    (`target/captures/r5/`), R7 terrain (`target/captures/r7-before/`,
    `r7-after/`), R7b features (`target/captures/r7b-before/`,
    `r7b-after/`), R8 structures (`target/captures/r8/`), R10 swamp hut
    (`target/r10/captures/`), R11b cargo carts and farm animals
    (`target/r11b/captures/`), R11c cats (`target/r11c/captures/`), R12c
    piglin weapons (`target/captures/r12c/`), R15 boat over a bubble column
    (`target/captures/r15/`), R15b light in the Nether and End
    (`target/captures/r15b/`), R16b falling leaves
    (`target/r16b-captures/`).
- No capture; seen only in play: R1's sleeping, Riptide and spear poses;
  R9's buried trail ruins and mansion foundations; R11's and R13's
  particles; R11d's nectar, sniffer spray and camel ears; R15b's End
  flash and burning armor stands; the drawn bow and crossbow poses (R5).

<a id="v11-plan-2026-12-01"></a>

**v1.1 plan: known gaps, round 1 (owner, 2026-12-01).** `1.0` was a draft
when this work started and went public on December 2 UTC. The owner approved
a seven-track build that closes the known-gap items of the 62 rows that
need no owner decision, each against the Java 26.3 jar with tests and
save/reload evidence where state is saved, and approved decision 9 of the
list above: a second texture page for 32 × 32 art rather than 78 more
16 × 16 layers. The other decisions stay open. Each track works in its own
worktree and Boat sandbox, allocates IDs only from its row of the
[v1.1 reservations](architecture.md#v11-track-reservations), updates the
rows it touches in the [inventory](requirements.md) with a dated
2026-12-01 entry and writes a record under `docs/verification/`. The
integrator merges them into one pull request.

1. **Saves and menus:** Optimize World's Cancel waits for the worker
   ([#129](https://github.com/BrendanH18/VoxelCraft/issues/129)); a CLI
   agent's respawn waits for unloaded neighbours (PLY-03c); banner marker
   names on maps and a `has_book` lectern without a book (AUT-04c).
2. **Movement and entity collision:** entity collision shapes for walking
   mobs (MOB-02a, MOB-02c) and the boat's water-landing snap (FOO-04a);
   swept `checkInsideBlocks`, the flight toggle while riding (PLY-02a);
   Java's accumulated `fallDistance`, honey for every entity, powder snow
   generation (PLY-02c).
3. **Combat and effects:** `item.crossbow.hit` (PLY-05c); Breach against
   players, a charging spear against LAN players (PLY-05d); trims on
   spawned armor, slime size 3 (PRO-07); cloud dose order and custom
   effect colours on LAN (PRO-02); mob Levitation, invisible glowing
   outlines (PLY-03b); `angerNearbyBees` (FOO-01b).
4. **Mobs and animals:** goat milking, the killer bunny (MOB-03a); a fox's
   chorus teleport, the sniffer egg's specks (MOB-03e); shears stop kelp
   and vine tips (FOO-02); the remaining kinds on Java's `GoalSelector`
   (MOB-02d); the allay's travel (MOB-02b).
5. **Blocks, storage and heads:** shulker box shape, pushes, `canOpen`,
   names, locks and loot tables, container locks, skull `powered` states
   and note block sounds (BLD-05a); named beacons and heads, worn heads
   (PRO-06); copper doors in pathing and lightning-cleaning particles
   (BLD-01c); the decorated pot recipe hint (BLD-02a); `can_place_on`
   (ENV-01b).
6. **Redstone and generation leftovers:** hoppers against moving blocks
   and pushes into unloaded chunks (AUT-02); the crafter's edge tick
   (AUT-03); `projectile_land` on an entity hit (AUT-01b); cave features
   see their chunk's ores (GEN-02c); the swamp hut's ground average
   (MOB-01c); End city shulkers placed with generation (GEN-05h).
7. **Texture budget:** the 32 × 32 page with sign art (UX-01), the conduit
   wind's 22 frames (GEN-05e), per-potion tipped arrow and lingering icons
   (PRO-02), the tripwire's attached and detached textures (FOO-04b) and
   bow pulling sprites (UX-03c).

**v1.1 integration (2026-12-02).** All seven tracks merged in the order
1, 7, 2, 3, 6, 4, 5 and were checked together on Boat; CI runs the full
suite on the pull request. Their records:
[Track 1](verification/2026-12-01-v1.1-track-01-saves-menus.md),
[Track 2](verification/2026-12-01-v1.1-track-2-movement-collision.md),
[Track 3](verification/2026-12-01-v1.1-combat-effects.md),
[Track 4](verification/2026-12-01-v1.1-mobs-animals.md),
[Track 5](verification/2026-12-01-v1.1-blocks-storage-heads.md),
[Track 6](verification/2026-12-01-v1.1-redstone-generation.md) and
[Track 7](verification/2026-12-01-v1.1-texture-budget.md).

- **Generation 8.** Powder snow in groves and snowy slopes (Track 2) and
  cave features that read their chunk's ores (Track 6) change generated
  blocks, so both are generation 8, the generation new worlds use.
  Generations 5 to 7 keep their pinned output. Generation 8's groves grow
  their trees, which generation 7's never did, because Java's grove trees
  need the snow-block top generation 8 lays.
- **LAN protocol 9.** Map markers carry banner names, arrows their effect
  colours and particles the egg crack, so v1.1 builds refuse 1.0 peers
  while both are versioned 1.0.0 ([LAN](lan.md)).
- **Closed rows.** PLY-02a, PLY-05c, PLY-05d, BLD-02a, GEN-02c, GEN-05h,
  FOO-04a and PRO-02 have nothing open, and UX-03a's
  [#129](https://github.com/BrendanH18/VoxelCraft/issues/129) is fixed. The
  other rows the tracks touched list what remains and why: most of
  MOB-02d's selectors (14 kinds), kelp and cave vine ages (block states),
  `container_loot`, worn heads on more models, and the items found on the
  way (controller and LAN respawn waits, explosions angering bees, the
  bee's 0.98 flight scale, lecterns with books as job sites).
- **Review fixes** (GPT Sol, round 1): honey resets the fall of mobs with
  their own trackers (mounts, wolves, frogs, pandas); generation 8's
  groves keep their snow on steep faces, as Java's grove rule has no steep
  rule; a sticky piston's pull loads an unloaded target chunk as its push
  does; an Adventure rocket launches only from a block its `can_place_on`
  names. Declined: counting the landing tick's descent is Java 26.3's
  `Entity.checkFallDamage` (it subtracts the move's `y` before the
  `onGround` check), so it stays.
- **The LAN headless host** keeps its combined dispenser and hopper pass,
  as it already ticks moving pistons in the world step; the desktop game
  and its background levels take Java's order (Track 6).
- **Looks for the owner.** The 32 × 32 sign art, the conduit wind's
  frames, the potion icons and bow sprites (Track 7), named map markers
  (Track 1), rabbit coats and the killer bunny (Track 4), worn and placed
  heads (Track 5), and trims and outlines (Track 3); each record lists its
  captures. Nothing was played on the reference Mac.

<a id="v12-plan-2026-12-02"></a>

**v1.2 plan: known gaps, round 2 (owner, 2026-12-02).** v1.1 waits for
the owner's play, so v1.2 is built alongside it (§7). The owner approved a
build that closes the known-gap items the v1.1 round left that need no
owner decision, and turned four of the open decisions above into work:
**block-state additions** (decisions 3, 4 and 10, with kelp and cave vine
ages), **Biome Blend** (decision 12), **a textured mob renderer**
(decision 11) and **quarter-level smooth lighting** (decision 8).
Biome Blend and the quarter light levels both change the chunk mesh's quad
format, so one track takes both. Decisions 1, 2, 5, 6, 7 and 13 to 20
stay open. Each track works in its own worktree and Boat sandbox, checks
its items against the Java 26.3 jar with tests and save/reload evidence
where state is saved, allocates IDs only from its row of the
[v1.2 reservations](architecture.md#v12-track-reservations), updates the
rows it touches in the [inventory](requirements.md) with a dated
2026-12-02 entry and writes a record under `docs/verification/`. A track
whose change alters generated blocks gates it on generation 9 (new
worlds), leaving generations 5 to 8 pinned; the integrator bumps the LAN
protocol once if any track changes what crosses the wire. The integrator
merges them into one pull request.

1. **Illager AI:** vindicators, pillagers, evokers, illusioners, ravagers
   and the wandering trader on Java's `GoalSelector` with their target
   selectors (MOB-02d).
2. **Other mob AI:** iron golems, guardians, vexes, the wither, shulkers,
   phantoms, happy ghasts and sulfur cubes on `GoalSelector` (MOB-02d);
   the breeze's idle stroll (PRO-07).
3. **Ground movement:** walkers move by Java's `MoveControl` and `travel`
   rather than the game's continuous ground movement (MOB-02a, MOB-02c,
   PLY-05a); the bee's 0.98 flight input scale checked against Java
   (MOB-02b).
4. **Collisions and physics:** items, orbs, primed TNT, falling blocks and
   armor stands against boats, shulkers and still happy ghasts, minecarts
   against pushable entities, falling blocks and projectiles on honey
   (PLY-02c); the falling block's 600-tick limit and crossing tick
   (GEN-04c); the fox's chorus teleport height and collisions (MOB-03e);
   the heavy core's fluid washing and a trident hitting its thrower
   (PRO-07).
5. **LAN, controller and respawn:** controller seats' and LAN guests'
   respawn waits (PLY-03c); the lock message (BLD-05a), sherd sides
   (BLD-05b), the minecart inside sound (FOO-04b), riding and elytra loops
   (UX-02) and the drag preview (UX-03c) on LAN guests; the chorus fruit
   sound at the landing point (UX-02).
6. **Blocks, storage and villages:** `container_loot` and the open
   shulker box's outline and support shape (BLD-05a); word-split sign
   lines (BLD-01a); the wall torch's outline and tilt and the lone bars
   model (BLD-01c); bells' ceiling and wall attachments (BLD-05c); the
   active conduit's shell (GEN-05e); every lectern state as the librarian
   POI (MOB-05a); explosions anger a hive's bees (FOO-01b); shears take
   gear off mounts (FOO-04c); worn heads on the remaining models and
   skulls leaving the world (PRO-06); the loom result's framing (AUT-04c);
   the decorated pot's wobble (BLD-05b).
7. **Sounds, particles, poses and rules:** UX-02's list (attack sound
   timing, the dragon's hurt cry, illusioner images, squid ink, splashes
   for every mob, the spawn egg dispenser event, the sound instance cap);
   the heavy core's sounds and Wind Burst particles, Java's trident pose
   (PRO-07); the third-person off-hand swing and bow pose and `itemUsed`'s
   dip (UX-03c); the held map's sleeve layer (GEN-06); the partial rules
   `max_entity_cramming`, `mob_griefing` and `show_death_messages`
   (PLY-03d).
8. **Block states (decisions 3, 4, 10):** vines on every face combination
   with Java's spreading and the `spread_vines` rule (UX-01, GEN-02c,
   PLY-03d); kelp and cave vine ages so shears stop their tips (FOO-02);
   igloo beds facing as Java's (GEN-05d); snowy podzol and mycelium
   (MOB-04 enderman placement).
9. **Chunk mesh: Biome Blend and quarter light (decisions 8, 12):** each
   biome's Java grass, foliage and water colours blended per block over
   the Biome Blend radius, with the option (UX-03b) and Java's leaf tint
   (UX-02); smooth lighting at Java's quarter light levels in a 16-byte
   quad (ENV-05), with the headless meshing benchmark before and after.
10. **Textured mob renderer (decision 11):** the details Java paints as
    textures drawn as textures, starting with the nautilus cut-outs and
    villager profession clothes (MOB-06), and rabbit coat markings
    (MOB-03a).

**v1.2 integration (2026-12-02).** All ten tracks merged in the order 5,
6, 4, 1, 3, 2, 10, 7, 2c, 2b, 8, 9 and were checked together on Boat; CI
runs the full suite on the pull request. Track 2 moved only the iron golem
(and the breeze's stroll), so two follow-ups took the other kinds from the
integration head: Track 2b the guardians, shulker, vex and wither, Track 2c
the phantom, happy ghast and sulfur cube. Their records:
[Track 1](verification/2026-12-02-v1.2-track-01-illager-ai.md),
[Track 2](verification/2026-12-02-v1.2-track-02-mob-ai.md),
[Track 2b](verification/2026-12-02-v1.2-track-02b-mob-ai.md),
[Track 2c](verification/2026-12-02-v1.2-track-02c-mob-ai.md),
[Track 3](verification/2026-12-02-v1.2-track-03-ground-movement.md),
[Track 4](verification/2026-12-02-v1.2-track-04-collisions-physics.md),
[Track 5](verification/2026-12-02-v1.2-track-05-lan-respawn.md),
[Track 6](verification/2026-12-02-v1.2-track-06-blocks-storage-villages.md),
[Track 7](verification/2026-12-02-v1.2-track-07-sounds-poses-rules.md),
[Track 8](verification/2026-12-02-v1.2-track-08-block-states.md),
[Track 9](verification/2026-12-02-v1.2-track-09-biome-blend-light.md) and
[Track 10](verification/2026-12-02-v1.2-track-10-textured-mobs.md).

- **Every `MOB-02d` kind is on the shared `GoalSelector`.** The illagers,
  ravager and wandering trader (Track 1), the iron golem (Track 2), the
  guardians, shulker, vex and wither (Track 2b) and the phantom, happy
  ghast and sulfur cube (Track 2c) run Java's tables; the row keeps each
  record's smaller differences. Walkers move by Java's `MoveControl` and
  `travel`, matching eight server traces tick for tick (Track 3; the
  `entities` tick bench's mob phase about 14% cheaper).
- **Generation 9.** Track 8's kelp and cave vine ages, vines on leaves,
  the igloo bed's facing and snow-covered podzol and mycelium are
  generation 9, the generation new worlds use. Generations 5 to 8 keep
  their pinned output.
- **LAN protocol 10.** The overlay message and pot sides (Track 5), the
  teleport, ink and gust particles (Tracks 5 and 7) and the new block
  states (Tracks 6 and 8) cross the wire, so v1.2 builds refuse v1.1 peers
  ([LAN](lan.md)).
- **The chunk mesh (Track 9).** Quads are 16 bytes for the quarter light
  levels and the biome tint palette. Meshing is about 24% slower per chunk
  (0.845 to 1.052 ms median) and a chunk takes about 40% more GPU memory
  (44,219 to 62,117 bytes) in `--bench --rd 4`, the cost decision 8
  named; the owner's play is its performance evidence.
- **Integration fixes.** The two tracks' model-table rows (Track 6's wall
  torches, Track 8's vines) were regenerated together from the merged
  extractor on the jar; two look-table tests drive the per-kind table
  directly now that no kind on it remains a six-block looker; the evoker
  casting test checks only the time before its vexes push it, since
  Java's `travel` carries the push on.
- **Closed rows.** BLD-01a, BLD-01c, GEN-05d, GEN-05e, MOB-03e, AUT-04c,
  UX-01, PLY-03c and FOO-04b have nothing open in their scope, so 45 of the
  54 known-gap rows still name items. Found on the way and recorded in the
  rows: a broken hive releasing bees for every blast (FOO-01b), models
  with their own left-hand displays (UX-03c), and the immediate respawn of
  seats and guests (Track 5's record).
- **Looks for the owner.** Biome colours and Biome Blend, quarter-level
  smooth lighting (Track 9); textured nautiluses, villagers, zombie
  villagers and rabbits (Track 10); vines on several faces, beds and snowy
  podzol and mycelium (Track 8); tilted wall torches and hung bells (Track
  6); arms, sleeves and the illusioner's images (Track 7). Each record
  lists its captures. Nothing was played on the reference Mac.

<a id="v13-plan-2026-12-02"></a>

**v1.3 plan: known gaps, round 3 (owner, 2026-12-02).** The owner approved a
four-track build closing the remaining concrete single-player parity and
visual-polish gaps from the 45 open rows. Each track works in its own
isolated worktree and Boat sandbox, checks its items against Java 26.3 with
tests and save/reload evidence where state is saved, allocates IDs only from
its row of the [v1.3 reservations](architecture.md#v13-track-reservations),
updates the rows it touches in the [inventory](requirements.md) with a dated
2026-12-02 entry and writes a record under `docs/verification/`. The
integrator bumps the LAN protocol once if any track changes what crosses the
wire and merges all four tracks into one pull request.

1. **Textured mobs round 2 & worn heads** (`MOB-06`, `MOB-03a`, `PRO-06`):
   move villager children, zombie villager cubs, baby rabbits/kits, baby
   nautiluses and wandering traders onto the textured mob renderer; add 3D
   stand-off headwear; add worn heads on baby mobs, copper golems and sulfur
   cubes; close remaining killer bunny / rabbit variant details.
2. **Mob fluid/flying movement & AI edge cases** (`MOB-02a`, `MOB-02b`,
   `MOB-02c`, `MOB-02d`, `PLY-05a`, `MOB-05c`, `MOB-05d`): Java fluid
   movement (`travelInFluid`) for walking mobs and mobs knocked into
   water/lava, strider water & steered movement, bee/allay vertical steering,
   and remaining wandering trader, raider, phantom, happy ghast and sulfur
   cube AI differences.
3. **Poses, left-hand models, particles & LAN/block polish** (`UX-03c`,
   `UX-02`, `PRO-07`, `BLD-05b`, `BLD-05c`, `FOO-01b`, `PLY-03d`): distinct
   left-hand item display transforms, off-hand spear third-person charge,
   off-hand trident first-person charge, eating/drinking hand dip, breeze
   `SLIDING` pose; draw illusioner decoy images and squid ink particles,
   water splash particles for all mobs, LAN guest pot wobble and off-hand
   swing/aim, pet death messages to non-host owners; bell body box `y 4–13`,
   lowered fence-gate outline in walls, and beehive blast-type filter on
   broken hives.
4. **Smooth-light blending, colour-family art & dispensing** (`ENV-05`,
   `BLD-01d`, `AUT-03`, `PLY-03a`): partial-face smooth-lighting weighted
   blend (sixteenths of a level); cushion lighting, straw bed strands, banner
   pattern art and patterned item sprites; remaining dispenser/dropper parity
   differences (`AUT-03`); combat statistics (`damage_resisted`, shield,
   dealt-damage).

**v1.3 integration (2026-12-03).** All four tracks merged cleanly onto
`t3/v1.3-known-gaps-round-3` and passed targeted Boat unit/integration tests
and clippy (default and `--no-default-features`); CI runs the full suite on
the pull request. LAN protocol bumped from `10` to `11` for pot wobbles,
off-hand swing/draw, and illusioner offsets; `SnowGolem` `sheared`
persistence was also fixed in `src/entity/villager.rs`. See the
[v1.3 record](verification/2026-12-03-v1.3-known-gaps-round-3.md).

<a id="v14-plan-2026-12-03"></a>

**v1.4 plan: side features (owner, 2026-12-03).** The owner approved taking
up the side features [§1.4](#14-what-can-follow-10) deferred past 1.0, with
commands added to the plan. Building it while v1.1 to v1.3 wait for the
owner's play is an owner exception to the one-waiting-version rule
([§7](#7-feature-completion-and-release-policy)). The owner later approved
shipping it with [1.8](delivery-records.md#published-updates) before playing it.

Shared code, committed before the tracks start: `src/advancement.rs` (Java's
126 advancements and one player's `Progress`, saved) and
`src/session/events.rs` (`PlayerEvent`, `PlayerSession::record` and
`tick_progress`, which every adapter calls once a tick). Each track works in
its own worktree and Boat sandbox, checks its items against Java 26.3 with
tests and save/reload evidence, allocates IDs only from its
[reservation](architecture.md#v14-track-reservations), updates its
[inventory](requirements.md) rows and writes a record under
`docs/verification/`. The integrator bumps the LAN protocol once and merges
the tracks into one pull request.

1. **Statistics** (DEF-01): Java's statistics (`Stats` types and custom
   statistics) counted for every player and saved, and the Statistics screen.
   This track reports the `PlayerEvent`s the enum starts with.
2. **Advancement rules** (DEF-01): the 51 triggers and their predicates,
   experience rewards, the chat announcement and its game rule. This track
   adds the event variants and fields only the triggers need.
3. **Advancement screen and toasts** (DEF-01): the tabbed tree with Java's
   layout, the advancement toast and its sounds, the key binding and the Game
   Menu button, and LAN guests' view of their own progress.
4. **Archaeology** (DEF-02): the nine missing sherds and their pot patterns,
   suspicious sand in desert pyramids and desert wells (new worlds only), and
   the pots and loot that give the other sherds.
5. **Commands** (DEF-03): target selectors in every command that takes
   players or entities, `/execute`, and `/advancement`, `/clone`, `/damage`,
   `/fill`, `/particle`, `/playsound`, `/recipe`, `/tag` and `/title`.
   Scoreboards, teams, boss bars, functions, `/data` and command blocks stay
   deferred.

**Integrated 2026-12-04.** Each track has a record:
[statistics](verification/2026-12-03-v1.4-track-1-statistics.md),
[advancement rules](verification/2026-12-03-v1.4-track-2-advancement-rules.md),
[advancement screen](verification/2026-12-03-v1.4-track-3-advancement-screen.md),
[archaeology](verification/2026-12-03-v1.4-track-4-archaeology.md) and
[commands](verification/2026-12-03-v1.4-track-5-commands.md). The LAN protocol
is 12. Open after the merge: The Whole Pack can't be earned until wolves have
Java's coats; split-screen players after the first have no advancement screen,
toasts or Statistics button; only the host can change dimension by command;
and LAN guests' progress hasn't been tried between two computers.

<a id="v15-plan-2026-12-04"></a>

**v1.5 plan: side features, round 2 (owner, 2026-12-04).** The owner
approved a six-track build that closes what v1.4 left open and takes up
more of the deferred side features, and chose Java 26.4 parity as v1.6,
once 26.4 is released (it was in pre-release on 2026-12-04, planned for
about 2026-12-08). Building it while v1.1 to v1.4 wait for the owner's
play continues the owner's exception to the one-waiting-version rule
([§7](#7-feature-completion-and-release-policy)). Each track works in its
own worktree and Boat sandbox, checks its items against Java 26.3 with
tests and save/reload evidence, allocates IDs only from its
[reservation](architecture.md#v15-track-reservations), updates its
[inventory](requirements.md) rows and writes a record under
`docs/verification/`. The integrator bumps the LAN protocol once and
merges the tracks into one pull request.

1. **Wolf coats**: Java's nine wolf variants (`WolfVariants`: pale, woods,
   ashen, black, chestnut, rusty, spotted, striped, snowy) with their
   biome spawn rules, wild, tame and angry textures and the collar, saved
   and sent to LAN guests, so The Whole Pack can be earned.
2. **Scoreboards and teams** (DEF-03): `/scoreboard` objectives and their
   criteria (the statistic criteria from v1.4 included), the sidebar, list
   and below-name displays, `/trigger`, `/team` with its options, the
   `scores` and `team` selector options, `/execute if|unless score` and
   `/execute store … score`, saved with the world.
3. **NBT paths, data and boss bars** (DEF-03): Java's NBT path language
   over the game's entities, block entities and command storage, `/data`,
   `/execute store` (block, entity, storage and bossbar targets),
   `/summon` with NBT, the `nbt` selector option and `/bossbar` with its
   bars on the HUD, saved with the world.
4. **Command blocks** (DEF-03): impulse, chain and repeating command
   blocks, conditional and always-active modes, the edit screen, redstone,
   the `commandBlockOutput` and `maxCommandChainLength` rules and the
   command block minecart; placed and edited only by operators in
   Creative, as Java's are.
5. **Split-screen and LAN parity for v1.4**: the advancement screen,
   toasts and Statistics button for split-screen players after the first,
   dimension changes by command for LAN guests, and a two-process LAN test
   of guests' advancement progress.
6. **Custom skins** (DEF-04): choosing a 64 × 64 skin image (classic or
   slim arms) in Skin Customization, drawn on the player model in first
   and third person, saved with the options and sent to LAN peers.

Functions, data and resource packs (DEF-05), mod APIs (DEF-06) and
dedicated servers stay deferred.

**Integrated 2026-12-05.** The tracks merged in the order 5, 1, 2, 6, 4,
3, each with a record:
[wolf coats](verification/2026-12-04-v1.5-track-1-wolf-coats.md),
[scoreboards and teams](verification/2026-12-04-v1.5-track-2-scoreboards.md),
[NBT paths, data and boss bars](verification/2026-12-04-v1.5-track-3-nbt-data-bossbar.md),
[command blocks](verification/2026-12-04-v1.5-track-4-command-blocks.md),
[split-screen and LAN](verification/2026-12-04-v1.5-track-5-split-screen-lan.md)
and [custom skins](verification/2026-12-04-v1.5-track-6-custom-skins.md).
Tracks 4 and 6 were finished by a second agent after the first stopped
(an API timeout), from the first's saved work. The integrator routed
Track 2's `/execute store … score` through Track 3's store targets, added
command blocks to Track 3's `/data` block entities, made command blocks wither- and dragon-immune (Java's
`#wither_immune` and `#dragon_immune`), gave `/summon` without
NBT the biome coat of a wolf or rabbit (`SummonCommand.createEntity` runs
`finalizeSpawn` only then), bumped the version to 1.5.0 with release notes
covering v1.1 to v1.5, and bumped the LAN protocol to 13. Open after the
merge: a command that sends any player to another dimension takes the
whole game there, since every player stays in the host's level (Java moves
only the players sent); split-screen players after the first wear the
default skin (the game has no per-player options); mobs hold no scores;
the glowing outline isn't team-coloured; and nothing has been tried
between two computers.

A three-round review of the integrated build (GPT-6.2 Sol) led to these
fixes: `/data` and `/bossbar` need level 2; the older `/summon` path rolls
biome coats too; a guest's command block edit has its own LAN packet
(tag 14) sized for 32,500-character commands; snapshots can shed the
scoreboard, boss bars and edit-screen data, send the edit data once and
leave command block minecarts' commands out; a command block keeps changes
its own command makes to it; and `/clone` copies command blocks. Left as
follow-ups: a scoreboard larger than one LAN frame never reaches guests;
LAN guests don't see the Operator Utilities tab (host-side checks of
guests' creative picks come first); a guest's edit is checked against the
operator flag refreshed each tick; a command block that clones another
over itself writes its run's counts onto the copy; cloning onto an
identical command block doesn't refresh a comparator; and command storage
nested deeper than the SNBT reader allows doesn't reload.

The pull request's bot review (Codex, CodeRabbit) led to these fixes:
`/data` edits keep the item components the stack tag doesn't carry (book
text, bundles, trims, maps) on containers, equipment and dropped items;
wolves read and write their coat as `variant`; effect amplifiers over 127
read back; an empty `scores={}` selects everyone; `execute if data`
completes; a LAN guest hears its edit's "Command set" or permission
reply; command blocks the level file keeps stay with their dimension and
leave the level file when a save is migrated to regions; every saved
score reloads; and three overflows (a slime's `Size`, summed fork
results, hearts at the largest score) and SNBT nested through calls such
as `bool(…)` no longer panic; a swap with a read-only source objective sets
the target and then fails, as Java's `ScoreAccess` does. CI found command blocks off Java's mining
data; they now resist explosions at 3,600,000 and drop nothing. Checked against Java and kept: a wildcard set that clears a typed array
it can't fill, `insert`'s depth check, partial list matches needing as
many items, and `Health` clamped before `Size`. Left as follow-ups:
the stack tag still carries only some components, so a stack `/data`
moves to another slot, changes to another item or replaces with the same
item (a bundle with an empty one) keeps or loses the rest wrongly, spawn
egg variants included; controller players can't open the command block editor, and their HUD
doesn't draw custom boss bars; a world command (`difficulty` in
Hardcore) counts as a success before the game turns it down; `execute
store` through a nested `execute` stores the fork's total; a store or
run record can land on a block entity that replaced the one bound;
cloned Always Active repeating blocks don't start; a conditional chain
block resetting its count doesn't update comparators; detector rails
read 0 from command block minecarts; `/summon lightning_bolt` ignores
NBT; opening the editor drops `§` from a command set by `/data`; adding
an objective resets the statistic baseline of others with its criterion,
and a player leaving or respawning at once can lose a last change or
kill credit; non-finite floats in command storage reload as strings; a
charging spear still pushes teammates when friendly fire is off; a
failed second trip loses the first one's destinations, and a second
host teleport in one run is dropped; a guest's open editor can apply to
the same coordinates after a dimension change; a split-screen player's
Advancements screen can show the first player's progress when their
agent leaves; a left-handed bare arm shows a custom skin's right arm;
sneaking with only an off-hand block still opens the editor; a crash
between saves can give a new command block a removed one's settings;
and the skin chooser hides folder errors, keeps a failed
read when the same file is chosen again, and drops spaces at the ends
of a file name.

<a id="v16-plan-2026-12-06"></a>

**v1.6 plan: data packs and functions (owner, 2026-12-06).** Java 26.4,
planned as v1.6, was still in pre-release on 2026-12-06, so the owner
approved a six-track build of more deferred side features and the v1.5
follow-ups as v1.6, and moved Java 26.4 parity to v1.7. Building it while
v1.1 to v1.5 wait for the owner's play continues the owner's exception to
the one-waiting-version rule ([§7](#7-feature-completion-and-release-policy)).
Each track works in its own worktree and Boat sandbox, checks its items
against Java 26.3 with tests and save/reload evidence, allocates IDs and
LAN tags only from its [reservation](architecture.md#v16-track-reservations),
updates its [inventory](requirements.md) rows and writes a record under
`docs/verification/`. The integrator bumps the version to 1.6.0 and the
LAN protocol once, and merges the tracks into one pull request.

1. **Data packs** (DEF-05, the data half): a world's `datapacks/` folder
   (folders and zips), `pack.mcmeta` and Java 26.3's data pack format, the
   built-in `vanilla` pack, the Data Packs screen on Create World, the
   enabled and disabled lists saved with the world, `/datapack` and
   `/reload`. Packs override and add recipes, loot tables, tags and
   advancements, and carry functions, predicates and item modifiers for
   Tracks 2 and 3. Worldgen files (dimensions, biomes, noise, structures
   and template pools) don't apply: FE-01 and FE-02 keep VoxelCraft's own
   generator and templates, and the record lists them as ignored.
2. **Functions** (DEF-03): `.mcfunction` files, `/function` with macros
   and its `with` sources, `/return` (`run` and `fail` included),
   `/schedule`, the `#minecraft:load` and `#minecraft:tick` function tags,
   the `maxCommandChainLength` and `maxCommandForkCount` budgets,
   `/execute if|unless function`, `/execute on` and `/execute summon`.
3. **Predicates and item modifiers** (DEF-03): Java's loot predicates and
   item modifiers (shared with loot tables where the game has them), the
   `predicate` selector option, `/execute if|unless predicate`, `/item
   replace|modify`, `/loot` and `/random`.
4. **Resource packs** (DEF-05, the resource half): the `resourcepacks/`
   folder (folders and zips), `pack.mcmeta` and Java 26.3's resource pack
   format, the Resource Packs screen in Options with pack order, saved in
   the options, and overrides of block, item, entity and GUI textures,
   sounds, language files and splashes. Block and item model files are in
   if the renderer can take them; otherwise the record lists them as a gap.
5. **v1.5 follow-ups: commands and data**: `/data` keeps every stack
   component (spawn egg variants included); scores held by mobs and other
   entities; the glowing outline in team colours; scoreboards larger than
   one LAN frame; `execute store` through a nested `execute`; the command
   block clone, comparator and Always Active edge cases; detector rails
   reading command block minecarts; `/summon lightning_bolt` with NBT;
   world commands failing before counting as a success; the statistic
   baseline when an objective is added; and command storage floats and
   nesting surviving a reload.
6. **v1.5 follow-ups: controller, split-screen and LAN**: the command block
   editor and custom boss bars for controller players; per-player skins
   for split-screen players; the Operator Utilities tab for LAN guests,
   with host-side checks of their creative picks; the guest editor's
   operator and dimension checks; the skin chooser's error, reread and
   file-name fixes; the left-handed bare arm on custom skins; sneaking
   with an off-hand block; and the split-screen Advancements screen after
   an agent leaves.

Mod and plugin APIs (DEF-06), dedicated servers, and moving one player to
another dimension without the rest stay deferred.

**Integrated 2026-12-06.** The tracks merged in the order 2, 5, 4, 6, 1,
3, each with a record:
[data packs](verification/2026-12-06-v1.6-track-1-data-packs.md),
[functions](verification/2026-12-06-v1.6-track-2-functions.md),
[predicates and item modifiers](verification/2026-12-06-v1.6-track-3-predicates-item-modifiers.md),
[resource packs](verification/2026-12-06-v1.6-track-4-resource-packs.md),
[command and data follow-ups](verification/2026-12-06-v1.6-track-5-command-followups.md)
and [controller, split-screen and LAN follow-ups](verification/2026-12-06-v1.6-track-6-controller-lan-followups.md).
The integrator built the world's function library and its predicate,
item modifier, loot table and slot source registries from the enabled
packs when the world opens and on every `/reload` or `/datapack` change
(which runs `#minecraft:load` again), gave predicates the Overworld clock
and the thunder, counted a command block's successes once where Track 2's
result callbacks and Track 5's flattened `run execute` met, settled on one
`miniz_oxide` (0.9.1) for both pack zip readers, bumped the version to
1.6.0 with release notes covering v1.1 to v1.6, and bumped the LAN
protocol to 14. Open after the merge: pack recipes in the recipe book and
on LAN guests' screens, block, entity and fishing loot and the other
recipe types from packs, advancement rewards other than experience
(`function` included), pack block and item models, animated textures and
music, `execute if items|slots|stopwatch|value`, and the follow-ups each
record lists.

<a id="v17-plan-2026-12-07"></a>

**v1.7 plan: packs and commands, round 4 (owner, 2026-12-07).** Java
26.4 is announced for 2026-12-08, so on 2026-12-07 it was still not a
stable release. The owner approved six tracks that finish the two side
features still Partial, DEF-03 (commands) and DEF-05 (packs), as v1.7,
and moved Java 26.4 parity to v1.8. Building it while v1.1 to v1.6 wait
for the owner's play continues the owner's exception to the
one-waiting-version rule ([§7](#7-feature-completion-and-release-policy)).
Each track works in its own worktree and Boat sandbox, checks its items
against Java 26.3 with tests and save/reload evidence, allocates IDs,
layers and LAN tags only from its
[reservation](architecture.md#v17-track-reservations), updates its
[inventory](requirements.md) rows and writes a record under
`docs/verification/`. The integrator bumps the version to 1.7.0 and the
LAN protocol once, and merges the tracks into one pull request.

1. **Pack recipes and rewards** (DEF-05): pack recipes in the recipe book
   (listing, unlocking, toasts) and on LAN guests' screens; campfire,
   smithing, transmute, dye and imbue recipes from packs, with cooking
   time, experience and result components; advancement rewards (`loot`,
   `recipes`, `function`); pack advancement trees on LAN guests' screens.
2. **Loot and tags from data** (DEF-05): block, entity and fishing loot
   tables read from data, so packs change drops; pack loot tables
   override the built-in ones wherever the game rolls them; tags in block
   and entity behaviour (mining tools, burning, mob targets and the other
   tags 26.3's code reads).
3. **Resource pack models** (DEF-05): a pack's `blockstates/`, `models/`
   and `items/` files reshape blocks and items, baked into the mesher and
   the item renderer; what the renderer can't take is listed as a gap.
4. **Resource pack art, sound and screens** (DEF-05): animated textures
   (`.mcmeta` animation), high-resolution textures on the 32 × 32 page,
   the `grass` and `foliage` colour maps, music and record overrides,
   language files other than `en_us` where the game has text for them;
   search, icons, drag and drop and the pre-apply check on Select Data
   Packs and the Resource Packs screen; Hide Splash Texts.
5. **World commands** (DEF-03): `/worldborder` and the world border
   itself (its wall, warning, damage, movement and save, on every
   dimension with 26.3's scaling), `/tick`, `/forceload`, `/fillbiome`,
   `/place` and `/spreadplayers`.
6. **Entity and chat commands** (DEF-03): `/attribute`, `/ride`,
   `/spectate`, `/tellraw`, `/msg`, `/tell`, `/w`, `/me`, `/teammsg` and
   `/tm`, `/list`, `/stopsound`, `/stopwatch`, `/execute if|unless
   items|slots|stopwatch|value`, `/function` id suggestions, and
   `/waypoint` and `/dialog` where the 26.3 jar has them.

Mod and plugin APIs (DEF-06), dedicated servers, and moving one player to
another dimension without the rest stay deferred.

**Integrated 2026-12-07.** The tracks merged in the order 6, 2, 5, 3, 4,
1, each with a record:
[pack recipes and rewards](verification/2026-12-07-v1.7-track-1-pack-recipes-rewards.md),
[loot and tags](verification/2026-12-07-v1.7-track-2-loot-tags.md),
[resource pack models](verification/2026-12-07-v1.7-track-3-resource-pack-models.md),
[pack art, sound and screens](verification/2026-12-07-v1.7-track-4-pack-art-sound-screens.md),
[world commands](verification/2026-12-07-v1.7-track-5-world-commands.md)
and [entity and chat commands](verification/2026-12-07-v1.7-track-6-entity-chat-commands.md).
The integrator joined Tracks 5 and 6's root commands, Track 2's block
tags and Track 5's biome tags in one extraction, Track 3's pack model
faces and Track 4's animated pack textures (pack-only model textures show
their first frame), moved the world border's texture to layer 5200 so
the block texture array ends at 5201, bumped the version to 1.7.0 with release notes
covering v1.1 to v1.7, and bumped the LAN protocol to 15. Findings that
differ from the plan: Java 26.3 doesn't scale the world border between
dimensions, has no `execute if value`, and has no `/waypoint` or
`/dialog` the game could drive (no locator bar or dialog screen), so those
two aren't built. Open after the merge: other languages (no Language
screen), high-resolution art in the world (UI only), pack models for
neighbour-shaped and entity-drawn blocks, `/place jigsaw|structure|
template`, loot and function rewards for LAN guests and agents, the other
gameplay loot tables and tags each record lists, chat styles drawn as
plain text, and `/compute` and `/swing`. Review follow-ups
([#145](https://github.com/BrendanH18/VoxelCraft/pull/145)): furnace
tallies keyed by item, so two pack cooking recipes with one input and
result share one; a mount's `/attribute max_health` lost on reload;
Nether and End loot predicates ignoring `/fillbiome`; a reward function
that reloads packs before its advancement's announcement; and pack
`minecraft:empty` item models drawing the game's item. DEF-03 and DEF-05
stay Partial.

<a id="v18-plan-2026-12-07"></a>

**v1.8 plan: finish packs and commands (owner, 2026-12-07).** Java 26.4
was at Release Candidate 1 on 2026-12-07, still not a stable release. The
owner approved seven tracks that take on everything the two Partial rows,
DEF-05 (packs) and DEF-03 (commands), still name, as v1.8, and moved Java
26.4 parity to v1.9. Building it while v1.1 to v1.7 wait for the owner's
play continues the owner's exception to the one-waiting-version rule
([§7](#7-feature-completion-and-release-policy)). Each track works in its
own worktree and Boat sandbox, checks its items against Java 26.3 with
tests and save/reload evidence, allocates IDs, layers and LAN tags only
from its [reservation](architecture.md#v18-track-reservations), updates
its [inventory](requirements.md) row and writes a record under
`docs/verification/`. The integrator fixes issue
[#142](https://github.com/BrendanH18/VoxelCraft/issues/142), bumps the
version to 1.8.0 and the LAN protocol once, and merges the tracks into
one pull request.

1. **Loot context and gameplay tables** (DEF-05): the gameplay tables
   packs can't change yet (`sniffer_digging`, `panda_sneeze`,
   `turtle_grow`, `till_rooted_dirt`, `carve_pumpkin`, `charged_creeper`,
   `spawn_bonus_chest`, `shearing/*` and `harvest/*`); the real killer
   (mob or projectile, its weapon and enchantments) and damage source in
   mob loot, with the world's random sequences; the player's own rod in
   fishing loot; `loot_table` references from pack tables to built-in
   tables; the block-entity copy functions (`copy_components`,
   `copy_state`, `copy_custom_data`); loot and function rewards for LAN
   guests and agents, with the reward drop's owner and pickup sound.
2. **Tags in behaviour** (DEF-05): the entity type tags the game still
   reads from its own tables (`raiders`, `illager_friends`, the axolotl
   tags, the freeze tags, `can_breathe_under_water`, `aquatic`,
   `arthropod`, `zombies`, `boat`, `arrows`, the mount and harness tags
   and the rest); the block tags Java's code reads (`#logs`, `#dirt`,
   `#climbable`, `#fire`, `#soul_fire_base_blocks` and the others); item
   tags in behaviour (fuel, piglin items, foods); data packs' biome tags
   in `/fillbiome` and predicates; pack tags in LAN guests' own mining.
3. **Pack models, round 2** (DEF-05): multipart arms that depend on
   neighbours (fences, walls, panes, redstone wire, vines); a
   `minecraft:empty` item model draws nothing; `tintindex` and item
   `tints`; item model properties (`custom_model_data`, `component`,
   `select`, `range_dispatch`, `condition` and the rest the game has data
   for); hand, ground and fixed display contexts with per-axis scale;
   every layer of `item/generated`; element `light_emission` and `shade`;
   falling and moving blocks.
4. **Pack art and languages** (DEF-05): high-resolution textures on
   blocks, held items and dropped items in the world; animations on the
   client's tick, so `/tick freeze` and `/tick rate` hold them; the grass
   colour map on grass-tinted items; a Language screen listing the
   languages resource packs supply, the `lang` option saved, and the
   other language files read (the game still ships only English, since
   Java's translations are Mojang's); a record event's subtitle and
   title; the Select Data Packs leftovers.
5. **Styled text** (DEF-03): text components drawn with their colours,
   bold, italic, underlined, strikethrough and obfuscated styles in chat,
   `/tellraw`, `/title`, the action bar, boss bars, scoreboard names and
   item names and lore; click and hover events in chat; `keybind`
   components showing the player's own controls.
6. **Command leftovers** (DEF-03): the attributes the game stores but
   doesn't read (`scale`, `gravity`, `jump_strength`, `step_height`,
   `safe_fall_distance`, `attack_speed`, `luck`, the mining and sneaking
   speeds and the rest), with mobs' per-kind defaults; the remaining
   `/ride` and `/spectate` cases; component item predicates in `execute
   if items` and `/clear`; `/compute` and `/swing`; `/place template` for
   templates a data pack supplies; `/stopsound` and `/forceload query`
   leftovers; and the five review follow-ups of
   [#145](https://github.com/BrendanH18/VoxelCraft/pull/145).
7. **Locator bar and dialogs** (DEF-03): the locator bar, waypoints with
   their transmit and receive range attributes, and `/waypoint`; the
   dialog registry (built-in and from data packs), the dialog screens,
   the pause menu's dialog links and `/dialog`.

Mod and plugin APIs (DEF-06), dedicated servers, moving one player to
another dimension without the rest, and `/place jigsaw|structure` (FE-02:
the game has no Java template pools) stay out.

**Integrated 2026-12-08.** The owner had the tracks built by Claude Opus
5.5 (they started on Claude Fable 5.2, which also integrated them). They
merged in the order 6, 4, 1, 2, 7, 5, 3, each with a record:
[loot context and gameplay tables](verification/2026-12-07-v1.8-track-1-loot-context.md),
[tags in behaviour](verification/2026-12-07-v1.8-track-2-tags.md),
[pack models, round 2](verification/2026-12-07-v1.8-track-3-pack-models.md),
[pack art and languages](verification/2026-12-07-v1.8-track-4-pack-art-languages.md),
[styled text](verification/2026-12-07-v1.8-track-5-styled-text.md),
[command leftovers](verification/2026-12-07-v1.8-track-6-command-leftovers.md)
and [locator bar and dialogs](verification/2026-12-07-v1.8-track-7-locator-bar-dialogs.md).
The integrator joined what two tracks had both built or both moved: the
`custom_data` item predicate (Tracks 1 and 6) reads the stack's own
`custom_data`; drowning keeps the `oxygen_bonus` attribute and the
`#can_breathe_under_water` tag; advancement lines are styled and still
written before the rewards run; the console's command runner that Tracks
5 and 7 each split out is one function; pack item definitions and
waypoint styles use one resource lister; flat items' side faces use
Track 4's sprite masks for pack model textures too; and the block
texture array ends at 5489. It connected Track 7's dialogs to Track 5's
styled text (titles, labels and message bodies keep their styles) and
made a chat line's `show_dialog` click open the dialog, bumped the
version to 1.8.0 with release notes covering v1.1 to v1.8, and bumped
the LAN protocol to 16. Issue
[#142](https://github.com/BrendanH18/VoxelCraft/issues/142) needed no
change: v1.6 had already made the LAN test wait for its play ticks, the
macOS job had passed on every commit since, and the issue was closed with
that evidence. A review of the merged tree (Gemini 4 Neon, two rounds) then found twelve
defects, fixed before the merge: four from pack or LAN input (a 1 × 1
locator-bar arrow sprite, a dialog's column count, nested `translate`
components, which now fill in at most 262,144 bytes, and a float past
`f32` in `custom_model_data`), built-in dialogs showing their keys after
the styled-text join, a dialog body's click events, the waiting screen
never taking its answer, 32 × 32 pack sprites' side faces, and a LAN
operator's chat clicks. Findings that differ from the plan: Java 26.3 has no fuel
tag (burn times are an item component), no `map_color` item tint and no
element `shade` field, and the game has no Bonus Chest option to roll
`spawn_bonus_chest` for. Open after the merge:

- **Packs (DEF-05):** the block tags about shapes, movement, fluids and
  spawning ground (83 of 300 are wired) and the enchantable, repair and
  weapon item tags (42 of 236); a projectile killer's own data in mob
  loot; pack models for blocks drawn as entities and `special` item
  models; screens whose labels are fixed English text, and right-to-left
  text; art larger than 32 × 32.
- **Commands (DEF-03):** `/ride` pairs with no seat in the game; the mob
  attributes no AI or physics code reads yet; eleven item predicate types
  that parse but never match; `/swing` drawn on players; lore, styled
  sign and book text and styled name tags; one colour for command
  feedback; a dialog message's click by the span clicked, and an item
  body's full tooltip.

DEF-03 and DEF-05 stay Partial for these.

<a id="v19-plan-2026-12-08"></a>

**v1.9 plan: Java 26.4 "Deep Freeze" (owner, 2026-12-08).** Java 26.4
was released on 2026-12-08, and the owner approved eight tracks that bring
the game to it, built while v1.1 to v1.8 wait for the owner's play (the
owner's exception to the one-waiting-version rule,
[§7](#7-feature-completion-and-release-policy)). The scope comes from the
official jars, not the changelog: `tools/compare_java_versions.py`
compared 26.3's and 26.4's client jars and data generator reports
(`tests/fixtures/java/26.4/version_diff.json`). 26.4 adds 25 blocks, 28
items, 2 potions, the Freezing effect, the frostbite and ice ball
entities, 59 sound events, a jukebox menu (which the wiki's changelog
doesn't mention), the `dispense_behavior` and `block_sound_set`
registries and the ice caves biome with its features. It removes no block
or item. `tests/fixtures/java/26.4/registry_names.json` is the game's
name table from v1.9, and `tests/fixtures/java/26.4/registry_gaps.json`
owns each new name until its track registers it (the
`java_26_4_additions_are_owned_until_registered` test). Each track works
in its own worktree and Boat sandbox, reads the decompiled 26.4 jars for
the numbers the data files don't hold, checks its items with tests and
save/reload evidence, allocates IDs, layers and LAN tags only from its
[reservation](architecture.md#v19-track-reservations), updates its
[inventory](requirements.md) row and writes a record under
`docs/verification/`. The integrator bumps the version to 1.9.0 and the
LAN protocol once, and merges the tracks into one pull request.

1. **Ice and calcite blocks**: packed ice bricks, snow bricks, calcite,
   polished calcite and polished calcite bricks with their stairs, slabs
   and walls; packed ice bricks, chiseled packed ice, snow bricks,
   polished calcite, polished calcite bricks, the calcite pillar and
   chiseled soulshale (ancient city loot). The 52 recipes, block loot,
   mining tags, the changed `fast_sliding` and `slow_bouncy` tags,
   original art.
2. **Icicles, ice crystals and brittle ice**: icicles (growth under packed
   ice, melting, falling, stalagmite landings, tridents), ice crystals
   (light 4, support, ambient sound), brittle ice (cracking under
   entities, water beside blue ice); ice drawing no inner faces between
   `face_occluding_ice_blocks`; the ice, packed ice, blue ice and frosted
   ice sounds and the ice ambient sound; frosted ice's vibration.
3. **Freezing and the ice ball**: the Freezing effect, its immunity tags
   (`immune_to_freezing` and the rest that replace
   `freeze_immune_entity_types` and `ignores_poison_and_regen`), the
   freezing particle; the Freezing potions, their 13 brewing recipes and
   the tipped arrow; the ice ball projectile; snowballs knocking back
   players; the Freezing advancement criteria.
4. **The frostbite and mob changes**: the frostbite (adult and baby,
   melee Freezing, ice balls, spawning, drops), the conversions in powder
   snow and water and leather armor's part in them, strays in the frozen
   biomes, the parrot, the wandering trader's two trades, the sulfur
   cube's Cold archetype, the hunting advancements and What Goes Around
   Comes Around.
5. **Ice caves**: the biome, its noise and material rules, the crevasse
   feature, the 21 ore placements, large icicles, icicle clusters, ice
   crystals and snow layers, spawns, biome tags, structures and
   Adventuring Time, as generation 11; 26.4's other worldgen changes (the
   changed ore, spring, disk, mushroom and sugar cane features, the frozen
   biomes, the structure templates 26.4 changed).
6. **Jukebox and gameplay changes**: the jukebox's `playlist_mode`, chest
   playlist and menu; the Flurry disc as an original composition in
   igloo chests; mushroom placement; pointed dripstone's lava drip; snow on
   packed ice; the fire break sound; boost durations; the water bottle and
   mud fixes; item cooldowns on entity use; the ender dragon's flight
   fixes; mob projectiles against pots, chorus flowers and speleothems.
7. **Packs and commands**: pack formats 129 and 104, the
   `dispense_behavior` registry and component, `block_sound_set`, the
   renamed and new tags, `below_heightmap`, the `command_predicate` and
   `command_modifier` contexts; `/effect` with tags, local 2D coordinates,
   the `/time` limit, `/fillbiome` at block accuracy, the `pattern`
   argument and NBT float rounding.
8. **Presentation and accessibility**: keyboard navigation in gameplay
   screens and the recipe book, the Repeat Recipe/Trade key, Improved Fog
   as its own option, edge fog, and the sky occluder.

Out of scope: networking, `server.properties`, Realms, the friends list
and Other Players screen, player reporting, the graphics API and shaders,
debug worlds, new languages, and worldgen pack formats (FE-01).

**Integrated 2026-12-09.** The owner had the tracks built by Claude Opus
5.5. They merged in the order 3, 8, 2, 7, 4, 6, 1, 5 (Track 4 had already
merged Track 3, and Track 5 came last because it waited on Track 2's
blocks). Each track has a record:
[ice and calcite blocks](verification/2026-12-08-v1.9-track-1-ice-calcite-blocks.md),
[icicles, ice crystals and brittle ice](verification/2026-12-08-v1.9-track-2-icicles-crystals-brittle-ice.md),
[Freezing and the ice ball](verification/2026-12-08-v1.9-track-3-freezing-ice-ball.md),
[the frostbite](verification/2026-12-08-v1.9-track-4-frostbite.md),
[ice caves](verification/2026-12-08-v1.9-track-5-ice-caves.md),
[jukebox and gameplay](verification/2026-12-08-v1.9-track-6-jukebox-gameplay.md),
[packs and commands](verification/2026-12-08-v1.9-track-7-packs-commands.md)
and [presentation and accessibility](verification/2026-12-08-v1.9-track-8-presentation-accessibility.md).
The integrator joined what the tracks had each built or each needed:

- **Block breaking:** one queue of break effects, so the sounds Track 2
  gives ice and Track 6 gives fire play from one place, crafters and
  level events included. Track 2's packed ice sound set is the one kept,
  and Track 7's `block_sound_set` overlay leaves sets the game already has
  alone.
- **The ice caves** place Track 2's icicles (the first against the packed
  ice `attached`), ice crystals and brittle ice crevasse caps, and spawn
  Track 4's frostbite from Track 4's list. Generation 11, which new worlds
  take, is pinned by six chunk hashes, as generation 10 is.
- **The creative palette** keeps every older LAN palette code: 26.4's
  blocks, the ice ball, the frostbite egg, Flurry and the Freezing
  potions come after the End crystal, so a 1.8 guest's codes still name
  the same items. The LAN protocol is 17.
- **The block texture array** is 5651 layers, holding Track 1's stairs and
  walls (the first shaped blocks above layer 4096), Track 2's ice, Track
  4's frost crust and Track 6's jukebox; the resource pack format test,
  the brewing, dispenser, zombie reinforcement and entity shadow tests read
  26.4's fixtures. `tools/extract_java_shadow_fixtures.py` learned 26.4's
  renderer bootstrap, and its 26.3 output is unchanged.
- **The dragon** keeps Track 7's perch path with Track 6's fireball, arena
  and ceiling fixes.

The version is 1.9.0, with release notes for players coming from 1.8.0
(1.8.0 was released while v1.9 was built) and from 1.0.0, and
`registry_gaps.json` for 26.4 is empty: every block, item and potion 26.4
adds is registered. One 26.4 change is not followed: **MC-311780**, 26.4's
rounding of `Mth.sin` and `Mth.cos` (the index rounded to the nearest
entry, negative angles mirrored, the quarter turns exact). Movement,
boats, elytra, the dragon, enchanting, maps and the sun use the game's
shared copies, and several tests replay 26.3 recordings to 1e-9, so the
change is left for a release the owner chooses; the dragon's flight test
holds 26.4's recording to a bound instead
([Track 6](verification/2026-12-08-v1.9-track-6-jukebox-gameplay.md)).

The integrated branch had three review rounds by Gemini 4 Neon. Round 1
found ten problems at the joins, and all of them were fixed except one:
the ice ball did no damage to the dragon; a pack's `block_sound_set`
overrides missed 26.4's new sets; two tags were missing from
`tags.json`; the jukebox ignored `#jukebox_containers`; `matching_fluids`
missed flowing lava; brittle ice broke with two particle bursts; and the
release notes claimed trades that weren't new. Its point about
`blocks_motion_no_leaves` was rejected because 26.4's tag has no
`ice_crystal`. Round 2 confirmed those fixes and found four more, all
fixed: a pack's fire set lost its extinguish sound; the Playing Next
marker and playlist ignored the tag; icicles, ice crystals and brittle
ice had no map color (26.4's bytecode gives all three `MapColor.ICE`);
and `java_plants`' copy of the block predicates still had the lava and
`below_heightmap` faults. Round 3 approved the branch, and its two
stale notes in [the requirements](requirements.md) were updated.

<a id="v110-plan-2026-12-10"></a>

**v1.10 plan: per-player dimensions and known gaps, round 4 (owner,
2026-12-10).** v1.9 was the last version in the release plan. A survey of
the [requirement inventory](requirements.md) found about 45 rows that
still name gap items, DEF-03 and DEF-05 Partial, issue
[#147](https://github.com/BrendanH18/VoxelCraft/issues/147), and the two
items the roadmap had held back: independent per-player dimensions and
MC-311780. The owner approved eight tracks, built while v1.1 to v1.9 wait
for the owner's play (the owner's exception to the one-waiting-version
rule, [§7](#7-feature-completion-and-release-policy)). Each track works
in its own worktree and Boat sandbox, follows the Java 26.4 reference
(26.3's data where 26.4 left it as it was), checks its items with tests
and save/reload evidence, allocates IDs, layers and LAN tags only from its
[reservation](architecture.md#v110-track-reservations), updates its
[inventory](requirements.md) rows and writes a record under
`docs/verification/`. The integrator bumps the version to 1.10.0 and the
LAN protocol once, refreshes the rows whose text v1.3 left stale, and
merges the tracks into one pull request.

1. **Per-player dimensions**: LAN players travel on their own, as Java's
   do. A guest's portal, End gateway, End portal, `/tp`, `/execute in`
   and respawn move that player alone; chunk and entity streaming, the
   player list, sounds and particles follow each player's level; the End
   credits and the dragon fight work per player; split-screen and agent
   players keep their own levels. The host's own dimension no longer
   carries the guests. Issue #147: a guest whose pack resync can't be sent
   is told, and doesn't present stale recipes or advancements as current.
2. **LAN and UI leftovers**: a guest's death screen no longer reopens
   while the host answers; v1.9's break sounds reach guests; the options
   still missing from UX-03b (Directional Audio, Web Links, Prompt on
   Links, Monochrome Logo); the CLI `slot` on any screen; Ctrl+Tab and the
   inventory search bar in the focus tree; the recipe book and creative
   screen differences UX-03c names.
3. **Mob AI leftovers**: MOB-02a's goal steering, ledge jump and strafing;
   MOB-02b's allay brain and bee tick travel; MOB-02d's happy ghast brain,
   the shulker's team defense, the golem's offered flower (drawn, and sent
   to LAN guests), the evoker's sensing and the record's small differences;
   mob-on-mob hit effects (MOB-04d, so frostbites freeze mobs); woodland
   mansion residents (GEN-05i).
4. **Textured mobs, round 3**: more of the mobs still drawn as coloured
   boxes move to textured models, one kind at a time; the nautilus saddle
   and armor; camel keyframes on the textured model; empty mount slots
   drawn as Java's. Original art, for the owner's look.
5. **Block, particle and sound polish**: ENV-04b's icicle drip, frost
   shell, item sprites, spawn protection and brittle ice cooldown; emissive
   states drawn full bright (ENV-05); entities other than mobs entering
   water with Java's sounds and splashes; blocks with their own support
   checks breaking with effects; fluid replacing fluid posting
   `block_destroy`; the open shulker box's shape and lid neighbour
   updates; the Trial Omen sound; a snowball hit's hurt flash and sound; a
   creative tab fixture for 26.4's items.
6. **Command leftovers**: the game rules that do nothing yet
   (`reduced_debug_info`, `spectators_generate_chunks`); the eleven item
   predicate types that parse but never match; `can_place_on` parts `/give`
   refuses and Adventure lily pads and frogspawn; scores on arrows,
   tridents, TNT, End crystals and the dragon; lore and styled sign, book
   and name-tag text; `/ride` seats; command feedback colours; a dialog
   click by the span clicked.
7. **Pack and loot leftovers**: the block tags not yet wired (shape,
   physics, fluids, spawning ground) and the item tags (enchantable,
   repair, weapon); `container_loot`; a projectile killer in mob loot;
   `tooltip_display`; loot validation and the `command_predicate` and
   `command_modifier` contexts; `#jukebox_containers` from packs.
8. **Worldgen leftovers**: GEN-03's fallen trees, cacti, lily pads and
   rocks testing their ground against the real terrain; sulfur spring
   templates and bedrock; more original Nether fossil templates toward
   Java's 14 (FE-02); camp cushions and the full camp catalogue (GEN-05f);
   End city skeleton skulls (GEN-05j); the old outposts' spawn box
   (MOB-01c). New worlds take generation 12 if any of it changes chunks.

Out of scope: a dedicated server (planned as v1.11, on Track 1's
per-player levels), MC-311780's trigonometry (left out again by the
owner on 2026-12-10), mod and plugin APIs (DEF-06), capes, and the items
that wait on the owner's decisions (OD1, OD2, OD5 to OD7, OD13 to OD20,
`CardinalLighting`).

**Integrated 2026-12-10.** The owner had the tracks built by Claude Opus
5.5, each in its own worktree and Boat sandbox. They merged in the order
1, 2, 3, 5, 6, 7, 4, 8, each with a record:
[per-player dimensions](verification/2026-12-10-v1.10-track-1-per-player-dimensions.md),
[LAN and UI](verification/2026-12-10-v1.10-track-2-lan-ui.md),
[mob AI](verification/2026-12-10-v1.10-track-3-mob-ai.md),
[textured mobs](verification/2026-12-10-v1.10-track-4-textured-mobs.md),
[block, particle and sound polish](verification/2026-12-10-v1.10-track-5-block-sound-polish.md),
[commands](verification/2026-12-10-v1.10-track-6-commands.md),
[packs and loot](verification/2026-12-10-v1.10-track-7-packs-loot.md)
and [world generation](verification/2026-12-10-v1.10-track-8-worldgen.md).
What each built, briefly:

- **Track 1:** each LAN guest has its own level. Portals, gateways,
  pearls, `/tp`, `/execute in` and respawning move that guest alone; its
  chunks, entities, sounds, particles, player list and boss bar come from
  its level; the End credits and the dimension are saved per player.
  Split-screen and agent players stay in the host's level (the plan
  allowed it). Issue #147: a pack update too large to send resets the
  guest to the built-in data and tells it.
- **Track 2:** the guest's death screen waits for the host; Directional
  Audio, Web Links, Prompt on Links and Monochrome Logo (with a loading
  screen); the CLI's `slot menu` in container screens; the search bar in
  the focus order and Java's creative search. Break sounds already
  reached guests; v1.9's note was corrected.
- **Track 3:** mob-on-mob hit effects (frostbites freeze mobs), mobs on
  scoreboard teams, the shulker's team defence, the golem's poppy, the
  evoker's draws, guardian and vex details.
- **Track 4:** textured camel, camel husk and calf (driven by the camel's
  keyframes), pig in its three climates with saddle and piglet, creeper,
  spider and cave spider; the nautilus saddle and armour.
- **Track 5:** icicle drip (`falling_dust`), frost shell and sprites;
  emissive blocks full bright; splashes for entities other than mobs;
  support-loss break effects; the open shulker box's shape and updates;
  the Trial Omen sound and snowball hurt flash; a 26.4 creative tab test.
- **Track 6:** the eleven item predicates, `/give`'s components,
  `can_place_on`/`can_break` states and NBT, Adventure lily pads, scores
  on projectiles, TNT, crystals and the dragon, `reduced_debug_info`,
  `spectators_generate_chunks` and dialog clicks by span.
- **Track 7:** 22 more block tags and 44 more item tags read by
  behaviour, `container_loot`, `tooltip_display`, projectile killers in
  loot, Java 26.4's loot validation and `#jukebox_containers`.
- **Track 8:** generation 12: features testing their real ground, 14
  original Nether fossils, the abandoned camps' full catalogue and draw,
  ancient city skulls, and the old outposts' spawn box.

The integrator joined Track 2's container menu to Track 7's loot opener
(the only compile error at the joins), merged the requirement rows two
tracks had both changed (one duplicated sentence in BLD-05a was removed),
refreshed 18 rows whose text v1.3 had left stale, bumped the version to
1.10.0 and the LAN protocol to 18, and wrote release notes for players
coming from 1.9.0. No track used a reserved block state, item, texture
layer or LAN tag; Tracks 4 and 5 appended mob atlas textures, sound cues,
the `FallingDust` particle and two item sprites, and Track 8 took
generation 12. Left open by the tracks and listed in their records:
lore and styled sign, book and name-tag text, `/ride` seats and feedback
colours (Track 6); cows, sheep, chickens and the other box-drawn mobs
(Track 4); the allay and ghastling brains and MOB-02a's steering (Track
3); split-screen players in other levels and a guest's respawn anchor
(Track 1).

<a id="v111-plan-2026-12-11"></a>

**v1.11 plan: a dedicated server (owner, 2026-12-11).** The v1.10 plan
named a dedicated server as v1.11, on Track 1's per-player levels. The
whole simulation (every level, mobs, redstone, containers and the entity
replication LAN guests see) runs in the desktop `Game`, which assumed a
window, a renderer, audio and a host player; the `voxelcraft-lan` harness
is a protocol exerciser without most of it. Java's `DedicatedServer` runs
the same game as the integrated server with no local player, so v1.11 does
the same rather than writing a second simulation. Each track works in its
own worktree and Boat sandbox, follows the Java 26.4 server (`server-26.4.jar`:
`DedicatedServer`, `DedicatedServerProperties`, `PlayerList`,
`ServerOpList`, `UserWhiteList`, `UserBanList`, `IpBanList`,
`ServerStatus`; the client's `JoinMultiplayerScreen`, `ServerList`,
`ServerStatusPinger`), allocates only from its
[reservation](architecture.md#v111-track-reservations), updates its
[inventory](requirements.md) rows and writes a record under
`docs/verification/`. The integrator bumps the version to 1.11.0 and the
LAN protocol once and merges the tracks into one pull request.

0. **Foundation (first; the others build on it)**: `Game` runs without a
   window, renderer or audio device, and without a host player: no host
   chunk tickets, sleep vote, saved host player or host input, and every
   level ticks as Java's server ticks them. `voxelcraft --server [dir]`
   opens or creates the world in that folder and runs it at 20 ticks a
   second; guests join over the LAN protocol as they join an opened world.
   Implemented, unverified (2026-12-11,
   [record](verification/2026-12-11-v1.11-track-0-foundation.md)): with
   Java's pause when empty, a console running commands as the server and
   a clean stop on `stop`, end of input or a signal; `/locate` isn't
   available on the server's console yet.
1. **Configuration and lifecycle**: `server.properties` with the keys
   that apply (`motd`, `server-ip`, `server-port`, `max-players`,
   `level-name`, `level-seed`, `gamemode`, `force-gamemode`,
   `difficulty`, `hardcore`, `pvp`, `view-distance`,
   `simulation-distance`, `spawn-protection`, `enable-command-block`,
   `player-idle-timeout`, `allow-flight`, `white-list`,
   `enforce-whitelist`, `op-permission-level`,
   `function-permission-level`), written with Java's defaults on first
   run; a console on standard input running commands as the server;
   `logs/latest.log` with dated, compressed rotation; autosave every 6000
   ticks; a clean save on `/stop`, end of input or a termination signal;
   Java's "Can't keep up!" warning. Implemented, unverified (2026-12-11,
   [record](verification/2026-12-11-v1.11-track-1-config-lifecycle.md)):
   Java 26.4 has no `pvp` or `enable-command-block` key (both are game
   rules), its `white-list` defaults to on, and `allow-flight` has nothing
   to change since guests can't float.
2. **Players and permissions**: `ops.json` (levels 0 to 4),
   `whitelist.json`, `banned-players.json` and `banned-ips.json` in Java's
   formats; `/op`, `/deop`, `/whitelist`, `/ban`, `/ban-ip`, `/pardon`,
   `/pardon-ip`, `/banlist`, `/kick`, `/list`, `/save-all`, `/save-on`,
   `/save-off`, `/setidletimeout` and `/stop`; commands gated by
   permission level; Java's kick, ban and whitelist disconnect messages on
   the guest's screen. Implemented, unverified (2026-12-11,
   [record](verification/2026-12-11-v1.11-track-2-players-permissions.md)):
   with Java's admission order, duplicate logins, `max-players`, spawn
   protection and the idle timeout; `/kick` on the desktop host too.
3. **Saved servers**: the Multiplayer screen's Add Server, Edit Server
   and Delete with a saved list, and a status ping that shows each
   server's MOTD, player count, version and latency. Implemented,
   unverified (2026-12-11,
   [record](verification/2026-12-11-v1.11-track-3-saved-servers.md)):
   Java's `servers.dat`, reordering and Refresh, pings off the UI thread
   (five at once, 10 s at most), and an older host shown as incompatible
   without hanging; no server resource pack button or SRV lookup.

Out of scope: account authentication (`online-mode` is always off, since
VoxelCraft has no accounts), RCON and query, mod and plugin APIs (DEF-06),
a server build without the client libraries, container images, and the
items that wait on the owner's decisions.

**Integrated 2026-12-11.** The owner had the tracks built by Claude Opus
5.5, each in its own worktree and Boat sandbox: Track 0 first, then
Tracks 1 to 3 in parallel (Track 3 needed nothing of Track 0's). They
merged in the order 0, 3, 1, 2, each with its record. The integrator
joined the status ping to the server's `motd`, `max-players` and icon
(and left the absent host out of its player list, which the joined
test caught), kept Track 3's status room and Track 2's `max-players`
together at the listener, put Track 1's forced game mode behind Track
2's operator levels, made `/whitelist on|off` and `/setidletimeout`
write `server.properties` as Java does, gave each dedicated-server test
its own folder (one deleted the other's while both ran), bumped the
version to 1.11.0 and the LAN protocol to 19 (Track 3's status tags), and
wrote release notes for players coming from 1.10.0. Track 3 used LAN tags
50 to 52; no track used a block state, item or texture layer. Left open
and listed in the records: Ctrl+C and closing the window on Windows
don't save (type `stop`), `/locate` on the server's console, tab
completion for the new commands, and a server still keeping at most 32
player profiles per world. Track 0 also noted that a background level's
PvP, placement and `wind_burst` checks may still read the desktop host's
position while the host is elsewhere; unchanged on the desktop, and
left for a follow-up. Pull request review (Gemini 4 Neon, Codex, Devin,
CodeRabbit) then fixed: spawn protection's mob exemption, which let a
click the mob didn't take reach the protected block (`spare_block`); a
Windows release build's `--server` without a console of its own, which
stopped at once (it opens one now, unverified on Windows hardware);
command blocks on an empty dedicated server; the absent host in sweep
attacks and as a mount's rider; stopped trades for guests away from the
host; a background level's failed save hidden by the next; exit code 1
when the last save fails; autosave during `/tick sprint`; IP bans saved
in a long form; list files written in place; the status ping's
per-read deadline; and the saved server list's size limit, rollback and
icons. Also left open: commands (the console's, command blocks', a
guest's) see only the players in their level, so `/list` and `@a` miss
guests in other dimensions, as since v1.10's per-level guests.

<a id="v111-server-reliability"></a>

**Server reliability follow-up (owner, 2026-12-11).** Implemented,
unverified ([record](verification/2026-12-11-v1.11-server-reliability.md)).
The player limit now counts concurrent players. Worlds keep more than
32 guest profiles using the v1.11 save format. Dedicated servers now
save background dimensions as well. Returning guests reclaim their
seats and keep their respawn anchors and large shulker boxes. If a saved
inventory or Ender chest cannot be decoded, the server preserves the
profile and refuses the login. An open Ender chest shows each item
and count even if its contents exceed the guest's snapshot budget.
Both forms of `/list` include everyone online once, even between levels.
Status pings respect `enable-status` and `hide-online-players` on LAN
protocol 19.
`/difficulty` changes persist in `server.properties` by owner request,
a difference from Java 26.4.
General selectors across levels, the Tab screen, Windows console shutdown
and the other open items above remain separate work.

<a id="graphics-overhaul-2026-12-13"></a>

**Graphics overhaul after v1.11 (owner request, 2026-12-13).**
Implemented, unverified. The
[original audit](verification/2026-12-13-graphics-rendering-audit.md)
reproduced a draw failure with 14³ fences and compositing errors in
windows, rotated pack models and held blocks. The
[eight-stage record](verification/2026-12-13-graphics-overhaul.md)
covers bounded draws and mesh work, per-view translucency, cutout mips,
original village art, daylight, river reflections, fog, two creature
families, equipped inventory previews and device recovery. The 14³ and
16³ scenes rendered in Boat. The two glass translations match in both
directions with Sun Shadows Off. The new inventory uses the world player
builder. A resize during surface recovery defers the frame until the
new layout is ready. If wgpu rejects the configuration, the renderer
retries with a new surface after 250 ms. Scripted captures report readback
or output errors through the process exit status. Saves and IDs are
unchanged.

Enhanced starts with Medium sun shadows and reflections. Classic keeps
the basic light and water paths. Rain and snow start at 100% opacity.
Queue Notices is opt-in so existing players keep normal timing. Each
controller view accounts for its own inventory and GUI scale. If a
system notice or a resize pushes an active row out of view, its timer
pauses until it fits. Edge Smoothing is an optional Enhanced pass for
diagonal silhouettes and defaults to Off. These additional effects are
VoxelCraft choices. The finite shadow range, single water plane and
coarse ordering beyond the translucent budgets are known limits. The
record distinguishes scripted software Vulkan evidence from owner play
and hardware checks. No release number or requirement state changes here.

The [pack texture reader](../src/resource_pack/textures.rs) now shares
animation metadata with pack-only model sprites. The Java 26.4 client
methods `SpriteContents.computeTransparency`, `NativeImage.computeTransparency`
and `ChunkSectionLayer.byTransparency` use source alpha to select a
layer. Interpolating binary cutout frames leaves them in the cutout
pass. Held and dropped items retain the same source material after
resizing. Binary pack icons use the same coverage correction as block
cutouts. The fit carries fractional coverage across texels. Mixed sprites
use a separate mip chain for binary faces when a layer is available.
Otherwise these faces use the original blended image. A pack's fire
and soul fire faces keep their brightness and cast no sun shadow when
the loader assigns that extra layer. Fine strokes can still break up at
the 32 × 32 limit.
Java 26.4 `SpriteResourceLoader` also rejects unreadable metadata
and images that do not fit a whole number of frames. Pack-only model
sprites now follow this rule and log the metadata path. Limits on pack
resolution and layer capacity still apply.

<a id="v112-plan-2026-12-14"></a>

**v1.12 plan: a shared world and known gaps, round 5 (owner,
2026-12-14).** The release plan ended at v1.11, and Java 26.4 is still
the latest stable release (§1.2, checked 2026-12-14). The owner approved
nine tracks built from the items the v1.10 and v1.11 records left open,
issues [#184](https://github.com/BrendanH18/VoxelCraft/issues/184) and
[#193](https://github.com/BrendanH18/VoxelCraft/issues/193), and two of
the [decisions moved after 1.0](#v10-round-2-2026-11-29) that the owner
turned into work (6 and 13). Each track works in its own worktree and
Boat sandbox, follows the Java 26.4 reference (26.3's data where 26.4
left it as it was), checks its items with tests and save/reload evidence
where state is saved, allocates only from its
[reservation](architecture.md#v112-track-reservations), updates its
[inventory](requirements.md) rows with a dated 2026-12-14 entry and
writes a record under `docs/verification/`. The integrator bumps the
version to 1.12.0 and the LAN protocol once, writes release notes for
players coming from 1.11.0 (the [graphics overhaul](#graphics-overhaul-2026-12-13)
included) and merges the tracks into one pull request. No track moves
new worlds to another generation.

0. **CI reliability**: issue #193, the audio mixer's 250 ms wall-clock
   check, which fails on loaded Linux runners, keeps its functional
   checks in ordinary CI while the timing gate moves out of it; issue
   #184, the Windows contraption test that fails taking its temporary
   world's first save lock, without weakening the lock that protects
   real worlds.
1. **Players in other dimensions**: since v1.10's per-player levels,
   commands (the console's, command blocks', a guest's), selectors
   (`@a`, `@p`, `@r`, names and UUIDs), `/tp` to a player, `/msg` and
   the Tab list see only the players in their own level. They see every
   player, as Java's server-wide `PlayerList` does, with `distance` and
   the nearest-player sorts still limited to the source's level. Levels
   the host isn't in stop reading the host's position (the PvP target
   list, block-placement obstacles, `wind_burst`'s knockback) and run
   the parts of the tick that only the host's level runs today where
   Java runs them per level (the raid omen tick, the crafter and
   composter game events, the block cues guests there should hear).
2. **Dedicated server leftovers**: `/locate` on the server's console
   (and any other command only the desktop console parses); tab
   completion and Java's argument suggestions for the v1.11 commands,
   for guests and the console; a clean save when the Windows console is
   closed or gets Ctrl+C (`SetConsoleCtrlHandler`).
3. **Textured mobs, Nether and End**: the enderman, endermite, piglin,
   piglin brute, zombified piglin, hoglin, zoglin, strider (with its
   saddle), blaze, ghast and magma cube move from coloured boxes to
   Java 26.4's models and texture nets with original art; captures for
   the owner's look.
4. **Textured mobs, horses and llamas**: the horse's coats and
   markings, donkey, mule, skeleton horse, zombie horse, llama and
   trader llama with their carpet decor, on Java 26.4's models with
   original art; the mount screen's empty-slot silhouettes. Track 4 owns
   growing the mob atlas if it fills.
5. **Mob AI leftovers**: MOB-02a's goals that steer without navigation
   (`TemptGoal`, `TryFindLiquidGoal`, the fox's sleep and the rest the
   [v1.10 Track 3 record](verification/2026-12-10-v1.10-track-3-mob-ai.md#still-open)
   names) move to Java's navigation or wanted-position targets; Java's
   `AllayAi` brain; the ghastling's `HappyGhastAi`; teams read by the
   brain mobs' sensors and the animals' and pets' target goals; the
   shulker's teleport on the hit itself.
6. **Text and command leftovers**: lore and styled text on signs,
   books and name tags; `/ride` with no seat; Java's command feedback
   colours; `/particle` with block-state arguments (`falling_dust`,
   `block`, `block_marker`, `dust_pillar`); `/tag` on the kinds v1.10
   gave scores.
7. **Block, item and screen polish**: shields block snowballs and eggs;
   fireworks splash; splashes at 26.4's fluid height; the falling-dust
   particle's growth; the frost shell's plate thickness; the open
   shulker box's shape for placements against it; the creative search
   over the whole tooltip and its `#` tag list; the recipe book's
   alternatives as mini grids.
8. **Owner decisions 6 and 13**: pistons reload as Java's do
   (`progressO`, repeating a moving block's last step), with AUT-06's
   tick-exact resume tests changed to Java's behaviour (decision 6);
   worlds saved before R17d's Allow Commands field open with Java's
   default for a missing `allowCommands` rather than on (decision 13).

Out of scope: split-screen views in other levels (renderer work),
MC-311780's trigonometry, mod and plugin APIs (DEF-06), RCON and query,
account authentication, and the other decisions that wait on the owner
(1, 2, 5, 7 and 14 to 20, `CardinalLighting`).

**Integrated 2026-12-14.** The owner had the tracks built by Claude Opus
5.5, each in its own worktree and Boat sandbox, all nine in parallel.
They merged in the order 0, 2, 8, 7, 5, 1, 4, 3, 6, each with a record:
[CI reliability](verification/2026-12-14-v1.12-track-0-ci-reliability.md),
[players in other dimensions](verification/2026-12-14-v1.12-track-1-players-across-levels.md),
[dedicated server leftovers](verification/2026-12-14-v1.12-track-2-server-leftovers.md),
[textured Nether and End mobs](verification/2026-12-14-v1.12-track-3-textured-nether-end.md),
[textured horses and llamas](verification/2026-12-14-v1.12-track-4-textured-equines.md),
[mob AI](verification/2026-12-14-v1.12-track-5-mob-ai.md),
[text and commands](verification/2026-12-14-v1.12-track-6-text-commands.md),
[block, item and screen polish](verification/2026-12-14-v1.12-track-7-block-screen-polish.md)
and [owner decisions 6 and 13](verification/2026-12-14-v1.12-track-8-owner-decisions.md).
What each built, briefly:

- **Track 0:** the mixer's functional checks stay in every test run and
  its 250 ms gate runs alone in its own CI step, fastest of five (#193);
  each contraption restart claims a save folder of its own, where two
  restarts in the same clock tick had shared one on Windows (#184).
- **Track 1:** selectors follow `EntitySelector` over the server's whole
  player list, so `@a`, `@p`, `@r`, names, UUIDs, `/tp`, `/msg` and
  `/spectate` reach players in every level; the Tab list names everyone
  (tag 53); background levels stop reading the host's position and run
  their own raid omen tick, raid outcomes and block cues; `/schedule` and
  the game time count in the Overworld's tick. Java's `@p` isn't
  world-limited, so the plan's "nearest-player sorts limited to the
  source's level" was not built.
- **Track 2:** `/locate structure|biome` is an ordinary command (console,
  guests at level 2, command blocks, `/execute`); a guest's Tab completes
  at its permission level with the v1.11 commands' suggestions (tags 56
  and 57); `SetConsoleCtrlHandler` stops a Windows server cleanly on
  Ctrl+C, Ctrl+Break and closing the console. Java's console offers no
  completion, so neither does the server's.
- **Track 3:** the enderman, endermite, blaze, ghast, magma cube, the
  three piglins, hoglin, zoglin and strider, with their young, on Java
  26.4's textured models; piglins hold their items and admired gold, and
  the strider's textured saddle replaces the box.
- **Track 4:** horses, donkeys, mules, the undead horses, llamas and
  trader llamas and their young on Java 26.4's models, with coats,
  markings, saddles, horse armour, chests, carpets and decor; the mount
  screen's empty-slot sprites (layers 5667–5669); the mob atlas grown to
  2048 rows.
- **Track 5:** Java's `AllayAi` and `HappyGhastAi`; `isAlliedTo` read by
  the brain mobs' sensors and the target goals; the shulker's teleport
  and duplication inside the hit; walkers with no path to safety stand
  still, and piglins and hoglins flee by path.
- **Track 6:** item lore, styled mob names, sign lines and book pages;
  `/ride` with Java's passenger attachments; operator broadcasts and
  Java's feedback colours; `/particle` with block-state options; `/tag`
  on arrows, tridents, TNT, End crystals and the dragon.
- **Track 7:** shields block snowballs (not eggs, which Java refuses
  before blocking); fireworks splash; splashes at the fluid surface;
  falling dust grows; the frost shell's plates; the open shulker box's
  shape for placements; the creative search over the whole tooltip with
  its tag list; the recipe book's mini grids.
- **Track 8:** pistons reload as Java's do, the moving block repeating
  its last step after a save or a chunk unload, with AUT-06's corpus
  changed to Java's behaviour (decision 6); worlds saved before R17d's
  field open with `LevelSettings.parse`'s default, commands on only in a
  non-Hardcore Creative world (decision 13).

The integrator joined the LAN packets Tracks 1 and 2 both added, the
mob atlas textures Tracks 3 and 4 both appended (Track 3's after Track
4's, in landing order, each track reading only its own range), their
paint, size and Java path tables and the fixture notes; removed the
strider's box saddle (`model/mounts.rs`), which neither track's model
called any more; merged the requirement rows several tracks had changed;
bumped the version to 1.12.0 and the LAN protocol to 20; and wrote
release notes for players coming from 1.11.0, the graphics overhaul
included. Left open and listed in the records: LAN guests don't receive
the strider's cold flag, a piglin's admired gold, the conversion shake
or dyed horse armour's colour; the happy ghast and ghastling keep their
boxes; the goat's ram walks straight; sign click events, `set_lore` and
book pages' selectors and scores; split-screen players in other
levels; and the owner's play and look at the new art.

A three-round review with Gemini 4 Neon found four bugs, all fixed, the
first two with tests: a world command an operator ran in a background
level lost its answer and the operators' `[Name: …]` notices while the
guests were out of the peers; one a guest of the host's level ran could
run in another guest's level in the same poll (the End's clock); the
admin lookups missed the players of the level held aside; and `/locate`
told every operator, where Java answers only its caller.

<a id="v112-command-discovery"></a>

**Command discovery (owner approval 2026-12-19, DEF-03).** Implemented,
unverified ([record](verification/2026-12-19-v1.12-command-discovery.md)).
`/help` lists the caller's commands and `/help <command>` shows usage in
single-player, over LAN and at the dedicated console. The CLI agent keeps
its own help. Chat uses the same visibility rules for its keyboard and
mouse suggestion list. Clicking a `/locate` result prepares an editable
`/tp` command. The LAN host checks guest permissions even during network
polling, when the connection list is temporarily empty. Protocol 21 uses
tags 56 and 57 for suggestion lists. Content IDs, saved fields and world
generation stay unchanged.

In a world opened to LAN, only the host can use `difficulty`, `gamerule`,
`seed` and `setworldspawn`, even inside `execute` or `return`. Direct
`/time` and `/weather` also require the host console. A guest's direct
`/say` sends no announcement on either kind of server. Help and
suggestions omit commands where they have no effect.

<a id="enhanced-graphics-2026-12-20"></a>

**Enhanced graphics after v1.12 (owner request, 2026-12-20).**
Implemented, unverified ([design](graphics.md),
[record](verification/2026-12-20-enhanced-graphics.md)). The owner asked
for a large graphics overhaul, which replaces the
[2026-12-13 audit](verification/2026-12-13-graphics-rendering-audit.md)'s
advice to hold back global bloom. Enhanced draws the world in HDR and adds
ambient occlusion, bloom, light shafts, longer sun and moon shadows, water,
surface detail, sky and weather, waving plants and coloured block light.
Each has its own setting. These are VoxelCraft choices with no Java
counterpart. Classic stays the picture compared with Java and doesn't
change. World light, saves, IDs, the simulation and the LAN protocol are
unchanged. No release number or requirement state changes here.

<a id="enhanced-graphics-2026-12-21"></a>

**Enhanced graphics, round 2 (owner request, 2026-12-21).** Implemented,
unverified ([design](graphics.md#round-2),
[record](verification/2026-12-21-enhanced-graphics-round-2.md)). The owner
asked for a second round of effects: temporal smoothing with a Render
Scale, motion blur, screen reflections, flowing water and lava, heat haze,
volumetric clouds, a richer night sky, eye adaptation, depth of field, lens
flare, colour grading, dynamic lights, volumetric fog, more particle and
surface detail, and contact and coloured shadows. Eight tracks built them
on one shared foundation, each with its own setting. By default Enhanced
now draws screen reflections, volumetric clouds and fog, dynamic lights,
particle detail, contact and coloured shadows, heat haze and eye
adaptation, and a frame of the `survival` scene takes 4.89 ms on the
record's rented card against 3.10 before. Temporal smoothing, motion blur,
depth of field, lens flare and colour grading are off until chosen. These
are VoxelCraft choices with no Java counterpart, apart from the moon's
phase, which follows Java's count. Classic stays the picture compared with
Java and doesn't change. World light, saves, IDs, the simulation and the
LAN protocol are unchanged. Not yet played, and not seen on macOS, Windows
or integrated graphics. No release number or requirement state changes
here.

<a id="three-month-build"></a>

**Three-month build, 2026-12-21.** The release plan gives an order
without calendar dates. These three milestones group follow-up work
on the earliest unreleased build, 1.12.0, by dependency. All three are
integrated from `86aa3842`. The [implementation and check records](verification/2026-12-21-three-month-build.md)
identify the tested paths and remaining gaps. No release date, version
or requirement status changes here.

| Month | Changes | Evidence |
| --- | --- | --- |
| 1 | DEF-05 and UX-05b. Failed pack changes leave the running world intact. Startup can recover an existing world with built-in data. Old pack generations retire once their readers finish. | [Reload and recovery](verification/2026-12-21-pack-reload.md), [pack lifetime](verification/2026-12-21-pack-ownership.md) and [saving and reopening worlds from the 1.0, 1.8, 1.10 and 1.11 release writers](verification/2026-12-21-release-save-compatibility.md). |
| 2 | [STR-03](restructuring.md#str-03--shared-gameplay-actions-and-session-ownership), PLY-04, AUT-04/05 and MOB-06. Share workstation transactions. Apply the live anvil tag to menu clicks, controller renaming and one-shot commands. Release seats, open inventories and merchant claims on departure. Send missing mob appearance to guests. | [Inventory and trade actions](verification/2026-12-21-shared-workstations.md), [death, travel and disconnect](verification/2026-12-21-player-departure.md) and [LAN appearance](verification/2026-12-21-lan-appearance.md). |
| 3 | MOB-02, BLD-05, AUT-04c, DEF-03 and DEF-05. Use navigation for rams, handle deferred container loot on access, support sign actions, resolve written pages, apply lore, place and copy block data, use more pack tags and support brewing and loot providers. | [Movement](verification/2026-12-21-navigation.md), [containers](verification/2026-12-21-container-loot.md), [signs](verification/2026-12-21-sign-interactions.md), [books and lore](verification/2026-12-21-books-lore.md), [placement and copying](verification/2026-12-21-three-month-build.md#placing-a-block-with-stored-data), [tags](verification/2026-12-21-gameplay-tags.md) and [recipes and slot sources](verification/2026-12-21-pack-reload.md). |

Update hosts and guests together. Protocol 22 carries mob appearance
in State (tag 5), sign edits in tag 60 and lectern pages in tag 61.
Tag 59 remains unused. The build allocates no block, item, state or
terrain generation IDs.
The scope leaves the [v1.12 plan](#v112-plan-2026-12-14)'s outstanding
owner decisions, independent split-screen dimensions and internet
hosting outside this build.

<a id="v113-plan-2026-12-22"></a>

**v1.13 plan: mods (owner request, 2026-12-22).** The owner asked for the
next big thing, built by a swarm, and left the choice to the integrator.
Mod and plugin APIs (DEF-06) are the last side feature with nothing built.
Java Edition has no official mod API, so the [design](mods.md) is a
VoxelCraft choice. It says what a mod is, what it can do and what it can
never do, and it is the contract between the tracks. A game without mods
must behave and save exactly as 1.12 does. Building it while v1.12 waits for
the owner's play is the one waiting version
[§7](#7-feature-completion-and-release-policy) allows.

Each track works in its own worktree and Boat sandbox, allocates only from
its [reservation](architecture.md#v113-track-reservations), checks its work
with tests (save and reload evidence where state is saved), and writes a
record under `docs/verification/`. The integrator updates this plan, the
[inventory](requirements.md) and the release notes, bumps the version to
1.13.0 and the LAN protocol to 23 once, and merges the tracks into one pull
request.

First wave, which the others build on or which needs nothing from them:

0. **Runtime and loader**: finding, reading and refusing packages; wasmi
   with fuel and memory limits; the interface, the operation table, the
   event queue and before events; `log`, `events`, `storage`, `timer` and
   `game`; mods started, ticked, saved and stopped by the game and the
   dedicated server; `--mods-dir`, `--no-mods`, `mods.json`. Implemented,
   unverified (2026-12-22,
   [record](verification/2026-12-22-v1.13-track-0-runtime-and-loader.md)).
1. **Custom blocks and items**: definitions, numbers assigned at launch,
   the block and item tables filled before anything reads them, behaviour
   (hardness, tools, shapes, sounds, light, drops, facing), saves by name
   and placeholders for missing mods. Implemented, unverified (2026-12-22,
   [record](verification/2026-12-22-v1.13-track-1-blocks-items.md)); mod
   blocks and items have no statistics.
2. **Java 26.4.1**: compare it with 26.4, follow every change and make it
   the reference. Implemented, unverified (2026-12-22,
   [record](verification/2026-12-22-v1.13-track-2-java-26-4-1.md)): only
   the 135-degree field of view limit applied.
3. **Custom mobs**: named variants of existing mobs with their own texture,
   attributes, loot, spawning and spawn egg, steered by scripted intents;
   the movement speed attribute, which mobs ignored before. Implemented,
   unverified (2026-12-22,
   [record](verification/2026-12-22-v1.13-track-3-custom-mobs.md)).
4. **Screens and sounds the engine lacks**: chest-like menus that belong to
   no block, for the host, split-screen seats and guests; dialogs shown to
   and answered by the right split-screen seat; any sound played by its
   name, a resource pack's own included. Implemented, unverified (2026-12-22,
   [record](verification/2026-12-22-v1.13-track-4-menus-dialogs-sounds.md)).

Second wave, on tracks 0 and 1:

5. **Events**: every event of the design, for every kind of player and
   every level. Implemented, unverified (2026-12-22,
   [record](verification/2026-12-22-v1.13-track-5-events.md)).
6. **World, entity and mob operations**, custom mob operations included.
   Implemented, unverified (2026-12-22,
   [record](verification/2026-12-22-v1.13-track-6-world-entity-mob-operations.md)).
7. **Commands and scores**: commands a mod registers, with typed arguments,
   permission levels, help and suggestions everywhere commands run;
   `command.run`; scoreboards, sounds and particles. Implemented,
   unverified (2026-12-22,
   [record](verification/2026-12-22-v1.13-track-7-commands-scores.md)).
8. **Mod packs and art**: a mod's `data/` and `assets/` as packs; its block
   and item textures and models; its names in recipes, loot tables, tags,
   commands and creative tabs. Implemented,
   unverified (2026-12-22,
   [record](verification/2026-12-22-v1.13-track-8-packs-and-art.md)).
9. **Mods screen and worlds**: the list with details, errors and switches;
   the prompt for a world whose mods are missing; Safe Mode. Implemented,
   unverified (2026-12-22,
   [record](verification/2026-12-22-v1.13-track-9-mods-screen-and-worlds.md)).
10. **Client mods**: HUD, keys and the client half's own operations.
    Implemented, unverified (2026-12-22,
    [record](verification/2026-12-22-v1.13-track-10-client-mods.md)).
11. **Multiplayer**: the mod list in the handshake, clear refusals, messages
    between a mod's halves, and mods in the server list. Implemented,
    unverified (2026-12-22,
    [record](verification/2026-12-22-v1.13-track-11-multiplayer.md)).
12. **SDK and examples**: the Rust crate, example mods that together use
    every group, `--check-mod`, a guide for authors and a CI job. The crate
    has a function for every operation and a type for every event, and there
    are seven examples. Implemented, unverified (2026-12-22,
    [record](verification/2026-12-22-v1.13-track-12-sdk.md)).
13. **Player, dialog and menu operations**, split off from tracks 6 and 10 on
    2026-12-22 to make them smaller. Implemented, unverified (2026-12-22,
    [record](verification/2026-12-22-v1.13-track-13-players-dialogs-menus.md)).
14. **Every block's properties**, added on 2026-12-22 after the integration
    review found blocks whose states mods couldn't tell apart: commands, data
    packs and mods name every state of a block by Java's properties, and a
    block set without properties is Java's default state. Pillars, trapdoors
    and rails are placed as Java does. Implemented, unverified (2026-12-22,
    [record](verification/2026-12-22-v1.13-track-14-block-properties.md)).

All fifteen were merged on 2026-12-22. Two reviews of the result, one where
the tracks meet and one for hostile mods and guests, found 18 faults, all
fixed ([integration](verification/2026-12-22-v1.13-integration.md)).

Out of scope: native code or JVM mods, Minecraft mod formats, an online mod
list or downloads, sending mods to guests, new mob bodies and animations,
custom dimensions and world generation (FE-01, FE-02), and mods written
without WebAssembly beyond content files.

<a id="v113-known-gaps"></a>

Known gaps of v1.13, for a later version. Each is in the record of its
track:

- **Older than v1.13.** [v1.14](#v114-plan-2026-12-22) closes most of these:
  its tracks 1, 3, 6 and 16 take the barrel, the torches, turned blocks on
  pistons, the rails, the first tick of a fall, `/locate`'s speed and the
  crossbow's id. The game doesn't keep every property Java's blocks
  have, such as a barrel's `open` or the side a torch hangs on; commands take
  them without effect ([record](verification/2026-12-22-v1.13-track-14-block-properties.md)).
  The game's own facing blocks may be drawn turned to the north while a piston
  moves them. A rail put beside the middle of a straight plain track bends the
  track, which Java leaves straight (same record).
  After a teleport into the air the first tick of the fall isn't counted, so
  a drop of a whole number of blocks can hurt a point less. This hasn't been
  compared with Java yet
  ([record](verification/2026-12-22-v1.13-integration.md#ci-on-the-pull-request)).
  `/locate` takes 1.5 to 7 seconds for ancient cities, trail ruins and
  trial chambers. A loaded crossbow is named `minecraft:charged_crossbow`,
  which isn't one of Java's ids.
- **Mods' content.** The special crafts (decorated pots, firework stars,
  shield patterns, copied books, extended maps) take the game's own items
  only. Selectors, entity type tags, advancements and statistics see a
  custom mob as the kind it is based on. Mods' blocks and items have no
  statistics, and a spawner can't hold a custom mob.
- **Mods' code.** Thrown items, fireballs, rockets, falling blocks and
  lightning have no UUID and so no `entity.spawned`. A guest still sees
  their own chat line when a mod refuses it. A mod isn't told how many
  events were dropped in a flood. What happens later because of a guest,
  such as TNT lit by redstone they placed, doesn't count as their doing, so
  a mod pays for it itself. A custom click in chat reaches no mod; only
  those in dialogs do. `particle` can't show the kinds the game doesn't draw
  yet, such as `dust`.
- **The Mods screen.** A change needs a restart of the game, and a mod that
  a player removed for good stays in the world's record.

<a id="v114-plan-2026-12-22"></a>

**v1.14 plan: everyday Java, world types and textured mobs (owner request,
2026-12-22).** The owner asked for the next big steps in the project and left
the choice to the integrator. Java 26.4.1 is still the latest release (checked
2026-12-22, [§1.2](#12-reference-version-policy)). The
[gap audit](verification/2026-12-22-gap-audit.md) lists each gap with Java's
behaviour and where the game stands, and names the track that takes it.

When work began, v1.12 was a draft and v1.13 was merged but unplayed, so
v1.14 was a third version awaiting the owner's play.
[§7](#7-feature-completion-and-release-policy) allows one.
The integrator read the owner's request as lifting that limit for
v1.14, as on 2026-11-12. Further work waits for the owner's play.
That reading is the owner's to change.

Each track works in its own worktree and Boat sandbox, checks every item
against the Java 26.4.1 source before changing anything, allocates only from
its [reservation](architecture.md#v114-track-reservations), tests its work the
way a player reaches it (save and reload evidence where state is saved) and
writes a record under `docs/verification/`. A second agent then tries to break
each track before it is merged. No track changes what an existing world
generates: a new world still uses generation 12, and a world of the default
type saves no new line. The integrator updates this plan, the
[inventory](requirements.md) and the release notes, bumps the version to
1.14.0 and the LAN protocol to 24 once, and merges the tracks into one pull
request.

First wave:

0. **World options, groundwork**: one type for a world's type and settings and
   its structures switch, saved, sent to guests and handed to every generator;
   a sea level per world. Implemented, unverified (2026-12-22,
   [record](verification/2026-12-22-v1.14-track-0-world-options.md)).
1. **Blocks that hang, lie and turn**: torches and soul torches on walls, with
   Java's torch model; deepslate and muddy mangrove roots on their side;
   petals' facing and amounts; open barrels; blocks keeping their facing while
   a piston moves them; parallel rails. Implemented, unverified (2026-12-22,
   [record](verification/2026-12-22-v1.14-track-1-wall-torches-and-turned-blocks.md)).
2. **Leaves and growth**: placed leaves stay and cut-off leaves decay by
   random ticks; cactus growth and support; ice melting; bone meal on grass
   and moss; bamboo; dirt paths; every soil a shovel or hoe turns.
   Implemented, unverified (2026-12-22,
   [record](verification/2026-12-22-v1.14-track-2-leaves-and-growth.md)).
3. **Hazards, lava and the void**: suffocation, cactus, berry bushes, magma
   and campfires for players and mobs; Nether lava; the basalt generator;
   falling out of the world; cramming; the first tick of a fall. Implemented,
   unverified (2026-12-22,
   [record](verification/2026-12-22-v1.14-track-3-hazards-lava-void.md)).
4. **Nights**: Java's bed rules, sleep counted per dimension, villagers turned
   out of beds, village sieges. Implemented, unverified (2026-12-22,
   [record](verification/2026-12-22-v1.14-track-4-nights.md)).
5. **Small mob rules**: lighting creepers, horses and carrots, mounts under
   water, turtle eggs, portal piglins, jockeys, sheep colours by climate,
   Halloween, pets' death messages, trader llamas as mounts. Implemented,
   unverified (2026-12-22,
   [record](verification/2026-12-22-v1.14-track-5-small-mob-rules.md)).
6. **Items and tooltips**: attribute and "When Applied" lines, stacks' own
   modifiers, potion colours and effects, the loaded crossbow's id, wearing a
   carved pumpkin. The PR review also covered intangible arrow pickup and
   when a bow or crossbow starts its custom cooldown. Implemented, unverified (2026-12-23,
   [record](verification/2026-12-22-v1.14-track-6-items-and-tooltips.md)).
7. **Hands, view and HUD**: shield, brush, spyglass and horn poses, the
   totem's animation, views inside blocks, fluids and pumpkins, the hotbar's
   pop and names, name tags of sneaking players, the Tab list's heads and
   ping. Implemented, unverified (2026-12-22,
   [record](verification/2026-12-22-v1.14-track-7-hands-view-hud.md)).
8. **Particles**: what Java's blocks and entities give off. Implemented,
   unverified (2026-12-22,
   [record](verification/2026-12-22-v1.14-track-8-particles.md)).
9. **Keys, debugging and spectators**: screenshots, the F3 keys and text, the
   game mode switcher, hitboxes and chunk borders, the spectator menu and
   seeing through a mob. Implemented, unverified (2026-12-22,
   [record](verification/2026-12-22-v1.14-track-9-keys-debug-spectators.md)).
10. **Textured mobs, golems and illagers**: iron, snow and copper golems,
    witch, pillager, vindicator, evoker, illusioner, vex, ravager.
    Implemented, unverified (2026-12-22,
    [record](verification/2026-12-22-v1.14-track-10-textured-golems-illagers.md)).
11. **Textured mobs, monsters and bosses**: slime and sulfur cube with every
    cube's squash and stretch, silverfish, phantom, guardians, shulker,
    breeze, creaking, warden, wither, Ender Dragon. Implemented, unverified
    (2026-12-22,
    [record](verification/2026-12-22-v1.14-track-11-textured-monsters-bosses.md)).
12. **Textured mobs, land and air**: cat, ocelot, fox, parrot, goat, bee, bat,
    polar bear, panda, armadillo, allay, sniffer, happy ghast, wolf armour.
    Implemented, unverified (2026-12-22,
    [record](verification/2026-12-22-v1.14-track-12-textured-land-air.md)).
13. **Textured mobs, water and boats**: cod, salmon, tropical fish,
    pufferfish, squids, dolphin, axolotl, turtle, tadpole, frog, boats and
    rafts. Implemented, unverified (2026-12-22,
    [record](verification/2026-12-22-v1.14-track-13-textured-water-boats.md)).

Second wave, on track 0:

14. **Superflat**: layers, presets, structures, features and lakes.
    Implemented, unverified (2026-12-22,
    [record](verification/2026-12-22-v1.14-track-14-superflat.md)).
15. **Large Biomes, Amplified and Single Biome.** Implemented, unverified
    (2026-12-22,
    [record](verification/2026-12-22-v1.14-track-15-noise-world-types.md)).
16. **Structures switch, Bonus Chest, server settings and Debug Mode**, and
    `/locate` searching outwards. Implemented, unverified (2026-12-22,
    [record](verification/2026-12-22-v1.14-track-16-structures-bonus-chest-debug-locate.md)).
17. **Create New World**: World Type, Customize and its three screens, the two
    switches, and Re-Create. Implemented, unverified (2026-12-22,
    [record](verification/2026-12-22-v1.14-track-17-create-world-screens.md)).
18. **CI and test reliability**: issue
    [#203](https://github.com/BrendanH18/VoxelCraft/issues/203) and tests that
    wait for a clock instead of an answer. Implemented, unverified
    (2026-12-22,
    [record](verification/2026-12-22-v1.14-track-18-ci-and-tests.md)).

Added on 2026-12-23, once the others were together:

19. **Everything else still drawn as boxes**, on Java's models with original
    textures. Arrows, tridents, thrown items, rockets, hooks with their lines
    and experience orbs. Implemented, unverified (2026-12-23,
    [record](verification/2026-12-23-v1.14-track-19-flying.md)). Minecarts,
    item frames, paintings, armor stands, End crystals, leads, lightning and
    beams. Implemented, unverified (2026-12-23,
    [record](verification/2026-12-23-v1.14-track-19-standing.md)).

**Leftovers** the tracks' records had listed as open, taken up the same day,
all implemented, unverified:
[spawners, cactus, fireballs, campfires and item names](verification/2026-12-23-v1.14-leftovers-looks.md);
[what fluids wash away, what falling blocks land on and sneaking with empty hands](verification/2026-12-23-v1.14-leftovers-fluids.md);
[spectators' menus, portals and cameras](verification/2026-12-23-v1.14-leftovers-spectators.md);
and the features of
[flat worlds of the Nether's and the End's biomes](verification/2026-12-22-v1.14-track-14-superflat.md).

All twenty were merged on 2026-12-23. A second agent tried to break each track
before it went in, eleven more read the joined code where the tracks meet, and
what they found is fixed or listed below
([integration](verification/2026-12-23-v1.14-integration.md)).

<a id="v114-known-gaps"></a>

Known gaps of v1.14, for a later version. Each is in the record of its
track:

- **Needs a new terrain generation.** Structures' torches still stand on the
  floor where Java hangs them on walls. Some trunks stand on leaf litter, ice
  caves have glow lichen and magma where Java's have none, mineshafts stand in
  water, and a Nether fortress is missing where a bastion was turned away in
  basalt deltas. The torches round a plains village's lamp hang beside its
  post, a block under the lamp.
- **Blocks.** Pale moss carpets have no sides, so bone meal on one does
  nothing. Leaves know their distance only as near or cut off, and leaves that
  never had a log don't decay, so builds in older worlds stay. Lava has no
  slower rise and no sideways spread while it falls between three sources.
  Sideways deepslate has one look where Java picks from four, and the sides of
  hay, basalt, bone blocks, purpur pillars and Nether stems keep their grain
  upright when they lie down. About 156 blocks take no texture from a resource
  pack. `/clone` leaves a campfire's food behind, and a spawner keeps only the
  kind of its mob.
- **Items.** 65 item components are refused with a message, among them
  `jukebox_playable`, `instrument` and the data of placed blocks and spawned
  mobs; the [items
  record](verification/2026-12-22-v1.14-track-6-items-and-tooltips.md) names
  them all. `tooltip_style` is kept and not drawn. Of the pictures a worn item
  can lay over the view the game has three. About forty items, such as leads,
  name tags, raw meat and ores, still share a plain round picture.
- **Mobs.** Bodies push each other whatever a team's collision rule says.
  Copper golem statues keep their own shape beside the textured golem. Striders
  take no damage from a fall on land, and a landing minecart hurts nobody.
  Armor stands have no arms, poses or small size. Boats turn once a tick
  instead of smoothly, chests are never Christmas chests, and a minecart told
  to show an enchanting table or a conduit lacks its moving part. In a
  dimension with only LAN guests in it, boats and minecarts don't move by
  themselves.
- **View.** Names below 32 blocks show with F1 pressed for mobs. The spear in
  the hand is the item's own picture. A mob 3 to 4.5 blocks away doesn't cover
  the block behind it, except for spectators, who lose sight of a creature that
  goes through a portal.
- **Worlds.** Debug Mode has no barrier floor and leaves out the twelve blocks
  and 42 entity types the game lacks; the blocks are in the [v1.15
  proposal](#v115-proposal). Features of one chunk of a flat world don't see
  their neighbours', so plants that lose their hold are taken out. A flat world
  of a heavy biome is slower to make than a Default one.

Out of scope: the audit's "Later" and "For the owner" lists, a new terrain
generation, and everything in the proposal below.

<a id="v115-proposal"></a>

### v1.15 plan · Worlds made by players

Work began on 2026-12-24, after the [scouting notes](verification/2026-12-22-v1.15-scouting.md)
and v1.14's integration. All three parts are in the 1.15.0 build.
See the [ID reservations](architecture.md#v115-id-reservations),
[integration record](verification/2026-12-24-v1.15-integration.md)
and [combined checks](verification/2026-12-25-v1.15-integration.md).

- **Custom dimensions** use data packs and mods to make new levels on
  VoxelCraft's own terrain (FE-01). The first integrated changes cover
  opening a level on demand, generation, typed environment rules, saves,
  `/execute in`, portals, personal and world spawns, maps and the LAN login.
  [Mod commands](mods.md#running-commands) follow the world spawn into
  custom levels, even when an earlier command in the same batch moved it.
  A pack selection that adds dimensions with custom noise, features or
  biomes fails with a diagnostic. Changes to level definitions take effect
  when the world reopens. If both copies of a dimension's level file
  are damaged, [recovery](saves.md#interrupted-and-damaged-saves) preserves
  containers and entities stored in intact region records.
  [End gateways](verification/2026-12-24-v1.15-gateways.md)
  use known exits within their level. Only the built-in End creates
  missing exits.
- **Map making** brings barriers, lights, structure blocks and structure
  voids, jigsaws, the [debug stick](map-making.md#edit-a-block-with-the-debug-stick),
  `/summon` across entity types, entity flags and displays. [Mounts](verification/2026-12-24-v1.15-structure-mounts.md)
  keep their owners, equipment and cargo through commands and template
  placement. The five blocks, [jigsaw editor](verification/2026-12-24-v1.15-jigsaw.md)
  and [display entities](verification/2026-12-24-v1.15-display-entities.md)
  are integrated. Each Creative operator can use the
  [Operator Utilities tab](verification/2026-12-24-v1.15-operator-seats.md)
  on their own screen. Templates can carry [machine inventories](verification/2026-12-24-v1.15-structure-inventories.md),
  [banner patterns, hive occupants and head profiles](verification/2026-12-24-v1.15-structure-block-data.md)
  and entities. [Crafters, shelves and campfires](verification/2026-12-24-v1.15-structure-machines.md)
  keep their saved state under strict placement. [Scheduled block ticks](verification/2026-12-25-v1.15-placement.md)
  follow the source area of a clone. A strict paste can also leave a
  block idle across a restart. A [retracting piston](verification/2026-12-25-v1.15-placement.md#what-supports-a-block-during-retraction)
  keeps its stationary face for redstone, attachments and wall shapes.
  [Jukeboxes and chiseled bookshelves](verification/2026-12-25-v1.15-jukebox.md)
  keep the block properties and their contents separately. Saved
  [structure block pulses](verification/2026-12-24-v1.15-structure-pulses.md)
  can run after a reload. A pass admits up to eight pulses sharing a
  64-chunk loading limit. Detect reads saved corners without starting
  their redstone or entities. [Jigsaw placement](verification/2026-12-24-v1.15-jigsaw-projection.md)
  processes blocks before projecting them onto terrain and checks the
  destination chunks of rotated entities before placing any piece.
  Commands cover all 161 summonable IDs in the
  26.4.1 registry, including [objects and vehicles](verification/2026-12-24-v1.15-summon-objects.md)
  and the [giant](verification/2026-12-24-v1.15-giant.md).
  [Entity flags](verification/2026-12-24-v1.15-entity-flags.md) also apply
  to [projectiles and short-lived objects](verification/2026-12-24-v1.15-object-flags.md).
  [Mob conversions and buckets](verification/2026-12-24-v1.15-conversions.md)
  keep the fields the new mob or item can carry. Each type supports a
  subset of the reference NBT fields.
  Projectiles keep the original owner's UUID through mob conversions,
  portal travel and saves. A shulker bullet can still identify a
  player in another loaded level. It forgets a missing target on its
  first running tick.
  `execute on origin` can follow that UUID into another loaded level.
  A player named by UUID can claim a restricted drop on arrival, and
  active projectiles and clouds find that player again after a join or reload.
  [Mods](mods.md#entity) can find falling blocks, projectiles and clouds
  and change them using the UUIDs command selectors return.
  [Debug Mode](gameplay.md#debug-mode) now has a barrier floor and
  shows the new states in the grid. The test blocks remain outside
  this build.
- **Independent controller and CLI players** can stay behind when the
  host travels. Controls, menus, commands and sounds follow each player
  into their own level. Each profile saves its last level. [Mounted parties](verification/2026-12-24-v1.15-guest-vehicles.md)
  can also travel without the host. [Split screens](verification/2026-12-24-v1.15-split-views.md)
  keep each player's place in the window through loading and credits.
  The game streams each visible level once, even when several players
  share it. The [workshop and observatory](verification/2026-12-25-v1.15-integration.md#player-input-travel-and-capture-timing)
  exercise separate levels, saving and reconnecting two controllers
  in reverse order.

**M7 exit:** all mandatory core rows are Verified; every remaining exception/
deferral is explicit; current stable Java scope has been reconciled;
fresh-world and long-session acceptance passes are recorded; save migration/
stability and distribution are checked. No unresolved core
correctness, acquisition, persistence or release-blocking performance
defects. (The reference M5 performance gate across the scene suite was
dropped from the exit by the owner on 2026-11-27; reported performance
problems are the measure.)

## 6. Performance acceptance

The owner then asked for a game that feels ten times lighter and snappier,
with cleaner menus (2026-12-16). On a rented GPU a launch reaches its first
frame in 1.48 s instead of 4.20 s, without the 2 s loading screen that
followed, and a paused world takes a tenth of the processor time. The menus
now look plainer than Java's by the owner's choice. It hasn't been measured
on the reference Mac or played yet. See the
[record](verification/2026-12-17-launch-and-menus.md), which lists every
difference from Java.

On 2026-12-16 the owner asked for the game to run ten times faster. Loading
the world got 6.5 times faster on Boat at view distance 8, 9 times at 12 and
16 times at 16 (33.0 s to 2.05 s). On a rented GPU the frame rate rose 2.4
times at view distance 8 and 3.3 times at 16, and ticks take 23–38% less
time. All 170 generation, lighting, meshing and simulation digests pass. It
hasn't been measured on the reference Mac. See the
[measurements](verification/2026-12-16-loading-ticks-and-drawing.md).

After the 1.0 tag, median cold streaming at Overworld spawn (view distance
12) fell from 19.85 s to 7.53 s on Boat. The central and outer End views
took 65% and 63% less time at view distance 8, and the outer islands took
95% less at view distance 16 (65.4 s to 3.4 s). All 110 generation, lighting, meshing and
simulation digests passed. See the [measurements](verification/2026-12-01-v1.0-streaming.md).

### 6.1 Reference configuration and frame-time gate

Releases no longer record frame-time runs (owner, 2026-11-27;
[current plan](#current-plan--updated-2026-11-13)): performance problems
are reported as GitHub issues. The configuration, gate and procedure below
are how a run is made and judged when one is made, to diagnose a report or
because the owner asks for one.

- Reference M5 MacBook Pro; record CPU/GPU variant, RAM, macOS and build commit.
- Release build, 1920 x 1080 **physical render pixels**, 256-block view range.
  Simulation distance is the game's default 10 chunks (160 blocks), recorded
  with each run (owner, 2026-10-17). Java comparisons state the distance
  each side used.
- Normal intended visual/audio settings, full in-scope gameplay, no hidden
  entity/particle/content removal. Record all options.
- VSync/frame caps disabled for measurement. Native-resolution runs are
  reported separately; don't substitute logical Retina window dimensions.
- Frame-time gate (owner, 2026-11-14): **the game's own frames reach a 1%
  low of at least 120 FPS** (the reciprocal of the mean of the slowest 1% of
  frame times) **with p99 at most 8.33 ms**, in every scene, streaming
  included. It is measured with the offscreen suite
  (`tools/benchmark_scenes.py --offscreen`): each frame is drawn into an
  offscreen image of the same size and nothing is presented, so a frame
  takes the longer of the CPU's and the GPU's time and the display plays no
  part. Also record average, p50, p95, p99, worst frame and any distinct
  hitch. These statistics are complementary, not interchangeable.
- Windowed suite: the same scenes run in a normal window and fail only on
  a stall, **any frame over 50 ms**. A windowed frame can't
  beat the 120 Hz display, and the macOS compositor appears to return
  drawables once per refresh, so windowed 1% lows sit around 80–165 FPS
  whatever the game does ([record](verification/2026-11-14-drawable-wait.md)).
- Until 2026-11-14 the gate was a 1% low of 240 FPS and p99 of 4.17 ms on
  windowed frames, with a separate streaming budget (no frame over 50 ms,
  p99 at most 8.33 ms; owner, 2026-10-17) and stretches of 8.33 ms display
  pacing left uncounted (owner, 2026-10-17). The owner replaced it after the
  drawable waits were traced to the compositor; the new gate covers the
  streaming budget in both suites. Older records judge runs by the old gate.
- Measure cold streaming and interaction stalls separately; don't discard
  them to present steady-state numbers as whole-session performance.
- A run's per-scene results go in `benchmarks/results/` and its
  verification record. The raw per-frame samples of the runs up to
  2026-11-18 were removed from the checkout on 2026-12-18 and stay in git
  history ([`benchmarks/results` at `e39b4969`](https://github.com/BrendanH18/VoxelCraft/tree/e39b49693e82a1133aa7a3b53a20db1949cba79c/benchmarks/results)). A scene whose 1% low or p99 is worse than the
  previous recorded run needs a profile and either a fix or a written
  reason in that record.
- From the 2026-11-09 audit until 2026-11-27, every release had to record
  a run at the commit to be tagged, and no version could be tagged
  unmeasured (between 2026-10-16 and 2026-10-29 the `building` scene's 1%
  low had fallen from 261–273 to 229 with nobody looking). The owner
  dropped that rule on 2026-11-27.

Use a consistent power/thermal setup, a warm-up period, at least three
60-second measured runs per steady-state scene and a longer streaming route.
Publish per-scene results, not only an average across easy and hard scenes.
An offscreen origin sweep or meshing microbenchmark alone cannot pass the
gate; only the offscreen scene suite with its windowed companion can.

### 6.2 Representative scenes and systems

Cover open terrain, dense forests, mountains, underground caves, oceans/
monuments, villages/raids, Nether forests/basalt deltas, the dragon fight,
weather, busy farms/redstone/storage and normal menus/inventory overlays.
Specify reproducible mob counts, activity, weather and interaction sequences.

Measure:
- CPU/GPU frame times and render submission/upload costs.
- Fixed-step simulation latency; meet 20 Hz without dropped gameplay ticks.
- Generation, decorations, lighting and meshing per chunk, including cold
  feature-heavy biomes and structures.
- Streaming movement and rapid edits/explosions/fluid changes.
- Save/load time, memory use and bounded cache/queue growth over a long session.
- Native-resolution and longer-view-distance scaling, reported separately.

Set system budgets from the measured baseline and profile bottlenecks.
A proposed internal tick-time budget must not replace the frame-time gate
or the no-skipped-ticks requirement. Compare against the selected Java
reference at equivalent view/simulation distances and scenes when making
relative performance claims.

## 7. Feature completion and release policy

For every individual feature, all applicable checks must pass:

1. **Reference correctness:** documented selected-version behavior and meaningful
   comparison/regression cases, including edge conditions.
2. **Survival completeness:** acquire it without cheats; craft/process, use,
   repair and dispose of it correctly. No essential input is creative-only.
3. **Integration:** tool/loot/enchantment, inventory/container/automation,
   light/physics/AI and relevant existing input paths agree.
4. **Player testing:** interact through the normal UI and controls. Inspect
   appearance/animation and listen to sound; a screenshot or constructor
   test alone is insufficient. The owner's own ordinary play is this
   evidence (owner, 2026-10-22): there is no formal checklist pass or
   physical-controller session; controller and CLI paths rely on the
   automated adapter tests, and problems found in play go back to the agents.
5. **Persistence:** save/restart and unload/reload relevant state, including
   interrupted work, carried components, scheduled actions and cleared loot.
6. **Performance:** no unbounded caches/queues or unexplained regressions.
   The owner's play is the performance evidence (owner, 2026-11-27); a
   frame-time measurement is needed only to diagnose a reported problem.
7. **Delivery evidence:** record the commit, scope, test results, manual
   steps/captures and remaining differences; update the requirement state.

The audit added two release steps, after v0.16 (now part of v0.14) was
merged with its record saying "Not run: the game". A third, an agent
playing each version (scripted scenes and hands-on through computer use)
before the owner, was removed by the owner on 2026-11-14: the owner's own
play is enough, and no release waits for an agent play-through or for any
computer-use run. Agents may still use scripted captures while building a
feature; they are not a release step.

- ~~**A frame-time run is recorded**, as [§6.1](#61-reference-configuration-and-frame-time-gate)
  required.~~ Dropped by the owner on 2026-11-27: releases no longer record
  one, and performance problems come in as GitHub issues.
- **At most one version waits.** While a version is implemented and waiting
  for the owner's play, agents may work ahead on the next one where its
  dependencies allow, as the release plan says. They don't start a third:
  three unplayed versions is how 60,000 lines reached `main` unseen. This
  limit is the audit's; the owner can lift it for a given release. The
  owner's 2026-11-12 request for 5,000 features is read as lifting it for
  that push ([current plan](#current-plan--updated-2026-11-13)).

Source changes go through [the repository's checks](../AGENTS.md#before-handing-work-back):
targeted checks on Boat while working, then CI's full suite on the pushed
commit (owner, 2026-11-22). Linux, macOS and Windows run library, binary and
integration tests in parallel. Clippy shares the binary runner on macOS
and runs separately elsewhere. Headless Linux also tests
24,000 storage operations and compares long contraption runs across unloads
and restarts. The [CI timing target and measurement](development.md#checks)
include all required checks. Also run the applicable benchmark/player/save checks CI doesn't.
Tests that merely mirror the implementation do not establish Java correctness.

Minor releases can contain completed subsets of the roadmap, but shipped
features must meet their defined contract. Label omitted members and
approved scope limits explicitly. Don't publish a half-functional item or
system as complete simply because its partial code builds.

There are no promised dates. Version numbers follow the [release plan](#release-plan);
a version ships when its scope is verified, and unfinished work moves to a
later version rather than shipping incomplete.
Keep roadmap updates reviewable alongside implementation changes and release
notes.

## 8. Final acceptance record for 1.0

- [x] Current stable Java reference and exact core scope recorded. (2026-11-25: Java 26.3 is still the current stable release, with 26.4 at its first pre-release; the scope is unchanged, see the [v1.0 plan](#v10-plan-2026-11-25).)
- [ ] Every mandatory core feature individually Verified with evidence. (2026-11-28: every core row is Implemented, unverified except BLD-05c, Partial while the last block models are drawn; the owner's play of the 1.0 build verifies rows by the [§2 rule](#2-status-and-tracking-rules).) (2026-11-29: the owner's play of `1d3d4b2` moved 18 rows to Verified, 21 in all; 103 stay Implemented, unverified because their records name remaining Java differences, and BLD-05c stays Partial. See the [inventory](requirements.md).) (2026-11-30: the [second gap round](#v10-round-2-2026-11-29) is merged; no row is Partial, 104 are Implemented, unverified, 42 of them with nothing open; the owner's next play verifies them by the §2 rule.)
- [x] Side-feature deferrals resolved (boundary approved 2026-10-19, §1.4); fidelity exceptions explicit. (2026-11-28: FE-01 to FE-04 approved; FE-05, one running dimension, proposed and then closed by final Track F11, so no exception remains open.)
- [x] Fresh-world survival progression and continued post-boss play passed. (The owner's play; `tests/progression_paths.rs` checks every acquisition path.) (2026-11-29: the owner played the 1.0 build at `1d3d4b2` and reported that it plays well.)
- [x] Building, exploration, farming, animals, villagers, travel and automation scenarios passed. (2026-11-29: the owner played the 1.0 build at `1d3d4b2` and reported that it plays well.)
- [x] Player-facing interfaces, controls, feedback and original assets reviewed in play. (2026-11-29: the owner played the 1.0 build at `1d3d4b2` and reported that it plays well.) The overnight looks were approved on 2026-11-28.
- [x] Save/restart/unload, migration, interruption and long-session stability passed. (Automated: save fixtures from v0.8 to v0.18 load and resave in `save_compat`, interrupted saves recover, and the 4-hour region-storage soak stays bounded; [Track 1](verification/2026-11-25-v1.0-track-01-saves.md), [Track 3b](verification/2026-11-26-v1.0-track-03b-region-storage.md).)
- Dropped by the owner on 2026-11-27, with frame-time runs for releases ([current plan](#current-plan--updated-2026-11-13)); performance problems come in as GitHub issues:
  - ~~M5 1080p/256-block 120 FPS gate (game's own frames) passed in every required scene, with no windowed stall.~~ (PERF-02 and PERF-03 passed on the [2026-11-16 tag gate run](verification/2026-11-16-tag-gate-run.md).)
  - ~~Streaming/hitch budgets passed; native-resolution and scaling results reported.~~
  - ~~The frame-time runs moved here by the 2026-11-25 exception passed: the offscreen and windowed suites for v0.16, v0.17 and v0.18, PERF-03's streaming budget, v0.11's menu and title run and v0.12's `materials` runs (including the render-distance slowdown the owner first reported for v0.18).~~
- [x] Existing supported-platform checks and installer/update smoke passed. The [1.0 CI run](https://github.com/BrendanH18/VoxelCraft/actions/runs/46559331075) and [tag build](https://github.com/BrendanH18/VoxelCraft/actions/runs/46559357480) passed, including the Windows installer and macOS package smoke tests.
- [x] Existing controller/agent/multiplayer shared-code regressions addressed. (The controller, agent and LAN adapter tests pass in CI on the 1.0 build.)
- [x] Release documentation accurately states delivered scope and remaining limitations. (2026-11-28: the 1.0.0 release notes, rebuilt from the tracks' records and an audit of 0.18's known limitations.) (2026-11-30: refreshed for the second gap round's changes and its remaining limitations.)

Multiplayer and additional side features receive their own roadmap after
this single-player acceptance milestone. They are not prerequisites for 1.0.
