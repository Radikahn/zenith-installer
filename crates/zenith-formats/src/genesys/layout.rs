//! Objects to bytes and back.

use std::sync::Arc;

use super::path::{Path, Step as PathStep};
use super::{Choice, Field, Native, STRING, Step, Storage, Struct, Type, Types, Value};
use crate::read::u32_at;
use crate::{Error, Import, Main, ResourceId, Result};

/// How far structs are inside each other at most. The game's go to about ten. This ends circles
/// in damaged objects.
pub(super) const DEEPEST: usize = 60;

/// An error on the way back out of an object, which collects where it was.
pub(super) struct Fault {
    error: Error,
    /// From the inside to the outside.
    steps: Vec<PathStep>,
}

impl From<Error> for Fault {
    fn from(error: Error) -> Self {
        Self { error, steps: Vec::new() }
    }
}

impl From<Fault> for Error {
    fn from(fault: Fault) -> Self {
        if fault.steps.is_empty() {
            return fault.error;
        }
        fault.error.at(Path::new(fault.steps.into_iter().rev()))
    }
}

impl Fault {
    pub(super) fn inside(mut self, step: PathStep) -> Self {
        self.steps.push(step);
        self
    }
}

fn damaged(message: impl Into<String>) -> Fault {
    Error::damaged(message).into()
}

// ---- reading ------------------------------------------------------------------------------

pub(super) fn read(types: &Types, data: &[u8], imports: &[Import]) -> Result<Struct> {
    let mut targets: Vec<_> = imports.iter().map(|import| (import.offset as usize, import.id)).collect();
    targets.sort_unstable();
    // In a sound object no two pointers lead to the same place, so it has far fewer values than
    // this. It keeps a damaged one from being read again and again.
    let mut reader = Reader { types, data, targets, left: 64 + 4 * data.len(), untold: data.len(), depth: 0 };
    let id = reader.target(0).ok_or_else(|| Error::damaged("the object doesn't start with its type"))?;
    Ok(reader.fields(types.require(id)?, 0)?)
}

struct Reader<'a> {
    types: &'a Types,
    data: &'a [u8],
    /// Where the imports are and what they mean, sorted by place.
    targets: Vec<(usize, ResourceId)>,
    /// So many values may still come.
    left: usize,
    /// So many letters may still come. In a sound object each text is there for one place only, so all of them together
    /// aren't longer than the object. Otherwise a small one could fill the memory with copies of one long text.
    untold: usize,
    depth: usize,
}

