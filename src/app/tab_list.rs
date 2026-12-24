//! v1.14 Track 7: the Tab list's players (`PlayerTabOverlay`,
//! Java 26.4.1): the face beside each name and the bars of each one's
//! latency, which the host measures ([`voxelcraft::lan::latency`]).
//! [`super::scoreboard`] draws the list around them.

use std::collections::BTreeMap;
use std::sync::OnceLock;
use std::time::Instant;

use voxelcraft::entity::player_model::ModelParts;
use voxelcraft::entity::player_skin::PlayerSkin;
use voxelcraft::lan::Packet;
use voxelcraft::lan::latency::SEND_TICKS;
use voxelcraft::rules::GameMode;

use super::Game;
use crate::render::ui::Ui;

/// One line of the list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Entry {
    pub name: String,
    pub spectator: bool,
    /// Milliseconds.
    pub latency: u32,
}

/// The latencies the list shows, by name; a player who isn't here (the
/// host, and those playing on its computer) has none.
#[derive(Default)]
pub(super) struct Latencies {
    shown: BTreeMap<String, u32>,
    /// `PlayerList.sendAllPlayerInfoIn`.
    ticks: u32,
}

impl Latencies {
    /// On a guest: the host's list.
    pub fn receive(&mut self, list: Vec<(String, u32)>) {
        self.shown = list.into_iter().collect();
    }
}

/// A face as [`Ui`] rectangles: the skin's 8 × 8 pixels with the hat's over
/// them, a run of one colour in a row as one.
type Face = Vec<([u8; 3], [u8; 4])>;

fn face_of(texel: impl Fn(usize, usize) -> [u8; 4]) -> Face {
    let mut out = Face::new();
    // The head's front, then the hat's (`PlayerFaceExtractor`).
    for u in [8, 40] {
        for y in 0..8u8 {
            for x in 0..8u8 {
                let color = texel(u + usize::from(x), 8 + usize::from(y));
                match out.last_mut() {
                    Some(([x0, y0, w], last)) if *y0 == y && *x0 + *w == x && *last == color => *w += 1,
                    _ => out.push(([x, y, 1], color)),
                }
            }
        }
    }
    out
}

/// Draws the face of `skin` 8 pixels wide, with its hat where `hat` shows
/// it.
fn draw_face(ui: &mut Ui, x: f32, y: f32, skin: &PlayerSkin, hat: bool) {
    // The game's own skin is painted, not read from a file.
    static DEFAULT: OnceLock<Face> = OnceLock::new();
    let own;
    let face = match &skin.image {
        Some(image) => {
            own = face_of(|x, y| image.texel(x, y));
            &own
        }
        None => DEFAULT.get_or_init(|| {
            let pixels = voxelcraft::entity::player_model::skin_pixels();
            face_of(|x, y| std::array::from_fn(|i| pixels[(y * 64 + x) * 4 + i]))
        }),
    };
    let mut pixels = 0;
    for &([px, py, w], color) in face {
        // The first 64 pixels are the head.
        if pixels >= 64 && !hat {
            break;
        }
        pixels += usize::from(w);
        if color[3] > 0 {
            ui.rect(x + f32::from(px), y + f32::from(py), f32::from(w), 1.0, color.map(|c| f32::from(c) / 255.0));
        }
    }
}

/// How many of the five bars `latency` lights (`extractPingIcon`).
pub(super) fn bars(latency: u32) -> usize {
    match latency {
        0..150 => 5,
        150..300 => 4,
        300..600 => 3,
        600..1000 => 2,
        _ => 1,
    }
}

impl Game {
    /// The Tab list's entries: the host's list on a LAN guest that has it,
    /// else every player in the game.
    pub(super) fn tab_entries(&self) -> Vec<Entry> {
        let entry = |name: String, mode: GameMode| Entry {
            latency: self.across.latency.shown.get(&name).copied().unwrap_or(0),
            spectator: mode == GameMode::Spectator,
            name,
        };
        if self.lan.client.is_some()
            && let Some(list) = &self.across.tab
        {
            return list.iter().map(|(name, mode)| entry(name.clone(), *mode)).collect();
        }
        self.player_list().into_iter().map(|(_, name, mode)| entry(name, mode)).collect()
    }

