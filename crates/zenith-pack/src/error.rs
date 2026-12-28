use std::fmt;

use zenith_formats::ErrorKind;

use crate::text::{of_others, seen};

/// Said of anything in a layout that `zenith-formats` doesn't know.
const UNKNOWN: &str = "this isn't laid out as the game has it. Maybe it's made for another game, or for another version \
                       of this one";

/// Why a pack can't be read or applied, as a sentence for the person who has it.
///
/// Names out of a stranger's list can stand in it, so every way to make one takes out what nobody sees: see [`seen`].
/// What's quoted is cut by itself as well.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Error {
    message: String,
    cause: Cause,
}

/// What it's about, for whoever says what would help. The message has the rest.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cause {
    /// The pack is for another version of the game than this one.
    Version,
    /// A file of this game isn't as in the unchanged one, or can't be read. With the unchanged game it could fit.
    Game,
    /// The pack brings something that would run as a script, or that lets a script of the game do more.
    Script,
    /// The pack changes what one has to leave alone: something that's sold separately, or of which nobody can tell that
    /// it isn't.
    Protected,
    /// Anything else that's wrong with the pack.
    Pack,
}

impl Cause {
    /// Whether it's the pack that can't go in, and no other game of its version would take it either.
    pub fn is_refusal(self) -> bool {
        matches!(self, Self::Script | Self::Protected | Self::Pack)
    }
}

pub type Result<T, E = Error> = std::result::Result<T, E>;

impl Error {
    pub(crate) fn new(message: impl Into<String>) -> Self {
        Self { message: seen(message.into()), cause: Cause::Pack }
    }

    pub(crate) fn because(self, cause: Cause) -> Self {
        Self { cause, ..self }
    }

    /// Of something that was read from the game.
    pub(crate) fn of_the_game(error: impl Into<Self>) -> Self {
        error.into().because(Cause::Game)
    }

    pub fn cause(&self) -> Cause {
        self.cause
    }

    /// What was looked at, in front of the message.
    pub(crate) fn at(self, place: impl fmt::Display) -> Self {
        Self { message: seen(format!("{place}: {}", self.message)), ..self }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for Error {}

/// What it means for a player comes first. The reason behind it helps whoever makes a pack, unless it names a part of a
/// program: that's advice for people who write one.
impl From<zenith_formats::Error> for Error {
    fn from(error: zenith_formats::Error) -> Self {
        let (kind, reason) = (error.kind(), of_others(error));
        Self::new(match kind {
            ErrorKind::Unsupported if reason.contains("::") => UNKNOWN.to_owned(),
            ErrorKind::Unsupported => format!("{UNKNOWN} ({reason})"),
            _ => reason,
        })
    }
}

impl From<zenith_formats::sold::Refusal> for Error {
    fn from(refusal: zenith_formats::sold::Refusal) -> Self {
        Self::new(of_others(refusal)).because(Cause::Protected)
    }
}
