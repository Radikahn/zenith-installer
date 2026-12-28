use std::collections::BTreeMap;

use super::{Entry, Error, Exit, Inside, Links, Name, Result, State, StateMachine, Target, Values, Way};

impl StateMachine {
    /// A new state that does the same as one that's there, with other values for some of its
    /// parameters. Nothing is inside it, and nothing leads there. [`take_over`](Self::take_over)
    /// finds a place for it.
    pub fn one_like(&self, like: u32, number: u32, label: &str, values: &BTreeMap<Name, String>) -> Result<State> {
        let like = self.state(like)?;
        let mut parameters = like.parameters.clone();
        for (name, value) in values {
            let Some(parameter) = parameters.iter_mut().find(|parameter| parameter.name == *name) else {
                let names: Vec<_> = parameters.iter().map(|parameter| parameter.name.to_string()).collect();
                return Err(Error::new(format!(
                    "state {} ({}) has no parameter {name}. It has: {}",
                    like.number,
                    like.label,
                    if names.is_empty() { "none".to_owned() } else { names.join(", ") }
                )));
            };
            parameter.values = Values::Texts(vec![value.clone()]);
        }
        if parameters.iter().any(|parameter| matches!(parameter.values, Values::Tables(_))) {
            return Err(Error::new(format!(
                "state {} ({}) belongs to signing in, which mods don't touch",
                like.number, like.label
            )));
        }
        Ok(State {
            behaviour: like.behaviour,
            flag: like.flag,
            entries: like.entries.iter().map(|entry| Entry { name: entry.name, into: vec![] }).collect(),
            parameters,
            ..State::new(number, label)
        })
    }

    /// Puts a state in the place of one that the game doesn't use. Whatever led to the old one is
    /// gone afterwards, so the new one has to be [given exits](Self::set_exit) and be entered.
    ///
    /// The game has no memory for more states. So this is the way to one of our own.
    pub fn take_over(&mut self, unused: u32, new: State) -> Result<()> {
        self.is_unused(unused)?;
        if new.number != unused {
            self.is_free(new.number)?;
        }
        self.forget(unused);
        // A network says what its top state does, too.
        for network in self.networks.iter_mut().filter(|network| network.top == unused) {
            (network.top, network.behaviour) = (new.number, new.behaviour);
        }
        *self.state_mut(unused)? = new;
        Ok(())
    }

    /// Takes out what's inside a state that the game doesn't use, which makes the file smaller. The
    /// state itself stays.
    pub fn empty(&mut self, unused: u32) -> Result<()> {
        self.is_unused(unused)?;
        let state = self.state_mut(unused)?;
        state.inside.clear();
        state.entries.iter_mut().for_each(|entry| entry.into.clear());
        Ok(())
    }

    /// The file, with [room made](Self::empty) in states that the game doesn't use, one after the other, until it has no
    /// more than `most` bytes. If all of them aren't enough, it's still larger.
    ///
    /// Without a need nothing is taken out: what's there may be of use to whoever looks at the file.
    pub fn no_larger(&mut self, most: usize, unused: impl IntoIterator<Item = u32>) -> Result<Vec<u8>> {
        let mut bytes = self.to_bytes()?;
        for number in unused {
            if bytes.len() <= most {
                break;
            }
            self.empty(number)?;
            bytes = self.to_bytes()?;
        }
        Ok(bytes)
    }

    /// Gives a state another number, here and wherever it's mentioned.
    pub fn renumber(&mut self, old: u32, new: u32) -> Result<()> {
        self.is_free(new)?;
        self.state_mut(old)?.number = new;
        let networks = self.networks.iter_mut().map(|network| &mut network.top);
        let states = self.states.iter_mut().flat_map(State::mentioned);
        for number in networks.chain(states).filter(|number| **number == old) {
            *number = new;
        }
        Ok(())
    }

    fn is_unused(&self, number: u32) -> Result<()> {
        let state = self.state(number)?;
        if Links::new(self).unused().iter().any(|unused| unused.number == number) {
            return Ok(());
        }
        Err(Error::new(format!("the game needs {state}, so nothing can take its place. `state.unused` has the others")))
    }

    fn is_free(&self, number: u32) -> Result<()> {
        match self.state(number) {
            Ok(state) => Err(Error::new(format!("there is a state {number} already ({})", state.label))),
            Err(_) => Ok(()),
        }
    }

    /// Takes away everything that leads to a state.
    fn forget(&mut self, number: u32) {
        for state in &mut self.states {
            for entry in &mut state.entries {
                entry.into.retain(|target| target.state != number);
            }
            state.inside.retain(|inside| inside.state != number);
            for exit in state.inside.iter_mut().flat_map(|inside| &mut inside.exits) {
                if let Way::Into(targets) = &mut exit.way {
                    targets.retain(|target| target.state != number);
                    if targets.is_empty() {
                        exit.way = Way::Nowhere;
                    }
                }
            }
        }
    }

    /// Says what happens in a network when a state is left through an exit. Gives back what
    /// happened before, if the network knew this exit already.
    ///
    /// `network` is the number of the state around it. Other networks with the same state in them
    /// stay as they are.
    pub fn set_exit(&mut self, network: u32, state: u32, exit: Name, way: Way) -> Result<Option<Way>> {
        self.state(state)?;
        if let Way::Into(targets) = &way {
            self.can_enter(targets)?;
        }
        let around = self.state_mut(network)?;
        let at = around.inside.iter().position(|inside| inside.state == state).unwrap_or_else(|| {
            around.inside.push(Inside { state, exits: vec![] });
            around.inside.len() - 1
        });
        let exits = &mut around.inside[at].exits;
        match exits.iter_mut().find(|known| known.name == exit) {
            Some(known) => Ok(Some(std::mem::replace(&mut known.way, way))),
            None => {
                exits.push(Exit { name: exit, way });
                Ok(None)
            }
        }
    }

    /// Enters one more state together with a network, through one of the network's entries.
    pub fn enter_with(&mut self, network: u32, entry: Name, target: Target) -> Result<()> {
        self.can_enter(std::slice::from_ref(&target))?;
        let around = self.state_mut(network)?;
        let label = around.label.clone();
        let entry = around
            .entries
            .iter_mut()
            .find(|known| known.name == entry)
            .ok_or_else(|| no_entry(network, &label, entry))?;
        if !entry.into.contains(&target) {
            entry.into.push(target);
        }
        Ok(())
    }

    fn can_enter(&self, targets: &[Target]) -> Result<()> {
        for target in targets {
            let state = self.state(target.state)?;
            if !state.entries.iter().any(|entry| entry.name == target.entry) {
                return Err(no_entry(state.number, &state.label, target.entry));
            }
        }
        Ok(())
    }
}

impl State {
    /// The number of every state that it mentions, wherever that is.
    pub(super) fn mentioned(&mut self) -> Vec<&mut u32> {
        let mut found = Vec::new();
        for target in self.entries.iter_mut().flat_map(|entry| &mut entry.into) {
            found.push(&mut target.state);
        }
        for inside in &mut self.inside {
            found.push(&mut inside.state);
            for exit in &mut inside.exits {
                if let Way::Into(targets) = &mut exit.way {
                    found.extend(targets.iter_mut().map(|target| &mut target.state));
                }
            }
        }
        found
    }
}

fn no_entry(number: u32, label: &str, entry: Name) -> Error {
    Error::new(format!("state {number} ({label}) has no entry {entry}"))
}
