use std::fmt;
use std::sync::OnceLock;

use bytes::Bytes;

use super::directory::Entry;
use super::{GRAPHICS, MAIN, MEMORIES, SIZE, pack};
use crate::read::{u32_at, u64_at};
use crate::{Error, ResourceId, ResourceType, Result, Warning};

/// The upper bit of an import's offset says what kind it is.
const HANDLE: u32 = 0x8000_0000;

/// A place in a resource that the game fills in with the address of another one. The bytes
/// there are zero in the file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Import {
    /// What it points at, which is often in another bundle.
    pub id: ResourceId,
    /// Where in the main block.
    pub offset: u32,
    /// A resource handle, which takes eight bytes, or else a plain pointer of four.
    pub handle: bool,
}

impl Import {
    pub(super) const SIZE: usize = 16;

    /// A resource handle at this place, which is what nearly all imports are.
    pub fn handle(id: ResourceId, offset: u32) -> Self {
        Self { id, offset, handle: true }
    }

    /// A plain pointer at this place.
    pub fn pointer(id: ResourceId, offset: u32) -> Self {
        Self { id, offset, handle: false }
    }

    /// How many bytes it takes in the data.
    pub fn size(&self) -> usize {
        if self.handle { 8 } else { 4 }
    }

    fn parse(row: &[u8; Self::SIZE]) -> Result<Self> {
        let place = u32_at(row, 8);
        if u32_at(row, 12) != 0 {
            return Err(Error::unsupported(
                "the last four bytes of an import aren't zero, which they always were so far",
            ));
        }
        Ok(Self { id: ResourceId(u64_at(row, 0)), offset: place & !HANDLE, handle: place & HANDLE != 0 })
    }

    fn write(&self, out: &mut Vec<u8>) {
        out.extend(self.id.0.to_le_bytes());
        out.extend((self.offset | if self.handle { HANDLE } else { 0 }).to_le_bytes());
        out.extend([0; 4]);
    }
}

/// The main block of a resource, taken apart: its data, and the table of imports behind it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Main {
    pub data: Bytes,
    /// Sorted by place in all files of the game.
    pub imports: Vec<Import>,
}

impl Main {
    pub(super) fn unpack(block: &Block, table: ImportTable) -> Result<Self> {
        let mut data = block.unpack()?;
        if table.count == 0 {
            return Ok(Self { data, imports: Vec::new() });
        }
        let (at, size) = (table.at as usize, usize::from(table.count) * Import::SIZE);
        if at + size != data.len() {
            return Err(Error::unsupported(format!(
                "its {} imports are said to start at {at:#x}, which isn't right before the end of its main block",
                table.count
            )));
        }
        let table = data.split_off(at);
        let imports = table.as_chunks().0.iter().map(Import::parse).collect::<Result<_>>()?;
        Ok(Self { data, imports })
    }

    fn with_table(&self) -> Result<Bytes> {
        if self.imports.is_empty() {
            return Ok(self.data.clone());
        }
        // The table starts at a multiple of 16 bytes in all files of the game.
        let size = self.data.len().next_multiple_of(16);
        if self.imports.len() > usize::from(u16::MAX) {
            let count = self.imports.len();
            return Err(Error::invalid(format!("it has {count} imports, and at most 65,535 fit in a bundle")));
        }
        let mut raw = Vec::with_capacity(size + self.imports.len() * Import::SIZE);
        raw.extend_from_slice(&self.data);
        raw.resize(size, 0);
        for import in &self.imports {
            if import.offset as usize + import.size() > self.data.len() {
                let place = import.offset;
                return Err(Error::invalid(format!("it has an import at {place:#x}, which isn't within its data")));
            }
            import.write(&mut raw);
        }
        Ok(raw.into())
    }
}

/// Where a bundle says that the imports are in a main block. `at` means nothing without any.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct ImportTable {
    pub at: u32,
    pub count: u16,
}

