//! v1.6 Track 5: a scoreboard too large for one state snapshot goes to a
//! guest in ordered [`Packet::ScoreboardPart`]s, one per host tick, as the
//! inventory's parts go. Java's server sends a scoreboard as many small
//! packets (an objective, a score, a team each); here the guest replaces
//! its copy whole, once the last part of one revision has arrived.

use serde_json::Value;
use voxelcraft::lan::{MAX_FRAME, MAX_SCOREBOARD_BYTES, Packet, SCOREBOARD_PART_BYTES};

/// A scoreboard larger than this goes in parts, leaving the snapshot room
/// for everything else.
pub(super) const INLINE_BYTES: usize = MAX_FRAME / 4;

/// The host's parts of one scoreboard revision for one guest.
#[derive(Default)]
pub(super) struct Sender {
    remaining: std::vec::IntoIter<u8>,
    revision: u64,
}

impl Sender {
    /// Parts of a revision are still to go.
    pub(super) fn sending(&self) -> bool {
        self.remaining.len() > 0
    }

    /// Starts sending `board` of `revision`; a revision already being sent
    /// is finished first. A scoreboard over [`MAX_SCOREBOARD_BYTES`] isn't
    /// sent.
    pub(super) fn start(&mut self, revision: u64, board: &Value) {
        if self.sending() {
            return;
        }
        let bytes = serde_json::to_vec(board).unwrap_or_default();
        if !bytes.is_empty() && bytes.len() <= MAX_SCOREBOARD_BYTES {
            self.remaining = bytes.into_iter();
            self.revision = revision;
        }
    }

    /// The next part, with the revision it completes when it is the last.
    pub(super) fn next(&mut self) -> Option<(Packet, Option<u64>)> {
        if !self.sending() {
            return None;
        }
        let bytes: Vec<u8> = self.remaining.by_ref().take(SCOREBOARD_PART_BYTES).collect();
        let last = self.remaining.len() == 0;
        Some((Packet::ScoreboardPart { last, bytes }, last.then_some(self.revision)))
    }
}

/// The guest's parts so far.
#[derive(Default)]
pub(super) struct Receiver {
    pending: Vec<u8>,
}

impl Receiver {
    /// Adds a part: `Ok(Some(board))` when it was the last, `Err` when the
    /// parts are too large or aren't a scoreboard.
    pub(super) fn push(&mut self, last: bool, bytes: &[u8]) -> Result<Option<Value>, ()> {
        if self.pending.len() + bytes.len() > MAX_SCOREBOARD_BYTES {
            self.pending.clear();
            return Err(());
        }
        self.pending.extend_from_slice(bytes);
        if !last {
            return Ok(None);
        }
        let whole = std::mem::take(&mut self.pending);
        match serde_json::from_slice::<Value>(&whole) {
            Ok(board) if board.is_object() => Ok(Some(board)),
            _ => Err(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use voxelcraft::scoreboard::{Criterion, Scoreboard};

    /// A scoreboard of thousands of holders with long names: far over a
    /// frame as JSON.
    fn big_board() -> Scoreboard {
        let mut board = Scoreboard::default();
        board.add_objective("o", Criterion::from_name("dummy").unwrap(), "o");
        board.set_display(voxelcraft::scoreboard::DisplaySlot::List, Some("o"));
        for i in 0..4000 {
            let name = format!("#holder-{i:05}-{}", "x".repeat(60));
            board.set(&name, "o", i, Some(&"display ".repeat(8).into()));
        }
        board
    }

    #[test]
    fn a_scoreboard_over_a_frame_reaches_the_guest_in_parts() {
        let board = big_board();
        let json = board.display_view().to_json();
        let size = serde_json::to_vec(&json).unwrap().len();
        assert!(size > MAX_FRAME, "{size} bytes fit one frame");
        let mut sender = Sender::default();
        let mut receiver = Receiver::default();
        sender.start(7, &json);
        let mut parts = 0;
        let mut done = None;
        while let Some((packet, finished)) = sender.next() {
            // Each part is one frame, through the wire format.
            let wire = packet.encode().unwrap();
            assert!(wire.len() - 4 <= MAX_FRAME);
            let Packet::ScoreboardPart { last, bytes } = Packet::decode(&wire[4..]).unwrap() else { panic!() };
            parts += 1;
            if let Some(board) = receiver.push(last, &bytes).unwrap() {
                done = Some(board);
            }
            assert_eq!(finished.is_some(), last);
            if let Some(revision) = finished {
                assert_eq!(revision, 7);
            }
        }
        assert!(parts > 1);
        let applied = Scoreboard::from_json(&done.expect("the whole scoreboard"));
        assert_eq!(applied, board.display_view());
        assert!(!sender.sending());
    }

    #[test]
    fn parts_that_are_not_a_scoreboard_are_refused() {
        let mut receiver = Receiver::default();
        assert_eq!(receiver.push(false, b"[1,"), Ok(None));
        assert_eq!(receiver.push(true, b"2]"), Err(()));
        assert_eq!(receiver.push(true, b"{}"), Ok(Some(serde_json::json!({}))));
    }
}
