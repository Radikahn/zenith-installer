//! A pack laid over a game that has other mods in it: what each of the two keeps, and when they don't go together.

mod made_up;

use made_up::*;
use serde_json::json;
use zenith_formats::genesys::{Struct, Value};
use zenith_formats::states::{Links, StateMachine};
use zenith_formats::texts::Texts;
use zenith_formats::{Resource, ResourceId, ResourceType as Kind};
use zenith_pack::{Clash, Fit, InTheWay, List, Made, Pack, Part, Piece, Place, Step, TextStep, Why, Within};

fn at(path: &str) -> zenith_formats::genesys::Path {
    path.parse().unwrap()
}

fn set(path: &str, to: serde_json::Value) -> Step {
    Step::Set { at: at(path), to }
}

/// The same game with this in it, by another mod.
fn with(path: &str, resources: impl IntoIterator<Item = Resource>) -> Player {
    let modded = player();
    let mut bundle = modded.bundle(path);
    for resource in resources {
        bundle.remove(0, resource.id());
        bundle.add(resource).unwrap();
    }
    modded.put(path, &bundle);
    modded
}

type Came = Result<(Player, Vec<Clash>), Vec<InTheWay>>;

/// Lays a pack for the unchanged game over another one, and gives that one back as it is then.
fn over(pack: &Pack, modded: Player) -> Came {
    over_these(pack, &player(), modded)
}

fn over_these(pack: &Pack, unchanged: &Player, modded: Player) -> Came {
    let (game, now) = (unchanged.game(), modded.game());
    let fit = Fit::of(pack, &game).unwrap();
    let over = fit.over(&now)?;
    let replaced = over.replaced().to_vec();
    let mut files = Vec::new();
    over.each(
        |_| Ok(()),
        |name, bytes| -> zenith_pack::Result<()> {
            files.push((name.to_owned(), bytes));
            Ok(())
        },
    )
    .unwrap();
    assert_eq!(
        over.files().map(|(name, _)| name).collect::<Vec<_>>(),
        files.iter().map(|(name, _)| name).collect::<Vec<_>>()
    );
    for (name, bytes) in files {
        let path = modded.root().join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }
    Ok((modded, replaced))
}

fn clash(came: Came) -> Clash {
    match came {
        Err(why) => match &why[..] {
            [InTheWay::Clash(clash)] => clash.clone(),
            _ => panic!("{why:?}"),
        },
        Ok(_) => panic!("they go together"),
    }
}

fn steps(steps: Vec<Step>) -> Pack {
    let player = player();
    let originals = vec![player.original(ONE, screen())];
    read(one(&player, ONE, screen(), originals, Made::Fields { of: 0, steps }), &[])
}

fn the_screen_in(player: &Player) -> Struct {
    types().read(&player.resource(ONE, screen())).unwrap()
}

/// The screen as another mod has it.
fn changed(change: impl FnOnce(&mut Struct)) -> Player {
    let mut object = the_screen();
    change(&mut object);
    with(ONE, [object_of(&object)])
}

fn object_of(value: &Struct) -> Resource {
    made_up::object(screen(), value)
}

fn numbers(object: &Struct) -> Vec<i64> {
    let parts = object.field("Parts").unwrap().list().unwrap();
    parts.iter().map(|part| part.object().unwrap().field("GameChangerID").unwrap().int().unwrap()).collect()
}

#[test]
fn over_a_game_without_other_mods_it_is_what_it_was() {
    let pack = steps(vec![set("Title", json!("A title of ours"))]);
    let (after, replaced) = over(&pack, player()).unwrap();
    let alone = player();
    let out = alone.apply(&pack);
    assert!(std::fs::read(out.join(ONE)).unwrap() == std::fs::read(after.root().join(ONE)).unwrap());
    assert_eq!(replaced, []);
    // Once more: it's there already, so no file changes.
    let (unchanged, now) = (player(), after.game());
    let game = unchanged.game();
    assert_eq!(Fit::of(&pack, &game).unwrap().over(&now).unwrap().files().count(), 0);
}

