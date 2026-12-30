//! Packs that go into somebody's own game, and the original that comes back.

use std::time::{Duration, SystemTime};

use zenith_find::ORIGINALS;
use zenith_install::{Onlooker, Restored};

use super::*;

/// What a store puts there and no pack may touch. The library is anybody's.
const OTHERS: [&str; 5] = ["Core/Activation.dll", "Core/data.BNDL.sig", "NFS13.par", "dinput8.dll", "winmm.dll"];

struct Own {
    folder: TempDir,
    before: Snapshot,
    /// Whether the installer counts what there is room for, as it will once that was seen in the game.
    counts: bool,
}

/// All that somebody could find changed: each file with its time, and each folder.
#[derive(PartialEq)]
struct Snapshot {
    files: BTreeMap<String, (Vec<u8>, SystemTime)>,
    folders: Vec<String>,
}

impl Snapshot {
    fn of(root: &Path) -> Self {
        let mut folders = Vec::new();
        let mut open = vec![root.to_owned()];
        while let Some(folder) = open.pop() {
            for entry in fs::read_dir(folder).unwrap().map(Result::unwrap).filter(|entry| entry.path().is_dir()) {
                folders.push(entry.path().strip_prefix(root).unwrap().to_str().unwrap().replace('\\', "/"));
                open.push(entry.path());
            }
        }
        folders.sort();
        let file = |name: String| {
            let path = root.join(&name);
            (name, (fs::read(&path).unwrap(), fs::metadata(&path).unwrap().modified().unwrap()))
        };
        Self { files: files_in(root).into_iter().map(file).collect(), folders }
    }

    fn differs<'a>(&'a self, other: &'a Self) -> Vec<&'a String> {
        let names = self.files.keys().chain(other.files.keys());
        let mut names: Vec<_> = names.filter(|name| self.files.get(*name) != other.files.get(*name)).collect();
        names.extend(self.folders.iter().filter(|name| !other.folders.contains(name)));
        names.extend(other.folders.iter().filter(|name| !self.folders.contains(name)));
        names
    }
}

fn own() -> Own {
    let folder = tempfile::tempdir().unwrap();
    let (made, root) = (player(), folder.path().join("Most Wanted"));
    let long_ago = SystemTime::UNIX_EPOCH + Duration::from_secs(1_350_000_000);
    let files = all_in(&made.root()).into_iter();
    let others = OTHERS.map(|name| (name.to_owned(), format!("{name} of the store").into_bytes()));
    for (at, (name, bytes)) in files.chain(others).enumerate() {
        fs::create_dir_all(root.join(&name).parent().unwrap()).unwrap();
        fs::write(root.join(&name), bytes).unwrap();
        let file = fs::File::options().write(true).open(root.join(&name)).unwrap();
        file.set_modified(long_ago + Duration::from_secs(at as u64)).unwrap();
    }
    let before = Snapshot::of(&root);
    Own { folder, before, counts: false }
}

impl Own {
    fn root(&self) -> PathBuf {
        self.folder.path().canonicalize().unwrap().join("Most Wanted")
    }
    fn ours(&self) -> PathBuf {
        self.root().join(ORIGINALS)
    }
    fn mark(&self) -> PathBuf {
        self.root().join(MARK)
    }
    fn marked(&self) -> Vec<String> {
        let mark: serde_json::Value = serde_json::from_slice(&fs::read(self.mark()).unwrap()).unwrap();
        mark["files"].as_object().unwrap().keys().cloned().collect()
    }
    fn place(&self) -> Place {
        let place = Place::of_any(&self.root()).unwrap();
        assert!(place.is_own());
        place
    }
    fn open(&self) -> Installer {
        let installer = Installer::open(self.place()).unwrap();
        if self.counts { installer.that_counts() } else { installer }
    }
    fn install(&self, packs: &[Pack]) -> Done {
        self.open().install(packs, &mut yes).unwrap()
    }
    fn restore(&self) -> Restored {
        Installer::restore(&self.place(), &mut yes).unwrap()
    }
    fn looked(&self) -> zenith_install::Looked {
        Installer::looked(&self.place()).unwrap()
    }
    fn now(&self) -> Snapshot {
        Snapshot::of(&self.root())
    }
    fn is_original(&self) {
        let now = self.now();
        assert!(now == self.before, "it isn't as it was: {:?}", now.differs(&self.before));
    }
    /// The files of the game, without what we need.
    fn game(&self) -> BTreeMap<String, Vec<u8>> {
        let mut all = all_in(&self.root());
        all.retain(|name, _| !name.starts_with(ORIGINALS));
        all
    }
    /// Every original file is there with the right content, and nothing else.
    fn is_the_same_game(&self) {
        let now = self.now();
        assert_eq!(now.folders, self.before.folders);
        let without_times =
            |all: &Snapshot| all.files.iter().map(|(name, file)| (name.clone(), file.0.clone())).collect::<Vec<_>>();
        assert!(without_times(&now) == without_times(&self.before), "{:?}", now.differs(&self.before));
    }
    /// A file of a car with so many things that are its own.
    fn a_car(&self, name: &str, count: usize) {
        let from = u64::from(name[..5].parse::<u32>().unwrap()) << 16;
        let all = bundle((from..from + count as u64).map(|id| picture(ResourceId(id), 1)));
        self.write(&format!("VEHICLES/VEH_{name}.BNDL"), &all.to_bytes().unwrap());
    }
    fn write(&self, name: &str, bytes: &[u8]) {
        let _ = fs::remove_file(self.root().join(name));
        fs::write(self.root().join(name), bytes).unwrap();
    }
    /// It writes what's missing or wrong anew, and leaves alone what it doesn't know.
    fn store_repairs(&self) {
        for (name, (bytes, _)) in &self.before.files {
            if fs::read(self.root().join(name)).ok().as_ref() != Some(bytes) {
                self.write(name, bytes);
            }
        }
    }
    fn an_update(&self) -> Vec<u8> {
        let mut new = Bundle::read_bytes(&self.before.files[TEXTS].0);
        new.remove(0, GERMAN);
        new.add(texts(GERMAN, 1, &[(1, "ein neuer Text"), (2, "und noch ein Text")])).unwrap();
        let new = new.to_bytes().unwrap();
        self.write(TEXTS, &new);
        new
    }
}

