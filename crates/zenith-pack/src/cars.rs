//! A car's file as it is when a pack has changed its models.
//!
//! A model can be sound in itself and still end the game, if it leads to something else than the game expects there, or if
//! its material wants other corners. So all that a pack's models lead to is looked up in the file as it will be. What
//! was in form 1 already, such as a model of the game's with another paint, isn't looked at in a file in which nothing else
//! of a car's models changes: form 1 stays as it is.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap, HashSet};

use zenith_formats::{Resource, ResourceId, ResourceType as Kind};

use crate::file::CARS;
use crate::form::{Change, List, Made};
use crate::model::Models;
use crate::{Cause, Error, Fit, Game, Layout, Problem, Result, WORD, check_states, kind};

/// The game puts all pictures and meshes of a car's file into one pool of this size. With more, every car after it is
/// torn.
const ROOM: u64 = 32 << 20;
/// Each begins at a multiple of this.
const STEP: u64 = 128;
/// How many resources packs may add to what's to be seen of one car, all of them together. The game keeps those of all
/// loaded cars in one pool with a fixed number of places, and waits for good for a file that finds too few.
/// `docs/formats/pack.md` has the reckoning.
pub const MOST_ADDED: usize = 100;
/// What says how the corners of a model are read, behind its material.
const READERS: [Kind; 2] = [Kind::SHADER, Kind::VERTEX_DESCRIPTOR];
/// What leads to other parts of a car.
const LEADING: [Kind; 4] = [Kind::GRAPHICS_SPEC, Kind::MODEL, Kind::RENDERABLE, Kind::MATERIAL];
/// The stream of a car's file that has everything to look at. The other three have sounds and values, and nothing that a
/// model could lead to. It's so in each of the 197 files of cars in version 1.5.0.0, and in the 117 of the first one.
const LOOKS: u8 = 0;
/// What can be in several streams of a file under one number: values and their types.
const VALUES: [Kind; 2] = [Kind::GENESYS_OBJECT, Kind::GENESYS_TYPE];

impl Change {
    /// What it adds to all that's to be seen of a car. Each of these takes a place that the game only has so many of:
    /// see [`MOST_ADDED`]. Nothing, if it isn't about the file of a car that's there.
    pub fn added_to_a_car(&self) -> impl Iterator<Item = ResourceId> {
        let is_one = self.new.is_none() && self.path.to_ascii_uppercase().starts_with(CARS);
        let added = self.put.iter().filter(move |put| is_one && put.stream == LOOKS && put.was.is_none());
        added.map(|put| put.id)
    }
}

impl List {
    /// Whether there's room for what it adds to each car. No pack above form 1 is read without. One of form 1 is, because
    /// that form stays as it is. But the installer takes none with more, so whoever makes a pack asks for each.
    pub fn check_cars(&self) -> Result<()> {
        for change in &self.files {
            let added = change.added_to_a_car().count();
            if added > MOST_ADDED {
                let what = "models, pictures and other things to be seen";
                let error = format!("it adds {added} {what} to this car, and {MOST_ADDED} are the most");
                return Err(Error::new(error).at(&change.path));
            }
        }
        Ok(())
    }
}

