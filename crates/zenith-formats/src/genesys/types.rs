//! Types: the layouts of structs.

use std::fmt;

use schemars::JsonSchema;
use serde::Serialize;

use crate::read::{u16_at, u32_at};
use crate::{Error, Import, Main, NameHash, Resource, ResourceId, ResourceType, Result, Warning};

const GENESYS_VERSION: u8 = 2;
const HEADER_SIZE: usize = 0x24;
const FIELD_SIZE: usize = 0x1C;

/// What a type is, as the engine sorts them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Native {
    Integer,
    Unsigned,
    Float,
    Boolean,
    Character,
    Enumeration,
    Struct,
    /// A struct that starts with its type, so that it can stand where one that it's based on is
    /// expected.
    Object,
    /// Points at another resource.
    Handle,
    ResourceId,
}

impl Native {
    const ALL: [Self; 10] = [
        Self::Integer,
        Self::Unsigned,
        Self::Float,
        Self::Boolean,
        Self::Character,
        Self::Enumeration,
        Self::Struct,
        Self::Object,
        Self::Handle,
        Self::ResourceId,
    ];
}

/// One step on the way from a field to its value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// Here it is.
    Value,
    /// There's a pointer to it.
    Pointer,
    /// There are several, one after the other.
    Array,
    /// There's its distance from here.
    Offset,
}

/// How a field is stored: up to four steps.
///
/// ```
/// use zenith_formats::genesys::{Step, Storage};
///
/// let list_of_pointers = Storage(0b01_10_01);
/// assert_eq!(list_of_pointers.steps(), [Step::Pointer, Step::Array, Step::Pointer, Step::Value]);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub struct Storage(pub u8);

impl Storage {
    pub const VALUE: Self = Self(0b00);
    pub const POINTER: Self = Self(0b01);
    /// A list inside the struct, with room for a fixed number.
    pub const ARRAY: Self = Self(0b10);
    /// A list behind a pointer, which is how most lists are.
    pub const LIST: Self = Self(0b10_01);
    /// A list behind a pointer, of pointers to its elements.
    pub const LIST_OF_POINTERS: Self = Self(0b01_10_01);
    /// A list inside the struct, of pointers to its elements.
    pub const ARRAY_OF_POINTERS: Self = Self(0b01_10);
    /// A list at a distance from here. Only texts have it.
    pub const TEXT: Self = Self(0b10_11);

    /// All that the game uses. Of others we wouldn't know how they are laid out.
    const KNOWN: [Self; 7] = [
        Self::VALUE,
        Self::POINTER,
        Self::ARRAY,
        Self::LIST,
        Self::LIST_OF_POINTERS,
        Self::ARRAY_OF_POINTERS,
        Self::TEXT,
    ];

    pub fn first(self) -> Step {
        [Step::Value, Step::Pointer, Step::Array, Step::Offset][usize::from(self.0 & 3)]
    }

    /// What comes after the first step.
    pub fn rest(self) -> Self {
        Self(self.0 >> 2)
    }

    pub fn steps(self) -> [Step; 4] {
        [0, 2, 4, 6].map(|shift| Self(self.0 >> shift).first())
    }

    /// Does the field hold a list, here or behind a pointer?
    pub fn is_list(self) -> bool {
        match self.first() {
            Step::Value => false,
            Step::Array => true,
            Step::Pointer | Step::Offset => self.rest().first() == Step::Array,
        }
    }
}

/// A field of a struct, or one of the choices of an enumeration.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Field {
    pub hash: NameHash,
    /// The type of the field, or of each element of a list. `None` in an enumeration.
    pub type_id: Option<ResourceId>,
    pub type_version: u32,
    /// Where it is in the struct. In an enumeration, the value of this choice.
    pub offset: u32,
    /// The size of one element, without pointers in between.
    pub size: u32,
    /// The room in a list that's inside the struct, otherwise 1.
    pub count: u16,
    pub storage: Storage,
    /// Which field of the same type holds the length of this list.
    pub count_field: Option<u16>,
    /// In bytes.
    pub alignment: u8,
}

