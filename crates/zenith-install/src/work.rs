//! Works out what every file of the game has to be, and brings it there.

use std::borrow::Borrow;
use std::collections::BTreeMap;
use std::fs::{self, File, TryLockError};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use zenith_formats::ResourceType;
use zenith_pack::{Clash, Fit, Game, InTheWay, Pack, Problem};

use crate::disk::{Disk, Look, Seen};
use crate::error::shown;
use crate::place::{LIBRARY, Left};
use crate::record::{Changed, Coming, FORM, Going, Listed, Lowest, Ours, Record, State};
use crate::{Error, Place, Result, ground};

const TRIES: usize = 20;
const MOMENT: Duration = Duration::from_millis(50);
pub(crate) const LOOKING: &str = "Looking at what's there";
/// What a file counts for that only gets another name, against the bytes of one that's copied.
const A_NAME: u64 = 100_000;

/// What's done now, for the player.
#[derive(Clone, Copy, Debug)]
pub struct Now<'a> {
    pub what: &'a str,
    /// How far it is, of [`all`](Self::all). Files or bytes: only the share of it means something.
    pub done: u64,
    pub all: u64,
    /// From here on it's brought to an end, whatever the answer is.
    pub is_decided: bool,
}

/// Hears what's done now, and says whether to go on. After it's [decided](Now::is_decided), the answer doesn't count.
pub type Tell<'a> = &'a mut dyn FnMut(Now) -> bool;

pub(crate) fn on(tell: Tell, what: &str, done: u64, all: u64) -> Result<()> {
    if tell(Now { what, done, all, is_decided: false }) { Ok(()) } else { Err(stopped()) }
}

/// A pack that didn't go in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refused {
    /// Of the pack.
    pub sum: String,
    /// What its maker calls it.
    pub title: String,
    pub version: String,
    pub why: String,
}

impl Refused {
    fn of(listed: &Listed, why: String) -> Self {
        let Listed { sum, title, version, .. } = listed.clone();
        Self { sum, title, version, why }
    }
}

/// What came of it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Done {
    /// These are in the game now that weren't before.
    pub went_in: Vec<Listed>,
    pub refused: Vec<Refused>,
    /// What the player should know about one that's in.
    pub notes: Vec<String>,
}

/// One copy of the game. Nobody else works on it as long as this is there.
pub struct Installer {
    pub(crate) place: Place,
    pub(crate) ours: Ours,
    pub(crate) disk: Disk,
    pub(crate) record: Record,
    _lock: File,
}

/// What should be in the game when all is done.
#[derive(Default)]
pub(crate) struct Wanted {
    pub lowest: Option<Lowest>,
    pub packs: Vec<OnePack>,
    /// What the layer's files are now, as far as somebody has looked already.
    pub seen: Are,
}

/// Files of the game by their names, as they are. Nothing where there's none.
pub(crate) type Are = BTreeMap<String, Option<Seen>>;

/// A pack that should be in it.
pub(crate) struct OnePack {
    listed: Listed,
    /// What's there instead if this one doesn't fit: the version before it.
    or: Option<Listed>,
}

impl From<Listed> for OnePack {
    fn from(listed: Listed) -> Self {
        Self { listed, or: None }
    }
}

impl Installer {
    /// Opens a copy, and finishes what was stopped the last time.
    pub fn open(place: Place) -> Result<Self> {
        Self::open_with(place, Disk::default())
    }

    /// The same with a disk that behaves in another way, for tests.
    pub fn open_with(place: Place, disk: Disk) -> Result<Self> {
        let ours = Ours(place.ours());
        fs::create_dir_all(&ours.0).map_err(Error::file(&ours.0))?;
        let path = ours.lock();
        let lock = File::options().create(true).truncate(false).write(true).open(&path).map_err(Error::file(&path))?;
        // One that was just closed may need a moment.
        let mut tries = 0..TRIES;
        while let Err(error) = lock.try_lock() {
            match error {
                TryLockError::WouldBlock if tries.next().is_some() => thread::sleep(MOMENT),
                TryLockError::WouldBlock => {
                    return Err(Error::new("This program is at work on this copy already, in another window."));
                }
                TryLockError::Error(error) => return Err(Error::file(&path)(error)),
            }
        }
        let record = ours.read_record()?;
        let mut installer = Self { place, ours, disk, record, _lock: lock };
        installer.begin()?;
        installer.tidy_up()?;
        Ok(installer)
    }

    /// Before anything else, each time: finishes what was stopped or didn't work the last time, and sees whether this is
    /// still the same game. A window can be open for hours.
    pub(crate) fn begin(&mut self) -> Result<()> {
        let mark = self.place.read_mark();
        match self.ours.read_going()? {
            Some(going) if mark == Some(going.mark) => {
                self.place.nobody_plays()?;
                self.finish(going, None, &mut |_| true)
            }
            Some(going) => self.is_another_game(Known::of_going(&going), &going.record),
            None if mark != self.record.mark && self.record.mark.is_some() => {
                self.is_another_game(Known::of_record(&self.record), &self.record.clone())
            }
            None if self.is_library_replaced()? => {
                match self.settle(Known::of_record(&self.record), &self.record.clone()) {
                    // Something else is wrong too. Whoever wants to change something then hears of it.
                    Err(error) if error.is_changed() => Ok(()),
                    settled => settled,
                }
            }
            None => Ok(()),
        }
    }

