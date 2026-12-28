//! The file: reading it whole, and writing it in the game's own order.
//!
//! Everything lies in the order in which one comes across it, going through the states one by one.
//! A text lies where it's needed first, and is there once. A list belongs to one place only.

use std::cell::Cell;
use std::collections::HashMap;

use super::{
    Behaviour, Entry, Error, Exit, Inside, Name, Network, Parameter, Result, State, StateMachine, Target, Values,
    Variables, Way,
};

const VERSION: u32 = 3;
const HEADER: usize = 0x24;
/// The size of a parameter.
const PARAMETER: usize = 16;
/// The kind of parameter whose values are lists of parameters.
const TABLE: u16 = 6;
/// The game has two levels. This is only there so that a damaged file can't use up the stack.
const DEEPEST: usize = 8;

impl StateMachine {
    /// Reads the data of the resource. What this gives writes the same bytes again, or it's an
    /// error: then there's something in the file that we don't know.
    pub fn from_bytes(data: &[u8]) -> Result<Self> {
        let machine = File { data, unread: Cell::new(data.len()), untold: Cell::new(data.len()) }.machine()?;
        let again = machine.to_bytes()?;
        if again != data {
            let at =
                again.iter().zip(data).position(|(ours, theirs)| ours != theirs).unwrap_or(again.len().min(data.len()));
            return Err(Error::new(format!(
                "this state machine has something in it at {at:#x} that we don't know, so it can't be changed safely"
            )));
        }
        Ok(machine)
    }

    pub fn to_bytes(&self) -> Result<Vec<u8>> {
        let labels = self.states.iter().map(|state| (state.number, state.label.as_str())).collect();
        Writer { labels, ..Writer::default() }.machine(self)
    }
}

// ---- Reading ----------------------------------------------------------------------------------

struct File<'a> {
    data: &'a [u8],
    /// How many bytes can still belong to lists that weren't read yet. A list belongs to one place
    /// only, so all of them together aren't longer than the file. In a damaged file they could lead
    /// to each other and never end.
    unread: Cell<usize>,
    /// The same for texts. One can be needed in many places, and each gets a copy. In the game's own they make up a
    /// sixth of the file. Without a limit, a small file could fill the memory with copies of one long text.
    untold: Cell<usize>,
}