trait ReadBytes {
    fn read_bytes(bytes: &[u8]) -> Bundle;
}

impl ReadBytes for Bundle {
    fn read_bytes(bytes: &[u8]) -> Bundle {
        let folder = tempfile::tempdir().unwrap();
        fs::write(folder.path().join("a"), bytes).unwrap();
        Bundle::read(folder.path().join("a")).unwrap()
    }
}

fn names(all: &[&str]) -> Vec<String> {
    all.iter().map(|name| (*name).to_owned()).collect()
}

fn left(done: &Restored) -> Vec<&str> {
    done.left.iter().map(|(name, _)| name.as_str()).collect()
}

#[test]
fn packs_go_in_and_out_in_any_order_and_nothing_is_left() {
    let all = [words("Words", "1", 2, "ours"), shade("Shade", 9), font("Font"), title("Title", "Ours")];
    for links in [true, false] {
        let disk = || if links { Disk::default() } else { Disk::default().without_links() };
        for order in [[0, 1, 2, 3], [3, 2, 1, 0], [2, 0, 3, 1]] {
            let own = own();
            let open = || Installer::open_with(own.place(), disk()).unwrap();
            let done = open().install(&all, &mut yes).unwrap();
            assert_eq!((done.went_in.len(), done.refused.len(), done.notes.len()), (4, 0, 0), "{done:?}");
            assert_eq!(own.marked(), [NEW, ONE, TEXTS]);
            for name in OTHERS.iter().chain(&["NFS13.exe"]) {
                assert!(own.now().files[*name] == own.before.files[*name], "{name}");
            }
            // Only the originals of what changed are kept.
            assert_eq!(files_in(&own.ours().join("before")), [ONE, TEXTS]);
            assert!(fs::read_to_string(own.ours().join("READ ME.txt")).unwrap().contains("Don't delete this folder"));
            for out in order {
                open().take_out(&all[out].sum(), &mut yes).unwrap();
            }
            own.is_original();
        }
        let own = own();
        Installer::open_with(own.place(), disk()).unwrap().install(&all, &mut yes).unwrap();
        let done = Installer::restore_with(&own.place(), disk(), &mut yes).unwrap();
        let expected =
            Restored { out: 4, restored: names(&[ONE, TEXTS]), removed: names(&[NEW]), left: vec![], notes: vec![] };
        assert_eq!(done, expected);
        own.is_original();
        // Again, and there's nothing to do.
        assert_eq!(own.restore(), Restored::default());
        own.is_original();
    }
}

