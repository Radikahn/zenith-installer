//! Files that somebody drops onto the installer: a pack, or a zip with packs in it.
//!
//! Both come from strangers. A file goes by its content and not by its name. Of a zip, only what ends like a pack is
//! looked at, in memory: nothing is unpacked to the disk, and no name in it is used for anything.

use std::fs::File;
use std::io::{Read, Seek};
use std::path::Path;

use zenith_pack::{ENDING, MAGIC, Pack};
use zip::ZipArchive;

use crate::{Error, Result};

/// The largest file that a pack can be: see `zenith-pack`.
const MOST_IN_ONE: u64 = 512 << 20;
/// All packs of a zip together. They're in memory at once.
const MOST_IN_ALL: u64 = 1 << 30;
const MOST_PACKS: usize = 64;
/// A zip with more in it than what a mod needs is read to its list, and that's in memory.
const MOST_ENTRIES: usize = 10_000;
/// What a server's own content starts with. Those had the same ending for a while.
const FOR_A_SERVER: &[u8] = b"ZMPPACK";
const ZIPS: [&[u8]; 2] = [b"PK\x03\x04", b"PK\x05\x06"];
const OTHER_ARCHIVES: [&[u8]; 3] = [b"Rar!", b"7z\xBC\xAF\x27\x1C", b"\x1F\x8B"];

/// The packs in a file, each with the name of where it was, to say which one is meant if it can't be read.
#[derive(Debug)]
pub struct Found {
    pub name: String,
    pub pack: Result<Pack>,
}

/// Looks for packs in a file. The error is about the file as a whole.
pub fn packs_in(path: &Path) -> Result<Vec<Found>> {
    let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
    if path.is_dir() {
        return Err(Error::new("This is a folder. Drop the mod's file, or the zip that it came in."));
    }
    let mut file = File::open(path).map_err(Error::file(path))?;
    let mut start = Vec::new();
    (&mut file).take(8).read_to_end(&mut start).map_err(Error::file(path))?;
    file.rewind().map_err(Error::file(path))?;
    if ZIPS.iter().any(|zip| start.starts_with(zip)) {
        return in_zip(file);
    }
    if start.starts_with(FOR_A_SERVER) {
        return Err(Error::new("That's a file for a server, not a mod."));
    }
    if OTHER_ARCHIVES.iter().any(|other| start.starts_with(other)) {
        return Err(Error::new(
            "This is packed in a way that isn't known here. Unpack it first, and drop what's in it.",
        ));
    }
    if !start.starts_with(&MAGIC) {
        return Err(Error::new("This isn't a mod for this installer."));
    }
    Ok(vec![Found { name, pack: whole(file, MOST_IN_ONE) }])
}

fn whole(from: impl Read, most: u64) -> Result<Pack> {
    let mut bytes = Vec::new();
    from.take(most + 1).read_to_end(&mut bytes).map_err(|_| Error::new("It's damaged. Get it again."))?;
    if bytes.len() as u64 > most {
        return Err(Error::new("It's larger than a mod can be."));
    }
    Ok(Pack::from_bytes(bytes)?)
}

/// Whether a name in a zip is one of a pack. Whoever makes a zip on a Mac has a second file for each in it, with the
/// same ending and only notes of the system inside.
fn is_a_pack(name: &str) -> bool {
    let own = name.rsplit(['/', '\\']).next().unwrap_or_default();
    let ending = own.rsplit_once('.').is_some_and(|(_, ending)| ending.eq_ignore_ascii_case(ENDING));
    ending && !own.starts_with("._") && !name.starts_with("__MACOSX/")
}

fn in_zip(file: impl Read + Seek) -> Result<Vec<Found>> {
    let damaged = || Error::new("This zip is damaged. Get it again.");
    let mut zip = ZipArchive::new(file).map_err(|_| damaged())?;
    if zip.len() > MOST_ENTRIES {
        return Err(Error::new("There's far more in this zip than a mod has. Unpack it, and drop only the mod."));
    }
    let mut found = Vec::new();
    let mut left = MOST_IN_ALL;
    for number in 0..zip.len() {
        let Some(Ok(name)) = zip.name_for_index(number).map(|name| name.map(|name| name.into_owned())) else {
            continue;
        };
        if !is_a_pack(&name) {
            continue;
        }
        if found.len() == MOST_PACKS {
            return Err(Error::new(format!(
                "There are more than {MOST_PACKS} mods in this zip. Drop fewer at a time."
            )));
        }
        let entry = zip.by_index(number).map_err(|error| match error {
            zip::result::ZipError::UnsupportedArchive(_) => {
                Error::new("This zip has a password, or is packed in a way that isn't known here. Unpack it first, and drop what's in it.")
            }
            _ => damaged(),
        })?;
        if entry.is_dir() {
            continue;
        }
        // What it says of itself is only a promise, so reading stops there as well.
        let says = entry.size();
        if says > MOST_IN_ONE || says > left {
            return Err(Error::new("There's more in this zip than fits. Unpack it, and drop the mods one by one."));
        }
        left -= says;
        found.push(Found { name, pack: whole(entry, says) });
    }
    if found.is_empty() {
        return Err(Error::new("There's no mod for this installer in this zip."));
    }
    Ok(found)
}
