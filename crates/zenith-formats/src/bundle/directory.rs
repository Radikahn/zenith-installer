use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::ops::Range;
use std::path::Path;

use bytes::Bytes;

use super::resource::{Block, ImportTable, Main, Resource};
use super::{BundleFlags, MEMORIES, SIZE};
use crate::read::{u16_at, u32_at, u32s_at, u64_at};
use crate::{Error, ResourceId, ResourceType, Result};

pub(super) const MAGIC: &[u8; 4] = b"bnd2";
pub(super) const VERSION_V5: u16 = 5;
pub(super) const PLATFORM_PC: u16 = 1;
pub(super) const HEADER_SIZE_V5: usize = 0x70;
/// Where the names of the four streams start in the v5 header, and the room for each.
pub(super) const NAMES_AT: usize = 0x34;
pub(super) const NAME_SIZE: usize = 15;
pub(super) const ENTRY_SIZE_V5: usize = 0x48;

/// Which revision of the `bnd2` container format a file uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BundleVersion {
    /// 0x70-byte header with stream names and a default resource, 0x48-byte entries, and
    /// alignment only when uncompressed.
    V5,
}

impl BundleVersion {
    pub fn as_u16(self) -> u16 {
        match self {
            Self::V5 => VERSION_V5,
        }
    }

    pub(super) fn header_size(self) -> usize {
        match self {
            Self::V5 => HEADER_SIZE_V5,
        }
    }

    pub(super) fn entry_size(self) -> usize {
        match self {
            Self::V5 => ENTRY_SIZE_V5,
        }
    }
}

/// The front of a bundle: what's in it, without the data.
///
/// Reading one takes a few microseconds, whatever the size of the bundle, so this is what to
/// use for lists. [`Directory::read_resource`] then gets one resource out of the file.
///
/// ```no_run
/// use zenith_formats::{Directory, ResourceType};
///
/// # fn main() -> zenith_formats::Result<()> {
/// let path = "VEHICLES/VEH_1085007_HI.BNDL";
/// let directory = Directory::read(path)?;
/// for entry in directory.entries().iter().filter(|entry| entry.kind == ResourceType::TEXTURE) {
///     println!("{}: {} bytes of pixels", entry.id, entry.graphics_size());
/// }
/// let first = directory.read_resource(path, &directory.entries()[0])?;
/// println!("{:?}", first.data()?);
/// # Ok(())
/// # }
/// ```
#[derive(Clone, Debug)]
pub struct Directory {
    pub version: BundleVersion,
    pub flags: BundleFlags,
    /// The names of the four streams, such as `GRAPHICS`. Empty where there is none.
    pub streams: [String; MEMORIES],
    pub default_id: ResourceId,
    pub default_stream: i32,
    entries: Vec<Entry>,
    /// Where in the file the data of each kind of memory starts.
    starts: [u32; MEMORIES],
    pub(super) trailer_at: u32,
}

/// One line of a [`Directory`]: a resource without its data.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub id: ResourceId,
    pub kind: ResourceType,
    /// Which of the bundle's four streams it's in, from 0.
    pub stream: u8,
    pub flags: u8,
    /// How many places in it point at other resources.
    pub import_count: u16,
    pub(super) import_at: u32,
    /// In memory, with the alignment in the upper four bits.
    pub(super) sizes: [u32; MEMORIES],
    /// In the file, with upper-nibble flags or alignment preserved for round trips.
    pub(super) stored_sizes: [u32; MEMORIES],
    pub(super) offsets: [u32; MEMORIES],
}

impl Entry {
    /// The size of the main block in bytes, unpacked and without the table of imports.
    pub fn data_size(&self) -> u32 {
        if self.import_count == 0 { self.size(super::MAIN) } else { self.import_at }
    }

    /// The size of the graphics block in bytes, unpacked. Most types have none.
    pub fn graphics_size(&self) -> u32 {
        self.size(super::GRAPHICS)
    }