/// Everything goes wrong once: before each change to the disk it stops, and then somebody restores the original, or goes
/// on. Or our folder is deleted right then, and the store has to help.
fn stopped_anywhere(links: bool, has_mods: bool, work: impl Fn(&Own, Disk) -> Result<(), Error>) {
    let start = || {
        let own = own();
        if has_mods {
            own.install(&some());
        }
        own
    };
    let disk = |disk: Disk| if links { disk } else { disk.without_links() };
    let whole = start();
    let first = whole.game();
    work(&whole, disk(Disk::default())).unwrap();
    let last = whole.game();
    for changes in 0.. {
        let stop = || {
            let own = start();
            let done = work(&own, disk(Disk::that_stops_after(changes)));
            (own, done.is_ok())
        };
        // Whoever comes next goes on, and is stopped as well.
        let (own, is_done) = stop();
        let _ = Installer::open_with(own.place(), disk(Disk::that_stops_after(changes % 5)));
        drop(own.open());
        let now = own.game();
        assert!(now == first || now == last, "after {changes} changes it's neither the one nor the other");
        work(&own, disk(Disk::default())).unwrap();
        assert!(own.game() == last, "after {changes} changes it can't go on");
        own.restore();
        own.is_original();

        // Or they want the original back right away, and that's stopped too.
        let (own, _) = stop();
        let _ = Installer::restore_with(&own.place(), disk(Disk::that_stops_after(changes % 7)), &mut yes);
        assert_eq!(own.restore().left, [], "after {changes} changes");
        own.is_original();

        // Or they look into the game's folder and delete what they don't know.
        let (own, _) = stop();
        let _ = fs::remove_dir_all(own.ours());
        let _ = Installer::restore_with(&own.place(), disk(Disk::that_stops_after(changes % 3)), &mut yes);
        let (done, now) = (own.restore(), own.now());
        let is_wrong = |name: &&String| now.files.get(*name) != own.before.files.get(*name);
        let wrong: Vec<_> = own.before.files.keys().filter(is_wrong).map(String::as_str).collect();
        assert_eq!(left(&done), wrong, "after {changes} changes");
        assert_eq!(own.mark().exists(), !wrong.is_empty());
        assert!(!own.ours().exists() && !own.root().join(NEW).exists());
        own.store_repairs();
        assert_eq!(own.restore().left, []);
        own.is_the_same_game();

        // Or only the originals in it. What's still the original at that moment stays it, whoever goes on.
        let (own, _) = stop();
        let _ = fs::remove_dir_all(own.ours().join("before"));
        let there = own.now();
        let is_wrong = |name: &&String| there.files.get(*name) != own.before.files.get(*name);
        let wrong: Vec<_> = own.before.files.keys().filter(is_wrong).map(String::as_str).collect();
        let _ = Installer::open_with(own.place(), disk(Disk::that_stops_after(changes % 6)));
        drop(Installer::open(own.place()));
        assert_eq!(left(&own.restore()), wrong, "after {changes} changes, without the originals");
        own.store_repairs();
        assert_eq!(own.restore().left, []);
        own.is_the_same_game();

        // Or only the list. The mark knows as much, and what was about to go in doesn't.
        let (own, _) = stop();
        let _ = fs::remove_file(own.ours().join("record.json"));
        let _ = Installer::restore_with(&own.place(), disk(Disk::that_stops_after(changes % 9)), &mut yes);
        let done = own.restore();
        assert_eq!((done.left, done.notes), (vec![], vec![]), "after {changes} changes, without the list");
        own.is_original();
        let other = shade("Alone", 3);
        assert_eq!(own.install(std::slice::from_ref(&other)).went_in.len(), 1);
        assert_eq!(own.looked().packs.iter().map(|pack| &*pack.title).collect::<Vec<_>>(), ["Alone"]);
        assert_eq!(own.marked(), [ONE]);
        own.restore();
        own.is_original();
        if is_done {
            assert!(changes > 10, "{changes}");
            break;
        }
    }
}

fn put_in(packs: &[Pack]) -> impl Fn(&Own, Disk) -> Result<(), Error> {
    move |own, disk| Installer::open_with(own.place(), disk)?.install(packs, &mut yes).map(drop)
}

fn bring_back(own: &Own, disk: Disk) -> Result<(), Error> {
    Installer::restore_with(&own.place(), disk, &mut yes).map(drop)
}

#[test]
fn stopped_while_the_first_ones_go_in() {
    stopped_anywhere(true, false, put_in(&some()));
}

#[test]
fn stopped_while_they_go_in_on_a_disk_without_second_names() {
    stopped_anywhere(false, false, put_in(&some()));
}

#[test]
fn stopped_while_more_go_in() {
    stopped_anywhere(true, true, put_in(&[words("More", "1", 1, "more"), shade("Shade", 9)]));
}

#[test]
fn stopped_while_one_goes_out_of_ones_own_game() {
    let sum = some()[2].sum();
    stopped_anywhere(true, true, |own, disk| {
        let mut game = Installer::open_with(own.place(), disk)?;
        if game.packs().iter().all(|pack| pack.sum != sum) {
            return Ok(());
        }
        game.take_out(&sum, &mut yes).map(drop)
    });
}

#[test]
fn stopped_while_the_original_comes_back() {
    stopped_anywhere(true, true, bring_back);
}

#[test]
fn stopped_while_it_comes_back_on_a_disk_without_second_names() {
    stopped_anywhere(false, true, bring_back);
}

/// Everything is the original again but for our new files, which no store knows.
#[test]
fn a_store_that_repairs_the_game() {
    for mark in [true, false] {
        let own = own();
        own.install(&some());
        own.store_repairs();
        if !mark {
            fs::remove_file(own.mark()).unwrap();
        }
        // Whoever only looks hears of it, and it's still so afterwards.
        let before = own.now();
        for _ in 0..2 {
            let looked = own.looked();
            assert!(looked.packs.len() == 3 && looked.packs.iter().all(|pack| pack.state == State::Waiting));
            assert!(looked.packs[0].why.as_ref().unwrap().contains("Put it in again"));
        }
        assert!(own.now() == before);
        let done = own.open().put_back(&mut yes).unwrap();
        assert_eq!((done.went_in.len(), done.refused.len()), (3, 0));
        assert_eq!(own.marked(), [NEW, ONE, TEXTS]);
        own.store_repairs();
        let done = own.restore();
        assert_eq!((done.restored, done.removed, done.left), (vec![], names(&[NEW]), vec![]));
        own.is_the_same_game();
    }
}

