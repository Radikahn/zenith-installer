//! The lowest layer: whole files that come ready made, and lie below all packs.
//!
//! A pack says what changes in a file, and here that's worked out. Of a layer nothing is worked out, its files only come.
//! There's one at most. A newer one takes its place, and the packs are laid over that anew.
//!
//! **`zenith-installer` brings none.** Another program can, with [`Installer::lay_lowest`], and has the files from wherever
//! it likes. It's in this crate because the rest is the same work as with packs: what was there before is kept, and the
//! work can be stopped at any moment. And whichever program opens a copy with a layer in it has to know how to take it
//! out and put it in again.
//!
//! The files stay in our folder, and get a second name in the game from there. So nobody has to bring them again when
//! "Zenith with friends" has made the game anew.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use crate::disk::{Disk, Look, Seen, in_letters, pour, time_of};
use crate::record::{Listed, Lowest, State, is_a_name, is_a_sum};
use crate::work::{Are, LOOKING, OnePack, Wanted, called, is_linked, on};
use crate::{Done, Error, Installer, Result, Tell};

/// What stays free on the disk, for the game's own files.
const SPARE: u64 = 300_000_000;

/// What a layer is, without its files.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Layer {
    /// What it's known by, such as the SHA-256 of its list. Another layer has another one.
    pub sum: String,
    pub title: String,
    pub version: String,
    /// The version of the game that it's for.
    pub game: String,
    /// By their names in the game: with `/` between the parts, and spelled as the game does.
    pub files: BTreeMap<String, Whole>,
    /// What it needs and doesn't bring, with the SHA-256 of each.
    pub there: BTreeMap<String, String>,
}

/// A file of a layer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Whole {
    pub size: u64,
    /// In small letters.
    pub sha256: String,
}

impl Layer {
    /// How many bytes its files have.
    pub fn size(&self) -> u64 {
        self.files.values().map(|file| file.size).sum()
    }

    /// Why nobody could lay it, whatever the game is like: a name that leads out of the game's folder, for example.
    pub fn problem(&self) -> Option<String> {
        if self.files.is_empty() {
            return Some("there's nothing in it".to_owned());
        }
        let sums = self.files.iter().map(|(name, file)| (name, &file.sha256)).chain(&self.there);
        let mut all = BTreeSet::new();
        for (name, sum) in sums {
            if !is_a_name(name) {
                return Some(format!("{name:?} isn't a name that a file of the game can have"));
            }
            if !is_a_plain_sum(sum) {
                return Some(format!("the sum of {name:?} isn't one"));
            }
            if !all.insert(name.to_ascii_lowercase()) {
                return Some(format!("{name:?} is in it twice"));
            }
        }
        let is_in_a_file = |name: &&String| name.match_indices('/').any(|(end, _)| all.contains(&name[..end]));
        if let Some(name) = all.iter().find(is_in_a_file) {
            return Some(format!("{name:?} lies in a file"));
        }
        (!is_a_plain_sum(&self.sum)).then(|| "it isn't known by a sum".to_owned())
    }

    fn lowest(&self) -> Lowest {
        let about = Listed {
            sum: self.sum.clone(),
            title: self.title.clone(),
            author: String::new(),
            version: self.version.clone(),
            state: State::In,
            why: None,
        };
        let seen = |file: &Whole| Seen { sha256: file.sha256.clone(), size: file.size, time: 0 };
        let files = self.files.iter().map(|(name, file)| (name.clone(), seen(file))).collect();
        Lowest { about, files, there: self.there.clone() }
    }
}

fn is_a_plain_sum(sum: &str) -> bool {
    is_a_sum(sum) && !sum.contains(|letter: char| letter.is_ascii_uppercase())
}

/// Puts every file of a layer onto the shelf.
pub type Bring<'a> = &'a mut dyn FnMut(&mut Shelf) -> Result<()>;

