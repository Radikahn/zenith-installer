//! A game that a pack is applied to, or held against. It's only read.

use std::cell::{Cell, OnceCell, RefCell};
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use zenith_find::{Version, has_added_mods};
use zenith_formats::genesys::{Struct, Types};
use zenith_formats::sold::{self, Lead, Look, Refusal, Separate};
use zenith_formats::vehicles::VehicleList;
use zenith_formats::{Directory, Entry, ErrorKind, Resource, ResourceId, ResourceType};

use crate::{Error, IMPORT, Layout, Result};

const BUNDLE: &str = "bndl";
/// The game's folders go three deep.
const DEEPEST: usize = 8;
/// What the toolkit leaves in a game that it put mods into, and what our library needs there.
const TRACES_OF_MODS: [&str; 2] = [".mw12", "zenith"];
const CAR_LIST: &str = "VEHICLES/VEHICLELIST.BNDL";
/// Where a material has its shader, and a shader how it wants the corners. It's so in all of the game.
const SHADER_AT: u32 = 8;
const DESCRIPTOR_AT: u32 = 156;

/// A folder with the game. Files are found whatever capitals they have, as on Windows, and go by the names that they
/// have there.
pub struct Game {
    root: PathBuf,
    version: Version,
    /// The names of its bundles, by the same in capitals.
    bundles: BTreeMap<String, String>,
    /// Those that are read from elsewhere: see [`put`](Self::put).
    elsewhere: HashMap<String, PathBuf>,
    directories: RefCell<HashMap<String, Rc<Directory>>>,
    types: RefCell<HashMap<String, Rc<Vec<Resource>>>>,
    /// Where each resource is. Made when it's needed, because it takes a look into every bundle.
    everywhere: OnceCell<HashMap<ResourceId, Vec<(String, Entry)>>>,
    numbers: OnceCell<HashMap<u32, Vec<ResourceId>>>,
    separate: OnceCell<Separate>,
    known: RefCell<HashMap<Lead, bool>>,
    /// See [`without_added_mods`](Self::without_added_mods).
    has_no_added: bool,
    /// Whether something in it couldn't be read, since [`was_unreadable`](Self::was_unreadable) was asked last.
    unreadable: Cell<bool>,
}