    /// The bytes that it takes up in the file.
    pub fn stored_size(&self) -> u64 {
        self.stored_sizes.iter().map(|size| u64::from(size & SIZE)).sum()
    }

    fn size(&self, memory: usize) -> u32 {
        self.sizes[memory] & SIZE
    }

    pub(super) fn import_table(&self) -> ImportTable {
        ImportTable { at: self.import_at, count: self.import_count }
    }

    fn parse_v5(row: &[u8; ENTRY_SIZE_V5]) -> Self {
        Self {
            id: ResourceId(u64_at(row, 0)),
            sizes: u32s_at(row, 0x08),
            stored_sizes: u32s_at(row, 0x18),
            offsets: u32s_at(row, 0x28),
            import_at: u32_at(row, 0x38),
            kind: ResourceType(u32_at(row, 0x3C)),
            import_count: u16_at(row, 0x40),
            flags: row[0x42],
            stream: row[0x43],
        }
    }
}

/// The fixed part, which says how long the rest of the front is.
pub(super) struct Header {
    pub(super) version: BundleVersion,
    pub(super) flags: BundleFlags,
    pub(super) streams: [String; MEMORIES],
    pub(super) default_id: ResourceId,
    pub(super) default_stream: i32,
    pub(super) starts: [u32; MEMORIES],
    pub(super) trailer_at: u32,
    pub(super) entries: Range<u64>,
}

const MIN_HEADER_SIZE: usize = 0x30;

impl Header {
    fn parse(front: &[u8], file_size: u64, expected: BundleVersion) -> Result<Self> {
        if front.get(..4) != Some(MAGIC) {
            return Err(Error::mismatch("not a bundle, because it doesn't start with bnd2"));
        }
        // Check against the shortest `bnd2` header before reading the version field so truncated
        // files (like `b"bnd2 and no more"`) report as cut off instead of an unknown version.
        if front.len() < MIN_HEADER_SIZE {
            return Err(Error::damaged("the bundle is cut off in its header"));
        }
        let version_raw = u16_at(front, 4);
        match (expected, version_raw) {
            (BundleVersion::V5, 3) => {
                let platform = u32_at(front, 8);
                Err(Error::unsupported(format!(
                    "a bundle of version 3 for platform {platform}, which this build doesn't read. Only version 5 for PC (platform 1) is supported"
                )))
            }
            (BundleVersion::V5, VERSION_V5) => Self::parse_v5(front, file_size),
            (want, other) => {
                let platform = u16_at(front, 6);
                Err(Error::unsupported(format!(
                    "a bundle of version {other} for platform {platform}. Only version {} for PC (platform 1) is supported",
                    want.as_u16()
                )))
            }
        }
    }

    fn parse_v5(front: &[u8], file_size: u64) -> Result<Self> {
        if front.len() < HEADER_SIZE_V5 {
            return Err(Error::damaged("the bundle is cut off in its header"));
        }
        let (version, platform) = (u16_at(front, 4), u16_at(front, 6));
        if (version, platform) != (VERSION_V5, PLATFORM_PC) {
            return Err(Error::unsupported(format!(
                "a bundle of version {version} for platform {platform}. Only version 5 for PC (platform 1) is supported"
            )));
        }
        let trailer_at = u32_at(front, 0x08);
        let (count, entries_at) = (u32_at(front, 0x0C), u32_at(front, 0x10));
        let entries = entries_range(count, entries_at, ENTRY_SIZE_V5, trailer_at, file_size)?;
        Ok(Self {
            version: BundleVersion::V5,
            flags: BundleFlags::from_bits_retain(u32_at(front, 0x24)),
            streams: std::array::from_fn(|n| {
                let name = &front[NAMES_AT + n * NAME_SIZE..][..NAME_SIZE];
                name.iter().take_while(|byte| **byte != 0).map(|byte| char::from(*byte)).collect()
            }),
            default_id: ResourceId(u64_at(front, 0x28)),
            default_stream: u32_at(front, 0x30) as i32,
            starts: u32s_at(front, 0x14),
            trailer_at,
            entries,
        })
    }