/// An update brings one file. Nobody can tell that from a change by hand.
#[test]
fn a_file_that_somebody_else_changed() {
    let own = own();
    own.install(&some());
    let theirs = own.an_update();
    let before = own.now();
    for error in
        [own.open_error(), Installer::open(own.place()).and_then(|mut copy| copy.make_way(&mut yes)).unwrap_err()]
    {
        assert!(error.is_changed() && error.to_string().contains(TEXTS), "{error}");
        assert!(!error.to_string().contains("friends"), "{error}");
    }
    let looked = own.looked();
    assert!(looked.notes[0].contains(TEXTS), "{:?}", looked.notes);
    assert!(own.now() == before, "nothing has changed by that");

    let done = own.restore();
    assert_eq!((done.out, done.restored.clone(), done.removed.clone()), (3, names(&[ONE]), names(&[NEW])));
    assert_eq!(left(&done), [TEXTS]);
    assert!(done.left[0].1.contains("An update of the game"));
    // Our folder has the other original, and says what somebody can do. The mark is gone with the last file of ours.
    assert!(!own.mark().exists());
    assert_eq!(files_in(&own.ours()), ["READ ME.txt", &format!("before/{TEXTS}"), "lock", "record.json"]);
    let read_me = fs::read_to_string(own.ours().join("READ ME.txt")).unwrap();
    assert!(read_me.contains(TEXTS) && read_me.contains("takes the files as they are now for the original ones"));
    assert_eq!(own.restore().left, done.left, "it stays so");

    // No pack may change it now, because the other original would be lost. All others go in, and out again.
    let done = own.install(&[words("Words", "1", 2, "ours"), shade("Shade", 9)]);
    assert_eq!((done.went_in.len(), done.refused.len()), (1, 1));
    assert!(done.refused[0].why.contains(TEXTS) && done.refused[0].why.contains("READ ME.txt"), "{done:?}");
    let why = own.open().look(&words("Words", "1", 2, "ours")).unwrap_err();
    assert_eq!(why, done.refused[0].why);
    let read_me = fs::read_to_string(own.ours().join("READ ME.txt")).unwrap();
    assert!(read_me.contains("take all mods out, and then delete this folder"));
    assert_eq!(own.marked(), [ONE]);
    let done = own.restore();
    assert_eq!((done.out, done.restored.clone(), left(&done)), (1, names(&[ONE]), vec![TEXTS]));

    // They delete our folder, as it says. From now on the update's file is the original one.
    fs::remove_dir_all(own.ours()).unwrap();
    assert_eq!(own.install(&[words("Words", "1", 2, "ours")]).refused, []);
    assert_ne!(fs::read(own.root().join(TEXTS)).unwrap(), theirs);
    assert_eq!(own.restore().restored, [TEXTS]);
    assert_eq!(fs::read(own.root().join(TEXTS)).unwrap(), theirs);
    assert!(!own.ours().exists() && !own.mark().exists());
}

impl Own {
    fn open_error(&self) -> Error {
        Installer::open(self.place()).err().unwrap()
    }
}

/// Our mods aren't why a pack doesn't fit: it's held against the originals. Whoever takes them out would gain nothing.
#[test]
fn a_file_that_was_changed_before_the_first_mod() {
    let own = own();
    own.write(ONE, &own.before.files[TEXTS].0);
    let done = own.install(&[words("Words", "1", 2, "ours")]);
    assert_eq!((done.went_in.len(), own.mark().exists()), (1, true));
    let why = own.install(&[shade("Shade", 9)]).refused.remove(0).why;
    assert!(why.contains(ONE) && why.contains("another mod has changed it") && !why.contains("Take them out"), "{why}");
}

/// It wasn't an update, and the store brings the original back.
#[test]
fn a_file_that_was_left_alone_and_is_repaired() {
    let own = own();
    own.install(&some());
    own.write(TEXTS, b"by hand");
    assert_eq!(left(&own.restore()), [TEXTS]);
    assert_eq!(fs::read(own.root().join(TEXTS)).unwrap(), b"by hand");
    own.store_repairs();
    assert_eq!(own.looked().notes, Vec::<String>::new());
    assert_eq!(own.install(&some()).refused, []);
    assert_eq!(own.restore().left, []);
    own.is_the_same_game();

    // One of ours that somebody changed isn't the store's to repair. Once it's gone, all is well.
    own.install(&some());
    own.write(NEW, b"by hand");
    let done = own.restore();
    assert_eq!((left(&done), done.restored.len()), (vec![NEW], 2));
    let read_me = fs::read_to_string(own.ours().join("READ ME.txt")).unwrap();
    assert!(done.left[0].1.contains("you can delete it") && read_me.contains(&done.left[0].1), "{done:?}");
    fs::remove_dir_all(own.root().join("UI/FONTS")).unwrap();
    assert_eq!(own.restore(), Restored::default());
    own.is_the_same_game();
}

