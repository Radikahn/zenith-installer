//! What the window shows and what its buttons do, without any window: so all of it can be tried on every system.
//!
//! The work is done on another thread, by [`work`]. It gets an [`Ask`] and answers with one [`Said`] after the other.
//! The game is only open while something is done to it. So "Zenith with friends" can call this program while its window
//! is there, and nothing of ours lies in somebody's own game because a window shows it.

use std::borrow::Borrow;
use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use zenith_find::{Places, RESTORE};
use zenith_install::{Done, Error, Installer, Listed, Now, Onlooker, Pack, Place, Restored, State, on_one_line};

use crate::line::Start;
use crate::{Dropped, More, Program};

/// Something for the other thread to do.
#[derive(Debug)]
pub enum Ask {
    /// Looks for the game, and says what's in it.
    Find(Around),
    List(Place),
    /// Says what's in these files, and whether it fits.
    Look(Place, Vec<PathBuf>),
    Install(Place, Vec<Offer>),
    TakeOut(Place, String),
    PutBack(Place),
    Restore(Place),
}

/// Where the game may be. All of it can be missing.
#[derive(Debug, Default)]
pub struct Around {
    /// This one.
    pub program: Option<PathBuf>,
    /// The person's own folder.
    pub home: Option<PathBuf>,
    /// Where it was the last time.
    pub last: Option<PathBuf>,
    /// Where stores put games, if not on this computer: for tests.
    pub stores: Option<Places>,
}

impl Around {
    /// One, or none, or several of which nobody knows which one is meant.
    fn games(self) -> Vec<Place> {
        let Self { program, home, last, stores } = self;
        if let Some(place) = Place::found(program.as_deref(), home.as_deref(), last.as_deref()) {
            return vec![place];
        }
        let games = stores.unwrap_or_else(Places::of_this_computer).games();
        games.iter().filter_map(|game| Place::of_any(&game.folder).ok()).collect()
    }
}

/// What comes back.
#[derive(Debug)]
pub enum Said {
    Now {
        what: String,
        done: u64,
        all: u64,
        is_decided: bool,
    },
    Found(Vec<Place>),
    Listed(There),
    Offers(Vec<Offer>),
    /// It only works as administrator.
    NeedsRights,
    /// It's over. What the player should know, first the most important.
    Done(Vec<String>),
}

/// What's in the game.
#[derive(Debug, Default)]
pub struct There {
    mods: Vec<Listed>,
    /// What somebody should know about it, mods or not.
    notes: Vec<String>,
    /// Whether there's anything that could be taken away to have the original game again.
    can_restore: bool,
}

/// Something that was dropped, and what's to say about it.
#[derive(Debug)]
pub struct Offer {
    what: What,
    /// Why it can't go in.
    why_not: Option<String>,
    notes: Vec<String>,
}

#[derive(Debug)]
enum What {
    Pack(Box<Pack>),
    /// Not a mod, but what another program takes too: see [`Program`].
    More(Box<dyn More>),
    /// Nobody can read it. This is what it's called.
    Other(String),
}

/// Everything that's to see.
#[derive(Debug, Default)]
pub struct Screen {
    place: Option<Place>,
    pub mods: Vec<Listed>,
    notes: Vec<String>,
    can_restore: bool,
    offers: Vec<Offer>,
    /// Files that came before anybody had said where the game is.
    later: Vec<PathBuf>,
    /// Those that the offers came from.
    files: Vec<PathBuf>,
    /// Whether this program runs as administrator already.
    pub is_admin: bool,
    /// Whether it only works as administrator, and nobody has said yet what they want.
    needs_rights: bool,
    /// Whether they know what it means that mods go into their own game.
    is_told: bool,
    /// What's said below, beside the bar.
    pub status: String,
    /// What came of the last thing that was done, as long as nothing new was dropped.
    news: Vec<String>,
    /// How far it is, of 1,000. Missing if nothing is done.
    pub bar: Option<u32>,
    /// Whether what's done now can't be stopped any more.
    is_decided: bool,
}