/// A block of memory as it lies in a file, packed or not.
#[derive(Clone, PartialEq, Eq)]
pub(super) struct Block {
    pub stored: Bytes,
    /// In memory.
    pub size: u32,
    pub compressed: bool,
}

impl Block {
    fn unpack(&self) -> Result<Bytes> {
        if !self.compressed || self.stored.is_empty() {
            if self.stored.len() != self.size as usize {
                let stored = self.stored.len();
                return Err(Error::damaged(format!("{stored} bytes are stored, but {} are expected", self.size)));
            }
            return Ok(self.stored.clone());
        }
        pack::unpack(&self.stored, self.size as usize).map(Bytes::from)
    }

    /// Puts the size right, if the bundle says another than the data has. The game's own never
    /// do, but some tools replace a texture and forget it. Says what was wrong.
    fn correct_size(&mut self) -> Result<Option<String>> {
        let size = match self.compressed && !self.stored.is_empty() {
            true => pack::unpack_at_most(&self.stored, self.size as usize, SIZE as usize)?.len(),
            false => self.stored.len(),
        } as u32;
        let said = std::mem::replace(&mut self.size, size);
        Ok((said != size).then(|| format!("the bundle says that a block has {said} bytes, but it has {size}")))
    }

    fn pack(raw: &Bytes, compressed: bool) -> Result<Self> {
        let size = u32::try_from(raw.len()).ok().filter(|size| *size <= SIZE);
        let size = size.ok_or_else(|| {
            Error::invalid(format!("a block of {} bytes doesn't fit in a bundle: 256 MB is the most", raw.len()))
        })?;
        let stored = if compressed && size > 0 { pack::pack(raw)?.into() } else { raw.clone() };
        Ok(Self { stored, size, compressed })
    }
}

/// A block that came from a file, or that was set since then. What's unpacked is kept, and what
/// comes from a file keeps its stored form too, so that it's written back as it was.
#[derive(Clone)]
enum Kept<T> {
    File { block: Block, unpacked: OnceLock<T> },
    Set(T),
}

impl<T> Kept<T> {
    fn from_file(block: Block) -> Self {
        Self::File { block, unpacked: OnceLock::new() }
    }

    fn get(&self, unpack: impl FnOnce(&Block) -> Result<T>) -> Result<&T> {
        match self {
            Self::Set(value) => Ok(value),
            Self::File { block, unpacked } => match unpacked.get() {
                Some(value) => Ok(value),
                None => {
                    let value = unpack(block)?;
                    Ok(unpacked.get_or_init(|| value))
                }
            },
        }
    }
}

/// One resource of a bundle.
///
/// A resource has a main block ([`data`](Self::data)), and some types have a second one for the
/// graphics chip ([`graphics`](Self::graphics)): pixels, vertices, shader code. Places in the main
/// block can point at other resources: those are its [`imports`](Self::imports).
///
/// Data that came from a file is unpacked when you ask for it, and kept. That's why asking can
/// fail: the file may be damaged. Copies share their data, so copying is cheap.
///
/// ```
/// use zenith_formats::{Resource, ResourceId, ResourceType};
///
/// # fn main() -> zenith_formats::Result<()> {
/// let texture = Resource::new(ResourceId::of_name("paint"), ResourceType::TEXTURE, vec![0; 64])
///     .with_graphics(vec![255; 1024]);
/// let other = texture.copy_as(ResourceId::of_name("other paint"));
/// assert_eq!(other.graphics()?.len(), 1024);
/// assert!(other.same_content(&texture)?);
/// # Ok(())
/// # }
/// ```
#[derive(Clone)]
pub struct Resource {
    id: ResourceId,
    kind: ResourceType,
    stream: u8,
    flags: u8,
    /// In memory, as powers of two. The game's files have 4, so 16 bytes, for every block.
    alignment: [u8; MEMORIES],
    main: Kept<Main>,
    /// Of the main block in the file. Not used any more once that's replaced.
    import_table: ImportTable,
    /// The other three kinds of memory. On PC only the first of these is ever used.
    others: [Kept<Bytes>; MEMORIES - 1],
}

