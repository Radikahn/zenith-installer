//! The part of the rule that's about the state machine: a state that asks whether somebody owns, bought or signed in to
//! something is entered and left as in the game.
//!
//! It goes by words: those in the name and the label of its behaviour, and those in its values. Many states only say
//! there what they ask, such as one that leaves through another exit when a binding is true.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fmt;

use super::{Here, IsSold, Marks, NOT_OURS, Refusal, is_condition, words_of};
use crate::NameHash;
use crate::states::{Exit, Inside, Links, Name, Network, Parameter, State, StateMachine, Target, Values, Way};

/// A state with one of these in the name or the label of its behaviour, or in one of its values, asks such a thing, or
/// does something with the answer. Without capitals, and without what isn't a letter.
const ASKS: [&str; 26] = [
    // Owning and buying.
    "entitle",
    "purchas",
    "runstore",
    "unlock",
    "rollout",
    "limiteded",
    "downloadable",
    // Signing in.
    "signin",
    "signedin",
    "login",
    "loggedin",
    "account",
    "profile",
    // Others, who are online.
    "online",
    "server",
    "autolog",
    "blaze",
    "connection",
    "connected",
    "hsbnet",
    "host",
    "friend",
    "invite",
    "playgroup",
    "party",
    "meetup",
];

/// Why a change of the state machine isn't made, and which state it's about if it's about one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refused {
    pub state: Option<u32>,
    pub why: Refusal,
}

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.why.fmt(f)
    }
}

impl std::error::Error for Refused {}

fn no<T>(state: impl Into<Option<u32>>, why: String) -> Result<T, Refused> {
    Err(Refused { state: state.into(), why: Refusal::new(why) })
}

/// Whether a behaviour with this name and this label asks what somebody owns, or whether they're signed in or online.
pub fn asks(name: &str, label: &str) -> bool {
    has_word(name) || has_word(label)
}

fn has_word(text: &str) -> bool {
    let letters: String =
        text.chars().filter(char::is_ascii_alphabetic).map(|letter| letter.to_ascii_lowercase()).collect();
    ASKS.iter().any(|word| letters.contains(word))
}

/// Holds a state machine against the game's own.
///
/// States that the game doesn't use can become anything: nothing leads to them, so nobody is asked there. But none that
/// asks comes into use, whether it's a new one or was left in the game.
pub fn refuse(before: &StateMachine, after: &StateMachine, is_sold: &IsSold) -> Result<(), Refused> {
    let unused_in =
        |machine| -> HashSet<u32> { Links::new(machine).unused().iter().map(|state| state.number).collect() };
    let (unused, still_unused) = (unused_in(before), unused_in(after));
    if before.behaviours != after.behaviours || before.variables != after.variables {
        return no(None, "it changes what states do or what they start with, and not only where they lead".into());
    }
    // A network of the game is started by its number. One that nothing starts can get another state around it.
    let same =
        |(one, other): (&Network, &Network)| one == other || one.number == other.number && unused.contains(&one.top);
    if before.networks.len() != after.networks.len() || !before.networks.iter().zip(&after.networks).all(same) {
        return no(None, "it changes which networks of states there are".into());
    }
    // What was changed in a state that nothing leads to, such as when one inside of it got lost, changes nothing.
    let (old, mut new) = (by_number(before)?, by_number(after)?);
    new.retain(|number, _| !(unused.contains(number) && still_unused.contains(number)));
    starts_no_test(after, &old, &new, &still_unused)?;
    let is_kept = |number: &u32| !unused.contains(number) || new.get(number) == old.get(number);

    let mut asking = Asking::default();
    asking.add(before, old.values().copied().filter(|state| !unused.contains(&state.number)));
    asking.add(after, new.values().copied().filter(|state| !still_unused.contains(&state.number)));
    for (number, state) in old.iter().filter(|(number, _)| !unused.contains(number)) {
        let Some(now) = new.get(number) else { return no(*number, format!("{state} isn't there any more")) };
        if asking.states.contains(number) && now != state {
            return no(
                *number,
                format!("{state} asks what somebody owns or whether they're signed in, and changes. {NOT_OURS}"),
            );
        }
    }
    let is_new = |number: &u32| unused.contains(number) || !old.contains_key(number);
    if let Some((number, state)) = new.iter().find(|(number, _)| asking.states.contains(number) && is_new(number)) {
        return no(
            *number,
            format!(
                "{state} asks what somebody owns or whether they're signed in, and nothing in the game leads to it. So \
                 it can't come into use. {NOT_OURS}"
            ),
        );
    }
    let nothing = State::new(0, "");
    for number in old.keys().chain(new.keys()).collect::<BTreeSet<_>>() {
        // What was in the place of a new state is gone, and nobody misses it.
        let was = old.get(number).filter(|_| is_kept(number)).copied().unwrap_or(&nothing);
        let now = new.get(number).copied().unwrap_or(&nothing);
        if was != now {
            asking.hold_against(*number, was, now)?;
        }
    }

    let marks = |states: &BTreeMap<u32, &State>| {
        let mut marks = Marks::default();
        states.values().for_each(|state| marks.state(state));
        marks
    };
    // What was in the place of a new state counts as nothing here too.
    let kept = old.iter().filter(|(number, _)| is_kept(number)).map(|(number, state)| (*number, *state)).collect();
    marks(&new).hold_against(&marks(&kept), is_sold).map_err(|why| Refused { state: None, why })
}