impl Reader<'_> {
    fn target(&self, at: usize) -> Option<ResourceId> {
        let found = self.targets.binary_search_by_key(&at, |(place, _)| *place).ok()?;
        Some(self.targets[found].1)
    }

    fn bytes(&self, at: usize, size: usize) -> Result<&[u8], Fault> {
        at.checked_add(size)
            .and_then(|end| self.data.get(at..end))
            .ok_or_else(|| damaged(format!("{size} bytes at {at:#x} are behind the end of the object")))
    }

    fn value(&mut self, ty: &Arc<Type>, storage: Storage, at: usize, count: usize) -> Result<Value, Fault> {
        let rest = storage.rest();
        match storage.first() {
            Step::Value => self.one(ty, at),
            Step::Array => {
                let stride = if rest == Storage::VALUE { ty.size() as usize } else { 4 };
                let size = stride.checked_mul(count).filter(|size| *size > 0 || count == 0);
                self.bytes(at, size.ok_or_else(|| damaged("a list of elements without a size"))?)?;
                self.spend(count)?;
                let mut values = Vec::with_capacity(count);
                for n in 0..count {
                    let value = self.value(ty, rest, at + n * stride, 1);
                    values.push(value.map_err(|fault| fault.inside(PathStep::Index(n)))?);
                }
                Ok(Value::List(values))
            }
            step => {
                let target = u32_at(self.bytes(at, 4)?, 0) as usize;
                if target == 0 || count == 0 {
                    return Ok(if storage.is_list() { Value::List(Vec::new()) } else { Value::Nothing });
                }
                self.value(ty, rest, if step == Step::Offset { at + target } else { target }, count)
            }
        }
    }

    fn spend(&mut self, values: usize) -> Result<(), Fault> {
        let left = self.left.checked_sub(values);
        self.left = left.ok_or_else(|| damaged("the object leads back into itself"))?;
        Ok(())
    }

    fn one(&mut self, ty: &Arc<Type>, at: usize) -> Result<Value, Fault> {
        self.spend(1)?;
        if ty.id() == STRING {
            return self.text(at);
        }
        let size = ty.size() as usize;
        let bytes = self.bytes(at, size)?;
        let unsigned = || match *bytes {
            [one] => Some(u32::from(one)),
            [a, b] => Some(u16::from_le_bytes([a, b]).into()),
            [a, b, c, d] => Some(u32::from_le_bytes([a, b, c, d])),
            _ => None,
        };
        let value = match ty.native() {
            Native::Struct => return self.fields(ty, at).map(Value::Struct),
            Native::Object => {
                // What is there can be of a type that is based on the declared one.
                let id = self.target(at).ok_or_else(|| damaged("an object doesn't start with its type"))?;
                return self.fields(self.types.require(id)?, at).map(Value::Struct);
            }
            Native::Handle => Some(Value::Reference(self.target(at))),
            Native::Unsigned | Native::Character => unsigned().map(|value| Value::Int(value.into())),
            Native::Integer => unsigned().map(|value| {
                let unused = 32 - 8 * size as u32;
                Value::Int((((value << unused) as i32) >> unused).into())
            }),
            Native::Float => bytes.try_into().ok().map(|bytes| Value::Float(f32::from_le_bytes(bytes))),
            Native::Boolean => unsigned().map(|value| Value::Bool(value != 0)),
            Native::Enumeration => {
                unsigned().and_then(|value| u16::try_from(value).ok()).map(|value| Value::Choice(Choice::of(ty, value)))
            }
            Native::ResourceId => bytes.try_into().ok().map(|bytes| Value::Id(ResourceId(u64::from_le_bytes(bytes)))),
        };
        value.ok_or_else(|| Error::unsupported(format!("a value of type {ty}, with {size} bytes, isn't known")).into())
    }

    fn text(&mut self, at: usize) -> Result<Value, Fault> {
        let head = self.bytes(at, 8)?;
        let (distance, length) = (u32_at(head, 0) as usize, u32_at(head, 4) as usize);
        if distance > 0 {
            let untold = self.untold.checked_sub(length.saturating_sub(1));
            self.untold = untold.ok_or_else(|| damaged("the texts are longer than the object, all together"))?;
        }
        // The length counts the zero at the end. Without a distance there's no text, whatever the
        // length says: a tool wrote ten menus of a mod pack like this.
        let text = match length.checked_sub(1) {
            Some(length) if distance > 0 => self.bytes(at + distance, length)?,
            _ => &[],
        };
        if !text.is_ascii() {
            return Err(Error::unsupported("a text with other letters than ASCII has").into());
        }
        Ok(Value::Text(String::from_utf8_lossy(text).into_owned()))
    }

    fn fields(&mut self, ty: &Arc<Type>, at: usize) -> Result<Struct, Fault> {
        self.bytes(at, ty.size() as usize)?;
        if self.depth > DEEPEST {
            return Err(damaged("the object leads back into itself"));
        }
        self.depth += 1;
        let types = self.types;
        let mut values = Vec::with_capacity(ty.visible_fields().len());
        for field in ty.visible_fields() {
            let read = |reader: &mut Self| {
                let count = match field.count_field {
                    None => field.count.into(),
                    Some(length) => {
                        let length = &ty.fields()[usize::from(length)];
                        let bytes = reader.bytes(at + length.offset as usize, length.size as usize)?;
                        bytes.iter().rev().fold(0, |all, byte| all << 8 | usize::from(*byte))
                    }
                };
                reader.value(types.of_field(field)?, field.storage, at + field.offset as usize, count)
            };
            values.push(read(self).map_err(|fault| fault.inside(PathStep::Field(field.hash.into())))?);
        }
        self.depth -= 1;
        Ok(Struct { ty: ty.clone(), values })
    }
}

impl Types {
    pub(super) fn of_field(&self, field: &Field) -> Result<&Arc<Type>> {
        let id = field.type_id.ok_or_else(|| Error::damaged("the field has no type"))?;
        self.require(id)
    }
}

// ---- writing ------------------------------------------------------------------------------

