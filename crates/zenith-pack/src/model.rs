//! Models from a stranger, read whole before the game gets them.
//!
//! The game believes a model every number in it: an index beyond the last corner, or a bone that isn't there, and the
//! graphics chip reads something else's memory. So there's exactly one form here, the one that Zenith writes, and
//! **whatever isn't in that form is refused.** Nothing is repaired or guessed. Each place in the file follows from the
//! counts before it, so no two things can lie in the same bytes, and nothing can hide between them.
//!
//! No memory is taken for anything that a model says about itself.

use zenith_formats::{Import, Resource, ResourceId, ResourceType as Kind};

use crate::make::BONES;
use crate::measured::{ball_around, box_around};
use crate::{Error, Result, WORD};

/// Larger ones than any of the game's cars has: 23 meshes, 673,400 indices, and 6 renderables for one part.
const MOST_MESHES: usize = 64;
const MOST_INDICES: usize = 1_000_000;
const MOST_RENDERABLES: u8 = 8;
/// The states that a part of a car can be in: up to five by how far away it is, one more, and its shadow.
const MOST_STATES: u8 = 7;
/// Only the first ones have a distance, each its own.
const WITH_A_DISTANCE: u8 = 5;
/// So much the game has room for in a car's file. Here it's for all models of a pack together.
const ROOM: usize = 32 << 20;

/// Where 16 bits reach, in metres, and what stands for that.
const REACH: f64 = 10.0;
const ONE: f64 = 32767.0;
/// How far something may stick out of the box or the ball around it, in metres. Zenith measures before it rounds.
const OUTSIDE: f64 = 0.01;
/// The largest number that 16 bits have as a fraction. Nothing in a corner needs a larger one.
const LARGEST: f32 = 65504.0;
/// Between two rows of triangles, among the indices.
const RESTART: u16 = 0xFFFF;

// ---- what a corner has in it --------------------------------------------------------------------

/// How the corners of a mesh are stored. The shader of its material says so, and that one's in the player's game.
#[derive(Clone, Debug, PartialEq)]
pub struct Layout {
    /// What has to be looked at, each with its place in a corner.
    elements: Vec<(usize, Element)>,
    /// Every element with all that's said of it, also the ones that can be any number: what it is and which one of
    /// those, how it's stored and where. In order, because the game's own aren't always. Two shaders only want the same
    /// corners if all of it is the same.
    all: Vec<[u8; ELEMENT]>,
    /// The size of a corner, in bytes.
    stride: usize,
}

/// So many bytes say what there is to know about one.
const ELEMENT: usize = 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Element {
    /// Three numbers of 16 bits, and a fourth.
    Place,
    /// Which way a surface faces, as a quaternion of 16 bits each.
    Facing,
    /// Four numbers of bones.
    Bones,
    /// How much each of them moves the corner.
    Weights,
    /// So many fractions of 32 bits.
    Floats(usize),
    /// So many of 16 bits.
    Halves(usize),
}

impl Layout {
    /// How many bytes each corner has.
    pub fn stride(&self) -> usize {
        self.stride
    }

