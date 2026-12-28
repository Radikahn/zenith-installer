use std::fmt;
use std::io;
use std::path::Path;

/// Why something wasn't done, as a sentence for the player.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Error {
    message: String,
    is_changed: bool,
}

pub type Result<T, E = Error> = std::result::Result<T, E>;

impl Error {
    /// Also for a program that brings a layer.
    pub fn new(message: impl Into<String>) -> Self {
        Self { message: message.into(), is_changed: false }
    }

    /// Somebody else has changed what we had put into the game.
    pub(crate) fn changed(file: &str) -> Self {
        let message = format!(
            "Some files here aren't as \"Zenith with friends\" and this program left them ({file}). Start \"Zenith with \
             friends\" once more, then this."
        );
        Self { message, is_changed: true }
    }

    /// Whether files that we had changed aren't ours any more. Then nothing of the game was touched, the mods wait, and
    /// the game has to be made anew before they can go in again.
    pub fn is_changed(&self) -> bool {
        self.is_changed
    }

    /// For something with a file.
    pub fn file(path: &Path) -> impl FnOnce(io::Error) -> Self {
        let path = shown(path);
        move |error| match error.kind() {
            io::ErrorKind::StorageFull => {
                Self::new(format!("There isn't enough room on the disk ({path}). Make some, then try again."))
            }
            io::ErrorKind::PermissionDenied => Self::new(format!(
                "Windows doesn't let this program write to {path}. If the game or \"Zenith with friends\" is running, \
                 close it, then try again."
            )),
            _ => Self::new(format!("{path}: {error}")),
        }
    }
}

/// A path as people know it. Windows' own way to write a whole one begins with signs that nobody has seen.
pub(crate) fn shown(path: &Path) -> String {
    let path = path.display().to_string();
    match path.strip_prefix(r"\\?\UNC\") {
        Some(rest) => format!(r"\\{rest}"),
        None => path.strip_prefix(r"\\?\").unwrap_or(&path).to_owned(),
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for Error {}

impl From<zenith_pack::Error> for Error {
    fn from(error: zenith_pack::Error) -> Self {
        Self::new(error.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_are_shown_as_people_know_them() {
        for (path, known) in [
            (r"\\?\C:\Games\Zenith", r"C:\Games\Zenith"),
            (r"\\?\UNC\server\games", r"\\server\games"),
            ("/home/a/Zenith", "/home/a/Zenith"),
        ] {
            assert_eq!(shown(Path::new(path)), known);
        }
    }
}
