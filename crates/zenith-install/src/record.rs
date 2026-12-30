//! What we know about a game that packs went into: `Own/added-mods`, beside the `Game`, or a folder in somebody's own game.
//!
//! | In it | What |
//! |---|---|
//! | `record.json` | The packs in their order, and each file that they changed |
//! | `packs/` | The packs themselves |
//! | `build/` | The files of the lowest layer, in a folder that's called like its sum |
//! | `before/` | Each of these files as it was before the first pack |
//! | `new/`, `going.json` | Only while something is changed: what comes, and what it comes to |
//! | `lock` | Held while this program works |
//! | `READ ME.txt` | Only in somebody's own game: what this folder is |
//!
//! The `Game` of a copy can be made anew at any time without us, and then nothing of this is true any more but for the
//! packs. So it has a mark with a number, which the record and `going.json` have too. No path in here says where the game
//! is, so somebody can move the whole folder.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use zenith_find::BEFORE;

use crate::disk::{Disk, Seen};
use crate::{Error, Result};

pub(crate) const FORM: u32 = 1;

/// The name of a file in the game, with `/` between its parts.
pub(crate) type Name = String;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Record {
    pub form: u32,
    /// The number in the `Game` that `files` is about. Missing as long as nothing in it is ours.
    pub mark: Option<u64>,
    /// What lies below all packs. In the file it has the name of what it was made for first.
    #[serde(rename = "build", default, skip_serializing_if = "Option::is_none")]
    pub lowest: Option<Lowest>,
    pub packs: Vec<Listed>,
    /// Each file that isn't as it was before all that.
    pub files: BTreeMap<Name, Changed>,
    /// Made by us, the outer ones first.
    pub folders: Vec<Name>,
    /// What the last restoring left as it was. Only in somebody's own game.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub left: BTreeMap<Name, Alone>,
}

impl Default for Record {
    fn default() -> Self {
        Self {
            form: FORM,
            mark: None,
            lowest: None,
            packs: Vec::new(),
            files: BTreeMap::new(),
            folders: Vec::new(),
            left: BTreeMap::new(),
        }
    }
}

/// The lowest layer: see `layer`. There's one at most, and its files stay in our folder.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Lowest {
    pub about: Listed,
    pub files: BTreeMap<Name, Seen>,
    /// What it needs and doesn't bring, with the sum of each.
    pub there: BTreeMap<Name, String>,
}

impl Lowest {
    pub fn is_in(&self) -> bool {
        self.about.state == State::In
    }
}

impl Record {
    /// Everything that somebody has put in, and nothing done yet.
    pub fn where_all_wait(&self, waits: impl Fn(&Listed) -> Listed) -> Self {
        let lowest = self.lowest.as_ref().map(|lowest| Lowest { about: waits(&lowest.about), ..lowest.clone() });
        Self { lowest, packs: self.packs.iter().map(waits).collect(), left: self.left.clone(), ..Self::default() }
    }
}

/// A pack that somebody has put in, or the lowest layer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Listed {
    /// Of the pack's file, or whatever a layer is known by. No two have the same.
    pub sum: String,
    /// What its maker calls it.
    pub title: String,
    pub author: String,
    pub version: String,
    pub state: State,
    /// Why it isn't in the game, if there's a reason.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    /// In the game.
    In,
    /// Only kept here, until somebody puts it in again.
    Waiting,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Changed {
    /// Missing if there was no such file.
    pub before: Option<Seen>,
    pub now: Seen,
}

/// A file whose original didn't go back.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Alone {
    pub before: Option<Seen>,
    pub why: Reason,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Reason {
    /// Somebody else has changed it since, or an update has.
    Changed,
    /// It's still what a pack made, because the original that we kept isn't whole.
    Damaged,
}

/// It's decided, and only has to be done: see [`finish`](crate::Installer::open).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Going {
    pub form: u32,
    /// The number in the `Game` that it was decided for. It's not for any other one.
    pub mark: u64,
    pub files: BTreeMap<Name, Coming>,
    /// What counts when all of it is done.
    pub record: Record,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Coming {
    /// Before the first pack.
    pub before: Option<Seen>,
    /// When it was decided.
    pub was: Option<Seen>,
    /// Missing if the file goes.
    pub will: Option<Seen>,
}

