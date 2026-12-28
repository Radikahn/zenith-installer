//! Puts mods into the copy of the game that "Zenith with friends" made, and takes them out again.
//!
//! All of the work is in `zenith-install`. This is what somebody starts, and what "Zenith with friends" starts itself
//! before and after it builds anew.
//!
//! | Module | What |
//! |---|---|
//! | `screen` | What the window shows and what its buttons do. Works on every system, so tests can use it |
//! | `window` | The window itself, for Windows. All that's `unsafe` is in there |
//! | `line` | The command line |
//!
//! Another program can be built on this library, with a title of its own and one more kind of file that it takes: see
//! [`Program`].

pub mod line;
pub mod screen;
#[cfg(windows)]
mod window;

use std::ffi::OsString;
use std::fmt::Debug;
use std::path::Path;
use std::process::ExitCode;

use zenith_install::{Done, Found, Installer, Result, Tell, packs_in};

/// The installer as it is.
pub const PROGRAM: Program = Program { title: "Zenith Installer", reads: None };

/// What a program is called, and what it takes besides mods.
#[derive(Clone, Copy, Debug)]
pub struct Program {
    /// Stands above the window.
    pub title: &'static str,
    /// Asked about each file before anybody looks for mods in it. It gives nothing for one that it doesn't know.
    pub reads: Option<Reads>,
}

/// The error is about the file as a whole.
pub type Reads = fn(&Path) -> Result<Option<Box<dyn More>>>;

/// Something besides mods that somebody can drop, and that goes into the game.
pub trait More: Debug + Send {
    /// What it is, in a line for whoever dropped it.
    fn says(&self) -> String;
    /// Only the last one of those that were dropped goes in, before all mods.
    fn install(&self, copy: &mut Installer, tell: Tell) -> Result<Done>;
}

/// What's in a file that somebody dropped.
pub(crate) enum Dropped {
    Mods(Vec<Found>),
    More(Box<dyn More>),
}

impl Program {
    /// The error is about the file as a whole.
    pub(crate) fn dropped(&self, file: &Path) -> Result<Dropped> {
        match self.reads.map(|reads| reads(file)).transpose()?.flatten() {
            Some(more) => Ok(Dropped::More(more)),
            None => packs_in(file).map(Dropped::Mods),
        }
    }
}

/// Files alone, or nothing, open the window: that's a click, or something that was dropped on the program. Anything with
/// `--` is for the command line.
pub fn run(program: &'static Program, given: Vec<OsString>) -> ExitCode {
    #[cfg(windows)]
    {
        if !given.iter().any(|word| word.to_string_lossy().starts_with("--")) {
            return window::run(program, given.into_iter().map(Into::into).collect());
        }
        window::use_console();
    }
    line::run(program, given)
}
