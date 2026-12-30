//! Whether all that's to be seen of twelve cars still finds a place in the game's memory.
//!
//! The game keeps it in one pool with a fixed number of places, and a car's file waits for good if it has more resources
//! than places are free, whether or not some of them are there already. A copy can have many cars that mods have added,
//! so what packs may add to one car says nothing about all of them. Here the files of the copy itself are counted.
//! `docs/formats/pack.md` has the reckoning.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use zenith_find::Version;
use zenith_formats::ResourceId;
use zenith_pack::{Game, Pack, Result};

/// So many places there are with Zenith's library, which this crate knows nothing else of.
pub(crate) const PLACES: usize = 5_461;
/// The versions in which cars get more in somebody's own game, as much as [`is_enough`] says. In all others whatever adds to
/// a car is refused.
///
/// None yet: the run in the game is missing, with its twelve largest cars at once and as much on each as this lets in. A
/// version comes in here once that was seen in it.
pub(crate) const SEEN_IN: &[Version] = &[];
/// So many the game has by itself.
const ALONE: usize = 2_500;
/// So many of those stay free. The count is from the files and was never held against a game without Zenith's library, and
/// with one place too few the game waits for good.
const SPARE: usize = 100;
/// So many different cars can be there at once.
const TOGETHER: usize = 12;
/// What all cars share.
const SHARED: &str = "VEHICLES/VEHICLETEX.BNDL";

type Ids = HashSet<ResourceId>;

/// The most places that twelve cars of this copy ask for once the pack is in, each with the largest of its wheels to
/// choose from. What the pack takes out still counts. It's no proof of the largest sum, but it comes close.
pub(crate) fn needed(pack: &Pack, now: &Game) -> Result<usize> {
    counted(Some(pack), &[now])
}

/// Whether somebody's own game has room for a pack, over what's there now.
///
/// In 1.5.0.0 the game's own cars can ask for so many that less than that is free. The game bears that, so a pack fits as
/// well if the most that's asked for stays what it was `before` the first pack. A car that needs few has room then.
pub(crate) fn is_enough(pack: &Pack, before: &Game, now: &Game) -> Result<bool> {
    let most = counted(None, &[before])?.clamp(ALONE - SPARE, ALONE);
    Ok(counted(Some(pack), &[before, now])? <= most)
}

/// What the files of all these ask for together. So whatever has gone from one of them still counts.
fn counted(pack: Option<&Pack>, games: &[&Game]) -> Result<usize> {
    let held = |path: &str| -> Result<Ids> {
        let mut ids = Ids::new();
        for game in games {
            let Some(path) = game.spelled(path) else { continue };
            // The first stream has all that's to be seen. The others have pools of their own.
            ids.extend(game.directory(path)?.entries().iter().filter(|entry| entry.stream == 0).map(|entry| entry.id));
        }
        let changes = pack.iter().flat_map(|pack| &pack.list().files);
        let changes = changes.filter(|change| change.path.eq_ignore_ascii_case(path));
        ids.extend(changes.flat_map(|change| change.added_to_a_car()));
        Ok(ids)
    };
    let (mut always, mut own, mut far) = (held(SHARED)?, BTreeMap::new(), BTreeMap::new());
    let mut wheels = BTreeMap::<String, Vec<Ids>>::new();
    let names: BTreeSet<_> = games.iter().flat_map(|game| game.bundles()).map(str::to_ascii_uppercase).collect();
    for name in &names {
        let path = &**name;
        let Some(name) = name.strip_prefix("VEHICLES/").and_then(|name| name.strip_suffix(".BNDL")) else { continue };
        match name.split('_').collect::<Vec<_>>()[..] {
            // The city's traffic is always there.
            ["VEH", _, "TR"] => always.extend(held(path)?),
            ["VEH", car, "HI"] => drop(own.insert(car.to_owned(), held(path)?)),
            ["VEH", car, "LO"] => drop(far.insert(car.to_owned(), held(path)?)),
            // One design of wheels has three files: its own on this car, its pictures, and what all have on this car.
            ["WHL", car, design] if !["CAR", "SET"].contains(&car) => {
                let mut ids = held(path)?;
                ids.extend(held(&format!("VEHICLES/WHL_CAR_{car}.BNDL"))?);
                ids.extend(held(&format!("VEHICLES/WHL_SET_{design}.BNDL"))?);
                wheels.entry(car.to_owned()).or_default().push(ids);
            }
            _ => {}
        }
    }
    for (car, designs) in wheels {
        for file in [own.get_mut(&car), far.get_mut(&car)].into_iter().flatten() {
            let largest = designs.iter().max_by_key(|ids| ids.difference(file).count());
            file.extend(largest.into_iter().flatten());
        }
    }
    Ok(the_most(&always, &own, &far))
}

/// The player's own car has the larger file, and asks for the most as the last one, when eleven others are there.
fn the_most(always: &Ids, own: &BTreeMap<String, Ids>, far: &BTreeMap<String, Ids>) -> usize {
    let (mut taken, mut fullest) = (always.clone(), Vec::new());
    while fullest.len() < TOGETHER {
        let left = far.iter().filter(|(car, _)| !fullest.contains(car));
        let Some((car, ids)) = left.max_by_key(|(_, ids)| ids.difference(&taken).count()) else { break };
        fullest.push(car);
        taken.extend(ids);
    }
    let asked = own.iter().map(|(last, file)| {
        let others = fullest.iter().filter(|car| **car != last).take(TOGETHER - 1);
        others.flat_map(|car| &far[*car]).chain(always).collect::<HashSet<_>>().len() + file.len()
    });
    asked.max().unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cars(all: &[(&str, std::ops::Range<u64>)]) -> BTreeMap<String, Ids> {
        all.iter().map(|(car, ids)| ((*car).to_owned(), ids.clone().map(ResourceId).collect())).collect()
    }

    #[test]
    fn the_last_one_asks_for_its_whole_file() {
        let always: Ids = (0..10).map(ResourceId).collect();
        let far = cars(&[("1", 0..20), ("2", 15..30), ("3", 100..105)]);
        // 10, and 5 + 15 of the two others, and then all 40, of which 30 are there.
        assert_eq!(the_most(&always, &cars(&[("3", 0..40)]), &far), 30 + 40);
        assert_eq!(the_most(&always, &cars(&[("3", 0..40), ("2", 0..36)]), &far), 30 + 40);
        assert_eq!(the_most(&always, &cars(&[]), &far), 0);
    }

    #[test]
    fn there_are_twelve_at_most() {
        let far: Vec<_> = (0..20).map(|car| (car.to_string(), car * 100..car * 100 + 10 + car)).collect();
        let far = cars(&far.iter().map(|(car, ids)| (car.as_str(), ids.clone())).collect::<Vec<_>>());
        // The eleven largest have 29, 28 and so on to 19.
        assert_eq!(the_most(&Ids::new(), &cars(&[("0", 0..50)]), &far), (19..30).sum::<usize>() + 50);
        // One of them can't be there twice, so the twelfth is.
        assert_eq!(the_most(&Ids::new(), &cars(&[("19", 0..50)]), &far), (18..29).sum::<usize>() + 50);
    }
}
