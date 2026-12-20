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

## Classic is unchanged

Fourteen scenes were captured in Classic at 1280 × 720, twice from the old
commit and once from the new frame, with software Vulkan on Boat.

- Seven hold still: `cave-ceiling-night`, `clear-pool`, `lamp-hall`,
  `portrait-survival`, `river-bend`, `timber-roof` and `window-materials`.
  New and old differ by at most one level in 255, as two captures of the old
  commit do.
- Seven have moving mobs, weather, particles or End effects: `dusk`, `end`,
  `mobs-still-farm`, `nether-overlook`, `night`, `rain` and
  `underwater-ocean`. New and old differ by about as much as two captures of
  the old commit (in `end`, 1.9% against 2.2% of pixels by more than 8
  levels). These can't show a small change.

## Evidence and limits

The frame alone, with empty effect stages, took 1.46 ms of GPU time against
1.39 ms for the old commit, in the `survival` benchmark at 1920 × 1080 and
render distance 8 on an NVIDIA RTX A4000 (driver 595.91.07, Vulkan, eight
seconds each, one run).
