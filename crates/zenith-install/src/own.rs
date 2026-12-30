//! What's different in somebody's own game.
//!
//! A copy can be made anew, and somebody's own game can't. So nothing is taken for granted here: the original comes back
//! file by file, each is looked at before, and whatever isn't what it should be stays as it is and is named. In the end
//! nothing of ours is left in the game's folder.
//!
//! All that's needed for it lies in one folder in there, and somebody can delete that. So beside the game's program there's
//! a [`Mark`] as long as a file isn't the original.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io;

use serde::{Deserialize, Serialize};
use zenith_find::{MARK, ORIGINALS};

use crate::disk::{Disk, Look, Seen};
use crate::record::{Alone, Coming, FORM, Going, Listed, Name, Reason, Record, State, is_a_name, is_a_sum};
use crate::work::{Known, LOOKING, Lock, new_mark, on};
use crate::{Error, Installer, Pack, Place, Result, Tell};

/// What came of bringing the original game back.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Restored {
    /// How many mods were in.
    pub out: usize,
    /// Files that are the original again. One that was already isn't named.
    pub restored: Vec<String>,
    /// Files that the game never had.
    pub removed: Vec<String>,
    /// Files that weren't touched, each with the reason.
    pub left: Vec<(String, String)>,
    pub notes: Vec<String>,
}

/// What somebody sees who only looks.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Looked {
    pub packs: Vec<Listed>,
    /// Whether a change is under way, or was stopped halfway.
    pub is_halfway: bool,
    pub notes: Vec<String>,
}

/// Each file of the game that isn't the original, or that may not be. It's there before the first one changes, and it goes
/// after the last one is back. Without our folder it's all that anybody knows.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Mark {
    form: u32,
    files: BTreeMap<Name, Marked>,
    /// Made by us, the outer ones first.
    folders: Vec<Name>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Marked {
    /// Missing if the game has no such file.
    original: Option<Sum>,
    /// What we made of it. There are two while something changes.
    ours: Vec<Sum>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Sum {
    sha256: String,
    size: u64,
}

impl Sum {
    fn of(seen: &Seen) -> Self {
        Self { sha256: seen.sha256.clone(), size: seen.size }
    }
    /// No file has this time, so its sum is what counts.
    fn seen(&self) -> Seen {
        Seen { sha256: self.sha256.clone(), size: self.size, time: 0 }
    }
}

impl Mark {
    fn new<'a>(files: impl Iterator<Item = (&'a Name, &'a Option<Seen>, Vec<&'a Seen>)>, folders: Vec<Name>) -> Self {
        let mut all = BTreeMap::new();
        for (name, before, ours) in files {
            let mut sums: Vec<Sum> = Vec::new();
            for seen in ours.into_iter().filter(|seen| Some(*seen) != before.as_ref()) {
                let sum = Sum::of(seen);
                if !sums.contains(&sum) {
                    sums.push(sum);
                }
            }
            if !sums.is_empty() {
                all.insert(name.clone(), Marked { original: before.as_ref().map(Sum::of), ours: sums });
            }
        }
        Self { form: FORM, files: all, folders }
    }

    /// The game can write there, so nothing in it is trusted.
    fn read(place: &Place) -> Result<Option<Self>> {
        let path = place.mark();
        let text = match fs::read(&path) {
            Ok(text) => text,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(Error::file(&path)(error)),
        };
        let mark: Self = serde_json::from_slice(&text).map_err(|_| Error::list())?;
        let is_fine = |(name, file): (&Name, &Marked)| {
            let mut sums = file.original.iter().chain(&file.ours);
            is_a_name(name) && place.may_have(name) && sums.all(|sum| is_a_sum(&sum.sha256))
        };
        let folders = mark.folders.iter().all(|name| is_a_name(name));
        if mark.form == FORM && mark.files.iter().all(is_fine) && folders { Ok(Some(mark)) } else { Err(Error::list()) }
    }
}

/// What happens to a file so that it's the original.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Way {
    /// It is already.
    Fine,
    Back,
    /// The game has no such file.
    Gone,
    Alone(Reason),
}

/// A file that may not be the original.
struct Touched {
    before: Option<Seen>,
    /// What we may have made of it.
    ours: Vec<Seen>,
    /// Why it was left alone the last time.
    why: Option<Reason>,
}

