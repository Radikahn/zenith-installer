//! States that ask whether somebody owns something are entered and left as in the game. The state machine is made up, and
//! only the name of one behaviour looks like such a question.

#[path = "common/states.rs"]
mod common;

use common::*;
use zenith_formats::genesys::Types;
use zenith_formats::sold::states::{asks, refuse};
use zenith_formats::sold::{Lead, Refusal, refuse as refuse_resource};
use zenith_formats::states::{Inside, Parameter, State, StateMachine, Values, Way};
use zenith_formats::{Resource, ResourceId, ResourceType as Kind};

/// A shop, with a state that asks and what comes after a yes.
const SHOP: u32 = 6;
const ASKING: u32 = 7;
const BOUGHT: u32 = 8;
const OURS: u32 = 9_000_001;
const SOLD: u32 = 70_001;

fn game() -> StateMachine {
    let mut machine = made_up();
    let ask = behaviour("ENTITLED X", "Made up");
    let (run, page) = (machine.behaviours[0].id(), machine.behaviours[1].id());
    let state = |number, behaviour, enters: &[u32]| State {
        behaviour,
        entries: vec![zenith_formats::states::Entry {
            name: zenith_formats::states::Name::ENTER,
            into: enters.iter().copied().map(target).collect(),
        }],
        ..State::new(number, "In the shop")
    };
    machine.states.extend([
        State {
            inside: vec![
                Inside { state: ASKING, exits: vec![exit("YES", into(BOUGHT)), exit("NO", out("DENIED"))] },
                Inside { state: BOUGHT, exits: vec![exit("RESUME", out("RESUME"))] },
            ],
            ..state(SHOP, run, &[ASKING])
        },
        State { parameters: vec![parameter("WHAT", "800")], ..state(ASKING, ask.id(), &[]) },
        state(BOUGHT, page, &[]),
    ]);
    machine.behaviours.push(ask);
    let around = machine.state_mut(GAME).unwrap();
    around.inside[0].exits.push(exit("SHOP", into(SHOP)));
    around.inside.push(Inside { state: SHOP, exits: vec![exit("DENIED", into(MENU)), exit("RESUME", into(DRIVING))] });
    machine
}

fn is_sold(lead: Lead) -> Result<bool, Refusal> {
    Ok(lead == Lead::Number(SOLD))
}

fn between(before: &StateMachine, change: impl FnOnce(&mut StateMachine)) -> Result<(), String> {
    let mut after = before.clone();
    change(&mut after);
    refuse(before, &after, &is_sold).map_err(|refused| refused.to_string())
}

#[track_caller]
fn refused(change: impl FnOnce(&mut StateMachine), why: &str) {
    let said = between(&game(), change).expect_err(why);
    assert!(said.contains(why), "{said:?} doesn't say {why:?}");
}

fn lead(machine: &mut StateMachine, network: u32, state: u32, exit: &str, way: Way) {
    machine.set_exit(network, state, name(exit), way).unwrap();
}

#[test]
fn it_goes_by_names() {
    for (name, label) in [("HSB_SIGN_IN", ""), ("PAGE", "Go online"), ("Entitled.X", ""), ("X", "Purchase flow")] {
        assert!(asks(name, label), "{name} {label}");
    }
    for (name, label) in [("PAGE", "Open a screen"), ("RUN CHILD", "Run others"), ("WAIT", "")] {
        assert!(!asks(name, label), "{name} {label}");
    }
}

#[test]
fn others_lead_where_a_mod_wants() {
    between(&game(), |_| ()).unwrap();
    between(&game(), |machine| {
        lead(machine, GAME, MENU, "QUIT", into(DRIVING));
        // Also in a network with one that asks.
        lead(machine, SHOP, BOUGHT, "RESUME", Way::Nowhere);
        lead(machine, GAME, SHOP, "RESUME", into(MENU));
    })
    .unwrap();
}

#[test]
fn the_way_out_of_a_question_stays() {
    refused(|machine| lead(machine, SHOP, ASKING, "NO", into(BOUGHT)), "the exit NO of state 7");
    refused(|machine| lead(machine, SHOP, ASKING, "YES", Way::Nowhere), "the exit YES of state 7");
    refused(|machine| machine.state_mut(SHOP).unwrap().inside[0].exits.truncate(1), "the exit NO of state 7");
    // The state around it passes the answer on.
    refused(|machine| lead(machine, GAME, SHOP, "DENIED", into(DRIVING)), "the exit DENIED of state 6");
}

#[test]
fn the_way_into_a_question_stays() {
    refused(|machine| lead(machine, SHOP, BOUGHT, "RESUME", into(ASKING)), "the exit RESUME of state 8");
    refused(|machine| lead(machine, GAME, DRIVING, "PAUSE", into(ASKING)), "the exit PAUSE of state 4");
    refused(|machine| machine.state_mut(SHOP).unwrap().entries[0].into = vec![target(BOUGHT)], "enters state 7");
    refused(|machine| machine.state_mut(MENU).unwrap().entries[0].into.push(target(ASKING)), "enters state 7");
}

#[test]
fn a_question_stays_whole() {
    refused(
        |machine| machine.state_mut(ASKING).unwrap().parameters[0].values = Values::Texts(vec!["801".into()]),
        "asks what somebody owns",
    );
    refused(|machine| machine.state_mut(ASKING).unwrap().behaviour = 0, "asks what somebody owns");
    refused(|machine| machine.states.retain(|state| state.number != ASKING), "isn't there any more");
    refused(|machine| machine.behaviours.truncate(2), "what states do");
    refused(|machine| machine.networks.truncate(1), "which networks");
    refused(|machine| machine.states.push(State::new(MENU, "Twice")), "the same number");
}

