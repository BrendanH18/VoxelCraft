# Enhanced graphics

20 December 2026 UTC · Changes against VoxelCraft 1.12.0 at `77b39b0ac04a`

[Design](../graphics.md) · [The frame](#the-hdr-frame) · [Effects](#the-effects) · [Classic](#classic-is-unchanged) · [Evidence and limits](#evidence-and-limits)

Enhanced graphics draws the world in HDR and adds eight effects, each with
its own button in Video Settings. Classic draws what it drew before. World
light, saves, IDs, the simulation and the network protocol are unchanged.

## The HDR frame

Each Enhanced view is drawn into an `Rgba16Float` image, and resolved into
the frame before the interface ([pass order](../graphics.md#the-frame)). The
resolve returns any colour the display can show as it came in. Only light
above display white is compressed. With every effect off, `river-bend` is
within rounding of the old frame apart from the sky, which the first version
of the resolve dimmed and the released one leaves alone.

An adapter with fewer than 19 sampled textures per fragment stage, or without
a filterable and blendable `Rgba16Float`, keeps the old Enhanced frame. The
effect buttons then read Unavailable. The window test covers that device.

## The effects

### Sun shadows and light shafts

Sun shadows reach about 200 blocks on Medium and 290 on High at the default
render distance. They faded out by 37 before. Clear nights have softer, cooler
moon shadows, which don't follow the moon's phase. Light shafts show where
light passes beside shade, as through the gaps in `slatted-barn`, and need Sun
Shadows on. Beams under water and by moonlight are faint.

### Detailed Sky

The sky, the fog and everything distant take their colour from one function,
so the horizon has no seam. It adds a brighter sun, a moon with its seas,
coloured stars, a Milky Way, dawn mist, lit clouds, new rain and snow, lava
light in the Nether's fog and a nebula in the End. It is off in water, lava
and powder snow, and fades under Blindness, Darkness and in the void.

With the setting off or in Classic, 22 captures were compared with the old
commit. Those that hold still differ by at most 22 of 230,400 pixels. The
others, such as the Nether and the End, also vary between runs of the old
commit, so they can't show a small change.

### Coloured Light

Each lamp's colour spreads through the blocks by the light engine's rules, so
`lamp-rooms` keeps a soul lantern and a lantern apart up to the wall between
them. The world's light levels decide the brightness as before. A lit item in
the hand lights the way. Its light is only drawn: mobs, crops and other
players don't see it, and walls don't stop it. Past 27 to 36 blocks the colour
gives way to Java's.

### Water Detail

Still water bends the view of what lies under it, darkens with depth in the
biome's colour and has moving waves, sun and moon glints, foam, caustics and
rain rings (`clear-pool`, `river-bend`). From below, the sky sits in a round
window.

Stained glass and ice under still water aren't bent and lose some colour. Deep
landmarks such as an ocean monument are mostly hidden from above. The far sea
is a slightly darker, flat band. An eye under water sees no caustics.

### Bloom and Ambient Occlusion

Lamps, lava, fire, portals and a mob's glowing eyes shine brighter than white
and spread a soft glow, as the sun does. Pale blocks in full sun don't glow.
Occlusion adds a shade where things meet, up to 1.3 blocks, and counts less
between whole blocks, whose corners the mesher shades already. Neither touches
the interface.

### Waving Plants and Surface Detail

Grass, flowers, crops, vines and leaves move in gusts that cross the land, and
rain strengthens them. Water plants drift. Plants are still indoors, in caves,
in the Nether and in the End. Leaf cubes are merged into larger faces, so
their movement is linear along every edge, and a test keeps any gap under a
hundredth of a texel. Shadows don't move with the plants.

Surface Detail lights each texel by the texture's own relief and gives metal,
gems, ice and polished stone their own highlights. High also lets raised
texels shade their neighbours. Rain darkens open ground and leaves puddles on
stone and soil (`wet-street`), which mirror the sky and nearby lamps but not
the blocks around them. Low sun shines through leaves.

Relief is subtle at noon. Rain wets deserts too, because wetness follows the
weather and not the biome. Leaves can glow behind a thin wall. Mobs, block
models and clear ice don't get wet or shine.

## Classic is unchanged

Fourteen scenes were captured in Classic at 1280 × 720 with software Vulkan on
Boat, from the old commit and from the finished code.

- `clear-pool`, `portrait-survival`, `river-bend` and `window-materials` are
  identical. `clear-pool` has a floor under its sand for this, since falling
  sand is caught at a different moment in each capture.
- `cave-ceiling-night` and `timber-roof` differ by at most 1 level in 255, as
  two captures of the old commit do. `lamp-hall` differs by up to 2 in six
  captures of each build, which is also what the old commit's own captures
  differ by: the light of lamps flickers at random.
- `dusk`, `end`, `mobs-still-farm`, `nether-overlook`, `night`, `rain` and
  `underwater-ocean` have moving mobs, weather, particles or End effects, and
  differ between captures of the same build. They can't show a small change.
  `underwater-ocean` also brightens with the time spent under water, and
  captures that took equally long match.

## Evidence and limits

### GPU time

Mean GPU milliseconds a frame at 1920 × 1080 and render distance 8, on an
NVIDIA RTX A4000 (driver 595.112.13, Vulkan), eight seconds a run. Old is
`77b39b0a`, Off is Enhanced with every effect off, and Medium is the default.
The `survival` row is the mean of three rounds, and the others are one run.

| Scene | Old | Off | Medium | High |
|---|---:|---:|---:|---:|
| survival | 1.31 | 1.72 | 3.30 | 3.66 |
| building | 1.58 | 2.01 | 3.81 | 4.15 |
| weather | 1.66 | 1.91 | 3.63 | 3.81 |
| streaming | 1.48 | 1.93 | 3.71 | 3.99 |
| nether | 0.43 | 0.49 | 1.12 | 1.31 |

Off still has the longer sun shadows, which probably make up most of its extra
cost: in the Nether, which has no sun, it adds only 0.06 ms. Each effect alone
adds this much to Off's 1.72 ms in `survival`:

| Effect | Medium or On | High |
|---|---:|---:|
| Surface Detail | 0.57 | 0.57 |
| Light Shafts | 0.35 | 0.52 |
| Ambient Occlusion | 0.27 | 0.33 |
| Detailed Sky | 0.21 | |
| Water Detail | 0.12 | 0.23 |
| Bloom | 0.19 | 0.14 |
| Waving Plants | 0.08 | |
| Coloured Light | under 0.1 | |

Three rounds of the same setting differ by up to 0.1 ms, so smaller gaps mean
nothing. Enhanced holds about 225 MiB of GPU memory in `survival` against 133
before.

`survival` runs warmed up for four seconds and lasted eight, shorter than the
benchmark's protocol, so they compare settings and don't replace a full run.
The `entities` scene was left out because its mob count drifted. The card is
faster than integrated graphics, which hasn't been measured.

### Pictures

Captures of the finished code on software Vulkan cover caves, lamps, water,
rain, the Nether and a village. One capture with three split-screen views has
its own light, sky and water in each. A redstone lamp, a copper bulb, a jack
o'lantern, a charged respawn anchor and an End portal glow.

The camera was moved by a fraction of a pixel twice in `village-paddock`,
`river-bend`, `slatted-barn` and `wet-street`. The picture changed about as
much with the effects on as off, or less, so they add no shimmer there. Moving
water, wind and rain were held at one moment for this.

Not checked: play in motion on a real display, macOS's Metal and Windows'
DX12 pictures, and a lit furnace's glow.