impl Installer {
    /// Takes all mods out of somebody's own game and brings every file back that's still as we left it. If all of them
    /// are the original then, nothing of ours is left in the game's folder. Otherwise our folder stays, because it has
    /// the other originals.
    pub fn restore(place: &Place, tell: Tell) -> Result<Restored> {
        Self::restore_with(place, Disk::default(), tell)
    }

    /// The same with a disk that behaves in another way, for tests.
    pub fn restore_with(place: &Place, disk: Disk, tell: Tell) -> Result<Restored> {
        if !place.is_own() {
            return Err(Error::new(
                "This is a copy that \"Zenith with friends\" made, and that has the original game beside it. Here, take \
                 out one mod after the other.",
            ));
        }
        if !place.can_restore() {
            return Ok(Restored::default());
        }
        let done = Self::locked(place.clone(), disk).and_then(|mut installer| {
            let mut done = installer.bring_back(tell)?;
            installer.leave()?;
            if done.left.is_empty() && place.ours().exists() {
                done.notes.push(format!("There's something in \"{ORIGINALS}\" that isn't ours, so that folder stays."));
            }
            Ok(done)
        });
        place.in_its_words(done)
    }

    /// The mods in somebody's own game, for whoever only wants to know. Nothing is written, not even a lock, so it works
    /// where nobody may write.
    pub fn looked(place: &Place) -> Result<Looked> {
        place.in_its_words(Self::with(place.clone(), Disk::default(), None).and_then(|installer| installer.see()))
    }

    fn see(&self) -> Result<Looked> {
        let mut looked = Looked { packs: self.record.packs.clone(), ..Looked::default() };
        // Asking for a lock changes nothing on the disk.
        let lock = File::open(self.ours.lock()).ok();
        let is_at_work = lock.is_some_and(|lock| matches!(Lock::shared(lock), Ok(None)));
        let going = self.read_going()?;
        if is_at_work || going.is_some() {
            looked.is_halfway = true;
            looked.notes.push(if is_at_work {
                "This program is changing the game at the moment.".to_owned()
            } else {
                "A change was stopped halfway. Whatever goes in or out next brings it to an end first.".to_owned()
            });
        } else if self.is_lost() {
            looked.notes.push(format!(
                "\"{ORIGINALS}\" is gone from the game's folder, so nobody knows which mods are in. Let the store repair \
                 the game, then restore the original."
            ));
        } else if !self.is_as_we_left_it()? {
            match self.settled(Known::of_record(&self.record), &self.record) {
                Ok(record) => looked.packs = record.packs,
                Err(error) if error.is_changed() => looked.notes.push(error.in_own_game().to_string()),
                Err(error) => return Err(error),
            }
        }
        for (name, alone) in &self.record.left {
            if !self.is_original(name, alone.before.as_ref())? {
                looked.notes.push(format!("{name}: {}", why(alone.why, alone.before.is_none(), false)));
            }
        }
        Ok(looked)
    }

    /// See [`begin`](Self::begin).
    pub(crate) fn begin_in_own(&mut self) -> Result<()> {
        if self.is_lost() {
            self.place.nobody_plays()?;
            let done = self.find_again(&mut |_| true)?;
            if let Some((name, why)) = done.left.first() {
                return Err(Error::lost(name, why));
            }
        }
        if let Some(going) = self.read_going()? {
            self.place.nobody_plays()?;
            self.finish(going, None, &mut |_| true)?;
        } else {
            self.see_what_is_ours()?;
        }
        let mut left = std::mem::take(&mut self.record.left);
        for name in left.keys().cloned().collect::<Vec<_>>() {
            if self.is_original(&name, left[&name].before.as_ref())? {
                left.remove(&name);
            }
        }
        self.record.left = left;
        Ok(())
    }

    fn is_original(&self, name: &str, before: Option<&Seen>) -> Result<bool> {
        Look::at(self.place.file(name)?)?.is(before)
    }

    /// Why a pack can't go in because of a file that isn't ours to change any more. We have another original of it, and
    /// that one would be lost.
    pub(crate) fn is_left_alone(&self, pack: &Pack) -> Result<Option<String>> {
        for change in &pack.list().files {
            let same = self.record.left.iter().find(|(name, _)| name.eq_ignore_ascii_case(&change.path));
            if let Some((name, alone)) = same
                && !self.is_original(name, alone.before.as_ref())?
            {
                return Ok(Some(format!(
                    "It changes {name}, and that file was left as it is when the original game was restored. \"READ \
                     ME.txt\" in \"{ORIGINALS}\" says what you can do."
                )));
            }
        }
        Ok(None)
    }

