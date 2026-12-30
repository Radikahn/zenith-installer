//! A pack and a game that has other mods in it already.
//!
//! The pack is held against the unchanged game first, as always: see [`Fit::of`]. What it makes there is then merged with
//! what the game with the mods has now, place by place:
//!
//! | Is there now | Then |
//! |---|---|
//! | What the unchanged game has | What the pack makes comes there |
//! | Already what the pack makes | It stays |
//! | Data, imports and graphics that are each either what the unchanged game has or what the pack makes | What the pack makes comes there |
//! | No model any more, where the pack only repairs one: see [`is_only_repaired`] | It stays away |
//! | An object or texts that another mod has changed | What only one of the two changed is that one's. Where both set the same thing, the pack's counts, and [`Over::replaced`] says so |
//! | The state machine, changed by another mod | [`StateMachine::merge`]. The pack's new states move to places that are free. Where both lead the same exit to different places, they don't go together: with one of them, a screen of the other would have no way to it |
//! | The list of a car's parts, where another mod has put something in, or led other parts elsewhere than the pack | The pack's parts come to their places, wherever those are now, and the other mod's stay: see [`parts::over`] |
//! | Anything else | They don't go together, and nothing is written |

use std::collections::{HashMap, HashSet};

use zenith_formats::genesys::{Struct, Types, Value};
use zenith_formats::sold::{self, Lead};
use zenith_formats::states::{Apart, StateMachine};
use zenith_formats::texts::Texts;
use zenith_formats::{Bundle, NameHash, Resource, ResourceId, ResourceType};

use crate::fit::{add_types, is_no_program, originals, packed};
use crate::form::Change;
use crate::text::of_others;
use crate::{Error, Fit, Game, Problem, Result, cars, parts};

/// The field with an element's own number in the database.
const OWN_NUMBER: &str = "GameChangerID";

/// What a pack makes of a game that has mods in it, ready to be written.
pub struct Over<'a> {
    now: &'a Game,
    files: Vec<File<'a>>,
    /// Packed, so that each is only packed once.
    resources: Vec<Resource>,
    replaced: Vec<Clash>,
}

struct File<'a> {
    name: String,
    change: &'a Change,
    /// What comes to each place, by its number in `resources`. Without one, the place is emptied.
    places: Vec<(u8, ResourceId, Option<usize>)>,
}

/// A place that another mod has changed too.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Clash {
    /// As the pack calls it.
    pub file: String,
    /// The resource in it. Missing if it's about the file as a whole.
    pub place: Option<(u8, ResourceId, ResourceType)>,
    pub why: Why,
}

/// What it is that the two don't agree on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Why {
    /// They change the same thing there, and not in the same way.
    Same,
    /// In the state machine, they lead the same item of a menu, or the same button, to different places.
    Leads,
    /// In the state machine, one of them takes away every way to something that the other changes or brings.
    Lost,
    /// In the state machine, each works by itself, and the two together don't.
    Unfit,
    /// The game has no room for the new states of both.
    NoRoom,
    /// What comes of the two together is something that no pack may bring, although neither brings it by itself. This says
    /// what it is.
    Refused(String),
}

impl From<Apart> for Why {
    fn from(apart: Apart) -> Self {
        match apart {
            Apart::Exit { .. } => Self::Leads,
            Apart::State(_) | Apart::Unlike => Self::Same,
            Apart::Lost(_) => Self::Lost,
            Apart::Fault(_) => Self::Unfit,
            Apart::NoRoom => Self::NoRoom,
        }
    }
}

/// Why a pack doesn't go over what's there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InTheWay {
    /// It and another mod want different things there.
    Clash(Clash),
    /// Something's wrong with the pack or the game.
    Problem(Problem),
}

enum Stop {
    Clash(Why),
    Wrong(Error),
}

impl From<Error> for Stop {
    fn from(error: Error) -> Self {
        Self::Wrong(error)
    }
}

/// Of something that's held against a rule again once two are put together.
fn refused(error: Error) -> Stop {
    if error.cause().is_refusal() { Stop::Clash(Why::Refused(error.to_string())) } else { Stop::Wrong(error) }
}

