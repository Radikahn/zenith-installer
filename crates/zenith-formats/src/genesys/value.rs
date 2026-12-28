//! Objects as values.

use std::sync::Arc;

use super::Type;
use super::path::{Literal, Path, Step};
use crate::{Error, NameHash, ResourceId, Result};

/// `GameChangerID`, an object's own number of the database.
const OWN_NUMBER: NameHash = NameHash(0x655D_3F5F);

/// The value of a field.
///
/// | In the game | Here |
/// |---|---|
/// | whole number, letter | `Int` |
/// | choice from a list | `Choice` |
/// | text (`CgsCore.StringBase`) | `Text` |
/// | handle to another resource | `Reference`, which may lead nowhere |
/// | struct, or object inside an object, also behind a pointer | `Struct` |
/// | pointer that leads nowhere | `Nothing` |
/// | array, also behind a pointer | `List`. The field with its length isn't shown: writing sets it |
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Int(i64),
    Float(f32),
    Bool(bool),
    Choice(Choice),
    Text(String),
    /// The ID of a resource as a mere number, which the game doesn't follow by itself.
    Id(ResourceId),
    /// Another resource. The game puts its address here when it loads the bundle.
    Reference(Option<ResourceId>),
    Struct(Struct),
    List(Vec<Value>),
    Nothing,
}

/// The value of an enumeration.
#[derive(Clone, Copy, Debug)]
pub struct Choice {
    pub value: u16,
    /// The hash of the choice's name, if the type has a choice with this value.
    pub hash: Option<NameHash>,
}

/// What counts is the value: some enumerations have two names for one.
impl PartialEq for Choice {
    fn eq(&self, other: &Self) -> bool {
        self.value == other.value
    }
}

impl Value {
    pub fn int(&self) -> Result<i64> {
        match self {
            Self::Int(value) => Ok(*value),
            _ => Err(self.is_not("a whole number")),
        }
    }

    /// A number of the game's database, such as a car's or a text's.
    pub fn number(&self) -> Result<u32> {
        self.int()?.try_into().map_err(|_| Error::mismatch("a number of the database can't be negative"))
    }

    pub fn float(&self) -> Result<f32> {
        match self {
            Self::Float(value) => Ok(*value),
            _ => Err(self.is_not("a number with a fraction")),
        }
    }

    pub fn bool(&self) -> Result<bool> {
        match self {
            Self::Bool(value) => Ok(*value),
            _ => Err(self.is_not("true or false")),
        }
    }

    pub fn text(&self) -> Result<&str> {
        match self {
            Self::Text(value) => Ok(value),
            _ => Err(self.is_not("a text")),
        }
    }

    pub fn reference(&self) -> Result<Option<ResourceId>> {
        match self {
            Self::Reference(id) => Ok(*id),
            _ => Err(self.is_not("a reference to a resource")),
        }
    }

    pub fn object(&self) -> Result<&Struct> {
        match self {
            Self::Struct(value) => Ok(value),
            // The usual mistake on the way to a field.
            Self::List(_) => Err(Error::mismatch("it's a list, not a struct. Say which element, such as [0]")),
            _ => Err(self.is_not("a struct")),
        }
    }

    pub fn object_mut(&mut self) -> Result<&mut Struct> {
        match self {
            Self::Struct(value) => Ok(value),
            _ => Err(self.is_not("a struct")),
        }
    }

    pub fn list(&self) -> Result<&Vec<Value>> {
        match self {
            Self::List(values) => Ok(values),
            _ => Err(self.is_not("a list")),
        }
    }

    pub fn list_mut(&mut self) -> Result<&mut Vec<Value>> {
        match self {
            Self::List(values) => Ok(values),
            _ => Err(self.is_not("a list")),
        }
    }

    /// What sort of value it is, for messages.
    pub(super) fn sort(&self) -> &'static str {
        match self {
            Self::Int(_) => "a whole number",
            Self::Float(_) => "a number with a fraction",
            Self::Bool(_) => "true or false",
            Self::Choice(_) => "a choice",
            Self::Text(_) => "a text",
            Self::Id(_) => "an ID",
            Self::Reference(_) => "a reference to a resource",
            Self::Struct(_) => "a struct",
            Self::List(_) => "a list",
            Self::Nothing => "nothing",
        }
    }

    fn is_not(&self, wanted: &str) -> Error {
        Error::mismatch(format!("it's {}, not {wanted}", self.sort()))
    }
}

impl From<i64> for Value {
    fn from(value: i64) -> Self {
        Self::Int(value)
    }
}

impl From<u32> for Value {
    fn from(value: u32) -> Self {
        Self::Int(value.into())
    }
}

impl From<f32> for Value {
    fn from(value: f32) -> Self {
        Self::Float(value)
    }
}

impl From<bool> for Value {
    fn from(value: bool) -> Self {
        Self::Bool(value)
    }
}

impl From<&str> for Value {
    fn from(value: &str) -> Self {
        Self::Text(value.to_owned())
    }
}

