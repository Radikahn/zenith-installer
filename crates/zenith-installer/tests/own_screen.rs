//! What the window shows and does with somebody's own game.

mod a_copy;
#[path = "../../zenith-pack/tests/made_up/mod.rs"]
mod made_up;

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use a_copy::{a_copy, words};
use made_up::{Player, TEXTS, files_in, player};
use zenith_find::{Places, System};
use zenith_install::{Installer, MARK, Place};
use zenith_installer::PROGRAM;
use zenith_installer::line::Start;
use zenith_installer::screen::{Around, Ask, Screen, work};

fn does(screen: &mut Screen, ask: Option<Ask>) {
    let ask = ask.expect("it has nothing to do");
    work(&PROGRAM, ask, &AtomicBool::new(false), &mut |said| screen.hear(said));
    assert!(!screen.is_busy(), "it never said that it's over");
}

/// Something to drop, beside the game.
fn mods(game: &Player, titles: &[&str]) -> Vec<PathBuf> {
    let one = |(number, title): (usize, &&str)| {
        let path = game.path(&format!("{title}.zmod"));
        fs::write(&path, words(title, number as u32 + 1, "").file()).unwrap();
        path
    };
    titles.iter().enumerate().map(one).collect()
}

fn started(root: &Path) -> Screen {
    let mut screen = Screen::new(Some(Place::of_any(root).unwrap()));
    let ask = screen.start(Vec::new());
    does(&mut screen, ask);
    screen
}

fn all(root: &Path) -> Vec<(String, Vec<u8>)> {
    files_in(root).into_iter().map(|name| (name.clone(), fs::read(root.join(name)).unwrap())).collect()
}

fn write(path: &Path, bytes: &[u8]) {
    fs::remove_file(path).unwrap();
    fs::write(path, bytes).unwrap();
}

#[test]
fn mods_go_in_and_the_original_comes_back() {
    let game = player();
    let (root, files) = (game.root(), mods(&game, &["One", "Two", "Three"]));
    let before = all(&root);
    let mut screen = started(&root);
    assert!(screen.has_restore() && !screen.can_restore() && screen.before_restore().is_none());
    assert!(screen.before_install().is_none(), "there's nothing to put in");
    let ask = screen.drop_files(files[..2].to_vec());
    does(&mut screen, ask);
    assert!(screen.details().contains("It takes about 1 MB more on your disk."), "{}", screen.details());
    assert!(all(&root) == before, "whoever only looks writes nothing");

    let says = screen.before_install().unwrap();
    assert!(says.contains("changes your game itself") && says.contains("before you play online"), "{says}");
    screen.is_fine();
    assert_eq!(screen.before_install(), None);
    let ask = screen.install();
    does(&mut screen, ask);
    assert!(screen.details().contains("Done: 2 mods are in. Start the game as always."), "{}", screen.details());
    // Nobody holds it, so another window or the command line can go on.
    drop(Installer::open(Place::of_any(&root).unwrap()).unwrap());

    // The next one is only put in, also after a start.
    let mut screen = started(&root);
    assert_eq!(screen.mods.len(), 2);
    let ask = screen.drop_files(files[2..].to_vec());
    does(&mut screen, ask);
    assert_eq!(screen.before_install(), None);
    let ask = screen.install();
    does(&mut screen, ask);
    let ask = screen.take_out(0);
    does(&mut screen, ask);
    assert_eq!(screen.mods.len(), 2);

    assert!(screen.before_restore().unwrap().contains("takes 2 mods out"));
    let ask = screen.restore();
    does(&mut screen, ask);
    assert_eq!(screen.details(), "Done: your original game is back. 2 mods are out.");
    assert!(screen.mods.is_empty() && !screen.can_restore() && screen.restore().is_none());
    assert!(all(&root) == before);
}

#[test]
fn a_file_that_was_left_alone_is_named() {
    let game = player();
    let root = game.root();
    let mut screen = started(&root);
    let ask = screen.drop_files(mods(&game, &["One"]));
    does(&mut screen, ask);
    let ask = screen.install();
    does(&mut screen, ask);
    let original = fs::read(root.join("Zenith originals/before").join(TEXTS)).unwrap();
    write(&root.join(TEXTS), b"by hand");
    let mut screen = started(&root);
    assert!(screen.details().contains("Restore the original game first"), "{}", screen.details());
    let ask = screen.restore();
    does(&mut screen, ask);
    let says = screen.details();
    assert!(says.starts_with("Not everything is the original again. One file was left as it is"), "{says}");
    assert!(says.contains(&format!("{TEXTS}\nAn update of the game has changed it")), "{says}");
    assert_eq!(says.matches(TEXTS).count(), 1, "{says}");
    // It's still said after the next start, and once it's repaired, nothing is left.
    let mut screen = started(&root);
    assert!(screen.details().contains(TEXTS) && screen.can_restore());
    assert!(screen.before_restore().unwrap().contains("as far as that's possible"));
    write(&root.join(TEXTS), &original);
    let ask = screen.restore();
    does(&mut screen, ask);
    assert_eq!(screen.details(), "Done: your original game is back.");
    assert!(!root.join("Zenith originals").exists() && !root.join(MARK).exists());
}

