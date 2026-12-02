//! v1.0 second gap round R7 (GEN-06): map images for LAN clients, from
//! the desktop host and (R7c) the headless one.
//!
//! Java's server sends `ClientboundMapItemDataPacket` for every map a
//! player carries (`MapItem.inventoryTick` → `MapItemSavedData
//! .getUpdatePacket`, per `HoldingPlayer`) and for maps in item frames the
//! player tracks (`ServerEntity.sendChanges` every 10 ticks). Each packet
//! carries the map's markers and Java's `MapPatch`, the rectangle of
//! colours that changed since that player's last packet. The host keeps
//! what it last sent each client per map and sends the same.

use std::collections::BTreeMap;

use crate::lan::{MAX_MAP_DECORATIONS, MapPacket};
use crate::world::maps::{Decoration, MapData};
use crate::world::terrain::Dimension;

/// Maps a client has, as last sent.
#[derive(Default)]
pub struct Sent {
    maps: BTreeMap<u32, MapData>,
}

impl Sent {
    /// What changed in map `id` since this client's last packet, if
    /// anything did. The first packet carries the whole image.
    pub fn update(&mut self, id: u32, map: &MapData) -> Option<MapPacket> {
        let old = self.maps.get(&id);
        if old == Some(map) {
            return None;
        }
        let blank = vec![0u8; 16384];
        let before = old.map_or(&blank, |m| &m.colors);
        let patch = patch(before, &map.colors, old.is_none());
        self.maps.insert(id, map.clone());
        Some(packet(id, map, patch))
    }

    /// Forgets maps the client no longer carries or sees, so a map coming
    /// back is sent whole (Java's `HoldingPlayer` is dropped likewise).
    pub fn retain(&mut self, keep: impl Fn(u32) -> bool) {
        self.maps.retain(|&id, _| keep(id));
    }
}

/// The smallest rectangle holding every colour that differs (all of it
/// when `whole`), as Java's `MapItemSavedData.HoldingPlayer.createPatch`.
fn patch(before: &[u8], now: &[u8], whole: bool) -> Option<(u8, u8, u8, u8, Vec<u8>)> {
    let (mut x0, mut z0, mut x1, mut z1) = (128usize, 128usize, 0usize, 0usize);
    for z in 0..128 {
        for x in 0..128 {
            let i = x + z * 128;
            if whole || before.get(i) != now.get(i) {
                x0 = x0.min(x);
                z0 = z0.min(z);
                x1 = x1.max(x);
                z1 = z1.max(z);
            }
        }
    }
    if x0 > x1 {
        return None;
    }
    let (w, h) = (x1 - x0 + 1, z1 - z0 + 1);
    let mut colors = Vec::with_capacity(w * h);
    for z in z0..=z1 {
        colors.extend_from_slice(&now[x0 + z * 128..=x1 + z * 128]);
    }
    Some((x0 as u8, z0 as u8, w as u8, h as u8, colors))
}

fn packet(id: u32, map: &MapData, patch: Option<(u8, u8, u8, u8, Vec<u8>)>) -> MapPacket {
    MapPacket {
        id,
        scale: map.scale,
        dimension: match map.dimension {
            Dimension::Overworld => 0,
            Dimension::Nether => 1,
            Dimension::End => 2,
        },
        center: (map.center.x, map.center.y),
        tracking: map.tracking,
        unlimited: map.unlimited,
        locked: map.locked,
        decorations: map
            .decorations
            .iter()
            .take(MAX_MAP_DECORATIONS)
            .map(|d| {
                (d.kind.chars().take(32).collect(), d.x, d.z, d.rotation, d.name.as_str().unwrap_or("").to_owned())
            })
            .collect(),
        patch,
    }
}

/// A client's copy of map `p.id` after the packet: a new map takes the
/// header; the patch lands on the image; the markers are replaced.
pub fn apply(maps: &mut BTreeMap<u32, MapData>, p: &MapPacket) {
    let dimension = match p.dimension {
        1 => Dimension::Nether,
        2 => Dimension::End,
        _ => Dimension::Overworld,
    };
    let map = maps
        .entry(p.id)
        .or_insert_with(|| MapData::fresh(p.center.0, p.center.1, p.scale, dimension, p.tracking, p.unlimited));
    map.center = glam::IVec2::new(p.center.0, p.center.1);
    map.scale = p.scale;
    map.dimension = dimension;
    map.tracking = p.tracking;
    map.unlimited = p.unlimited;
    map.locked = p.locked;
    map.decorations = p
        .decorations
        .iter()
        .map(|(kind, x, z, rotation, name)| Decoration {
            kind: kind.clone(),
            x: *x,
            z: *z,
            rotation: *rotation,
            name: crate::inventory::StackName::new(name).unwrap_or_default(),
        })
        .collect();
    if let Some((x, z, w, h, colors)) = &p.patch {
        map.colors.resize(16384, 0);
        for row in 0..*h as usize {
            for col in 0..*w as usize {
                let (cx, cz) = (*x as usize + col, *z as usize + row);
                if cx < 128 && cz < 128 {
                    map.colors[cx + cz * 128] = colors[col + row * *w as usize];
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A client gets the whole image first, then only the changed
    /// rectangle and the markers, and ends up with the host's map.
    #[test]
    fn clients_rebuild_the_hosts_map_from_patches() {
        let mut host = MapData::fresh(0, 0, 0, Dimension::Overworld, true, false);
        host.colors[5 + 7 * 128] = 33;
        let mut sent = Sent::default();
        let mut client = BTreeMap::new();
        let first = sent.update(9, &host).expect("first packet");
        assert_eq!(first.patch.as_ref().map(|p| (p.2, p.3)), Some((128, 128)));
        apply(&mut client, &first);
        assert_eq!(client[&9], host);
        assert!(sent.update(9, &host).is_none(), "nothing changed");
        host.colors[40 + 50 * 128] = 12;
        host.colors[42 + 51 * 128] = 18;
        host.decorations.push(Decoration {
            kind: "player".into(),
            x: 3.0,
            z: -4.0,
            rotation: 90.0,
            name: Default::default(),
        });
        // v1.1 Track 1 (AUT-04c): a banner marker's name goes with it.
        host.decorations.push(Decoration {
            kind: "banner_red".into(),
            x: 10.5,
            z: -4.5,
            rotation: 180.0,
            name: crate::inventory::StackName::new("Home").unwrap(),
        });
        let next = sent.update(9, &host).expect("a change");
        assert_eq!(next.patch.as_ref().map(|p| (p.0, p.1, p.2, p.3)), Some((40, 50, 3, 2)));
        // Through the wire format too.
        let frame = crate::lan::Packet::Map(Box::new(next)).encode().unwrap();
        let crate::lan::Packet::Map(decoded) = crate::lan::Packet::decode(&frame[4..]).unwrap() else {
            panic!("a map packet")
        };
        apply(&mut client, &decoded);
        assert_eq!(client[&9], host);
        sent.retain(|_| false);
        assert!(sent.update(9, &host).is_some_and(|p| p.patch.is_some_and(|p| p.2 == 128)), "sent whole again");
    }
}