impl Screen {
    pub fn new(place: Option<Place>) -> Self {
        let mut screen = Self { place, ..Self::default() };
        screen.idle();
        screen
    }

    pub fn is_busy(&self) -> bool {
        self.bar.is_some()
    }

    pub fn place(&self) -> Option<&Place> {
        self.place.as_ref()
    }

    pub fn folder(&self) -> String {
        match &self.place {
            Some(place) => place.shown(),
            None => "Not found yet. Choose the folder that has the game in it.".to_owned(),
        }
    }

    /// Beside "Choose files…". Windows keeps files from the Explorer away from a window with an administrator's rights,
    /// so nobody is told to drop any there.
    pub fn files_say(&self) -> &'static str {
        if self.is_admin { "To add mods:" } else { "Drop mods anywhere in this window, or" }
    }

    fn idle(&mut self) {
        self.bar = None;
        self.status = match (&self.place, self.waiting()) {
            (None, _) => "First choose the folder with your game.".to_owned(),
            (_, 0) if self.is_admin => "Click \"Choose files…\" to add a mod.".to_owned(),
            (_, 0) => "Drop a mod anywhere in this window, or choose files.".to_owned(),
            (_, 1) => "One mod isn't in the game now. You can put it in again.".to_owned(),
            (_, many) => format!("{many} mods aren't in the game now. You can put them in again."),
        };
    }

    fn waiting(&self) -> usize {
        self.mods.iter().filter(|one| one.state == State::Waiting).count()
    }

    /// Whether it's somebody's own game, where the original can come back.
    pub fn has_restore(&self) -> bool {
        self.place.as_ref().is_some_and(Place::is_own)
    }

    pub fn can_restore(&self) -> bool {
        !self.is_busy() && self.can_restore
    }

    pub fn can_put_back(&self) -> bool {
        !self.is_busy() && self.waiting() > 0
    }

    /// The mod in a line of the list, and what stands behind its name.
    pub fn line(one: &Listed) -> [String; 4] {
        let state = match (one.state, &one.why) {
            (State::In, _) => "In the game".to_owned(),
            (State::Waiting, None) => "Waiting".to_owned(),
            (State::Waiting, Some(why)) => format!("Waiting: {why}"),
        };
        [one.title.clone(), one.version.clone(), one.author.clone(), state]
    }

    // ---- what somebody does. Each gives what's to be done now, if anything is ------------------

    /// Looks for the game first. The files wait until it's there.
    pub fn find(&mut self, around: Around, files: Vec<PathBuf>) -> Option<Ask> {
        self.later = files;
        let ask = self.begin(Ask::Find(around));
        "Looking for your game…".clone_into(&mut self.status);
        ask
    }

    /// Goes on where this program stopped because it needed more rights: with this folder and these files.
    pub fn go_on_with(&mut self, folder: &Path, files: Vec<PathBuf>) -> Option<Ask> {
        // Whoever came as far as "Install" has read what comes before it.
        let is_told = !files.is_empty();
        self.later = files;
        let ask = self.choose(folder);
        self.is_told = is_told;
        ask
    }

    /// What there's still to do after the last thing: files that waited.
    pub fn go_on(&mut self) -> Option<Ask> {
        if self.is_busy() || self.place.is_none() || self.later.is_empty() {
            return None;
        }
        let files = std::mem::take(&mut self.later);
        self.drop_files(files)
    }

    pub fn start(&mut self, files: Vec<PathBuf>) -> Option<Ask> {
        if files.is_empty() { self.begin(Ask::List(self.place.clone()?)) } else { self.drop_files(files) }
    }

    fn begin(&mut self, ask: Ask) -> Option<Ask> {
        if self.is_busy() {
            return None;
        }
        self.bar = Some(0);
        (self.is_decided, self.needs_rights) = (false, false);
        self.status = "One moment…".to_owned();
        Some(ask)
    }

    pub fn choose(&mut self, folder: &Path) -> Option<Ask> {
        if self.is_busy() {
            return None;
        }
        match Place::of_any(folder) {
            Ok(place) => {
                let (is_admin, later) = (self.is_admin, std::mem::take(&mut self.later));
                *self = Self { place: Some(place), is_admin, later, ..Self::default() };
                let files = std::mem::take(&mut self.later);
                self.start(files)
            }
            Err(why) => {
                self.news = vec![why.to_string()];
                None
            }
        }
    }

    pub fn drop_files(&mut self, files: Vec<PathBuf>) -> Option<Ask> {
        let Some(place) = self.place.clone() else {
            self.later = files;
            self.news = vec!["First choose the folder with your game, above. Then this goes on.".to_owned()];
            return None;
        };
        if files.is_empty() || self.is_busy() {
            return None;
        }
        let new = files.iter().filter(|file| !self.files.contains(file)).cloned().collect::<Vec<_>>();
        self.files.extend(new);
        self.begin(Ask::Look(place, files))
    }

    /// What somebody has to know and agree to before mods go in: once, before the first one goes into their own game.
    pub fn before_install(&self) -> Option<String> {
        let is_first = self.has_restore() && self.mods.is_empty() && !self.is_told;
        (is_first && !self.is_busy() && self.can_install()).then(|| {
            format!(
                "This changes your game itself. The original of every changed file is kept, and \"{RESTORE}\" brings \
                 them all back.\n\nTake your mods out before you play online."
            )
        })
    }

    /// They've read it.
    pub fn is_fine(&mut self) {
        self.is_told = true;
    }

    pub fn install(&mut self) -> Option<Ask> {
        if self.is_busy() || !self.can_install() {
            return None;
        }
        let place = self.place.clone()?;
        let offers = std::mem::take(&mut self.offers);
        self.begin(Ask::Install(place, offers))
    }

    pub fn take_out(&mut self, number: usize) -> Option<Ask> {
        let sum = self.mods.get(number)?.sum.clone();
        self.begin(Ask::TakeOut(self.place.clone()?, sum))
    }

    pub fn put_back(&mut self) -> Option<Ask> {
        if self.can_put_back() { self.begin(Ask::PutBack(self.place.clone()?)) } else { None }
    }

    /// What somebody is asked before the original comes back.
    pub fn before_restore(&self) -> Option<String> {
        let what = match self.mods.len() {
            // Our list is gone, or a file was left alone the last time.
            0 => "This brings back the original of every file that mods have changed, as far as that's possible."
                .to_owned(),
            1 => "This takes the mod out of your game and brings back the original of every file that it changed."
                .to_owned(),
            many => {
                format!(
                    "This takes {many} mods out of your game and brings back the original of every file that they \
                         changed."
                )
            }
        };
        self.can_restore().then(|| format!("{what}\n\nGo on?"))
    }

    pub fn restore(&mut self) -> Option<Ask> {
        if self.can_restore() { self.begin(Ask::Restore(self.place.clone()?)) } else { None }
    }

    /// Asked once each time that it turned out to need more rights: whether to start again with them.
    pub fn asks_for_rights(&mut self) -> Option<Rights> {
        if self.is_busy() || !std::mem::take(&mut self.needs_rights) || self.is_admin {
            return None;
        }
        let place = self.place.as_ref()?;
        let all = Start { into: Some(place.root().to_owned()), files: self.files.clone() };
        let (words, has_files) = match all.words() {
            Some(words) => (words, true),
            None => (Start { files: Vec::new(), ..all }.words()?, false),
        };
        let then = match (self.files.is_empty(), has_files) {
            (true, _) => "Then do the same there once more.",
            (false, true) => "Your files come along, and you press \"Install\" there.",
            (false, false) => "There are too many files to bring them along, so choose them there once more.",
        };
        let says = format!(
            "Windows only lets an administrator change what's in {}. Nothing was changed.\n\nStart this program again as \
             administrator? {then}",
            place.shown()
        );
        Some(Rights { says, words })
    }

    /// What's decided already is still finished.
    pub fn can_stop(&self) -> bool {
        self.is_busy() && !self.is_decided
    }

    /// Asks whoever works to stop.
    pub fn stop(&mut self) {
        if self.can_stop() {
            "Stopping…".clone_into(&mut self.status);
        }
    }

    fn fitting(&self) -> usize {
        self.offers.iter().filter(|offer| offer.why_not.is_none()).count()
    }

    pub fn can_install(&self) -> bool {
        self.fitting() > 0
    }

    /// Forgets what was dropped.
    pub fn clear(&mut self) {
        if self.can_clear() {
            self.offers.clear();
            self.files.clear();
            self.news.clear();
            self.idle();
        }
    }

    pub fn can_clear(&self) -> bool {
        !self.is_busy() && !self.offers.is_empty()
    }

    pub fn install_says(&self) -> String {
        match self.fitting() {
            0 | 1 => "Install".to_owned(),
            many => format!("Install {many} mods"),
        }
    }

    // ---- what the other thread says -----------------------------------------------------------

    pub fn hear(&mut self, said: Said) {
        match said {
            Said::Now { what, done, all, is_decided } => {
                self.is_decided = is_decided;
                self.bar = Some(u32::try_from(done.saturating_mul(1000) / all.max(1)).unwrap_or(1000).min(1000));
                self.status = what;
            }
            Said::Found(mut places) => match places.len() {
                1 => self.place = places.pop(),
                0 => {}
                _ => {
                    let all: Vec<_> = places.iter().map(|place| format!("    {}", place.shown())).collect();
                    let which = "There's more than one game on this computer. Choose yours with \"Change…\":";
                    self.news = vec![format!("{which}\n{}", all.join("\n"))];
                }
            },
            Said::Listed(There { mods, notes, can_restore }) => {
                (self.mods, self.notes, self.can_restore) = (mods, notes, can_restore);
            }
            Said::NeedsRights => self.needs_rights = true,
            Said::Offers(offers) => {
                for offer in offers {
                    // The same once more, or another version of it, counts instead of the first.
                    self.offers.retain(|known| !known.is_like(&offer));
                    self.offers.push(offer);
                }
                self.news.clear();
            }
            Said::Done(news) => {
                if !news.is_empty() {
                    self.news = news;
                }
                if let (true, true, Some(place)) = (self.needs_rights, self.is_admin, &self.place) {
                    self.news = vec![format!(
                        "This program runs as administrator already, and Windows still doesn't let it change what's in {}. \
                         The protection of folders that Windows has can do that, or a virus scanner. Allow this program \
                         there, then try again. Nothing was changed.",
                        place.shown()
                    )];
                }
                if self.offers.is_empty() && !self.needs_rights {
                    self.files.clear();
                }
                self.idle();
                if self.place.is_none() && !self.later.is_empty() && self.news.is_empty() {
                    self.news = vec!["First choose the folder with your game, above. Then this goes on.".to_owned()];
                }
                if self.can_install() {
                    "Read what it says, then press Install.".clone_into(&mut self.status);
                }
            }
        }
    }

    /// The large field: what was dropped, or what came of it.
    pub fn details(&self) -> String {
        if !self.offers.is_empty() {
            let all: Vec<_> = self.news.iter().cloned().chain(self.offers.iter().map(Offer::says)).collect();
            return all.join("\n\n———\n\n");
        }
        // A reason is longer than its column in the list.
        let waiting = self.mods.iter().filter_map(|one| Some((one, one.why.as_ref()?)));
        let waiting = waiting.map(|(one, why)| format!("\"{}\" waits: {why}", one.title));
        // What came of the last thing says the same already.
        let notes = if self.news.is_empty() { &self.notes[..] } else { &[] };
        self.news.iter().chain(notes).cloned().chain(waiting).collect::<Vec<_>>().join("\n\n")
    }
}

