//! Two changes of one state machine, put together. The machine is made up here, and needs no game files.

#[path = "common/states.rs"]
mod made_up;

use std::collections::{BTreeMap, HashSet};
use std::time::{Duration, Instant};

use made_up::*;
use zenith_formats::states::{Apart, Entry, Inside, Links, Name, Network, State, StateMachine, Target, Way};

/// The first of the places that the game doesn't use, one after the other.
const SPARE: u32 = 5000;
const SPARES: u32 = 6;

/// The made-up game, with more states that only the fair has, and enough in them to make room.
fn game() -> StateMachine {
    let mut machine = made_up();
    let page = machine.behaviours[1].id();
    for number in SPARE..SPARE + SPARES {
        machine.states.push(State {
            behaviour: page,
            entries: vec![Entry { name: Name::ENTER, into: vec![] }],
            parameters: vec![parameter("TEXT", &format!("{number} ").repeat(40))],
            ..State::new(number, format!("At the fair {number}"))
        });
        let long = (0..30).map(|at| exit(&format!("WAY {at}"), into(VIDEO))).collect();
        machine.state_mut(FAIR).unwrap().inside.push(Inside { state: number, exits: long });
    }
    machine
}

/// Puts a state that opens a screen at a place, without a way to it.
fn put(machine: &mut StateMachine, place: u32, label: &str, screen: &str) {
    let like = if machine.state(ITEMS).is_ok() { ITEMS } else { MENU };
    let new = machine.one_like(like, place, label, &[(name("GROUP"), screen.to_owned())].into()).unwrap();
    machine.take_over(place, new).unwrap();
}

/// A mod with a screen: an item in the menu leads there, and it leads back.
fn screen(place: u32, called: &str) -> StateMachine {
    changed(|machine| add_screen(machine, place, called))
}

fn add_screen(machine: &mut StateMachine, place: u32, called: &str) {
    add_screen_in(machine, MENU, ITEMS, place, called);
}

fn add_screen_in(machine: &mut StateMachine, network: u32, from: u32, place: u32, called: &str) {
    put(machine, place, called, called);
    machine.set_exit(network, from, name(called), into(place)).unwrap();
    machine.set_exit(network, place, name("BACK"), into(from)).unwrap();
}

/// What a build would make of it: no larger than the game's own, with room made where nothing leads.
fn changed(change: impl FnOnce(&mut StateMachine)) -> StateMachine {
    let mut machine = game();
    change(&mut machine);
    let unused: Vec<_> = Links::new(&machine).unused().iter().map(|state| state.number).collect();
    // Some tests make one that can't be written, or not that small.
    drop(machine.no_larger(game().to_bytes().unwrap().len(), unused));
    machine
}

/// What the machine does, by the labels of its states, so that their numbers and the order of what's inside don't count.
fn by_label(machine: &StateMachine) -> BTreeMap<String, Vec<String>> {
    let label = |number: u32| machine.state(number).unwrap().label.clone();
    let leads = |targets: &[Target]| {
        targets.iter().map(|target| format!("{}/{}", label(target.state), target.entry)).collect::<Vec<_>>()
    };
    let unused: HashSet<_> = Links::new(machine).unused().iter().map(|state| state.number).collect();
    let used = machine.states.iter().filter(|state| !unused.contains(&state.number));
    let lines = used.map(|state| {
        let mut lines = vec![format!("{:?} {} {}", state.parameters, state.variables, state.behaviour)];
        lines.extend(state.entries.iter().map(|entry| format!("{}: {:?}", entry.name, leads(&entry.into))));
        for Inside { state, exits } in &state.inside {
            lines.extend(exits.iter().map(|exit| {
                let way = if let Way::Into(targets) = &exit.way {
                    leads(targets).join(" ")
                } else {
                    format!("{:?}", exit.way)
                };
                format!("{} {}: {way}", label(*state), exit.name)
            }));
        }
        lines.sort();
        (state.label.clone(), lines)
    });
    lines.collect()
}

