//! What no pack may do to a game, whoever made it: sell what's sold separately, or bring a program.

use std::fs;
use std::time::{Duration, Instant};

mod made_up;

use made_up::*;
use serde_json::{Value as Json, json};
use zenith_formats::sold::THE_GAME;
use zenith_formats::states::{StateMachine, Target, Way};
use zenith_formats::{Resource, ResourceId, ResourceType as Kind};
use zenith_pack::{Cause, Fit, Game, List, Made, Pack, Part, Parts, Piece, Place, Step, TakenOut, Within};

const OURS: ResourceId = ResourceId(0x900);

fn set(path: &str, to: Json) -> Step {
    Step::Set { at: path.parse().unwrap(), to }
}

/// Changes an object of the game in its place.
fn steps(player: &Player, file: &str, id: ResourceId, steps: Vec<Step>) -> List {
    one(player, file, id, vec![player.original(file, id)], Made::Fields { of: 0, steps })
}

/// Our own bytes in some place.
fn bytes(player: &Player, file: &str, id: ResourceId, kind: Kind, size: usize) -> List {
    let data = vec![Piece::Ours { ours: size as u32 }];
    one(player, file, id, vec![], Made::Bytes { kind, block: Some(0), data, imports: vec![], graphics: vec![] })
}

#[track_caller]
fn refused(player: &Player, list: List, blocks: &[&[u8]], why: &str) {
    let said = player.refuses(&read(list, blocks));
    assert!(said.contains(why), "{said:?} doesn't say {why:?}");
}

/// One that isn't even held against a game.
#[track_caller]
fn unread(list: List, blocks: &[&[u8]], why: &str) {
    let said = Pack::from_bytes(file(list, blocks)).unwrap_err().to_string();
    assert!(said.contains(why), "{said:?} doesn't say {why:?}");
}

#[test]
fn what_is_free_can_be_changed_and_copied() {
    let player = player();
    let laps = steps(&player, EVENTS, free_event(), vec![set("Laps", json!(9))]);
    player.apply(&read(laps, &[]));
    let again = made_up::player();
    let of = vec![again.original(FREE_CAR, FREE_PAINT)];
    again.apply(&read(one(&again, ONE, OURS, of, Made::Copy { of: 0 }), &[]));
}

#[test]
fn the_list_of_cars_stays() {
    let player = player();
    let list = car_list(&[(FREE, THE_GAME), (SOLD, THE_GAME)]);
    let data = list.data().unwrap();
    unread(bytes(&player, CARS, CAR_LIST, Kind::VEHICLE_LIST, data.len()), &[data], "with a VehicleList");
}

#[test]
fn a_type_about_owning_stays() {
    let player = player();
    let change = steps(&player, EVENTS, unlock(), vec![set("GameChangerID", json!(1))]);
    refused(&player, change, &[], "GameUnlock");
    // Nor with bytes of our own.
    let mut changed = player.resource(EVENTS, unlock()).data().unwrap().to_vec();
    changed[12] ^= 1;
    let made = Made::Bytes {
        kind: Kind::GENESYS_OBJECT,
        block: Some(0),
        data: vec![Piece::Ours { ours: changed.len() as u32 }],
        imports: vec![Piece::Theirs(Within { of: 0, part: Part::Imports, at: 0, size: 16 })],
        graphics: vec![],
    };
    let of = vec![player.original(EVENTS, unlock())];
    refused(&player, one(&player, EVENTS, unlock(), of, made), &[&changed], "GameUnlock");
}

