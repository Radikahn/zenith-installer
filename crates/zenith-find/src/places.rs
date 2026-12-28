//! Where stores put the game.
//!
//! On a Mac nothing is searched: the game is for Windows, so there it's inside some other program's own folder, and
//! those aren't ours to look through. The person chooses it.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use crate::GAME_PROGRAM;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum System {
    Windows,
    Linux,
    Mac,
}

impl System {
    pub fn this() -> Self {
        if cfg!(windows) {
            Self::Windows
        } else if cfg!(target_os = "macos") {
            Self::Mac
        } else {
            Self::Linux
        }
    }
}

/// A folder that has games in it, one folder for each.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    pub folder: PathBuf,
    /// Whose folder it is, if that's known: `Steam`, `the EA app` or `Origin`.
    pub store: Option<&'static str>,
}

/// The folders in which stores put games.
#[derive(Clone, Debug, Default)]
pub struct Places(Vec<Place>);

/// Below a drive of Windows. The game's name for its folder differs between stores and languages, so whatever is in
/// these is looked at. Assumed from what the stores document, and not seen on a computer that has all of them.
const ON_A_DRIVE: [(&str, Option<&str>); 8] = [
    ("Program Files/EA Games", Some("the EA app")),
    ("Program Files (x86)/EA Games", Some("the EA app")),
    ("EA Games", Some("the EA app")),
    ("Program Files (x86)/Origin Games", Some("Origin")),
    ("Program Files/Origin Games", Some("Origin")),
    ("Origin Games", Some("Origin")),
    ("Program Files (x86)/Electronic Arts", None),
    ("Games", None),
];

/// Where Steam itself may be on a drive of Windows. `SteamLibrary` is its name for a library on another drive.
const STEAM_ON_A_DRIVE: [&str; 4] = ["Program Files (x86)/Steam", "Program Files/Steam", "Steam", "SteamLibrary"];

/// Below the home folder on Linux: Steam's own, and those of its packages for Flatpak and Snap.
const STEAM_ON_LINUX: [&str; 4] = [
    ".local/share/Steam",
    ".steam/steam",
    ".var/app/com.valvesoftware.Steam/.local/share/Steam",
    "snap/steam/common/.local/share/Steam",
];

impl Places {
    pub fn of_this_computer() -> Self {
        let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(PathBuf::from);
        let system = System::this();
        // A and B were floppy disks, and asking for one that isn't there can take long.
        let drives = ('C'..='Z').map(|letter| PathBuf::from(format!("{letter}:\\")));
        let drives: Vec<_> = if system == System::Windows { drives.filter(|d| d.is_dir()).collect() } else { vec![] };
        Self::of(system, &home.unwrap_or_default(), &drives)
    }

    /// For a system with this home folder. `drives` only count on Windows.
    pub fn of(system: System, home: &Path, drives: &[PathBuf]) -> Self {
        let mut places = Self::default();
        match system {
            System::Mac => {}
            System::Windows => drives.iter().for_each(|drive| places.add_drive(drive)),
            System::Linux => {
                let steam = STEAM_ON_LINUX.map(|folder| home.join(folder));
                let libraries: Vec<_> = steam.iter().flat_map(|steam| libraries(steam)).collect();
                for library in &libraries {
                    places.add_library(library);
                    // Each Windows game has a pretended drive C there, and a store may have been installed on one.
                    for game in folders_in(&library.join("steamapps/compatdata")) {
                        places.add_drive(&game.join("pfx/drive_c"));
                    }
                }
                places.add_drive(&home.join(".wine/drive_c"));
                // Where Lutris puts them by default.
                for game in folders_in(&home.join("Games")) {
                    places.add_drive(&game.join("drive_c"));
                }
            }
        }
        places
    }

    pub fn iter(&self) -> impl Iterator<Item = &Place> {
        self.0.iter()
    }