/// The networks that were left in the game for tests have such questions too, and nothing starts them. They're started by
/// their number.
fn starts_no_test(
    after: &StateMachine,
    old: &BTreeMap<u32, &State>,
    new: &BTreeMap<u32, &State>,
    unused: &HashSet<u32>,
) -> Result<(), Refused> {
    let tests = after.networks.iter().filter(|network| unused.contains(&network.top));
    let tests: HashSet<_> = tests.map(|network| network.number.to_string()).collect();
    let changed = new.iter().filter(|(number, state)| old.get(*number) != Some(*state));
    for (number, state) in changed.filter(|(number, _)| !unused.contains(number)) {
        if texts(&state.parameters).iter().any(|text| tests.contains(*text)) {
            return no(*number, format!("{state} starts a network that was left in the game for tests"));
        }
    }
    Ok(())
}

fn by_number(machine: &StateMachine) -> Result<BTreeMap<u32, &State>, Refused> {
    let states: BTreeMap<_, _> = machine.states.iter().map(|state| (state.number, state)).collect();
    if states.len() != machine.states.len() {
        return no(None, "two of its states have the same number".into());
    }
    Ok(states)
}

/// A way into a state inside of a network, by the entry of the network, and a way out of one, with that state.
type Entering<'a> = (Name, &'a Target);
type Leaving<'a> = (u32, &'a Exit);

/// The states that ask, and the exits with which others pass on the answer.
#[derive(Default)]
struct Asking {
    states: HashSet<u32>,
    answers: HashSet<(u32, Name)>,
}

impl Asking {
    fn add<'a>(&mut self, machine: &StateMachine, states: impl Iterator<Item = &'a State>) {
        let known = machine.behaviours_by_id();
        let is_asking = |state: &&State| match known.get(&state.behaviour) {
            Some(behaviour) => {
                asks(&behaviour.name.to_string(), &behaviour.label)
                    || texts(&state.parameters).iter().any(|text| has_word(text) || words_of(text).any(is_condition))
            }
            // The game has two whose behaviour isn't listed. Nobody can tell what they are.
            None => true,
        };
        self.states.extend(states.filter(is_asking).map(|state| state.number));
        // A state around one that asks is left through an exit of its own for each answer. So is one around that.
        loop {
            let ways = machine.states.iter().flat_map(|network| {
                self.exits(network).into_iter().filter_map(|(_, exit)| match exit.way {
                    Way::Out(name) => Some((network.number, name)),
                    _ => None,
                })
            });
            let more: Vec<_> = ways.filter(|way| !self.answers.contains(way)).collect();
            if more.is_empty() {
                break;
            }
            self.answers.extend(more);
        }
    }

    /// The exits in a network with which a state that asks is left, or that pass on what it said.
    fn exits<'a>(&self, network: &'a State) -> Vec<Leaving<'a>> {
        let exits = network.inside.iter().flat_map(|Inside { state, exits }| exits.iter().map(|exit| (*state, exit)));
        exits
            .filter(|(state, exit)| self.states.contains(state) || self.answers.contains(&(*state, exit.name)))
            .collect()
    }

    /// The ways through a network that lead into a state that asks, or out of one.
    fn ways<'a>(&self, network: &'a State) -> (Vec<Entering<'a>>, Vec<Leaving<'a>>) {
        let is_asking = |target: &&Target| self.states.contains(&target.state);
        let entered =
            network.entries.iter().flat_map(|entry| entry.into.iter().filter(is_asking).map(|to| (entry.name, to)));
        let mut ways = self.exits(network);
        let exits = network.inside.iter().flat_map(|Inside { state, exits }| exits.iter().map(|exit| (*state, exit)));
        ways.extend(exits.filter(
            |(_, exit)| matches!(&exit.way, Way::Into(targets) if targets.iter().any(|target| is_asking(&target))),
        ));
        (entered.collect(), ways)
    }

    fn hold_against(&self, network: u32, was: &State, now: &State) -> Result<(), Refused> {
        let ((entered, exits), (enters, leads)) = (self.ways(was), self.ways(now));
        if let Some((state, exit)) = missing(&leads, &exits).or_else(|| missing(&exits, &leads)) {
            return no(
                state,
                format!(
                    "the exit {} of state {state} in {network} belongs to a state that asks what somebody owns or whether \
                     they're signed in, or leads into one. So it stays as the game has it",
                    exit.name
                ),
            );
        }
        if let Some((_, target)) = missing(&enters, &entered).or_else(|| missing(&entered, &enters)) {
            return no(
                network,
                format!(
                    "state {network} enters state {} in another way than in the game, and that one asks what somebody owns \
                     or whether they're signed in",
                    target.state
                ),
            );
        }
        Ok(())
    }
}

fn missing<T: Copy + PartialEq>(from: &[T], these: &[T]) -> Option<T> {
    these.iter().find(|one| !from.contains(one)).copied()
}

fn texts(parameters: &[Parameter]) -> Vec<&str> {
    let mut found = Vec::new();
    for parameter in parameters {
        match &parameter.values {
            Values::Texts(texts) => found.extend(texts.iter().map(String::as_str)),
            Values::Tables(tables) => tables.iter().for_each(|table| found.extend(self::texts(table))),
        }
    }
    found
}

impl Marks {
    /// What the parameters of a state say, such as the number of the screen that it opens.
    fn state(&mut self, state: &State) {
        let here = Here::element(i64::from(state.number));
        self.elements.insert(here.element);
        for parameter in &state.parameters {
            let there = here.with(NameHash::of(&parameter.name.to_string()));
            for text in texts(std::slice::from_ref(parameter)) {
                self.text(text, &there);
            }
        }
    }
}
