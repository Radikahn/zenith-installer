//! The file of a pack, and what a stranger's file is checked for before anything is done with it.

use std::collections::{BTreeSet, HashSet};
use std::fs::File;
use std::io::Read;
use std::ops::Range;
use std::path::Path;

use bytes::Bytes;
use sha2::{Digest, Sha256};
use zenith_formats::ResourceType;

use crate::form::{About, Block, Change, FORM, GIVEN_OUT, List, Made, NewFile, Original, Part, Piece, Pieces, Step};
use crate::{Error, IMPORT, NEWEST, Result, WORD, kind, path, text};

/// What a pack starts with. As with a PNG, a transfer that takes it for text spoils this, and one sees it at once.
pub const MAGIC: [u8; 8] = *b"\x89ZPK\r\n\x1a\n";
/// Where the sum is, and where what it's over starts.
const SUM_AT: usize = 0x0C;
const SUMMED_AT: usize = 0x2C;
const LIST_AT: usize = 0x34;

const MOST_IN_FILE: u64 = 512 << 20;
const MOST_IN_LIST: u32 = 16 << 20;
/// A bundle has no room for more in one block of a resource.
pub(crate) const MOST_IN_BLOCK: u64 = 0x0FFF_FFFF;
const MOST_IN_BLOCKS: u64 = 1 << 30;
pub(crate) const MOST_MADE: u64 = 4 << 30;
/// All of them are in memory at once.
const MOST_IN_ORIGINALS: u64 = 1 << 30;
const MOST_OF_EACH: usize = 100_000;
const MOST_PLACES: usize = 1_000_000;
const MOST_CREDITS: usize = 1_000;
/// How far steps may be inside each other.
const DEEPEST: usize = 8;
/// Steps of a path. The way to the innermost value of an object of the game has fewer: see `make`.
pub(crate) const LONGEST_PATH: usize = 128;
/// A value inside the list is no deeper than serde_json reads, which is 128.
const STREAMS: u8 = 4;
/// What the names of all files with a car's models start with.
pub(crate) const CARS: &str = "VEHICLES/VEH_";
/// The names that streams have in the game.
const STREAM_NAMES: [&str; 7] = ["UI", "SOUND", "GRAPHICS", "SOUNDGLOBAL", "PHYSICS", "NAV", "GAMEDATA"];

/// A pack that was read, and holds together. Whether it fits somebody's game is [`Fit::of`](crate::Fit::of)'s to say.
#[derive(Clone, Debug)]
pub struct Pack {
    list: List,
    file: Bytes,
    /// Where in the file each block lies.
    blocks: Vec<Range<usize>>,
}

impl Pack {
    pub fn read(path: impl AsRef<Path>) -> Result<Self> {
        Self::read_to_try(path, GIVEN_OUT)
    }

    pub fn from_bytes(file: impl Into<Bytes>) -> Result<Self> {
        Self::from_bytes_to_try(file, GIVEN_OUT)
    }

    /// The same for somebody who tries a form that isn't given out yet: it takes packs up to the form `newest`, if this
    /// crate understands it. Nothing that's for others may call it.
    pub fn read_to_try(path: impl AsRef<Path>, newest: u32) -> Result<Self> {
        let path = path.as_ref();
        let read = || -> std::io::Result<Vec<u8>> {
            let mut data = Vec::new();
            File::open(path)?.take(MOST_IN_FILE + 1).read_to_end(&mut data)?;
            Ok(data)
        };
        let data = read()
            .map_err(|error| Error::new(error.to_string()))
            .and_then(|data| Self::from_bytes_to_try(data, newest));
        data.map_err(|error| error.at(path.display()))
    }

