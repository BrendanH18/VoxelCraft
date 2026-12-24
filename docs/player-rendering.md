# Player rendering parity notes

The classic model uses Java's 64x64 skin UV layout, 8x8x8 head, 8x12x4
body, 4x12x4 arms and legs, shoulder pivots at +/-5 and leg pivots at
+/-1.9 model pixels. PlayerRenderer's 0.9375 scale is applied after the
1/16 model-pixel conversion. Hat inflation is 0.5 pixels; jacket,
sleeves and trouser overlays use 0.25. The skin is original procedural
pixel art, generated once at renderer creation; no Mojang assets are used.

Walking uses displacement*4 capped at 1 and 0.4 speed smoothing per
20 Hz tick, accumulating the smoothed speed as limbSwing. Arms use
cos(limbSwing*0.6662+[pi,0])*amount and legs use the opposite phases
with amplitude 1.4. The attack torso twist, quartic swing easing and
idle arm wobble follow HumanoidModel/AnimationUtils. Sneaking uses
body pitch 0.5, arm pitch +0.4, and Java's 4.2/3.2/5.2 head/body/arm
pivot drops and 12.2/-4 leg placement. Render geometry uses Y-up,
Z-forward, reversing Java's Y and Z coordinates.

All players share the existing entity vertex batch: host, local controller
peers and CLI agents. Cutout skin and held block/item textures use the
same lighting, fog and red hurt overlay. Animation creates no intermediate
part Vec or texture allocation per frame. The existing app view setup
still allocates its player/view lists.

Known approximations: body yaw follows view yaw with Java-style smoothing
and an 85-degree head limit, rather than LivingEntity's full movement/
attack-dependent body control. Item use raises the right arm. A drawn bow, a crossbow
being loaded and a loaded crossbow use Java's `ArmPose` angles (`Aim` in
`player_model.rs`, from the session's draw ticks; the client model source is not
in the server reference jar, so the constants follow the documented client
behavior). Only the held crossbow was captured in a front-camera screenshot, with
both arms converging in front of the chest; the drawing states are checked by pose
tests only, and other LAN peers do not replicate the draw state. Offhand and
left-handed poses are not represented.
Held shaped blocks use a cube and flat items a thin textured box rather
than the resource-pack display transforms and full silhouette extrusion.
Death time is `Vitals::death_time`, counted from the fatal tick as Java's
`deathTime` is (it used to derive from the last hit, so a fatal hit during an
immunity window started the fall partway in). Sprint-swim, forced crawl (swim hitbox on land), and Java 1.14+ crouch
hitbox/eye height are shared via `entity/player_pose.rs` and drive physics,
camera bob suppression and HumanoidModel-style swimAmount animation. The riding
pose (seated legs, forward-leaning arms) exists; elytra poses remain separate
roadmap work.

Reference client source (decompiled Java; these model/camera constants are
stable across the modern Java humanoid renderer):

- https://raw.githubusercontent.com/mahtomedi/minecraft/main/src/main/java/net/minecraft/client/model/HumanoidModel.java
- https://raw.githubusercontent.com/mahtomedi/minecraft/main/src/main/java/net/minecraft/client/model/PlayerModel.java
- https://raw.githubusercontent.com/mahtomedi/minecraft/main/src/main/java/net/minecraft/client/model/AnimationUtils.java
- https://raw.githubusercontent.com/mahtomedi/minecraft/main/src/main/java/net/minecraft/world/entity/WalkAnimationState.java
- https://raw.githubusercontent.com/mahtomedi/minecraft/main/src/main/java/net/minecraft/client/renderer/entity/player/PlayerRenderer.java
- https://minecraft.wiki/w/Third-person_view (direct retrieval blocked by robots.txt)

## Third-person views

F5 cycles first/back/front. Each Bot stores its own session-only camera
mode; controller X cycles only that Bot's view (X keeps its menu behavior
inside screens). `--camera first|third|front` controls the host at startup.
The host's own model and each follower's own model are drawn in third
person; first-person hands are suppressed. Picking remains at the player's
eye and look direction, independent of the camera. Fog checks camera
fluid occupancy, not the player's displaced eye.

Camera offsets match Camera.setup: four blocks backward from interpolated
eyes, with front yaw +180 degrees and pitch negated. Eight probes start
at every +/-0.1 XYZ corner, ignoring fluids and clipping block shapes.
DDA traversal and fixed-size probe state need no allocations. The camera
also stops at unloaded terrain. A conservative ray-distance bound and
0.0001-block separation supplement Java's Euclidean hit-to-eye distance,
which can otherwise let a corner cross a wall at a shallow angle. Camera
collision uses the engine's existing visual/collision shape definitions;
shape differences from Java remain an engine-wide parity issue.

