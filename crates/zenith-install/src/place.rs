//! The folder that "Zenith with friends" made: the unchanged game in `Base`, and the one that's played in `Game`.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
#[cfg(unix)]
use std::process::{Command, Stdio};

use serde::Deserialize;
use zenith_find::GAME_PROGRAM;

use crate::disk::{Look, Seen};
use crate::error::shown;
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
/// All that we leave in `Game` beside the files that packs change: a number that's in our record too. Once it's gone,
/// this is another `Game`.
const MARK: &str = ".zenith-added";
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
}

impl Place {
    /// The folder that somebody chose. The one inside of it that they know from playing is fine too.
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
        let place = Self { root: root.canonicalize().map_err(Error::file(root))? };
        for folder in [place.game(), place.root.join(OWN), place.ours()] {
            if folder.is_symlink() {
                return Err(is_link(&folder));
            }
        }
        Ok(place)
    }

    /// Finds it without asking: around this program, then where it was the last time, then beside the program, and then
    /// where it goes if nobody says otherwise.
    pub fn found(program: Option<&Path>, home: Option<&Path>, last: Option<&Path>) -> Option<Self> {
        let around = program.into_iter().flat_map(|program| program.ancestors().skip(1).take(3).map(Path::to_owned));
        let beside = program.and_then(Path::parent).map(|folder| folder.join(USUAL));
        let usual = home.map(|home| home.join(USUAL));
        around.chain(last.map(Path::to_owned)).chain(beside).chain(usual).find_map(|folder| Self::of(&folder).ok())
    }

    /// The folder as people know it.
    pub fn shown(&self) -> String {
        shown(&self.root)
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn base(&self) -> PathBuf {
        self.root.join(BASE)
    }

    pub fn game(&self) -> PathBuf {
        self.root.join(GAME)
    }

    pub(crate) fn ours(&self) -> PathBuf {
        self.root.join(OWN).join(OURS)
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

    /// What a file has to be if nobody has changed it since "Zenith with friends" was there.
    pub(crate) fn left(&self, theirs: &BTreeMap<String, String>, name: &str) -> Result<Left> {
        Ok(match theirs.get(&name.to_ascii_uppercase()) {
            Some(sum) => Left::Made(sum.clone()),
            None if name.eq_ignore_ascii_case(LIBRARY) => Left::Library,
            None => Left::Unchanged(Look::at(self.base().join(name))?),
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

/// How "Zenith with friends" left a file.
pub(crate) enum Left {
    /// One with this sum.
    Made(String),
    /// As it is here, in `Base`.
    Unchanged(Look),
    /// The [`LIBRARY`]. Nobody wrote down which one it was, so any that isn't ours is as they left it.
    Library,
}

impl Left {
    pub fn is(&self, look: &Look) -> Result<bool> {
        match self {
            Self::Made(sum) => look.has_sum(sum),
            Self::Unchanged(base) => look.is_like(base),
            Self::Library => Ok(true),
        }
    }

    pub fn was(&self, seen: Option<&Seen>) -> Result<bool> {
        match self {
            Self::Made(sum) => Ok(seen.is_some_and(|seen| seen.sha256 == *sum)),
            Self::Unchanged(base) => base.is(seen),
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
