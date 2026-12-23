//! v1.14 Track 6: what a stack's own components do on a guest's own screen,
//! through a real dedicated server and a windowless guest.
use super::appearance_tests::{pair, send};
use voxelcraft::agent::item_argument;

/// `ClientboundUpdateAttributesPacket`: Java's client has its equipment's
/// modifiers, so its hearts, its speed and its reach are the server's.
#[test]
fn a_guest_has_what_its_own_stacks_add() {
    let (dir, mut host, mut guest) = pair("own-attributes");
    let club = item_argument::parse(
        "stick[attribute_modifiers=[\
         {type:\"max_health\",amount:20,operation:\"add_value\",id:\"a:b\",slot:\"mainhand\"},\
         {type:\"movement_speed\",amount:0.5,operation:\"add_multiplied_total\",id:\"a:b\",slot:\"mainhand\"},\
         {type:\"block_interaction_range\",amount:2,operation:\"add_value\",id:\"a:b\",slot:\"mainhand\"}]]",
    )
    .unwrap();
    let agent = &mut host.agents.players.get_mut("Alex").unwrap().agent;
    agent.session.inventory = Default::default();
    agent.selected = 0;
    agent.session.inventory.slots[0] = Some(club);
    agent.session.sync_gear(0);
    agent.session.vitals.health = 36.0;
    let speed = agent.session.player.speed_attribute;
    assert!(speed.is_some());
    // Twice: every state replaces the last one's.
    for _ in 0..2 {
        send(&mut host, &mut guest);
        assert_eq!(guest.session.inventory.get(0), Some(club));
        assert_eq!((guest.session.vitals.health, guest.session.vitals.max_health()), (36.0, 40.0));
        assert_eq!(guest.session.player.speed_attribute, speed);
        assert_eq!(guest.session.block_reach(), 6.5);
    }
    // Another slot is picked here before the host hears of it.
    guest.body.actions.selected = 1;
    guest.tick_lan_client();
    assert_eq!(guest.session.player.speed_attribute, None);
    assert_eq!(guest.session.block_reach(), 4.5);
    drop((guest, host));
    let _ = std::fs::remove_dir_all(dir);
}