/// Merges, and holds what comes out against everything that has to be so, whatever the two are.
fn merge(there: &StateMachine, new: &StateMachine) -> Result<StateMachine, Apart> {
    let game = game();
    let both = game.merge(there, new)?;
    let links = Links::new(&both);
    assert_eq!(links.faults(), []);
    assert!(both.to_bytes().unwrap().len() <= game.to_bytes().unwrap().len(), "it's larger than the game's");
    assert_eq!(StateMachine::from_bytes(&both.to_bytes().unwrap()).unwrap(), both);
    let now_unused: HashSet<_> = links.unused().iter().map(|state| state.number).collect();
    let used_there = |state: &&State| !Links::new(there).unused().iter().any(|unused| unused.number == state.number);
    for state in there.states.iter().filter(used_there).filter(|state| state.number >= FAIR.min(SPARE)) {
        assert_eq!(both.state(state.number).unwrap(), state, "what's there keeps its place, and nobody touches it");
        assert!(!now_unused.contains(&state.number));
    }
    assert_eq!(both.states.len(), game.states.len(), "the game has no room for more states");
    Ok(both)
}

/// Both orders have to give the same, but for the places.
#[track_caller]
fn together(one: &StateMachine, other: &StateMachine) -> StateMachine {
    let (first, second) = (merge(one, other).unwrap(), merge(other, one).unwrap());
    assert_eq!(by_label(&first), by_label(&second));
    for (both, part) in [(&first, one), (&first, other), (&second, one), (&second, other)] {
        assert_eq!(merge(both, part).as_ref(), Ok(both), "what's there already isn't put there again");
    }
    first
}

#[track_caller]
fn apart(one: &StateMachine, other: &StateMachine, why: Apart) {
    assert_eq!(merge(one, other).unwrap_err(), why);
    // Which one was there first makes no difference to whether they go together.
    merge(other, one).unwrap_err();
}

#[test]
fn a_change_alone_stays_as_it_is() {
    let one = screen(SPARE, "ONE");
    assert_eq!(merge(&game(), &game()).unwrap(), game());
    assert_eq!(merge(&one, &game()).unwrap(), one);
    assert_eq!(merge(&one, &one).unwrap(), one);
    let alone = merge(&game(), &one).unwrap();
    assert_eq!(by_label(&alone), by_label(&one));
    assert_eq!(alone.state(SPARE), one.state(SPARE), "nobody's there, so it stays where it was");
}

/// Every mod that's built by itself starts with the same place, so that's how it always is.
#[test]
fn two_screens_at_the_same_place() {
    let (one, other) = (screen(SPARE, "ONE"), screen(SPARE, "OTHER"));
    let both = together(&one, &other);
    assert_eq!(both.state(SPARE).unwrap().label, "ONE");
    let exits = &both.state(MENU).unwrap().inside[0].exits;
    let of = |called: &str| exits.iter().find(|exit| exit.name == name(called)).unwrap().way.clone();
    assert_eq!(of("ONE"), into(SPARE));
    let Way::Into(targets) = of("OTHER") else { panic!() };
    let moved = targets[0].state;
    assert_ne!(moved, SPARE);
    assert_ne!(moved, FAIR, "the state around a whole network goes last");
    assert_eq!(both.state(moved).unwrap().label, "OTHER");
    let back = both.state(MENU).unwrap().inside.iter().find(|inside| inside.state == moved).unwrap();
    assert_eq!(back.exits, [exit("BACK", into(ITEMS))]);
    assert_eq!(exits[0], exit("RESUME", out("RESUME")), "what the game has stays in front");

    // At the place that one of them got, a third one finds somebody too.
    let all = together(&both, &screen(moved, "THIRD"));
    assert_eq!(all.state(moved).unwrap().label, "OTHER");
    for called in ["ONE", "OTHER", "THIRD"] {
        assert!(all.states.iter().any(|state| state.label == called), "{called}");
    }
}