    /// "Zenith with friends" can lay its library over ours and leave the rest, the mark too. Without this, a layer would
    /// count as in although the game doesn't have all of it.
    fn is_library_replaced(&self) -> Result<bool> {
        let Some((name, file)) = self.record.files.iter().find(|(name, _)| name.eq_ignore_ascii_case(LIBRARY)) else {
            return Ok(false);
        };
        Ok(!Look::at(self.place.file(name)?)?.is(Some(&file.now))?)
    }

    pub fn place(&self) -> &Place {
        &self.place
    }

    /// The packs that somebody has put in, in their order.
    pub fn packs(&self) -> &[Listed] {
        &self.record.packs
    }

    /// What lies below them.
    pub fn lowest(&self) -> Option<&Listed> {
        self.record.lowest.as_ref().map(|lowest| &lowest.about)
    }

    // ---- what can be asked for ----------------------------------------------------------------

    /// Puts packs in, behind those that are there. One that's a newer version of another takes its place. Each that
    /// doesn't fit is left out, and all others go in.
    pub fn install<P: Borrow<Pack>>(&mut self, packs: &[P], tell: Tell) -> Result<Done> {
        self.begin()?;
        let mut wanted: Vec<OnePack> = self.record.packs.iter().cloned().map(OnePack::from).collect();
        let mut done = Done::default();
        for pack in packs {
            let pack = pack.borrow();
            let about = &pack.list().about;
            let new = Listed {
                sum: pack.sum(),
                title: about.title.clone(),
                author: about.author.clone(),
                version: about.version.clone(),
                state: State::In,
                why: None,
            };
            let is_it = |known: &Listed| known.sum == new.sum || known.title == new.title && known.author == new.author;
            match wanted.iter_mut().find(|one| is_it(&one.listed)) {
                Some(one) if one.listed.sum == new.sum && one.listed.state == State::In => {
                    done.notes.push(format!("{} is in already.", called(&new.title)));
                    continue;
                }
                Some(one) => {
                    if one.listed.sum != new.sum {
                        one.or = Some(one.or.take().unwrap_or_else(|| one.listed.clone()));
                    }
                    one.listed = new;
                }
                None => wanted.push(new.into()),
            }
            self.disk.make_folders(&self.ours.packs())?;
            self.disk.write(&self.ours.pack(&pack.sum()), pack.file())?;
        }
        if wanted.iter().all(|one| self.record.packs.contains(&one.listed)) {
            return Ok(done);
        }
        self.reach(Wanted { lowest: self.record.lowest.clone(), packs: wanted, ..Wanted::default() }, done, tell)
    }

    /// Takes a pack out, or the lowest layer. The others stay.
    pub fn take_out(&mut self, sum: &str, tell: Tell) -> Result<Done> {
        self.begin()?;
        let all = self.record.packs.iter().chain(self.lowest());
        if !all.into_iter().any(|one| one.sum == sum) {
            return Err(Error::new("That mod isn't in this copy."));
        }
        let packs = self.record.packs.iter().filter(|pack| pack.sum != sum).cloned().map(OnePack::from).collect();
        let lowest = self.record.lowest.clone().filter(|lowest| lowest.about.sum != sum);
        self.reach(Wanted { lowest, packs, ..Wanted::default() }, Done::default(), tell)
    }

    /// Takes all of them out and remembers them, before "Zenith with friends" builds anew. Everything is then as that
    /// left it. Gives how many there were.
    ///
    /// If somebody has changed our files meanwhile, there's no way back to that, and an
    /// [error says so](Error::is_changed). Nothing in the game is touched then.
    pub fn make_way(&mut self, tell: Tell) -> Result<usize> {
        self.begin()?;
        let there = self.record.packs.iter().chain(self.lowest()).filter(|one| one.state == State::In).count();
        if there == 0 && self.record.files.is_empty() {
            return Ok(0);
        }
        match self.reach(self.all(State::Waiting), Done::default(), tell) {
            Err(error) if error.is_changed() => {
                self.forget(&self.record.clone())?;
                Err(error)
            }
            done => done.map(|_| there),
        }
    }

    /// Puts all those in that wait. One that doesn't fit goes on waiting, and [`packs`](Self::packs) says why.
    pub fn put_back(&mut self, tell: Tell) -> Result<Done> {
        self.begin()?;
        if self.record.packs.iter().chain(self.lowest()).all(|one| one.state == State::In) {
            return Ok(Done::default());
        }
        self.reach(self.all(State::In), Done::default(), tell)
    }

