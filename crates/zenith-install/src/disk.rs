//! Every change to the disk goes through here, so that a test can stop between any two of them, like a power cut.
//! Nothing here tidies up after an error, because a power cut wouldn't either.
//!
//! **No file is ever written into that's there already.** Most files of the copy are hard links to the unchanged game,
//! and both would change. So something new is written under a name of its own, and then renamed.

use std::cell::{Cell, OnceCell};
use std::fs::{self, File, FileTimes, Metadata};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::error::shown;
use crate::{Error, Result};

const TRIES: usize = 40;
const MOMENT: Duration = Duration::from_millis(50);

/// The changes of one piece of work.
#[derive(Debug, Default)]
pub struct Disk {
    /// How many more there are until it stops. Only in tests.
    pub(crate) left: Option<Cell<usize>>,
    /// Whether it only stops once, like a file that another program holds for a while.
    goes_on: bool,
    /// As if this were a disk where a file can't have two names.
    pub(crate) has_no_links: bool,
    /// As if this were Windows, where nobody can replace a file that's marked as read-only.
    minds_marks: bool,
}

impl Disk {
    /// One that stops before the change after so many, and leaves half a file where it stops while writing one.
    pub fn that_stops_after(changes: usize) -> Self {
        Self { left: Some(Cell::new(changes)), ..Self::default() }
    }

    /// One that fails before the change after so many, and then does all others.
    pub fn that_fails_once_after(changes: usize) -> Self {
        Self { goes_on: true, ..Self::that_stops_after(changes) }
    }

    pub fn without_links(self) -> Self {
        Self { has_no_links: true, ..self }
    }

    pub fn that_minds_marks(self) -> Self {
        Self { minds_marks: true, ..self }
    }

    /// Asked before it's decided what happens: afterwards somebody would have to help before anything else works.
    /// The mark isn't ours to take away, because the unchanged game has the same file.
    pub(crate) fn may_replace(&self, path: &Path) -> Result<()> {
        let is_marked = || fs::symlink_metadata(path).is_ok_and(|about| about.permissions().readonly());
        if (self.minds_marks || cfg!(windows)) && is_marked() {
            return Err(Error::new(format!(
                "Nothing was changed, because {} is marked as read-only, and Windows lets nobody replace such a file. \
                 Right-click the folder of your copy, choose \"Properties\", take away \"Read-only\" for everything in \
                 it, then try again.",
                shown(path)
            )));
        }
        Ok(())
    }

    pub(crate) fn step(&self) -> Result<()> {
        if let Some(left) = &self.left {
            let next = left.get().checked_sub(1);
            left.set(next.unwrap_or(if self.goes_on { usize::MAX } else { 0 }));
            next.ok_or_else(|| Error::new("stopped by a test"))?;
        }
        Ok(())
    }

    /// Writes a new file, and it's on the disk before anything that counts on it.
    pub(crate) fn write(&self, path: &Path, bytes: &[u8]) -> Result<()> {
        self.delete(path)?;
        self.step()?;
        let mut file = File::create_new(path).map_err(Error::file(path))?;
        if self.left.is_some() {
            file.write_all(&bytes[..bytes.len() / 2]).map_err(Error::file(path))?;
            self.step()?;
            return file.write_all(&bytes[bytes.len() / 2..]).map_err(Error::file(path));
        }
        file.write_all(bytes).and_then(|()| file.sync_all()).map_err(Error::file(path))
    }

    /// One of its own, that looks the same from outside: see [`Seen`].
    pub(crate) fn copy(&self, from: &Path, to: &Path) -> Result<()> {
        let bytes = fs::read(from).map_err(Error::file(from))?;
        self.write(to, &bytes)?;
        let time = fs::metadata(from).and_then(|about| about.modified()).map_err(Error::file(from))?;
        let file = File::options().write(true).open(to).map_err(Error::file(to))?;
        file.set_times(FileTimes::new().set_modified(time)).map_err(Error::file(to))
    }

    /// Gives a file a second name, which takes no room. Where the disk can't do that, it's a copy.
    pub(crate) fn link(&self, from: &Path, to: &Path) -> Result<()> {
        self.delete(to)?;
        self.step()?;
        if !self.has_no_links && fs::hard_link(from, to).is_ok() {
            return Ok(());
        }
        self.copy(from, to)
    }

    pub(crate) fn rename(&self, from: &Path, to: &Path) -> Result<()> {
        self.step()?;
        patiently(|| fs::rename(from, to)).map_err(Error::file(to))
    }

    pub(crate) fn delete(&self, path: &Path) -> Result<()> {
        // Not a change if there's none, and most often there's none.
        if fs::symlink_metadata(path).is_err() {
            return Ok(());
        }
        self.step()?;
        unless_gone(patiently(|| fs::remove_file(path))).map_err(Error::file(path))
    }

    pub(crate) fn make_folders(&self, path: &Path) -> Result<()> {
        if path.is_dir() {
            return Ok(());
        }
        self.step()?;
        fs::create_dir_all(path).map_err(Error::file(path))
    }

    /// A folder with something in it stays.
    pub(crate) fn delete_empty_folder(&self, path: &Path) -> Result<()> {
        self.step()?;
        match fs::remove_dir(path) {
            Err(error) if error.kind() == io::ErrorKind::DirectoryNotEmpty => Ok(()),
            done => unless_gone(done).map_err(Error::file(path)),
        }
    }

    pub(crate) fn delete_folder(&self, path: &Path) -> Result<()> {
        if !path.exists() {
            return Ok(());
        }
        self.step()?;
        unless_gone(fs::remove_dir_all(path)).map_err(Error::file(path))
    }
}