    /// [`Self::read_to_try`] for a file that's in memory.
    pub fn from_bytes_to_try(file: impl Into<Bytes>, newest: u32) -> Result<Self> {
        let file: Bytes = file.into();
        if file.len() as u64 > MOST_IN_FILE {
            return Err(Error::new(format!("it's larger than a {WORD} can be")));
        }
        if !file.starts_with(&MAGIC) {
            return Err(Error::new(format!("it isn't a {WORD}")));
        }
        let word = |at: usize| -> Result<u32> {
            let four = file.get(at..at + 4).ok_or_else(cut_off)?;
            Ok(u32::from_le_bytes(four.try_into().expect("it's four bytes")))
        };
        // Before the sum, because a later form may have another.
        let form = word(MAGIC.len())?;
        if form > newest.min(FORM) {
            return Err(Error::new(format!(
                "this {WORD} has the form {form}, and needs a newer program than this one. Get the newest Zenith Installer \
                 from {NEWEST}"
            )));
        }
        if form == 0 {
            return Err(Error::new(format!("there's no {WORD} with the form {form}")));
        }
        let sum = file.get(SUM_AT..SUMMED_AT).ok_or_else(cut_off)?;
        if Sha256::digest(&file[SUMMED_AT..]).as_slice() != sum {
            return Err(Error::new("it's damaged. Download it again"));
        }
        let (packed, size) = (word(SUMMED_AT)?, word(SUMMED_AT + 4)?);
        if size > MOST_IN_LIST {
            return Err(too_much("in its list"));
        }
        let end = LIST_AT + packed as usize;
        let list = unpack(file.get(LIST_AT..end).ok_or_else(cut_off)?, size)?;
        let list: List = serde_json::from_slice(&list).map_err(|error| {
            let error = text::of_others(error);
            Error::new(format!("its list can't be read, so nothing of it is used: {error}"))
        })?;
        if list.form() != form {
            let needed = list.form();
            return Err(Error::new(format!(
                "it says that it has the form {form}, and what's in it has the form {needed}"
            )));
        }
        let blocks = check(&list, end, file.len())?;
        Ok(Self { list, file, blocks })
    }

    /// Everything that it says, checked.
    pub fn list(&self) -> &List {
        &self.list
    }

    /// The checksum that stands in the file, which was held against the rest of it: 64 digits.
    pub fn sum(&self) -> String {
        self.file[SUM_AT..SUMMED_AT].iter().map(|byte| format!("{byte:02x}")).collect()
    }

    /// The whole file, to keep it somewhere.
    pub fn file(&self) -> &[u8] {
        &self.file
    }

    /// The pack's own bytes with this number.
    pub fn own_bytes(&self, number: usize) -> Result<Bytes> {
        unpack(&self.file[self.blocks[number].clone()], self.list.blocks[number].size).map(Bytes::from)
    }
}

fn cut_off() -> Error {
    Error::new("it's cut off. Download it again")
}

fn too_much(what: &str) -> Error {
    Error::new(format!("there's more {what} than a {WORD} can have"))
}

/// Unpacks something that has to have this size, and no more than one byte beyond.
fn unpack(packed: &[u8], size: u32) -> Result<Vec<u8>> {
    let mut data = Vec::new();
    let mut unpacker = flate2::bufread::ZlibDecoder::new(packed);
    let read = (&mut unpacker).take(u64::from(size) + 1).read_to_end(&mut data);
    if read.is_err() || data.len() != size as usize || unpacker.total_in() != packed.len() as u64 {
        return Err(Error::new("what's packed in it doesn't have the size that it says"));
    }
    Ok(data)
}

/// Looks at everything that doesn't need the game, and gives back where the blocks lie.
fn check(list: &List, start: usize, end: usize) -> Result<Vec<Range<usize>>> {
    let List { about, game, blocks, originals, made, files } = list;
    check_about(about)?;
    if game.is_empty() || game.len() > 40 || !game.chars().all(|letter| letter.is_ascii_digit() || letter == '.') {
        return Err(Error::new("it doesn't say which version of the game it's for"));
    }
    if [blocks.len(), originals.len(), made.len(), files.len()].into_iter().any(|count| count > MOST_OF_EACH) {
        return Err(too_much("in its list"));
    }
    if files.iter().map(|file| file.put.len() + file.take_out.len()).sum::<usize>() > MOST_PLACES {
        return Err(too_much("in its list"));
    }
    let blocks = places_of(blocks, start, end)?;
    check_originals(originals)?;
    check_made(list)?;
    check_files(list)?;
    Ok(blocks)
}

