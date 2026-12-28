//! What stands in a pack. The list at its front is this, as JSON.
//!
//! A field that isn't known here is an error, because half a mod would otherwise be applied without a word.

use serde::{Deserialize, Serialize};
use serde_json::Value as Json;
use zenith_formats::genesys::Path;
use zenith_formats::{Bundle, BundleFlags, ResourceId, ResourceType};

/// The form that this crate reads. It goes up whenever an older one couldn't read a pack any more.
pub const FORM: u32 = 1;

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
            Self::Copy { of } => found.push(*of),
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
            Self::Bytes { data, imports, graphics, .. } => {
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