const SAME: Stop = Stop::Clash(Why::Same);

impl<'a> Fit<'a> {
    /// Works out what comes of it in `now`: the same game with other mods in it. If they don't go together, the error
    /// is everything that's in the way.
    pub fn over(&self, now: &'a Game) -> Result<Over<'a>, Vec<InTheWay>> {
        let wrong = |problems: Vec<Problem>| problems.into_iter().map(InTheWay::Problem).collect::<Vec<_>>();
        let mut work = Work {
            originals: originals(self.pack, self.game).map_err(wrong)?,
            fit: self,
            now,
            known: HashMap::new(),
            as_they_are: HashMap::new(),
            resources: Vec::new(),
            replaced: Vec::new(),
            gone: Vec::new(),
        };
        let (mut files, mut in_the_way) = (Vec::new(), Vec::new());
        for change in &self.pack.list().files {
            files.extend(work.file(change, &mut in_the_way).filter(|file| !file.places.is_empty()));
        }
        // Then all that the pack does would be a repair of what's gone.
        if files.is_empty() {
            in_the_way.extend(work.gone.drain(..).map(InTheWay::Clash));
        }
        if !in_the_way.is_empty() {
            return Err(in_the_way);
        }
        // The other mods may have left less room in a car's file, or something else where its models lead to.
        cars::check_all(self, &work.originals, now).map_err(wrong)?;
        let torn = work.torn(&files).map_err(|error| wrong(vec![error.into()]))?;
        if !torn.is_empty() {
            let why = "a part of this car that another mod has put there would no longer be drawn as it's meant";
            let clash =
                |torn: cars::Torn| Clash { file: torn.file, place: Some(torn.place), why: Why::Refused(why.into()) };
            return Err(torn.into_iter().map(clash).map(InTheWay::Clash).collect());
        }
        let resources = work.resources.iter().map(packed).collect::<Result<_>>();
        let resources = resources.map_err(|error| wrong(vec![error.into()]))?;
        Ok(Over { now, files, resources, replaced: work.replaced })
    }

    /// What it makes for this place of its list, in [`List::made`](crate::List::made).
    pub fn made(&self, number: usize) -> &Resource {
        &self.made[number]
    }
}

impl Over<'_> {
    /// The files that change, and whether each is new. One that's already as the pack makes it isn't among them.
    pub fn files(&self) -> impl Iterator<Item = (&str, bool)> {
        self.files.iter().map(|file| (file.name.as_str(), file.change.new.is_some()))
    }

    /// Where another mod had set the same thing to something else, and the pack's counts now.
    pub fn replaced(&self) -> &[Clash] {
        &self.replaced
    }

    /// Gives each file to `take`, one after the other, and writes none. `next` is asked before each, and an error of
    /// its stops the work.
    pub fn each<E: From<Error>>(
        &self,
        mut next: impl FnMut(&str) -> Result<(), E>,
        mut take: impl FnMut(&str, Vec<u8>) -> Result<(), E>,
    ) -> Result<(), E> {
        for file in &self.files {
            next(&file.name)?;
            let bytes = self.bundle(file).and_then(|bundle| Ok(bundle.to_bytes()?));
            take(&file.name, bytes.map_err(|error| error.at(&file.name))?)?;
        }
        Ok(())
    }

    fn bundle(&self, file: &File) -> Result<Bundle> {
        let mut bundle = match &file.change.new {
            Some(new) => new.empty(),
            None => Bundle::read(self.now.file(&file.name))?,
        };
        for (stream, id, number) in &file.places {
            bundle.remove(*stream, *id);
            if let Some(number) = number {
                bundle.add(self.resources[*number].copy_as(*id).in_stream(*stream))?;
            }
        }
        Ok(bundle)
    }
}

/// Something that was there, the number of what came of it, and whether both mods had set the same thing in it.
type Known = (Resource, usize, bool);