    fn all(&self, state: State) -> Wanted {
        let with = |one: &Listed| Listed { state, ..one.clone() };
        let lowest = self.record.lowest.as_ref().map(|lowest| Lowest { about: with(&lowest.about), ..lowest.clone() });
        let packs = self.record.packs.iter().map(with).map(OnePack::from).collect();
        Wanted { lowest, packs, ..Wanted::default() }
    }

    /// Whether a pack fits this copy as it is, and why not. Changes nothing.
    pub fn look(&self, pack: &Pack) -> Result<Vec<String>, String> {
        let said = |error: zenith_pack::Error| error.to_string();
        let base = Game::open(&self.place.base()).map_err(said)?;
        let now = Game::open(&self.place.game()).map_err(said)?;
        let about = &pack.list().about;
        // The version that it comes in place of isn't in its way.
        let is_there = self.record.packs.iter().any(|known| known.title == about.title && known.author == about.author);
        let fit = fits(pack, &base)?;
        if is_there {
            return Ok(Vec::new());
        }
        let there = self.record.packs.iter().filter(|pack| pack.state == State::In);
        let there: Vec<_> = there.filter_map(|pack| self.pack(&pack.sum).ok()).collect();
        let below = Below { lowest: self.record.lowest.as_ref().filter(|lowest| lowest.is_in()), laid: &there };
        let over = fit.over(&now).map_err(|why| why_not(&why, &below))?;
        Ok(over.replaced().first().map(|clash| replaced(&about.title, clash, &below)).into_iter().collect())
    }

    // ---- the work -----------------------------------------------------------------------------

    /// The mark alone doesn't say that nobody was here. This takes a moment, so it's only looked at before something
    /// changes.
    pub(crate) fn get_ready(&mut self) -> Result<()> {
        self.place.nobody_plays()?;
        if !self.is_as_we_left_it()? {
            self.settle(Known::of_record(&self.record), &self.record.clone())?;
        }
        Ok(())
    }

    /// Brings the game to where exactly this is in it.
    pub(crate) fn reach(&mut self, mut wanted: Wanted, done: Done, tell: Tell) -> Result<Done> {
        self.get_ready()?;
        let mark = self.record.mark.unwrap_or_else(new_mark);
        let mut kept_out = Vec::new();
        let (going, mut done) = loop {
            let (going, tried) = self.work_out(&wanted, mark, done.clone(), tell)?;
            // What's in already never has to go for something new. So if a newer version stands in the way of another
            // pack, the older one stays.
            let lost =
                self.record.packs.iter().find(|pack| {
                    pack.state == State::In && tried.refused.iter().any(|refused| refused.sum == pack.sum)
                });
            let is_in = |sum: &str| going.record.packs.iter().any(|pack| pack.sum == sum && pack.state == State::In);
            let newer = wanted.packs.iter_mut().find(|one| one.or.is_some() && is_in(&one.listed.sum));
            match (lost, newer) {
                (Some(lost), Some(newer)) => {
                    let why = format!("It doesn't go together with {}, which is in already.", called(&lost.title));
                    let or = newer.or.take().expect("it was looked for");
                    kept_out.push(Refused::of(&std::mem::replace(&mut newer.listed, or), why));
                }
                _ => break (going, tried),
            }
        };
        done.refused.extend(kept_out);
        for (name, coming) in &going.files {
            // What's written over is read once more, and not only looked at. All others were read for this.
            let is_known = self.record.files.contains_key(name) && coming.will != coming.was;
            let target = self.place.file(name)?;
            self.disk.may_replace(&target)?;
            if is_known && !Look::at(target)?.is_certainly(coming.was.as_ref())? {
                return Err(Error::changed(name));
            }
        }
        // Working it out can take minutes, and somebody may have begun to play.
        self.place.nobody_plays()?;
        // The mark comes first, and it goes last. So whenever something in the game is ours, it's there.
        if self.place.read_mark() != Some(mark) {
            self.disk.write(&self.place.mark(), mark.to_string().as_bytes())?;
        }
        self.ours.write(&self.disk, &self.ours.going(), &going)?;
        let was = self.record.lowest.as_ref().map(|lowest| lowest.about.sum.clone());
        self.finish(going, Some(Fresh { lowest_was: was }), tell)?;
        Ok(done)
    }