#[test]
fn an_original_that_is_damaged_never_goes_back() {
    for is_gone in [true, false] {
        let own = own();
        own.install(&some());
        let kept = own.ours().join("before").join(TEXTS);
        let time = fs::metadata(&kept).unwrap().modified().unwrap();
        let mut bytes = fs::read(&kept).unwrap();
        fs::remove_file(&kept).unwrap();
        if !is_gone {
            // Size and time don't show it.
            *bytes.last_mut().unwrap() ^= 1;
            fs::write(&kept, bytes).unwrap();
            fs::File::options().write(true).open(&kept).unwrap().set_modified(time).unwrap();
        }
        let ours = fs::read(own.root().join(TEXTS)).unwrap();
        let mut taken = false;
        if let Ok(mut copy) = Installer::open(own.place()) {
            taken = true;
            assert!(copy.take_out(&some()[0].sum(), &mut yes).unwrap_err().is_changed());
        }
        assert_eq!(taken, !is_gone);
        let done = own.restore();
        assert_eq!((left(&done), fs::read(own.root().join(TEXTS)).unwrap() == ours), (vec![TEXTS], true));
        assert!(done.left[0].1.contains("damaged or gone"), "{done:?}");
        assert!(!own.root().join(NEW).exists());
        // What a mod made never counts as the original.
        assert_eq!(own.install(&[words("Other", "1", 1, "other")]).refused.len(), 1);
        own.store_repairs();
        assert_eq!(own.install(&some()).refused, []);
        assert_eq!(own.restore().left, []);
        own.is_the_same_game();
    }
}

#[test]
fn our_folder_was_deleted() {
    let own = own();
    own.install(&some());
    fs::remove_dir_all(own.ours()).unwrap();
    let before = own.now();
    assert!(own.looked().notes[0].contains("is gone from the game's folder"));
    let error = own.open_error();
    assert!(error.is_changed() && error.to_string().contains("Let the store repair the game"), "{error}");
    let changed = [ONE, TEXTS].map(|name| own.now().files[name] == before.files[name]);
    assert_eq!(changed, [true, true]);
    assert!(!own.ours().exists() && own.mark().exists());
    // What the game never had goes, even without the list.
    assert!(!own.root().join("UI/FONTS").exists());
    let done = own.restore();
    assert_eq!((left(&done), own.marked()), (vec![ONE, TEXTS], names(&[ONE, TEXTS])));

    // Only one of them is repaired, and the other one has a change by hand.
    own.write(ONE, &own.before.files[ONE].0);
    own.write(TEXTS, b"by hand");
    let done = own.restore();
    assert!(left(&done) == [TEXTS] && done.left[0].1.contains(MARK), "{done:?}");
    assert_eq!(own.marked(), [TEXTS]);
    assert!(own.open_error().is_changed());

    // Then a pack goes in right away.
    own.store_repairs();
    assert_eq!(own.install(&some()).went_in.len(), 3);
    let done = own.restore();
    assert_eq!((done.out, done.left.len()), (3, 0));
    own.is_the_same_game();
}

/// Only the list is gone. The mark knows the originals too.
#[test]
fn the_list_was_deleted() {
    let own = own();
    own.install(&some());
    fs::remove_file(own.ours().join("record.json")).unwrap();
    let done = own.restore();
    assert_eq!((done.restored.len(), done.removed.len(), done.left.len()), (2, 1, 0));
    own.is_original();

    // Without the originals too, nothing in our folder is of any use. And no store repairs a file that it doesn't know.
    own.install(&some());
    fs::remove_file(own.ours().join("record.json")).unwrap();
    fs::remove_dir_all(own.ours().join("before")).unwrap();
    own.write(NEW, b"by hand");
    let done = own.restore();
    assert_eq!((left(&done), own.ours().exists()), (vec![NEW, ONE, TEXTS], false));
    assert!(done.left[0].1.contains("you can delete it"), "{done:?}");
    own.store_repairs();
    assert_eq!(left(&own.restore()), [NEW]);
    fs::remove_file(own.root().join(NEW)).unwrap();
    assert_eq!(own.restore().left, []);
    own.is_the_same_game();
}

/// For those who only ask whether this is the unchanged game.
#[test]
fn whether_something_of_ours_is_in_it() {
    let own = own();
    let has_ours = || zenith_find::has_added_mods(&own.root());
    assert!(!has_ours());
    own.install(&some());
    assert!(has_ours());
    // Either of the two is enough.
    let mark = fs::read(own.mark()).unwrap();
    fs::remove_file(own.mark()).unwrap();
    assert!(has_ours());
    fs::write(own.mark(), mark).unwrap();
    own.write(TEXTS, b"by hand");
    assert_eq!(left(&own.restore()), [TEXTS]);
    assert!(has_ours() && !own.mark().exists());
    own.store_repairs();
    own.restore();
    assert!(!has_ours());
}

/// A window shows what fits for hours, and nothing of ours lies in the game because of that.
#[test]
fn who_only_looks_leaves_nothing() {
    let own = own();
    let looks = || Onlooker::of(&own.place());
    let pack = &some()[0];
    let here = looks().unwrap();
    assert_eq!(here.look(pack), Ok(vec![]));
    let size = |name: &str| fs::metadata(own.root().join(name)).unwrap().len();
    assert_eq!(here.room(pack).unwrap(), size(TEXTS) + 2 * pack.file().len() as u64);
    own.is_original();
    own.install(&some());
    let there = own.now();
    // What's changed already is there twice already.
    assert_eq!(looks().unwrap().room(pack).unwrap(), 2 * pack.file().len() as u64);
    assert!(own.now() == there);
    // The store has repaired the game, and only whoever changes something writes that down.
    own.store_repairs();
    let there = own.now();
    assert_eq!(looks().unwrap().look(pack), Ok(vec![]));
    assert!(own.now() == there);
    own.restore();

    // Nobody can say what fits a game that's half changed.
    let disk = Disk::that_stops_after(33);
    assert!(Installer::open_with(own.place(), disk).unwrap().install(&some(), &mut yes).is_err());
    assert!(own.ours().join("going.json").exists() && own.looked().is_halfway);
    drop(looks().unwrap());
    assert!(!own.looked().is_halfway);
    own.restore();
    own.is_the_same_game();
}