struct Work<'a, 'b> {
    fit: &'b Fit<'a>,
    now: &'a Game,
    originals: Vec<Resource>,
    /// What came of a resource of the pack in the place of an original, for each other thing that was there. The same
    /// change goes into many files.
    known: HashMap<(usize, usize), Vec<Known>>,
    /// By the resource of the pack, for those that come as they are.
    as_they_are: HashMap<usize, usize>,
    resources: Vec<Resource>,
    replaced: Vec<Clash>,
    /// What the pack repairs and another mod has taken out.
    gone: Vec<Clash>,
}

impl<'a> Work<'a, '_> {
    fn file(&mut self, change: &'a Change, in_the_way: &mut Vec<InTheWay>) -> Option<File<'a>> {
        let mut problem = |place: Option<(u8, ResourceId, ResourceType)>, stop: Stop| {
            in_the_way.push(match stop {
                Stop::Clash(why) => InTheWay::Clash(Clash { file: change.path.clone(), place, why }),
                Stop::Wrong(error) => {
                    let (message, cause) = (error.to_string(), error.cause());
                    InTheWay::Problem(Problem { file: Some(change.path.clone()), message, cause })
                }
            });
        };
        let name = match (&change.new, self.now.spelled(&change.path)) {
            (None, Some(name)) => name.to_owned(),
            (Some(_), None) => self.fit.name(change).to_owned(),
            // Two bring the same file, or one has taken it away.
            _ => {
                problem(None, SAME);
                return None;
            }
        };
        let (mut places, mut gone) = (Vec::new(), Vec::new());
        for out in &change.take_out {
            match self.take_out(&name, change, out.stream, out.id, out.was) {
                Ok(true) => {}
                Ok(false) => places.push((out.stream, out.id, None)),
                Err(stop) => problem(Some((out.stream, out.id, self.originals[out.was].kind())), stop),
            }
        }
        for one in &change.put {
            let new = &self.fit.made[one.made];
            let place = (one.stream, one.id, new.kind());
            match self.put(&name, change, place, one.was, one.made) {
                Ok(None) => {}
                Ok(Some(number)) => places.push((one.stream, one.id, Some(number))),
                Err(Stop::Clash(Why::Same))
                    if one.was.is_some_and(|was| is_only_repaired(&self.originals[was], new)) =>
                {
                    match self.there(&name, change, one.stream, one.id) {
                        Ok(None) => gone.push(place),
                        Ok(Some(_)) => problem(Some(place), SAME),
                        Err(error) => problem(Some(place), Stop::Wrong(error)),
                    }
                }
                Err(stop) => problem(Some(place), stop),
            }
        }
        for place in gone {
            // Without it nothing may come that needs it.
            let mut coming = places.iter().filter_map(|(.., number)| Some(&self.resources[(*number)?]));
            let can_do_without =
                |one: &Resource| one.imports().is_ok_and(|all| all.iter().all(|import| import.id != place.1));
            if !coming.all(can_do_without) {
                problem(Some(place), SAME);
            } else {
                self.gone.push(Clash { file: change.path.clone(), place: Some(place), why: Why::Same });
            }
        }
        // What another mod has put into the list of a car's parts can lead to something that the pack doesn't know of.
        let is_put = |id: ResourceId| change.put.iter().any(|put| put.id == id);
        let is_out = |id: ResourceId| change.take_out.iter().any(|out| out.id == id) && !is_put(id);
        for (stream, id, number) in &places {
            let Some(new) = number.map(|number| &self.resources[number]) else { continue };
            if new.kind() == ResourceType::GRAPHICS_SPEC
                && !new.imports().is_ok_and(|all| all.iter().all(|import| !is_out(import.id)))
            {
                problem(Some((*stream, *id, new.kind())), SAME);
            }
        }
        Some(File { name, change, places })
    }

    /// What another mod has put into a car's file, and what would no longer be the same with all that's coming.
    fn torn(&self, files: &[File]) -> Result<Vec<cars::Torn>> {
        let mut coming = Vec::new();
        for file in files {
            for (stream, id, number) in &file.places {
                let new = number.map(|number| &self.resources[number]);
                coming.push(cars::Coming::new(self.now, &file.name, (*stream, *id), new)?);
            }
        }
        cars::torn(&coming, self.fit.game, self.now)
    }

    fn there(&self, name: &str, change: &Change, stream: u8, id: ResourceId) -> Result<Option<Resource>> {
        if change.new.is_some() { Ok(None) } else { self.now.resource(name, stream, id) }
    }

    /// Whether the place is empty already.
    fn take_out(&self, name: &str, change: &Change, stream: u8, id: ResourceId, was: usize) -> Result<bool, Stop> {
        match self.there(name, change, stream, id)? {
            None => Ok(true),
            Some(there) if same(&there, &self.originals[was])? => Ok(false),
            Some(_) => Err(SAME),
        }
    }

    /// The number of what comes there, or nothing if it's there already.
    fn put(
        &mut self,
        name: &str,
        change: &Change,
        place: (u8, ResourceId, ResourceType),
        was: Option<usize>,
        made: usize,
    ) -> Result<Option<usize>, Stop> {
        let there = self.there(name, change, place.0, place.1)?;
        let new = &self.fit.made[made];
        let (was, there) = match (was, there) {
            (None, None) => return Ok(Some(self.as_it_is(made))),
            (_, Some(there)) if same(&there, new)? => return Ok(None),
            (Some(was), Some(there)) if same(&there, &self.originals[was])? => return Ok(Some(self.as_it_is(made))),
            (Some(was), Some(there)) if goes_together(&self.originals[was], &there, new)? => {
                return Ok(Some(self.as_it_is(made)));
            }
            (Some(was), Some(there)) => (was, there),
            // Taken out by another mod, or put there by one.
            (Some(_), None) | (None, Some(_)) => return Err(SAME),
        };
        let mut found = None;
        for (known, number, is_replaced) in self.known.get(&(made, was)).into_iter().flatten() {
            if same(known, &there)? {
                found = Some((*number, *is_replaced));
            }
        }
        let (number, is_replaced) = match found {
            Some(found) => found,
            None => {
                let (both, is_replaced) = self.both(name, change, &self.originals[was], new, &there)?;
                self.resources.push(both);
                let number = self.resources.len() - 1;
                self.known.entry((made, was)).or_default().push((there, number, is_replaced));
                (number, is_replaced)
            }
        };
        if is_replaced {
            self.replaced.push(Clash { file: change.path.clone(), place: Some(place), why: Why::Same });
        }
        Ok(Some(number))
    }

    fn as_it_is(&mut self, made: usize) -> usize {
        *self.as_they_are.entry(made).or_insert_with(|| {
            self.resources.push(self.fit.made[made].clone());
            self.resources.len() - 1
        })
    }

    /// The change of the pack and that of another mod, in one resource. And whether both had set the same thing.
    fn both(
        &self,
        name: &str,
        change: &Change,
        old: &Resource,
        new: &Resource,
        there: &Resource,
    ) -> Result<(Resource, bool), Stop> {
        if there.kind() != old.kind() || new.kind() != old.kind() {
            return Err(SAME);
        }
        let mut types = Types::default();
        add_types(&mut types, &self.now.types_in(name)?);
        for of in self.fit.types_after(change)?.iter() {
            if types.get(of.id()).is_none() {
                types.insert((**of).clone());
            }
        }
        let mut both = there.clone();
        let mut merge = Merge::default();
        match old.kind() {
            ResourceType::GENESYS_OBJECT => {
                let read = |resource: &Resource| types.read(resource).map_err(Error::from);
                let object = merge.objects(&read(old)?, &read(there)?, &read(new)?).ok_or(SAME)?;
                types.write(&object, &mut both).map_err(Error::from)?;
            }
            ResourceType::LANGUAGE => {
                let read = |resource: &Resource| -> Result<Texts> { Ok(Texts::from_bytes(resource.data()?)?) };
                let texts = merge.texts(&read(old)?, read(there)?, &read(new)?)?;
                let bytes = texts.to_bytes().map_err(Error::from)?;
                both.set_data(bytes).map_err(Error::from)?;
            }
            ResourceType::HSM_DATA => {
                let read = |resource: &Resource| -> Result<StateMachine> {
                    StateMachine::from_bytes(resource.data()?).map_err(|error| Error::new(of_others(error)))
                };
                let now = read(there).map_err(Error::of_the_game)?;
                let machine = read(old)?.merge(&now, &read(new)?).map_err(|apart| Stop::Clash(apart.into()))?;
                let bytes = machine.to_bytes().map_err(|error| Error::new(of_others(error)))?;
                both.set_data(bytes).map_err(Error::from)?;
            }
            ResourceType::GRAPHICS_SPEC if has_same_graphics(there, old)? => {
                let ways = parts::over(list_of(old)?, list_of(there)?, list_of(new)?).ok_or(SAME)?;
                both.set_imports(ways).map_err(Error::from)?;
            }
            _ => return Err(SAME),
        }
        // The pack was held against the unchanged game already. What comes out here is something else, so it's asked
        // again: nothing that's sold separately and no program can come of the two together either.
        let is_sold = |lead: Lead| self.fit.game.is_sold(lead);
        // In the state machine it counts which states the game itself doesn't use. A state of the game that another mod
        // has cut off would look like one of those, and then the pack could make anything of it.
        let before = if old.kind() == ResourceType::HSM_DATA { old } else { there };
        self.fit.game.was_unreadable();
        sold::refuse(Some(before), Some(&both), &types, &is_sold).map_err(|refusal| {
            let error = Error::from(refusal);
            if self.fit.game.was_unreadable() { Stop::Wrong(Error::of_the_game(error)) } else { refused(error) }
        })?;
        is_no_program(Some(there), &[], &both, &types).map_err(refused)?;
        Ok((both, merge.is_replaced))
    }
}

