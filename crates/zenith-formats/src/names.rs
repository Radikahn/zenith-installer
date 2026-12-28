//! Names of GeneSys fields. The game's files only have a hash of each.

use std::borrow::Cow;
use std::collections::HashMap;
use std::fmt;
use std::str::FromStr;
use std::sync::LazyLock;

use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::Error;

/// The hash of the name of a field, a choice or a type. Wherever one is wanted, a name works too.
///
/// It's a CRC-32 with the highest bit first, which starts from the first four characters. So a
/// name of four characters is its own hash.
///
/// Text is the hash in hexadecimal, or any name: names needn't be known to anybody to have a hash.
///
/// ```
/// use zenith_formats::NameHash;
///
/// assert_eq!(NameHash::of("GameChangerID"), NameHash(0x655d3f5f));
/// assert_eq!("0x655d3f5f".parse::<NameHash>()?, "GameChangerID".parse()?);
/// assert_eq!(NameHash::of("Name").0, u32::from_be_bytes(*b"Name"));
/// # Ok::<(), zenith_formats::Error>(())
/// ```
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NameHash(pub u32);

impl NameHash {
    /// `name` has only plain letters in the game. Of others, the bytes of their UTF-8 count.
    pub fn of(name: &str) -> Self {
        let bytes = name.as_bytes();
        // Names under four characters, such as X or Max, go another way, which isn't a real CRC:
        // from the first character, that one twice, and with the lowest byte instead of the highest.
        let Some((first, rest)) = bytes.split_first_chunk() else {
            let step = |value: u32, byte: &u8| (value << 8 | u32::from(*byte)) ^ CRC[(value & 0xFF) as usize];
            return Self(bytes.iter().fold(bytes.first().map_or(0, |&first| first.into()), step));
        };
        let step = |value: u32, byte: &u8| (value << 8 | u32::from(*byte)) ^ CRC[(value >> 24) as usize];
        Self(!rest.iter().fold(!u32::from_be_bytes(*first), step))
    }
}

const CRC: [u32; 256] = {
    let mut table = [0; 256];
    let mut index = 0;
    while index < 256 {
        let mut value = (index as u32) << 24;
        let mut bit = 0;
        while bit < 8 {
            value = value << 1 ^ if value >> 31 == 1 { 0x04C1_1DB7 } else { 0 };
            bit += 1;
        }
        table[index] = value;
        index += 1;
    }
    table
};

impl From<&str> for NameHash {
    fn from(name: &str) -> Self {
        Self::of(name)
    }
}

impl fmt::Display for NameHash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:#010x}", self.0)
    }
}

impl fmt::Debug for NameHash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

impl FromStr for NameHash {
    type Err = Error;

    /// Marks behind a name are left out, so that everything [`Names::label`] gives can be read.
    fn from_str(text: &str) -> Result<Self, Error> {
        let text = without_marks(text);
        if let Some(digits) = text.strip_prefix("0x") {
            return u32::from_str_radix(digits, 16).map(Self).map_err(|_| {
                Error::invalid(format!("{text:?} isn't the hash of a name, which has 8 hexadecimal digits"))
            });
        }
        if text.is_empty() || !text.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_') {
            return Err(Error::invalid(format!(
                "{text:?} isn't the name of a field, which has only letters, digits and underscores"
            )));
        }
        Ok(Self::of(text))
    }
}

impl Serialize for NameHash {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for NameHash {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Cow::<str>::deserialize(deserializer)?.parse().map_err(serde::de::Error::custom)
    }
}

impl JsonSchema for NameHash {
    fn schema_name() -> Cow<'static, str> {
        "NameHash".into()
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({
            "type": "string",
            "description": "The name of a field, such as GameChangerID, or the hash of its name, such as 0x655d3f5f",
        })
    }
}

/// Where a name is from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum NameSource {
    /// Found in the game or in free sources. Its hash proves it, up to chance.
    Found,
    /// Put together from words until the hash fitted. Some fit only by chance.
    Guessed,
    /// From a file on this computer, whose licence keeps it out of the repo. Don't use such a
    /// name in our code or in a mod, because others don't have it. Use the hash.
    Local,
}

/// The names that we know, by their hash.
///
/// ```
/// use zenith_formats::{NameHash, Names};
///
/// let names = Names::shipped();
/// # if !names.is_empty() {
/// assert_eq!(names.label(NameHash(0x655d3f5f)), "GameChangerID");
/// # }
/// assert_eq!(names.label(NameHash(0x12345678)), "0x12345678");
/// ```
#[derive(Clone, Debug, Default)]
pub struct Names(HashMap<NameHash, (String, NameSource)>);

impl Names {
    /// Empty in a build that has no list of names in it.
    pub fn shipped() -> &'static Self {
        static EMPTY: LazyLock<Names> = LazyLock::new(Names::default);
        &EMPTY
    }

    /// Adds names that only this computer has, from the text of a file in the same form. Names
    /// from the repo win, but for a guess that turns out to be known elsewhere.
    pub fn add_local(&mut self, text: &str) {
        for (name, _) in entries(text) {
            let known = self.0.get(&NameHash::of(name));
            if known.is_none_or(|(known, source)| *source != NameSource::Found && known == name) {
                self.0.insert(NameHash::of(name), (name.to_owned(), NameSource::Local));
            }
        }
    }

    pub fn get(&self, hash: NameHash) -> Option<(&str, NameSource)> {
        self.0.get(&hash).map(|(name, source)| (name.as_str(), *source))
    }

    /// For a person: the name, with a question mark if it's a guess and a star if only this
    /// computer knows it, or else the hash.
    pub fn label(&self, hash: NameHash) -> String {
        match self.get(hash) {
            Some((name, NameSource::Found)) => name.to_owned(),
            Some((name, NameSource::Guessed)) => format!("{name} ?"),
            Some((name, NameSource::Local)) => format!("{name} *"),
            None => hash.to_string(),
        }
    }

    /// For a file that others read too, such as a mod: the name if the repo has it, else the hash.
    pub fn portable(&self, hash: NameHash) -> String {
        match self.get(hash) {
            Some((name, NameSource::Found | NameSource::Guessed)) => name.to_owned(),
            _ => hash.to_string(),
        }
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// The names in the text of a file, one per line, and whether each is a guess.
pub(crate) fn entries(text: &str) -> impl Iterator<Item = (&str, bool)> {
    let lines = text.lines().map(str::trim).filter(|line| !line.is_empty() && !line.starts_with('#'));
    lines.map(|line| (without_marks(line), line.ends_with('?')))
}

fn without_marks(name: &str) -> &str {
    name.trim_end_matches([' ', '?', '*'])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_hash_of_a_name() {
        // The game's basic types have the hash of their own name in them.
        let known =
            [("Name", 0x4E61_6D65), ("char", 0x6368_6172), ("float32_t", 0x84C5_35D4), ("Genesys.Object", 0xFB72_5478)];
        for (name, hash) in known {
            assert_eq!(NameHash::of(name), NameHash(hash), "{name}");
        }
        // Shorter names go another way: these are a vector's and a slider's in the game.
        for (name, hash) in [("X", 0x5E9F_1EE7), ("XY", 0x44F0_9125), ("Max", 0x8969_9C0D)] {
            assert_eq!(NameHash::of(name), NameHash(hash), "{name}");
        }
    }
}
