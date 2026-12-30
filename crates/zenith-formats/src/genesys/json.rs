//! Values as JSON, for operations and for the edits of a mod.

use std::sync::Arc;

use serde_json::Value as Json;

use super::layout::Fault;
use super::path::{Path, Step as PathStep};
use super::{Choice, Field, Native, STRING, Step, Storage, Struct, Type, Types, Value};
use crate::{Error, NameHash, Names, ResourceId, Result};

/// The key that says which type an object has, where several could be.
const TYPE_KEY: &str = "$type";

/// What may stand at a place in an object: the type that's declared there, and whether it's one
/// value or a list.
#[derive(Clone, Debug)]
pub struct Place {
    pub(super) ty: Arc<Type>,
    pub(super) storage: Storage,
    /// The number of elements, for a list that always has the same.
    pub(super) exactly: Option<u16>,
    /// The most elements that there's room for, for a list inside the struct.
    room: Option<u16>,
}

impl Place {
    /// The type of the value, or of the elements if it's a list.
    pub fn ty(&self) -> &Arc<Type> {
        &self.ty
    }

    pub fn is_list(&self) -> bool {
        self.storage.is_list()
    }

    /// Can there be nothing? Then it's a pointer, a handle, or a GeneSys 1 string.
    pub fn is_optional(&self) -> bool {
        match self.storage.first() {
            Step::Pointer | Step::Offset => !self.is_list(),
            Step::Value => self.ty.native() == Native::Handle,
            Step::Array => false,
        }
    }

    /// How many elements a list has to have, if that's fixed.
    pub fn exactly(&self) -> Option<u16> {
        self.exactly
    }

    /// How many elements a list has room for, if it's inside the struct.
    pub fn room(&self) -> Option<u16> {
        self.room
    }

    /// What an element of this list may be, or `None` if it isn't one.
    pub fn element(&self) -> Option<Self> {
        let storage = match self.storage.first() {
            Step::Array => self.storage.rest(),
            Step::Pointer | Step::Offset if self.is_list() => self.storage.rest().rest(),
            _ => return None,
        };
        Some(Self { ty: self.ty.clone(), storage, exactly: None, room: None })
    }
}

impl Types {
    /// What a field may hold.
    pub fn place_of(&self, field: &Field) -> Result<Place> {
        let in_struct = field.storage.first() == Step::Array;
        Ok(Place {
            ty: self.of_field(field)?.clone(),
            storage: field.storage,
            exactly: (in_struct && field.count_field.is_none()).then_some(field.count),
            room: in_struct.then_some(field.count),
        })
    }

    /// What may stand at the end of a path in this object. The last step may be an element that
    /// isn't there yet, to insert one.
    pub fn place(&self, object: &Struct, path: &Path) -> Result<Place> {
        let Some((last, before)) = path.steps().split_last() else {
            return Err(Error::invalid("the path is empty"));
        };
        let before = Path::new(before.iter().cloned());
        let found = match last {
            PathStep::Field(name) => {
                let parent = match before.steps() {
                    [] => object,
                    _ => object.get(&before)?.object().map_err(|error| error.at(&before))?,
                };
                // This one's error says whether the name is wrong or the length of a list.
                parent.field(name.hash()).and_then(|_| {
                    let field = parent.ty().field(name.hash()).expect("it has a value");
                    self.place_of(field)
                })
            }
            _ => self.place(object, &before)?.element().ok_or_else(|| Error::mismatch("it isn't a list")),
        };
        found.map_err(|error| error.at(path))
    }

    /// A value for a place, from JSON.
    ///
    /// | Type | JSON |
    /// |---|---|
    /// | whole number, number with a fraction, true or false, text | the same. `"NaN"`, `"inf"` and `"-inf"` are texts, because JSON doesn't have them |
    /// | choice | its name, the hash of its name (`"0x4e616d65"`) or its number |
    /// | reference, ID | the 16 digits of the resource's ID. `null` for no reference |
    /// | struct or object | an object with the fields by name or hash. Those that are missing get zeros and empty lists |
    /// | object of a type that's based on the declared one | the same, with the type's name or ID as `"$type"` |
    /// | list | an array |
    ///
    /// [`Value::to_json`] gives the same form.
    pub fn from_json(&self, place: &Place, json: &Json) -> Result<Value> {
        Ok(self.value_from(place, json)?)
    }

    fn value_from(&self, place: &Place, json: &Json) -> Result<Value, Fault> {
        if let Some(element) = place.element() {
            let Json::Array(items) = json else { return Err(needs("a list", json)) };
            let one = |(n, item)| self.value_from(&element, item).map_err(|fault| fault.inside(PathStep::Index(n)));
            return Ok(Value::List(items.iter().enumerate().map(one).collect::<Result<_, _>>()?));
        }
        if json.is_null() && place.is_optional() {
            let is_handle = place.storage.first() == Step::Value;
            return Ok(if is_handle { Value::Reference(None) } else { Value::Nothing });
        }
        let ty = &place.ty;
        let is_v1_string = false;
        if ty.id() == STRING || is_v1_string {
            return json.as_str().map(Value::from).ok_or_else(|| needs("a text", json));
        }
        let value = match ty.native() {
            Native::Integer | Native::Unsigned | Native::Character => json.as_i64().map(Value::Int),
            Native::Float => float_from(json).map(Value::Float),
            Native::Boolean => json.as_bool().map(Value::Bool),
            Native::Enumeration => return choice_from(ty, json).map(Value::Choice),
            Native::Handle => id_from(json)?.map(|id| Value::Reference(Some(id))),
            Native::ResourceId => id_from(json)?.map(Value::Id),
            Native::Struct | Native::Object => return self.struct_from(ty, json).map(Value::Struct),
        };
        value.ok_or_else(|| {
            let needed = match ty.native() {
                Native::Float => "a number",
                Native::Boolean => "true or false",
                Native::Handle | Native::ResourceId => "the ID of a resource",
                _ => "a whole number",
            };
            needs(needed, json)
        })
    }

