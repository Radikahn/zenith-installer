//! A state machine that's made up here. The tests of other crates have it too.
#![allow(dead_code)] // Each test program is compiled with this file, and uses a part of it.

use zenith_formats::states::{
    Behaviour, Entry, Exit, Inside, Name, Network, Parameter, State, StateMachine, TEST_NETWORKS, Target, Values,
    Variables, Way,
};

/// The states of the made-up game: a menu with its items, and a network for a trade fair.
pub const GAME: u32 = 1;
pub const MENU: u32 = 2;
pub const ITEMS: u32 = 3;
pub const DRIVING: u32 = 4;
pub const SIGN_IN: u32 = 5;
pub const FAIR: u32 = TEST_NETWORKS[0];
pub const TITLE: u32 = 11;
pub const VIDEO: u32 = 12;

pub fn name(name: &str) -> Name {
    name.parse().unwrap()
}

pub fn target(state: u32) -> Target {
    Target { state, entry: Name::ENTER }
}

pub fn exit(name: &str, way: Way) -> Exit {
    Exit { name: name.parse().unwrap(), way }
}

pub fn into(state: u32) -> Way {
    Way::Into(vec![target(state)])
}

pub fn out(through: &str) -> Way {
    Way::Out(name(through))
}

pub fn behaviour(called: &str, label: &str) -> Behaviour {
    Behaviour {
        name: name(called),
        label: label.into(),
        entries: vec![Name::ENTER],
        exits: vec![name("EXIT")],
        parameters: vec![],
        unlisted: 0,
    }
}

pub fn parameter(called: &str, value: &str) -> Parameter {
    Parameter { name: name(called), kind: 0, values: Values::Texts(vec![value.into()]) }
}

pub fn made_up() -> StateMachine {
    let (run, page) = (behaviour("RUN CHILD", "Run others"), behaviour("PAGE", "Open a screen"));
    let state = |number, label: &str, of: &Behaviour, enters: &[u32]| State {
        behaviour: of.id(),
        entries: vec![Entry { name: Name::ENTER, into: enters.iter().copied().map(target).collect() }],
        ..State::new(number, label)
    };
    let table = vec![Parameter { name: name("TITLE"), kind: 0, values: Values::Texts(vec![]) }];
    StateMachine {
        networks: vec![
            Network { top: GAME, behaviour: run.id(), number: 100 },
            Network { top: FAIR, behaviour: run.id(), number: 101 },
        ],
        variables: vec![Variables { number: 50, name: "Mode".into(), json: "{ }".into() }],
        states: vec![
            State {
                inside: vec![
                    Inside { state: DRIVING, exits: vec![exit("PAUSE", into(MENU))] },
                    Inside { state: MENU, exits: vec![exit("RESUME", into(DRIVING)), exit("QUIT", Way::Nowhere)] },
                ],
                variables: 50,
                ..state(GAME, "The game", &run, &[DRIVING, SIGN_IN])
            },
            State {
                inside: vec![Inside { state: ITEMS, exits: vec![exit("RESUME", out("RESUME"))] }],
                parameters: vec![parameter("NAME", "Menu"), parameter("SCREEN", "700")],
                ..state(MENU, "The menu", &page, &[ITEMS])
            },
            State { parameters: vec![parameter("GROUP", "701")], ..state(ITEMS, "Its items", &page, &[]) },
            state(DRIVING, "Driving", &run, &[]),
            State {
                parameters: vec![Parameter {
                    name: name("DATE"),
                    kind: 6,
                    values: Values::Tables(vec![table, vec![]]),
                }],
                flag: 1,
                ..state(SIGN_IN, "Sign in", &page, &[])
            },
            State {
                inside: vec![Inside { state: TITLE, exits: vec![exit("START", into(VIDEO))] }],
                ..state(FAIR, "A trade fair", &run, &[TITLE])
            },
            State { parameters: vec![parameter("TEXT", "Only here")], ..state(TITLE, "Its title", &page, &[]) },
            state(VIDEO, "Its video", &page, &[]),
        ],
        behaviours: vec![run, page],
    }
}
