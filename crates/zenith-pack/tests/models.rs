//! Models from a stranger that try to break the game, or whoever reads them. All of them are made here.

mod made_up_models;

use made_up_models::*;
use zenith_formats::{Import, Resource, ResourceId, ResourceType as Kind};
use zenith_pack::{Layout, Models, Result, check_states, moved};

fn check(model: &Resource) -> Result<()> {
    Models::default().check(model, |material| {
        assert_eq!(material, PAINT);
        Ok(layout())
    })
}

#[track_caller]
fn refused(model: &Resource, why: &str) {
    let said = check(model).unwrap_err().to_string();
    assert!(said.contains(why), "{said:?} doesn't say {why:?}");
}

/// The same with other bytes at a place of its data.
fn with(model: &Resource, at: usize, bytes: &[u8]) -> Resource {
    let mut data = model.data().unwrap().to_vec();
    data[at..at + bytes.len()].copy_from_slice(bytes);
    let mut new = model.clone();
    new.set_data(data).unwrap();
    new
}

fn with_graphics(model: &Resource, at: usize, bytes: &[u8]) -> Resource {
    let mut graphics = model.graphics().unwrap().to_vec();
    graphics[at..at + bytes.len()].copy_from_slice(bytes);
    let mut new = model.clone();
    new.set_graphics(graphics);
    new
}

/// Where the first mesh is, and its first corner.
const MESH: usize = 0x30;
const CORNER: usize = 32;

#[test]
fn a_good_one_goes_through() {
    check(&good()).unwrap();
}

#[test]
fn an_index_leads_to_a_corner_of_its_own_mesh() {
    // The second mesh has three, and the first one five.
    refused(&model(&[(strip(&[0, 1, 2]), corners(5)), (strip(&[0, 1, 3]), corners(3))]), "a corner that isn't there");
    refused(&model(&[(strip(&[0, 1, 0xFFFE]), corners(5))]), "a corner that isn't there");
    refused(&model(&[(vec![], corners(3))]), "has no triangles");
    refused(&model(&[]), "from 1 to 64 parts");
    let many = vec![(strip(&[0, 1, 2]), corners(3)); 65];
    refused(&model(&many), "this has 65");
    check(&model(&many[..64])).unwrap();
}

#[test]
fn a_corner_has_only_what_the_game_can_use() {
    let good = good();
    let corner = |at: usize, bytes: &[u8]| with_graphics(&good, CORNER + at, bytes);
    for n in 0..4 {
        refused(&corner(8 + n, &[48]), "a bone that no car has");
        check(&corner(8 + n, &[47])).unwrap();
    }
    for part in [0x7C00u16, 0xFC00, 0x7E00, 0xFFFF] {
        refused(&corner(16, &part.to_le_bytes()), "no number");
        refused(&corner(18, &part.to_le_bytes()), "no number");
    }
    for part in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, 1e30] {
        refused(&corner(28, &part.to_le_bytes()), "no number");
        refused(&corner(32, &part.to_le_bytes()), "no number");
    }
    refused(&corner(20, &[0; 8]), "faces nowhere");
    // Ten metres up, where neither the box nor the ball is.
    refused(&corner(2, &i16::MIN.to_le_bytes()), "outside of the box");
}

#[test]
fn the_box_and_the_ball_are_numbers_around_all_of_it() {
    let good = good();
    for part in 0..4 {
        for bad in [f32::NAN, f32::INFINITY, -1e30, 1e30] {
            refused(&with(&good, 4 * part, &bad.to_le_bytes()), "no number");
        }
    }
    refused(&with(&good, 12, &0.1f32.to_le_bytes()), "outside of the box or the ball");
    refused(&with(&good, 12, &(-1.0f32).to_le_bytes()), "no number");
    // Turned, too far a reach, none, and too small.
    for (at, bytes) in [(13, &[1][..]), (2, &[0x80, 0x7F]), (2, &[0, 0]), (11, &[255]), (11, &[0])] {
        refused(&with(&good, MESH + at, bytes), "isn't laid out");
    }
    refused(&with(&good, MESH + 9, &[1]), "outside of the box");
}