/// Looks at every file in which something of a car's models changes. `now` is the game that the files are in: the
/// unchanged one, or one with other mods in it.
pub(crate) fn check_all(fit: &Fit, originals: &[Resource], now: &Game) -> Result<(), Vec<Problem>> {
    let list = fit.pack.list();
    let mut models = Models::default();
    let mut known = HashSet::new();
    let put = list.files.iter().flat_map(|change| &change.put).map(|put| (put.id, fit.made[put.made].kind()));
    let out = list.files.iter().flat_map(|change| &change.take_out).map(|out| (out.id, originals[out.was].kind()));
    let readers = put.chain(out).filter(|(_, kind)| READERS.contains(kind)).map(|(id, _)| id).collect();
    let mut numbers = Numbers::new(fit, now);
    let is_form_1 = list.form() == 1;
    let mut problems = Vec::new();
    for change in &list.files {
        let is_about_models = is_about_models(fit, originals, change);
        let is_of_a_car = change.new.is_none() && change.path.to_ascii_uppercase().starts_with(CARS);
        if is_form_1 || !(is_about_models || is_of_a_car) {
            continue;
        }
        let look = || -> Result<()> {
            if !is_about_models {
                let mut new = change.put.iter().filter(|put| put.was.is_none());
                return new.try_for_each(|put| numbers.check(put.id, put.made).map_err(|error| error.at(put.id)));
            }
            let file = CarFile::new(fit, originals, now, change, &readers)?;
            for put in &change.put {
                // One that goes into several files takes its room once.
                let mut again = Models::default();
                let models = if known.insert(put.made) { &mut models } else { &mut again };
                let look = file.look(put.made, put.was, models);
                let look = look.and_then(|()| if put.was.is_none() { numbers.check(put.id, put.made) } else { Ok(()) });
                look.map_err(|error| error.at(put.id))?;
            }
            Ok(())
        };
        if let Err(error) = { look }() {
            let message = format!("the {WORD} can't change the models of this car like that: {error}");
            problems.push(Problem { file: Some(change.path.clone()), message, cause: error.cause() });
        }
    }
    if problems.is_empty() { Ok(()) } else { Err(problems) }
}

/// Whether it's a model that the game doesn't have like that.
fn is_a_part(made: &Made) -> bool {
    matches!(made, Made::Moved { .. } | Made::Model { .. })
}

fn is_about_models(fit: &Fit, originals: &[Resource], change: &Change) -> bool {
    let is_new = |kind: Kind| kind::form(kind) > 1;
    change.put.iter().any(|put| is_a_part(&fit.pack.list().made[put.made]) || is_new(fit.made[put.made].kind()))
        || change.take_out.iter().any(|out| is_new(originals[out.was].kind()))
}

/// What the pack's new numbers mean, in all of the game.
///
/// What's in memory under a number isn't loaded again from the next file. So if a number is one thing here and another one
/// there, a car can get a part that was made for something else, with other corners than its material reads. Zenith makes
/// a new part's number from its finished bytes, so with its packs that's one chance in four billion. But a pack can come
/// from anybody, and carry whatever number they like.
///
/// What's in a picture doesn't count, nor what's in anything else that no other part of a car leads on from. A file
/// that's too large gets smaller pictures under the same number, and a wrong one only looks wrong. But it has to be a
/// picture there too: whatever leads to a model and finds a picture under its number ends the game. In the unchanged game,
/// no number is of two kinds.
struct Numbers<'a> {
    fit: &'a Fit<'a>,
    now: &'a Game,
    puts: HashMap<ResourceId, Vec<usize>>,
    /// The places that the pack changes. What's there now isn't there afterwards.
    changed: HashSet<(String, u8, ResourceId)>,
    known: HashSet<(ResourceId, usize)>,
}

impl<'a> Numbers<'a> {
    fn new(fit: &'a Fit, now: &'a Game) -> Self {
        let (mut puts, mut changed) = (HashMap::<_, Vec<_>>::new(), HashSet::new());
        for change in &fit.pack.list().files {
            let file = change.path.to_ascii_uppercase();
            for put in &change.put {
                puts.entry(put.id).or_default().push(put.made);
                changed.insert((file.clone(), put.stream, put.id));
            }
            changed.extend(change.take_out.iter().map(|out| (file.clone(), out.stream, out.id)));
        }
        Self { fit, now, puts, changed, known: HashSet::new() }
    }

    /// Whether a new number is the same thing wherever else it is, or at least of the same kind.
    fn check(&mut self, id: ResourceId, number: usize) -> Result<()> {
        let new = &self.fit.made[number];
        if !self.known.insert((id, number)) {
            return Ok(());
        }
        let is_kind_enough = !LEADING.contains(&new.kind());
        for other in self.puts[&id].iter().filter(|other| **other != number) {
            let other = &self.fit.made[*other];
            if other.kind() != new.kind() || !(is_kind_enough || other.same_content(new)?) {
                return Err(Error::new(format!("the {WORD} has two different things with this number")));
            }
        }
        for (path, stream, kind) in self.now.places(id)? {
            if self.changed.contains(&(path.to_ascii_uppercase(), stream, id)) {
                continue;
            }
            let is_same = || match self.now.resource(path, stream, id)? {
                Some(there) if !is_kind_enough => there.same_content(new).map_err(Error::from),
                _ => Ok(true),
            };
            if kind != new.kind() || !is_same()? {
                return Err(Error::new(format!("{path} has something else with this number")));
            }
        }
        Ok(())
    }
}

