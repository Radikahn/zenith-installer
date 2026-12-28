//! Two changes of the same state machine, put together: what's there already, and what comes to it.
//!
//! The game has no room for more states, so a new one takes the place of one that the game doesn't use, and with it that
//! one's number. Whoever makes one starts with the same places. So a number says nothing about whose state it is, and what
//! comes later usually has to move. What's there already never does: somebody could know it by its number.
//!
//! | | Together |
//! |---|---|
//! | A new state | It comes in, at a place that's free. One that both brought, with all that it says and all that's said about it, comes once |
//! | An exit, what an entry enters, a parameter, or anything else of a state of the game | If only one of them changed it, or both in the same way, that counts. Else they're [apart](Apart) |
//! | The whole | Nothing in it may be a [fault](super::Fault), everything that one of them made or changed is still entered from somewhere, and it isn't larger than the unchanged one |
//!
//! Only what's in use counts as a change. What one of them says in a state that nothing leads to any more, or in a place
//! that nobody uses, does nothing there, and could lead to a place that's somebody else's in the other.
//!
//! Nobody wins: where an exit leads to one screen or to another, one of the two would be there with no way to it.
//!
//! What comes in can be a stranger's. It's no larger than the game's own, or it isn't looked at, and every loop here ends
//! after as many rounds as there are states.

use std::collections::{BTreeMap, HashMap, HashSet};

use super::{Exit, Inside, Links, Name, Network, Parameter, State, StateMachine, TEST_NETWORKS, Target, Way};

/// Why two changes don't go together. The numbers are those of what's there, or of the place that a state would get.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Apart {
    /// In this network, both say where this exit of a state leads, and they don't say the same.
    Exit { network: u32, state: u32, exit: Name },
    /// Both changed the same thing of this state, such as a parameter or what it enters, and not in the same way.
    State(u32),
    /// One of them took away every way to this state, which the other made or changed.
    Lost(u32),
    /// Each works by itself, and in this network the two together don't.
    Fault(u32),
    /// There's no place left for a new state, or it would all be larger than the game's own.
    NoRoom,
    /// One of them isn't a change of this state machine that anybody could put together with another: it has other
    /// networks or behaviours, two states with one number, or it lacks one of the game's. Or what comes of both couldn't
    /// be read again.
    Unlike,
}