    /// Makes everything ready in `new`, and says what would change. The game stays as it is.
    fn work_out(&self, wanted: &Wanted, mark: u64, mut done: Done, tell: Tell) -> Result<(Going, Done)> {
        let new = self.ours.coming();
        self.disk.delete_folder(&new)?;
        let base = Game::open(&self.place.base())?;
        let mut so_far = SoFar {
            base: &base,
            now: Game::open(&self.place.game())?,
            theirs: self.place.theirs()?,
            before: BTreeMap::new(),
            coming: BTreeMap::new(),
            lowest: None,
            laid: Vec::new(),
        };
        for (name, file) in &self.record.files {
            so_far.now.put(name, file.before.as_ref().map(|_| self.ours.before().join(name)));
            so_far.before.insert(name.clone(), file.before.clone());
        }
        let lowest = wanted.lowest.clone().map(|lowest| self.lay_whole(lowest, &wanted.seen, &mut so_far, tell));
        let lowest = lowest.transpose()?;
        let is_new = |lowest: &&Lowest| self.record.lowest.as_ref().is_none_or(|known| known.about != lowest.about);
        done.went_in
            .extend(lowest.as_ref().filter(|lowest| lowest.is_in()).filter(is_new).map(|lowest| lowest.about.clone()));
        let mut packs: Vec<Listed> = Vec::new();
        for (at, one) in wanted.packs.iter().enumerate() {
            // The version before it is only tried if a new one doesn't fit.
            for listed in [Some(&one.listed), one.or.as_ref()].into_iter().flatten() {
                if listed.state == State::Waiting {
                    packs.push(listed.clone());
                    break;
                }
                let what = format!("Working out what {} changes", called(&listed.title));
                on(tell, &what, at as u64, wanted.packs.len() as u64)?;
                let known = self.record.packs.iter().find(|known| known.sum == listed.sum);
                let laid = match self.pack(&listed.sum) {
                    Ok(pack) => self.lay(pack, &mut so_far, tell)?,
                    Err(why) => Err(why.to_string()),
                };
                match laid {
                    Ok(note) => {
                        done.notes.extend(note);
                        let listed = Listed { why: None, ..listed.clone() };
                        if known.is_none_or(|known| known.state == State::Waiting) {
                            done.went_in.push(listed.clone());
                        }
                        packs.push(listed);
                        break;
                    }
                    Err(why) => {
                        done.refused.push(Refused::of(listed, why.clone()));
                        // One that was here before stays on the list. A new one doesn't come onto it.
                        if known.is_some() {
                            packs.push(Listed { state: State::Waiting, why: Some(why), ..listed.clone() });
                        }
                    }
                }
            }
        }
        Ok((self.decide(mark, so_far.before, &so_far.coming, lowest, packs)?, done))
    }

    /// The lowest layer: nothing of it is worked out, its files only come.
    fn lay_whole(&self, lowest: Lowest, seen: &Are, so_far: &mut SoFar, tell: Tell) -> Result<Lowest> {
        if !lowest.is_in() {
            return Ok(lowest);
        }
        if !self.record.lowest.as_ref().is_some_and(|known| known.is_in() && known.about.sum == lowest.about.sum) {
            self.needs(&lowest)?;
        }
        let all: u64 = lowest.files.values().map(|file| file.size).sum();
        let mut done = 0;
        for (name, file) in &lowest.files {
            on(tell, LOOKING, done, all)?;
            done += file.size;
            if !so_far.before.contains_key(name) {
                let is = match seen.get(name) {
                    Some(seen) if Look::at(self.place.file(name)?)?.is(seen.as_ref())? => seen.clone(),
                    _ => self.first(name, &so_far.theirs)?,
                };
                self.keep(name, &is)?;
                so_far.before.insert(name.clone(), is);
            }
            so_far.coming.insert(name.clone(), file.clone());
            so_far.now.put(name, Some(self.ours.layer(&lowest.about.sum).join(name)));
        }
        let lowest = Lowest { about: Listed { why: None, ..lowest.about }, ..lowest };
        so_far.lowest = Some(lowest.clone());
        Ok(lowest)
    }

    /// Whether everything is there that a layer doesn't bring.
    pub(crate) fn needs(&self, lowest: &Lowest) -> Result<()> {
        for (name, sum) in &lowest.there {
            if !Look::at(self.place.file(name)?)?.has_sum(sum)? {
                return Err(Error::new(format!(
                    "This belongs to version {} of \"Zenith with friends\". Start that first, then this.",
                    lowest.about.version
                )));
            }
        }
        Ok(())
    }

    /// What's in a file that nobody has touched yet. What somebody else has changed isn't ours to go on from.
    pub(crate) fn first(&self, name: &str, theirs: &BTreeMap<String, String>) -> Result<Option<Seen>> {
        let look = Look::at(self.place.file(name)?)?;
        if self.place.left(theirs, name)?.is(&look)? { look.seen() } else { Err(Error::changed(name)) }
    }

    /// Gives a file of the game a second name with us, before anything else comes in its place.
    fn keep(&self, name: &str, is: &Option<Seen>) -> Result<()> {
        if is.is_none() {
            return Ok(());
        }
        let kept = self.ours.before().join(name);
        self.disk.make_folders(kept.parent().expect("it's in our folder"))?;
        self.disk.link(&self.place.file(name)?, &kept)
    }

