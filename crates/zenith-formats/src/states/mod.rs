//! The state machine: what the game does next, which screen it opens, and which parts of the HUD
//! are on.
//!
//! [`StateMachine`] is the whole file as values. Reading one and writing it again gives the same
//! bytes. It isn't patched but written afresh, so what a state had before it was changed takes no
//! room any more. That matters, because the game has hardly any memory for a larger one.
//!
//! ```
//! use zenith_formats::states::{Entry, Name, State, StateMachine};
//!
//! let boot = State { entries: vec![Entry { name: Name::ENTER, into: vec![] }], ..State::new(7, "Boot") };
//! let machine = StateMachine { states: vec![boot], ..StateMachine::default() };
//! let read = StateMachine::from_bytes(&machine.to_bytes()?)?;
//! assert_eq!(read.state(7)?.label, "Boot");
//! # Ok::<(), zenith_formats::states::Error>(())
//! ```

mod change;
mod file;
mod links;
mod merge;
mod name;

use std::collections::HashMap;
use std::fmt;

use crate::ResourceId;

pub use links::{Fault, Link, Links, TEST_NETWORKS};
pub use merge::Apart;
pub use name::Name;

/// Where the game's own is. The others are in the files of cars whose roof or spoiler moves.
pub const BUNDLE: &str = "GAMELOGIC/GAMEMODES.BNDL";
pub const RESOURCE: ResourceId = ResourceId(0x0100_0000_000E_F1E8);

/// What's wrong with a state machine, or with a change of one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Error(String);

impl Error {
    pub(crate) fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Error {}

pub type Result<T, E = Error> = std::result::Result<T, E>;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StateMachine {
    pub networks: Vec<Network>,
    pub variables: Vec<Variables>,
    pub states: Vec<State>,
    pub behaviours: Vec<Behaviour>,
}

/// One of the state machines in the file. They run beside each other.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Network {
    /// The state around all others. Eight of the game's file aren't in there.
    pub top: u32,
    /// The top state's behaviour.
    pub behaviour: u32,
    /// What a state calls it by that starts it.
    pub number: u32,
}

/// Variables with their first values, which a state can bring along. Bindings read them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Variables {
    pub number: u32,
    pub name: String,
    pub json: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct State {
    pub number: u32,
    /// The [`Behaviour`], by its [id](Behaviour::id).
    pub behaviour: u32,
    /// For people. The file has it once more wherever the state is mentioned.
    pub label: String,
    pub entries: Vec<Entry>,
    /// The states inside that have exits, and where those lead. Others inside are only named where
    /// they're entered.
    pub inside: Vec<Inside>,
    pub parameters: Vec<Parameter>,
    /// The [`Variables`] that come with it, or 0.
    pub variables: u32,
    /// 0, 1 or 2. States have a 1 that are over at once, probably.
    pub flag: u8,
}

/// A way into a state, and what it enters inside.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub name: Name,
    pub into: Vec<Target>,
}

/// A state that's entered, through which of its entries.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    pub state: u32,
    pub entry: Name,
}

/// A state in a network.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Inside {
    pub state: u32,
    pub exits: Vec<Exit>,
}

/// What happens when a state in a network is left through an exit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Exit {
    pub name: Name,
    pub way: Way,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Way {
    Nowhere,
    /// On to other states of the same network.
    Into(Vec<Target>),
    /// Out of the network, through this exit of the state around it.
    Out(Name),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Parameter {
    pub name: Name,
    pub kind: u16,
    pub values: Values,
}

impl Parameter {
    /// Its first value, which for most is the only one.
    pub fn text(&self) -> Option<&str> {
        match &self.values {
            Values::Texts(texts) => texts.first().map(String::as_str),
            Values::Tables(_) => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Values {
    /// Also numbers and `True` are texts.
    Texts(Vec<String>),
    /// Kind 6: each value is a list of parameters again. Only three states of the sign-in have it.
    Tables(Vec<Vec<Parameter>>),
}

/// Something that a state can do: open a screen, wait, call a function of the game.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Behaviour {
    pub name: Name,
    /// What it's called in plain English.
    pub label: String,
    pub entries: Vec<Name>,
    pub exits: Vec<Name>,
    pub parameters: Vec<Parameter>,
    /// Parameters that the file has room for, but doesn't list. Only the one behaviour with
    /// tables has some.
    pub unlisted: usize,
}

impl Behaviour {
    /// What states call it by.
    pub fn id(&self) -> u32 {
        !crc32fast::hash(self.name.to_string().as_bytes())
    }

    /// Names have no dots, but six behaviours are called by one where the name has a space.
    fn id_with_dots(&self) -> u32 {
        !crc32fast::hash(self.name.to_string().replace(' ', ".").as_bytes())
    }
}

impl State {
    /// A state that does nothing.
    pub fn new(number: u32, label: impl Into<String>) -> Self {
        Self {
            number,
            behaviour: 0,
            label: label.into(),
            entries: vec![],
            inside: vec![],
            parameters: vec![],
            variables: 0,
            flag: 0,
        }
    }

    pub fn parameter(&self, name: &str) -> Option<&Parameter> {
        self.parameters.iter().find(|parameter| parameter.name.to_string() == name)
    }

    /// Every state that it enters, by an entry or by an exit of a state inside.
    pub fn targets(&self) -> impl Iterator<Item = &Target> {
        let by_exits = self.inside.iter().flat_map(|inside| &inside.exits).filter_map(|exit| match &exit.way {
            Way::Into(targets) => Some(targets),
            Way::Nowhere | Way::Out(_) => None,
        });
        self.entries.iter().map(|entry| &entry.into).chain(by_exits).flatten()
    }

    /// Every state inside, each once: those with exits, and those that are only entered.
    pub fn members(&self) -> Vec<u32> {
        let mut members = Vec::new();
        for state in self.inside.iter().map(|inside| inside.state).chain(self.targets().map(|target| target.state)) {
            if !members.contains(&state) {
                members.push(state);
            }
        }
        members
    }
}

impl StateMachine {
    pub fn state(&self, number: u32) -> Result<&State> {
        self.states.iter().find(|state| state.number == number).ok_or_else(|| no_state(number))
    }

    pub fn state_mut(&mut self, number: u32) -> Result<&mut State> {
        self.states.iter_mut().find(|state| state.number == number).ok_or_else(|| no_state(number))
    }

    /// Behaviours by what states call them. Two states of the game have one that isn't listed.
    pub fn behaviours_by_id(&self) -> HashMap<u32, &Behaviour> {
        let ids = self.behaviours.iter().flat_map(|one| [(one.id_with_dots(), one), (one.id(), one)]);
        ids.collect()
    }
}

fn no_state(number: u32) -> Error {
    Error::new(format!("the state machine has no state {number}"))
}