pub(super) fn write(types: &Types, value: &Struct) -> Result<Main> {
    let mut writer = Writer { types, out: Vec::new(), imports: Vec::new() };
    let place = |error: Error| error.at(&value.ty);
    let ty = types.require(value.ty.id()).map_err(place)?;
    if ty.native() != Native::Object {
        return Err(place(Error::invalid("only an object can be a resource, and this is a struct inside of one")));
    }
    let at = writer.reserve(ty.size() as usize, ty.alignment());
    writer.fields(ty, at, value).map_err(|fault| place(fault.into()))?;
    writer.reserve(0, 16);
    let Writer { out, mut imports, .. } = writer;
    imports.sort_by_key(|import| import.offset);
    Ok(Main { data: out.into(), imports })
}

/// Puts a struct down, and then what it points to, one field after the other: first the fields
/// with one value, then the lists. What a target points to itself comes right after it, before
/// the next field's target.
struct Writer<'a> {
    types: &'a Types,
    out: Vec<u8>,
    imports: Vec<Import>,
}

impl Writer<'_> {
    fn reserve(&mut self, size: usize, alignment: usize) -> usize {
        let at = self.out.len().next_multiple_of(alignment);
        self.out.resize(at + size, 0);
        at
    }

    fn put(&mut self, at: usize, bytes: &[u8]) -> Result<(), Fault> {
        let place = self.out.get_mut(at..at + bytes.len());
        place.ok_or_else(|| damaged("the type has a field that lies outside of it"))?.copy_from_slice(bytes);
        Ok(())
    }

    fn value(&mut self, ty: &Arc<Type>, storage: Storage, at: usize, value: &Value) -> Result<(), Fault> {
        let rest = storage.rest();
        match storage.first() {
            Step::Value => self.one(ty, at, value),
            Step::Array => {
                let stride = if rest == Storage::VALUE { ty.size() as usize } else { 4 };
                for (n, each) in value.list()?.iter().enumerate() {
                    let written = self.value(ty, rest, at + n * stride, each);
                    written.map_err(|fault| fault.inside(PathStep::Index(n)))?;
                }
                Ok(())
            }
            step if rest.first() == Step::Array => {
                let values = value.list()?;
                let of_pointers = rest.rest() != Storage::VALUE;
                // An empty list of pointers has an address all the same. Other empty lists have none.
                if values.is_empty() && !of_pointers {
                    return Ok(());
                }
                let (size, alignment) = if of_pointers { (4, 4) } else { (ty.size() as usize, ty.alignment()) };
                let target = self.reserve(size * values.len(), alignment);
                self.target(ty, rest, at, value, target, step)
            }
            _ if *value == Value::Nothing => Ok(()),
            step => {
                let actual = match ty.native() {
                    Native::Object => self.actual(ty, value.object()?)?,
                    _ => ty.clone(),
                };
                let target = self.reserve(actual.size() as usize, actual.alignment());
                self.target(&actual, rest, at, value, target, step)
            }
        }
    }

    fn target(
        &mut self,
        ty: &Arc<Type>,
        storage: Storage,
        at: usize,
        value: &Value,
        target: usize,
        step: Step,
    ) -> Result<(), Fault> {
        let pointer = target - if step == Step::Offset { at } else { 0 };
        self.put(at, &(pointer as u32).to_le_bytes())?;
        self.value(ty, storage, target, value)
    }

    /// The type of an object as this bundle has it, if it may stand where `declared` is expected.
    fn actual(&self, declared: &Type, value: &Struct) -> Result<Arc<Type>, Fault> {
        let ty = self.types.get(value.ty.id()).ok_or_else(|| {
            Error::missing(format!("the bundle doesn't have the type {}. Copy it there too", value.ty))
        })?;
        if !self.types.is_based_on(ty, declared.id()) {
            return Err(Error::mismatch(format!("it needs an object of {declared}, not of {ty}")).into());
        }
        Ok(ty.clone())
    }

    fn one(&mut self, ty: &Arc<Type>, at: usize, value: &Value) -> Result<(), Fault> {
        if ty.id() == STRING {
            let text = value.text()?;
            if !text.is_ascii() {
                return Err(Error::invalid(format!(
                    "{text:?} has letters that such a text can't have. Only ASCII works here"
                ))
                .into());
            }
            let target = self.reserve(text.len() + 1, 1);
            self.put(target, text.as_bytes())?;
            self.put(at, &((target - at) as u32).to_le_bytes())?;
            return self.put(at + 4, &(text.len() as u32 + 1).to_le_bytes());
        }
        let wrong = |needed: &str| Error::mismatch(format!("it needs {needed}, not {}", value.sort()));
        let size = ty.size() as usize;
        match (ty.native(), value) {
            (Native::Struct | Native::Object, Value::Struct(value)) => {
                let actual = self.actual(ty, value)?;
                if actual.size() > ty.size() {
                    let message = format!("{actual} doesn't fit in the place of a {ty}, because it's larger");
                    return Err(Error::mismatch(message).into());
                }
                self.fields(&actual, at, value)
            }
            (Native::Struct | Native::Object, _) => Err(wrong(&format!("an object of {ty}")).into()),
            (Native::Handle, Value::Reference(id)) => {
                self.imports.extend(id.map(|id| Import::handle(id, at as u32)));
                Ok(())
            }
            (Native::Handle, _) => Err(wrong("a reference to a resource, or none").into()),
            (Native::ResourceId, Value::Id(id)) if size == 8 => self.put(at, &id.0.to_le_bytes()),
            (Native::ResourceId, _) => Err(wrong("an ID").into()),
            (Native::Float, Value::Float(number)) if size == 4 => self.put(at, &number.to_le_bytes()),
            (Native::Float, _) => Err(wrong("a number with a fraction").into()),
            (Native::Boolean, Value::Bool(value)) => self.whole(ty, at, i64::from(*value)),
            (Native::Boolean, _) => Err(wrong("true or false").into()),
            (Native::Enumeration, Value::Choice(choice)) => self.whole(ty, at, choice.value.into()),
            (Native::Enumeration, _) => Err(wrong(&format!("a choice of {ty}")).into()),
            (_, Value::Int(number)) => self.whole(ty, at, *number),
            _ => Err(wrong("a whole number").into()),
        }
    }

    fn whole(&mut self, ty: &Type, at: usize, number: i64) -> Result<(), Fault> {
        let bits = 8 * ty.size();
        if !matches!(bits, 8 | 16 | 32) {
            return Err(Error::unsupported(format!("a value of type {ty}, with {bits} bits, isn't known")).into());
        }
        let (least, most) = if ty.native() == Native::Integer {
            (-1 << (bits - 1), (1 << (bits - 1)) - 1)
        } else {
            (0, (1i64 << bits) - 1)
        };
        if !(least..=most).contains(&number) {
            return Err(Error::invalid(format!("{number} doesn't fit: {least} to {most} does")).into());
        }
        self.put(at, &number.to_le_bytes()[..ty.size() as usize])
    }

    fn fields(&mut self, ty: &Arc<Type>, at: usize, value: &Struct) -> Result<(), Fault> {
        if ty.native() == Native::Object {
            self.imports.push(Import::handle(ty.id(), at as u32));
            self.put(at + 8, &ty.version().to_le_bytes())?;
        }
        // The value may come from a bundle where the type has other fields. Then they go by name,
        // and none may get lost.
        let same_type = Arc::ptr_eq(ty, &value.ty);
        if let Some((field, _)) = value.fields().find(|(field, _)| !same_type && ty.slot(field.hash).is_none()) {
            let name = crate::Names::shipped().portable(field.hash);
            return Err(Error::mismatch(format!("{ty} has no field {name} in this bundle")).into());
        }
        for (field, slot) in ty.in_writing_order() {
            let content = if same_type { Ok(&value.values[slot]) } else { value.field(field.hash) };
            let written = content.map_err(Fault::from).and_then(|content| self.field(ty, at, field, content));
            written.map_err(|fault| fault.inside(PathStep::Field(field.hash.into())))?;
        }
        Ok(())
    }

    fn field(&mut self, ty: &Type, at: usize, field: &Field, content: &Value) -> Result<(), Fault> {
        if let Some(length) = field.count_field {
            let length = &ty.fields()[usize::from(length)];
            let count = content.list()?.len();
            let room = if field.storage.first() == Step::Array { field.count.into() } else { u32::MAX };
            let most = room.min(((1u64 << (8 * length.size.min(4))) - 1) as u32);
            if count > most as usize {
                return Err(Error::invalid(format!("the list has {count} elements, and {most} is the most")).into());
            }
            self.put(at + length.offset as usize, &(count as u64).to_le_bytes()[..length.size.min(8) as usize])?;
        } else if field.storage.first() == Step::Array {
            let (count, needed) = (content.list()?.len(), field.count);
            if count != usize::from(needed) {
                return Err(Error::invalid(format!("the list must have {needed} elements, not {count}")).into());
            }
        }
        self.value(self.types.of_field(field)?, field.storage, at + field.offset as usize, content)
    }
}
