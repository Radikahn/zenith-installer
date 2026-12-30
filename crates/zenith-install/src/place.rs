//! Where a game is that packs go into. There are two kinds:
//!
//! - The folder that "Zenith with friends" made: the unchanged game in `Base`, and the one that's played in `Game`.
//! - Somebody's own game. There's no second one, so what's unchanged is worked out: the game as it lies there, with the
//!   originals that we keep in the place of the files that we changed.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
#[cfg(unix)]
use std::process::{Command, Stdio};

use serde::Deserialize;
use zenith_find::{GAME_PROGRAM, MARK, ORIGINALS};
use zenith_pack::Game;

use crate::disk::{Look, Seen};
use crate::error::shown;
use crate::record::{Name, is_a_bundle};
use crate::{Error, Result};

/// The unchanged game. It's only read.
const BASE: &str = "Base";
/// What's played: mostly the same files as in `Base`, and in the place of some, those with our mods.
const GAME: &str = "Game";
/// Where "Zenith with friends" keeps its own things. It makes `Game` anew when something in there has changed, and leaves
/// this alone. It's on the same disk, so files can go from one to the other without being copied.
const OWN: &str = "Own";
/// Ours, in there.
const OURS: &str = "added-mods";
/// Where "Zenith with friends" writes down which files it put into `Game`.
const THEIRS: &str = ".mw12/record.json";
/// The one file that "Zenith with friends" puts into `Game` without writing it into its record: its library. `Base` has
/// none either, so nobody can say which one it was. That goes for this name alone. Any other file that nobody knows is
/// somebody's change.
pub(crate) const LIBRARY: &str = "dinput8.dll";
/// Beside the person's own folder, if they chose no other one.
const USUAL: &str = "Zenith";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    root: PathBuf,
    kind: Kind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    /// From "Zenith with friends".
    Copy,
    /// Somebody's own game, with the program right in the folder.
    Own,
}

impl Place {
    /// The folder that somebody chose, whichever of the two kinds it is. One that could be both is a copy.
    pub fn of_any(chosen: &Path) -> Result<Self> {
        let is_copy = chosen.join(GAME).join(GAME_PROGRAM).is_file() || is_in_a_copy(chosen);
        if is_copy {
            return Self::of(chosen);
        }
        if !chosen.join(GAME_PROGRAM).is_file() {
            return Err(Error::new(format!(
                "There's no game in {}. Choose the folder with {GAME_PROGRAM} in it, or the one that \"Zenith with \
                 friends\" made.",
                shown(chosen)
            )));
        }
        if chosen.join(THEIRS).exists() {
            return Err(Error::new(format!(
                "Zenith built the game in {}, so its files aren't the original ones, and mods are made from those. Choose \
                 the folder where its store put the game.",
                shown(chosen)
            )));
        }
        let place = Self { root: chosen.canonicalize().map_err(Error::file(chosen))?, kind: Kind::Own };
        // Somebody can also come by a link to a part of a copy.
        if is_in_a_copy(&place.root) {
            return Self::of(&place.root);
        }
        if place.ours().is_symlink() { Err(is_link(&place.ours())) } else { Ok(place) }
    }

    /// The folder of a copy that somebody chose. The one inside of it that they know from playing is fine too.
    pub fn of(chosen: &Path) -> Result<Self> {
        let is_one = |folder: &Path| folder.join(GAME).join(GAME_PROGRAM).is_file();
        let inside =
            chosen.file_name().is_some_and(|name| [BASE, GAME].iter().any(|own| name.eq_ignore_ascii_case(own)));
        let root = match chosen.parent() {
            Some(around) if inside && is_one(around) => around,
            _ => chosen,
        };
        if !is_one(root) {
            return Err(Error::new(format!(
                "There's no copy from \"Zenith with friends\" in {}. Choose the folder with \"{BASE}\" and \"{GAME}\" in \
                 it.",
                shown(chosen)
            )));
        }
        if !root.join(BASE).join(GAME_PROGRAM).is_file() {
            return Err(Error::new(format!(
                "This copy was made without \"{BASE}\", the unchanged game, and mods are made from that. Start the newest \
                 \"Zenith with friends\" once, then this."
            )));
        }
        let place = Self { root: root.canonicalize().map_err(Error::file(root))?, kind: Kind::Copy };
        for folder in [place.game(), place.root.join(OWN), place.ours()] {
            if folder.is_symlink() {
                return Err(is_link(&folder));
            }
        }
        Ok(place)
    }