#[test]
fn an_event_stays_with_its_pack() {
    let player = player();
    let free = set("0x2e1d66c7", json!(THE_GAME));
    refused(&player, steps(&player, EVENTS, sold_event(), vec![free.clone()]), &[], "says what it belongs to");
    // Nor as a copy that says something else of itself, whole or in pieces.
    let of = || vec![player.original(EVENTS, sold_event())];
    let copy = Made::Fields { of: 0, steps: vec![free] };
    refused(&player, one(&player, EVENTS, OURS, of(), copy), &[], "sold separately");
    refused(&player, one(&player, EVENTS, OURS, of(), Made::Copy { of: 0 }), &[], "sold separately");
    let piece = Piece::Theirs(Within { of: 0, part: Part::Data, at: 0, size: 4 });
    let piece = Made::Bytes { kind: Kind::TEXTURE, block: None, data: vec![piece], imports: vec![], graphics: vec![] };
    refused(&player, one(&player, EVENTS, OURS, of(), piece), &[], "sold separately");
    // A value out of it, in something that's free.
    let like = Place { of: 1, at: "Laps".parse().unwrap() };
    let laps = Step::SetLike { at: "Laps".parse().unwrap(), like, but: vec![] };
    let mut list = steps(&player, EVENTS, free_event(), vec![laps]);
    list.originals.extend(of());
    refused(&player, list, &[], "sold separately");
}

#[test]
fn what_belongs_to_a_pack_isnt_taken_out() {
    let player = player();
    let mut list = List { originals: vec![player.original(EVENTS, sold_event())], ..list() };
    let mut out = change(EVENTS, vec![]);
    out.take_out = vec![TakenOut { stream: 0, id: sold_event(), was: 0 }];
    list.files = vec![out];
    refused(&player, list, &[], "can't be taken out");
}

