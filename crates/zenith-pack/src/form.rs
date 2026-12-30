//! What stands in a pack. The list at its front is this, as JSON.
//!
//! A field that isn't known here is an error, because half a mod would otherwise be applied without a word.

use serde::{Deserialize, Serialize};
use serde_json::Value as Json;
use zenith_formats::genesys::Path;
use zenith_formats::{Bundle, BundleFlags, ResourceId, ResourceType};

use crate::kind;

/// The newest form that this crate understands. It goes up whenever an older program couldn't read a pack any more, and a
/// pack has the lowest one that says all of it: see [`List::form`].
///
/// 1. What the first public installer reads. It stays as it is.
/// 2. A car's models: parts of one that moved ([`Made::Moved`]), one of the maker's own ([`Made::Model`]), and which is
///    drawn when and where. Given out on 28 December 2026, and it stays as it is too.
pub const FORM: u32 = 2;

/// The newest form that's given out. One above it can still change, so a pack of it would be read wrongly later, or not at
/// all: [`Pack::read`](crate::Pack::read) takes none, and says that it needs a newer program. Whoever works on the next
/// form reads it with [`Pack::read_to_try`](crate::Pack::read_to_try).
pub const GIVEN_OUT: u32 = 2;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct List {
    pub about: About,
    /// The version of the game that it was built for, such as `1.0.0.0`.
    pub game: String,
    /// The pack's own bytes, in the order of the file.
    pub blocks: Vec<Block>,
    pub originals: Vec<Original>,
    pub made: Vec<Made>,
    /// Sorted by path, and none twice.
    pub files: Vec<Change>,
}

/// What the maker says about the pack. Nobody has checked any of it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct About {
    pub title: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub about: String,
    pub author: String,
    /// Of the mod.
    pub version: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub licence: Option<String>,
    /// Whose work is in it beside the author's.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub credits: Vec<Credit>,
    /// The mods that it was built from.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mods: Vec<OneMod>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Credit {
    pub what: String,
    pub by: String,
    pub licence: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OneMod {
    pub title: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub about: String,
}

/// Some bytes of the pack's own, packed with zlib.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Block {
    pub packed: u32,
    pub size: u32,
}

/// A resource of the unchanged game that's changed, copied or taken out. Others are named by their place in the list of
/// these.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Original {
    #[serde(rename = "type")]
    pub kind: ResourceType,
    /// A place where the game has it. There can be more.
    pub file: String,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub stream: u8,
    pub id: ResourceId,
    /// All its bytes, unpacked.
    pub size: u64,
    /// Over all of it: see [`sum_of`](crate::sum_of). Missing if there's so little in it that the sum would give it away.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sum: Option<String>,
}

/// A resource that the pack makes. It goes into one or many files.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "way", rename_all = "snake_case", deny_unknown_fields)]
pub enum Made {
    /// An original as it is, for another place.
    Copy { of: usize },
    /// An object of the game's database, changed in these steps.
    Fields { of: usize, steps: Vec<Step> },
    /// A list of texts, changed in these steps.
    Texts { of: usize, steps: Vec<TextStep> },
    /// Put together from pieces of originals and the pack's own bytes.
    Bytes {
        #[serde(rename = "type")]
        kind: ResourceType,
        /// The [`Block`] that the pack's own pieces are cut from, one after the other. They use up all of it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        block: Option<usize>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        data: Vec<Piece>,
        /// The table of what it points at, 16 bytes for each: see [`Parts`](crate::Parts).
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        imports: Vec<Piece>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        graphics: Vec<Piece>,
    },
    /// Some parts of a car's model (`Renderable`), by their places in it from the front, each corner moved by so many of
    /// the smallest steps along each axis that the file knows. The box around each part and the ball around all of them
    /// are measured anew, and bones that no car has go where they move nothing.
    Moved { of: usize, meshes: Vec<u16>, by: [i16; 3] },
    /// A part of a car (`Renderable`) that's the maker's own. It's said as in [`Made::Bytes`], and then read whole.
    /// That it's somebody's own is written here and not guessed: a row of numbers in it can be the game's by chance.
    Model {
        block: usize,
        data: Vec<Piece>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        imports: Vec<Piece>,
        graphics: Vec<Piece>,
    },
}

/// What a resource is put together from.
pub(crate) struct Pieces<'a> {
    pub kind: ResourceType,
    pub block: Option<usize>,
    pub data: &'a [Piece],
    pub imports: &'a [Piece],
    pub graphics: &'a [Piece],
}

// Whoever adds something to a pack has to say here which form knows it. That's why nothing is left to "all others", and
// each part names all its fields: a new one doesn't compile until somebody has thought about it. One that can be left out
// counts only where it's there.

