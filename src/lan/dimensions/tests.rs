use super::*;
use crate::world::custom_dimension::{MAX_ID, MAX_TEXT};
use crate::world::world_type::WorldKind;
use serde_json::json;

const ID: &str = "maps:rooms/one_blue_room";

fn definitions() -> Packet {
    let level = json!({"type":"overworld", "generator":WorldKind::Debug.to_json()});
    Packet::Dimensions(json!({ID:level}).to_string())
}

fn welcome(name: &str) -> Packet {
    Packet::Welcome { seed: 17, generation: 1, dimension: name.into(), id: 9, options: Default::default() }
}

#[test]
fn dimensions_use_a_version_and_an_exact_utf8_byte_count() {
    for text in [String::new(), "é".repeat(MAX_TEXT / 2)] {
        let frame = Packet::Dimensions(text.clone()).encode().unwrap();
        let bytes = &frame[4..];
        assert_eq!(&bytes[..2], [43, 1]);
        assert_eq!(&bytes[2..4], (text.len() as u16).to_le_bytes());
        assert!(matches!(Packet::decode(bytes), Ok(Packet::Dimensions(received)) if received == text));
        assert!(Packet::decode(&bytes[..bytes.len() - 1]).is_err());
        assert!(Packet::decode(&[bytes, &[0]].concat()).is_err());
    }
    let large = "x".repeat(MAX_TEXT + 1);
    assert!(Packet::Dimensions(large.clone()).encode().is_err());
    let header = [43, 1, (large.len() & 255) as u8, (large.len() >> 8) as u8];
    assert!(Packet::decode(&[&header[..], large.as_bytes()].concat()).is_err());
    for bytes in [&[43, 0, 0, 0][..], &[43, 2, 0, 0], &[43, 1, 1, 0, 255], &[43, 1, 255, 255]] {
        assert!(Packet::decode(bytes).is_err());
    }
    let name = format!("maps:{}", "x".repeat(MAX_ID - 5));
    let frame = welcome(&name).encode().unwrap();
    assert!(matches!(Packet::decode(&frame[4..]), Ok(Packet::Welcome { dimension, .. }) if dimension == name));
    assert!(welcome(&(name + "x")).encode().is_err());
    assert!(welcome("").encode().is_err());
}

#[test]
fn a_guest_checks_the_hosts_definitions_as_pack_data_before_accepting_a_level() {
    for text in [
        "bad json",
        "null",
        r#"{"bad:../file":{"type":"overworld","generator":{"type":"debug"}}}"#,
        r#"{"minecraft:overworld":{"type":"overworld","generator":{"type":"debug"}}}"#,
        r#"{"maps:room":{"type":"the_end","generator":{"type":"debug"}}}"#,
        r#"{"maps:room":{"type":"overworld","generator":{"type":"noise","settings":"maps:custom"}}}"#,
    ] {
        let mut remote = Remote::default();
        assert!(remote.receive(vec![Packet::Dimensions(text.into()), welcome("overworld")]).is_err(), "{text}");
        assert!(remote.registry.is_none() && remote.welcome.is_none());
    }

    // A name known locally or by a previous connection is not enough.
    let mut remote = Remote::default();
    assert!(remote.receive(vec![Packet::Dimensions(String::new()), welcome(ID)]).is_err());
    assert!(remote.welcome.is_none());
}

#[test]
fn definitions_are_required_once_then_only_a_welcome_changes_levels() {
    let state = || Packet::State(json!({"dimension":ID,"seed":17}));
    let chunk = || Packet::Chunk {
        pos: glam::IVec3::ZERO,
        data: Arc::new(crate::world::chunk::ChunkData::Uniform(crate::world::block::Block::AIR)),
    };
    for packets in [
        vec![welcome("overworld")],
        vec![chunk(), definitions()],
        vec![definitions(), state()],
        vec![definitions(), chunk(), welcome(ID)],
        vec![definitions(), definitions()],
        vec![definitions(), welcome(ID), definitions()],
        vec![definitions(), welcome("overworld"), state()],
        vec![definitions(), welcome(ID), Packet::State(json!({"dimension":ID,"seed":18}))],
    ] {
        assert!(Remote::default().receive(packets).is_err());
    }

    let mut remote = Remote::default();
    assert!(remote.receive(vec![definitions()]).unwrap().is_empty());
    assert!(remote.welcome.is_none());
    let play = remote.receive(vec![welcome(ID), chunk(), state(), welcome("end")]).unwrap();
    assert!(matches!(
        play[..],
        [Packet::Welcome { .. }, Packet::Chunk { .. }, Packet::State(_), Packet::Welcome { .. }]
    ));
    assert_eq!(remote.welcome.as_ref().unwrap().dimension, Dimension::End);
    assert!(remote.receive(vec![welcome(ID), state()]).is_ok());
    assert_eq!(remote.welcome.as_ref().unwrap().dimension.name(), ID);
}

#[test]
fn a_guest_accepts_every_released_worldgen_and_generation_13() {
    for generation in 1..=13 {
        let p = Packet::Welcome { seed: 17, generation, dimension: ID.into(), id: 9, options: Default::default() };
        let frame = p.encode().unwrap();
        let mut remote = Remote::default();
        remote.receive(vec![definitions(), Packet::decode(&frame[4..]).unwrap()]).unwrap();
        assert_eq!(remote.welcome.as_ref().unwrap().generation, generation);
    }
}

#[test]
fn travel_cannot_change_the_generator_version_world_or_player() {
    let mut remote = Remote::default();
    remote.receive(vec![definitions(), welcome("overworld")]).unwrap();
    for (seed, generation, id, structures) in [(18, 1, 9, true), (17, 2, 9, true), (17, 1, 10, true), (17, 1, 9, false)]
    {
        let options = Arc::new(WorldOptions { structures, ..Default::default() });
        let travel = Packet::Welcome { seed, generation, dimension: ID.into(), id, options };
        assert!(remote.receive(vec![travel]).is_err());
        assert_eq!(remote.welcome.as_ref().unwrap().dimension, Dimension::Overworld);
    }
    for generation in [0, Generation::LATEST.number() + 1] {
        let first = Packet::Welcome { seed: 17, generation, dimension: ID.into(), id: 9, options: Default::default() };
        assert!(Remote::default().receive(vec![definitions(), first]).is_err());
    }
}
