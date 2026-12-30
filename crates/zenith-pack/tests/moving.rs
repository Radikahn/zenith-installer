//! Packs in which parts of a car's model move, and which form a pack has.

mod made_up;
mod made_up_models;

use std::fs;

use made_up::*;
use made_up_models::{ELEMENTS, PAINT, STRIDE, descriptor, good, layout};
use serde_json::{Value as Json, json};
use zenith_formats::{Bundle, Import, Resource, ResourceId, ResourceType as Kind};
use zenith_pack::{FORM, Fit, GIVEN_OUT, List, Made, Pack, moved};

const SHADERS: &str = "SHADERS.BNDL";
const BRAKE: ResourceId = ResourceId(1);
const SHADER: ResourceId = ResourceId(0x902);
/// Where the ones that moved go.
const OURS: ResourceId = ResourceId(0x901);
const BY: [i16; 3] = [-40, 0, 250];

fn paint() -> Resource {
    Resource::new(PAINT, Kind::MATERIAL, vec![0; 32]).with_imports([Import::pointer(SHADER, 8)])
}

/// Somebody whose car has brakes, and whose game says how they're stored.
fn with_brakes() -> Player {
    let player = player();
    let mut car = player.bundle(FREE_CAR);
    car.add(good()).unwrap();
    car.add(paint()).unwrap();
    player.put(FREE_CAR, &car);
    let shader = Resource::new(SHADER, Kind::SHADER, vec![0; 160]).with_imports([Import::pointer(ResourceId(3), 156)]);
    player.put(SHADERS, &bundle([shader, descriptor(&ELEMENTS, STRIDE)]));
    player
}

fn moving(player: &Player) -> List {
    let made = Made::Moved { of: 0, meshes: vec![1], by: BY };
    one(player, FREE_CAR, OURS, vec![player.original(FREE_CAR, BRAKE)], made)
}

#[test]
fn what_moves_comes_out_of_the_players_own_game() {
    let player = with_brakes();
    let out = player.apply(&read(moving(&player), &[]));
    let mut wanted = player.bundle(FREE_CAR);
    wanted.add(moved(&good(), &[1], BY, |_| Ok(layout())).unwrap().copy_as(OURS)).unwrap();
    assert!(fs::read(out.join(FREE_CAR)).unwrap() == wanted.to_bytes().unwrap());
    assert!(Bundle::read(out.join(FREE_CAR)).unwrap().get(OURS).is_some());
}

/// The car's own ones stay as they are, for whatever else leads to them.
#[test]
fn what_moves_gets_a_number_of_its_own() {
    let player = with_brakes();
    let made = Made::Moved { of: 0, meshes: vec![1], by: BY };
    let list = one(&player, FREE_CAR, BRAKE, vec![player.original(FREE_CAR, BRAKE)], made);
    let said = player.refuses(&read(list, &[]));
    assert!(said.contains("needs a number that the car's file doesn't have"), "{said}");
}

/// A game in which nothing says how the corners are stored is damaged or another one. It isn't the pack's fault.
#[test]
fn without_its_shader_nothing_moves() {
    let no_shader = with_brakes();
    no_shader.put(SHADERS, &bundle([descriptor(&ELEMENTS, STRIDE)]));
    let no_layout = with_brakes();
    no_layout.put(SHADERS, &bundle([Resource::new(SHADER, Kind::SHADER, vec![0; 32])]));
    for player in [no_shader, no_layout] {
        let list = moving(&player);
        let said = player.refuses(&read(list.clone(), &[]));
        assert!(said.contains("nobody knows how what has"), "{said}");
        let game = player.game();
        let pack = read(list, &[]);
        let Err(problems) = Fit::of(&pack, &game) else { panic!("it fits") };
        assert_eq!(problems[0].cause, zenith_pack::Cause::Game);
    }
}

/// The brakes of a car that's sold separately don't get onto another one like that.
#[test]
fn nothing_moves_out_of_what_is_sold_separately() {
    let player = with_brakes();
    let mut sold = player.bundle(SOLD_CAR);
    sold.add(good()).unwrap();
    sold.add(paint()).unwrap();
    player.put(SOLD_CAR, &sold);
    let made = Made::Moved { of: 0, meshes: vec![1], by: BY };
    let list = one(&player, FREE_CAR, OURS, vec![player.original(SOLD_CAR, BRAKE)], made);
    let said = player.refuses(&read(list, &[]));
    assert!(said.contains("which is sold separately"), "{said}");
}