- https://raw.githubusercontent.com/mahtomedi/minecraft/main/src/main/java/net/minecraft/client/Camera.java

## Walking bob and hurt tilt

Walking bob uses GameRenderer.bobView's phase
`-(walkDist + (walkDist - walkDistO) * partialTick) * pi`, translation
`(sin(phase)*bob*0.5, -abs(cos(phase)*bob), 0)`, Z rotation
`sin(phase)*bob*3` degrees and X rotation
`abs(cos(phase-0.2)*bob)*5` degrees. walkDist advances by horizontal
movement *0.6. Bob strength approaches a target capped at 0.1 with 0.4
smoothing per 20 Hz tick, decaying in flight/air. Java bobs toward
`min(0.1, |deltaMovement|)`, the velocity left after a ground tick's 0.6 x 0.91
friction; the engine's velocity has different physics units, so the target is
the per-tick displacement scaled by that 0.546 (other block frictions, such as
ice, are not distinguished). Swimming suppression is handled by the shared
swimming pose.

Hurt tilt uses a ten-tick interval and `-sin(remaining^4*pi)*14` degrees,
conjugated by the damage-source yaw. Mob, projectile and explosion
knockback supply that yaw for both host and CLI/controller players.
Death roll is `40-8000/(min(deathTicks,20)+200)` degrees. Death ticks have
the Vitals timing approximation described above. Damage tilt strength
uses Java's default 100%; a separate strength slider is not implemented.

Each view supplies the combined hurt/bob matrix before its view rotation.
The hand cancels and reapplies the same matrix around its FOV correction,
so it bobs exactly once in its fixed 70-degree projection at all FOVs.
The hand has swing, equip/dip (Java's item swap scale, including the attack
cooldown) and eating animations. View Bobbing is saved in options,
defaults on, and affects both world and hand; hurt tilt remains when it is
off. The options layout contracts spacing to fit split-screen views.

## Hands in use (v1.14 Track 7)

One record says what either hand is doing: `content::item_use::Using` holds
Java's `ItemUseAnimation`, the hand, the ticks used and the use's length.
The host's session fills it in, and LAN snapshots carry it as `use`, so
your own view and everyone else's draw the same moment. As in Java, the
animation is the stack's: its own `consumable` or `blocks_attacks` before its
item's, so a stick drunk like a potion is held like one. A bow, trident,
crossbow, spyglass, horn, brush or bundle always has its own animation. What
goes by the item stays with it: a bow's and a spyglass's zoom, the scope, a
crossbow's pull, and the models a shield, horn, trident and brush change to.

- **First person** (`render/hand/pose.rs`) follows
  `FirstPersonHandsAndItemsRenderer`: the shield's blocking transform and
  the one that lays anything else that blocks across the view, the bow's and
  crossbow's pull with their shake, the trident's and spear's raise, the
  brush's strokes, eating and drinking. A spyglass hides both hands. An item
  in a hand is no longer mirrored front to back, so tools and rods point the
  way Java's do.
- **Third person** (`entity/player_model.rs`, `entity/spear_pose.rs`)
  follows `HumanoidModel`: the block, bow, crossbow, trident, spyglass,
  horn, brush and spear arm poses, for either hand and any main hand.
- **Field of view** (`camera.rs`, `app/fov.rs`): the speed, bow and
  spyglass modifier eases half way each tick and stops at 1.5, scaled by
  FOV Effects; the result stops at 135 degrees; then water and lava narrow
  it to 6/7 and death narrows it further. Hands keep their own 70 degrees.
- **Over the view** (`app/screen_effects.rs`): the block your eye is in,
  darkened; water and fire, in first person only; then a spyglass's scope,
  a carved pumpkin's face, powder snow's frost, a portal's swirl and
  nausea, under the HUD. The first three stay with the HUD hidden (F1), and
  so do the dark of falling asleep and a controller player's Leave Bed. The
  pumpkin's face is a `camera_overlay`: a stack whose own `equippable` names
  `misc/pumpkinblur` or `misc/nausea` shows it from the slot it is for, and
  a pumpkin whose own names none shows nothing. Java draws any texture
  there; the game has only those two pictures.
- **Whatever saved you** spins up over the view (`app/view.rs`): the stack
  with `death_protection` that was in the hands, a totem of undying or not.
- **Names** (`entity/model/labels.rs`): white over a quarter-black plate,
  and dimly through walls, within 64 blocks; a sneaking player's is dim,
  hidden by walls and gone at 32. F1 hides them, except a team's, which
  follow the team's rule.
