//! Dynamic lights and volumetric fog's inputs (round 2, T6).
//!
//! Dynamic lights (`dynamicLights`) are light from carried, dropped,
//! burning and glowing things, fireballs, fireworks, lightning and
//! explosions, which the world's light levels don't hold. `app/look.rs`
//! offers up to [`SOURCES`] of them, nearest and brightest first, in
//! [`Inputs::sources`]. Each view keeps [`MAX`] in `Globals::lights` and
//! fades one in or out over a fraction of a second when the choice changes,
//! so no light pops. `dynamic_light` in lights.wgsl (lights_off.wgsl on
//! devices without the effects) adds their light where the world shaders
//! add block light. It is only drawn: mobs, crops and the light engine
//! never see it, and walls don't stop it.
//!
//! Volumetric fog's stage is `post/mist.rs`. Its inputs, [`Fog`], go in
//! this track's two `Globals::extra` slots.

use std::time::Instant;

use glam::DVec3;
use voxelcraft::atmosphere::{self, Medium};

use super::{EXTRA_LIGHT, FrameParams, Globals, Quality, Renderer};
use crate::item::Item;
use crate::world::block::Block;

/// The lights `Globals::lights` holds, two vec4s each: the position
/// relative to the camera and the radius in blocks, then the colour and the
/// level. `MAX_LIGHTS` in globals.wgsl.
pub(super) const MAX: usize = 8;
/// The sources `app/look.rs` hands over at most ([`Gather`]).
pub const SOURCES: usize = 24;
/// How far from the eye a source may be.
pub const RANGE: f64 = 56.0;
/// Seconds a light takes to come in and to go.
const FADE_IN: f32 = 0.25;
const FADE_OUT: f32 = 0.35;
/// The farthest a source moves between two frames and stays the same light.
const MATCH: f64 = 4.0;
/// A view not drawn for this long starts again, with its lights in full.
const STALE: f32 = 0.5;
/// Seconds over which volumetric fog's inputs at the eye (swamp, cave dust
/// and sky light) settle, so the air doesn't step as the eye goes under a
/// roof or into a swamp.
const AIR_SETTLE: f32 = 1.0;

/// What gives a light, so a light stays with its source from frame to frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// In a player's or a mob's hand.
    Held,
    /// A dropped item.
    Dropped,
    /// A burning or glowing mob or player.
    Body,
    /// A fireball, a fire charge, a burning arrow, a shulker bullet or a
    /// firework rocket.
    Shot,
    /// Lightning, an explosion or a firework's burst. It is at full
    /// strength at once, and its own brightness rises and falls.
    Flash,
}

/// A light near the eye.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Source {
    pub kind: Kind,
    pub at: DVec3,
    /// The block light it gives, as its block would: 1 to 15.
    pub level: f32,
    /// Linear, its brightest channel 1.
    pub color: [f32; 3],
    /// 1 for a lamp's light. A flash is brighter and reaches farther.
    pub gain: f32,
}

impl Source {
    /// Blocks from the source to where its light runs out. A level 14
    /// torch reaches about 12, as round 1's held light did.
    pub fn reach(&self) -> f32 {
        self.level * 0.95 / 1.1 * (1.0 + 0.5 * (self.gain - 1.0).max(0.0))
    }
}

/// Collects the [`SOURCES`] that matter most round an eye. The work is
/// one comparison a source until the list is full, then at most a scan of
/// it.
pub struct Gather {
    eye: DVec3,
    best: Vec<(f32, Source)>,
}

impl Gather {
    pub fn new(eye: DVec3) -> Self {
        Self { eye, best: Vec::with_capacity(SOURCES) }
    }

    pub fn add(&mut self, source: Source) {
        if !(source.level > 0.0 && source.gain > 0.0) {
            return;
        }
        let distance = source.at.distance(self.eye);
        if distance > RANGE {
            return;
        }
        // Nearer first, and a brighter light counts as nearer.
        let score = distance as f32 - 0.5 * source.reach();
        if self.best.len() < SOURCES {
            self.best.push((score, source));
            return;
        }
        let (worst, at) =
            self.best.iter().enumerate().fold((f32::MIN, 0), |w, (i, b)| if b.0 > w.0 { (b.0, i) } else { w });
        if score < worst {
            self.best[at] = (score, source);
        }
    }

