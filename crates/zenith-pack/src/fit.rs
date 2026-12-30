//! A pack and somebody's game together: whether it fits, and what comes out.
//!
//! All of it is worked out in memory first. What's written then is known to the last byte, and nothing is written if
//! anything at all is in the way.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt;
use std::fs;
use std::path::Path;

use bytes::Bytes;
use serde_json::Value as Json;
use zenith_formats::genesys::{Struct, Types, Value};
use zenith_formats::sold::{self, Lead};
use zenith_formats::states::{Links, StateMachine};
use zenith_formats::texts::Texts;
use zenith_formats::{Bundle, NameHash, Names, Resource, ResourceId, ResourceType};

use crate::file::MOST_MADE;
use crate::form::{Change, Made};
use crate::make::{Source, make_all};
use crate::text::of_others;
use crate::{Cause, Error, Game, Pack, Piece, Put, Result, WORD, cars, sum_of};

/// Everything together that goes into files, unpacked. One resource can go into thousands of them.
const MOST_WRITTEN: u64 = 16 << 30;

/// Something that's in the way.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    /// The file of the game that it's about.
    pub file: Option<String>,
    pub message: String,
    pub cause: Cause,
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.file {
            Some(file) => write!(f, "{file}: {}", self.message),
            None => f.write_str(&self.message),
        }
    }
}

impl From<Error> for Problem {
    fn from(error: Error) -> Self {
        Self { file: None, message: error.to_string(), cause: error.cause() }
    }
}

/// What a pack makes of a game, ready to be written.
pub struct Fit<'a> {
    pub(crate) pack: &'a Pack,
    pub(crate) game: &'a Game,
    /// In the order of the pack's list.
    pub(crate) made: Vec<Resource>,
}

impl<'a> Fit<'a> {
    /// Works out what the pack makes of this game. If it doesn't fit, the error is everything that's in the way.
    pub fn of(pack: &'a Pack, game: &'a Game) -> Result<Self, Vec<Problem>> {
        let one = |error: Error| vec![Problem::from(error)];
        let wanted = &pack.list().game;
        if game.version().number() != Some(wanted) {
            let there = game.version().number().unwrap_or("one that doesn't say its number");
            return Err(one(Error::new(format!(
                "this {WORD} is for version {wanted} of the game, and yours is {there}. Nothing was written"
            ))
            .because(Cause::Version)));
        }
        let originals = originals(pack, game)?;
        let problems: Vec<_> = pack.list().files.iter().filter_map(|change| places(change, game, &originals)).collect();
        if !problems.is_empty() {
            return Err(problems);
        }
        may_be_copied(pack, game, &originals).map_err(one)?;

        let types = |of: &[usize]| types_of(pack, game, of);
        let block = |number: usize| pack.own_bytes(number);
        let layout = |of: usize, material| game.layout(&pack.list().originals[of].file, material);
        let source = Source { block: &block, originals: &originals, types: &types, layout: &layout };
        let made = make_all(&pack.list().made, &source, MOST_MADE).map_err(one)?;
        let fit = Self { pack, game, made };
        fit.is_allowed(&originals)?;
        cars::check_all(&fit, &originals, game)?;
        fit.is_not_too_much().map_err(one)?;
        Ok(fit)
    }

    /// The files that change, and whether each is new, as the game spells them.
    pub fn files(&self) -> impl Iterator<Item = (&str, bool)> {
        self.pack.list().files.iter().map(|change| (self.name(change), change.new.is_some()))
    }

    pub(crate) fn name<'b>(&'b self, change: &'b Change) -> &'b str {
        self.game.spelled(&change.path).unwrap_or(&change.path)
    }