/// Something in the file as it will be.
#[derive(Clone, Copy)]
struct There {
    kind: Kind,
    /// Which of those that the pack makes it is, if it's one.
    made: Option<usize>,
    /// Whether the unchanged game has nothing with this number in the file.
    is_new: bool,
    graphics: u64,
}

struct CarFile<'a> {
    fit: &'a Fit<'a>,
    originals: &'a [Resource],
    now: &'a Game,
    name: &'a str,
    there: BTreeMap<(ResourceId, u8), There>,
    /// The shaders that the pack changes or brings, and how they read a corner.
    readers: &'a HashSet<ResourceId>,
    layouts: RefCell<HashMap<ResourceId, Layout>>,
}

impl<'a> CarFile<'a> {
    fn new(
        fit: &'a Fit,
        originals: &'a [Resource],
        now: &'a Game,
        change: &'a Change,
        readers: &'a HashSet<ResourceId>,
    ) -> Result<Self> {
        let only = || Error::new("only the file of a car that the game has can get them");
        let name = now.spelled(&change.path).filter(|_| change.new.is_none()).ok_or_else(only)?;
        if !name.to_ascii_uppercase().starts_with(CARS) {
            return Err(only());
        }
        if fit.game.is_of_a_sold_car(fit.name(change))? {
            return Err(Error::new("this car is sold separately").because(Cause::Protected));
        }
        let entries = now.directory(name)?;
        let entries = entries.entries().iter().map(|entry| {
            let there = There { kind: entry.kind, made: None, is_new: false, graphics: entry.graphics_size().into() };
            ((entry.id, entry.stream), there)
        });
        let mut there: BTreeMap<_, _> = entries.collect();
        for out in &change.take_out {
            if originals[out.was].kind() == Kind::GRAPHICS_SPEC {
                return Err(Error::new("without the list of its parts there's no car").at(out.id));
            }
            there.remove(&(out.id, out.stream));
        }
        for put in &change.put {
            let new = &fit.made[put.made];
            if put.stream != LOOKS && !VALUES.contains(&new.kind()) {
                return Err(Error::new("all that's to be seen of a car is in the first stream of its file").at(put.id));
            }
            // Under the game's number, whatever leads to the game's part would lead to this one.
            let is_a_part = is_a_part(&fit.pack.list().made[put.made]) || new.kind() == Kind::MODEL;
            if is_a_part && put.was.is_some() {
                return Err(Error::new("a part that's new needs a number that the car's file doesn't have").at(put.id));
            }
            let graphics = new.graphics()?.len() as u64;
            let new = There { kind: new.kind(), made: Some(put.made), is_new: put.was.is_none(), graphics };
            there.insert((put.id, put.stream), new);
        }
        for put in &change.put {
            let mut same = there.range((put.id, 0)..=(put.id, u8::MAX)).map(|(_, there)| there.kind);
            if same.clone().count() > 1 && !same.all(|kind| VALUES.contains(&kind)) {
                return Err(Error::new("there would be two with this number").at(put.id));
            }
        }
        let taken: u64 = there.values().map(|there| there.graphics.next_multiple_of(STEP)).sum();
        if taken > ROOM {
            let megabytes = taken as f64 / f64::from(1 << 20);
            return Err(Error::new(format!(
                "its pictures and models would be {megabytes:.1} MB, and the game has room for 32 MB"
            )));
        }
        let file = Self { fit, originals, now, name, there, readers, layouts: RefCell::default() };
        file.leads_to_nothing_gone(change)?;
        Ok(file)
    }

