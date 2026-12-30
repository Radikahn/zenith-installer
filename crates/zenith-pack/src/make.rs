//! Makes one resource out of the game's own and the pack's bytes.

use std::cell::OnceCell;
use std::collections::BTreeMap;
use std::collections::btree_map::Entry;
use std::sync::Arc;

use bytes::Bytes;
use serde_json::Value as Json;
use zenith_formats::genesys::{self, Native, Path, PathStep, Struct, Type, Types, Value};
use zenith_formats::texts::Texts;
use zenith_formats::{Import, Resource, ResourceId, ResourceType};

use crate::file::{LONGEST_PATH, MOST_IN_BLOCK};
use crate::form::{Made, Part, Piece, Pieces, Place, Step, TextStep, Within};
use crate::model::{Layout, moved};
use crate::text::quoted;
use crate::{Error, Result, plain_widget};

/// Bytes that a line in the table of imports has: the ID (8), the place in the data with the highest bit set for a
/// handle (4), and four zeros. As in a bundle.
pub const IMPORT: usize = 16;
const HANDLE: u32 = 0x8000_0000;
/// The game has room for so many bones, so a corner of a model that names another names none.
pub(crate) const BONES: u8 = 48;
/// So many values may come into one object. The game's largest have some thousands.
const MOST_VALUES: usize = 4_000_000;
/// Values inside each other, a list and its element counting as two. Whoever reads an object stops at 60 structs, but
/// writing one goes as deep as it is, and too deep would end the program.
const DEEPEST: usize = LONGEST_PATH;

/// A resource as its bytes, unpacked.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Parts {
    pub data: Bytes,
    /// The table of what it points at, [`IMPORT`] bytes for each.
    pub imports: Bytes,
    pub graphics: Bytes,
}

impl Parts {
    pub fn of(resource: &Resource) -> Result<Self> {
        let mut imports = Vec::new();
        for Import { id, offset, handle } in resource.imports()? {
            imports.extend(id.0.to_le_bytes());
            imports.extend((offset | if *handle { HANDLE } else { 0 }).to_le_bytes());
            imports.extend([0; 4]);
        }
        Ok(Self { data: resource.data()?.clone(), imports: imports.into(), graphics: resource.graphics()?.clone() })
    }

    /// One part of a resource that these are the parts of.
    pub fn part(&self, part: Part, resource: &Resource) -> Result<Bytes> {
        Ok(match part {
            Part::Data => self.data.clone(),
            Part::Imports => self.imports.clone(),
            Part::Graphics => self.graphics.clone(),
            Part::Widget => plain_widget(resource)?,
        })
    }

    pub fn into_resource(self, id: ResourceId, kind: ResourceType) -> Result<Resource> {
        let mut imports = Vec::new();
        for line in self.imports.chunks(IMPORT) {
            let line: &[u8; IMPORT] = line.try_into().map_err(|_| Error::new("half a line in the table of imports"))?;
            let id = u64::from_le_bytes(line[..8].try_into().expect("eight bytes"));
            let place = u32::from_le_bytes(line[8..12].try_into().expect("four bytes"));
            if line[12..] != [0; 4] {
                return Err(Error::new("a line in the table of imports that nobody knows the meaning of"));
            }
            imports.push(Import { id: ResourceId(id), offset: place & !HANDLE, handle: place & HANDLE != 0 });
        }
        let mut resource = Resource::new(id, kind, self.data).with_imports(imports);
        if !self.graphics.is_empty() {
            resource.set_graphics(self.graphics);
        }
        Ok(resource)
    }
}

/// What a resource is made from. The originals are those of the list, in its order.
pub(crate) struct Source<'a> {
    /// The pack's own bytes with this number.
    pub block: &'a dyn Fn(usize) -> Result<Bytes>,
    pub originals: &'a [Resource],
    /// The types to read these originals with.
    pub types: &'a dyn Fn(&[usize]) -> Result<Types>,
    /// How the corners of a part of the original with this number are stored, by its material.
    pub layout: &'a dyn Fn(usize, ResourceId) -> Result<Layout>,
}

