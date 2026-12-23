//! v1.14 Track 7: how long each guest's messages take, for the Tab list's
//! bars (`ServerCommonPacketListenerImpl.keepConnectionAlive`,
//! Java 26.4.1). Every 15 seconds the host sends a guest a number, the
//! guest sends it straight back, and the time that took joins a running
//! average. LAN tag 37 carries both, and the averages to every guest.

use std::io;
use std::time::{Duration, Instant};

use super::{MAX_PLAYER_LIST, Reader, bad, string};

/// LAN tag 37's first byte: a [`super::Packet::KeepAlive`] or a
/// [`super::Packet::Latencies`].
const KEEP_ALIVE: u8 = 0;
const LATENCIES: u8 = 1;

/// `KEEP_ALIVE_LIMIT_MS`.
const EVERY: Duration = Duration::from_millis(15_000);

/// `PlayerList.SEND_PLAYER_INFO_INTERVAL`: the averages go to everyone
/// after this many ticks.
pub const SEND_TICKS: u32 = 600;

/// One guest's round trips, measured on the host.
#[derive(Clone, Debug)]
pub struct RoundTrip {
    sent: Instant,
    /// The number sent, until it comes back.
    pending: Option<u64>,
    next: u64,
    /// The average, in milliseconds.
    latency: u32,
}

impl RoundTrip {
    /// A guest that joined at `now`; the first number goes out 15 seconds
    /// later.
    pub fn new(now: Instant) -> Self {
        Self { sent: now, pending: None, next: 1, latency: 0 }
    }

    pub fn latency(&self) -> u32 {
        self.latency
    }

    /// The number to send at `now`, when it is time. Nothing more goes out
    /// until the last one is back.
    pub fn due(&mut self, now: Instant) -> Option<u64> {
        if self.pending.is_some() || now.duration_since(self.sent) < EVERY {
            return None;
        }
        let id = self.next;
        self.next += 1;
        (self.sent, self.pending) = (now, Some(id));
        Some(id)
    }

    /// The guest sent `id` back (`handleKeepAlive`). Any other number is
    /// ignored, so a guest can't shorten its own time by guessing ahead.
    pub fn answered(&mut self, id: u64, now: Instant) {
        if self.pending != Some(id) {
            return;
        }
        self.pending = None;
        let time = now.duration_since(self.sent).as_millis().min(u128::from(u32::MAX / 4)) as u32;
        self.latency = (self.latency * 3 + time) / 4;
    }
}

pub(super) fn write_keep_alive(out: &mut Vec<u8>, id: u64) {
    out.extend([super::LATENCY_TAG, KEEP_ALIVE]);
    out.extend_from_slice(&id.to_le_bytes());
}

pub(super) fn write_latencies(out: &mut Vec<u8>, list: &[(String, u32)]) -> io::Result<()> {
    if list.len() > MAX_PLAYER_LIST || list.iter().any(|(name, _)| name.len() > 24) {
        return Err(bad("invalid latency list"));
    }
    out.extend([super::LATENCY_TAG, LATENCIES]);
    out.extend_from_slice(&(list.len() as u16).to_le_bytes());
    for (name, latency) in list {
        string(out, name);
        out.extend_from_slice(&latency.to_le_bytes());
    }
    Ok(())
}

pub(super) fn read(r: &mut Reader<'_>) -> io::Result<super::Packet> {
    match r.u8()? {
        KEEP_ALIVE => Ok(super::Packet::KeepAlive(r.u64()?)),
        LATENCIES => {
            let count = usize::from(r.u16()?);
            if count > MAX_PLAYER_LIST {
                return Err(bad("invalid latency list"));
            }
            let list = (0..count).map(|_| Ok((r.text(24)?, r.u32()?))).collect::<io::Result<_>>()?;
            Ok(super::Packet::Latencies(list))
        }
        _ => Err(bad("invalid latency packet")),
    }
}

#[cfg(test)]
mod tests {
    use super::super::Packet;
    use super::*;

    /// 15 seconds between numbers, one at a time, and
    /// `(latency * 3 + time) / 4`.
    #[test]
    fn a_guests_round_trips_are_averaged_as_javas_are() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let mut trip = RoundTrip::new(start);
        assert_eq!(trip.due(at(14_999)), None);
        let first = trip.due(at(15_000)).unwrap();
        assert_eq!(trip.due(at(40_000)), None, "the last one isn't back");
        trip.answered(first, at(15_200));
        assert_eq!(trip.latency(), 50);
        let second = trip.due(at(30_000)).unwrap();
        assert_ne!(first, second);
        trip.answered(first, at(30_010));
        assert_eq!(trip.latency(), 50, "an old number says nothing");
        trip.answered(second, at(30_400));
        assert_eq!(trip.latency(), 137);
        trip.answered(second, at(30_400));
        assert_eq!(trip.latency(), 137, "and neither does one twice");
    }

    #[test]
    fn the_packets_round_trip_within_their_bounds() {
        let bytes = Packet::KeepAlive(7).encode().unwrap();
        assert_eq!(bytes[4..6], [37, 0]);
        assert!(matches!(Packet::decode(&bytes[4..]), Ok(Packet::KeepAlive(7))));
        let list = vec![("Alex".to_string(), 12), ("Steve".to_string(), 1500)];
        let bytes = Packet::Latencies(list.clone()).encode().unwrap();
        assert!(matches!(Packet::decode(&bytes[4..]), Ok(Packet::Latencies(l)) if l == list));
        assert!(Packet::decode(&bytes[4..bytes.len() - 1]).is_err(), "cut short");
        assert!(Packet::decode(&[37, 2]).is_err());
        assert!(Packet::Latencies(vec![("x".repeat(25), 0)]).encode().is_err());
        assert!(Packet::Latencies(vec![("x".into(), 0); MAX_PLAYER_LIST + 1]).encode().is_err());
        assert!(Packet::decode(&[37, 1, 0xff, 0xff]).is_err(), "more players than a list holds");
    }
}