#[track_caller]
fn wrong(file: Vec<u8>, why: &str) {
    let error = read_any(file).expect_err(why).to_string();
    assert!(error.contains(why), "{error:?} doesn't say {why:?}");
}

#[test]
fn a_list_that_moves_something_makes_sense_before_the_game_is_asked() {
    let player = with_brakes();
    let good = serde_json::to_value(moving(&player)).unwrap();
    let with = |change: &dyn Fn(&mut Json), why: &str| {
        let mut list = good.clone();
        change(&mut list);
        wrong(with_form(2, &file_of(&list, &[])[0x2C..]), why);
    };
    for meshes in [json!([]), json!([0, 0]), json!([1, 0])] {
        with(&|list| list["made"][0]["meshes"] = meshes.clone(), "each once and in their order");
    }
    for meshes in [json!([-1]), json!([65536]), json!([0.5]), json!("all")] {
        with(&|list| list["made"][0]["meshes"] = meshes.clone(), "can't be read");
    }
    for by in [json!([1, 2]), json!([1, 2, 3, 4]), json!([32768, 0, 0]), json!([0.5, 0, 0]), json!(null)] {
        with(&|list| list["made"][0]["by"] = by.clone(), "can't be read");
    }
    with(&|list| list["made"][0]["turned"] = json!(1), "can't be read");
    with(&|list| list["made"][0]["of"] = json!(1), "an original that isn't in its list");
    with(&|list| list["originals"][0]["file"] = json!("WORLD/ONE.BNDL"), "isn't a model of a car");
    let paint = serde_json::to_value(player.original(FREE_CAR, FREE_PAINT)).unwrap();
    with(&|list| list["originals"][0] = paint.clone(), "isn't a model of a car");

    let mut far = moving(&player);
    far.made[0] = Made::Moved { of: 0, meshes: vec![2], by: BY };
    assert!(player.refuses(&read(far, &[])).contains("part 2 of a model would move, and it only has 2"));
}

/// A pack has the lowest form that says all of it. So whoever has an older program can use each one that they could.
#[test]
fn a_pack_says_the_form_that_it_needs() {
    let player = with_brakes();
    let copy = one(&player, FREE_CAR, OURS, vec![player.original(FREE_CAR, BRAKE)], Made::Copy { of: 0 });
    let moving = moving(&player);
    for (list, form, other) in [(copy, 1, 2), (moving, 2, 1)] {
        assert_eq!(list.form(), form);
        let file = file(list, &[]);
        assert_eq!(file[8..12], [form as u8, 0, 0, 0]);
        read_any(file.clone()).unwrap();
        let why = format!("it says that it has the form {other}, and what's in it has the form {form}");
        wrong(with_form(other, &file[0x2C..]), &why);
    }
}

/// A pack of a form above what's given out is refused like one that nobody here knows, whatever its bytes say. If the
/// first line of this is in the way because a form was given out, `docs/formats/pack.md` says what else belongs to that.
#[test]
fn a_form_that_isnt_given_out_is_only_read_to_try_it() {
    let player = with_brakes();
    let file = file(moving(&player), &[]);
    let place = player.path("two.zmod");
    fs::write(&place, &file).unwrap();
    assert_eq!((GIVEN_OUT, FORM), (2, 2));
    // As it was before form 2 was given out.
    for said in [Pack::from_bytes_to_try(file.clone(), 1), Pack::read_to_try(&place, 1)] {
        let said = said.unwrap_err().to_string();
        assert!(said.contains("has the form 2, and needs a newer program than this one"), "{said}");
    }
    // Nobody can lift it above what's understood.
    let mut later = file.clone();
    later[8] = FORM as u8 + 1;
    for said in [Pack::from_bytes_to_try(later.clone(), u32::MAX), Pack::from_bytes(later)] {
        let said = said.unwrap_err().to_string();
        assert!(said.contains("has the form 3, and needs a newer program than this one"), "{said}");
    }
    assert_eq!(Pack::read(&place).unwrap().file(), file);
    Pack::from_bytes(file.clone()).unwrap();
    Pack::from_bytes_to_try(file, u32::MAX).unwrap();
}