/// States that lead to each other, to themselves, and to others that move too.
#[test]
fn states_that_know_each_other_move_together() {
    let around = |called: &str| {
        changed(|machine| {
            let [outer, one, two] = [SPARE, SPARE + 1, SPARE + 2];
            for (place, part) in [(outer, "outer"), (one, "one"), (two, "two")] {
                put(machine, place, &format!("{called} {part}"), called);
            }
            machine.enter_with(outer, Name::ENTER, target(one)).unwrap();
            machine.set_exit(outer, one, name("NEXT"), into(two)).unwrap();
            machine.set_exit(outer, two, name("NEXT"), into(one)).unwrap();
            machine.set_exit(outer, two, name("AGAIN"), into(two)).unwrap();
            machine.set_exit(outer, two, name("BACK"), out("BACK")).unwrap();
            machine.set_exit(MENU, ITEMS, name(called), into(outer)).unwrap();
            machine.set_exit(MENU, outer, name("BACK"), into(ITEMS)).unwrap();
        })
    };
    let both = together(&around("A"), &around("B"));
    let said = by_label(&both);
    assert!(said["B outer"].contains(&"B two AGAIN: B two/ENTER".to_owned()), "{:?}", said["B outer"]);
    assert!(said["B outer"].contains(&"B one NEXT: B two/ENTER".to_owned()));
}

#[test]
fn the_same_mod_in_both_comes_once() {
    let with = |place, also, called: &str| {
        changed(|machine| {
            add_screen(machine, place, "SHARED");
            add_screen(machine, also, called);
        })
    };
    let (one, other) = (with(SPARE, SPARE + 1, "ONE"), with(SPARE + 3, SPARE, "OTHER"));
    let both = together(&one, &other);
    assert_eq!(both.states.iter().filter(|state| state.label == "SHARED").count(), 1);
    // The same name and the same screen, but it does something else: these are two mods.
    let mut different = other.clone();
    different.set_exit(MENU, SPARE + 3, name("BACK"), into(SPARE)).unwrap();
    apart(&one, &different, Apart::Exit { network: MENU, state: ITEMS, exit: name("SHARED") });
}

/// Two mods can have a small state that's the same by chance. As long as it's somewhere else, they're two.
#[test]
fn what_only_looks_the_same_comes_twice() {
    let with = |called: &str| {
        changed(|machine| {
            put(machine, SPARE, "Is it there?", "7");
            machine.set_exit(MENU, ITEMS, name(called), into(SPARE)).unwrap();
            machine.set_exit(MENU, SPARE, name("YES"), out(called)).unwrap();
            machine.set_exit(GAME, MENU, name(called), into(DRIVING)).unwrap();
        })
    };
    let (one, other) = (with("ONE"), with("OTHER"));
    for (there, new) in [(&one, &other), (&other, &one)] {
        let both = merge(there, new).unwrap();
        assert_eq!(both.states.iter().filter(|state| state.label == "Is it there?").count(), 2);
    }
}

#[test]
fn exits_of_the_games_own() {
    let lead = |state, called: &str, way: Way| changed(|m| drop(m.set_exit(GAME, state, name(called), way).unwrap()));
    // Different ones, one that's new and one that was there, and both the same.
    let both = together(&lead(MENU, "QUIT", into(DRIVING)), &lead(MENU, "NEW", into(SIGN_IN)));
    let exits = &both.state(GAME).unwrap().inside[1].exits;
    assert_eq!(exits[..], [exit("RESUME", into(DRIVING)), exit("QUIT", into(DRIVING)), exit("NEW", into(SIGN_IN))]);
    together(&lead(MENU, "QUIT", into(DRIVING)), &lead(MENU, "QUIT", into(DRIVING)));
    together(&lead(SIGN_IN, "ONE", into(MENU)), &lead(SIGN_IN, "OTHER", into(DRIVING)));

    let quit = Apart::Exit { network: GAME, state: MENU, exit: name("QUIT") };
    apart(&lead(MENU, "QUIT", into(DRIVING)), &lead(MENU, "QUIT", into(SIGN_IN)), quit);
    // Both only add something, and still nobody knows whether that works.
    let more = |also| Way::Into(vec![target(DRIVING), target(also)]);
    let pause = Apart::Exit { network: GAME, state: MENU, exit: name("RESUME") };
    apart(&lead(MENU, "RESUME", more(SIGN_IN)), &lead(MENU, "RESUME", more(MENU)), pause);
    // Two items with one name.
    let new = Apart::Exit { network: MENU, state: ITEMS, exit: name("ONE") };
    let other = changed(|machine| {
        put(machine, SPARE, "Another", "900");
        machine.set_exit(MENU, ITEMS, name("ONE"), into(SPARE)).unwrap();
    });
    apart(&screen(SPARE, "ONE"), &other, new);

    // One takes an exit out, and the other lets it be, or leads it somewhere else.
    let without = changed(|machine| {
        machine.state_mut(GAME).unwrap().inside[1].exits.pop();
    });
    let both = together(&without, &lead(MENU, "NEW", into(SIGN_IN)));
    assert_eq!(both.state(GAME).unwrap().inside[1].exits.len(), 2);
    apart(&without, &lead(MENU, "QUIT", into(SIGN_IN)), quit);
    apart(&lead(MENU, "QUIT", into(SIGN_IN)), &without, quit);
}

