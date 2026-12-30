//! Which of the game's models a pack gives a material that reads their corners in another way.
//!
//! Nothing here refuses a pack. Form 1 never asked, and stays as it is. But whoever makes a pack can be told, and take
//! another material.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};

use zenith_formats::{Resource, ResourceId, ResourceType as Kind};

use crate::form::{Change, Made};
use crate::{Error, Fit, Layout, Result};

/// A model, and what it gets.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OtherCorners {
    pub file: String,
    pub model: ResourceId,
    pub material: ResourceId,
}

impl Fit<'_> {
    /// Every model of the game's that gets a material with a shader for other corners than the ones that it has. What
    /// has a material whose shader nobody finds isn't among them.
    pub fn other_corners(&self) -> Result<Vec<OtherCorners>> {
        let look = Look { fit: self, known: RefCell::default() };
        let mut found = Vec::new();
        for change in &self.pack.list().files {
            found.extend(look.at(change)?);
        }
        Ok(found)
    }
}

struct Look<'a> {
    fit: &'a Fit<'a>,
    /// By the file, the material and whether it's the one after the pack.
    known: RefCell<HashMap<(String, ResourceId, bool), Option<Layout>>>,
}

impl Look<'_> {
    fn at(&self, change: &Change) -> Result<Vec<OtherCorners>> {
        let new: BTreeMap<_, _> = change.put.iter().map(|put| ((put.stream, put.id), put.made)).collect();
        let is_new =
            |id| new.iter().any(|((_, one), made)| *one == id && self.fit.made[*made].kind() == Kind::MATERIAL);
        // The model, where it was, and what it was.
        let mut models = Vec::new();
        for ((_, id), made) in &new {
            let model = &self.fit.made[*made];
            if model.kind() == Kind::RENDERABLE
                && let Some((file, old)) = self.made_from(&self.fit.pack.list().made[*made], model)?
            {
                models.push((*id, model.clone(), file, old));
            }
        }
        let name = self.fit.name(change);
        // Those that stay as they are, with another material under the same number.
        if change.new.is_none() && change.put.iter().any(|put| is_new(put.id)) {
            for entry in self.fit.game.directory(name)?.entries() {
                let place = (entry.stream, entry.id);
                if entry.kind == Kind::RENDERABLE
                    && !new.contains_key(&place)
                    && let Some(model) = self.fit.game.resource(name, entry.stream, entry.id)?
                {
                    models.push((entry.id, model.clone(), name.to_owned(), model));
                }
            }
        }
        let mut found = Vec::new();
        for (id, model, file, old) in models {
            for (import, was) in model.imports()?.iter().zip(old.imports()?) {
                if import.id == was.id && !is_new(import.id) {
                    continue;
                }
                let before = self.layout(&file, was.id, None)?;
                let after = self.layout(name, import.id, Some(change))?;
                if before.is_some() && after.is_some() && before != after {
                    found.push(OtherCorners { file: name.to_owned(), model: id, material: import.id });
                    break;
                }
            }
        }
        Ok(found)
    }

    /// Which of the game's models it is, if it's one of them in all but its materials.
    fn made_from(&self, made: &Made, model: &Resource) -> Result<Option<(String, Resource)>> {
        if let Made::Moved { .. } | Made::Model { .. } = made {
            return Ok(None);
        }
        for of in made.sources() {
            let original = &self.fit.pack.list().originals[of];
            let file = self.fit.game.spelled(&original.file).unwrap_or(&original.file);
            let there = self.fit.game.resource(file, original.stream, original.id)?;
            if let Some(there) = there.filter(|there| there.kind() == Kind::RENDERABLE)
                && there.data()? == model.data()?
            {
                return Ok(Some((file.to_owned(), there)));
            }
        }
        Ok(None)
    }

    /// How the corners are read of what has this material in this file: in the unchanged game, or after the pack.
    fn layout(&self, file: &str, material: ResourceId, after: Option<&Change>) -> Result<Option<Layout>> {
        let key = (file.to_owned(), material, after.is_some());
        if let Some(known) = self.known.borrow().get(&key) {
            return Ok(known.clone());
        }
        let ours = |change: &Change, id: ResourceId, kind: Kind| -> Vec<&Resource> {
            let puts = change.put.iter().filter(|put| put.id == id);
            puts.map(|put| &self.fit.made[put.made]).filter(|new| new.kind() == kind).collect()
        };
        let new = after.and_then(|change| ours(change, material, Kind::MATERIAL).first().copied().cloned());
        let material = match new {
            Some(new) => Some(new),
            None => self.of_the_game(file, material)?,
        };
        let layout = match &material {
            Some(material) => self.fit.game.layout_of(material, |id, kind| {
                let files = after.iter().flat_map(|_| &self.fit.pack.list().files);
                files.flat_map(|change| ours(change, id, kind)).collect()
            })?,
            None => None,
        };
        self.known.borrow_mut().insert(key, layout.clone());
        Ok(layout)
    }

    /// The material that the game has in this file, or anywhere if it isn't in there.
    fn of_the_game(&self, file: &str, id: ResourceId) -> Result<Option<Resource>> {
        if let Some(file) = self.fit.game.spelled(file) {
            let directory = self.fit.game.directory(file)?;
            if let Some(entry) = directory.entries().iter().find(|one| (one.id, one.kind) == (id, Kind::MATERIAL)) {
                let read = directory.read_resource(self.fit.game.file(file), entry);
                return read.map(Some).map_err(|error| Error::from(error).at(file));
            }
        }
        let there = self.fit.game.anywhere(id)?.map(|(_, there)| there);
        Ok(there.filter(|there| there.kind() == Kind::MATERIAL))
    }
}