    /// The folders with the game's program, each once.
    pub fn games(&self) -> Vec<Place> {
        // The same folder can be reached by two ways: on Linux, `.steam/steam` is a link.
        let mut seen = BTreeSet::new();
        let inside = |place: &Place| {
            let store = place.store;
            folders_in(&place.folder).into_iter().map(move |folder| Place { folder, store })
        };
        let games = self.iter().flat_map(inside).filter(|game| game.folder.join(GAME_PROGRAM).is_file());
        games.filter(|game| seen.insert(real(&game.folder))).collect()
    }

    fn add_drive(&mut self, drive: &Path) {
        for library in STEAM_ON_A_DRIVE.iter().flat_map(|steam| libraries(&drive.join(steam))) {
            self.add_library(&library);
        }
        self.0.extend(ON_A_DRIVE.map(|(folder, store)| Place { folder: drive.join(folder), store }));
    }

    fn add_library(&mut self, library: &Path) {
        self.0.push(Place { folder: library.join("steamapps/common"), store: Some("Steam") });
    }
}

/// The folder with links resolved, to compare it with another.
pub fn real(folder: &Path) -> PathBuf {
    folder.canonicalize().unwrap_or_else(|_| folder.to_owned())
}

/// In the order of their names, so that the answer is the same each time.
fn folders_in(folder: &Path) -> Vec<PathBuf> {
    let entries = std::fs::read_dir(folder).into_iter().flatten().flatten();
    let mut folders: Vec<_> = entries.map(|entry| entry.path()).filter(|path| path.is_dir()).collect();
    folders.sort();
    folders
}

/// Steam's own library and those that it lists on other drives.
fn libraries(steam: &Path) -> Vec<PathBuf> {
    let list = std::fs::read(steam.join("steamapps/libraryfolders.vdf")).unwrap_or_default();
    let mut found = vec![steam.to_owned()];
    found.extend(listed(&String::from_utf8_lossy(&list)));
    found
}

/// The folders in Steam's list: `"path" "D:\\SteamLibrary"`, or `"1" "D:\\SteamLibrary"` in older ones. There are
/// other pairs of numbers in it, for the games' sizes, but no folder is a mere number.
fn listed(list: &str) -> Vec<PathBuf> {
    let pairs = list.lines().filter_map(|line| {
        let words = quoted(line);
        <[String; 2]>::try_from(words).ok()
    });
    let is_name = |name: &str| name.eq_ignore_ascii_case("path") || name.bytes().all(|byte| byte.is_ascii_digit());
    let folders = pairs.filter(|[name, value]| is_name(name) && value.contains(['/', '\\']));
    folders.map(|[_, folder]| PathBuf::from(folder)).collect()
}

/// The words in quotation marks. A backslash makes the next character count as it is.
fn quoted(line: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word: Option<String> = None;
    let mut characters = line.chars();
    while let Some(character) = characters.next() {
        match (character, &mut word) {
            ('"', Some(_)) => words.extend(word.take()),
            ('"', None) => word = Some(String::new()),
            ('\\', Some(word)) => word.extend(characters.next()),
            (other, Some(word)) => word.push(other),
            (_, None) => {}
        }
    }
    words
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steams_list_is_read_in_both_forms() {
        let new = r#"
"libraryfolders"
{
	"0"
	{
		"path"		"C:\\Program Files (x86)\\Steam"
		"label"		""
		"totalsize"		"0"
		"apps"
		{
			"228980"		"411204021"
		}
	}
	"1"
	{
		"path"		"/mnt/games/My \"best\" ones"
	}
}"#;
        let folders = [r"C:\Program Files (x86)\Steam", r#"/mnt/games/My "best" ones"#].map(PathBuf::from);
        assert_eq!(listed(new), folders);
        let old = r#""LibraryFolders" { "TimeNextStatsReport" "1561"
	"1"		"D:\\SteamLibrary""#;
        assert_eq!(listed(old), [PathBuf::from(r"D:\SteamLibrary")]);
        assert!(listed("\"path\" \"never ends").is_empty());
    }
}