/// The lowest form that knows all of these.
fn newest(forms: impl IntoIterator<Item = u32>) -> u32 {
    forms.into_iter().max().unwrap_or(1)
}

impl List {
    /// The form that a pack with this list has: the lowest that knows everything in it.
    pub fn form(&self) -> u32 {
        let Self { about, game: _, blocks, originals, made, files } = self;
        let forms = blocks.iter().map(Block::form).chain(originals.iter().map(Original::form));
        let forms = forms.chain(made.iter().map(Made::form)).chain(files.iter().map(Change::form));
        newest(forms.chain([about.form()]))
    }
}

impl About {
    fn form(&self) -> u32 {
        let Self { title: _, about: _, author: _, version: _, licence: _, credits, mods } = self;
        newest(credits.iter().map(Credit::form).chain(mods.iter().map(OneMod::form)))
    }
}

impl Credit {
    fn form(&self) -> u32 {
        let Self { what: _, by: _, licence: _ } = self;
        1
    }
}

impl OneMod {
    fn form(&self) -> u32 {
        let Self { title: _, about: _ } = self;
        1
    }
}

impl Block {
    fn form(&self) -> u32 {
        let Self { packed: _, size: _ } = self;
        1
    }
}

impl Original {
    fn form(&self) -> u32 {
        let Self { kind, file: _, stream: _, id: _, size: _, sum: _ } = self;
        kind::form(*kind)
    }
}

impl Made {
    fn form(&self) -> u32 {
        match self {
            Self::Copy { of: _ } => 1,
            Self::Fields { of: _, steps } => newest(steps.iter().map(Step::form)),
            Self::Texts { of: _, steps } => newest(steps.iter().map(TextStep::form)),
            Self::Bytes { kind, block: _, data, imports, graphics } => {
                let pieces = [data, imports, graphics].into_iter().flatten().map(Piece::form);
                newest(pieces.chain([kind::form(*kind)]))
            }
            Self::Moved { of: _, meshes: _, by: _ } | Self::Model { block: _, data: _, imports: _, graphics: _ } => 2,
        }
    }
}

impl Step {
    fn form(&self) -> u32 {
        match self {
            Self::Set { at: _, to: _ } | Self::Insert { at: _, to: _ } | Self::Remove { at: _ } => 1,
            Self::SetLike { at: _, like, but } | Self::InsertLike { at: _, like, but } => {
                newest(but.iter().map(Self::form).chain([like.form()]))
            }
        }
    }
}

impl Place {
    fn form(&self) -> u32 {
        let Self { of: _, at: _ } = self;
        1
    }
}

impl TextStep {
    fn form(&self) -> u32 {
        match self {
            Self::Ours { number: _, text: _ } | Self::Theirs { number: _, of: _, there: _ } => 1,
        }
    }
}

impl Piece {
    fn form(&self) -> u32 {
        match self {
            Self::Ours { ours: _ } => 1,
            Self::Changed { changed: within, bytes: _ } | Self::Theirs(within) => within.form(),
        }
    }
}

impl Within {
    fn form(&self) -> u32 {
        let Self { of: _, part, at: _, size: _ } = self;
        match part {
            Part::Data | Part::Imports | Part::Graphics | Part::Widget => 1,
        }
    }
}

impl Change {
    fn form(&self) -> u32 {
        let Self { path: _, new, put, take_out } = self;
        let forms = new.iter().map(NewFile::form).chain(put.iter().map(Put::form));
        newest(forms.chain(take_out.iter().map(TakenOut::form)))
    }
}

impl NewFile {
    fn form(&self) -> u32 {
        let Self { streams: _, default: _ } = self;
        1
    }
}

impl Put {
    fn form(&self) -> u32 {
        let Self { stream: _, id: _, was: _, made: _ } = self;
        1
    }
}

impl TakenOut {
    fn form(&self) -> u32 {
        let Self { stream: _, id: _, was: _ } = self;
        1
    }
}

/// One change to an object. Paths go by the hashes of fields.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case", deny_unknown_fields)]
pub enum Step {
    /// Another value. As JSON, in the form of `Types::from_json`.
    Set {
        at: Path,
        to: Json,
    },
    /// The value that an original has somewhere, with these changes.
    SetLike {
        at: Path,
        like: Place,
        but: Vec<Step>,
    },
    /// A new element: before the one that the path leads to, or at the end if it leads to the list.
    Insert {
        at: Path,
        to: Json,
    },
    InsertLike {
        at: Path,
        like: Place,
        but: Vec<Step>,
    },
    Remove {
        at: Path,
    },
}