    fn with_entries(self, table: &[u8], file_size: u64) -> Result<Directory> {
        let entries = match self.version {
            BundleVersion::V5 => table.as_chunks().0.iter().map(Entry::parse_v5).collect(),
        };
        let directory = Directory {
            version: self.version,
            flags: self.flags,
            streams: self.streams,
            default_id: self.default_id,
            default_stream: self.default_stream,
            entries,
            starts: self.starts,
            trailer_at: self.trailer_at,
        };
        for entry in &directory.entries {
            if (0..MEMORIES).any(|memory| directory.place(entry, memory).end > file_size) {
                return Err(Error::damaged("the bundle is cut off before the end of its data").in_resource(entry.id));
            }
        }
        Ok(directory)
    }
}

pub(super) fn entries_range(
    count: u32,
    entries_at: u32,
    entry_size: usize,
    trailer_at: u32,
    file_size: u64,
) -> Result<Range<u64>> {
    let entries_at = u64::from(entries_at);
    let end = u64::from(count)
        .checked_mul(entry_size as u64)
        .and_then(|size| entries_at.checked_add(size))
        .ok_or_else(|| Error::damaged("the bundle is cut off: its list of resources is too large"))?;
    if end > file_size || u64::from(trailer_at) > file_size {
        return Err(Error::damaged("the bundle is cut off: its list of resources or its end is missing"));
    }
    Ok(entries_at..end)
}

impl Directory {
    /// Reads the front of a Most Wanted (`bnd2` version 5) bundle file, and no more of it.
    pub fn read(path: impl AsRef<Path>) -> Result<Self> {
        Self::read_version(path, BundleVersion::V5)
    }

    fn read_version(path: impl AsRef<Path>, expected: BundleVersion) -> Result<Self> {
        let path = path.as_ref();
        let read = || {
            let mut file = File::open(path).map_err(Error::io)?;
            let file_size = file.metadata().map_err(Error::io)?.len();
            let mut front = Vec::with_capacity(HEADER_SIZE_V5);
            (&mut file).take(HEADER_SIZE_V5 as u64).read_to_end(&mut front).map_err(Error::io)?;
            let header = Header::parse(&front, file_size, expected)?;
            let table = read_range(&mut file, &header.entries)?;
            header.with_entries(&table, file_size)
        };
        read().map_err(|error| error.in_file(path))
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

    /// From the bytes of a whole Most Wanted (`bnd2` version 5) bundle.
    pub fn from_bytes(file: &[u8]) -> Result<Self> {
        Self::from_bytes_version(file, BundleVersion::V5)
    }

    pub(super) fn from_bytes_version(file: &[u8], expected: BundleVersion) -> Result<Self> {
        let header = Header::parse(file, file.len() as u64, expected)?;
        let table = &file[header.entries.start as usize..header.entries.end as usize];
        header.with_entries(table, file.len() as u64)
    }

    /// What's in the bundle, in the order of the file: by stream, then by ID.
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// Where the data of the last resource ends.
    pub(super) fn data_end(&self) -> u64 {
        let places = self.entries.iter().flat_map(|entry| (0..MEMORIES).map(|memory| self.place(entry, memory)));
        places.map(|place| place.end).max().unwrap_or(0)
    }

    /// Is the data in the file packed?
    pub fn is_compressed(&self) -> bool {
        self.flags.contains(BundleFlags::COMPRESSED)
    }

    /// Reads one resource out of the bundle's file. `entry` is one of this directory's.
    ///
    /// The file has to be the one that the directory was read from, unchanged since then.
    pub fn read_resource(&self, path: impl AsRef<Path>, entry: &Entry) -> Result<Resource> {
        let mut found = self.read_resources(path, [entry]).map_err(|error| error.in_resource(entry.id))?;
        Ok(found.remove(0))
    }

    /// Reads some resources out of the bundle's file, in the order of `entries`.
    pub fn read_resources<'a>(
        &self,
        path: impl AsRef<Path>,
        entries: impl IntoIterator<Item = &'a Entry>,
    ) -> Result<Vec<Resource>> {
        let path = path.as_ref();
        let read = || {
            let mut file = File::open(path).map_err(Error::io)?;
            let one = |entry: &Entry| {
                let mut blocks: [Bytes; MEMORIES] = Default::default();
                for (memory, block) in blocks.iter_mut().enumerate() {
                    *block = read_range(&mut file, &self.place(entry, memory))?.into();
                }
                Ok(self.resource(entry, blocks))
            };
            entries.into_iter().map(one).collect::<Result<_>>()
        };
        read().map_err(|error: Error| error.in_file(path))
    }