    /// Whatever stays in the file may not lead to what the pack takes out of it.
    fn leads_to_nothing_gone(&self, change: &Change) -> Result<()> {
        let is_there = |id| self.there.contains_key(&(id, LOOKS));
        let gone: HashSet<_> = change.take_out.iter().map(|out| out.id).filter(|id| !is_there(*id)).collect();
        if gone.is_empty() {
            return Ok(());
        }
        for ((id, stream), there) in self.there.iter().filter(|(_, there)| LEADING.contains(&there.kind)) {
            let one = self.at(*stream, *id, *there)?;
            if let Some(import) = one.imports()?.iter().find(|import| gone.contains(&import.id)) {
                return Err(Error::new(format!("it takes out {}, and {id} leads there", import.id)));
            }
        }
        Ok(())
    }

    /// How what has this material is stored, by what the game really reads it with.
    fn layout(&self, material: ResourceId) -> Result<Layout> {
        if let Some(known) = self.layouts.borrow().get(&material) {
            return Ok(known.clone());
        }
        let is_changed = Cell::new(false);
        let look = |id: ResourceId, _: Kind| {
            is_changed.set(is_changed.get() || self.readers.contains(&id));
            Vec::new()
        };
        let layout = self.now.layout_of(&self.resource(material, Kind::MATERIAL)?, look)?;
        if is_changed.get() {
            return Err(Error::new(format!("{material} has to have a shader of the game's own, as the game has it")));
        }
        let layout = layout.ok_or_else(|| Error::new(format!("nobody knows how what has {material} is stored")))?;
        self.layouts.borrow_mut().insert(material, layout.clone());
        Ok(layout)
    }

    fn look(&self, number: usize, was: Option<usize>, models: &mut Models) -> Result<()> {
        let new = &self.fit.made[number];
        let made = &self.fit.pack.list().made[number];
        if let Made::Model { .. } = made {
            return models.check(new, |material| {
                // With one of the game's, or of another mod, somebody else could change how the model is read.
                let there = self.find(material, Kind::MATERIAL)?;
                if there.made.is_none() {
                    return Err(Error::new(format!("{material} isn't from the {WORD}, and only its own can be on it")));
                }
                // And the game's own parts have what's under the game's number.
                if !there.is_new {
                    return Err(Error::new(format!("{material} is one of the game's, and what's on it has to be new")));
                }
                self.layout(material)
            });
        }
        if new.kind() == Kind::RENDERABLE {
            return self.look_at_theirs(new, made);
        }
        if new.kind() == Kind::MODEL {
            check_states(new)?;
            return new.imports()?.iter().try_for_each(|import| self.find(import.id, Kind::RENDERABLE).map(drop));
        }
        if new.kind() == Kind::GRAPHICS_SPEC {
            return self.look_at_list(new, was);
        }
        Ok(())
    }

    /// A model with the game's corners, whether they've moved or not. Whoever reads them has to read them in the same way.
    fn look_at_theirs(&self, new: &Resource, made: &Made) -> Result<()> {
        let list = self.fit.pack.list();
        let from: Vec<_> = match made {
            // Not all of its meshes have to be there any more, but each one's material is one of the original's.
            Made::Moved { of, .. } => new.imports()?.iter().map(|import| (*of, import.id)).collect(),
            _ => {
                let is_it = |of: &usize| -> Result<bool> {
                    let old = &self.originals[*of];
                    Ok(old.kind() == new.kind() && old.data()? == new.data()?)
                };
                let of = made.sources().into_iter().find(|of| is_it(of).unwrap_or(false));
                let of = of.ok_or_else(|| Error::new("nobody knows which of the game's models it is"))?;
                self.originals[of].imports()?.iter().map(|import| (of, import.id)).collect()
            }
        };
        for (import, (of, was)) in new.imports()?.iter().zip(from) {
            let file = &list.originals[of].file;
            let is_as_it_was = import.id == was
                && self.now.spelled(file) == Some(self.name)
                && self.find(was, Kind::MATERIAL).is_ok_and(|there| there.made.is_none());
            if !is_as_it_was && self.layout(import.id)? != self.fit.game.layout(file, was)? {
                return Err(Error::new("its material wants other corners than the ones that it has"));
            }
        }
        Ok(())
    }

