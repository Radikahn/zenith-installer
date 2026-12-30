//! What Zenith Installer leaves in somebody's own game while mods are in it.
//!
//! `zenith-install` writes it and knows all about it. The names are here because others have to see them too: a game that
//! has them isn't the unchanged one, and mods and packs are made from that.

use std::path::Path;

/// The file beside the game's program that says that mods are in.
///
/// It's all that lies in a copy's `Game` beside the files that packs change: a number that's in the installer's record
/// too. Once it's gone, this is another `Game`. In somebody's own game it's a list of the files that aren't the original:
/// `docs/installer.md` has its form.
///
/// Whoever only wants to know whether this is the unchanged game asks [`has_added_mods`].
pub const MARK: &str = ".zenith-added";
/// The installer's folder in somebody's own game.
pub const ORIGINALS: &str = "Zenith originals";
/// The originals, in there.
pub const BEFORE: &str = "before";
/// The button of the installer that takes all mods out. Whoever finds such a game tells people about it.
pub const RESTORE: &str = "Restore original game";

/// Whether the installer has put mods into the game in this folder, so that it may not be the unchanged one: the [`MARK`]
/// is there, or originals that it keeps. After a restoring that left a file as it was, there are only those.
///
/// "Zenith with friends" is built without this crate and writes both names out itself: `.zenith-added` and
/// `Zenith originals/before`. So whoever changes one of them here changes it there too.
pub fn has_added_mods(game: &Path) -> bool {
    game.join(MARK).exists() || game.join(ORIGINALS).join(BEFORE).exists()
}

/// What to say to somebody who wants to build a mod from the game in this folder, if the installer has put mods into it.
pub fn why_no_mod_from(game: &Path) -> Option<String> {
    has_added_mods(game).then(|| {
        format!(
            "there are mods in the game in {}, and mods are made from the original files. Open Zenith Installer and \
             choose \"{RESTORE}\", then try again",
            game.display()
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn either_of_the_two_is_enough() {
        let game = tempfile::tempdir().unwrap();
        // The folder alone says nothing: mods can wait in it that aren't in the game.
        fs::create_dir(game.path().join(ORIGINALS)).unwrap();
        assert!(!has_added_mods(game.path()));
        fs::create_dir(game.path().join(ORIGINALS).join(BEFORE)).unwrap();
        assert!(has_added_mods(game.path()));
        fs::remove_dir_all(game.path().join(ORIGINALS)).unwrap();
        assert!(!has_added_mods(game.path()) && why_no_mod_from(game.path()).is_none());
        fs::write(game.path().join(MARK), "1").unwrap();
        assert!(has_added_mods(game.path()));
        let why = why_no_mod_from(game.path()).unwrap();
        assert!(
            why.contains(game.path().to_str().unwrap()) && why.contains("choose \"Restore original game\""),
            "{why}"
        );
    }
}
