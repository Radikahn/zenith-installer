//! Changing a state machine that's made up here. Needs no game files.

#[path = "common/states.rs"]
mod made_up;

use made_up::*;
use zenith_formats::states::{Fault, Link, Links, Name, State, StateMachine, Target, Values, Way};

/// A number from a mod's own hundred.
const OURS: u32 = 9_000_540;

/// Like the menu, as a mod would.
fn screen(machine: &StateMachine) -> State {
    machine.one_like(MENU, OURS, "Our screen", &[(name("SCREEN"), "9000500".into())].into()).unwrap()
}

#[test]
fn what_is_written_is_read_again() {
    let machine = made_up();
    let bytes = machine.to_bytes().unwrap();
    assert_eq!(StateMachine::from_bytes(&bytes).unwrap(), machine);
    assert_eq!(
        StateMachine::from_bytes(&StateMachine::default().to_bytes().unwrap()).unwrap(),
        StateMachine::default()
    );

    let error = |bytes: &[u8]| StateMachine::from_bytes(bytes).unwrap_err().to_string();
    for size in 0..bytes.len() {
        error(&bytes[..size]);
    }
    assert!(error(&[4, 0, 0, 0]).contains("version 4"));
    // A byte that nothing leads to: we'd lose it, so we don't touch the file.
    let mut more = bytes.clone();
    more.extend([1; 16]);
    assert!(error(&more).contains("that we don't know"));
}

#[test]
fn what_leads_where() {
    let machine = made_up();
    let links = Links::new(&machine);
    assert_eq!(links.around(MENU), [GAME]);
    let pause = Link { network: GAME, from: Some(DRIVING), through: name("PAUSE"), entry: Name::ENTER };
    assert_eq!(links.to(MENU), [pause]);
    let from: Vec<_> = links.to(DRIVING).iter().map(|link| (link.from, link.through.to_string())).collect();
    assert_eq!(from, [(None, "ENTER".to_owned()), (Some(MENU), "RESUME".to_owned())]);
    let unused: Vec<_> = links.unused().iter().map(|state| state.number).collect();
    assert_eq!(unused, [FAIR, TITLE, VIDEO]);
    assert_eq!(links.faults(), []);
}

#[test]
fn a_screen_of_our_own() {
    let mut machine = made_up();
    let before = machine.to_bytes().unwrap().len();
    machine.take_over(TITLE, screen(&machine)).unwrap();
    assert!(machine.state(TITLE).is_err(), "it has our number until the end");
    let ours = machine.state(OURS).unwrap();
    assert_eq!((ours.label.as_str(), ours.behaviour), ("Our screen", machine.state(MENU).unwrap().behaviour));
    let values: Vec<_> = ours.parameters.iter().map(|one| one.text().unwrap()).collect();
    assert_eq!(values, ["Menu", "9000500"]);
    assert_eq!(ours.members(), [0; 0], "only what it does is like the menu, not what's inside");
    assert_eq!(Links::new(&machine).to(OURS), [], "the fair doesn't lead there any more");
    assert!(machine.to_bytes().unwrap().len() <= before, "what it had before takes no room");

    machine.set_exit(MENU, ITEMS, name("OURS"), out("OURS")).unwrap();
    let [fault] = Links::new(&machine).faults()[..] else { panic!() };
    assert!(matches!(fault, Fault::NoWay { network: State { number: GAME, .. }, .. }), "{fault}");
    assert_eq!(
        fault.to_string(),
        "state 2 (The menu) can be left through OURS, but in the network of state 1 (The game) nothing says where \
         that leads"
    );
    assert_eq!(machine.set_exit(GAME, MENU, name("OURS"), into(OURS)), Ok(None));
    assert_eq!(machine.set_exit(GAME, OURS, name("EXIT"), into(MENU)), Ok(None));
    machine.enter_with(GAME, Name::ENTER, target(OURS)).unwrap();
    machine.enter_with(GAME, Name::ENTER, target(OURS)).unwrap();
    // The game has only seen numbers of its own in there.
    machine.renumber(OURS, TITLE).unwrap();
    assert!(machine.state(OURS).is_err());
    assert_eq!(machine.state(GAME).unwrap().inside[2].state, TITLE);
    assert_eq!(machine.set_exit(GAME, MENU, name("OURS"), into(TITLE)), Ok(Some(into(TITLE))));
    assert_eq!(machine.state(GAME).unwrap().entries[0].into, [target(DRIVING), target(SIGN_IN), target(TITLE)]);

    let links = Links::new(&machine);
    assert_eq!(links.faults(), []);
    assert!(!links.unused().iter().any(|state| state.number == TITLE), "it's in use now");
    assert_eq!(StateMachine::from_bytes(&machine.to_bytes().unwrap()).unwrap(), machine);
    // Where an exit led before is for whoever wants to say that two mods differ.
    assert_eq!(machine.set_exit(GAME, MENU, name("OURS"), Way::Nowhere), Ok(Some(into(TITLE))));
}

