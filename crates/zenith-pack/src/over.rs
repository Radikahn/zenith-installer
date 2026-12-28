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
//! | Anything else | They don't go together, and nothing is written |

use std::collections::HashMap;

use zenith_formats::genesys::{Struct, Types, Value};
use zenith_formats::sold::{self, Lead};
use zenith_formats::texts::Texts;
use zenith_formats::{Bundle, NameHash, Resource, ResourceId, ResourceType};

use crate::fit::{add_types, is_no_program, originals, packed};
use crate::form::Change;
use crate::{Error, Fit, Game, Problem, Result};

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
}

/// Why a pack doesn't go over what's there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InTheWay {
    /// It and another mod want different things there.
    Clash(Clash),
    /// Something's wrong with the pack or the game.
    Problem(Problem),
}

/// `None` is a clash.
type Stop = Option<Error>;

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
                None => InTheWay::Clash(Clash { file: change.path.clone(), place }),
                Some(error) => {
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
                problem(None, None);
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
                Err(None) if one.was.is_some_and(|was| is_only_repaired(&self.originals[was], new)) => {
                    match self.there(&name, change, one.stream, one.id) {
                        Ok(None) => gone.push(place),
                        Ok(Some(_)) => problem(Some(place), None),
                        Err(error) => problem(Some(place), Some(error)),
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
                problem(Some(place), None);
            } else {
                self.gone.push(Clash { file: change.path.clone(), place: Some(place) });
            }
        }
        Some(File { name, change, places })
    }

    fn there(&self, name: &str, change: &Change, stream: u8, id: ResourceId) -> Result<Option<Resource>> {
        if change.new.is_some() { Ok(None) } else { self.now.resource(name, stream, id) }
    }

    /// Whether the place is empty already.
    fn take_out(&self, name: &str, change: &Change, stream: u8, id: ResourceId, was: usize) -> Result<bool, Stop> {
        match self.there(name, change, stream, id)? {
            None => Ok(true),
            Some(there) if same(&there, &self.originals[was])? => Ok(false),
            Some(_) => Err(None),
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
            (Some(_), None) | (None, Some(_)) => return Err(None),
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
            self.replaced.push(Clash { file: change.path.clone(), place: Some(place) });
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
            return Err(None);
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
                let read = |resource: &Resource| types.read(resource).map_err(|error| Some(error.into()));
                let object = merge.objects(&read(old)?, &read(there)?, &read(new)?).ok_or(None)?;
                types.write(&object, &mut both).map_err(|error| Some(error.into()))?;
            }
            ResourceType::LANGUAGE => {
                let read = |resource: &Resource| -> Result<Texts> { Ok(Texts::from_bytes(resource.data()?)?) };
                let texts = merge.texts(&read(old)?, read(there)?, &read(new)?)?;
                let bytes = texts.to_bytes().map_err(Error::from)?;
                both.set_data(bytes).map_err(Error::from)?;
            }
            _ => return Err(None),
        }
        // The pack was held against the unchanged game already. What comes out here is something else, so it's asked
        // again: nothing that's sold separately and no program can come of the two together either.
        let is_sold = |lead: Lead| self.fit.game.is_sold(lead);
        sold::refuse(Some(there), Some(&both), &types, &is_sold).map_err(Error::from)?;
        is_no_program(Some(there), &[], &both, &types)?;
        Ok((both, merge.is_replaced))
    }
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

    /// Both have changed the list. That goes together as long as each element is where it was, and what's new is behind
    /// them.
    fn lists(&mut self, old: &[Value], there: &[Value], new: &[Value]) -> Option<Vec<Value>> {
        let size = old.len();
        if there.len() < size || new.len() < size || has_moved(old, there) || has_moved(old, new) {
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

    fn texts(&mut self, old: &Texts, mut there: Texts, new: &Texts) -> Result<Texts, Stop> {
        for (number, text) in new.iter() {
            let (was, is) = (old.get(number), there.get(number));
            if Some(text) == was || Some(text) == is {
                continue;
            }
            if is != was {
                // One that the game doesn't have belongs to a mod, and its number is all that it's known by.
                if was.is_none() {
                    return Err(None);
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

/// Whether an element of the old list is at another place now, or gone from its place because one came before it.
fn has_moved(old: &[Value], now: &[Value]) -> bool {
    let known = |at: usize, element: &Value| {
        let is_it = |old: &Value| match own_number_of(element) {
            Some(number) => own_number_of(old) == Some(number),
            None => old == element,
        };
        !is_it(&old[at]) && old.iter().any(is_it)
    };
    (0..old.len()).any(|at| is_element(&now[at]) && known(at, &now[at]))
}