impl Field {
    /// A field with one value.
    pub fn new(hash: impl Into<NameHash>, type_id: ResourceId, offset: u32, size: u32) -> Self {
        Self {
            hash: hash.into(),
            type_id: Some(type_id),
            type_version: 0,
            offset,
            size,
            count: 1,
            storage: Storage::VALUE,
            count_field: None,
            alignment: 1,
        }
    }

    /// One of the choices of an enumeration.
    pub fn choice(hash: impl Into<NameHash>, value: u32) -> Self {
        Self { type_id: None, ..Self::new(hash, ResourceId(0), value, 0) }
    }

    /// Stored in another way than as a value in place.
    pub fn stored(self, storage: Storage) -> Self {
        Self { storage, ..self }
    }

    /// With room for so many, or with exactly so many if no field holds the length.
    pub fn with_room_for(self, count: u16) -> Self {
        Self { count, ..self }
    }

    /// With its length in this field of the same type, counted from 0.
    pub fn counted_by(self, field: u16) -> Self {
        Self { count_field: Some(field), ..self }
    }
}

/// The layout of a struct, an object or a basic value: a resource of type `GenesysType`.
///
/// It lists all fields, also those of the type it's based on.
///
/// ```
/// use zenith_formats::ResourceId;
/// use zenith_formats::genesys::{Field, Native, Type};
///
/// let number = ResourceId::of_name("int32_t");
/// let id = ResourceId::of_name("Example.Point");
/// let point = Type::new(id, Native::Struct, 8, 2)
///     .named("Example.Point")
///     .with_fields(vec![Field::new("X", number, 0, 4), Field::new("Y", number, 4, 4)]);
/// assert_eq!(point.field("Y").unwrap().offset, 4);
/// ```
#[derive(Clone, Debug)]
pub struct Type {
    id: ResourceId,
    native: Native,
    size: u32,
    /// As a power of two.
    alignment: u8,
    name: Option<String>,
    number: u32,
    version: u32,
    base: Option<ResourceId>,
    base_version: u32,
    fields: Vec<Field>,
    /// For each field its place among the values, or `None` for lengths of lists.
    slots: Vec<Option<u16>>,
    /// The fields that have a value, in the order of the file.
    visible: Vec<u16>,
    /// The same, in the order in which their targets are written.
    writing_order: Vec<u16>,
}

impl Type {
    /// `alignment` is a power of two: 2 means 4 bytes.
    pub fn new(id: ResourceId, native: Native, size: u32, alignment: u8) -> Self {
        Self {
            id,
            native,
            size,
            alignment,
            name: None,
            number: id.0 as u32,
            version: 0,
            base: None,
            base_version: 0,
            fields: Vec::new(),
            slots: Vec::new(),
            visible: Vec::new(),
            writing_order: Vec::new(),
        }
    }

    pub fn named(self, name: &str) -> Self {
        Self { name: Some(name.to_owned()), ..self }
    }

    pub fn with_version(self, version: u32) -> Self {
        Self { version, ..self }
    }

    pub fn based_on(self, base: &Type) -> Self {
        Self { base: Some(base.id), base_version: base.version, ..self }
    }

    pub fn with_fields(mut self, fields: Vec<Field>) -> Self {
        let mut is_length = vec![false; fields.len()];
        for length in fields.iter().filter_map(|field| field.count_field) {
            is_length[usize::from(length)] = true;
        }
        self.visible = (0..fields.len() as u16).filter(|at| !is_length[usize::from(*at)]).collect();
        self.slots = vec![None; fields.len()];
        for (slot, at) in self.visible.iter().enumerate() {
            self.slots[usize::from(*at)] = Some(slot as u16);
        }
        let first = special_order(self.id);
        self.writing_order = self.visible.clone();
        self.writing_order.sort_by_key(|at| {
            let field = &fields[usize::from(*at)];
            let place = first.iter().position(|hash| *hash == field.hash.0).unwrap_or(first.len());
            (field.count_field.is_some(), place, field.offset)
        });
        self.fields = fields;
        self
    }