    /// Writes what a pack makes into `new`, and keeps what's there now. Nothing of the game changes by that. Gives what
    /// the player should know about it.
    ///
    /// The inner error is why the pack doesn't fit, and the outer one ends the work.
    fn lay(&self, pack: Pack, so_far: &mut SoFar, tell: Tell) -> Result<Result<Option<String>, String>> {
        let fit = match fits(&pack, so_far.base) {
            Ok(fit) => fit,
            Err(why) => return Ok(Err(why)),
        };
        // Before anything in them is read.
        let mut first = BTreeMap::new();
        for change in &pack.list().files {
            let known = so_far.now.spelled(&change.path).or(so_far.base.spelled(&change.path));
            let name = known.unwrap_or(&change.path);
            if so_far.before.contains_key(name) {
                continue;
            }
            first.insert(name.to_owned(), self.first(name, &so_far.theirs)?);
        }
        let over = match fit.over(&so_far.now) {
            Ok(over) => over,
            Err(why) => return Ok(Err(why_not(&why, &so_far.below()))),
        };
        let title = &pack.list().about.title;
        let (mut done, all) = (0, over.files().count() as u64);
        let next = |_: &str| {
            done += 1;
            on(tell, &format!("{}: file {done} of {all}", called(title)), done, all)
        };
        let mut files = BTreeMap::new();
        over.each(next, |name, bytes| -> Result<()> {
            if let Some(is) = first.remove(name) {
                self.keep(name, &is)?;
                so_far.before.insert(name.to_owned(), is);
            }
            let path = self.ours.coming().join(name);
            self.disk.make_folders(path.parent().expect("it's in our folder"))?;
            self.disk.write(&path, &bytes)?;
            // Read again, because the disk can be at fault too.
            let damaged = || Error::new(format!("{} can't be written so that it's whole.", shown(&path)));
            let seen = Look::at(&path)?.seen()?.filter(|seen| seen.is_of(&bytes));
            files.insert(name.to_owned(), seen.ok_or_else(damaged)?);
            Ok(())
        })?;
        let note = over.replaced().first().map(|clash| replaced(title, clash, &so_far.below()));
        for (name, seen) in files {
            so_far.now.put(&name, Some(self.ours.coming().join(&name)));
            so_far.coming.insert(name, seen);
        }
        so_far.laid.push(pack);
        Ok(Ok(note))
    }

    /// Everything that changes, and what counts afterwards.
    fn decide(
        &self,
        mark: u64,
        before: BTreeMap<String, Option<Seen>>,
        coming: &BTreeMap<String, Seen>,
        lowest: Option<Lowest>,
        packs: Vec<Listed>,
    ) -> Result<Going> {
        let mut record = Record { form: FORM, lowest, packs, ..Record::default() };
        let mut files = BTreeMap::new();
        for (name, before) in before {
            let was = match self.record.files.get(&name) {
                Some(changed) => Some(changed.now.clone()),
                None => before.clone(),
            };
            // One that comes out as it is isn't written again.
            let as_it_is = |will: &&Seen| was.as_ref().filter(|was| was == will).cloned();
            let will = coming.get(&name).map(|will| as_it_is(&will).unwrap_or_else(|| will.clone()));
            if let Some(now) = &will {
                record.files.insert(name.clone(), Changed { before: before.clone(), now: now.clone() });
                for (end, _) in name.match_indices('/') {
                    let folder = &name[..end];
                    let is_ours =
                        self.record.folders.iter().any(|known| known == folder) || !self.place.file(folder)?.exists();
                    if is_ours && !record.folders.iter().any(|known| known == folder) {
                        record.folders.push(folder.to_owned());
                    }
                }
            }
            files.insert(name, Coming { will: will.or_else(|| before.clone()), before, was });
        }
        record.mark = (!record.files.is_empty()).then_some(mark);
        Ok(Going { form: FORM, mark, files, record })
    }

    /// Does what was decided. It can have been done in part already, unless it's `fresh`.
    fn finish(&mut self, going: Going, fresh: Option<Fresh>, tell: Tell) -> Result<()> {
        let mut going = going;
        let made = going.record.folders.clone();
        loop {
            match self.bring(&going, fresh.as_ref(), tell)? {
                Brought::All => break,
                Brought::Changed(name) => {
                    self.forget(&going.record)?;
                    return Err(Error::changed(&name));
                }
                // What's ready can't be used. So it goes the other way, to the game before the first pack.
                Brought::Damaged(name) => {
                    if going.record.files.is_empty() {
                        self.forget(&going.record)?;
                        return Err(Error::changed(&name));
                    }
                    let files = std::mem::take(&mut going.files).into_iter();
                    let files = files.map(|(name, file)| (name, Coming { will: file.before.clone(), ..file }));
                    let waits = |pack| Listed {
                        state: State::Waiting,
                        why: Some(
                            "This was stopped halfway, and a file got damaged by that. Put it in again.".to_owned(),
                        ),
                        ..pack
                    };
                    let packs = std::mem::take(&mut going.record.packs).into_iter().map(waits).collect();
                    let lowest =
                        going.record.lowest.take().map(|lowest| Lowest { about: waits(lowest.about), ..lowest });
                    let record = Record { lowest, packs, ..Record::default() };
                    going = Going { files: files.collect(), record, ..going };
                    self.ours.write(&self.disk, &self.ours.going(), &going)?;
                }
            }
        }
        let gone: Vec<_> = self
            .record
            .folders
            .iter()
            .chain(&made)
            .filter(|folder| !going.record.folders.contains(folder))
            .cloned()
            .collect();
        for folder in gone.iter().rev() {
            self.disk.delete_empty_folder(&self.place.file(folder)?)?;
        }
        self.ours.write(&self.disk, &self.ours.record(), &going.record)?;
        self.record = going.record;
        self.disk.delete(&self.ours.going())?;
        self.tidy_up()
    }

