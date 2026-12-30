//! Everything the window does, without the window: what's dropped, what it says about that, and what the buttons do.

mod a_copy;
#[path = "../../zenith-pack/tests/made_up/mod.rs"]
mod made_up;

use std::fs;
use std::sync::atomic::AtomicBool;

use a_copy::{Folder, a_copy, words};
use made_up::files_in;
use zenith_install::{Installer, Place, State};
use zenith_installer::PROGRAM;
use zenith_installer::screen::{Ask, Said, Screen, last_place, remember, work};

/// Does it at once, as the other thread would.
fn does(screen: &mut Screen, ask: Option<Ask>) {
    let ask = ask.expect("it has nothing to do");
    assert!(screen.is_busy());
    work(&PROGRAM, ask, &AtomicBool::new(false), &mut |said| screen.hear(said));
    assert!(!screen.is_busy(), "it never said that it's over");
}

fn started(copy: &Folder) -> Screen {
    let mut screen = Screen::new(Some(copy.place()));
    let ask = screen.start(Vec::new());
    does(&mut screen, ask);
    screen
}

#[test]
fn a_mod_is_dropped_read_put_in_and_taken_out() {
    let copy = a_copy();
    let mut screen = started(&copy);
    assert!(screen.mods.is_empty() && !screen.can_install());
    let file = copy.drops("Words.zmod", &words("Words", 2, "What it does.\nIt fits your game."));
    let ask = screen.drop_files(vec![file]);
    does(&mut screen, ask);
    let says = screen.details();
    let (ours, theirs) = says.split_once("The maker says (nobody has checked it):").unwrap();
    assert!(ours.contains("Words, version ") && ours.contains("\nIt fits your game.\n"), "{says}");
    // Whatever they write, it doesn't look like a line of ours.
    assert!(theirs.trim_end().lines().skip(1).all(|line| line.starts_with("    ")), "{says}");
    assert!(theirs.contains("    What it does.\n    It fits your game."), "{says}");
    assert!(screen.mods.is_empty());
    assert_eq!(screen.install_says(), "Install");

    let ask = screen.install();
    does(&mut screen, ask);
    assert!(screen.details().contains("Done: \"Words\" is in."), "{}", screen.details());
    assert_eq!(Screen::line(&screen.mods[0])[3], "In the game");
    assert!(!screen.can_install());
    assert!(screen.install().is_none());

    assert!(screen.take_out(1).is_none());
    let ask = screen.take_out(0);
    does(&mut screen, ask);
    assert!(screen.details().contains("out again"));
    assert!(screen.mods.is_empty());
}

#[test]
fn several_at_once_and_some_that_do_not_fit() {
    let copy = a_copy();
    let mut screen = started(&copy);
    let mut files = vec![copy.drops("a.zmod", &words("One", 1, "")), copy.drops("b.zmod", &words("Two", 2, ""))];
    files.push(copy.root().join("a picture.png"));
    fs::write(&files[2], "no pack").unwrap();
    let ask = screen.drop_files(files.clone());
    does(&mut screen, ask);
    assert_eq!(screen.install_says(), "Install 2 mods");
    assert!(screen.details().contains("a picture.png\nIt can't go in: "), "{}", screen.details());
    let ask = screen.install();
    does(&mut screen, ask);
    assert!(screen.details().contains("Done: 2 mods are in."), "{}", screen.details());

    // Only something that nobody can read: there's nothing to press.
    let ask = screen.drop_files(files.split_off(2));
    does(&mut screen, ask);
    assert!(!screen.can_install());
}

#[test]
fn what_is_dropped_adds_up_until_it_is_cleared() {
    let copy = a_copy();
    let mut screen = started(&copy);
    let mut drops = |name: &str, bytes: &[u8]| {
        let file = copy.root().join(name);
        fs::write(&file, bytes).unwrap();
        let ask = screen.drop_files(vec![file]);
        does(&mut screen, ask);
        (screen.install_says(), screen.details())
    };
    assert_eq!(drops("a.zmod", words("One", 1, "").file()).0, "Install");
    assert_eq!(drops("b.zmod", words("Two", 2, "").file()).0, "Install 2 mods");
    // The same once more, under another name.
    let (says, details) = drops("c.zmod", words("One", 1, "").file());
    assert_eq!((&*says, details.matches("One, version").count()), ("Install 2 mods", 1));
    // Whoever named it could write a line of ours into it.
    let long = format!("x\u{202e}{}.zmod", "y".repeat(150));
    let details = drops(&long, b"no pack").1;
    let name = details.lines().find(|line| line.starts_with('x')).unwrap();
    assert!(name.chars().count() < 100 && !name.contains('\u{202e}'), "{name:?}");
    assert!(screen.can_clear());
    screen.clear();
    assert!(!screen.can_clear() && !screen.can_install() && screen.details().is_empty());
}

