//! GeneSys, the game's own database of objects: physics, handling, races, unlocks, lights, menus.
//!
//! An object (`GenesysObject`) is a struct of the game as it lies in memory. Its type
//! (`GenesysType`) says which fields there are and where. Here an object is a tree of values.
//!
//! | What | Where |
//! |---|---|
//! | The types of a bundle, which read and write its objects | [`Types`] |
//! | One object, or a struct inside one | [`Struct`] |
//! | The value of a field | [`Value`] |
//! | The way to a value deep inside, as text | [`Path`] |
//! | What a type allows at a place, and values from JSON | [`Place`] |
//!
//! ```no_run
//! use zenith_formats::genesys::{Path, Types};
//! use zenith_formats::{Bundle, DatabaseId, ResourceId};
//!
//! # fn main() -> zenith_formats::Result<()> {
//! let mut gameplay = Bundle::read("GAMELOGIC/GAMEPLAY.BNDL")?;
//! let types = Types::of(&gameplay)?;
//! let id = ResourceId::from(DatabaseId::new(955083));
//! let mut spots = types.read(gameplay.require(id)?)?;
//!
//! // Another jack spot like the first one, for a car of ours.
//! let mut spot = spots.field("Item")?.list()?[0].clone();
//! spot.object_mut()?.set_field("VehicleId", 9_000_100u32)?;
//! let list: Path = "Item".parse()?;
//! spots.insert(&list, spot)?;
//!
//! types.write(&spots, gameplay.get_mut(id).unwrap())?;
//! # Ok(())
//! # }
//! ```
//!
//! **Writing lays the whole object out again,** by the same rules as the game's own tools. Lengths
//! of lists, pointers and imports follow from the values. So an object that didn't change comes
//! out byte for byte the same, and [`Types::read`] checks that.
//!
//! **An object is read with the types in its own bundle,** because other versions of the game have
//! other layouts. Every bundle of the game has all types that its objects need. When you copy an
//! object to another bundle, copy its types too ([`Types::needed_by`]).

mod json;
mod layout;
mod path;
mod types;
mod value;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

pub use json::Place;
pub use path::{FieldName, Literal, Path, Step as PathStep};
pub use types::{Field, Native, Step, Storage, Type};
pub use value::{Choice, Struct, Value};

use crate::{Bundle, Error, Main, NameHash, Resource, ResourceId, ResourceType, Result, Warning};

/// `Genesys.Object`, which every object is based on: the 12 bytes at its start.
pub const OBJECT: ResourceId = ResourceId(0x2EDB_25E7);
/// `CgsCore.StringBase`, a text.
pub const STRING: ResourceId = ResourceId(0x4040_4301);
/// `CgsCore.UniqueId`, a number of the game's database: a car, a text, a place in the world.
pub const UNIQUE_ID: ResourceId = ResourceId(0xB922_85F2);

/// The types of a bundle, with which its objects can be read and written.
#[derive(Clone, Debug, Default)]
pub struct Types(BTreeMap<ResourceId, Arc<Type>>);

impl Types {
    /// All GeneSys 2 types (`0x14`) in a Most Wanted bundle. It's an error if one of them
    /// couldn't be written back the same, or if the bundle holds GeneSys 1 definitions (`0x12`).
    pub fn of(bundle: &Bundle) -> Result<Self> {
        if bundle.of_type(ResourceType(0x12)).next().is_some() {
            return Err(refused_v1_definitions());
        }
        bundle.of_type(ResourceType::GENESYS_TYPE).map(Type::read).collect()
    }

    /// All GeneSys 2 types (`0x14`) in a Most Wanted bundle that can be understood, and what's
    /// wrong with the others.
    pub fn tolerant_of(bundle: &Bundle) -> (Self, Vec<Warning>) {
        let (types, mut warnings) = Self::tolerant_from(bundle.of_type(ResourceType::GENESYS_TYPE));
        if bundle.of_type(ResourceType(0x12)).next().is_some() {
            warnings.push(Warning::new(refused_v1_definitions().message()));
        }
        (types, warnings)
    }