    /// The sources, best first.
    pub fn finish(mut self) -> Vec<Source> {
        self.best.sort_by(|a, b| a.0.total_cmp(&b.0));
        self.best.into_iter().map(|(_, s)| s).collect()
    }
}

/// The light an item gives in a hand or on the ground: its level and
/// colour. Its block's, or that of what it is made of.
pub fn item_light(item: Item) -> Option<(f32, [f32; 3])> {
    let like = |block: Block, level: u8| Some((f32::from(level), super::hue::color(block)));
    match item {
        Item::LAVA_BUCKET => like(Block::LAVA, 15),
        Item::GLOW_BERRIES => like(Block::GLOWSTONE, 8),
        Item::GLOWSTONE_DUST => like(Block::GLOWSTONE, 8),
        Item::BLAZE_ROD => like(Block::LAVA, 8),
        _ => match item.places() {
            Some(block) if block.emission() > 0 => like(block, block.emission()),
            _ => None,
        },
    }
}

/// The colour of a block's light, linear, its brightest channel 1.
pub fn block_color(block: Block) -> [f32; 3] {
    super::hue::color(block)
}

/// Where a player's two hands hold a light, main hand first. `eye` is the
/// eye, `yaw` the way it faces. In first person the hands are just below
/// and ahead of the eye, as the view draws them; seen from outside they
/// hang lower at the body's sides.
pub fn hands(eye: DVec3, yaw: f32, left_handed: bool, first_person: bool) -> [DVec3; 2] {
    let (sin, cos) = yaw.sin_cos();
    let ahead = DVec3::new(f64::from(cos), 0.0, f64::from(sin));
    let right = ahead.cross(DVec3::Y);
    let (forward, side, down) = if first_person { (0.35, 0.35, 0.35) } else { (0.3, 0.38, 0.75) };
    let main = if left_handed { -1.0 } else { 1.0 };
    [main, -main].map(|s| eye + ahead * forward + right * side * s - DVec3::Y * down)
}

/// T6's inputs: the dynamic lights round the view and volumetric fog's.
/// The app fills them in `app/look.rs` (`FrameParams::look.lights`).
#[derive(Clone, Debug, Default)]
pub struct Inputs {
    /// Up to [`SOURCES`], best first ([`Gather::finish`]).
    pub sources: Vec<Source>,
    pub fog: Fog,
}

/// What volumetric fog needs to know of the eye's surroundings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fog {
    /// How much of the ground round the eye is swamp or mangrove swamp, 0
    /// to 1.
    pub swamp: f32,
    /// The eye's sky light, 0 to 1. Below it the air has no daylight, and
    /// deep down it holds dust.
    pub sky: f32,
}

impl Default for Fog {
    fn default() -> Self {
        Self { swamp: 0.0, sky: 1.0 }
    }
}

/// Blocks the fog's noise repeats over, along x and z. `MIST_WRAP` in
/// mist.wgsl.
pub(super) const WRAP: f64 = 256.0;

/// Fills this track's two `Globals::extra` slots from its inputs, for an
/// Enhanced view (`post::inputs`): the fog's media and the eye's place in
/// them. The lights themselves are faded per view in
/// [`Renderer::prepare_lights`].
pub(super) fn track_inputs(p: &FrameParams, globals: &mut Globals) {
    let Inputs { fog, .. } = &p.look.lights;
    let share = if p.effects.volumetric_fog == Quality::Off { 0.0 } else { share(p) };
    // The shader measures from the usual sea level.
    let y = (p.camera.y - super::air::sea_level(p) + f64::from(crate::world::terrain::SEA_LEVEL)) as f32;
    // Dust in the air below the open sky, little in a roofed room and
    // most deep underground.
    let deep = ((56.0 - y) / 32.0).clamp(0.0, 1.0);
    let cave = (1.0 - fog.sky).clamp(0.0, 1.0) * (0.15 + 0.85 * deep);
    let slots = globals.extra_slots(EXTRA_LIGHT);
    slots[0] = [fog.swamp.clamp(0.0, 1.0), cave, fog.sky.clamp(0.0, 1.0), share];
    slots[1] = [p.camera.x.rem_euclid(WRAP) as f32, y, p.camera.z.rem_euclid(WRAP) as f32, super::air::mist(p)];
}