/// Where these things are.
#[derive(Clone, Debug)]
pub(crate) struct Ours(pub PathBuf);

impl Ours {
    pub fn record(&self) -> PathBuf {
        self.0.join("record.json")
    }
    pub fn going(&self) -> PathBuf {
        self.0.join("going.json")
    }
    pub fn lock(&self) -> PathBuf {
        self.0.join("lock")
    }
    pub fn coming(&self) -> PathBuf {
        self.0.join("new")
    }
    pub fn before(&self) -> PathBuf {
        self.0.join(BEFORE)
    }
    pub fn packs(&self) -> PathBuf {
        self.0.join("packs")
    }
    pub fn layers(&self) -> PathBuf {
        self.0.join("build")
    }
    /// For whoever finds our folder in their game.
    pub fn read_me(&self) -> PathBuf {
        self.0.join("READ ME.txt")
    }
    /// Short, because Windows has a limit for whole paths.
    pub fn layer(&self, sum: &str) -> PathBuf {
        self.layers().join(&sum[..16])
    }
    pub fn pack(&self, sum: &str) -> PathBuf {
        self.packs().join(format!("{sum}.{}", zenith_pack::ENDING))
    }

    pub fn read_record(&self) -> Result<Record> {
        let record: Record = read(&self.record())?.unwrap_or_default();
        check(record.form, &record)?;
        Ok(record)
    }

    pub fn read_going(&self) -> Result<Option<Going>> {
        let going: Option<Going> = read(&self.going())?;
        if let Some(going) = &going {
            check(going.form, &going.record)?;
            going.files.keys().try_for_each(|name| check_name(name))?;
        }
        Ok(going)
    }

    /// Replaces it in one step.
    pub fn write(&self, disk: &Disk, path: &Path, what: &impl Serialize) -> Result<()> {
        let partial = path.with_extension("partial");
        let text = serde_json::to_vec_pretty(what).map_err(|error| Error::new(error.to_string()))?;
        disk.write(&partial, &text)?;
        disk.rename(&partial, path)
    }
}

fn read<T: DeserializeOwned>(path: &Path) -> Result<Option<T>> {
    match fs::read(path) {
        Ok(text) => serde_json::from_slice(&text).map(Some).map_err(|_| newer()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(Error::file(path)(error)),
    }
}

fn newer() -> Error {
    Error::list()
}

/// The game can write in its folder, so names from there aren't trusted.
fn check(form: u32, record: &Record) -> Result<()> {
    if form != FORM || record.form != FORM {
        return Err(newer());
    }
    let of_the_lowest = record.lowest.iter().flat_map(|lowest| lowest.files.keys().chain(lowest.there.keys()));
    record
        .files
        .keys()
        .chain(&record.folders)
        .chain(record.left.keys())
        .chain(of_the_lowest)
        .try_for_each(|name| check_name(name))?;
    let mut all = record.packs.iter().chain(record.lowest.as_ref().map(|lowest| &lowest.about));
    if all.all(|one| is_a_sum(&one.sum)) { Ok(()) } else { Err(newer()) }
}

pub(crate) fn is_a_sum(sum: &str) -> bool {
    sum.len() == 64 && sum.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn check_name(name: &str) -> Result<()> {
    if is_a_name(name) { Ok(()) } else { Err(newer()) }
}

/// A bundle of the game's data. All that packs change are.
pub(crate) fn is_a_bundle(name: &str) -> bool {
    name.to_ascii_uppercase().ends_with(".BNDL")
}

/// Whether it stays inside of the folder that it's put behind, on every system.
pub(crate) fn is_a_name(name: &str) -> bool {
    let is_fine = |part: &str| !part.is_empty() && !part.starts_with('.') && !part.contains(['\\', ':', '\0']);
    name.split('/').all(is_fine)
}
