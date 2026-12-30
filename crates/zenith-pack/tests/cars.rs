//! A car that gets a part of the maker's own, and packs that try to break one with it.

mod made_up;
mod made_up_models;

use std::fs;

use made_up::*;
use made_up_models::{ELEMENTS, PAINT, STRIDE, corners, descriptor, good, model, states, strip};
use zenith_formats::sold::THE_GAME;
use zenith_formats::{Bundle, Import, Resource, ResourceId, ResourceType as Kind};
use zenith_pack::{
    Cause, Fit, Game, InTheWay, List, MOST_ADDED, Made, OtherCorners, Pack, Part, Parts, Piece, Put, TakenOut, Why,
    Within,
};

const SHADERS: &str = "SHADERS.BNDL";
const SHADER: ResourceId = ResourceId(0x902);
/// Another one that reads the same of a corner, and one that reads something else.
const LIKE_IT: ResourceId = ResourceId(0x903);
const UNLIKE_IT: ResourceId = ResourceId(0x904);
const LAYOUT: ResourceId = ResourceId(3);
const OTHER_LAYOUT: ResourceId = ResourceId(4);
/// The car's list of its parts, which leads to the first of these, and that one to the second.
const PARTS: ResourceId = ResourceId(0x910);
const RIM: ResourceId = ResourceId(2);
const RIM_NEAR: ResourceId = ResourceId(1);
/// What the pack brings: a rim with its paint, and what's drawn of it when.
const OUR_RIM: ResourceId = ResourceId(0x920);
const OUR_RIM_NEAR: ResourceId = ResourceId(0x921);
const OUR_PAINT: ResourceId = ResourceId(0x922);

fn painted(id: ResourceId, shader: ResourceId) -> Resource {
    Resource::new(id, Kind::MATERIAL, vec![id.0 as u8; 32]).with_imports([Import::pointer(shader, 8)])
}

fn shader(id: ResourceId, layout: ResourceId) -> Resource {
    Resource::new(id, Kind::SHADER, vec![0; 160]).with_imports([Import::pointer(layout, 156)])
}

fn parts(rim: ResourceId) -> Resource {
    let ways = [Import::pointer(rim, 8), Import::pointer(PAINT, 24)];
    Resource::new(PARTS, Kind::GRAPHICS_SPEC, vec![3; 64]).with_imports(ways)
}

fn our_model(material: ResourceId) -> Resource {
    let mut model = model(&[(strip(&[0, 1, 2]), corners(3))]);
    model.set_imports(vec![Import::pointer(material, 0x50)]).unwrap();
    model.copy_as(OUR_RIM_NEAR)
}

fn our_states(near: ResourceId) -> Resource {
    states([near.0; 3]).copy_as(OUR_RIM)
}

fn somebody() -> Player {
    let player = player();
    let other = descriptor(&ELEMENTS, STRIDE + 4).copy_as(OTHER_LAYOUT);
    let shaders = [shader(SHADER, LAYOUT), shader(LIKE_IT, LAYOUT), shader(UNLIKE_IT, OTHER_LAYOUT)];
    player.put(SHADERS, &bundle(shaders.into_iter().chain([descriptor(&ELEMENTS, STRIDE), other])));
    for path in [FREE_CAR, SOLD_CAR] {
        let mut car = player.bundle(path);
        for part in [good(), states([RIM_NEAR.0; 3]), parts(RIM), painted(PAINT, SHADER)] {
            car.add(part).unwrap();
        }
        player.put(path, &car);
    }
    player
}

/// All of a resource as the pack's own bytes.
fn ours(new: &Resource, block: usize) -> (Made, Vec<u8>) {
    let Parts { data, imports, graphics } = Parts::of(new).unwrap();
    let piece = |bytes: &[u8]| -> Vec<Piece> {
        let size = bytes.len() as u32;
        if size == 0 { vec![] } else { vec![Piece::Ours { ours: size }] }
    };
    let whole = [&data[..], &imports, &graphics].concat();
    let (data, imports, graphics) = (piece(&data), piece(&imports), piece(&graphics));
    let made = match new.kind() {
        Kind::RENDERABLE => Made::Model { block, data, imports, graphics },
        kind => Made::Bytes { kind, block: Some(block), data, imports, graphics },
    };
    (made, whole)
}

/// A pack with all of these in this file, in the place of whatever is there.
fn with(player: &Player, path: &str, new: &[Resource]) -> Pack {
    let there = player.bundle(path);
    let (mut list, mut blocks) = (list(), Vec::new());
    let mut puts = Vec::new();
    for (n, new) in new.iter().enumerate() {
        let (made, block) = ours(new, n);
        list.made.push(made);
        blocks.push(block);
        let was = there.get(new.id()).map(|_| {
            list.originals.push(player.original(path, new.id()));
            list.originals.len() - 1
        });
        puts.push(put(new.id(), was, n));
    }
    list.files = vec![change(path, puts)];
    read(list, &blocks.iter().map(Vec::as_slice).collect::<Vec<_>>())
}

const ANOTHER_CAR: &str = "VEHICLES/VEH_60002_HI.BNDL";

/// One more car that everybody has, the same as the first.
fn with_another_car(player: &Player) {
    player.put(CARS, &bundle([car_list(&[(FREE, THE_GAME), (FREE + 1, THE_GAME), (SOLD, 70_000)])]));
    player.put(ANOTHER_CAR, &player.bundle(FREE_CAR));
}

/// A pack with something for each of the two cars. What the second gets is new there.
fn in_two(player: &Player, first: &[Resource], second: &[Resource]) -> Pack {
    let mut list = with(player, FREE_CAR, first).list().clone();
    let mut blocks: Vec<_> = first.iter().map(|new| ours(new, 0).1).collect();
    let mut puts = Vec::new();
    for new in second {
        let (made, block) = ours(new, blocks.len());
        puts.push(put(new.id(), None, list.made.len()));
        list.made.push(made);
        blocks.push(block);
    }
    list.files.push(change(ANOTHER_CAR, puts));
    read(list, &blocks.iter().map(Vec::as_slice).collect::<Vec<_>>())
}