    pub fn id(&self) -> ResourceId {
        self.id
    }

    pub fn native(&self) -> Native {
        self.native
    }

    /// In bytes.
    pub fn size(&self) -> u32 {
        self.size
    }

    /// In bytes.
    pub fn alignment(&self) -> usize {
        1 << self.alignment
    }

    /// Such as `Genesys.Gen.HandlingBehaviour`. Five of six types have one.
    pub fn name(&self) -> Option<&str> {
        self.name.as_deref()
    }

    /// A number without a visible meaning, which every object repeats.
    pub fn version(&self) -> u32 {
        self.version
    }

    /// The type that this one adds fields to.
    pub fn base(&self) -> Option<ResourceId> {
        self.base
    }

    /// All fields, also those that only hold the length of a list. In an enumeration, the choices.
    pub fn fields(&self) -> &[Field] {
        &self.fields
    }

    /// The fields that have a value, in the order of the file: all but the lengths of lists.
    pub fn visible_fields(&self) -> impl ExactSizeIterator<Item = &Field> {
        self.visible.iter().map(|at| &self.fields[usize::from(*at)])
    }

    pub fn field(&self, name: impl Into<NameHash>) -> Option<&Field> {
        let hash = name.into();
        self.fields.iter().find(|field| field.hash == hash)
    }

    /// Is this field the length of a list? Then it follows from the list, and has no value.
    pub fn is_length(&self, field: &Field) -> bool {
        self.slot(field.hash).is_none() && self.field(field.hash).is_some()
    }

    /// Where the value of a field is among those of a [`Struct`](super::Struct).
    pub(super) fn slot(&self, hash: NameHash) -> Option<usize> {
        let at = self.fields.iter().position(|field| field.hash == hash)?;
        self.slots[at].map(usize::from)
    }

    /// Every field that has a value, and where its value is among those of a struct.
    pub(super) fn in_writing_order(&self) -> impl Iterator<Item = (&Field, usize)> {
        let slot = |at: usize| self.slots[at].expect("it's a visible field").into();
        self.writing_order.iter().map(move |at| (&self.fields[usize::from(*at)], slot(usize::from(*at))))
    }

    // ---- the resource ---------------------------------------------------------------------

    /// Reads a GeneSys 2 type (`0x14`) that [`to_main`](Self::to_main) would write back the same.
    pub fn read(resource: &Resource) -> Result<Self> {
        strict_type(resource, Self::read_tolerant(resource)?)
    }

    /// Reads a GeneSys 2 type (`0x14`) as well as possible, and says what isn't as in the game's
    /// own files. A name that can't be read is left out: the type's ID is what counts.
    pub fn read_tolerant(resource: &Resource) -> Result<(Self, Vec<Warning>)> {
        if resource.kind() == ResourceType(0x12) {
            return Err(Error::unsupported("a GeneSys 1 definition (0x12), which this build doesn't read")
                .in_resource(resource.id()));
        }
        if resource.kind() != ResourceType::GENESYS_TYPE {
            let kind = resource.kind();
            return Err(Error::mismatch(format!("it's a {kind}, not a GenesysType")).in_resource(resource.id()));
        }
        let (data, imports) = (resource.data()?, resource.imports()?);
        let (result, name_problem) =
            Self::parse(resource.id(), data, imports).map_err(|error| error.in_resource(resource.id()))?;
        let mut warnings = Vec::new();
        if name_problem {
            warnings.push(Warning::new("its name can't be read").in_resource(resource.id()));
        } else {
            let main = result.to_main();
            if main.data != *data || main.imports != *imports {
                warnings.push(Warning::new("it's laid out in another way").in_resource(resource.id()));
            }
        }
        Ok((result, warnings))
    }