#[test]
fn both_changes_count() {
    let pack = steps(vec![
        set("Title", json!("A title of ours")),
        set("Parts[GameChangerID=11].Car", json!(7)),
        Step::Insert { at: at("Parts"), to: json!({ "GameChangerID": 9_000_001 }) },
    ]);
    let modded = changed(|object| {
        object.set(&at("Parts[GameChangerID=13].Car"), 5i64).unwrap();
        object.insert(&at("Parts"), part(8_000_001, "", 0)).unwrap();
    });
    let (after, replaced) = over(&pack, modded).unwrap();
    let object = the_screen_in(&after);
    assert_eq!(object.field("Title").unwrap().text().unwrap(), "A title of ours");
    assert_eq!(numbers(&object), [11, 12, 13, 8_000_001, 9_000_001]);
    assert_eq!(object.get(&at("Parts[GameChangerID=11].Car")).unwrap().int().unwrap(), 7);
    assert_eq!(object.get(&at("Parts[GameChangerID=13].Car")).unwrap().int().unwrap(), 5);
    assert_eq!(replaced, []);
}

#[test]
fn where_both_set_the_same_the_packs_counts_and_it_is_said() {
    let pack = steps(vec![set("Title", json!("A title of ours"))]);
    let theirs = |title: &'static str| changed(move |object| object.set_field("Title", title).unwrap());
    let (after, replaced) = over(&pack, theirs("Of another mod")).unwrap();
    assert_eq!(the_screen_in(&after).field("Title").unwrap().text().unwrap(), "A title of ours");
    assert_eq!(
        replaced,
        [Clash { file: ONE.into(), place: Some((0, screen(), Kind::GENESYS_OBJECT)), why: Why::Same }]
    );
    // The same by chance, and something else beside it.
    let modded = changed(|object| {
        object.set_field("Title", "A title of ours").unwrap();
        object.insert(&at("Parts"), part(8_000_001, "", 0)).unwrap();
    });
    let (after, replaced) = over(&pack, modded).unwrap();
    assert_eq!((numbers(&the_screen_in(&after)), replaced), (vec![11, 12, 13, 8_000_001], vec![]));
}

#[test]
fn a_list_that_both_changed_is_only_put_together_where_its_certain() {
    let end = steps(vec![Step::Insert { at: at("Parts"), to: json!({ "GameChangerID": 9_000_001 }) }]);
    let front = steps(vec![Step::Insert { at: at("Parts[0]"), to: json!({ "GameChangerID": 9_000_001 }) }]);
    let gone = steps(vec![Step::Remove { at: at("Parts[GameChangerID=11]") }]);
    let at_the_end = |number| changed(move |object| object.insert(&at("Parts"), part(number, "", FREE)).unwrap());
    let at_the_front = |number| changed(move |object| object.insert(&at("Parts[0]"), part(number, "", FREE)).unwrap());
    let without = || changed(|object| drop(object.remove(&at("Parts[GameChangerID=11]")).unwrap()));
    let turned = || changed(|object| object.field_mut("Parts").unwrap().list_mut().unwrap().swap(0, 2));

    assert!(over(&end, at_the_end(8_000_001)).is_ok());
    let here = Clash { file: ONE.into(), place: Some((0, screen(), Kind::GENESYS_OBJECT)), why: Why::Same };
    // The same number for two elements.
    assert_eq!(clash(over(&end, at_the_end(9_000_001))), here);
    for (pack, modded) in [
        (&gone, at_the_end(8_000_001)),
        (&gone, at_the_front(8_000_001)),
        (&end, without()),
        (&front, without()),
        (&end, turned()),
        (&front, turned()),
        // The same number for two elements, wherever they are.
        (&end, at_the_front(9_000_001)),
        (&front, at_the_end(9_000_001)),
    ] {
        assert_eq!(clash(over(pack, modded)), here);
    }
    // Only one of them did something to it.
    let title = steps(vec![set("Title", json!("A title of ours"))]);
    let (after, _) = over(&title, at_the_front(8_000_001)).unwrap();
    assert_eq!(numbers(&the_screen_in(&after)), [8_000_001, 11, 12, 13]);
}