/// What says how much there is of something may say anything. Nothing is set aside for it.
#[test]
fn a_small_file_that_asks_for_much_gets_nothing() {
    let good = good();
    let much = u32::MAX.to_le_bytes();
    refused(&with(&good, 0x12, &[0xFF, 0xFF]), "this has 65535");
    refused(&with(&good, MESH + 0x1C, &much), "more than any car");
    refused(&with(&good, MESH + 0x1C, &1_000_000u32.to_le_bytes()), "cut off");
    refused(&with(&good, MESH + 0x58, &(u32::MAX - 15).to_le_bytes()), "cut off");
    for at in [0x14, 0x20, 0x24, MESH + 0x28, MESH + 0x2C, MESH + 0x3C, MESH + 0x40, MESH + 0x54] {
        refused(&with(&good, at, &much), "isn't laid out");
    }
}

/// Two things in the same bytes: the second mesh is said to be where the first is, and so are its corners.
#[test]
fn nothing_lies_in_the_same_place_twice() {
    let good = good();
    refused(&with(&good, 0x24, &(MESH as u32).to_le_bytes()), "isn't laid out");
    refused(&with(&good, MESH + 0x60 + 0x54, &(CORNER as u32).to_le_bytes()), "isn't laid out");
    let mut twice = good.clone();
    let place = MESH as u32 + 0x20;
    twice.set_imports(vec![Import::pointer(PAINT, place), Import::pointer(PAINT, place)]).unwrap();
    refused(&twice, "isn't laid out");
    twice.set_imports(vec![Import::pointer(PAINT, place)]).unwrap();
    refused(&twice, "isn't laid out");
}

#[test]
fn corners_of_another_size_are_refused() {
    // With 60 it comes out even by chance, and then there are too few of them.
    for (stride, why) in [(100, "what the shader of its material reads"), (60, "a corner that isn't there")] {
        let other = descriptor(&ELEMENTS, stride);
        let error = Models::default().check(&good(), |_| Layout::read(&other)).unwrap_err().to_string();
        assert!(error.contains(why), "{error}");
    }
}

/// The room is for all models of a pack together.
#[test]
fn many_models_are_too_large_together() {
    let large = model(&vec![(strip(&[0, 1, 2]), corners(180)); 64]);
    let size = large.graphics().unwrap().len();
    let mut models = Models::default();
    for _ in 0..(32 << 20) / size {
        models.check(&large, |_| Ok(layout())).unwrap();
    }
    let error = models.check(&large, |_| Ok(layout())).unwrap_err().to_string();
    assert!(error.contains("larger together"), "{error}");
}

/// Whatever is cut off, in either block, it's an error and no panic.
#[test]
fn a_model_is_whole_or_refused() {
    let good = good();
    let [data, graphics] = [good.data().unwrap(), good.graphics().unwrap()];
    for end in 0..data.len() {
        // Imports have to be within the data, or it isn't a resource at all.
        let mut cut = good.clone();
        cut.set_imports(vec![]).unwrap();
        cut.set_data(data.slice(..end)).unwrap();
        assert!(check(&cut).is_err(), "{end} bytes");
    }
    for end in 0..graphics.len() {
        let mut cut = good.clone();
        cut.set_graphics(graphics.slice(..end));
        assert!(check(&cut).is_err(), "{end} bytes of graphics");
    }
    let mut longer = good.clone();
    longer.set_graphics([&graphics[..], &[0; 128]].concat());
    refused(&longer, "isn't laid out");
}

/// Each byte becomes every other one. Nothing panics, and only a few places may have something else in them at all.
#[test]
fn every_byte_is_looked_at() {
    let good = good();
    let data = good.data().unwrap();
    for at in 0..data.len() {
        // The ball, and each mesh's box but for the way it's turned. The zeros behind the last index can also be more
        // of them, and then it's the first corner once more.
        let is_free = at < 0x10 || at >= MESH && ((at - MESH) % 0x60 < 12 || (at - MESH) % 0x60 == 0x1C);
        for byte in (0..=255).filter(|byte| *byte != data[at]) {
            let is_fine = check(&with(&good, at, &[byte])).is_ok();
            assert!(!is_fine || is_free, "{at:#x} became {byte:#x}");
        }
    }
    let graphics = good.graphics().unwrap();
    for at in 0..graphics.len() {
        let is_filling = |start: usize, used: usize, next: usize| (start + used..next).contains(&at);
        let filling = is_filling(0, 16, 32) || is_filling(32, 180, 224) || is_filling(224, 6, 256);
        let filling = filling || is_filling(256, 108, graphics.len());
        for byte in (0..=255).filter(|byte| *byte != graphics[at]) {
            let is_fine = check(&with_graphics(&good, at, &[byte])).is_ok();
            assert!(!is_fine || !filling, "{at:#x} of the graphics became {byte:#x}");
        }
    }
}

// ---- parts that move ----------------------------------------------------------------------------