/// More rights, if somebody wants to give them.
#[derive(Debug, PartialEq, Eq)]
pub struct Rights {
    /// The question.
    pub says: String,
    /// For the program that's started with them.
    pub words: Vec<OsString>,
}

impl Offer {
    fn of(name: String, what: Result<What, Error>, copy: &Onlooker) -> Self {
        let (what, seen) = match what {
            Ok(What::Pack(pack)) => {
                let seen = copy.look(&pack).and_then(|mut notes| {
                    let room = copy.room(&pack).map_err(|why| why.to_string())?;
                    notes.insert(0, format!("It takes about {} more on your disk.", in_words(room)));
                    Ok(notes)
                });
                (What::Pack(pack), seen)
            }
            Ok(What::More(more)) if copy.place().is_own() => {
                (What::More(more), Err("This only goes into a copy that \"Zenith with friends\" made.".to_owned()))
            }
            Ok(what) => (what, Ok(Vec::new())),
            // A stranger gave it that name, also inside of a zip.
            Err(why) => (What::Other(on_one_line(&name)), Err(why.to_string())),
        };
        let (why_not, notes) = match seen {
            Ok(notes) => (None, notes),
            Err(why) => (Some(why), Vec::new()),
        };
        Self { what, why_not, notes }
    }

    fn is_like(&self, other: &Self) -> bool {
        match (&self.what, &other.what) {
            (What::Pack(one), What::Pack(two)) => {
                let (one, two) = (&one.list().about, &two.list().about);
                (&one.title, &one.author) == (&two.title, &two.author)
            }
            // Only the last one goes in.
            (What::More(_), What::More(_)) => true,
            (What::Other(one), What::Other(two)) => one == two,
            _ => false,
        }
    }