/// Nobody may write there: a game below "Program Files", for example.
#[cfg(unix)]
#[test]
fn a_folder_where_nobody_may_write() {
    use std::os::unix::fs::PermissionsExt;
    let own = own();
    let may = |mode| fs::set_permissions(own.root(), fs::Permissions::from_mode(mode)).unwrap();
    may(0o555);
    assert_eq!(own.looked(), zenith_install::Looked::default());
    let error = own.open_error();
    assert!(error.needs_rights() && error.to_string().contains("administrator"), "{error}");
    own.is_original();
    may(0o755);
    own.install(&some());
    let before = own.now();
    may(0o555);
    let ours = |mode| fs::set_permissions(own.ours(), fs::Permissions::from_mode(mode)).unwrap();
    ours(0o555);
    let looked = own.looked();
    assert!(looked.packs.len() == 3 && looked.notes.is_empty() && !looked.is_halfway);
    ours(0o755);
    may(0o755);
    assert!(own.now() == before);
}

#[test]
fn looking_says_when_a_change_is_under_way() {
    let own = own();
    assert_eq!(own.looked(), zenith_install::Looked::default());
    own.is_original();
    let copy = own.open();
    assert!(own.looked().is_halfway);
    assert!(Installer::open(own.place()).err().unwrap().to_string().contains("work on this game already"));
    drop(copy);
    own.is_original();

    for changes in 0.. {
        let _ = Installer::open_with(own.place(), Disk::that_stops_after(changes))
            .and_then(|mut copy| copy.install(&some(), &mut yes));
        if own.ours().join("going.json").exists() {
            break;
        }
    }
    let before = own.now();
    let looked = own.looked();
    assert!(looked.is_halfway && looked.notes[0].contains("stopped halfway"));
    assert!(own.now() == before);
}

/// Some tools keep a file's time, and some disks know it only to two seconds.
#[test]
fn a_file_of_the_same_size_and_time_that_is_not_the_same() {
    // Stopped just when it's decided, so nothing of the game is changed yet.
    let is_stopped = |own: &Own| own.ours().join("going.json").exists();
    let own = (0..).find_map(|changes| {
        let own = own();
        let _ = Installer::open_with(own.place(), Disk::that_stops_after(changes))
            .and_then(|mut copy| copy.install(&some(), &mut yes));
        is_stopped(&own).then_some(own)
    });
    let own = own.unwrap();
    let (theirs, time) = own.before.files[TEXTS].clone();
    assert!(own.now().files[TEXTS] == own.before.files[TEXTS]);
    let theirs: Vec<_> = theirs.iter().map(|byte| !byte).collect();
    own.write(TEXTS, &theirs);
    fs::File::options().write(true).open(own.root().join(TEXTS)).unwrap().set_modified(time).unwrap();
    let _ = Installer::open(own.place());
    let _ = own.restore();
    assert!(own.now().files[TEXTS] == (theirs, time), "it isn't ours to write over");
}

/// A program that starts has all our open files too for a moment, and with them our lock.
#[cfg(unix)]
#[test]
fn nobody_is_at_work_once_we_are_done() {
    use std::sync::atomic::{AtomicBool, Ordering};
    let own = own();
    own.install(&some());
    let is_over = AtomicBool::new(false);
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                while !is_over.load(Ordering::Relaxed) {
                    std::process::Command::new("true").output().unwrap();
                }
            });
        }
        let looks = (0..300).map(|_| {
            drop(own.open());
            own.looked().notes
        });
        let wrong: Vec<_> = looks.filter(|notes| !notes.is_empty()).collect();
        is_over.store(true, Ordering::Relaxed);
        assert!(wrong.is_empty(), "{} of 300: {:?}", wrong.len(), wrong[0]);
    });
}

/// It needs Zenith's library, and a file with that name can be anybody's here. That there's room for a little of it is
/// counted, but not switched on.
#[test]
fn a_car_gets_nothing_new() {
    let own = own();
    let car = pictures("Car", 0x2000, 1);
    let why = own.open().look(&car).unwrap_err();
    assert_eq!(why, "It adds something to cars, and the game itself has no room for that.");
    assert_eq!(own.install(&[car]).refused[0].why, why);
    own.is_original();
}

/// A game with eleven more cars, each with so many things in the small file. The other car has that many in its large one.
fn with_large_cars(small: usize, large: usize) -> Own {
    let mut own = own();
    for car in 1..=11 {
        own.a_car(&format!("{}_LO", 80_000 + car), small);
    }
    own.a_car("80020_HI", large);
    own.before = own.now();
    own.counts = true;
    own
}

