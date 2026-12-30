//! Packs applied to a made-up game: what comes out, and what a player reads when one doesn't fit.

mod made_up;

use std::fs;

use made_up::*;
use serde_json::json;
use zenith_formats::texts::Texts;
use zenith_formats::{Bundle, Import, Resource, ResourceId, ResourceType as Kind};
use zenith_pack::{
    Fit, Game, IMPORT, List, Made, NewFile, Pack, Part, Piece, Place, Step, TakenOut, TextStep, Within, sum_of,
};

const NEW: &str = "UI/FONTS/9000500.BNDL";
const OURS: ResourceId = ResourceId(0x900);

fn at(path: &str) -> zenith_formats::genesys::Path {
    path.parse().unwrap()
}

/// Every way of making something, in one pack.
fn everything(player: &Player) -> (List, Vec<u8>) {
    let originals = vec![
        player.original(ONE, screen()),
        player.original(ONE, PICTURE),
        player.original(ONE, MATERIAL),
        player.original(TEXTS, ENGLISH),
        player.original(TEXTS, GERMAN),
        player.original(ONE, SMALL),
    ];
    let steps = vec![
        Step::Set { at: at("Title"), to: json!("A title of ours") },
        Step::InsertLike {
            at: at("Parts[GameChangerID=12]"),
            like: Place { of: 0, at: at("Parts[GameChangerID=11]") },
            but: vec![Step::Set { at: at("GameChangerID"), to: json!(9_000_001) }],
        },
        Step::Remove { at: at("Parts[GameChangerID=13]") },
    ];
    let words =
        vec![TextStep::Ours { number: 1, text: "one of ours".into() }, TextStep::Theirs { number: 9, of: 4, there: 2 }];
    let ours = |ours| Piece::Ours { ours };
    let theirs = |part, at, size| Piece::Theirs(Within { of: 1, part, at, size });
    // A texture with a stripe of ours, and a material that points at it.
    let stripe = Made::Bytes {
        kind: Kind::TEXTURE,
        block: Some(0),
        data: vec![theirs(Part::Data, 0, 32)],
        imports: vec![],
        graphics: vec![theirs(Part::Graphics, 0, 50), ours(10), theirs(Part::Graphics, 60, 140)],
    };
    let points = Made::Bytes {
        kind: Kind::MATERIAL,
        block: Some(1),
        data: vec![Piece::Theirs(Within { of: 2, part: Part::Data, at: 0, size: 32 })],
        imports: vec![ours(IMPORT as u32)],
        graphics: vec![],
    };
    let mut one = change(ONE, vec![put(screen(), Some(0), 0), put(MATERIAL, Some(2), 3)]);
    one.take_out = vec![TakenOut { stream: 0, id: SMALL, was: 5 }];
    let mut new = change(NEW, vec![put(OURS, None, 2), put(PICTURE, None, 4)]);
    new.new = Some(NewFile::default());
    let list = List {
        originals,
        made: vec![
            Made::Fields { of: 0, steps },
            Made::Texts { of: 3, steps: words },
            stripe,
            points,
            Made::Copy { of: 1 },
        ],
        files: vec![new, one, change(TEXTS, vec![put(ENGLISH, Some(3), 1)])],
        ..list()
    };
    let line = [&OURS.0.to_le_bytes()[..], &(16u32 | 0x8000_0000).to_le_bytes(), &[0; 4]].concat();
    (list, line)
}