impl File<'_> {
    fn bytes<const N: usize>(&self, at: usize) -> Result<[u8; N]> {
        let bytes = self.data.get(at..).and_then(|rest| rest.first_chunk());
        bytes.copied().ok_or_else(|| Error::new(format!("this state machine is cut off: there's nothing at {at:#x}")))
    }

    fn u32(&self, at: usize) -> Result<u32> {
        self.bytes(at).map(u32::from_le_bytes)
    }

    fn u16(&self, at: usize) -> Result<u16> {
        self.bytes(at).map(u16::from_le_bytes)
    }

    fn u8(&self, at: usize) -> Result<u8> {
        self.bytes(at).map(|[byte]| byte)
    }

    fn name(&self, at: usize) -> Result<Name> {
        let packed = self.bytes(at).map(u64::from_le_bytes)?;
        Name::from_packed(packed).ok_or_else(|| Error::new(format!("{packed:#x} at {at:#x} isn't a name")))
    }

    /// The text that the pointer at `at` leads to.
    fn text(&self, at: usize) -> Result<String> {
        let start = self.u32(at)? as usize;
        let rest = self.data.get(start..).unwrap_or_default();
        let end = rest.iter().position(|byte| *byte == 0);
        if let Some(end) = end {
            let untold = self.untold.get().checked_sub(end);
            let too_long = || Error::new("the texts of this state machine are longer than the file, all together");
            self.untold.set(untold.ok_or_else(too_long)?);
        }
        let text = end.and_then(|end| std::str::from_utf8(&rest[..end]).ok());
        text.map(str::to_owned).ok_or_else(|| Error::new(format!("there's no text at {start:#x}")))
    }

    /// Reads `count` things of `size` bytes, from where the pointer at `at` leads to.
    fn list<T>(&self, at: usize, count: usize, size: usize, one: impl Fn(usize) -> Result<T>) -> Result<Vec<T>> {
        let start = self.u32(at)? as usize;
        if count > self.data.len().saturating_sub(start) / size {
            return Err(Error::new(format!("a list of {count} at {start:#x} is longer than this state machine")));
        }
        let unread = self.unread.get().checked_sub(count * size);
        self.unread.set(unread.ok_or_else(|| Error::new("the lists of this state machine lead to each other"))?);
        (0..count).map(|index| one(start + index * size)).collect()
    }

    fn machine(&self) -> Result<StateMachine> {
        let version = self.u32(0)?;
        if version != VERSION {
            return Err(Error::new(format!("a state machine of version {version}, where the game has {VERSION}")));
        }
        let count = |at| self.u32(at).map(|count| count as usize);
        Ok(StateMachine {
            networks: self.list(0x04, count(0x08)?, 12, |at| {
                Ok(Network { top: self.u32(at)?, behaviour: self.u32(at + 4)?, number: self.u32(at + 8)? })
            })?,
            variables: self.list(0x14, count(0x18)?, 20, |at| {
                Ok(Variables { number: self.u32(at)?, name: self.text(at + 4)?, json: self.text(at + 8)? })
            })?,
            states: self.list(0x0C, count(0x10)?, 32, |at| self.state(at))?,
            behaviours: self.list(0x1C, count(0x20)?, 32, |at| self.behaviour(at))?,
        })
    }

    fn state(&self, at: usize) -> Result<State> {
        let [parameters, flag, entries, inside] = self.bytes(at + 0x1C)?;
        Ok(State {
            behaviour: self.u32(at)?,
            number: self.u32(at + 4)?,
            entries: self.list(at + 0x08, entries.into(), 16, |at| {
                Ok(Entry { name: self.name(at)?, into: self.targets(at + 12, self.u8(at + 9)?)? })
            })?,
            inside: self.list(at + 0x0C, inside.into(), 16, |at| {
                Ok(Inside {
                    state: self.u32(at)?,
                    exits: self.list(at + 4, self.u32(at + 8)? as usize, 24, |at| self.exit(at))?,
                })
            })?,
            parameters: self.parameters(at + 0x10, parameters.into(), 0)?,
            variables: self.u32(at + 0x14)?,
            label: self.text(at + 0x18)?,
            flag,
        })
    }

    fn targets(&self, at: usize, count: u8) -> Result<Vec<Target>> {
        self.list(at, count.into(), 16, |at| Ok(Target { entry: self.name(at)?, state: self.u32(at + 8)? }))
    }

    fn exit(&self, at: usize) -> Result<Exit> {
        let way = match self.u8(at + 16)? {
            0 => Way::Nowhere,
            1 => Way::Into(self.targets(at + 20, self.u8(at + 17)?)?),
            2 => Way::Out(self.name(at)?),
            way => return Err(Error::new(format!("an exit at {at:#x} goes the way {way}, which we don't know"))),
        };
        Ok(Exit { name: self.name(at + 8)?, way })
    }

    fn parameters(&self, at: usize, count: usize, depth: usize) -> Result<Vec<Parameter>> {
        self.list(at, count, PARAMETER, |at| {
            let (kind, many) = (self.u16(at + 12)?, self.u16(at + 14)?.into());
            let values = if kind != TABLE {
                Values::Texts(self.list(at + 8, many, 4, |at| self.text(at))?)
            } else if depth < DEEPEST {
                let table = |at| self.parameters(at, self.u32(at + 4)? as usize, depth + 1);
                Values::Tables(self.list(at + 8, many, 8, table)?)
            } else {
                return Err(Error::new(format!("the table at {at:#x} is nested too deeply")));
            };
            Ok(Parameter { name: self.name(at)?, kind, values })
        })
    }

    fn behaviour(&self, at: usize) -> Result<Behaviour> {
        let count = self.u32(at + 0x18)? as usize;
        let parameters = self.parameters(at + 0x14, count, 0)?;
        // Whatever comes next starts with something other than a zero within 16 bytes.
        let end = self.u32(at + 0x14)? as usize + PARAMETER * count;
        let behind = if count == 0 { &[] } else { self.data.get(end..).unwrap_or_default() };
        let zeros = behind.iter().take_while(|byte| **byte == 0).count();
        Ok(Behaviour {
            name: self.name(at)?,
            label: self.text(at + 0x08)?,
            entries: self.list(at + 0x0C, self.u16(at + 0x1C)?.into(), 8, |at| self.name(at))?,
            exits: self.list(at + 0x10, self.u16(at + 0x1E)?.into(), 8, |at| self.name(at))?,
            parameters,
            unlisted: zeros / PARAMETER,
        })
    }
}