/// Where the files of a layer go before anything in the game changes, and where they stay.
pub struct Shelf<'a> {
    installer: &'a Installer,
    lowest: &'a Lowest,
    folder: PathBuf,
    came: BTreeMap<String, Seen>,
    done: u64,
    all: u64,
    tell: Tell<'a>,
}

impl Shelf<'_> {
    /// A folder on the disk where all of it goes.
    pub fn folder(&self) -> &Path {
        &self.folder
    }

    /// How many bytes have to be free on that disk. Whoever brings gigabytes looks at that first: it would take minutes
    /// to find out.
    pub fn room(&self) -> Result<u64> {
        let Self { installer, lowest, .. } = self;
        let more = if installer.disk.has_links(&self.folder)? {
            let others = lowest.files.iter().filter(|(name, _)| !is_linked(name));
            others.map(|(_, file)| file.size).sum()
        } else {
            // A second one of each, and one of what's there now.
            let mut there = 0;
            for name in lowest.files.keys() {
                there += Look::at(installer.place.file(name)?)?.size();
            }
            self.all + there
        };
        Ok(self.all + more + SPARE)
    }

    /// One file. `false` if it couldn't be read, or isn't the one that the layer should have.
    pub fn put(&mut self, name: &str, from: &mut dyn Read) -> Result<bool> {
        let Some(file) = self.lowest.files.get(name) else {
            return Err(Error::new(format!("{name:?} doesn't belong to this. Nothing was changed.")));
        };
        let disk = &self.installer.disk;
        let path = self.folder.join(name);
        disk.make_folders(path.parent().expect("it's in our folder"))?;
        let what = format!("Unpacking {name}");
        // One byte more than it should have is enough to know.
        let seen = disk.take_in(&path, &mut from.take(file.size + 1), |part| {
            on(self.tell, &what, self.done, self.all)?;
            self.done += part.len() as u64;
            Ok(())
        })?;
        let Some(seen) = seen.filter(|seen| seen == file) else { return Ok(false) };
        self.came.insert(name.to_owned(), seen);
        Ok(true)
    }
}

impl Installer {
    /// Puts a layer below all packs, in the place of the one that was there. The packs are put in anew, as far as they
    /// fit. `bring` is only called if nothing is in the way.
    pub fn lay_lowest(&mut self, layer: &Layer, bring: Bring, tell: Tell) -> Result<Done> {
        if self.place.is_own() {
            return Err(Error::new(
                "This only goes into a copy that \"Zenith with friends\" made. Nothing was changed.",
            ));
        }
        if let Some(why) = layer.problem() {
            return Err(Error::new(format!("This can't go in: {why}.")));
        }
        self.begin()?;
        let lowest = layer.lowest();
        if self.record.lowest.as_ref().is_some_and(|known| known.is_in() && known.about.sum == layer.sum) {
            let notes = vec![format!("{} is in already.", called(&layer.title))];
            return Ok(Done { notes, ..Done::default() });
        }
        let base = self.unchanged()?;
        let there = base.version().number().unwrap_or("one that doesn't say its number");
        if there != layer.game {
            return Err(Error::new(format!(
                "{} is for version {} of the game, and yours is {there}. Nothing was changed.",
                called(&layer.title),
                layer.game
            )));
        }
        let is_other = |name: &&String| base.spelled(name).is_some_and(|known| known != name.as_str());
        if let Some(name) = layer.files.keys().find(is_other) {
            return Err(Error::new(format!("This can't go in: the game spells {name:?} in another way.")));
        }
        self.get_ready()?;
        self.needs(&lowest)?;
        // Before the files come, because that takes far longer than to find out that one of the game's is in the way.
        let done = self.look_below(&lowest, tell).and_then(|seen| {
            let files = self.fill(&lowest, bring, tell)?;
            let packs = self.record.packs.iter().cloned().map(OnePack::from).collect();
            let lowest = Some(Lowest { files, ..lowest });
            self.reach(Wanted { lowest, packs, seen }, Done::default(), tell)
        });
        // It can take gigabytes, so what's left of it doesn't wait for the next start. But what's decided needs it.
        if done.is_err() && !self.ours.going().exists() {
            let _ = self.tidy_up();
        }
        done
    }