    /// First what we found, and then what the maker wrote, each under its own heading: nobody should take the one for the
    /// other.
    fn says(&self) -> String {
        let mut lines = Vec::new();
        let about = match &self.what {
            What::Pack(pack) => {
                let about = &pack.list().about;
                lines.push(format!("{}, version {}, by {}", about.title, about.version, about.author));
                Some(about)
            }
            What::More(more) => {
                lines.push(more.says());
                None
            }
            What::Other(name) => {
                lines.push(name.clone());
                None
            }
        };
        match &self.why_not {
            None => lines.push("It fits your game.".to_owned()),
            Some(why) => lines.push(format!("It can't go in: {}", with_a_capital(why))),
        }
        lines.extend(self.notes.iter().cloned());
        if let Some(about) = about {
            let mut own = Vec::new();
            own.extend((!about.about.is_empty()).then(|| about.about.clone()));
            own.extend(about.licence.iter().map(|licence| format!("You may: {licence}")));
            own.extend(about.credits.iter().map(|one| thanks(&one.what, &one.by, &one.licence)));
            if !own.is_empty() {
                lines.push("\nThe maker says (nobody has checked it):".to_owned());
                // Set in, so that nothing they write can look like a line of ours.
                lines.extend(own.iter().flat_map(|text| text.lines()).map(|line| format!("    {line}")));
            }
        }
        lines.join("\n")
    }
}