    // ---- what lies in the game's folder ---------------------------------------------------------

    /// Before the first file changes. The list comes before the mark: if there's a mark and no list, somebody deleted it.
    pub(crate) fn mark_own(&self, going: &Going) -> Result<()> {
        self.write_read_me(&self.record)?;
        if !self.ours.record().exists() {
            self.ours.write(&self.disk, &self.ours.record(), &self.record)?;
        }
        let files = going.files.iter();
        let files = files.map(|(name, file)| (name, &file.before, file.was.iter().chain(&file.will).collect()));
        let mut folders = self.record.folders.clone();
        folders.extend(going.record.folders.iter().filter(|name| !self.record.folders.contains(name)).cloned());
        self.write_mark(&Mark::new(files, folders))
    }

    /// After the last file has changed.
    pub(crate) fn say_in_own(&self) -> Result<()> {
        let Record { files, folders, .. } = &self.record;
        if files.is_empty() {
            self.disk.delete(&self.place.mark())?;
        } else {
            let files = files.iter().map(|(name, file)| (name, &file.before, vec![&file.now]));
            self.write_mark(&Mark::new(files, folders.clone()))?;
        }
        self.write_read_me(&self.record)
    }

    fn write_mark(&self, mark: &Mark) -> Result<()> {
        // It's written in our folder, so that nothing is left beside the game's program if it stops here.
        let partial = self.ours.0.join("mark.partial");
        let text = serde_json::to_vec_pretty(mark).map_err(|error| Error::new(error.to_string()))?;
        self.disk.write(&partial, &text)?;
        self.disk.rename(&partial, &self.place.mark())
    }

    fn write_read_me(&self, record: &Record) -> Result<()> {
        let (path, text) = (self.ours.read_me(), read_me(record));
        if fs::read(&path).is_ok_and(|there| there == text.as_bytes()) {
            return Ok(());
        }
        self.disk.write(&path, text.as_bytes())
    }

    /// Whether our folder was deleted, or the list in it, while a mod was in the game.
    pub(crate) fn is_lost(&self) -> bool {
        self.place.is_own() && self.place.mark().exists() && !self.ours.record().exists()
    }

    /// Takes our folder away if nobody needs anything in it, and lets others work here again.
    pub(crate) fn leave(&mut self) -> Result<()> {
        let Some(lock) = self.lock.take().filter(|_| self.place.is_own()) else { return Ok(()) };
        if self.is_lost() {
            // Something may be left of the originals.
            self.clear(&self.ours.before(), "", &|_| true)?;
            if !self.ours.going().exists() {
                // Without the list, nobody knows what these are for.
                self.disk.delete_folder(&self.ours.coming())?;
                self.disk.delete_folder(&self.ours.packs())?;
                self.delete_partials()?;
                if !self.ours.before().exists() {
                    self.disk.delete(&self.ours.read_me())?;
                }
            }
        } else if self.record == Record::default() && !self.ours.going().exists() {
            self.tidy_up()?;
            self.delete_partials()?;
            self.disk.delete(&self.ours.read_me())?;
            self.disk.delete(&self.ours.record())?;
        } else {
            return Ok(());
        }
        // Whoever waits for it sees that it's gone, and makes a new one.
        self.disk.delete(&self.ours.lock())?;
        drop(lock);
        self.disk.delete_empty_folder(&self.ours.0)
    }

    /// What's left of a list that was being written.
    fn delete_partials(&self) -> Result<()> {
        let mut all = ["record.partial", "going.partial", "mark.partial"].into_iter();
        all.try_for_each(|name| self.disk.delete(&self.ours.0.join(name)))
    }

    // ---- the original ---------------------------------------------------------------------------