fn has_same_graphics(one: &Resource, other: &Resource) -> Result<bool> {
    Ok(one.graphics()? == other.graphics()?)
}

fn list_of(parts: &Resource) -> Result<parts::List<'_>> {
    Ok((parts.data()?, parts.imports()?))
}

fn same(one: &Resource, other: &Resource) -> Result<bool> {
    Ok(one.same_content(other)?)
}

/// Whether nothing is lost if `new` comes there: each part of what's there is either the old one or the new one.
fn goes_together(old: &Resource, there: &Resource, new: &Resource) -> Result<bool> {
    Ok(there.kind() == old.kind()
        && there.kind() == new.kind()
        && [old.data()?, new.data()?].contains(&there.data()?)
        && [old.imports()?, new.imports()?].contains(&there.imports()?)
        && [old.graphics()?, new.graphics()?].contains(&there.graphics()?))
}

/// Whether a model only has other corners. A pack can't do more with those than [put a bone that exists in the place of
/// one that doesn't](../../../docs/formats/pack.md#the-file), which Zenith does in each car that it writes, even for a new
/// paint. If another mod has taken the model out, as one with other wheels does, there's nothing to repair any more.
fn is_only_repaired(old: &Resource, new: &Resource) -> bool {
    let is_like = || Ok::<_, Error>(old.data()? == new.data()? && old.imports()? == new.imports()?);
    [old, new].iter().all(|one| one.kind() == ResourceType::RENDERABLE) && is_like().unwrap_or(false)
}