    /// The type, and whether it has a name that can't be read.
    fn parse(id: ResourceId, data: &[u8], imports: &[Import]) -> Result<(Self, bool)> {
        if data.len() < HEADER_SIZE {
            return Err(Error::damaged("this type is cut off"));
        }
        if data[0] != GENESYS_VERSION {
            let version = data[0];
            return Err(Error::unsupported(format!("GeneSys version {version}. Only {GENESYS_VERSION} is supported")));
        }
        let native = *Native::ALL.get(usize::from(data[1])).ok_or_else(|| {
            Error::unsupported(format!("this type is of sort {}, and only 0 to 9 are known", data[1]))
        })?;
        let target = |at: usize| imports.iter().find(|import| import.offset as usize == at).map(|import| import.id);
        let (count, fields_at) = (usize::from(u16_at(data, 2)), u32_at(data, 0x0C) as usize);
        let rows = data.get(fields_at..).and_then(|rows| rows.get(..count * FIELD_SIZE));
        let rows = rows.ok_or_else(|| Error::damaged("the fields of this type are cut off"))?;
        let mut fields = Vec::with_capacity(count);
        for (n, row) in rows.as_chunks::<FIELD_SIZE>().0.iter().enumerate() {
            let count_field = match u32_at(row, 0x08) as usize {
                0 => None,
                at => {
                    let place = at.checked_sub(fields_at).filter(|place| place.is_multiple_of(FIELD_SIZE));
                    let field = place.map(|place| place / FIELD_SIZE).filter(|field| *field < count);
                    let field = field.ok_or_else(|| {
                        Error::damaged(format!("field {n} of this type has its length in something that isn't a field"))
                    })?;
                    Some(field as u16)
                }
            };
            let storage = Storage(row[0x1B]);
            if !Storage::KNOWN.contains(&storage) {
                let message = format!("field {n} of this type is stored in a way that isn't known: {:#x}", storage.0);
                return Err(Error::unsupported(message));
            }
            fields.push(Field {
                type_id: target(fields_at + n * FIELD_SIZE),
                type_version: u32_at(row, 0x04),
                count_field,
                hash: NameHash(u32_at(row, 0x0C)),
                size: u32_at(row, 0x10),
                offset: u32_at(row, 0x14),
                count: u16_at(row, 0x18),
                alignment: row[0x1A],
                storage,
            });
        }
        let has_name = u32_at(data, 0x20) != 0;
        let name = if has_name { name_at(data, u32_at(data, 0x20) as usize) } else { None };
        let name_problem = has_name && name.is_none();
        let (size, alignment) = (u32_at(data, 0x18), data[0x1F]);
        // The game has at most a few thousand bytes, and 16 as the alignment. This only keeps a
        // damaged type from filling the memory.
        if size > 1 << 24 || alignment > 12 {
            let message =
                format!("its structs would have {size} bytes, aligned to 2^{alignment}, which can't be right");
            return Err(Error::damaged(message));
        }
        let result = Self {
            name,
            number: u32_at(data, 0x14),
            version: u32_at(data, 0x10),
            base: target(0x04),
            base_version: u32_at(data, 0x08),
            ..Self::new(id, native, size, alignment)
        };
        Ok((result.with_fields(fields), name_problem))
    }

