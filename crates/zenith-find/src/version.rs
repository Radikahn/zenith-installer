//! Which version of the game a folder has.

use std::path::Path;

use crate::GAME_PROGRAM;

/// The program's size in 1.5.0.0, for one that doesn't say its version.
const SIZE_OF_1_5: u64 = 13_684_056;

/// The versions of the game that we have met. What Zenith or an installer can do with each is theirs to say.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Version {
    /// The first one, built 5 October 2012.
    V1_0_0_0,
    /// The last one, which Steam, the EA app and Origin install. Its `VERSION.TXT` says 1.4.0.0 and its program 1.5.0.0,
    /// and both mean this same build.
    V1_5_0_0,
    /// Another one, with the four numbers that its program says. `None` if it says none.
    Other(Option<String>),
}

impl Version {
    /// Of the game in this folder. `None` if there's no game in it.
    ///
    /// It goes by the program and never by `VERSION.TXT`: that's a file of a few letters which says something else in
    /// 1.5.0.0, and which stays behind when somebody puts another program into the folder.
    pub fn of(folder: &Path) -> Option<Self> {
        let program = std::fs::read(folder.join(GAME_PROGRAM)).ok()?;
        Some(match number(&program) {
            Some(number) => Self::from_number(&number),
            None if program.len() as u64 == SIZE_OF_1_5 => Self::V1_5_0_0,
            None => Self::Other(None),
        })
    }

    /// The version with these four numbers.
    pub fn from_number(number: &str) -> Self {
        match number {
            "1.0.0.0" => Self::V1_0_0_0,
            "1.5.0.0" => Self::V1_5_0_0,
            other => Self::Other(Some(other.to_owned())),
        }
    }

    /// Four numbers, such as `1.0.0.0`, if it's known.
    pub fn number(&self) -> Option<&str> {
        match self {
            Self::V1_0_0_0 => Some("1.0.0.0"),
            Self::V1_5_0_0 => Some("1.5.0.0"),
            Self::Other(number) => number.as_deref(),
        }
    }
}

/// What a Windows program says about itself: four numbers behind a fixed mark.
fn number(program: &[u8]) -> Option<String> {
    // The mark (0xFEEF04BD) and the version of the structure (1.0) that follows it.
    let mark = [0xBD, 0x04, 0xEF, 0xFE, 0, 0, 1, 0];
    let at = memchr::memmem::find(program, &mark)? + mark.len();
    let numbers = program.get(at..at + 8)?;
    let number = |at: usize| u16::from_le_bytes([numbers[at], numbers[at + 1]]);
    Some(format!("{}.{}.{}.{}", number(2), number(0), number(6), number(4)))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A program that says its version, or that doesn't.
    fn game(version: Option<[u16; 4]>, size: usize) -> tempfile::TempDir {
        let mut program = vec![0x11; 100];
        if let Some([a, b, c, d]) = version {
            program.extend([0xBD, 0x04, 0xEF, 0xFE, 0, 0, 1, 0]);
            [b, a, d, c].iter().for_each(|number| program.extend(number.to_le_bytes()));
        }
        program.resize(size.max(program.len()), 0);
        let folder = tempfile::tempdir().unwrap();
        std::fs::write(folder.path().join(GAME_PROGRAM), program).unwrap();
        folder
    }

    #[test]
    fn a_program_says_its_version_or_its_size_does() {
        let of = |version, size| Version::of(game(version, size).path()).unwrap();
        assert_eq!(of(Some([1, 0, 0, 0]), 0), Version::V1_0_0_0);
        assert_eq!(of(Some([1, 5, 0, 0]), 0), Version::V1_5_0_0);
        assert_eq!(of(None, SIZE_OF_1_5 as usize), Version::V1_5_0_0);
        // What it says goes before its size.
        assert_eq!(of(Some([1, 0, 0, 0]), SIZE_OF_1_5 as usize), Version::V1_0_0_0);
        assert_eq!(of(Some([1, 3, 0, 0]), 0), Version::Other(Some("1.3.0.0".into())));
        assert_eq!(of(None, 0), Version::Other(None));
        assert_eq!(Version::of(tempfile::tempdir().unwrap().path()), None);
    }

    #[test]
    fn the_number_is_the_programs() {
        for (version, number) in [([1, 0, 0, 0], "1.0.0.0"), ([1, 5, 0, 0], "1.5.0.0"), ([1, 3, 0, 0], "1.3.0.0")] {
            let folder = game(Some(version), 0);
            std::fs::write(folder.path().join("VERSION.TXT"), "1.4.0.0").unwrap();
            assert_eq!(Version::of(folder.path()).unwrap().number(), Some(number));
        }
        assert_eq!(Version::Other(None).number(), None);
    }
}