fn a_design() -> Vec<Resource> {
    vec![our_model(OUR_PAINT), our_states(OUR_RIM_NEAR), parts(OUR_RIM), painted(OUR_PAINT, SHADER)]
}

#[track_caller]
fn refused(new: &[Resource], why: &str) {
    let player = somebody();
    let said = player.refuses(&with(&player, FREE_CAR, new));
    assert!(said.contains(why), "{said:?} doesn't say {why:?}");
}

#[test]
fn a_car_gets_somebodys_own_rim() {
    let player = somebody();
    let pack = with(&player, FREE_CAR, &a_design());
    assert_eq!((pack.list().form(), pack.file()[8]), (2, 2));
    let out = player.apply(&pack);
    let mut wanted = player.bundle(FREE_CAR);
    wanted.remove(0, PARTS);
    for new in a_design() {
        wanted.add(new).unwrap();
    }
    assert!(fs::read(out.join(FREE_CAR)).unwrap() == wanted.to_bytes().unwrap());
}

#[test]
fn what_a_model_leads_to_is_there_and_is_what_the_game_expects() {
    let gone = ResourceId(0x999);
    let mut design = a_design();
    design[0] = our_model(gone);
    refused(&design, "has no Material with that number");
    // A picture isn't what a surface is made of.
    design[0] = our_model(FREE_PAINT);
    refused(&design, "has no Material with that number");
    design = a_design();
    for near in [gone, OUR_PAINT] {
        design[1] = our_states(near);
        refused(&design, "has no Renderable with that number");
    }
    design = a_design();
    for rim in [gone, OUR_PAINT, OUR_RIM_NEAR] {
        design[2] = parts(rim);
        refused(&design, "has no Model with that number");
    }
    design = a_design();
    for shader in [gone, FREE_PAINT] {
        design[3] = painted(OUR_PAINT, shader);
        refused(&design, "is stored");
    }
    // The game's own are for its own models: another mod could change them.
    refused(&[our_model(PAINT)], "isn't from the pack");
}

/// The game takes the shader from one place in a material. One that lies anywhere else says nothing.
#[test]
fn a_material_has_one_shader_where_the_game_looks_for_it() {
    let mut design = a_design();
    let paint = painted(OUR_PAINT, SHADER);
    for ways in [
        vec![Import::pointer(SHADER, 16)],
        vec![Import::pointer(UNLIKE_IT, 8), Import::pointer(SHADER, 16)],
        vec![Import::pointer(SHADER, 8), Import::pointer(UNLIKE_IT, 16)],
    ] {
        design[3] = paint.clone().with_imports(ways);
        refused(&design, "is stored");
    }
    design[3] = painted(OUR_PAINT, UNLIKE_IT);
    let player = somebody();
    let said = player.refuses(&with(&player, FREE_CAR, &design));
    assert!(said.contains("corners"), "{said}");
}

/// The corners are read as the game's shader says. So no pack brings another one along for them.
#[test]
fn the_shader_is_the_games_own() {
    let player = somebody();
    for id in [SHADER, LAYOUT] {
        let made = with(&player, FREE_CAR, &a_design());
        let mut list = made.list().clone();
        // As the game has it, only that it's the pack that puts it somewhere.
        list.originals.push(player.original(SHADERS, id));
        list.made.push(Made::Copy { of: list.originals.len() - 1 });
        list.files.push(change(ONE, vec![put(id, None, list.made.len() - 1)]));
        list.files.sort_by(|one, other| one.path.cmp(&other.path));
        let blocks: Vec<_> = a_design().iter().map(|new| ours(new, 0).1).collect();
        let said = player.refuses(&read(list, &blocks.iter().map(Vec::as_slice).collect::<Vec<_>>()));
        assert!(said.contains("a shader of the game's own"), "{said}");
    }
}

/// Whatever way a model gets into a car's file with a part of somebody's own.
#[test]
fn no_model_gets_past_the_check() {
    let player = somebody();
    let game = player.original(FREE_CAR, RIM_NEAR);
    let whole = |part: Part, size: u64| vec![Piece::Theirs(Within { of: 0, part, at: 0, size: size as u32 })];
    let near = player.resource(FREE_CAR, RIM_NEAR);
    // The game's own model, with this paint on it instead of its own. One pack says so, the other copies it.
    let painted_with = |paint: ResourceId| {
        let ways: Vec<_> = near.imports().unwrap().iter().map(|way| Import::pointer(paint, way.offset)).collect();
        let imports = Parts::of(&near.clone().with_imports(ways)).unwrap().imports;
        let made = Made::Bytes {
            kind: Kind::RENDERABLE,
            block: Some(3),
            data: whole(Part::Data, near.data().unwrap().len() as u64),
            imports: vec![Piece::Ours { ours: imports.len() as u32 }],
            graphics: whole(Part::Graphics, near.graphics().unwrap().len() as u64),
        };
        (made, imports.to_vec())
    };
    let pack = |shader: ResourceId, (made, block): (Made, Vec<u8>)| {
        let design = [our_states(OUR_RIM_NEAR), parts(OUR_RIM), painted(OUR_PAINT, shader)];
        let mut list = with(&player, FREE_CAR, &design).list().clone();
        let mut blocks: Vec<_> = design.iter().map(|new| ours(new, 0).1).collect();
        // What it was made from comes first.
        for put in &mut list.files[0].put {
            put.was = put.was.map(|was| was + 1);
        }
        list.originals.insert(0, game.clone());
        if matches!(made, Made::Bytes { .. }) {
            blocks.push(block);
        }
        list.made.push(made);
        list.files[0].put.push(put(OUR_RIM_NEAR, None, 3));
        list.files[0].put.sort_by_key(|put| put.id);
        read(list, &blocks.iter().map(Vec::as_slice).collect::<Vec<_>>())
    };
    for good in [
        pack(SHADER, painted_with(OUR_PAINT)),
        pack(LIKE_IT, painted_with(OUR_PAINT)),
        pack(SHADER, (Made::Copy { of: 0 }, vec![])),
    ] {
        Fit::of(&good, &player.game()).map(drop).map_err(|problems| said(&problems)).unwrap();
    }
    let said = player.refuses(&pack(UNLIKE_IT, painted_with(OUR_PAINT)));
    assert!(said.contains("wants other corners"), "{said}");
    let said = player.refuses(&pack(SHADER, painted_with(ResourceId(0x999))));
    assert!(said.contains("has no Material with that number"), "{said}");
}