/// Makes all of them, and stops as soon as it's more than `most` bytes. How much some of them will be is only known when
/// they're made.
pub(crate) fn make_all(all: &[Made], source: &Source, most: u64) -> Result<Vec<Resource>> {
    let mut total = 0;
    let one = |(number, made): (usize, &Made)| {
        let resource = make(made, source).and_then(|resource| {
            total += size_of(&resource)?;
            Ok(resource)
        });
        let resource = resource.map_err(|error| error.at(format!("resource {number}")))?;
        if total > most {
            return Err(Error::new(format!("there's more to make than a {} can have", crate::WORD)));
        }
        Ok(resource)
    };
    all.iter().enumerate().map(one).collect()
}

impl Made {
    /// Makes this one alone. `originals` stand for those of the list, `block` for its own bytes, and `types` for those
    /// of the files that the originals are in. For whoever makes a pack, to see what a way gives. What moved needs the
    /// game: see [`moved`].
    pub fn alone(&self, originals: &[Resource], block: &Bytes, types: &Types) -> Result<Resource> {
        let layout = |_, _| Err(Error::new("without the game nobody knows how a model is stored"));
        make(self, &Source { block: &|_| Ok(block.clone()), originals, types: &|_| Ok(types.clone()), layout: &layout })
    }
}

/// All its bytes, unpacked.
fn size_of(resource: &Resource) -> Result<u64> {
    let imports = resource.imports()?.len() * IMPORT;
    Ok((resource.data()?.len() + imports + resource.graphics()?.len()) as u64)
}

/// Makes a resource. Its ID is that of the first original, and whoever puts it somewhere gives it its own.
fn make(made: &Made, source: &Source) -> Result<Resource> {
    match made {
        Made::Copy { of } => Ok(source.originals[*of].clone()),
        Made::Fields { of, steps } => {
            let mut resource = source.originals[*of].clone();
            let types = (source.types)(&made.sources())?;
            let mut object = types.read(&resource)?;
            Changing::new(source, &types, MOST_VALUES).apply(steps, &mut object)?;
            types.write(&object, &mut resource)?;
            Ok(resource)
        }
        Made::Texts { of, steps } => {
            let mut resource = source.originals[*of].clone();
            let mut texts = Texts::from_bytes(resource.data()?)?;
            let mut others = BTreeMap::new();
            let mut size = 0;
            for step in steps {
                let (number, text) = match step {
                    TextStep::Ours { number, text } => (*number, text.clone()),
                    TextStep::Theirs { number, of, there } => {
                        let from = match others.entry(*of) {
                            Entry::Occupied(known) => known.into_mut(),
                            Entry::Vacant(new) => new.insert(Texts::from_bytes(source.originals[*of].data()?)?),
                        };
                        let text = from.get(*there);
                        (*number, text.ok_or_else(|| Error::new(format!("there's no text {there}")))?.to_owned())
                    }
                };
                // The same long text of the game can be in there many times.
                size += text.len() as u64;
                if size > MOST_IN_BLOCK {
                    return Err(Error::new("it has more text than a bundle has room for"));
                }
                match texts.get(number) {
                    Some(_) => texts.set(number, &text)?,
                    None => texts.add(number, &text)?,
                }
            }
            resource.set_data(texts.to_bytes()?)?;
            Ok(resource)
        }
        Made::Bytes { .. } | Made::Model { .. } => {
            let Pieces { kind, block, data, imports, graphics } = made.pieces().expect("both have them");
            let mut ours = block.map(source.block).transpose()?.unwrap_or_default();
            let mut put_together = |pieces: &[Piece]| pieces_of(pieces, source.originals, &mut ours);
            let parts =
                Parts { data: put_together(data)?, imports: put_together(imports)?, graphics: put_together(graphics)? };
            points_within(&parts)?;
            // One of the maker's own is read whole, when it's known where it goes: see `cars`.
            if kind == ResourceType::RENDERABLE && matches!(made, Made::Bytes { .. }) {
                keeps_its_shape(&parts, made, source.originals)?;
            }
            parts.into_resource(ResourceId(0), kind)
        }
        Made::Moved { of, meshes, by } => {
            moved(&source.originals[*of], meshes, *by, |material| (source.layout)(*of, material))
        }
    }
}

/// The game writes an address into each place that the table of imports names, and doesn't look where that is.
fn points_within(parts: &Parts) -> Result<()> {
    let is_within = |line: &[u8; IMPORT]| {
        let place = u32::from_le_bytes(line[8..12].try_into().expect("four bytes"));
        let size = if place & HANDLE != 0 { 8 } else { 4 };
        (place & !HANDLE) as usize + size <= parts.data.len()
    };
    if parts.imports.as_chunks::<IMPORT>().0.iter().all(is_within) {
        Ok(())
    } else {
        Err(Error::new("it points at something from behind its own end"))
    }
}