/// A state with such a word among its values asks too, whatever it's called.
#[test]
fn a_value_makes_it_a_question() {
    let between = |values: Values| {
        let mut before = game();
        before.state_mut(ITEMS).unwrap().parameters.push(Parameter { name: name("BINDING"), kind: 0, values });
        between(&before, |machine| lead(machine, MENU, ITEMS, "RESUME", Way::Nowhere))
    };
    for text in ["Bucket.IsEntitledTo", "~Made.Up.LOGGED_IN", "Player.IsSignedIn", "IsConnected", "GetEntitlements"] {
        let table = vec![Parameter { name: name("X"), kind: 0, values: Values::Texts(vec![text.into()]) }];
        for values in [Values::Texts(vec!["Page".into(), text.into()]), Values::Tables(vec![vec![], table])] {
            let said = between(values).expect_err(text);
            assert!(said.contains("the exit RESUME of state 3"), "{said}");
        }
    }
    between(Values::Texts(vec!["Page.IsOpen".into(), "701".into()])).unwrap();
}

/// The makers left some in the file that nothing leads to. They stay there.
#[test]
fn a_question_that_the_game_never_asks_stays_unused() {
    let mut before = game();
    let asking = before.state(ASKING).unwrap().behaviour;
    before.state_mut(TITLE).unwrap().behaviour = asking;
    // By itself, or with the whole network around it.
    for to in [TITLE, FAIR] {
        let said = between(&before, |machine| lead(machine, GAME, MENU, "QUIT", into(to))).unwrap_err();
        assert!(said.contains("state 11 (Its title) asks") && said.contains("can't come into use"), "{said}");
    }
    between(&before, |machine| lead(machine, GAME, MENU, "QUIT", into(VIDEO))).unwrap();
}

#[test]
fn a_state_of_a_mods_own_can_be_anything_but_a_question() {
    let mut like = game().state(ITEMS).unwrap().clone();
    like.number = OURS;
    let with = |new: State| {
        between(&game(), |machine| {
            machine.take_over(TITLE, new).unwrap();
            lead(machine, GAME, MENU, "QUIT", into(OURS));
        })
    };
    with(like.clone()).unwrap();
    // In the finished file it has the number of the one whose place it got.
    between(&game(), |machine| {
        machine.take_over(TITLE, like.clone()).unwrap();
        lead(machine, GAME, MENU, "QUIT", into(OURS));
        machine.renumber(OURS, TITLE).unwrap();
    })
    .unwrap();

    let asking = State { number: OURS, ..game().state(ASKING).unwrap().clone() };
    assert!(with(asking).unwrap_err().contains("can't come into use"));
    let unknown = State { behaviour: 12_345, ..like.clone() };
    assert!(with(unknown).unwrap_err().contains("can't come into use"));
    let by_a_value = State { parameters: vec![parameter("BINDING", "Friends.Count")], ..like.clone() };
    assert!(with(by_a_value).unwrap_err().contains("can't come into use"));
    let to_what_is_sold = State { parameters: vec![parameter("SCREEN", &SOLD.to_string())], ..like };
    assert!(with(to_what_is_sold).unwrap_err().contains("leads to 70001"));
}

/// Nothing leads to the network for the fair, so what it loses to a new state matters to nobody, also if it asks.
#[test]
fn what_is_left_of_a_test_is_not_a_question() {
    let mut before = game();
    let asking = before.state(ASKING).unwrap().behaviour;
    before.state_mut(TITLE).unwrap().behaviour = asking;
    let mut ours = before.state(ITEMS).unwrap().clone();
    ours.number = OURS;
    let with = |ours: State| {
        between(&before, |machine| {
            machine.take_over(VIDEO, ours).unwrap();
            lead(machine, GAME, MENU, "QUIT", into(OURS));
        })
    };
    with(ours.clone()).unwrap();
    // It isn't started either.
    ours.parameters = vec![parameter("GROUP", "101")];
    assert!(with(ours).unwrap_err().contains("left in the game for tests"));
}

#[test]
fn it_goes_for_the_file_too() {
    let resource = |data: Vec<u8>| Resource::new(ResourceId(1), Kind::HSM_DATA, data);
    let machine = |change: &dyn Fn(&mut StateMachine)| {
        let mut machine = game();
        change(&mut machine);
        resource(machine.to_bytes().unwrap())
    };
    let before = machine(&|_| ());
    let between = |after: &Resource| {
        let refused = refuse_resource(Some(&before), Some(after), &Types::default(), &is_sold);
        refused.map_err(|refusal| refusal.to_string())
    };
    between(&machine(&|machine| lead(machine, GAME, MENU, "QUIT", into(DRIVING)))).unwrap();
    let said = between(&machine(&|machine| lead(machine, GAME, SHOP, "DENIED", into(DRIVING)))).unwrap_err();
    assert!(said.contains("the exit DENIED"), "{said}");
    assert!(between(&resource(vec![4; 64])).unwrap_err().contains("can't be read"));
    let new = refuse_resource(None, Some(&before), &Types::default(), &is_sold).unwrap_err();
    assert!(new.to_string().contains("only the state machines that it has"));
}