/// Form 1 lets a model of the game's have any material, and whoever makes a pack is told if it's one for other corners.
#[test]
fn a_material_for_other_corners_is_named() {
    let player = somebody();
    let game = player.game();
    let near = player.resource(FREE_CAR, RIM_NEAR);
    let painted_with = |paint: ResourceId| {
        let ways: Vec<_> = near.imports().unwrap().iter().map(|way| Import::pointer(paint, way.offset)).collect();
        near.clone().with_imports(ways)
    };
    let whole = |part: Part, size: usize| vec![Piece::Theirs(Within { of: 0, part, at: 0, size: size as u32 })];
    for (shader, is_told) in [(SHADER, false), (LIKE_IT, false), (UNLIKE_IT, true)] {
        let imports = Parts::of(&painted_with(OUR_PAINT)).unwrap().imports;
        let model = Made::Bytes {
            kind: Kind::RENDERABLE,
            block: Some(0),
            data: whole(Part::Data, near.data().unwrap().len()),
            imports: vec![Piece::Ours { ours: imports.len() as u32 }],
            graphics: whole(Part::Graphics, near.graphics().unwrap().len()),
        };
        let (paint, block) = ours(&painted(OUR_PAINT, shader), 1);
        let mut list = one(&player, FREE_CAR, RIM_NEAR, vec![player.original(FREE_CAR, RIM_NEAR)], model);
        list.made.push(paint);
        list.files = vec![change(FREE_CAR, vec![put(RIM_NEAR, Some(0), 0), put(OUR_PAINT, None, 1)])];
        assert_eq!(list.form(), 1);
        let pack = read(list, &[&imports, &block]);
        let told = Fit::of(&pack, &game).map_err(|problems| said(&problems)).unwrap().other_corners().unwrap();
        let expected = OtherCorners { file: FREE_CAR.into(), model: RIM_NEAR, material: OUR_PAINT };
        assert_eq!(told, if is_told { vec![expected] } else { vec![] });

        // The same number, and something else behind it.
        let pack = with(&player, FREE_CAR, &[painted(PAINT, shader)]);
        let told = Fit::of(&pack, &game).map_err(|problems| said(&problems)).unwrap().other_corners().unwrap();
        let expected = OtherCorners { file: FREE_CAR.into(), model: RIM_NEAR, material: PAINT };
        assert_eq!(told, if is_told { vec![expected] } else { vec![] });
    }
}

/// What another mod has brought stays as it's meant, whatever a pack does to what it hangs on. Each of these packs is
/// fine by itself.
#[test]
fn two_that_only_do_harm_together_are_refused() {
    let unchanged = somebody();
    let game = unchanged.game();
    // The first one has its model painted with one of the game's, which it changed. No pack does that any more, but
    // whatever else puts mods into a game may.
    let paint = |shader: ResourceId| {
        let paint = Resource::new(PAINT, Kind::MATERIAL, vec![77; 32]);
        paint.with_imports([Import::pointer(shader, 8)])
    };
    let first = [our_model(PAINT), our_states(OUR_RIM_NEAR), parts(OUR_RIM), paint(SHADER)];
    let modded = somebody();
    let mut car = modded.bundle(FREE_CAR);
    for new in first {
        car.remove(new.stream(), new.id());
        car.add(new).unwrap();
    }
    modded.put(FREE_CAR, &car);
    let now = modded.game();

    let ways = shader(SHADER, LAYOUT).imports().unwrap().to_vec();
    let darker = Resource::new(SHADER, Kind::SHADER, vec![1; 160]).with_imports(ways);
    let of_shader = |shader: Resource| with(&unchanged, SHADERS, &[shader]);
    let against = |pack: &Pack, now: &Game| {
        let fit = Fit::of(pack, &game).map_err(|problems| said(&problems)).unwrap();
        fit.over(now).map(drop)
    };
    for (pack, is_fine) in [
        (with(&unchanged, FREE_CAR, &[paint(LIKE_IT)]), true),
        (with(&unchanged, FREE_CAR, &[paint(UNLIKE_IT)]), false),
        (of_shader(darker), true),
        (of_shader(shader(SHADER, OTHER_LAYOUT)), false),
    ] {
        assert_eq!(pack.list().form(), 1);
        // The game's own models are painted with it too, and in form 1 that's the maker's to know.
        against(&pack, &unchanged.game()).unwrap();
        match against(&pack, &now) {
            Ok(()) => assert!(is_fine),
            Err(in_the_way) => {
                assert!(!is_fine, "{in_the_way:?}");
                let [InTheWay::Clash(clash)] = &in_the_way[..] else { panic!("{in_the_way:?}") };
                assert_eq!(clash.place, Some((0, OUR_RIM_NEAR, Kind::RENDERABLE)));
                assert!(matches!(&clash.why, Why::Refused(why) if why.contains("another mod")), "{clash:?}");
            }
        }
    }
    // The other way round, the second one's model would come under a paint that isn't as it was.
    let modded = somebody();
    let mut shaders = modded.bundle(SHADERS);
    shaders.remove(0, SHADER);
    shaders.add(shader(SHADER, OTHER_LAYOUT)).unwrap();
    modded.put(SHADERS, &shaders);
    assert!(against(&with(&unchanged, FREE_CAR, &a_design()), &modded.game()).is_err());
}

