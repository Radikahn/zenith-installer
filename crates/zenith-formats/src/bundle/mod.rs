//! Bundles: `.BNDL` / `.BUNDLE` / `.BIN` files, "bnd2" version 5, PC.
//!
//! A bundle is a list of resources (usually sorted by stream and ID). Each has a 64-bit ID, a
//! type and up to four blocks of memory. On PC only two are used: the main one, and one for what
//! goes to the graphics chip. A resource can point at others: those imports are a table at the end
//! of its main block, which this module takes off when it reads and puts back when it writes.

mod directory;
mod pack;
mod resource;

use std::collections::BTreeSet;
use std::ops::Range;
use std::path::Path;

use bytes::Bytes;
use rayon::prelude::*;

pub use directory::{BundleVersion, Directory, Entry};
pub use resource::{Import, Main, Resource};

use crate::{Error, ResourceId, ResourceType, Result, Warning};

const MEMORIES: usize = 4;
const MAIN: usize = 0;
const GRAPHICS: usize = 1;
/// The upper four bits of a size are something else, usually the alignment as a power of two.
const SIZE: u32 = 0x0FFF_FFFF;
/// In a bundle that isn't packed, data is used where it lies, so it's aligned: powers of two.
const UNPACKED_ALIGNMENT: [u32; MEMORIES] = [4, 7, 7, 7];

bitflags::bitflags! {
    /// What a bundle says about itself. Bits without a name are kept.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    pub struct BundleFlags: u32 {
        const COMPRESSED = 0x01;
        const DEBUG_DATA = 0x02;
        const NON_ASYNC_FIXUP = 0x04;
        const MULTISTREAM = 0x08;
        const DELTA = 0x10;
        const DEFAULT_RESOURCE = 0x20;
        const _ = !0;
    }
}

/// A whole bundle in memory: to change, to write, to take many resources from.
///
/// Resources are always sorted by stream and then by ID, as the game needs them, because it looks
/// them up by halving. Their data stays packed until you ask for it, and what you don't change
/// is written back as it was.
///
/// There are two ways to read one:
///
/// - [`read`](Self::read) is strict: it only takes a bundle that [`write`](Self::write) gives
///   back byte for byte. All bundles by the game's makers are like that, in later versions too.
/// - [`read_tolerant`](Self::read_tolerant) is for the files of other tools. It takes everything
///   that can be understood, and says what isn't in the usual form. Writing brings it into that form.
///
/// ```no_run
/// use zenith_formats::{Bundle, ResourceType};
///
/// # fn changed(data: &[u8]) -> Vec<u8> { data.to_vec() }
/// # fn main() -> zenith_formats::Result<()> {
/// let mut bundle = Bundle::read("VEHICLES/VEHICLELIST.BNDL")?;
/// let cars = bundle.only_mut(ResourceType::VEHICLE_LIST)?;
/// let data = changed(cars.data()?);
/// cars.set_data(data)?;
/// bundle.write("somewhere/else/VEHICLELIST.BNDL")?;
/// # Ok(())
/// # }
/// ```
#[derive(Clone, Debug)]
pub struct Bundle {
    pub version: BundleVersion,
    pub flags: BundleFlags,
    /// The names of the four streams, such as `GRAPHICS`. Empty where there is none.
    pub streams: [String; MEMORIES],
    pub default_id: ResourceId,
    pub default_stream: i32,
    /// What follows the resources, such as a table of names or a build label. Kept verbatim for
    /// byte-for-byte round trips.
    pub trailer: Bytes,
    /// Sorted by stream and ID (unless an unsorted version 3 bundle was read).
    resources: Vec<Resource>,
}

impl Default for Bundle {
    fn default() -> Self {
        Self::new()
    }
}

/// Where everything goes in the file of a bundle.
struct Layout {
    /// The header and the list of resources.
    front: Vec<u8>,
    /// The blocks that aren't empty, in the order of the file.
    blocks: Vec<(u64, Bytes)>,
    trailer_at: u64,
}

impl Bundle {
    /// An empty version 5 bundle, packed, with one stream that has no name.
    pub fn new() -> Self {
        Self {
            version: BundleVersion::V5,
            flags: BundleFlags::COMPRESSED,
            streams: Default::default(),
            default_id: ResourceId(0),
            default_stream: -1,
            trailer: Bytes::new(),
            resources: Vec::new(),
        }
    }

