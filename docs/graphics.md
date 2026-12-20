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

Sun shadows, water reflections and Edge Smoothing keep their own settings.
`render::quality::Effects` holds the values.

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
3. Copy the depth. **Ambient occlusion** darkens the colour.
4. Copy the colour. The two copies are the *scene images*.
5. Selection, translucent faces, clouds, weather, border, glow outline. These
   bind `Bindings::scene`, so they can read the scene images.
6. **Light shafts** add to the colour.
7. Edge Smoothing, if on.
8. Hands, over a cleared depth.
9. **Bloom** makes its image.
10. **Resolve**: bloom, exposure, the tone curve and dither, into the view's
    rectangle of the 8-bit frame. The interface draws after it and is never graded.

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
`detail`, `stages`, `wind`, `cascades`, `hue` and `grade`. They're all zero in
Classic, in portraits and without device support, so `if g.detail.x > 0.5` is a
complete test. `post::inputs` fills them.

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
