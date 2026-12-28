//! What the window shows and what its buttons do, without any window: so all of it can be tried on every system.
//!
//! The work is done on another thread, by [`work`]. It gets an [`Ask`] and answers with one [`Said`] after the other.
//! The copy is only open while something is done to it. So "Zenith with friends" can call this program while its window
//! is there.

use std::borrow::Borrow;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use zenith_install::{Done, Error, Installer, Listed, Now, Pack, Place, State, on_one_line};

use crate::{Dropped, More, Program};

/// Something for the other thread to do.
#[derive(Debug)]
pub enum Ask {
    List(Place),
    /// Says what's in these files, and whether it fits.
    Look(Place, Vec<PathBuf>),
    Install(Place, Vec<Offer>),
    TakeOut(Place, String),
    PutBack(Place),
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
    Listed(Vec<Listed>),
    Offers(Vec<Offer>),
    /// It's over. What the player should know, first the most important.
    Done(Vec<String>),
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
    offers: Vec<Offer>,
    /// Files that came before anybody had said where the copy is.
    later: Vec<PathBuf>,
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
            None => "Not found yet. Choose the folder that \"Zenith with friends\" made.".to_owned(),
        }
    }

    fn idle(&mut self) {
        self.bar = None;
        self.status = match (&self.place, self.waiting()) {
            (None, _) => "First choose the folder with your copy of the game.".to_owned(),
            (_, 0) => "Drop a mod anywhere in this window.".to_owned(),
            (_, 1) => "One mod isn't in the game now. You can put it in again.".to_owned(),
            (_, many) => format!("{many} mods aren't in the game now. You can put them in again."),
        };
    }

    fn waiting(&self) -> usize {
        self.mods.iter().filter(|one| one.state == State::Waiting).count()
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

    pub fn start(&mut self, files: Vec<PathBuf>) -> Option<Ask> {
        if files.is_empty() { self.begin(Ask::List(self.place.clone()?)) } else { self.drop_files(files) }
    }

    fn begin(&mut self, ask: Ask) -> Option<Ask> {
        if self.is_busy() {
            return None;
        }
        self.bar = Some(0);
        self.is_decided = false;
        self.status = "One moment…".to_owned();
        Some(ask)
    }

    pub fn choose(&mut self, folder: &Path) -> Option<Ask> {
        if self.is_busy() {
            return None;
        }
        match Place::of(folder) {
            Ok(place) => {
                self.place = Some(place);
                self.mods.clear();
                self.offers.clear();
                self.news.clear();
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
            self.news =
                vec!["First choose the folder with your copy of the game, above. Then this goes on.".to_owned()];
            return None;
        };
        if files.is_empty() { None } else { self.begin(Ask::Look(place, files)) }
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
            Said::Listed(mods) => self.mods = mods,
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
                self.idle();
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
        self.news.iter().cloned().chain(waiting).collect::<Vec<_>>().join("\n\n")
    }
}

impl Offer {
    fn of(name: String, what: Result<What, Error>, copy: &Installer) -> Self {
        let (what, seen) = match what {
            Ok(What::Pack(pack)) => {
                let seen = copy.look(&pack);
                (What::Pack(pack), seen)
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

fn with_a_capital(text: &str) -> String {
    let mut letters = text.chars();
    letters.next().map(|first| first.to_uppercase().chain(letters).collect()).unwrap_or_default()
}

/// Does what's asked for. It's always the last to say that it's [`Done`](Said::Done).
pub fn work(program: &Program, ask: Ask, stop: &AtomicBool, say: &mut dyn FnMut(Said)) {
    let news = match do_it(program, ask, stop, say) {
        Ok(news) => news,
        Err(why) => vec![with_a_capital(&why.to_string())],
    };
    say(Said::Done(news));
}

fn do_it(program: &Program, ask: Ask, stop: &AtomicBool, say: &mut dyn FnMut(Said)) -> Result<Vec<String>, Error> {
    let (Ask::List(place)
    | Ask::Look(place, _)
    | Ask::Install(place, _)
    | Ask::TakeOut(place, _)
    | Ask::PutBack(place)) = &ask;
    let mut copy = match Installer::open(place.clone()) {
        Ok(copy) => copy,
        Err(why) => {
            // Nobody has to drop it again only because something else was at work.
            if let Ask::Install(_, offers) = ask {
                say(Said::Offers(offers));
            }
            return Err(why);
        }
    };
    let mut tell = |now: Now| {
        let Now { what, done, all, is_decided } = now;
        say(Said::Now { what: what.to_owned(), done, all, is_decided });
        !stop.load(Ordering::Relaxed)
    };
    let done = match ask {
        Ask::List(_) => Ok(Vec::new()),
        Ask::Look(_, files) => {
            let offers = look(program, &copy, files, &mut tell);
            say(Said::Offers(offers));
            Ok(Vec::new())
        }
        Ask::Install(_, offers) => match install(&mut copy, &offers, &mut tell) {
            Ok(done) => Ok(came(&done, "in")),
            // Nor because the game was running.
            Err(why) => {
                say(Said::Offers(offers));
                Err(why)
            }
        },
        Ask::TakeOut(_, sum) => copy.take_out(&sum, &mut tell).map(|done| {
            let mut news = vec!["It's out again.".to_owned()];
            news.extend(done.notes);
            news
        }),
        Ask::PutBack(_) => copy.put_back(&mut tell).map(|done| came(&done, "in again")),
    };
    // Also after something went wrong, because the list can be another one then.
    say(Said::Listed(copy.lowest().into_iter().chain(copy.packs()).cloned().collect()));
    done
}

fn look(program: &Program, copy: &Installer, files: Vec<PathBuf>, tell: &mut dyn FnMut(Now) -> bool) -> Vec<Offer> {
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

fn came(done: &Done, how: &str) -> Vec<String> {
    let mut news = Vec::new();
    match &done.went_in[..] {
        [] => {}
        [one] => news.push(format!("Done: \"{}\" is {how}. Start the game with \"Play\", as always.", one.title)),
        many => news.push(format!("Done: {} mods are {how}. Start the game with \"Play\", as always.", many.len())),
    }
    news.extend(done.refused.iter().map(|one| format!("\"{}\" didn't go in: {}", one.title, one.why)));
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
