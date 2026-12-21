# Enhanced graphics

Video Settings has two Graphics choices. **Classic** draws the picture the
Java comparison is made with and never changes for an effect described here.
**Enhanced** adds light, air, water and materials. Both use the same world,
saves, art and interface.

## Settings

Each effect has its own button under Enhanced and its own key in the settings
file. `--graphics-effects` takes the same keys for one run:

```sh
voxelcraft --graphics enhanced --graphics-effects high              # everything at its highest
voxelcraft --graphics enhanced --graphics-effects off,bloom=high    # one effect alone
```

| Key | Choices | What it adds |
|---|---|---|
| `ambientOcclusion` | off, medium, high | Soft contact shade from the view's depth |
| `bloom` | off, medium, high | Glow round light brighter than the display |
| `lightShafts` | off, medium, high | Sun and moon light in the air |
| `waterDetail` | off, medium, high | Refraction, depth colour, foam, waves, caustics |
| `surfaceDetail` | off, medium, high | Relief, highlights and wet ground |
| `detailedSky` | on, off | Sky, clouds, weather and dimension atmosphere |
| `wavingPlants` | on, off | Wind in plants and leaves |
| `coloredLight` | on, off | Block light takes its source's colour |
| `screenReflections` | off, medium, high | Polished blocks and wet ground reflect the view (round 2) |
| `volumetricClouds` | off, medium, high | Clouds with depth (round 2) |
| `volumetricFog` | off, medium, high | Fog that the sun and lamps light (round 2) |
| `dynamicLights` | on, off | Light from carried, dropped and burning things (round 2) |
| `particleDetail` | on, off | Glowing, soft and lit particles (round 2) |
| `contactShadows` | on, off | Small sharp shadows where things meet (round 2) |
| `coloredShadows` | on, off | Sunlight through clear blocks takes their colour (round 2) |
| `heatHaze` | on, off | Air ripples over lava and fire, and under water (round 2) |
| `eyeAdaptation` | on, off | Exposure eases toward the view's brightness: up to half again in the dark, a little less in glare |
| `temporalSmoothing` | off, medium, high | Smoothing over frames, and Render Scale's upscaling (round 2) |
| `motionBlur` | off, medium, high | Blur when the camera moves fast (round 2) |
| `depthOfField` | off, medium, high | Blur nearer and farther than the crosshair, before the hands |
| `lensFlare` | on, off | Glare, a starburst and ghosts from the sun and moon, and a slight vignette |
| `colorGrading` | off, medium, high | A film's contrast and colour, by the hour, weather, biome and dimension |

