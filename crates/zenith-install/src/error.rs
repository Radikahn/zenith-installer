use std::fmt;
use std::io;
use std::path::Path;

use zenith_find::{MARK, ORIGINALS};

/// Why something wasn't done, as a sentence for the player.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Error {
    message: String,
    about: About,
}

/// What has other words in somebody's own game: see [`Error::in_own_game`].
#[derive(Clone, Debug, PartialEq, Eq)]
enum About {
    Anything,
    /// This file of the game was changed by somebody else.
    Changed(String),
    /// Nobody may write to this at the moment.
    Forbidden(String),
    /// Only an administrator may write to the game.
    Rights,
    /// This is marked as read-only.
    Marked(String),
    /// Our list.
    List,
    /// Our folder with the originals is gone.
    Lost,
}

pub type Result<T, E = Error> = std::result::Result<T, E>;

impl Error {
    /// Also for a program that brings a layer.
    pub fn new(message: impl Into<String>) -> Self {
        Self { message: message.into(), about: About::Anything }
    }

    /// Somebody else has changed what we had put into the game.
    pub(crate) fn changed(file: &str) -> Self {
        let message = format!(
            "Some files here aren't as \"Zenith with friends\" and this program left them ({file}). Start \"Zenith with \
             friends\" once more, then this."
        );
        Self { message, about: About::Changed(file.to_owned()) }
    }

    /// Our folder can't be made in the game's.
    pub(crate) fn rights(folder: &Path) -> Self {
        let message = format!(
            "Windows only lets an administrator change what's in {}. Nothing was changed. Start this program as \
             administrator for that.",
            shown(folder)
        );
        Self { message, about: About::Rights }
    }

    pub(crate) fn marked(path: &Path) -> Self {
        Self { message: marked(&shown(path), "copy"), about: About::Marked(shown(path)) }
    }

    /// Somebody deleted our folder in their game, and this is the first file that isn't right because of it.
    pub(crate) fn lost(file: &str, why: &str) -> Self {
        let message = format!(
            "\"{ORIGINALS}\" is gone from the game's folder, and the originals of the files that mods had changed were in \
             it. So nothing else can go in or out yet. {file}: {why}"
        );
        Self { message, about: About::Lost }
    }

    pub(crate) fn list() -> Self {
        let message = "The list of the mods in this copy can't be read. A newer version of this program was here, or the \
                       list is damaged. Nothing was changed.";
        Self { message: message.to_owned(), about: About::List }
    }

    /// The same for somebody's own game. Nobody can make that anew but its store, and they may never have heard of "Zenith
    /// with friends".
    pub(crate) fn in_own_game(self) -> Self {
        let message = match &self.about {
            About::Anything | About::Rights | About::Lost => return self,
            About::Changed(file) => format!(
                "{file} isn't as this program left it, or the original that was kept here has changed. An update of the \
                 game can do that, or somebody by hand. Restore the original game first, then put your mods in again."
            ),
            About::Forbidden(path) => {
                format!(
                    "Windows doesn't let this program write to {path}. If the game is running, close it, then try again."
                )
            }
            About::Marked(path) => marked(path, "game"),
            About::List => format!(
                "The list of the mods in this game can't be read. A newer version of this program was here, or the list is \
                 damaged. Nothing was changed. If no newer version helps, let the store repair the game, then delete \
                 \"{ORIGINALS}\" and \"{MARK}\" from its folder."
            ),
        };
        Self { message, ..self }
    }

    /// Whether files that we had changed aren't ours any more. Then nothing of the game was touched, the mods wait, and
    /// the game has to be made anew before they can go in again.
    pub fn is_changed(&self) -> bool {
        matches!(self.about, About::Changed(_) | About::Lost)
    }

    /// Whether it would work as administrator. It's only that if our folder can't even be made in the game's.
    pub fn needs_rights(&self) -> bool {
        self.about == About::Rights
    }

    /// For something with a file.
    pub fn file(path: &Path) -> impl FnOnce(io::Error) -> Self {
        let path = shown(path);
        move |error| match error.kind() {
            io::ErrorKind::StorageFull => {
                Self::new(format!("There isn't enough room on the disk ({path}). Make some, then try again."))
            }
            io::ErrorKind::PermissionDenied => Self {
                message: format!(
                    "Windows doesn't let this program write to {path}. If the game or \"Zenith with friends\" is \
                     running, close it, then try again."
                ),
                about: About::Forbidden(path),
            },
            _ => Self::new(format!("{path}: {error}")),
        }
    }
}

fn marked(path: &str, what: &str) -> String {
    format!(
        "Nothing was changed, because {path} is marked as read-only, and Windows lets nobody replace such a file. \
         Right-click the folder of your {what}, choose \"Properties\", take away \"Read-only\" for everything in it, then \
         try again."
    )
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