fn places_of(blocks: &[Block], start: usize, end: usize) -> Result<Vec<Range<usize>>> {
    if blocks.iter().any(|block| u64::from(block.size) > MOST_IN_BLOCK)
        || blocks.iter().map(|block| u64::from(block.size)).sum::<u64>() > MOST_IN_BLOCKS
    {
        return Err(too_much("to unpack"));
    }
    let mut at = start as u64;
    let places = blocks.iter().map(|block| {
        let from = at;
        at += u64::from(block.packed);
        from as usize..at as usize
    });
    let places = places.collect();
    if at != end as u64 {
        return Err(Error::new("its blocks aren't as long as its list says"));
    }
    Ok(places)
}

impl About {
    /// Whether a pack can say this about itself. It's looked at whenever one is read, and whoever makes one can ask
    /// before the work.
    pub fn check(&self) -> Result<()> {
        check_about(self)
    }
}

fn check_about(about: &About) -> Result<()> {
    let About { title, about, author, version, licence, credits, mods } = about;
    for (what, text) in [("title", title), ("author", author), ("version", version)] {
        if text.trim().is_empty() {
            return Err(Error::new(format!("it has no {what}")));
        }
    }
    if credits.len() > MOST_CREDITS || mods.len() > MOST_CREDITS {
        return Err(too_much("in what it says about itself"));
    }
    let short = [title, author, version].into_iter().chain(licence);
    let short = short.chain(credits.iter().flat_map(|credit| [&credit.what, &credit.by, &credit.licence]));
    short.chain(mods.iter().map(|one| &one.title)).try_for_each(|text| check_text(text, 200, false))?;
    [about].into_iter().chain(mods.iter().map(|one| &one.about)).try_for_each(|text| check_text(text, 4_000, true))
}

/// Nothing in it that isn't seen: see [`text`]. Only a description has lines. In a title, a second one would look like
/// something that we say.
fn check_text(text: &str, longest: usize, has_lines: bool) -> Result<()> {
    if text.chars().count() > longest {
        return Err(too_much("in what it says about itself"));
    }
    match text::hidden_in(text, has_lines) {
        Some((_, letter)) => {
            let letter = letter.escape_unicode();
            Err(Error::new(format!("what it says about itself has a hidden sign in it: {letter}")))
        }
        None => Ok(()),
    }
}

/// What the list says of their sizes is held against the game before any of them is unpacked.
fn check_originals(originals: &[Original]) -> Result<()> {
    let mut places = HashSet::new();
    let mut total = 0_u64;
    for original in originals {
        check_original(original).map_err(|error| error.at(original.id))?;
        if !places.insert((original.file.to_ascii_uppercase(), original.stream, original.id)) {
            return Err(Error::new("it's among the originals twice").at(original.id));
        }
        total = total.saturating_add(original.size);
    }
    if total > MOST_IN_ORIGINALS {
        return Err(too_much("to read from the game"));
    }
    Ok(())
}

fn check_original(original: &Original) -> Result<()> {
    let is_of_a_car = original.file.to_ascii_uppercase().starts_with(CARS);
    kind::check_original(original.kind, is_of_a_car)?;
    path::check(&original.file)?;
    if original.stream >= STREAMS {
        return Err(Error::new("a bundle has four streams, 0 to 3"));
    }
    let is_a_sum = |sum: &String| sum.len() == 64 && sum.bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'));
    if !original.sum.as_ref().is_none_or(is_a_sum) {
        return Err(Error::new("its sum isn't one"));
    }
    Ok(())
}