/// How much of volumetric fog a view shows, 0 to 1, as Detailed Sky's
/// share is worked out (`air::detail`): none in water, lava or powder snow,
/// and it closes in with Blindness, Darkness and the void.
fn share(p: &FrameParams) -> f32 {
    if p.medium != Medium::Air {
        return 0.0;
    }
    let d = atmosphere::dimension(p.dimension);
    let open = (1.0 - super::air::void_darkness(p)) * (1.0 - p.darkness.blend.clamp(0.0, 1.0));
    // Java's fog in clear air ends here at its nearest, in full rain.
    let nearest = (d.fog_end - 256.0).max(d.fog_end.min(96.0));
    if p.fog_start <= d.fog_start && p.fog_end >= nearest {
        return open;
    }
    let reach = (p.fog_end / p.fog_render[1].max(1.0)).clamp(0.0, 1.0);
    open * reach * reach
}

/// One light of a view, as it fades.
#[derive(Clone, Copy, Debug)]
struct Shown {
    source: Source,
    /// 0 to 1.
    fade: f32,
    /// Still among the view's best.
    wanted: bool,
}

/// A view's lights, and volumetric fog's inputs as they settle.
#[derive(Default)]
struct View {
    shown: [Option<Shown>; MAX],
    air: Option<[f32; 3]>,
    last: Option<Instant>,
}

impl View {
    /// Follows the sources, best first, `dt` seconds after the last time.
    /// `None` starts afresh, with the lights in full.
    fn follow(&mut self, sources: &[Source], dt: Option<f32>) {
        if dt.is_none() {
            self.shown = [None; MAX];
        }
        let mut matched = [false; MAX];
        let mut waiting = Vec::new();
        for (rank, source) in sources.iter().enumerate() {
            // The nearest light of the same kind that hasn't been taken.
            let near = (0..MAX)
                .filter(|&i| !matched[i])
                .filter_map(|i| {
                    let shown = self.shown[i].as_ref()?;
                    let gap = shown.source.at.distance(source.at);
                    (shown.source.kind == source.kind && gap <= MATCH).then_some((gap, i))
                })
                .min_by(|a, b| a.0.total_cmp(&b.0));
            match near {
                Some((_, i)) => {
                    matched[i] = true;
                    let shown = self.shown[i].as_mut().unwrap();
                    shown.source = *source;
                    shown.wanted = rank < MAX;
                }
                None if rank < MAX => waiting.push(*source),
                None => {}
            }
        }
        for (i, shown) in self.shown.iter_mut().enumerate() {
            if let Some(shown) = shown.as_mut().filter(|_| !matched[i]) {
                // Its source has gone: it fades where it was.
                shown.wanted = false;
            }
        }
        for source in waiting {
            let Some(free) = self.shown.iter_mut().find(|s| s.is_none()) else { break };
            let fade = if dt.is_none() || source.kind == Kind::Flash { 1.0 } else { 0.0 };
            *free = Some(Shown { source, fade, wanted: true });
        }
        let dt = dt.unwrap_or(0.0);
        for slot in &mut self.shown {
            let Some(shown) = slot else { continue };
            shown.fade =
                if shown.wanted { shown.fade + dt / FADE_IN } else { shown.fade - dt / FADE_OUT }.clamp(0.0, 1.0);
            if !shown.wanted && shown.fade <= 0.0 {
                *slot = None;
            }
        }
    }

    /// Moves the fog's swamp, cave dust and sky light toward `wanted`, `dt`
    /// seconds after the last time, and gives them. `None` starts there.
    fn settle(&mut self, wanted: [f32; 3], dt: Option<f32>) -> [f32; 3] {
        let k = dt.map_or(1.0, |dt| 1.0 - (-dt / AIR_SETTLE).exp());
        let air = self.air.map_or(wanted, |air| std::array::from_fn(|i| air[i] + (wanted[i] - air[i]) * k));
        self.air = Some(air);
        air
    }