/// A reference to this resource.
impl From<ResourceId> for Value {
    fn from(value: ResourceId) -> Self {
        Self::Reference(Some(value))
    }
}

impl From<Struct> for Value {
    fn from(value: Struct) -> Self {
        Self::Struct(value)
    }
}

impl From<Vec<Value>> for Value {
    fn from(value: Vec<Value>) -> Self {
        Self::List(value)
    }
}

/// A struct or an object, with its type and the value of every field.
///
/// Fields are found by their name or its hash. The files only have the hash, so every name works,
/// known to us or not, and it's an error if the type has no such field. To get at something
/// deeper, or at an element of a list, use a [`Path`].
///
/// A clone is independent, with everything in it.
#[derive(Clone, Debug)]
pub struct Struct {
    pub(super) ty: Arc<Type>,
    /// One for each of the type's visible fields.
    pub(super) values: Vec<Value>,
}

/// The same type and the same values (and instance ID for GeneSys 1).
impl PartialEq for Struct {
    fn eq(&self, other: &Self) -> bool {
        let same_v1 = true;
        self.ty.id() == other.ty.id() && self.values == other.values && same_v1
    }
}

impl Struct {
    pub fn ty(&self) -> &Arc<Type> {
        &self.ty
    }

    /// Every field with its value, in the order of the file.
    pub fn fields(&self) -> impl ExactSizeIterator<Item = (&super::Field, &Value)> {
        self.ty.visible_fields().zip(&self.values)
    }

    pub fn field(&self, name: impl Into<NameHash>) -> Result<&Value> {
        let hash = name.into();
        self.find_field(hash).ok_or_else(|| self.no_field(hash))
    }

    /// Like [`field`](Self::field), but it's no error if there is no such field. For searches.
    pub fn find_field(&self, hash: NameHash) -> Option<&Value> {
        self.ty.slot(hash).map(|slot| &self.values[slot])
    }

    pub fn field_mut(&mut self, name: impl Into<NameHash>) -> Result<&mut Value> {
        let hash = name.into();
        match self.ty.slot(hash) {
            Some(slot) => Ok(&mut self.values[slot]),
            None => Err(self.no_field(hash)),
        }
    }

    /// Puts another value into a field. Whether it fits the field's type is checked when the
    /// object is written.
    pub fn set_field(&mut self, name: impl Into<NameHash>, value: impl Into<Value>) -> Result<()> {
        *self.field_mut(name)? = value.into();
        Ok(())
    }

    fn no_field(&self, hash: NameHash) -> Error {
        let name = crate::Names::shipped().portable(hash);
        match self.ty.field(hash) {
            Some(_) => Error::mismatch(format!("{name} of {} is the length of a list, and follows from it", self.ty)),
            None => Error::missing(format!("{} has no field {name}", self.ty)),
        }
    }

    // ---- paths ----------------------------------------------------------------------------

    /// The value at the end of a path.
    pub fn get(&self, path: &Path) -> Result<&Value> {
        let mut steps = path.steps().iter();
        let mut value = match steps.next() {
            Some(Step::Field(name)) => self.field(name.hash()).map_err(|error| error.at(path.up_to(1)))?,
            _ => return Err(Error::invalid("a path into an object starts with the name of a field")),
        };
        for (n, step) in steps.enumerate() {
            value = value.step(step).map_err(|error| error.at(path.up_to(n + 2)))?;
        }
        Ok(value)
    }

    pub fn get_mut(&mut self, path: &Path) -> Result<&mut Value> {
        let mut steps = path.steps().iter();
        let mut value = match steps.next() {
            Some(Step::Field(name)) => self.field_mut(name.hash()).map_err(|error| error.at(path.up_to(1)))?,
            _ => return Err(Error::invalid("a path into an object starts with the name of a field")),
        };
        for (n, step) in steps.enumerate() {
            value = value.step_mut(step).map_err(|error| error.at(path.up_to(n + 2)))?;
        }
        Ok(value)
    }

    /// Puts another value at the end of a path, and gives back the old one.
    pub fn set(&mut self, path: &Path, value: impl Into<Value>) -> Result<Value> {
        Ok(std::mem::replace(self.get_mut(path)?, value.into()))
    }

    /// Makes a list longer. A path to an element puts the value before that one, and a path to
    /// the list itself puts it at the end.
    pub fn insert(&mut self, path: &Path, value: impl Into<Value>) -> Result<()> {
        let (list, at) = self.list_and_place(path)?;
        let at = at.unwrap_or(list.len());
        list.insert(at, value.into());
        Ok(())
    }

    /// Takes the element at the end of a path out of its list, and gives it back.
    pub fn remove(&mut self, path: &Path) -> Result<Value> {
        let (list, at) = self.list_and_place(path)?;
        match at {
            Some(at) if at < list.len() => Ok(list.remove(at)),
            Some(at) => Err(no_element(at, list.len()).at(path)),
            None => Err(Error::invalid("the path has to end with an element of a list, such as [0]").at(path)),
        }
    }