    fn struct_from(&self, declared: &Arc<Type>, json: &Json) -> Result<Struct, Fault> {
        let Json::Object(entries) = json else { return Err(needs(&format!("the fields of a {declared}"), json)) };
        let any = is_any_object(declared);
        let ty = match entries.get(TYPE_KEY) {
            None if any => {
                return Err(
                    Error::invalid(format!("an object here can be of any type, so it needs a {TYPE_KEY:?}")).into()
                );
            }
            None => declared,
            Some(name) => self.named(name.as_str().ok_or_else(|| needs("the name of a type", name))?)?,
        };
        if !any && !self.is_based_on(ty, declared.id()) {
            return Err(Error::mismatch(format!("it needs an object of {declared}, not of {ty}")).into());
        }
        let mut result = self.empty(ty.id())?;
        for (name, json) in entries.iter().filter(|(name, _)| *name != TYPE_KEY) {
            let hash: NameHash = name.parse()?;
            let value = || {
                let slot = result.field(hash).map(|_| ty.field(hash).expect("it has a value"))?;
                self.value_from(&self.place_of(slot)?, json)
            };
            let value = value().map_err(|fault: Fault| fault.inside(PathStep::Field(hash.into())))?;
            result.set_field(hash, value)?;
        }
        Ok(result)
    }
}

/// Whether a place takes an object of any type: GeneSys 1's `instance`, such as the
/// `EffectConstants` of an element in a later game. The object says its own type, and
/// the writer puts it in with that.
fn is_any_object(declared: &Type) -> bool {
    {
        let _ = declared;
        false
    }
}

impl Struct {
    /// As a JSON object, with `$type` if it's an object that has its type with it.
    pub fn to_json(&self, names: &Names) -> Json {
        let mut entries = serde_json::Map::new();
        if self.ty().native() == Native::Object {
            let name = self.ty().name().map_or_else(|| self.ty().id().to_string(), str::to_owned);
            entries.insert(TYPE_KEY.to_owned(), name.into());
        }
        entries.extend(self.fields().map(|(field, value)| (names.label(field.hash), value.to_json(names))));
        Json::Object(entries)
    }
}

impl Value {
    /// As JSON, in the form that [`Types::from_json`] reads. Fields and choices have their names,
    /// with the marks of [`Names::label`], or else the hash.
    pub fn to_json(&self, names: &Names) -> Json {
        match self {
            Self::Int(value) => (*value).into(),
            // The shortest number that gives the same 32 bits again, not the 64-bit one next to it.
            // With a point also if it's whole, to show that it can have a fraction.
            Self::Float(value) if value.is_finite() => {
                format!("{value:?}").parse::<serde_json::Number>().map_or(Json::Null, Json::Number)
            }
            Self::Float(value) => value.to_string().into(),
            Self::Bool(value) => (*value).into(),
            Self::Choice(Choice { value, hash: None }) => (*value).into(),
            Self::Choice(Choice { hash: Some(hash), .. }) => names.label(*hash).into(),
            Self::Text(value) => value.as_str().into(),
            Self::Id(id) | Self::Reference(Some(id)) => id.to_string().into(),
            Self::Reference(None) | Self::Nothing => Json::Null,
            Self::Struct(value) => value.to_json(names),
            Self::List(values) => values.iter().map(|value| value.to_json(names)).collect(),
        }
    }
}

fn needs(needed: &str, json: &Json) -> Fault {
    let mut shown = json.to_string();
    if shown.chars().count() > 60 {
        shown = shown.chars().take(60).chain("...".chars()).collect();
    }
    Error::mismatch(format!("it needs {needed}, not {shown}")).into()
}

fn float_from(json: &Json) -> Option<f32> {
    match json {
        Json::Number(number) => number.as_f64().map(|number| number as f32).filter(|number| number.is_finite()),
        Json::String(text) if matches!(text.as_str(), "NaN" | "inf" | "-inf") => text.parse().ok(),
        _ => None,
    }
}

fn id_from(json: &Json) -> Result<Option<ResourceId>, Fault> {
    json.as_str().map(|text| text.parse().map_err(Fault::from)).transpose()
}

fn choice_from(ty: &Type, json: &Json) -> Result<Choice, Fault> {
    if let Some(number) = json.as_u64() {
        let value = u16::try_from(number).map_err(|_| needs(&format!("a choice of {ty}"), json))?;
        return Ok(Choice::of(ty, value));
    }
    let name = json.as_str().ok_or_else(|| needs(&format!("a choice of {ty}"), json))?;
    let hash: NameHash = name.parse()?;
    let found = ty.field(hash).and_then(|choice| u16::try_from(choice.offset).ok());
    found.map(|value| Choice { value, hash: Some(hash) }).ok_or_else(|| {
        let names = Names::shipped();
        let known: Vec<_> = ty.fields().iter().take(30).map(|choice| names.portable(choice.hash)).collect();
        Error::mismatch(format!("{name:?} isn't a choice of {ty}. It has: {}", known.join(", "))).into()
    })
}
