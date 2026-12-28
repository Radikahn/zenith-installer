use std::fmt;
use std::io;
use std::path::{Path, PathBuf};

use crate::ResourceId;

/// Why a file couldn't be read or written: what's wrong, and in which file and resource.
///
/// The text is for the person or the agent who asked, so hosts can show it as it is.
#[derive(Debug)]
pub struct Error {
    kind: ErrorKind,
    file: Option<PathBuf>,
    resource: Option<ResourceId>,
    message: String,
    source: Option<io::Error>,
}

pub type Result<T, E = Error> = std::result::Result<T, E>;

/// What sort of problem an [`Error`] is, for code that has to decide something.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErrorKind {
    /// The computer couldn't read or write the file.
    File,
    /// It's something else than was expected: not a bundle, not a resource of this type.
    Mismatch,
    /// It may be fine, but it has a layout or a value that this crate doesn't know. That's what
    /// to expect from other versions of the game.
    Unsupported,
    /// It contradicts itself: cut off, or a size that can't be.
    Damaged,
    /// What was asked for isn't there.
    Missing,
    /// The values can't be written as they are, such as two resources with one ID.
    Invalid,
}

impl Error {
    pub(crate) fn new(kind: ErrorKind, message: impl Into<String>) -> Self {
        Self { kind, file: None, resource: None, message: message.into(), source: None }
    }

    pub(crate) fn mismatch(message: impl Into<String>) -> Self {
        Self::new(ErrorKind::Mismatch, message)
    }

    pub(crate) fn unsupported(message: impl Into<String>) -> Self {
        Self::new(ErrorKind::Unsupported, message)
    }

    pub(crate) fn damaged(message: impl Into<String>) -> Self {
        Self::new(ErrorKind::Damaged, message)
    }

    pub(crate) fn missing(message: impl Into<String>) -> Self {
        Self::new(ErrorKind::Missing, message)
    }

    pub(crate) fn invalid(message: impl Into<String>) -> Self {
        Self::new(ErrorKind::Invalid, message)
    }

    pub(crate) fn io(source: io::Error) -> Self {
        Self { source: Some(source), ..Self::new(ErrorKind::File, "") }
    }

    /// Says where in a resource it was, in front of the message.
    pub(crate) fn at(mut self, place: impl fmt::Display) -> Self {
        self.message = format!("{place}: {}", self.message);
        self
    }

    pub fn kind(&self) -> ErrorKind {
        self.kind
    }

    /// The text without the file and the resource.
    pub(crate) fn message(&self) -> &str {
        &self.message
    }

    /// The resource with the problem, if it's in one.
    pub fn resource(&self) -> Option<ResourceId> {
        self.resource
    }

    /// Says which file it was, unless that's known already.
    ///
    /// ```
    /// use zenith_formats::Bundle;
    ///
    /// let error = Bundle::from_bytes("text").unwrap_err().in_file("NOTES.TXT");
    /// assert_eq!(error.to_string(), "NOTES.TXT: not a bundle, because it doesn't start with bnd2");
    /// ```
    pub fn in_file(mut self, path: impl AsRef<Path>) -> Self {
        self.file.get_or_insert_with(|| path.as_ref().to_owned());
        self
    }

    /// Says which resource it was, unless that's known already.
    pub fn in_resource(mut self, id: ResourceId) -> Self {
        self.resource.get_or_insert(id);
        self
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(file) = &self.file {
            write!(f, "{}: ", file.display())?;
        }
        if let Some(resource) = self.resource {
            write!(f, "resource {resource}: ")?;
        }
        match &self.source {
            Some(source) if self.message.is_empty() => write!(f, "{source}"),
            Some(source) => write!(f, "{}: {source}", self.message),
            None => f.write_str(&self.message),
        }
    }
}

impl std::error::Error for Error {
    // The source is part of the text already, so it isn't given again here: hosts that print
    // the whole chain would say it twice.
}

/// Something in a file that isn't as the game's own files have it, though it can be understood.
/// Files that other tools wrote are full of these. Reading strictly makes an [`Error`] of them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Warning {
    /// The resource it's about, or `None` if it's about the whole file.
    pub resource: Option<ResourceId>,
    pub message: String,
}

impl Warning {
    pub(crate) fn new(message: impl Into<String>) -> Self {
        Self { resource: None, message: message.into() }
    }

    pub(crate) fn in_resource(mut self, id: ResourceId) -> Self {
        self.resource.get_or_insert(id);
        self
    }
}

impl fmt::Display for Warning {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(resource) = self.resource {
            write!(f, "resource {resource}: ")?;
        }
        f.write_str(&self.message)
    }
}