    /// Finds it without asking: around this program, then where it was the last time, then beside the program, and then
    /// where a copy goes if nobody says otherwise. Where stores put games, `zenith-find` looks.
    pub fn found(program: Option<&Path>, home: Option<&Path>, last: Option<&Path>) -> Option<Self> {
        let around = program.into_iter().flat_map(|program| program.ancestors().skip(1).take(3).map(Path::to_owned));
        let beside = program.and_then(Path::parent).map(|folder| folder.join(USUAL));
        let usual = home.map(|home| home.join(USUAL));
        around.chain(last.map(Path::to_owned)).chain(beside).chain(usual).find_map(|folder| Self::of_any(&folder).ok())
    }

    /// The folder as people know it.
    pub fn shown(&self) -> String {
        shown(&self.root)
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Whether it's somebody's own game, and no copy of it.
    pub fn is_own(&self) -> bool {
        self.kind == Kind::Own
    }

    /// Whether there's something in somebody's own game that [`Installer::restore`](crate::Installer::restore) could take
    /// away.
    pub fn can_restore(&self) -> bool {
        self.is_own() && (self.ours().exists() || self.mark().exists())
    }

    /// The one that's played.
    pub fn game(&self) -> PathBuf {
        match self.kind {
            Kind::Copy => self.root.join(GAME),
            Kind::Own => self.root.clone(),
        }
    }

    pub(crate) fn ours(&self) -> PathBuf {
        match self.kind {
            Kind::Copy => self.root.join(OWN).join(OURS),
            // No pack can name a file in there, because of the space.
            Kind::Own => self.root.join(ORIGINALS),
        }
    }

    /// The game with these files in the place of its own, or without one where there's none.
    pub(crate) fn with(&self, files: impl IntoIterator<Item = (Name, Option<PathBuf>)>) -> Result<Game> {
        let mut game = Game::open(&self.game())?;
        if self.is_own() {
            // The originals are bundles too, and aren't part of the game where they lie.
            let is_ours = |name: &&str| is_in_ours(name);
            let ours: Vec<_> = game.bundles().filter(is_ours).map(str::to_owned).collect();
            ours.iter().for_each(|name| game.put(name, None));
        }
        files.into_iter().for_each(|(name, file)| game.put(&name, file));
        Ok(game)
    }

    /// The unchanged game. `before` has the files that we changed: see [`with`](Self::with).
    pub(crate) fn unchanged(&self, before: impl IntoIterator<Item = (Name, Option<PathBuf>)>) -> Result<Game> {
        match self.kind {
            Kind::Copy => Ok(Game::open(&self.root.join(BASE))?),
            Kind::Own => Ok(self.with(before)?.without_added_mods()),
        }
    }

    /// An error in the words for this kind of place.
    pub(crate) fn in_its_words<T>(&self, done: Result<T>) -> Result<T> {
        if self.is_own() { done.map_err(Error::in_own_game) } else { done }
    }

    /// Whether our list may have a file with this name. In somebody's own game nothing but the game's data is touched,
    /// whatever the list says.
    pub(crate) fn may_have(&self, name: &str) -> bool {
        !self.is_own() || is_a_bundle(name) && !is_in_ours(name)
    }

    pub(crate) fn mark(&self) -> PathBuf {
        self.game().join(MARK)
    }

    pub(crate) fn read_mark(&self) -> Option<u64> {
        fs::read_to_string(self.mark()).ok()?.trim().parse().ok()
    }

    /// Where a file of the game is. Refuses links: what's behind one may belong to something else.
    pub(crate) fn file(&self, name: &str) -> Result<PathBuf> {
        let mut path = self.game();
        for part in name.split('/') {
            if ["", ".", ".."].contains(&part) {
                return Err(Error::new(format!(
                    "Nothing was changed, because {name:?} isn't the name of a file here."
                )));
            }
            path.push(part);
            if path.is_symlink() {
                return Err(is_link(&path));
            }
        }
        Ok(path)
    }

    /// What "Zenith with friends" put into the game, by name in capitals, with the sum of each.
    pub(crate) fn theirs(&self) -> Result<BTreeMap<String, String>> {
        /// Other fields may come. Only these are ours to know.
        #[derive(Default, Deserialize)]
        struct Record {
            files: BTreeMap<String, String>,
        }
        if self.is_own() {
            return Ok(BTreeMap::new());
        }
        let path = self.game().join(THEIRS);
        let record: Record = match fs::read(&path) {
            Ok(text) => serde_json::from_slice(&text).map_err(|error| {
                Error::new(format!(
                    "The list of what \"Zenith with friends\" did can't be read ({error}). Start that once more, then this."
                ))
            })?,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Record::default(),
            Err(error) => return Err(Error::file(&path)(error)),
        };
        Ok(record.files.into_iter().map(|(name, sum)| (name.to_ascii_uppercase(), sum)).collect())
    }

    /// What a file has to be if nobody has changed it since "Zenith with friends" was there. In somebody's own game that's
    /// what it was `before` the first pack.
    pub(crate) fn left(
        &self,
        theirs: &BTreeMap<String, String>,
        name: &str,
        before: impl FnOnce() -> Result<Option<Seen>>,
    ) -> Result<Left> {
        if self.is_own() {
            return Ok(Left::Before(before()?));
        }
        Ok(match theirs.get(&name.to_ascii_uppercase()) {
            Some(sum) => Left::Made(sum.clone()),
            None if name.eq_ignore_ascii_case(LIBRARY) => Left::Library,
            None => Left::Unchanged(Look::at(self.root.join(BASE).join(name))?),
        })
    }

    /// Windows, and Wine too, keep the program's file open while the game runs.
    pub(crate) fn nobody_plays(&self) -> Result<()> {
        if is_in_use(&self.game().join(GAME_PROGRAM))? {
            return Err(Error::new("The game is running. Quit it, then try again."));
        }
        Ok(())
    }
}

/// Whether it's in the folder that we have in somebody's own game, however Windows spells that.
fn is_in_ours(name: &str) -> bool {
    name.split('/').next().is_some_and(|first| first.eq_ignore_ascii_case(ORIGINALS))
}

/// Whether this is a part of a copy, under the name that it has there. Mods never go right into `Base`, even if `Game` is
/// missing.
fn is_in_a_copy(folder: &Path) -> bool {
    let (Some(name), Some(around)) = (folder.file_name(), folder.parent()) else { return false };
    let is_called = |own: &&str| name.eq_ignore_ascii_case(own);
    [BASE, GAME].iter().any(is_called)
        && [BASE, GAME, OWN].iter().any(|own| !is_called(own) && around.join(own).is_dir())
}

/// How a file was left before the first pack.
pub(crate) enum Left {
    /// One with this sum.
    Made(String),
    /// As it is here, in `Base`.
    Unchanged(Look),
    /// This, in somebody's own game. Nothing if there was no such file.
    Before(Option<Seen>),
    /// The [`LIBRARY`]. Nobody wrote down which one it was, so any that isn't ours is as they left it.
    Library,
}

impl Left {
    pub fn is(&self, look: &Look) -> Result<bool> {
        match self {
            Self::Made(sum) => look.has_sum(sum),
            Self::Unchanged(base) => look.is_like(base),
            Self::Before(before) => look.is(before.as_ref()),
            Self::Library => Ok(true),
        }
    }