    /// Reads one of the game's (`VertexDescriptor`).
    pub fn read(resource: &Resource) -> Result<Self> {
        if resource.kind() != Kind::VERTEX_DESCRIPTOR {
            return Err(Error::new(format!("a {} doesn't say what a corner has in it", resource.kind())));
        }
        let data = Data(resource.data()?);
        let unknown = || Error::new("nobody knows what the corners for this shader have in them");
        let count = data.u32(0x0C)?;
        if !(1..=32).contains(&count) {
            return Err(unknown());
        }
        let (mut elements, mut all) = (Vec::new(), Vec::new());
        let mut stride = None;
        for n in 0..count as usize {
            let at = 0x10 + ELEMENT * n;
            all.push(data.array(at)?);
            let what = data.u8(at)?;
            let [format, offset, size] = [data.u32(at + 4)?, data.u32(at + 8)?, data.u32(at + 16)?];
            // Direct3D's numbers for them. What has no fraction in it can be any number, but for places and bones.
            let (length, element) = match (what, format) {
                (1, 13) => (8, Some(Element::Place)),
                (1, _) => return Err(unknown()),
                (9 | 10, 13) => (8, Some(Element::Facing)),
                (13, 28 | 30) => (4, Some(Element::Bones)),
                (14, 28 | 30) => (4, Some(Element::Weights)),
                (13 | 14, _) => return Err(unknown()),
                (3..=17, 2) => (16, Some(Element::Floats(4))),
                (3..=17, 6) => (12, Some(Element::Floats(3))),
                (3..=17, 16) => (8, Some(Element::Floats(2))),
                (3..=17, 10) => (8, Some(Element::Halves(4))),
                (3..=17, 34) => (4, Some(Element::Halves(2))),
                (3..=17, 13) => (8, None),
                (3..=17, 28 | 30) => (4, None),
                _ => return Err(unknown()),
            };
            // Each says the size of a whole corner again.
            if !(16..=256).contains(&size) || offset > size - length || stride.is_some_and(|stride| stride != size) {
                return Err(unknown());
            }
            stride = Some(size);
            elements.extend(element.map(|element| (offset as usize, element)));
        }
        if elements.iter().filter(|(_, element)| *element == Element::Place).count() != 1 {
            return Err(unknown());
        }
        elements.sort_unstable_by_key(|(at, _)| *at);
        all.sort_unstable();
        Ok(Self { elements, all, stride: stride.ok_or_else(unknown)? as usize })
    }
}

/// Looks at one corner, and says where it is.
fn look_at(corner: &[u8], layout: &Layout) -> Result<[f64; 3]> {
    let corner = Data(corner);
    let mut place = [0.0; 3];
    for (at, element) in &layout.elements {
        match *element {
            Element::Place => place = place_of(corner.0, *at)?,
            Element::Facing => {
                let mut length = 0.0;
                for n in 0..4 {
                    let part = f64::from(corner.i16(at + 2 * n)?) / ONE;
                    length += part * part;
                }
                // The game makes it as long as 1, and with nothing it can't.
                if length < 0.25 {
                    return Err(Error::new("a corner of the model faces nowhere"));
                }
            }
            Element::Bones => {
                if corner.array::<4>(*at)?.iter().any(|bone| *bone >= BONES) {
                    return Err(Error::new("a corner of the model hangs on a bone that no car has"));
                }
            }
            // The program for the corners takes any.
            Element::Weights => {}
            Element::Floats(count) => {
                for n in 0..count {
                    is_a_number(corner.f32(at + 4 * n)?)?;
                }
            }
            Element::Halves(count) => {
                for n in 0..count {
                    // With all of these set, it's infinite or none.
                    if corner.u16(at + 2 * n)? & 0x7C00 == 0x7C00 {
                        return Err(no_number());
                    }
                }
            }
        }
    }
    Ok(place)
}

/// Where a corner is, in metres.
fn place_of(corner: &[u8], at: usize) -> Result<[f64; 3]> {
    // The lowest number stands for the same as the one above it.
    let along = |n: usize| -> Result<f64> { Ok(f64::from(Data(corner).i16(at + 2 * n)?).max(-ONE) / ONE * REACH) };
    Ok([along(0)?, along(1)?, along(2)?])
}

fn is_a_number(value: f32) -> Result<()> {
    if value.is_finite() && value.abs() <= LARGEST { Ok(()) } else { Err(no_number()) }
}

fn no_number() -> Error {
    Error::new("something in the model is no number, or one that's far too large")
}

// ---- models -------------------------------------------------------------------------------------

/// Reads the models of one pack, one after the other.
#[derive(Debug)]
pub struct Models {
    /// How many bytes for the graphics chip the rest may still have.
    room: usize,
}

impl Default for Models {
    fn default() -> Self {
        Self { room: ROOM }
    }
}

impl Models {
    /// Whether a model (`Renderable`) is one that the game can have. `layout` says how the corners of what has this
    /// material are stored.
    pub fn check(&mut self, resource: &Resource, mut layout: impl FnMut(ResourceId) -> Result<Layout>) -> Result<()> {
        is_a(resource, Kind::RENDERABLE)?;
        let data = Data(resource.data()?);
        self.room = self.room.checked_sub(resource.graphics()?.len()).ok_or_else(|| {
            Error::new(format!("the models of this {WORD} are larger together than what the game has room for"))
        })?;
        let ball = Ball::read(data)?;
        let mut indices = 0;
        for mesh in meshes_of(resource)? {
            indices += mesh.indices.len() / 2;
            if indices > MOST_INDICES {
                return Err(Error::new("a model has more triangles than any car can have"));
            }
            mesh.check(&layout(mesh.material)?, &ball)?;
        }
        Ok(())
    }
}