impl StateMachine {
    /// What comes of `there` and `new`, which are both changes of this one.
    pub fn merge(&self, there: &Self, new: &Self) -> Result<Self, Apart> {
        let size = |machine: &Self| machine.to_bytes().map(|bytes| bytes.len()).map_err(|_| Apart::Unlike);
        let most = size(self)?;
        if size(new)? > most {
            return Err(Apart::NoRoom);
        }
        let old = by_number(self)?;
        let unused: Vec<_> = Links::new(self).unused().iter().map(|state| state.number).collect();
        let as_it_is = there;
        let [there, new] = [there, new].map(|machine| self.in_use_of(machine, &unused));
        let (there, new) = (Changed::of(&there, self, &old)?, Changed::of(&new, self, &old)?);
        if let Some(fault) = new.links.faults().iter().find(|fault| new.in_use.contains(&fault.network().number)) {
            return Err(Apart::Fault(fault.network().number));
        }
        // A network that nothing starts gets another state around it when all other places are taken.
        let networks = [there.machine, new.machine].map(|machine| &machine.networks);
        let is_same =
            |(was, now): (&Network, &Network)| was == now || was.number == now.number && unused.contains(&was.top);
        if networks.iter().any(|now| now.len() != self.networks.len() || !self.networks.iter().zip(*now).all(is_same)) {
            return Err(Apart::Unlike);
        }
        if new.own.len().max(there.own.len()) > unused.len() {
            return Err(Apart::NoRoom);
        }

        let numbers = self.numbers(&there, &new, &unused)?;
        let mut both = there.machine.clone();
        let come: Vec<_> = new.own.iter().filter(|number| !there.in_use.contains(&numbers[number])).collect();
        // Whoever takes a place is forgotten everywhere, so all have to have theirs before one leads to another.
        for number in &come {
            let bare = State { behaviour: new.states[number].behaviour, ..State::new(numbers[number], "") };
            both.take_over(numbers[number], bare).map_err(|_| Apart::Unlike)?;
        }
        for number in &come {
            let state = renumbered(new.states[number], &numbers);
            *both.state_mut(numbers[number]).map_err(|_| Apart::Unlike)? = state;
        }

        // What has to be there in the end with a way to it.
        let (reached_there, reached_new) = (reached(&there.states, there.machine), reached(&new.states, new.machine));
        let mut needed: Vec<u32> = there.own.iter().copied().filter(|number| reached_there.contains(number)).collect();
        needed.extend(new.own.iter().filter(|number| reached_new.contains(number)).map(|number| numbers[number]));
        for now in &mut both.states {
            let Some(was) = old.get(&now.number).filter(|was| !unused.contains(&was.number)) else { continue };
            if *now != **was && reached_there.contains(&was.number) {
                needed.push(was.number);
            }
            let comes = renumbered(new.states[&was.number], &numbers);
            if comes == **was {
                continue;
            }
            if reached_new.contains(&was.number) {
                needed.push(was.number);
            }
            *now = state(was, now, &comes)?;
        }
        let links = Links::new(&both);
        let in_use = links.in_use();
        let faults: HashSet<_> = links.faults().iter().map(|fault| fault.network().number).collect();
        if let Some(network) =
            both.states.iter().find(|state| faults.contains(&state.number) && in_use.contains(&state.number))
        {
            return Err(Apart::Fault(network.number));
        }
        let still_reached = reached(&by_number(&both)?, &both);
        if let Some(lost) = needed.into_iter().find(|number| !still_reached.contains(number)) {
            return Err(Apart::Lost(lost));
        }
        // Nothing comes in, so nothing is touched, and nothing is made smaller either.
        if both == *there.machine {
            return Ok(as_it_is.clone());
        }
        // Where nothing leads, nobody misses it.
        for number in faults {
            both.empty(number).map_err(|_| Apart::Unlike)?;
        }
        let free: Vec<_> = unused.into_iter().filter(|number| !in_use.contains(number)).collect();
        let bytes = both.no_larger(most, free).map_err(|_| Apart::Unlike)?;
        // One that couldn't be read again would be in the way of whatever comes next.
        match Self::from_bytes(&bytes) {
            _ if bytes.len() > most => Err(Apart::NoRoom),
            Ok(_) => Ok(both),
            Err(_) => Err(Apart::Unlike),
        }
    }

    /// A change of this one, in which every state of the game that it doesn't use any more is as it was.
    fn in_use_of(&self, changed: &Self, unused: &[u32]) -> Self {
        let mut changed = changed.clone();
        let in_use = Links::new(&changed).in_use();
        let known = self.states.iter().filter(|state| !unused.contains(&state.number));
        let known: HashMap<u32, &State> = known.map(|state| (state.number, state)).collect();
        for now in changed.states.iter_mut().filter(|now| !in_use.contains(&now.number)) {
            if let Some(was) = known.get(&now.number) {
                *now = (*was).clone();
            }
        }
        changed
    }

    /// Where each state that `new` brings comes to be. The same one again is where it is already. Another one stays where
    /// it was if nobody's there, or else gets the first place that's free.
    fn numbers(&self, there: &Changed, new: &Changed, unused: &[u32]) -> Result<HashMap<u32, u32>, Apart> {
        let mut numbers = same(there, new);
        let is_free = |number: &u32| !there.in_use.contains(number) && there.states.contains_key(number);
        let mut free: Vec<u32> = unused.iter().copied().filter(is_free).collect();
        // The state around a whole network is only taken when no other is left.
        free.sort_by_key(|number| self.networks.iter().any(|network| network.top == *number));
        let mut move_on = Vec::new();
        for number in new.own.iter().filter(|number| !numbers.contains_key(number)).copied().collect::<Vec<_>>() {
            match free.iter().position(|free| *free == number) {
                Some(at) => drop(numbers.insert(number, free.remove(at))),
                None => move_on.push(number),
            }
        }
        if move_on.len() > free.len() {
            return Err(Apart::NoRoom);
        }
        numbers.extend(move_on.into_iter().zip(free));
        Ok(numbers)
    }
}

/// A changed state machine, held against the unchanged one.
struct Changed<'a> {
    machine: &'a StateMachine,
    links: Links<'a>,
    states: BTreeMap<u32, &'a State>,
    in_use: HashSet<u32>,
    /// The new states: those at a place that the unchanged game doesn't use, and that something leads to now. Without
    /// that, what's there does nothing.
    own: Vec<u32>,
}

