# Enhanced graphics, round 2

21 December 2026 UTC · Changes against VoxelCraft 1.12.0 at `a5dd24f7`

[Design](../graphics.md#round-2) · [Effects](#the-effects) · [Classic and Off](#classic-and-off-are-unchanged) · [Evidence and limits](#evidence-and-limits)

Round 2 adds fourteen effects to Enhanced, each with its own button in Video
Settings, and a Render Scale slider. It also adds to round 1's Surface
Detail, Water Detail and Detailed Sky
([round 1's record](2026-12-20-enhanced-graphics.md)). Classic draws what it
drew before. World light, saves, IDs, the simulation and the network
protocol are unchanged. The settings file gains a key for each effect, and
an older file gets the defaults.

Eight tracks built the effects on one shared foundation, which added the
settings, the uniforms, each track's inputs and the empty stages
([Round 2](../graphics.md#round-2)). Each track was checked on its own
before it was merged, and the merged branch again.

## The effects

The design document's sections give each effect's passes, costs and
limits. The defaults are the ones in brackets.

### Temporal smoothing, Render Scale and motion blur

Temporal smoothing (Off) gathers each pixel over several frames and then
sharpens it, so edges and distant terrain stop stepping and crawling while
block texels stay crisp. Against an image drawn at twice the size each way,
`temporal-yard`'s edges are off by 7.68 with no smoothing, 7.29 with Edge
Smoothing and 5.19 with temporal smoothing on Medium (5.44 on High). Fine
detail keeps 7.36 of the reference's 7.51.

Render Scale (100 %) draws the world at 50 to 100 percent of the view. With
temporal smoothing on, the frames fill the full size in again: at 50 % the
edge error is 8.22 with it and 13.35 without, and at 75 % with it 6.68.

Motion blur (Off) streaks the picture along the camera's own movement, for
the same exposure at any frame rate. Mobs aren't followed. `--turn <deg/s>`
turns the camera during a capture, so the blur can be seen in one.

### Screen reflections

Polished stone, glazed terracotta, metal blocks, gems, ice and wet ground
mirror the world on screen (Medium), where round 1 mirrored only the sky
(`reflect-polished-hall`, `reflect-metal-gems`, `reflect-rain-plaza`). A
cave or a room mirrors what is in it, never daylight. Only what is on
screen can show, glass and water are left out, and mobs and models don't
reflect.

### Flowing water, lava and heat haze

Under Water Detail, flowing water runs downstream with foam, falls get
white streaks and foam where they land (`waterfall-pool`, `stream-steps`),
and lava cools into drifting plates of crust with glowing cracks
(`lava-pool`). Under water the view is filtered by depth and the biome's
water, and caustics and the sun's rays light what lies below
(`lagoon-floor`, `lagoon-up`). Heat Haze (On) bends the air over lava, fire
and torch flames, and sways the view under water (`campfire-haze`).
Turning Enhanced or Water Detail on or off remeshes the loaded chunks.

### Volumetric clouds and the night sky

Java's clouds become lit volumes over the same cells, at the same height
and drift (Medium, with Detailed Sky): silver edges toward the sun, grey
undersides, gold and rose at sunset, a whole grey deck in a storm and
lightning inside (`clouds-*`). Detailed Sky adds the moon's phases as Java
counts them, shooting stars, rainbows after rain and auroras over cold
land (`moon-crescent`, `new-moon`, `shooting-star`, `rainbow`, `aurora`).

### Camera

Eye adaptation (On) brightens dark views by up to half again and dims glare
a little, easing in over time. Depth of field (Off) blurs what is nearer
and farther than the crosshair, with a hexagonal shape on High, and leaves
the hands sharp. Lens flare (Off) adds glare, a starburst and ghosts from
the sun and moon. Colour grading (Off) gives a film's contrast and colour
by the hour, weather, biome and dimension (`camera-*`).

### Dynamic lights, volumetric fog and particles

Dynamic lights (On) light the world round held, dropped, burning and
glowing things, shots, fireworks, lightning and explosions, the nearest
eight to each view (`lights-*`). Volumetric fog (Medium) fills the air with
dawn mist, rain and swamp haze, the Nether's and the End's haze and cave
dust, lit by daylight, the sun, lamps and dynamic lights (`fog-*`). Particle
detail (On) makes glowing particles bloom and lets the others take the
sun's shadow and the light's colour (`particles-fire-night`).

### Surfaces

Surface Detail keeps the pixel art's relief at noon, and High sinks the art
into full blocks with shade from the sun (`surfaces-relief-*`). Rain wets
only biomes where rain falls, and snowy biomes get a dusting of snow that
is only drawn (`surfaces-rain-*`, `surfaces-snow-*`). The moon and lamps
give highlights in their own colour, mobs, armour, held items and models
get wet and shine by material, and clear ice catches the sun
(`surfaces-*`). Lit redstone ore now glows, and leaves behind a thin wall
no longer do.

### Contact and coloured shadows

Contact shadows (On) add small sharp shadows where things meet, kept to the
texel grid (`contact-garden`). Coloured shadows (On) colour sunlight
through stained glass, water, ice, slime and honey (`glass-light`). Both
need Sun Shadows. The moon now lights the night by its phase in Enhanced:
a full moon as before, a new moon 8 percent (`moon-full`, `moon-half`,
`moon-new`).

## Classic and Off are unchanged

Six scenes were captured in Classic and four with every effect off, at
1280 × 720 or 1920 × 1080 with software Vulkan on Boat, from `a5dd24f7`
twice and from the finished code.

- Classic `clear-pool`, `lamp-hall`, `river-bend` and `slatted-barn` are
  identical. `dusk` differs in 79 pixels, as two captures of the old commit
  differ in 78.
- Off `clear-pool` and `slatted-barn` are identical, and `river-bend`
  differs in 32 pixels by one level, as two captures of the old commit
  differ in 56.
- `village-paddock` differs where its animals stand, in Classic and with
  the effects off, as two captures of the old commit do.

Each track also compared its own scenes with the foundation, Classic and
with its effects off, and found them the same apart from flickering lamps,
which differ as much between two captures of the foundation. Three changes
are intended and also show with the effects off:

- A held light lights the view under Dynamic Lights, no longer under
  Coloured Light, so with Dynamic Lights off it doesn't.
- Enhanced lights the night by the moon's phase.
- Rain and snow cross-fade through a Blindness or Darkness fade.

## Evidence and limits

### GPU time

Mean GPU milliseconds a frame at 1920 × 1080 and render distance 8, on an
NVIDIA RTX A4000 (driver 595.112.07, Vulkan), eight seconds a run after four
of warming up. Before is `a5dd24f7`, run in the same session. Default is
Enhanced as a new player finds it. High is every effect at its highest from
`--graphics-effects high`, so it has depth of field, motion blur, lens flare
and colour grading, which the Effects button's High leaves alone. The
`survival` rows are the mean of two runs, and the others one.

| Scene | Before, default | Now, default | Before, High | Now, High |
|---|---:|---:|---:|---:|
| survival | 3.10 | 4.89 | 3.49 | 7.75 |
| building | 3.58 | 5.57 | | 9.06 |
| weather | 3.47 | 5.54 | | 8.53 |
| nether | 1.08 | 2.38 | | 5.22 |
| underwater | 2.86 | 4.59 | | |

With every effect off, `survival` takes 1.82 ms against 1.71 before. The two
runs of each build agree within 0.04 ms, so the 0.1 ms is probably real; it
wasn't traced, and the larger world shaders are the likeliest cause. Each
round-2 effect alone adds this much to 1.82 ms in `survival`:

| Effect | Medium or On | High |
|---|---:|---:|
| Volumetric Fog | 0.59 | 1.26 |
| Depth of Field | 0.48 | 1.03 |
| Temporal Smoothing | 0.47 | 0.48 |
| Volumetric Clouds, over Detailed Sky's 2.05 | 0.22 | 0.35 |
| Heat Haze | 0.19 | |
| Screen Reflections | 0.14 | 0.17 |
| Contact Shadows | 0.10 | |
| Motion Blur | 0.09 | 0.09 |
| Coloured Shadows | 0.08 | |
| Eye Adaptation | 0.06 | |
| Lens Flare | 0.04 | |
| Colour Grading | 0.03 | 0.03 |
| Dynamic Lights | 0.03 | |
| Particle Detail | 0.02 | |

Round 2's surfaces raise Surface Detail's own cost from 0.49 to 0.75 ms on
Medium and from 0.50 to 0.77 on High. Water Detail's stays about 0.1 on
Medium and 0.2 on High, since `survival` has little flowing water. Heat Haze
costs its 0.19 ms with nothing hot in view, since it finds heat on screen
rather than in the world. `survival` has few lights and particles, so the
dynamic lights' and particles' cost here is a floor.

Render Scale with the default effects:

| Render Scale | Alone | With temporal smoothing on Medium |
|---|---:|---:|
| 100 % | 4.89 | |
| 75 % | 3.68 | 4.00 |
| 50 % | 2.58 | 2.90 |

Enhanced holds about 288 MiB of GPU memory in `survival` with the default
effects, 393 MiB at High and 201 MiB with them off, against 226 MiB before.
Temporal smoothing's histories take about 60 MiB.

No run had an untimed frame. The runs are shorter than the benchmark's
protocol, so they compare settings and don't replace a full run. The card
is faster than integrated graphics, which hasn't been measured.

### Pictures

Eleven scenes were captured with the default effects from the old commit
and the finished code, and four at High. The mean change per pixel is 0.3
levels in 255 in `river-bend`, where the water and sky change little, and
up to 9 in `wet-street`, where the puddles now mirror the lamp and the
blocks beside them. `dusk` has lit volumetric clouds, and `rain` a
whole grey deck. `nether-overlook` has plates of
crust on its lava sea and `underwater` the filter by depth. `lamp-hall`
looks the same at a glance and is a little brighter.

`clear-pool`'s caustics looked fainter beside the old commit's, so the pool
was captured again with each default effect turned off in turn. Only
Coloured Shadows changes the water: sunlight through it takes 8 percent of
the red and 5 of the green from the floor, and the caustics' contrast with
it. The rest was the caustics caught at another moment of their drift.

### Fixed while merging

In `rain` a far hill stood pale in front of the storm deck. The render
distance's fog takes terrain toward the sky behind it, and the volumetric
clouds then dropped every cloud behind a surface, so the hill faded into a
bare sky in front of a dark deck. The clouds now show through by the share
the fog has given up to the sky (`sky_share` in `volumetric_clouds.wgsl`).
Thirteen scenes captured before and after on Boat: the hill is gone from
`rain`; `clouds-above`, `clouds-moonlit`, `clouds-sunset` and
`river-bend` are identical; the rest differ only where plants sway, rain
splashes and animals move, and in a few hundred pixels at far hilltops.
The march now goes on past such terrain to the clouds, which wasn't timed.

Review then found two more, both fixed:

- At a Render Scale of 75 % or less, Surface Detail lost its relief and
  parallax near the eye, since it found the texture's directions from
  scaled UV steps and unscaled position steps. Both are scaled now. In
  `surfaces-relief-medium` and `-high` at 75 % the fine detail's contrast
  was 10.87 for both levels before, the same as with no relief, and is
  12.58 and 12.28 after, against 13.56 and 13.20 at 100 %, which doesn't
  change.
- A LAN guest's ground never got wet or snowy, since only the host's tick
  moved Surface Detail's weathering. The guest's tick now moves it too, by
  the host's rain level from each snapshot, and as the host's does it runs
  during a frozen game's `/tick step`s. Checked by reading the code
  and by the app tests; no LAN session was played.

A second review fixed eleven more, each checked by reading the code
against the shader or test it names:

- Lava tops beside a fall kept less crust, as falls do: the bit that marks
  a fall on a side marks a fall landing beside a top. Only sides churn now.
- The lens flare could show for a moment at the middle of the view after
  a quick turn away from the sun, while the share seen eased out. It stops
  when the sun is behind the camera.
- With Dynamic Lights off and volumetric fog on, the lights kept what they
  had shown, so a torch gone meanwhile came back in full and faded. They
  now forget it and fade in afresh. A light test now fails on a reach that
  is too short as well as too long.
- When Darkness or Blindness began, eye adaptation eased down to its lower
  cap, so the view stayed brightened for a moment. The cap now applies at
  once.
- At the edge of hot air, the quarter-size mask's filtered distance could
  bend a wall in front of the heat. The mask keeps the distance weighed by
  the heat, and a pixel in front of the heat isn't bent.
- With Improved Fog off, clouds showed through the render distance's fog,
  which then fades terrain to the horizon, not the sky. They don't now.
- Glass was ordered round the box clouds' layer while the volumes, taller,
  drew. It is ordered round the volumes now.
- Depth of field's blend between sharp and blurred counted drawn pixels,
  so below 100 % Render Scale it thinned. It counts the full view's.
- `temporal-yard-classic` now raises every effect, as it says. It matches
  plain Classic to 1 level, which is what two runs of plain Classic differ
  by (2 levels with the old settings).
- `--turn` refuses a rate that isn't a finite number.

Before and after, on Boat: `lava-pool` changes on 3,206 pixels by more
than 8 levels, along the tops by the fall and in the haze over the lava.
`campfire-haze` changes on 6,647 and `fog-nether-lava` on 11,005, mostly
smoke particles and the Nether air's shimmer. `camera-focus` at 100 %
changes on 97, which is noise between runs, and at 50 % on 398: only
the blend's amount changed, and most of that view is blurred past where
it isn't already full. Two findings are left as they are: eye
adaptation doesn't see a jump straight up or down, which eases as walking
into a cave does (there is no room in the uniform for the height), and
the weather grid's outer cells stand for everything past 48 to 80 blocks.
[graphics.md](../graphics.md) says both.

The camera was turned by 0.03 degrees in `river-bend` and `slatted-barn`.
The picture changed as much with the default effects as with them off
(mean 2.27 against 2.22 levels in `river-bend`, 0.79 against 0.81 in
`slatted-barn`), so they add no shimmer there. The tracks made the same
check in their own scenes (`contact-garden-still-nudge`,
`glass-light-nudge`, `surfaces-relief-nudge-high`,
`surfaces-mobs-nudge-high`).

### Checks

The GPU runs and pictures are of `0e4deb23`, the merged tracks; the next
commit changes only a compile-time check. On the merged code (`c405eaab`),
on Boat:

- `cargo clippy --profile ci --locked --all-targets -- -D warnings`, with
  and without `--no-default-features`: clean.
- `cargo test --profile ci --locked --bin voxelcraft -- render:: app::
  entity::model`: 730 passed.
- `cargo test --profile ci --locked --lib -- particles:: mesh:: world::`:
  1,522 passed.
- `cargo test --profile ci --locked --test capture_scenes`: 3 passed, with
  118 new scenes among 290.
- `tools/test_capture_scenes.py` and `tools/test_benchmark_scenes.py`: 18
  passed.
- `cargo fmt --check` passed.

With the cloud fix, `cargo test --profile ci --locked --bin voxelcraft --
render::post::` passed (49), which builds and validates every stage's
shader. CI runs the full suite on the pull request.

Not checked: play in motion on a real display, macOS's Metal and Windows'
DX12 pictures, integrated graphics, and split-screen with every effect at
its highest. The GPU timer reserves passes for four views up to what one
query set holds, so four views at High can go untimed.