/// Takes a model apart, if everything in it is where Zenith and the game put it. What its numbers mean isn't looked at.
fn meshes_of(resource: &Resource) -> Result<Vec<Mesh<'_>>> {
    let (data, graphics) = (Data(resource.data()?), Data(resource.graphics()?));
    let count = usize::from(data.u16(0x12)?);
    if !(1..=MOST_MESHES).contains(&count) {
        return Err(Error::new(format!("a model has from 1 to {MOST_MESHES} parts, and this has {count}")));
    }
    data.bytes(0, first(count))?;
    data.has(0x10, &header(count))?;
    data.ends_at(place(count, count))?;
    points_at(resource.imports()?, (0..count).map(|n| place(count, n) + 0x20))?;
    let mut end = 0;
    let meshes = resource.imports()?.iter().enumerate();
    let meshes = meshes.map(|(n, import)| Mesh::read(data, place(count, n), graphics, &mut end, import.id));
    let meshes = meshes.collect::<Result<Vec<_>>>()?;
    let whole = end.next_multiple_of(128);
    graphics.has_nothing(end, whole)?;
    graphics.ends_at(whole)?;
    Ok(meshes)
}

const TABLE: usize = 0x20;
const MESH: usize = 0x60;

/// Where the first of so many meshes is, and any other.
fn first(count: usize) -> usize {
    (TABLE + 4 * count).next_multiple_of(16)
}

fn place(count: usize, n: usize) -> usize {
    first(count) + MESH * n
}

/// What stands between the ball and the first mesh.
fn header(count: usize) -> Vec<u8> {
    let mut header = vec![12, 0];
    header.extend((count as u16).to_le_bytes());
    header.extend(numbers(&[TABLE]));
    header.extend([0, 0xFF, 0, 0, 0, 0, 0, 0]);
    header.extend((0..count).flat_map(|n| numbers(&[place(count, n)])));
    header.resize(first(count) - 0x10, 0);
    header
}

fn numbers(numbers: &[usize]) -> Vec<u8> {
    numbers.iter().flat_map(|number| (*number as u32).to_le_bytes()).collect()
}

struct Mesh<'a> {
    material: ResourceId,
    bounds: [u8; 16],
    /// 16 bits each.
    indices: &'a [u8],
    /// Filled up to a multiple of 16 bytes.
    corners: &'a [u8],
}

impl<'a> Mesh<'a> {
    /// `end` is where the graphics of the one before end, and then where this one's do.
    fn read(data: Data, at: usize, graphics: Data<'a>, end: &mut usize, material: ResourceId) -> Result<Self> {
        let count = data.u32(at + 0x1C)? as usize;
        if !(1..=MOST_INDICES).contains(&count) {
            return Err(Error::new("a part of the model has no triangles, or more than any car can have"));
        }
        let mut next = |size: usize| -> Result<(usize, &'a [u8])> {
            let start = end.next_multiple_of(32);
            graphics.has_nothing(*end, start)?;
            let bytes = graphics.bytes(start, size)?;
            *end = start + size;
            Ok((start, bytes))
        };
        let index_size = (2 * count).next_multiple_of(16);
        let (index_at, indices) = next(index_size)?;
        let corner_size = data.u32(at + 0x58)? as usize;
        if corner_size == 0 || !corner_size.is_multiple_of(16) {
            return Err(not_the_form());
        }
        let (corner_at, corners) = next(corner_size)?;
        data.has(at + 0x10, &record(at, count, [index_at, index_size], [corner_at, corner_size]))?;
        let (indices, rest) = indices.split_at(2 * count);
        Data(rest).has_nothing(0, rest.len())?;
        Ok(Self { material, bounds: data.array(at)?, indices, corners })
    }