#[test]
fn what_else_a_state_of_the_game_has() {
    let set = |of: &str, to: &str| {
        changed(|machine| {
            let menu = machine.state_mut(MENU).unwrap();
            let at = menu.parameters.iter().position(|parameter| parameter.name == name(of)).unwrap();
            menu.parameters[at] = parameter(of, to);
        })
    };
    let both = together(&set("NAME", "Ours"), &set("SCREEN", "900"));
    assert_eq!(both.state(MENU).unwrap().parameters, [parameter("NAME", "Ours"), parameter("SCREEN", "900")]);
    together(&set("SCREEN", "900"), &screen(SPARE, "ONE"));
    apart(&set("SCREEN", "900"), &set("SCREEN", "901"), Apart::State(MENU));

    let enters = |state| changed(|machine| machine.enter_with(GAME, Name::ENTER, target(state)).unwrap());
    together(&enters(MENU), &screen(SPARE, "ONE"));
    together(&enters(MENU), &enters(MENU));
    let both_new = changed(|machine| {
        add_screen(machine, SPARE, "ONE");
        machine.enter_with(GAME, Name::ENTER, target(SPARE)).unwrap();
    });
    apart(&enters(MENU), &both_new, Apart::State(GAME));
    let more = |called: &str| {
        changed(|m| m.state_mut(DRIVING).unwrap().entries.push(Entry { name: name(called), into: vec![] }))
    };
    apart(&more("ONE"), &more("OTHER"), Apart::State(DRIVING));
    let label = |label: &str| changed(|machine| machine.state_mut(DRIVING).unwrap().label = label.into());
    apart(&label("One"), &label("Other"), Apart::State(DRIVING));
}

/// Each works alone, and what one needs the other has turned off.
#[test]
fn a_way_that_the_other_takes_away() {
    let without_menu = changed(|machine| {
        machine.set_exit(GAME, DRIVING, name("PAUSE"), into(SIGN_IN)).unwrap();
    });
    let one = screen(SPARE, "ONE");
    // Nothing opens the menu any more, although the game's network still says what comes after it.
    apart(&without_menu, &one, Apart::Lost(SPARE));
    apart(&one, &without_menu, Apart::Lost(SPARE));
    // It's there already, but nobody comes to it.
    let but_closed = changed(|machine| {
        add_screen(machine, SPARE, "ONE");
        machine.set_exit(GAME, DRIVING, name("PAUSE"), into(SIGN_IN)).unwrap();
    });
    apart(&but_closed, &one, Apart::Lost(SPARE));
    // Who needs nothing there can stay.
    let elsewhere = changed(|machine| {
        put(machine, SPARE, "Elsewhere", "900");
        machine.set_exit(GAME, SIGN_IN, name("MORE"), into(SPARE)).unwrap();
    });
    together(&without_menu, &elsewhere);
}