/// A place in an original, as the game has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Place {
    pub of: usize,
    pub at: Path,
}

/// One text, by its number.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged, deny_unknown_fields)]
pub enum TextStep {
    /// Our own. It takes the place of the one with this number, if there is one.
    Ours { number: u32, text: String },
    /// The text that an original has under a number, such as the same one in another language.
    Theirs { number: u32, of: usize, there: u32 },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged, deny_unknown_fields)]
pub enum Piece {
    /// So many of the pack's own bytes, the next ones.
    Ours {
        ours: u32,
    },
    /// Some bytes of an original, and `bytes` of them are others. The pack's own next bytes say which: a bit for each
    /// byte of the original, the lowest first, filled up to whole bytes, and then the ones that come there.
    Changed {
        changed: Within,
        bytes: u32,
    },
    Theirs(Within),
}

/// Some bytes of an original.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Within {
    pub of: usize,
    pub part: Part,
    pub at: u32,
    pub size: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Part {
    Data,
    Imports,
    Graphics,
    /// The data of a widget with its JSON written without blanks: see [`plain_widget`](crate::plain_widget).
    Widget,
}

/// What becomes of one file of the game, or a new one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Change {
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub new: Option<NewFile>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub put: Vec<Put>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub take_out: Vec<TakenOut>,
}

/// What a bundle says about itself, for one that the game doesn't have. Its flags follow from this, as in every bundle
/// of the game that's packed: see [`empty`](Self::empty).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewFile {
    /// The names of its four streams, empty where there's none. All are empty in one that isn't divided.
    pub streams: [String; 4],
    /// The object in the first stream that the game starts with, such as the screen in the file of a screen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default: Option<ResourceId>,
}

impl NewFile {
    /// The bundle with nothing in it yet.
    pub fn empty(&self) -> Bundle {
        let mut bundle = Bundle::new();
        bundle.streams = self.streams.clone();
        if self.streams.iter().any(|name| !name.is_empty()) {
            bundle.flags |= BundleFlags::MULTISTREAM;
        }
        if let Some(id) = self.default {
            bundle.flags |= BundleFlags::DEFAULT_RESOURCE;
            (bundle.default_id, bundle.default_stream) = (id, 0);
        }
        bundle
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Put {
    #[serde(default, skip_serializing_if = "is_zero")]
    pub stream: u8,
    pub id: ResourceId,
    /// The original that's there before. Without it, the place has to be empty.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub was: Option<usize>,
    pub made: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TakenOut {
    #[serde(default, skip_serializing_if = "is_zero")]
    pub stream: u8,
    pub id: ResourceId,
    pub was: usize,
}

fn is_zero(stream: &u8) -> bool {
    *stream == 0
}

impl Made {
    /// What it's put together from, if that's how it's made.
    pub(crate) fn pieces(&self) -> Option<Pieces<'_>> {
        match self {
            Self::Bytes { kind, block, data, imports, graphics } => {
                Some(Pieces { kind: *kind, block: *block, data, imports, graphics })
            }
            Self::Model { block, data, imports, graphics } => {
                Some(Pieces { kind: ResourceType::RENDERABLE, block: Some(*block), data, imports, graphics })
            }
            Self::Copy { .. } | Self::Fields { .. } | Self::Texts { .. } | Self::Moved { .. } => None,
        }
    }

    /// Every original that something is taken from.
    pub fn sources(&self) -> Vec<usize> {
        fn of_steps(steps: &[Step], found: &mut Vec<usize>) {
            for step in steps {
                if let Step::SetLike { like, but, .. } | Step::InsertLike { like, but, .. } = step {
                    found.push(like.of);
                    of_steps(but, found);
                }
            }
        }
        let mut found = Vec::new();
        match self {
            Self::Copy { of } | Self::Moved { of, .. } => found.push(*of),
            Self::Fields { of, steps } => {
                found.push(*of);
                of_steps(steps, &mut found);
            }
            Self::Texts { of, steps } => {
                found.push(*of);
                found.extend(steps.iter().filter_map(|step| match step {
                    TextStep::Theirs { of, .. } => Some(*of),
                    TextStep::Ours { .. } => None,
                }));
            }
            Self::Bytes { data, imports, graphics, .. } | Self::Model { data, imports, graphics, .. } => {
                let pieces = [data, imports, graphics].into_iter().flatten();
                found.extend(pieces.filter_map(|piece| match piece {
                    Piece::Theirs(within) | Piece::Changed { changed: within, .. } => Some(within.of),
                    Piece::Ours { .. } => None,
                }));
            }
        }
        found.sort_unstable();
        found.dedup();
        found
    }
}