/// The game has 2,500 places by itself, and 100 of them stay free.
#[test]
fn a_car_gets_what_there_is_room_for() {
    let own = with_large_cars(210, 1);
    let left = 2_400 - 11 * 210 - player().bundle(FREE_CAR).iter().count();
    let too_much = "It adds more to car 60001 than the game has room for.";
    assert_eq!(own.open().look(&pictures("Alone", 0x2000, left + 1)), Err(too_much.to_owned()));
    let one = pictures("One", 0x2000, 40);
    let done = own.install(&[one.clone(), pictures("Other", 0x3000, left - 40)]);
    assert!(done.refused.is_empty(), "{done:?}");
    // Each fits alone, and those that are in stay in.
    let more = pictures("More", 0x4000, 1);
    let together = "Together with \"One\" and \"Other\" it adds more to car 60001 than the game has room for. Take out \
                    one of the others first.";
    assert_eq!(own.open().look(&more), Err(together.to_owned()));
    let done = own.install(&[more.clone(), shade("Shade", 9)]);
    assert_eq!((&*done.refused[0].why, done.refused.len(), done.went_in.len()), (together, 1, 1));
    // The most for one car is no other than in a copy.
    let why = own.open().look(&pictures("Many", 0x5000, 101)).unwrap_err();
    assert_eq!(why, too_much);
    own.open().take_out(&one.sum(), &mut yes).unwrap();
    assert!(own.install(&[more]).refused.is_empty());
    own.restore();
    own.is_original();
}

/// As in 1.5.0.0. What the game bears with its own cars isn't too much, but nothing may go beyond it.
#[test]
fn a_small_car_has_room_where_the_large_ones_have_none() {
    let places = player().bundle(FREE_CAR).iter().count();
    let own = with_large_cars(220, places + 30);
    assert!(own.open().look(&pictures("One", 0x2000, 31)).is_err());
    assert!(own.install(&[pictures("One", 0x2000, 30)]).refused.is_empty());
    assert!(own.open().look(&pictures("Other", 0x3000, 1)).is_err());
}

/// The game loads what's there, whoever put it there.
#[test]
fn what_others_have_added_counts_too() {
    let own = with_large_cars(200, 1);
    let one = pictures("One", 0x2000, 1);
    own.open().look(&one).unwrap();
    own.a_car("80001_LO", 500);
    assert!(own.open().look(&one).is_err());
    let own = with_large_cars(200, 1);
    assert!(own.install(&[one]).refused.is_empty());
    own.a_car("80001_LO", 500);
    assert!(own.open().look(&pictures("Other", 0x3000, 1)).is_err());
}

/// How cars drive is the same for everybody who plays together, and this is the game that goes online.
#[test]
fn what_everybody_needs_the_same_stays_out() {
    use zenith_formats::Resource;
    use zenith_formats::genesys::{Field, Native, OBJECT, Type, Types};
    let (own, player) = (own(), player());
    let (int, info, object) = (ResourceId(0x0100_0000_0000_0001), ResourceId(0x0100_0000_0000_0099), ResourceId(0x950));
    let base = Type::new(OBJECT, Native::Object, 12, 2).named("Genesys.Object");
    let own_type = Type::new(info, Native::Object, 16, 2).based_on(&base).named("Genesys.Gen.VehicleInfo");
    let own_type = own_type.with_fields(vec![Field::new("Mass", int, 12, 4)]);
    let types = [Type::new(int, Native::Integer, 4, 2), base, own_type];
    let mut car = player.bundle(FREE_CAR);
    for one in &types {
        car.add(one.to_resource()).unwrap();
    }
    let types: Types = types.into_iter().collect();
    let mut resource = Resource::new(object, Kind::GENESYS_OBJECT, "");
    types.write(&types.empty(info).unwrap(), &mut resource).unwrap();
    car.add(resource).unwrap();
    player.put(FREE_CAR, &car);
    fs::copy(player.root().join(FREE_CAR), own.root().join(FREE_CAR)).unwrap();
    let steps = vec![Step::Set { at: "Mass".parse().unwrap(), to: json!(5) }];
    let originals = vec![player.original(FREE_CAR, object)];
    let pack = read(one(&player, FREE_CAR, object, originals, Made::Fields { of: 0, steps }), &[]);
    let why = own.open().look(&pack).unwrap_err();
    assert!(why.contains("how cars drive") && why.contains("go online with"), "{why}");
    assert!(!why.contains("copy") && !why.contains("host"), "{why}");
}

#[cfg(unix)]
#[test]
fn nothing_goes_while_somebody_plays() {
    let own = own();
    own.install(&some());
    let before = own.now();
    let playing = fs::File::open(own.root().join("NFS13.exe")).unwrap();
    for error in [
        Installer::restore(&own.place(), &mut yes).unwrap_err(),
        own.open().install(&[shade("Shade", 9)], &mut yes).unwrap_err(),
    ] {
        assert!(error.to_string().contains("The game is running"), "{error}");
    }
    drop(playing);
    // The pack that was about to go in is taken away at the next start.
    drop(own.open());
    assert_eq!(own.now().differs(&before), Vec::<&String>::new());
    // Somebody can also change their mind while it only looks.
    let error = Installer::restore(&own.place(), &mut |now| now.is_decided).unwrap_err();
    assert_eq!(error.to_string(), "Stopped. Nothing was changed.");
    assert_eq!(own.now().differs(&before), Vec::<&String>::new());
    own.restore();
    own.is_original();
}

