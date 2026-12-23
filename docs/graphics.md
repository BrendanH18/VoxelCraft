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
| `waterDetail` | off, medium, high | Refraction, depth colour, foam, waves, caustics; flowing water, falls, lava and the view under water |
| `surfaceDetail` | off, medium, high | Relief, highlights, and rain and snow by biome |
| `detailedSky` | on, off | Sky, clouds, weather and dimension atmosphere, the moon's phases, shooting stars, rainbows and auroras |
| `wavingPlants` | on, off | Wind in plants and leaves |
| `coloredLight` | on, off | Block light takes its source's colour |
| `screenReflections` | off, medium, high | Glossy blocks and wet ground mirror the world on screen ([Screen reflections](#screen-reflections)) |
| `volumetricClouds` | off, medium, high | Java's clouds as lit volumes, with Detailed Sky ([Volumetric clouds and the night sky](#volumetric-clouds-and-the-night-sky)) |
| `volumetricFog` | off, medium, high | Mist, haze and dust that daylight, the sun, lamps and dynamic lights light |
| `dynamicLights` | on, off | Light from held, dropped, burning and glowing things, shots, fireworks, lightning and explosions |
| `particleDetail` | on, off | Glowing and soft-edged particles that take the sun's shadow and the light's colour |
| `contactShadows` | on, off | Small sharp shadows where things meet; needs Sun Shadows |
| `coloredShadows` | on, off | Sunlight through clear blocks takes their colour; needs Sun Shadows |
| `heatHaze` | on, off | Air shimmers over lava and fire, and the view sways under water |
| `eyeAdaptation` | on, off | Exposure eases toward the view's brightness: up to half again in the dark, a little less in glare |
| `temporalSmoothing` | off, medium, high | Smooth edges and steady detail, gathered over frames; Render Scale's upscaling |
| `motionBlur` | off, medium, high | A short streak along the camera's movement |
| `depthOfField` | off, medium, high | Blur nearer and farther than the crosshair, before the hands |
| `lensFlare` | on, off | Glare, a starburst and ghosts from the sun and moon, and a slight vignette |
| `colorGrading` | off, medium, high | A film's contrast and colour, by the hour, weather, biome and dimension |

The rows from `screenReflections` down are round 2's
([Round 2](#round-2)), which also added to Surface Detail, Water Detail and
Detailed Sky. They are saved and have buttons like the rest. Old settings
files get the defaults: Medium for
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
`FrameParams::render_scale` (1.0 for the whole view) and `g.look.z`. Below
100 the world is drawn smaller and brought back to the view's size before the
hands ([Temporal smoothing and Render Scale](#temporal-smoothing-and-render-scale)).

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
3. Copy the depth. **Ambient occlusion** darkens the colour. With contact
   or coloured shadows on, copy the colour early for its alpha, then
   coloured shadows (`post/tint.rs`) and contact shadows (`post/contact.rs`).
4. Copy the colour. The two copies are the *scene images*. Then screen
   reflections (`post/reflections.rs`), then the volumetric clouds' march and
   blurs (`post/clouds.rs`).
5. Selection, translucent faces, clouds, weather, border, glow outline. These
   bind `Bindings::scene`, so they can read the scene images. Volumetric
   clouds draw in the box clouds' place among them.
6. **Light shafts** add to the colour. Then volumetric fog (`post/mist.rs`).
7. Heat haze and the view under water (`post/haze.rs`).
8. Edge Smoothing, if on and temporal smoothing is off. Then temporal
   smoothing (`post/temporal.rs`), which also brings Render Scale's images
   to the view's size.
9. Depth of field (`post/focus.rs`), then motion blur (`post/motion.rs`).
10. Hands, over a cleared depth.
11. **Bloom** makes its image.
12. Eye adaptation (`post/exposure.rs`), then lens flare (`post/lens.rs`).
13. **Resolve**: bloom, exposure, the tone curve and dither, into the view's
    rectangle of the 8-bit frame. The interface draws after it and is never graded.

Each round-2 stage runs only when its setting is on. Up to step 8 a stage draws into the image Edge Smoothing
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
foundation below and fill in one part each. The
[record](verification/2026-12-21-enhanced-graphics-round-2.md) has each
effect's GPU time and what was checked. Classic gives exactly the pixels it
gave before, and so does Enhanced with an effect off, with three intended
exceptions:

- A held torch's light moved from Coloured Light to Dynamic Lights, so with
  Dynamic Lights off a held light no longer lights the view.
- Enhanced lights the night by the moon's phase, whatever the effects
  ([Contact and coloured shadows](#contact-and-coloured-shadows)).
- Rain and snow cross-fade through a Blindness or Darkness fade instead of
  switching in one frame.

### Settings as uniforms

`post::inputs` turns the settings into four uniforms. A level is 0 off, 1
Medium and 2 High; a switch is 0 or 1.

| Uniform | x | y | z | w |
|---|---|---|---|---|
| `levels` | `screenReflections` | `volumetricClouds` | `volumetricFog` | `temporalSmoothing` |
| `switches` | `dynamicLights` | `particleDetail` | `contactShadows` | `coloredShadows` |
| `camera` | `eyeAdaptation` | `motionBlur` | `depthOfField` | `lensFlare` |
| `look` | `colorGrading` | `heatHaze` | Render Scale, 0.5 to 1 | 0 |

`prev_view_proj` is last frame's view-projection without the jitter, in
this frame's camera-relative space, in every Enhanced view (T1).
`lights` holds eight dynamic lights of two vec4s each, position and radius,
then colour (its luma the strength) and level (`MAX_LIGHTS`,
`render::lights::MAX`), the lights first and zeros after them.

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

Each has `new`, `release` and `draw`. A stage:

- builds its shader with `view_shader!` and adds it to
  `stage_shaders_parse_and_validate`;
- raises its own `PASSES` to the passes it records, which `post::PASSES` and
  the GPU timer's `MAX_PASSES` follow, and uses its own `Phase`
  (`submission.rs`). With every round-2 stage `post::PASSES` is 49, against
  24 after round 1. The GPU timer (`gpu_timer.rs`, benchmark runs only)
  reserves passes for four split-screen views up to what one query set
  holds; four views with every effect at its highest can need a few more,
  and such a frame isn't timed. A compile-time check keeps two whole views
  within it;
- adds its test to `any_effect` in `resolve.wgsl`, so the resolve dithers
  while it draws.

### World-shader hooks

- `dynamic_light(rel, normal, sky, block)` in `lights.wgsl` (`lights_off.wgsl`
  without the effects) returns the light the dynamic lights add at a point
  whose own sky and block light are `sky` and `block`, 0 to 1. Terrain, the
  surface shading, entities, block models and particles add it where they
  apply block light, only when `g.switches.x` is on. T6 owns it.
- `material_alpha(mirror, rough, sun)` in `materials.wgsl` gives the alpha
  the opaque terrain, entities, block models, solid particles and the sky
  write into the HDR image: the material code
  ([The material code](#the-material-code)). Terrain's class comes from
  `material_note`, which `surface_detail` calls; terrain, actors and block
  models pass their sun share (`sun_share` in sun.wgsl,
  [Contact and coloured shadows](#contact-and-coloured-shadows)). Readers take
  the code from the colour copy (`scene_image`), since translucent blending
  changes the live image's alpha; `material_mirror`, `material_rough` and
  `material_sun` decode it. The resolve, bloom, occlusion, shafts, Edge
  Smoothing and the water's refraction read only colour. The water mirror's
  alpha is read, but the mirror is drawn by `water.wgsl`'s own shaders.

### Temporal smoothing and Render Scale

**Temporal smoothing** (`post/temporal.rs`, `temporal.wgsl`) gathers each
pixel over several frames, so edges against the sky, fence rails, leaves and
distant terrain stop stepping and crawling.

- While it's on, every world pass of an Enhanced view (terrain, actors,
  models, particles, sky, clouds, weather and translucent faces) is drawn
  with a different sub-pixel offset each frame, a Halton (2, 3) cycle of 8
  frames. The hands, sun maps, water mirror and portraits aren't offset,
  nor the frustum and billboards (`view::Camera`).
- `fs_resolve` finds each pixel's place in last frame's image from the
  opaque depth and `prev_view_proj`, reads the history there with a
  Catmull-Rom filter (5 taps on Medium, 9 on High) and clips it to the
  colour range of this frame's 3 × 3 pixels in YCoCg. The history is
  dropped where last frame's depth in the same 3 × 3 shows another surface,
  and counts less where this frame's brightness disagrees with it, so mobs,
  rain and particles leave no trails. It holds up to 24 frames standing
  still and 8 moving on Medium, 32 and 12 on High, where the depth it
  follows is the nearest of the 3 × 3 rather than of a cross.
- `fs_sharpen` then sharpens by a contrast-adaptive amount, clamped to the
  neighbours' range, so block texels stay as crisp as without it.
- The history starts over on the first frame, a teleport or respawn (16
  blocks or more), a dimension change, a resize, a Render Scale change, a
  menu's blur or a skipped frame.
- Edge Smoothing's filter is skipped while it's on: the history smooths the
  same edges, and filtering first would soften texels twice.

**Render Scale** draws the world and every stage up to heat haze at a share
of the view (`temporal::drawn`, at least 50 %). With temporal smoothing on,
the history is at the view's full size and the offsets cover each of its
pixels (four times the cycle at 50 %), so frames fill in the detail a
smaller image lacks. Off, `fs_upscale` scales the one frame with a
Catmull-Rom filter clamped to the four nearest drawn pixels, so it never
rings, and sharpens more the smaller the scale. Textures pick the mip level
the full view would (`texel_scale()` in `globals.wgsl`). Hands, the
interface and the resolve's dither stay at full size. At 100 % nothing
changes.

A stage before temporal smoothing draws at the drawn size: `Stage::size`
and `g.screen.zw`. From depth of field on, `Stage::size` is the view's, but
the scene images, the world's depth and `g.screen.zw` stay at the drawn
size, so read them by `uv` or `textureDimensions`, not by pixel.

**Motion blur** (`post/motion.rs`, `motion.wgsl`) streaks the picture along
the camera's movement: each pixel's depth and `prev_view_proj` give where it
was, so a turn blurs everything and a step forward blurs what is near. The
streak is the movement in an exposure of half a frame at 60 FPS (1/120 s),
the same length at any frame rate, at most 16 pixels at 1080 lines on
Medium and 32 on High, from 8 or 16 bilinear reads. The pass runs only when
the streak somewhere reaches half a pixel: never standing still, paused,
after a cut or under a menu. Hands and the interface draw after it. Only the
camera blurs, since there are no motion vectors for mobs.

Both are off by default.

| Level | Passes | Size | Reads per pixel |
|---|---|---|---|
| Temporal Medium | resolve, sharpen, depth copy | full; copy at drawn | 9 colour, 5 depth, 9 last depth, 5 history; 5 colour |
| Temporal High | the same | the same | 9 colour, 9 depth, 9 last depth, 9 history; 5 colour |
| Render Scale alone | upscale | full | 9 bilinear, 4 colour |
| Motion blur Medium, High | colour copy, blur | full | 8, 16 bilinear |

They keep two full-size HDR histories, the output and a drawn-size depth
copy per view, a full-size depth for the hands below 100 %, and a colour
copy for motion blur.

Limits: a surface seen through glass, water or other translucent faces
reprojects by what is behind it, so its history is clipped harder in
motion. Without per-object motion vectors a moving mob is kept sharp by the
clip, not followed, so it smooths less than the still world around it.

### Screen reflections

`screenReflections` (Medium by default) puts the world on screen into glossy
blocks and wet ground, where Surface Detail mirrors only the sky. Surface
Detail tells it which pixels are glossy and how wet they are, so with
`surfaceDetail` off it adds nothing to blocks.

| Class | Blocks (the surfaces table's family) | Facing, grazing | Roughness |
|---|---|---|---|
| Polished | Polished stones and deepslate, smooth stone, quartz, purpur, concrete, deepslate tiles, weathered and oxidized copper | 3%, 22% | 0.45 |
| Ceramic | Glazed terracotta, prismarine, sea lantern, shulker boxes | 5%, 53% | 0.2 |
| Metal | Iron, gold, netherite, copper, chains, lanterns, cauldrons; takes the metal's colour | 40%, 70% | 0.3 |
| Gem | Diamond, emerald, lapis, amethyst, obsidian, crying obsidian, beacon, coal; takes some colour | 7%, 54% | 0.12 |
| Ice | Packed, blue and frosted ice | 6%, 53% | 0.06 |
| Wet | Open ground facing up in rain, four strengths from the family's wetness | Surface Detail's film | 0.12 |
| Puddle | A third, two thirds or all of a pixel under a puddle | up to 96% | 0.03 to 0 |

Each frame of an Enhanced view, after the colour copy:

1. `fs_trace` rebuilds each glossy pixel's position from the depth, takes its
   face's normal from the depths round it, and marches the reflected ray
   through the opaque depth in screen space. Steps grow with the square, a
   binary search finds the crossing, and the ray counts as a hit only within
   0.4 blocks behind the surface it meets, plus 3% of the distance. Rays
   back toward the eye fade out. A rough class turns its ray within a cone,
   one of 16 ways over 4 x 4 texels.
2. `fs_across` and `fs_down` average the 16 ways with five reads each, only
   over the same class at the same depth. Sharp classes skip them.
3. `fs_apply` adds the world found in place of the sky's part of Surface
   Detail's reflection, by the class's share of the view at that angle (a
   Schlick curve fitted to Surface Detail's), through the pixel's own fog, so
   distance, Blindness and Darkness hide it as they hide the surface.

Where the ray finds nothing (it leaves the screen, passes behind everything
or goes past its reach) the reflection fades to Surface Detail's sky.
Surface Detail gives a surface the sky only as far as sky light reaches, so
a cave or a room never mirrors daylight; there the world found takes the
place of the surface's own colour instead.

| | Medium | High |
|---|---|---|
| Trace and blurs | Half size, brought up by the 4 texels on the same surface | Full size |
| Steps, then refining | 20, then 4 | 32, then 6 |
| Reach | 40 blocks, fading from 28 | 80 blocks, fading from 56 |
| Passes | 4 | 4 |

The trace reads 8 depths for the normal, one a step and one a refining
step. The blurs read 5 texels, depths and codes. The add reads 8 depths
for the normal, one gather of codes and, on Medium, 4 texels, depths and
codes. Pixels with no glossy class stop after one or two reads. Both levels
trace every class.

Limits:

- Only what is on screen: what is behind the camera, beyond the picture's
  edge or behind something nearer can't show. Reflections fade at the
  picture's border and at the end of their reach.
- Glass, water, ice that light passes through, and everything else
  translucent is drawn after the opaque copy: it doesn't reflect here and
  doesn't show in reflections. Water keeps its own mirror (`water.wgsl`),
  whose surface-plane reflection could also use `march` if its look ever
  needs on-screen detail it lacks.
- Mobs, dropped items, block models and particles stay plain, though they
  show in what glossy blocks reflect.
- Only faces along the three axes count, which covers every full block and
  the flat faces of slabs, stairs and the like.
- The surfaces table decides what is glossy: redstone blocks are not gems,
  and concrete reflects like polished stone.

#### The material code

The opaque world writes an alpha of exactly 1.0 for a plain surface, and
otherwise 2.0 plus a code, a whole number below 2048, which a 16-bit float
holds exactly.

| Bits | Holds |
|---|---|
| 0 to 3 | Class: 0 none; 1 to 5 polished, ceramic, metal, gem, ice; 6 to 9 wet; 10 to 12 puddles; 13 to 15 what another caller's `mirror` asks for |
| 4 and 5 | How much of the class's reflection Surface Detail gave the sky, in thirds, dithered; the stage averages four pixels |
| 6 to 9 | The sun's share, 0 to 15 (T8) |
| 10 | Reserved |

The code is written only in the world pass of an Enhanced view with
`screenReflections`, `contactShadows` or `coloredShadows` on. Classic,
portraits, blended actors and devices without the effects write 1.0.
`material_mirror(a)`, `material_rough(a)` and `material_sun(a)` give 0, 1
and 0 for a plain surface.

### Flowing water, lava and heat haze

Water Detail draws flowing water, falls, lava and the view under water;
Heat Haze (`heatHaze`, on by default) bends the view. Distortion Effects
(Accessibility) scales the bending, and at 0 turns it off.

**What the mesher passes on.** While Enhanced draws Water Detail, a water
or lava face keeps its flow in the corner shade bits fluids don't use
(`fluid_data` in `mesh.rs`, bits 10-17 of `variant.w` in `chunk.wgsl`): on a
top, Java's flow direction in eighths and the sides a fall lands beside; on
a side, whether the fluid falls, steps down into lower fluid, or has a fall
landing on it. Faces with different data don't merge, so the app tells the
world (`World::set_fluid_detail`), which remeshes when Enhanced or Water
Detail is turned on or off, as a Biome Blend change does. Otherwise fluids
mesh quad for quad as before, so Classic's pixels don't change.

**Flowing water and falls.** A flowing top is drawn as still water is, with
refraction, depth colour and reflections, plus a block of churned water. Its
waves (`flow_waves`) and its texture (`fluid_shift`, 0.75 blocks a second, a
texel at a time) run downstream, and short foam dashes run along some of its
texel rows. A fall's sides (`falling_water`) get white streaks down a third
of their texel columns at 2, 3 or 4 blocks a second, and foam at its foot:
the part of the landing cell's side over the pool and the lowest part of the
face above it. The pool's top churns round where a fall lands. A step down a
stream only catches a little more light.

**Lava.** With Water Detail on, lava (`lava.wgsl`) cools into plates of crust
about 1.6 blocks across, each cooling and melting again in two to four
minutes, with bright cracks round a cooled plate, a lighter middle and a
darker rim. The plates drift with a flowing top, run down a fall (where less
of it cools) and wander slowly on a still pool or a Nether sea. Java's lava
texture stays the base, the crust darkens it, and molten lava and the cracks
are past display white with Bloom on, so they glow. It is under Water Detail
because it is the same fluid surface drawn in the same place, and needs no
setting of its own.

**Under water.** With the eye in water the haze stage draws the view:

- with Heat Haze, a sway of everything seen, at most 1.5 pixels of a
  1080-pixel view and fixed to the water a few blocks out (even with Water
  Detail off);
- a filter over what the game's own fog under water leaves: with the
  distance seen, red goes first and then green, as the biome's water
  colour at the eye says, and light from deeper is darker and bluer;
- caustics on what lies below the surface, the pattern `detailed_water`
  draws from above, where the sun map lights it;
- rays: the sun bent through a level surface and gathered in drifting lanes
  where the waves focus it, in the sun's nearest map. They need Sun Shadows
  and the sun up, as light shafts do, and are faint where the lanes average
  out so open water isn't veiled.

`app/look.rs` finds the surface by looking up to 48 blocks above the eye
through water and waterlogged blocks; with none found, there are no
caustics or rays. Snell's window, from `detailed_water`'s underside, is
unchanged.

**Heat haze.** A place on screen is hot when something within 2.5 blocks
below it (up to a sixth of the view) is hot: red-orange and past display
white with Bloom on, which lava, fire, campfires and torch flames reach,
or by its hue alone with Bloom off. The Nether's air is a little hot
beyond a few blocks. The air there bends the view by up to 2 pixels of a
1080-pixel view along three sines rising through the world at about a block
a second, fading out between 32 and 96 blocks. A pixel is never bent onto
something nearer than the heat, and something nearer than the heat is never
bent, so edges in front stay sharp; the quarter-size mask keeps how far the
heat is weighed by how hot, so its blurred edges still find that distance.
The hands
and the interface are drawn after. Where nothing is hot the pass copies the
image exactly. In lava or powder snow the stage draws nothing.

**Patterns.** Every pattern is worked out at its texel's middle on the
world's 16-texel grid and fixed to the world, with cycles that fit the
camera's 128-block wrap and turns that fit the clock's hour (tests in
`water.rs` read them from the shaders). Each fades to its average before its
texels are smaller than a pixel.

| Mode | Passes | Work a pixel |
|---|---|---|
| Out of water, Heat Haze | copy; mask at quarter size; full size | 9 image and depth reads; 1 read and 1 depth read where hot |
| Under water | copy; rays at half size (with the sun's maps); full size | 12 steps on Medium, 20 on High, of one sun-map tap; 9 reads of the rays, 3 depth reads and a sun-map test |

**Limits.** Stained glass and ice under still water still aren't bent and
lose their colour, since the bent ray reads the copy of the opaque world
taken before translucent faces are drawn. From above, past six blocks down
each block of water counts for less, so a deep landmark's top and lamps show
a little more, but an ocean monument's lower walls stay hidden, and the far
sea's darker band is unchanged. With Bloom off, a red-orange block in strong
light (orange wool, red sand) can shimmer like a hot one. The rays assume a
level surface, and a fall's side over the pool it lands in is told apart
from the part under the surface by height alone. Turning Enhanced or Water
Detail on or off remeshes the loaded chunks.

### Volumetric clouds and the night sky

**Volumetric clouds** (`volumetricClouds`, Medium by default) draw Java's
clouds as volumes in place of its boxes. They keep Java's layout from
`atmosphere/clouds.rs`: the same 12-block cells of the 256-cell pattern,
the cloud height, the drift, the Clouds option and Cloud Distance. Each base
is flat at Java's height. A Fancy cloud is about Java's 4 blocks thick at
its edges and billows up to 6 blocks higher toward the middle of a large
cloud, or 9 in a storm. Fast clouds are a sheet 1.6 blocks thick, marched in
half the steps. The clouds need Detailed Sky, whose air lights and hazes
them. Without it, or with the Clouds option off, the box clouds draw as
before.

- **Shape.** The cells come from an image of the pattern: whether each cell
  is filled, how much cloud lies round it, how far it is from a gap, and a
  share of height of its own. A 64-point value-noise image erodes them at
  8, 3 and 1.5 blocks. Both images are anchored to the pattern, so the
  clouds drift with Java's and never crawl over the screen. The finest
  octave fades out between 60 and 180 blocks.
- **Light.** The sun, or the moon after dusk, lights them through taps
  toward it that reach 8 blocks. Three orders of scattering give silver
  edges toward the light and soft grey undersides away from it, and a
  powder term darkens the near rims with the light behind the viewer. Low
  sun lights them gold and rose (`sky_sunset`), and the moon's light
  follows its phase. Java's cloud colour sets the sky light on them for
  the hour and the weather. In rain the gaps fill into a whole deck, the
  tops rise and the deck takes the grey of the sky over it. A lightning
  flash (`end_flash.w`) lights them from inside, most round the nearest
  bolt. Far clouds haze into `air_color`, Night Vision lifts them as it
  lifts the sky, and as Blindness or Darkness closes in they fade to
  Java's flat colour.
- **Passes.** `fs_march` runs at half size from the farthest depth of each
  2 x 2 block of pixels, in fixed steps that stretch with distance and
  start from a 2 x 2 order. A device draws one 8-byte target, so the
  result is packed into an `Rgba16Uint` image: the light in three halves,
  then the cover and where the cloud starts, a byte each. Two blur passes
  of 3 reads, across and down, average the order away, weighing each
  neighbour by how far its ray reached against this one's.
  `fs_composite` draws inside the translucent pass where the box clouds
  would (`CloudPass::draw`), so glass, water and rain on either side of the
  deck stay in order. They are ordered round the volume's own height
  (`volume_layer`: Fast's 1.6-block sheet, or the tallest Fancy billow in
  this rain), which reaches higher than the box clouds' layer. It takes the four nearest results, weighed the same
  way, and drops any whose cloud starts behind the pixel's surface, all but
  the share the render distance's fog has given up to the sky
  (`sky_share`). With Improved Fog on, that fog takes terrain toward the
  sky behind it, so a far hill fades into the deck and doesn't stand pale
  in front of a storm; with it off the fog takes terrain to the horizon's
  colour and no cloud shows through. The
  march goes on past such a surface to find the clouds behind it.

| | Medium | High |
|---|---|---|
| March | half size, 24 steps (Fast 12) | half size, 40 steps (Fast 20) |
| Taps toward the light | 2 | 4 |
| Noise octaves | 2 | 3 |
| Blurs | 2 passes of 3 reads, half size | the same |
| Composite | 4 reads, in the translucent pass | the same |

The night sky gains these, with Detailed Sky in the Overworld:

- **The moon's phase** (`day_count` modulo 8, as Java's). The disc shows
  Java's lit side, toward the south as the moon wanes and the north as it
  waxes, as Java's phase art lies on its quad. The dark part keeps a trace
  of earthshine so it still hides the stars. Its glow, the night's blue,
  and the moonlight on box and volumetric clouds scale with the phase's
  brightness, 1 at the full moon to 0 at the new. On darker nights the
  stars are up to a quarter brighter, and fewer drown round the moon. At
  the full moon the moon, its glow and the stars are exactly round 1's.
- **Shooting stars.** Each 4-second slot of the clock holds one in about
  eleven, 97 an hour. Each streak lasts 0.45 to 1 second over 8 to 20
  degrees, from 25 to 70 degrees up. The clock (`g.sun.w`) picks them, so
  a frame shows the same sky whenever it's drawn, and 900 slots fill its
  hour, so none is cut at the wrap.
- **Rainbows.** Rain (Java's `isRaining`, above 0.2) leaves the air wet,
  and it dries over 2400 ticks once the rain stops. A bow shows while it's
  wet and the rain is all but gone, with the sun up, where rain falls as
  rain (`app/look.rs`). The red of the primary bow is outside 42 degrees
  from the point opposite the sun, a fainter secondary bow's red is inside
  51, and the air between them is darker. Clouds in front of a bow show it
  too.
- **Auroras.** On clear dark nights over cold land, curtains of light hang
  low in the north. Their strength is the share of five places round the
  eye, 48 blocks apart, whose biome is cold (Java's temperature below
  0.15). The share is read again only when the eye enters another 16-block
  cell. Each fold drifts at whole turns an hour.
- **Lightning** lights the sky from within, brightest toward the nearest
  bolt.

`look::Sky` (`post/clouds.rs`) carries the phase, the rainbow's strength,
the cold share and the nearest bolt. `track_inputs` writes `extra[6]` as
the eye's place over the cloud pattern (x, z), the Clouds mode (1 Fast, 2
Fancy) and the phase, and `extra[7]` as the rainbow, the cold share and
the bolt's x and z from the eye. `levels.y` is 0 unless the clouds draw.

Rain and snow now cross-fade between Java's look and Detailed Sky's while a
Blindness or Darkness fade is partway (`weather_between`), where round 1
switched in one frame. Detailed Sky's dawn mist is unchanged.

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
lifts the dark, and Night Vision brightens what it measures. When the cap
falls, as Darkness or Blindness begins, the exposure drops to it at once
rather than easing. The state keeps the eye's column (x and z modulo 1021)
and dimension, and starts afresh after a jump of more than 24 blocks across
or a change of dimension; a jump straight up or down eases as walking into a
cave does. With a held animation clock (`--animation-time`) it eases a fifth
of the way each frame.

**Depth of field** (`depthOfField`, off by default; `post/focus.rs`) blurs
what is nearer or farther than the crosshair. It runs before the hands, so
they and the interface stay sharp. A 1 × 1 pass reads the opaque depth at
the middle and four points round it and eases the focus over 0.2 seconds;
the sky is at infinity. The blur grows with the difference in dioptres from
the focus past a small sharp band, up to 6.5 pixels at Medium and 11 at High
on a 1080-line view, in proportion on others, in the full view's pixels at
any Render Scale. A half-resolution pass gathers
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

These are VoxelCraft's own; Java has none of them. All three are on by
default (Volumetric Fog at Medium). With them off the picture is the
foundation's, except that a lit item in the hand no longer lights the view:
round 1 drew that light under Coloured Light, and it is a dynamic light now.

**Dynamic lights** (`dynamicLights`) light the world round things that give
light but have no block: a lit item in any player's or mob's hand (both
hands), dropped items, burning mobs and players, blazes, magma cubes, glow
squids and allays, fireballs and fire charges, burning arrows, shulker
bullets and firework rockets, and the flashes of firework bursts, lightning
and explosions.

- `app/look.rs` gathers them round the view's eye each frame, at most 24
  within 56 blocks, nearest and brightest first (`lights::Gather`). The
  renderer keeps eight a view and fades each in over 0.25 s and out over
  0.35 s where it was, so a light that comes or goes never pops; flashes
  start at once and fade as their source does.
- A light's level is its block's: a torch 14, a lantern or glowstone 15, a
  soul torch 10, a lava bucket 15, glowstone dust, glow berries and blaze rods
  8. A burning body is 15, a large fireball 15 and a small one 12, a rocket and
  a burning arrow 10, a shulker bullet 8. Java draws blazes and magma cubes
  lit and gives no light; here a blaze gives 10, a magma cube 8, an allay 6 and
  a glow squid 5, which goes out with the squid while a hit has darkened it.
  Lightning is a flash of three times a lamp's light, an
  explosion twice, fading over its eight ticks, and a firework burst one and a
  half in its first colour.
- `dynamic_light` raises a surface's block light as a lamp of that level
  would, falling 1.1 levels a block (a torch reaches 12 blocks), facing the
  light more, with Java's face shade. Light the surface already has counts
  against it, as Java keeps the brightest light, so a torch adds nothing in
  full sun or with Night Vision, and Darkness dims it with the lightmap. The
  brightest light counts in full and the others a quarter. Colours are the
  blocks' Coloured Light colours.
- It is only drawn. Mobs, crops and the light engine never see it, it casts
  no shadow and walls don't stop it, which is why the reach stays a lamp's.
- Work: one pass over the entities and particles in `app/look.rs`, a loop of
  at most eight lights in each lit fragment.

**Volumetric fog** (`volumetricFog`) is air that daylight, the sun, block
light and dynamic lights light (`post/mist.rs`, `mist.wgsl`).

- Media: mist over low ground from before sunrise until the sun has climbed
  about twenty degrees (Detailed Sky's dawn mist, which it takes over near
  the eye), thicker low air in rain, haze a few blocks deep over swamps and
  mangrove swamps, the Nether's haze, thickest over the lava seas and lit
  orange from below, the End's mist under the islands' tops, and dust in the
  air below the open sky, little in a roofed room and most deep underground.
  The Overworld's first three lie only above the sea's surface (y 63) and
  only as far as the eye is open to the sky, so they fill neither caves nor
  the sea. What the eye has round it (swamp, sky light, cave dust) settles
  over about a second, so the air doesn't step as it goes under a roof. 3D
  value noise anchored to the world shapes them: cells of 16 blocks, and of
  4 on High within 48 blocks. The noise repeats every 256 blocks and drifts
  256 blocks an hour, so neither the camera's wrap nor the clock's shows.
- Light: daylight takes the fog's colour (so thick mist comes to Java's fog
  colour), the sun and the moon scatter forward through one sun-map tap a
  step, and block light reads the hue volume's colour and the light level
  volume beside it within 30 to 44 blocks of the eye. Lamps and dynamic
  lights also light a thin dust in clear air, their halo: a lamp's where its
  light is above level 8, brightest within about three blocks, and a dynamic
  light's a glow whose dust is a quarter as thick a block from it and a
  twenty-fifth two blocks out, summed exactly along each ray, so it needs no
  steps and doesn't shimmer. Halos are up to two and a half times as bright
  in mist, fade by day in the open, and are dimmer in the Nether, whose lava
  seas would otherwise be all halo. None wraps the eye: a lamp's fades in
  over the first four blocks of the ray, and a light within two to six
  blocks of the eye, such as the player's own torch, has none, since it
  would veil the whole view, and lights the air at under a third. Together
  the halos come smoothly to at most 0.3 of display white.
- Java's fog still decides where things vanish: the march stops at Java's
  fog end, and the air never hides more than 70% of what is behind it.
  Blindness, Darkness and the void close it in as they do Detailed Sky's
  (`extra[10].w`), and it is off in water, lava and powder snow. The light
  shafts leave their rain haze to it, and `detailed_fog` leaves it the dawn
  mist within its reach, so neither counts twice.
- Passes: a march at half size, 16 steps over at most 48 blocks on Medium
  and 32 over 96 on High (each one noise octave, two on High near the eye,
  one sun-map tap, two volume taps and the dynamic lights), staggered over
  4 x 4 pixels, then each dynamic light's halo in closed form; two five-tap
  blurs that stay on one surface; and a full-size pass that takes four
  half-size pixels at its distance and blends the air over the HDR image. It
  reads the depth of the solid world: water and glass write none, which is
  why the low air stops at the sea's surface.

**Particle detail** (`particleDetail`) draws flames, lava sparks, soul fire,
end rods, portal and enchanting particles, firework sparks, sculk, electric
sparks and other glowing particles brighter than display white, by a fraction
of their light, so Bloom catches them. Particles that aren't full bright take
the sun's shadow and, with Coloured Light, the light's colour, as mobs do.
Soft particles (smoke, clouds, gas, flashes) fade over 0.3 blocks where they
meet the opaque world behind them. The smaller they are the less they fade,
down to none for the wisps off a torch or a furnace's front. Particles take
dynamic lights whatever this setting.

### Surfaces, round 2

Surface Detail draws all of this, with no new setting. Off draws exactly
what it drew before.

**Relief.** Medium reads a texel's height and its four neighbours'. A
texel lower than those round it is a crevice and darker, one higher a
little brighter, so stone, bark and planks keep their relief at noon when
the sun gives them no slope to light. High sinks the art into whole faces
of full blocks: the eye's ray walks the texel grid a cell at a time, so a
dark texel is a floor up to a texel deep and a light one stands up with
sides of its own. A floor the sun can't reach past a raised texel, up to
three texels toward it, is in shade. The ray reads the layer the face
already draws, so atlas layers, variants and connected faces work, and
nothing changes the depth written. The relief flattens out before a texel
is smaller than about two pixels and at a grazing angle, and water and
snow fill it. Leaves, plants and a model's faces keep Medium's relief.

**Rain and snow by biome.** `render/surface.rs` sends the shaders a grid of
5 by 5 cells of 32 blocks round the eye, lined up with the world. Each cell
takes the snow line most of five columns in it give (`World::snow_line_at`):
no weather in a dry biome such as desert, savanna or badlands, snow
everywhere in a frozen one, or the height at which snow takes over from
rain, in steps of 4 blocks. The shaders blend between cells. `Weathering`
follows Java's rain level: open ground wets in about 6 seconds and dries in
45, and snow settles in 40 and melts in 60. Both stand still while the
game's ticks are frozen, as the weather does. Where it snows, open ground
whitens texel by texel, its lowest texels first, on a pattern counted in
world texels, and reflects and shines no more. It stays a dusting: at its
deepest a seventh of the texels show through. It is only a picture: no snow
layer is placed, and the snow melts when the weather clears, where Java's
stays.

**Materials beyond blocks.** Mobs, players, armour, held things and block
models get wet in the rain where they see the sky: up to a quarter darker,
with a sharp sheen. Iron, gold, diamond, netherite, copper and turtle armour
shine as their metal or shell (chainmail as iron, trims a little), and so do
the iron golem and an unweathered copper golem. Other mobs, leather and held
things only get wet. Block models shine by their block's family. Each texel
leans its own way a little, so a glint lights texels rather than sliding
across a box. Clear ice in the translucent pass mirrors the sky and catches
the sun, the moon and lamps. Slime, flames and beams don't change.

**Highlights.** After dark the moon gives highlights in its own pale blue.
Lamps give them too: on terrain from the side of the face where block
light grows (`lamp_side` in the vertex shader, kept in an untinted quad's
`tint.xyz`), on mobs and models from above. With Coloured Light on they
take the lamp's colour.

**Fixes.** Leaves behind a thin wall no longer glow: they ask whether the
sun reaches the point just past their own cube instead of one 2.4 blocks
on. Lit redstone ore draws the unlit ore's art, so it glows when Coloured
Light's volume says its cell gives light, with Bloom on. Without Coloured
Light it doesn't glow. The lit furnace, smoker, blast furnace, campfires,
candles and redstone torch already did, and `post::bloom`'s test
`the_named_lamps_glow` keeps them glowing.

Texture reads a pixel, up close, on terrain:

| Level | Reads |
|---|---|
| Medium | 5 for relief (4 before) |
| High, whole faces | up to 15: the layer's mean, up to 6 on the ray, 4 for the slope, up to 3 toward the sun and the texel the ray lands on |
| High, other faces | 8, as before |

Lamp highlights with Coloured Light on add a read of its volume where
block light reaches, and clear ice adds a `sunlight` lookup. Mobs and models
add no texture reads: they reuse the shadow and hue their lighting looked up.

Known limits:

- The 32-block cells blur a biome's edge over a cell's width, and a patch
  of biome smaller than about half a cell takes its neighbours' weather.
- The 5 × 5 grid reaches 48 to 80 blocks from the eye each way, by where
  the eye stands in its cell. Past that the outer cells stand for
  everything farther, so a biome edge that far off can move by a cell when
  the eye crosses a cell's edge.
- How wet and how white are one amount for the whole view, eased over
  time, not per place.
- Lamp highlights on terrain take one direction a quad, so a lamp in the
  middle of a long merged face lights it from straight out.
- The vines on the iron golem shine as its iron does.

### Contact and coloured shadows

Both need Sun Shadows, since the sun maps decide which light comes straight
from the sun; with them off, or where the maps don't reach, neither draws.
Neither darkens what the maps already shade, and Classic never has them.

**The sun share.** `sunlight` in `sun.wgsl` works out how much of a pixel's
light comes straight from the sun or the moon past the maps' shadow, and
terrain, actors and block models write it into the opaque image's alpha
(`material_alpha`, bits 6 to 9, in sixteenths). Light the pixel gives or
gets itself, emission and dynamic lights, isn't part of it, and held items
write none. `SUN_SHAPE` is that light's colour over its luma, so taking the
whole share away leaves the colour a full shadow would. The stages copy the
colour early to read it ([The frame](#the-frame), step 3).

**Coloured shadows.** `sun.rs` draws a tint map for each view over the
nearest sun map's square, texel for texel, from the light and without depth
(`tint_map.wgsl`): the translucent terrain's faces that are turned to the
light. Its colour multiplies in what each face lets through, and its alpha
keeps the depth of the face nearest the light. Stained glass, stained panes
and tinted glass colour the light by their art, frames and streaks
included, at 16 texels a block. Water, ice, slime, honey and the other
clear blocks colour it by their mean colour, at 40 percent. Lava stops it.
Like the nearest map, it is redrawn only when its grid moves or the
translucent meshes in it change. The stage reads four of its texels a
pixel, filtered, each counting only where the pixel lies past that texel's
clear face, and gives the pixel's sun share that colour. It fades out with
the nearest map, from 25 to 37 blocks. Caustics under water are Water
Detail's.

**Contact shadows.** From each pixel with a sun share and within 36 blocks
(fading from 22), 14 even steps toward the sun or the moon, from 0.04 to
0.6 blocks, through the opaque depth. Where a step lies behind what the
view sees there, by up to 0.4 blocks, something stands in the light, and
the pixel loses a quarter of its share, all of it by the fourth such step
and less near the end of the march: a thin plant's edge that a step meets
or misses as the camera moves then changes a shadow rather than making it,
which keeps the shadows from shimmering. This adds what
the cached, filtered maps miss: grass and flowers, the foot of a post or a
wall, a mob's feet, plants moving in the wind. On a face of the block grid
the march starts from the middle of the texel and its steps are staggered
by a hash of the texel, so the shadows keep to the 16-texel grid and to the
world. Coloured shadows run first; under stained glass, contact shadows
take away what is left of the share, so the two take the light once.

**Moonlight.** The moon lights by its phase: Java's count from the day
(`day_count` mod 8, 0 full and 4 new) and Java's brightness for each phase
(`MOON_BRIGHTNESS_PER_PHASE`, 1, 0.75, 0.5, 0.25, 0 and back), from 8
percent at a new moon (`moon_light` in `sun.rs`). It scales the moon's
shadows and the moon-facing light in `daylight_tint` (`lightmap.wgsl`, from
`g.extra[EXTRA_SHADOWS].x`). A full moon is as before. Java's light ignores
the phase; this is Enhanced only.

| | Passes | Size | Reads a pixel |
|---|---|---|---|
| Early colour copy | 1 copy | The view, half floats | |
| Coloured shadows | The tint map, when it changes, then 1 | The nearest map's tile (1280 square on Medium, 1536 on High: 13 or 19 MB a view), then the view | 2, then 4 |
| Contact shadows | 1 | The view | 6, then up to 14, and 4 more under clear blocks |

Both are switches, so Medium and High differ only in the tint map's size,
which follows the nearest map's. Pixels without a share, the sky and those
past the reach stop after two reads.

Limits:

- Contact shadows see only what the view sees: a thing off screen or hidden
  behind another casts none.
- A thing the march passes behind only once or twice, a single blade of
  grass, casts part of a contact shadow.
- The tint map holds one depth a texel, the nearest clear face's. A thing
  between two clear layers takes the colour of both.
- Past the nearest map, clear blocks let the light through plain, as the
  farther maps always have. Translucent items and blocks held or dropped
  don't colour it.

## Where each effect lives

| Effect | Files |
|---|---|
| Sun maps, shafts | `sun.rs`, `sun.wgsl`, `post/shafts.rs`, `shafts.wgsl` |
| Occlusion, bloom, emission, resolve | `post/occlusion.rs`, `post/bloom.rs`, `occlusion.wgsl`, `bloom.wgsl`, `resolve.wgsl`, `glow.wgsl`, `fullscreen.wgsl` |
| Water, lava, the view under water, heat haze | `water.rs`, `water.wgsl`, `waves.wgsl`, `lava.wgsl`, `fs_translucent` in `chunk.wgsl`, `post/haze.rs`, `haze.wgsl`, `haze_rays.wgsl` |
| Sky, clouds, weather, atmosphere | `air.rs`, `sky*.wgsl`, `clouds.*`, `weather.*`, `fog.wgsl` |
| Wind and materials | `surface.wgsl`, `surface_common.wgsl`, `surface.rs`, `surfaces.rs` |
| Coloured light | `hue.rs`, `hue.wgsl` |
| Contact and coloured shadows, moonlight | `post/contact.rs`, `post/tint.rs`, `contact.wgsl`, `tint.wgsl`, `tint_map.wgsl`, `sun.rs`, `sun.wgsl` |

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

A lit item in a hand is a dynamic light
([Dynamic lights](#dynamic-lights-volumetric-fog-and-particles)), which round 1
drew here. Coloured Light still gives the world's own lamps their colour,
the hue that dynamic lights don't change, and with Volumetric Fog on its
worker also keeps the light levels the fog's halos read. `hue.w` and
`grade.yzw` are unused.

## Sun maps and light shafts

The sun casts by day and the moon by night, more gently and less as it
wanes ([moonlight](#contact-and-coloured-shadows)). Nothing is cast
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

The level surfaces of still and flowing water change (`detailed_water`), and
a fall's sides (`falling_water`) and lava (`lava.wgsl`) with them
([Flowing water, lava and heat haze](#flowing-water-lava-and-heat-haze)).
Every other translucent face keeps the older blend. `detailed_water`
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
in `surface_common.wgsl`, for its family (stone, metal, leaf...) and how it
moves. The family reaches the fragment shader in free bits of `variant.w`. The test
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
  fades out before a texel is smaller than a pixel
  ([round 2](#surfaces-round-2) has its texture reads).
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