    /// `Globals::lights`, the lights first and zeros after them.
    fn write(&self, camera: DVec3, lights: &mut [[f32; 4]; 2 * MAX]) {
        *lights = [[0.0; 4]; 2 * MAX];
        let mut at = 0;
        for shown in self.shown.iter().flatten() {
            if let Some(light) = pack(&shown.source, smooth(shown.fade), camera) {
                lights[at..at + 2].copy_from_slice(&light);
                at += 2;
            }
        }
    }
}

fn smooth(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}

/// A source's two vec4s for `Globals::lights` at strength `fade`: where it
/// is from the camera and its reach, then its colour scaled to a luma of
/// its gain times `fade`, and its level at the source, 0 to 0.95.
fn pack(source: &Source, fade: f32, camera: DVec3) -> Option<[[f32; 4]; 2]> {
    let [r, g, b] = source.color;
    let luma = 0.2126 * r + 0.7152 * g + 0.0722 * b;
    let strength = fade * source.gain;
    if strength <= 0.0 || luma <= 1e-4 || source.level <= 0.0 {
        return None;
    }
    let at = (source.at - camera).as_vec3();
    let k = strength / luma;
    Some([[at.x, at.y, at.z, source.reach()], [r * k, g * k, b * k, source.level.min(15.0) * 0.95 / 15.0]])
}

/// Every view's lights as they fade.
#[derive(Default)]
pub(super) struct Lights {
    views: Vec<View>,
}

impl Lights {
    pub(super) fn retain_views(&mut self, count: usize) {
        self.views.truncate(count);
    }

    #[cfg(all(test, target_os = "linux"))]
    pub(super) fn remembers_view(&self, slot: usize) -> bool {
        self.views.get(slot).is_some_and(|view| view.last.is_some())
    }

    pub(super) fn reset(&mut self, slot: usize) {
        if let Some(view) = self.views.get_mut(slot) {
            *view = View::default();
        }
    }
}