/// The car with something of another mod's put into the list of its parts, which leads to this.
fn with_more_in_the_list(leads: ResourceId) -> Player {
    let modded = somebody();
    let mut car = modded.bundle(FREE_CAR);
    let mut data = vec![3; 64];
    data.splice(24..24, *b"of theirs, 16 b.");
    let ways = [Import::pointer(RIM, 8), Import::pointer(leads, 28), Import::pointer(PAINT, 40)];
    car.remove(0, PARTS);
    car.add(Resource::new(PARTS, Kind::GRAPHICS_SPEC, data).with_imports(ways)).unwrap();
    car.add(painted(ResourceId(0x960), SHADER)).unwrap();
    modded.put(FREE_CAR, &car);
    modded
}

#[test]
fn a_rim_goes_over_a_list_that_another_mod_has_added_to() {
    let unchanged = somebody();
    let game = unchanged.game();
    let came = |pack: &Pack, modded: &Player| -> Result<Bundle, Vec<InTheWay>> {
        let now = modded.game();
        let fit = Fit::of(pack, &game).map_err(|problems| said(&problems)).unwrap();
        let (over, mut file) = (fit.over(&now)?, None);
        let take = |_: &str, bytes: Vec<u8>| -> zenith_pack::Result<()> {
            file = Some(Bundle::from_bytes(bytes).unwrap());
            Ok(())
        };
        over.each(|_| Ok(()), take).unwrap();
        Ok(file.unwrap())
    };
    let theirs = ResourceId(0x960);
    let (pack, modded) = (with(&unchanged, FREE_CAR, &a_design()), with_more_in_the_list(theirs));
    let car = came(&pack, &modded).unwrap();
    let (list, was) = (car.get(PARTS).unwrap(), modded.bundle(FREE_CAR));
    assert_eq!(list.data().unwrap(), was.get(PARTS).unwrap().data().unwrap());
    let wanted = [Import::pointer(OUR_RIM, 8), Import::pointer(theirs, 28), Import::pointer(PAINT, 40)];
    assert_eq!(list.imports().unwrap(), wanted);
    for new in a_design().iter().filter(|new| new.id() != PARTS) {
        assert!(car.get(new.id()).unwrap().same_content(new).unwrap());
    }

    // Once it's in, it's there already, and another rim is one too many.
    modded.put(FREE_CAR, &car);
    let clash = |came: Result<Bundle, Vec<InTheWay>>| match came {
        Err(why) => match &why[..] {
            [InTheWay::Clash(clash)] => (clash.place, clash.why.clone()),
            _ => panic!("{why:?}"),
        },
        Ok(_) => panic!("they go together"),
    };
    let another = ResourceId(0x930);
    let second = [our_model(OUR_PAINT), our_states(OUR_RIM_NEAR), parts(another), painted(OUR_PAINT, SHADER)];
    let [near, states, list, paint] = second;
    let second = [near, states.copy_as(another), list, paint];
    let place = Some((0, PARTS, Kind::GRAPHICS_SPEC));
    assert_eq!(clash(came(&with(&unchanged, FREE_CAR, &second), &modded)), (place, Why::Same));

    // The other mod has led one of the car's parts elsewhere as well. That stays, unless it's the pack's.
    let elsewhere = |of: ResourceId| {
        let modded = with_more_in_the_list(theirs);
        let mut car = modded.bundle(FREE_CAR);
        let mut list = car.get(PARTS).unwrap().clone();
        let lead = |way: &Import| Import { id: if way.id == of { theirs } else { way.id }, ..*way };
        list.set_imports(list.imports().unwrap().iter().map(lead).collect::<Vec<_>>()).unwrap();
        car.remove(0, PARTS);
        car.add(list).unwrap();
        modded.put(FREE_CAR, &car);
        modded
    };
    let car = came(&pack, &elsewhere(PAINT)).unwrap();
    let wanted = [Import::pointer(OUR_RIM, 8), Import::pointer(theirs, 28), Import::pointer(theirs, 40)];
    assert_eq!(car.get(PARTS).unwrap().imports().unwrap(), wanted);
    assert_eq!(clash(came(&pack, &elsewhere(RIM))), (place, Why::Same));

    // What the other mod's part of the list leads to has to stay.
    let without_the_old_rim = |player: &Player| {
        let pack = with(player, FREE_CAR, &a_design());
        let mut list = pack.list().clone();
        list.originals.push(player.original(FREE_CAR, RIM));
        list.files[0].take_out = vec![TakenOut { stream: 0, id: RIM, was: list.originals.len() - 1 }];
        let blocks: Vec<_> = a_design().iter().map(|new| ours(new, 0).1).collect();
        read(list, &blocks.iter().map(Vec::as_slice).collect::<Vec<_>>())
    };
    let pack = without_the_old_rim(&unchanged);
    assert!(came(&pack, &with_more_in_the_list(theirs)).unwrap().get(RIM).is_none());
    assert_eq!(clash(came(&pack, &with_more_in_the_list(RIM))), (place, Why::Same));
}

