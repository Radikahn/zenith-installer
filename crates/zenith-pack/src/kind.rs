//! Which kinds of the game's resources a pack may have to do with.
//!
//! It's a list of what may. The game reads some of the others with nobody looking, and a kind that nobody has thought
//! about is refused until somebody has.

use zenith_formats::ResourceType as Kind;

use crate::{Error, Result, WORD};

/// What the edits that may be in a pack change or make: values and texts, pictures, what a surface is made of and drawn
/// with, letters, what a widget says as JSON, and which screen follows which.
const CHANGED: [Kind; 12] = [
    Kind::GENESYS_OBJECT,
    Kind::LANGUAGE,
    Kind::TEXT_FILE,
    Kind::TEXTURE,
    Kind::MATERIAL,
    Kind::SHADER,
    Kind::SHADER_PROGRAM_BUFFER,
    // Only what it's painted with, or in another way than as bytes: see `make`.
    Kind::RENDERABLE,
    // Which part of a car is drawn when, and where: see `cars`.
    Kind::MODEL,
    Kind::GRAPHICS_SPEC,
    Kind::FONT,
    Kind::HSM_DATA,
];
/// What a copy of a screen or of a material brings along, as the game has it. The files of the interface have the first
/// three, and materials point at the others.
const BROUGHT_ALONG: [Kind; 7] = [
    Kind::GENESYS_TYPE,
    Kind::WAVE,
    Kind::COLOUR_CUBE,
    Kind::MATERIAL_STATE,
    Kind::SAMPLER_STATE,
    Kind::VERTEX_DESCRIPTOR,
    Kind::VERTEX_PROGRAM_STATE,
];

/// The first form of a pack in which there may be anything of this kind.
pub(crate) fn form(kind: Kind) -> u32 {
    if [Kind::MODEL, Kind::GRAPHICS_SPEC].contains(&kind) { 2 } else { 1 }
}

/// Refuses a kind that no pack may take from the game or put elsewhere in it. The world has some of the same kinds as a
/// car, with more in them than anybody looks at here.
pub(crate) fn check_original(kind: Kind, is_of_a_car: bool) -> Result<()> {
    let is_known = CHANGED.contains(&kind) || BROUGHT_ALONG.contains(&kind);
    if is_known && (form(kind) == 1 || is_of_a_car) { Ok(()) } else { Err(not_on_the_list(kind)) }
}

/// Refuses a kind that no pack may make out of bytes.
pub(crate) fn check_made(kind: Kind) -> Result<()> {
    if CHANGED.contains(&kind) { Ok(()) } else { Err(not_on_the_list(kind)) }
}

fn not_on_the_list(kind: Kind) -> Error {
    Error::new(format!("a {WORD} can't do that with a {kind}, only with what screens, pictures and values are made of"))
}