/// As with two items in one menu, each put where its mod wants it.
#[test]
fn what_is_new_between_the_elements_of_a_list_stays_between_them() {
    let new = |number: i64| json!({ "GameChangerID": number });
    let ours = steps(vec![
        Step::Insert { at: at("Parts[1]"), to: new(9_000_001) },
        Step::Insert { at: at("Parts"), to: new(9_000_002) },
        set("Parts[GameChangerID=13].Car", json!(5)),
    ]);
    let theirs = |place: &'static str| {
        changed(move |object| {
            object.insert(&at(place), part(8_000_001, "", 0)).unwrap();
            object.set(&at("Parts[GameChangerID=13].Condition"), "Bucket.IsRaining").unwrap();
        })
    };
    for (place, all) in [
        ("Parts[0]", [8_000_001, 11, 9_000_001, 12, 13, 9_000_002]),
        ("Parts[1]", [11, 8_000_001, 9_000_001, 12, 13, 9_000_002]),
        ("Parts[2]", [11, 9_000_001, 12, 8_000_001, 13, 9_000_002]),
        ("Parts", [11, 9_000_001, 12, 13, 8_000_001, 9_000_002]),
    ] {
        let (after, replaced) = over(&ours, theirs(place)).unwrap();
        let object = the_screen_in(&after);
        assert_eq!((numbers(&object), replaced), (all.to_vec(), vec![]), "{place}");
        assert_eq!(object.get(&at("Parts[GameChangerID=13].Car")).unwrap().int().unwrap(), 5);
        assert_eq!(object.get(&at("Parts[GameChangerID=13].Condition")).unwrap().text().unwrap(), "Bucket.IsRaining");
        // Once more, and nothing is there twice.
        let (again, _) = over(&ours, after).unwrap();
        assert_eq!(numbers(&the_screen_in(&again)), all);
    }
}

/// Right before the last one, nothing stands where another one was: the new one is unknown, and the last one is behind all
/// the old places.
#[test]
fn what_is_new_before_the_last_element_of_a_list() {
    let before = |number: i64| Step::Insert { at: at("Parts[2]"), to: json!({ "GameChangerID": number }) };
    let theirs = || changed(|object| object.insert(&at("Parts[2]"), part(8_000_001, "", FREE)).unwrap());
    let (after, replaced) = over(&steps(vec![before(9_000_001)]), theirs()).unwrap();
    assert_eq!((numbers(&the_screen_in(&after)), replaced), (vec![11, 12, 8_000_001, 9_000_001, 13], vec![]));
    let end = steps(vec![Step::Insert { at: at("Parts"), to: json!({ "GameChangerID": 9_000_001 }) }]);
    let (after, _) = over(&end, theirs()).unwrap();
    assert_eq!(numbers(&the_screen_in(&after)), [11, 12, 8_000_001, 13, 9_000_001]);
}

#[test]
fn the_numbers_of_a_list_belong_together() {
    let pack = |points: serde_json::Value| {
        let player = player();
        let mut bundle = player.bundle(ONE);
        bundle.add(made_up::object(curve(), &a_curve(50_009, &[1.0, 2.0, 3.0, 4.0], ""))).unwrap();
        (player, bundle, points)
    };
    let try_it = |points: serde_json::Value, theirs: &[f32]| {
        let (unchanged, bundle, points) = pack(points);
        unchanged.put(ONE, &bundle);
        let originals = vec![unchanged.original(ONE, curve())];
        let steps = vec![set("Points", points)];
        let pack = read(one(&unchanged, ONE, curve(), originals, Made::Fields { of: 0, steps }), &[]);
        let modded = with(ONE, [made_up::object(curve(), &a_curve(50_009, theirs, ""))]);
        let (game, now) = (unchanged.game(), modded.game());
        let fit = Fit::of(&pack, &game).unwrap();
        fit.over(&now).map(|over| over.replaced().len())
    };
    assert_eq!(try_it(json!([1.0, 2.0, 3.0, 9.0]), &[8.0, 2.0, 3.0, 4.0]), Ok(0));
    assert_eq!(try_it(json!([1.0, 2.0, 3.0, 9.0]), &[1.0, 2.0, 3.0, 8.0]), Ok(1));
    assert!(try_it(json!([1.0, 2.0, 3.0, 4.0, 9.0]), &[1.0, 2.0, 3.0, 4.0, 8.0]).is_err());
}