/// One brings a rim, and the other leads another place of the list elsewhere. Whoever takes one out puts the other into
/// the unchanged game again.
#[test]
fn two_packs_with_other_parts_for_one_car() {
    let unchanged = somebody();
    let game = unchanged.game();
    let theirs = ResourceId(0x930);
    let mut list = parts(RIM);
    list.set_imports(vec![Import::pointer(RIM, 8), Import::pointer(theirs, 24)]).unwrap();
    let packs =
        [with(&unchanged, FREE_CAR, &a_design()), with(&unchanged, FREE_CAR, &[list.clone(), painted(theirs, SHADER)])];
    let over = |pack: &Pack, now: &Game| -> Result<Vec<u8>, Vec<InTheWay>> {
        let fit = Fit::of(pack, &game).map_err(|problems| said(&problems)).unwrap();
        let (over, mut file) = (fit.over(now)?, None);
        let take = |_: &str, bytes: Vec<u8>| -> zenith_pack::Result<()> {
            file = Some(bytes);
            Ok(())
        };
        over.each(|_| Ok(()), take).unwrap();
        Ok(file.unwrap())
    };
    let leads = |file: &[u8]| {
        let car = Bundle::from_bytes(file.to_vec()).unwrap();
        let ways = car.get(PARTS).unwrap().imports().unwrap().to_vec();
        [8, 24].map(|at| ways.iter().find(|way| way.offset == at).unwrap().id)
    };
    let mut both = Vec::new();
    for (first, second, alone) in [(0, 1, [OUR_RIM, PAINT]), (1, 0, [RIM, theirs])] {
        let one = over(&packs[first], &unchanged.game()).unwrap();
        assert_eq!(leads(&one), alone);
        let modded = somebody();
        modded.put(FREE_CAR, &Bundle::from_bytes(one).unwrap());
        both.push(over(&packs[second], &modded.game()).unwrap());
        assert_eq!(leads(both.last().unwrap()), [OUR_RIM, theirs]);
    }
    assert!(both[0] == both[1], "it hangs on the order");

    // A third one that wants one of the two places as well.
    let modded = somebody();
    modded.put(FREE_CAR, &Bundle::from_bytes(both.remove(0)).unwrap());
    let another = ResourceId(0x931);
    list.set_imports(vec![Import::pointer(RIM, 8), Import::pointer(another, 24)]).unwrap();
    let third = with(&unchanged, FREE_CAR, &[list, painted(another, SHADER)]);
    let why = over(&third, &modded.game()).unwrap_err();
    assert!(matches!(&why[..], [InTheWay::Clash(clash)] if clash.why == Why::Same), "{why:?}");
}

/// A pack that takes something out of a car's file, and what stays there leads to it.
#[test]
fn nothing_that_stays_leads_to_what_is_gone() {
    let player = somebody();
    let without = |new: &[Resource], gone: ResourceId| {
        let mut list = with(&player, FREE_CAR, new).list().clone();
        list.originals.push(player.original(FREE_CAR, gone));
        list.files[0].take_out = vec![TakenOut { stream: 0, id: gone, was: list.originals.len() - 1 }];
        let blocks: Vec<_> = new.iter().map(|new| ours(new, 0).1).collect();
        read(list, &blocks.iter().map(Vec::as_slice).collect::<Vec<_>>())
    };
    // Nothing leads to the old rim any more, but the old rim still leads to its model.
    drop(player.apply(&without(&a_design(), RIM)));
    let said = player.refuses(&without(&a_design(), RIM_NEAR));
    assert!(said.contains("leads there"), "{said}");

    // Another mod has something that leads there.
    let modded = somebody();
    let mut car = modded.bundle(FREE_CAR);
    let theirs = states([RIM_NEAR.0; 3]).copy_as(ResourceId(0x950));
    let mut data = theirs.data().unwrap().to_vec();
    data[0x24..0x28].copy_from_slice(&26f32.to_le_bytes());
    let ways = theirs.imports().unwrap().to_vec();
    car.add(Resource::new(theirs.id(), Kind::MODEL, data).with_imports(ways)).unwrap();
    modded.put(FREE_CAR, &car);
    let mut change = change(FREE_CAR, vec![]);
    change.take_out = vec![TakenOut { stream: 0, id: RIM_NEAR, was: 0 }];
    let originals = vec![player.original(FREE_CAR, RIM_NEAR)];
    let pack = read(List { originals, files: vec![change], ..list() }, &[]);
    let (game, now) = (player.game(), modded.game());
    let fit = Fit::of(&pack, &game).map_err(|problems| self::said(&problems)).unwrap();
    assert!(fit.over(&player.game()).is_ok());
    let Err(in_the_way) = fit.over(&now) else { panic!("it fits") };
    let [InTheWay::Clash(clash)] = &in_the_way[..] else { panic!("{in_the_way:?}") };
    assert_eq!(clash.place, Some((0, ResourceId(0x950), Kind::MODEL)));
}

#[test]
fn a_broken_model_does_not_get_there() {
    let mut design = a_design();
    let mut data = design[0].data().unwrap().to_vec();
    data[..4].copy_from_slice(&f32::NAN.to_le_bytes());
    design[0].set_data(data).unwrap();
    refused(&design, "no number");
    design = a_design();
    let mut data = design[1].data().unwrap().to_vec();
    data[0x1C] = 3;
    design[1].set_data(data).unwrap();
    refused(&design, "a model that isn't there");
}

#[test]
fn the_list_of_parts_only_leads_elsewhere() {
    let only = "can only lead to others of the same kind";
    let mut design = a_design();
    let other = |data: Vec<u8>, ways: Vec<Import>| Resource::new(PARTS, Kind::GRAPHICS_SPEC, data).with_imports(ways);
    let ways = [Import::pointer(OUR_RIM, 8), Import::pointer(PAINT, 24)];
    let mut data = vec![3; 64];
    data[40] = 4;
    for list in [
        other(data, ways.to_vec()),
        other(vec![3; 64], ways[..1].to_vec()),
        other(vec![3; 64], vec![Import::pointer(OUR_RIM, 12), ways[1]]),
        other(vec![3; 64], vec![Import::handle(OUR_RIM, 8), ways[1]]),
        other(vec![3; 64], ways.to_vec()).with_graphics(vec![1; 16]),
    ] {
        design[2] = list;
        refused(&design, only);
    }
    // One more of them, where none was.
    design[2] = parts(OUR_RIM).copy_as(ResourceId(0x911));
    refused(&design, only);
}

#[test]
fn a_car_keeps_its_list_of_parts() {
    let player = somebody();
    let originals = vec![player.original(FREE_CAR, PARTS)];
    let mut change = change(FREE_CAR, vec![]);
    change.take_out = vec![TakenOut { stream: 0, id: PARTS, was: 0 }];
    let pack = read(List { originals, files: vec![change], ..list() }, &[]);
    assert_eq!(pack.list().form(), 2);
    assert!(player.refuses(&pack).contains("there's no car"));
}