    /// Writes the changed and the new files into a folder that's there and empty, laid out as the game's. `next` is
    /// asked before each file, and an error of its stops the work.
    ///
    /// Gives back each file with its size.
    pub fn write(&self, into: &Path, next: impl FnMut(&str) -> Result<()>) -> Result<Vec<(String, u64)>> {
        let failed = |path: &Path| {
            let path = path.display().to_string();
            move |error: std::io::Error| Error::new(format!("{path}: {error}"))
        };
        let folder = fs::canonicalize(into).map_err(failed(into))?;
        let game = fs::canonicalize(self.game.root()).map_err(failed(self.game.root()))?;
        if folder.starts_with(&game) {
            return Err(Error::new(format!(
                "{} is in the game's folder, and nothing is written there",
                into.display()
            )));
        }
        if fs::read_dir(&folder).map_err(failed(into))?.next().is_some() {
            return Err(Error::new(format!("{} isn't empty", into.display())));
        }
        let mut written = Vec::new();
        self.each(next, |name, bytes| {
            let path = folder.join(name);
            let around = path.parent().expect("it's inside of the folder");
            fs::create_dir_all(around).map_err(failed(around))?;
            fs::write(&path, &bytes).map_err(failed(&path))?;
            written.push((name.to_owned(), bytes.len() as u64));
            Ok(())
        })?;
        Ok(written)
    }

    /// Gives each file to `take`, one after the other, and writes none. `next` is asked before each, as in
    /// [`write`](Self::write).
    pub fn each<E: From<Error>>(
        &self,
        mut next: impl FnMut(&str) -> Result<(), E>,
        mut take: impl FnMut(&str, Vec<u8>) -> Result<(), E>,
    ) -> Result<(), E> {
        let made: Vec<_> = self.made.iter().map(packed).collect::<Result<_>>()?;
        for change in &self.pack.list().files {
            let name = self.name(change);
            next(name)?;
            let bytes = self.bundle(change, &made).and_then(|bundle| Ok(bundle.to_bytes()?));
            take(name, bytes.map_err(|error| error.at(name))?)?;
        }
        Ok(())
    }

    fn bundle(&self, change: &Change, made: &[Resource]) -> Result<Bundle> {
        let mut bundle = match &change.new {
            Some(new) => new.empty(),
            None => Bundle::read(self.game.root().join(self.name(change)))?,
        };
        for out in &change.take_out {
            bundle.remove(out.stream, out.id);
        }
        for put in &change.put {
            bundle.remove(put.stream, put.id);
            bundle.add(made[put.made].copy_as(put.id).in_stream(put.stream))?;
        }
        Ok(bundle)
    }

    /// Holds what comes out against the game: nothing that's sold separately changes, and no program comes along.
    fn is_allowed(&self, originals: &[Resource]) -> Result<(), Vec<Problem>> {
        let is_sold = |lead: Lead| self.game.is_sold(lead);
        let mut problems = Vec::new();
        // The same change in many files is looked at once.
        let mut known = HashSet::new();
        for change in &self.pack.list().files {
            let types = std::cell::OnceCell::new();
            let mut look = |was: Option<usize>, id: ResourceId, made: Option<usize>| -> Result<()> {
                if !known.insert((was, id, made)) {
                    return Ok(());
                }
                let elsewhere = if was.is_none() { self.game.anywhere(id)? } else { None };
                let before = was.map(|was| &originals[was]).or(elsewhere.as_ref().map(|(_, resource)| resource));
                let after = made.map(|made| &self.made[made]);
                let types = match types.get() {
                    Some(types) => types,
                    None => {
                        let read = self.types_after(change)?;
                        types.get_or_init(|| read)
                    }
                };
                let mut types: Types = types.clone();
                if let Some((path, _)) = &elsewhere {
                    add_types(&mut types, &self.game.types_in(path)?);
                }
                if let Some(made) = made {
                    is_readable(&self.pack.list().made[made], &self.made[made], before, &types)?;
                }
                self.game.was_unreadable();
                sold::refuse(before, after, &types, &is_sold).map_err(|refusal| {
                    let error = Error::from(refusal);
                    if self.game.was_unreadable() { Error::of_the_game(error) } else { error }
                })?;
                let Some(made) = made else { return Ok(()) };
                let from = made_from(&self.pack.list().made[made]).into_iter().map(|of| &originals[of]);
                is_no_program(before, &from.collect::<Vec<_>>(), &self.made[made], &types)
            };
            let put = change.put.iter().map(|put| (put.was, put.id, Some(put.made)));
            let out = change.take_out.iter().map(|out| (Some(out.was), out.id, None));
            for (was, id, made) in put.chain(out) {
                if let Err(error) = look(was, id, made) {
                    let message = format!("the {WORD} can't change {id} like that: {error}");
                    let file = Some(self.name(change).to_owned());
                    problems.push(Problem { file, message, cause: error.cause() });
                }
            }
        }
        if problems.is_empty() { Ok(()) } else { Err(problems) }
    }