    fn check(&self, layout: &Layout, ball: &Ball) -> Result<()> {
        let bounds = Bounds::read(self.bounds)?;
        let count = self.count(layout)?;
        let numbers = self.indices.as_chunks().0.iter().map(|index| u16::from_le_bytes(*index));
        if numbers.into_iter().any(|index| index != RESTART && usize::from(index) >= count) {
            return Err(Error::new("a triangle of the model has a corner that isn't there"));
        }
        for corner in self.corners.chunks_exact(layout.stride) {
            let place = look_at(corner, layout)?;
            if !bounds.holds(place) || !ball.holds(place) {
                return Err(Error::new("a part of the model is outside of the box or the ball that it says it's in"));
            }
        }
        Ok(())
    }
}

/// What stands behind the box of a mesh at this place: triangles in rows, from corner 0 on, so many indices, and where
/// both are with their sizes. Where it points at its material, there's nothing.
fn record(at: usize, count: usize, indices: [usize; 2], corners: [usize; 2]) -> Vec<u8> {
    let mut record = numbers(&[5, 0, 0, count, 0]);
    record.extend([0, 1, 0, 4]);
    record.extend(numbers(&[at + 0x30, at + 0x48, 0, 1, 3, indices[0], indices[1], 2]));
    record.extend(numbers(&[0, 1, 2, corners[0], corners[1], 0]));
    record
}

// ---- parts that move ----------------------------------------------------------------------------

/// These parts of a model of the game's, each corner moved by so many steps along each axis, as Zenith writes them:
/// see [`Made::Moved`](crate::Made::Moved). `layout` is as for [`Models::check`].
pub fn moved(
    original: &Resource,
    meshes: &[u16],
    by: [i16; 3],
    mut layout: impl FnMut(ResourceId) -> Result<Layout>,
) -> Result<Resource> {
    is_a(original, Kind::RENDERABLE)?;
    let theirs = meshes_of(original)?;
    let count = meshes.len();
    if !(1..=theirs.len()).contains(&count) || !meshes.is_sorted_by(|one, next| one < next) {
        return Err(Error::new("it has to name the parts that move, each once and in their order"));
    }
    let (mut records, mut graphics, mut imports, mut places) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for (n, mesh) in meshes.iter().enumerate() {
        let missing = || Error::new(format!("part {mesh} of a model would move, and it only has {}", theirs.len()));
        let mesh = theirs.get(usize::from(*mesh)).ok_or_else(missing)?;
        let layout = layout(mesh.material)?;
        let (corners, own) = mesh.moved(by, &layout)?;
        let mut add = |bytes: &[u8]| -> [usize; 2] {
            graphics.resize(graphics.len().next_multiple_of(32), 0);
            let at = graphics.len();
            graphics.extend(bytes);
            graphics.resize(graphics.len().next_multiple_of(16), 0);
            [at, graphics.len() - at]
        };
        let (index_place, corner_place) = (add(mesh.indices), add(&corners));
        let at = place(count, n);
        records.extend(box_around(&own).unwrap_or(mesh.bounds));
        records.extend(record(at, mesh.indices.len() / 2, index_place, corner_place));
        imports.push(Import::pointer(mesh.material, at as u32 + 0x20));
        places.extend(own);
    }
    graphics.resize(graphics.len().next_multiple_of(128), 0);
    let (center, radius) = ball_around(&places).ok_or_else(|| Error::new("the parts that move have no corners"))?;
    let mut data: Vec<u8> = center.into_iter().chain([radius]).flat_map(f32::to_le_bytes).collect();
    data.extend(header(count));
    data.extend(records);
    Ok(Resource::new(original.id(), Kind::RENDERABLE, data).with_graphics(graphics).with_imports(imports))
}