#[test]
fn only_a_car_that_everybody_has_gets_one() {
    let player = somebody();
    let game = player.game();
    let sold = with(&player, SOLD_CAR, &a_design());
    let Err(problems) = Fit::of(&sold, &game) else { panic!("it fits") };
    assert!(problems.iter().all(|problem| problem.cause == Cause::Protected), "{problems:?}");
    // Without the list of parts, which is refused for itself.
    let hidden = with(&player, SOLD_CAR, &[our_model(OUR_PAINT), painted(OUR_PAINT, SHADER)]);
    let Err(problems) = Fit::of(&hidden, &game) else { panic!("it fits") };
    assert_eq!((problems.len(), problems[0].cause), (1, Cause::Protected), "{problems:?}");
    let elsewhere = with(&player, ONE, &[our_model(MATERIAL)]);
    assert!(player.refuses(&elsewhere).contains("only the file of a car"));
}

/// The brakes of a car that move are the game's, and what they're made of is in that car's file. In another one they'd
/// lead to nothing, or to something that reads their corners in another way.
#[test]
fn what_moves_only_goes_where_its_material_is() {
    let another = "VEHICLES/VEH_60002_HI.BNDL";
    let player = somebody();
    player.put(CARS, &bundle([car_list(&[(FREE, THE_GAME), (FREE + 1, THE_GAME), (SOLD, 70_000)])]));
    let moving_to = |path: &str| {
        let made = Made::Moved { of: 0, meshes: vec![0], by: [-40, 0, 0] };
        read(one(&player, path, OUR_RIM_NEAR, vec![player.original(FREE_CAR, RIM_NEAR)], made), &[])
    };
    let with_paint =
        |paint: Option<Resource>| player.put(another, &bundle([picture(PICTURE, 5)].into_iter().chain(paint)));

    assert!(Fit::of(&moving_to(FREE_CAR), &player.game()).is_ok());
    with_paint(None);
    let said = player.refuses(&moving_to(another));
    assert!(said.contains("has no Material with that number"), "{said}");
    with_paint(Some(painted(PAINT, UNLIKE_IT)));
    let said = player.refuses(&moving_to(another));
    assert!(said.contains("wants other corners"), "{said}");
    with_paint(Some(picture(PAINT, 5)));
    let said = player.refuses(&moving_to(another));
    assert!(said.contains("has no Material with that number"), "{said}");
    // The same material is one that they can be made of, on whatever car.
    with_paint(Some(painted(PAINT, SHADER)));
    player.apply(&moving_to(another));

    // A file that's no car's, with the material in it and without.
    for path in [ONE, SHADERS, CARS] {
        let said = player.refuses(&moving_to(path));
        assert!(said.contains("only the file of a car"), "{path}: {said}");
        let mut more = player.bundle(path);
        more.add(painted(PAINT, SHADER)).unwrap();
        player.put(path, &more);
        let said = player.refuses(&moving_to(path));
        assert!(said.contains("only the file of a car"), "{path}: {said}");
    }
}

/// The room is for all of a file: its own pictures, those of the pack, and those that another mod has put there.
#[test]
fn a_car_has_room_for_so_much() {
    let large = |size: usize| {
        let id = ResourceId(0x930);
        Resource::new(id, Kind::TEXTURE, vec![1; 32]).with_graphics(vec![1; size])
    };
    let mut design = a_design();
    design.push(large(32 << 20));
    refused(&design, "the game has room for 32 MB");
    design[4] = large(31 << 20);
    let player = somebody();
    drop(player.apply(&with(&player, FREE_CAR, &design)));

    let (unchanged, modded) = (somebody(), somebody());
    let mut car = modded.bundle(FREE_CAR);
    car.add(large(32 << 20)).unwrap();
    modded.put(FREE_CAR, &car);
    let (game, now) = (unchanged.game(), modded.game());
    let pack = with(&unchanged, FREE_CAR, &a_design());
    let fit = Fit::of(&pack, &game).map_err(|problems| said(&problems)).unwrap();
    let Err(in_the_way) = fit.over(&now) else { panic!("it fits") };
    let [InTheWay::Problem(problem)] = &in_the_way[..] else { panic!("{in_the_way:?}") };
    assert!(problem.message.contains("room for 32 MB"), "{problem}");
    assert!(fit.over(&somebody().game()).is_ok());
}

/// A part that's new never takes the number of one that the car has, and neither does what it's painted with. The game's
/// own parts would lead to it.
#[test]
fn what_is_new_has_a_number_that_the_car_does_not_have() {
    let needs = "needs a number that the car's file doesn't have";
    let mut design = a_design();
    design[0] = our_model(OUR_PAINT).copy_as(RIM_NEAR);
    design[1] = our_states(RIM_NEAR);
    refused(&design, needs);
    design = a_design();
    design[1] = our_states(OUR_RIM_NEAR).copy_as(RIM);
    design.remove(2);
    refused(&design, needs);
    design = a_design();
    design[0] = our_model(PAINT);
    design[3] = Resource::new(PAINT, Kind::MATERIAL, vec![77; 32]).with_imports([Import::pointer(SHADER, 8)]);
    refused(&design, "is one of the game's, and what's on it has to be new");
}