#[test]
fn the_game_is_found_where_stores_put_it() {
    let (game, drive) = (player(), tempfile::tempdir().unwrap());
    let puts = |folder: &str| {
        let to = drive.path().join(folder);
        for name in files_in(&game.root()) {
            fs::create_dir_all(to.join(&name).parent().unwrap()).unwrap();
            fs::copy(game.root().join(&name), to.join(name)).unwrap();
        }
        to
    };
    let stores = || Some(Places::of(System::Windows, Path::new(""), &[drive.path().to_owned()]));
    let finds = |around: Around, files: Vec<PathBuf>| {
        let mut screen = Screen::new(None);
        let ask = screen.find(around, files);
        assert_eq!(screen.status, "Looking for your game…");
        does(&mut screen, ask);
        screen
    };
    let files = mods(&game, &["One"]);
    let mut screen = finds(Around { stores: stores(), ..Around::default() }, files.clone());
    assert!(screen.place().is_none() && screen.go_on().is_none());
    assert!(screen.details().contains("First choose the folder"), "{}", screen.details());

    // Files that were dropped on the program wait until it's found.
    let one = puts("Program Files/EA Games/A game");
    let mut screen = finds(Around { stores: stores(), ..Around::default() }, files);
    assert_eq!(screen.place(), Some(&Place::of_any(&one).unwrap()));
    let ask = screen.go_on();
    does(&mut screen, ask);
    assert!(screen.can_install() && screen.go_on().is_none());

    // Nobody picks one of two for them.
    let two = puts("Games/Another");
    let screen = finds(Around { stores: stores(), ..Around::default() }, Vec::new());
    assert!(screen.place().is_none() && screen.details().contains("more than one game"), "{}", screen.details());
    // But they've chosen once already.
    let screen = finds(Around { last: Some(two.clone()), stores: stores(), ..Around::default() }, Vec::new());
    assert_eq!(screen.place(), Some(&Place::of_any(&two).unwrap()));
    // And a copy that's there goes first, as always.
    let copy = a_copy();
    let around = Around { program: Some(copy.root().join("installer.exe")), stores: stores(), ..Around::default() };
    assert_eq!(finds(around, Vec::new()).place(), Some(&copy.place()));
}

#[cfg(unix)]
#[test]
fn it_goes_on_as_administrator() {
    use std::os::unix::fs::PermissionsExt;
    let game = player();
    let (root, files) = (game.root(), mods(&game, &["One"]));
    let may = |mode| fs::set_permissions(&root, fs::Permissions::from_mode(mode)).unwrap();
    may(0o555);
    let mut screen = started(&root);
    let ask = screen.drop_files(files.clone());
    does(&mut screen, ask);
    assert!(screen.can_install() && screen.asks_for_rights().is_none(), "nobody asks as long as it isn't needed");
    screen.is_fine();
    let ask = screen.install();
    does(&mut screen, ask);
    let rights = screen.asks_for_rights().unwrap();
    assert!(rights.says.contains("only lets an administrator") && rights.says.contains("come along"), "{rights:?}");
    // Once. Whoever says no can still press the button again.
    assert!(screen.asks_for_rights().is_none() && screen.can_install());

    // What the other program gets.
    let start = Start::read(&rights.words).unwrap();
    assert_eq!((start.into.as_ref(), &start.files), (Some(&root.canonicalize().unwrap()), &files));
    let mut other = Screen::new(None);
    other.is_admin = true;
    let ask = other.go_on_with(&start.into.unwrap(), start.files);
    does(&mut other, ask);
    assert!(other.can_install() && other.before_install().is_none());
    // Windows still says no. Then more rights are no help.
    let ask = other.install();
    does(&mut other, ask);
    assert!(other.asks_for_rights().is_none());
    assert!(other.details().contains("runs as administrator already"), "{}", other.details());
    // Files that are chosen come here one after the other too, and a zip among them. Nobody is told to drop any.
    let all = mods(&game, &["One", "Two", "Three", "Four"]);
    let zip = game.path("Four.zip");
    let mut packed = zip::ZipWriter::new(fs::File::create(&zip).unwrap());
    packed.start_file("Four.zmod", zip::write::SimpleFileOptions::default()).unwrap();
    packed.write_all(&fs::read(&all[3]).unwrap()).unwrap();
    packed.finish().unwrap();
    for files in [all[1..3].to_vec(), vec![zip]] {
        let ask = other.drop_files(files);
        does(&mut other, ask);
    }
    assert_eq!(other.install_says(), "Install 4 mods", "{}", other.details());
    may(0o755);
    let ask = other.install();
    does(&mut other, ask);
    assert_eq!(other.mods.len(), 4, "{}", other.details());
    let says =
        |screen: &Screen| [screen.status.as_str(), screen.files_say(), &screen.details()].join(" ").to_lowercase();
    assert!(!says(&other).contains("drop") && says(&other).contains("choose files…"), "{}", says(&other));
    assert!(says(&screen).contains("drop mods"), "{}", says(&screen));
}