    /// The types that a file has when all is done, and those of what's made for it.
    pub(crate) fn types_after(&self, change: &Change) -> Result<Types> {
        let mut types = Types::default();
        if change.new.is_none() {
            add_types(&mut types, &self.game.types_in(self.name(change))?);
        }
        let sources: BTreeSet<_> =
            change.put.iter().flat_map(|put| self.pack.list().made[put.made].sources()).collect();
        for file in files_of(self.pack, self.game, sources)? {
            add_types(&mut types, &self.game.types_in(&file)?);
        }
        Ok(types)
    }

    fn is_not_too_much(&self) -> Result<()> {
        let mut sizes = Vec::new();
        for made in &self.made {
            sizes.push(sum_of(made)?.size);
        }
        let puts = self.pack.list().files.iter().flat_map(|change| &change.put);
        if puts.map(|put| sizes[put.made]).sum::<u64>() > MOST_WRITTEN {
            return Err(Error::new(format!("the {WORD} would write more than one can")));
        }
        Ok(())
    }
}

/// Packs a resource once, however many files it goes into. A resource that was read from a bundle stays packed.
pub(crate) fn packed(resource: &Resource) -> Result<Resource> {
    let mut alone = Bundle::new();
    alone.add(resource.clone())?;
    let read = Bundle::from_bytes(alone.to_bytes()?)?;
    Ok(read.require(resource.id())?.clone())
}

// ---- does the game have what's expected ---------------------------------------------------------

/// The originals out of the player's game, if each is the one that's meant.
pub(crate) fn originals(pack: &Pack, game: &Game) -> Result<Vec<Resource>, Vec<Problem>> {
    let mut wrong = BTreeMap::new();
    let mut found = Vec::new();
    for original in &pack.list().originals {
        if wrong.contains_key(&original.file) {
            continue;
        }
        let read = || -> Result<Option<Resource>> {
            let Some(path) = game.spelled(&original.file) else { return Ok(None) };
            // Before it's unpacked, because only the sizes in the list are known not to be too much together.
            if game.size(path, original.stream, original.id)? != Some(original.size) {
                return Ok(None);
            }
            let resource = game.resource(path, original.stream, original.id)?;
            Ok(match resource {
                Some(resource) if resource.kind() == original.kind && sum_of(&resource)?.fits(original) => {
                    Some(resource)
                }
                _ => None,
            })
        };
        match read() {
            Ok(Some(resource)) => found.push(resource),
            Ok(None) => drop(wrong.insert(&original.file, not_as_expected(game, &original.file))),
            Err(error) => drop(wrong.insert(&original.file, error.to_string())),
        }
    }
    if wrong.is_empty() {
        return Ok(found);
    }
    let one = |(file, message): (&String, String)| Problem { file: Some(file.clone()), message, cause: Cause::Game };
    Err(wrong.into_iter().map(one).collect())
}

/// What a player reads who has another file than the maker of the pack had.
fn not_as_expected(game: &Game, file: &str) -> String {
    if game.spelled(file).is_none() {
        return format!("your game doesn't have this file, and the {WORD} needs it. Nothing was written");
    }
    let why = if game.has_mods() {
        "There are mods in this game already. Take them out first"
    } else {
        "Either another mod has changed it, or it's from another version. Let the store that you have the game from \
         check its files, and try again"
    };
    format!("this file isn't as in the unchanged game. {why}. Nothing was written")
}