    /// Goes through the main blocks of all resources, for searches: each entry, and its data and
    /// imports. The graphics blocks, nine tenths of the game, aren't read.
    ///
    /// Each block is unpacked when the iterator gets there, and freed when you drop it.
    pub fn read_mains(&self, path: impl AsRef<Path>) -> Result<impl Iterator<Item = (&Entry, Result<Main>)>> {
        let path = path.as_ref().to_owned();
        let places = self.entries.iter().map(|entry| self.place(entry, super::MAIN)).filter(|place| !place.is_empty());
        let section = places.reduce(|all, one| all.start.min(one.start)..all.end.max(one.end)).unwrap_or_default();
        let read = || read_range(&mut File::open(&path).map_err(Error::io)?, &section);
        let data = Bytes::from(read().map_err(|error| error.in_file(&path))?);
        Ok(self.entries.iter().map(move |entry| {
            let place = self.place(entry, super::MAIN);
            let stored = match place.is_empty() {
                true => Bytes::new(),
                false => data.slice((place.start - section.start) as usize..(place.end - section.start) as usize),
            };
            let main = Main::unpack(&self.block(entry, super::MAIN, stored), entry.import_table());
            (entry, main.map_err(|error| error.in_file(&path).in_resource(entry.id)))
        }))
    }

    /// All resources, out of the bytes of the whole file. Nothing is copied or unpacked yet.
    pub(super) fn resources(&self, file: &Bytes) -> Vec<Resource> {
        let cut = |place: Range<u64>| file.slice(place.start as usize..place.end as usize);
        self.entries
            .iter()
            .map(|entry| self.resource(entry, std::array::from_fn(|memory| cut(self.place(entry, memory)))))
            .collect()
    }

    fn resource(&self, entry: &Entry, stored: [Bytes; MEMORIES]) -> Resource {
        let mut memory = 0;
        let blocks = stored.map(|stored| {
            memory += 1;
            self.block(entry, memory - 1, stored)
        });
        Resource::from_file(entry, entry.sizes.map(|size| (size >> 28) as u8), blocks)
    }

    fn block(&self, entry: &Entry, memory: usize, stored: Bytes) -> Block {
        Block { stored, size: entry.size(memory), compressed: self.is_compressed() }
    }

    /// Where a resource's block lies in the file. Empty blocks are all at zero.
    fn place(&self, entry: &Entry, memory: usize) -> Range<u64> {
        let size = u64::from(entry.stored_sizes[memory] & SIZE);
        if size == 0 {
            return 0..0;
        }
        let start = u64::from(self.starts[memory]) + u64::from(entry.offsets[memory]);
        start..start + size
    }
}

fn read_range(file: &mut File, range: &Range<u64>) -> Result<Vec<u8>> {
    let size = range.end - range.start;
    let mut data = Vec::with_capacity(size as usize);
    if size > 0 {
        file.seek(SeekFrom::Start(range.start)).map_err(Error::io)?;
        file.take(size).read_to_end(&mut data).map_err(Error::io)?;
    }
    if data.len() as u64 != size {
        return Err(Error::damaged("the file became shorter while it was read"));
    }
    Ok(data)
}