/// The game goes through a curve from key to key, so one that comes before an earlier one would spoil it.
#[test]
fn the_keys_of_a_curve_stay_in_their_order() {
    let old = [(0.0, 3.0), (4.0, 1.0), (8.0, 2.0)];
    let try_it = |steps: Vec<Step>, theirs: &[(f32, f32)]| {
        let (unchanged, modded) = (player(), player());
        for (player, keys) in [(&unchanged, &old[..]), (&modded, theirs)] {
            let mut bundle = player.bundle(ONE);
            bundle.add(made_up::object(timeline(), &a_timeline(keys))).unwrap();
            player.put(ONE, &bundle);
        }
        let originals = vec![unchanged.original(ONE, timeline())];
        let pack = read(one(&unchanged, ONE, timeline(), originals, Made::Fields { of: 0, steps }), &[]);
        let (after, _) = over_these(&pack, &unchanged, modded).ok()?;
        let object = types().read(&after.resource(ONE, timeline())).unwrap();
        let keys = object.field("Keys").unwrap().list().unwrap().to_vec();
        let time = |key: &Value| key.object().unwrap().field("Time").unwrap().clone();
        Some(keys.iter().map(time).collect::<Vec<_>>())
    };
    let key = |place: &str, time: f32| vec![Step::Insert { at: at(place), to: json!({ "Time": time, "Value": 5.0 }) }];
    let times = |times: &[f32]| Some(times.iter().copied().map(Value::Float).collect::<Vec<_>>());

    let between = [old[0], (2.0, 9.0), old[1], old[2]];
    assert_eq!(try_it(key("Keys[1]", 3.0), &between), times(&[0.0, 2.0, 3.0, 4.0, 8.0]));
    assert_eq!(try_it(key("Keys[2]", 6.0), &between), times(&[0.0, 2.0, 4.0, 6.0, 8.0]));
    assert_eq!(try_it(key("Keys[1]", 1.0), &between), None);
    assert_eq!(try_it(key("Keys[1]", 2.0), &between), None, "two values at one time");
    let late = [old[0], old[1], (5.0, 9.0), old[2]];
    assert_eq!(try_it(key("Keys[2]", 6.0), &late), times(&[0.0, 4.0, 5.0, 6.0, 8.0]));
    let behind = [old[0], old[1], old[2], (10.0, 9.0)];
    assert_eq!(try_it(key("Keys", 12.0), &behind), times(&[0.0, 4.0, 8.0, 10.0, 12.0]));
    assert_eq!(try_it(key("Keys", 9.0), &behind), None);
    // One moves a key past the one that the other has moved.
    let moved = [old[0], (7.0, 1.0), old[2]];
    assert_eq!(try_it(vec![set("Keys[2].Time", json!(5.0))], &moved), None);
    // Where the times are in no order in what's there, nobody can say that there is one.
    let mixed = [old[0], (2.0, 9.0), old[1], old[2], (1.0, 1.0)];
    assert!(try_it(key("Keys[1]", 1.0), &mixed).is_some());
}

/// Two that put something before the last one and change that too: the old one is in neither list any more, and what's new
/// stands where it was.
#[test]
fn an_element_without_a_number_that_both_changed() {
    let old = [(0.0, 3.0), (8.0, 2.0)];
    let try_it = |new: &[(f32, f32)], theirs: &[(f32, f32)]| {
        let (unchanged, modded) = (player(), player());
        for (player, keys) in [(&unchanged, &old[..]), (&modded, theirs)] {
            let mut bundle = player.bundle(ONE);
            bundle.add(made_up::object(timeline(), &a_timeline(keys))).unwrap();
            player.put(ONE, &bundle);
        }
        let originals = vec![unchanged.original(ONE, timeline())];
        let keys: Vec<_> = new.iter().map(|(time, value)| json!({ "Time": time, "Value": value })).collect();
        let steps = vec![set("Keys", json!(keys))];
        let pack = read(one(&unchanged, ONE, timeline(), originals, Made::Fields { of: 0, steps }), &[]);
        let (after, _) = over_these(&pack, &unchanged, modded).ok()?;
        Some(types().read(&after.resource(ONE, timeline())).unwrap() == a_timeline(&[(0.0, 3.0), (9.0, 5.0)]))
    };
    let [one, other] = [[old[0], (4.0, 7.0), (8.0, 5.0)], [old[0], (5.0, 6.0), (9.0, 2.0)]];
    let changed = [old[0], (8.0, 5.0)];
    for (first, second) in [(&one[..], &other[..]), (&one, &changed), (&other, &changed)] {
        assert_eq!(try_it(first, second), None);
        assert_eq!(try_it(second, first), None);
    }
    // Where neither has grown, its place is enough.
    let (time, value) = ([old[0], (9.0, 2.0)], [old[0], (8.0, 5.0)]);
    assert_eq!(try_it(&time, &value), Some(true));
    assert_eq!(try_it(&value, &time), Some(true));
}