fn check_made(list: &List) -> Result<()> {
    let mut used = HashSet::new();
    let mut total = 0;
    for (number, made) in list.made.iter().enumerate() {
        let wrong = |why: &str| Err(Error::new(format!("the resource {number} that it makes {why}")));
        if made.sources().last().is_some_and(|of| *of >= list.originals.len()) {
            return wrong("needs an original that isn't in its list");
        }
        if let Made::Fields { steps, .. } = made
            && !is_shallow(steps, DEEPEST)
        {
            return wrong("has steps too far inside each other");
        }
        if let Made::Fields { steps, .. } = made
            && !has_short_paths(steps)
        {
            return wrong("has a path that's longer than any object is deep");
        }
        if let Made::Moved { of, meshes, by: _ } = made {
            let original = &list.originals[*of];
            let is_of_a_car = original.file.to_ascii_uppercase().starts_with(CARS);
            if original.kind != ResourceType::RENDERABLE || !is_of_a_car {
                return wrong("moves something that isn't a model of a car");
            }
            if meshes.is_empty() || !meshes.is_sorted_by(|one, next| one < next) {
                return wrong("has to name the parts that move, each once and in their order");
            }
        }
        let Some(Pieces { kind, block, data, imports, graphics }) = made.pieces() else { continue };
        kind::check_made(kind).map_err(|error| error.at(format!("resource {number}")))?;
        let mut ours = 0;
        for part in [data, imports, graphics] {
            let size: u64 = part.iter().map(Piece::size).sum();
            if size > MOST_IN_BLOCK {
                return wrong("is larger than a bundle has room for");
            }
            total += size;
            ours += part.iter().map(Piece::ours).sum::<u64>();
        }
        let mut pieces = [data, imports, graphics].into_iter().flatten();
        if pieces.any(|piece| matches!(piece, Piece::Changed { changed, bytes } if !(1..=changed.size).contains(bytes)))
        {
            return wrong("has a piece in which nothing is changed, or more than is there");
        }
        let is_no_widget = |piece: &Piece| {
            let (Piece::Theirs(within) | Piece::Changed { changed: within, .. }) = piece else { return false };
            let is_one = kind == ResourceType::TEXT_FILE && list.originals[within.of].kind == ResourceType::TEXT_FILE;
            within.part == Part::Widget && !is_one
        };
        if [data, imports, graphics].into_iter().flatten().any(is_no_widget) {
            return wrong("takes something from a widget's JSON, and isn't a widget or not from one");
        }
        let not_of_a_car = |piece: &Piece| {
            let Piece::Changed { changed, .. } = piece else { return false };
            !list.originals[changed.of].file.to_ascii_uppercase().starts_with(CARS)
        };
        if kind == ResourceType::RENDERABLE && graphics.iter().any(not_of_a_car) {
            return wrong("changes the graphics of a model, and only a car's can lose bones");
        }
        if !imports.iter().map(Piece::size).sum::<u64>().is_multiple_of(IMPORT as u64) {
            return wrong("has half a line in its table of what it points at");
        }
        let there = match block {
            None => 0,
            Some(block) if !used.insert(block) => return wrong("uses a block that another one has"),
            Some(block) => match list.blocks.get(block) {
                Some(block) => u64::from(block.size),
                None => return wrong("needs a block that isn't in its list"),
            },
        };
        if ours != there {
            return wrong("doesn't use its block exactly");
        }
    }
    if total > MOST_MADE {
        return Err(too_much("to make"));
    }
    if used.len() != list.blocks.len() {
        return Err(Error::new("it has bytes in it that nothing uses"));
    }
    Ok(())
}

fn is_shallow(steps: &[Step], deepest: usize) -> bool {
    steps.iter().all(|step| match step {
        Step::SetLike { but, .. } | Step::InsertLike { but, .. } => deepest > 0 && is_shallow(but, deepest - 1),
        Step::Set { .. } | Step::Insert { .. } | Step::Remove { .. } => true,
    })
}

fn has_short_paths(steps: &[Step]) -> bool {
    let is_short = |path: &zenith_formats::genesys::Path| path.steps().len() <= LONGEST_PATH;
    steps.iter().all(|step| match step {
        Step::SetLike { at, like, but } | Step::InsertLike { at, like, but } => {
            is_short(at) && is_short(&like.at) && has_short_paths(but)
        }
        Step::Set { at, .. } | Step::Insert { at, .. } | Step::Remove { at } => is_short(at),
    })
}