    /// Like [`tolerant_of`](Self::tolerant_of), from GeneSys 2 (`0x14`) resources alone.
    pub fn tolerant_from<'a>(resources: impl IntoIterator<Item = &'a Resource>) -> (Self, Vec<Warning>) {
        let (mut types, mut warnings) = (Self::default(), Vec::new());
        for resource in resources {
            match Type::read_tolerant(resource) {
                Ok((found, more)) => {
                    types.insert(found);
                    warnings.extend(more);
                }
                Err(error) => warnings.push(Warning::new(error.message()).in_resource(resource.id())),
            }
        }
        (types, warnings)
    }

    /// Adds a type, or puts it in the place of the one with its ID.
    pub fn insert(&mut self, new: Type) {
        self.0.insert(new.id(), Arc::new(new));
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Every type, by ID.
    pub fn iter(&self) -> impl ExactSizeIterator<Item = &Arc<Type>> {
        self.0.values()
    }

    pub fn get(&self, id: ResourceId) -> Option<&Arc<Type>> {
        self.0.get(&id)
    }

    /// The type with this name, such as `Genesys.Gen.GameUnlock`, or with this ID as text.
    pub fn named(&self, name: &str) -> Result<&Arc<Type>> {
        let by_id = name.parse().ok().and_then(|id| self.get(id));
        by_id
            .or_else(|| self.iter().find(|each| each.name() == Some(name)))
            .ok_or_else(|| Error::missing(format!("the bundle has no type {name}")))
    }

    fn require(&self, id: ResourceId) -> Result<&Arc<Type>> {
        self.get(id).ok_or_else(|| Error::missing(format!("the type {id} isn't in this bundle")))
    }

    /// Is a type the same as another, or based on it, directly or not?
    pub fn is_based_on(&self, one: &Type, other: ResourceId) -> bool {
        // A bundle has fewer types than this, so it only ends a circle.
        let mut left = self.len() + 1;
        let mut each = Some(one);
        while let Some(current) = each.filter(|_| left > 0) {
            if current.id() == other {
                return true;
            }
            left -= 1;
            each = current.base().and_then(|base| self.get(base)).map(Arc::as_ref);
        }
        false
    }

    /// This type and all others that a bundle needs to have an object of it: those of its fields,
    /// and what they're based on. An object can have further ones, of types based on these.
    pub fn needed_by(&self, id: ResourceId) -> Result<Vec<&Arc<Type>>> {
        let (mut needed, mut open) = (BTreeSet::new(), vec![id]);
        while let Some(id) = open.pop() {
            if needed.insert(id) {
                let found = self.require(id)?;
                open.extend(found.fields().iter().filter_map(|field| field.type_id).chain(found.base()));
            }
        }
        needed.into_iter().map(|id| self.require(id)).collect()
    }

    // ---- objects --------------------------------------------------------------------------

    /// Reads a GeneSys 2 object (`0x15`), if [`write`](Self::write) would give the same bytes
    /// again. Better to stop here than to lose something silently that we don't know about.
    pub fn read(&self, resource: &Resource) -> Result<Struct> {
        strict_object(resource, self.read_tolerant(resource)?)
    }

    /// Reads a GeneSys 2 object (`0x15`) that another tool may have written, and says if it's laid
    /// out in another way than the game's own.
    pub fn read_tolerant(&self, resource: &Resource) -> Result<(Struct, Vec<Warning>)> {
        let value = self.read_unchecked(resource)?;
        self.check_round_trip(resource, value)
    }

    fn check_round_trip(&self, resource: &Resource, value: Struct) -> Result<(Struct, Vec<Warning>)> {
        let main = self.to_main(&value).map_err(|error| error.in_resource(resource.id()))?;
        let same = main.data == *resource.data()? && main.imports == resource.imports()?;
        let warning = || Warning::new("it's laid out in another way").in_resource(resource.id());
        Ok((value, if same { Vec::new() } else { vec![warning()] }))
    }

    /// Reads a GeneSys 2 object (`0x15`) without a look at whether it would be written the same.
    /// Twice as fast, for searches. Don't write what comes out of this.
    pub fn read_unchecked(&self, resource: &Resource) -> Result<Struct> {
        match resource.kind() {
            ResourceType::GENESYS_OBJECT => layout::read(self, resource.data()?, resource.imports()?)
                .map_err(|error| error.in_resource(resource.id())),
            ResourceType(0x13) => Err(refused_v1_instance().in_resource(resource.id())),
            kind => {
                let message = format!("it's a {kind}, not a GenesysObject");
                Err(Error::mismatch(message).in_resource(resource.id()))
            }
        }
    }

    /// Puts an object into a resource: the one it came from, or a new one.
    pub fn write(&self, value: &Struct, resource: &mut Resource) -> Result<()> {
        let main = self.to_main(value).map_err(|error| error.in_resource(resource.id()))?;
        resource.set_main(main.data, main.imports);
        Ok(())
    }

    /// Lays an object out, as the data and the imports of a resource.
    ///
    /// This is where values are checked: whether each fits its field, whether a list isn't too
    /// long. The error says where the problem is.
    pub fn to_main(&self, value: &Struct) -> Result<Main> {
        layout::write(self, value)
    }

    /// An object or struct with nothing in it: zeros, empty lists and texts, no references.
    pub fn empty(&self, id: ResourceId) -> Result<Struct> {
        let ty = self.require(id)?;
        self.empty_struct(ty, 0)
    }

    fn empty_struct(&self, ty: &Arc<Type>, depth: usize) -> Result<Struct> {
        if depth > layout::DEEPEST {
            return Err(Error::damaged(format!("{ty} contains itself")));
        }
        let values = ty.visible_fields().map(|field| {
            let place = self.place_of(field)?;
            self.empty_value(&place, depth)
        });
        Ok(Struct { ty: ty.clone(), values: values.collect::<Result<_>>()? })
    }

    fn empty_value(&self, place: &Place, depth: usize) -> Result<Value> {
        Ok(match place.storage.first() {
            Step::Pointer | Step::Offset if place.storage.is_list() => Value::List(Vec::new()),
            Step::Pointer | Step::Offset => Value::Nothing,
            Step::Array => {
                let one = |_| self.empty_value(&place.element().expect("it's a list"), depth);
                Value::List((0..place.exactly.unwrap_or(0)).map(one).collect::<Result<_>>()?)
            }
            Step::Value if place.ty.id() == STRING => Value::Text(String::new()),
            Step::Value => match place.ty.native() {
                Native::Integer | Native::Unsigned | Native::Character => Value::Int(0),
                Native::Float => Value::Float(0.0),
                Native::Boolean => Value::Bool(false),
                Native::Enumeration => Value::Choice(Choice::of(&place.ty, 0)),
                Native::Struct | Native::Object => Value::Struct(self.empty_struct(&place.ty, depth + 1)?),
                Native::Handle => Value::Reference(None),
                Native::ResourceId => Value::Id(ResourceId(0)),
            },
        })
    }
}