impl<'a> Changed<'a> {
    fn of(machine: &'a StateMachine, old: &StateMachine, states: &BTreeMap<u32, &State>) -> Result<Self, Apart> {
        if machine.behaviours != old.behaviours || machine.variables != old.variables {
            return Err(Apart::Unlike);
        }
        let used_before = Links::new(old).in_use();
        let now = by_number(machine)?;
        if states.keys().any(|number| used_before.contains(number) && !now.contains_key(number)) {
            return Err(Apart::Unlike);
        }
        let links = Links::new(machine);
        let in_use = links.in_use();
        let is_own = |number: &u32| in_use.contains(number) && !used_before.contains(number);
        let own = machine.states.iter().map(|state| state.number).filter(is_own).collect();
        Ok(Self { machine, links, states: now, in_use, own })
    }
}

fn by_number(machine: &StateMachine) -> Result<BTreeMap<u32, &State>, Apart> {
    let states: BTreeMap<_, _> = machine.states.iter().map(|state| (state.number, state)).collect();
    if states.len() == machine.states.len() { Ok(states) } else { Err(Apart::Unlike) }
}

/// The states that something enters, starting from all networks but those for tests. That's fewer than those in use: a
/// network can still say what comes after a state that it doesn't enter any more.
fn reached(states: &BTreeMap<u32, &State>, machine: &StateMachine) -> HashSet<u32> {
    let tops = machine.networks.iter().map(|network| network.top);
    let mut open: Vec<_> = tops.filter(|top| !TEST_NETWORKS.contains(top)).collect();
    let mut seen = HashSet::new();
    while let Some(number) = open.pop() {
        let Some(network) = states.get(&number).filter(|_| seen.insert(number)) else { continue };
        let mut next: Vec<_> =
            network.entries.iter().flat_map(|entry| &entry.into).map(|target| target.state).collect();
        let mut entered = HashSet::new();
        while let Some(state) = next.pop() {
            if !entered.insert(state) {
                continue;
            }
            let exits = network.inside.iter().filter(|inside| inside.state == state).flat_map(|inside| &inside.exits);
            for exit in exits {
                if let Way::Into(targets) = &exit.way {
                    next.extend(targets.iter().map(|target| target.state));
                }
            }
        }
        open.extend(entered);
    }
    seen
}

fn renumbered(state: &State, numbers: &HashMap<u32, u32>) -> State {
    let mut state = state.clone();
    let mentioned = state.mentioned().into_iter().filter_map(|number| Some((*numbers.get(number)?, number)));
    mentioned.for_each(|(new, number)| *number = new);
    state.number = *numbers.get(&state.number).unwrap_or(&state.number);
    state
}

// ---- a state of the game that both changed ------------------------------------------------------

/// If only one of them changed it, or both in the same way, that's what counts.
fn one<T: Clone + PartialEq>(was: &T, now: &T, comes: &T) -> Option<T> {
    match (was == now, was == comes) {
        (_, true) => Some(now.clone()),
        (true, _) => Some(comes.clone()),
        _ => (now == comes).then(|| now.clone()),
    }
}

fn state(was: &State, now: &State, comes: &State) -> Result<State, Apart> {
    if let Some(state) = one(was, now, comes) {
        return Ok(state);
    }
    let mut both = now.clone();
    let mut rest = || {
        both.behaviour = one(&was.behaviour, &now.behaviour, &comes.behaviour)?;
        both.label = one(&was.label, &now.label, &comes.label)?;
        both.variables = one(&was.variables, &now.variables, &comes.variables)?;
        both.flag = one(&was.flag, &now.flag, &comes.flag)?;
        let name = |parameter: &Parameter| parameter.name;
        both.parameters = list(&was.parameters, &now.parameters, &comes.parameters, name)?;
        both.entries = list(&was.entries, &now.entries, &comes.entries, |entry| entry.name)?;
        Some(())
    };
    rest().ok_or(Apart::State(was.number))?;
    exits(was, now, comes, &mut both.inside)?;
    Ok(both)
}

/// One by one if all have the same names in the same order, or else as a whole.
fn list<T: Clone + PartialEq>(was: &Vec<T>, now: &Vec<T>, comes: &Vec<T>, name: impl Fn(&T) -> Name) -> Option<Vec<T>> {
    let names = |list: &[T]| list.iter().map(&name).collect::<Vec<_>>();
    if names(was) != names(now) || names(was) != names(comes) {
        return one(was, now, comes);
    }
    was.iter().zip(now).zip(comes).map(|((was, now), comes)| one(was, now, comes)).collect()
}