- **Glowing** outlines the body alone, as `SubmitNodeCollection` does: not a
  name, a lead, flames, a guardian's beam or a charged creeper's light
  (`EntityMesh::unoutlined_since`).

See [the track record](verification/2026-12-22-v1.14-track-7-hands-view-hud.md).

## Armor

HumanoidArmorLayer draws the same posed boxes one pixel outside the body
for the helmet, chestplate and boots, and half a pixel outside for
leggings. Textures are generated once into the skin array (no Mojang
assets): leather is a grey sheet dyed `#A06540` with an undyed stitch
overlay, and chainmail, iron, gold, diamond and netherite are generic
panel patterns. Chainmail is rolled onto zombies and skeletons; it is not
a player item. Netherite helmets, chestplates, leggings and boots use
the same path. Enchanted pieces add a scrolling glint in the entity fragment
shader. Monster equipment follows Java's feet-first roll, scaled by the local
difficulty (`DifficultyInstance` from the overworld clock and moon phase; chunk
inhabited time is not tracked, so a fresh Normal world spawns plain mobs). Each
worn piece is enchanted with probability `0.5 * special multiplier`. Mobs have
no held-item slot, so spawn weapons and weapon enchantments are not modelled.

Babies wear Java's baby armor (v1.0 second gap round R6c,
[record](verification/2026-11-30-v1.0-r2-r6c-models-art.md)): baby
zombies, husks, drowned, zombie villagers, piglins and zombified piglins
draw `HumanoidModel.createBabyArmorMeshSet`'s cuboids (a 9-wide helmet,
body, arms, waist, legs and feet at the mesh's pivots, with Java's
per-axis deformations; the piglins' 0.7 and arm offset) from one original
`humanoid_baby` sheet per material and the leather overlay, laid out as
Java's 64 × 64 baby texture. Babies wear no trims, as in Java.

- https://raw.githubusercontent.com/mahtomedi/minecraft/main/src/main/java/net/minecraft/client/renderer/entity/layers/HumanoidArmorLayer.java

The formulas were also checked against the decompiled **1.21.1** client:

- https://raw.githubusercontent.com/Soumeh/1.21.1-Deobfuscated/main/minecraft/src/net/minecraft/client/render/GameRenderer.java
- https://raw.githubusercontent.com/Soumeh/1.21.1-Deobfuscated/main/minecraft/src/net/minecraft/entity/player/PlayerEntity.java
- https://raw.githubusercontent.com/Soumeh/1.21.1-Deobfuscated/main/minecraft/src/net/minecraft/client/render/Camera.java
- https://raw.githubusercontent.com/Soumeh/1.21.1-Deobfuscated/main/minecraft/src/net/minecraft/client/render/entity/model/BipedEntityModel.java

## Mob art, ground shadows and motion (v0.18 Track 6)

The [v0.18 mobs record](verification/2026-11-23-v0.18-mobs.md) has the
sources, captures, measurements and differences from Java.

**Ground shadows** (`entity/shadow.rs`) follow Java 26.3's
`EntityRenderer.extractShadow` and `ShadowFeatureRenderer`. Each mob,
player, dropped item and experience orb within 16 blocks of the camera
(and, in the second round, every minecart, boat, primed TNT, falling
block, End crystal and the dragon) darkens the top of every block under its radius that is drawn and has a
full-block collision shape (none on slabs, stairs or other blocks with a
lower collision box), scanning down by `min(power / 0.5 - 1, radius)` blocks. A piece's
alpha is `(power - 0.5 * blocks below the feet) * 0.5 * brightness`, where
power is `(1 - distance² / 256) * strength` and brightness is
`Lightmap.getBrightness` of the raw light above the block (none at light 3
or below). The radius is the Java renderer's: 0.7 for a pig or cow, 0.5
for a zombie or player, 0.15 (strength 0.75) for items and orbs, a slime's
size × 0.25, a pufferfish's 0.1 + 0.1 × puff, and babies by their age
scale (with the villager's and strider's extra half and the turtle's
0.83). Invisible mobs and players and spectators cast none. The quads are
camera-relative triangles in the entity mesh's blended list, pulled toward
the camera by Java's view-offset scale, and `entity.wgsl` (material 5)
draws an original 16-step disc, black and fogged. The **Entity Shadows**
option (`entityShadows`, on, after Particles in Video Settings) switches
them off. They change no hitbox, simulation or light.