#[test]
fn a_file_marked_as_read_only() {
    let own = own();
    own.install(&some());
    let set = |is: bool| {
        let mut about = fs::metadata(own.root().join(TEXTS)).unwrap().permissions();
        about.set_readonly(is);
        fs::set_permissions(own.root().join(TEXTS), about).unwrap();
    };
    set(true);
    let before = own.now();
    let minds = || Disk::default().that_minds_marks();
    let error = Installer::restore_with(&own.place(), minds(), &mut yes).unwrap_err().to_string();
    assert!(error.contains("read-only") && error.contains("the folder of your game"), "{error}");
    assert_eq!(own.now().differs(&before), Vec::<&String>::new());
    set(false);
    assert_eq!(Installer::restore_with(&own.place(), minds(), &mut yes).unwrap().left, []);
    own.is_original();
}

/// The game can write in its folder, and so can others. No list makes us touch its program, or anything outside.
#[test]
fn lists_with_other_names_are_refused() {
    let own = own();
    own.install(&some());
    let [list, mark] = [own.ours().join("record.json"), own.mark()];
    let names = ["NFS13.exe", "Core/Activation.dll", "../outside.BNDL", "zenith ORIGINALS/before/A.BNDL", "/A.BNDL"];
    for (path, is_mark) in [(&list, false), (&mark, true)] {
        let text = fs::read(path).unwrap();
        let away = own.folder.path().join("away");
        if is_mark {
            fs::rename(own.ours(), &away).unwrap();
        }
        for name in names {
            let mut other: serde_json::Value = serde_json::from_slice(&text).unwrap();
            let file = other["files"][NEW].clone();
            other["files"][name] = file;
            fs::write(path, other.to_string()).unwrap();
            let before = own.now();
            for error in [own.open_error(), Installer::restore(&own.place(), &mut yes).unwrap_err()] {
                assert!(error.to_string().contains("can't be read"), "{name}: {error}");
            }
            let mut now = own.now();
            now.folders.retain(|name| name != ORIGINALS || before.folders.contains(name));
            now.files.remove(&format!("{ORIGINALS}/lock"));
            assert!(now.files.keys().all(|name| before.files.get(name) == now.files.get(name)));
            assert_eq!(now.folders, before.folders);
        }
        fs::write(path, text).unwrap();
        if is_mark {
            let _ = fs::remove_dir_all(own.ours());
            fs::rename(&away, own.ours()).unwrap();
        }
    }
    own.restore();
    own.is_original();
}

/// What we keep isn't a part of the game, however Windows spells our folder.
#[test]
fn the_originals_are_not_read_as_the_game() {
    let own = own();
    for name in ["zenith originals/VEHICLES", "ZENITH ORIGINALS/before"] {
        fs::create_dir_all(own.root().join(name)).unwrap();
        fs::write(own.root().join(name).join("BROKEN.BNDL"), "no bundle").unwrap();
    }
    let done = own.install(&some());
    assert_eq!((done.went_in.len(), done.refused.len()), (3, 0), "{done:?}");
    // A folder of the game itself isn't ours, whatever it's called.
    assert_eq!(own.install(&[shade("Shade", 9)]).refused, []);
}

#[test]
fn which_kind_of_place_it_is() {
    let own = own();
    assert!(Place::of(&own.root()).is_err(), "whoever only knows copies takes nothing else");
    // Zenith built this one, and nobody has the original here.
    fs::create_dir(own.root().join(".mw12")).unwrap();
    fs::write(own.root().join(".mw12/record.json"), "{}").unwrap();
    let error = Place::of_any(&own.root()).unwrap_err().to_string();
    assert!(error.contains("aren't the original ones"), "{error}");
    assert!(Place::of_any(own.folder.path()).unwrap_err().to_string().contains("There's no game in"));

    let friend = friend();
    for chosen in [friend.root(), friend.root().join("Game"), friend.root().join("Base")] {
        let place = Place::of_any(&chosen).unwrap();
        assert_eq!((place.is_own(), place.root()), (false, friend.root().as_path()));
    }
    let error = Installer::restore(&friend.place(), &mut yes).unwrap_err().to_string();
    assert!(error.contains("Zenith with friends"), "{error}");
    // A game right in the copy's folder doesn't make it somebody's own.
    fs::copy(friend.game().join("NFS13.exe"), friend.root().join("NFS13.exe")).unwrap();
    assert!(!Place::of_any(&friend.root()).unwrap().is_own());
    // While it's made anew, `Game` can be missing. Nothing goes into the unchanged one.
    fs::rename(friend.game(), friend.root().join("Old")).unwrap();
    fs::create_dir_all(friend.root().join("Own")).unwrap();
    assert!(Place::of_any(&friend.root().join("Base")).unwrap_err().to_string().contains("no copy from"));
}