/// One takes a state of the game out of everything, and what it says there of its own still leads to a place that it
/// doesn't use either. In the other, that place is somebody's, and the state is shown again.
#[test]
fn a_state_of_the_game_that_one_side_no_longer_uses() {
    let without_menu = changed(|machine| {
        put(machine, SPARE, "Nobody's", "900");
        machine.set_exit(MENU, ITEMS, name("NEW"), into(SPARE)).unwrap();
        for state in &mut machine.states {
            state.entries.iter_mut().for_each(|entry| entry.into.retain(|target| target.state != MENU));
            state.inside.retain(|inside| inside.state != MENU);
            for exit in state.inside.iter_mut().flat_map(|inside| &mut inside.exits) {
                if exit.way == into(MENU) {
                    exit.way = Way::Nowhere;
                }
            }
        }
    });
    let unused: Vec<_> = Links::new(&without_menu).unused().iter().map(|state| state.number).collect();
    assert!(unused.contains(&MENU) && unused.contains(&SPARE));
    let second = changed(|machine| {
        add_screen_in(machine, GAME, SIGN_IN, SPARE, "ONE");
        put(machine, SPARE + 1, "Around it", "901");
        machine.enter_with(SPARE + 1, Name::ENTER, target(MENU)).unwrap();
        machine.set_exit(SPARE + 1, MENU, name("RESUME"), out("BACK")).unwrap();
        machine.set_exit(SPARE + 1, MENU, name("QUIT"), out("BACK")).unwrap();
        machine.set_exit(GAME, SIGN_IN, name("MORE"), into(SPARE + 1)).unwrap();
        machine.set_exit(GAME, SPARE + 1, name("BACK"), into(DRIVING)).unwrap();
    });
    let both = together(&without_menu, &second);
    assert_eq!(both.state(MENU), game().state(MENU), "what it said where nothing leads was never a change");
    assert!(both.states.iter().all(|state| state.label != "Nobody's" || !state.members().contains(&SPARE)));

    // Emptied, as it can be where nothing leads: the other one still finds all of it.
    let mut emptied = without_menu;
    emptied.empty(MENU).unwrap();
    assert_eq!(together(&emptied, &second).state(MENU), game().state(MENU));
    assert_eq!(merge(&emptied, &game()).unwrap(), emptied, "nothing comes in, so nothing is touched");
}

#[test]
fn a_fault_that_only_both_have() {
    // One gives the menu a new way out, and tells the game. The other opens the menu in a second place.
    let out_of = changed(|machine| {
        machine.set_exit(MENU, ITEMS, name("NEW"), out("NEW")).unwrap();
        machine.set_exit(GAME, MENU, name("NEW"), into(DRIVING)).unwrap();
    });
    let second = changed(|machine| {
        put(machine, SPARE, "Around it", "900");
        machine.enter_with(SPARE, Name::ENTER, target(MENU)).unwrap();
        machine.set_exit(SPARE, MENU, name("RESUME"), out("BACK")).unwrap();
        machine.set_exit(GAME, SIGN_IN, name("MORE"), into(SPARE)).unwrap();
        machine.set_exit(GAME, SPARE, name("BACK"), into(DRIVING)).unwrap();
    });
    assert_eq!([&out_of, &second].map(|one| Links::new(one).faults().len()), [0, 0]);
    apart(&out_of, &second, Apart::Fault(SPARE));
    // One that has a fault by itself isn't put together with anything.
    let wrong = changed(|machine| drop(machine.set_exit(MENU, ITEMS, name("NEW"), out("NEW")).unwrap()));
    assert_eq!(merge(&game(), &wrong), Err(Apart::Fault(GAME)));
}