    /// The list of a car's parts leads to a wheel, a door, a light and a hundred other things, and the game takes each for
    /// what it expects there. So a pack may only put others of the same kind in their places.
    fn look_at_list(&self, new: &Resource, was: Option<usize>) -> Result<()> {
        let only = || Error::new("the list of a car's parts can only lead to others of the same kind");
        let old = &self.originals[was.ok_or_else(only)?];
        let (before, after) = (old.imports()?, new.imports()?);
        let is_same = old.kind() == new.kind()
            && old.data()? == new.data()?
            && old.graphics()? == new.graphics()?
            && before.len() == after.len();
        if !is_same {
            return Err(only());
        }
        let theirs = self.fit.game.directory(self.fit.game.spelled(self.name).unwrap_or(self.name))?;
        for (old, new) in before.iter().zip(after) {
            if (old.offset, old.handle) != (new.offset, new.handle) {
                return Err(only());
            }
            if old.id != new.id {
                let entry = theirs.entries().iter().find(|entry| entry.id == old.id).ok_or_else(only)?;
                self.find(new.id, entry.kind)?;
            }
        }
        Ok(())
    }

    /// What has this ID in the file, among all that's to be seen of the car, if it's of this kind.
    fn find(&self, id: ResourceId, kind: Kind) -> Result<There> {
        let missing = || Error::new(format!("it leads to {id}, and the car's file has no {kind} with that number"));
        self.there.get(&(id, LOOKS)).filter(|there| there.kind == kind).copied().ok_or_else(missing)
    }

    fn resource(&self, id: ResourceId, kind: Kind) -> Result<Resource> {
        self.at(LOOKS, id, self.find(id, kind)?)
    }

    fn at(&self, stream: u8, id: ResourceId, there: There) -> Result<Resource> {
        if let Some(made) = there.made {
            return Ok(self.fit.made[made].copy_as(id));
        }
        let there = self.now.resource(self.name, stream, id)?;
        there.ok_or_else(|| Error::of_the_game(Error::new(format!("{id} is gone"))))
    }
}

/// Something that a pack puts into a file of a game with other mods in it, or takes out.
pub(crate) struct Coming<'a> {
    file: &'a str,
    stream: u8,
    id: ResourceId,
    kind: Kind,
    /// `None` empties the place.
    new: Option<&'a Resource>,
}

impl<'a> Coming<'a> {
    pub(crate) fn new(
        now: &Game,
        file: &'a str,
        (stream, id): (u8, ResourceId),
        new: Option<&'a Resource>,
    ) -> Result<Self> {
        let there = || -> Result<Kind> {
            let directory = now.directory(file)?;
            let there = directory.entries().iter().find(|entry| (entry.stream, entry.id) == (stream, id));
            there.map(|entry| entry.kind).ok_or_else(|| Error::of_the_game(Error::new(format!("{id} is gone"))))
        };
        let kind = new.map_or_else(there, |new| Ok(new.kind()))?;
        Ok(Self { file, stream, id, kind, new })
    }
}

/// Something of another mod that would lead to nothing, or be read in another way than before.
pub(crate) struct Torn {
    pub file: String,
    pub place: (u8, ResourceId, Kind),
}

/// Two packs can each be fine by themselves, and end the game together: the first brings a model, and the second puts
/// another shader behind its material. So whatever another mod has brought is looked at again, with all that's coming.
///
/// A model of the unchanged game's doesn't count. What a pack does to those is held against the unchanged game already.
/// Nor does a shader whose number is new to the game as it is now, because nothing of another mod can lead there. That's
/// what nearly every mod for the screens brings, and for those not one car has to be read.
pub(crate) fn torn(coming: &[Coming], unchanged: &Game, now: &Game) -> Result<Vec<Torn>> {
    let is_of_a_car = |name: &str| name.to_ascii_uppercase().starts_with(CARS);
    let mut readers = Vec::new();
    for one in coming.iter().filter(|one| READERS.contains(&one.kind)) {
        if now.has(one.id, one.kind)? {
            readers.push(one);
        }
    }
    let mut files = BTreeMap::<&str, HashMap<(u8, ResourceId), Option<&Resource>>>::new();
    for one in coming.iter().filter(|one| is_of_a_car(one.file) && now.spelled(one.file).is_some()) {
        files.entry(one.file).or_default().insert((one.stream, one.id), one.new);
    }
    if !readers.is_empty() {
        for name in now.bundles().filter(|name| is_of_a_car(name)) {
            files.entry(name).or_default();
        }
    }
    let mut torn = Vec::new();
    for (name, here) in files {
        torn.extend(torn_in(name, &here, &readers, unchanged, now)?);
    }
    Ok(torn)
}