impl Game {
    pub fn open(root: &Path) -> Result<Self> {
        let version = Version::of(root).ok_or_else(|| Error::new(format!("there's no game in {}", root.display())))?;
        let mut bundles = BTreeMap::new();
        let mut open = vec![(root.to_owned(), String::new(), 0)];
        while let Some((folder, name, depth)) = open.pop() {
            let failed = |error: std::io::Error| Error::new(format!("{}: {error}", folder.display()));
            for entry in fs::read_dir(&folder).map_err(failed)? {
                let entry = entry.map_err(failed)?;
                // Of a link, this says that it's a link. The game has none.
                let kind = entry.file_type().map_err(failed)?;
                let Ok(own) = entry.file_name().into_string() else { continue };
                let name = if name.is_empty() { own } else { format!("{name}/{own}") };
                if kind.is_dir() && depth < DEEPEST {
                    open.push((entry.path(), name, depth + 1));
                } else if kind.is_file() && entry.path().extension().is_some_and(|it| it.eq_ignore_ascii_case(BUNDLE)) {
                    bundles.insert(name.to_ascii_uppercase(), name);
                }
            }
        }
        Ok(Self {
            root: root.to_owned(),
            version,
            bundles,
            elsewhere: HashMap::new(),
            directories: RefCell::default(),
            types: RefCell::default(),
            everywhere: OnceCell::new(),
            numbers: OnceCell::new(),
            separate: OnceCell::new(),
            known: RefCell::default(),
            has_no_added: false,
            unreadable: Cell::default(),
        })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Where a bundle with this name is read from.
    pub fn file(&self, name: &str) -> PathBuf {
        self.elsewhere.get(name).cloned().unwrap_or_else(|| self.root.join(name))
    }

    /// Takes a bundle from another place than the game's folder from now on, or acts as if there were none. So one can
    /// see what a game would be before anything in it is changed. Again after such a file has changed.
    pub fn put(&mut self, name: &str, file: Option<PathBuf>) {
        let name = self.spelled(name).unwrap_or(name).to_owned();
        match file {
            Some(file) => {
                self.bundles.insert(name.to_ascii_uppercase(), name.clone());
                self.elsewhere.insert(name.clone(), file);
            }
            None => drop(self.bundles.remove(&name.to_ascii_uppercase())),
        }
        self.directories.get_mut().remove(&name);
        self.types.get_mut().remove(&name);
        (self.everywhere, self.numbers, self.separate) = Default::default();
        self.known.get_mut().clear();
    }

    pub fn version(&self) -> &Version {
        &self.version
    }

    /// Whether somebody has put mods into it already.
    pub fn has_mods(&self) -> bool {
        let is_added = !self.has_no_added && has_added_mods(&self.root);
        is_added || TRACES_OF_MODS.iter().any(|name| self.root.join(name).exists())
    }

    /// For the installer, which has [put](Self::put) all originals in the place of the files that its mods changed. So
    /// those aren't why a pack doesn't fit.
    #[must_use]
    pub fn without_added_mods(self) -> Self {
        Self { has_no_added: true, ..self }
    }

    /// The bundle with this path, as the game spells it.
    pub fn spelled(&self, path: &str) -> Option<&str> {
        self.bundles.get(&path.to_ascii_uppercase()).map(String::as_str)
    }

    /// The paths of all its bundles, in order.
    pub fn bundles(&self) -> impl Iterator<Item = &str> {
        self.bundles.values().map(String::as_str)
    }

    pub fn directory(&self, path: &str) -> Result<Rc<Directory>> {
        if let Some(known) = self.directories.borrow().get(path) {
            return Ok(known.clone());
        }
        let read = Directory::read(self.file(path)).map_err(|error| match error.kind() {
            // Our sentence stands before the message, and that has the file in it.
            ErrorKind::Unsupported => Error::from(error).at(path),
            _ => error.into(),
        });
        let read = Rc::new(read.map_err(Error::of_the_game)?);
        self.directories.borrow_mut().insert(path.to_owned(), read.clone());
        Ok(read)
    }

    /// The resource at a place, if there is one. `path` is spelled as the game does.
    pub fn resource(&self, path: &str, stream: u8, id: ResourceId) -> Result<Option<Resource>> {
        let directory = self.directory(path)?;
        let entry = directory.entries().iter().find(|entry| (entry.stream, entry.id) == (stream, id));
        entry.map(|entry| directory.read_resource(self.file(path), entry)).transpose().map_err(Error::of_the_game)
    }

    /// How many bytes the resource at a place has, unpacked. Nothing is unpacked for it.
    pub(crate) fn size(&self, path: &str, stream: u8, id: ResourceId) -> Result<Option<u64>> {
        let directory = self.directory(path)?;
        let entry = directory.entries().iter().find(|entry| (entry.stream, entry.id) == (stream, id));
        Ok(entry.map(|entry| {
            let imports = usize::from(entry.import_count) * IMPORT;
            u64::from(entry.data_size()) + imports as u64 + u64::from(entry.graphics_size())
        }))
    }

    /// The types in a bundle. They're the same in all that have them.
    pub fn types_in(&self, path: &str) -> Result<Rc<Vec<Resource>>> {
        if let Some(known) = self.types.borrow().get(path) {
            return Ok(known.clone());
        }
        let directory = self.directory(path)?;
        let types = directory.entries().iter().filter(|entry| entry.kind == ResourceType::GENESYS_TYPE);
        let read = Rc::new(directory.read_resources(self.file(path), types).map_err(Error::of_the_game)?);
        self.types.borrow_mut().insert(path.to_owned(), read.clone());
        Ok(read)
    }

    fn everywhere(&self) -> Result<&HashMap<ResourceId, Vec<(String, Entry)>>> {
        if let Some(known) = self.everywhere.get() {
            return Ok(known);
        }
        let mut found = HashMap::<_, Vec<_>>::new();
        for path in self.bundles.values() {
            for entry in self.directory(path)?.entries() {
                found.entry(entry.id).or_default().push((path.clone(), entry.clone()));
            }
        }
        Ok(self.everywhere.get_or_init(|| found))
    }

    /// Any copy that the game has of a resource, whatever bundle it's in.
    pub(crate) fn anywhere(&self, id: ResourceId) -> Result<Option<(&str, Resource)>> {
        let Some((path, entry)) = self.everywhere()?.get(&id).and_then(|places| places.first()) else {
            return Ok(None);
        };
        let read = self.directory(path)?.read_resource(self.file(path), entry);
        Ok(Some((path, read.map_err(Error::of_the_game)?)))
    }

    /// How the corners of what has this material are stored. The material is one of the file at this path, its shader can
    /// be anywhere, and that one points at what it reads.
    pub fn layout(&self, path: &str, material: ResourceId) -> Result<Layout> {
        let unknown = || Error::of_the_game(Error::new(format!("nobody knows how what has {material} is stored")));
        let path = self.spelled(path).ok_or_else(unknown)?;
        let directory = self.directory(path)?;
        let is_it = |entry: &&Entry| (entry.id, entry.kind) == (material, ResourceType::MATERIAL);
        let entry = directory.entries().iter().find(is_it).ok_or_else(unknown)?;
        let material = directory.read_resource(self.file(path), entry).map_err(Error::of_the_game)?;
        let layout = self.layout_of(&material, |_, _| vec![])?;
        layout.ok_or_else(unknown)
    }

    /// The same for a material that's there already, or that's to come. A shader is in several files, and `also` gives
    /// those with this ID that aren't there yet. `None` if they don't all want the same, if it doesn't lead to exactly one
    /// shader and that one to exactly one layout, at the places where the game looks for them, or if nobody can read that
    /// one. **Most can't be read:** 95 of the 150 that the game has are for the world, its effects and the screens, and
    /// store a corner in ways that no car knows. That's no fault of the game or of a pack.
    pub(crate) fn layout_of<'a>(
        &self,
        material: &Resource,
        also: impl Fn(ResourceId, ResourceType) -> Vec<&'a Resource>,
    ) -> Result<Option<Layout>> {
        let mut from = vec![material.clone()];
        for (kind, at) in [(ResourceType::SHADER, SHADER_AT), (ResourceType::VERTEX_DESCRIPTOR, DESCRIPTOR_AT)] {
            let mut next = Vec::new();
            for one in &from {
                let mut leads = Vec::new();
                for import in one.imports().map_err(Error::of_the_game)? {
                    let mut found = self.of_kind(import.id, kind)?;
                    found.extend(also(import.id, kind).into_iter().cloned());
                    if !found.is_empty() {
                        leads.push((import.offset, found));
                    }
                }
                match &mut leads[..] {
                    [(offset, found)] if *offset == at => next.append(found),
                    _ => return Ok(None),
                }
            }
            from = next;
        }
        let layouts = from.iter().map(|one| Layout::read(one).ok()).collect::<Option<Vec<_>>>();
        Ok(layouts.filter(|all| all.iter().all(|one| *one == all[0])).map(|mut all| all.swap_remove(0)))
    }