/// A model among the bytes of a [`Piece`] is one of the game's: a pack's own come as [`Made::Model`]. A `look` hangs
/// another material on one of the game's, which is in the table of imports and nowhere else. The table keeps its lines and
/// their places: only which resource each names is another.
///
/// Zenith also makes 0 of each bone that no car has, in every car that it writes, because some graphics drivers don't
/// always draw such a corner. So a [`Piece::Changed`] may do that, and nothing else. Nothing here knows where in a model
/// its bones are, and any byte may become 0 that couldn't be one. The rest of its graphics are indices, and a smaller one
/// still leads to a corner of this model. Only 0xFFFF isn't one but says that a row of triangles ends there, so half of
/// it can't go.
fn keeps_its_shape(parts: &Parts, made: &Made, originals: &[Resource]) -> Result<()> {
    let Made::Bytes { graphics, .. } = made else { return Ok(()) };
    for (number, original) in made.sources().into_iter().map(|of| (of, &originals[of])) {
        if original.kind() != ResourceType::RENDERABLE {
            continue;
        }
        let known = Parts::of(original)?;
        let places = |parts: &Parts| -> Vec<[u8; 8]> {
            let lines = parts.imports.as_chunks::<IMPORT>().0.iter();
            lines.map(|line| line[8..].try_into().expect("eight bytes")).collect()
        };
        let is_changed =
            graphics.iter().any(|piece| matches!(piece, Piece::Changed { changed, .. } if changed.of == number));
        let same_graphics = if is_changed {
            only_lost_bones(&known.graphics, &parts.graphics)
        } else {
            known.graphics == parts.graphics
        };
        if known.data == parts.data && places(&known) == places(parts) && same_graphics {
            return Ok(());
        }
    }
    Err(Error::new("a model can only get other materials, and has to be one of the game's in all the rest"))
}

fn only_lost_bones(old: &[u8], new: &[u8]) -> bool {
    let is_fine = |(was, is): (&u8, &u8)| was == is || *is == 0 && *was >= BONES;
    let is_half = |(was, is): (&[u8; 2], &[u8; 2])| *was == [0xFF; 2] && (is[0] == 0) != (is[1] == 0);
    old.len() == new.len()
        && old.iter().zip(new).all(is_fine)
        && !old.as_chunks().0.iter().zip(new.as_chunks().0).any(is_half)
}

fn pieces_of(pieces: &[Piece], originals: &[Resource], ours: &mut Bytes) -> Result<Bytes> {
    let mut whole = Vec::with_capacity(pieces.iter().map(Piece::size).sum::<u64>() as usize);
    // Each part is only made once, however often its pieces change with those of another.
    let mut parts = BTreeMap::new();
    for said in pieces {
        match said {
            // The list was checked: they use up the block exactly.
            Piece::Ours { ours: size } => whole.extend(ours.split_to(*size as usize)),
            Piece::Theirs(within) | Piece::Changed { changed: within, .. } => {
                let Within { of, part, at, size } = within;
                let bytes = match parts.entry((*of, *part)) {
                    Entry::Occupied(known) => known.into_mut(),
                    Entry::Vacant(new) => new.insert(Parts::of(&originals[*of])?.part(*part, &originals[*of])?),
                };
                let (at, size) = (*at as usize, *size as usize);
                let piece = bytes.get(at..).and_then(|rest| rest.get(..size));
                let start = whole.len();
                whole.extend(piece.ok_or_else(|| Error::new("a piece is behind the end of its original"))?);
                if let Piece::Changed { bytes, .. } = said {
                    let bits = ours.split_to(size.div_ceil(8));
                    change(&mut whole[start..], &bits, &ours.split_to(*bytes as usize))?;
                }
            }
        }
    }
    Ok(whole.into())
}

/// Puts `new` where a bit is set. Nothing can stand there that has no meaning, so each pack says it in one way.
fn change(bytes: &mut [u8], bits: &[u8], new: &[u8]) -> Result<()> {
    let set = bits
        .iter()
        .enumerate()
        .flat_map(|(n, bits)| (0..8).filter(move |bit| bits >> bit & 1 == 1).map(move |bit| 8 * n + bit));
    let mut new = new.iter();
    for at in set {
        let byte =
            bytes.get_mut(at).ok_or_else(|| Error::new("it would change a byte from behind the end of a piece"))?;
        let new = new.next().ok_or_else(|| Error::new("a piece says that more is changed than it has bytes for"))?;
        if byte == new {
            return Err(Error::new("it would change a byte to what it is"));
        }
        *byte = *new;
    }
    if new.len() > 0 {
        return Err(Error::new("a piece has more bytes than it says a place for"));
    }
    Ok(())
}