fn moving(model: &Resource, meshes: &[u16], by: [i16; 3]) -> Result<Resource> {
    moved(model, meshes, by, |material| {
        assert_eq!(material, PAINT);
        Ok(layout())
    })
}

#[test]
fn only_the_named_parts_move_and_all_the_rest_of_them_stays() {
    let one = moving(&good(), &[1], [100, -7, 0]).unwrap();
    check(&one).unwrap();
    assert_eq!((one.id(), one.data().unwrap().len(), one.imports().unwrap().len()), (ResourceId(1), 0x90, 1));
    let graphics = one.graphics().unwrap();
    assert_eq!(graphics[..6], strip(&[0, 1, 2]));
    let mut wanted = corners(3);
    for corner in wanted.as_chunks_mut::<STRIDE>().0 {
        for (n, by) in [100i16, -7, 0].into_iter().enumerate() {
            let new = i16::from_le_bytes([corner[2 * n], corner[2 * n + 1]]) + by;
            corner[2 * n..2 * n + 2].copy_from_slice(&new.to_le_bytes());
        }
    }
    assert_eq!(graphics[32..32 + wanted.len()], wanted);
    // Both, and by nothing at all.
    let both = moving(&good(), &[0, 1], [0; 3]).unwrap();
    check(&both).unwrap();
    assert_eq!(both.graphics().unwrap(), good().graphics().unwrap());
}

#[test]
fn parts_are_named_once_in_their_order_and_exist() {
    for (meshes, why) in [
        (&[][..], "each once and in their order"),
        (&[0, 0], "each once and in their order"),
        (&[1, 0], "each once and in their order"),
        (&[0, 1, 2], "each once and in their order"),
        (&[2], "part 2 of a model would move, and it only has 2"),
        (&[1, u16::MAX], "part 65535 of a model"),
    ] {
        let said = moving(&good(), meshes, [1; 3]).unwrap_err().to_string();
        assert!(said.contains(why), "{meshes:?}: {said}");
    }
}

/// The first corner is 1638 steps out. None may come out at the other end.
#[test]
fn no_corner_goes_round_the_end() {
    moving(&good(), &[0], [32767 - 1638, 0, 0]).unwrap();
    for by in [[32767 - 1637, 0, 0], [i16::MAX; 3], [0, i16::MAX, 0]] {
        let said = moving(&good(), &[0], by).unwrap_err().to_string();
        assert!(said.contains("further than a car reaches"), "{said}");
    }
}

#[test]
fn a_bone_that_moves_nothing_becomes_the_first() {
    // Four bones and what each counts, and which bones are left.
    for (bones, weights, left) in [
        ([36, 255, 255, 48], [255, 0, 0, 0], [36, 0, 0, 0]),
        ([255, 5, 6, 47], [0, 255, 0, 0], [0, 5, 6, 47]),
        ([255; 4], [0; 4], [0; 4]),
        // The first takes what the others leave.
        ([255, 1, 2, 3], [0, 200, 0, 0], [255, 1, 2, 3]),
        ([1, 255, 2, 3], [200, 55, 0, 0], [1, 255, 2, 3]),
    ] {
        let model = with_graphics(&good(), CORNER + 8, &[bones, weights].concat());
        let new = moving(&model, &[0], [0; 3]).unwrap();
        assert_eq!(new.graphics().unwrap()[CORNER + 8..][..4], left, "{bones:?}, {weights:?}");
    }
}

/// It's always one of the game's that moves, whose sum was looked at. Still, nothing in one makes this panic.
#[test]
fn whatever_is_in_the_original_it_moves_or_is_refused() {
    let good = good();
    for at in 0..good.data().unwrap().len() {
        for byte in 0..=255 {
            drop(moving(&with(&good, at, &[byte]), &[0, 1], [5; 3]));
        }
    }
    let other = descriptor(&ELEMENTS, 100);
    assert!(moved(&good, &[0], [0; 3], |_| Layout::read(&other)).is_err());
    assert!(moving(&states([0, 1, 2]), &[0], [0; 3]).is_err());
}

// ---- which model is drawn when ------------------------------------------------------------------