    fn bring(&self, going: &Going, fresh: Option<&Fresh>, tell: Tell) -> Result<Brought> {
        // Looked at before the first one changes: if somebody was here in between, it's not ours to go on.
        let mut left = Vec::new();
        for (name, file) in &going.files {
            let target = self.place.file(name)?;
            let is = Look::at(&target)?;
            if is.is(file.will.as_ref())? {
                continue;
            }
            if !is.is(file.was.as_ref())? && !is.is(file.before.as_ref())? {
                return Ok(Brought::Changed(name.clone()));
            }
            left.push((name, file, target));
        }
        // Gigabytes of a layer are copied here, and written through to the disk.
        let takes = |name: &str, file: &Coming| match &file.will {
            Some(will) if !is_linked(name) => A_NAME + will.size,
            _ => A_NAME,
        };
        let (mut done, all) = (0, left.iter().map(|(name, file, _)| takes(name, file)).sum());
        for (name, file, target) in left {
            tell(Now { what: "Changing the game's files", done, all, is_decided: true });
            done += takes(name, file);
            let Some(will) = &file.will else {
                self.disk.delete(&target)?;
                continue;
            };
            let Some(source) = self.source(going, name, will, fresh)? else {
                return Ok(Brought::Damaged(name.clone()));
            };
            self.disk.make_folders(target.parent().expect("it's in the game"))?;
            self.disk.rename(&source, &target)?;
        }
        Ok(Brought::All)
    }

    /// Where a file that's to come lies, ready to get its name in the game. It's read before, unless that was just now.
    fn source(&self, going: &Going, name: &str, will: &Seen, fresh: Option<&Fresh>) -> Result<Option<PathBuf>> {
        let coming = self.ours.coming().join(name);
        let look = Look::at(&coming)?;
        if if fresh.is_some() { look.is(Some(will))? } else { look.is_certainly(Some(will))? } {
            return Ok(Some(coming));
        }
        let kept = self.ours.before().join(name);
        if Look::at(&kept)?.is_certainly(Some(will))? {
            return Ok(Some(kept));
        }
        let Some(lowest) = going.record.lowest.as_ref().filter(|lowest| lowest.files.get(name) == Some(will)) else {
            return Ok(None);
        };
        let from = self.ours.layer(&lowest.about.sum).join(name);
        let look = Look::at(&from)?;
        let is_new = fresh.is_some_and(|fresh| fresh.lowest_was.as_ref() != Some(&lowest.about.sum));
        if !(if is_new { look.is(Some(will))? } else { look.is_certainly(Some(will))? }) {
            return Ok(None);
        }
        self.disk.make_folders(coming.parent().expect("it's in our folder"))?;
        if is_linked(name) {
            self.disk.link(&from, &coming)?;
        } else {
            self.disk.copy(&from, &coming)?;
        }
        Ok(Some(coming))
    }

    /// Forgets what we did to the game and leaves it as it is. The packs wait, and so does the layer.
    fn forget(&mut self, known: &Record) -> Result<()> {
        // First, or the next start would go on with it.
        self.disk.delete(&self.ours.going())?;
        let record = known.where_all_wait(|one| Listed { state: State::Waiting, ..one.clone() });
        self.ours.write(&self.disk, &self.ours.record(), &record)?;
        self.record = record;
        self.tidy_up()
    }

    /// Takes away what nothing needs any more: what's left of work that was stopped before it was decided.
    pub(crate) fn tidy_up(&self) -> Result<()> {
        if self.record.mark.is_none() {
            self.disk.delete(&self.place.mark())?;
        }
        self.disk.delete_folder(&self.ours.coming())?;
        let is_needed = |name: &str| self.record.files.get(name).is_some_and(|file| file.before.is_some());
        self.clear(&self.ours.before(), "", &is_needed)?;
        let is_needed = |name: &str| self.record.packs.iter().any(|pack| self.ours.pack(&pack.sum).ends_with(name));
        self.clear(&self.ours.packs(), "", &is_needed)?;
        let kept = self.record.lowest.as_ref().map(|lowest| self.ours.layer(&lowest.about.sum));
        for entry in fs::read_dir(self.ours.layers()).into_iter().flatten().flatten() {
            if Some(entry.path()) == kept {
                continue;
            }
            if entry.path().is_dir() {
                self.disk.delete_folder(&entry.path())?;
            } else {
                self.disk.delete(&entry.path())?;
            }
        }
        if kept.is_none() && self.ours.layers().is_dir() {
            self.disk.delete_empty_folder(&self.ours.layers())
        } else {
            Ok(())
        }
    }

