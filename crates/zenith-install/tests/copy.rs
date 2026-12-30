//! Packs that go into a made-up copy and out again, in every order, and stopped before every change to the disk.

#[path = "copy/layer.rs"]
mod layer;
#[path = "../../zenith-pack/tests/made_up/mod.rs"]
mod made_up;
#[path = "../../zenith-pack/tests/made_up_models/mod.rs"]
mod made_up_models;
#[path = "copy/own.rs"]
mod own;

use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use made_up::*;
use serde_json::json;
use sha2::{Digest, Sha256};
use tempfile::TempDir;
use zenith_formats::states::StateMachine;
use zenith_formats::texts::Texts;
use zenith_formats::{Bundle, ResourceId, ResourceType as Kind};
use zenith_install::{Disk, Done, Error, Installer, MARK, Now, Pack, Place, State, packs_in};
use zenith_pack::{List, Made, NewFile, Piece, Step, TextStep};

const NEW: &str = "UI/FONTS/9000500.BNDL";
/// A text that "Zenith with friends" has changed.
const THEIRS: &str = "a text of Zenith with friends";

const LIBRARY: &str = "MZ, the library of Zenith with friends";

/// What `Zenith with friends` makes: the unchanged game, and one with a mod in it that has the same files otherwise.
struct Friend {
    folder: TempDir,
    unchanged: BTreeMap<String, Vec<u8>>,
    left: BTreeMap<String, Vec<u8>>,
}

