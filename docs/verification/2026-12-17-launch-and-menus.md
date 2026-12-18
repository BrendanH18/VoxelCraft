# Launch, idle use and menus (2026-12-17)

[← Documentation index](../README.md) · [Menu rules](../art-and-ui.md#menus) · [Performance design](../architecture.md#performance-design)

- **Branch:** `t3/lighten-app-snappier-menus`, from `main` at `93752f10`
  ([#198](https://github.com/BrendanH18/VoxelCraft/pull/198)), the base of
  every comparison here.
- **What:** on 2026-12-16 the owner asked for the game to feel ten times
  lighter and snappier, and for cleaner menus. #198 had already sped up world
  loading, ticks and frame rate, so this covers launch, menus, idle use and
  the menus' look.
- **Where measured:** a rented RTX A4000 with 8 vCPU of a Xeon Gold 6133
  (Linux, driver 595.112.13), and Boat `large` sandboxes (8 vCPU, software
  rendering). Compare rows within one table only.
- **Status:** measured and tested as below. Not measured on the reference
  Mac and not yet played by the owner.

## Summary

On the rented GPU, at 1600 × 900 with a 120 Hz display emulated:

| Area | Before | After | Change |
|---|---:|---:|---:|
| Start of the program to the first frame | 4.20 s | 1.48 s | 2.8 times faster |
| Loading overlay over the menu after that | 2 s | 0.25 s | 8 times shorter |
| Paused world: frames drawn a second | 121 | 10 | 12 times fewer |
| Paused world: processor, % of one core | 39.5 | 4 | 10 times less |
| Paused world: graphics card busy | 40% | 10% | 4 times less |
| Paused world: graphics card power | 34.6 W | 18.1 W | close to idle |
| Title screen: frames drawn a second | 121 | 61 | half |
| Title screen: processor, % of one core | 7.5 | 5 | a third less |
| Title screen: graphics card busy | 11% | 5% | half |
| Title screen: memory | 356 MB | 326 MB | 30 MB less |

Only the paused world's frames and processor time reach ten times. A launch
is now mostly the graphics driver: opening the device and compiling the
shaders take 1.2 of the 1.48 s. Opening a world (about 0.2 s) and leaving one
(about 0.1 s) took as long as before within the runs' spread.

## What changed

**Launch.**

- The loading overlay waited out Java's 2 seconds (3 after a resource pack
  change) with nothing left to load. It is now a 250 ms fade.
- Most sounds are synthesized the first time they play instead of at every
  launch: 490 of 574 seconds of audio. The first play of one takes about
  2 ms for each second it lasts, on the audio thread.
- The block art is drawn while the graphics device opens, the title
  panorama's six faces decode side by side, and all render pipelines compile
  at once.
- The log now has one `Launch:` line with the time of each step
  ([launch.rs](../../src/launch.rs)).

**Menus and idle use.** Menus used to draw as many frames as VSync, and in
a world Max Framerate, allowed. [Frames are now drawn when they're
wanted](../../src/app/pacing.rs): at once on input, otherwise up to 84 a
second for the turning title panorama and 10 for a paused world or a window
nobody can see. A world that is being played is never held back,
except by the new Reduce FPS When option (Java's `inactivityFpsLimit`): 30
frames a second after a minute without input and 10 after ten. With either
choice a minimized window draws 10, as in Java. A world others play in stays
at 30 in all of these, since its ticks run in the same loop.

**Menu design.** The rules are in the
[art and UI guide](../art-and-ui.md#menus). In short:

- flat buttons with one green main button a screen;
- options with the name on the left and the value on the right;
- sliders drawn as a line under their label, which the knob no longer
  covers;
- section headings with a rule, plainer tabs, slim scroll bars that can be
  dragged, and one backdrop instead of a backdrop with a darker band;
- wider option columns where the window has room, so that fewer labels
  scroll.

Select World opens with the last played world selected, and Enter in its
search box plays it. From the title screen that is Singleplayer, then Enter.

| Before | After |
|---|---|
| ![Video Settings with centred labels under slider knobs and a darker band behind the list](https://raw.githubusercontent.com/BrendanH18/VoxelCraft/e39b49693e82a1133aa7a3b53a20db1949cba79c/docs/images/2026-12-17-video-settings-before.png) | ![Video Settings with names on the left, values on the right and slider lines under them](https://raw.githubusercontent.com/BrendanH18/VoxelCraft/e39b49693e82a1133aa7a3b53a20db1949cba79c/docs/images/2026-12-17-video-settings-after.png) |
| ![Select World with nothing selected and most buttons disabled](https://raw.githubusercontent.com/BrendanH18/VoxelCraft/e39b49693e82a1133aa7a3b53a20db1949cba79c/docs/images/2026-12-17-world-list-before.png) | ![Select World with the last played world selected and a green play button](https://raw.githubusercontent.com/BrendanH18/VoxelCraft/e39b49693e82a1133aa7a3b53a20db1949cba79c/docs/images/2026-12-17-world-list-after.png) |

## Differences from Java

The owner asked for lighter and cleaner menus, so these differ from Java on
purpose:

| VoxelCraft | Java 26.4 |
|---|---|
| The loading overlay fades in 250 ms, with no progress bar | It stays up for at least 2 to 3 s |
| A paused world draws 10 frames a second without input | It draws at full rate; only menus outside a world are held, to 60 |
| Flat menu widgets, left and right option labels, section rules | Button, slider and tab sprites with centred labels |
| One `#0E1013` backdrop at 60 % | Black at 25 %, and a darker band behind lists |
| Option columns of 150 to 190 pixels | 150 |
| The last played world is selected, and search plays on Enter | Nothing is selected |
| A world's version shows only when it isn't this one | It always shows |
| No Experiments button, which could only be greyed out here | Experiments opens a screen |

Screen names, options and their order, keyboard, mouse and controller
navigation, and all container and workstation screens are as they were.

## Measurements

### On a GPU

Three runs of each build, alternating, optimization level 3. Each run stays
on the title for 8 s, opens a world, plays 12 s, pauses for 8 s and returns
to the title. The measuring code was added to both builds for these runs and
is not in the tree. It draws offscreen, as `--benchmark-offscreen` does, and
holds each frame to the next 1/120 s, since the machine has no display.
Values are medians over the seconds of each phase, with the range in brackets
where the phase is steady.

| Phase | Build | Frames/s | Processor, % of a core | Card busy, % | Card power, W |
|---|---|---:|---:|---:|---:|
| Title | base | 121 | 7.5 [5–9] | 11 [11–15] | 18.1 |
| Title | change | 61 | 5 [4–6] | 5 [5–6] | 17.9 |
| Paused | base | 121 | 39.5 | 40 | 34.6 |
| Paused | change | 10 | 4 | 10 | 18.1 |
| Playing | base | 97 | 104 | 38 | 26.8 |
| Playing | change | 89 | 108 | 34 | 24.7 |

The least the card drew in any second was 17.4 W. The first seconds of a
pause still hold frames from play, which the medians leave out. Playing isn't
changed here, and its seconds vary widely in both builds (47–113 frames).

| Launch, ms | Run 1 | Run 2 | Run 3 |
|---|---:|---:|---:|
| Base, to the first frame | 4,140 | 4,200 | 4,380 |
| Change, to the first frame | 1,480 | 1,430 | 1,490 |

A launch of the change logs, for example: `Launch: 1471 ms: data and event
loop 15, window 4, graphics device 402, surface 79, textures 17, pipelines
813, sound 78, controllers 34, resource packs 4, first frame 25`.

A first try on an RTX A4500 crashed both builds inside the NVIDIA driver
before drawing, because the virtual display had no GLX. It measured nothing.

### On Boat

Software rendering can't show frame cost on a real card, but it shows work
done on the processor. Warm launches to the first frame took 1,011 and
1,192 ms on the base and 266 to 401 ms on the change. The first launch in a
new sandbox took 3,055 ms and 885 ms. In a 320 × 320 window, opening a world
took 177 to 200 ms on the base and 57 to 88 ms on the change. The slower
processor on the GPU machine didn't show that difference. Memory on the title
fell from 521–542 MB to 450–464 MB.

## Checks

On Boat, unless noted:

| Check | Result |
|---|---|
| `cargo clippy --profile ci --locked --all-targets -- -D warnings`, with and without `--no-default-features` | passed |
| After small edits under `src/app/`: `cargo clippy --profile ci --locked --bin voxelcraft --tests -- -D warnings` | passed |
| On the same code: `cargo test --profile ci --locked --bin voxelcraft` | 703 passed, 18 ignored |
| After review (the minimized window, held sticks, narrow scroll bars): the same clippy command, and `cargo test --profile ci --locked --bin voxelcraft -- app:: render::` | passed, 608 tests |
| `cargo fmt --check` and the doc-link check (on the Pi) | passed |

Screenshots of the title, world list, create, pause, options (every
sub-screen but Credits), LAN, statistics, multiplayer and death screens were
taken with `scripts/boat-capture.sh` at 1280 × 720 and looked at. The title
and world list were also looked at in 1920 × 1080, and the world list and
Video Settings at 640 × 480, where the scroll bar now fits. The full suite is
CI's, on the pushed commit.

A solo world that had never had the focus, so it wasn't paused, was minimized
under Xvfb and Openbox at 320 × 320. It drew 62 to 66 frames a second without
the minimized limit and 11 with it, and went back to 77 to 84 once restored.
Software rendering is too slow to show the limit of 30 for a shared world,
which only a unit test covers.

Not checked: screenshots of Edit World, Game Rules, Select Data Packs, Edit
Server Info and the confirm dialogs, which use the same widgets; the reference
Mac, Metal and Direct3D 12 (CI builds and tests macOS and Windows, but doesn't
draw there); how the sounds made on first use feel in play; and ordinary play.