#[test]
fn no_room() {
    // Two that the made-up game has anyway, and the one around them.
    let places = SPARES + 3;
    let full = |called: &str, count: u32| {
        changed(|machine| {
            let unused: Vec<_> = Links::new(machine).unused().iter().map(|state| state.number).collect();
            let (tops, others): (Vec<_>, Vec<_>) = unused.into_iter().partition(|number| *number == FAIR);
            for (at, place) in others.into_iter().chain(tops).take(count as usize).enumerate() {
                put(machine, place, &format!("{called} {at}"), called);
                machine.set_exit(MENU, ITEMS, name(&format!("{called} {at}")), into(place)).unwrap();
            }
        })
    };
    together(&full("A", places - 2), &full("B", 2));
    apart(&full("A", places - 2), &full("B", 3), Apart::NoRoom);
    let all = merge(&game(), &full("A", places)).unwrap();
    let behaviour = all.state(FAIR).unwrap().behaviour;
    let network = Network { behaviour, ..game().networks[1] };
    assert_eq!(all.networks, [game().networks[0], network], "a network says what the state around it does, too");
    apart(&all, &full("B", 1), Apart::NoRoom);

    // There are places, but it's too long.
    let long_of = |called: &str, letter: &str, letters| {
        changed(|machine| {
            put(machine, SPARE, called, &letter.repeat(letters));
            machine.set_exit(MENU, ITEMS, name(called), into(SPARE)).unwrap();
        })
    };
    let long = |called: &str, letters| long_of(called, called, letters);
    let room = game().to_bytes().unwrap().len();
    together(&long("A", room / 4), &long("B", 10));
    let half = long("A", room / 2 - 300);
    assert!(half.to_bytes().unwrap().len() <= room, "alone it fits");
    apart(&half, &long("B", room / 2 - 300), Apart::NoRoom);
    // The file has the same text once, so this would fit. But whoever reads it takes no more texts than a file can have.
    apart(&long_of("A", "x", room / 2 - 300), &long_of("B", "x", room / 2 - 300), Apart::Unlike);
    // What's larger by itself isn't even looked at.
    assert_eq!(merge(&game(), &long("A", 2 * room)), Err(Apart::NoRoom));
}

#[test]
fn what_is_no_change_of_this_one() {
    let unlike = |change: fn(&mut StateMachine)| {
        let machine = changed(change);
        assert_eq!(merge(&game(), &machine), Err(Apart::Unlike));
        assert_eq!(game().merge(&machine, &screen(SPARE, "ONE")), Err(Apart::Unlike));
    };
    unlike(|machine| drop(machine.behaviours.pop()));
    unlike(|machine| machine.variables[0].json = "{}".into());
    unlike(|machine| machine.states.retain(|state| state.number != SIGN_IN));
    unlike(|machine| machine.states.last_mut().unwrap().number = MENU);
    let networks = changed(|machine| machine.networks[1].number = 7);
    assert_eq!(merge(&game(), &networks), Err(Apart::Unlike));
    // One exit twice: which one counts?
    let twice = changed(|machine| {
        let exits = &mut machine.state_mut(GAME).unwrap().inside[1].exits;
        exits.push(exit("QUIT", into(DRIVING)));
    });
    let other = changed(|machine| drop(machine.set_exit(GAME, MENU, name("NEW"), into(SIGN_IN)).unwrap()));
    apart(&twice, &other, Apart::State(GAME));
}

/// All places full of the same, all leading to each other and to themselves. Nobody can tell them apart, so none counts
/// as the same, and that has to be found out in a moment.
#[test]
fn a_crowd_that_looks_the_same() {
    let crowd = |many: u32| {
        changed(|machine| {
            let places: Vec<_> = (SPARE..SPARE + many).collect();
            for place in &places {
                put(machine, *place, "Again", "1");
            }
            for place in &places {
                let ways = places.iter().copied().map(target).collect::<Vec<_>>();
                machine.set_exit(*place, *place, name("ROUND"), Way::Into(ways.clone())).unwrap();
                machine.set_exit(MENU, *place, name("ROUND"), Way::Into(ways)).unwrap();
            }
            machine.set_exit(MENU, ITEMS, name("ROUND"), into(SPARE)).unwrap();
        })
    };
    let started = Instant::now();
    let menu = Apart::Exit { network: MENU, state: ITEMS, exit: name("ROUND") };
    apart(&crowd(4), &crowd(4), menu);
    apart(&crowd(SPARES), &crowd(SPARES), Apart::NoRoom);
    assert_eq!(merge(&crowd(1), &crowd(1)).unwrap(), crowd(1), "a single one can be told");
    assert!(started.elapsed() < Duration::from_secs(20));
}