/// Whose work is in it. Whoever made the pack may have written it all into one line, and then the rest is empty.
fn thanks(what: &str, by: &str, licence: &str) -> String {
    let by = if by.trim().is_empty() { String::new() } else { format!(", by {by}") };
    let licence = if licence.trim().is_empty() { String::new() } else { format!(" ({licence})") };
    format!("Thanks to: {what}{by}{licence}")
}

/// Rounded up. Nobody needs it to the byte.
fn in_words(bytes: u64) -> String {
    match bytes.div_ceil(1_000_000) {
        0 | 1 => "1 MB".to_owned(),
        few @ ..1_000 => format!("{few} MB"),
        many => format!("{}.{} GB", many.div_ceil(100) / 10, many.div_ceil(100) % 10),
    }
}

fn with_a_capital(text: &str) -> String {
    let mut letters = text.chars();
    letters.next().map(|first| first.to_uppercase().chain(letters).collect()).unwrap_or_default()
}

/// Does what's asked for. It's always the last to say that it's [`Done`](Said::Done).
pub fn work(program: &Program, ask: Ask, stop: &AtomicBool, say: &mut dyn FnMut(Said)) {
    let news = match do_it(program, ask, stop, say) {
        Ok(news) => news,
        Err(why) => {
            if why.needs_rights() {
                say(Said::NeedsRights);
            }
            vec![with_a_capital(&why.to_string())]
        }
    };
    say(Said::Done(news));
}

