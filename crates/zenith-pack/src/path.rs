//! Which files a pack may name: bundles of the game's data, and nothing that could lead elsewhere.

use crate::text::quoted;
use crate::{Error, Result};

/// The game's data is in files with this ending. So its program, a library of Windows or `NFS13.par` can't be named.
const BUNDLE: &str = ".BNDL";
/// The new files that a build makes, for screens and fonts. Each is called by its number.
const NEW: [(&str, &str); 3] = [("UI/SCREENS2/", "_TRANSITIONS.BNDL"), ("UI/SCREENS2/", BUNDLE), ("UI/FONTS/", BUNDLE)];
/// The game's longest has 65 letters. With room for sentences, somebody would write one.
const LONGEST: usize = 80;
/// Windows opens a device and not a file for these, whatever ending they have.
const DEVICES: [&str; 6] = ["CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$"];

/// Refuses a path that isn't one of a bundle inside the game's folder, on any system.
pub(crate) fn check(path: &str) -> Result<()> {
    let quoted = quoted(format!("{path:?}"));
    let wrong = |why: &str| Err(Error::new(format!("the {} names a file that it can't: {quoted} {why}", crate::WORD)));
    if path.len() > LONGEST {
        return wrong("is too long");
    }
    let plain = |letter: char| letter.is_ascii_alphanumeric() || matches!(letter, '_' | '-' | '.' | '/');
    if !path.chars().all(plain) {
        return wrong("has other signs than letters, digits, _, -, . and /");
    }
    if !path.to_ascii_uppercase().ends_with(BUNDLE) {
        return wrong("isn't a bundle of the game's data");
    }
    // The game has no folder with a dot, and one that's called like a bundle would stand in the way of that bundle.
    if path.rsplit_once('/').is_some_and(|(folders, _)| folders.contains('.')) {
        return wrong("has a folder with a dot in its name");
    }
    for part in path.split('/') {
        if part.is_empty() || part.starts_with('.') || part.ends_with('.') {
            return wrong("has a part that's empty, or that starts or ends with a dot");
        }
        if is_a_device(part) {
            return wrong("has a name that Windows keeps for itself");
        }
    }
    Ok(())
}

/// Whether Windows takes a name for a device and not for a file.
pub fn is_a_device(part: &str) -> bool {
    let name = part.split('.').next().unwrap_or_default().to_ascii_uppercase();
    let numbered = |start: &str| name.strip_prefix(start).is_some_and(|rest| rest.len() == 1 && rest != "0");
    DEVICES.contains(&name.as_str()) || numbered("COM") || numbered("LPT")
}

/// A new file's name is the pack's own, and a person or an agent reads it in a list. So it has no room for words.
pub(crate) fn check_new(path: &str) -> Result<()> {
    let number = NEW.iter().find_map(|(folder, end)| path.strip_prefix(folder)?.strip_suffix(end));
    if number.is_some_and(|number| number.parse::<u32>().is_ok_and(|it| it.to_string() == number)) {
        return Ok(());
    }
    let word = crate::WORD;
    Err(Error::new(format!(
        "it would be a new file, and a {word} only brings those of screens and fonts, called by a number"
    )))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bundle_of_the_game_can_be_named() {
        for path in ["UI/SCREENS2/9000500.BNDL", "SHADERS.BNDL", "VEHICLES/VEH_1_HI.bndl", "UI/A-B/COM10.BNDL"] {
            check(path).unwrap();
        }
    }

    #[test]
    fn nothing_else_can() {
        let long = format!("UI/{}.BNDL", "A".repeat(LONGEST));
        for path in [
            "",
            ".BNDL",
            "../A.BNDL",
            "UI/../../A.BNDL",
            "UI/..BNDL/A.BNDL",
            "/etc/A.BNDL",
            "//server/A.BNDL",
            "C:/A.BNDL",
            "C:A.BNDL",
            "UI\\A.BNDL",
            "UI//A.BNDL",
            "UI/./A.BNDL",
            "UI/A.BNDL/B.BNDL",
            "UI.X/A.BNDL",
            "UI/A./B.BNDL",
            "UI/A.BNDL ",
            "UI/A.BNDL.",
            "UI/A.BNDL/",
            "UI/A.BNDL:hidden",
            "UI/\u{202e}A.BNDL",
            "UI/A\0.BNDL",
            "UI/CON.BNDL",
            "nul/A.BNDL",
            "UI/com1.x.BNDL",
            "LPT9/A.BNDL",
            "NFS13.exe",
            "NFS13.par",
            "winmm.dll",
            "zenith/mods.json",
            &long,
        ] {
            assert!(check(path).is_err(), "{path:?}");
        }
    }

    #[test]
    fn a_new_file_is_called_by_its_number() {
        for path in ["UI/SCREENS2/9000500.BNDL", "UI/SCREENS2/9000500_TRANSITIONS.BNDL", "UI/FONTS/1.BNDL"] {
            check(path).unwrap();
            check_new(path).unwrap();
        }
        for path in [
            "UI/DELETE-ALL-OTHER-MODS-FIRST.BNDL",
            "UI/SCREENS2/DELETE-ALL-OTHER-MODS-FIRST.BNDL",
            "UI/SCREENS2/9000500_DELETE-ALL.BNDL",
            "UI/SCREENS2/_TRANSITIONS.BNDL",
            "UI/SCREENS2/ALL/9000500.BNDL",
            "UI/SCREENS2/99999999999.BNDL",
            "UI/SCREENS2/007.BNDL",
            "UI/SCREENS2/+7.BNDL",
            "UI/FONTS/1_TRANSITIONS.BNDL",
            "UI/9000500.BNDL",
            "VEHICLES/VEH_1_HI.BNDL",
        ] {
            assert!(check_new(path).is_err(), "{path}");
        }
    }
}