#[test]
fn everything_comes_out_as_if_built_by_hand() {
    let player = player();
    let (list, line) = everything(&player);
    let out = player.apply(&read(list, &[&[77; 10], &line]));
    assert_eq!(files_in(&out), [NEW, ONE, TEXTS]);

    let mut stripe = vec![5; 200];
    stripe[50..60].fill(77);
    let stripe = Resource::new(OURS, Kind::TEXTURE, vec![5; 32]).with_graphics(stripe);
    let same = |file: &str, expected: Bundle| {
        assert!(fs::read(out.join(file)).unwrap() == expected.to_bytes().unwrap(), "{file} is another");
    };
    same(NEW, bundle([stripe, picture(PICTURE, 5)]));

    let mut one = player.bundle(ONE);
    let mut changed = a_screen([part(11, "", FREE), part(9_000_001, "", FREE), part(12, "Bucket.IsEntitledTo", 0)]);
    changed.set_field("Title", "A title of ours").unwrap();
    for gone in [screen(), MATERIAL, SMALL] {
        one.remove(0, gone);
    }
    let material = Resource::new(MATERIAL, Kind::MATERIAL, vec![7; 32]).with_imports([Import::handle(OURS, 16)]);
    for new in [object(screen(), &changed), material] {
        one.add(new).unwrap();
    }
    same(ONE, one);

    let words = Bundle::read(out.join(TEXTS)).unwrap();
    let english = Texts::from_bytes(words.require(ENGLISH).unwrap().data().unwrap()).unwrap();
    assert_eq!(
        [1, 2, 9].map(|number| english.get(number)),
        [Some("one of ours"), Some("and another one of them"), Some("und noch ein Text")]
    );
    assert!(words.require(GERMAN).unwrap().same_content(&player.resource(TEXTS, GERMAN)).unwrap());
}

#[test]
fn a_file_goes_by_the_name_that_the_game_has() {
    let player = player();
    let (mut list, line) = everything(&player);
    fs::rename(player.root().join("UI"), player.root().join("moving")).unwrap();
    fs::rename(player.root().join("moving"), player.root().join("Ui")).unwrap();
    list.files.sort_by(|one, next| one.path.cmp(&next.path));
    let (pack, game) = (read(list, &[&[77; 10], &line]), player.game());
    let fit = Fit::of(&pack, &game).unwrap();
    // A new one has the name that the pack gives it. Windows and macOS put it into the same folder, and that's called
    // as the first one says.
    let names: Vec<_> = fit.files().map(|(name, _)| name).collect();
    assert!(names.contains(&"Ui/ONE.BNDL") && names.contains(&NEW), "{names:?}");
}

/// A new picture in the place of one that the game has.
fn shade(player: &Player) -> List {
    let bytes = Made::Bytes {
        kind: Kind::TEXTURE,
        block: Some(0),
        data: vec![Piece::Ours { ours: 32 }],
        imports: vec![],
        graphics: vec![],
    };
    one(player, ONE, PICTURE, vec![], bytes)
}

fn shade_pack(player: &Player) -> Pack {
    read(shade(player), &[&[200; 32]])
}

#[test]
fn a_pack_is_for_one_version() {
    let player = player();
    let pack = shade_pack(&player);
    let player = player.with_version([1, 5, 0, 0]);
    let said = player.refuses(&pack);
    assert!(said.contains("for version 1.0.0.0") && said.contains("yours is 1.5.0.0"), "{said}");
}

#[test]
fn a_game_that_was_changed_is_told_apart() {
    let player = player();
    let pack = shade_pack(&player);
    let mut changed = player.bundle(ONE);
    changed.remove(0, PICTURE);
    changed.add(picture(PICTURE, 6)).unwrap();
    player.put(ONE, &changed);
    let said = player.refuses(&pack);
    assert!(said.starts_with(ONE) && said.contains("another mod") && said.contains("Nothing was written"), "{said}");
    // With what the toolkit leaves behind, it's known what it was.
    fs::create_dir(player.root().join(".mw12")).unwrap();
    assert!(player.refuses(&pack).contains("There are mods in this game"));
    // So it is with what the installer leaves, unless that has all originals in their places.
    fs::remove_dir(player.root().join(".mw12")).unwrap();
    fs::write(player.root().join(zenith_find::MARK), "{}").unwrap();
    assert!(player.refuses(&pack).contains("There are mods in this game"));
    let problems = Fit::of(&pack, &player.game().without_added_mods()).err().unwrap();
    assert!(made_up::said(&problems).contains("another mod"));
    fs::remove_file(player.root().join(ONE)).unwrap();
    assert!(player.refuses(&pack).contains("doesn't have this file"));
}