/// What's in memory under a number isn't loaded again from another file. So a new number may be anywhere else in the game
/// only as the same thing: in the file of another car, or in one that another mod has brought.
#[test]
fn a_new_number_is_one_thing_everywhere() {
    const A_WHEEL: &str = "VEHICLES/WHL_60001_1.BNDL";
    let other_paint =
        || Resource::new(OUR_PAINT, Kind::MATERIAL, vec![7; 32]).with_imports([Import::pointer(SHADER, 8)]);
    let player = somebody();
    let game = player.game();
    let mut design = a_design();
    design.push(picture(ResourceId(0x930), 5));
    let pack = with(&player, FREE_CAR, &design);
    let fit = Fit::of(&pack, &game).map_err(|problems| said(&problems)).unwrap();
    for (there, is_fine) in [
        (our_model(OUR_PAINT), true),
        (painted(OUR_PAINT, SHADER), true),
        (other_paint(), false),
        (painted(OUR_PAINT, LIKE_IT), false),
        (picture(OUR_PAINT, 5), false),
        (states([RIM_NEAR.0; 3]).copy_as(OUR_RIM), false),
        // Of a picture there can be a smaller one.
        (picture(ResourceId(0x930), 6), true),
    ] {
        for path in [A_WHEEL, SOLD_CAR] {
            let modded = somebody();
            let mut file = if path == A_WHEEL { Bundle::new() } else { modded.bundle(path) };
            file.add(there.clone()).unwrap();
            modded.put(path, &file);
            let now = modded.game();
            match fit.over(&now).map(drop) {
                Ok(()) => assert!(is_fine, "{path}: {there:?}"),
                Err(in_the_way) => {
                    let [InTheWay::Problem(problem)] = &in_the_way[..] else { panic!("{in_the_way:?}") };
                    let why = format!("{path} has something else with this number");
                    assert!(!is_fine && problem.message.contains(&why), "{problem}");
                }
            }
            // The same if the game has it by itself. What a car has that's sold separately stays there anyway.
            if path == A_WHEEL {
                let alone = with(&modded, FREE_CAR, &design);
                assert_eq!(Fit::of(&alone, &now).is_ok(), is_fine, "{path}: {there:?}");
            }
        }
    }

    // The pack itself, in the files of two cars.
    with_another_car(&player);
    let in_both = |paint: Resource| in_two(&player, &a_design(), &[our_model(OUR_PAINT), paint]);
    player.apply(&in_both(painted(OUR_PAINT, SHADER)));
    let said = player.refuses(&in_both(other_paint()));
    assert!(said.contains("the pack has two different things with this number"), "{said}");
}

/// Whatever leads to a model and finds a picture under its number ends the game. So another kind is refused for all that's
/// new in a car's file, also where a pack brings nothing but pictures.
#[test]
fn a_new_number_is_of_one_kind_everywhere() {
    const PICTURE: ResourceId = ResourceId(0x930);
    const VALUE: ResourceId = ResourceId(0x931);
    let player = somebody();
    let mut car = player.bundle(FREE_CAR);
    for ty in player.bundle(EVENTS).iter().filter(|one| one.kind() == Kind::GENESYS_TYPE) {
        car.add(ty.clone()).unwrap();
    }
    player.put(FREE_CAR, &car);
    with_another_car(&player);
    let game = player.game();
    // The same game with a model of another car under this number.
    let with_a_model = |id: ResourceId| {
        let mut other = player.bundle(SOLD_CAR);
        other.add(good().copy_as(id)).unwrap();
        let modded = somebody();
        for path in [FREE_CAR, ANOTHER_CAR, CARS] {
            modded.put(path, &player.bundle(path));
        }
        modded.put(SOLD_CAR, &other);
        modded
    };
    let of_both = |new: Resource| [a_design(), vec![new]].concat();
    let value = object(VALUE, &event(5, THE_GAME));
    for (id, pack) in [
        (PICTURE, with(&player, FREE_CAR, &of_both(picture(PICTURE, 5)))),
        (VALUE, with(&player, FREE_CAR, &of_both(value))),
        (PICTURE, in_two(&player, &a_design(), &[picture(PICTURE, 5)])),
    ] {
        let fit = Fit::of(&pack, &game).map_err(|problems| said(&problems)).unwrap();
        fit.over(&game).unwrap();
        let in_the_way = fit.over(&with_a_model(id).game()).map(drop).unwrap_err();
        let [InTheWay::Problem(problem)] = &in_the_way[..] else { panic!("{in_the_way:?}") };
        let why = format!("{SOLD_CAR} has something else with this number");
        assert!(problem.message.contains(&why), "{problem}");
    }
    // In the pack itself.
    let said = player.refuses(&in_two(&player, &a_design(), &[picture(OUR_RIM, 5)]));
    assert!(said.contains("the pack has two different things with this number"), "{said}");
    player.apply(&in_two(&player, &of_both(picture(PICTURE, 5)), &[picture(PICTURE, 6)]));
    // Form 1 stays as it is.
    let first = with(&player, FREE_CAR, &[picture(PICTURE, 5)]);
    assert_eq!(first.list().form(), 1);
    let modded = with_a_model(PICTURE);
    Fit::of(&first, &game).map_err(|problems| self::said(&problems)).unwrap().over(&modded.game()).unwrap();
}

/// The game has only so many places for what's to be seen of all cars, so a pack may add so much to each and no more.
#[test]
fn a_pack_adds_so_much_to_a_car() {
    let player = somebody();
    let pictures = |count: u64| (0..count).map(|n| picture(ResourceId(0x2000 + n), 5)).collect::<Vec<_>>();
    // The car has its list of parts already, so the design adds three.
    let design = |count: u64| [a_design(), pictures(count)].concat();
    let fits = with(&player, FREE_CAR, &design(97));
    assert_eq!((fits.list().form(), fits.list().files[0].added_to_a_car().count()), (2, MOST_ADDED));
    player.apply(&fits);
    let mut list = fits.list().clone();
    let more = Put { stream: 0, id: ResourceId(0x3000), was: None, made: list.made.len() - 1 };
    list.files[0].put.push(more);
    let blocks: Vec<_> = design(97).iter().map(|new| ours(new, 0).1).collect();
    let blocks: Vec<_> = blocks.iter().map(Vec::as_slice).collect();
    let why = read_any(file(list.clone(), &blocks)).unwrap_err().to_string();
    let too_many = "it adds 101 models, pictures and other things to be seen to this car, and 100 are the most";
    assert!(why.contains(FREE_CAR) && why.contains(too_many), "{why}");
    // The other streams have places of their own, and so has every other file.
    list.files[0].put[4].stream = 2;
    read(list.clone(), &blocks);
    list.files[0].put.pop();
    list.files.push(change(ONE, vec![more]));
    list.files.sort_by(|one, other| one.path.cmp(&other.path));
    read(list, &blocks);

    // Form 1 stays as it is.
    let pack = with(&player, FREE_CAR, &pictures(150));
    assert_eq!((pack.list().form(), pack.list().check_cars().is_err()), (1, true));
    somebody().apply(&pack);
}