fn do_it(program: &Program, ask: Ask, stop: &AtomicBool, say: &mut dyn FnMut(Said)) -> Result<Vec<String>, Error> {
    let mut tell = |now: Now| {
        let Now { what, done, all, is_decided } = now;
        say(Said::Now { what: what.to_owned(), done, all, is_decided });
        !stop.load(Ordering::Relaxed)
    };
    let (place, done) = match ask {
        Ask::Find(around) => {
            let games = around.games();
            let only = if let [one] = &games[..] { Some(one.clone()) } else { None };
            say(Said::Found(games));
            let Some(place) = only else { return Ok(Vec::new()) };
            (place, Ok(Vec::new()))
        }
        Ask::List(place) => (place, Ok(Vec::new())),
        Ask::Look(place, files) => {
            let offers = Onlooker::of(&place).map(|copy| look(program, &copy, files, &mut tell));
            let done = offers.map(|offers| {
                say(Said::Offers(offers));
                Vec::new()
            });
            (place, done)
        }
        Ask::Install(place, offers) => {
            let done = Installer::open(place.clone()).and_then(|mut copy| install(&mut copy, &offers, &mut tell));
            // Nobody has to drop it again only because something else was at work, or the game was running.
            let done = match done {
                Ok(done) => Ok(came(&done, "in", place.is_own())),
                Err(why) => {
                    say(Said::Offers(offers));
                    Err(why)
                }
            };
            (place, done)
        }
        Ask::TakeOut(place, sum) => {
            let done = Installer::open(place.clone()).and_then(|mut copy| copy.take_out(&sum, &mut tell));
            let done = done.map(|done| {
                let mut news = vec!["It's out again.".to_owned()];
                news.extend(done.notes);
                news
            });
            (place, done)
        }
        Ask::PutBack(place) => {
            let done = Installer::open(place.clone()).and_then(|mut copy| copy.put_back(&mut tell));
            let done = done.map(|done| came(&done, "in again", place.is_own()));
            (place, done)
        }
        Ask::Restore(place) => {
            let done = Installer::restore(&place, &mut tell).map(|done| is_back(&done));
            (place, done)
        }
    };
    // Also after something went wrong, because the list can be another one then.
    match there(&place) {
        Ok(there) => say(Said::Listed(there)),
        Err(why) if done.is_ok() => return Err(why),
        // One of the two is enough.
        Err(_) => {}
    }
    done
}

fn there(place: &Place) -> Result<There, Error> {
    if !place.is_own() {
        let copy = Installer::open(place.clone())?;
        let mods = copy.lowest().into_iter().chain(copy.packs()).cloned().collect();
        return Ok(There { mods, ..There::default() });
    }
    let looked = Installer::looked(place)?;
    Ok(There { mods: looked.packs, notes: looked.notes, can_restore: place.can_restore() })
}