#[test]
fn a_place_has_to_be_as_it_was() {
    let player = player();
    // The original is as expected in the first file, and the place in the second one isn't.
    let mut list = one(&player, TWO, PICTURE, vec![player.original(ONE, PICTURE)], Made::Copy { of: 0 });
    list.originals.truncate(1);
    list.made = shade(&player).made;
    list.files[0].put[0].was = Some(0);
    let pack = read(list.clone(), &[&[1; 32]]);
    Fit::of(&pack, &player.game()).map_err(|problems| said(&problems)).unwrap();
    let mut two = player.bundle(TWO);
    two.remove(0, PICTURE);
    player.put(TWO, &two);
    assert!(player.refuses(&pack).starts_with(TWO));
    // One that should be empty.
    list.files = vec![change(ONE, vec![put(PICTURE, None, 0)])];
    list.originals.clear();
    assert!(player.refuses(&read(list, &[&[1; 32]])).starts_with(ONE));
}

#[test]
fn a_new_file_isnt_put_over_another() {
    let player = player();
    let (list, line) = everything(&player);
    player.put("UI/fonts/9000500.bndl", &bundle([picture(OURS, 1)]));
    assert!(player.refuses(&read(list, &[&[77; 10], &line])).contains("has one there already"));
}

#[test]
fn all_that_is_in_the_way_is_said_at_once() {
    let player = player();
    let (list, line) = everything(&player);
    let pack = read(list, &[&[77; 10], &line]);
    for file in [ONE, TEXTS] {
        player.put(file, &bundle([picture(OURS, 1)]));
    }
    assert_eq!(player.refuses(&pack).lines().count(), 2);
}

#[test]
fn a_small_original_says_that_it_has_no_sum() {
    let player = player();
    let small = player.original(ONE, SMALL);
    assert_eq!((small.size, &small.sum), (8, &None));
    // One that has enough in it, and no sum: nobody could tell then whether it's the right one.
    let mut list = shade(&player);
    list.originals[0].sum = None;
    assert!(player.refuses(&read(list, &[&[1; 32]])).starts_with(ONE));
    assert!(sum_of(&player.resource(ONE, PICTURE)).unwrap().sum.is_some());
}

#[test]
fn only_an_empty_folder_outside_the_game_is_written_to() {
    let player = player();
    let pack = shade_pack(&player);
    let game = player.game();
    let fit = Fit::of(&pack, &game).map_err(|problems| said(&problems)).unwrap();
    let error = |folder: &str| fit.write(&player.path(folder), |_| Ok(())).unwrap_err().to_string();
    assert!(error("game").contains("in the game's folder"));
    fs::create_dir(player.path("game/empty")).unwrap();
    assert!(error("game/empty").contains("in the game's folder"));
    fs::create_dir_all(player.path("full/of")).unwrap();
    assert!(error("full").contains("isn't empty"));
    assert!(!error("missing").is_empty());
    assert!(files_in(&player.path("full")).is_empty());

    // It can be stopped between two files.
    fs::create_dir(player.path("stopped")).unwrap();
    let stopped = fit.write(&player.path("stopped"), |file| {
        assert_eq!(file, ONE);
        Err(Pack::from_bytes(Vec::new()).unwrap_err())
    });
    assert!(stopped.is_err() && files_in(&player.path("stopped")).is_empty());
}

#[test]
fn there_has_to_be_a_game() {
    let folder = tempfile::tempdir().unwrap();
    assert!(Game::open(folder.path()).err().unwrap().to_string().contains("there's no game"));
}

/// As the file of a screen, which has a part for sounds and starts with the screen.
#[test]
fn a_new_file_has_streams_and_what_it_starts_with() {
    let player = player();
    let (mut list, line) = everything(&player);
    list.made.push(Made::Copy { of: 0 });
    let new = &mut list.files[0];
    new.put[0].stream = 1;
    new.put.push(put(screen(), None, list.made.len() - 1));
    let streams = ["UI", "SOUND", "", ""].map(String::from);
    new.new = Some(NewFile { streams: streams.clone(), default: Some(screen()) });
    let out = player.apply(&read(list, &[&[77; 10], &line]));
    let new = Bundle::read(out.join(NEW)).unwrap();
    assert_eq!((new.flags.bits(), new.default_id, new.default_stream), (0x29, screen(), 0));
    assert_eq!((new.streams, new.trailer.len()), (streams, 0));
}