/// The first thing in a file that isn't as expected.
fn places(change: &Change, game: &Game, originals: &[Resource]) -> Option<Problem> {
    let problem = |message: String| Some(Problem { file: Some(change.path.clone()), message, cause: Cause::Game });
    let spelled = game.spelled(&change.path);
    if change.new.is_some() {
        let message = format!("the {WORD} brings this file, and your game has one there already. Nothing was written");
        return spelled.and_then(|_| problem(message));
    }
    let Some(path) = spelled else { return problem(not_as_expected(game, &change.path)) };
    let put = change.put.iter().map(|put| (put.stream, put.id, put.was));
    let out = change.take_out.iter().map(|out| (out.stream, out.id, Some(out.was)));
    for (stream, id, was) in put.chain(out) {
        let there = match game.resource(path, stream, id) {
            Ok(there) => there,
            Err(error) => return problem(error.to_string()),
        };
        let fits = match (was, there) {
            (None, None) => true,
            (Some(was), Some(there)) => originals[was].same_content(&there).unwrap_or(false),
            _ => false,
        };
        if !fits {
            return problem(not_as_expected(game, path));
        }
    }
    None
}

// ---- types --------------------------------------------------------------------------------------

fn files_of(pack: &Pack, game: &Game, of: impl IntoIterator<Item = usize>) -> Result<BTreeSet<String>> {
    let file = |of: usize| {
        let file = &pack.list().originals[of].file;
        game.spelled(file)
            .map(str::to_owned)
            .ok_or_else(|| Error::of_the_game(Error::new(format!("there's no {file}"))))
    };
    of.into_iter().map(file).collect()
}

pub(crate) fn types_of(pack: &Pack, game: &Game, of: &[usize]) -> Result<Types> {
    let mut types = Types::default();
    for file in files_of(pack, game, of.iter().copied())? {
        add_types(&mut types, &game.types_in(&file)?);
    }
    Ok(types)
}

pub(crate) fn add_types(types: &mut Types, resources: &[Resource]) {
    let new = resources.iter().filter(|each| types.get(each.id()).is_none());
    let (new, _) = Types::tolerant_from(new);
    new.iter().for_each(|each| types.insert((**each).clone()));
}

// ---- what may not be in there -------------------------------------------------------------------

/// Nothing is taken from what's sold separately, whole or in pieces, but to change it where it is. Whatever a copy says
/// of itself afterwards, it would be everybody's.
fn may_be_copied(pack: &Pack, game: &Game, originals: &[Resource]) -> Result<()> {
    let list = pack.list();
    let mut before = HashMap::<usize, BTreeSet<Option<usize>>>::new();
    for put in list.files.iter().flat_map(|change| &change.put) {
        before.entry(put.made).or_default().insert(put.was);
    }
    let mut known = HashMap::new();
    for (number, made) in list.made.iter().enumerate() {
        for of in made.sources() {
            if before[&number].iter().all(|was| *was == Some(of)) {
                continue;
            }
            let is_sold = match known.get(&of) {
                Some(is) => *is,
                None => {
                    let is = is_sold(pack, game, of, &originals[of])?;
                    known.insert(of, is);
                    is
                }
            };
            if is_sold {
                let id = list.originals[of].id;
                return Err(Error::new(format!(
                    "the {WORD} would copy {id}, which is sold separately. Who has that is between the player and the \
                     game"
                ))
                .because(Cause::Protected));
            }
        }
    }
    Ok(())
}

fn is_sold(pack: &Pack, game: &Game, of: usize, original: &Resource) -> Result<bool> {
    let place = &pack.list().originals[of];
    if game.is_of_a_sold_car(&place.file)? || game.is_sold(Lead::Resource(place.id))? {
        return Ok(true);
    }
    // Copies of an object can differ, so the one that's meant counts too.
    if original.kind() != ResourceType::GENESYS_OBJECT {
        return Ok(false);
    }
    Ok(sold::says_so(&types_of(pack, game, &[of])?.read_unchecked(original)?))
}