#[test]
fn neither_the_state_machine_nor_a_condition_is_taken_out() {
    let player = player();
    player.put(EVENTS, &bundle([text_file(OURS, r#"{"Visible": "Bucket.IsEntitledTo", "Text": "for some"}"#)]));
    for (file, id) in [(TWO, STATES), (EVENTS, OURS)] {
        let mut out = change(file, vec![]);
        out.take_out = vec![TakenOut { stream: 0, id, was: 0 }];
        let list = List { originals: vec![player.original(file, id)], files: vec![out], ..list() };
        refused(&player, list, &[], "can't be taken out");
    }
}

#[test]
fn a_sold_car_stays_in_its_files() {
    let player = player();
    let of = vec![player.original(SOLD_CAR, SOLD_PAINT)];
    refused(&player, one(&player, ONE, OURS, of, Made::Copy { of: 0 }), &[], "sold separately");
}

#[test]
fn nothing_new_leads_to_what_is_sold() {
    let player = player();
    for (what, number) in [("a car", SOLD), ("a pack", 70_000), ("an event", 50_004)] {
        let change = steps(&player, ONE, screen(), vec![set("Parts[GameChangerID=11].Car", json!(number))]);
        let said = player.refuses(&read(change, &[]));
        assert!(said.contains(&format!("leads to {number}")), "{what}: {said}");
    }
    // A free one, and the sold one that was there already.
    let free = vec![set("Parts[GameChangerID=12].Car", json!(FREE)), set("Title", json!("Ours"))];
    player.apply(&read(steps(&player, ONE, screen(), free), &[]));
}

#[test]
fn a_material_doesnt_lead_there_either() {
    let player = player();
    let line = [&SOLD_PAINT.0.to_le_bytes()[..], &(16u32 | 0x8000_0000).to_le_bytes(), &[0; 4]].concat();
    let made = Made::Bytes {
        kind: Kind::MATERIAL,
        block: Some(0),
        data: vec![Piece::Ours { ours: 32 }],
        imports: vec![Piece::Ours { ours: 16 }],
        graphics: vec![],
    };
    let block = [&[7; 32][..], &line].concat();
    refused(&player, one(&player, ONE, MATERIAL, vec![], made), &[&block], "sold separately");
}

#[test]
fn a_condition_stays() {
    let player = player();
    let change = steps(&player, ONE, screen(), vec![set("Parts[GameChangerID=12].Condition", json!(""))]);
    refused(&player, change, &[], "had the condition");
}

#[test]
fn a_type_without_a_name_and_a_new_type_are_refused() {
    let player = player();
    let change = steps(&player, TWO, nameless(), vec![set("GameChangerID", json!(1))]);
    refused(&player, change, &[], "has no name");
    let ty = types().named("Made.Up.GameUnlock").unwrap().to_resource();
    let data = ty.data().unwrap();
    unread(bytes(&player, ONE, OURS, Kind::GENESYS_TYPE, data.len()), &[data], "with a GenesysType");
}

/// Where a state leads is a mod's business, unless it asks what somebody owns.
#[test]
fn only_states_that_ask_stay() {
    let ask = states::behaviour("ENTITLED X", "Made up");
    let mut machine = states::made_up();
    machine.state_mut(states::ITEMS).unwrap().behaviour = ask.id();
    machine.behaviours.push(ask);
    // Nothing leads there, so whoever needs room takes it from here.
    let spare = |length| vec![states::parameter("TEXT", &"x".repeat(length))];
    machine.state_mut(states::TITLE).unwrap().parameters = spare(400);
    let of = |machine: &StateMachine| Resource::new(STATES, Kind::HSM_DATA, machine.to_bytes().unwrap());
    let player = player();
    player.put(TWO, &bundle([of(&machine)]));
    // By hand, because `set_exit` wouldn't lead through an entry that isn't there.
    let leads = |network, state, exit: &str, to| {
        let mut changed = machine.clone();
        changed.state_mut(states::TITLE).unwrap().parameters = spare(1);
        let inside =
            changed.state_mut(network).unwrap().inside.iter_mut().find(|inside| inside.state == state).unwrap();
        inside.exits.iter_mut().find(|one| one.name == states::name(exit)).unwrap().way = to;
        let data = of(&changed).data().unwrap().to_vec();
        read(bytes(&player, TWO, STATES, Kind::HSM_DATA, data.len()), &[&data])
    };
    let said = player.refuses(&leads(states::MENU, states::ITEMS, "RESUME", Way::Nowhere));
    assert!(said.contains("the exit RESUME of state 3"), "{said}");
    player.apply(&leads(states::GAME, states::MENU, "QUIT", states::into(states::DRIVING)));
    refused(&player, bytes(&player, TWO, STATES, Kind::HSM_DATA, 64), &[&[4; 64]], "a state machine of version");
    let nowhere = Target { state: states::DRIVING, entry: states::name("RESUME") };
    let said = player.refuses(&leads(states::GAME, states::MENU, "QUIT", Way::Into(vec![nowhere])));
    assert!(said.contains("through RESUME, which it doesn't have"), "{said}");
}

/// The game has no room for a larger one, and how long the work takes depends on how much is in it. So it isn't read.
#[test]
fn a_state_machine_that_is_larger_than_the_games() {
    let player = player();
    let long = |letters| {
        let mut machine = the_states();
        machine.state_mut(states::MENU).unwrap().label = "x".repeat(letters);
        machine.to_bytes().unwrap()
    };
    let is = the_states().to_bytes().unwrap().len();
    for data in [long(is), vec![4; is + 1], vec![0; 64 << 20]] {
        let pack = read(bytes(&player, TWO, STATES, Kind::HSM_DATA, data.len()), &[&data]);
        let started = Instant::now();
        let said = player.refuses(&pack);
        assert!(said.contains("larger than the game's own state machine"), "{said}");
        assert!(started.elapsed() < Duration::from_secs(10), "{} bytes took {:?}", data.len(), started.elapsed());
    }
}

/// The game's own, or empty.
fn text(text: &str) -> Vec<u8> {
    text_file(OURS, text).data().unwrap().to_vec()
}

#[test]
fn no_script_comes_out_of_a_pack() {
    let player = player();
    for script in ["print('hello')", "", "3", "\"text\"", "{} print('hello')", "\u{1b}Lua", "[[a]] print()"] {
        let data = text(script);
        for (file, id) in [(ONE, SCRIPT), (ONE, WIDGET), (ONE, OURS)] {
            let list = bytes(&player, file, id, Kind::TEXT_FILE, data.len());
            refused(&player, list, &[&data], "a program that would run");
        }
    }
    // One behind the text's end, where nobody looks.
    let hidden = [text("{}"), b"print()".to_vec()].concat();
    let list = bytes(&player, ONE, WIDGET, Kind::TEXT_FILE, hidden.len());
    refused(&player, list, &[&hidden], "a program that would run");
    unread(bytes(&player, ONE, OURS, Kind::LUA_DATA, 40), &[&[1; 40]], "with a LuaData");

    // What a script can do isn't said by a widget, at any depth and whatever it says.
    for field in ["LuaHooks", "LuaModules", "LuaModulesIncluded"] {
        let hash = zenith_formats::NameHash::of(field);
        for json in [
            format!(r#"{{"{field}": ["Pause"]}}"#),
            format!(r#"{{"Parts": [{{"Text": "ours"}}, {{"Script": {{"{field}": null}}}}]}}"#),
            format!(r#"[{{"{hash}": 0}}]"#),
        ] {
            let data = text(&json);
            let list = bytes(&player, ONE, WIDGET, Kind::TEXT_FILE, data.len());
            refused(&player, list, &[&data], "what a script of the game can do");
        }
    }

    // Nor is it hidden behind a second one of the same name.
    let hash = zenith_formats::NameHash::of("Parts");
    for json in [
        r#"{"Parts": {"LuaModules": ["io"]}, "Parts": {"Text": "ours"}}"#.to_owned(),
        r#"{"a": [{"Parts": {"LuaModules": ["io"]}, "Parts": {"Text": "ours"}}]}"#.to_owned(),
        format!(r#"{{"Parts": {{"LuaModules": ["io"]}}, "{hash}": {{"Text": "ours"}}}}"#),
        r#"{"Parts": {"LuaModules": ["io"]}, "P\u0061rts": {"Text": "ours"}}"#.to_owned(),
    ] {
        let data = text(&json);
        let list = bytes(&player, ONE, WIDGET, Kind::TEXT_FILE, data.len());
        refused(&player, list, &[&data], "twice in one object");
    }

    let data = text(r#"{"Text": "ours", "LuaAsset": 1}"#);
    player.apply(&read(bytes(&player, ONE, WIDGET, Kind::TEXT_FILE, data.len()), &[&data]));
}

/// Another game of this engine has places of 64 bits in its lists of texts. This one takes each for two numbers of 32
/// and follows them. The bytes are put together here, so that the test needs nothing that can write such a list.
#[test]
fn no_texts_as_another_game_has_them() {
    let player = player();
    let brings = |data: &[u8]| read(bytes(&player, TEXTS, ENGLISH, Kind::LANGUAGE, data.len()), &[data]);
    // The language, how many texts, where their numbers are and where their places. Then number 1, and its place.
    let numbers: [u32; 11] = [0, 1, 0x18, 0, 0x1C, 0, 1, 0x2C, 0, 5, 0];
    let mut wide = numbers.map(u32::to_le_bytes).concat();
    wide.extend("ours\0".encode_utf16().flat_map(u16::to_le_bytes));
    wide.resize(0x40, 0);
    let said = player.refuses(&brings(&wide));
    assert!(said.starts_with(&format!("{TEXTS}: the pack can't change {ENGLISH} like that: {UNKNOWN}")), "{said}");
    assert!(!said.contains("::"), "{said}");
    // The same in this game's own way.
    player.apply(&brings(texts(ENGLISH, 0, &[(1, "ours")]).data().unwrap()));
}

/// The same if it's the game's own files that are of another one, or of a version that nobody knows yet.
#[test]
fn nor_a_game_as_another_one_is() {
    let laps = |player: &Player| read(steps(player, EVENTS, free_event(), vec![set("Laps", json!(9))]), &[]);
    let says = |player: &Player, pack: &Pack| {
        let game = Game::open(&player.root()).map_err(|error| error.to_string())?;
        Fit::of(pack, &game).map(drop).map_err(|problems| said(&problems))
    };

    let player = player();
    let pack = laps(&player);
    says(&player, &pack).unwrap();
    let path = player.root().join(EVENTS);
    let mut bytes = fs::read(&path).unwrap();
    bytes[4..6].copy_from_slice(&3u16.to_le_bytes());
    fs::write(&path, bytes).unwrap();
    let why = says(&player, &pack).unwrap_err();
    assert!(why.contains(&format!("{EVENTS}: {UNKNOWN}")) && !why.contains("::"), "{why}");

    let player = made_up::player();
    let of = vec![player.original(FREE_CAR, FREE_PAINT)];
    let pack = read(one(&player, ONE, OURS, of, Made::Copy { of: 0 }), &[]);
    says(&player, &pack).unwrap();
    let mut cars = car_list(&[(FREE, THE_GAME)]);
    let mut data = cars.data().unwrap().to_vec();
    data[..4].copy_from_slice(&1016u32.to_le_bytes());
    cars.set_data(data).unwrap();
    player.put(CARS, &made_up::bundle([cars]));
    let why = says(&player, &pack).unwrap_err();
    assert!(why.contains(&format!("{CARS}: {UNKNOWN}")) && !why.contains("::"), "{why}");
}

#[test]
fn a_script_of_the_game_gets_no_more_to_do() {
    let player = player();
    let change = steps(&player, ONE, screen(), vec![set("LuaModules", json!("string,io"))]);
    refused(&player, change, &[], "what a script of the game can do");
}

#[test]
fn what_is_new_says_no_more_about_scripts_than_what_it_is_made_from() {
    // In its place, and as a copy under another number.
    for id in [scripted(), OURS] {
        let with = |steps: Vec<Step>| {
            let player = player();
            let list = one(&player, ONE, id, vec![player.original(ONE, scripted())], Made::Fields { of: 0, steps });
            (player, list)
        };
        let (player, list) = with(vec![set("Volume", json!(3))]);
        player.apply(&read(list, &[]));
        for (field, to) in [
            ("LuaAsset", json!(50_009)),
            ("LuaHooks", json!("Pause,DoRpc")),
            ("LuaHooks", json!("")),
            ("LuaModules", json!("io")),
        ] {
            let (player, list) = with(vec![set(field, to)]);
            refused(&player, list, &[], "what a script of the game can do");
        }
    }
}

#[test]
fn what_is_new_without_an_original_says_nothing_about_scripts() {
    let whole = |object: &zenith_formats::genesys::Struct| {
        let made = made_up::object(OURS, object);
        let parts = Parts::of(&made).unwrap();
        let ours = |bytes: &[u8]| vec![Piece::Ours { ours: bytes.len() as u32 }];
        let (data, imports) = (ours(&parts.data), ours(&parts.imports));
        let made = Made::Bytes { kind: Kind::GENESYS_OBJECT, block: Some(0), data, imports, graphics: vec![] };
        let player = player();
        let list = one(&player, ONE, OURS, vec![], made);
        (player, read(list, &[&[&parts.data[..], &parts.imports].concat()]))
    };
    let (player, pack) = whole(&a_scripted(0, ""));
    player.apply(&pack);
    for object in [a_scripted(50_008, ""), a_scripted(0, "Pause")] {
        let (player, pack) = whole(&object);
        let said = player.refuses(&pack);
        assert!(said.contains("what a script of the game can do"), "{said}");
    }
}

#[test]
fn without_a_list_of_cars_nobody_can_tell() {
    let player = player();
    let car = set("Parts[GameChangerID=12].Car", json!(FREE));
    let pack = read(steps(&player, ONE, screen(), vec![car]), &[]);
    player.put(CARS, &bundle([picture(OURS, 1)]));
    let said = player.refuses(&pack);
    assert!(said.contains("no list of cars"), "{said}");
}

/// Whoever shows a problem says by this what would help, and not by its words.
#[test]
fn each_problem_says_what_it_is_about() {
    let causes = |player: &Player, pack: &Pack| -> Vec<Cause> {
        Fit::of(pack, &player.game()).err().unwrap_or_default().iter().map(|problem| problem.cause).collect()
    };
    let laps = |player: &Player| read(steps(player, EVENTS, free_event(), vec![set("Laps", json!(9))]), &[]);
    let a_text = |player: &Player, words: &str| {
        let data = text(words);
        read(bytes(player, ONE, WIDGET, Kind::TEXT_FILE, data.len()), &[&data])
    };

    let maker = player();
    assert_eq!(causes(&maker, &laps(&maker)), []);
    assert_eq!(causes(&player().with_version([1, 5, 0, 0]), &laps(&maker)), [Cause::Version]);

    // What isn't as in the unchanged game: another file, none, one that can't be read, and one that's there already.
    let changed = |change: &dyn Fn(&Player)| {
        let player = player();
        change(&player);
        causes(&player, &laps(&maker))
    };
    assert_eq!(changed(&|player| player.put(EVENTS, &bundle([picture(OURS, 1)]))), [Cause::Game]);
    assert_eq!(changed(&|player| fs::remove_file(player.root().join(EVENTS)).unwrap()), [Cause::Game]);
    assert_eq!(changed(&|player| fs::write(player.root().join(EVENTS), "nothing").unwrap()), [Cause::Game]);
    let mut brings = one(&maker, ONE, OURS, vec![maker.original(ONE, PICTURE)], Made::Copy { of: 0 });
    brings.files[0].path = "UI/SCREENS2/9000500.BNDL".into();
    brings.files[0].new = Some(zenith_pack::NewFile::default());
    let brings = read(brings, &[]);
    assert_eq!(causes(&maker, &brings), []);
    let other = player();
    other.put("UI/SCREENS2/9000500.BNDL", &bundle([picture(OURS, 1)]));
    assert_eq!(causes(&other, &brings), [Cause::Game]);
    // Not the pack's fault either: the game has lost what tells what's sold separately.
    let car = set("Parts[GameChangerID=12].Car", json!(FREE));
    let leads = read(steps(&maker, ONE, screen(), vec![car]), &[]);
    let without = player();
    without.put(CARS, &bundle([picture(OURS, 1)]));
    assert_eq!(causes(&without, &leads), [Cause::Game]);

    // What the pack brings, in a game that's as it should be.
    for script in ["print('hello')", r#"{"LuaModules": ["io"]}"#] {
        assert_eq!(causes(&maker, &a_text(&maker, script)), [Cause::Script]);
    }
    let more = read(steps(&maker, ONE, screen(), vec![set("LuaModules", json!("string,io"))]), &[]);
    assert_eq!(causes(&maker, &more), [Cause::Script]);
    let sold = set("Parts[GameChangerID=12].Car", json!(SOLD));
    assert_eq!(causes(&maker, &read(steps(&maker, ONE, screen(), vec![sold]), &[])), [Cause::Protected]);
    let copy = one(&maker, ONE, OURS, vec![maker.original(SOLD_CAR, SOLD_PAINT)], Made::Copy { of: 0 });
    assert_eq!(causes(&maker, &read(copy, &[])), [Cause::Protected]);
    let missing = read(steps(&maker, EVENTS, free_event(), vec![set("NoSuchField", json!(9))]), &[]);
    assert_eq!(causes(&maker, &missing), [Cause::Pack]);
    assert!(Cause::Pack.is_refusal() && Cause::Script.is_refusal() && Cause::Protected.is_refusal());
    assert!(!Cause::Game.is_refusal() && !Cause::Version.is_refusal());
}

/// So that nobody repairs a game for the sake of a pack that goes into none.
#[test]
fn a_script_is_found_without_a_game() {
    let player = player();
    let scripts = |words: &str| {
        let data = text(words);
        let pack = read(bytes(&player, ONE, WIDGET, Kind::TEXT_FILE, data.len()), &[&data]);
        pack.scripts()
    };
    for script in ["print('hello')", "", r#"{"LuaModules": ["io"]}"#] {
        let found = scripts(script);
        assert_eq!((found.len(), found[0].cause, found[0].file.as_deref()), (1, Cause::Script, Some(ONE)));
        // In the same words as with one.
        let data = text(script);
        let pack = read(bytes(&player, ONE, WIDGET, Kind::TEXT_FILE, data.len()), &[&data]);
        assert_eq!(player.refuses(&pack), said(&found));
    }
    assert_eq!(scripts(r#"{"Text": "ours"}"#), []);
    // A part of the game's needs the game.
    let of = vec![player.original(ONE, WIDGET)];
    let theirs = Piece::Theirs(Within { of: 0, part: Part::Data, at: 0, size: 4 });
    let data = vec![theirs, Piece::Ours { ours: 9 }];
    let made = Made::Bytes { kind: Kind::TEXT_FILE, block: Some(0), data, imports: vec![], graphics: vec![] };
    assert_eq!(read(one(&player, ONE, OURS, of, made), &[b"print(1) "]).scripts(), []);
}