#[test]
fn room_for_more() {
    let mut machine = made_up();
    let before = machine.to_bytes().unwrap().len();
    machine.empty(FAIR).unwrap();
    assert_eq!(machine.state(FAIR).unwrap().members(), [0; 0]);
    assert!(machine.to_bytes().unwrap().len() < before);
    assert_eq!(Links::new(&machine).unused().len(), 3, "it's still there, and so are those that were inside");

    let (mut machine, all) = (made_up(), [VIDEO, FAIR, TITLE]);
    assert_eq!(machine.no_larger(before, all).unwrap().len(), before);
    assert_eq!(machine, made_up(), "nothing is taken out without a need");
    let bytes = machine.no_larger(before - 1, all).unwrap();
    assert!(bytes.len() < before);
    assert_eq!(StateMachine::from_bytes(&bytes).unwrap(), machine);
    assert!(machine.no_larger(10, all).unwrap().len() > 10, "there's no more to take out");
    assert!(machine.no_larger(10, [MENU]).unwrap_err().to_string().contains("the game needs"));
}

#[test]
fn what_cant_be_changed() {
    let mut machine = made_up();
    let unchanged = machine.clone();
    assert!(machine.empty(MENU).unwrap_err().to_string().contains("the game needs state 2 (The menu)"));
    let ours = screen(&machine);
    let mut take = |number, new: State| machine.take_over(number, new).unwrap_err().to_string();
    assert!(take(ITEMS, ours.clone()).contains("the game needs state 3 (Its items)"));
    assert!(take(99, ours.clone()).contains("no state 99"));
    assert!(take(TITLE, State { number: MENU, ..ours }).contains("there is a state 2 already (The menu)"));
    let like = |like, values: &[&str]| {
        let values = values.iter().map(|value| (name(value), String::new())).collect();
        machine.one_like(like, OURS, "", &values).unwrap_err().to_string()
    };
    assert!(like(98, &[]).contains("no state 98"));
    assert!(like(SIGN_IN, &[]).contains("belongs to signing in"));
    let wrong = like(MENU, &["PAGE"]);
    assert!(wrong.contains("has no parameter PAGE. It has: NAME, SCREEN"), "{wrong}");
    assert!(machine.renumber(MENU, ITEMS).unwrap_err().to_string().contains("a state 3 already"));
    let through = |entry| Target { state: MENU, entry: name(entry) };
    let error = machine.set_exit(GAME, DRIVING, name("X"), Way::Into(vec![through("BACK")])).unwrap_err();
    assert_eq!(error.to_string(), "state 2 (The menu) has no entry BACK");
    assert!(
        machine.enter_with(GAME, name("BACK"), target(MENU)).unwrap_err().to_string().contains("state 1 (The game)")
    );
    assert_eq!(machine, unchanged, "what fails changes nothing");
}

/// Each place that has a text gets a copy, so a small file could fill the memory.
#[test]
fn one_long_text_in_many_places_is_refused() {
    let with = |many| {
        let mut machine = made_up();
        machine.state_mut(MENU).unwrap().parameters[0].values = Values::Texts(vec!["A".repeat(10_000); many]);
        StateMachine::from_bytes(&machine.to_bytes().unwrap()).map(|again| assert_eq!(again, machine))
    };
    with(1).unwrap();
    assert!(with(100).unwrap_err().to_string().contains("longer than the file, all together"));
}