// ---- three into one -----------------------------------------------------------------------------

/// Puts together what two mods made of the same thing. `None` everywhere here says that they don't go together.
#[derive(Default)]
struct Merge {
    /// Both had set the same thing to something else.
    is_replaced: bool,
}

impl Merge {
    fn values(&mut self, old: &Value, there: &Value, new: &Value) -> Option<Value> {
        if new == old || new == there {
            return Some(there.clone());
        }
        if there == old {
            return Some(new.clone());
        }
        match (old, there, new) {
            (Value::Struct(old), Value::Struct(there), Value::Struct(new)) => {
                self.objects(old, there, new).map(Value::from)
            }
            (Value::List(old), Value::List(there), Value::List(new)) => self.lists(old, there, new).map(Value::List),
            // One of them has emptied it, or made something of another kind out of it.
            _ if [old, there, new].iter().any(|value| matches!(value, Value::Struct(_) | Value::List(_))) => None,
            _ => {
                self.is_replaced = true;
                Some(new.clone())
            }
        }
    }

    fn objects(&mut self, old: &Struct, there: &Struct, new: &Struct) -> Option<Struct> {
        if there.ty().id() != old.ty().id() || new.ty().id() != old.ty().id() || own_number(old) != own_number(there) {
            return None;
        }
        let mut both = there.clone();
        for (field, was) in old.fields() {
            let value = self.values(was, there.find_field(field.hash)?, new.find_field(field.hash)?)?;
            both.set_field(field.hash, value).ok()?;
        }
        Some(both)
    }