    fn is_sorted(&self) -> bool {
        true
    }

    /// The stream names for version 5 bundles, or `None` for bundles without that header field.
    pub fn stream_names(&self) -> Option<&[String; MEMORIES]> {
        match self.version {
            BundleVersion::V5 => Some(&self.streams),
        }
    }

    /// The default resource `(id, stream)` for version 5 bundles, or `None` for bundles without
    /// those header fields.
    pub fn default_resource(&self) -> Option<(ResourceId, i32)> {
        match self.version {
            BundleVersion::V5 => Some((self.default_id, self.default_stream)),
        }
    }

    // ---- finding things -------------------------------------------------------------------

    pub fn len(&self) -> usize {
        self.resources.len()
    }

    pub fn is_empty(&self) -> bool {
        self.resources.is_empty()
    }

    /// All resources, sorted by stream and ID.
    pub fn iter(&self) -> std::slice::Iter<'_, Resource> {
        self.resources.iter()
    }

    /// To change many resources. Change what's in them, but don't put others in their places.
    pub fn iter_mut(&mut self) -> std::slice::IterMut<'_, Resource> {
        self.resources.iter_mut()
    }

    /// The resource with this ID. A bundle can have it in more than one stream, and then this is
    /// the first; [`get_in`](Self::get_in) takes the stream too.
    pub fn get(&self, id: ResourceId) -> Option<&Resource> {
        self.position(id).map(|at| &self.resources[at])
    }

    pub fn get_mut(&mut self, id: ResourceId) -> Option<&mut Resource> {
        self.position(id).map(|at| &mut self.resources[at])
    }

    pub fn get_in(&self, stream: u8, id: ResourceId) -> Option<&Resource> {
        self.search(stream, id).ok().map(|at| &self.resources[at])
    }

    pub fn get_in_mut(&mut self, stream: u8, id: ResourceId) -> Option<&mut Resource> {
        self.search(stream, id).ok().map(|at| &mut self.resources[at])
    }

    /// Like [`get`](Self::get), with an error that says what's missing.
    pub fn require(&self, id: ResourceId) -> Result<&Resource> {
        self.get(id).ok_or_else(|| Error::missing("it isn't in this bundle").in_resource(id))
    }

    pub fn contains(&self, id: ResourceId) -> bool {
        self.position(id).is_some()
    }

    pub fn of_type(&self, kind: ResourceType) -> impl Iterator<Item = &Resource> {
        self.resources.iter().filter(move |resource| resource.kind() == kind)
    }

    /// The only resource of this type. It's an error if there is none, or more than one.
    pub fn only(&self, kind: ResourceType) -> Result<&Resource> {
        self.position_of_only(kind).map(|at| &self.resources[at])
    }

    pub fn only_mut(&mut self, kind: ResourceType) -> Result<&mut Resource> {
        self.position_of_only(kind).map(|at| &mut self.resources[at])
    }

    fn position_of_only(&self, kind: ResourceType) -> Result<usize> {
        let mut found = (0..self.len()).filter(|at| self.resources[*at].kind() == kind);
        match (found.next(), found.count()) {
            (Some(at), 0) => Ok(at),
            (None, _) => Err(Error::missing(format!("there is no {kind} in this bundle"))),
            (_, more) => Err(Error::mismatch(format!("expected one {kind} in this bundle, found {}", more + 1))),
        }
    }

    fn position(&self, id: ResourceId) -> Option<usize> {
        if !self.is_sorted() {
            return self.resources.iter().position(|resource| resource.id() == id);
        }
        let mut from = 0;
        while let Some(first) = self.resources.get(from) {
            match self.search(first.stream(), id) {
                Ok(at) => return Some(at),
                // On to the next stream that has something in it.
                Err(_) => from = self.resources.partition_point(|resource| resource.stream() <= first.stream()),
            }
        }
        None
    }

    fn search(&self, stream: u8, id: ResourceId) -> Result<usize, usize> {
        if !self.is_sorted() {
            return self
                .resources
                .iter()
                .position(|resource| key(resource) == (stream, id))
                .ok_or(self.resources.len());
        }
        self.resources.binary_search_by_key(&(stream, id), key)
    }

    // ---- changing -------------------------------------------------------------------------

    /// Puts a resource where it belongs. There can't be another with its ID in the same stream.
    pub fn add(&mut self, resource: Resource) -> Result<&mut Resource> {
        let (stream, id) = key(&resource);
        if usize::from(stream) >= MEMORIES {
            return Err(Error::invalid(format!("a bundle has four streams, 0 to 3, but not {stream}")).in_resource(id));
        }
        if !self.is_sorted() {
            if self.resources.iter().any(|each| key(each) == (stream, id)) {
                return Err(Error::invalid(format!("there is one already in stream {stream}")).in_resource(id));
            }
            self.resources.push(resource);
            return Ok(self.resources.last_mut().expect("just pushed"));
        }
        match self.search(stream, id) {
            Ok(_) => Err(Error::invalid(format!("there is one already in stream {stream}")).in_resource(id)),
            Err(at) => {
                self.resources.insert(at, resource);
                Ok(&mut self.resources[at])
            }
        }
    }

    /// Takes a resource out, and gives it back if it was there.
    pub fn remove(&mut self, stream: u8, id: ResourceId) -> Option<Resource> {
        self.search(stream, id).ok().map(|at| self.resources.remove(at))
    }

    /// Takes out all resources for which `keep` says no.
    pub fn retain(&mut self, keep: impl FnMut(&Resource) -> bool) {
        self.resources.retain(keep);
    }

    // ---- reading --------------------------------------------------------------------------

    /// Reads a file that has the form of Most Wanted's own. See the two ways above.
    pub fn read(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref();
        read_file(path).and_then(Self::from_bytes).map_err(|error| error.in_file(path))
    }

    /// Like [`read`](Self::read), from the bytes of a file. Accepts Most Wanted (`bnd2` version 5)
    /// only.
    pub fn from_bytes(file: impl Into<Bytes>) -> Result<Self> {
        Self::strict_from_bytes(file.into(), BundleVersion::V5)
    }

    fn strict_from_bytes(file: Bytes, expected: BundleVersion) -> Result<Self> {
        let (bundle, warnings) = Self::arrange(file, expected)?;
        if warnings.is_empty() {
            return Ok(bundle);
        }
        let reasons: Vec<_> = warnings.iter().map(Warning::to_string).collect();
        Err(Error::unsupported(format!(
            "this bundle isn't in the form that the game's own have, so it couldn't be written back the same: {}. \
             Another tool wrote it. It can be read in the tolerant way",
            reasons.join("; ")
        )))
    }

    /// Reads what can be understood, and says what isn't in the usual form. Accepts Most Wanted
    /// (`bnd2` version 5) only.
    pub fn read_tolerant(path: impl AsRef<Path>) -> Result<(Self, Vec<Warning>)> {
        let path = path.as_ref();
        read_file(path).and_then(Self::tolerant_from_bytes).map_err(|error| error.in_file(path))
    }

    /// Like [`read_tolerant`](Self::read_tolerant), from the bytes of a file. Accepts Most Wanted
    /// (`bnd2` version 5) only.
    pub fn tolerant_from_bytes(file: impl Into<Bytes>) -> Result<(Self, Vec<Warning>)> {
        Self::tolerant_from_bytes_version(file.into(), BundleVersion::V5)
    }

    fn tolerant_from_bytes_version(file: Bytes, expected: BundleVersion) -> Result<(Self, Vec<Warning>)> {
        let (mut bundle, mut warnings) = Self::arrange(file, expected)?;
        warnings.par_extend(bundle.resources.par_iter_mut().flat_map_iter(Resource::correct));
        Ok((bundle, warnings))
    }

    /// A file's resources in the right order, and what wasn't usual about how they lay there.
    fn arrange(file: Bytes, expected: BundleVersion) -> Result<(Self, Vec<Warning>)> {
        let directory = Directory::from_bytes_version(&file, expected)?;
        let mut warnings = Vec::new();

        let mut resources = directory.resources(&file);
        let mut sorted = resources.is_sorted_by_key(key);
        if !sorted && directory.version == BundleVersion::V5 {
            warnings.push(Warning::new("the resources aren't sorted, and the game may not find all of them"));
            resources.sort_by_key(key);
            sorted = true;
        }
        let mut kept: Vec<Resource> = Vec::with_capacity(resources.len());
        if sorted {
            for resource in resources {
                if kept.last().is_some_and(|last| key(last) == key(&resource)) {
                    let message =
                        format!("it's in stream {} more than once; only the first is kept", resource.stream());
                    warnings.push(Warning::new(message).in_resource(resource.id()));
                } else {
                    kept.push(resource);
                }
            }
        } else {
            let mut seen = BTreeSet::new();
            for resource in resources {
                if !seen.insert(key(&resource)) {
                    let message =
                        format!("it's in stream {} more than once; only the first is kept", resource.stream());
                    warnings.push(Warning::new(message).in_resource(resource.id()));
                } else {
                    kept.push(resource);
                }
            }
        }

        let data_end = directory.data_end();
        let mut trailer = file.slice(directory.trailer_at as usize..);
        if u64::from(directory.trailer_at) < data_end {
            warnings.push(Warning::new("the place of what follows the resources is inside their data"));
            trailer = file.slice(data_end as usize..);
            if trailer.iter().all(|byte| *byte == 0) {
                trailer.clear();
            }
        }
        let bundle = Self {
            version: directory.version,
            flags: directory.flags,
            streams: directory.streams,
            default_id: directory.default_id,
            default_stream: directory.default_stream,
            trailer,
            resources: kept,
        };
        if warnings.is_empty() && !bundle.layout()?.fits(&file) {
            warnings.push(Warning::new("the data is laid out in another way"));
        }
        Ok((bundle, warnings))
    }

    // ---- writing --------------------------------------------------------------------------

    /// Writes the bundle to a file, in place of one that's there.
    pub fn write(&self, path: impl AsRef<Path>) -> Result<()> {
        let path = path.as_ref();
        let write = || std::fs::write(path, self.to_bytes()?).map_err(Error::io);
        write().map_err(|error| error.in_file(path))
    }

    /// The bytes of the file. What changed is packed here, on all processors, because the
    /// game's form is packed as hard as possible: a large texture takes a second or so.
    pub fn to_bytes(&self) -> Result<Vec<u8>> {
        let layout = self.layout()?;
        let mut file = Vec::with_capacity(layout.trailer_at as usize + self.trailer.len());
        file.extend(layout.front);
        for (position, block) in layout.blocks {
            file.resize(position as usize, 0);
            file.extend_from_slice(&block);
        }
        file.resize(layout.trailer_at as usize, 0);
        file.extend_from_slice(&self.trailer);
        Ok(file)
    }

    fn layout(&self) -> Result<Layout> {
        if self.is_sorted() {
            if let Some([_, wrong]) = self.resources.array_windows().find(|[one, next]| key(one) >= key(next)) {
                let message = "a resource was put in a place that isn't its own. Use `Bundle::add` for new ones";
                return Err(Error::invalid(message).in_resource(wrong.id()));
            }
        } else {
            let mut seen = BTreeSet::new();
            for resource in &self.resources {
                if !seen.insert(key(resource)) {
                    let message = format!("there is one already in stream {}", resource.stream());
                    return Err(Error::invalid(message).in_resource(resource.id()));
                }
            }
        }
        let compressed = self.flags.contains(BundleFlags::COMPRESSED);
        let align_blocks = !compressed;
        let packed: Vec<_> =
            self.resources.par_iter().map(|resource| resource.pack(compressed)).collect::<Result<_>>()?;

        let header_size = self.version.header_size();
        let entry_size = self.version.entry_size();
        let mut position = (header_size + packed.len() * entry_size) as u64;
        let mut starts = [0; MEMORIES];
        let mut offsets = vec![[0u64; MEMORIES]; packed.len()];
        let mut blocks = Vec::new();
        for memory in 0..MEMORIES {
            let used = packed.iter().any(|each| each.blocks[memory].size > 0);
            let step = if used && align_blocks { 1 << UNPACKED_ALIGNMENT[memory] } else { 1 };
            position = position.next_multiple_of(step);
            starts[memory] = position;
            for (each, offsets) in packed.iter().zip(&mut offsets) {
                let stored = &each.blocks[memory].stored;
                if !stored.is_empty() {
                    position = position.next_multiple_of(step);
                    offsets[memory] = position - starts[memory];
                    blocks.push((position, stored.clone()));
                    position += stored.len() as u64;
                }
            }
        }
        if align_blocks {
            // The end is aligned too, and with it what follows.
            position = position.next_multiple_of(1 << UNPACKED_ALIGNMENT[GRAPHICS]);
            for (memory, start) in starts.iter_mut().enumerate() {
                let used = packed.iter().any(|each| !each.blocks[memory].stored.is_empty());
                *start = if used { *start } else { position };
            }
        }
        if position > u64::from(u32::MAX) {
            return Err(Error::invalid(format!(
                "a bundle can't be larger than 4 GB, and this one has {position} bytes"
            )));
        }

        let mut front = Vec::with_capacity(header_size + packed.len() * entry_size);
        match self.version {
            BundleVersion::V5 => {
                self.write_header_v5(&mut front, position as u32, starts)?;
                for ((resource, packed), offsets) in self.resources.iter().zip(&packed).zip(&offsets) {
                    write_entry_v5(&mut front, resource, packed, offsets, compressed);
                }
            }
        }
        Ok(Layout { front, blocks, trailer_at: position })
    }

    fn write_header_v5(&self, out: &mut Vec<u8>, trailer_at: u32, starts: [u64; MEMORIES]) -> Result<()> {
        out.extend(directory::MAGIC);
        out.extend(directory::VERSION_V5.to_le_bytes());
        out.extend(directory::PLATFORM_PC.to_le_bytes());
        out.extend(trailer_at.to_le_bytes());
        out.extend((self.len() as u32).to_le_bytes());
        out.extend((directory::HEADER_SIZE_V5 as u32).to_le_bytes());
        // Every start is at or before `trailer_at`, which fits.
        starts.iter().for_each(|start| out.extend((*start as u32).to_le_bytes()));
        out.extend(self.flags.bits().to_le_bytes());
        out.extend(self.default_id.0.to_le_bytes());
        out.extend(self.default_stream.to_le_bytes());
        for name in &self.streams {
            let wrong = || Error::invalid(format!("{name:?} can't name a stream: at most 14 plain letters fit"));
            let mut letters: Vec<u8> =
                name.chars().map(|letter| u8::try_from(letter).map_err(|_| wrong())).collect::<Result<_>>()?;
            if letters.len() >= directory::NAME_SIZE {
                return Err(wrong());
            }
            letters.resize(directory::NAME_SIZE, 0);
            out.extend(letters);
        }
        Ok(())
    }
}