    /// Deletes every file in one of our folders that isn't needed, and folders with nothing left in them.
    fn clear(&self, folder: &Path, name: &str, is_needed: &dyn Fn(&str) -> bool) -> Result<()> {
        if !folder.is_dir() {
            return Ok(());
        }
        let mut is_empty = true;
        for entry in fs::read_dir(folder).map_err(Error::file(folder))? {
            let entry = entry.map_err(Error::file(folder))?;
            let own = entry.file_name().to_string_lossy().into_owned();
            let name = if name.is_empty() { own } else { format!("{name}/{own}") };
            if entry.path().is_dir() && !entry.path().is_symlink() {
                self.clear(&entry.path(), &name, is_needed)?;
                is_empty &= !entry.path().exists();
            } else if is_needed(&name) {
                is_empty = false;
            } else {
                self.disk.delete(&entry.path())?;
            }
        }
        if is_empty { self.disk.delete_empty_folder(folder) } else { Ok(()) }
    }

    /// Whether every file that we changed is still what we made of it, and what it was before is still there.
    fn is_as_we_left_it(&self) -> Result<bool> {
        for (name, file) in &self.record.files {
            if !Look::at(self.place.file(name)?)?.is(Some(&file.now))? || !self.is_kept(name, &file.before)? {
                return Ok(false);
            }
        }
        Ok(true)
    }

    fn is_kept(&self, name: &str, before: &Option<Seen>) -> Result<bool> {
        Ok(before.is_none() || Look::at(self.ours.before().join(name))?.is(before.as_ref())?)
    }

    /// At the start: `Game` hasn't got the mark that we know of. If nobody can tell what's in it, all that we did is
    /// forgotten too, because only "Zenith with friends" can help then, and it makes everything anew.
    fn is_another_game(&mut self, known: Vec<Known>, all: &Record) -> Result<()> {
        match self.settle(known, all) {
            Err(error) if error.is_changed() => {
                self.forget(all)?;
                Err(error)
            }
            settled => settled,
        }
    }

    /// Somebody else has been at the game: "Zenith with friends" makes it anew if it finds something of ours in it, and
    /// a newer version of that exchanges files. What's now as it was left by that isn't ours any more. What's still as we
    /// left it stays known, if the way back from there still leads to where it should. All packs wait. Anything else is
    /// an [error](Error::is_changed), and nothing changes.
    fn settle(&mut self, known: Vec<Known>, all: &Record) -> Result<()> {
        let theirs = self.place.theirs()?;
        let mut record = all.where_all_wait(|one| Listed {
            state: State::Waiting,
            why: one.why.clone().or(Some("This copy was made anew since. Put it in again.".to_owned())),
            ..one.clone()
        });
        for Known { name, before, ours } in known {
            let look = Look::at(self.place.file(&name)?)?;
            let left = self.place.left(&theirs, &name)?;
            let may_be_ours = matches!(left, Left::Library) && look.seen()?.is_some_and(|seen| ours.contains(&seen));
            if left.is(&look)? && !may_be_ours {
                continue;
            }
            match look.seen()?.filter(|seen| ours.contains(seen)) {
                Some(now) if left.was(before.as_ref())? && self.is_kept(&name, &before)? => {
                    record.files.insert(name, Changed { before, now });
                }
                _ => return Err(Error::changed(&name)),
            }
        }
        if !record.files.is_empty() {
            let mark = self.record.mark.unwrap_or_else(new_mark);
            record.mark = Some(mark);
            record.folders = self.record.folders.clone();
            self.disk.write(&self.place.mark(), mark.to_string().as_bytes())?;
        }
        self.ours.write(&self.disk, &self.ours.record(), &record)?;
        self.disk.delete(&self.ours.going())?;
        // Nobody tidies up here: a pack that's about to go in is there already, and isn't on the list yet.
        self.record = record;
        Ok(())
    }

    fn pack(&self, sum: &str) -> Result<Pack> {
        let path = self.ours.pack(sum);
        let pack = Pack::read(&path).ok().filter(|pack| pack.sum() == sum);
        pack.ok_or_else(|| Error::new("Its file got lost or damaged here. Drop it once more."))
    }
}

/// The game as it would be with the packs that were laid over it so far.
struct SoFar<'a> {
    base: &'a Game,
    now: Game,
    /// What "Zenith with friends" built: see [`Place::theirs`].
    theirs: BTreeMap<String, String>,
    /// Each file that a pack changes, with its sum before the first one.
    before: BTreeMap<String, Option<Seen>>,
    /// Those that are ready.
    coming: BTreeMap<String, Seen>,
    lowest: Option<Lowest>,
    laid: Vec<Pack>,
}

impl SoFar<'_> {
    fn below(&self) -> Below<'_> {
        Below { lowest: self.lowest.as_ref(), laid: &self.laid }
    }
}

/// What a pack is laid over.
struct Below<'a> {
    lowest: Option<&'a Lowest>,
    laid: &'a [Pack],
}

/// It was worked out just now, so nobody has to read again what was written for it.
struct Fresh {
    /// The layer that was there before, by its sum. The files of any other one have just come.
    lowest_was: Option<String>,
}

/// A file of the game that we have touched, or were about to.
struct Known {
    name: String,
    before: Option<Seen>,
    /// What we made of it, or may have made of it.
    ours: Vec<Seen>,
}