fn sum(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Every file with what's in it, but for our mark: its number is another one each time.
fn all_in(folder: &Path) -> BTreeMap<String, Vec<u8>> {
    let names = files_in(folder).into_iter().filter(|name| name != MARK);
    names.map(|name| (name.clone(), fs::read(folder.join(name)).unwrap())).collect()
}

fn friend() -> Friend {
    let folder = tempfile::tempdir().unwrap();
    let (base, game) = (folder.path().join("Base"), folder.path().join("Game"));
    let made = player();
    for (name, bytes) in all_in(&made.root()) {
        for at in [&base, &game] {
            fs::create_dir_all(at.join(&name).parent().unwrap()).unwrap();
        }
        fs::write(base.join(&name), bytes).unwrap();
        fs::hard_link(base.join(&name), game.join(&name)).unwrap();
    }
    let mut modded = made.bundle(TEXTS);
    modded.remove(0, ENGLISH);
    modded.add(texts(ENGLISH, 0, &[(1, THEIRS), (2, "and another one of them")])).unwrap();
    let modded = modded.to_bytes().unwrap();
    fs::remove_file(game.join(TEXTS)).unwrap();
    fs::write(game.join(TEXTS), &modded).unwrap();
    fs::create_dir_all(game.join(".mw12")).unwrap();
    // It's in every copy, and in no record.
    fs::write(game.join("dinput8.dll"), LIBRARY).unwrap();
    let record = json!({ "mods": ["one"], "files": { TEXTS: sum(&modded) }, "originals": {}, "later": 1 });
    fs::write(game.join(".mw12/record.json"), record.to_string()).unwrap();
    let (unchanged, left) = (all_in(&base), all_in(&game));
    Friend { folder, unchanged, left }
}

impl Friend {
    fn root(&self) -> PathBuf {
        self.folder.path().canonicalize().unwrap()
    }
    fn game(&self) -> PathBuf {
        self.root().join("Game")
    }
    fn ours(&self) -> PathBuf {
        self.root().join("Own/added-mods")
    }
    fn place(&self) -> Place {
        Place::of(&self.root()).unwrap()
    }
    fn open(&self) -> Installer {
        Installer::open(self.place()).unwrap()
    }
    fn install(&self, packs: &[Pack]) -> Done {
        self.open().install(packs, &mut yes).unwrap()
    }
    fn titles(&self) -> Vec<String> {
        self.open().packs().iter().map(|pack| pack.title.clone()).collect()
    }
    fn english(&self) -> Vec<(u32, String)> {
        let there = zenith_formats::Bundle::read(self.game().join(TEXTS)).unwrap();
        let texts = Texts::from_bytes(there.require(ENGLISH).unwrap().data().unwrap()).unwrap();
        texts.iter().map(|(number, text)| (number, text.to_owned())).collect()
    }
    /// As "Zenith with friends" makes the game anew: the new one is whole, and then it takes the old one's place. Only
    /// the player's own things come along, and `Own` stays as it is.
    fn make_anew(&self) {
        let other = friend();
        fs::remove_dir_all(self.game()).unwrap();
        fs::rename(other.game(), self.game()).unwrap();
    }
    /// The record without its number, and without the times of files.
    fn record(&self) -> serde_json::Value {
        let mut record: serde_json::Value =
            serde_json::from_slice(&fs::read(self.ours().join("record.json")).unwrap()).unwrap();
        let mark = record["mark"].take().as_u64();
        assert_eq!(mark, fs::read_to_string(self.game().join(MARK)).ok().map(|text| text.parse().unwrap()));
        assert_eq!(mark.is_some(), !record["files"].as_object().unwrap().is_empty());
        without_times(&mut record);
        record
    }
    /// Nothing of ours is left in the game, and the unchanged one is what it was.
    fn is_as_left(&self) {
        assert!(all_in(&self.game()) == self.left, "the game isn't as it was left");
        assert!(!self.game().join(MARK).exists());
        self.has_its_base();
    }
    fn has_its_base(&self) {
        assert!(all_in(&self.root().join("Base")) == self.unchanged, "the unchanged game has changed");
    }
}

fn without_times(value: &mut serde_json::Value) {
    match value {
        serde_json::Value::Object(fields) => {
            fields.remove("time");
            fields.values_mut().for_each(without_times);
        }
        serde_json::Value::Array(all) => all.iter_mut().for_each(without_times),
        _ => {}
    }
}

fn yes(_: Now) -> bool {
    true
}

fn called(mut list: List, title: &str, version: &str) -> List {
    (list.about.title, list.about.version) = (title.into(), version.into());
    list
}

/// Other words for one of the game's texts.
fn words(title: &str, version: &str, number: u32, text: &str) -> Pack {
    let player = player();
    let steps = vec![TextStep::Ours { number, text: text.into() }];
    let list = one(&player, TEXTS, ENGLISH, vec![player.original(TEXTS, ENGLISH)], Made::Texts { of: 0, steps });
    read(called(list, title, version), &[])
}

/// A new picture in the place of the game's.
fn shade(title: &str, shade: u8) -> Pack {
    let bytes = Made::Bytes {
        kind: Kind::TEXTURE,
        block: Some(0),
        data: vec![Piece::Ours { ours: 32 }],
        imports: vec![],
        graphics: vec![],
    };
    read(called(one(&player(), ONE, PICTURE, vec![], bytes), title, "1"), &[&[shade; 32]])
}

/// A new file, in a folder that the game doesn't have.
fn font(title: &str) -> Pack {
    let mut new = change(NEW, vec![put(ResourceId(0x900), None, 0)]);
    new.new = Some(NewFile::default());
    let originals = vec![player().original(ONE, PICTURE)];
    let list = List { originals, made: vec![Made::Copy { of: 0 }], files: vec![new], ..list() };
    read(called(list, title, "1"), &[])
}

fn title(title: &str, text: &str) -> Pack {
    let player = player();
    let steps = vec![Step::Set { at: "Title".parse().unwrap(), to: json!(text) }];
    let list = one(&player, ONE, screen(), vec![player.original(ONE, screen())], Made::Fields { of: 0, steps });
    read(called(list, title, "1"), &[])
}

/// Anybody can read and build it, like `zenith-pack`. So it needs none of ours that aren't open.
#[test]
fn it_needs_little() {
    let own = include_str!("../Cargo.toml");
    let (_, rest) = own.split_once("[dependencies]").unwrap();
    let needs = rest.split("\n[").next().unwrap().lines();
    let needs: Vec<_> =
        needs.filter_map(|line| line.split(['.', ' ', '=']).next()).filter(|name| !name.is_empty()).collect();
    assert_eq!(needs, ["serde", "serde_json", "sha2", "zenith-find", "zenith-formats", "zenith-pack", "zip"]);
}

// ---- in and out ---------------------------------------------------------------------------------

#[test]
fn packs_add_up_with_what_is_there_and_go_out_in_any_order() {
    let all = || [words("Words", "1", 2, "ours"), shade("Shade", 9), font("Font"), title("Title", "Ours")];
    let alone: Vec<_> = all()
        .iter()
        .map(|pack| {
            let friend = friend();
            friend.install(std::slice::from_ref(pack));
            all_in(&friend.game())
        })
        .collect();
    for (first, second) in [(0, 1), (1, 0), (2, 3), (3, 2), (1, 3), (3, 1)] {
        let friend = friend();
        let done = friend.install(&all());
        assert_eq!((done.went_in.len(), done.refused.len(), done.notes.len()), (4, 0, 0), "{done:?}");
        assert_eq!(friend.titles(), ["Words", "Shade", "Font", "Title"]);
        assert_eq!(friend.english(), [(1, THEIRS.to_owned()), (2, "ours".to_owned())]);
        assert!(friend.game().join(NEW).is_file());
        friend.has_its_base();
        let packs = all();
        for out in [first, second] {
            friend.open().take_out(&packs[out].sum(), &mut yes).unwrap();
        }
        let left: Vec<_> = (0..4).filter(|at| ![first, second].contains(at)).collect();
        for at in &left[1..] {
            friend.open().take_out(&packs[*at].sum(), &mut yes).unwrap();
        }
        assert!(all_in(&friend.game()) == alone[left[0]], "{} isn't as if it had gone in alone", left[0]);
        friend.open().take_out(&packs[left[0]].sum(), &mut yes).unwrap();
        friend.is_as_left();
        // Nothing is kept for nobody.
        assert_eq!(files_in(&friend.ours()), ["lock", "record.json"]);
        assert!(!friend.game().join("UI/FONTS").exists());
    }
}

#[test]
fn one_that_does_not_fit_stays_out_and_the_others_go_in() {
    let friend = friend();
    let done = friend.install(&[shade("Shade", 9), shade("Other", 8), words("Words", "1", 1, "ours")]);
    assert_eq!(done.went_in.iter().map(|pack| &*pack.title).collect::<Vec<_>>(), ["Shade", "Words"]);
    assert_eq!(done.refused[0].title, "Other");
    assert_eq!(done.refused[0].why, format!("It and \"Shade\" both change the same picture in {ONE}."));
    assert_eq!(
        done.notes,
        ["\"Words\" sets something that a mod of \"Zenith with friends\" had set too. Now \"Words\" counts."]
    );
    assert_eq!(friend.titles(), ["Shade", "Words"]);
    assert_eq!(files_in(&friend.ours().join("packs")).len(), 2);
    // The one in the way goes, and then it fits.
    friend.open().take_out(&shade("Shade", 9).sum(), &mut yes).unwrap();
    assert_eq!(friend.open().look(&shade("Other", 8)), Ok(vec![]));
    assert!(friend.install(&[shade("Other", 8)]).refused.is_empty());
    assert!(friend.open().look(&shade("Third", 7)).unwrap_err().contains("\"Other\""));
}

/// Pictures of its own on a car, from this number on.
fn pictures(title: &str, from: u64, count: usize) -> Pack {
    let made = |block| Made::Bytes {
        kind: Kind::TEXTURE,
        block: Some(block),
        data: vec![Piece::Ours { ours: 32 }],
        imports: vec![],
        graphics: vec![],
    };
    let puts = (0..count).map(|n| put(ResourceId(from + n as u64), None, n)).collect();
    let list = List { made: (0..count).map(made).collect(), files: vec![change(FREE_CAR, puts)], ..list() };
    read(called(list, title, "1"), &vec![&[7; 32][..]; count])
}

/// The game waits for good if it has no place left for a car. What packs add counts together, whatever form they have.
#[test]
fn packs_add_so_much_to_a_car_together() {
    let friend = friend();
    let [one, other] = [pictures("One", 0x2000, 60), pictures("Other", 0x3000, 41)];
    let done = friend.install(&[one.clone(), other.clone(), pictures("Small", 0x4000, 40)]);
    assert_eq!((done.went_in.len(), done.refused.len()), (2, 1), "{done:?}");
    let why = "Together with \"One\" it would add 101 parts and pictures to car 60001, and 100 are the most for one \
               car. Take out one of the others first.";
    assert_eq!((done.refused[0].title.as_str(), done.refused[0].why.as_str()), ("Other", why));
    let why = friend.open().look(&other).unwrap_err();
    assert!(why.starts_with("Together with \"One\" and \"Small\" it would add 141 "), "{why}");
    // The same ones only have one place.
    friend.open().look(&pictures("Again", 0x2000, 60)).unwrap();
    let why = friend.open().look(&pictures("Alone", 0x5000, 101)).unwrap_err();
    assert!(why.contains("would add 201"), "{why}");
    let mut copy = friend.open();
    copy.take_out(&one.sum(), &mut yes).unwrap();
    assert_eq!(copy.install(&[other], &mut yes).unwrap().went_in.len(), 1);
    drop(copy);
    let friend = self::friend();
    let done = friend.install(&[pictures("Alone", 0x5000, 101)]);
    let why = "It adds 101 parts and pictures to car 60001, and 100 are the most for one car.";
    assert_eq!(done.refused[0].why, why);
    friend.is_as_left();
}

/// A copy can have large cars that mods have added. So its own files are counted too, with what's in already.
#[test]
fn a_copy_that_is_nearly_full_takes_less() {
    let friend = friend();
    let many = |from: u64, count: u64| bundle((from..from + count).map(|id| picture(ResourceId(id), 1)));
    let write = |name: &str, file: Bundle| file.write(friend.game().join("VEHICLES").join(name)).unwrap();
    for car in 1..=11 {
        write(&format!("VEH_{}_LO.BNDL", 80_000 + car), many(car * 0x1_0000, 489));
    }
    let own = player().bundle(FREE_CAR).iter().count();
    let one = pictures("One", 0x2000, 60);
    assert_eq!(friend.open().look(&one), Ok(vec![]));
    // The files of one design of wheels have some in common, with each other and with the car.
    write("WHL_CAR_60001.BNDL", many(0x2000, 5));
    write("WHL_SET_ABC.BNDL", many(0x5000, 5));
    write("WHL_60001_ABC.BNDL", many(0x5004, 11));
    assert!(friend.install(&[one]).refused.is_empty());
    let done = friend.install(&[pictures("Other", 0x3000, 40), words("Words", "1", 1, "ours")]);
    let needed = 11 * 489 + own + 60 + 15 + 40;
    let why = format!(
        "This copy has too many large cars for it. With twelve of them at once, the game would need {needed} places in \
         its memory for their parts and pictures. It has 5461, and would wait for good."
    );
    assert_eq!((done.refused.len(), &done.refused[0].why), (1, &why));
    assert_eq!(friend.open().look(&pictures("Other", 0x3000, 40)), Err(why));
    // What has nothing for a car goes in all the same.
    assert_eq!(friend.titles(), ["One", "Words"]);
}

/// The list of a car's parts is one resource, and each pack leads its own places in it elsewhere.
#[test]
fn packs_with_other_parts_for_one_car_go_in_together() {
    use made_up_models::{good, states};
    use zenith_formats::{Import, Resource};
    use zenith_pack::{Part, Within};

    const LIST: ResourceId = ResourceId(0x910);
    const RIM: ResourceId = ResourceId(0x920);
    const WING: ResourceId = ResourceId(0x921);
    const OTHERS: [ResourceId; 2] = [ResourceId(0x922), ResourceId(0x923)];
    let list_to = |rim, wing| {
        let ways = [Import::pointer(rim, 8), Import::pointer(wing, 40)];
        Resource::new(LIST, Kind::GRAPHICS_SPEC, vec![3; 64]).with_imports(ways)
    };
    let player = player();
    let mut car = player.bundle(FREE_CAR);
    car.add(good()).unwrap();
    for part in [RIM, WING].into_iter().chain(OTHERS) {
        car.add(states([good().id().0; 3]).copy_as(part)).unwrap();
    }
    car.add(list_to(RIM, WING)).unwrap();
    player.put(FREE_CAR, &car);
    let with_the_car = || {
        let friend = friend();
        for folder in ["Base", "Game"] {
            let path = friend.root().join(folder).join(FREE_CAR);
            fs::remove_file(&path).unwrap();
            car.write(&path).unwrap();
        }
        friend
    };
    let leading = |title: &str, rim, wing| {
        let ways = zenith_pack::Parts::of(&list_to(rim, wing)).unwrap().imports;
        let made = Made::Bytes {
            kind: Kind::GRAPHICS_SPEC,
            block: Some(0),
            data: vec![Piece::Theirs(Within { of: 0, part: Part::Data, at: 0, size: 64 })],
            imports: vec![Piece::Ours { ours: ways.len() as u32 }],
            graphics: vec![],
        };
        let files = vec![change(FREE_CAR, vec![put(LIST, Some(0), 0)])];
        let list = List { originals: vec![player.original(FREE_CAR, LIST)], made: vec![made], files, ..list() };
        read(called(list, title, "1"), &[&ways[..]])
    };
    let packs = [leading("Rim", OTHERS[0], WING), leading("Wing", RIM, OTHERS[1])];
    let now = |friend: &Friend| {
        let there = Bundle::read(friend.game().join(FREE_CAR)).unwrap();
        let ways = there.require(LIST).unwrap().imports().unwrap();
        [8, 40].map(|at| ways.iter().find(|way| way.offset == at).unwrap().id)
    };
    for (first, second) in [(0, 1), (1, 0)] {
        for (gone, left) in [(0, [RIM, OTHERS[1]]), (1, [OTHERS[0], WING])] {
            let friend = with_the_car();
            for pack in [&packs[first], &packs[second]] {
                assert_eq!(friend.install(std::slice::from_ref(pack)).refused, []);
            }
            assert_eq!(now(&friend), OTHERS, "{first} first");
            friend.open().take_out(&packs[gone].sum(), &mut yes).unwrap();
            assert_eq!(now(&friend), left, "{first} first, and {gone} goes");
            // The place that's still taken gets nothing else, and the free one takes its pack again.
            let another =
                if gone == 0 { leading("Another", RIM, OTHERS[0]) } else { leading("Another", OTHERS[1], WING) };
            assert!(friend.open().look(&another).is_err());
            assert_eq!(friend.install(std::slice::from_ref(&packs[gone])).refused, []);
            assert_eq!(now(&friend), OTHERS);
        }
    }
}

/// Without Zenith's library the game has hardly a place left for more of a car, whatever form the pack has.
#[test]
fn a_car_gets_nothing_new_without_the_library() {
    use made_up_models::{good, states};
    let (friend, player) = (friend(), player());
    let mut car = player.bundle(FREE_CAR);
    let parts = states([good().id().0; 3]).copy_as(ResourceId(0x910));
    car.add(good()).unwrap();
    car.add(parts.clone()).unwrap();
    player.put(FREE_CAR, &car);
    for folder in ["Base", "Game"] {
        let path = friend.root().join(folder).join(FREE_CAR);
        fs::remove_file(&path).unwrap();
        car.write(&path).unwrap();
    }
    let originals = vec![player.original(FREE_CAR, parts.id())];
    let pack = read(one(&player, FREE_CAR, ResourceId(0x920), originals, Made::Copy { of: 0 }), &[]);
    assert_eq!(pack.list().form(), 2);
    friend.open().look(&pack).unwrap();
    fs::remove_file(friend.game().join("dinput8.dll")).unwrap();
    let of_form_1 = pictures("One", 0x2000, 1);
    assert_eq!(of_form_1.list().form(), 1);
    for pack in [&pack, &of_form_1] {
        let why = friend.open().look(pack).unwrap_err();
        assert!(why.contains("only has room for that with Zenith's library"), "{why}");
    }
    let done = friend.install(&[of_form_1, shade("Shade", 9)]);
    assert_eq!((&*done.refused[0].title, done.refused.len()), ("One", 1));
    // What takes the place of something else goes in as before.
    assert_eq!(friend.titles(), ["Shade"]);
}

/// Another mod has put other wheels on some of the cars that a pack is for. The player reads which, by the names that
/// they know, and each once.
#[test]
fn two_wheels_for_one_car_are_said_with_its_name() {
    use made_up_models::{good, states};
    use zenith_formats::genesys::{Field, Native, Type};
    use zenith_formats::texts::Language;
    use zenith_formats::{DatabaseId, Import, Resource};
    use zenith_pack::{Part, Within};

    const LIST: ResourceId = ResourceId(0x910);
    const RIMS: [ResourceId; 3] = [ResourceId(0x920), ResourceId(0x921), ResourceId(0x922)];
    let (int, own) = (ResourceId(0x0100_0000_0000_0001), ResourceId(0x0100_0000_0000_0099));
    let types = [
        Type::new(int, Native::Integer, 4, 2),
        Type::new(own, Native::Object, 16, 2).named("Own").with_fields(vec![Field::new("Name", int, 12, 4)]),
    ];
    let list_to =
        |rim: ResourceId| Resource::new(LIST, Kind::GRAPHICS_SPEC, vec![3; 64]).with_imports([Import::pointer(rim, 8)]);
    let numbers = [60_001_u32, 60_002, 60_003, 60_004, 60_005, 60_006];
    let file = |number: u32, end: &str| format!("VEHICLES/VEH_{number}_{end}.BNDL");
    let car = |number: u32, rim: ResourceId| {
        let mut data = vec![0; 12];
        data.extend((number + 100).to_le_bytes());
        let object = Resource::new(ResourceId::from(DatabaseId::new(number)), Kind::GENESYS_OBJECT, data);
        let mut car = bundle(types.iter().map(Type::to_resource));
        car.add(object.with_imports([Import::pointer(own, 0)]).in_stream(3)).unwrap();
        car.add(good()).unwrap();
        for rim in RIMS {
            car.add(states([good().id().0; 3]).copy_as(rim)).unwrap();
        }
        car.add(list_to(rim)).unwrap();
        car
    };
    // The fifth has no name, and the last one that of the first.
    let names = [
        (60_101, "Fast One"),
        (60_102, "Slow One \u{E069}"),
        (60_103, "Old One"),
        (60_104, "New One"),
        (60_106, "Fast One"),
    ];
    let player = player();
    let friend = friend();
    let put_both = |name: &str, base: &Bundle, game: &Bundle| {
        player.put(name, base);
        for (folder, bundle) in [("Base", base), ("Game", game)] {
            let path = friend.root().join(folder).join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            let _ = fs::remove_file(&path);
            bundle.write(&path).unwrap();
        }
    };
    let language = bundle([texts(ENGLISH, 0, &names)]);
    put_both(&Language::EnglishUs.path(), &language, &language);
    let rows: Vec<_> = numbers.iter().map(|number| (*number, zenith_formats::sold::THE_GAME)).collect();
    let rows = bundle([car_list(&rows)]);
    put_both(CARS, &rows, &rows);
    for number in numbers {
        for end in ["HI", "LO"] {
            put_both(&file(number, end), &car(number, RIMS[0]), &car(number, RIMS[1]));
        }
    }
    let for_these = |numbers: &[u32]| {
        let files: Vec<_> = numbers.iter().flat_map(|number| ["HI", "LO"].map(|end| file(*number, end))).collect();
        let ways = zenith_pack::Parts::of(&list_to(RIMS[2])).unwrap().imports;
        let whole = |of| vec![Piece::Theirs(Within { of, part: Part::Data, at: 0, size: 64 })];
        let made = Made::Bytes {
            kind: Kind::GRAPHICS_SPEC,
            block: Some(0),
            data: whole(0),
            imports: vec![Piece::Ours { ours: ways.len() as u32 }],
            graphics: vec![],
        };
        let changes = files.iter().enumerate().map(|(n, file)| change(file, vec![put(LIST, Some(n), 0)]));
        let originals = files.iter().map(|file| player.original(file, LIST)).collect();
        read(List { originals, made: vec![made], files: changes.collect(), ..list() }, &[&ways[..]])
    };
    for (cars, called) in [
        (&numbers[..1], "the Fast One"),
        (&numbers[..2], "the Fast One and the Slow One"),
        (&numbers[3..5], "the New One and car 60005"),
        (&[60_001, 60_002, 60_006][..], "the Fast One and the Slow One"),
        (&numbers[..], "the Fast One, the Slow One, the Old One and 3 more"),
        (&numbers[..4], "the Fast One, the Slow One, the Old One and 1 more"),
    ] {
        let why = friend.open().look(&for_these(cars)).unwrap_err();
        let expected = format!(
            "In this copy, a mod of \"Zenith with friends\" has already changed the wheels or other parts of {called}. \
             Only one of the two can do that."
        );
        assert_eq!(why, expected);
    }
}

/// The game has one state machine, and each pack with a screen changes it.
#[test]
fn packs_with_a_screen_each_go_in_together() {
    let friend = friend();
    let [one, other, third, fourth] = ["ONE", "OTHER", "THIRD", "FOURTH"].map(a_screen_called);
    let done = friend.install(&[one.clone(), other.clone()]);
    assert_eq!((done.went_in.len(), done.refused.len(), done.notes.len()), (2, 0, 0));
    let labels = || {
        let there = zenith_formats::Bundle::read(friend.game().join(TWO)).unwrap();
        let machine = StateMachine::from_bytes(there.require(STATES).unwrap().data().unwrap()).unwrap();
        ["ONE", "OTHER", "THIRD"].map(|called| machine.states.iter().any(|state| state.label == called))
    };
    assert_eq!(labels(), [true, true, false]);

    // The menu is the same one, and its item leads somewhere else.
    let again = of_states("Again", |machine| {
        machine.set_exit(states::MENU, states::ITEMS, states::name("ONE"), states::into(states::ITEMS)).unwrap();
    });
    let why = |pack: &Pack| friend.open().look(pack).unwrap_err();
    assert_eq!(why(&again), "It and \"ONE\" or \"OTHER\" both change where the same menu item or button leads.");
    let gone = of_states("Gone", |machine| {
        machine.set_exit(states::GAME, states::DRIVING, states::name("PAUSE"), states::into(states::DRIVING)).unwrap();
    });
    assert_eq!(
        why(&gone),
        "It and \"ONE\" or \"OTHER\" don't go together: one takes away the way to a screen of the other."
    );
    // Whoever puts it in anyway reads the same, with its own name, and no file has changed.
    let before = all_in(&friend.game());
    let refused = friend.install(&[again]).refused;
    assert_eq!((refused.len(), refused[0].title.as_str()), (1, "Again"));
    assert!(refused[0].why.contains("\"ONE\" or \"OTHER\""), "{}", refused[0].why);
    assert!(all_in(&friend.game()) == before);
    friend.install(&[third]);
    assert_eq!(labels(), [true, true, true]);
    assert_eq!(
        why(&fourth),
        "The game has no room for its screens beside those of \"ONE\", \"OTHER\" or \"THIRD\". Take out one of the packs \
         first."
    );
    // Out in another order than they went in, and one that had to move finds its first place free.
    friend.open().take_out(&one.sum(), &mut yes).unwrap();
    assert_eq!(labels(), [false, true, true]);
    assert!(friend.install(&[fourth]).refused.is_empty());
    for title in friend.titles() {
        let sum = friend.open().packs().iter().find(|pack| pack.title == title).unwrap().sum.clone();
        friend.open().take_out(&sum, &mut yes).unwrap();
    }
    friend.is_as_left();
}

/// Whichever of the two goes, what's left is byte for byte what that one alone gives: its screen, and all that leads there
/// and back.
#[test]
fn one_of_two_screens_goes_and_the_other_stays_whole() {
    let packs = ["ONE", "OTHER"].map(a_screen_called);
    for (first, second) in [(0, 1), (1, 0)] {
        for (gone, stays) in [(0, 1), (1, 0)] {
            let (both, alone) = (friend(), friend());
            assert!(both.install(&[packs[first].clone()]).refused.is_empty());
            assert!(both.install(&[packs[second].clone()]).refused.is_empty());
            both.open().take_out(&packs[gone].sum(), &mut yes).unwrap();
            alone.install(&[packs[stays].clone()]);
            assert!(all_in(&both.game()) == all_in(&alone.game()), "{first} first, and {gone} goes");
            let there = zenith_formats::Bundle::read(both.game().join(TWO)).unwrap();
            let machine = StateMachine::from_bytes(there.require(STATES).unwrap().data().unwrap()).unwrap();
            let called = ["ONE", "OTHER"][stays];
            let screen = machine.states.iter().find(|state| state.label == called).unwrap().number;
            let menu = machine.state(states::MENU).unwrap();
            let way = |from: u32, exit: &str| {
                let inside = menu.inside.iter().find(|inside| inside.state == from).unwrap();
                inside.exits.iter().find(|one| one.name == states::name(exit)).unwrap().way.clone()
            };
            assert_eq!(way(states::ITEMS, called), states::into(screen));
            assert_eq!(way(screen, "BACK"), states::into(states::ITEMS));
        }
    }
}

/// Whoever repaired their game first would only then hear that the pack can't go in anyway.
#[test]
fn a_script_is_named_before_a_changed_game() {
    let friend = friend();
    let player = player();
    let script = "print('hello')";
    let made = Made::Bytes {
        kind: Kind::TEXT_FILE,
        block: Some(0),
        data: vec![Piece::Ours { ours: text_file(WIDGET, script).data().unwrap().len() as u32 }],
        imports: vec![],
        graphics: vec![],
    };
    let data = text_file(WIDGET, script).data().unwrap().to_vec();
    let pack = read(called(one(&player, ONE, WIDGET, vec![], made), "Script", "1"), &[&data]);
    let why = |pack: &Pack| friend.open().look(pack).unwrap_err();
    let alone = why(&pack);
    assert!(alone.contains("it's a program that would run in the game") && !alone.contains("more place"), "{alone}");

    // Another game than the one that the pack is made for: the widget and the picture are others.
    let mut other = player.bundle(ONE);
    for changed in [text_file(WIDGET, r#"{"Text": "from somewhere else, and long enough"}"#), picture(PICTURE, 77)] {
        other.remove(0, changed.id());
        other.add(changed).unwrap();
    }
    fs::write(friend.root().join("Base").join(ONE), other.to_bytes().unwrap()).unwrap();
    let both = why(&pack);
    assert!(both.contains("it's a program that would run in the game"), "{both}");
    assert!(both.ends_with(" And in one more place."), "{both}");
    // Without a script it's about the game, as before.
    let without = why(&shade("Shade", 9));
    assert!(!without.contains("program") && !without.contains("more place"), "{without}");
}

#[test]
fn a_newer_version_takes_the_place_of_the_old_one() {
    let friend = friend();
    friend.install(&[words("Words", "1", 2, "the first"), font("Font")]);
    let done = friend.install(&[words("Words", "2", 2, "the second")]);
    assert_eq!((done.went_in.len(), friend.english()[1].1.as_str()), (1, "the second"));
    assert_eq!(friend.titles(), ["Words", "Font"]);
    // The same once more.
    let done = friend.install(&[words("Words", "2", 2, "the second")]);
    assert_eq!((done.went_in.len(), done.notes), (0, vec!["\"Words\" is in already.".to_owned()]));

    // One that doesn't fit leaves the old one in.
    friend.install(&[shade("Shade", 9)]);
    let mut other = called(shade("Font", 8).list().clone(), "Font", "2");
    other.blocks.clear();
    let done = friend.install(&[read(other, &[&[8; 32]])]);
    assert_eq!((done.went_in.len(), done.refused[0].version.as_str()), (0, "2"), "{done:?}");
    assert_eq!(done.refused[0].why, "It doesn't go together with \"Shade\", which is in already.");
    assert_eq!(done.refused.len(), 1);
    assert_eq!(friend.titles(), ["Words", "Font", "Shade"]);
    assert!(friend.game().join(NEW).is_file());
}

#[test]
fn a_pack_for_another_version_changes_nothing() {
    let friend = friend();
    let list = List { game: "1.5.0.0".into(), ..words("Words", "1", 2, "ours").list().clone() };
    let done = friend.install(&[read(list, &[])]);
    assert!(done.refused[0].why.contains("is for version 1.5.0.0 of the game, and yours is 1.0.0.0"), "{done:?}");
    friend.is_as_left();
    assert!(friend.titles().is_empty());
}

#[test]
fn somebody_can_stop_it_as_long_as_nothing_is_decided() {
    let packs = [words("Words", "1", 2, "ours"), font("Font")];
    let mut asked = 0_usize;
    // Afterwards it still says how far it is, and the answer doesn't count.
    let mut after = Vec::new();
    let done = friend().open().install(&packs, &mut |now| {
        assert!(!now.is_decided || now.what == "Changing the game's files");
        if now.is_decided {
            after.push((now.done, now.all));
        } else {
            assert!(after.is_empty());
            asked += 1;
        }
        !now.is_decided
    });
    assert_eq!(done.unwrap().went_in.len(), 2);
    assert!(asked >= 4);
    assert!(after.len() >= 2 && after[0].0 == 0, "{after:?}");
    assert!(after.is_sorted() && after.iter().all(|(done, all)| done < all), "{after:?}");
    for at in 0..asked {
        let (friend, mut left) = (friend(), at);
        let mut until = |_: Now| {
            left = left.wrapping_sub(1);
            left != usize::MAX
        };
        let error = friend.open().install(&packs, &mut until).unwrap_err();
        assert_eq!(error.to_string(), "Stopped. Nothing was changed.");
        friend.is_as_left();
        assert!(friend.titles().is_empty());
        assert_eq!(files_in(&friend.ours()), ["lock"]);
    }
}

// ---- stopped ------------------------------------------------------------------------------------

/// Stops some work before each change to the disk. Whoever comes next finds a copy that's either as before or as after,
/// and can go on from there.
fn stopped_anywhere(
    links: bool,
    before: impl Fn(&Friend),
    work: impl Fn(&mut Installer) -> Result<(), Error>,
) -> usize {
    let disk = |disk: Disk| if links { disk } else { disk.without_links() };
    let open = |friend: &Friend, disk: Disk| Installer::open_with(friend.place(), disk);
    let whole = friend();
    before(&whole);
    let (start, titles) = (all_in(&whole.game()), whole.titles());
    work(&mut open(&whole, disk(Disk::default())).unwrap()).unwrap();
    let (end, record) = (all_in(&whole.game()), whole.record());

    for changes in 0.. {
        let friend = friend();
        before(&friend);
        let stopped = open(&friend, disk(Disk::that_stops_after(changes))).and_then(|mut copy| work(&mut copy));
        friend.has_its_base();
        // A second one that's stopped soon as well.
        let _ = open(&friend, disk(Disk::that_stops_after(changes % 5)));
        let there = friend.titles();
        let now = all_in(&friend.game());
        assert!(now == start || now == end, "after {changes} changes it's neither the one nor the other");
        if now == start && start != end {
            assert_eq!(there, titles, "after {changes} changes");
        }
        assert!(!friend.ours().join("going.json").exists() && !friend.ours().join("new").exists());
        // Again, and it comes out as if nothing had happened.
        let mut copy = open(&friend, disk(Disk::default())).unwrap();
        if now == start || start == end {
            work(&mut copy).unwrap();
        }
        drop(copy);
        assert!(all_in(&friend.game()) == end, "after {changes} changes it can't go on");
        assert_eq!(friend.record(), record, "after {changes} changes");
        friend.has_its_base();
        if stopped.is_ok() {
            return changes;
        }
    }
    unreachable!()
}

fn some() -> [Pack; 3] {
    [words("Words", "1", 2, "ours"), title("Title", "Ours"), font("Font")]
}

#[test]
fn stopped_while_they_go_in() {
    let some = some();
    for links in [true, false] {
        let work = |copy: &mut Installer| copy.install(&some, &mut yes).map(drop);
        let changes = stopped_anywhere(links, |_| {}, work);
        assert!(changes >= 25, "{changes}");
    }
}

#[test]
fn stopped_while_one_goes_out() {
    let some = some();
    for out in [0, 2] {
        let sum = some[out].sum();
        let before = |friend: &Friend| drop(friend.install(&some));
        stopped_anywhere(true, before, |copy| {
            if copy.packs().iter().all(|pack| pack.sum != sum) {
                return Ok(());
            }
            copy.take_out(&sum, &mut yes).map(drop)
        });
    }
}

#[test]
fn stopped_while_they_make_way_and_come_back() {
    let some = some();
    for links in [true, false] {
        let before = |friend: &Friend| drop(friend.install(&some));
        stopped_anywhere(links, before, |copy| copy.make_way(&mut yes).map(drop));
        let before = |friend: &Friend| {
            friend.install(&some);
            assert_eq!(friend.open().make_way(&mut yes), Ok(3));
            friend.is_as_left();
        };
        stopped_anywhere(links, before, |copy| copy.put_back(&mut yes).map(drop));
    }
}

/// Another program holds a file for a while. The window stays open, and somebody clicks once more.
#[test]
fn an_error_halfway_and_then_once_more() {
    let mut halfway = 0;
    for changes in 0.. {
        let friend = friend();
        friend.install(&[words("First", "1", 1, "first")]);
        let mut copy = Installer::open_with(friend.place(), Disk::that_fails_once_after(changes)).unwrap();
        if copy.install(&some(), &mut yes).is_ok() {
            break;
        }
        halfway += usize::from(friend.ours().join("going.json").exists());
        copy.install(&some(), &mut yes).unwrap();
        assert_eq!(copy.packs().len(), 4, "after {changes} changes");
        assert!(copy.packs().iter().all(|pack| pack.state == State::In));
        copy.make_way(&mut yes).unwrap();
        drop(copy);
        friend.is_as_left();
    }
    assert!(halfway >= 5, "{halfway}");
}

/// Windows' virus scanner does that to new files. Here it's the folder that nobody may write to for a moment.
#[cfg(unix)]
#[test]
fn a_file_that_is_held_for_a_moment() {
    use std::os::unix::fs::PermissionsExt;
    let friend = friend();
    let folder = friend.game().join("UI");
    let may = |mode| fs::set_permissions(&folder, fs::Permissions::from_mode(mode)).unwrap();
    may(0o555);
    let done = std::thread::scope(|scope| {
        scope.spawn(|| {
            // Until it's decided, nothing in there changes.
            while !friend.ours().join("going.json").exists() {
                std::thread::yield_now();
            }
            std::thread::sleep(std::time::Duration::from_millis(300));
            may(0o755);
        });
        friend.open().install(&[shade("Shade", 9)], &mut yes)
    });
    assert_eq!(done.unwrap().went_in.len(), 1);
}

#[cfg(unix)]
#[test]
fn somebody_starts_the_game_meanwhile() {
    let friend = friend();
    let mut playing = None;
    let mut starts = |_: Now| {
        playing = Some(fs::File::open(friend.game().join("NFS13.exe")).unwrap());
        true
    };
    let error = friend.open().install(&some(), &mut starts).unwrap_err();
    assert!(error.to_string().contains("The game is running"), "{error}");
    friend.is_as_left();
    drop(playing);
    assert_eq!(friend.install(&some()).went_in.len(), 3);
}

/// Everything was decided, and then a file that was ready got lost.
#[test]
fn if_what_is_ready_is_damaged_it_goes_back() {
    let mut seen = 0;
    for changes in 0..200 {
        let friend = friend();
        friend.install(&[words("First", "1", 1, "first")]);
        let disk = Disk::that_stops_after(changes);
        let done = Installer::open_with(friend.place(), disk).and_then(|mut copy| copy.install(&some(), &mut yes));
        let ready = friend.ours().join("new").join(NEW);
        if !friend.ours().join("going.json").exists() || !ready.exists() {
            if done.is_ok() {
                break;
            }
            continue;
        }
        fs::write(ready, "half of").unwrap();
        let copy = friend.open();
        assert!(copy.packs().iter().all(|pack| pack.state == State::Waiting && pack.why.is_some()));
        assert_eq!(copy.packs().len(), 4);
        drop(copy);
        friend.is_as_left();
        assert_eq!(friend.open().put_back(&mut yes).unwrap().went_in.len(), 4);
        assert!(friend.game().join(NEW).is_file());
        seen += 1;
    }
    assert!(seen >= 2, "{seen}");
}

// ---- with `Zenith with friends` -----------------------------------------------------------------

/// Another version of it builds other texts, and brings the picture that one of the packs changes.
#[test]
fn after_a_new_version_they_go_in_again_as_far_as_they_fit() {
    let friend = friend();
    friend.install(&[words("Words", "1", 2, "ours"), shade("Shade", 9)]);
    assert_eq!(friend.open().make_way(&mut yes), Ok(2));
    friend.is_as_left();
    assert_eq!(friend.open().make_way(&mut yes), Ok(0), "they're out already");
    let mut new = zenith_formats::Bundle::read(friend.game().join(ONE)).unwrap();
    new.remove(0, PICTURE);
    new.add(picture(PICTURE, 1)).unwrap();
    let new = new.to_bytes().unwrap();
    fs::remove_file(friend.game().join(ONE)).unwrap();
    fs::write(friend.game().join(ONE), &new).unwrap();
    let list = fs::read_to_string(friend.game().join(".mw12/record.json")).unwrap();
    let mut list: serde_json::Value = serde_json::from_str(&list).unwrap();
    list["files"][ONE] = json!(sum(&new));
    fs::write(friend.game().join(".mw12/record.json"), list.to_string()).unwrap();

    let mut copy = friend.open();
    let done = copy.put_back(&mut yes).unwrap();
    assert_eq!((done.went_in.len(), done.refused.len()), (1, 1));
    let states: Vec<_> = copy.packs().iter().map(|pack| (pack.state, pack.why.is_some())).collect();
    assert_eq!(states, [(State::In, false), (State::Waiting, true)]);
    assert!(copy.packs()[1].why.as_ref().unwrap().contains("a mod of \"Zenith with friends\""));
    drop(copy);
    assert_eq!(friend.english()[1].1, "ours");
    friend.has_its_base();
}

#[test]
fn files_that_somebody_laid_over_ours() {
    let other = |friend: &Friend, name: &str| {
        fs::remove_file(friend.game().join(name)).unwrap();
        fs::write(friend.game().join(name), "by hand").unwrap();
    };
    let friend1 = friend();
    friend1.install(&some());
    other(&friend1, TEXTS);
    let before = all_in(&friend1.game());
    let error = friend1.open().install(&[shade("Shade", 9)], &mut yes).unwrap_err();
    assert!(error.is_changed() && error.to_string().contains(TEXTS), "{error}");
    let error = friend1.open().make_way(&mut yes).unwrap_err();
    assert!(error.is_changed());
    assert!(all_in(&friend1.game()) == before, "no file of the game is touched");
    let mut copy = friend1.open();
    assert!(copy.packs().len() == 3 && copy.packs().iter().all(|pack| pack.state == State::Waiting));
    assert_eq!(copy.make_way(&mut yes), Ok(0));
    drop(copy);
    assert!(!friend1.ours().join("before").exists());

    // "Zenith with friends" finds them strange too, and makes the game anew.
    friend1.make_anew();
    assert_eq!(friend1.open().put_back(&mut yes).unwrap().went_in.len(), 3);
    assert_eq!(friend1.english()[1].1, "ours");
    friend1.has_its_base();

    // One that no pack had changed yet.
    let friend = friend();
    other(&friend, ONE);
    let error = friend.open().install(&[title("Title", "Ours")], &mut yes);
    assert!(error.unwrap_err().is_changed());
}

fn all_wait(copy: &Installer) -> bool {
    copy.packs().iter().all(|pack| pack.state == State::Waiting && pack.why.is_some())
}

/// It does that without asking us, whenever it finds our files in there.
#[test]
fn a_game_that_was_made_anew() {
    let friend = friend();
    friend.install(&some());
    let with_them = all_in(&friend.game());
    friend.make_anew();
    let copy = friend.open();
    assert!(copy.packs().len() == 3 && all_wait(&copy));
    drop(copy);
    friend.is_as_left();
    assert_eq!(files_in(&friend.ours()).len(), 5, "only the packs, the list and the lock are left");
    assert_eq!(friend.open().put_back(&mut yes).unwrap().went_in.len(), 3);
    assert!(all_in(&friend.game()) == with_them);

    // It's looked at only once: a new one goes in right away.
    friend.make_anew();
    assert_eq!(friend.open().install(&[shade("Shade", 9)], &mut yes).unwrap().went_in.len(), 1);
    assert_eq!(friend.open().packs().iter().filter(|pack| pack.state == State::In).count(), 1);
    friend.open().make_way(&mut yes).unwrap();
    friend.is_as_left();
}

/// What was decided was for the old one, so it isn't finished in the new one.
#[test]
fn a_game_that_was_made_anew_after_a_stop() {
    let mut decided = 0;
    for changes in 0.. {
        let friend = friend();
        friend.install(&[words("First", "1", 1, "first"), shade("Shade", 9)]);
        let mut copy = Installer::open_with(friend.place(), Disk::that_stops_after(changes)).unwrap();
        let done = copy.install(&some(), &mut yes);
        drop(copy);
        let is_decided = friend.ours().join("going.json").exists();
        decided += usize::from(is_decided);
        // It's on the list as soon as it's decided, and at the end the list has it alone.
        let list: serde_json::Value =
            serde_json::from_slice(&fs::read(friend.ours().join("record.json")).unwrap()).unwrap();
        let is_done = list["packs"].as_array().unwrap().len() == 5;
        friend.make_anew();
        // Stopped again meanwhile.
        let _ = Installer::open_with(friend.place(), Disk::that_stops_after(changes % 7));
        let mut copy = friend.open();
        assert!(all_wait(&copy), "after {changes} changes");
        friend.is_as_left();
        assert_eq!(copy.packs().len(), if is_decided || is_done { 5 } else { 2 }, "after {changes} changes");
        assert!(!friend.ours().join("going.json").exists() && !friend.ours().join("before").exists());
        copy.put_back(&mut yes).unwrap();
        assert!(copy.packs().iter().all(|pack| pack.state == State::In));
        drop(copy);
        friend.has_its_base();
        if done.is_ok() {
            break;
        }
    }
    assert!(decided >= 5, "{decided}");
}

/// The mark is still there, or it's gone by accident. What counts is what's in the files.
#[test]
fn a_game_where_only_some_files_are_new() {
    for (mark, some_are_new) in [(true, true), (false, true), (false, false)] {
        let friend = friend();
        friend.install(&some());
        if some_are_new {
            // As a newer version of "Zenith with friends" does it with those that it brings.
            fs::remove_file(friend.game().join(TEXTS)).unwrap();
            fs::write(friend.game().join(TEXTS), &friend.left[TEXTS]).unwrap();
        }
        if !mark {
            fs::remove_file(friend.game().join(MARK)).unwrap();
        }
        let mut copy = friend.open();
        assert_eq!(all_wait(&copy), !mark);
        let done = copy.install(&[shade("Shade", 9)], &mut yes).unwrap();
        assert!(done.refused.is_empty(), "{mark} {some_are_new} {done:?}");
        copy.put_back(&mut yes).unwrap();
        assert!(copy.packs().len() == 4 && copy.packs().iter().all(|pack| pack.state == State::In));
        drop(copy);
        assert_eq!(friend.english()[1].1, "ours");
        friend.record();
        friend.open().make_way(&mut yes).unwrap();
        friend.is_as_left();
    }
}

/// Reading all of them each time would take minutes. So one goes by its size and its time, until it's written over.
#[test]
fn files_are_read_before_they_are_written_over() {
    let friend = friend();
    friend.install(&some());
    let path = friend.game().join(ONE);
    let mut bytes = fs::read(&path).unwrap();
    *bytes.last_mut().unwrap() ^= 1;
    let time = fs::metadata(&path).unwrap().modified().unwrap();
    fs::remove_file(&path).unwrap();
    fs::write(&path, &bytes).unwrap();
    fs::File::options().write(true).open(&path).unwrap().set_modified(time).unwrap();
    assert_eq!(friend.open().install(&[words("Other", "1", 1, "other")], &mut yes).unwrap().went_in.len(), 1);
    assert!(friend.open().install(&[shade("Shade", 9)], &mut yes).unwrap_err().is_changed());
    assert!(fs::read(&path).unwrap() == bytes);
}

/// Neither ours nor theirs, and the mark is gone too.
#[test]
fn a_game_that_nobody_knows() {
    let friend = friend();
    friend.install(&some());
    friend.make_anew();
    fs::remove_file(friend.game().join(TEXTS)).unwrap();
    fs::write(friend.game().join(TEXTS), "by hand").unwrap();
    let before = all_in(&friend.game());
    assert!(Installer::open(friend.place()).err().unwrap().is_changed());
    assert!(all_in(&friend.game()) == before);
    // It can be opened from now on, and says so again when the file is needed.
    let mut copy = friend.open();
    assert!(all_wait_without_a_reason(&copy));
    assert!(copy.put_back(&mut yes).unwrap_err().is_changed());
    drop(copy);
    friend.make_anew();
    assert_eq!(friend.open().put_back(&mut yes).unwrap().went_in.len(), 3);
}

fn all_wait_without_a_reason(copy: &Installer) -> bool {
    copy.packs().iter().all(|pack| pack.state == State::Waiting && pack.why.is_none())
}

#[test]
fn a_list_of_a_newer_version_is_left_alone() {
    let friend = friend();
    friend.install(&some());
    let path = friend.ours().join("record.json");
    let list: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    for (name, value) in [("form", json!(2)), ("later", json!(1)), ("folders", json!(["../outside"]))] {
        let mut other = list.clone();
        other[name] = value;
        fs::write(&path, other.to_string()).unwrap();
        let error = Installer::open(friend.place()).err().unwrap().to_string();
        assert!(error.contains("newer version"), "{error}");
        assert_eq!(fs::read(&path).unwrap(), other.to_string().into_bytes());
    }
}

#[test]
fn only_one_works_on_a_copy() {
    let friend = friend();
    let first = friend.open();
    assert!(Installer::open(friend.place()).err().unwrap().to_string().contains("another window"));
    drop(first);
    friend.open();
}

#[test]
fn the_folder_goes_by_what_is_in_it() {
    let friend = friend();
    let root = friend.root();
    for chosen in [root.clone(), root.join("Game"), root.join("Base")] {
        assert_eq!(Place::of(&chosen).unwrap().root(), root);
    }
    let program = root.join("Own/zenith-installer.exe");
    assert_eq!(Place::found(Some(&program), None, None).unwrap().root(), root);
    assert_eq!(Place::found(None, None, Some(&root)).unwrap().root(), root);
    assert_eq!(Place::found(None, Some(Path::new("/nowhere")), None), None);
    let elsewhere = tempfile::tempdir().unwrap();
    assert!(Place::of(elsewhere.path()).unwrap_err().to_string().contains("no copy from"));
    fs::rename(root.join("Base"), root.join("Other")).unwrap();
    assert!(Place::of(&root).unwrap_err().to_string().contains("made without"));
}

/// Also with another one in the usual place.
#[test]
fn whoever_chose_a_folder_keeps_it() {
    let (home, chosen) = (tempfile::tempdir().unwrap(), friend());
    let usual = friend();
    fs::create_dir(home.path().join("Zenith")).unwrap();
    for part in ["Base", "Game"] {
        fs::rename(usual.root().join(part), home.path().join("Zenith").join(part)).unwrap();
    }
    assert!(Place::found(None, Some(home.path()), None).is_some());
    assert_eq!(Place::found(None, Some(home.path()), Some(&chosen.root())).unwrap().root(), chosen.root());
}

/// The mark is on the unchanged game's file too, so it's not ours to take away. Said before anything is decided, or
/// nothing else would work until somebody has.
#[test]
fn a_file_marked_as_read_only_is_named() {
    let friend = friend();
    let target = friend.game().join(TEXTS);
    let mark = |is: bool| {
        let mut about = fs::metadata(&target).unwrap().permissions();
        about.set_readonly(is);
        fs::set_permissions(&target, about).unwrap();
    };
    mark(true);
    let open = || Installer::open_with(friend.place(), Disk::default().that_minds_marks()).unwrap();
    let error = open().install(&[words("Words", "1", 2, "ours")], &mut yes).unwrap_err().to_string();
    assert!(error.contains("read-only") && error.contains("TEXT"), "{error}");
    friend.is_as_left();
    assert_eq!(open().install(&[shade("Shade", 9)], &mut yes).unwrap().went_in.len(), 1);
    mark(false);
    assert_eq!(open().install(&[words("Words", "1", 2, "ours")], &mut yes).unwrap().went_in.len(), 1);
}

#[cfg(unix)]
#[test]
fn a_link_to_somewhere_else_is_never_followed() {
    let friend = friend();
    let elsewhere = tempfile::tempdir().unwrap();
    fs::rename(friend.game().join("UI"), elsewhere.path().join("UI")).unwrap();
    std::os::unix::fs::symlink(elsewhere.path().join("UI"), friend.game().join("UI")).unwrap();
    for pack in [title("Title", "Ours"), font("Font")] {
        let error = friend.open().install(&[pack], &mut yes).unwrap_err();
        assert!(error.to_string().contains("is a link"), "{error}");
    }
    assert!(!elsewhere.path().join("UI/FONTS").exists());
}

// ---- what's dropped -----------------------------------------------------------------------------

fn zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, bytes) in entries {
        zip.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
        zip.write_all(bytes).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

#[test]
fn only_packs_are_taken_from_a_zip() {
    let folder = tempfile::tempdir().unwrap();
    let (one, two) = (words("One", "1", 2, "ours"), font("Two"));
    let drop = |bytes: &[u8]| {
        let path = folder.path().join("dropped.any");
        fs::write(&path, bytes).unwrap();
        let found = packs_in(&path)?;
        Ok::<_, Error>(
            found.into_iter().map(|one| one.pack.map(|pack| pack.list().about.title.clone())).collect::<Vec<_>>(),
        )
    };
    assert_eq!(drop(one.file()).unwrap(), [Ok("One".to_owned())]);
    let made_on_a_mac = zip(&[
        ("My mods/One.zmod", one.file()),
        ("__MACOSX/My mods/._One.zmod", b"notes of the system"),
        ("My mods/._One.zmod", b"notes of the system"),
        ("../../outside/Two.ZMOD", two.file()),
        ("read me.txt", b"hello"),
        ("Install.exe", b"MZ"),
    ]);
    assert_eq!(drop(&made_on_a_mac).unwrap(), [Ok("One".to_owned()), Ok("Two".to_owned())]);
    assert_eq!(files_in(folder.path()), ["dropped.any"], "nothing is unpacked");
    let broken = zip(&[("a.zmod", b"something else"), ("b.zmod", one.file())]);
    let found = drop(&broken).unwrap();
    assert!(found[0].is_err() && found[1].is_ok());

    // One of a form that nobody here knows yet, beside one that's fine.
    let moved = Made::Moved { of: 0, meshes: vec![0], by: [1, 0, 0] };
    let player = player();
    let mut later =
        file(made_up::one(&player, FREE_CAR, WIDGET, vec![player.original(FREE_CAR, FREE_PAINT)], moved), &[]);
    later[8] = zenith_pack::FORM as u8 + 1;
    let found = drop(&zip(&[("a.zmod", &later), ("b.zmod", one.file())])).unwrap();
    assert!(found[0].as_ref().unwrap_err().to_string().contains("Get the newest Zenith Installer"), "{found:?}");
    assert!(found[1].is_ok());

    let why = |bytes: &[u8]| drop(bytes).unwrap_err().to_string();
    assert!(why(b"ZMPPACK\n\x01").contains("for a server"));
    assert!(why(b"Rar!\x1A\x07").contains("Unpack it first"));
    assert!(why(b"MZ and so on").contains("isn't a mod"));
    assert!(why(b"").contains("isn't a mod"));
    assert!(why(&zip(&[("read me.txt", b"hello")])).contains("no mod"));
    assert!(why(&made_on_a_mac[..made_on_a_mac.len() - 30]).contains("damaged"));
    let many: Vec<_> = (0..65).map(|number| format!("{number}.zmod")).collect();
    let many: Vec<_> = many.iter().map(|name| (name.as_str(), one.file())).collect();
    assert!(why(&zip(&many)).contains("more than 64"));
    assert!(packs_in(folder.path()).unwrap_err().to_string().contains("folder"));
}

/// 600 MB of nothing are half a megabyte in a zip.
#[test]
fn a_zip_that_grows_is_not_unpacked() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("bomb.zip");
    let mut zip = zip::ZipWriter::new(fs::File::create(&path).unwrap());
    zip.start_file("a.zmod", zip::write::SimpleFileOptions::default()).unwrap();
    let nothing = vec![0; 1 << 20];
    (0..600).for_each(|_| zip.write_all(&nothing).unwrap());
    zip.finish().unwrap();
    assert!(packs_in(&path).unwrap_err().to_string().contains("more in this zip than fits"));
    // One that says it's small: the size in both of its lists is another.
    let mut bytes = fs::read(&path).unwrap();
    let size = (600u32 << 20).to_le_bytes();
    let places: Vec<_> = (0..bytes.len() - 4).filter(|at| bytes[*at..*at + 4] == size).collect();
    assert!(!places.is_empty());
    for at in places {
        bytes[at..at + 4].copy_from_slice(&100u32.to_le_bytes());
    }
    fs::write(&path, bytes).unwrap();
    assert!(packs_in(&path).map_or(true, |found| found[0].pack.is_err()));
}
