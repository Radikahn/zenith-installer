//! A pack laid over a game that has other mods in it: what each of the two keeps, and when they don't go together.

mod made_up;

use made_up::*;
use serde_json::json;
use zenith_formats::genesys::Struct;
use zenith_formats::texts::Texts;
use zenith_formats::{Resource, ResourceId, ResourceType as Kind};
use zenith_pack::{Clash, Fit, InTheWay, List, Made, Pack, Part, Piece, Place, Step, TextStep, Within};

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
    let (unchanged, now) = (player(), modded.game());
    let game = unchanged.game();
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
    assert_eq!(replaced, [Clash { file: ONE.into(), place: Some((0, screen(), Kind::GENESYS_OBJECT)) }]);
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
    let at_the_front = || changed(|object| object.insert(&at("Parts[0]"), part(8_000_001, "", 0)).unwrap());
    let without = || changed(|object| drop(object.remove(&at("Parts[GameChangerID=11]")).unwrap()));
    let turned = || changed(|object| object.field_mut("Parts").unwrap().list_mut().unwrap().swap(0, 2));

    assert!(over(&end, at_the_end(8_000_001)).is_ok());
    let here = Clash { file: ONE.into(), place: Some((0, screen(), Kind::GENESYS_OBJECT)) };
    // The same number for two elements.
    assert_eq!(clash(over(&end, at_the_end(9_000_001))), here);
    for (pack, modded) in [
        (&front, at_the_end(8_000_001)),
        (&end, at_the_front()),
        (&gone, at_the_end(8_000_001)),
        (&end, without()),
        (&end, turned()),
    ] {
        assert_eq!(clash(over(pack, modded)), here);
    }
    // Only one of them did something to it.
    let title = steps(vec![set("Title", json!("A title of ours"))]);
    let (after, _) = over(&title, at_the_front()).unwrap();
    assert_eq!(numbers(&the_screen_in(&after)), [8_000_001, 11, 12, 13]);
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
        let here = Clash { file: ONE.into(), place: Some((0, id, Kind::TEXTURE)) };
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
    let here = Clash { file: FREE_CAR.into(), place: Some((0, PANEL, Kind::RENDERABLE)) };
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
    assert_eq!(clash(over(&pack, modded)), Clash { file: NEW.into(), place: None });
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