fn look(program: &Program, copy: &Onlooker, files: Vec<PathBuf>, tell: &mut dyn FnMut(Now) -> bool) -> Vec<Offer> {
    let (mut offers, all) = (Vec::new(), files.len() as u64);
    for (number, file) in files.into_iter().enumerate() {
        let name = file.file_name().unwrap_or(file.as_os_str()).to_string_lossy().into_owned();
        if !tell(Now { what: &format!("Looking at {name}"), done: number as u64, all, is_decided: false }) {
            break;
        }
        match program.dropped(&file) {
            Ok(Dropped::Mods(found)) => {
                offers.extend(found.into_iter().map(|one| {
                    let what = one.pack.map(|pack| What::Pack(Box::new(pack)));
                    Offer::of(one.name, what, copy)
                }));
            }
            Ok(Dropped::More(more)) => offers.push(Offer::of(name, Ok(What::More(more)), copy)),
            Err(why) => offers.push(Offer::of(name, Err(why), copy)),
        }
    }
    offers
}

fn install(copy: &mut Installer, offers: &[Offer], tell: &mut dyn FnMut(Now) -> bool) -> Result<Done, Error> {
    let (mut packs, mut done) = (Vec::new(), Done::default());
    for offer in offers.iter().filter(|offer| offer.why_not.is_none()) {
        match &offer.what {
            What::Pack(pack) => packs.push(Borrow::<Pack>::borrow(pack)),
            What::More(more) => done = more.install(copy, tell)?,
            What::Other(_) => {}
        }
    }
    if !packs.is_empty() {
        let more = copy.install(&packs, tell)?;
        done.went_in.extend(more.went_in);
        done.refused.extend(more.refused);
        done.notes.extend(more.notes);
    }
    Ok(done)
}

/// Where the folder is written down between two starts. `local` is `%LOCALAPPDATA%`.
fn note(local: &Path) -> PathBuf {
    local.join("Zenith Installer").join("folder.txt")
}

pub fn last_place(local: &Path) -> Option<PathBuf> {
    let text = fs::read_to_string(note(local)).ok()?;
    Some(PathBuf::from(text.trim())).filter(|folder| folder.is_absolute())
}

/// If that doesn't work, it's asked for again the next time. Nobody has to know more.
pub fn remember(local: &Path, place: &Place) {
    let note = note(local);
    let _ = note.parent().map(fs::create_dir_all);
    let _ = fs::write(note, place.shown());
}

fn came(done: &Done, how: &str, is_own: bool) -> Vec<String> {
    let start = if is_own { "Start the game as always." } else { "Start the game with \"Play\", as always." };
    let mut news = Vec::new();
    match &done.went_in[..] {
        [] => {}
        [one] => news.push(format!("Done: \"{}\" is {how}. {start}", one.title)),
        many => news.push(format!("Done: {} mods are {how}. {start}", many.len())),
    }
    news.extend(done.refused.iter().map(|one| format!("\"{}\" didn't go in: {}", one.title, one.why)));
    news.extend(done.notes.iter().cloned());
    news
}

/// What came of bringing the original back.
fn is_back(done: &Restored) -> Vec<String> {
    let out = match done.out {
        0 => String::new(),
        1 => " The mod is out.".to_owned(),
        many => format!(" {many} mods are out."),
    };
    let mut news = Vec::new();
    if done.left.is_empty() {
        news.push(format!("Done: your original game is back.{out}"));
    } else {
        // An update can bring hundreds of files, all for the same reason.
        let mut reasons = BTreeMap::<&str, Vec<&str>>::new();
        for (name, why) in &done.left {
            reasons.entry(why).or_default().push(name);
        }
        let what = if done.left.len() == 1 { "One file was left as it is" } else { "Some files were left as they are" };
        news.push(format!("Not everything is the original again. {what}, and this says why.{out}"));
        news.extend(reasons.iter().map(|(why, names)| format!("{}\n{why}", names.join("\n"))));
    }
    news.extend(done.notes.iter().cloned());
    news
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_the_maker_wrote_is_said() {
        assert_eq!(thanks("The font Inter", "2016 Inter", "OFL"), "Thanks to: The font Inter, by 2016 Inter (OFL)");
        assert_eq!(thanks("Everybody who tried it", "", " "), "Thanks to: Everybody who tried it");
    }
}
