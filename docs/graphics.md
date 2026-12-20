# Enhanced graphics

Video Settings has two Graphics choices. **Classic** draws the picture the
Java comparison is made with and never changes for an effect described here.
**Enhanced** adds light, air, water and materials. Both use the same world,
saves, art and interface.

## Settings

Each effect has its own button under Enhanced and its own key in the settings
file. `--graphics-effects` takes the same keys for one run:

```sh
voxelcraft --graphics-effects high              # everything at its highest
voxelcraft --graphics-effects off,bloom=high    # one effect alone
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
10. **Resolve**: bloom, exposure and the highlights, into the view's rectangle
    of the 8-bit frame. The interface draws after it and is never graded.

Colours are linear, and 1 is the display's white. The resolve leaves anything
up to 1 exactly as the world shaders made it, so block art and the Java
palette keep their values. Anything meant to glow has to exceed 1.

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
| Occlusion, bloom, emission, resolve | `post/occlusion.rs`, `post/bloom.rs`, `occlusion.wgsl`, `bloom.wgsl`, `resolve.wgsl`, `glow.wgsl` |
| Water | `water.rs`, `water.wgsl`, `fs_translucent` in `chunk.wgsl` |
| Sky, clouds, weather, atmosphere | `sky*.wgsl`, `clouds.*`, `weather.*`, `fog.wgsl` |
| Wind and materials | `surface.wgsl` |
| Coloured light | `hue.rs`, `hue.wgsl` |

The terrain, entity and model shaders call `sway`, `surface_detail`,
`emission` and `block_hue`, each only when its setting is on.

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