    fn bring_back(&mut self, tell: Tell) -> Result<Restored> {
        self.place.nobody_plays()?;
        if self.is_lost() {
            return self.find_again(tell);
        }
        let going = self.read_going()?;
        let mut done = Restored::default();
        let (mut touched, mut packs) = (BTreeMap::new(), BTreeSet::new());
        for record in [Some(&self.record), going.as_ref().map(|going| &going.record)].into_iter().flatten() {
            packs.extend(record.packs.iter().filter(|pack| pack.state == State::In).map(|pack| pack.sum.clone()));
            for (name, Alone { before, why }) in &record.left {
                touched.insert(name.clone(), Touched { before: before.clone(), ours: vec![], why: Some(*why) });
            }
        }
        done.out = packs.len();
        for (name, file) in &self.record.files {
            let file = Touched { before: file.before.clone(), ours: vec![file.now.clone()], why: None };
            touched.insert(name.clone(), file);
        }
        for (name, file) in going.iter().flat_map(|going| &going.files) {
            let ours = file.was.iter().chain(&file.will).cloned().collect();
            touched.insert(name.clone(), Touched { before: file.before.clone(), ours, why: None });
        }

        let mut record = Record::default();
        let mut files = BTreeMap::new();
        for (name, (way, was)) in self.ways(&touched, tell)? {
            let before = touched[&name].before.clone();
            match way {
                Way::Fine => continue,
                Way::Back => done.restored.push(name.clone()),
                Way::Gone => done.removed.push(name.clone()),
                Way::Alone(why) => {
                    drop(record.left.insert(name, Alone { before, why }));
                    continue;
                }
            }
            files.insert(name, Coming { will: before.clone(), before, was });
        }
        if let Some(going) = going {
            // Its own folders have to go too, and in a moment nobody knows it any more.
            let folders = going.record.folders.iter().filter(|name| !self.record.folders.contains(name));
            let folders: Vec<_> = folders.cloned().collect();
            self.record.folders.extend(folders);
            self.ours.write(&self.disk, &self.ours.record(), &self.record)?;
        }
        // From here on it's brought to an end, by whoever opens this game next if it has to be.
        let mark = self.record.mark.unwrap_or_else(new_mark);
        let going = Going { form: FORM, mark, files, record };
        self.ours.write(&self.disk, &self.ours.going(), &going)?;
        self.finish(going, None, tell)?;
        done.left = self
            .record
            .left
            .iter()
            .map(|(name, one)| (name.clone(), why(one.why, one.before.is_none(), false)))
            .collect();
        Ok(done)
    }

    /// The same without our list, as far as the mark helps. It stays until every file in it is right.
    fn find_again(&mut self, tell: Tell) -> Result<Restored> {
        let mut done = Restored::default();
        let Some(mut mark) = Mark::read(&self.place)? else { return Ok(done) };
        let touched = |file: &Marked| Touched {
            before: file.original.as_ref().map(Sum::seen),
            ours: file.ours.iter().map(Sum::seen).collect(),
            why: None,
        };
        let touched = mark.files.iter().map(|(name, file)| (name.clone(), touched(file))).collect();
        let ways = self.ways(&touched, tell)?;
        // The mark has the same files with the same sums. What was decided would only put mods in that nobody knows of.
        self.disk.delete(&self.ours.going())?;
        for (name, (way, _)) in ways {
            let target = self.place.file(&name)?;
            match way {
                Way::Fine => {}
                Way::Back => {
                    self.disk.make_folders(target.parent().expect("it's in the game"))?;
                    self.disk.rename(&self.ours.before().join(&name), &target)?;
                    done.restored.push(name);
                }
                Way::Gone => {
                    self.disk.delete(&target)?;
                    done.removed.push(name);
                }
                Way::Alone(reason) => {
                    let is_new = mark.files[&name].original.is_none();
                    done.left.push((name, why(reason, is_new, true)));
                }
            }
        }
        for folder in mark.folders.iter().rev() {
            let folder = self.place.file(folder)?;
            if folder.is_dir() {
                self.disk.delete_empty_folder(&folder)?;
            }
        }
        if done.left.is_empty() {
            self.disk.delete(&self.place.mark())?;
        } else {
            let all = mark.files.len();
            mark.files.retain(|name, _| done.left.iter().any(|(left, _)| left == name));
            if mark.files.len() < all {
                self.write_mark(&mark)?;
            }
        }
        Ok(done)
    }

    /// What has to happen to each file, and what it is now. All are read, and nothing changes.
    fn ways(&self, touched: &BTreeMap<Name, Touched>, tell: Tell) -> Result<BTreeMap<Name, (Way, Option<Seen>)>> {
        let mut ways = BTreeMap::new();
        for (at, (name, file)) in touched.iter().enumerate() {
            on(tell, LOOKING, at as u64, touched.len() as u64)?;
            let target = self.place.file(name)?;
            let is = Look::at(&target)?.seen()?;
            let is_ours = is.as_ref().is_some_and(|is| file.ours.contains(is));
            let way = match &file.before {
                before if is == *before => Way::Fine,
                None if is_ours => Way::Gone,
                // One that somebody deleted comes back too.
                Some(before) if is_ours || is.is_none() => {
                    let is_whole = Look::at(self.ours.before().join(name))?.is_certainly(Some(before))?;
                    if is_whole { Way::Back } else { Way::Alone(Reason::Damaged) }
                }
                _ => Way::Alone(file.why.unwrap_or(Reason::Changed)),
            };
            if matches!(way, Way::Back | Way::Gone) {
                self.disk.may_replace(&target)?;
            }
            ways.insert(name.clone(), (way, is));
        }
        // Reading them can take a while, and somebody may have begun to play.
        self.place.nobody_plays()?;
        Ok(ways)
    }
}

