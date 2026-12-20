# Enhanced graphics

20 December 2026 UTC · Changes against VoxelCraft 1.12.0 at `77b39b0ac04a`

[Design](../graphics.md) · [The frame](#the-hdr-frame) · [Classic](#classic-is-unchanged) · [Evidence and limits](#evidence-and-limits)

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