impl Known {
    fn of_record(record: &Record) -> Vec<Self> {
        let files = record.files.iter();
        files
            .map(|(name, file)| Self { name: name.clone(), before: file.before.clone(), ours: vec![file.now.clone()] })
            .collect()
    }

    fn of_going(going: &Going) -> Vec<Self> {
        let files = going.files.iter();
        files
            .map(|(name, file)| Self {
                name: name.clone(),
                before: file.before.clone(),
                ours: file.was.iter().chain(&file.will).cloned().collect(),
            })
            .collect()
    }
}

/// How the files came out.
enum Brought {
    All,
    /// This one is neither what it was nor what it should be.
    Changed(String),
    /// What should come there isn't whole.
    Damaged(String),
}

/// Whether a pack is for this game at all, and may go into a copy that's for playing with others.
fn fits<'a>(pack: &'a Pack, base: &'a Game) -> Result<Fit<'a>, String> {
    let said = |problems: Vec<Problem>| with_more(problems.iter().map(ToString::to_string).collect());
    let fit = Fit::of(pack, base).map_err(said)?;
    match ground::refuses(pack, &fit, base) {
        Ok(None) => Ok(fit),
        Ok(Some(why)) => Err(why),
        Err(error) => Err(error.to_string()),
    }
}

// ---- what's said ------------------------------------------------------------------------------

/// Everything that's in the way, in one sentence.
fn why_not(all: &[InTheWay], below: &Below) -> String {
    let first = all.iter().map(|one| match one {
        InTheWay::Problem(problem) => problem.to_string(),
        InTheWay::Clash(clash) => match clash.place {
            Some((.., ResourceType::HSM_DATA)) => {
                format!("It brings a screen of its own, and that doesn't go together with {} yet.", whose(clash, below))
            }
            Some((.., kind)) => {
                format!("It and {} both change {} in {}.", whose(clash, below), what(kind), clash.file)
            }
            None => format!("It and {} both bring the file {}.", whose(clash, below), clash.file),
        },
    });
    with_more(first.collect())
}

fn replaced(title: &str, clash: &Clash, below: &Below) -> String {
    format!("{} sets something that {} had set too. Now {0} counts.", called(title), whose(clash, below))
}

/// Whose change was there before: one of the packs, the layer below them, or else what "Zenith with friends" built.
fn whose(clash: &Clash, below: &Below) -> String {
    let has = |pack: &&Pack| {
        let files = &pack.list().files;
        files.iter().filter(|change| change.path.eq_ignore_ascii_case(&clash.file)).any(|change| {
            clash.place.is_none_or(|(stream, id, _)| {
                change.put.iter().any(|put| (put.stream, put.id) == (stream, id))
                    || change.take_out.iter().any(|out| (out.stream, out.id) == (stream, id))
            })
        })
    };
    let is_it = |lowest: &&Lowest| lowest.files.keys().any(|name| name.eq_ignore_ascii_case(&clash.file));
    match (below.laid.iter().rev().find(has), below.lowest.filter(is_it)) {
        (Some(pack), _) => called(&pack.list().about.title),
        (None, Some(lowest)) => called(&lowest.about.title),
        (None, None) => "a mod of \"Zenith with friends\"".to_owned(),
    }
}

/// Another one each time, so that two copies never have the same.
fn new_mark() -> u64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    u64::try_from(since.as_nanos()).unwrap_or(u64::MAX)
}

fn stopped() -> Error {
    Error::new("Stopped. Nothing was changed.")
}

fn with_more(all: Vec<String>) -> String {
    let others = all.len().saturating_sub(1);
    let first = all.into_iter().next().unwrap_or_default();
    match others {
        0 => first,
        1 => format!("{first} And in one more place."),
        others => format!("{first} And in {others} more places."),
    }
}

/// A stranger's title in a sentence of ours: in quotes, and never longer than a few words. It has one line and nothing
/// hidden in it, which is looked at when a pack is read.
pub(crate) fn called(title: &str) -> String {
    const MOST: usize = 40;
    let title = title.replace('"', "'");
    if title.chars().count() <= MOST {
        return format!("\"{title}\"");
    }
    format!("\"{}…\"", title.chars().take(MOST).collect::<String>().trim_end())
}

fn what(kind: ResourceType) -> &'static str {
    match kind {
        ResourceType::TEXTURE => "the same picture",
        ResourceType::LANGUAGE => "the same text",
        ResourceType::RENDERABLE => "the same part of a car or the city",
        ResourceType::FONT => "the same letters",
        ResourceType::MATERIAL | ResourceType::SHADER | ResourceType::SHADER_PROGRAM_BUFFER => {
            "how the same thing is drawn"
        }
        _ => "the same thing",
    }
}

/// Whether a file gets a second name in the game. The game never writes into a bundle. Into anything else it might, and
/// ours would change with it.
pub(crate) fn is_linked(name: &str) -> bool {
    name.to_ascii_uppercase().ends_with(".BNDL")
}