/// The exits of the states inside, by state and name. What's new comes behind what's there.
fn exits(was: &State, now: &State, comes: &State, both: &mut Vec<Inside>) -> Result<(), Apart> {
    let network = was.number;
    let [before, there, new] = [was, now, comes].map(ways);
    let (Some(before), Some(there), Some(new)) = (before, there, new) else { return Err(Apart::State(network)) };
    for Inside { state, exits } in &comes.inside {
        if !was.inside.iter().chain(both.iter()).any(|inside| inside.state == *state) {
            both.push(Inside { state: *state, exits: vec![] });
        }
        for Exit { name, way } in exits {
            let key = (*state, *name);
            let (before, there) = (before.get(&key).copied(), there.get(&key).copied());
            if Some(way) == before || Some(way) == there {
                continue;
            }
            if there != before {
                return Err(Apart::Exit { network, state: *state, exit: *name });
            }
            let at = both.iter().position(|inside| inside.state == *state).unwrap_or_else(|| {
                both.push(Inside { state: *state, exits: vec![] });
                both.len() - 1
            });
            let known = &mut both[at].exits;
            match known.iter_mut().find(|exit| exit.name == *name) {
                Some(exit) => exit.way = way.clone(),
                None => known.push(Exit { name: *name, way: way.clone() }),
            }
        }
    }
    for (key, before) in before.iter().filter(|(key, _)| !new.contains_key(key)) {
        let (state, exit) = *key;
        match there.get(key) {
            None => {}
            Some(there) if there == before => {
                let inside = both.iter_mut().filter(|inside| inside.state == state);
                inside.for_each(|inside| inside.exits.retain(|known| known.name != exit));
            }
            Some(_) => return Err(Apart::Exit { network, state, exit }),
        }
    }
    let is_gone = |state: u32| {
        [(was, true), (comes, false)]
            .iter()
            .all(|(one, has)| one.inside.iter().any(|inside| inside.state == state) == *has)
    };
    both.retain(|inside| !(inside.exits.is_empty() && is_gone(inside.state)));
    Ok(())
}

/// `None` if a state or one of its exits stands there twice: nobody could tell which one counts.
fn ways(state: &State) -> Option<BTreeMap<(u32, Name), &Way>> {
    let (mut ways, mut known) = (BTreeMap::new(), HashSet::new());
    for Inside { state, exits } in &state.inside {
        if !known.insert(*state) {
            return None;
        }
        for exit in exits {
            if ways.insert((*state, exit.name), &exit.way).is_some() {
                return None;
            }
        }
    }
    Some(ways)
}

// ---- the same new state in both -----------------------------------------------------------------

/// What's said in a state or about it. Two states are the same if all of these are.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
enum Word {
    /// What a line is about.
    Entry,
    Inside,
    Exit,
    LeftFrom,
    EnteredFrom,
    /// The three ways.
    Nowhere,
    Into,
    Out,
    Name(Name),
    /// One of the game's states, by its number.
    Game(u32),
    /// One of the new ones: first by its place in [`Changed::own`], and then by its kind.
    Own(usize),
}