Round 2's settings are saved and have buttons, but they draw nothing yet
([Round 2](#round-2)). Old settings files get the defaults: Medium for
`screenReflections`, `volumetricClouds` and `volumetricFog`, on for the
switches except `lensFlare`, and off for `temporalSmoothing`, `motionBlur`,
`depthOfField`, `lensFlare` and `colorGrading`.

Sun shadows, water reflections and Edge Smoothing keep their own settings.
`render::quality::Effects` holds the values.

The **Effects** button at the top of the Enhanced list sets the effects
together: OFF, Default (`Effects::default()`), then High (each at its
highest, `temporalSmoothing` too). It never changes `motionBlur`,
`depthOfField`, `lensFlare` or `colorGrading`, which stay the player's own
choice. It shows Custom when the others match none of the three, and isn't
saved.

**Render Scale** (`renderScale`, `--render-scale`) is the share of the view
the Enhanced world is drawn at: 50 to 100 percent in steps of 5, 100 by
default. Its slider is under the effects in Video Settings and is disabled in
Classic and on devices without the effects. The renderer gets it as
`FrameParams::render_scale` (1.0 for the whole view) and `g.look.z`, and
ignores it until temporal upscaling draws it.

An adapter needs 19 sampled textures per fragment stage and an HDR format
(`Rgba16Float`) it can draw, blend, filter and copy. Without them the effect
buttons are disabled, the shaders are built with the `_off` files, and
Enhanced keeps its older picture.

## The frame

Classic draws a view straight into the frame (`Renderer::draw_plain`).
Enhanced draws it into an HDR image the size of the view
(`Renderer::draw_effects` in `render/post/mod.rs`):

1. Sun maps, the water mirror and the glow mask.
2. Opaque terrain, actors, models, solid particles, then the sky.
3. Copy the depth. **Ambient occlusion** darkens the colour. Then contact
   shadows (`post/contact.rs`) and coloured shadows (`post/tint.rs`).
4. Copy the colour. The two copies are the *scene images*. Then screen
   reflections (`post/reflections.rs`).
5. Selection, translucent faces, clouds, weather, border, glow outline. These
   bind `Bindings::scene`, so they can read the scene images. Then volumetric
   clouds (`post/clouds.rs`).
6. **Light shafts** add to the colour. Then volumetric fog (`post/mist.rs`).
7. Heat haze and the view under water (`post/haze.rs`).
8. Edge Smoothing, if on. Then temporal smoothing (`post/temporal.rs`).
9. Depth of field (`post/focus.rs`), then motion blur (`post/motion.rs`).
10. Hands, over a cleared depth.
11. **Bloom** makes its image.
12. Eye adaptation (`post/exposure.rs`), then lens flare (`post/lens.rs`).
13. **Resolve**: bloom, exposure, the tone curve and dither, into the view's
    rectangle of the 8-bit frame. The interface draws after it and is never graded.

The round-2 stages are in place and record nothing yet. Each runs only when
its setting is on. Up to step 8 a stage draws into the image Edge Smoothing
filters, if it is on; from step 8 on, into the view's HDR image.

Colours are linear, and 1 is the display's white. The resolve leaves every
colour up to 1 exactly as the world shaders made it, so block art and the Java
palette keep their values, and a view with every effect off is the frame it was
before. Brighter light burns like a flame: orange turns gold, then pale.
Anything meant to glow has to exceed 1, and bloom starts just above it
(`glowing` in `fullscreen.wgsl`). With an effect on, the resolve also dithers
by less than half an 8-bit step, which clears bands from skies and fog and
moves no flat colour to another level.

A block shines through `lamp` in `glow.wgsl`, which lists texture layers with
their gain and which of their texels give the light. Add a new light source's
layer there; a test in `post/bloom.rs` fails when a bright block has none.

Split-screen repeats all of it per view. A stage keeps its images per
`Stage::slot`.

## Shared inputs

`globals.wgsl` documents every uniform. The ones for effects are `screen`,
`detail`, `stages`, `wind`, `cascades`, `hue` and `grade`, and round 2's
`levels`, `switches`, `camera`, `look`, `prev_view_proj`, `extra` and
`lights`. They're all zero in Classic, in portraits and without device
support, so `if g.detail.x > 0.5` is a complete test. `post::inputs` fills
them.

| Binding (group 0) | Contents | Shader |
|---|---|---|
| 2, 6 | Sun and actor depth | `sun.wgsl` |
| 4 | Water mirror | `water.wgsl` |
| 5 | Linear, clamped sampler | `passes.wgsl` |
| 7, 8 | Scene colour and depth, else 1 × 1 | `scene.wgsl` |
| 9 | Colour of block light, 3D | `hue.wgsl` |

A world shader can't gain another texture, sampler or inter-stage variable:
the counts are at the limit of the devices the game supports
(`support.rs`). Pack data into what exists, or add a stage.

A stage's pipeline has the view's group 0 and its own group 1. By default
group 1 is the two images in `fullscreen.wgsl` (`Kit::pipeline`,
`Kit::bind`). A stage that needs more asks `Kit::layout` for a group 1 with
more `Input`s (images, depth images, samplers) from binding 2, and uses
`Kit::pipeline_in` and `Kit::bind_in`. Group 0 takes 6 of the 19 textures and
2 of the 4 samplers, so group 1 has room for 13 and 2, the two images
included (`post::ROOM`, checked by a test).

## Round 2

The owner asked for a second round of effects on 2026-12-21
([roadmap](roadmap.md#enhanced-graphics-2026-12-21)). Eight tracks share the
foundation below and fill in one part each. Until a track's effect draws,
Classic and Enhanced give exactly the pixels they gave before.

### Settings as uniforms

`post::inputs` turns the settings into four uniforms. A level is 0 off, 1
Medium and 2 High; a switch is 0 or 1.

| Uniform | x | y | z | w |
|---|---|---|---|---|
| `levels` | `screenReflections` | `volumetricClouds` | `volumetricFog` | `temporalSmoothing` |
| `switches` | `dynamicLights` | `particleDetail` | `contactShadows` | `coloredShadows` |
| `camera` | `eyeAdaptation` | `motionBlur` | `depthOfField` | `lensFlare` |
| `look` | `colorGrading` | `heatHaze` | Render Scale, 0.5 to 1 | 0 |

`prev_view_proj` is last frame's view-projection, zero until T1 fills it.
`lights` holds eight dynamic lights of two vec4s each, position and radius,
then colour and intensity (`MAX_LIGHTS`, `render::lights::MAX`), zero until T6
fills them.

### Each track's inputs

Data that isn't a setting reaches the renderer in one path:

1. The track defines `Inputs` in its own module (the table below).
   `render::look::Look` has one field per track.
2. `app/look.rs` fills it, one function per track. The host's view and each
   split-screen view call `Game::look` after `atmosphere.apply`.
3. The track's `track_inputs` writes its two vec4s of `extra`, at its
   `EXTRA_` constant (`Globals::extra_slots` in Rust, `g.extra[EXTRA_SKY]` in
   WGSL). `post::inputs` calls each, for an Enhanced view only.

| Track | Inputs and `track_inputs` | `Look` field | `extra` slots |
|---|---|---|---|
| T1 | `post/temporal.rs` | `temporal` | 0, 1 (`EXTRA_TEMPORAL`) |
| T2 | `post/reflections.rs` | `reflections` | 2, 3 (`EXTRA_REFLECTIONS`) |
| T3 | `post/haze.rs` | `water` | 4, 5 (`EXTRA_WATER`) |
| T4 | `post/clouds.rs` | `sky` | 6, 7 (`EXTRA_SKY`) |
| T5 | `post/exposure.rs` | `camera` | 8, 9 (`EXTRA_CAMERA`) |
| T6 | `render/lights.rs` | `lights` | 10, 11 (`EXTRA_LIGHT`) |
| T7 | `render/surface.rs` | `surfaces` | 12, 13 (`EXTRA_SURFACES`) |
| T8 | `post/contact.rs` | `shadows` | 14, 15 (`EXTRA_SHADOWS`) |

### Stages

| Stage | Track | Module | Shader |
|---|---|---|---|
| Contact shadows | T8 | `post/contact.rs` | `contact.wgsl` |
| Coloured shadows | T8 | `post/tint.rs` | `tint.wgsl` |
| Screen reflections | T2 | `post/reflections.rs` | `reflections.wgsl` |
| Volumetric clouds | T4 | `post/clouds.rs` | `volumetric_clouds.wgsl` |
| Volumetric fog | T6 | `post/mist.rs` | `mist.wgsl` |
| Heat haze | T3 | `post/haze.rs` | `haze.wgsl` |
| Temporal smoothing | T1 | `post/temporal.rs` | `temporal.wgsl` |
| Depth of field | T5 | `post/focus.rs` | `focus.wgsl` |
| Motion blur | T1 | `post/motion.rs` | `motion.wgsl` |
| Eye adaptation | T5 | `post/exposure.rs` | `exposure.wgsl` |
| Lens flare | T5 | `post/lens.rs` | `lens.wgsl` |

Each has `new`, `release` and `draw`, which records nothing yet. The shaders
are empty and not compiled. A stage that gets code:

- builds its shader with `view_shader!` and adds it to
  `stage_shaders_parse_and_validate`;
- raises its own `PASSES` to the passes it records, which `post::PASSES` and
  the GPU timer's `MAX_PASSES` follow, and uses its own `Phase`
  (`submission.rs`). The timer's query set holds at most 4096 queries, so
  `post::PASSES` can grow from 24 to 47 before its check fails: 23 more
  passes for all the stages together;
- adds its test to `any_effect` in `resolve.wgsl` in place of its comment, so
  the resolve dithers while it draws. Until then `any_effect` counts only the
  first round's effects.

### World-shader hooks

- `dynamic_light(rel, normal)` in `lights.wgsl` (`lights_off.wgsl` without the
  effects) returns the dynamic lights' colour at a point. It returns zero for
  now. Terrain, the surface shading, entities, block models and lit particles
  add it where they apply block light, only when `g.switches.x` is on. T6
  owns it.
- `material_alpha(mirror, rough)` in `materials.wgsl` gives the alpha the
  opaque terrain, entities, block models, solid particles and the sky write
  into the HDR image. It returns 1.0, which means a plain surface. T2 defines
  the other values and reads them from the colour copy (`scene_image`),
  since translucent blending changes the live image's alpha. Nothing reads
  that alpha today: the resolve, bloom, occlusion, shafts, Edge Smoothing and
  the water's refraction read only colour. The water mirror's alpha is read,
  but the mirror is drawn by `water.wgsl`'s own shaders.

### Temporal smoothing and Render Scale

Round 2, in progress (T1).

### Screen reflections

Round 2, in progress (T2).

### Flowing water, lava and heat haze

Round 2, in progress (T3).

### Volumetric clouds and the night sky

Round 2, in progress (T4).

### Camera

Four effects act like a camera's eye, lens and film. They change only the
picture: the world's light and the interface stay as they are.
`app/look.rs::camera()` fills `post::exposure::Inputs` (Blindness, the sky
light at the eye, thunder and the biomes round the eye), and
`exposure::track_inputs` packs them into `extra` slots 8 and 9: how far eye
adaptation may brighten, the eye's block, the flare's strength, and the
grade's saturation, white balance and contrast. `camera.wgsl` holds what the
stages share, among it the clock each keeps in its state image: whole
seconds of `g.sun.w` modulo 900 and the fraction in two parts, which f16
texels keep exactly. A state no frame has written reads as no time, and a
gap of more than 2 seconds jumps straight to the new value.

**Eye adaptation** (`eyeAdaptation`, on by default; `post/exposure.rs`)
eases the exposure toward the view's brightness. A 16 × 9 pass takes the
mean log luminance of each cell from 64 filtered reads. A 2 × 1 pass weighs
the cells toward the middle and eases the exposure toward the one the view
wants, in about 0.45 seconds into the light and 2.4 into the dark, and keeps
it in an image per view slot that the next frame and the resolve read.
Nothing comes back to the CPU. Daylight keeps its exposure: a view whose
log-average brightness is between 2^-4.9 and 2^-0.7 of white, from a shaded
valley to open sky. A darker one brightens by 45% of the stops past that, at
most 1.5 times underground or indoors, 1.12 under the open night sky, 1.3 in
the Nether and 1.25 in the End, and not at all under Darkness or Blindness,
so night and those effects stay dark. A brighter one dims by 35% of the
stops past it, at most 0.2 stops, which takes the glare off snow at noon. A
higher Brightness raises the brightness it aims for, so the option still
lifts the dark, and Night Vision brightens what it measures. The state keeps
the eye's block (modulo 1021) and dimension, and starts afresh after a jump
of more than 24 blocks or a change of dimension. With a held animation clock
(`--animation-time`) it eases a fifth of the way each frame.

**Depth of field** (`depthOfField`, off by default; `post/focus.rs`) blurs
what is nearer or farther than the crosshair. It runs before the hands, so
they and the interface stay sharp. A 1 × 1 pass reads the opaque depth at
the middle and four points round it and eases the focus over 0.2 seconds;
the sky is at infinity. The blur grows with the difference in dioptres from
the focus past a small sharp band, up to 6.5 pixels at Medium and 11 at High
on a 1080-line view, in proportion on others. A half-resolution pass gathers
24 reads on a golden-angle spiral at Medium, or 56 in a hexagon at High,
where bright reads weigh more, like a lens's bokeh. A read farther than the
pixel counts with at most twice the pixel's own blur, so a sharp thing in
front never smears over what is behind it, while a blurred thing in front
still spreads over what is in focus (Gustafsson's gather, 2018). A
full-resolution pass blends the result in where the blur passes about half a
pixel.

**Lens flare** (`lensFlare`, off by default; `post/lens.rs`) draws glare
from the sun, and faintly from the moon. A 1 × 1 pass looks at 16 points
over the disc: a point counts where the opaque world leaves sky and the
image is as bright as the disc, so walls, leaves, clouds and rain in front
hide it. The share seen eases over a tenth of a second. The resolve adds a
glow and a six-point starburst round the disc, a faint ring, six tinted
ghosts on the line from the disc through the middle of the view, and darkens
the corners by 8%. It fades with rain, thunder, Darkness and Blindness, and
is off under water or lava and outside the Overworld. A low sun's flare is
warm.

**Colour grading** (`colorGrading`, off by default, Medium at 60% of High;
`resolve.wgsl`) gives the picture a film's look before the tone curve: a
gentle S-curve in contrast, cool shadows and warm highlights, and a little
more saturation. The curve turns about 0.12 of white, where an ordinary
daylit view averages, so it adds contrast without darkening the view, and
eases off in deep shade so night and caves stay readable. A low sun warms
the white balance, moonlight cools it and a storm greys it. The biomes round
the eye, weighted over a 3 × 3 grid of 12-block cells so the mood changes
gradually, make swamps greener, deserts and badlands warmer and snowy biomes
cooler. The Nether is warmer and the End violet. The balance keeps white's
brightness, and with grading off the resolve gives the same pixels as
before.

All four work from smooth values (means of many reads, the disc's place, the
depth at the middle) or blur the image, so none adds detail that could
shimmer.

| Effect | Passes | Images | Reads a pixel |
|---|---|---|---|
| Eye adaptation | 2 | 16 × 9, 2 × 1 | 64, then 144 |
| Depth of field, Medium | 3 | 1 × 1, half, full | 5; 24 colour and depth; 2 |
| Depth of field, High | 3 | 1 × 1, half, full | 5; 56 colour and depth; 2 |
| Lens flare | 1, and the resolve | 1 × 1 | 16 |
| Colour grading | the resolve | | |

Limits: water and other translucent blocks aren't in the opaque depth, so
depth of field focuses through water. With the plain sky the flare's
brightness test is weaker, since that disc is barely brighter than a lit
cloud. A jump by a multiple of 1021 blocks isn't taken for a cut. Eye
adaptation measures only the view, so standing in shade facing a bright
field takes the field's exposure.

### Dynamic lights, volumetric fog and particles

Round 2, in progress (T6).

### Surfaces, round 2

Round 2, in progress (T7).

### Contact and coloured shadows

Round 2, in progress (T8).

## Where each effect lives

| Effect | Files |
|---|---|
| Sun maps, shafts | `sun.rs`, `sun.wgsl`, `post/shafts.rs`, `shafts.wgsl` |
| Occlusion, bloom, emission, resolve | `post/occlusion.rs`, `post/bloom.rs`, `occlusion.wgsl`, `bloom.wgsl`, `resolve.wgsl`, `glow.wgsl`, `fullscreen.wgsl` |
| Water | `water.rs`, `water.wgsl`, `fs_translucent` in `chunk.wgsl` |
| Sky, clouds, weather, atmosphere | `air.rs`, `sky*.wgsl`, `clouds.*`, `weather.*`, `fog.wgsl` |
| Wind and materials | `surface.wgsl` |
| Coloured light | `hue.rs`, `hue.wgsl` |

The terrain, entity and model shaders call `sway`, `surface_detail`,
`emission` and `block_hue` (`actor_hue` for entities), each only when its
setting is on.

### Coloured light

The world's light levels and Java's lightmap decide how bright a block is.
`hue.rs` only works out the colour. Each view has a 96-block cube round its
eye, one RGBA8 texel a block, 3.8 MB. A worker thread floods each lamp's
colour through the blocks by the light engine's rules, 16-block bricks at a
time and nearest first, and the cube wraps, so moving or editing replaces a
few bricks. `block_hue` reads it half a block off the surface and recolours
the light the lamps add, at the same luma. Daylight keeps its own colour, and
between 27 and 36 blocks away the light fades to Java's. A lamp's own faces
take a third of the colour, since their art has it already.

A lit item in the player's hand adds a soft light in the same shader
(`FrameParams::held_light`, packed into `hue.w` and `grade.yzw`). It never
reaches the world, so it doesn't stop mobs or grow crops, and walls don't
block it.

## Sun maps and light shafts

The sun casts by day and the moon by night, more gently. Nothing is cast
within a degree or two of the horizon, in full rain, or in the Nether and the
End. A shadow only darkens: a fully lit pixel keeps its colour.

One depth image holds two maps on Medium and three on High, plus a spare tile.

| | Medium | High |
|---|---|---|
| Tiles | 3 of 1280 | 4 of 1536 |
| Blocks across the maps, seeing up to 144 blocks | 80, 320 | 80, 160, 320 |
| Blocks across the maps, seeing farther | 80, 448 | 80, 192, 640 |
| Quads a frame may add to a farther map | 65,536 | 131,072 |

- Each map snaps to whole texels of its own, so standing still or walking
  never makes an edge crawl.
- The nearest map is redrawn in place when the light, the eye or a block
  changes it. Only it has moving casters.
- A farther map is redrawn in the spare tile over several frames and swapped in
  when whole. Until then the old one stays, with the light it was drawn for.
  It leaves out small plants.
- A pixel reads four bilinear taps on Medium. High reads 8 depths and 12 taps in
  the nearest map, so a shadow softens with distance from its caster.

Light shafts march those maps at half size, 12 steps on Medium and 24 on High,
then blur, then add the result at full size with regard to depth. They need Sun
Shadows on. Light counts most where shade is close by, so beams show and open
air stays clear.

## Water Detail

Only the level surface of still water changes (`still_water`). Flowing water,
falls and every other translucent face keep the older blend. `detailed_water`
draws the opaque world behind the surface along a bent ray, so it needs the
copies of the opaque colour and depth. `over_scene` then lets translucent
things behind the water through without bending them.

- `g.water.w` is 1 plus how open the water round the eye is, 0 in a pool to 1
  at sea, and 0 outside Enhanced. Waves grow with it (`Openness` in `water.rs`).
- A wave's cycles fit the camera's 128-block wrap and its turns fit the
  clock's hour. A test reads them from the shader.
- Waves, rings and foam fade out before a texel is smaller than a pixel.
- High adds a sixth wave, a second try at the bend and a short search of the
  depth image for reflections the mirror lacks.

## Detailed Sky

`air_color` in `sky_common.wgsl` is the light of the air in one direction. The
sky is made of it, and terrain, actors, clouds, rain and water reflections fade
into it or take its colour, so distance has no seam against the sky. It starts
from Java's sky and fog colours, which carry the biome, hour, weather and Night
Vision. `detailed_sky` adds the sun, moon, stars and Milky Way, or the End's
nebula. Java's two fogs still decide where things vanish (`detailed_fog`).

`air.rs` sends what the shaders can't work out: `stages.w`, the share of the
effect, and `end_flash`, which outside the End holds the eye's height over the
sea or the lava sea, the dawn mist and the lightning flash. The share is 0 in
water, lava and powder snow, and falls as Blindness, Darkness or the void close
in. `java_sky` and `java_fog` are the paths without the setting: leave them be.

It adds no pass or texture. The sky reads two star grids, and two noises of
eight lattice points each inside the Milky Way or anywhere in the End. A fogged
fragment evaluates `air_color` once, with no noise. Only the end of the fade
draws the whole sky, as Improved Fog does in Java.

## Wind and materials

The vertex shader looks each layer up once in `surface_kind`, a sorted table
in `surface.wgsl`, for its family (stone, metal, leaf...) and how it moves.
The family reaches the fragment shader in free bits of `variant.w`. The test
`render::surfaces::the_shader_knows_every_layer` works the table out from the
block registry. When a new block makes it fail, paste in the table it prints,
and correct the rules in `render/surfaces.rs` if the family is wrong. A layer
the table doesn't name, such as a pack model's own texture, gets relief and
damp but no highlight and no wind.

- Leaf cubes are merged, so a corner can touch the middle of a neighbour's
  edge. Each component of `leaf_sway` may vary freely along its own axis and
  must stay linear along the other two, or the edge opens. What is left is
  under a hundredth of a texel.
- The sun's map is cached and never sways, so movement stays under two texels
  for leaves and about three for the tip of a tall plant in a storm.
- Relief takes the texture's lightness as height, one tilt per texel, and
  fades out before a texel is smaller than a pixel. It costs four texture
  reads a pixel up close, and High adds four for the shade of raised texels.
- Wet ground needs full sky light, so a roof or a tree keeps it dry. Puddles
  reflect `sky_at`, and after dark the light of nearby lamps, but not the
  blocks around them.

## Rules for an effect

- Classic's pixels don't change. Neither do Enhanced's with the effect off.
- No compute shaders, storage textures or readback. Fragment passes only.
- Bound the work: fixed sample counts, no loop over the world per frame.
- Nothing may shimmer when the camera moves. Anchor noise and patterns to the
  world (`g.environment.zw` and the cell), and fade detail with distance.
- The world is pixel art. Step new detail to the 16-texel grid where a smooth
  gradient would look foreign on a block.
- The sun's terrain maps are cached across frames, so a caster can't move.
- Time is `g.sun.w`, which wraps. Use periods that divide the wrap.
- Keep Night Vision, Darkness, Blindness and the interface readable.