    /// Draws `name`'s face in the Tab list.
    pub(super) fn draw_tab_face(&self, ui: &mut Ui, x: f32, y: f32, name: &str) {
        let me = self.has_host_view() && name == self.lan.profile;
        let parts = if me {
            self.settings.model_parts
        } else {
            self.online_bots().find(|(n, _)| *n == name).map_or(ModelParts::ALL, |(_, b)| b.look.0)
        };
        draw_face(ui, x, y, self.skin_of((!me).then_some(name)), parts.shows(ModelParts::HAT));
    }

    /// Whether this window's own player is one of the game's.
    fn has_host_view(&self) -> bool {
        self.lan.client.is_some() || self.has_host()
    }

    /// Once a tick on the host: measures each guest's round trip, and sends
    /// everyone what was measured (`PlayerList.tick`), a guest that has
    /// just joined at once.
    pub(super) fn tick_latency(&mut self) {
        let now = Instant::now();
        let mut fresh = false;
        for peer in self.lan.peers.iter_mut().filter(|p| p.profile_name().is_some()) {
            fresh |= peer.tick_round_trip(now);
        }
        let latency = &mut self.across.latency;
        latency.ticks += 1;
        let everyone = latency.ticks > SEND_TICKS;
        if everyone {
            latency.ticks = 0;
            latency.shown = self
                .lan
                .peers
                .iter()
                .filter_map(|p| Some((p.profile_name()?.to_owned(), p.latency())))
                .filter(|(_, ms)| *ms > 0)
                .collect();
        }
        if !everyone && !fresh {
            return;
        }
        let list: Vec<(String, u32)> = latency.shown.iter().map(|(n, ms)| (n.clone(), *ms)).collect();
        for peer in &mut self.lan.peers {
            peer.send_latencies(&list, everyone);
        }
    }
}

impl super::lan::Peer {
    /// Starts measuring a guest that has joined (`true`), and sends it the
    /// next number when it is due.
    fn tick_round_trip(&mut self, now: Instant) -> bool {
        let fresh = self.round_trip.is_none();
        let trip = self.round_trip.get_or_insert_with(|| voxelcraft::lan::latency::RoundTrip::new(now));
        if let Some(id) = trip.due(now) {
            self.send(Packet::KeepAlive(id));
        }
        fresh
    }

    fn latency(&self) -> u32 {
        self.round_trip.as_ref().map_or(0, |t| t.latency())
    }

    fn send_latencies(&mut self, list: &[(String, u32)], everyone: bool) {
        if self.round_trip.is_some() && (everyone || !self.latencies_sent) {
            self.latencies_sent = true;
            self.send(Packet::Latencies(list.to_vec()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bars_go_out_at_javas_latencies() {
        let steps = [(0, 5), (149, 5), (150, 4), (299, 4), (300, 3), (599, 3), (600, 2), (999, 2), (1000, 1)];
        for (latency, lit) in steps {
            assert_eq!(bars(latency), lit, "{latency} ms");
        }
    }

    /// The head's front with the hat over it; a hidden hat leaves the head.
    #[test]
    fn a_face_is_the_heads_front_under_the_hat() {
        let texel = |x: usize, y: usize| match (x, y) {
            (8..16, 8..16) => [10, 20, (x - 8) as u8, 255],
            (40..48, 8) => [200, 0, 0, 255],
            (40..48, 9..16) => [0; 4],
            _ => panic!("outside the face: {x} {y}"),
        };
        let face = face_of(texel);
        assert_eq!(face.iter().map(|(r, _)| usize::from(r[2])).sum::<usize>(), 128);
        assert_eq!(face[64], ([0, 0, 8], [200, 0, 0, 255]), "the hat's top row is one run");
        let rects = |hat| {
            let mut ui = Ui::with_scale(320.0, 240.0, 1.0);
            let image =
                voxelcraft::entity::player_skin::decode_png(&voxelcraft::entity::player_skin::test_pattern(false));
            let skin = PlayerSkin { image: image.ok(), ..Default::default() };
            draw_face(&mut ui, 0.0, 0.0, &skin, hat);
            ui.verts.len()
        };
        assert!(rects(false) > 0 && rects(true) >= rects(false));
    }
}