    /// Every struct in here that fits, this one included, and the path to it. The path to this one
    /// has no steps.
    pub fn find_all(&self, fits: &impl Fn(&Struct) -> bool) -> Vec<(Path, &Struct)> {
        // From the inside to the outside, so that only those that are found need a path.
        type Steps<'a> = (Vec<Step>, &'a Struct);
        fn inside<'a>(value: &'a Struct, fits: &impl Fn(&Struct) -> bool, found: &mut Vec<Steps<'a>>) {
            if fits(value) {
                found.push((Vec::new(), value));
            }
            let step = |found: &mut Vec<Steps>, before: usize, step: &dyn Fn() -> Step| {
                found[before..].iter_mut().for_each(|(steps, _)| steps.push(step()));
            };
            for (field, value) in value.fields() {
                let before = found.len();
                match value {
                    Value::Struct(value) => inside(value, fits, found),
                    Value::List(values) => {
                        for (at, value) in values.iter().enumerate() {
                            let before = found.len();
                            if let Value::Struct(value) = value {
                                inside(value, fits, found);
                                step(found, before, &|| Step::Index(at));
                            }
                        }
                    }
                    _ => {}
                }
                step(found, before, &|| Step::Field(field.hash.into()));
            }
        }
        let mut found = Vec::new();
        inside(self, fits, &mut found);
        found.into_iter().map(|(steps, value)| (Path::new(steps.into_iter().rev()), value)).collect()
    }

    /// The same path, with elements of lists by their own number of the database where they have
    /// one: `Item[GameChangerID=955082]` for `Item[0]`. That still means the same element after
    /// something else was put before it, so it's what to keep in a file.
    pub fn stable_path(&self, path: &Path) -> Path {
        let mut result = Path::default();
        for (n, step) in path.steps().iter().enumerate() {
            let own = |at: usize| {
                let list = self.get(&path.up_to(n)).ok()?.list().ok()?;
                let number = list.get(at)?.object().ok()?.find_field(OWN_NUMBER)?;
                let by_number = Step::Where { field: Some(OWN_NUMBER.into()), value: Literal::of(number)? };
                // Only if no other has the same.
                place_in(list, &by_number).is_ok().then_some(by_number)
            };
            result = result.with(match step {
                Step::Index(at) => own(*at).unwrap_or_else(|| step.clone()),
                _ => step.clone(),
            });
        }
        result
    }

    /// The list of a path, and the place in it if the path ends with an element. The place
    /// behind the last element counts too when it's given as a number.
    fn list_and_place(&mut self, path: &Path) -> Result<(&mut Vec<Value>, Option<usize>)> {
        let last = path.steps().last().filter(|step| !matches!(step, Step::Field(_)));
        let Some(last) = last else {
            return Ok((self.get_mut(path)?.list_mut().map_err(|error| error.at(path))?, None));
        };
        let parent = path.up_to(path.steps().len() - 1);
        let list = self.get_mut(&parent)?.list_mut().map_err(|error| error.at(&parent))?;
        let at = match last {
            Step::Index(at) if *at <= list.len() => *at,
            step => place_in(list, step).map_err(|error| error.at(path))?,
        };
        Ok((list, Some(at)))
    }
}

impl Value {
    fn step(&self, step: &Step) -> Result<&Value> {
        match step {
            Step::Field(name) => self.object()?.field(name.hash()),
            _ => {
                let list = self.list()?;
                Ok(&list[place_in(list, step)?])
            }
        }
    }

    fn step_mut(&mut self, step: &Step) -> Result<&mut Value> {
        match step {
            Step::Field(name) => self.object_mut()?.field_mut(name.hash()),
            _ => {
                let list = self.list_mut()?;
                let at = place_in(list, step)?;
                Ok(&mut list[at])
            }
        }
    }
}

fn no_element(at: usize, length: usize) -> Error {
    Error::missing(format!("there is no element {at}, because the list has {length}"))
}

/// Where in a list the element is that a step means.
fn place_in(list: &[Value], step: &Step) -> Result<usize> {
    let (name, wanted) = match step {
        Step::Index(at) if *at < list.len() => return Ok(*at),
        Step::Index(at) => return Err(no_element(*at, list.len())),
        Step::Field(_) => return Err(Error::mismatch("it's a list. Say which element, such as [0]")),
        Step::Where { field, value } => (field, value),
    };
    let fits = |value: &Value| match name {
        None => wanted.fits(value),
        // Elements of other types, without this field, just aren't meant.
        Some(name) => match value {
            Value::Struct(each) => each.find_field(name.hash()).is_some_and(|value| wanted.fits(value)),
            _ => false,
        },
    };
    let mut found = (0..list.len()).filter(|at| fits(&list[*at]));
    match (found.next(), found.next()) {
        (Some(at), None) => Ok(at),
        (None, _) => Err(Error::missing(format!("none of the {} elements fits", list.len()))),
        (Some(one), Some(other)) => Err(Error::invalid(format!(
            "more than one element fits: [{one}] and [{other}]{}. Say which, by its number or another field",
            if found.next().is_some() { ", and more" } else { "" }
        ))),
    }
}