/// The states that both brought, by the number that they have in `new`: with it comes the one in `there`.
///
/// Whether two are the same depends on the ones that they lead to, and those may lead back. So it starts with all being of
/// one kind that look the same by themselves, and takes the kinds apart as long as what they lead to is of different
/// kinds. Two of a kind on the same side could each be the one, so then none is.
fn same(there: &Changed, new: &Changed) -> HashMap<u32, u32> {
    let sides = [there, new];
    let own: Vec<(usize, u32)> =
        sides.iter().enumerate().flat_map(|(side, one)| one.own.iter().map(move |number| (side, *number))).collect();
    let states: Vec<&State> = own.iter().map(|(side, number)| sides[*side].states[number]).collect();
    // The new ones of both, counted through.
    let at = |side: usize| if side == 0 { 0 } else { there.own.len() };
    let said: Vec<_> = (0..2).flat_map(|side| says(sides[side], at(side))).collect();

    let mut looks: Vec<&State> = Vec::new();
    let mut kinds: Vec<usize> = Vec::new();
    for state in &states {
        kinds.push(looks.iter().position(|known| look_the_same(known, state)).unwrap_or_else(|| {
            looks.push(state);
            looks.len() - 1
        }));
    }
    let mut count = looks.len();
    loop {
        let mut known = HashMap::new();
        let mut next = Vec::new();
        for (kind, lines) in kinds.iter().zip(&said) {
            let by_kind = |word: &Word| if let Word::Own(own) = word { Word::Own(kinds[*own]) } else { *word };
            let mut lines: Vec<Vec<Word>> = lines.iter().map(|line| line.iter().map(by_kind).collect()).collect();
            lines.sort();
            let number = known.len();
            next.push(*known.entry((*kind, lines)).or_insert(number));
        }
        kinds = next;
        // They're only ever taken further apart.
        if known.len() == count {
            break;
        }
        count = known.len();
    }

    let mut pairs = vec![None; count];
    for (kind, pair) in pairs.iter_mut().enumerate() {
        let of_kind: Vec<_> = (0..own.len()).filter(|one| kinds[*one] == kind).collect();
        *pair = match of_kind[..] {
            [one, other] if own[one].0 != own[other].0 => Some((one, other)),
            _ => None,
        };
    }
    // One that leads to a state of which there are two isn't the same either: it leads to another one.
    loop {
        let stays = |of: usize| {
            let mut words = said[of].iter().flatten();
            words.all(|word| !matches!(word, Word::Own(own) if pairs[kinds[*own]].is_none()))
        };
        let lost: Vec<_> =
            (0..count).filter(|kind| pairs[*kind].is_some_and(|(one, other)| !(stays(one) && stays(other)))).collect();
        if lost.is_empty() {
            break;
        }
        lost.into_iter().for_each(|kind| pairs[kind] = None);
    }
    pairs.into_iter().flatten().map(|(one, other)| (own[other].1, own[one].1)).collect()
}

fn look_the_same(one: &State, other: &State) -> bool {
    let look = |state: &State| (state.behaviour, state.variables, state.flag);
    look(one) == look(other) && one.label == other.label && one.parameters == other.parameters
}

/// For each new state, what it says about others, and what the game's own networks say about it. What the new networks
/// say, they say themselves.
fn says(side: &Changed, first: usize) -> Vec<Vec<Vec<Word>>> {
    let places: HashMap<u32, usize> = side.own.iter().enumerate().map(|(at, number)| (*number, first + at)).collect();
    let word = |state: u32| places.get(&state).map_or(Word::Game(state), |own| Word::Own(*own));
    let add = |line: &mut Vec<Word>, targets: &[Target]| {
        line.extend(targets.iter().flat_map(|target| [word(target.state), Word::Name(target.entry)]));
    };
    let leads = |mut line: Vec<Word>, exit: &Exit| {
        line.push(Word::Name(exit.name));
        match &exit.way {
            Way::Nowhere => line.push(Word::Nowhere),
            Way::Out(name) => line.extend([Word::Out, Word::Name(*name)]),
            Way::Into(targets) => {
                line.push(Word::Into);
                add(&mut line, targets);
            }
        }
        line
    };
    let one = |number: &u32| {
        let state = side.states[number];
        let mut lines = Vec::new();
        for entry in &state.entries {
            let mut line = vec![Word::Entry, Word::Name(entry.name)];
            add(&mut line, &entry.into);
            lines.push(line);
        }
        for inside in &state.inside {
            lines.push(vec![Word::Inside, word(inside.state)]);
            lines.extend(inside.exits.iter().map(|exit| leads(vec![Word::Exit, word(inside.state)], exit)));
        }
        let of_the_game = |network: &u32| side.in_use.contains(network) && !places.contains_key(network);
        for network in side.links.around(*number).iter().filter(|network| of_the_game(network)) {
            let exits = side.states[network].inside.iter().filter(|inside| inside.state == *number);
            let exits = exits.flat_map(|inside| &inside.exits);
            lines.extend(exits.map(|exit| leads(vec![Word::LeftFrom, Word::Game(*network)], exit)));
        }
        for link in side.links.to(*number).iter().filter(|link| of_the_game(&link.network)) {
            let mut line = vec![Word::EnteredFrom, Word::Game(link.network)];
            line.extend(link.from.map(word));
            line.extend([Word::Name(link.through), Word::Name(link.entry)]);
            lines.push(line);
        }
        lines
    };
    side.own.iter().map(one).collect()
}