// ---- Writing ----------------------------------------------------------------------------------

#[derive(Default)]
struct Writer<'a> {
    data: Vec<u8>,
    /// Where each text is that the file has already.
    texts: HashMap<String, u32>,
    /// Of the states, by number.
    labels: HashMap<u32, &'a str>,
}

/// A count in a field of its size.
fn count<T: TryFrom<usize>>(len: usize, what: &str, of: &State) -> Result<T> {
    let most = (1_u64 << (8 * size_of::<T>())) - 1;
    T::try_from(len).map_err(|_| {
        Error::new(format!("state {} ({}) has {len} {what}, and {most} are the most", of.number, of.label))
    })
}

impl<'a> Writer<'a> {
    fn put<const N: usize>(&mut self, at: usize, bytes: [u8; N]) {
        self.data[at..at + N].copy_from_slice(&bytes);
    }

    fn put_u32(&mut self, at: usize, value: u32) {
        self.put(at, value.to_le_bytes());
    }

    fn put_name(&mut self, at: usize, name: Name) {
        self.put(at, name.packed().to_le_bytes());
    }

    fn end(&self) -> Result<u32> {
        u32::try_from(self.data.len()).map_err(|_| Error::new("this state machine is larger than 4 GB"))
    }

    /// Room for a list, which the pointer at `pointer` leads to. An empty one has none, and a
    /// pointer of 0.
    fn room(&mut self, pointer: usize, count: usize, size: usize, align: usize) -> Result<usize> {
        if count == 0 {
            return Ok(0);
        }
        self.data.resize(self.data.len().next_multiple_of(align), 0);
        let at = self.data.len();
        let place = self.end()?;
        self.put_u32(pointer, place);
        self.data.resize(at + count * size, 0);
        Ok(at)
    }

    fn new_text(&mut self, pointer: usize, text: &str) -> Result<u32> {
        if text.contains('\0') {
            return Err(Error::new(format!("the text {text:?} has a zero in it, which ends a text in the file")));
        }
        let place = self.end()?;
        self.put_u32(pointer, place);
        self.data.extend_from_slice(text.as_bytes());
        self.data.push(0);
        Ok(place)
    }

    fn text(&mut self, pointer: usize, text: &str) -> Result<()> {
        if let Some(place) = self.texts.get(text) {
            self.put_u32(pointer, *place);
        } else {
            let place = self.new_text(pointer, text)?;
            self.texts.insert(text.to_owned(), place);
        }
        Ok(())
    }

    /// The label of a state that's mentioned.
    fn label(&mut self, pointer: usize, of: u32) -> Result<()> {
        let label: &'a str = self.labels.get(&of).ok_or_else(|| super::no_state(of))?;
        self.text(pointer, label)
    }