impl Mesh<'_> {
    /// How many corners it has.
    fn count(&self, layout: &Layout) -> Result<usize> {
        let corners = self.corners.chunks_exact(layout.stride);
        // It's filled up to a multiple of 16. With more left than that, its corners have another size.
        if corners.remainder().len() >= 16 || corners.remainder().iter().any(|byte| *byte != 0) {
            return Err(Error::new("the corners of the model aren't what the shader of its material reads"));
        }
        Ok(corners.len())
    }

    /// Its corners after they moved, and where they are then.
    fn moved(&self, by: [i16; 3], layout: &Layout) -> Result<(Vec<u8>, Vec<[f64; 3]>)> {
        self.count(layout)?;
        let at = |wanted: Element| layout.elements.iter().find(|(_, element)| *element == wanted).map(|(at, _)| *at);
        let place = at(Element::Place).ok_or_else(not_the_form)?;
        let bones = at(Element::Bones).zip(at(Element::Weights));
        let mut corners = self.corners.to_vec();
        let mut places = Vec::new();
        for corner in corners.chunks_exact_mut(layout.stride) {
            for (n, by) in by.iter().enumerate() {
                let at = place + 2 * n;
                let new = Data(corner).i16(at)?.checked_add(*by);
                let new = new.ok_or_else(|| Error::new("a part of a model would move further than a car reaches"))?;
                corner[at..at + 2].copy_from_slice(&new.to_le_bytes());
            }
            places.push(place_of(corner, place)?);
            if let Some((bones, weights)) = bones {
                let moves = moving(Data(corner).array(weights)?);
                for (bone, _) in corner[bones..bones + 4].iter_mut().zip(moves).filter(|(_, moves)| !moves) {
                    if *bone >= BONES {
                        *bone = 0;
                    }
                }
            }
        }
        Ok((corners, places))
    }
}

/// Which of its four bones move a corner. The game's program doesn't read the first weight: it takes what the others
/// leave. With no weight at all, nothing says that any does.
fn moving(weights: [u8; 4]) -> [bool; 4] {
    let [first, others @ ..] = weights;
    if weights == [0; 4] {
        return [false; 4];
    }
    let is_rest = others.iter().map(|weight| u32::from(*weight)).sum::<u32>() != 255;
    [first != 0 || is_rest, others[0] != 0, others[1] != 0, others[2] != 0]
}

// ---- what's around them -------------------------------------------------------------------------

/// The box around a mesh, which isn't turned. The game leaves out what isn't in the picture by it.
struct Bounds {
    center: [f64; 3],
    half: [f64; 3],
}

impl Bounds {
    fn read(bytes: [u8; 16]) -> Result<Self> {
        let data = Data(&bytes);
        data.has(12, &[126, 0, 0, 0])?;
        // The upper half of a fraction of 32 bits: how far the three numbers of the center reach.
        let reach = match data.u16(2)? {
            0x4000 => 2.0,
            0x4080 => 4.0,
            0x4100 => 8.0,
            0x4180 => 16.0,
            _ => return Err(not_the_form()),
        };
        let unit = match bytes[11] {
            exponent @ 128..=131 => f64::from(1u32 << (exponent - 127)) / 256.0,
            _ => return Err(not_the_form()),
        };
        let center = |at| -> Result<f64> { Ok(f64::from(data.i16(at)?) / 32768.0 * reach) };
        Ok(Self {
            center: [center(0)?, center(6)?, center(4)?],
            half: [bytes[10], bytes[9], bytes[8]].map(|side| f64::from(side) * unit),
        })
    }

    fn holds(&self, place: [f64; 3]) -> bool {
        (0..3).all(|n| (place[n] - self.center[n]).abs() <= self.half[n] + OUTSIDE)
    }
}

/// The ball around all of a model.
struct Ball {
    center: [f64; 3],
    radius: f64,
}

impl Ball {
    fn read(data: Data) -> Result<Self> {
        let mut numbers = [0.0; 4];
        for (n, number) in numbers.iter_mut().enumerate() {
            *number = f64::from(data.f32(4 * n)?);
        }
        let [x, y, z, radius] = numbers;
        // Said so that what's no number is refused as well.
        if [x, y, z].iter().all(|part| part.abs() <= REACH) && (0.0..=2.0 * REACH).contains(&radius) {
            Ok(Self { center: [x, y, z], radius })
        } else {
            Err(no_number())
        }
    }

    fn holds(&self, place: [f64; 3]) -> bool {
        let [x, y, z] = [0, 1, 2].map(|n| place[n] - self.center[n]);
        let far = self.radius + OUTSIDE;
        x * x + y * y + z * z <= far * far
    }
}

