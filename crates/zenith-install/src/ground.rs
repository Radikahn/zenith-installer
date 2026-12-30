//! What has to be the same for everybody who plays together: where a car can be, and how fast.
//!
//! The game tells the server the sums that came with it, in `zenith/mods.json`. A pack that changes any of what they're
//! made from would make them wrong: the game would claim to be like all others, and the others would see its car jump. So
//! such a pack is refused for now. The lists here say what they're made from.

use std::collections::BTreeSet;

use zenith_formats::genesys::Type;
use zenith_formats::{Resource, ResourceId, ResourceType};
use zenith_pack::{Fit, Game, Pack};

use crate::Result;

const GROUND: [ResourceType; 3] =
    [ResourceType::POLYGON_SOUP_LIST, ResourceType::PROP_OBJECT, ResourceType::PROP_INSTANCE_LIST];
const DRIVING: [&str; 10] = [
    "Genesys.Gen.HandlingBehaviour",
    "Genesys.Gen.NitrousParameters",
    "Genesys.Gen.RaceCarPhysicalDefinition",
    "Genesys.Gen.SuspensionWheel",
    "Genesys.Gen.Vehicle_Gameplay",
    "Genesys.Gen.VehicleInfo",
    "Genesys.Gen.Vehicles.PerformanceUpgrades",
    "Genesys.Gen.WheelSizes",
    "Genesys.Gen.WheelSuspensionConstraint",
    "Genesys.Gen.WheelSuspensionSpringConstraint",
];
const RULES: [(&str, &[&str]); 3] = [
    ("HAWAII/SURFACELIST.BNDL", &["Genesys.Gen.SurfacePhysics", "Genesys.Gen.SurfaceType"]),
    (
        "PHYSICS/PHYSICSCONFIG.BNDL",
        &[
            "Genesys.Gen.CollisionResponses_Global",
            "Genesys.Gen.CollisionResponses_RaceCar",
            "Genesys.Gen.CollisionResponses_World",
            "Genesys.Gen.Physics.CrashingRules",
            "Genesys.Gen.RaceCarHandlingDisruptionEffect",
        ],
    ),
    ("PHYSICS/DAMPINGCONSTRAINTSLIST.BNDL", &["Genesys.Gen.Physics.DampingConstraint"]),
];

/// Why a pack can't go into a copy that's for playing with others, or into somebody's own game, if it can't.
pub(crate) fn refuses(pack: &Pack, fit: &Fit, base: &Game, is_own: bool) -> Result<Option<String>> {
    let because = |what: &str| {
        Some(if is_own {
            format!(
                "This mod changes {what}. Everybody who plays together needs the same, and this is the game that you also \
                 go online with."
            )
        } else {
            format!(
                "This mod changes {what}. On a server everybody needs the same, so it can't go into this copy yet. Ask \
                 your host to put it into theirs."
            )
        })
    };
    for change in &pack.list().files {
        let path = change.path.to_ascii_uppercase();
        if path.starts_with("HAWAII/TRK_UNIT") {
            let made = change.put.iter().map(|put| fit.made(put.made).kind());
            let gone = change.take_out.iter().map(|out| pack.list().originals[out.was].kind);
            if made.chain(gone).any(|kind| GROUND.contains(&kind)) {
                return Ok(because("what's solid in the city"));
            }
            continue;
        }
        let is_a_car = path.strip_prefix("VEHICLES/VEH_").is_some_and(|rest| rest.ends_with("_HI.BNDL"));
        let names = match RULES.iter().find(|(file, _)| *file == path) {
            Some((_, names)) => *names,
            None if is_a_car => &DRIVING,
            None => continue,
        };
        // What each type is called: those in the file, and those where the pack takes its things from.
        let mut known = Vec::new();
        let sources = change.put.iter().flat_map(|put| pack.list().made[put.made].sources());
        let files: BTreeSet<_> = sources.map(|of| &pack.list().originals[of].file).chain([&change.path]).collect();
        for file in files {
            if let Some(file) = base.spelled(file) {
                known.extend(base.types_in(file)?.iter().cloned());
            }
        }
        let counts = |resource: &Resource| match resource.kind() {
            ResourceType::CONVEX_HULL => is_a_car,
            // One that nobody can tell the type of counts.
            ResourceType::GENESYS_OBJECT => name_of(resource, &known).is_none_or(|name| names.contains(&&*name)),
            _ => false,
        };
        let mut gone = Vec::new();
        for out in &change.take_out {
            gone.extend(
                base.spelled(&change.path).map(|file| base.resource(file, out.stream, out.id)).transpose()?.flatten(),
            );
        }
        if change.put.iter().map(|put| fit.made(put.made)).chain(&gone).any(counts) {
            return Ok(because(if is_a_car { "how cars drive" } else { "how cars drive and crash" }));
        }
    }
    Ok(None)
}

/// An object says its type with the first thing that it points at.
fn name_of(object: &Resource, types: &[Resource]) -> Option<String> {
    let id: ResourceId = object.imports().ok()?.iter().find(|import| import.offset == 0)?.id;
    let (ty, _) = Type::read_tolerant(types.iter().find(|ty| ty.id() == id)?).ok()?;
    Some(ty.name()?.to_owned())
}
