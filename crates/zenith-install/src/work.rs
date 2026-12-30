//! Works out what every file of the game has to be, and brings it there.

use std::borrow::Borrow;
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File, TryLockError};
use std::io;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use zenith_formats::{Bundle, ResourceType};
use zenith_pack::{Cause, Change, Clash, Fit, Game, InTheWay, MOST_ADDED, Pack, Problem, Why};

use crate::disk::{Disk, Look, Seen};
use crate::error::shown;
use crate::place::{LIBRARY, Left};
use crate::record::{Changed, Coming, FORM, Going, Listed, Lowest, Name, Ours, Record, State, is_a_bundle};
use crate::{Error, Place, Result, cars, ground, room};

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

/// One copy of the game, or somebody's own. Nobody else works on it as long as this is there.
pub struct Installer {
    pub(crate) place: Place,
    pub(crate) ours: Ours,
    pub(crate) disk: Disk,
    pub(crate) record: Record,
    /// Missing if it's only looked at.
    pub(crate) lock: Option<Lock>,
    /// See [`that_counts`](Self::that_counts).
    counts: bool,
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
        let words = place.clone();
        words.in_its_words(Self::locked(place, disk).and_then(|mut installer| {
            installer.begin()?;
            installer.tidy_up()?;
            Ok(installer)
        }))
    }

    /// As if the versions in [`room::SEEN_IN`] were all, for tests: a car in somebody's own game gets as much as there's
    /// room for.
    #[doc(hidden)]
    pub fn that_counts(mut self) -> Self {
        self.counts = true;
        self
    }

    /// Nothing is finished yet that was stopped.
    pub(crate) fn locked(place: Place, disk: Disk) -> Result<Self> {
        let ours = Ours(place.ours());
        let lock = lock(&place, &ours)?;
        Self::with(place, disk, Some(lock))
    }

    pub(crate) fn with(place: Place, disk: Disk, lock: Option<Lock>) -> Result<Self> {
        let ours = Ours(place.ours());
        let record = ours.read_record()?;
        if record.files.keys().chain(record.left.keys()).all(|name| place.may_have(name)) {
            Ok(Self { place, ours, disk, record, lock, counts: false })
        } else {
            Err(Error::list())
        }
    }

    pub(crate) fn read_going(&self) -> Result<Option<Going>> {
        let going = self.ours.read_going()?;
        let has_others = |going: &Going| !going.files.keys().all(|name| self.place.may_have(name));
        if going.as_ref().is_some_and(has_others) { Err(Error::list()) } else { Ok(going) }
    }

    /// The files that we changed, as they were before.
    fn before(&self) -> impl Iterator<Item = (Name, Option<PathBuf>)> {
        let kept = |name: &Name| self.ours.before().join(name);
        self.record.files.iter().map(move |(name, file)| (name.clone(), file.before.as_ref().map(|_| kept(name))))
    }

    /// The game without any mod.
    pub(crate) fn unchanged(&self) -> Result<Game> {
        self.place.unchanged(self.before())
    }

    /// Before anything else, each time: finishes what was stopped or didn't work the last time, and sees whether this is
    /// still the same game. A window can be open for hours.
    pub(crate) fn begin(&mut self) -> Result<()> {
        if self.place.is_own() {
            return self.begin_in_own();
        }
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
        let done = self.put_in(packs, tell);
        self.place.in_its_words(done)
    }

    fn put_in<P: Borrow<Pack>>(&mut self, packs: &[P], tell: Tell) -> Result<Done> {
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
        let done = self.take_one_out(sum, tell);
        self.place.in_its_words(done)
    }

    fn take_one_out(&mut self, sum: &str, tell: Tell) -> Result<Done> {
        self.begin()?;
        let all = self.record.packs.iter().chain(self.lowest());
        if !all.into_iter().any(|one| one.sum == sum) {
            return Err(Error::new(format!("That mod isn't in this {}.", here(&self.place))));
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
        let done = self.take_all_out(tell);
        self.place.in_its_words(done)
    }

    fn take_all_out(&mut self, tell: Tell) -> Result<usize> {
        self.begin()?;
        let there = self.record.packs.iter().chain(self.lowest()).filter(|one| one.state == State::In).count();
        if there == 0 && self.record.files.is_empty() {
            return Ok(0);
        }
        match self.reach(self.all(State::Waiting), Done::default(), tell) {
            Err(error) if error.is_changed() && !self.place.is_own() => {
                self.forget(&self.record.clone())?;
                Err(error)
            }
            done => done.map(|_| there),
        }
    }

    /// Puts all those in that wait. One that doesn't fit goes on waiting, and [`packs`](Self::packs) says why.
    pub fn put_back(&mut self, tell: Tell) -> Result<Done> {
        let done = self.put_all_in(tell);
        self.place.in_its_words(done)
    }

    fn put_all_in(&mut self, tell: Tell) -> Result<Done> {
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
        let said = |error: Error| error.to_string();
        let base = self.unchanged().map_err(said)?;
        let now = self.place.with([]).map_err(said)?;
        let about = &pack.list().about;
        // The version that it comes in place of isn't in its way.
        let is_there = self.record.packs.iter().any(|known| known.title == about.title && known.author == about.author);
        let fit = fits(pack, &base, self.place.is_own())?;
        if let Some(why) = self.is_left_alone(pack).map_err(said)? {
            return Err(why);
        }
        if is_there {
            return Ok(Vec::new());
        }
        let there = self.record.packs.iter().filter(|pack| pack.state == State::In);
        let there: Vec<_> = there.filter_map(|pack| self.pack(&pack.sum).ok()).collect();
        let lowest = self.record.lowest.as_ref().filter(|lowest| lowest.is_in());
        let below = Below { base: &base, lowest, laid: &there, has_menus: false, here: here(&self.place) };
        let has_library = self.place.file(LIBRARY).is_ok_and(|library| library.is_file());
        self.no_room(pack, &there, has_library, &base, &now).map_or(Ok(()), Err)?;
        let over = fit.over(&now).map_err(|why| {
            let is_kept = |name: &str| self.record.files.contains_key(name);
            let has_menus = self.has_menus_below(&why, &base, lowest, is_kept);
            why_not(&why, &Below { has_menus, ..below })
        });
        let over = over?;
        Ok(over.replaced().first().map(|clash| replaced(&about.title, clash, &below)).into_iter().collect())
    }

    /// About how many bytes a pack takes on the disk, rounded up: all that it changes is there twice from then on, and the
    /// pack itself is kept too. What it brings is in the pack, and can become larger by a little.
    pub fn room(&self, pack: &Pack) -> Result<u64> {
        let now = self.place.with([])?;
        let mut room = 2 * pack.file().len() as u64;
        for change in &pack.list().files {
            // One that's changed already is there twice already.
            if let Some(name) = now.spelled(&change.path).filter(|name| !self.record.files.contains_key(*name)) {
                room += Look::at(self.place.file(name)?)?.size();
            }
        }
        Ok(room)
    }

    // ---- the work -----------------------------------------------------------------------------

    /// The mark alone doesn't say that nobody was here. This takes a moment, so it's only looked at before something
    /// changes.
    pub(crate) fn get_ready(&mut self) -> Result<()> {
        self.place.nobody_plays()?;
        self.see_what_is_ours()
    }

    /// The same, whether somebody plays or not: nothing in the game changes by it.
    pub(crate) fn see_what_is_ours(&mut self) -> Result<()> {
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
        if self.place.is_own() {
            self.mark_own(&going)?;
        } else if self.place.read_mark() != Some(mark) {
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
        let base = self.unchanged()?;
        let mut so_far = SoFar {
            base: &base,
            now: self.place.with(self.before())?,
            theirs: self.place.theirs()?,
            before: BTreeMap::new(),
            coming: BTreeMap::new(),
            lowest: None,
            laid: Vec::new(),
            here: here(&self.place),
        };
        for (name, file) in &self.record.files {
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
        if self.place.left(theirs, name, || look.seen())?.is(&look)? { look.seen() } else { Err(Error::changed(name)) }
    }

    /// Why there's no room for what a pack adds to a car. Somebody's own game doesn't have Zenith's library: a file with its
    /// name can be there, but then it's anybody's.
    fn no_room(&self, pack: &Pack, laid: &[Pack], has_library: bool, base: &Game, now: &Game) -> Option<String> {
        if !self.place.is_own() {
            return no_room(pack, laid, has_library, now);
        }
        if self.counts || room::SEEN_IN.contains(base.version()) {
            return no_room_in_own(pack, laid, base, now);
        }
        let is_refused = adds_to_cars(pack) || pack.list().form() > 1;
        is_refused.then(|| "It adds something to cars, and the game itself has no room for that.".to_owned())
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
        let fit = match fits(&pack, so_far.base, self.place.is_own()) {
            Ok(fit) => fit,
            Err(why) => return Ok(Err(why)),
        };
        if let Some(why) = self.is_left_alone(&pack)? {
            return Ok(Err(why));
        }
        // One that a layer brings will be there, and one that it brought goes with it.
        let is_library = |name: &String| name.eq_ignore_ascii_case(LIBRARY);
        let has_library = match so_far.before.iter().find(|(name, _)| is_library(name)) {
            Some((_, before)) => before.is_some() || so_far.coming.keys().any(is_library),
            None => self.place.file(LIBRARY)?.is_file(),
        };
        if let Some(why) = self.no_room(&pack, &so_far.laid, has_library, so_far.base, &so_far.now) {
            return Ok(Err(why));
        }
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
            Err(why) => {
                let is_kept = |name: &str| so_far.before.contains_key(name);
                let has_menus = self.has_menus_below(&why, so_far.base, so_far.lowest.as_ref(), is_kept);
                return Ok(Err(why_not(&why, &Below { has_menus, ..so_far.below() })));
            }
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

    /// Whether what lies below all packs has changed the state machine that they clash about. Its bundle can be there for
    /// another reason, so it's read. If it can't be, nobody can say that it's as it was.
    ///
    /// `is_kept` says whether we have the file as it was before the first pack.
    fn has_menus_below(
        &self,
        why: &[InTheWay],
        base: &Game,
        lowest: Option<&Lowest>,
        is_kept: impl Fn(&str) -> bool,
    ) -> bool {
        let clash = why.iter().find_map(|one| match one {
            InTheWay::Clash(Clash { file, place: Some((stream, id, ResourceType::HSM_DATA)), .. }) => {
                Some((file, *stream, *id))
            }
            _ => None,
        });
        let Some((file, stream, id)) = clash else { return false };
        let is_same = || -> Option<bool> {
            let name = base.spelled(file)?;
            let brought = lowest.and_then(|lowest| {
                let own = lowest.files.keys().find(|own| own.eq_ignore_ascii_case(file))?;
                Some(self.ours.layer(&lowest.about.sum).join(own))
            });
            let path = match brought {
                Some(path) => path,
                None if is_kept(name) => self.ours.before().join(name),
                None => self.place.file(name).ok()?,
            };
            let there = Bundle::read(path).ok()?;
            there.get_in(stream, id)?.same_content(&base.resource(name, stream, id).ok()??).ok()
        };
        is_same() != Some(true)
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
        let mut record = Record { form: FORM, lowest, packs, left: self.record.left.clone(), ..Record::default() };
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
    ///
    /// In somebody's own game nothing is forgotten if a file isn't what it should be, because nobody makes that anew. It
    /// stays decided, and restoring looks at each file by itself.
    pub(crate) fn finish(&mut self, going: Going, fresh: Option<Fresh>, tell: Tell) -> Result<()> {
        let mut going = going;
        let made = going.record.folders.clone();
        loop {
            match self.bring(&going, fresh.as_ref(), tell)? {
                Brought::All => break,
                Brought::Changed(name) => {
                    if !self.place.is_own() {
                        self.forget(&going.record)?;
                    }
                    return Err(Error::changed(&name));
                }
                // What's ready can't be used. So it goes the other way, to the game before the first pack.
                Brought::Damaged(name) => {
                    if going.record.files.is_empty() {
                        if !self.place.is_own() {
                            self.forget(&going.record)?;
                        }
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
                    let left = std::mem::take(&mut going.record.left);
                    let record = Record { lowest, packs, left, ..Record::default() };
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
        if self.place.is_own() {
            self.say_in_own()?;
        }
        self.disk.delete(&self.ours.going())?;
        self.tidy_up()
    }

    fn bring(&self, going: &Going, fresh: Option<&Fresh>, tell: Tell) -> Result<Brought> {
        // Looked at before the first one changes: if somebody was here in between, it's not ours to go on.
        let mut left = Vec::new();
        // They were read just now, unless this goes on with what was stopped. Then size and time aren't enough: somebody
        // can have put a file there that keeps both, and in somebody's own game nothing else has it.
        let must_read = self.place.is_own() && fresh.is_none();
        for (name, file) in &going.files {
            let target = self.place.file(name)?;
            let look = Look::at(&target)?;
            let is = |seen: Option<&Seen>| if must_read { look.is_certainly(seen) } else { look.is(seen) };
            if is(file.will.as_ref())? {
                continue;
            }
            if !is(file.was.as_ref())? && !is(file.before.as_ref())? {
                return Ok(Brought::Changed(name.clone()));
            }
            // Somebody may have deleted what we kept. As long as the file in the game is still the original, that's no loss.
            let is_to_keep = self.place.is_own() && file.before.is_some() && is(file.before.as_ref())?;
            left.push((name, file, target, is_to_keep));
        }
        // Gigabytes of a layer are copied here, and written through to the disk.
        let takes = |name: &str, file: &Coming| match &file.will {
            Some(will) if !is_linked(name) => A_NAME + will.size,
            _ => A_NAME,
        };
        let (mut done, all) = (0, left.iter().map(|(name, file, ..)| takes(name, file)).sum());
        for (name, file, target, is_to_keep) in left {
            tell(Now { what: "Changing the game's files", done, all, is_decided: true });
            done += takes(name, file);
            if is_to_keep {
                let kept = Look::at(self.ours.before().join(name))?;
                let before = file.before.as_ref();
                if !(if fresh.is_some() { kept.is(before)? } else { kept.is_certainly(before)? }) {
                    self.keep(name, &file.before)?;
                }
            }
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
        let is_needed = |name: &str| {
            self.record.files.get(name).is_some_and(|file| file.before.is_some()) || self.record.left.contains_key(name)
        };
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
    pub(crate) fn clear(&self, folder: &Path, name: &str, is_needed: &dyn Fn(&str) -> bool) -> Result<()> {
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
    pub(crate) fn is_as_we_left_it(&self) -> Result<bool> {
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
        let record = self.settled(known, all)?;
        if let Some(mark) = record.mark.filter(|_| !self.place.is_own()) {
            self.disk.write(&self.place.mark(), mark.to_string().as_bytes())?;
        }
        self.ours.write(&self.disk, &self.ours.record(), &record)?;
        self.disk.delete(&self.ours.going())?;
        // Nobody tidies up here: a pack that's about to go in is there already, and isn't on the list yet.
        self.record = record;
        Ok(())
    }

    /// The same without writing anything: what's to be remembered from now on.
    pub(crate) fn settled(&self, known: Vec<Known>, all: &Record) -> Result<Record> {
        let theirs = self.place.theirs()?;
        let why = if self.place.is_own() {
            "The original files are back in the game, so this isn't in it any more. Put it in again."
        } else {
            "This copy was made anew since. Put it in again."
        };
        let mut record = all.where_all_wait(|one| Listed {
            state: State::Waiting,
            why: one.why.clone().or(Some(why.to_owned())),
            ..one.clone()
        });
        for Known { name, before, ours } in known {
            let look = Look::at(self.place.file(&name)?)?;
            let left = self.place.left(&theirs, &name, || Ok(before.clone()))?;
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
            record.mark = Some(self.record.mark.unwrap_or_else(new_mark));
            record.folders = self.record.folders.clone();
        }
        Ok(record)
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
    here: &'static str,
}

impl SoFar<'_> {
    fn below(&self) -> Below<'_> {
        let Self { base, laid, here, .. } = self;
        Below { base, lowest: self.lowest.as_ref(), laid, has_menus: false, here }
    }
}

/// What a pack is laid over.
struct Below<'a> {
    /// The unchanged game.
    base: &'a Game,
    lowest: Option<&'a Lowest>,
    laid: &'a [Pack],
    /// Whether what's below the packs has changed the state machine. Only looked at when a pack doesn't go together with
    /// it: see [`Installer::has_menus_below`].
    has_menus: bool,
    /// What a person calls this place.
    here: &'static str,
}

/// It was worked out just now, so nobody has to read again what was written for it.
pub(crate) struct Fresh {
    /// The layer that was there before, by its sum. The files of any other one have just come.
    lowest_was: Option<String>,
}

/// A file of the game that we have touched, or were about to.
pub(crate) struct Known {
    name: String,
    before: Option<Seen>,
    /// What we made of it, or may have made of it.
    ours: Vec<Seen>,
}

impl Known {
    pub fn of_record(record: &Record) -> Vec<Self> {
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
fn fits<'a>(pack: &'a Pack, base: &'a Game, is_own: bool) -> Result<Fit<'a>, String> {
    let said = |mut problems: Vec<Problem>| {
        let is_script = |problem: &Problem| problem.cause == Cause::Script;
        // A game with changed files ends the search before anybody looks for one. It's said first, because then nothing
        // that the player does to their game would help.
        if !problems.iter().any(is_script) {
            problems.extend(pack.scripts());
        }
        problems.sort_by_key(|problem| !is_script(problem));
        with_more(problems.iter().map(ToString::to_string).collect())
    };
    let fit = Fit::of(pack, base).map_err(said)?;
    match ground::refuses(pack, &fit, base, is_own) {
        Ok(None) => Ok(fit),
        Ok(Some(why)) => Err(why),
        Err(error) => Err(error.to_string()),
    }
}

fn adds_to_cars(pack: &Pack) -> bool {
    pack.list().files.iter().any(|change| change.added_to_a_car().next().is_some())
}

/// Why the game has no room for what a pack adds to a car, beside the packs that are in already.
///
/// All that's to be seen of the loaded cars has a place each in one table of the game. It has 2,500, and its own cars can
/// ask for nearly all of them. Zenith's library makes it larger. When too few are free, the game waits for good, so nobody
/// may find that out while playing. `docs/formats/pack.md` has the reckoning.
fn no_room(pack: &Pack, laid: &[Pack], has_library: bool, now: &Game) -> Option<String> {
    let title = |pack: &Pack| called(&pack.list().about.title);
    let adds = adds_to_cars(pack);
    if (adds || pack.list().form() > 1) && !has_library {
        return Some(format!(
            "It adds something to cars, and the game only has room for that with Zenith's library. The file {LIBRARY} is \
             missing in this copy. Start the newest \"Zenith with friends\" once, then this."
        ));
    }
    for change in &pack.list().files {
        let mut all: BTreeSet<_> = change.added_to_a_car().collect();
        if all.is_empty() {
            continue;
        }
        let mut others = Vec::new();
        for other in laid {
            let same = other.list().files.iter().filter(|same| same.path.eq_ignore_ascii_case(&change.path));
            let added: Vec<_> = same.flat_map(Change::added_to_a_car).collect();
            if !added.is_empty() {
                others.push(title(other));
                all.extend(added);
            }
        }
        if all.len() <= MOST_ADDED {
            continue;
        }
        let (count, car) = (all.len(), cars::named(&[&change.path], now));
        let what = format!("{count} parts and pictures to {car}, and {MOST_ADDED} are the most for one car.");
        return Some(match others.is_empty() {
            true => format!("It adds {what}"),
            false => format!(
                "Together with {} it would add {what} Take out one of the others first.",
                cars::in_a_row(&others)
            ),
        });
    }
    if !adds {
        return None;
    }
    match room::needed(pack, now) {
        Ok(needed) if needed <= room::PLACES => None,
        Ok(needed) => Some(format!(
            "This copy has too many large cars for it. With twelve of them at once, the game would need {needed} places \
             in its memory for their parts and pictures. It has {}, and would wait for good.",
            room::PLACES
        )),
        Err(why) => Some(why.to_string()),
    }
}

/// The same for somebody's own game, where there's room for much less.
fn no_room_in_own(pack: &Pack, laid: &[Pack], before: &Game, now: &Game) -> Option<String> {
    let gets_more = |pack: &Pack| {
        let files = pack.list().files.iter().filter(|change| change.added_to_a_car().next().is_some());
        files.map(|change| change.path.clone()).collect::<Vec<_>>()
    };
    let files = gets_more(pack);
    if files.is_empty() {
        return None;
    }
    let fits = |laid: &[Pack], now: &Game| -> Result<bool> {
        let is_for_one_car = files.iter().all(|file| {
            let changes = laid.iter().chain([pack]).flat_map(|pack| &pack.list().files);
            let same = changes.filter(|change| change.path.eq_ignore_ascii_case(file));
            same.flat_map(Change::added_to_a_car).collect::<BTreeSet<_>>().len() <= MOST_ADDED
        });
        Ok(is_for_one_car && room::is_enough(pack, before, now)?)
    };
    match fits(laid, now) {
        Ok(true) => return None,
        Ok(false) => {}
        Err(why) => return Some(why.to_string()),
    }
    let cars = cars::named(&files.iter().map(String::as_str).collect::<Vec<_>>(), now);
    let others = laid.iter().filter(|other| !gets_more(other).is_empty());
    let others: Vec<_> = others.map(|other| called(&other.list().about.title)).collect();
    // Only if it would fit without them is it any help to take one out.
    if others.is_empty() || !fits(&[], before).unwrap_or_default() {
        return Some(format!("It adds more to {cars} than the game has room for."));
    }
    Some(format!(
        "Together with {} it adds more to {cars} than the game has room for. Take out one of the others first.",
        cars::in_a_row(&others)
    ))
}

// ---- what's said ------------------------------------------------------------------------------

/// Everything that's in the way, in one sentence.
fn why_not(all: &[InTheWay], below: &Below) -> String {
    let is_a_list = |clash: &Clash| {
        matches!(clash.place, Some((.., ResourceType::GRAPHICS_SPEC))) && matches!(clash.why, Why::Same)
    };
    // A car has a file for near and one for far, and a pack can be for many cars. So it's said once for each other mod.
    let mut lists = BTreeMap::<String, Vec<&str>>::new();
    for one in all {
        if let InTheWay::Clash(clash) = one
            && is_a_list(clash)
        {
            lists.entry(whose(clash, below)).or_default().push(&clash.file);
        }
    }
    let mut said = Vec::new();
    for one in all {
        said.push(match one {
            InTheWay::Problem(problem) => problem.to_string(),
            InTheWay::Clash(clash) if is_a_list(clash) => {
                let other = whose(clash, below);
                let Some(files) = lists.remove(&other) else { continue };
                not_on_the_car(below.here, &other, &cars::named(&files, below.base))
            }
            InTheWay::Clash(clash) => match clash.place {
                Some((.., ResourceType::HSM_DATA)) => not_in_the_menus(clash, below),
                Some((.., kind)) => match &clash.why {
                    Why::Refused(why) => format!("Together with {} it can't go in: {why}", whose(clash, below)),
                    _ => format!("It and {} both change {} in {}.", whose(clash, below), what(kind), clash.file),
                },
                None => format!("It and {} both bring the file {}.", whose(clash, below), clash.file),
            },
        });
    }
    let mut known = BTreeSet::new();
    said.retain(|one| known.insert(one.clone()));
    with_more(said)
}

/// Both have changed the list of a car's parts. That's how a car gets other wheels, or anything else on it.
fn not_on_the_car(here: &str, other: &str, cars: &str) -> String {
    format!(
        "In this {here}, {other} has already changed the wheels or other parts of {cars}. Only one of the two can do that."
    )
}

/// The state machine is one for the whole game, and says which screen comes after which. So more than one mod may have
/// changed it already, and which of them is in the way can't be told: all are named, the packs first, because a person can
/// take one of those out.
fn not_in_the_menus(clash: &Clash, below: &Below) -> String {
    let has = |pack: &&Pack| changes(pack, clash);
    let packs: Vec<_> = below.laid.iter().filter(has).map(|pack| called(&pack.list().about.title)).collect();
    let is_below = below.has_menus || packs.is_empty();
    let all: Vec<_> = packs.iter().cloned().chain(is_below.then(|| whose_below(clash, below))).collect();
    let other = match &all[..] {
        [first @ .., last] if !first.is_empty() => format!("{} or {last}", first.join(", ")),
        all => all.concat(),
    };
    match &clash.why {
        Why::Same => format!("It and {other} both change the same thing in the game's menus."),
        Why::Leads => format!("It and {other} both change where the same menu item or button leads."),
        Why::Lost => format!("It and {other} don't go together: one takes away the way to a screen of the other."),
        Why::Unfit => format!("It and {other} change the same menus in ways that don't fit each other."),
        Why::NoRoom if packs.is_empty() => format!("The game has no room for its screens beside those of {other}."),
        Why::NoRoom => {
            format!("The game has no room for its screens beside those of {other}. Take out one of the packs first.")
        }
        Why::Refused(why) => format!("Together with {other} it can't go in: {why}"),
    }
}

fn replaced(title: &str, clash: &Clash, below: &Below) -> String {
    format!("{} sets something that {} had set too. Now {0} counts.", called(title), whose(clash, below))
}

/// Whose change was there before: one of the packs, the layer below them, or else what "Zenith with friends" built.
fn whose(clash: &Clash, below: &Below) -> String {
    let pack = below.laid.iter().rev().find(|pack| changes(pack, clash));
    pack.map_or_else(|| whose_below(clash, below), |pack| called(&pack.list().about.title))
}

/// The same without the packs.
fn whose_below(clash: &Clash, below: &Below) -> String {
    let is_it = |lowest: &&Lowest| lowest.files.keys().any(|name| name.eq_ignore_ascii_case(&clash.file));
    match below.lowest.filter(is_it) {
        Some(lowest) => called(&lowest.about.title),
        None => "a mod of \"Zenith with friends\"".to_owned(),
    }
}

/// Whether a pack changes the place that a clash is about.
fn changes(pack: &Pack, clash: &Clash) -> bool {
    let files = &pack.list().files;
    files.iter().filter(|change| change.path.eq_ignore_ascii_case(&clash.file)).any(|change| {
        clash.place.is_none_or(|(stream, id, _)| {
            change.put.iter().any(|put| (put.stream, put.id) == (stream, id))
                || change.take_out.iter().any(|out| (out.stream, out.id) == (stream, id))
        })
    })
}

/// What a person calls the place.
fn here(place: &Place) -> &'static str {
    if place.is_own() { "game" } else { "copy" }
}

/// Says that somebody is at work, for as long as it's there.
///
/// To close the file isn't enough. On a Mac and on Linux, a program that's just being started has all open files of this one
/// for a moment, and with them the lock. So whoever looks right after us would read that we're still at work.
pub(crate) struct Lock(File);

impl Lock {
    /// Nothing if somebody else is at work.
    pub(crate) fn shared(file: File) -> io::Result<Option<Self>> {
        Self::if_free(file.try_lock_shared(), file)
    }

    fn alone(file: File) -> io::Result<Option<Self>> {
        Self::if_free(file.try_lock(), file)
    }

    fn if_free(tried: Result<(), TryLockError>, file: File) -> io::Result<Option<Self>> {
        match tried {
            Ok(()) => Ok(Some(Self(file))),
            Err(TryLockError::WouldBlock) => Ok(None),
            Err(TryLockError::Error(error)) => Err(error),
        }
    }
}

impl Drop for Lock {
    fn drop(&mut self) {
        // If it can't, it's as if the file were only closed.
        let _ = self.0.unlock();
    }
}

/// Our folder, and nobody else in it.
fn lock(place: &Place, ours: &Ours) -> Result<Lock> {
    // In somebody's own game this is the first thing that's written. So here it shows whether that's allowed at all.
    let failed = |path: &Path, error: io::Error| match error.kind() {
        io::ErrorKind::PermissionDenied if place.is_own() => Error::rights(place.root()),
        _ => Error::file(path)(error),
    };
    let path = ours.lock();
    // One that was just closed may need a moment.
    let mut tries = 0..TRIES;
    loop {
        fs::create_dir_all(&ours.0).map_err(|error| failed(&ours.0, error))?;
        let lock = File::options().create(true).truncate(false).write(true).open(&path);
        let lock = match lock {
            // Windows says that too about a file that's just being deleted.
            Err(error)
                if error.kind() == io::ErrorKind::PermissionDenied && place.is_own() && tries.next().is_some() =>
            {
                thread::sleep(MOMENT);
                continue;
            }
            lock => lock.map_err(|error| failed(&path, error))?,
        };
        match Lock::alone(lock).map_err(Error::file(&path))? {
            // Whoever had it before may have taken the whole folder away: see `Installer::leave`.
            Some(_) if place.is_own() && !path.exists() => {}
            Some(lock) => return Ok(lock),
            None => {}
        }
        if tries.next().is_none() {
            let here = here(place);
            return Err(Error::new(format!("This program is at work on this {here} already, in another window.")));
        }
        thread::sleep(MOMENT);
    }
}

/// Another one each time, so that two copies never have the same.
pub(crate) fn new_mark() -> u64 {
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
    is_a_bundle(name)
}