fn write_entry_v5(
    out: &mut Vec<u8>,
    resource: &Resource,
    packed: &resource::Packed,
    offsets: &[u64; MEMORIES],
    compressed: bool,
) {
    out.extend(resource.id().0.to_le_bytes());
    for (memory, block) in packed.blocks.iter().enumerate() {
        out.extend(resource.aligned_size(memory, block.size).to_le_bytes());
    }
    for (memory, block) in packed.blocks.iter().enumerate() {
        let alignment = if compressed { 0 } else { UNPACKED_ALIGNMENT[memory] };
        out.extend((block.stored.len() as u32 | alignment << 28).to_le_bytes());
    }
    offsets.iter().for_each(|offset| out.extend((*offset as u32).to_le_bytes()));
    out.extend(packed.import_at().to_le_bytes());
    out.extend(resource.kind().0.to_le_bytes());
    out.extend(packed.import_count.to_le_bytes());
    out.extend([resource.flags(), resource.stream(), 0, 0, 0, 0]);
}

impl Layout {
    /// Would these be the bytes of this file? The blocks were cut from the file by its own list,
    /// so if the list is the same they are too, and only the gaps between them are left to see.
    fn fits(&self, file: &[u8]) -> bool {
        let empty = |gap: Range<u64>| {
            file.get(gap.start as usize..gap.end as usize).is_some_and(|gap| gap.iter().all(|byte| *byte == 0))
        };
        let mut end = self.front.len() as u64;
        for (position, block) in &self.blocks {
            if !empty(end..*position) {
                return false;
            }
            end = position + block.len() as u64;
        }
        file.starts_with(&self.front) && empty(end..self.trailer_at)
    }
}

impl<'a> IntoIterator for &'a Bundle {
    type Item = &'a Resource;
    type IntoIter = std::slice::Iter<'a, Resource>;

    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

fn key(resource: &Resource) -> (u8, ResourceId) {
    (resource.stream(), resource.id())
}

fn read_file(path: &Path) -> Result<Bytes> {
    std::fs::read(path).map(Bytes::from).map_err(Error::io)
}
