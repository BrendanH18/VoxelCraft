//! One immutable set of dimension definitions per connection. Only the
//! joining side parses them. In particular, a packet from a guest must
//! never consume a permanent dimension handle on the server.

use std::io;
use std::sync::Arc;

use super::{Connection, Packet, bad};
use crate::world::custom_dimension::Registry;
use crate::world::terrain::{Dimension, Generation, Generator};
use crate::world::world_type::WorldOptions;

/// Version of tag 43's resolved data, independent of the frame protocol.
pub(super) const VERSION: u8 = 1;

/// Look up a wire or saved name in this world's snapshot, even if another
/// game in the same process has since changed the active names.
pub(super) fn resolve(registry: &Registry, name: &str) -> Option<Dimension> {
    Dimension::BUILTINS.into_iter().chain(registry.custom().iter().copied()).find(|d| d.name() == name)
}

impl Connection {
    /// Both hosts send this pair on admission, including an empty registry.
    /// A later trip only sends the destination's Welcome.
    pub fn send_login(
        &mut self,
        registry: &Registry,
        generator: &Generator,
        dimension: Dimension,
        id: u32,
    ) -> io::Result<()> {
        self.send(Packet::Dimensions(registry.text().to_owned()))?;
        self.send(Packet::welcome(generator, dimension, id))
    }

    /// A guest's checked copy, available with the first Welcome. The game
    /// installs this on its own thread, never while reading socket data.
    pub fn host_dimensions(&self) -> Option<&Registry> {
        let remote = &self.joining.as_ref()?.world;
        remote.welcome.as_ref()?;
        remote.registry.as_ref()
    }

    /// Resolve a Welcome against this connection, without falling back to
    /// definitions left by another host or a local pack.
    pub fn host_dimension(&self, name: &str) -> Option<Dimension> {
        resolve(self.host_dimensions()?, name)
    }
}

#[derive(Default)]
pub(super) struct Remote {
    registry: Option<Registry>,
    welcome: Option<Welcome>,
}

struct Welcome {
    seed: u64,
    generation: u8,
    id: u32,
    options: Arc<WorldOptions>,
    dimension: Dimension,
}

impl Remote {
    /// After Guest Mods, only Dimensions, then Welcome, can start play.
    /// Validate in order even when several frames arrive in a single poll.
    pub(super) fn receive(&mut self, mut packets: Vec<Packet>) -> io::Result<Vec<Packet>> {
        if self.registry.is_none() {
            match packets.first() {
                None => return Ok(packets),
                Some(Packet::Disconnect(_)) => {
                    packets.truncate(1);
                    return Ok(packets);
                }
                Some(Packet::Dimensions(text)) => {
                    self.registry = Some(
                        Registry::from_text(text)
                            .map_err(|e| bad(&format!("invalid server dimensions: {}", super::mods::clean(&e))))?,
                    );
                    packets.remove(0);
                }
                _ => return Err(bad("expected server dimension definitions")),
            }
        }

        for (index, packet) in packets.iter().enumerate() {
            match packet {
                Packet::Disconnect(_) => {
                    packets.truncate(index + 1);
                    break;
                }
                Packet::HostMods(_) | Packet::GuestMods(_) | Packet::Hello { .. } | Packet::Dimensions(_) => {
                    return Err(bad("unexpected login packet"));
                }
                Packet::Welcome { seed, generation, id, options, dimension } => {
                    let dimension = resolve(self.registry.as_ref().unwrap(), dimension)
                        .ok_or_else(|| bad("unknown server dimension"))?;
                    if !(1..=Generation::LATEST.number()).contains(generation) {
                        return Err(bad("unknown server world generation"));
                    }
                    if let Some(w) = &self.welcome
                        && (w.seed != *seed || w.generation != *generation || w.id != *id || w.options != *options)
                    {
                        return Err(bad("server changed world during travel"));
                    }
                    self.welcome = Some(Welcome {
                        seed: *seed,
                        generation: *generation,
                        id: *id,
                        options: options.clone(),
                        dimension,
                    });
                }
                _ if self.welcome.is_none() => return Err(bad("expected server welcome")),
                Packet::State(state) => {
                    let w = self.welcome.as_ref().unwrap();
                    // The headless harness omits the seed. Both hosts name
                    // the level, and send a Welcome before its first chunk.
                    if state["dimension"].as_str() != Some(w.dimension.name())
                        || state.get("seed").is_some_and(|s| s.as_u64() != Some(w.seed))
                    {
                        return Err(bad("server state does not match the welcomed level"));
                    }
                }
                _ => {}
            }
        }
        Ok(packets)
    }
}

#[cfg(test)]
mod tests;