    /// Both have changed the list. That goes together as long as each element is where it was and what's new is behind
    /// them, or if something new came [between them](Self::between). And it has to keep [its order](loses_its_order).
    fn lists(&mut self, old: &[Value], there: &[Value], new: &[Value]) -> Option<Vec<Value>> {
        self.one_list(old, there, new).filter(|both| !loses_its_order(old, there, new, both))
    }

    fn one_list(&mut self, old: &[Value], there: &[Value], new: &[Value]) -> Option<Vec<Value>> {
        let size = old.len();
        if there.len() < size || new.len() < size {
            return None;
        }
        if has_moved(old, there) || has_moved(old, new) {
            return self.between(old, there, new);
        }
        // An element without a number that both changed is known by its place alone. Once a list has grown, what stands
        // there can as well be something new, with the old one behind it.
        let is_unsure = |at: usize| own_number_of(&old[at]).is_none() && there[at] != old[at] && new[at] != old[at];
        if there.len().max(new.len()) > size && (0..size).any(is_unsure) {
            return None;
        }
        let mut both = Vec::new();
        for at in 0..size {
            both.push(self.values(&old[at], &there[at], &new[at])?);
        }
        let (theirs, ours) = (&there[size..], &new[size..]);
        // A list of plain numbers has a meaning as a whole, and one that both made longer is neither's.
        if !theirs.is_empty() && !ours.is_empty() && !theirs.iter().chain(ours).all(is_element) {
            return None;
        }
        both.extend(theirs.iter().cloned());
        for element in ours {
            if theirs.contains(element) {
                continue;
            }
            // The game finds an element by its number, so two can't have the same.
            let number = own_number_of(element);
            if number.is_some() && both.iter().any(|known| own_number_of(known) == number) {
                return None;
            }
            both.push(element.clone());
        }
        Some(both)
    }

    /// Something new stands before or between the elements that were there, such as an item in the middle of a menu. That
    /// goes together if all the old ones are there in both, in their order: then it's known between which two each new
    /// one belongs. Where both put something at the same place, what was there first comes first.
    fn between(&mut self, old: &[Value], there: &[Value], new: &[Value]) -> Option<Vec<Value>> {
        let [in_there, in_new] = [there, new].map(|now| places(old, now));
        let (in_there, in_new) = (in_there?, in_new?);
        let added = |now: &[Value], places: &[usize], at: usize| {
            let from = if at == 0 { 0 } else { places[at - 1] + 1 };
            now[from..places.get(at).copied().unwrap_or(now.len())].to_vec()
        };
        let theirs: Vec<_> = (0..=old.len()).flat_map(|at| added(there, &in_there, at)).collect();
        let mut both = Vec::new();
        for at in 0..=old.len() {
            both.extend(added(there, &in_there, at));
            both.extend(added(new, &in_new, at).into_iter().filter(|element| !theirs.contains(element)));
            if let Some(was) = old.get(at) {
                both.push(self.values(was, &there[in_there[at]], &new[in_new[at]])?);
            }
        }
        // The game finds an element by its number, so two can't have the same.
        let mut numbers = HashSet::new();
        both.iter().filter_map(own_number_of).all(|number| numbers.insert(number)).then_some(both)
    }

    fn texts(&mut self, old: &Texts, mut there: Texts, new: &Texts) -> Result<Texts, Stop> {
        for (number, text) in new.iter() {
            let (was, is) = (old.get(number), there.get(number));
            if Some(text) == was || Some(text) == is {
                continue;
            }
            if is != was {
                // One that the game doesn't have belongs to a mod, and its number is all that it's known by.
                if was.is_none() {
                    return Err(SAME);
                }
                self.is_replaced = true;
            }
            let done = if is.is_some() { there.set(number, text) } else { there.add(number, text) };
            done.map_err(Error::from)?;
        }
        Ok(there)
    }
}