impl Resource {
    /// A resource without imports or graphics, in the first stream.
    pub fn new(id: ResourceId, kind: ResourceType, data: impl Into<Bytes>) -> Self {
        Self {
            id,
            kind,
            stream: 0,
            flags: 0,
            alignment: [4, 0, 0, 0],
            main: Kept::Set(Main { data: data.into(), imports: Vec::new() }),
            import_table: ImportTable { at: 0, count: 0 },
            others: std::array::from_fn(|_| Kept::Set(Bytes::new())),
        }
    }

    pub(super) fn from_file(entry: &Entry, alignment: [u8; MEMORIES], blocks: [Block; MEMORIES]) -> Self {
        let [main, others @ ..] = blocks;
        Self {
            id: entry.id,
            kind: entry.kind,
            stream: entry.stream,
            flags: entry.flags,
            alignment,
            main: Kept::from_file(main),
            import_table: entry.import_table(),
            others: others.map(Kept::from_file),
        }
    }

    pub fn with_graphics(mut self, graphics: impl Into<Bytes>) -> Self {
        self.set_graphics(graphics);
        self
    }

    /// With these imports, on a resource that was made with [`Resource::new`].
    ///
    /// # Panics
    /// If the resource came from a file and is damaged. Use [`Resource::set_imports`] for those.
    pub fn with_imports(mut self, imports: impl IntoIterator<Item = Import>) -> Self {
        self.set_imports(imports.into_iter().collect()).expect("a resource made in memory");
        self
    }

    /// In another one of the bundle's four streams, counted from 0.
    pub fn in_stream(mut self, stream: u8) -> Self {
        self.stream = stream;
        self
    }

    /// An independent copy with another ID.
    pub fn copy_as(&self, id: ResourceId) -> Self {
        Self { id, ..self.clone() }
    }

    pub fn id(&self) -> ResourceId {
        self.id
    }

    pub fn kind(&self) -> ResourceType {
        self.kind
    }

    /// Which of the bundle's four streams it's in, from 0.
    pub fn stream(&self) -> u8 {
        self.stream
    }

    pub fn flags(&self) -> u8 {
        self.flags
    }

    /// The main block, without the table of imports. Cloning the result doesn't copy the data.
    pub fn data(&self) -> Result<&Bytes> {
        self.main().map(|main| &main.data)
    }

    /// The places in the main block that point at other resources.
    pub fn imports(&self) -> Result<&[Import]> {
        self.main().map(|main| main.imports.as_slice())
    }

    /// The block for the graphics chip. Empty if there is none.
    pub fn graphics(&self) -> Result<&Bytes> {
        self.other(GRAPHICS)
    }

    /// How many bytes [`graphics`](Self::graphics) has. Nothing is unpacked for it.
    pub fn graphics_size(&self) -> usize {
        match &self.others[GRAPHICS - 1] {
            Kept::File { block, .. } => block.size as usize,
            Kept::Set(graphics) => graphics.len(),
        }
    }

    /// Puts other data in the main block. The imports stay, so change those too if they moved.
    pub fn set_data(&mut self, data: impl Into<Bytes>) -> Result<()> {
        let imports = self.main()?.imports.clone();
        self.set_main(data, imports);
        Ok(())
    }

    /// Puts other imports in. The data stays.
    pub fn set_imports(&mut self, imports: Vec<Import>) -> Result<()> {
        let data = self.main()?.data.clone();
        self.set_main(data, imports);
        Ok(())
    }

    /// Replaces the main block: data and imports.
    pub fn set_main(&mut self, data: impl Into<Bytes>, imports: Vec<Import>) {
        self.main = Kept::Set(Main { data: data.into(), imports });
    }