    pub fn was(&self, seen: Option<&Seen>) -> Result<bool> {
        match self {
            Self::Made(sum) => Ok(seen.is_some_and(|seen| seen.sha256 == *sum)),
            Self::Unchanged(base) => base.is(seen),
            Self::Before(before) => Ok(before.as_ref() == seen),
            Self::Library => Ok(true),
        }
    }
}

fn is_link(path: &Path) -> Error {
    Error::new(format!("Nothing was changed, because {} is a link to somewhere else.", shown(path)))
}

/// Windows lets nobody write to a program that runs. Nothing is written here either.
#[cfg(windows)]
fn is_in_use(program: &Path) -> Result<bool> {
    const IN_USE: i32 = 32;
    match fs::File::options().write(true).open(program) {
        Err(error) if error.raw_os_error() == Some(IN_USE) => Ok(true),
        // It's only marked as one that nobody writes to, so this can't tell. If something is in the way, it shows when the
        // first file gets its name.
        Err(error) if error.kind() == std::io::ErrorKind::PermissionDenied => Ok(false),
        Err(error) => Err(Error::file(program)(error)),
        Ok(_) => Ok(false),
    }
}

/// There's no such rule elsewhere, so a small program of the system is asked.
#[cfg(unix)]
fn is_in_use(program: &Path) -> Result<bool> {
    let lsof = ["/usr/sbin/lsof", "/usr/bin/lsof"].into_iter().find(|place| Path::new(place).exists());
    // Only the game under Wine could have it open here. Without the program that tells, nobody knows.
    let Some(lsof) = lsof else { return Ok(false) };
    let asked = Command::new(lsof).args(["-w", "-t"]).arg(program).stdin(Stdio::null()).output();
    Ok(!asked.map_err(Error::file(Path::new(lsof)))?.stdout.is_empty())
}