/// Something with a meaning of its own, and not a number of several that belong together.
fn is_element(value: &Value) -> bool {
    matches!(value, Value::Struct(_) | Value::Reference(_) | Value::Id(_))
}

fn own_number(object: &Struct) -> Option<i64> {
    object.find_field(NameHash::of(OWN_NUMBER))?.int().ok()
}

fn own_number_of(element: &Value) -> Option<i64> {
    own_number(element.object().ok()?)
}

/// Where each element of the old list is now, if all are there once and in their order. One without a number of its own is
/// only known as long as nothing in it has changed.
fn places(old: &[Value], now: &[Value]) -> Option<Vec<usize>> {
    if !old.iter().chain(now).all(is_element) {
        return None;
    }
    let find = |element: &Value| {
        let number = own_number_of(element);
        let is_it = |one: &Value| if number.is_some() { own_number_of(one) == number } else { one == element };
        let mut found = (0..now.len()).filter(|at| is_it(&now[*at]));
        found.next().filter(|_| found.next().is_none())
    };
    let places: Vec<_> = old.iter().map(find).collect::<Option<_>>()?;
    places.is_sorted_by(|one, next| one < next).then_some(places)
}

/// Whether the elements stood in ascending order in all three, and don't in what came of them. The keys of a curve do, by
/// their time, and nothing says so but the numbers themselves.
///
/// Which field it is that they're ordered by is unknown. So if two ascend, such as the time and the value of a curve that
/// only rises, both have to, although one of them may do so by chance.
///
/// Only fractions count. Whole numbers can ascend by chance: in many of the game's menus, the numbers of the texts do. And
/// an element with a number of its own is known by that, and not by its place.
fn loses_its_order(old: &[Value], there: &[Value], new: &[Value], both: &[Value]) -> bool {
    let Some(Value::Struct(first)) = old.first() else { return false };
    if own_number(first).is_some() {
        return false;
    }
    let of = |list: &[Value], field: NameHash| -> Option<Vec<f32>> {
        let number = |element: &Value| match element.object().ok()?.find_field(field)? {
            Value::Float(number) => Some(*number),
            _ => None,
        };
        list.iter().map(number).collect()
    };
    let is_lost = |field: NameHash| {
        let [old, there, new] = [old, there, new].map(|list| of(list, field));
        let (Some(old), Some(there), Some(new)) = (old, there, new) else { return false };
        // A single one, or all alike, say nothing about an order.
        if old.first() == old.last() {
            return false;
        }
        let both = of(both, field).unwrap_or_default();
        let ascend: [fn(&f32, &f32) -> bool; 2] = [|one, next| one <= next, |one, next| one < next];
        ascend.iter().any(|ascend| {
            [&old, &there, &new].iter().all(|list| list.is_sorted_by(ascend)) && !both.is_sorted_by(ascend)
        })
    };
    first.fields().any(|(field, _)| is_lost(field.hash))
}

/// Whether an element of the old list is at another place now, or gone from its place because one came before it.
fn has_moved(old: &[Value], now: &[Value]) -> bool {
    let is_it = |one: &Value, other: &Value| match own_number_of(one) {
        Some(number) => own_number_of(other) == Some(number),
        None => one == other,
    };
    // Whether the element is among these where the other list has another one.
    let is_elsewhere = |element: &Value, among: &[Value], other: &[Value]| {
        let is_here = |at: usize| is_it(element, &among[at]) && !other.get(at).is_some_and(|one| is_it(element, one));
        (0..among.len()).any(is_here)
    };
    // Both ways: what comes before the last one stands where that was, and is itself nowhere in the old list.
    (0..old.len())
        .filter(|at| is_element(&now[*at]) && !is_it(&now[*at], &old[*at]))
        .any(|at| is_elsewhere(&now[at], old, now) || is_elsewhere(&old[at], now, old))
}