    fn machine(mut self, machine: &StateMachine) -> Result<Vec<u8>> {
        self.data.resize(HEADER, 0);
        self.put_u32(0, VERSION);
        let counts = [
            (0x08, machine.networks.len()),
            (0x10, machine.states.len()),
            (0x18, machine.variables.len()),
            (0x20, machine.behaviours.len()),
        ];
        for (at, count) in counts {
            self.put_u32(at, u32::try_from(count).map_err(|_| Error::new("too many states"))?);
        }

        let start = self.room(0x04, machine.networks.len(), 12, 4)?;
        for (index, network) in machine.networks.iter().enumerate() {
            let at = start + 12 * index;
            self.put_u32(at, network.top);
            self.put_u32(at + 4, network.behaviour);
            self.put_u32(at + 8, network.number);
        }
        let start = self.room(0x14, machine.variables.len(), 20, 4)?;
        for (index, variables) in machine.variables.iter().enumerate() {
            let at = start + 20 * index;
            self.put_u32(at, variables.number);
            self.new_text(at + 8, &variables.json)?;
            self.put_u32(at + 12, variables.json.len() as u32);
            self.text(at + 4, &variables.name)?;
        }
        let start = self.room(0x0C, machine.states.len(), 32, 8)?;
        for (index, state) in machine.states.iter().enumerate() {
            self.state(start + 32 * index, state)?;
        }
        let start = self.room(0x1C, machine.behaviours.len(), 32, 8)?;
        for (index, behaviour) in machine.behaviours.iter().enumerate() {
            self.behaviour(start + 32 * index, behaviour)?;
        }
        self.data.resize(self.data.len().next_multiple_of(16), 0);
        Ok(self.data)
    }

    fn state(&mut self, at: usize, state: &State) -> Result<()> {
        self.put_u32(at, state.behaviour);
        self.put_u32(at + 4, state.number);
        self.put_u32(at + 0x14, state.variables);
        let counts = [
            count(state.parameters.len(), "parameters", state)?,
            state.flag,
            count(state.entries.len(), "entries", state)?,
            count(state.inside.len(), "states with exits inside", state)?,
        ];
        self.put(at + 0x1C, counts);
        self.text(at + 0x18, &state.label)?;

        let start = self.room(at + 0x08, state.entries.len(), 16, 8)?;
        for (index, entry) in state.entries.iter().enumerate() {
            let at = start + 16 * index;
            self.put_name(at, entry.name);
            self.put(
                at + 8,
                [u8::from(!entry.into.is_empty()), count(entry.into.len(), "states behind an entry", state)?],
            );
            self.targets(at + 12, &entry.into)?;
        }
        let start = self.room(at + 0x0C, state.inside.len(), 16, 4)?;
        for (index, inside) in state.inside.iter().enumerate() {
            let at = start + 16 * index;
            self.put_u32(at, inside.state);
            self.put_u32(at + 8, inside.exits.len() as u32);
            self.label(at + 12, inside.state)?;
            let start = self.room(at + 4, inside.exits.len(), 24, 8)?;
            for (index, exit) in inside.exits.iter().enumerate() {
                self.exit(start + 24 * index, exit, state)?;
            }
        }
        self.parameters(at + 0x10, &state.parameters, true)
    }

    fn exit(&mut self, at: usize, exit: &Exit, state: &State) -> Result<()> {
        let (way, out, into) = match &exit.way {
            Way::Nowhere => (0, Name::NO_EXIT, &[][..]),
            Way::Into(targets) => (1, Name::NO_EXIT, &targets[..]),
            Way::Out(name) => (2, *name, &[][..]),
        };
        self.put_name(at, out);
        self.put_name(at + 8, exit.name);
        self.put(at + 16, [way, count(into.len(), "states behind an exit", state)?]);
        self.targets(at + 20, into)
    }

    fn targets(&mut self, pointer: usize, targets: &[Target]) -> Result<()> {
        let start = self.room(pointer, targets.len(), 16, 8)?;
        for (index, target) in targets.iter().enumerate() {
            let at = start + 16 * index;
            self.put_name(at, target.entry);
            self.put_u32(at + 8, target.state);
            self.label(at + 12, target.state)?;
        }
        Ok(())
    }

