use std::collections::{HashMap, HashSet};
use std::fmt;

use super::{Inside, Name, State, StateMachine, Target, Way};

/// The top states of the networks that the game's makers left in the file for tests and trade
/// fairs. They're the only ones in the file that nothing else in the game's data names, so nothing
/// starts them.
pub const TEST_NETWORKS: [u32; 7] = [265_077, 984_110, 1_094_515, 1_128_388, 1_128_764, 1_134_016, 1_676_428];

/// What enters a state.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Link {
    /// The state around the network that this happens in.
    pub network: u32,
    /// The state that's left for it, or `None` if it's entered together with the network.
    pub from: Option<u32>,
    /// The exit of that state, or the entry of the network.
    pub through: Name,
    /// The entry of the state itself.
    pub entry: Name,
}

/// What leads where, for the whole state machine.
pub struct Links<'a> {
    machine: &'a StateMachine,
    states: HashMap<u32, &'a State>,
    to: HashMap<u32, Vec<Link>>,
    around: HashMap<u32, Vec<u32>>,
}

impl<'a> Links<'a> {
    pub fn new(machine: &'a StateMachine) -> Self {
        let states = machine.states.iter().map(|state| (state.number, state)).collect();
        let (mut to, mut around) = (HashMap::<_, Vec<_>>::new(), HashMap::<_, Vec<_>>::new());
        for network in &machine.states {
            for member in network.members() {
                around.entry(member).or_default().push(network.number);
            }
            let mut add = |from, through, targets: &[Target]| {
                for target in targets {
                    let link = Link { network: network.number, from, through, entry: target.entry };
                    to.entry(target.state).or_default().push(link);
                }
            };
            for entry in &network.entries {
                add(None, entry.name, &entry.into);
            }
            for Inside { state, exits } in &network.inside {
                for exit in exits {
                    if let Way::Into(targets) = &exit.way {
                        add(Some(*state), exit.name, targets);
                    }
                }
            }
        }
        Self { machine, states, to, around }
    }

    pub fn state(&self, number: u32) -> Option<&'a State> {
        self.states.get(&number).copied()
    }

    /// Everything that enters this state.
    pub fn to(&self, state: u32) -> &[Link] {
        self.to.get(&state).map_or(&[], Vec::as_slice)
    }

    /// The states whose networks have this one inside.
    pub fn around(&self, state: u32) -> &[u32] {
        self.around.get(&state).map_or(&[], Vec::as_slice)
    }

    /// Every state that can run, starting from all networks but those for tests.
    pub(super) fn in_use(&self) -> HashSet<u32> {
        let tops = self.machine.networks.iter().map(|network| network.top);
        let mut open: Vec<_> = tops.filter(|top| !TEST_NETWORKS.contains(top)).collect();
        let mut seen = HashSet::new();
        while let Some(number) = open.pop() {
            if let Some(state) = self.state(number)
                && seen.insert(number)
            {
                open.extend(state.members());
            }
        }
        seen
    }

    /// The states that nothing leads to but the networks for tests. A mod can take them over.
    pub fn unused(&self) -> Vec<&'a State> {
        let in_use = self.in_use();
        self.machine.states.iter().filter(|state| !in_use.contains(&state.number)).collect()
    }

    /// What can't work, each once. The unchanged game has none of these.
    pub fn faults(&self) -> Vec<Fault<'a>> {
        let mut faults = Vec::new();
        for network in &self.machine.states {
            for target in network.targets() {
                let Some(state) = self.state(target.state) else {
                    faults.push(Fault::NoState { network, number: target.state });
                    continue;
                };
                if !state.entries.iter().any(|entry| entry.name == target.entry) {
                    faults.push(Fault::NoEntry { network, state, entry: target.entry });
                }
            }
            for inside in &network.inside {
                let Some(state) = self.state(inside.state) else { continue };
                let unknown = |out: &Name| !inside.exits.iter().any(|exit| exit.name == *out);
                let unknown = state.ways_out().into_iter().filter(unknown);
                faults.extend(unknown.map(|exit| Fault::NoWay { network, state, exit }));
            }
        }
        let mut known = HashSet::new();
        faults.retain(|fault| known.insert(fault.to_string()));
        faults
    }
}

/// Something that can't work in a state machine. As text, it's a sentence.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault<'a> {
    /// The network leads to a state that isn't there.
    NoState { network: &'a State, number: u32 },
    /// The network enters a state through an entry that it doesn't have.
    NoEntry { network: &'a State, state: &'a State, entry: Name },
    /// A state can be left through an exit, and a network with it inside doesn't say what's next.
    NoWay { network: &'a State, state: &'a State, exit: Name },
}

impl<'a> Fault<'a> {
    /// The state around the network where it is.
    pub fn network(&self) -> &'a State {
        match self {
            Self::NoState { network, .. } | Self::NoEntry { network, .. } | Self::NoWay { network, .. } => network,
        }
    }
}

impl fmt::Display for Fault<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoState { network, number } => write!(f, "{network} leads to state {number}, which isn't there"),
            Self::NoEntry { network, state, entry } => {
                write!(f, "{network} enters {state} through {entry}, which it doesn't have")
            }
            Self::NoWay { network, state, exit } => write!(
                f,
                "{state} can be left through {exit}, but in the network of {network} nothing says where that leads"
            ),
        }
    }
}

/// `state 1135406 (Pause menu)`, for messages.
impl fmt::Display for State {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "state {} ({})", self.number, self.label)
    }
}

impl State {
    /// The exits that its own network leads to, each once.
    pub fn ways_out(&self) -> Vec<Name> {
        let exits = self.inside.iter().flat_map(|inside| &inside.exits);
        let mut out: Vec<_> =
            exits.filter_map(|exit| if let Way::Out(name) = exit.way { Some(name) } else { None }).collect();
        out.sort();
        out.dedup();
        out
    }
}
