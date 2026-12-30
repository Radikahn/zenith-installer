//! What a player knows a car by.

use zenith_formats::genesys::Types;
use zenith_formats::texts::{Language, Texts};
use zenith_formats::{DatabaseId, Resource, ResourceId, ResourceType};
use zenith_pack::Game;

/// How many are named. A pack can be for all of them.
const NAMED: usize = 3;

/// The cars that these files are of, as the game calls them: "the X, the Y and 2 more". One whose name can't be found
/// goes by its number, because a sentence about it is still better than none.
pub(crate) fn named(files: &[&str], game: &Game) -> String {
    // A car has several files, and to find a name takes a while.
    let mut cars: Vec<(u32, &str)> = Vec::new();
    for file in files {
        if let Some(number) = number_of(file).filter(|number| cars.iter().all(|(known, _)| known != number)) {
            cars.push((number, file));
        }
    }
    let texts = texts(game);
    let (mut names, mut left) = (Vec::new(), cars.len());
    for (number, file) in cars {
        if names.len() == NAMED {
            names.push(format!("{left} more"));
            break;
        }
        left -= 1;
        let name = texts.as_ref().and_then(|texts| name_of(file, number, texts, game));
        let name = name.map_or_else(|| format!("car {number}"), |name| format!("the {name}"));
        // The game has some twice, under the same name.
        if !names.contains(&name) {
            names.push(name);
        }
    }
    in_a_row(&names)
}

/// Some names, with commas and an "and".
pub(crate) fn in_a_row(names: &[String]) -> String {
    match names {
        [first @ .., last] if !first.is_empty() => format!("{} and {last}", first.join(", ")),
        names => names.concat(),
    }
}

fn number_of(file: &str) -> Option<u32> {
    file.to_ascii_uppercase().strip_prefix("VEHICLES/VEH_")?.split('_').next()?.parse().ok()
}

/// The file has an object with the car's number, and that one the number of a text.
fn name_of(file: &str, number: u32, texts: &Texts, game: &Game) -> Option<String> {
    let id = ResourceId::from(DatabaseId::new(number));
    let own = first(game, file, |own, kind| (own, kind) == (id, ResourceType::GENESYS_OBJECT))?;
    let (types, _) = Types::tolerant_from(game.types_in(game.spelled(file)?).ok()?.iter());
    let text = types.read_unchecked(&own).ok()?.field("Name").ok()?.number().ok()?;
    // Some have a sign behind them that only the game's own letters know.
    let is_a_letter = |letter: &char| !('\u{E000}'..='\u{F8FF}').contains(letter);
    let name: String = texts.get(text)?.chars().filter(is_a_letter).collect();
    let name = name.trim();
    (!name.is_empty()).then(|| name.to_owned())
}

fn texts(game: &Game) -> Option<Texts> {
    let texts = first(game, &Language::EnglishUs.path(), |_, kind| kind == ResourceType::LANGUAGE)?;
    Texts::from_bytes(texts.data().ok()?).ok()
}

/// The first thing in a file that's meant.
fn first(game: &Game, file: &str, is_it: impl Fn(ResourceId, ResourceType) -> bool) -> Option<Resource> {
    let file = game.spelled(file)?;
    let directory = game.directory(file).ok()?;
    let entry = directory.entries().iter().find(|entry| is_it(entry.id, entry.kind))?;
    game.resource(file, entry.stream, entry.id).ok()?
}