/// Most of the game's shaders are for the world and for screens, and nobody here can read how those store a corner.
/// Whoever brings one of them, or changes one, isn't in anybody's way with it.
#[test]
fn a_layout_that_nobody_can_read_is_in_nobodys_way() {
    const OF_THE_WORLD: ResourceId = ResourceId(0x905);
    const NEW: ResourceId = ResourceId(0x906);
    let somebody_with_a_world = || {
        let player = somebody();
        let mut shaders = player.bundle(SHADERS);
        // Its places are three numbers of 32 bits.
        shaders.add(descriptor(&[[1, 6, 0]], STRIDE).copy_as(ResourceId(5))).unwrap();
        shaders.add(shader(OF_THE_WORLD, ResourceId(5))).unwrap();
        player.put(SHADERS, &shaders);
        player
    };
    let player = somebody_with_a_world();
    let game = player.game();
    // Another mod has painted a part of a car with it.
    let modded = somebody_with_a_world();
    let mut car = modded.bundle(FREE_CAR);
    car.add(painted(OUR_PAINT, OF_THE_WORLD)).unwrap();
    car.add(our_model(OUR_PAINT)).unwrap();
    modded.put(FREE_CAR, &car);
    let now = modded.game();
    let other =
        Resource::new(OF_THE_WORLD, Kind::SHADER, vec![1; 160]).with_imports([Import::pointer(ResourceId(5), 156)]);
    for pack in [
        with(&player, FREE_CAR, &[painted(PAINT, OF_THE_WORLD)]),
        with(&player, SHADERS, &[other]),
        with(&player, SHADERS, &[shader(NEW, LAYOUT)]),
        with(&player, SHADERS, &[shader(NEW, ResourceId(5))]),
    ] {
        assert_eq!(pack.list().form(), 1);
        let fit = Fit::of(&pack, &game).map_err(|problems| said(&problems)).unwrap();
        assert_eq!(fit.other_corners().unwrap(), []);
        assert!(fit.over(&now).is_ok());
    }
    // Somebody's own model can't have it, because there's nothing to read it by.
    let mut design = a_design();
    design[3] = painted(OUR_PAINT, OF_THE_WORLD);
    let said = player.refuses(&with(&player, FREE_CAR, &design));
    assert!(said.contains("is stored"), "{said}");
}

/// What leads to a place takes what's there for what it was. And all that's to be seen of a car is in one stream.
#[test]
fn a_place_keeps_its_kind_and_a_number_is_there_once() {
    let and = |more: Resource| {
        let mut design = a_design();
        design.push(more);
        design
    };
    refused(&and(picture(RIM_NEAR, 5)), "a Texture where the game has a Renderable");
    refused(&and(painted(FREE_PAINT, SHADER)), "a Material where the game has a Texture");
    refused(&and(picture(PAINT, 5)), "a Texture where the game has a Material");

    let player = somebody();
    let in_stream = |stream: u8, which: usize| {
        let pack = with(&player, FREE_CAR, &a_design());
        let mut list = pack.list().clone();
        list.files[0].put[which].stream = stream;
        let blocks: Vec<_> = a_design().iter().map(|new| ours(new, 0).1).collect();
        read(list, &blocks.iter().map(Vec::as_slice).collect::<Vec<_>>())
    };
    player.apply(&in_stream(0, 0));
    for which in [0, 1, 3] {
        let said = player.refuses(&in_stream(1, which));
        assert!(said.contains("in the first stream"), "{which}: {said}");
    }

    // Another mod has put a value under the number of the pack's rim, or the car's own rim into two streams.
    for (there, stream, why) in [(object(OUR_RIM, &event(5, THE_GAME)), 2, "two with this number"), (good(), 1, "")] {
        let modded = somebody();
        let mut car = modded.bundle(FREE_CAR);
        car.add(there.in_stream(stream)).unwrap();
        modded.put(FREE_CAR, &car);
        let now = modded.game();
        let (pack, game) = (with(&player, FREE_CAR, &a_design()), player.game());
        let over = Fit::of(&pack, &game).map_err(|problems| said(&problems)).unwrap().over(&now).map(drop);
        match over {
            Ok(()) => assert_eq!(why, ""),
            Err(in_the_way) => assert!(!why.is_empty() && format!("{in_the_way:?}").contains(why), "{in_the_way:?}"),
        }
    }
}

/// Bytes that aren't said to be somebody's own model are held against the game's, as in form 1.
#[test]
fn a_model_is_not_hidden_among_bytes() {
    let player = somebody();
    let new = our_model(PAINT);
    let (made, block) = ours(&new, 0);
    let Made::Model { block: number, data, imports, graphics } = made else { panic!() };
    let made = Made::Bytes { kind: Kind::RENDERABLE, block: Some(number), data, imports, graphics };
    let list = one(&player, FREE_CAR, OUR_RIM_NEAR, vec![], made);
    assert_eq!(list.form(), 1);
    assert!(player.refuses(&read(list, &[&block])).contains("a model can only get other materials"));
}

/// Nothing of the car's list of parts, or of what's drawn when, can be named in form 1, not even to copy it.
#[test]
fn the_new_kinds_are_form_2() {
    let player = somebody();
    for id in [RIM, PARTS] {
        let within = Within { of: 0, part: Part::Data, at: 0, size: 32 };
        let bytes = Made::Bytes {
            kind: Kind::TEXTURE,
            block: None,
            data: vec![Piece::Theirs(within)],
            imports: vec![],
            graphics: vec![],
        };
        for made in [Made::Copy { of: 0 }, bytes] {
            let list = one(&player, FREE_CAR, ResourceId(0x940), vec![player.original(FREE_CAR, id)], made);
            assert_eq!(list.form(), 2);
        }
    }
}