// ---- objects ------------------------------------------------------------------------------------

struct Changing<'a> {
    source: &'a Source<'a>,
    types: &'a Types,
    /// So many values may still come in. A few lines could otherwise fill the memory.
    left: usize,
    /// The structs that came from the pack's own JSON.
    ours: usize,
    /// How many values the largest struct has when it's empty.
    largest: OnceCell<usize>,
}

/// From so many structs of the pack's own on, it's reckoned beforehand how much they could be. `{}` is two letters in
/// the list, and hundreds of values in memory.
const MANY: usize = 1_000;

impl<'a> Changing<'a> {
    fn new(source: &'a Source<'a>, types: &'a Types, left: usize) -> Self {
        Self { source, types, left, ours: 0, largest: OnceCell::new() }
    }

    fn apply(&mut self, steps: &[Step], object: &mut Struct) -> Result<()> {
        for step in steps {
            match step {
                Step::Set { at, to } => {
                    let value = self.ours(&self.types.place(object, at)?, to)?;
                    fits_in(at, &value)?;
                    object.set(at, value)?;
                }
                Step::SetLike { at, like, but } => {
                    let value = self.like(like, but)?;
                    fits_in(at, &value)?;
                    object.set(at, value)?;
                }
                Step::Insert { at, to } => {
                    let place = self.types.place(object, at)?;
                    // A path to the list itself puts the element at its end.
                    let is_element = !matches!(at.steps().last(), Some(PathStep::Field(_)));
                    let element = if is_element { Some(place) } else { place.element() };
                    let element = element.ok_or_else(|| Error::new(format!("{} isn't a list", quoted(at))))?;
                    let value = self.ours(&element, to)?;
                    fits_in(at, &value)?;
                    object.insert(at, value)?;
                }
                Step::InsertLike { at, like, but } => {
                    let value = self.like(like, but)?;
                    fits_in(at, &value)?;
                    object.insert(at, value)?;
                }
                Step::Remove { at } => drop(object.remove(at)?),
            }
        }
        Ok(())
    }

    fn takes(&mut self, values: usize) -> Result<()> {
        let left = self.left.checked_sub(values);
        self.left = left.ok_or_else(|| Error::new("an object would have more in it than any of the game"))?;
        Ok(())
    }

    /// A value of the pack's own.
    fn ours(&mut self, place: &genesys::Place, json: &Json) -> Result<Value> {
        let structs = structs_in(json);
        self.ours += structs;
        if self.ours > MANY {
            self.takes(structs.saturating_mul(self.largest()))?;
            return Ok(self.types.from_json(place, json)?);
        }
        let value = self.types.from_json(place, json)?;
        self.takes(count(&value))?;
        Ok(value)
    }

    fn largest(&self) -> usize {
        let empty = |ty: &Arc<Type>| self.types.empty(ty.id()).map_or(0, |empty| count(&empty.into()));
        let is_struct = |ty: &&Arc<Type>| matches!(ty.native(), Native::Struct | Native::Object);
        *self.largest.get_or_init(|| self.types.iter().filter(is_struct).map(empty).max().unwrap_or(1))
    }

    fn like(&mut self, Place { of, at }: &Place, but: &[Step]) -> Result<Value> {
        let original = self.types.read_unchecked(&self.source.originals[*of])?;
        let mut value = original.get(at)?.clone();
        self.takes(count(&value))?;
        match &mut value {
            Value::Struct(object) => self.apply(but, object)?,
            _ if but.is_empty() => {}
            _ => return Err(Error::new(format!("{} isn't a struct, so nothing in it can be changed", quoted(at)))),
        }
        Ok(value)
    }
}

/// Whether an object isn't too deep with this value at the end of this path. One more for an element at a list's end.
fn fits_in(at: &Path, value: &Value) -> Result<()> {
    if at.steps().len() + 1 + depth(value) > DEEPEST {
        return Err(Error::new(format!("{}: an object would be deeper than any of the game", quoted(at))));
    }
    Ok(())
}