    pub fn set_graphics(&mut self, graphics: impl Into<Bytes>) {
        self.others[GRAPHICS - 1] = Kept::Set(graphics.into());
        if self.alignment[GRAPHICS] == 0 {
            self.alignment[GRAPHICS] = 4;
        }
    }

    /// Is everything but the ID and the stream the same? Quick for resources that are both as
    /// they were in a file, because equal packed data needn't be unpacked.
    pub fn same_content(&self, other: &Self) -> Result<bool> {
        let main = match (&self.main, &other.main) {
            (Kept::File { block: one, .. }, Kept::File { block: two, .. }) if one == two => {
                self.import_table == other.import_table
            }
            _ => self.main()? == other.main()?,
        };
        let same = |memory: usize| -> Result<bool> {
            Ok(match (&self.others[memory - 1], &other.others[memory - 1]) {
                (Kept::File { block: one, .. }, Kept::File { block: two, .. }) if one == two => true,
                _ => self.other(memory)? == other.other(memory)?,
            })
        };
        Ok(self.kind == other.kind && main && same(1)? && same(2)? && same(3)?)
    }

    fn main(&self) -> Result<&Main> {
        self.main.get(|block| Main::unpack(block, self.import_table)).map_err(|error| error.in_resource(self.id))
    }

    fn other(&self, memory: usize) -> Result<&Bytes> {
        self.others[memory - 1].get(Block::unpack).map_err(|error| error.in_resource(self.id))
    }

    /// Reads all blocks to see whether their sizes are what the bundle says, and puts those right
    /// that aren't. For files that other tools wrote, before their data is used.
    ///
    /// Gives back what was wrong. That includes a block that can't be read at all, which stays as
    /// it is.
    pub fn correct(&mut self) -> Vec<Warning> {
        let mut found = Vec::new();
        let mut look = |block: &mut Block| match block.correct_size() {
            Ok(wrong) => found.extend(wrong.map(Warning::new)),
            Err(error) => found.push(Warning::new(error.message())),
        };
        if let Kept::File { block, .. } = &mut self.main {
            look(block);
        }
        for other in &mut self.others {
            if let Kept::File { block, .. } = other {
                look(block);
            }
        }
        found.into_iter().map(|warning| warning.in_resource(self.id)).collect()
    }

    /// Everything for the bundle's file.
    pub(super) fn pack(&self, compressed: bool) -> Result<Packed> {
        let pack = || {
            let (main, import_count) = match &self.main {
                Kept::File { block, .. } if block.compressed == compressed => (block.clone(), self.import_table.count),
                _ => {
                    let main = self.main()?;
                    (Block::pack(&main.with_table()?, compressed)?, main.imports.len() as u16)
                }
            };
            let other = |memory: usize| match &self.others[memory - 1] {
                Kept::File { block, .. } if block.compressed == compressed => Ok(block.clone()),
                _ => Block::pack(self.other(memory)?, compressed),
            };
            let blocks = [main, other(1)?, other(2)?, other(3)?];
            Ok(Packed { blocks, import_count })
        };
        pack().map_err(|error: Error| error.in_resource(self.id))
    }

    /// The size of a block in memory as a bundle has it, with the alignment in the upper bits.
    pub(super) fn aligned_size(&self, memory: usize, size: u32) -> u32 {
        if size == 0 { 0 } else { size | u32::from(self.alignment[memory]) << 28 }
    }
}

pub(super) struct Packed {
    pub blocks: [Block; MEMORIES],
    pub import_count: u16,
}

impl Packed {
    /// Where the table of imports starts in the main block, or 0 without one.
    pub fn import_at(&self) -> u32 {
        match self.import_count {
            0 => 0,
            count => self.blocks[MAIN].size - u32::from(count) * Import::SIZE as u32,
        }
    }
}

impl fmt::Debug for Resource {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "<{} {} in stream {}>", self.kind, self.id, self.stream)
    }
}