**Material patterns.** A box can carry one of ten original 16 × 16 grey
patterns (`entity::model::Pattern`, texture layers 1280–1289, drawn by
`render/mob_textures.rs`): wool, fur, hide, feather, mottle, bone,
speckle, bristle, cloth and rot. The shader (material 6) multiplies the
box colour by twice the sampled linear value, one texel per model pixel,
so the mipmaps fade a pattern to the plain colour with distance. The
pattern number rides in a spare byte of `BoxInstance`, so patterned boxes
stay GPU instances. The farm animals, villagers, zombies (husks and
drowned share the macro), skeletons (strays, bogged and wither
skeletons), creepers, spiders, endermen and wolves choose them box by box;
every other mob's surface boxes take `model::default_pattern`'s choice for
its kind. A mob drawn from a texture takes none: its texture has its fur
and its face, and since v1.14 that is every mob
([land and air](#textured-land-and-air-mobs-v114-track-12),
[water](#textured-water-mobs-boats-and-cushions-v114-track-13),
[monsters and bosses](#textured-monsters-and-bosses-v114-track-11)).
Before that the others had hand-drawn faces and markings (the
second to fourth rounds). The first group also got new
faces and markings: eye whites, hooves, an udder and more hide patches,
teeth, torn shirts, eight spider eyes, a villager belt and hem, darker
wing edges. Silhouettes and cuboid construction are unchanged apart from
the cow's udder.

**Motion.** Mobs simulate at 20 Hz. Their position was already
interpolated per frame; their body and head yaw, head pitch and walk
cycle now are too (`Mob::render_pose`, angles the short way round), as
Java's renderers lerp them with the partial tick. `Entities::mesh` draws
the interpolated pose and restores the simulation's values; LAN replicas
interpolate from the previous snapshot's pose.

## Mob motion against Java's client (v1.0 gap Track 7)

Checked against the Java 26.3 client
([record](verification/2026-11-27-v1.0-gap-track-07-art-motion.md));
the shared code is `src/entity/motion.rs`.

- **Walk cycle.** `Mob::limb_phase` and `limb_amp` are Java's
  `WalkAnimationState` position and speed. Each tick the speed moves 0.4
  of the way to `min(distance moved * 4, 1)` and the position advances by
  the speed (the camel, frog and creaking keep Java's own gains; bees and
  parrots count their climb). A hit sets the speed to 1.5, dying or riding
  stops it, and a baby's legs cycle three times as fast. Models read
  `walkAnimationPos` (interpolated as `position - speed * (1 - partial)`)
  and `walkAnimationSpeed` (lerped, capped at 1).
- **Limbs.** Each family swings as its Java model does: quadrupeds, the
  creeper, chicken, llama, wolf, fox and goat `cos(pos * 0.6662) * 1.4 *
  speed` in diagonal pairs; humanoids (zombies, skeletons, piglins,
  endermen) the same for legs and `* 1` for arms, with the idle arm bob;
  villagers, witches and illagers at half stride; cats and ocelots at
  amplitude 1 (galloping while sprinting); horses 0.8 front and 0.5 hind;
  the hoglin `cos(pos) * 1.2`; the ravager 0.4; the strider, spider,
  iron golem, turtle and warden their own formulas. Keyframe-animated
  mobs (armadillo, camel, copper golem, creaking, frog, sniffer) keep their
  own drawn limbs on Java's `applyWalk` loop length and strength.
- **Attacks.** An attack starts Java's 6-tick arm swing (`SwingState`):
  zombies and zombified piglins swing their raised arms
  (`animateZombieArms`), armed illagers and piglins swing the weapon down
  (`swingWeaponDown`), other humanoids twist the body (`WHACK`); the
  iron golem throws both arms over 10 ticks, the hoglin butts its head
  over 10, the ravager lunges its neck and opens its mouth.
- **Death.** A dead mob topples over about its feet onto its left side
  (spiders, silverfish and endermites onto their backs), on
  `sqrt((deathTime - 1) / 20 * 1.6)`, landing 13.5 ticks in, and is
  removed as `deathTime` reaches 20.
- **Hurt flash.** The red overlay is on, not fading, for the 10 ticks of
  `hurtTime` and from death on, mixed as Java's `OverlayTexture` does: 70 %
  of the shaded texel and 30 % red, in sRGB, under the light (Track 7b:
  the red under the light map's colour alone, unshaded, as in Java's
  `entity.fsh`).

**Cost.** `cargo run --profile ci --example entity_submission_bench`
times the per-frame entity build headless; see the record for numbers.

## Mob animations beyond the walk (v1.0 gap Track 7b)

Checked against the Java 26.3 client
([record](verification/2026-11-27-v1.0-gap-track-07b-mob-animations.md)).
The client-side state Java keeps on its entities is in
`src/entity/mob_anim.rs`, ticked with the walk and read with the
partial tick; the models are in `src/entity/model*`.

- **Sides.** Java's model space maps onto this game's by a half turn
  about X: Java's right is this model's -X, the mob's own right, and
  every y and z turn changes sign (`Part::on_java_side`). Humanoids,
  illagers, the vex, villagers, witches and the iron golem now hold
  weapons and items in their right hands, with their limb phases and
  swings on the matching sides; armor's left and right pieces follow.
- **Each mob's own clock.** Idle animations read the mob's own
  `ageInTicks` (`Mob::tick_count` plus the partial tick, counted from its
  spawn or load), so mobs no longer bob in step.
- **Flight and swimming.** The chicken and parrot flap on Java's `flap`
  and `flapSpeed` (and the parrot's poses: dancing, sitting, flying,
  standing); bees beat, bob and tumble (`rollAmount`); the allay's wings,
  lean, idle bob, arms and dance spin; the vex's arms and wings; the
  phantom's wings, both beating together; fish sway and swing their tails
  and flop on land; squid open their tentacles and turn their bodies
  (`tentacleAngle`, `xBodyRot`, `zBodyRot`); dolphins pitch and rock;
  guardians swing their tails and draw in their spikes while swimming.
- **Rods, segments and tentacles.** The blaze's twelve rods on
  `BlazeModel`'s rings; silverfish and endermite segments on their
  models' sway; ghast tentacles trailing on `0.2 * sin(age * 0.3 + i) +
  0.4`; the shulker's lid (Java's full rise, bob and twist); the breeze on
  its `IDLE` loop; the bat's wings and the rabbit's hop and head tilt on
  their `AnimationState` clocks.
- **Poses.** The pillager draws its crossbow back over its charge time;
  an aggressive drowned raises its trident overhead and swims, arms
  forward and body tipped (`swimAmount`); horses swish their tails
  (`tailCounter`) and rear (`standAnim`) when hit, when they throw a
  rider and now and then at rest.
- **Babies.** Chickens, pigs, cows, sheep, wolves, villagers, zombies,
  husks and drowned draw Java 26.3's own baby proportions (large heads,
  short legs) at full scale, with this game's own art; Track 7c gave
  every other kind its baby model (below).

## Mob models on Java's parts (v1.0 gap Track 7c)

Checked against the Java 26.3 client
([record](verification/2026-11-27-v1.0-gap-track-07c-mob-models.md)).

- **Rigs.** `src/entity/model/rig.rs` holds a model as Java's part tree
  (each part's `PartPose` offset and rotation in Java's axes, its boxes
  written from Java's `addBox` numbers) and composes it as `ModelPart`
  does, onto this game's axes by Track 7b's half turn about X.
  `src/entity/model/keyframes.rs` runs Java's keyframe animations on a
  rig (linear and Catmull-Rom keys, loops, `applyWalk`); the tables in
  `src/entity/model/keyframe_defs/` hold the numbers of Java's
  definitions. Colours and details stay this game's own.
- **Babies.** Every kind Java 26.3 gives a baby layer draws it at full
  scale (`src/entity/model/baby_rigs.rs` and Track 7b's `babies.rs`),
  animated by its Java model, with the baby keyframes Java's babies run
  (camel calf, fox kit, rabbit kit, armadillo pup, axolotl, nautilus).
  The ghastling is `HappyGhastModel`'s baby mesh scaled by 0.2375 (the
  adult's mesh before v1.14 Track 12).
- **Joints.** The guardian's three tail joints and twelve edge spikes, the
  phantom's wing tips and two-joint tail, the pufferfish's blue fins and
  the parrot's legs move as Java's do; the adult rabbit and bat are
  rebuilt on Java's parts and run `RabbitAnimation` and `BatAnimation`
  per part.
- **Horses.** Rearing places the body, front legs and head as
  `AbstractEquineModel` does; grazing (`eatAnim`) lowers and turns the
  head down, chewing (`mouthAnim`) shakes it.
- **Sides.** Every quadruped's walk has Java's right hind leg (-X) on the
  walk's cosine.
- **Eyes and arms.** The guardian's eye slides toward its target (else
  the viewer); a crossbow piglin draws its crossbow over the 25 ticks it
  loads; admiring piglins draw `ADMIRING_ITEM`.
- **LAN.** Squid tentacle cycles, bee rolls and piglin draws reach guests
  with every tick's pose, and since v1.14 whether a guardian swims, its beam
  and its charge, and a wolf's wet fur and shake.

## Model details (v1.0 gap Track 7d)

Checked against the Java 26.3 client
([record](verification/2026-11-27-v1.0-gap-track-07d-model-details.md)).

- **Scale.** Rig parts scale as Java's `ModelPart` does (after the turn,
  carried to the children's offsets and boxes), and every keyframe
  `SCALE` channel runs: the nautilus's swim pulse, the fox kit's walk,
  the sniffer's nose and body. A part can skip its own boxes while its
  children draw (`skipDraw`).
- **Nautilus.** The adult nautilus and zombie nautilus are Java's adult
  mesh, facing as Java's (owner, 2026-11-27): the shell leads and the
  body and mouth trail, swimming with `NautilusAnimation.SWIMMING` as the
  baby does. The saddle, the armor and a warm zombie nautilus's corals
  (hidden under armor) follow Java's layers.
- **Baby keyframes.** The camel calf's idle (restarted every 80 to 119
  ticks), the armadillo pup's roll-up, roll-out and peek (its head and
  front legs drawn while it hides) and the snifflet's sniffer keyframes.
  The snifflet's head is its mesh's size: 26.3 draws snifflets with
  `SnifferModel`, so `SniffletModel`'s `BABY_TRANSFORM` never applies.
- **Baby layers.** Horse foals wear their markings, a trader cria its
  blanket, and a zombie villager cub its armor. Java draws no profession
  on a cub, only its villager type's outfit (drawn since Track 7e, below).

## Villagers and foxes (v1.0 gap Track 7e)

Checked against the Java 26.3 client
([record](verification/2026-11-28-v1.0-gap-track-07e-villagers-fox.md)).

- **Villager meshes.** Villagers and wandering traders are
  `VillagerModel`'s parts (a 10-pixel head, the 20-pixel robe, the folded
  `arms`), drawn at 0.9375; zombie villagers are `ZombieVillagerModel`'s
  humanoid, unscaled, with raised zombie arms.
- **Outfit layers.** `VillagerProfessionLayer`'s order: the biome type's
  outfit (seven original outfits: palette, robe accents, headwear; the
  baby outfit on children and the cub), then for adults with a job the
  profession's apron and hat and, unless a nitwit, the level badge
  (stone to diamond). The type's headwear shows only when the
  profession's hat metadata is none, or partial while the type's is not
  full (desert and snow villagers; zombie villagers' types have none).
  Zombie villagers wear the outfits faded. Guests get the type and level.
- **Zombie villager armor and hand.** The adult wears armor on its
  humanoid parts, the helmet on the taller head, and holds its main hand.
- **Shown trade.** `CrossedArmsItemLayer` holds a villager's shown trade
  (a wandering trader's main hand) up in front of the folded arms, in
  the item's ground transform.
- **Fox.** The adult is `AdultFoxModel`'s mesh. Adult and kit run
  `FoxModel.setupAnim` on the fox's state: the interested head roll,
  crouching with its wiggle, sleeping curled (legs hidden, eyes closed),
  sitting, the adult's pounce drop and the faceplanted paddle;
  `FoxRenderer` pitches a pouncing or faceplanted fox by its look.

## Profession outfits, the fox's mouth item, the unhappy shake (v1.0 gap Track 7f)

Checked against the Java 26.3 client
([record](verification/2026-11-28-v1.0-gap-track-07f-villager-details.md)).

- **Profession layers.** Every profession wears its own clothes, original
  art in the box style, between the type's outfit and the level badge as
  `VillagerProfessionLayer` draws them: aprons with bibs and straps (the
  armorer's, butcher's, farmer's, leatherworker's, mason's, toolsmith's,
  weaponsmith's), the fisherman's waxed apron and neckerchief, the
  fletcher's tunic and quiver, the librarian's tabard, the cartographer's
  waistcoat and rolled map, the shepherd's woolly cape and satchel, the
  cleric's vestments and the nitwit's green coat. Face pieces sit on the
  head: the armorer's welding mask, the cartographer's monocle, the
  weaponsmith's eyepatch; smiths and craftsmen wear gloves. The cleric's
  and nitwit's clothes repaint the robe and sleeves and cover the type's
  touches on it, not its headwear. Zombie villagers wear the same clothes
  rotted; babies wear none.
- **Fox mouth item.** `FoxHeldItemLayer`: the main-hand item at the head's
  pivot (in the pounce pitch), turned by the head roll and the look,
  moved to the mouth (Java's offsets for the adult and the kit, awake and
  asleep), laid flat, in the item's ground transform; the kit's at 0.75.
- **Faceplant paddle.** `legMotionPos` belongs to the model (one for the
  adult, one for the kit) and gains 0.67 each time it poses a faceplanted
  fox, so the paddle runs per rendered frame, shared by every such fox.
- **Unhappy shake.** While a villager's `unhappyCounter` runs (40 ticks
  after a refused trade or a use on a child), `VillagerModel` bows the
  head to 0.4 and rolls it `0.3 * sin(0.45 * ageInTicks)`, children too.
  Guests get the counter with the pose.

## Textured monsters and bosses (v1.14 Track 11)

The slime, sulfur cube, silverfish, phantom, guardians, shulker, breeze,
creaking, warden, wither and Ender Dragon draw Java 26.4.1's models with
original textures laid out as Java's sheets, from the mob atlas
(`src/entity/model/mob_skins/`). They no longer use the coloured boxes and
patterns described above. The
[record](verification/2026-12-22-v1.14-track-11-textured-monsters-bosses.md)
lists the sheets, layers and Java classes.

- **Cubes.** `AbstractCubeMob`'s squish runs on every side, host and guest:
  landing sets the target to -0.5, a jump to 1, and each tick closes half the
  distance and lets the target fade (0.6 for a slime and sulfur cube, 0.9 for
  a magma cube). The renderers' `1 / (squish / (size * 0.5 + 1) + 1)` widens
  and flattens the cube.
- **Blended layers.** Shells, wind, the warden's lights, the wither's armour
  and the dragon's death rays are triangles in the translucent list, sorted
  with the terrain's (material 12). A crowd still takes the one instanced draw
  for its boxes and the one translucent draw the terrain shares.
- **Lights.** The warden's spots pulse on two cosines, its tendrils flash with
  a vibration and its heart with each beat (`WardenRenderer`'s layers).

## Textured water mobs, boats and cushions (v1.14 Track 13)

Checked against the Java 26.4.1 client
([record](verification/2026-12-22-v1.14-track-13-textured-water-boats.md)).
[Aquatic mobs](aquatic-mobs.md#looks-v114) and [boats](mounts.md) describe the
looks.

- **Models.** Every part and box is compared with the numbers Java's
  `LayerDefinitions` builds (`water_boat_models.txt`). The art is original, on
  Java's layout, sizes and paths, in the mob atlas.
- **Fins and gills** are boxes without thickness, as in Java. One face is
  painted and shows from both sides, and it takes the shade of the side the
  eye is on.
- **Tropical fish** draw two textures, each in its own dye: the body, then the
  pattern 0.008 pixels larger.
- **The water patch.** A boat's hull is filled with a box that is drawn into
  the depth image alone, after the solid world and before the water, so the
  water's surface doesn't show inside (`render/water_patch.rs`).

## Things that roll, hang and stand (v1.14 Track 19)

Checked against the Java 26.4.1 client
([record](verification/2026-12-23-v1.14-track-19-standing.md)). The art is original, on Java's
layout, sizes and paths.

- **Minecarts** (`model/carts.rs`) lie along their rails, rock when hit and
  show their block, or one set by a command, at Java's scale and height.
- **Frames, paintings, armour stands, lead knots and End crystals**
  (`model/decorations.rs`, `model/crystals.rs`) are Java's models. A painting
  is cut into Java's one-block pieces, each in the light of its own cell.
- **Light.** `Entities::settle` reads the world once for each view, before
  anything is drawn, because a guest's copies never tick. It also works out
  how each cart lies on its rails.
- **Beams and bolts.** The End crystal's, guardian's and beacon's beams and
  lightning (`model/bolt.rs`) take Java's shapes and colours. Only the
  beacon's texture is a block layer (5701), because it repeats up the sky.
- **Enchanting tables** have their book (`model/table_book.rs`). Each player's
  game turns the pages for itself.
- **Allays and vexes** draw their half-clear parts as blended layers, as the
  monsters above do.

## Random block variants, fire's two textures and bells (v1.0 final track F3)

Checked against the Java 26.3 client
([record](verification/2026-11-28-v1.0-final-f3-visuals.md)).

- **Random model variants.** `ModelBlockRenderer.tesselateBlock` seeds a
  `SingleThreadedRandomSource` with `BlockState.getSeed(pos)`
  (`Mth.getSeed`), and a blockstate entry listing several models
  (`WeightedVariants`) takes `nextInt(totalWeight)`. Every full cube the
  game draws with variants (stone, infested stone, bedrock, sculk,
  deepslate and infested deepslate mirrored and turned a half; grass,
  dirt, sand, red sand, mycelium, podzol, rooted dirt and the concrete
  powders turned; netherrack turned every way) is drawn with the variant
  Java picks for its cell, chosen per fragment by the chunk shader from the
  cell's world position, so merged quads stay merged and the quad stays 12
  bytes. Items and falling blocks keep the unturned model, as Java's items
  do.
- **Fire's two textures.** Fire's and soul fire's floor models are
  `fire_floor0` (`fire_0`) or `fire_floor1` (`fire_1`), picked per block:
  `MultiPartModel` draws a `nextLong` from the position's random and
  reseeds with it for each part. A burning entity's flame alternates
  `fire_0` and `fire_1` quad by quad (`FlameFeatureRenderer`).
- **Bells.** A rung bell swings for 50 ticks (`BellBlockEntity`): its body
  turns about its pivot (8, 12, 8) by `sin(t / pi) / (4 + t / 3)` radians
  (`BellModel.setupAnim`), about x when struck on the north or south face,
  about z on the east or west, from the struck face for a player's use and
  from the bell's facing (north) for redstone and villagers. LAN guests get
  the swing in their snapshots.

## Textured land and air mobs (v1.14 Track 12)

Checked against the Java 26.4.1 client
([record](verification/2026-12-22-v1.14-track-12-textured-land-air.md)).
Cats, ocelots, foxes, parrots, goats, bees, bats, polar bears, pandas,
armadillos, allays, sniffers, happy ghasts, their young, and wolf armor are
Java's models drawn from original textures at Java's paths and sizes, so a
resource pack's own files replace them.

- **Where.** Each kind has a module in `src/entity/model/mob_skins/`: its
  part tree, what `setupAnim` does to it, the layers it wears and its art.
  `src/entity/model/skins/land_air.rs` lists the 96 textures with their
  sizes and paths.
- **Variants and states.** Eleven cat coats, five parrots and seven panda
  faces have a texture each. A sleeping fox closes its eyes and an angry or
  pollen-carrying bee changes texture. A cat's collar and a wolf armor's
  overlay are layers the dye tints (`land_air::tint_layers`). Wolf armor's
  three crack stages are a layer over it. A happy ghast's harness has one
  texture for each colour, its goggles come down over its eyes while
  someone rides it, and its ropes show while a mob or a boat is leashed to
  it. Wolf armor, harnesses, goggles and ropes still show on an invisible
  mob, as Java's layers do.
- **Poses.** The parrot dances, sits and perches; the goat lowers its head
  to ram and can lose either horn; the polar bear rears up; the panda sits,
  eats, lies on its back, rolls and sneezes; the armadillo hides in its
  shell; the allay dances and holds its item in both hands; the sniffer
  digs, sniffs and scents by its keyframes.
- **Attachments.** The bee's stinger left in a player is Java's two crossed
  planes. Shoulder parrots draw the same model and coat. A grown mooshroom
  carries three of its kind's mushrooms as blocks, where
  `MushroomCowMushroomLayer` puts them (`src/entity/model/passive.rs`).
- **Fixtures.** `tests/fixtures/java/26.4.1/land_air_models.json` is
  Java's own list of every box, written by `tools/JavaModelLayers.java`.
  A test compares each model with it box by box.

## What flies (v1.14 Track 19)

Checked against the Java 26.4.1 client
([record](verification/2026-12-23-v1.14-track-19-flying.md)). Arrows,
tridents, a llama's spit, fishing hooks and experience orbs are Java's models
and pictures, drawn from original textures at Java's paths and sizes
(`src/entity/model/skins/flying.rs`), so a resource pack's own files replace
them.

- **Where.** `src/entity/model/flying.rs` builds them all. Each has Java's
  box, eye height, tracking range and drawing distance there, and takes the
  light at its eyes, or block light 15 while it burns.
- **Items in the air.** Snowballs, eggs, ice balls, pearls, eyes of ender,
  bottles, potions and rockets are the item's own model as it lies on the
  ground, turned to the camera, a pack's model included. Each keeps the
  components of the stack it was thrown from, so one a pack models by them
  keeps its look in the air. A rocket shot at an angle is laid over. Pearls,
  potions, thrown items and eyes don't show in their first two ticks within
  3.5 blocks of the camera.
- **Arrows** in flight, in a block and in a player are one model. One that
  has just hit shivers for 7 ticks.
- **The trident** in a hand, in third person and in flight is one model with
  one picture (`flying/held_trident.rs` lays it out again for the item
  layers).
- **Fishing lines** (`flying/line.rs`, `src/app/fishing_lines.rs`) run from
  the hook to the rod before the camera in first person, and to beside the
  body for everyone seen from outside, a guest's and each split-screen
  seat's view alike, as long as the hook is within 64 blocks. The rod whose
  line is out is drawn cast, without the hook that hangs from an idle one, in
  the hand and in its slot. A bow or crossbow being drawn shows so in its slot
  too.
- **Experience orbs** are blended last, sorted with everything else that is
  see-through.