fn depth(value: &Value) -> usize {
    match value {
        Value::Struct(object) => 1 + object.fields().map(|(_, value)| depth(value)).max().unwrap_or_default(),
        Value::List(values) => 1 + values.iter().map(depth).max().unwrap_or_default(),
        _ => 0,
    }
}

fn structs_in(json: &Json) -> usize {
    match json {
        Json::Object(entries) => 1 + entries.values().map(structs_in).sum::<usize>(),
        Json::Array(values) => values.iter().map(structs_in).sum(),
        _ => 0,
    }
}

fn count(value: &Value) -> usize {
    match value {
        Value::Struct(object) => 1 + object.fields().map(|(_, value)| count(value)).sum::<usize>(),
        Value::List(values) => 1 + values.iter().map(count).sum::<usize>(),
        _ => 1,
    }
}

#[cfg(test)]
mod tests {
    use zenith_formats::genesys::{Field, Path, Storage};

    use super::*;

    const LIST: ResourceId = ResourceId(0x20);
    const INT: ResourceId = ResourceId(0x21);

    /// A type that has a list of its own kind.
    fn types() -> Types {
        let nested = Type::new(LIST, Native::Object, 24, 2).named("Nested").with_fields(vec![
            Field::new("Inside", LIST, 12, 4).stored(Storage::LIST_OF_POINTERS).counted_by(1),
            Field::new("Count", INT, 16, 4),
            Field::new("Number", INT, 20, 4),
        ]);
        [nested, Type::new(INT, Native::Integer, 4, 2)].into_iter().collect()
    }

    fn at(path: &str) -> Path {
        path.parse().unwrap()
    }

    fn changed(steps: &[Step], left: usize) -> Result<Struct> {
        let types = types();
        let mut object = types.empty(LIST).unwrap();
        let mut original = Resource::new(ResourceId(1), ResourceType::GENESYS_OBJECT, "");
        types.write(&object, &mut original)?;
        let source =
            Source { block: &|_| panic!(), originals: &[original], types: &|_| panic!(), layout: &|_, _| panic!() };
        Changing::new(&source, &types, left).apply(steps, &mut object)?;
        Ok(object)
    }

    #[test]
    fn it_stops_when_all_together_is_too_much() {
        let original = Resource::new(ResourceId(1), ResourceType::TEXTURE, vec![1; 60]).with_graphics(vec![2; 40]);
        let source =
            Source { block: &|_| panic!(), originals: &[original], types: &|_| panic!(), layout: &|_, _| panic!() };
        let all = vec![Made::Copy { of: 0 }; 3];
        assert_eq!(make_all(&all, &source, 300).unwrap().len(), 3);
        let error = make_all(&all, &source, 299).unwrap_err().to_string();
        assert!(error.contains("more to make"), "{error}");
        // Before the ones behind it are made: the last here has no original.
        let more = [all, vec![Made::Copy { of: 1 }]].concat();
        assert!(make_all(&more, &source, 299).unwrap_err().to_string().contains("more to make"));
    }

    /// Each step puts something into what the last one made.
    #[test]
    fn an_object_gets_no_deeper_than_can_be_written() {
        let deeper = |depth: usize| -> Vec<Step> {
            let path = |n: usize| at(&["Inside"].into_iter().chain((0..n).map(|_| "[0].Inside")).collect::<String>());
            (0..depth).map(|n| Step::Insert { at: path(n), to: serde_json::json!({}) }).collect()
        };
        types().to_main(&changed(&deeper(50), MOST_VALUES).unwrap()).unwrap();
        let error = changed(&deeper(100), MOST_VALUES).unwrap_err().to_string();
        assert!(error.contains("deeper than any"), "{error}");
    }

    #[test]
    fn values_of_the_packs_own_are_counted_too() {
        let to = Json::Array(vec![serde_json::json!({}); 1_001]);
        let steps = [Step::Set { at: at("Inside"), to }];
        // Three values each: itself, its list and its number.
        changed(&steps, 3_003).unwrap();
        assert!(changed(&steps, 3_002).unwrap_err().to_string().contains("more in it than any"));
        let few = [Step::Set { at: at("Inside"), to: serde_json::json!([{}, {}]) }];
        changed(&few, 7).unwrap();
        assert!(changed(&few, 6).is_err());
        let like = Place { of: 0, at: at("Inside") };
        assert!(changed(&[Step::SetLike { at: at("Inside"), like, but: vec![] }], 0).is_err());
    }
}