#[test]
fn texts_go_by_their_numbers() {
    let words = |steps: Vec<TextStep>| {
        let player = player();
        let originals = vec![player.original(TEXTS, ENGLISH)];
        read(one(&player, TEXTS, ENGLISH, originals, Made::Texts { of: 0, steps }), &[])
    };
    let ours = |number, text: &str| TextStep::Ours { number, text: text.into() };
    let modded = || {
        let theirs = texts(ENGLISH, 0, &[(1, "of another mod"), (2, "and another one of them"), (8, "a new one")]);
        with(TEXTS, [theirs])
    };
    let (after, replaced) = over(&words(vec![ours(2, "ours"), ours(9, "ours too")]), modded()).unwrap();
    let there = Texts::from_bytes(after.resource(TEXTS, ENGLISH).data().unwrap()).unwrap();
    let all: Vec<_> = there.iter().collect();
    assert_eq!(all, [(1, "of another mod"), (2, "ours"), (8, "a new one"), (9, "ours too")]);
    assert_eq!(replaced, []);
    let (_, replaced) = over(&words(vec![ours(1, "ours")]), modded()).unwrap();
    assert_eq!(replaced.len(), 1);
    // A text that the game doesn't have belongs to the other mod.
    assert_eq!(clash(over(&words(vec![ours(8, "ours")]), modded())).file, TEXTS);
}

fn shade(id: ResourceId, shade: &[u8; 32]) -> (Pack, Resource) {
    let player = player();
    let bytes = Made::Bytes {
        kind: Kind::TEXTURE,
        block: Some(0),
        data: vec![Piece::Ours { ours: 32 }],
        imports: vec![],
        graphics: vec![],
    };
    (read(one(&player, ONE, id, vec![], bytes), &[shade]), Resource::new(id, Kind::TEXTURE, shade.to_vec()))
}

#[test]
fn a_picture_belongs_to_one_of_them() {
    let new = ResourceId(0x900);
    for id in [PICTURE, new] {
        let (pack, same) = shade(id, &[4; 32]);
        assert!(over(&pack, player()).is_ok());
        assert!(over(&pack, with(ONE, [same])).unwrap().1.is_empty(), "it's there already");
        let here = Clash { file: ONE.into(), place: Some((0, id, Kind::TEXTURE)), why: Why::Same };
        assert_eq!(clash(over(&pack, with(ONE, [picture(id, 9)]))), here);
    }
    // Another mod has taken it out.
    let modded = player();
    let mut bundle = modded.bundle(ONE);
    bundle.remove(0, PICTURE);
    modded.put(ONE, &bundle);
    assert_eq!(clash(over(&shade(PICTURE, &[4; 32]).0, modded)).file, ONE);
}

/// A pack that repairs a car's model, with this for its material. It can bring a new material as well, which points there.
fn repairs(material: ResourceId, other: Option<(ResourceId, ResourceId)>) -> Pack {
    let player = player();
    let within = |part, size| Within { of: 0, part, at: 0, size };
    let line = |to: ResourceId| [&to.0.to_le_bytes()[..], &(0x8000_0010_u32).to_le_bytes(), &[0; 4]].concat();
    let model = Made::Bytes {
        kind: Kind::RENDERABLE,
        block: Some(0),
        data: vec![Piece::Theirs(within(Part::Data, 48))],
        imports: vec![Piece::Ours { ours: 16 }],
        graphics: vec![Piece::Changed { changed: within(Part::Graphics, 64), bytes: 4 }],
    };
    // Which bytes are others, and then those.
    let block = [&line(material)[..], &[0, 0, 0, 0, 0, 0, 0, 0xF0], &[0; 4]].concat();
    let mut list = one(&player, FREE_CAR, PANEL, vec![player.original(FREE_CAR, PANEL)], model);
    let Some((id, to)) = other else { return read(list, &[&block]) };
    let (data, imports) = (vec![Piece::Ours { ours: 32 }], vec![Piece::Ours { ours: 16 }]);
    list.made.push(Made::Bytes { kind: Kind::MATERIAL, block: Some(1), data, imports, graphics: vec![] });
    list.files[0].put.push(put(id, None, 1));
    read(list, &[&block, &[vec![1; 32], line(to)].concat()])
}