#[test]
fn files_wait_until_the_folder_is_chosen() {
    let copy = a_copy();
    let file = copy.drops("Words.zmod", &words("Words", 2, ""));
    let mut screen = Screen::new(None);
    assert!(screen.start(Vec::new()).is_none());
    assert!(screen.folder().contains("Not found"));
    assert!(screen.start(vec![file]).is_none());
    assert!(screen.details().contains("First choose"));
    let elsewhere = tempfile::tempdir().unwrap();
    assert!(screen.choose(elsewhere.path()).is_none());
    assert!(screen.details().contains("There's no game in"), "{}", screen.details());
    assert!(screen.place().is_none());
    // The one that they know from playing is fine too.
    let ask = screen.choose(&copy.root().join("Game"));
    does(&mut screen, ask);
    assert!(screen.can_install());
    assert_eq!(screen.folder(), copy.place().shown());
}

#[test]
fn what_failed_can_be_tried_again() {
    let copy = a_copy();
    let mut screen = started(&copy);
    let ask = screen.drop_files(vec![copy.drops("Words.zmod", &words("Words", 2, ""))]);
    does(&mut screen, ask);
    let somebody_else = Installer::open(copy.place()).unwrap();
    let ask = screen.install();
    does(&mut screen, ask);
    assert!(screen.mods.is_empty());
    assert!(screen.can_install(), "it has to be dropped again");
    let says = screen.details();
    assert!(!says.starts_with("Words") && says.contains("Words, version"), "{says}");
    drop(somebody_else);
    let ask = screen.install();
    does(&mut screen, ask);
    assert_eq!(screen.mods.len(), 1);
}

#[test]
fn what_waits_can_be_put_in_again() {
    let copy = a_copy();
    let mut open = Installer::open(copy.place()).unwrap();
    open.install(&[words("One", 1, ""), words("Two", 2, "")], &mut |_| true).unwrap();
    drop(open);
    let mut screen = started(&copy);
    assert!(!screen.can_put_back() && screen.put_back().is_none());
    // As "Zenith with friends" does before it makes the game anew.
    Installer::open(copy.place()).unwrap().make_way(&mut |_| true).unwrap();
    let mut screen = started(&copy);
    assert!(screen.can_put_back());
    assert!(screen.status.starts_with("2 mods aren't in the game now"), "{}", screen.status);
    assert_eq!(Screen::line(&screen.mods[0])[3], "Waiting");
    let ask = screen.put_back();
    does(&mut screen, ask);
    assert!(screen.mods.iter().all(|one| one.state == State::In));
    assert!(!screen.can_put_back());
}

#[test]
fn while_it_works_nothing_else_begins() {
    let copy = a_copy();
    let file = copy.drops("Words.zmod", &words("Words", 2, ""));
    let mut screen = started(&copy);
    let ask = screen.drop_files(vec![file.clone()]);
    does(&mut screen, ask);
    let ask = screen.install();
    assert!(ask.is_some());
    assert!(screen.drop_files(vec![file]).is_none());
    assert!(screen.choose(copy.root()).is_none());
    assert!(screen.install().is_none() && screen.put_back().is_none());
    let now = |is_decided| Said::Now { what: "Putting it in".into(), done: 1, all: 4, is_decided };
    screen.hear(now(true));
    assert_eq!((screen.bar, &*screen.status), (Some(250), "Putting it in"));
    // Too late for that.
    screen.stop();
    assert!(!screen.can_stop() && screen.status == "Putting it in");
    // And then the next one comes.
    screen.hear(now(false));
    assert!(screen.can_stop());
    screen.stop();
    assert_eq!(screen.status, "Stopping…");
    // Told to stop before anything was decided.
    work(&PROGRAM, ask.unwrap(), &AtomicBool::new(true), &mut |said| screen.hear(said));
    assert!(!screen.is_busy() && !screen.can_stop() && screen.mods.is_empty() && screen.can_install());
    assert!(screen.details().to_lowercase().contains("stopped"), "{}", screen.details());
}

#[test]
fn the_folder_is_remembered() {
    let (copy, local) = (a_copy(), tempfile::tempdir().unwrap());
    assert_eq!(last_place(local.path()), None);
    remember(local.path(), &copy.place());
    assert_eq!(files_in(local.path()), ["Zenith Installer/folder.txt"]);
    let last = last_place(local.path()).unwrap();
    assert_eq!(Place::found(None, None, Some(&last)), Some(copy.place()));
}
