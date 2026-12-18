# VoxelCraft graphics and rendering audit

[Findings](#what-i-would-change-first) · [Glass](#three-independent-glass-failures) · [Draw limit](#a-draw-can-outgrow-the-index-buffer) · [Frame](#how-a-frame-is-built) · [Art](#the-art-direction) · [Light](#sun-shade-and-local-light) · [Water](#water-weather-and-the-horizon) · [Creatures](#creatures-the-player-and-animation) · [UI](#interface-settings-and-screen-composition) · [Measurements](#what-the-counters-miss) · [Plan](#how-i-would-deliver-the-overhaul) · [Evidence](#evidence-and-limits)

13 December 2026 UTC · VoxelCraft 1.11.0 · `4d9dd8a845be`

This is the original diagnosis and the experiments against that build.
The [implementation record](2026-12-13-graphics-overhaul.md) shows what
changed in the game, including the new controls and repeat captures.

## What I would change first

**Keep the renderer. Fix what disappears, then give the world more depth.**
The strongest change I saw came from making trees, posts and roofs cast
directional shadows. The same original art became easier to read. The
[village study](#sun-shade-and-local-light) also shows the cost and what
still needs work. Animals need to share the light and some grass in
shade loses too much detail. A [tighter shadow pass](#cutting-the-shadow-workload)
cut the extra village draws from 271 to 78 with an identical still.

**First priority is a reproducible crash.** In the current build a
14 × 14 × 14 array of oak fences in one chunk exceeded the shared
index buffer and stopped the game. A 13 × 13 × 13 array rendered.
[The stress case](#a-draw-can-outgrow-the-index-buffer) is synthetic.
A small standalone change let both the 14³ and 16³ cases render and
kept three successful controls byte-for-byte identical.

There are four distinct transparency problems. A pane can be a black
wall, two sheets of glass can change colour across a chunk boundary,
one hand can affect the other, and [turning a model in a resource
pack](#rotating-a-pack-model-changes-its-opacity) can make it opaque.
Changing the artwork alone would leave those errors in place.

Use the village as the first place to bring the changes together. See
through a window from either side, recognise a cow at a glance and follow
a path into shade. Then test a coast, a cave and a dark dimension. Each
should keep its own mood.

| Order | What the player gets | Why it belongs here |
|---|---|---|
| 1 | Large builds draw safely. Panes, stacked glass and held blocks have a consistent appearance. | The [draw limit](#a-draw-can-outgrow-the-index-buffer) is too small for geometry the mesher produces. The 14³ case sent [2.44 GiB of mesh data](#one-bulk-edit-sends-thousands-of-versions-of-the-same-mesh) through the upload path for one chunk. [Compositing](#three-independent-glass-failures) changes what is visible. |
| 2 | A coherent look from the inventory icon to the placed block, including at a distance. | Cutout coverage changes sharply between mip levels. Several paths make independent decisions about the same surface. |
| 3 | Sunlight, shadows, water, fog and weather describe the same place. | The current sky and block lighting are a sound base. The largest missing outdoor cue is terrain casting light-dependent shadows. |
| 4 | Animals, held items, dropped items and effects look at home in that world. | Only 13 of 89 default mob builds emitted skinned boxes. Appearance varies even within one farm. |
| 5 | Players can select and understand the result on their hardware. | The menu couples two options. Current counters miss work the overhaul would add. Instrumentation starts with step 1. |

The order is a recommendation. There is no new release assignment, change
to the [reference policy](../roadmap.md#12-reference-version-policy) or
upgrade to any requirement's verification status. The renderer in this
checkout still produces the baseline. Experiments below ran in disposable
copies on Boat.

## Three independent glass failures

### A pane can be an opaque wall

![Current renderer showing the same stripes behind glass, a black clear pane, a solid red pane and a red glass block](https://raw.githubusercontent.com/BrendanH18/VoxelCraft/e39b49693e82a1133aa7a3b53a20db1949cba79c/docs/images/2026-12-13-window-materials.png)

From left to right the windows are clear blocks, clear panes, red panes and
red blocks. Follow either black stripe across the wall. It disappears in
the two middle windows. In the centre row at y = 360, the clear block at
x = 230 reads RGB (172, 174, 175) and the clear pane at x = 512 reads
(1, 1, 2). These are captured bytes at 1280 × 720.

[Paned blocks](../../src/world/colors.rs#L274-L276) use shaped geometry.
The [shaped pass selector](../../src/mesh.rs#L1644-L1676) handles a list
of cutouts and a special case for portals. Both pane types fall through
to opaque. An isolated pane produced six opaque quads in the mesh probe.
The [opaque fragment](../../src/render/shaders/chunk.wgsl#L854-L858)
forces alpha to one, including the clear centre of the glass texture.
Clear glass blocks already use the cutout pass and coloured glass blocks
already blend.

**First fix.** Give clear panes cutout coverage and stained panes blended
coverage. Carry the surface's alpha policy through shaped, baked and item
geometry. Check joined edges, isolated posts, waterlogged states, back faces,
differently coloured neighbours and pack overrides. A UV-only test can pass
while all six faces go to the wrong pipeline.

### Moving the same windows changes their colour

| Both layers in one chunk | Two blocks farther along Z |
|---|---|
| ![Red glass in front of blue appears predominantly blue](https://raw.githubusercontent.com/BrendanH18/VoxelCraft/e39b49693e82a1133aa7a3b53a20db1949cba79c/docs/images/2026-12-13-window-stack-local.png) | ![The same arrangement across the boundary appears predominantly red](https://raw.githubusercontent.com/BrendanH18/VoxelCraft/e39b49693e82a1133aa7a3b53a20db1949cba79c/docs/images/2026-12-13-window-stack-split.png) |

In both views the camera faces +Z. Red is in front, blue behind, white
concrete beyond. The camera, both windows and backing all move together.
The glass goes from z = 28 and 30 to z = 30 and 32. The second pair straddles
a chunk boundary. Across the central rectangle x = 405..874, y = 250..469,
**all 103,400 pixels changed**. Mean RGB went from (51, 45, 84) to
(86, 39, 47). The mean absolute difference was 26.03 per channel on a
0–255 scale. The sky is outside the measurement.

[Visible chunks](../../src/render/mod.rs#L2081-L2092) are sorted by distance
to their centres. The translucent walk reverses that order. Inside a chunk,
[face groups](../../src/mesh.rs#L356-L367) keep the
[mesher's order](../../src/mesh.rs#L2018-L2027). Along +Z the nearer red
surface can be blended first. Source-over blending depends on the order.
Crossing a boundary can therefore put a different material in front.

**First fix.** Keep the compact, direction-grouped opaque path. For regions
with overlapping translucent faces, retain sortable face centres and stable
IDs alongside the mesh. Build a per-view order for visible regions, with
an inexpensive path for single planes. Invalidate after edits or a relevant
view change. Consider neighbouring regions together when their depth ranges
overlap. A per-chunk sort alone cannot order two intersecting depth ranges.
Test ±X, ±Z, vertical views, camera rotation, equal depths, water through
glass and a second camera. A single reversed face group is a useful
diagnostic for these two parallel planes. Intersections need a separate
decision about splitting surfaces or accepting an approximation.

### An item in one hand can change the other

| Main hand holds glass | Main hand holds gold |
|---|---|
| ![Both gold and red glass are clipped along the top of the wall](https://raw.githubusercontent.com/BrendanH18/VoxelCraft/e39b49693e82a1133aa7a3b53a20db1949cba79c/docs/images/2026-12-13-window-main-hand.png) | ![Both blocks extend above the wall but the red glass becomes opaque](https://raw.githubusercontent.com/BrendanH18/VoxelCraft/e39b49693e82a1133aa7a3b53a20db1949cba79c/docs/images/2026-12-13-window-off-hand.png) |

Look at the tops of both blocks along the white wall. On the left the sky
erases both tops with a straight horizontal cut, even the gold. On the
right the silhouettes survive, but the glass in the other hand is solid.

The [HUD supplies a flag per hand](../../src/app/hud.rs#L647-L690).
[Hand geometry](../../src/render/hand.rs#L397-L413) combines both and
[block model submission](../../src/render/block_model.rs#L700-L738)
selects a pipeline using the main hand. Two problems interact.

1. Both hands inherit the same depth and blend behaviour. Gold can
   enter the blended path. Red glass can pass a 0.5 cutout threshold
   and then write opaque colour.
2. [Blended models](../../src/render/block_model.rs#L631-L647) depth-test
   without writing depth. The [sky is drawn afterwards](../../src/render/mod.rs#L2312-L2319).
   Over empty space the sky still passes its depth test and overwrites
   the early colour. Glass over solid scenery can survive.

**First fix.** Classify each hand separately, including its arm, map and
pattern surfaces. Compose the hands after the completed world, preserving
the hand projection and a well-defined depth policy for their own parts.
Keep the HUD sharp above them. A sky reorder alone leaves the second
failure. Inspect slime shells, banners, transparent drops, nameplates and
cloud edges for related ordering problems. The hand reproducer establishes
the defect for held items. These other cases need their own evidence.

### What changed in an isolated build

| Coverage assigned by surface | Held items composed separately |
|---|---|
| ![Stripes now visible through both pane windows](https://raw.githubusercontent.com/BrendanH18/VoxelCraft/e39b49693e82a1133aa7a3b53a20db1949cba79c/docs/images/2026-12-13-window-materials-study.png) | ![Both held blocks retain their silhouettes above the horizon](https://raw.githubusercontent.com/BrendanH18/VoxelCraft/e39b49693e82a1133aa7a3b53a20db1949cba79c/docs/images/2026-12-13-window-main-hand-study.png) |

I changed the two pane classifications, reversed the negative-facing
translucent slices within a face group for the parallel-plane test, and
split the two hands by material, delaying the blended hand until after
the world. No art, camera or placement changed.

* At (512, 360) the clear pane went from (1, 1, 2) to (169, 174, 174).
  The stripe at (512, 301) now reads (17, 18, 21). The stripe is also
  visible through the red pane.
* **Zero of 103,400 overlap pixels changed** when the windows were
  translated in this build. Both matched the red-dominant split view.
  The reversal diagnoses this particular ordering error. It will fail
  for other camera directions and overlapping groups.
* With glass in the main hand, the first strongly red or gold pixel
  moved from row 578 to 524 at x = 351 and 927. In both hand arrangements
  all eight sampled columns now agree on silhouette height. I scanned
  rows 440–649 at x = 106, 187, 284, 351, 927, 983, 1087 and 1171 for
  the first pixel with R > B + 22.

These small interventions identify separate causes. A production change
must also order geometry inside a hand, handle both hands when they are
translucent and survive camera motion and material changes.

## A draw can outgrow the index buffer

The [index allocation](../../src/render/mod.rs#L1220-L1228) covers
32³ ÷ 2 × 6 = **98,304 quads**. This is a useful size for checkerboard
cubes. The [draw loop](../../src/render/mod.rs#L2282-L2304) submits
`0..quads * 6` for a whole contiguous run. Nothing splits a run that
exceeds the available indices. Detail geometry can put many faces in
a cell.

I ran the actual CPU mesher with a 32³ centre chunk, empty neighbours,
uniform sky level 15, no block light, no pack and no biome blending. Each
row is a uniform fill. With the eye inside the chunk bounds,
[`face_runs`](../../src/render/mod.rs#L308-L328) coalesced each row into
one run. The largest **single group** also shows why this matters for an
eye outside the chunk.

| Fill | Quads in the run | Largest face group | Draws if split at 98,304 |
|---|---:|---:|---:|
| Stone | 6 | 1 | 1 |
| Water | 10 | 2 | 1 |
| Stone stairs | 360,448 | 65,536 | 4 |
| Glass panes | 704,512 | 159,744 | 8 |
| Iron bars | 1,019,904 | 319,488 | 11 |
| Oak fences | 1,466,368 | 286,720 | 15 |

The largest example needs about 22.4 MiB of quad records for one chunk before allocation
rounding. Splitting draws solves the indexing issue. It leaves the cost
of generating, uploading and keeping that geometry.

### A smaller case crashes the current build

I placed cubes of oak fences in an otherwise open chunk using the stock
game's scripted placement path. The camera was in the same chunk, clear
of the fences. In both failing cases every block was placed successfully.
At command encoder finish, wgpu reported a draw index beyond 589,824
and the main thread panicked. This was reproducible with two sizes on
software Vulkan. I have no estimate of how frequently it occurs in play.

| Edge | Fence blocks | Current build | Indices requested by the failing draw | With draw split |
|---:|---:|---|---:|---|
| 12 | 1,728 | Rendered | — | Identical PNG |
| 13 | 2,197 | Rendered | — | Identical PNG |
| 14 | 2,744 | Validation panic | 710,304 | Rendered |
| 16 | 4,096 | Validation panic | 1,069,056 | Rendered |

| 14³, standalone draw split | 16³, standalone draw split |
|---|---|
| ![Oak fence grid 14 blocks to a side rendered with the bounded runs](https://raw.githubusercontent.com/BrendanH18/VoxelCraft/e39b49693e82a1133aa7a3b53a20db1949cba79c/docs/images/2026-12-13-fences-14-study.png) | ![Oak fence grid 16 blocks to a side rendered with the bounded runs](https://raw.githubusercontent.com/BrendanH18/VoxelCraft/e39b49693e82a1133aa7a3b53a20db1949cba79c/docs/images/2026-12-13-fences-16-study.png) |

Use the [capture runner's inclusive fill](../../tools/capture_scenes.py#L66-L77)
in an isolated test world. For edge `n`, the low corner is
`(16 − floor(n/2), 146 − floor(n/2), 12)`. The high corner adds
`n − 1` to every axis. Use seed 42, creative, noon, clear weather,
640 × 360, render distance 2, no HUD, pose `16,146,3,90,0`, and the
same rules as `window-materials`. Keep this separate from routine image
capture until it is fixed.

**Small, independent fix.** I tested a standalone patch that splits
contiguous runs in `face_runs` at the index capacity. The existing
draw loop advances the base vertex by four per emitted quad, preserves
the instance and order, and counts each draw. Its new unit test checks
nonzero starts, empty, limit − 1, limit, limit + 1, multiples, a
remainder, a gap from culling and a single oversized face group. The
14³ draw becomes two draws of 98,304 and 20,080 quads. The 16³ draw
also fits in two. The `window-materials` control produced an identical
PNG too. All five captures ran without the other studies. This patch
remains separate from the game pending review.

Check the underlying shape costs separately. Look for hidden internal
faces on joined shapes. Only merge faces when UVs, lighting, tint and
surface semantics agree.

### One bulk edit sends thousands of versions of the same mesh

The first bounded study rendered the 14³ case as well as the 13³
control. I counted calls and quad records entering [mesh upload](../../src/render/mod.rs#L1902)
for chunk (0, 4, 0) over each fresh process through the captured frame.
These are cumulative input volumes, including any empty versions. Peak
resident memory and actual transfer traffic would require separate measurements.

| Edge | Upload calls for one chunk | Cumulative quads | Quads in last mesh | Cumulative 16-byte payload |
|---:|---:|---:|---:|---:|
| 13 | 2,209 | 104,485,602 | 94,302 | 1.56 GiB |
| 14 | 2,757 | 163,520,448 | 118,384 | 2.44 GiB |

The last 14³ mesh has about 1.81 MiB of quads. [Scripted placement](../../src/app/mod.rs#L2507-L2536)
issues individual [world edits](../../src/world/mod.rs#L1662-L1674).
An [immediate rebuild](../../src/world/mod.rs#L2158-L2178) can queue
a fresh version each time. [Rendering](../../src/app/mod.rs#L3176-L3181)
drains the list and uploads each version even when a later entry replaces
it before drawing. This is a stress case for scripted builds. How often
other edit paths enqueue repeated versions remains to be measured.

### Keeping the last pending mesh

I tried a narrower change on top of the standalone draw split. During
the scripted placement loop only, I kept the last pending mesh for each
affected chunk. The first appearance of each chunk determined its slot.
Earlier work, every call to edit the world, light processing and the
later redstone tick stayed intact. The loop still built every version.

| Scene | Versions produced | Versions queued after reduction | Quad records produced | Quad records kept |
|---|---:|---:|---:|---:|
| Grove | 1,441 | 4 | 330,822 | 3,124 |
| Window materials | 462 | 2 | 20,476 | 478 |
| Fences 13³ | 2,197 | 1 | 103,353,978 | 94,302 |
| Fences 14³ | 2,744 | 1 | 162,099,840 | 118,384 |
| Fences 16³ | 4,096 | 1 | 364,340,736 | 178,176 |

All five PNGs matched their controls byte for byte. For 14³ I also ran
the same instrumented binary with reduction bypassed. I compared the
final affected chunk coordinates, quads, face counts and tint tables in
key order. All 1,894,276 bytes matched, including hidden geometry.

The table counts just the placement loop, across all affected chunks.
From process start to capture, the central chunk in the paired 14³ run
went from 2,756 uploads to 13, or 163,520,448 to 1,538,992 quad records.
That takes cumulative quad input from **2.44 GiB to 23.5 MiB**, a 99.1%
reduction. The first measurement above had one more call with the same
total payload. Work outside the loop still matters. This is evidence
about submitted data. It gives no general speedup estimate.

Start with this narrow boundary. Before widening it, preserve the last
empty mesh or removal, version checks, ordering across unloads and
instant feedback for single edits. Then investigate deferring rebuilds
in known batches. The existing [edit and lighting paths](../../src/world/mod.rs#L1662-L1686)
already separate some of this work. Preserve gameplay notifications and
flush lighting before dependent reads. Check border lighting, support
changes, fluids, redstone and save/reload against the unbatched path.

## How a frame is built

The [client](../../Cargo.toml#L14-L68) uses wgpu 31 with Metal, DX12 and
Vulkan backends selected by platform. The [simulation boundary](../architecture.md#simulation-boundary)
lets a headless world run without a window, sound device or GPU. Preserve it.

| Stage | Current implementation | Keep or change |
|---|---|---|
| World to mesh | [World](../../src/world/mod.rs#L2041-L2090) snapshots the centre and 26 neighbours, light and column heights. [Mesh jobs](../../src/mesh.rs#L296-L347) fill a 36³ padded region. Version checks drop obsolete results. | Keep authoritative sky and block light, the two-cell margin, and immediate feedback for edits. Visual shadows must never affect spawning, crops or saves. |
| Mesh to GPU | [Greedy and shaped geometry](../../src/mesh.rs#L1269-L1336) shares 16-byte records. Four passes group by orientation. A tint palette follows each mesh in the [arena](../../src/render/arena.rs#L148-L214). | Keep vertex pulling, shared indices, face culling and camera-relative coordinates. Track allocation churn and unusually large runs. |
| View preparation | [Main camera](../../src/app/mod.rs#L3146-L3153) and [additional views](../../src/app/split.rs#L485) build per-eye state. [The renderer](../../src/render/mod.rs#L2072-L2111) uses reverse Z, an infinite projection, four frustum planes and a centre-distance sort. | Share camera extraction, culling inputs and material rules across views. Preserve independent fog, visibility, UI scale and skins. |
| World colour | Optional glow mask. Opaque, cutout and two-sided cross terrain, entities, block models including hands, particles, sky, clouds, damage, selection, translucent terrain, weather, border and glow composite. | Split depth-writing geometry from blends. Finish the background before any dependent transparency. Give weather, emissive effects and first person explicit positions in the order. |
| Interface and output | [HUD and menus](../../src/render/mod.rs#L2345-L2376) have separate draws. A menu may include a [six-pass blur](../../src/render/blur.rs). A world icon omits the HUD. The frame can be captured and presented. | Keep the UI colour path and exact sampling. Test blur, title, resize, icon capture and split view on every new target layout. |

### A practical pass order

1. Build one immutable description per eye. Include camera basis, projection,
   effect strength, fluid state, fog endpoints, sun, lightmap, viewport and
   accessibility settings. Prepare the shared scene once where possible.
2. Build only the auxiliary images needed for this view, such as glow and a
   nearby sun map. Cache by world version and view where valid.
3. Draw opaque and cutout world geometry, solid entities and opaque models.
   Fill the far background against reverse-Z depth. Give cloud colour and
   cloud depth an explicit contract.
4. Compose water, glass, translucent entities and world items with consistent
   depth ordering. Treat cracks and outlines according to the surface they
   belong to. Resolve weather, border and the visible-through-walls glow.
5. Finish any world-only filtering, then hands, HUD, optional menu backdrop
   blur and sharp menus. Keep world icons and no-HUD screenshots on the
   correct side of this boundary.

These are ordering constraints. Several draws can stay in one GPU render
pass. The current [main depth attachment](../../src/render/mod.rs#L2254-L2261)
is single-sample D32 with a zero clear and a discard at the end. Any
later effect that reads it needs an explicit store and a compatible
texture, or a separate depth representation. Splitting the pass and
retaining full-resolution intermediates has a bandwidth cost.

## The art direction

Use the original, low-resolution artwork to make light, material, scale
and motion agree. From across a valley the landforms and tree masses
should be clear. At a path junction, bark, planks, soil and rock should
separate by value and grain. At arm's length the player should recognise
a material from the corner of a block, a dropped stack or a hotbar icon.
Reserve the brightest small accents for active or emissive objects.
Preserve the crisp silhouettes and the integer GUI grid.

| View I reviewed | What works | What I would change |
|---|---|---|
| `village-paddock` | A yellow hay pen against green and pink foliage gives a strong focal point. The short fence, path and terraces read immediately. | Ground the fence, posts and trees with directional shade. Break up long areas of identical grass sides. Bring the window openings and farm animals to the same level of finish. |
| `day`, `dusk`, `night` | Large forms remain readable from above. The square sun, cloud silhouettes and sky colours establish time. | A conspicuous diagonal boundary in the water fade and a broad featureless horizon draw the eye at altitude. Compare a flight through chunk corners with a ground-level approach before changing fog distances. |
| `river-bend`, open ocean | Underwater plants and the bottom remain visible. Enhanced adds a moving sun path to open water. | Broad white-blue bands appear immediately below a high dirt bank. Limit sky access in enclosed water and vary the reflection by view angle and surroundings. |
| `underwater-ocean` | The monument, kelp and foreground creatures occupy different depths. | The upper field is nearly uniform saturated blue. Give the water surface a subtle underside and retain silhouettes in the middle distance. Keep vision effects meaningful. |
| `rain`, cave ceiling, Night Vision | Rain is unmistakable. The same ore ceiling shows local pools of light, and Night Vision reveals the corners. | Reduce distracting near-camera streaks in an optional mode. Preserve warm local light and ore recognition. Avoid lifting all dark values together. |
| `nether-overlook`, `end` | Lava, particles, crystal beams and the dark towers establish very different spaces. | The repetition on a large lava lake is pronounced. Vary the phase and broad structure of molten patches. Separate far terrain from the sky without washing out the End's black silhouettes. |
| Material, farm and UI plates | The basic silhouettes, familiar component layout and pixel typography hold up. | Finish the common creatures and close materials before rare variants. Check bursts of notifications against small screens. |

### Materials at three distances

The [asset manifest](../../assets/manifest.json) lists nine file-backed
resources in its `resources` array. They comprise one stone texture, one
stone model, one audio clip and six panorama faces. That count excludes
the [font](../../assets/font/glyphs.txt), generated artwork, other data
and resource packs. Most of the art is authored in Rust. Examples include
[material textures](../../src/render/material_textures.rs), [item sprites](../../src/render/item_sprites.rs)
and [mob skins](../../src/entity/model/skins.rs). A change to an artist's
palette or a family of marks often involves code and a build.

* **Landscape.** Start with grass tops and sides, dirt, bark, leaf masses,
  exposed rock and water. Use restrained, seeded variants that share edge
  colours. Keep large patterns stable in world space across chunk borders.
  Avoid per-block contrast jumps and regular noise on every pixel.
* **Built spaces.** Start with oak and spruce, cobble, stone brick, glass,
  frames, roofs, paths, workstations and lamps. Establish joint thickness,
  wear locations and grain direction. A manufactured seam should connect
  across faces. Keep ore clusters recognisable by shape as well as hue.
* **In hand.** Compare a placed face, held block, dropped stack, inventory
  slot, recipe result and debris at the same time. Preserve familiar colour,
  key marks and tint ownership. Test both built-in art and overrides.

Extend the [existing art contract](../art-and-ui.md#palette-and-contrast)
and [original asset pipeline](../restructuring.md#str-04--original-asset-pipeline).
For each family, record source, licence, tile size, face orientation, palette,
tint, coverage, animation and allowed variation. Generate contact sheets,
small-scale previews and checks for UV bounds, missing layers, alpha ranges,
seams and duplicate overrides. Keep generated fallbacks and numeric IDs.
Use original or appropriately licensed art. An external visual reference
does not license copying a texture, model, font or sound.

### Thin features vanish and leaves fill in

The [mip generator](../../src/render/textures.rs#L1242-L1280) averages
alpha and weights the RGB bytes by alpha. The [cutout shader](../../src/render/shaders/chunk.wgsl#L861-L883)
discards samples below 0.5. I counted generated alpha bytes at least 128
at each exact mip. The denominator changes at each level.

| Built-in layer | 16² / 256 | 8² / 64 | 4² / 16 | 2² / 4 | 1² / 1 |
|---|---:|---:|---:|---:|---:|
| Clear glass | 70 | 6 | 0 | 0 | 0 |
| Oak leaves | 228 | 56 | 16 | 4 | 1 |
| Birch leaves | 230 | 60 | 16 | 4 | 1 |
| Short grass | 74 | 12 | 4 | 2 | 0 |
| Poppy | 45 | 7 | 2 | 0 | 0 |
| Dead bush | 33 | 1 | 0 | 0 | 0 |
| Ladder | 104 | 8 | 8 | 0 | 0 |
| Iron bars | 160 | 32 | 8 | 4 | 1 |

These are source coverage counts. The visible fraction also depends on
distance and filtering. The [sampler](../../src/render/mod.rs#L767-L783)
uses nearest texels within a level and linear interpolation between levels.
Glass loses every surviving texel by 4². Oak fills every texel at 4².
Both behaviours can undermine a silhouette during motion.

### How much of a window survives at a distance

I also compared two walls with empty frames at three distances, on the
same 640 × 360 viewport. For each pair I counted pixels differing in any
RGB channel in a central square of each opening.

| 16 blocks | 32 blocks | 64 blocks |
|---|---|---|
| ![Glass grid on the left and leaves on the right](https://raw.githubusercontent.com/BrendanH18/VoxelCraft/e39b49693e82a1133aa7a3b53a20db1949cba79c/docs/images/2026-12-13-walls-16.png) | ![The glass grid becomes sparse](https://raw.githubusercontent.com/BrendanH18/VoxelCraft/e39b49693e82a1133aa7a3b53a20db1949cba79c/docs/images/2026-12-13-walls-8.png) | ![The left opening looks empty at distance](https://raw.githubusercontent.com/BrendanH18/VoxelCraft/e39b49693e82a1133aa7a3b53a20db1949cba79c/docs/images/2026-12-13-walls-4.png) |
| Glass 4,132 / 16,384 (25.2%) | Glass 335 / 4,096 (8.2%) | Glass 0 / 1,024 (0%) |
| Leaves 14,698 / 16,384 (89.7%) | Leaves 3,762 / 4,096 (91.8%) | Leaves 961 / 1,024 (93.8%) |

The planes are 10 × 12 blocks at z = 48, y = 164–175. Glass spans
x = 17–26, oak leaves x = 5–14. The eye is at (16, 170, 48 − distance),
facing +Z at 70° field of view. Render distance is 2 for the first two
and 3 for the last. For nominal pixels per block `s = 16, 8, 4`, the
sample squares have side `8s` and centres `(320 ± 6s, 180)`. The glass
on the left became indistinguishable from sky inside the sample.

**Recommendation.** Separate alpha-tested and genuinely blended mip
policies. For cutouts, compare per-level coverage correction with
hand-authored small mips for thin manufactured lines. A 1² binary sample
cannot represent arbitrary partial coverage. Decide the distant silhouette
per family. Leave continuous transparency continuous. Compare alpha-weighted
linear-light colour filtering to the current byte average using the art
guide's captured palette. Check a slow approach, sideways motion and
oblique paths with mip levels 0 through 4 and a pack reload. Trial an
optional oblique filtering mode only after the coverage errors are understood.

### A single large replacement changes the whole texture budget

A [layer override above 16 pixels](../../src/render/pack_textures.rs#L111-L119)
promotes both block and item arrays to 32². The [resize path](../../src/render/mod.rs#L725-L766)
regenerates the arrays, and [upsizing](../../src/render/textures.rs#L1183-L1211)
repeats the small art. Generated RGBA bytes, including all mip levels, were
as follows.

| Array | Layers | 16², five levels | 32², six levels |
|---|---:|---:|---:|
| Blocks, including reserved slots | 5,651 | 7,707,964 B | 30,854,460 B |
| Items | 995 | 1,357,180 B | 5,432,700 B |
| **Combined** | **6,646** | **8.65 MiB** | **34.61 MiB** |

The **25.96 MiB increase** excludes staging, alignment, old arrays during
replacement, the separate big-art page, atlases, depth and frame targets.
It is a payload calculation. Actual device allocation depends on the
backend. With the current level-4 sampler clamp the sixth level of a 32²
layer lies beyond the selectable range. Check intended pack filtering
before changing that behaviour.

First collect resize counts, dirty layers, animation uploads, conflicts and
peak live bytes on pack apply, change and removal. Keep the small arrays
resident if sparse large overrides justify the extra binding and lookup.
An alternative is rebuilding only pages that contain changed large layers.
Keep the current path for dense replacements until a comparison supports
the added complexity. Verify restoration of hand skins, sprite masks,
particle colours and animated frames.

### Rotating a pack model changes its opacity

| All faces parallel | Only middle windows rotated |
|---|---|
| ![Black stripes continue through four equal red glass windows](https://raw.githubusercontent.com/BrendanH18/VoxelCraft/e39b49693e82a1133aa7a3b53a20db1949cba79c/docs/images/2026-12-13-pack-parallel.png) | ![The turned red faces hide the backing but the outer ones still blend](https://raw.githubusercontent.com/BrendanH18/VoxelCraft/e39b49693e82a1133aa7a3b53a20db1949cba79c/docs/images/2026-12-13-pack-turned.png) |

This is a fourth glass problem, in the resource-pack path. I assigned
the four openings to green, yellow, blue and red stained glass blocks
from left to right. A test pack gave each state one north face from
`[0,0,7]` to `[16,16,9]`, UV `[0,0,16,16]`, with the same built-in
red stained glass texture. The second pack rotated the middle elements
−22.5° and +22.5° around Y at `[8,8,8]`. Gaps between the turned panels
are expected. Look through their centres.

At x = 512, the difference in the green channel between the white
backing at y = 360 and the stripe at y = 312 fell from 96 to **one**
code value. The outer controls at x = 230 and 1047 retained their
colours. The [pack baker](../../src/resource_pack/models.rs#L1298-L1312)
selects the material pass. The [mesher](../../src/mesh.rs#L1232)
forces a turned face into the [two-sided cutout pipeline](../../src/render/mod.rs#L1075).
The shader then promotes a passing texel to opaque. Store two-sidedness
independently from coverage, including in the visibility mask. Exercise
both faces and pack removal, with and without custom alpha textures.

### The compatibility margin is smaller than the layer ID space

[Block pages](../../src/world/block.rs#L471-L517) can use at most eight
bindings of a power-of-two size when paging is needed. A 2,048-layer
limit needs three pages and 1,024 needs six. A 512 limit fails. The panic
message computes a theoretical minimum of 707, but a device advertising
707 would be rounded down to 512. The [unpaged item array](../../src/render/mod.rs#L824-L842)
already occupies 995 of 1,024 possible layers on a 1,024-layer adapter.
**Only 29 more** fit on that tier. These are array limits, separate from
the 8,192 block addresses and the smaller address range on some quad types.

Provide a startup capability report covering adapter, backend, surface and
UI formats, vertex storage, layer and binding limits, and required pages.
Return an actionable compatibility message on failure. Add synthetic
capability cases at 256, 512, 707, 1,023, 1,024, 2,048 and a single-array
limit. Include the next item boundary. Design item paging before expanding
the unpaged icon set. Preserve shader variants for one page and many pages.


## Sun, shade and local light

| Current Enhanced | Terrain shadow study |
|---|---|
| ![Grove with nearly uniform grass under the trees](https://raw.githubusercontent.com/BrendanH18/VoxelCraft/e39b49693e82a1133aa7a3b53a20db1949cba79c/docs/images/2026-12-13-grove.png) | ![Leaf crowns cast shadows onto the grass toward the camera](https://raw.githubusercontent.com/BrendanH18/VoxelCraft/e39b49693e82a1133aa7a3b53a20db1949cba79c/docs/images/2026-12-13-grove-study.png) |
| ![Sunlit hay pen at the edge of the village](https://raw.githubusercontent.com/BrendanH18/VoxelCraft/e39b49693e82a1133aa7a3b53a20db1949cba79c/docs/images/2026-12-13-village-paddock.png) | ![Shadows cross the path and hay in the same village](https://raw.githubusercontent.com/BrendanH18/VoxelCraft/e39b49693e82a1133aa7a3b53a20db1949cba79c/docs/images/2026-12-13-village-paddock-study.png) |

**Make this the signature outdoor improvement.** Look at the left tree's
footprint and the line of fence posts to the right of the hay. The
shadow tells you the height of the canopy, the time of day and which
parts of the path lie in the open. Both versions use the same original
art. In the village study the shaded grass loses some detail and the pig
has no matching sun shadow. Those are reasons to refine the light and
bring in the moving subjects. Animal locations can change between runs.

### What exists

Sky and block light, smooth corner samples, ambient occlusion (AO) and
[directional face shade](../../src/render/shaders/chunk.wgsl#L688-L770)
already describe local volume. Enhanced adds a [sun-facing tint](../../src/render/shaders/chunk.wgsl#L794-L815).
[Entity shadows](../../src/entity/shadow.rs#L205) project local footprints
onto lit ground and fade with distance. These cues don't tell the light
whether a taller tree several blocks away hides the sun. Darkening the
ambient term or increasing AO everywhere would also darken crevices,
rooms and stairs where the current local cues already work.

### What I tried

I added one 1,536 × 1,536 orthographic sun depth map to a disposable
build. Each frame it drew opaque and alpha-tested terrain, including
off-camera chunks with centres less than 99 blocks away. It reused quad
expansion and sampled actual cutout art. The projection covered 80 blocks
across, about 19 samples per block. Four filtered comparison samples
estimated visibility at an eligible fragment. I faded the effect over
25–37 blocks and weighted it by sun height, rain, sky light and local
block light. I biased lit surfaces warmer and shade cooler. The night,
Nether and End paths were excluded from the tint. The experiment still
submitted the depth pass unconditionally. The map alone costs
**9 MiB** at four bytes per depth sample. There is also a second geometry
submission and extra work in the colour shader.

These stills establish an appearance. Frame budgets, temporal stability,
correct self-shadowing and cross-platform support remain open.
The camera-following projection can crawl over
texels. Oblique light can expose bias errors and missing casters. The
study does not animate creature shadows, cast coloured glass shadows or
cache static terrain. It changes the grade as well as light visibility.

I counted both submissions in a second run of the sun study. The main
view can reject faces pointing away from the camera. The study sends
every orientation from its broad caster region to the light.

| Scene | Main terrain draws | Sun draws added | Main terrain quads | Sun quads added |
|---|---:|---:|---:|---:|
| Grove | 60 | 56 | 31,057 | 155,786 |
| Village pen | 333 | 271 | 165,941 | 373,707 |
| River | 250 | 268 | 188,130 | 438,996 |

The grove places little visible geometry on a raised platform, yet the
second view submits nearby terrain below it. Even a small depth target
can carry substantial geometry. Start with a tighter caster volume and
profile the cost of cutouts before choosing a default. A depth-only
triangle and a shaded colour triangle can have very different costs.

### Separating shade from colour

| Warm sunlight only | Tree shadows without extra warmth |
|---|---|
| ![The grove floor stays evenly lit when only the direct light colour changes](https://raw.githubusercontent.com/BrendanH18/VoxelCraft/e39b49693e82a1133aa7a3b53a20db1949cba79c/docs/images/2026-12-13-grove-tint.png) | ![The canopies cast distinct silhouettes when only the shadow treatment is active](https://raw.githubusercontent.com/BrendanH18/VoxelCraft/e39b49693e82a1133aa7a3b53a20db1949cba79c/docs/images/2026-12-13-grove-shade.png) |

I ran the grove with two additional settings. In one, every receiver
gets the warm direct-light treatment as if it could see the sun. In the
other, the sunlit areas keep the game's original colour and occluded
areas get the cooler shadow treatment. The same block textures, camera
and lightmap feed both. This isolates the contribution of the extra
warmth. The second control still has coloured shade.

I used two 40 × 40 patches of grass, starting at (775, 535) under the
right canopy and (1030, 535) in sunlight. Values are averages of the
[brightness proxy](#nights-caves-and-visibility) on a scale of 0–255.

| Treatment | Under canopy | In sunlight |
|---|---:|---:|
| Current Enhanced | 121.75 | 119.49 |
| Warmth alone | 126.54 | 124.45 |
| Shadow alone | 86.46 | 119.49 |
| Both | 86.46 | 124.45 |

Adding warmth alone brightens both samples by about five. The cast
shadow separates them by more than 30. It also gives the shadow the
shape of the tree. That is the useful visual change here. Tune direct
light and the strength of shade independently, especially under the denser
canopy at the village. Shadows can be legible without crushing detail.

### Cutting the shadow workload

Only surfaces within 37 blocks receive the effect. A chunk outside
the camera can still block sunlight reaching those surfaces. I kept the
99-block outer limit for comparison, then tested a more selective list.
I extended the receiver region toward the sun, allowed a block for
filtering and bias, and padded chunk boxes by one block. I tested the
boxes against that region and the camera planes that still bound it.
Everything inside a retained chunk used the same draw path as before.

The plane direction matters. On an inward-facing plane a visible point
has nonnegative signed distance. As it moves toward the sun, only planes
whose inward normals have a nonnegative dot product with the sun direction
keep that guarantee. My first filter had this sign backwards. A useful
counterexample has the eye facing +Z, a receiver at (0, 0, 12) and light
from (−0.8, 0.6, 0). A chunk centred at (−60, 45, 12) lies outside the
70° vertical, 16:9 view and directly on the light ray.

The corrected test retained that example. I also sampled 100,000
receiver rays with different light directions, filter offsets and
positions inside padded boxes. Of the 86,072 candidate boxes inside
the original distance bound, 33,768 were entirely off camera. The
filter retained all 86,072. This checks for false rejection in the
sample. It cannot prove that the original distance bound is sufficient.

I then drew both lists from a single captured frame per scene, clearing
the target in between. This shares the camera, actors, weather, resident
meshes and animation clock. An earlier test with separate processes had
different mesh counts at the village. These pairs use the corrected
filter. Each arrow shows the broad list followed by the reduced one.

| Scene | Caster chunks | Shadow draws | Shadow quads | Quads avoided |
|---|---:|---:|---:|---:|
| Grove | 21 → 8 | 56 → 19 | 155,786 → 7,200 | 95.4% |
| Village pen | 98 → 29 | 271 → 78 | 373,707 → 148,796 | 60.2% |
| River | 96 → 36 | 268 → 102 | 438,996 → 198,562 | 54.8% |

**Both passes produced byte-identical PNGs in all three scenes.** This
holds within each pair. The earlier, independently captured grove study
differs from its repeat at five pixels. The colour controls above used
the repeated frame for all three experiments. The current-game image
is from a separate run.

The elevated grove exaggerates the saving. The village and river still
give a reason to select casters before drawing. Map memory, lookups
in the main shader and the cost of selecting chunks remain. A reduction
in geometry does not give an equivalent reduction in frame time.

### A production approach

1. Separate the direct-sun contribution from the ambient sky contribution
   for Enhanced. Occlude the former. Retain bounce suggested by the sky
   colour, local emissive light, face shade and the player's visibility
   effects. Keep Classic and the reference calculations available.
2. Anchor the near map to a light-space texel grid. Cover potential
   casters between the eye region and the sun, including off-camera ones.
   Use an edge margin and fade before uncovered samples. Tune slope and
   normal offsets on slabs, thin posts, grass and leaf cards. Test sunrise
   and the moment the map switches off.
3. Reuse stable terrain work. Invalidate from edits, light direction and
   camera movement. Compare updating a bounded set of tiles with drawing
   the near region afresh. Add the same posed entities and block entities
   that appear in the colour view. Keep small contact footprints where
   useful and avoid two dark patches under the same feet.
4. Measure a single view, two distant split views, a forest, an open beach
   and a busy village. Offer an off path that allocates no shadow map.
   Defer extra cascades, screen-space AO, volumetric shafts and large glow
   effects until the near field works in motion. Each can hide the
   silhouette or cost more than the effect it adds.

### Nights, caves and visibility

At the same aerial pose, I sampled a 600 × 380 forest region at x = 280–879,
y = 582–961. Each of the 228,000 pixels contributes a brightness proxy
`(54R + 183G + 19B + 128) >> 8` on the captured 8-bit RGB values.

| Scene | 5th percentile | Median | 95th percentile |
|---|---:|---:|---:|
| Day | 58 | 88 | 131 |
| Midnight | 6 | 14 | 28 |

At midnight 68.22% of this region was at or below 16. These are display
codes for this pose. Actual visibility depends on the display and room.
Keep distinct silhouettes at low values. Use a local warm pool around a
torch, a cooler sky at an entrance and a legible edge on a step. Compare
the same surfaces with and without Brightness, Night Vision, Darkness,
Blindness, fire and a boss overlay. A global exposure lift would compromise
these distinctions. Keep high-contrast HUD elements outside the world grade.

### Keep one definition of light

The [terrain shader](../../src/render/shaders/chunk.wgsl#L128-L164)
computes a rounded 8-bit lightmap value for integer levels and up to four
for fractional levels. It mixes in the lightmap's colour space, interpolates
between vertices, then decodes for shading. Block models, entities, weather
and particles carry related implementations. The [equivalence tests](../../src/render/shader_equivalence.rs)
are valuable protection when changing this code.

Share the transfer functions and lightmap math in WGSL using the existing
[common sky code](../../src/render/shaders/sky_common.wgsl) as precedent.
As a separate experiment, compare the arithmetic path with a per-view
16² RGBA8 lookup table, 1 KiB of raw texels. Preserve quarter levels,
rounding, dimming, flicker and the order of colour conversions. Check all
integer pairs and fractional boundaries against the current result. Extra
texture reads, binding limits and updates may outweigh saved arithmetic.
Choose from measurements on the shipping backends.


## Water, weather and the horizon

### Why the river looks different from the ocean

[Water geometry](../../src/mesh.rs#L1400) encodes the surface height.
The [Enhanced shader](../../src/render/shaders/chunk.wgsl#L909-L941)
samples waves on a world-aligned 16-per-block grid, uses a grazing-angle
reflection term and adds a sun or moon glint. It reflects the analytic sky
using local skylight as an access estimate. A high bank can hide most of
that sky *in the reflection direction* while the river itself receives
ample skylight. The result in `river-bend` is a luminous series of broad
stripes right up to the edge of the land. Offshore, the same treatment
gives the eye a useful path to the sun.

I separated the graphics mode from the Improved Fog option with all four
combinations in the same open-water view. In rows 380–719, across all
1,280 columns, toggling Improved Fog alone changed **zero RGB bytes** in
either mode. Switching from Classic to Enhanced with Improved Fog on
changed 95.54% of the channel values, with mean absolute difference 11.77
on a 0–255 scale. This identifies the graphics mode as the useful control
for this view. Fog still matters at range and under other conditions.

### Reflections worth paying for

| Current Enhanced | Gentler ripples and a reflected bank |
|---|---|
| ![A bright band of sky reflection stretches across the base of a steep cliff](https://raw.githubusercontent.com/BrendanH18/VoxelCraft/e39b49693e82a1133aa7a3b53a20db1949cba79c/docs/images/2026-12-13-river-bend.png) | ![The reflected bank breaks up the bright band above submerged plants](https://raw.githubusercontent.com/BrendanH18/VoxelCraft/e39b49693e82a1133aa7a3b53a20db1949cba79c/docs/images/2026-12-13-river-bend-study.png) |

I drew the nearby opaque and cutout landscape through a mirrored view at
640 × 360, clipping below the source-water plane at y = 62.875. I mixed
the result with the sky, attenuated the glint behind reflected land and
reduced wave slope to 34% plus a small secondary ripple. The colour and
depth surfaces together need 1.76 MiB at this size. Geometry submission,
clipping, filtering and extra samples come on top.

To separate the causes I repeated the experiment with only the new wave
slopes. Here is the [same brightness proxy](#nights-caves-and-visibility)
in a strip of river water (x = 80–1199, y = 532–599) and a region around
the sun path on the open sea (x = 410–679, y = 412–651).

| Treatment | River mean | River 95th percentile | Sea mean | Sea 95th percentile |
|---|---:|---:|---:|---:|
| Current Enhanced | 120.3 | 149 | 139.5 | 207 |
| Gentler ripples only | 119.6 | 139 | 140.3 | 209 |
| Gentler ripples and terrain reflection | 90.7 | 110 | 140.3 | 209 |

Softer waves reduce the brightest bands. The bank accounts for most of
the change in overall river brightness. The sea samples retain the same
mean and upper percentile to the precision shown. This argues for
changing the reflection with local surroundings instead of darkening all
water. A darker image alone is not a quality criterion.

### Where the reflection breaks down

At the bend the cliff now closes the reflection and the underwater plants
still show. On the opposite bank, bamboo produces thin, broken vertical
lines. The sea has a calmer sun path. The study assumes one flat height,
one viewport and fixed dimensions. It misses mobs, coloured glass, falling
water, other planes and some off-screen geometry. The image can smear at
its edges. It is evidence for a direction, with no timing or stability
claim.

**Recommended sequence.** Keep the existing simple water. Give rivers
and oceans related wave scales and control the long bright bands. Compare
a cheap estimate of nearby bank height in the reflected direction with
the mirrored view. Reuse column data without scanning the world from the
draw loop. Reserve a second view for a large, visible, nearly level water
surface with a clear measured benefit. Cap it to one plane per eye, guard
the image border, clip the far side, cull for the reflected view, and fade
to a fallback when the view is small or the eye crosses the surface.

Work separately on the underside, where a player needs surface direction,
silhouettes and depth cues. Use a gentle change of brightness with view
angle and preserve the biome's water colour. Check shallow water, the
monument, flowing water, waterlogged shapes, a boat, ice, stained glass
and looking up through the surface. Keep status effects and visibility
distances intact. For lava, vary the large moving pattern across connected
faces without creating seams or shifting the emissive boundaries.

### Fog, sky and clouds

The [atmosphere code](../../src/atmosphere.rs#L707-L820) handles medium,
dimension, weather and status effects. The [terrain shader](../../src/render/shaders/chunk.wgsl#L60-L96)
takes the stronger of the spherical environmental and cylindrical
render-distance contributions. Improved Fog moves the far blend toward
a directional sky background. [Clouds](../../src/render/clouds.rs) have
flat and block-shaped modes, cache geometry by 12-block cell and draw
with depth writes. A sky function cannot include every already-rendered
cloud, star or moving silhouette. The [presentation record](2026-12-08-v1.9-track-8-presentation-accessibility.md#remaining-differences-from-java)
also documents the absence of a separate cloud target and chunk fade-in.

There are two different things to investigate at the diagonal boundary in
the aerial view.

* **Where the fade ends.** The [meshed radius](../../src/app/split.rs#L55-L72)
  is bounded by the nearest column outside the circular chunk set. At
  render distance 6 and x = z = 0 the nearest excluded column starts 160
  blocks away, inside the nominal 192-block radius. The final distance
  fade spans 16 blocks here. Widening the distance without providing the
  missing geometry risks holes.
* **How distance varies across a face.** [Terrain vertices](../../src/render/shaders/chunk.wgsl#L729)
  compute distances which are then interpolated. A large greedy quad can
  span a nonlinear part of the distance function. I changed the terrain
  shader to recompute both distances per fragment in another build.

**The diagonal remained.** Across the two day captures 39,522 of
2,073,600 pixels differed in any RGB channel. Only 10,806 differed by
four or more in any channel. These were separate runs with the same
seed and camera, so some variation can come from the world itself.
At row 800 a 70° vertical field of view, 35° down angle and water plane
at 62.875 put the 160-block horizontal radius near x = 1629. Both images
read (180, 208, 255) there and beyond at x = 1642. At x = 1518, around
143 blocks, they read (123, 153, 213) and (121, 151, 211). This edge is
consistent with distance fog. More distance arithmetic on its own did
little for this scene. Prioritise coverage and the visibility transition.

Record the effective radius, actual resident coverage and both fog terms
through a camera path crossing a chunk corner. Compare high and low
elevations, an ocean, a forest, a load boundary and a fast turn. Keep the
reference distances. Evaluate a separate brief transition for newly
resident terrain only if the reveal is visible. Check below the cloud
deck, looking through it and above it. Keep the End's sky, Nether haze
and Overworld day cycle distinct.

### Weather, particles and effects

The [client pool](../../src/particles/mod.rs#L18) caps effects at 16,384
particles. The renderer [interpolates and filters](../../src/render/particles.rs#L176-L202)
at 128 blocks, with 80 bytes per instance, up to 1.25 MiB of instance
data for a full view. The [particle shader](../../src/render/shaders/particles.wgsl#L155-L178)
discards low alpha and dithers fades on a 4 × 4 screen pattern in a
depth-writing path. Weather comes after translucent terrain. Both are
places to look for coarse fades and effects apparently crossing glass
or water.

* Preserve the simulation cap and predictable effect ages. Split hard
  debris from soft smoke only where opacity needs it. Check near-camera
  rain, a bright particle against night, a portal in rain, a submerged
  particle viewed from outside, and distant snow. Offer reduced intensity
  for heavy streaks and flashes without removing useful cues.
* Use the final camera basis in every view. The [main particle call](../../src/app/mod.rs#L3318)
  supplies player forward, whereas [split views](../../src/app/split.rs#L743)
  supply view forward. [Front view](../../src/camera.rs#L41-L44)
  reverses the vector. This reverses the right vector for a camera-facing
  sprite. Test an asymmetric sprite in front view and a sleeping view.
  This is a source-level risk. I have no capture proving a visible defect.
* Match cracks and selection to the visible shape. [Current overlays](../../src/render/mod.rs#L1946)
  include a cube crack mesh and a [24-vertex box outline](../../src/render/mod.rs#L2321).
  Compare a pane, stair, fence, multipart object and custom model. Derive
  visible surfaces and outline segments from the existing shape where
  appropriate. Preserve the underlying interaction and collision rules.


## Creatures, the player and animation

![Five farm animals on a stepped lawn alongside four dropped items](https://raw.githubusercontent.com/BrendanH18/VoxelCraft/e39b49693e82a1133aa7a3b53a20db1949cba79c/docs/images/2026-12-13-mobs-still-farm.png)

The farm lets us judge consistency across several animals in one view.
The pig and wolf have small colour variations and deliberate facial
markings. The broad patches on the cow and the sheep's flat body read
differently beside them. Feet, eyes, hooves, wing pivots and ear shapes
carry more information at this scale than another layer of surface noise.

### Measure the model path before planning the art

I built one default mob for each of the 89 entries in `MobKind::ALL`
through [the real model builder](../../src/entity/model.rs#L1787-L1824).
All 89 emitted geometry. **13 emitted skinned boxes** and 76 used other
geometry. The 13 were pig, creeper, spider, cave spider, villager, zombie
villager, wandering trader, wolf, rabbit, camel, nautilus, zombie nautilus
and camel husk. This counts default builds. A coloured box can still
[carry a material pattern](../../src/render/shaders/entity.wgsl#L339-L348).
Variants, babies, gear, loose triangles and player skins complicate any
claim about art completion.

| Default subject | Skinned boxes | Other boxes | Loose blended vertices | Raw geometry bytes |
|---|---:|---:|---:|---:|
| Pig | 7 | 0 | 0 | 896 |
| Cow | 0 | 29 | 0 | 2,784 |
| Sheep | 0 | 20 | 0 | 1,920 |
| Chicken | 0 | 16 | 0 | 1,536 |
| Villager | 11 | 0 | 0 | 1,408 |
| Slime | 0 | 6 | 36 | 1,728 |

The records measured 128 bytes per skinned box, 96 per other box and 32
per loose vertex. Upload totals also depend on the pose, layers, shadow,
glow and the number of views. A skinned model can use fewer parts while
increasing fragment sampling. These figures establish data volume only.

The [skin atlas](../../src/entity/model/skins.rs#L217-L257) has 169
reserved texture rectangles occupying 666,624 of 1,048,576 texels
(63.6%). The lowest shelf reaches row 704, measured at its exclusive
edge. Remaining area includes packing gaps. There is also a [four-layer
limit](../../src/entity/model/skins.rs#L259-L283) for a skin. Simulate
the next families' exact dimensions, variant counts and layer stacks
before committing to another atlas. Keep a packing assertion and a
per-family contact sheet in the art tools.

### Art and motion order

1. Follow the [existing textured-mob plan](2026-12-10-v1.10-track-4-textured-mobs.md#still-open).
   Complete cow, sheep and chicken together. Include the climate forms,
   babies, shorn and dyed wool and animated wings. Draw original faces
   and markings in a consistent scale. Keep silhouettes readable from
   the side, front and rear in direct light and shade.
2. Then address common underground and night encounters. Style clothing,
   joints, visible bones, eyes and worn equipment as a group. Keep
   recognisable danger cues against the floor and sky. Use movement and
   silhouette in addition to emissive colour.
3. Use a shared pose and material description for ordinary rendering,
   outlines, shadows, first and third person, held and dropped items,
   and UI previews. A riding shoulder, occupied hand or layered coat
   should move as a unit. Preserve the distinction between visual
   interpolation and tick-driven physics.
4. Capture a full stride at fixed animation phases and a turn, start,
   stop, jump, climb, swim and landing. Mark world-space foot positions
   during support, inspect sliding, and verify pivots when a baby looks
   up or a rider turns. Check item grip, cape and armour intersections,
   camera transitions, damage flashes, visibility and reduced motion.
   Still images alone cannot settle animation quality.

[Distance and tracking checks](../../src/entity/draw_distance.rs#L91-L133)
and a behind-camera test precede pose construction. A subject far outside
the side of a narrow view can still reach that work. Measure counts before
and after conservative full-frustum rejection. Bounds need to include
oversized parts, held items, alternate poses, shadows, leashes and glow.
Any shared pose cache must preserve each eye's skin, visibility and light.

## Interface, settings and screen composition

| Inventory during a burst | Same inventory after nine seconds |
|---|---|
| ![Four advancements and a recipe notification cover part of the crafting panel](https://raw.githubusercontent.com/BrendanH18/VoxelCraft/e39b49693e82a1133aa7a3b53a20db1949cba79c/docs/images/2026-12-13-inventory.png) | ![Clear crafting panel and an iron chestplate in its slot beside an unarmoured character](https://raw.githubusercontent.com/BrendanH18/VoxelCraft/e39b49693e82a1133aa7a3b53a20db1949cba79c/docs/images/2026-12-13-inventory-steady.png) |

### Two problems visible on one screen

**Temporary obstruction.** Five [notification slots](../../src/app/toasts.rs#L21-L27)
at 160 × 32 GUI pixels occupy up to 480 × 480 screen pixels at Auto's
3× scale on this 1280 × 720 view. Four advancement messages and a recipe
notice cover the result side of crafting. With GUI Scale 2 they occupy
320 × 320 and clear the centre. At the same Auto scale the panel is clear
after the burst. The scripted inventory gives many items at once.
Frequency during ordinary play is unknown.

Keep burst and settled screenshots. Time the latter against the queue,
including the notification duration setting. Preserve normal reference
timing. Consider an optional reduced-obstruction mode which queues
additional messages while a container overlaps the notification area.
Keep each message discoverable. Check recipe search, subtitles, the
crosshair, tooltips, chat, boss bars, large fonts and split view together.

**Equipment mismatch.** The scene equips an iron chestplate. The slot
shows it, but the player wears a shirt in both images. The [inventory
preview](../../src/app/preview.rs#L1-L15) draws one quad per visible
base-skin texel. It omits worn armour, held objects and the outer skin
layer. Both [survival](../../src/app/hud.rs#L1426) and [creative](../../src/app/creative.rs#L426)
call this path. Reuse the in-world player pose and layers with a small
orthographic view, its own depth and a clipped rectangle. Update only
when pose, skin, equipment or layout changes. Check slim arms, transparent
outer pixels and layered equipment at all integer scales. Retain the
pointer-following behaviour and pixel-sharp silhouette.

### Keep the legibility wins

The [November review](2026-11-05-graphics-ui-review.md#findings) is a useful
history. Today's title has an original wordmark and panorama, menus have
a shared style, and the font has explicit advances and ink bounds. Keep
these. The current [art guide](../art-and-ui.md) already supplies a
palette, layout grid and states for focus, selection and disabled controls.
Focus the next pass on consistency between surfaces.

* Preserve the [UI blend path](../../src/render/shaders/overlay.wgsl#L154-L179).
  On supported targets a non-sRGB view allows blending in display code
  values. The fallback approximates translucent colour over the sRGB
  target. Compare the same swatches over dark, grey and bright scenery.
  Keep text, slot borders, item counts and one-pixel focus lines out of
  world filtering. The [GPU blend test](../../src/render/ui_blend_tests.rs#L119)
  provides a good pattern for other pixel checks.
* Check an inventory, recipe grid, sign, world list, video settings and
  title at 1280 × 720 and 1920 × 1080 with Auto and 2×. Include long
  translated labels, accented text, narrow split view and high contrast.
  Prefer a legible static caption where space permits. Preserve keyboard,
  controller and pointer focus cues, scrolling and the existing adapter
  tests. UI text should communicate a state even without colour.
* Keep the original panorama and world icons distinct. Check a missing
  icon, title-to-world transition and the first frame after a resize.
  Use [menu blur](../../src/render/blur.rs) behind the appropriate
  screens, with zero blur genuinely skipping its work. Avoid additional
  blur over an inventory where the player needs to see the world.

### Settings should explain the picture

[Current defaults](../../src/app/settings.rs#L459-L518) include Enhanced,
Improved Fog, Fancy clouds, four mip levels, 70° field of view and render
distance 8. [Clicking Graphics](../../src/app/options/video.rs#L241-L249)
also resets Improved Fog to match the preset. The separate button can
override it afterwards. [CLI overrides](../../src/app/mod.rs#L788-L793)
are independent. A comparison made via the menu can therefore change
two things at once.

Keep Classic as a predictable reference option. Treat Enhanced as a
named preset with visible constituent choices. Show which settings will
change before applying it and indicate when the combination is custom.
Keep the same controls on settings load, reset, command line and the
menu. Give any expensive shadow or reflection option a clear off state
and a capability fallback. Avoid silently rewriting a user's saved
preference when a device cannot use it.


## What the counters miss

I instrumented the 22 direct `draw` and `draw_indexed` call sites in
a disposable copy, reset counts at the start of each frame, and read them
at the end of the captured frame. I left draw arguments, shaders and
ordering unchanged. These are **encoded draw commands for one view**.
They exclude copies, resource creation, backend transformations and
presentation. They say nothing directly about milliseconds.

| Captured frame | Terrain draws | Terrain quads | Reported draws | Counted draws | UI vertices |
|---|---:|---:|---:|---:|---:|
| `mobs-still-farm` | 45 | 28,469 | 46 | 53 | 0 |
| `hud-survival` | 96 | 71,477 | 97 | 101 | 4,488 |
| `inventory` | 90 | 71,232 | 91 | 95 | 8,946 |
| `recipe-book` | 90 | 71,232 | 91 | 95 | 9,588 |
| `video-settings` | 67 | 68,088 | 73 | 78 | 3,018 |
| `title-screen` | 0 | 0 | 2 | 2 | 810 |
| `portal-close` | 22 | 9,809 | 23 | 26 | 0 |
| `village-paddock` | 333 | 165,853 | 334 | 341 | 0 |
| `river-bend` | 250 | 187,593 | 251 | 253 | 0 |
| `window-materials` | 19 | 4,112 | 20 | 22 | 0 |
| `window-main-hand` | 17 | 3,660 | 18 | 22 | 612 |

The difference is systematic. In the village frame there were 333
terrain draws and one particle draw. The counter reported those 334. It
omitted four entity draws, one block-model draw, sky and clouds. The
video menu counted 67 terrain draws and six blur draws. It omitted two
UI draws, a block model, sky and clouds. [Title rendering](../../src/render/mod.rs#L1558-L1567)
has a separate calculation. The simple title frame matched. The
[world counter](../../src/render/mod.rs#L2294-L2359) is incomplete even
without new effects.

The village submitted 65,334 opaque quads, 96,524 cutouts, 856 two-sided
cross quads and 3,139 blended quads. The river submitted more quads in
fewer draws. An optimisation that saves commands can increase overdraw,
vertex work or memory. The single inventory UI draw still consumed 8,946
vertices, about 315 KiB at 36 bytes each. Measure geometry generation as
well as pass count.

### Repair telemetry before comparing builds

* Count draws at submission points by pass and view. Record visible
  versus resident chunks, submitted quads, object counts before and after
  rejection, material changes, page switches, vertices, upload bytes,
  arena growth copies, CPU mesh queue age and discarded stale results.
  Keep the old fields documented if downstream scripts consume them.
* [GPU timestamps](../../src/render/gpu_timer.rs#L17-L23) currently have
  four pass pairs per frame. World and HUD can each use one per view.
  [Later requests](../../src/render/gpu_timer.rs#L164-L171) return
  `None` after the allowance is spent. The glow mask, menu blur, menu
  overlay and HUD after an icon copy also lack separate timings. A valid
  partial sum can look like a complete frame. Reserve enough pairs from
  the active pass list, mark missing spans explicitly and keep readback
  asynchronous. Report unsupported timers without substituting zeros.
* [Acquisition timing](../../src/render/mod.rs#L2008-L2053) begins before
  updating pack animations. The [frame accounting](../../src/app/mod.rs#L3491)
  subtracts that interval. Move animation CPU work and uploads into their
  own measurement, separate the surface wait and record reconfiguration.
  Compare CPU, GPU, presentation and streaming stalls separately.
* When a hardware investigation is warranted, capture frame distributions,
  the worst frames and their work counts at a fixed pose and along the
  same path. Include a busy village, a dense forest, a translucent build,
  a pack switch and split view. Log resolution, scale, adapter, backend,
  present mode, render distance and settings. Follow the [current
  performance policy](../roadmap.md#61-reference-configuration-and-frame-time-gate).
  No release frame-time gate is proposed.

### Resource lifetime and bandwidth

The [chunk arena](../../src/render/arena.rs#L13-L22) starts at 16 MiB,
uses best-fit ranges rounded to 16 records, and [grows by copying](../../src/render/arena.rs#L148-L211)
as it doubles up to the binding and page limits. In the measured frames
the village held 8,759,488 bytes of live mesh records and the river
10,518,608, each in 16,777,216 bytes of capacity. Resident meshes include
ones outside the view. These values are separate from the [device
allocator report](../../src/render/mod.rs#L1362-L1373).

Track peak use, largest free span, rounding loss, fragmentation and bytes
copied. Follow a long flight, rapid edits, changes of dimension, world
exit and a return to a small world. Keep reuse where it helps. Release
excess pages at a safe transition only if the retained capacity warrants
it. Also inspect entity buffers that grow to powers of two and large
transient allocations during a resource-pack reload.

| Additional target, if active | 1280 × 720 | 1920 × 1080 | 3840 × 2160 |
|---|---:|---:|---:|
| One four-byte colour or depth image | 3.52 MiB | 7.91 MiB | 31.64 MiB |
| Two four-byte blur surfaces | 7.03 MiB | 15.82 MiB | 63.28 MiB |
| Half-width and half-height reflection colour plus depth | 1.76 MiB | 3.96 MiB | 15.82 MiB |
| One 1,536² shadow map, independent of screen size | 9 MiB | 9 MiB | 9 MiB |

These are single-sample raw sizes, before alignment, mipmaps and temporary
copies. The [glow mask](../../src/render/outline.rs) is another four-byte
image when allocated. Reuse compatible transient targets across views
with disjoint lifetimes. Avoid multiplying every full-frame target by the
number of cameras. Test viewport clipping, shared-buffer updates and
clears when one player is in water and another is on land.

### Optimisation candidates, in order of evidence

1. Correct and bound the index runs. Profile dense shaped geometry and
   repeated hidden faces. Measure how often a remesh changes only lighting
   or only a small subregion before splitting mesh ownership.
2. Measure vertex and fragment load separately. At the pen almost three
   in five submitted quads were cutouts. Look at foliage overdraw in a
   forest, two-sided cards and distant canopy density. Keep alpha and
   silhouette checks alongside the performance numbers.
3. Check [block-model sampling](../../src/render/shaders/block_model.wgsl#L303-L318).
   The source samples block, icon and big-art textures before choosing a
   result. Try computing derivatives before a material branch and sampling
   the selected source with explicit gradients. Confirm actual work on
   target hardware and visual equality across pages, overrides and masks.
4. Examine conservative object rejection and UI geometry reuse. Keep
   camera-relative precision, queued work bounds and immediate local edits.
   Compare indirect draws, occlusion queries or a depth prepass only if
   measurement identifies a corresponding bottleneck.

### Keep edges deliberate

The world is rendered at one sample per pixel. First protect cutout coverage,
stabilise sun texels, reduce long wave bands and check glancing-angle
texture filtering. Then compare an optional world-only edge filter with
an unfiltered reference at native resolution. Test fence gaps, a diagonal
roof, thin rails, waving leaves, a moving hand and block highlights. UI
and text remain at native resolution. Multi-sampling increases storage
and resolves. Temporal filtering would require reliable motion vectors
and rejection for edits, new chunks, animated textures, transparent
surfaces and camera cuts. It is a poor first dependency for a pixel-art
renderer.


## How I would deliver the overhaul

The [roadmap](../roadmap.md) owns release scope. The first rows below
are rendering correctness and measurement work. The visual direction for
Enhanced needs a separate scope decision. Each row should remain
independently reversible. The sizes estimate relative engineering scope,
with small for a local change, medium for a shared path and large for
new cross-pass behaviour or an art family. They are not calendar estimates.

| Sequence | Work and likely files | Size | Evidence that would justify proceeding |
|---|---|---|---|
| 1. Bound submissions | Split long runs in [render](../../src/render/mod.rs). Count actual submissions. | Small | Boundary tests cover every quad exactly once. Dense shapes render with validation enabled. An ordinary opaque view stays unchanged. |
| 1a. Bound bulk uploads | Coalesce queued versions in [scripted placement](../../src/app/mod.rs#L2507) first. Measure other producers in [world](../../src/world/mod.rs). | Medium | The final image and mesh match. Empty replacements, chunk borders, unloads and gameplay updates remain correct. |
| 2. Restore windows and hands | Fix shaped pane routing in [mesh](../../src/mesh.rs), separate rotated pack coverage from culling, preserve material per hand in [block models](../../src/render/block_model.rs). | Medium | Stripes survive. Gold remains opaque. Held silhouettes clear the horizon in either arrangement. Both sides and overrides work. |
| 3. Order blends by view | Add a bounded visible-face order for complex translucent regions and schedule world blends after their backgrounds. Keep opaque batches intact. | Large | The translated window pair is stable, including reverse views. Water, drops and glass survive camera turns, edits, pack changes and split view. Record rebuild and memory costs. |
| 4. Bring materials under control | Consolidate surface rules, generate art previews, correct cutout mips and report texture capacity. Start the landscape and village art families. | Medium per family | At near, middle and far distances the same materials remain identifiable. Pack overrides apply and revert, and supported device tiers remain covered. |
| 5. Light one complete village | Add stable near sunlight to Enhanced behind an option. Match posed subjects, then foliage, roofs and held objects. | Large | The same path reads through changing time and rain. No creeping edges while stationary, light leaks at edits or sun shadows in skyless dimensions. The off path matches the baseline. |
| 6. Finish the river and horizon | Start with waves and bank occlusion. Evaluate a bounded reflection only if it earns the additional draw. Address streaming and fog separately. | Medium to large | Retain offshore glint and bottom visibility. Eliminate the bank stripe without losing cliff edges. Keep horizons stable through altitude and chunk transitions. |
| 7. Finish a family of actors and its UI | Cow, sheep, chicken, worn layers, inventory preview and notification handling. Carry the standards into frequent underground encounters. | Large, divisible by family | Consistent silhouette, equipment and motion in world, hand and preview. Both busy and quiet screens remain usable at the supported scales. |
| 8. Qualify the options | Check startup limits, device and surface transitions, per-view behaviour, pack toggles, persistence and accessible fallbacks. | Medium throughout | Defaults and old options files load correctly. Unsupported effects degrade predictably. Colour, icons and UI survive resize, minimisation and relaunch. |

**First integrated scene.** Walk toward a sunlit pen through the cherry
trees. Follow the shadow of the fence across the hay, look through a
stained window at an animal, hold a transparent block in one hand, then
open the inventory. Repeat at dusk and in rain. This ties six systems to
one place. A player should recognise the same material, know which side
of the window the animal is on and still read the recipe result. Then
repeat the relevant work on a quiet coast and in a confined cave. Keep
the controlled diagnostic scenes as the way to isolate a regression.

### Engineering boundaries

The current division already supports incremental work. I would introduce
three small shared descriptions as responsibilities move out of
[frame orchestration](../../src/render/mod.rs) and [mesh construction](../../src/mesh.rs).

* **Surface.** Carry a stable texture address, animation, tint, emission,
  coverage policy, mip policy, sidedness and shadow policy. Resolve from
  built-in or pack art before batching. Reuse that meaning across blocks,
  baked faces, entities, icons, debris, hands and drops. Keep hot paths
  compact and avoid adding a large per-quad structure to every chunk.
* **View.** Extract the final camera basis, relative origin, viewport,
  time, fog, light and effects together. Feed the same values to the world,
  objects and particles. Preserve independent cameras even when several
  views share one submission or texture.
* **Pass.** Make the inputs, output format, depth test, depth writes, blend
  policy, lifetime and counters explicit for each step. Start with the
  small fixed sequence above. Add scheduling machinery only if the growing
  number of dependent passes requires it.

Follow [STR-04](../restructuring.md#str-04--original-asset-pipeline),
[STR-05](../restructuring.md#str-05--focused-modules-then-evaluate-a-workspace)
and [STR-06](../restructuring.md#str-06--documentation-and-verification-records).
Keep simulation code buildable without client dependencies. Preserve
stored IDs, physics, generation, lighting rules, pack precedence and save
formats. Rebuild transient render data on load. Extend current settings
with defaults and round-trip tests. A rendering pass should have no
reason to alter a world save. Keep controller, CLI and joined views on
the shared paths.

### Compatibility and failure handling

[Startup](../../src/render/mod.rs#L815-L855) currently expects an adapter
and a device and explicitly requires storage access in the vertex shader.
A new pass needs a capability check before allocation. Separate failures
of required features from optional effects. Include the failing limit
and the selected fallback in the log and surface it in the UI when
appropriate. Exercise a one-page and paged shader, missing timestamps,
limited texture arrays, sRGB and fallback views, and a small viewport.

Preserve [hidden-window upload draining](../../src/render/mod.rs#L2012-L2052)
and reconfiguration after a lost or outdated surface. Trial restore,
monitor changes and separate screen sizes. [Capture and icon copies](../../src/render/mod.rs#L2380-L2436)
check copy support. A surface without it can lose screenshot capability.
Use a copyable intermediate on demand if needed. The [readback](../../src/render/mod.rs#L1658-L1692)
assumes four-byte pixels and waits for completion. Define a conversion
before adopting other output formats and keep readbacks off the ordinary
frame path.

Defer a renderer rewrite, a second engine, a new mandatory material pack,
per-light shadow maps, full-scene reflections, global bloom and temporal
reconstruction. None is necessary to make the windows transparent, restore
distant detail or give the village convincing contact with the ground.


## Evidence and limits

The code references in this report use [the audited revision](https://github.com/BrendanH18/VoxelCraft/tree/4d9dd8a845bebecf2ff870b741d90f63af19688e).
This is a review of the project's own implementation, art and captures.
For reference behaviour I used the project's fixtures and prior records,
including [atmosphere](2026-11-23-v0.18-atmosphere.md),
[presentation](2026-12-08-v1.9-track-8-presentation-accessibility.md)
and [textured mobs](2026-12-10-v1.10-track-4-textured-mobs.md). I did
not perform a new Java capture comparison. The art direction and optional
effects are proposals. Classic is a useful control, with no claim of full
reference parity.

### How to reproduce the stock observations

The [scene catalogue](../../tools/capture_scenes.json) gains eight reusable
views. Five make up `compositing`. The other three use ordinary generated
terrain. Run them through the [Boat capture script](../../scripts/boat-capture.sh)
from the checkout containing the new scene definitions.

```sh
scripts/boat-capture.sh --scene compositing
scripts/boat-capture.sh --scene village-paddock --scene river-bend --scene nether-overlook
scripts/boat-capture.sh --scene day --scene dusk --scene night --scene rain
scripts/boat-capture.sh --scene underwater-ocean --scene cave-ceiling-night --scene end
```

The catalogue records placements, camera, size, GUI scale, world seed,
weather, time, held items and animation time. The [runner](../../tools/capture_scenes.py)
writes the expanded arguments and success state to its manifest. The
[comparison tool](../../tools/compare_captures.py) reads the unmodified
PNGs. Pixel coordinates in this report start at zero at the top left.
Mean absolute RGB differences weight channels equally. For percentiles
I used sorted element `floor(p × count)`.

| Study | Camera and controls |
|---|---|
| Aerial day and night | Stock 1920 × 1080, seed 42, position (0, 190, 0), yaw 45°, pitch −35°, render distance 6. |
| Dusk and rain | Same seed, size and range, position (0, 150, 0) and pitch −15°. Dusk faces 180°, rain 45°. |
| Grove | `forest` geometry at 1280 × 720, render distance 2 and time 0.364. |
| Paddock | Seed 12345, position (335.5, 70, −174.5), yaw 83°, pitch −8°, time 0.405 and render distance 3. |
| River | `river-bend` and a second view at (55.5, 65.1, 70.5), yaw −101°, pitch 5°, time 0.405 and render distance 3. |
| Open sea | Seed 42, position (−16.5, 65.8, 672.5), yaw 180°, pitch −5°, time 0.448, render distance 3. Explicitly combine `--graphics classic` or `enhanced` with `--improved-fog on` or `off`. |
| Farm, materials and interface | Named layouts at 1280 × 720 and render distance 2 unless stated. Auto and 2× GUI comparisons, plus video settings at 1920 × 1080. Inventory and recipe book repeated with `--wait 9`, survival HUD with `--wait 14`. |

The controlled 720p studies held time and weather, suppressed natural
spawning and disabled random ticks. The fixed animation clock was 7.3 s.
A generated village can still contain moving animals. I excluded a river
camera that intersected a bank and kept the Nether arrival view only as
an example of a poor comparison camera. The new overlook sees a lava sea.
The default named scenes and the reduced-distance studies have different
settings. Compare like with like.

### What was measured

* A temporary Rust probe called the project's mip and layer generators
  at 16 and 32, measured record sizes with `size_of`, summed the atlas
  rectangles and recorded coverage by mip. It placed each default mob
  at (0, 0, 6), camera at (0, 1, 0) facing +Z, distance 128 and
  interpolation 0.5. The dense mesh rows use the actual mesher and
  face-run iterator under the inputs stated above.
* The draw probe counted encoder calls in separate runs. Repeated
  geometry counts may vary with the set of resident meshes. Raw bytes
  exclude padding and driver overhead unless specified. The real-time
  cost of a proposed feature remains open.
* All experiments ran on a Boat Linux sandbox with Rust 1.100.0, the
  locked `ci` profile, Mesa 25.2.8 lavapipe (software Vulkan) and Xvfb.
  The screenshots are game output. No paint-over, image filter or asset
  replacement was used to illustrate an effect. The model rotation pair
  changes test-pack geometry. The lighting, water, ordering and diagnostic
  builds existed only for this investigation.

### Checks run for this report

Against the unchanged game renderer, **210 Rust tests passed**. There
were 21 integration tests, 99 renderer tests and 90 mesh and light
tests. The renderer tests included a UI blend test on llvmpipe Vulkan.
Fourteen marked ignored stayed skipped. All nine Python capture tests,
targeted Clippy, shell syntax and the asset check passed. The asset
validator checked nine embedded resources totalling 2,838,177 bytes.

These commands ran inside the worktree's Boat sandbox through
`scripts/boat-check.sh --` after the script's locked fetch.

```sh
bash -n scripts/boat-capture.sh
python3 -m unittest tools/test_capture_scenes.py
cargo clippy --profile ci --locked --test capture_scenes -- -D warnings
cargo test --profile ci --locked --test capture_scenes --test atmosphere \
  --test entity_shadows --test resource_pack_models --test pack_models_round2
cargo test --profile ci --locked --bin voxelcraft -- render:: --nocapture
cargo test --profile ci --locked --lib -- mesh:: world::lighting::
python3 tools/validate_assets.py --executable "$CARGO_TARGET_DIR/ci/voxelcraft"
```

The draw-limit candidate passed formatting, Clippy and both selected
run tests in a separate copy. Its executable rendered the five cases
described [above](#a-smaller-case-crashes-the-current-build).

```sh
cargo fmt --check
cargo clippy --profile ci --locked --bin voxelcraft -- -D warnings
cargo test --profile ci --locked --bin voxelcraft -- render::tests::face_runs
cargo build --profile ci --locked --bin voxelcraft
```

Locally, `cargo fmt --check`, `git diff --check`, the patch application
check and `python3 tools/check_doc_links.py` passed. The capture script
now uses the shared package wrapper. Socket Firewall Free does not
cover `apt-get` or `rustup` even when wrapped. Full CI was not run.

### What remains unverified

These are fixed-frame, code and data checks. I have no real-GPU timing,
motion or sustained play evidence, Mac Metal or Windows DX12 run, live
controller session or new save/reload evidence. No save format, asset
ID, game shader, runtime setting or simulation behaviour changed here.
The owner's ordinary play remains the player evidence. The existing
[CI workflow](../../.github/workflows/ci.yml) is the full check.