/// Whoever builds a car repairs its models too, and a mod with other wheels has taken some of those out.
#[test]
fn a_repair_of_what_is_gone_is_left_out() {
    let without = || {
        let modded = player();
        let mut bundle = modded.bundle(FREE_CAR);
        bundle.remove(0, PANEL);
        modded.put(FREE_CAR, &bundle);
        modded
    };
    let here = Clash { file: FREE_CAR.into(), place: Some((0, PANEL, Kind::RENDERABLE)), why: Why::Same };
    let new = ResourceId(0x901);
    let (came, _) = over(&repairs(MATERIAL, Some((new, PICTURE))), player()).unwrap();
    assert!(came.resource(FREE_CAR, PANEL).same_content(&panel(0, MATERIAL)).unwrap());
    let (came, replaced) = over(&repairs(MATERIAL, Some((new, PICTURE))), without()).unwrap();
    let bundle = came.bundle(FREE_CAR);
    assert!(bundle.get(PANEL).is_none() && bundle.get(new).is_some() && replaced.is_empty());
    // It's all that the pack does, or what else comes needs the model, or the pack changes more of it.
    assert_eq!(clash(over(&repairs(MATERIAL, None), without())), here);
    assert_eq!(clash(over(&repairs(MATERIAL, Some((new, PANEL))), without())), here);
    assert_eq!(clash(over(&repairs(new, Some((new, PICTURE))), without())), here);
}

/// Another mod has repaired the same model, and changed nothing else of it.
#[test]
fn what_is_partly_there_already() {
    let new = ResourceId(0x901);
    let pack = repairs(new, Some((new, PICTURE)));
    let (came, replaced) = over(&pack, with(FREE_CAR, [panel(0, MATERIAL)])).unwrap();
    assert!(came.resource(FREE_CAR, PANEL).same_content(&panel(0, new)).unwrap() && replaced.is_empty());
    // Here the other one has a material of its own on it, or other corners.
    for other in [panel(0, PICTURE), panel(3, MATERIAL)] {
        assert_eq!(clash(over(&pack, with(FREE_CAR, [other]))).place, Some((0, PANEL, Kind::RENDERABLE)));
    }
}

#[test]
fn a_new_file_that_another_mod_has_brought() {
    const NEW: &str = "UI/FONTS/9000500.BNDL";
    let player = player();
    let mut new = change(NEW, vec![put(PICTURE, None, 0)]);
    new.new = Some(zenith_pack::NewFile::default());
    let originals = vec![player.original(ONE, PICTURE)];
    let pack = read(List { originals, made: vec![Made::Copy { of: 0 }], files: vec![new], ..list() }, &[]);
    assert!(over(&pack, made_up::player()).unwrap().0.root().join(NEW).is_file());
    let modded = made_up::player();
    modded.put(NEW, &bundle([picture(PICTURE, 1)]));
    assert_eq!(clash(over(&pack, modded)), Clash { file: NEW.into(), place: None, why: Why::Same });
}

/// What each of them does alone may be fine.
#[test]
fn what_comes_of_both_is_asked_again() {
    let like = Place { of: 0, at: at("Parts[GameChangerID=11]") };
    let but = vec![set("GameChangerID", json!(9_000_001))];
    let pack = steps(vec![Step::InsertLike { at: at("Parts"), like, but }]);
    let (after, _) = over(&pack, changed(|object| object.set_field("Title", "Of another mod").unwrap())).unwrap();
    assert_eq!(numbers(&the_screen_in(&after)), [11, 12, 13, 9_000_001]);
}