impl Renderer {
    /// Fills `Globals::lights` for view `slot` from its sources, fading the
    /// lights that come and go, and settles volumetric fog's inputs at the
    /// eye. Only for an Enhanced view with Dynamic Lights or the fog on:
    /// `post::inputs` has set their switches and the fog's inputs.
    pub(super) fn prepare_lights(&mut self, slot: usize, p: &FrameParams, globals: &mut Globals) {
        let lights = globals.switches[0] > 0.5;
        let fog = globals.levels[2] > 0.0;
        if !lights && !fog {
            return;
        }
        // A capture shows the air settled, however fast the eye got there.
        let capture = self.capture_pending();
        let views = &mut self.lights.views;
        if views.len() <= slot {
            views.resize_with(slot + 1, View::default);
        }
        let view = &mut views[slot];
        let now = Instant::now();
        let dt = view.last.map(|last| now.duration_since(last).as_secs_f32()).filter(|&dt| dt < STALE);
        view.last = Some(now);
        if lights {
            view.follow(&p.look.lights.sources, dt);
            view.write(p.camera, &mut globals.lights);
        } else {
            // The fog alone keeps `last` fresh, so the lights forget what
            // they showed, and fade in afresh when they come back on.
            view.shown = [None; MAX];
        }
        if fog {
            let inputs = &mut globals.extra_slots(EXTRA_LIGHT)[0];
            let [swamp, cave, sky] = view.settle([inputs[0], inputs[1], inputs[2]], dt.filter(|_| !capture));
            inputs[..3].copy_from_slice(&[swamp, cave, sky]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn source(kind: Kind, x: f64, level: f32) -> Source {
        Source { kind, at: DVec3::new(x, 64.0, 0.0), level, color: [1.0, 0.8, 0.5], gain: 1.0 }
    }

    #[test]
    fn closing_cameras_forgets_only_their_lights_and_fog() {
        let mut lights = Lights::default();
        for i in 0..3 {
            let mut view = View::default();
            view.follow(&[source(Kind::Held, f64::from(i), 14.0)], None);
            view.settle([0.25, 0.5, 0.75], None);
            lights.views.push(view);
        }
        lights.reset(1);
        assert!(shown(&lights.views[1]).is_empty());
        assert!(lights.views[1].air.is_none());
        assert_eq!(shown(&lights.views[2]), [(2.0, 1.0, true)]);
        lights.retain_views(1);
        assert_eq!(lights.views.len(), 1);
        assert_eq!(shown(&lights.views[0]), [(0.0, 1.0, true)]);
        assert_eq!(lights.views[0].air, Some([0.25, 0.5, 0.75]));
        lights.retain_views(0);
        assert!(lights.views.is_empty());
    }

    /// The fog's inputs at the eye don't step: they start where they are
    /// and then go a share of the way each frame.
    #[test]
    fn the_air_settles_over_a_second() {
        let mut view = View::default();
        assert_eq!(view.settle([0.0, 0.0, 1.0], None), [0.0, 0.0, 1.0]);
        let [swamp, cave, sky] = view.settle([1.0, 1.0, 0.0], Some(0.1));
        let share = 1.0 - (-0.1f32).exp();
        assert!((swamp - share).abs() < 1e-6 && (cave - share).abs() < 1e-6 && (sky - (1.0 - share)).abs() < 1e-6);
        for _ in 0..60 {
            view.settle([1.0, 1.0, 0.0], Some(1.0 / 60.0));
        }
        let [swamp, _, sky] = view.air.unwrap();
        assert!(swamp > 0.6 && swamp < 0.7 && sky < 0.4, "{swamp} {sky}");
    }

    #[test]
    fn a_torch_reaches_as_far_as_round_ones_held_light() {
        // hue.wgsl's held light: (level * 0.95 - 1.1 * distance) / 15.
        let torch = source(Kind::Held, 0.0, 14.0);
        let [[.., reach], [.., level]] = pack(&torch, 1.0, DVec3::ZERO).unwrap();
        for d in [0.0f32, 3.0, 8.0, 12.0] {
            let old = ((14.0 * 0.95 - 1.1 * d) / 15.0).max(0.0);
            assert!(((level * (1.0 - d / reach)).max(0.0) - old).abs() < 1e-5, "{d}");
        }
        let flash = Source { gain: 3.0, ..torch };
        assert!((flash.reach() - 2.0 * torch.reach()).abs() < 1e-4);
    }

    /// The shader weighs colours by their luma, which is the light's gain
    /// times its fade, so a coloured light is as bright as a white one.
    #[test]
    fn a_packed_colour_carries_the_gain_as_its_luma() {
        let blue = Source { color: [0.2, 0.5, 1.0], ..source(Kind::Dropped, 4.0, 10.0) };
        for (gain, fade) in [(1.0, 1.0), (1.0, 0.5), (2.5, 0.8)] {
            let [at, [r, g, b, _]] = pack(&Source { gain, ..blue }, fade, DVec3::new(1.0, 60.0, 0.0)).unwrap();
            assert_eq!(&at[..3], &[3.0, 4.0, 0.0]);
            assert!((0.2126 * r + 0.7152 * g + 0.0722 * b - gain * fade).abs() < 1e-5);
            assert!((r / b - 0.2).abs() < 1e-5);
        }
        assert!(pack(&blue, 0.0, DVec3::ZERO).is_none());
    }

    #[test]
    fn the_gather_keeps_the_nearest_and_brightest() {
        let mut gather = Gather::new(DVec3::new(0.0, 64.0, 0.0));
        for i in 0..100 {
            gather.add(source(Kind::Dropped, f64::from(i), 8.0));
        }
        gather.add(source(Kind::Dropped, RANGE + 1.0, 15.0));
        gather.add(Source { gain: 0.0, ..source(Kind::Dropped, 0.0, 15.0) });
        // A bright light a little farther off beats a dim one nearer.
        gather.add(source(Kind::Body, 24.0, 15.0));
        let best = gather.finish();
        assert_eq!(best.len(), SOURCES);
        assert_eq!(best[0].at.x, 0.0);
        assert!(best.iter().any(|s| s.kind == Kind::Body));
        let dropped: Vec<_> = best.iter().filter(|s| s.kind == Kind::Dropped).map(|s| s.at.x).collect();
        assert!(dropped.is_sorted());
        assert_eq!(dropped.len(), SOURCES - 1);
        assert!(best.iter().all(|s| s.at.x < RANGE && s.gain > 0.0));
    }

    fn shown(view: &View) -> Vec<(f64, f32, bool)> {
        view.shown.iter().flatten().map(|s| (s.source.at.x, s.fade, s.wanted)).collect()
    }

    #[test]
    fn lights_fade_in_and_out_and_never_pass_the_limit() {
        let mut view = View::default();
        let many: Vec<_> = (0..12).map(|i| source(Kind::Dropped, f64::from(i) * 2.0, 10.0)).collect();
        // A new view shows its lights in full.
        view.follow(&many, None);
        assert_eq!(shown(&view).len(), MAX);
        assert!(shown(&view).iter().all(|&(x, fade, _)| fade == 1.0 && x < 16.0));
        // The nearest goes: it fades out where it was, and nothing takes
        // its place until it has.
        view.follow(&many[1..], Some(0.1));
        let gone = shown(&view).into_iter().find(|s| s.0 == 0.0).unwrap();
        assert!(!gone.2 && (gone.1 - (1.0 - 0.1 / FADE_OUT)).abs() < 1e-5);
        assert_eq!(shown(&view).len(), MAX);
        for _ in 0..4 {
            view.follow(&many[1..], Some(0.1));
        }
        // The ninth came in once there was room, from dark.
        let now = shown(&view);
        assert_eq!(now.len(), MAX);
        let ninth = now.iter().find(|s| s.0 == 16.0).unwrap();
        assert!(ninth.1 > 0.0 && ninth.1 < 1.0 && ninth.2);
        let mut lights = [[0.0; 4]; 2 * MAX];
        view.write(DVec3::ZERO, &mut lights);
        assert!(lights.chunks(2).all(|l| l[1][3] > 0.0));
    }

    #[test]
    fn a_light_follows_its_source_and_a_flash_comes_at_once() {
        let mut view = View::default();
        view.follow(&[source(Kind::Shot, 0.0, 12.0), source(Kind::Shot, 6.0, 12.0)], None);
        // Both move a block and a half: each keeps its own light.
        view.follow(&[source(Kind::Shot, 7.5, 12.0), source(Kind::Shot, 1.5, 12.0)], Some(0.05));
        let now = shown(&view);
        assert_eq!(now.len(), 2);
        assert!(now.iter().all(|&(_, fade, wanted)| fade == 1.0 && wanted));
        // A flash is whole at once; any other light comes in slowly.
        let flash = Source { gain: 3.0, ..source(Kind::Flash, 20.0, 15.0) };
        view.follow(
            &[source(Kind::Shot, 9.0, 12.0), source(Kind::Shot, 3.0, 12.0), flash, source(Kind::Held, 30.0, 14.0)],
            Some(0.05),
        );
        let now = shown(&view);
        assert!(now.iter().any(|&(x, fade, _)| x == 20.0 && fade == 1.0));
        assert!(now.iter().any(|&(x, fade, _)| x == 30.0 && (fade - 0.05 / FADE_IN).abs() < 1e-5));
    }

    #[test]
    fn lamps_in_the_hand_give_their_blocks_light() {
        let level = |name: &str| item_light(Item::from_name(name).unwrap_or_else(|| panic!("{name}"))).map(|l| l.0);
        assert_eq!(level("torch"), Some(14.0));
        assert_eq!(level("lantern"), Some(15.0));
        assert_eq!(level("soul torch"), Some(10.0));
        assert_eq!(level("glowstone"), Some(15.0));
        assert_eq!(level("stone"), None);
        assert_eq!(item_light(Item::LAVA_BUCKET).map(|l| l.0), Some(15.0));
        let soul = item_light(Item::from_name("soul lantern").unwrap()).unwrap().1;
        assert!(soul[2] > soul[0] && soul.iter().fold(0.0f32, |a, &b| a.max(b)) == 1.0);
    }

    #[test]
    fn the_main_hand_is_on_the_right() {
        let eye = DVec3::new(100.0, 64.0, -20.0);
        // Facing +X, the right hand is on +Z.
        let [main, off] = hands(eye, 0.0, false, true);
        assert!(main.z > eye.z && off.z < eye.z && main.x > eye.x && main.y < eye.y);
        assert_eq!(hands(eye, 0.0, true, true), [off, main]);
        let [outside, _] = hands(eye, 0.0, false, false);
        assert!(outside.y < main.y);
    }
}
