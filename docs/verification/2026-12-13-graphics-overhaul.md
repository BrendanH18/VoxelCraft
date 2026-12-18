# VoxelCraft graphics overhaul

13 December 2026 UTC · Changes against VoxelCraft 1.11.0 at `4d9dd8a845be`

[Original audit](2026-12-13-graphics-rendering-audit.md) · [Controls](#controls) · [Geometry](#1-dense-geometry-and-edits) · [Glass](#2-windows-and-hands) · [Ordering](#3-translucency-in-each-view) · [Art](#4-materials-and-distance) · [Edges](#world-edges) · [Light](#5-daylight-and-shadows) · [Water](#6-water-and-atmosphere) · [Characters](#7-characters-and-inventory) · [Devices](#8-devices-and-settings) · [Review](#what-changed-after-review) · [Evidence](#evidence-and-limits) · [Commands](#verification-commands)

The 14³ fence scene that stopped the game now renders, as does the
larger 16³ case. The stripes behind panes stay visible. Moving the same
window across a chunk boundary preserves the colour of the overlap in
both directions with Sun Shadows Off. The new daylight and water
passes live in Enhanced. Classic gets the geometry, material, fog
coverage, character and interface fixes too.

The two views below use the same setup. Look through the centre at the
chicken, then through the blue panes at the cow and sheep. The apple
and held glass exchange depth with the hands independently. Opening
the recipe book shows the chestplate, boots and glass on the player.
The offhand apple is nearly edge-on in this pose.

![Looking into the pen through clear and blue glass with both hands occupied](https://raw.githubusercontent.com/BrendanH18/VoxelCraft/e39b49693e82a1133aa7a3b53a20db1949cba79c/docs/images/2026-12-13-paddock-window-overhaul.png)

![Recipe book and equipped inventory at the same window](https://raw.githubusercontent.com/BrendanH18/VoxelCraft/e39b49693e82a1133aa7a3b53a20db1949cba79c/docs/images/2026-12-13-paddock-book-overhaul.png)

## Controls

| Setting | Default when absent | Behaviour |
|---|---|---|
| Video Settings → Graphics | Enhanced | Classic skips sun shadows, bank reflections and edge smoothing without erasing saved choices. |
| Sun Shadows | Medium | Off, Medium (1024²), High (1536²). A device without depth comparison shows Unavailable and keeps the saved choice. |
| Reflections | Medium | Off, Medium (half size up to 640 pixels on the longer side), High (three quarters up to 960). |
| Edge Smoothing | Off | Soften diagonal silhouettes before drawing hands, text and the rest of the interface. |
| Improved Fog | On | With Enhanced, adds a gradual high-altitude transition into the sky. |
| Rain and Snow | 100% | Reduce precipitation opacity to 25%. Storm lighting, sound and simulation keep their own inputs. |
| Accessibility → Queue Notices | Off | Delay new notices until there is room alongside a container. Pause a row if it no longer fits on screen. |

These are project choices for this overhaul. The reference remains the
basis for geometry, poses, pack paths and the ordinary notice cadence.
The extra lighting, reflections, edge smoothing, aerial haze and notice
queue are visual options. They do not change world light levels, mob rules or saved IDs.

A session can set `--graphics classic|enhanced`, `--sun-shadows off|medium|high`,
`--reflections off|medium|high`, `--edge-smoothing on|off`,
`--improved-fog on|off`,
`--weather-opacity 25..100` and `--queue-notices on|off`. The
[settings layer](../../src/app/settings.rs) restores the user's value on
save for an unchanged command-line override. A later menu edit to a
different value persists.

## 1. Dense geometry and edits

The previous renderer bound one shared index buffer and let a single draw
address more indices than it contained. [Face runs](../../src/render/mod.rs)
now split at 98,304 quads and advance the base vertex. The same code
feeds the main, shadow and reflection passes. A second, independent limit
is the storage binding. The [arena](../../src/render/arena.rs) divides a
large section at quad boundaries and keeps each part's palette with it.

The 14³ and 16³ fence captures both matched the audit's isolated
[14³](https://github.com/BrendanH18/VoxelCraft/blob/e39b49693e82a1133aa7a3b53a20db1949cba79c/docs/images/2026-12-13-fences-14-study.png) and
[16³](https://github.com/BrendanH18/VoxelCraft/blob/e39b49693e82a1133aa7a3b53a20db1949cba79c/docs/images/2026-12-13-fences-16-study.png) draw-split studies
byte for byte at this step. Tests span the draw limit, face-group
boundaries, base vertices and an artificially small binding.

The [finished 14³ view](https://github.com/BrendanH18/VoxelCraft/blob/e39b49693e82a1133aa7a3b53a20db1949cba79c/docs/images/2026-12-13-fences-14-overhaul.png)
and [finished 16³ view](https://github.com/BrendanH18/VoxelCraft/blob/e39b49693e82a1133aa7a3b53a20db1949cba79c/docs/images/2026-12-13-fences-16-overhaul.png)
include the subsequent material and lighting changes. The last captured
frame of each had 29 draws across seven visible sections. In the larger
one those draws referenced 1,275,807 vertices including instances.

### 1a. Edit, light and upload work

* [World](../../src/world/mod.rs) retains the last pending mesh for each
  section, including an empty replacement. Unloading cancels it. A drain
  sends removals before replacements. A fresh job ticket distinguishes a
  late worker from a new load of the same coordinate and version.
* Scripted placement and destructive fills defer immediate mesh work
  until the outer edit finishes. Ordinary command placement already
  schedules later work. A batch still applies the individual edits and
  their gameplay effects. Single interactions retain immediate feedback.
* [Lighting](../../src/world/lighting.rs) records readers of each changed
  light cell in the 3 × 3 × 3 neighbourhood. Geometry and column heights
  mark sections whose two-block mesh margin can read the change. The old
  wide edit box repeatedly rebuilt unchanged neighbours. Light-only work
  retains the last geometry for occlusion. A shape edit invalidates it
  immediately.
* Tests compare fresh meshes with the queued set after edits across
  borders, lamp propagation, unload and reload, and a received chunk
  snapshot. The reader test covers every cell position in a section.
  Separate cases exercise stale jobs, nested edits, removals, empty
  replacements and a reload before the next drain.

The [work counts](#recorded-work) show the effect of tightening these
invalidations during scene loading.

## 2. Windows and hands

| [Audit](2026-12-13-graphics-rendering-audit.md#three-independent-glass-failures) | Same striped wall after the fix |
|---|---|
| ![Clear and stained panes cover the wall](https://raw.githubusercontent.com/BrendanH18/VoxelCraft/e39b49693e82a1133aa7a3b53a20db1949cba79c/docs/images/2026-12-13-window-materials.png) | ![The stripes are visible through all four openings](https://raw.githubusercontent.com/BrendanH18/VoxelCraft/e39b49693e82a1133aa7a3b53a20db1949cba79c/docs/images/2026-12-13-window-materials-overhaul.png) |

[Coverage](../../src/mesh/material.rs) distinguishes solid pixels,
cutouts and continuous alpha. The [mesher](../../src/mesh.rs) uses it
for shaped panes and treats model rotation separately from coverage.
Connected equal panes omit their facing ends, including the top and
bottom between stacked panes. The reference for this rule is Java
26.4 `IronBarsBlock.skipRendering`. A pack's rotated face retains its
own winding and material. A diagnostic pack with parallel and tilted
partial-alpha faces exercises both paths.

[First-person geometry](../../src/render/hand.rs) keeps each item's
material. In a first-person view the world takes the lower half of
reversed depth and held objects take the upper half. Opaque parts write
depth, then the translucent triangles from both hands draw in view
order. The world, outlines, particles and weather are complete before
this pass. Swapping
glass and gold preserved the upper silhouette at all eight sampled
horizontal positions. The held objects no longer inherit the wall's
depth.

The [selection outline](../../src/render/selection.rs) follows the union
of a block's parts, retaining inside corners on a stair and omitting
internal seams. Damage overlays use the struck cell of a merged face.

## 3. Translucency in each view

A [view](../../src/render/view.rs) supplies the final eye and projection,
including camera effects. [The ordering pass](../../src/render/blend.rs)
stores a six-byte centre per translucent terrain face. Glass faces stay
at block scale and fluid merges are limited to 4 × 4. For a stationary
view, unchanged visible mesh revisions and face masks allow reuse of
the ordered instances. Moving objects can merge into that order without
rebuilding the terrain stream.

| Overlap with Sun Shadows Off | Centre RGB, same section | Centre RGB, across boundary | Changed pixels |
|---|---|---|---|
| Red nearest | 109, 82, 93 | 109, 82, 93 | 0 of 103,400 |
| Blue nearest | 100, 89, 117 | 100, 89, 117 | 0 of 103,400 |

These are the central 470 × 220 pixels at (405, 250) in the 1280 × 720
`window-stack` and `window-reverse` pairs. The apparatus translates by
two blocks. With Medium sunlight, the forward pair still matched and
the reverse pair differed in 9,897 pixels by at most three code values
per channel. The two positions sample different parts of the fixed
shadow grid. The colours still change with the viewing direction.

### Work limits

* The nearest complete sections share a budget of 131,072 visible
  translucent faces per view. A full set of 32-byte instances needs
  4 MiB. Beyond the first section that will not fit, draw whole
  sections in coarse far-to-near order first.
* A single storage page binds directly. For several pages, the GPU
  gathers the selected translucent spans and palettes into at most
  8 MiB per view, with at most 4,096 regions. A changed sort alone
  requires no copies for unchanged spans at the same offsets.
* Up to 16,384 triangles each from entities, models and precipitation
  participate in fine ordering alongside soft particles. The cloud
  layer separates the far and near sets. At 4,096 alternating runs
  the moving sources use a coarse order while terrain stays sorted.
  The counters expose coarse work.
* Face centres cannot order intersecting surfaces exactly. A long
  water face, the cloud boundary and the transition to coarse sections
  can still disagree with an overlapping object. Pathological glass
  density can force the whole remaining view into coarse order.

## 4. Materials and distance

[Terrain mips](../../src/render/material_mips.rs) weight colour by
alpha in linear light at transparent edges. Binary cutouts aim to keep
the original covered area to the nearest texel at each level. Water,
stained glass and other continuous surfaces retain intermediate alpha.
A pack's binary cutout can replace any of those materials. A 32 × 32
checkerboard keeps 512, 128, 32, 8, 2 and 1 visible texels across the
six levels, including when the loader fits a 64 × 64 sheet to that layer.
This also holds for a pack replacing the ordinary diamond item icon.
A packed fire height field keeps its data interpretation.

| Projected tile width | Glass coverage | Leaf coverage |
|---|---|---|
| 16 pixels | 25.3% | 89.5% |
| 8 pixels | 25.2% | 87.8% |
| 4 pixels | 23.6% | 83.6% |

The [wall experiment](2026-12-13-graphics-rendering-audit.md#the-art-direction)
compares an 8 × 8 tile area with the empty background at each distance.
A pixel counts when at least one RGB channel differs by more than five.
Glass remained visible at the far sample where the audit lost the frame.
At one texel a binary mask still has to choose between covered and empty.

The [original village artwork](../../src/render/village_art.rs) adds
turf, wood grain, board ends and masonry detail. The new glass and
leaf work includes cutout silhouettes. Twelve of the 783 pinned tile
hashes changed. The replacements retain the existing texture addresses.
Pack overrides take precedence and reverting restores the generated art.

The [surface sheet](../../src/render/textures.rs) shows twenty generated
materials. Each cell reads from left to right, starting with the 16 × 16
tile and a two-by-two repeat. At right are the actual 8, 4 and 2 pixel
levels. The checkerboard shows where the background can come through.

![Grass, dirt, cobble, wood, masonry, leaves, glass and detail tiles at successive mip levels](https://raw.githubusercontent.com/BrendanH18/VoxelCraft/e39b49693e82a1133aa7a3b53a20db1949cba79c/docs/images/2026-12-13-surface-mips.png)

### Pack animations

The [loader](../../src/resource_pack/textures.rs) reads the same PNG
and `.mcmeta` format for named game layers and sprites used only
by pack models. It prepares each distinct frame once and rejects a
prepared strip over 256 MiB before creating the enlarged frames.
Generated items keep the union of drawn side pixels across frames.
Held and dropped items retain the source sheet's material even when
resizing introduces fractional alpha along a cutout edge.
Exhausting the model-layer allocation cannot change the missing
texture's side mask.

Two texture-only packs differed only in the colour of a one-pixel
diamond outline in a 64 × 64 `item/diamond.png`. Every texel in the
32 × 32 image fell below the cutout threshold. In a 320 × 320 item
review on software Vulkan, changing packs at `63aac9dc` changed 120
inventory pixels and no dropped or held pixels. With coverage correction
on the icon layer, the same comparison changed 120 inventory, 442
dropped and 1,588 held pixels. Both models were visible. The reduced
outline still has gaps because preserving the covered area at half
resolution leaves too few opaque texels for a continuous stroke.

The binary mask fit integrates each source area before encoding the
alpha bytes. It carries the fractional remainder into the next cell.
For example, a 544 × 544 sheet with one opaque texel in each 17 × 17
cell used to round every cell to zero. The regression checks for four
visible texels at 32 × 32, one at 16 × 16 and none at smaller sizes.

The pinned Java 26.4 `SpriteResourceLoader` rejects a sprite on a
metadata parse error or when either PNG dimension is not a multiple
of the corresponding frame dimension. A pack-only model therefore
shows the missing texture for a 16 × 16 image declaring 32 × 32 frames.
Earlier versions showed the whole sheet as a static image in this
case. Valid metadata without an animation still displays the PNG.

The Java 26.4 reference is `SpriteContents` and
`NativeImage.computeTransparency` for the source image,
`ChunkSectionLayer.byTransparency` for draw routing and
`SpriteContents.AnimationState` for playback. A binary cutout stays
a cutout during interpolation. For a partial face the reader checks
the rectangle used by the face, rounded out to whole texels, across
all played frames. Two row masks per sprite bound the cost of later
lookups. Whole faces use the original image's alpha. Partial ones use
the prepared 16 or 32 pixel tile, so a pack at a different resolution
can lose detail in that conversion.

A mixed sheet can supply a binary region to one face and a translucent
region to another. After allocating the block and item textures, the
loader shares one extra mip chain among the cutout faces of each such
layer. It excludes fractional alpha from that copy and preserves the
original for blended faces. If the reserved layers are full, those
cutout faces fall back to blending the original texture.

The [model baker](../../src/resource_pack/models.rs) records the source
of fire and soul fire faces before assigning a private texture layer.
The shader and the shadow cache both read the marker from the face
table. The sun pass skips these faces, so animation on a layer
used only by flames cannot invalidate the cached shadow map. The ordinary
pass draws the pack's pixels at full brightness. A different namespace
can still use the name `block/fire_0` for an ordinary cutout.

[Animation playback](../../src/render/pack_textures.rs) interpolates each mip
independently. A cached sun map knows which animated layers its casters
use. Alpha changes entirely on one side of the cutout threshold can
reuse that map. Where two neighbouring mip levels straddle the threshold
a change in either alpha can still require a redraw. Ordinary colour
animation needs no new shadow map.

### World edges

| [Native 640 × 360](https://github.com/BrendanH18/VoxelCraft/blob/e39b49693e82a1133aa7a3b53a20db1949cba79c/docs/images/2026-12-13-timber-roof.png) | [Edge Smoothing](https://github.com/BrendanH18/VoxelCraft/blob/e39b49693e82a1133aa7a3b53a20db1949cba79c/docs/images/2026-12-13-timber-roof-smooth.png) |
|---|---|
| ![Stepped diagonal roof against the sky](https://raw.githubusercontent.com/BrendanH18/VoxelCraft/e39b49693e82a1133aa7a3b53a20db1949cba79c/docs/images/2026-12-13-timber-roof.png) | ![The same roof with softened steps](https://raw.githubusercontent.com/BrendanH18/VoxelCraft/e39b49693e82a1133aa7a3b53a20db1949cba79c/docs/images/2026-12-13-timber-roof-smooth.png) |

The optional [filter](../../src/render/shaders/edges.wgsl) looks for a
step in a high-contrast contour. To avoid smoothing detail painted on
a wall, it compares the change in projected depth across that step with
the local slope. It mixes colours in linear light and clamps every read
to the player's viewport. A readback of a rotated checkerboard kept all
576 interior pixels unchanged. Hands, portraits and the HUD draw later.
Surfaces without a depth write, such as glass, have no independent
silhouette in this test. It cannot correct shimmer between frames.

[Enabling the filter](../../src/render/edges.rs) adds one world colour
image shared by the views, about 7.91 MiB at 1920 × 1080 or 31.64 MiB
at 3840 × 2160. The world pass stores its depth for the filter. One
full-viewport pass reads both images. When hands are present they then
use a separate pass with the same depth attachment cleared. Turning the
option off releases the image and keeps the compiled pipeline.

For the comparison below an instrumented build rendered each pose at
640 × 360 twice with the filter off, once with the filter on and once
at 2560 × 1440 with the filter off. All four duplicate native frames
matched their originals byte for byte. This matters because independent
loads of the pen had moved the cow between images.

The reference averages each 4 × 4 square in linear light and converts
it back to sRGB. The table measures mean absolute error per RGB channel
on a 0–255 scale, over just the pixels where the filter changed any
channel by at least two. Each scene contains 230,400 pixels.

| Scene | Pixels sampled | Native error | Filtered error | Pixels closer to reference |
|---|---:|---:|---:|---:|
| Timber roof | 1,820 | 15.75 | 10.75 | 58% |
| Forest | 2,841 | 12.82 | 9.28 | 57% |
| Fences, 14³ | 1,838 | 10.18 | 7.61 | 61% |
| Paddock window | 1,857 | 10.01 | 6.76 | 55% |

The average error fell on each view. Some individual pixels moved
further from the reference, especially around leaves. A higher render
resolution also changes mip selection. This is a spatial comparison
against a reference image, with no measure of motion or user preference.

## 5. Daylight and shadows

[Before](https://github.com/BrendanH18/VoxelCraft/blob/e39b49693e82a1133aa7a3b53a20db1949cba79c/docs/images/2026-12-13-village-paddock.png) · [Study](https://github.com/BrendanH18/VoxelCraft/blob/e39b49693e82a1133aa7a3b53a20db1949cba79c/docs/images/2026-12-13-village-paddock-study.png)

![Daylight and tree shadows on the pasture, with textured cattle](https://raw.githubusercontent.com/BrendanH18/VoxelCraft/e39b49693e82a1133aa7a3b53a20db1949cba79c/docs/images/2026-12-13-village-paddock-overhaul.png)

The [sun pass](../../src/render/sun.rs) records an 80-block-wide depth
map per view. Its axes follow the solar orbit in quarter-degree steps.
The centre snaps in world space at 2.5-block intervals, exactly 32 or
48 shadow texels. A turn in place can reuse the map. The caster volume
extends 160 blocks towards the light and 48 away. It includes terrain
outside the camera's frustum that can shade the view or a reflected bank.

A separate depth target holds nearby posed casters with Entity Shadows
enabled. The views reuse this target sequentially. This avoids copying
static depth every frame. Each 32-bit depth image costs 4 MiB at Medium
or 9 MiB at High. A four-player High view can therefore keep 45 MiB for
four terrain maps and one actor target. Night, full rain, skyless
dimensions and Off release the sun maps.

The [pose builder](../../src/entity/model.rs) checks the camera and
sun separately for each view. Its bounds include leads, nameplates,
active beams and scaled wings. A shoulder bird follows its player.
F3 and the `mob_images` counter include camera candidates and their
illusion copies. A pose needed only by the sun contributes to
`shadow_only` and skips the glow mask. The existing entity distance,
tracking and fog limits still apply, so a caster beyond a very short
fog limit can lose a shadow on nearer ground.

In a 192 × 108 readback a cow seven blocks behind the eye counted as
zero camera poses and one shadow-only pose. Its shadow darkened 845
visible ground pixels by at least three green-channel steps. Turning off Entity
Shadows restored the bare ground. At maximum local block light the
images with and without the projected shadow were identical. A second
comparison added a sheep and 32 named chickens on leads. Only one of
the leads reached into the camera view. Posing three of the 34 animals
produced exactly the same pixels as posing the full herd. Adding the
cow to the bare daylight scene reused the cached terrain depth.

[Shadow sampling](../../src/render/shaders/sun.wgsl) fades only the
occlusion over 25–37 blocks. It weights skylight, protects local emission
and fades with rain, low solar elevation and Night Vision. The hand
samples at the eye so bobbing does not sweep its lighting across a wall.
Map bias, finite range and angular steps can still soften contacts or
make a moving edge advance in small jumps. Transparent materials do not
cast coloured shadows.

## 6. Water and atmosphere

[Before](https://github.com/BrendanH18/VoxelCraft/blob/e39b49693e82a1133aa7a3b53a20db1949cba79c/docs/images/2026-12-13-river-bend.png) · [Study](https://github.com/BrendanH18/VoxelCraft/blob/e39b49693e82a1133aa7a3b53a20db1949cba79c/docs/images/2026-12-13-river-bend-study.png)

![The bank reflected in the river with reeds and bottom still visible](https://raw.githubusercontent.com/BrendanH18/VoxelCraft/e39b49693e82a1133aa7a3b53a20db1949cba79c/docs/images/2026-12-13-river-bend-overhaul.png)

* [Visible water](../../src/render/water.rs) votes for one horizontal
  level per view. A competing level must score 1.5 times as highly to
  displace a still-visible choice. The mixture fades through sky during
  a switch. The result favours a broad lake over a small nearby step.
* A mirrored camera selects solid and cutout terrain and faces. The
  [bank shader](../../src/render/shaders/water.wgsl) clips geometry below
  the plane, fades between 72 and 96 blocks and uses the undistorted ray
  to fill gaps opened by the ripples. The sky remains visible beyond
  the reflected bank. Other levels, very small views and disabled
  reflections keep the simpler water. No recursive reflection, glass,
  clouds or moving actors enter the terrain image.
* A bounded visibility test can exclude covered pools. It must find
  an entire cross-section between the eye and the patch in known
  opaque geometry. The view has a 2,048-cell budget. Unknown geometry,
  custom pack models and exhaustion keep the candidate. Water tops
  remain visible from below in both modes, including an air pocket
  under glass. `aquarium-ceiling` exercises a dry camera.
* The [horizon](../../src/render/horizon.rs) measures the circular
  request and the columns delivered to the renderer. An empty mesh
  counts as present. Enhanced with Improved Fog can temporarily close
  over late outer columns and reveal them as meshes arrive. Its
  high-altitude haze builds between 32 and 96 blocks above sea level.
  Terrain, objects, particles and weather share the distant sky target.
  Fluids, skyless dimensions and restricted visibility retain their
  environment curves. The [sky](../../src/render/shaders/sky_common.wgsl)
  keeps the square sun and moon, phase detail and rotating stars.
* [Particles](../../src/render/particles.rs) split by coverage. Opaque
  debris can write depth. Smoke, fading puffs, translucent fragments and
  other soft particles join the ordered pass with rain and snow. The
  weather control scales only visible precipitation.

### Through the window

| Dusk | Night |
|---|---|
| ![Warm torchlight through the centre pane at dusk](https://raw.githubusercontent.com/BrendanH18/VoxelCraft/e39b49693e82a1133aa7a3b53a20db1949cba79c/docs/images/2026-12-13-pen-late.png) | ![A lit chicken, cow and sheep against the darker night sky](https://raw.githubusercontent.com/BrendanH18/VoxelCraft/e39b49693e82a1133aa7a3b53a20db1949cba79c/docs/images/2026-12-13-pen-night.png) |
| **Rain and Snow at 100%** | **Rain and Snow at 25%** |
| ![Rain streaks across the hillside, frame and window](https://raw.githubusercontent.com/BrendanH18/VoxelCraft/e39b49693e82a1133aa7a3b53a20db1949cba79c/docs/images/2026-12-13-pen-storm.png) | ![Lighter rain with splashes still visible on the grass](https://raw.githubusercontent.com/BrendanH18/VoxelCraft/e39b49693e82a1133aa7a3b53a20db1949cba79c/docs/images/2026-12-13-pen-storm-quiet.png) |

These variants of `paddock-window` use 960 × 540, no HUD or equipment,
`--still-mobs`, a random tick speed of zero, and frozen time, weather
and natural spawning. Clear weather at 0.515 and 0.73 shows the change
from dusk to night. Both rain views use time 0.405. Lowering
`--weather-opacity` makes the hillside and the panes easier to see.
Ground splashes remain separate particles. Rain positions can vary
between captures.

### Measurements

At the river, the old bright horizontal band occupied the sample from
(80, 532) to (1200, 600), exclusive. The mean and 95th percentile of
8-bit luma fell from 120.3 and 149 to 89.9 and 109. On the open coast
the corresponding figures for (410, 412) to (680, 652) were 139.5 and
207 before, 140.0 and 209 after. The coast retained its bright glint.
Luma here is `(54R + 183G + 19B + 128) / 256` rounded down on PNG bytes.

In the 1920 × 1080 `day` view, all 113 requested columns were present.
The 192-block request covered a complete radius of 160 blocks in this
position. The green-channel difference between (1518, 800) and
(1629, 800) was 57 before the aerial transition and 8 in the later
capture. This samples the diagonal against the sky. A still cannot
establish how smooth the transition appears in motion.

A separate instrumented build drew each frozen view twice with identical
camera, pose, terrain, clock and effects. Only the covered-pool test
changed between readbacks.

| View | Excluded patches | Reflection draws without → with test | Changed output pixels |
|---|---|---|---|
| `village-paddock` | 12 | 138 → 0 | 0 of 921,600 |
| `river-bend` | 0 | 154 → 154 | 0 of 921,600 |
| `day` | 0 | 0 → 0 | 0 of 2,073,600 |

The extra readback was confined to that experiment.

## 7. Characters and inventory

| The [audit farm](2026-12-13-graphics-rendering-audit.md) | Same positions, new artwork |
|---|---|
| ![Plain sheep, cow and chicken above the dropped items](https://raw.githubusercontent.com/BrendanH18/VoxelCraft/e39b49693e82a1133aa7a3b53a20db1949cba79c/docs/images/2026-12-13-mobs-still-farm.png) | ![Wool, spots, horns and feathers in the same scene](https://raw.githubusercontent.com/BrendanH18/VoxelCraft/e39b49693e82a1133aa7a3b53a20db1949cba79c/docs/images/2026-12-13-mobs-still-farm-overhaul.png) |

[Pasture animals](../../src/entity/model/mob_skins/pasture.rs) use
separate original coats and age-specific parts for cattle, mooshrooms,
chickens and sheep. The head carries the horns and beak. Feeding lowers
the sheep's neck and the wool layer follows it. A layer mask confines
dye and the `jeb_` colour cycle to wool, including the undercoat. The
base animal remains visible when shorn.

![Chicken variants, sheep and cattle with different coats and horn positions](https://raw.githubusercontent.com/BrendanH18/VoxelCraft/e39b49693e82a1133aa7a3b53a20db1949cba79c/docs/images/2026-12-13-pasture-coats-overhaul.png)

[The night set](../../src/entity/model/mob_skins/undead.rs) covers
skeleton, stray, bogged, parched, wither skeleton, zombie, husk, drowned
and frostbite. Thin arms have a separate grip offset. Clothing, armour
and equipment move with the joints. An unequipped wither skeleton retains
its previous visual prop through the held-item path. This fallback
changes neither equipment in a save nor loot.

![Armour, clothing, skeleton silhouettes and skin details under torchlight](https://raw.githubusercontent.com/BrendanH18/VoxelCraft/e39b49693e82a1133aa7a3b53a20db1949cba79c/docs/images/2026-12-13-night-costumes-overhaul.png)

The [39 sheet names and sizes](../../tests/fixtures/java/26.4/actor_sheets.txt)
come from the [pinned Java 26.4 client](../../tests/fixtures/java/26.4/README.md#actor_sheetstxt).
The rig references include `CowModel`, `WarmCowModel`, `ColdCowModel`,
`SheepModel`, `ChickenModel`, `HumanoidModel`, `SkeletonModel`,
`BoggedModel`, `BabyZombieModel` and `LayerDefinitions`. The sheet
pixels and cutout patterns are original. The [packed atlas](https://github.com/BrendanH18/VoxelCraft/blob/e39b49693e82a1133aa7a3b53a20db1949cba79c/docs/images/2026-12-13-mob-atlas.png)
now uses 208 slots and reaches row 832 of 1,024. This work covers the two families above.
Other creatures retain the status in the
[earlier record](2026-12-10-v1.10-track-4-textured-mobs.md).

### Player preview and notices

| [Inventory in the audit](2026-12-13-graphics-rendering-audit.md#two-problems-visible-on-one-screen) | Same equipment, new portrait |
|---|---|
| ![An unequipped preview next to an iron chestplate](https://raw.githubusercontent.com/BrendanH18/VoxelCraft/e39b49693e82a1133aa7a3b53a20db1949cba79c/docs/images/2026-12-13-inventory-steady.png) | ![The player wearing the chestplate and holding the selected tool](https://raw.githubusercontent.com/BrendanH18/VoxelCraft/e39b49693e82a1133aa7a3b53a20db1949cba79c/docs/images/2026-12-13-inventory-steady-overhaul.png) |

A [second example with Queue Notices On](https://github.com/BrendanH18/VoxelCraft/blob/e39b49693e82a1133aa7a3b53a20db1949cba79c/docs/images/2026-12-13-portrait-survival-queued-overhaul.png)
includes iron and diamond gear and held glass.
The [preview](../../src/app/preview.rs) takes pointer angles and placement
from Java 26.4 `InventoryScreen`, `CreativeModeInventoryScreen`,
`EntityPortraitWidget.extractEntityInInventoryFollowsMouse` and
`GuiEntityRenderer`. It shares the world player builder, selected
stacks, skins, armour, stance, riding, swimming, flight, hurt and fire
state. The small [portrait target](../../src/render/portrait.rs) has
separate globals and depth. It replaces thousands of per-texel UI
vertices with one textured quad. Each side is capped at 1,024 pixels.

The menu keeps its own lighting. Idle movement uses a 20 Hz clock,
glint refreshes every frame and relevant skin or animated layer changes
invalidate the cached image. The interface unpremultiplies the sampled
image before its normal blend. The mount preview still uses its separate
path.

The optional [notice queue](../../src/app/toasts.rs) uses fixed panel
bounds, creative tabs, subtitle space and the rows occupied by system
notices. Each split-screen view uses its own UI scale and controller
inventory bounds. Tooltips and carried stacks do not make notices flicker.
An existing notice may overlap a newly opened menu until its timer
expires. A system message or a smaller view can leave too few rows for
active notices. In that case the queue uses free rows first, then pauses
the remaining notices without replaying their sounds on return. The
320 × 180 regression starts five notices, reserves one row for three
seconds, then checks that the fifth retains its remaining reading time.
With the option off, the normal five-slot timing applies.

With Queue Notices on, the number of visible notices in the same
inventory depended on the space around it.

| Window | GUI scale | Visible notices |
|---|---|---|
| 640 × 360 | 1 | All five beside the panel |
| 960 × 540 | 2 | One above |
| 1280 × 720 | 3 | None |
| 1920 × 1080 | 4 | One above |
| 2560 × 1440 | 6 | None |

The player, chestplate, boots and held block remained visible at all
five sizes. At 640 × 480 and scale 2 the recipe book covered the
inventory and the creative equipment tab showed its portrait with
clear slots.

## 8. Devices and settings

[Device selection](../../src/render/support.rs) checks the actual binding
requirements, vertex storage, base vertex, inter-stage variables, a
2,048-pixel minimum texture side and at least 16 MiB of storage per
binding. The request avoids compute and storage-texture requirements.
The largest pipelines use 16 sampled textures per fragment stage.
The [shader inputs](../../src/render/shaders/globals.wgsl) have a layout
test against Rust member offsets.

* [Logical texture addresses](../../src/render/atlas.rs) survive different
  hardware page sizes. Up to eight block arrays and two icon arrays handle
  the current 5,651 block layers and the item set. The minimum supported
  array size here is 707. A single-page shader is also available when
  the device fits both sets individually.
* Higher resolution art promotes only the affected page. With one
  32-pixel override in the last block page, the combined block and item mip payload grew
  from 9,065,144 to 15,434,424 bytes on the 2,048-layer profile.
  Promoting every page would take 36,287,160 bytes. These are logical
  mip bytes, excluding driver alignment and scratch allocations.
  Reload restores the page, pack overrides and hand skin.
* [Presentation](../../src/render/presentation.rs) handles sRGB and
  linear RGBA and BGRA surfaces. Linear output uses an sRGB working
  image and a conversion pass. A surface without copy support can
  still produce a screenshot and a pre-HUD world icon through a
  copyable target. A normal direct frame needs no readback.
* A [scripted capture](../../src/render/capture.rs) completes when the
  PNG writer finishes. A failed readback or file write ends the run
  with a nonzero exit code. Item sheets advance only after receiving
  the staged item's pixels. World icons retain their own error path.
* Hidden frames drain upload traffic separately. Surface loss and
  outdated sizes retry with backoff. When recovery detects a size
  change after layout, the next redraw rebuilds every view before
  drawing or servicing a pending screenshot. A persistent suboptimal status
  alone cannot recreate the swapchain every frame. A device loss exits
  through the application's shutdown path. Startup diagnostics include
  the log location and use a native alert for interactive Windows and
  macOS launches.
* [Submission counters](../../src/render/submission.rs) record actual
  draws, pipeline changes, pass counts, buffer and texture writes and
  copies. Chunk traffic is a subset of buffer writes. Animation traffic
  is part of texture writes. The optional [GPU timer](../../src/render/gpu_timer.rs)
  has 80 render-pass intervals per frame and eight readback slots. It
  omits incomplete timings and does not time transfers or presentation
  by the operating system.

### Recorded work

A diagnostic run logged the following totals from world load through
the saved image on Boat. The earlier build already contained the new
passes and counters. The later build tracks the actual readers of
light changes, skips covered pools and keeps light-only revisions
separate from geometry changes for that visibility test.

| Scene | Frames | Mesh jobs submitted | Results discarded | Chunk bytes uploaded | Sun map refreshes / hits |
|---|---|---|---|---|---|
| Pen, earlier | 546 | 9,919 | 3,529 | 471,305,920 | 360 / 132 |
| Pen, later | 152 | 605 | 10 | 31,874,512 | 33 / 61 |
| River, earlier | 305 | 4,448 | 1,401 | 254,306,676 | 168 / 73 |
| River, later | 125 | 562 | 27 | 32,965,764 | 30 / 32 |
| Aerial day, earlier | 1,222 | 23,100 | 5,435 | 2,202,904,568 | 162 / 974 |
| Aerial day, later | 309 | 3,135 | 872 | 280,906,244 | 3 / 221 |

The workloads were `village-paddock`, `river-bend` and `day`. Generation
and mesh workers finish asynchronously. Loading spans a different
number of frames in each run, and the simulation can advance during
loading. The counts describe actual work in these runs. They cannot
establish a frame-rate change or isolate the cost of one pass.

The final village capture logged 58 loaded mobs. Six images passed the
camera test, and another 21 poses contributed potential casters. The
last frame refreshed terrain depth in 198 draws and issued six draws
for moving casters. The corresponding river frame issued 154 draws for
a 640 × 360 terrain reflection. A cache hit removes the terrain shadow
draws. The reflection still renders when the view needs it.

## What changed after review

Ten independent Claude Opus code reviews covered the renderer, mesher,
lighting, artwork, equipment, menus, device handling and instrumentation.
The reviews were static. The tests and captures below are separate
evidence.

| Finding | Change |
|---|---|
| Internal joints showed through panes. Per-hand materials could still share depth with the wall. | Cull connected joints and give both hands their own depth range. |
| A turn could trigger a new sun map and a copy of every translucent page. | Key terrain shadows on the light volume, and cache gathered spans independently of face order. |
| Fading the entire lighting term produced an exposure ring. | Fade only occlusion. Keep the existing directional light and protect local illumination. |
| A camera-only test dropped casters behind the eye. Exempting whole classes of creatures kept too much work. | Extend bounds for attachments, test the sun volume and count shadow-only poses separately. |
| Dye relied on draw order and the new skeletal rig lost an existing prop. | Tint selected skin layers in one box and preserve the old equipped appearance. |
| The initial portrait lost the player's stance. Cursor movement interrupted notices. | Share the player pose, reserve fixed panel space and keep queuing opt-in. |
| Interpolation could change an animated cutout's material. Every alpha change invalidated the sun map. | Use source coverage for routing. Track the layers and alpha transitions relevant to cached casters. |
| A brightness-only filter softened texture detail. | Require a depth discontinuity and test a rotated checkerboard. |
| A hidden window charged uploads to its next visible frame. Session switches could leak into saves. | Drain hidden traffic separately and persist only deliberate preference changes. |

The remaining trade-offs are explicit in each stage. In particular,
the orderer still has a coarse fallback, shadows cover a finite area
and one view can reflect terrain at only one height.

## Evidence and limits

Checks and captures used an x86-64 Linux Boat sandbox, the repository's
Rust 1.100.0 toolchain, wgpu 31.0.1, Xvfb and Mesa 25.2.8 lavapipe.
The PNGs in this record are unretouched outputs from the corresponding
implementation steps. The audit images document the earlier build.
The three placed animals in the window scenes use `--still-mobs`.
Generated animals can vary between runs. For example, separate loads
of `paddock-window` reported 61 and 63 loaded mobs. The roof and
covered-pool comparisons used multiple renders of a single frame. The sheet generators in the tests produced
the material and atlas images.

### Repeating the views

See the [scene catalogue](../../tools/capture_scenes.json) and
[renderer diagnostics](../development.md#renderer-diagnostics).
These Boat commands cover the main views and their controls.

```sh
scripts/boat-capture.sh --scene density --scene compositing --scene coverage
scripts/boat-capture.sh --scene edges
scripts/boat-capture.sh --scene village-paddock --scene paddock-window --scene paddock-book
scripts/boat-capture.sh --scene river-bend --scene aquarium-ceiling --scene underwater-ocean
scripts/boat-capture.sh --scene day --scene cave-ceiling-night --scene nether-overlook --scene end
scripts/boat-capture.sh --scene pasture-coats --scene pasture-young --scene night-costumes
scripts/boat-capture.sh --scene portrait-survival --scene portrait-book --scene portrait-creative
scripts/boat-capture.sh --scene portrait-survival-queued --scene portrait-book-queued --scene portrait-creative-queued
```

The normal command uses the catalogue to build each argument list. The
runs here used the same runner inside `scripts/boat-check.sh`, with an
extra stderr log per scene for the work counts. Temporary catalogues
supplied the empty-wall backgrounds, pack variants, dusk, rain, Classic
and isolated effect controls. The split-window colour comparison adds
`--sun-shadows off` to both members of each pair.

The farm and inventory pairs use the audit's versions of
`mobs-still-farm` and `inventory`. Both set the size to 1280 × 720,
render distance to 2, and game rules to `advance_time=false`,
`advance_weather=false`, `spawn_mobs=false` and `random_tick_speed=0`.
The inventory waits nine seconds so the comparison shows the portrait
after the opening notices have expired.

### What the GPU test covers

[The opt-in test](../../src/render/surface_tests.rs) exercised three
device requests on the same Vulkan adapter.

| Array limit | Enabled features | Extra coverage |
|---|---|---|
| 2,048 | Depth comparison, alternate UI format, timing | Normal page layout and complete GPU query readback |
| 707 | Comparison, alternate views and timestamps disabled | Eight block arrays, two icon arrays, odd seams and the last layer |
| 790 | Same reduced options | Hand tiles split 8 + 8 across pages of different resolutions |

It compared real pixels across the texture boundaries, skin updates and
pack apply and removal. A synthetic three-page section with 31 overlapping
translucent faces and three palette copies matched the single-page image.
A camera move reused the gathered spans. Adding or replacing one far face
required a 16-byte copy. A two-frame alpha animation refreshed the shadow
map only when a caster used its layer.

On the 2,048-layer profile, the [offscreen caster test](../../src/render/surface_tests.rs)
placed a face behind the camera where the low sun could project it
onto visible ground. The same texture cast a shadow on an ordinary
face. With the flame marker, the ground matched the control with no
caster byte for byte. Reporting a change in the texture's alpha kept
the cached map valid. Both the opaque and cutout passes kept the face
bright when viewed from the front.
The [pack fixture](../../src/resource_pack/models/tests.rs) separately
checked both variants of fire and soul fire against a same-named
sprite in another namespace. The no-pack checksum stayed at
`0x894b_ddf4_9f0d_ae6c` over 127,232 quads.

The test also exercises an indirect screenshot, a pre-HUD icon, linear
and sRGB conversion, a hidden frame with pending uploads, surface
recreation, resizing to 193 × 109 and four views with menu blur. It
compares the two held materials against open sky and a near wall, swaps
them, changes skin and pack art with a portrait open, and checks for
glint movement within one tick. The single-page texture shader and all
paged variants have Naga validation. The physical adapter exposed at
most 2,048 layers, so the single-array texture path has no hardware
readback from this run.

### Capture checks after review

On the first PR revision a missed resize let the renderer start a
193 × 109 frame with a 273 × 149 viewport. With the fix, each of the
three Vulkan configurations skipped the stale layout, retried at the
new size and completed the pending four-view readback. The single-view
case also retried at the new size.

The restore test now waits for X11 to report the requested dimensions.
It passed on all three profiles both under plain Xvfb and with a temporary
window manager that delayed each change from 192 × 108 to 193 × 109 by
300 ms. The manager logged all three delays.

In wgpu-core 31.0.1, losing the surface during configuration reports
`InvalidSurface` through the validation error channel. A device error
scope around [configuration](../../src/render/presentation.rs) catches
that failure so the renderer can recreate the surface on its next retry.
The Vulkan test used zero width to trigger that channel, checked the
pending retry and recreated the surface before drawing four views. The
timing test checks the 250 ms backoff. These tests did not disconnect a
physical display or simulate device loss.

Five runs of the game under Xvfb and Mesa checked the exit status. For
the successful runs the PNG checks covered dimensions, chunk checksums,
the end marker and decompressed byte counts.

| Run | Exit | Evidence |
|---|---|---|
| Title screen | 0 | One 320 × 320 RGBA image |
| Title screenshot to a directory | 1 | File creation failed |
| World screenshot to `/dev/full` | 1 | The writer reported no space left |
| Panorama and item indices 2 and 13 | 0 | Six 320 × 320 RGB faces, a 1920 × 320 sheet and a 320 × 320 world image |
| Item review with a file as the sheet directory | 1 | The run stopped before the final screenshot |

A unit test separately injected a failed GPU map result for both
destinations. The window tests used working readback buffers.

### Verification commands

[Boat checks](../development.md#boat-checks) ran the following commands
inside the worktree sandbox. The two main unit runs use the same filters.
The binary covers the app and renderer. The library covers meshing,
lighting, simulation, character models and resource packs.

```sh
python3 -m unittest tools/test_capture_scenes.py
cargo clippy --profile ci --locked --tests --example headless -- -D warnings
filters="render:: mesh:: resource_pack:: entity::model:: entity::player_model::
  entity::mob::hostile:: entity::effect_triggers::
  the_dead_topple_for_twenty_ticks_and_the_hurt_flash_ten
  world::lighting:: world::remesh_tests:: world::command_edits::
  app::settings:: app::options:: app::startup:: app::creative:: app::toasts::
  app::preview:: app::hand:: app::hands:: app::split:: app::benchmark::"
cargo test --profile ci --locked --lib -- $filters
cargo test --profile ci --locked --bin voxelcraft -- $filters
cargo test --profile ci --locked --lib --bin voxelcraft --no-fail-fast -- mesh:: render:: resource_pack::
cargo test --profile ci --locked --test resource_packs --test resource_pack_models --test pack_models_round2
cargo test --profile ci --locked --no-fail-fast \
  --test capture_scenes --test headless_simulation --test server_commands \
  --test model_states_persistence --test lighting_persistence --test save_compat \
  --test java_mob_equipment --test java_item_models --test atmosphere \
  --test resource_pack_models --test resource_packs --test pack_models_round2
cargo test --profile ci --locked --lib -- world::block::tests:: \
  world::tests::a_streaming_light_budget_settles_to_the_same_light \
  world::tests::edits_raycast_and_physics \
  world::tests::water_spreads_seven_blocks_and_dries_up \
  world::tests::furnaces_light_up_smelt_save_and_spill \
  simulation::survival::tests::falls_through_player_physics \
  entity::draw_distance:: entity::shadow:: content::farm_variant::
cargo test --profile ci --locked --bin voxelcraft -- \
  app::server:: app::levels:: app::menu:: app::hud:: app::title::
cargo build --profile ci --locked --bin voxelcraft
python3 tools/validate_assets.py --executable "$CARGO_TARGET_DIR/ci/voxelcraft"
cargo clippy --profile ci --locked --no-default-features --tests --example headless -- -D warnings
cargo test --profile ci --locked --no-default-features --test headless_simulation \
  --test server_commands --test save_compat --test lighting_persistence
```

The extra rendering checks used the [capture environment](../development.md#renderer-diagnostics)
with `DISPLAY` pointing at Xvfb. To generate the two sheets and run the
Vulkan test in that environment use the following command.

```sh
VC_SURFACE_SHEET="$CARGO_TARGET_DIR/surface.png" VC_MOB_ATLAS_SHEET="$CARGO_TARGET_DIR/atlas.png" \
  cargo test --profile ci --locked --bin voxelcraft -- surface_sheet mob_atlas_sheet \
  render::surface_tests::window_and_reduced_device --ignored --nocapture
```

The worktree's normal full transfer was too slow to finish within the
initial sandbox lease. For these checks a temporary transfer step
verified the 2,242 baseline Git blobs and their modes in Boat and
applied the worktree delta there. The build inputs included the new
source files, fixtures and scene catalogue. Local evidence images and
the two verification reports stayed outside the build. The standard
Boat script handled the sandbox, toolchain and locked dependency fetch.
Socket Firewall Free does not cover `rustup`, `apt-get` or direct
downloads of the pinned Java reference.

### Results

| Check | Outcome |
|---|---|
| Rust formatting and Git whitespace | `cargo fmt --check` and `git diff --check` passed |
| Documentation links | `python3 tools/check_doc_links.py` found no broken links in 396 Markdown files |
| Clippy, normal and `--no-default-features` | Both passed with warnings denied |
| Library | 407 passed across the main filter and additional world, physics, distance and variant tests |
| Client | 308 passed across the main filter and additional HUD, server, level, menu and title tests |
| Vulkan readback and two sheet generators | 3 passed under Xvfb |
| Integration tests, 12 targets | 81 passed |
| Headless simulation, commands, save compatibility and lighting | 30 passed without client dependencies |
| Capture tooling and embedded assets | 9 Python tests passed. All 9 embedded resources passed validation |

These counts refer to individual runs. Some headless checks exercise the
same cases as the regular build. Ignored timing probes, older art exports
and the opt-in live save cycle stayed outside the counts. The options
test wrote and reopened a preferences file, retaining intentional menu
changes across an autosave while discarding untouched session overrides.

### Checks after the second PR review

The targeted rerun covered 184 client tests, 68 library tests, 13
integration tests and the Vulkan window test. The delayed resize run
repeated the same window test. These counts overlap the earlier runs.

```sh
cargo test --profile ci --locked --bin voxelcraft -- render:: app::toasts:: \
  app::pad_menu:: app::gamepad:: app::split:: app::item_review::
WGPU_BACKEND=vulkan xvfb-run -a cargo test --profile ci --locked --bin voxelcraft -- \
  render::surface_tests::window_and_reduced_device --ignored --nocapture
cargo test --profile ci --locked --lib -- resource_pack:: waypoints::art::
cargo test --profile ci --locked --test resource_packs --test resource_pack_models --test pack_models_round2
cargo clippy --profile ci --locked --tests --example headless -- -D warnings
cargo clippy --profile ci --locked --no-default-features --lib -- -D warnings
```

### Remaining evidence

The full cross-platform CI suite has not run on this worktree. These
checks cover software Vulkan on Linux. Physical GPU behaviour, Metal,
DirectX 12, native alert dialogs and real monitor changes are untested
here. The owner's ordinary play remains the evidence for motion,
comfort and performance. No frame-time benchmark or release acceptance
claim follows from these captures.