/// A long row, where whether two are the same is only told by the last one.
#[test]
fn a_row_that_ends_differently() {
    let row = |end: &str| {
        changed(|machine| {
            for place in SPARE..SPARE + 4 {
                put(machine, place, "In a row", "1");
            }
            for place in SPARE..SPARE + 3 {
                machine.enter_with(place, Name::ENTER, target(place + 1)).unwrap();
            }
            machine.state_mut(SPARE + 3).unwrap().parameters = vec![parameter("GROUP", end)];
            machine.set_exit(MENU, ITEMS, name("ROW"), into(SPARE)).unwrap();
        })
    };
    assert_eq!(merge(&row("1"), &row("1")).unwrap(), row("1"));
    // Four more would have room, if the way there weren't the same.
    apart(&row("1"), &row("2"), Apart::Exit { network: MENU, state: ITEMS, exit: name("ROW") });
}

/// Numbers that come one after the other, and always the same ones.
struct Dice(u64);

impl Dice {
    fn below(&mut self, most: usize) -> usize {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) as usize % most
    }

    fn one<T: Copy>(&mut self, of: &[T]) -> T {
        of[self.below(of.len())]
    }
}

/// Whatever comes in, an answer comes out, and if it's a yes, all of [`merge`]'s promises hold.
#[test]
fn anything_at_all() {
    let mut dice = Dice(12);
    let (mut went, mut compared, mut refused) = (0, 0, HashSet::new());
    let numbers: Vec<u32> =
        [GAME, MENU, ITEMS, DRIVING, SIGN_IN, FAIR, TITLE, VIDEO, 77].into_iter().chain(SPARE..SPARE + 3).collect();
    let random = |dice: &mut Dice| {
        changed(|machine| {
            for _ in 0..=dice.below(5) {
                let (network, state, to) = (dice.one(&numbers), dice.one(&numbers), dice.one(&numbers));
                let called = name(dice.one(&["RESUME", "PAUSE", "NEW", "BACK"]));
                let way = match dice.below(6) {
                    0 => Way::Nowhere,
                    1 => Way::Out(called),
                    _ => into(to),
                };
                // Some are refused right here, and others leave a fault behind.
                match dice.below(8) {
                    0 => drop(machine.enter_with(network, Name::ENTER, target(to))),
                    1 | 2 => {
                        let label = dice.one(&["One", "Other"]);
                        if let Ok(new) = machine.one_like(ITEMS, state, label, &BTreeMap::new()) {
                            drop(machine.take_over(state, new));
                            drop(machine.set_exit(MENU, ITEMS, called, into(state)));
                        }
                    }
                    3 if dice.below(6) == 0 => machine.states.push(State::new(to, "Pushed")),
                    4 if dice.below(6) == 0 => machine.states.retain(|known| known.number != state),
                    _ => drop(machine.set_exit(network, state, called, way)),
                }
            }
        })
    };
    let fine = |machine: &StateMachine| {
        let numbers: HashSet<_> = machine.states.iter().map(|state| state.number).collect();
        numbers.len() == machine.states.len()
            && machine.states.len() == game().states.len()
            && Links::new(machine).faults().is_empty()
            && machine.to_bytes().unwrap().len() <= game().to_bytes().unwrap().len()
    };
    let is_told_by_label = |machine: &StateMachine| {
        let unused = Links::new(machine).unused();
        let used = machine.states.iter().filter(|state| !unused.contains(state)).map(|state| &state.label);
        used.clone().collect::<HashSet<_>>().len() == used.count()
    };
    for _ in 0..1500 {
        let (one, other) = (random(&mut dice), random(&mut dice));
        // What's there came out of a build or a merge, so it has no faults. What comes can have any.
        if !fine(&one) {
            drop(game().merge(&one, &other));
            continue;
        }
        match merge(&one, &other) {
            Ok(both) => {
                went += 1;
                // Which one was there first makes no difference to what comes out either.
                if fine(&other) && is_told_by_label(&both) {
                    let turned = merge(&other, &one).map(|both| by_label(&both));
                    assert_eq!(turned.as_ref(), Ok(&by_label(&both)));
                    compared += 1;
                }
            }
            Err(why) => drop(refused.insert(std::mem::discriminant(&why))),
        }
    }
    assert!(went > 40 && compared > 20, "{went}, {compared}");
    assert!(refused.len() >= 5, "{refused:?}");
}