/// What bytes give, read once and whole, where this crate can: the game doesn't look before it follows them. The other
/// ways of making something write it themselves, or take what the game has. JSON is looked at in [`is_no_program`].
fn is_readable(made: &Made, resource: &Resource, before: Option<&Resource>, types: &Types) -> Result<()> {
    if !matches!(made, Made::Bytes { .. }) {
        return Ok(());
    }
    match resource.kind() {
        ResourceType::GENESYS_OBJECT => drop(types.read(resource)?),
        ResourceType::LANGUAGE => drop(Texts::from_bytes(resource.data()?)?),
        ResourceType::HSM_DATA => {
            // In place of anything but another one it's refused anyway, whatever is in it.
            let Some(before) = before.filter(|before| before.kind() == resource.kind()) else { return Ok(()) };
            // Before it's read: how long everything after this takes depends on how much is in it.
            if resource.data()?.len() > before.data()?.len() {
                return Err(Error::new(
                    "it's larger than the game's own state machine, and the game has no room for that",
                ));
            }
            let wrong = |error: &dyn fmt::Display| Error::new(of_others(error));
            let machine = StateMachine::from_bytes(resource.data()?).map_err(|error| wrong(&error))?;
            if let Some(fault) = Links::new(&machine).faults().first() {
                return Err(wrong(fault));
            }
        }
        _ => {}
    }
    Ok(())
}

/// The fields with which an object says which script it's for, and what that one can do on the player's computer.
const FOR_SCRIPTS: [&str; 4] = ["LuaAsset", "LuaHooks", "LuaModules", "LuaModulesIncluded"];

/// Whether a widget's JSON says anything about what a script can do, wherever and whatever: it has the same fields as an
/// object, and the game's never have these. `LuaAsset` may stand there. Which script an object is for, the object says,
/// and that's held to the game's.
fn says_what_a_script_can_do(json: &Json) -> bool {
    match json {
        Json::Object(entries) => entries.iter().any(|(name, value)| {
            let field = name.parse().unwrap_or_else(|_| NameHash::of(name));
            FOR_SCRIPTS[1..].iter().any(|name| NameHash::of(name) == field) || says_what_a_script_can_do(value)
        }),
        Json::Array(values) => values.iter().any(says_what_a_script_can_do),
        _ => false,
    }
}

/// The originals that a resource is a changed copy of.
fn made_from(made: &Made) -> Vec<usize> {
    match made {
        Made::Copy { of } | Made::Fields { of, .. } | Made::Texts { of, .. } | Made::Moved { of, .. } => vec![*of],
        Made::Bytes { .. } => made.sources(),
        // It's no copy of anything.
        Made::Model { .. } => Vec::new(),
    }
}

/// A script is a program that the game runs, and it can start others. Nobody can prove that one doesn't, so none comes
/// out of a pack, and the game's own get no more to do than they have. What's new may say about them what one of those
/// says that it's made `from`.
pub(crate) fn is_no_program(
    before: Option<&Resource>,
    from: &[&Resource],
    after: &Resource,
    types: &Types,
) -> Result<()> {
    if before.map(|before| before.same_content(after)).transpose()? == Some(true) {
        return Ok(());
    }
    let script = |why: String| Err(Error::new(why).because(Cause::Script));
    let refused = || script(format!("it's a program that would run in the game, and a {WORD} can't have one"));
    match after.kind() {
        ResourceType::LUA_DATA => refused(),
        // The game takes everything here that isn't JSON for a script. A script can't start with either bracket.
        ResourceType::TEXT_FILE => match sold::text_in(after.data()?).map(serde_json::from_str::<Json>) {
            Some(Ok(json)) if says_what_a_script_can_do(&json) => script(
                "it says what a script of the game can do on the computer, and none of the game's widgets does".into(),
            ),
            Some(Ok(Json::Object(_) | Json::Array(_))) => Ok(()),
            _ => refused(),
        },
        ResourceType::GENESYS_OBJECT => {
            let said = |resource: &Resource| Ok::<_, Error>(for_scripts(&types.read_unchecked(resource)?));
            let says = said(after)?;
            let allowed = match before {
                Some(before) => said(before)? == says,
                None => {
                    let mut objects = from.iter().filter(|from| from.kind() == ResourceType::GENESYS_OBJECT);
                    says.is_empty() || objects.try_fold(false, |is, from| Ok::<_, Error>(is || said(from)? == says))?
                }
            };
            if allowed { Ok(()) } else { script("it changes what a script of the game can do on the computer".into()) }
        }
        _ => Ok(()),
    }
}

