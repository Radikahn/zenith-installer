use std::borrow::Cow;
use std::fmt;
use std::str::FromStr;

use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use super::Error;

/// The digits of base 40. The place is the value.
const LETTERS: &[u8; 40] = b" -/0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ_";
const LENGTH: usize = 12;

/// The name of an entry, an exit, a parameter or a behaviour: up to twelve capital letters,
/// digits, spaces and `-/_`, packed into 8 bytes.
///
/// ```
/// use zenith_formats::states::Name;
///
/// let name: Name = "ENTER".parse().unwrap();
/// assert_eq!(name.to_string(), "ENTER");
/// assert!("Enter".parse::<Name>().is_err());
/// ```
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Name(u64);

impl Name {
    /// The entry that nearly every state has.
    pub const ENTER: Self = Self::of(b"ENTER");
    /// Stands where an exit doesn't lead out of the network.
    pub(super) const NO_EXIT: Self = Self::of(b"EXITINVALID");

    const fn of(name: &[u8]) -> Self {
        let mut packed = 0;
        let mut at = 0;
        while at < LENGTH {
            let mut digit = 0;
            while at < name.len() && LETTERS[digit] != name[at] {
                digit += 1;
            }
            packed = packed * 40 + digit as u64;
            at += 1;
        }
        Self(packed)
    }

    /// `None` if it's too large for twelve letters.
    pub(super) fn from_packed(packed: u64) -> Option<Self> {
        (packed < 40_u64.pow(LENGTH as u32)).then_some(Self(packed))
    }

    pub(super) fn packed(self) -> u64 {
        self.0
    }
}

impl FromStr for Name {
    type Err = Error;

    fn from_str(name: &str) -> Result<Self, Error> {
        let wrong = name.chars().find(|letter| u8::try_from(*letter).map_or(true, |byte| !LETTERS.contains(&byte)));
        if let Some(letter) = wrong {
            return Err(Error::new(format!(
                "{name:?} can't be a name in the state machine, because of {letter:?}: only A to Z, 0 to 9, spaces, -, / and _"
            )));
        }
        if name.is_empty() || name.len() > LENGTH || name.trim() != name {
            return Err(Error::new(format!(
                "{name:?} can't be a name in the state machine: it has 1 to {LENGTH} letters, and no spaces around them"
            )));
        }
        Ok(Self::of(name.as_bytes()))
    }
}

impl fmt::Display for Name {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut letters = [0; LENGTH];
        let mut rest = self.0;
        for letter in letters.iter_mut().rev() {
            *letter = LETTERS[(rest % 40) as usize];
            rest /= 40;
        }
        f.pad(std::str::from_utf8(&letters).expect("they're all ASCII").trim_end())
    }
}

impl fmt::Debug for Name {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self}")
    }
}

impl Serialize for Name {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Name {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        String::deserialize(deserializer)?.parse().map_err(serde::de::Error::custom)
    }
}

impl JsonSchema for Name {
    fn schema_name() -> Cow<'static, str> {
        "StateName".into()
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({
            "type": "string",
            "description": "A name in the game's state machine, such as ENTER: up to 12 of A to Z, 0 to 9, spaces, -, / and _",
            "pattern": "^[-/0-9A-Z_ ]{1,12}$",
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_packed_as_in_the_game() {
        assert_eq!(Name::ENTER.packed(), 0x66DA_C3DD_D9C0_0000);
        assert_eq!(Name::from_packed(0x66DA_C3DD_D9C0_0000), Some(Name::ENTER));
        for name in ["A", "NO", "EXITINVALID", "RUN_PG_RNNR2", "TO SETTINGS", "A-B/C_9"] {
            assert_eq!(name.parse::<Name>().unwrap().to_string(), name);
        }
        assert_eq!(Name::from_packed(u64::MAX), None);
    }

    #[test]
    fn what_cant_be_a_name() {
        for (name, why) in
            [("", "1 to 12"), ("THIRTEEN_LONG", "1 to 12"), (" A", "no spaces"), ("Ä", "'Ä'"), ("a", "'a'")]
        {
            let error = name.parse::<Name>().unwrap_err().to_string();
            assert!(error.contains(why), "{error}");
        }
    }
}
