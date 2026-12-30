//! How much there's room for in each version of the game's program.
//!
//! The program keeps many things in lists and pools of a fixed size. Some of them it doesn't check: with one entry too
//! many it writes over other memory, and crashes at some later point. So whoever adds something asks here first.
//!
//! The numbers are read from the program, and most were reached in the game as well. **A version that
//! isn't here has none.** Then nobody knows more than what the game's own files use, so that's the limit.
//!
//! Where something lies in a file isn't in here. The files say that themselves.

use crate::Version;

/// The sizes of one version.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sizes {
    /// Events, with the game's own.
    pub events: Room,
    /// Where the rivals of an event start: one `Rollout` for each such list.
    pub rivals_starts: usize,
    /// Events that one car may enter.
    pub events_of_a_car: usize,
    /// Events that name this one car themselves.
    pub events_that_name_a_car: usize,
    /// Points of the way from one gate of an event to the next.
    pub way_points: usize,
    /// Marks on that way, such as arrows and barriers.
    pub way_marks: usize,
    /// Jack spots, with the game's own.
    pub jack_spots: usize,
    /// Cars with a jack spot, which the game counts as found.
    pub found_cars: FoundCars,
    /// The pool `GameData`: events, rules and roads.
    pub data: Pool,
    /// The pool `UI_Streaming_FLAPT`: the interface.
    pub interface: Pool,
    /// The pool `CarPool`: the cars' files.
    pub cars: Pool,
    /// The pool `OWGraphics`: the city's files.
    pub city: Pool,
    /// The pool `Sound UI`: the sounds of the interface, of the messages while driving and of the films before events.
    pub sounds: Pool,
    /// The pool of the traffic's files. `None` where nobody has read it yet.
    pub traffic: Option<Pool>,
}

/// One of the game's memory pools: it has a place for each resource, and so much memory for all of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pool {
    pub places: Room,
    /// `None` where it isn't known.
    pub bytes: Option<Room>,
}

/// What the game has room for, and what it has with Zenith's library, which makes some pools larger.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Room {
    pub game: usize,
    pub with_library: usize,
}

/// How the game counts the cars that were found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FoundCars {
    /// All in one list of this length.
    Together(usize),
    /// In five groups with a list of this length for each.
    InFiveGroups(usize),
}

const fn room(game: usize, with_library: usize) -> Room {
    Room { game, with_library }
}

/// A pool that has the same memory with our library.
const fn pool(places: Room, bytes: usize) -> Pool {
    Pool { places, bytes: Some(room(bytes, bytes)) }
}

/// A pool of which only the places are known.
const fn places(game: usize, with_library: usize) -> Pool {
    Pool { places: room(game, with_library), bytes: None }
}

const V1_0_0_0: Sizes = Sizes {
    events: room(370, 370),
    rivals_starts: 100,
    events_of_a_car: 32,
    events_that_name_a_car: 10,
    way_points: 96,
    way_marks: 128,
    jack_spots: 150,
    found_cars: FoundCars::Together(60),
    data: Pool { places: room(1_000, 1_365), bytes: Some(room(2_834_432, 3_358_720)) },
    interface: places(2_500, 2_730),
    cars: places(2_500, 5_461),
    city: places(6_612, 10_922),
    sounds: Pool { places: room(682, 682), bytes: Some(room(4_477_952, 6_050_816)) },
    traffic: None,
};

/// Read from its program on 25 December 2026. The library's larger pools held in two drives on that day. That a build
/// may use the rest up to the last entry isn't tried.
const V1_5_0_0: Sizes = Sizes {
    events: room(430, 494),
    rivals_starts: 110,
    way_points: 116,
    jack_spots: 185,
    found_cars: FoundCars::InFiveGroups(60),
    data: Pool { places: room(1_100, 1_365), bytes: Some(room(3_397_632, 3_921_920)) },
    interface: pool(room(2_560, 2_730), 3_196_928),
    sounds: Pool { places: room(682, 682), bytes: Some(room(4_441_088, 6_013_952)) },
    traffic: Some(pool(room(172, 172), 3_470_848)),
    ..V1_0_0_0
};

impl Sizes {
    /// `None` for a version that nobody has measured.
    pub fn of(version: &Version) -> Option<&'static Self> {
        match version {
            Version::V1_0_0_0 => Some(&V1_0_0_0),
            Version::V1_5_0_0 => Some(&V1_5_0_0),
            Version::Other(_) => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_version_that_nobody_measured_has_no_sizes() {
        assert_eq!(Sizes::of(&Version::Other(Some("1.3.0.0".into()))), None);
        assert_eq!(Sizes::of(&Version::Other(None)), None);
    }

    #[test]
    fn the_later_version_has_room_for_more() {
        let [first, later] = [Version::V1_0_0_0, Version::V1_5_0_0].map(|version| *Sizes::of(&version).unwrap());
        assert_eq!([first.events, later.events].map(|room| (room.game, room.with_library)), [(370, 370), (430, 494)]);
        assert_eq!([first.jack_spots, later.jack_spots], [150, 185]);
        assert!(
            later.data.places.game > first.data.places.game
                && later.interface.places.game > first.interface.places.game
        );
        for sizes in [first, later] {
            for pool in [sizes.data, sizes.interface, sizes.cars, sizes.city].into_iter().chain(sizes.traffic) {
                for room in std::iter::once(pool.places).chain(pool.bytes) {
                    assert!(room.with_library >= room.game, "{pool:?}");
                }
            }
        }
    }
}