#[test]
fn a_game_can_be_looked_at_as_it_would_be() {
    let (unchanged, one) = (player(), player());
    let mut game = unchanged.game();
    let modded = changed(|object| object.set_field("Title", "Of another mod").unwrap());
    game.types_in(ONE).unwrap();
    game.put("ui/one.bndl", Some(modded.root().join(ONE)));
    let there = game.resource(ONE, 0, screen()).unwrap().unwrap();
    assert!(there.same_content(&modded.resource(ONE, screen())).unwrap());
    game.put(ONE, Some(one.root().join(ONE)));
    assert!(game.resource(ONE, 0, screen()).unwrap().unwrap().same_content(&one.resource(ONE, screen())).unwrap());
    game.put(ONE, None);
    assert_eq!(game.spelled(ONE), None);
    game.put("UI/NEW.BNDL", Some(one.root().join(ONE)));
    assert_eq!(game.spelled("ui/new.bndl"), Some("UI/NEW.BNDL"));
}

// ---- the state machine --------------------------------------------------------------------------

/// Lays one pack after the other over the made-up game.
fn all_of(packs: &[&Pack]) -> Result<StateMachine, InTheWay> {
    let unchanged = player();
    let game = unchanged.game();
    let modded = player();
    for pack in packs {
        let now = modded.game();
        let fit = Fit::of(pack, &game).unwrap();
        let over = fit.over(&now).map_err(|mut why| why.remove(0))?;
        assert_eq!(over.replaced(), [], "nobody wins here, so there's nothing to tell");
        let mut files = Vec::new();
        let keep = |name: &str, bytes| -> zenith_pack::Result<()> {
            files.push((name.to_owned(), bytes));
            Ok(())
        };
        over.each(|_| Ok(()), keep).unwrap();
        for (name, bytes) in files {
            std::fs::write(modded.root().join(name), bytes).unwrap();
        }
    }
    Ok(StateMachine::from_bytes(modded.resource(TWO, STATES).data().unwrap()).unwrap())
}

#[track_caller]
fn dont_go_together(packs: &[&Pack], why: Why) {
    let clash = Clash { file: TWO.into(), place: Some((0, STATES, Kind::HSM_DATA)), why };
    assert_eq!(all_of(packs).unwrap_err(), InTheWay::Clash(clash));
}

#[test]
fn two_packs_with_a_screen_each() {
    let (one, other) = (a_screen_called("ONE"), a_screen_called("OTHER"));
    for packs in [[&one, &other], [&other, &one]] {
        let both = all_of(&packs).unwrap();
        for called in ["ONE", "OTHER"] {
            let state = both.states.iter().find(|state| state.label == called).unwrap();
            assert_eq!(Links::new(&both).to(state.number)[0].through, states::name(called));
        }
        assert!(both.to_bytes().unwrap().len() <= the_states().to_bytes().unwrap().len());
        assert_eq!(all_of(&[packs[0], packs[1], packs[0]]).unwrap(), both, "it's there already");
    }
    // Only an exit takes no place.
    let exit = leading(states::GAME, states::MENU, "QUIT", states::into(states::DRIVING));
    all_of(&[&one, &exit, &other]).unwrap();
}

#[test]
fn why_two_packs_with_states_dont_go_together() {
    let quit = |to| leading(states::GAME, states::MENU, "QUIT", states::into(to));
    dont_go_together(&[&quit(states::DRIVING), &quit(states::SIGN_IN)], Why::Leads);
    let one = a_screen_called("ONE");
    // The menu with the item isn't opened any more.
    let gone = leading(states::GAME, states::DRIVING, "PAUSE", states::into(states::DRIVING));
    dont_go_together(&[&gone, &one], Why::Lost);
    dont_go_together(&[&one, &gone], Why::Lost);
    // There are two places, and the one around them that is taken last. That one has no text to make room with.
    let [other, third, fourth] = ["OTHER", "THIRD", "FOURTH"].map(a_screen_called);
    dont_go_together(&[&one, &other, &third, &fourth], Why::NoRoom);
    let label =
        |label: &'static str| of_states(label, |machine| machine.state_mut(states::MENU).unwrap().label = label.into());
    dont_go_together(&[&label("One"), &label("Other")], Why::Same);
}