fn check_files(list: &List) -> Result<()> {
    let mut names = HashSet::new();
    let (mut originals, mut made) = (BTreeSet::new(), BTreeSet::new());
    for change in &list.files {
        path::check(&change.path)?;
        if !names.insert(change.path.to_ascii_uppercase()) {
            return Err(Error::new(format!("it names {} twice", change.path)));
        }
        check_change(change, list).map_err(|error| error.at(&change.path))?;
        originals.extend(change.put.iter().filter_map(|put| put.was).chain(change.take_out.iter().map(|out| out.was)));
        made.extend(change.put.iter().map(|put| put.made));
    }
    if list.form() > 1 {
        list.check_cars()?;
    }
    if !list.files.is_sorted_by(|one, next| one.path < next.path) {
        return Err(Error::new("its files aren't in order"));
    }
    originals.extend(list.made.iter().flat_map(Made::sources));
    if originals.len() != list.originals.len() || made.len() != list.made.len() {
        return Err(Error::new("it has something in its list that nothing uses"));
    }
    Ok(())
}

fn check_change(change: &Change, list: &List) -> Result<()> {
    let mut places = HashSet::new();
    let put = change.put.iter().map(|put| (put.stream, put.id, put.was));
    let out = change.take_out.iter().map(|out| (out.stream, out.id, Some(out.was)));
    for (stream, id, was) in put.chain(out) {
        if stream >= STREAMS {
            return Err(Error::new("a bundle has four streams, 0 to 3").at(id));
        }
        if !places.insert((stream, id)) {
            return Err(Error::new("it's named twice").at(id));
        }
        if was.is_some_and(|was| was >= list.originals.len()) {
            return Err(Error::new("what's there before isn't in the list").at(id));
        }
        if change.new.is_some() && was.is_some() {
            return Err(Error::new("a new file has nothing in it before").at(id));
        }
    }
    if places.is_empty() {
        return Err(Error::new("nothing changes in it"));
    }
    if change.put.iter().any(|put| put.made >= list.made.len()) {
        return Err(Error::new("it needs a resource that isn't made"));
    }
    if let Some(new) = &change.new {
        path::check_new(&change.path)?;
        check_frame(new, change, list)?;
    }
    Ok(())
}

/// Everything that a new file says about itself has to be as in the game's own: each stream that something is in has a
/// name, no other has, and what it starts with is there.
fn check_frame(NewFile { streams, default }: &NewFile, change: &Change, list: &List) -> Result<()> {
    let is_used = |stream: usize| change.put.iter().any(|put| usize::from(put.stream) == stream);
    let names: Vec<_> = streams.iter().filter(|name| !name.is_empty()).collect();
    if names.iter().any(|name| !STREAM_NAMES.contains(&name.as_str())) {
        return Err(Error::new("a bundle of the game has no stream with such a name"));
    }
    if names.iter().collect::<HashSet<_>>().len() < names.len() {
        return Err(Error::new("two of its streams have the same name"));
    }
    let is_named = |stream: usize| if names.is_empty() { stream == 0 } else { !streams[stream].is_empty() };
    if (0..streams.len()).any(|stream| is_used(stream) != is_named(stream)) {
        return Err(Error::new("its streams aren't the ones that something is in"));
    }
    let Some(id) = default else { return Ok(()) };
    let there = change.put.iter().find(|put| put.stream == 0 && put.id == *id);
    let kind = there.map(|put| match &list.made[put.made] {
        Made::Copy { of } => list.originals.get(*of).map_or(ResourceType(0), |original| original.kind),
        Made::Fields { .. } => ResourceType::GENESYS_OBJECT,
        Made::Texts { .. } => ResourceType::LANGUAGE,
        Made::Bytes { kind, .. } => *kind,
        Made::Moved { .. } | Made::Model { .. } => ResourceType::RENDERABLE,
    });
    if kind != Some(ResourceType::GENESYS_OBJECT) {
        return Err(Error::new("what it starts with isn't an object in its first stream").at(id));
    }
    Ok(())
}

impl Piece {
    pub(crate) fn size(&self) -> u64 {
        match self {
            Self::Ours { ours } => u64::from(*ours),
            Self::Theirs(within) | Self::Changed { changed: within, .. } => u64::from(within.size),
        }
    }

    /// How many of the pack's own bytes it needs.
    pub(crate) fn ours(&self) -> u64 {
        match self {
            Self::Ours { ours } => u64::from(*ours),
            Self::Changed { changed, bytes } => u64::from(changed.size.div_ceil(8)) + u64::from(*bytes),
            Self::Theirs(_) => 0,
        }
    }
}