/// A place that somebody wants to know something about, before they decide anything.
///
/// In somebody's own game nothing is held for that and nothing is written, or our folder would lie in it all the time.
/// There's one exception: a change that was stopped is finished first, because nobody can say what fits a game that's
/// half changed.
pub struct Onlooker(Installer);

impl Onlooker {
    pub fn of(place: &Place) -> Result<Self> {
        if !place.is_own() {
            return Installer::open(place.clone()).map(Self);
        }
        let looks = || Installer::with(place.clone(), Disk::default(), None);
        let found = looks().and_then(|installer| {
            let is_half_changed = installer.is_lost() || installer.read_going()?.is_some();
            let mut installer = if is_half_changed {
                drop(Installer::open(place.clone())?);
                looks()?
            } else {
                installer
            };
            if !installer.is_as_we_left_it()? {
                installer.record = installer.settled(Known::of_record(&installer.record), &installer.record)?;
            }
            Ok(Self(installer))
        });
        place.in_its_words(found)
    }

    /// See [`Installer::look`].
    pub fn look(&self, pack: &Pack) -> Result<Vec<String>, String> {
        self.0.look(pack)
    }

    /// See [`Installer::room`].
    pub fn room(&self, pack: &Pack) -> Result<u64> {
        self.0.room(pack)
    }

    pub fn place(&self) -> &Place {
        &self.0.place
    }
}

impl Drop for Installer {
    fn drop(&mut self) {
        // If it doesn't work now, whoever comes next does it.
        let _ = self.leave();
    }
}

/// Why a file was left as it is, and what somebody can do. No store repairs one that's `new`, because the game has no such
/// file. Without our folder, the mark is what's in the way.
fn why(reason: Reason, is_new: bool, is_lost: bool) -> String {
    match (reason, is_lost) {
        _ if is_new => {
            "A mod brought this file, and somebody has changed it since. The game doesn't need it, so you can \
                        delete it."
                .to_owned()
        }
        (Reason::Changed, false) => {
            "An update of the game has changed it since, or somebody by hand, so it was left as it is. If it wasn't an \
             update, let the store repair the game."
                .to_owned()
        }
        (Reason::Changed, true) => format!(
            "An update of the game has changed it since, or somebody by hand. Let the store repair the game. If that \
             doesn't help, it was an update: then delete \"{MARK}\" from the game's folder."
        ),
        (Reason::Damaged, false) => {
            "Its original that was kept is damaged or gone, so it was left as it is. Let the store repair the game."
                .to_owned()
        }
        (Reason::Damaged, true) => {
            "It isn't the original, and that one is gone. Let the store repair the game.".to_owned()
        }
    }
}

/// For somebody who finds our folder and wonders. Windows' older editors want its own line ends.
fn read_me(record: &Record) -> String {
    let mut lines = vec![
        "Zenith Installer made this folder.".to_owned(),
        String::new(),
        "The originals of the files that your mods changed are in here, in \"before\". Don't delete this folder as long \
         as mods are in the game."
            .to_owned(),
        "To get the original game back, restore it with Zenith Installer. That takes this folder away too.".to_owned(),
    ];
    if !record.left.is_empty() {
        lines.extend([
            String::new(),
            "The original game was restored, but these files were left as they are:".to_owned(),
        ]);
        for (name, alone) in &record.left {
            lines.extend([
                String::new(),
                name.clone(),
                format!("    {}", why(alone.why, alone.before.is_none(), false)),
            ]);
        }
        let first = if record.files.is_empty() { "" } else { "take all mods out, and then " };
        lines.extend([
            String::new(),
            "What you can do:".to_owned(),
            "- Let the store repair the game, then restore the original once more.".to_owned(),
            format!(
                "- Or, if your game works as it should, {first}delete this folder. Zenith then takes the files as they are \
                 now for the original ones."
            ),
        ]);
    }
    lines.push(String::new());
    lines.join("\r\n")
}