/// Whether a list of what's drawn of a part and when (`Model`) is one that the game can have. What it points at has to
/// be looked at as well.
pub fn check_states(resource: &Resource) -> Result<()> {
    is_a(resource, Kind::MODEL)?;
    const HEADER: usize = 0x1C;
    let data = Data(resource.data()?);
    let [shown, _, states, _, distances] = data.array(0x14)?;
    if !(1..=MOST_RENDERABLES).contains(&shown) || !(1..=MOST_STATES).contains(&states) {
        return Err(Error::new("a part of a car has no model, or more of them than any of the game's"));
    }
    // Whoever goes by the distances would else read states that aren't there. It's like this in every car of the game.
    if distances != states.min(WITH_A_DISTANCE) {
        return Err(Error::new("a part of a car has other distances than its states need"));
    }
    let [renderables, ends] = [shown, distances].map(usize::from);
    let distances_at = (HEADER + usize::from(states)).next_multiple_of(4);
    let shown_at = distances_at + 4 * ends;
    let end = shown_at + 4 * renderables;
    for (n, place) in [shown_at, HEADER, distances_at].into_iter().enumerate() {
        data.has(4 * n, &(place as u32).to_le_bytes())?;
    }
    data.has(0x10, &[0; 4])?;
    data.has(0x14, &[shown, 0, states, 5, distances, 0, 0, 0])?;
    // A state shows one of them, or nothing.
    if data.bytes(HEADER, states.into())?.iter().any(|state| *state != 0xFF && *state >= shown) {
        return Err(Error::new("a part of a car would show a model that isn't there"));
    }
    data.has_nothing(HEADER + usize::from(states), distances_at)?;
    for at in (0..ends).map(|n| distances_at + 4 * n).chain([0x0C]) {
        // In metres, squared. Said so that what's no number is refused as well.
        if !(0.0..=1e9).contains(&data.f32(at)?) {
            return Err(no_number());
        }
    }
    // The game writes addresses there.
    data.has_nothing(shown_at, end.next_multiple_of(16))?;
    data.ends_at(end.next_multiple_of(16))?;
    points_at(resource.imports()?, (0..renderables).map(|n| shown_at + 4 * n))
}

fn is_a(resource: &Resource, kind: Kind) -> Result<()> {
    if resource.kind() == kind { Ok(()) } else { Err(Error::new(format!("a {} isn't a {kind}", resource.kind()))) }
}

/// Whether it points at others from exactly these places, in this order.
fn points_at(imports: &[Import], places: impl ExactSizeIterator<Item = usize>) -> Result<()> {
    let is_alike = imports.len() == places.len()
        && imports.iter().zip(places).all(|(import, place)| !import.handle && import.offset as usize == place);
    if is_alike { Ok(()) } else { Err(not_the_form()) }
}

fn not_the_form() -> Error {
    Error::new("a model isn't laid out as Zenith writes them")
}

// ---- bytes --------------------------------------------------------------------------------------

/// Bytes from a stranger: what isn't there is an error.
#[derive(Clone, Copy)]
struct Data<'a>(&'a [u8]);

impl<'a> Data<'a> {
    fn bytes(self, at: usize, size: usize) -> Result<&'a [u8]> {
        let end = at.checked_add(size);
        end.and_then(|end| self.0.get(at..end)).ok_or_else(|| Error::new("a model is cut off"))
    }

    fn array<const N: usize>(self, at: usize) -> Result<[u8; N]> {
        Ok(self.bytes(at, N)?.try_into().expect("as many as were asked for"))
    }

    fn u8(self, at: usize) -> Result<u8> {
        self.array(at).map(|[byte]| byte)
    }

    fn u16(self, at: usize) -> Result<u16> {
        self.array(at).map(u16::from_le_bytes)
    }

    fn i16(self, at: usize) -> Result<i16> {
        self.array(at).map(i16::from_le_bytes)
    }

    fn u32(self, at: usize) -> Result<u32> {
        self.array(at).map(u32::from_le_bytes)
    }

    fn f32(self, at: usize) -> Result<f32> {
        self.array(at).map(f32::from_le_bytes)
    }

    fn has(self, at: usize, wanted: &[u8]) -> Result<()> {
        if self.bytes(at, wanted.len())? == wanted { Ok(()) } else { Err(not_the_form()) }
    }

    /// Whether there are only zeros between these two places.
    fn has_nothing(self, from: usize, to: usize) -> Result<()> {
        if self.bytes(from, to - from)?.iter().all(|byte| *byte == 0) { Ok(()) } else { Err(not_the_form()) }
    }

    fn ends_at(self, end: usize) -> Result<()> {
        if self.0.len() == end { Ok(()) } else { Err(not_the_form()) }
    }
}
