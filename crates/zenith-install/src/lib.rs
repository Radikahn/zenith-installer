//! Puts [packs](../../../docs/formats/pack.md) into the copy of the game that "Zenith with friends" made, and takes them out
//! again. No window: `zenith-installer` has that.
//!
//! **Whatever is asked for is the same work.** What every file of the game has to be is worked out from the start: as it
//! was before the first pack, and then the packs that should be in, in their order. That's written beside the game.
//! Then a file says what's going to happen, and from then on it's decided. Then each file is put in its place, in one
//! step. Whoever comes later and finds that file finishes the work first. So it can be stopped at any moment, and there's
//! no other repairing.
//!
//! **The unchanged game in `Base` is only read.** Most files of `Game` are the same file under a second name, so nothing
//! is ever written into one that's there: see `disk`.
//!
//! | Module | What |
//! |---|---|
//! | `place` | Finds the folder, and says whether a file is as it was left |
//! | `dropped` | A stranger's file: a pack, or a zip with some |
//! | `layer` | Whole files that lie below all packs. For programs that bring some: `zenith-installer` doesn't |
//! | `ground` | What a pack may not change, because everybody on a server needs the same |
//! | `work` | Works out what comes, and does it |
//! | `record` | What's remembered between two starts |
//! | `disk` | Every change to the disk |

mod disk;
mod dropped;
mod error;
mod ground;
mod layer;
mod place;
mod record;
mod work;

pub use disk::Disk;
pub use dropped::{Found, packs_in};
pub use error::{Error, Result};
pub use layer::{Bring, Layer, Shelf, Whole};
pub use place::Place;
pub use record::{Listed, State};
pub use work::{Done, Installer, Now, Refused, Tell};
pub use zenith_pack::{Pack, on_one_line};