fn torn_in(
    name: &str,
    here: &HashMap<(u8, ResourceId), Option<&Resource>>,
    readers: &[&Coming],
    unchanged: &Game,
    now: &Game,
) -> Result<Vec<Torn>> {
    let directory = now.directory(name)?;
    let stays = |id: ResourceId| {
        here.iter().any(|((_, one), new)| *one == id && new.is_some())
            || directory.entries().iter().any(|entry| entry.id == id && !here.contains_key(&(entry.stream, id)))
    };
    // What nothing of another mod's may lead to any more.
    let mut bad: HashSet<_> = here.keys().map(|(_, id)| *id).filter(|id| !stays(*id)).collect();
    let after = |material: &Resource| {
        let is_taken_out = Cell::new(false);
        let layout = now.layout_of(material, |id, kind| {
            let those: Vec<_> = readers.iter().filter(|one| (one.id, one.kind) == (id, kind)).collect();
            is_taken_out.set(is_taken_out.get() || those.iter().any(|one| one.new.is_none()));
            those.iter().filter_map(|one| one.new).collect()
        });
        layout.ok().flatten().filter(|_| !is_taken_out.get())
    };
    // Three copies of a shader take their time, so it's asked first whether it's one of those. A layout is behind any.
    let is_behind_any = readers.iter().any(|one| one.kind == Kind::VERTEX_DESCRIPTOR);
    let is_concerned = |material: &Resource| -> Result<bool> {
        let mut leads = material.imports()?.iter();
        Ok(is_behind_any || leads.any(|import| readers.iter().any(|one| one.id == import.id)))
    };
    for entry in directory.entries().iter().filter(|entry| entry.kind == Kind::MATERIAL) {
        let new = here.get(&(entry.stream, entry.id)).copied().flatten();
        if new.is_none() && readers.is_empty() {
            continue;
        }
        let Some(old) = now.resource(name, entry.stream, entry.id)? else { continue };
        if new.is_none() && !is_concerned(&old)? {
            continue;
        }
        let before = now.layout_of(&old, |_, _| vec![])?;
        if before.is_some() && after(new.unwrap_or(&old)) != before {
            bad.insert(entry.id);
        }
    }
    let mut torn = Vec::new();
    if bad.is_empty() {
        return Ok(torn);
    }
    let theirs = Theirs { name: unchanged.spelled(name), game: unchanged, known: RefCell::default() };
    for entry in directory.entries().iter().filter(|entry| LEADING.contains(&entry.kind)) {
        if here.contains_key(&(entry.stream, entry.id)) {
            continue;
        }
        let Some(one) = now.resource(name, entry.stream, entry.id)? else { continue };
        if one.imports()?.iter().any(|import| bad.contains(&import.id)) && !theirs.has(&one)? {
            torn.push(Torn { file: name.to_owned(), place: (entry.stream, entry.id, entry.kind) });
        }
    }
    Ok(torn)
}

/// The parts that a car of the unchanged game has.
struct Theirs<'a> {
    game: &'a Game,
    name: Option<&'a str>,
    known: RefCell<Option<Vec<Resource>>>,
}

impl Theirs<'_> {
    /// Whether it has this one, whatever that leads to. What a material leads to is all of it, so there that counts.
    fn has(&self, one: &Resource) -> Result<bool> {
        let mut known = self.known.borrow_mut();
        if known.is_none() {
            let Some(name) = self.name else { return Ok(false) };
            let directory = self.game.directory(name)?;
            let parts = directory.entries().iter().filter(|entry| LEADING.contains(&entry.kind));
            let parts = directory.read_resources(self.game.file(name), parts).map_err(Error::of_the_game)?;
            *known = Some(parts);
        }
        for their in known.iter().flatten() {
            let is_it = match one.kind() {
                Kind::MATERIAL => their.same_content(one)?,
                kind => their.kind() == kind && their.data()? == one.data()? && their.graphics()? == one.graphics()?,
            };
            if is_it {
                return Ok(true);
            }
        }
        Ok(false)
    }
}