    /// The data and imports of the type's resource.
    pub fn to_main(&self) -> Main {
        let fields_at = if self.fields.is_empty() { 0 } else { HEADER_SIZE as u32 };
        let end = (HEADER_SIZE + self.fields.len() * FIELD_SIZE) as u32;
        let native = Native::ALL.iter().position(|native| *native == self.native).expect("all are there") as u8;
        let mut out = vec![GENESYS_VERSION, native];
        out.extend((self.fields.len() as u16).to_le_bytes());
        let name_at = if self.name.is_some() { end } else { 0 };
        let last = u32::from(self.alignment) << 24;
        for number in [0, self.base_version, fields_at, self.version, self.number, self.size, last, name_at] {
            out.extend(number.to_le_bytes());
        }
        let mut imports: Vec<_> = self.base.map(|base| Import::pointer(base, 4)).into_iter().collect();
        for field in &self.fields {
            imports.extend(field.type_id.map(|id| Import::pointer(id, out.len() as u32)));
            let count_field = field.count_field.map_or(0, |at| fields_at + u32::from(at) * FIELD_SIZE as u32);
            for number in [0, field.type_version, count_field, field.hash.0, field.size, field.offset] {
                out.extend(number.to_le_bytes());
            }
            out.extend(field.count.to_le_bytes());
            out.extend([field.alignment, field.storage.0]);
        }
        if let Some(name) = &self.name {
            out.extend((end + 8).to_le_bytes());
            out.extend([0; 4]);
            out.extend(name.as_bytes());
            out.push(0);
        }
        out.resize(out.len().next_multiple_of(16), 0);
        Main { data: out.into(), imports }
    }

    /// As a resource, for a bundle that doesn't have it yet.
    pub fn to_resource(&self) -> Resource {
        let main = self.to_main();
        let kind = ResourceType::GENESYS_TYPE;
        Resource::new(self.id, kind, main.data).with_imports(main.imports)
    }
}

fn strict_type(resource: &Resource, (result, mut warnings): (Type, Vec<Warning>)) -> Result<Type> {
    if warnings.is_empty() {
        return Ok(result);
    }
    let warning = warnings.swap_remove(0);
    Err(Error::unsupported(format!("this type couldn't be written back the same: {}", warning.message))
        .in_resource(resource.id()))
}

/// The type's name behind two pointers, if there is something that looks like one.
fn name_at(data: &[u8], information_at: usize) -> Option<String> {
    let pointer = data.get(information_at..)?.first_chunk()?;
    let name = data.get(u32::from_le_bytes(*pointer) as usize..)?;
    let name = &name[..name.iter().position(|byte| *byte == 0)?];
    (!name.is_empty() && name.iter().all(|byte| (b' '..=b'~').contains(byte)))
        .then(|| String::from_utf8_lossy(name).into_owned())
}

impl fmt::Display for Type {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.name {
            Some(name) => f.write_str(name),
            None => write!(f, "type {:#x}", self.number),
        }
    }
}

/// The writer goes through the fields in the order of their places. In these six types the
/// game's tools had another order, probably the one of the lost source code. The game reads
/// either (assumed), but only with this do objects that we didn't change stay the same.
fn special_order(id: ResourceId) -> &'static [u32] {
    match id.0 {
        // EnvironmentKeyframe
        0x0100_0000_0000_27DD => {
            &[0x8601_7919, 0x6ADA_1ED8, 0x7DFA_B0CC, 0x3A39_919D, 0x09E4_015C, 0x1DEF_1B53, 0x2DEA_5AB6, 0x1461_D185]
        }
        // PhysicalDefinition and its RigidBody, where only the first and the last place are certain
        0x0100_0001_0000_279D => &[0x535A_06B7],
        0x0101_0001_0000_279D => &[0xF625_5A41, 0x0A96_5706, 0x8BAF_FDA4, 0x62FA_1A39],
        // RaceCarPhysicalDefinition.PhysicalDefinition and its RigidBody, with the same doubt
        0x0101_0002_0000_279D => &[0x535A_06B7],
        0x0102_0002_0000_279D => &[0xAA22_A10B, 0x8BAF_FDA4],
        // SuspensionWheel
        0x0100_0000_0005_D450 => &[0x745E_D989],
        _ => &[],
    }
}
