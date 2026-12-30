//! Reads a pack, which is a finished mod in one file, and applies it to the unchanged game that a player has.
//!
//! A pack says what changes, and has no byte of the game in it: what a mod takes from there is said as "copy that one",
//! and read from the player's own files. `docs/formats/pack.md` describes the file and has the reasons.
//!
//! **This crate is meant to be read by whoever wants to know whether it can be trusted,** so it's small and does little:
//!
//! - Nothing in a pack is ever run by us. The game does run something of it: programs for the graphics chip, where there
//!   are no files and no network. A script, which could reach both, is refused.
//! - Objects, texts and a car's models are read whole before the game gets them. Pictures, materials and programs for
//!   the graphics chip aren't, because nothing here can read them, and a broken one can crash the game. So a pack is
//!   something to have from somebody whom one trusts that far.
//! - A pack comes from a stranger. [`Pack::from_bytes`] looks at every size, count and path before it takes memory for
//!   them.
//! - [`Fit::of`] works out in memory what the pack makes of a game, and says everything that's in the way. Nothing is
//!   written until all of it fits, and then only into an empty folder: [`Fit::write`].
//! - It never goes online, starts no program and reads no program but for its version.
//! - It can't make a pack, and knows neither recipes nor names.
//!
//! | Module | What |
//! |---|---|
//! | `form` | What stands in a pack, as values |
//! | `file` | The file around it, and what a stranger's file is checked for |
//! | `path` | Which files a pack may name |
//! | `kind` | Which kinds of resources it may change, make and copy |
//! | `game` | The player's game: its bundles, and what's sold separately in it |
//! | `make` | Makes one resource out of the game's own and the pack's bytes |
//! | `model` | Reads a stranger's model whole, and moves parts of the game's |
//! | `cars` | Looks at a car's file as a whole, when a pack has changed its models |
//! | `corners` | Tells whoever makes a pack which model would get a material for other corners |
//! | `measured` | The box and the ball around parts that moved |
//! | `widget` | The JSON of a widget without blanks, which pieces can come from |
//! | `sum` | How an original is known |
//! | `text` | Finds what nobody sees in what a stranger wrote |
//! | `fit` | A pack and a game together |
//! | `over` | The same with a game that has other mods in it already |

mod cars;
mod corners;
mod error;
mod file;
mod fit;
mod form;
mod game;
mod kind;
mod make;
mod measured;
mod model;
mod over;
mod parts;
mod path;
mod sum;
mod text;
mod widget;

pub use cars::MOST_ADDED;
pub use corners::OtherCorners;
pub use error::{Cause, Error, Result};
pub use file::{MAGIC, Pack};
pub use fit::{Fit, Problem};
pub use form::{
    About, Block, Change, Credit, FORM, GIVEN_OUT, List, Made, NewFile, OneMod, Original, Part, Piece, Place, Put,
    Step, TakenOut, TextStep, Within,
};
pub use game::Game;
pub use make::{IMPORT, Parts};
pub use model::{Layout, Models, check_states, moved};
pub use over::{Clash, InTheWay, Over, Why};
pub use path::is_a_device;
pub use sum::{FEWEST_BYTES, Sum, sum_of};
pub use text::{hidden_in, on_one_line};
pub use widget::plain_widget;

/// The word for it, and the ending of its file.
pub const WORD: &str = "pack";
pub const ENDING: &str = "zmod";
/// Where one gets the newest installer. It's only ever said, and nothing here goes there.
const NEWEST: &str = "https://github.com/Radikahn/zenith-installer";