#[test]
fn what_is_drawn_when_is_read_whole_too() {
    let good = states([0, 1, 2]);
    check_states(&good).unwrap();
    let why = |at: usize, bytes: &[u8]| check_states(&with(&good, at, bytes)).unwrap_err().to_string();
    assert!(why(0x1C, &[3]).contains("a model that isn't there"));
    assert!(why(0x14, &[255]).contains("more of them than any"));
    assert!(why(0x14, &[0]).contains("has no model"));
    assert!(why(0x24, &f32::NAN.to_le_bytes()).contains("no number"));
    assert!(why(0x0C, &(-1f32).to_le_bytes()).contains("no number"));
    let data = good.data().unwrap();
    for at in 0..data.len() {
        // How far each goes, and which is shown.
        let is_free = (0x0C..0x10).contains(&at) || (0x1C..0x23).contains(&at) || (0x24..0x38).contains(&at);
        for byte in (0..=255).filter(|byte| *byte != data[at]) {
            assert!(check_states(&with(&good, at, &[byte])).is_err() || is_free, "{at:#x} became {byte:#x}");
        }
        let mut cut = good.clone();
        cut.set_imports(vec![]).unwrap();
        cut.set_data(data.slice(..at)).unwrap();
        assert!(check_states(&cut).is_err(), "{at} bytes");
    }
    let mut fewer = good.clone();
    fewer.set_imports(good.imports().unwrap()[1..].to_vec()).unwrap();
    assert!(check_states(&fewer).is_err());
}

/// The game may go by the states or by the distances, and either has to be there then.
#[test]
fn each_of_the_first_five_states_has_its_distance() {
    // Right in all the rest, with one model that's shown in each state.
    let drawn = |states: u8, distances: u8| {
        let distances_at = (0x1C + u32::from(states)).next_multiple_of(4);
        let shown_at = distances_at + 4 * u32::from(distances);
        let mut data = numbers(&[shown_at, 0x1C, distances_at, 0, 0]);
        data.extend([1, 0, states, 5, distances, 0, 0, 0]);
        data.resize((shown_at as usize + 4).next_multiple_of(16), 0);
        Resource::new(ResourceId(2), Kind::MODEL, data).with_imports([Import::pointer(ResourceId(1), shown_at)])
    };
    for (states, distances) in [(1, 1), (3, 3), (4, 4), (5, 5), (7, 5)] {
        check_states(&drawn(states, distances)).unwrap();
    }
    for (states, distances) in [(1, 8), (5, 4), (7, 7), (8, 5), (1, 0), (0, 0), (0, 1)] {
        assert!(check_states(&drawn(states, distances)).is_err(), "{states} states and {distances} distances");
    }
}

// ---- layouts ------------------------------------------------------------------------------------

#[test]
fn a_layout_that_nobody_knows_is_refused() {
    let one = |elements: &[[u32; 3]], stride| Layout::read(&descriptor(elements, stride));
    one(&[[1, 13, 0]], 16).unwrap();
    // No place, two of them, one as another kind of number, and what's not on the list.
    for elements in [&[[5, 34, 0]][..], &[[1, 13, 0], [1, 13, 8]], &[[1, 6, 0]], &[[1, 13, 0], [5, 99, 8]]] {
        assert!(one(elements, 16).is_err(), "{elements:?}");
    }
    // Behind the end of a corner, and a corner of no size or a huge one.
    for (at, stride) in [(9, 16), (u32::MAX, 16), (0, 0), (0, 4), (0, usize::MAX)] {
        assert!(one(&[[1, 13, at]], stride).is_err(), "{at}, {stride}");
    }
    let good = descriptor(&ELEMENTS, STRIDE);
    let data = good.data().unwrap();
    for at in 0..data.len() {
        let mut cut = good.clone();
        cut.set_data(data.slice(..at)).unwrap();
        assert!(Layout::read(&cut).is_err(), "{at} bytes");
        for byte in 0..=255 {
            drop(Layout::read(&with(&good, at, &[byte])));
        }
    }
    assert!(Layout::read(&states([0, 1, 2])).is_err());
}

/// Two shaders want the same corners only if they know each element by the same name and store it in the same way.
#[test]
fn layouts_are_the_same_if_all_of_each_element_is() {
    let one = |second: [u32; 3]| Layout::read(&descriptor(&[[1, 13, 0], second, [6, 34, 16]], 24)).unwrap();
    // Four whole numbers of a corner's colour. Nothing in them can be wrong, so none of it is looked at.
    let colour = one([3, 28, 8]);
    let second_colour = 3 | 1 << 8;
    for other in [[4, 28, 8], [second_colour, 28, 8], [3, 30, 8], [3, 28, 12]] {
        assert_ne!(one(other), colour, "{other:?}");
    }
    assert_eq!(one([3, 28, 8]), colour);
    let turned = Layout::read(&descriptor(&[[6, 34, 16], [3, 28, 8], [1, 13, 0]], 24)).unwrap();
    assert_eq!(turned, colour);
}