impl Pack {
    /// What's refused in any game, as far as one can tell without one: scripts that are all the pack's own bytes. So
    /// somebody whose game isn't as it came hears of it at once, and not only when they've repaired that. For everything
    /// else it takes [`Fit::of`] and a game with the right files.
    pub fn scripts(&self) -> Vec<Problem> {
        let list = self.list();
        let is_script = |made: &Made| {
            let Made::Bytes { kind: ResourceType::TEXT_FILE, data, imports, graphics, .. } = made else { return None };
            let mut pieces = [data, imports, graphics].into_iter().flatten();
            if !pieces.all(|piece| matches!(piece, Piece::Ours { .. })) {
                return None;
            }
            // One that can't be put together is another fault, and no game's script.
            let resource = made.alone(&[], &self.own(made).ok()?, &Types::default()).ok()?;
            is_no_program(None, &[], &resource, &Types::default()).err()
        };
        let found: Vec<_> = list.made.iter().map(is_script).collect();
        let puts = list.files.iter().flat_map(|change| change.put.iter().map(move |put| (change, put)));
        let one = |(change, put): (&Change, &Put)| {
            let error = found[put.made].as_ref()?;
            let message = format!("the {WORD} can't change {} like that: {error}", put.id);
            Some(Problem { file: Some(change.path.clone()), message, cause: error.cause() })
        };
        puts.filter_map(one).collect()
    }

    /// The bytes of its own that it makes something from.
    fn own(&self, made: &Made) -> Result<Bytes> {
        match made {
            Made::Bytes { block: Some(block), .. } | Made::Model { block, .. } => self.own_bytes(*block),
            _ => Ok(Bytes::new()),
        }
    }
}

/// What each struct in an object says in these fields, wherever it is. Sorted, because elements may move. One that says
/// nothing there isn't in the list. "The list of modules doesn't count" is nothing only without a script: with one, it
/// means all of them.
fn for_scripts(object: &Struct) -> Vec<String> {
    fn look(value: &Value, found: &mut Vec<String>) {
        match value {
            Value::Struct(object) => {
                let mut says = Vec::new();
                for (field, value) in object.fields() {
                    match FOR_SCRIPTS.iter().find(|name| NameHash::of(name) == field.hash) {
                        Some(name) => says.push((name, value.to_json(&Names::default()))),
                        None => look(value, found),
                    }
                }
                if says.iter().any(|(_, says)| !is_nothing(says)) {
                    found.push(says.iter().map(|(name, says)| format!("{name}={says};")).collect());
                }
            }
            Value::List(values) => values.iter().for_each(|value| look(value, found)),
            _ => {}
        }
    }
    let mut found = Vec::new();
    look(&Value::Struct(object.clone()), &mut found);
    found.sort();
    found
}

fn is_nothing(says: &Json) -> bool {
    match says {
        Json::Null | Json::Bool(false) => true,
        Json::Number(number) => number.as_f64() == Some(0.0),
        Json::String(text) => text.is_empty(),
        Json::Array(all) => all.is_empty(),
        Json::Bool(true) | Json::Object(_) => false,
    }
}