    /// Whether the game has a resource with this ID that's of this kind.
    pub(crate) fn has(&self, id: ResourceId, kind: ResourceType) -> Result<bool> {
        Ok(self.everywhere()?.get(&id).is_some_and(|places| places.iter().any(|(_, entry)| entry.kind == kind)))
    }

    /// The bundles that have a resource, the stream that it's in there, and what it is.
    pub(crate) fn places(&self, id: ResourceId) -> Result<impl Iterator<Item = (&str, u8, ResourceType)>> {
        let places = self.everywhere()?.get(&id).map_or(&[][..], Vec::as_slice);
        Ok(places.iter().map(|(path, entry)| (path.as_str(), entry.stream, entry.kind)))
    }

    /// Every copy that the game has of a resource, if it's of this kind.
    fn of_kind(&self, id: ResourceId, kind: ResourceType) -> Result<Vec<Resource>> {
        let places = self.everywhere()?.get(&id).map_or(&[][..], Vec::as_slice);
        let places = places.iter().filter(|(_, entry)| entry.kind == kind);
        let read = |(path, entry): &(String, Entry)| {
            self.directory(path)?.read_resource(self.file(path), entry).map_err(Error::of_the_game)
        };
        places.map(read).collect()
    }

    // ---- what's sold separately -----------------------------------------------------------------

