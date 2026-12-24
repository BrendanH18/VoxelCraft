# Art and UI guide

[Roadmap scope](roadmap.md#v018-scope-presentation-and-performance) · [Visual review](verification/2026-11-05-graphics-ui-review.md) · [Comparison scenes](development.md#comparison-scenes) · [Documentation index](README.md)

The style contract for v0.18's visual work (written 2026-11-23, v0.18
track 0). It records decisions and rules you can measure in a capture or
in code. It doesn't describe what is already built: where today's code
differs, the **Now** notes say so and name the track that changes it.

Values marked **tunable (track N)** are starting targets that the
typography (1), shared UI (2) or material (3) track may change after
comparing captures. A track that changes one updates this page in the same
work. Everything else here is a decision. Changing one needs a reason
recorded in that track's verification record.

Java numbers below are Java 26.3's layout (GUI sprite sizes, offsets and
colours). Read them from the selected client for behaviour and numbers
only. No Mojang texture, sprite or font is copied or traced. A track that
depends on an exact Java value checks it against a fixture it extracts
([fidelity rule](../AGENTS.md#engineering-and-acceptance)).

## Checking your work

- Capture the [comparison scenes](development.md#comparison-scenes) before
  and after a change with `scripts/boat-capture.sh --scene <name or group>`,
  and compare the PNGs under `target/captures/<commit>/`.
- Software captures show appearance only. Their frame rate means nothing,
  and the FPS counter that shows in UI scenes is not a measurement.
- Sample colours from the PNGs. Lighting, conversion and blending can
  change what reaches the screen.

## Colour pipeline

The [renderer](../src/render/presentation.rs) prefers an 8-bit sRGB
surface. On a linear RGBA or BGRA surface it renders into an sRGB
image and encodes once at presentation. The block and item colour
arrays use `Rgba8UnormSrgb`. The world shaders receive linear samples
and apply lighting, tints and fog. UI blending has a separate path.

**Decision:** write every UI and HUD colour as an sRGB byte value (a hex
such as `#C6C6C6`, the number you would see in a capture). Until v1.0
R17b one shared helper converted it to linear before it became a vertex
colour; the UI now works in sRGB values (below). Texture art is already
authored in sRGB bytes and needs no change.

Use `render::ui::rgb(0xC6C6C6)` for a flat colour or texture tint.
Since R17b, [`Ui::quad`](../src/render/ui.rs#L170) keeps its sRGB
components in the vertex. [`overlay.wgsl`](../src/render/shaders/overlay.wgsl#L154)
handles texture conversion and the fallback described below. The table
compares today's values with the earlier error fixed in v0.18 track 1,
when the game treated sRGB numbers as linear light.

| Constant | Written | Showed before (sRGB) | Shows now | Java's counterpart |
|---|---|---|---|---|
| Inventory panel `[0.78; 3]` | 199 | 229 (`#E5E5E5`) | 199 | `#C6C6C6` (198) |
| Panel title text `[0.25; 3]` | 64 | 137 (`#898989`) | 64 | `#404040` (64) |
| Button `BUTTON` | 107 | 173 (`#ADADAD`) | `#6F6F6F` (track 2's token) | the button sprite's `#6F6F6F` |
| Disabled `DISABLED` | 51 | 124 (`#7C7C7C`) | `#2C2C2C` (track 2's token) | the disabled sprite's `#2C2C2C` |
| Panel shadow edge `[0.33; 3]` | 84 | 155 (`#9B9B9B`) | 84 | `#555555` (85) |

The [typography record](verification/2026-11-23-v0.18-typography.md)
has the before and after samples.

**v1.0 R17b: the UI blends sRGB values.** Java's GUI blends the
framebuffer's sRGB values; until R17b the UI blended linear light on the
sRGB surface, and `style::veil` raised the alpha to imitate Java (exact
only for black). Now the UI, and the menu blur under it, draw through a
non-sRGB view of the frame (and of the blur's targets), and the UI shader
(`SRGB_UI` in [`overlay.wgsl`](../src/render/shaders/overlay.wgsl)) works in
sRGB values: vertex colours are the sRGB values given, textures are
re-encoded to their sRGB bytes before a tint multiplies them, and the
GPU's blend gives Java's `src * a + dst * (1 - a)` on the bytes. `Ui` no
longer converts anything, `style::veil` and `render::ui::shade` take
Java's alpha as it is, and gradients shade between sRGB values as Java's
do. An adapter that can't view the frame in another format (no
`SURFACE_VIEW_FORMATS`) falls back to the sRGB view, where the shader
imitates Java's blend as `veil` used to (alpha raised, colour matched over
mid grey). The [R17b
record](verification/2026-11-29-v1.0-r2-r17b-options-screens.md) has the
measurement.

**Track 2 (shared UI):** the guide's tokens live in
[`gui/style.rs`](../src/app/gui/style.rs) as sRGB `0xRRGGBB` values.
`style::srgb` passes them through to the UI, including gradients. Panels,
slots, buttons, sliders, tooltips, progress icons, the hotbar, experience
bar and effect backgrounds, the anvil's name box and the creative and
recipe book panels use it, so they already show the table's Java values.
Translucent fills use `style::veil`, Java's `0xAARRGGBB` as it is (until
v1.0 R17b it raised the alpha to imitate Java's sRGB blend; see above).
Text colours outside these components
(F3, chat, captions, menus' grey labels) are the typography track's.

## Pixel grid

- Block and item textures are 16 × 16 texels. No track adds a higher
  resolution. Mipmaps (5 levels, 16 to 1) stay. The Mipmap Levels option
  (Java's, 0 to 4, default 4) limits how far down the block sampler may go;
  every level stays uploaded.
- One UI pixel is `GUI scale` physical pixels: Java's rule, already in
  `Ui::gui_scale` (Auto is the largest scale that leaves 320 × 240 UI
  pixels: 4 at 1920 × 1080, 3 at 1280 × 720).
- Every UI rectangle, glyph, icon and text position is a whole number of
  UI pixels. `Ui::ndc` rounds to physical pixels, but a half-pixel origin
  still rounds unevenly at odd scales, so layout code uses whole numbers
  (`floor` when centring).
- Icons draw at their native size or a whole multiple of it: items and
  blocks 16 UI pixels, HUD icons (hearts, hunger, armour, bubbles) 9 UI
  pixels, status effect icons 18. Never scale art by a fraction.
- Text is 1× in the UI. Titles that need emphasis use colour or position
  first. `text_scaled` exists for the title screen's version and splash
  only, at whole factors.

## Palette and contrast

Luminance below is relative luminance (WCAG) of sRGB values from captures.

**UI text** (decision):

- Ordinary labels and values reach a contrast ratio of at least 4.5:1
  against what is directly behind them, including the drop shadow's
  backing. Large titles (2× and over) need 3:1.
- Disabled text stays readable (at least 2.5:1) but sits visibly below
  enabled text: at least 1.5 times less contrast than the same label
  enabled.
- Text on world views (HUD, chat, subtitles, F3) has a backing panel or
  shadow. Text-background opacity follows the Text Background Opacity
  option once it exists (UX-03f).

**UI palette** (Java's values, **tunable (track 2)** only to fix contrast):

| Role | sRGB |
|---|---|
| Container panel fill | `#C6C6C6` |
| Panel highlight edge (top, left) | `#FFFFFF` |
| Panel shadow edge (bottom, right) | `#555555` |
| Panel outline | `#000000` |
| Slot fill | `#8B8B8B` |
| Slot inner shadow (top, left) | `#373737` |
| Slot inner highlight (bottom, right) | `#FFFFFF` |
| Title text on a panel | `#404040`, no shadow |
| Button and widget text | `#FFFFFF` with shadow |
| Disabled widget text | `#A0A0A0` with shadow |
| Hovered slot overlay | white at 50 % alpha over the 16 × 16 item area |
| Screen dimming behind a menu in a world | `#101010` from 75 % alpha at the top to 82 % at the bottom |
| Scrolling list backing | none: the menu backdrop is dark enough for text (until 2026-12-16, Java's black at 112/255 across the window) |

**Block materials** (**tunable (track 3)**, checked per tile and in the
`block-palette`, `material-families`, `grass-hillside`, `forest`,
`cave-ceiling` and `stone-ore-wall` scenes).
"Within ±N %" compares each texel's relative luminance with the tile's mean.
The `material` texture tests (`src/render/material_textures.rs`) check
every rule below:

- Natural stone: mean relative luminance 0.17–0.24. 90 % of texels lie
  within ±25 % of the tile mean. Ores keep the stone's background exactly,
  with their mineral clusters the only change. (Stone measures 0.204.)
- Grass and leaves: at the plains tint, grass tops have HSV saturation of
  at most 0.55 and leaves are 10–25 % darker than grass tops. Biome tints
  stay distinct (the review found too many strong greens). (Oak leaves measure
  23 % darker than grass.) Leaves cut out 8–15 % of their texels.
- Dirt and sand: lower texel contrast than stone (90 % within ±18 % of the
  mean), so walls of stone read rougher than the ground. Gravel's pebbles
  need their dark gaps, so it has its own band: 75 % within ±25 %
  (changed in track 3's second round; ±18 % left it flat).
- No pattern at a distance: in natural stone, ground, grass, sandstone
  tops, calcite, blackstone, mud and terracotta, every 4 × 4 block's mean
  luminance is within 8 % of the tile's.
  A tile with a light half and a dark half, or accents lined up along a
  row, repeats into bands and diagonals across a wall (the first round's
  cave ceiling showed it). The generator evens each tile out after drawing
  it (`balance`).
- Every tile keeps its family recognisable from 8 blocks away at 1080p:
  the 2 × 2 mip level must still separate stone, cobblestone, andesite,
  dirt and gravel by mean colour (no two within 4 % luminance and the same
  hue; greys count as the same hue).

## Natural and manufactured patterns

Natural materials (stone, ores, dirt, sand, gravel, leaves, bark, terrain
of the Nether and End):

- Irregular clusters of 2–5 texels. No straight run of one colour longer
  than 4 texels in a row or column, except deliberate strata (deepslate,
  sandstone layers, which run horizontally).
- No frame, inset, bevel or darker border at the tile edge. The review
  found plain stone reading as repeating inset panels. A 3 × 3 repeat of
  the tile should show no grid. Clusters are placed on a stratified grid
  (each in its own 4 × 4 cell, taken in a shuffled order), so they never
  clump into a repeating glyph or line up from tile to tile.
- Tileable in both directions. Logs tile vertically. Leaves keep their
  cut-out holes (8–15 % transparent texels).

Java turns or mirrors some natural blocks at random by position (v1.0
final track F3, [record](verification/2026-11-28-v1.0-final-f3-visuals.md)):
grass, dirt, sand, red sand, mycelium, podzol, rooted dirt and concrete
powder show their tops and bottoms turned 0, 90, 180 or 270 degrees;
stone, bedrock, sculk and deepslate are mirrored and their tops turned a
half turn; netherrack every face any way. Their tiles are seen in every
such orientation side by side, so they must read as the same material
turned: no up direction in their clusters, and a cluster's top-left light
reads as a small speck, not a lit side. Gravel has one model in Java 26.3
and isn't turned.

Fire has two textures, as Java's `fire_0` and `fire_1` (v1.0 final track
F3): the first is broad tongues in pairs of columns that sway with the
rows; the second, narrower one-column tongues leaning the other way that
reach higher, with more embers breaking off the upper half. Both run seven
frames at ten a second from a solid hot base, in the same heat ramp (red
at the tips to pale yellow at the root; soul fire's cyan to pale blue).

Manufactured materials (planks, bricks, cut and polished stone, metal,
glass, workstations):

- Straight edges on the 16-texel grid: planks in 4-texel boards, bricks in
  4-texel courses with a 1-texel mortar line, tiles at 8 or 16.
- Light from the top left: 1-texel highlights on the top and left edges of
  each board, brick or tile, and shade on the bottom and right. The UI
  bevels use the same direction.
- Joints and seams are at most 1 texel wide.

## Typography

Targets for the typography track (1); the metrics are Java's.

| Metric | Target |
|---|---|
| Line height | 9 UI pixels (8-pixel glyph cell plus 1) |
| Cap height and baseline | 7 pixels; baseline under row 7 of the cell |
| x-height | 5 pixels, **tunable (track 1)** |
| Descenders | 1 pixel below the baseline (g, j, p, q, y), inside the 9-pixel line |
| Advance | glyph ink width plus 1 pixel |
| Space | 4 pixels |
| Shadow | offset (1, 1), the text colour at 25 % brightness |
| Characters | ASCII plus Latin-1 and Latin Extended-A in user text: world names, signs, name tags, book text. No `?` substitution for those |

**Done (v0.18 track 1):** VoxelCraft's own pixel font
([`assets/font/glyphs.txt`](../assets/font/glyphs.txt), read by
[`src/font.rs`](../src/font.rs)) covers ASCII, Latin-1 and Latin
Extended-A with these metrics, accents composed from shared marks. Each
character's advance equals Java 26.3's (checked against
`tests/fixtures/java/26.3/font_metrics.json`), so Java's layouts and line
limits fit the same text. x-height is 5. Anything else draws as a 5 × 7
box and can't be typed. Every measurement goes through the font:
`font::width` is Java's `Font.width` (the advances, trailing gap
included) for limits such as a sign's 90 pixels, and `Ui::text_width`
(`font::ink_width`) is the ink for centring and boxes. Sign text from the
old font still shows whole (see the record). `font::VERSION` changes
whenever a glyph does, for caches of laid-out text.

## Spacing and layout

Java's GUI layout in UI pixels, already used by the
[menu toolkit](../src/app/gui/mod.rs) for menus:

- Buttons are 20 tall: 200 wide in single columns, 150 to 190 wide in
  two-column option lists 10 apart, on 24-pixel rows (25 in option lists).
- Screens have a 33-pixel header with the title centred 15 pixels down and
  a 33-pixel footer holding Done.
- Containers are 176 pixels wide. Slots are on an 18-pixel pitch (a
  16-pixel item area with a 1-pixel frame). The grid starts 8 pixels from
  the panel's left edge. The title is at (8, 6), and the player inventory's
  label sits 11 pixels above its first row. The hotbar row is 4 pixels below
  the main inventory.
- Between unrelated groups inside a panel (crafting grid and armour, input
  and output), leave at least one slot pitch or a drawn divider. Don't pad
  with empty grey.

Container panels are 9 × 18 + 14 = 176 wide with slots 7 pixels in and 18
apart, matching. Since Track 2 the panel is Java's: a black outline with
stepped corners, 2-pixel white and `#555555` bevels and the `#C6C6C6` fill
(`style::panel`); crafting and furnace results sit in a 26 × 26 frame
(`style::big_slot`), and the anvil's slots moved down to Java's row (46) under
its name box.

## Components and states

Every interactive element has these states. Each differs from the normal
state by more than colour alone (scope item 8):

| State | Rule |
|---|---|
| Normal | Panel or button sprite (a black outline, `#6F6F6F` fill, `#AAAAAA` top-left light and a 2-pixel `#565656` shade), white text with shadow |
| Hovered or focused (mouse, keyboard or controller) | A 1-pixel white outline around the widget (Java's button sprite: `#757575` fill, `#AFAFAF` light, `#5C5C5C` shade), or the 50 % white overlay in a slot. Keyboard and controller focus look the same as hover |
| Selected (current hotbar slot, chosen tab, toggled option) | A 24 × 24 hotbar frame, or a raised tab joined to its panel, or "ON" in the label. Never colour only |
| Pressed or active | As hovered, for the frame while held |
| Disabled | Darker sprite (flat `#2C2C2C`, no bevel) with `#A0A0A0` text. It takes no focus with the mouse or keyboard; the controller can't land on it either (Java's controller support has no such screens to follow) |
| Error or warning | Red (`#FF5555`) text or a red-tinted 1-pixel outline, with the message in words |

Slots draw their frame even when empty. Equipment slots show an outline
silhouette of the expected piece at 50 % alpha when empty; a mount
screen's saddle, horse armor and llama carpet slots draw Java's
`container/slot/*` sprites instead, as pale original pixel art
(v1.12 Track 4, `content::mount_slots`). Tooltips are a
dark panel (`#100010` at 94 % alpha) with a 1-pixel purple-to-dark
gradient border and 3 pixels of padding, the item name first in its rarity
colour. **Tunable (track 2):** the tooltip colours, if Java 26.3's
sprites differ.

### Menus

Menus don't copy Java's grey button sprites. The owner asked for lighter,
cleaner menus on 2026-12-16, so the title, pause, options, world and server
screens use the plainer widgets below. Java's labels, option order, screens
and keyboard, mouse and controller navigation stay. Container and
workstation screens keep the Java look in the table above.

| Part | Rule |
|---|---|
| Button (`style::menu_button`) | Flat `#3A3F47` with its corner pixels cut, a 1-pixel `#59606B` light along the top and a `#23272D` shade along the bottom. Hovered or focused: `#4C535E` and a white outline. Disabled: flat `#25282D`, no edges |
| Main button (`Widget::primary`) | The same in green (`#3F7D37`), for the one button a screen is for: Singleplayer, Play Selected World, Create New World, Back to Game, Join Server, Start LAN World. At most one a screen |
| Option (`Role::Option`) | The label `name: value` in two parts, the name in `#C9CED4` on the left and the value in white on the right. `ON` is `#9BE08A` and `OFF` is `#A6ADB5`. Where both don't fit, the whole label is centred and scrolls as Java's does |
| Slider (`style::menu_slider`) | The option's text above a 2-pixel line with a knob on it, so the knob never covers the label. The part before the knob is green |
| Section heading (`OptionList::heading`) | `#A6ADB5` text on the left with a thin line to the right edge |
| List row (`style::row`) | White at 7 % under the mouse. Selected: white at 14 % with an outline, which is white while the row has focus |
| Tabs (`gui::draw_tab`) | Plain text on a dark strip, the selected one lighter with a green underline |
| Scroll bar (`style::scroll_bar`) | A 4-pixel thumb on a faint track. It can be dragged, and a click beside the thumb brings it there |
| Text field | `#14161A` with a `#59606B` outline, white when focused. The hint shows until something is typed |

A list a screen names an `entry_row` for (the flat layers, the flat presets and
the biomes) is one stop of the Tab key, entered as Java's lists are: at its
selected row, or without one at the end the focus comes from. The arrows and
the D-pad move in it.

Option lists are 310 pixels wide in a small window, as in Java, and grow to
390 where there is room, so that fewer labels have to scroll.

## Progress and status icons

Pixel-art sprites, never flat rectangles. Each fills in whole UI pixels:

| Icon | Size | Fill |
|---|---|---|
| Furnace burn time (flame) | 14 × 14 | Shrinks from the top; 13 pixels of range |
| Furnace cooking progress (arrow) | 24 × 16 | Grows left to right; 24 pixels of range |
| Brewing time (arrow) / blaze fuel bar | 9 × 28 / 18 × 4 | Downwards / left to right |
| Experience bar | 182 × 5 | Left to right, level number centred above |
| Hearts, hunger, armour, air | 9 × 9 on an 8-pixel pitch | Half icons for odd values |
| Status effect | 18 × 18 icon on a 24 × 24 or 120 × 32 background | Blinks in the last 10 seconds |

Each sprite has a 1-pixel dark outline or an empty-state sprite behind the
fill, so progress reads against both the light panel and the world.
Track 2 draws them as original pixel art in `gui/style.rs`: the 14 × 14
flame (`style::flame`, Java's `ceil(left * 13) + 1` rows), the 24 × 16
arrow (`style::arrow`, 16 × 13 in the survival inventory), the brewing
stand's 9 × 28 arrow and 18 × 4 fuel gauge, the anvil's plus and the
error cross, the 182 × 5 experience bar in Java's greens with its dark
trough, and the 24 × 24 and 120 × 32 effect backgrounds (dark fill in a
grey frame with stepped corners, cyan for ambient effects). Each empty
sprite is drawn in `#8B8B8B` behind its fill. Hearts, hunger, armour and air
keep their existing textures.

## Backgrounds and blur

Behind screens, Java has three backdrops. The first and last are matched
(`style::backdrop`, colours from the
[UI fixture](../tests/fixtures/java/26.3/ui_screens.json)):

- Container and workstation screens (`isInGameUi`): the `#101010`
  gradient from 75 % to 82 % alpha, no blur.
- Other menus over a world (pause, Options, LAN, books, signs, error
  notices): the world and HUD blurred by Menu Background Blur (0 to 10,
  default 5; the renderer's `blur` pass, Java's three box blur pairs), then
  one even `#0E1013` at 60 % (`style::MENU_VEIL`). Java's is black at 25 %
  with a darker band across the window behind lists; VoxelCraft has no band
  since 2026-12-16 ([menus](#menus)).
- The death screen and its quit confirmation: `#500000` at 38 % to
  `#803030` at 63 %, no blur.

Menus over the title [draw the panorama](../src/render/mod.rs#L1498)
into the same blur targets, then draw the sharp interface above it.

## Windows, foliage and characters

Use [coverage](../src/mesh/material.rs) independently of the face
orientation. Clear panes need holes in the centre, including where two
panes meet. Stained panes keep their partial alpha in the world, in
either hand and in the inventory portrait. Inspect the striped wall in
`window-materials` from both sides. Pack models can supply their own
alpha and rotation.

The [mip generator](../src/render/material_mips.rs) weights colour by
alpha in linear light at transparent edges. For a binary cutout, the
lower levels aim for the base tile's covered fraction to the nearest
texel. The built-in glass frame has its own tie breaking. Test a distant
leaf canopy as well as a single window. Water and tinted glass retain
continuous alpha. Keep packed data, such as the fire height field,
out of colour filtering.

[Edge Smoothing](../src/render/shaders/edges.wgsl) in Enhanced uses depth
to distinguish a diagonal silhouette from the pixel art on a flat face.
It starts off. The filter reads the world alone. Keep held objects, text
and interface icons at native resolution. Transparent faces that leave
depth untouched cannot reliably supply their own outlines.

The [village pass](../src/render/village_art.rs) adds bark, knots,
board ends, turf and chips to the original base tiles. Check repetition
and the silhouette at a distance before adding more local contrast.
For a coat or piece of clothing, inspect the posed subject first, then
the [atlas](../src/entity/model/skins.rs). The new farm and night
families use original pixels. The [sheet list](../tests/fixtures/java/26.4/actor_sheets.txt)
records the pack paths and canvas sizes from the reference. Undercoat
dye is a layer mask so that hooves, skin and eyes retain their colours.

The [inventory portrait](../src/render/portrait.rs) shares the player's
pose and equipment geometry. Its transparent target holds premultiplied
colour. The UI shader recovers straight colour before applying the UI
blend. Inspect the portrait beside the open recipe book at both Auto
and scale 2. The optional Queue Notices setting reserves space for the
panel when admitting a new notice. Existing notices finish on their
usual timers. See the [comparison record](verification/2026-12-13-graphics-overhaul.md).

## Where the code is

- UI geometry, font and icon drawing: [`src/render/ui.rs`](../src/render/ui.rs).
- Menu toolkit and its layout constants: [`src/app/gui/`](../src/app/gui/mod.rs).
- HUD, inventory and workstation drawing: [`src/app/hud.rs`](../src/app/hud.rs).
- UI shader: [`src/render/shaders/overlay.wgsl`](../src/render/shaders/overlay.wgsl).
- Procedural block textures: [`src/render/textures.rs`](../src/render/textures.rs)
  and the `src/render/*_textures.rs` generators, plus the authored
  [stone asset](../assets/textures/stone.source.json) ([asset formats](../assets/README.md)).
  The common natural materials, ores and woods are in
  [`material_textures.rs`](../src/render/material_textures.rs) (v0.18 track 3):
  palettes, soft base patches, stratified clusters lit from the top left,
  a pass that breaks straight runs and one that evens out 4 × 4 blocks.
  Masonry (`masonry_grid`: running bond, one-texel joints along each
  block's bottom and right, lit top and left) and carved faces (`carve`:
  the groove dark, its lower and right walls lit) follow the manufactured
  rules above. Metal blocks (copper, iron, gold, netherite) are plates in
  the same masonry; copper's patina spreads in the same blotches over every
  face of one oxidation stage. Fire's second texture is
  [`fire_1_textures.rs`](../src/render/fire_1_textures.rs) (packed one
  frame a colour channel; the shaders colour it).