    /// In a state, an empty list of values has a place, and in a behaviour it has none.
    fn parameters(&mut self, pointer: usize, parameters: &[Parameter], in_state: bool) -> Result<()> {
        let start = self.room(pointer, parameters.len(), PARAMETER, 8)?;
        for (index, parameter) in parameters.iter().enumerate() {
            let at = start + PARAMETER * index;
            let (many, size) = match &parameter.values {
                Values::Texts(texts) => (texts.len(), 4),
                Values::Tables(tables) => (tables.len(), 8),
            };
            let many_there = u16::try_from(many).map_err(|_| {
                Error::new(format!("the parameter {} has {many} values, which is too many", parameter.name))
            })?;
            self.put_name(at, parameter.name);
            self.put(at + 12, parameter.kind.to_le_bytes());
            self.put(at + 14, many_there.to_le_bytes());
            if many == 0 && in_state {
                self.data.resize(self.data.len().next_multiple_of(4), 0);
                let place = self.end()?;
                self.put_u32(at + 8, place);
            }
            let start = self.room(at + 8, many, size, 4)?;
            match &parameter.values {
                Values::Texts(texts) => {
                    for (index, text) in texts.iter().enumerate() {
                        self.text(start + 4 * index, text)?;
                    }
                }
                Values::Tables(tables) => {
                    for (index, table) in tables.iter().enumerate() {
                        self.put_u32(start + 8 * index + 4, table.len() as u32);
                        self.parameters(start + 8 * index, table, in_state)?;
                    }
                }
            }
        }
        Ok(())
    }

    fn behaviour(&mut self, at: usize, behaviour: &Behaviour) -> Result<()> {
        let short = |len: usize, what| {
            u16::try_from(len).map_err(|_| Error::new(format!("the behaviour {} has too many {what}", behaviour.name)))
        };
        self.put_name(at, behaviour.name);
        self.put_u32(at + 0x18, behaviour.parameters.len() as u32);
        self.put(at + 0x1C, short(behaviour.entries.len(), "entries")?.to_le_bytes());
        self.put(at + 0x1E, short(behaviour.exits.len(), "exits")?.to_le_bytes());
        self.text(at + 0x08, &behaviour.label)?;
        for (pointer, names) in [(at + 0x0C, &behaviour.entries), (at + 0x10, &behaviour.exits)] {
            let start = self.room(pointer, names.len(), 8, 8)?;
            for (index, name) in names.iter().enumerate() {
                self.put_name(start + 8 * index, *name);
            }
        }
        self.parameters(at + 0x14, &behaviour.parameters, false)?;
        self.data.resize(self.data.len() + PARAMETER * behaviour.unlisted, 0);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_table_that_leads_to_itself_is_an_error() {
        let name: Name = "DATE".parse().unwrap();
        let inner = Parameter { name, kind: 0, values: Values::Texts(vec![]) };
        let outer = Parameter { name, kind: TABLE, values: Values::Tables(vec![vec![inner]; 100]) };
        let state = State { parameters: vec![outer], ..State::new(1, "") };
        let mut data = StateMachine { states: vec![state], ..StateMachine::default() }.to_bytes().unwrap();
        assert!(StateMachine::from_bytes(&data).is_ok());

        let place = |data: &[u8], at: usize| u32::from_le_bytes(*data[at..].first_chunk().unwrap());
        let outer = place(&data, place(&data, 0x0C) as usize + 0x10);
        let tables = place(&data, outer as usize + 8) as usize;
        for table in 0..100 {
            data[tables + 8 * table..][..4].copy_from_slice(&outer.to_le_bytes());
        }
        // Each of the hundred has the hundred again, down to the deepest level.
        let error = StateMachine::from_bytes(&data).unwrap_err().to_string();
        assert!(error.contains("lead to each other"), "{error}");
    }
}