/// How far into an object's data it has this field, which has to be a plain value. `None` if its type has no such field.
///
/// For somebody who changes one number and leaves every other byte alone. Never write such a place down: the game's later
/// version has others for the same fields.
pub fn offset_of(bundle: &Bundle, object: ResourceId, field: impl Into<NameHash>) -> Result<Option<usize>> {
    let field = field.into();
    let find = || {
        let first = bundle.require(object)?.imports()?.iter().find(|import| import.offset == 0);
        let id = first.ok_or_else(|| Error::damaged("the object doesn't start with its type"))?.id;
        let ty = bundle.get(id).ok_or_else(|| Error::missing(format!("the type {id} isn't in this bundle")))?;
        let (ty, _) = Type::read_tolerant(ty)?;
        match ty.field(field) {
            Some(found) if found.storage != Storage::VALUE => {
                Err(Error::mismatch(format!("the field {field} of {ty} isn't a plain value")))
            }
            found => Ok(found.map(|found| found.offset as usize)),
        }
    };
    find().map_err(|error: Error| error.in_resource(object))
}

impl FromIterator<Type> for Types {
    fn from_iter<T: IntoIterator<Item = Type>>(types: T) -> Self {
        Self(types.into_iter().map(|each| (each.id(), Arc::new(each))).collect())
    }
}

fn strict_object(resource: &Resource, (value, warnings): (Struct, Vec<Warning>)) -> Result<Struct> {
    match warnings.into_iter().next() {
        None => Ok(value),
        Some(warning) => {
            let message = format!("this object couldn't be written back the same: {}", warning.message);
            Err(Error::unsupported(message).in_resource(resource.id()))
        }
    }
}

fn refused_v1_definitions() -> Error {
    Error::unsupported("GeneSys 1 definitions (0x12), which this build doesn't read")
}

fn refused_v1_instance() -> Error {
    Error::unsupported("a GeneSys 1 instance (0x13), which this build doesn't read")
}

impl Choice {
    /// The choice with this value, with the hash of its name if the enumeration has one for it.
    pub fn of(enumeration: &Type, value: u16) -> Self {
        let found = enumeration.fields().iter().find(|choice| choice.offset == u32::from(value));
        Self { value, hash: found.map(|choice| choice.hash) }
    }
}