    /// Whoever asks what's sold separately only gets the words of an error. This says whether it was one about the game,
    /// and forgets it.
    pub(crate) fn was_unreadable(&self) -> bool {
        self.unreadable.take()
    }

    fn unread(&self, error: &Error) -> String {
        self.unreadable.set(true);
        error.to_string()
    }

    fn separate(&self) -> Result<&Separate> {
        if let Some(known) = self.separate.get() {
            return Ok(known);
        }
        let missing = || Error::of_the_game(Error::new(format!("there's no list of cars in {CAR_LIST}")));
        let path = self.spelled(CAR_LIST).ok_or_else(missing)?;
        let directory = self.directory(path)?;
        let entry = directory.entries().iter().find(|entry| entry.kind == ResourceType::VEHICLE_LIST);
        let list = directory.read_resource(self.file(path), entry.ok_or_else(missing)?).map_err(Error::of_the_game)?;
        let list = VehicleList::from_bytes(list.data().map_err(Error::of_the_game)?);
        let list = list.map_err(|error| Error::of_the_game(Error::from(error).at(CAR_LIST)))?;
        Ok(self.separate.get_or_init(|| Separate::of(&list)))
    }

    /// Whether a file is one of a car that's sold separately.
    pub(crate) fn is_of_a_sold_car(&self, path: &str) -> Result<bool> {
        Ok(self.separate()?.has_file(path))
    }

    /// Whether something that a resource leads to is sold separately.
    pub(crate) fn is_sold(&self, lead: Lead) -> Result<bool, Refusal> {
        if let Some(known) = self.known.borrow().get(&lead) {
            return Ok(*known);
        }
        let is = sold::is_sold(self, lead)?;
        self.known.borrow_mut().insert(lead, is);
        Ok(is)
    }

    fn objects(&self, id: ResourceId) -> Result<Vec<Struct>> {
        let places = self.everywhere()?.get(&id).map_or(&[][..], Vec::as_slice);
        let objects = places.iter().filter(|(_, entry)| entry.kind == ResourceType::GENESYS_OBJECT);
        let read = |(path, entry): &(String, Entry)| -> Result<Struct> {
            let object = self.directory(path)?.read_resource(self.file(path), entry)?;
            let (types, _) = Types::tolerant_from(self.types_in(path)?.iter());
            Ok(types.read_unchecked(&object)?)
        };
        objects.map(read).collect()
    }
}

impl Look for Game {
    fn separate(&self) -> Result<&Separate, String> {
        self.separate().map_err(|error| self.unread(&error))
    }

    fn with_number(&self, number: u32) -> Result<Vec<ResourceId>, String> {
        if self.numbers.get().is_none() {
            let mut numbers = HashMap::<_, Vec<_>>::new();
            for id in self.everywhere().map_err(|error| self.unread(&error))?.keys() {
                if let Some(own) = id.database() {
                    numbers.entry(own.number).or_default().push(*id);
                }
            }
            self.numbers.get_or_init(|| numbers);
        }
        Ok(self.numbers.get().and_then(|numbers| numbers.get(&number)).cloned().unwrap_or_default())
    }

    fn files(&self, id: ResourceId) -> Result<Vec<String>, String> {
        let places = self.everywhere().map_err(|error| self.unread(&error))?.get(&id);
        Ok(places.into_iter().flatten().map(|(path, _)| path.clone()).collect())
    }

    fn objects(&self, id: ResourceId) -> Result<Vec<Struct>, String> {
        self.objects(id).map_err(|error| self.unread(&error))
    }
}