/// Windows' virus scanner opens each new file for a moment, and nobody can rename or delete it meanwhile. So that isn't an
/// error before it has lasted for two seconds.
fn patiently(mut work: impl FnMut() -> io::Result<()>) -> io::Result<()> {
    const IN_USE: i32 = 32;
    for _ in 0..TRIES {
        match work() {
            Err(error) if error.kind() == io::ErrorKind::PermissionDenied || is_code(&error, IN_USE) => {
                thread::sleep(MOMENT);
            }
            done => return done,
        }
    }
    work()
}

fn is_code(error: &io::Error, code: i32) -> bool {
    cfg!(windows) && error.raw_os_error() == Some(code)
}

fn unless_gone(done: io::Result<()>) -> io::Result<()> {
    match done {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        other => other,
    }
}

/// A file whose sum was taken, and by what one sees without reading it whether it's still that one. Two are the same if
/// their sums are.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Seen {
    pub sha256: String,
    pub size: u64,
    /// When it was written last, in nanoseconds since 1970. It stays with a file that gets another name or a second one.
    pub time: u64,
}

impl Seen {
    pub fn is_of(&self, bytes: &[u8]) -> bool {
        self.sha256 == sum_of(bytes)
    }
}

impl PartialEq for Seen {
    fn eq(&self, other: &Self) -> bool {
        self.sha256 == other.sha256
    }
}

impl Eq for Seen {}

/// A place on the disk, whether there's a file or not. What's in it is only read if there's no other way to tell, and
/// then once: all that somebody put in can be 5 GB.
pub(crate) struct Look {
    path: PathBuf,
    /// The size and the time. Missing if there's no file.
    about: Option<(u64, u64)>,
    sum: OnceCell<String>,
}

impl Look {
    pub fn at(path: impl Into<PathBuf>) -> Result<Self> {
        let path = path.into();
        let about = match fs::metadata(&path) {
            Ok(about) if about.is_file() => Some((about.len(), time_of(&about))),
            Ok(_) => return Err(Error::new(format!("{} is a folder, and a file belongs there.", shown(&path)))),
            Err(error) if matches!(error.kind(), io::ErrorKind::NotFound | io::ErrorKind::NotADirectory) => None,
            Err(error) => return Err(Error::file(&path)(error)),
        };
        Ok(Self { path, about, sum: OnceCell::new() })
    }

    pub fn is_there(&self) -> bool {
        self.about.is_some()
    }

    pub fn size(&self) -> u64 {
        self.about.map_or(0, |(size, _)| size)
    }

    fn sum(&self) -> Result<&str> {
        if let Some(known) = self.sum.get() {
            return Ok(known);
        }
        let mut file = File::open(&self.path).map_err(Error::file(&self.path))?;
        let mut sum = Sha256::new();
        pour(&mut file, |part| {
            sum.update(part);
            Ok(())
        })
        .map_err(Error::file(&self.path))?;
        Ok(self.sum.get_or_init(|| in_letters(&sum.finalize())))
    }

    /// Reads it.
    pub fn seen(&self) -> Result<Option<Seen>> {
        let Some((size, time)) = self.about else { return Ok(None) };
        Ok(Some(Seen { sha256: self.sum()?.to_owned(), size, time }))
    }

    pub fn has_sum(&self, sha256: &str) -> Result<bool> {
        Ok(self.is_there() && self.sum()? == sha256)
    }

    /// Whether it's this file, or there's none either. Only read if somebody wrote it at another time.
    pub fn is(&self, seen: Option<&Seen>) -> Result<bool> {
        match (self.about, seen) {
            (Some((size, _)), Some(seen)) if size != seen.size => Ok(false),
            (Some((_, time)), Some(seen)) => Ok(time == seen.time || self.sum()? == seen.sha256),
            (None, None) => Ok(true),
            _ => Ok(false),
        }
    }

    /// The same, but it's read in any case: for what's about to be written, or written over.
    pub fn is_certainly(&self, seen: Option<&Seen>) -> Result<bool> {
        Ok(match seen {
            Some(seen) => self.size() == seen.size && self.has_sum(&seen.sha256)?,
            None => !self.is_there(),
        })
    }

    /// Whether two places have the same in them. Most files of the game are one file with two names.
    pub fn is_like(&self, other: &Self) -> Result<bool> {
        match (self.about, other.about) {
            (Some(one), Some(two)) => Ok(one == two || one.0 == two.0 && self.sum()? == other.sum()?),
            (None, None) => Ok(true),
            _ => Ok(false),
        }
    }
}

pub(crate) fn time_of(about: &Metadata) -> u64 {
    let since = about.modified().ok().and_then(|time| time.duration_since(UNIX_EPOCH).ok()).unwrap_or_default();
    u64::try_from(since.as_nanos()).unwrap_or_default()
}

/// Reads to the end, a piece at a time.
pub(crate) fn pour(from: &mut dyn Read, mut take: impl FnMut(&[u8]) -> io::Result<()>) -> io::Result<()> {
    let mut part = vec![0; 1 << 20];
    loop {
        match from.read(&mut part)? {
            0 => return Ok(()),
            size => take(&part[..size])?,
        }
    }
}

pub(crate) fn in_letters(sum: &[u8]) -> String {
    sum.iter().map(|byte| format!("{byte:02x}")).collect()
}

pub(crate) fn sum_of(bytes: &[u8]) -> String {
    in_letters(&Sha256::digest(bytes))
}
