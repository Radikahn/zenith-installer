//! Finds the game where stores put it, tells which version a folder has and whether the
//! installer has put mods into it, and knows how much that version has room for.
//!
//! ```no_run
//! use zenith_find::{Places, Version};
//!
//! for game in Places::of_this_computer().games() {
//!     let version = Version::of(&game.folder).expect("only folders with the game are in there");
//!     println!("{}: {version:?}", game.folder.display());
//! }
//! ```
//!
//! It only looks, and says it as plain values: what to tell a person about it is up to whoever asks.
//!
//! **It stands by itself.** Zenith's first start uses it, and so does the small installer with which players put mods
//! into their game. So it depends on nothing else of the toolkit, and on hardly anything at all.

mod added;
mod places;
mod sizes;
mod version;

pub use added::{BEFORE, MARK, ORIGINALS, RESTORE, has_added_mods, why_no_mod_from};
pub use places::{Place, Places, System, real};
pub use sizes::{FoundCars, Pool, Room, Sizes};
pub use version::Version;

/// The file that tells a folder is the game's.
pub const GAME_PROGRAM: &str = "NFS13.exe";