    /// What's there now where the layer's files go. An error if somebody has changed one of them.
    fn look_below(&self, lowest: &Lowest, tell: Tell) -> Result<Are> {
        let theirs = self.place.theirs()?;
        let new: Vec<_> = lowest.files.keys().filter(|name| !self.record.files.contains_key(*name)).collect();
        let mut sizes = Vec::with_capacity(new.len());
        for name in &new {
            sizes.push(Look::at(self.place.file(name)?)?.size());
        }
        let (mut done, all) = (0, sizes.iter().sum());
        let mut are = Are::new();
        for (name, size) in new.into_iter().zip(sizes) {
            on(tell, LOOKING, done, all)?;
            are.insert(name.clone(), self.first(name, &theirs)?);
            done += size;
        }
        Ok(are)
    }

    /// Everything into our folder. Nothing in the game has changed by that.
    fn fill(&self, lowest: &Lowest, bring: Bring, tell: Tell) -> Result<BTreeMap<String, Seen>> {
        let folder = self.ours.layer(&lowest.about.sum);
        self.disk.delete_folder(&folder)?;
        self.disk.make_folders(&folder)?;
        let all = lowest.files.values().map(|file| file.size).sum();
        let mut shelf = Shelf { installer: self, lowest, folder, came: BTreeMap::new(), done: 0, all, tell };
        bring(&mut shelf)?;
        match lowest.files.keys().find(|name| !shelf.came.contains_key(*name)) {
            Some(name) => Err(Error::new(format!("{name:?} didn't come. Nothing was changed."))),
            None => Ok(shelf.came),
        }
    }
}

/// What only a layer needs of the disk.
impl Disk {
    /// Writes a new file that doesn't have to fit into the memory. Gives what came, as it's on the disk now, or nothing if
    /// `from` can't be read to its end. `hears` gets each piece, and says whether to go on.
    fn take_in(
        &self,
        path: &Path,
        from: &mut dyn Read,
        mut hears: impl FnMut(&[u8]) -> Result<()>,
    ) -> Result<Option<Seen>> {
        self.delete(path)?;
        self.step()?;
        let mut file = File::create_new(path).map_err(Error::file(path))?;
        let (mut sum, mut why) = (Sha256::new(), None);
        let mut from = Marked { from, is_broken: false };
        let done = pour(&mut from, |part| {
            // Half of it is there when a test stops here.
            file.write_all(&part[..part.len() / 2])?;
            let on = self.step().and_then(|()| hears(part));
            if let Err(error) = on {
                why = Some(error);
                return Err(io::ErrorKind::Other.into());
            }
            sum.update(part);
            file.write_all(&part[part.len() / 2..])
        });
        if let Some(why) = why {
            return Err(why);
        }
        if from.is_broken {
            return Ok(None);
        }
        done.and_then(|()| if self.left.is_some() { Ok(()) } else { file.sync_all() }).map_err(Error::file(path))?;
        let about = file.metadata().map_err(Error::file(path))?;
        Ok(Some(Seen { sha256: in_letters(&sum.finalize()), size: about.len(), time: time_of(&about) }))
    }

    /// Whether a file in this folder can have two names.
    fn has_links(&self, folder: &Path) -> Result<bool> {
        let (one, two) = (folder.join("one"), folder.join("two"));
        self.write(&one, b"1")?;
        self.delete(&two)?;
        let has = !self.has_no_links && fs::hard_link(&one, &two).is_ok();
        self.delete(&two)?;
        self.delete(&one)?;
        Ok(has)
    }
}

/// Remembers that it couldn't be read, to tell that from a disk that can't be written.
struct Marked<'a> {
    from: &'a mut dyn Read,
    is_broken: bool,
}

impl Read for Marked<'_> {
    fn read(&mut self, part: &mut [u8]) -> io::Result<usize> {
        self.from.read(part).inspect_err(|_| self.is_broken = true)
    }
}
