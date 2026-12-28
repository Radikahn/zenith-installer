//! Resource IDs.
//!
//! There are two kinds. Most things that designers made have a number from EA's database, and
//! the resource's ID wraps it:
//!
//! ```text
//! 0x01 02 0001 0011b359
//!   |  |    |  `-------- the number: 1160025, the BAC Mono
//!   |  |    `----------- a kind of resource: 1 is the graphics of a vehicle
//!   |  `---------------- an index: 1 is the detailed model, 2 the simple one
//!   `------------------- 1 means "from the database"
//! ```
//!
//! The rest have the CRC-32 of their name in lower case, with zeros above it.

use std::borrow::Cow;
use std::fmt;
use std::ops::Range;
use std::str::FromStr;

use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::Error;

const DATABASE: u64 = 0x01;

/// The numbers for things that we add. No resource of the game has one, no import and no whole
/// number in a GeneSys object. They end before 9,069,681, which a shader of the game has.
///
/// ```
/// assert!(zenith_formats::OUR_NUMBERS.contains(&9_000_100));
/// ```
pub const OUR_NUMBERS: Range<u32> = 9_000_000..9_069_600;

/// The part of [`OUR_NUMBERS`] that nothing of Zenith's own uses: for the mods that people make in their projects.
pub const PROJECT_NUMBERS: Range<u32> = 9_050_000..9_069_600;

/// The numbers that a build gives to the elements of our layouts which have none. The game has nothing there either.
pub const ELEMENT_NUMBERS: Range<u32> = 3_200_000..3_300_000;

/// The ID of a resource: 64 bits, written as 16 hexadecimal digits.
///
/// In JSON it's that text as well, because many readers of JSON lose digits of a number this
/// large. Text may also start with `0x`, and then leave zeros out.
///
/// ```
/// use zenith_formats::{DatabaseId, ResourceId};
///
/// let id: ResourceId = "010200010011b359".parse()?;
/// assert_eq!(id.database(), Some(DatabaseId { number: 1160025, kind: 1, index: 2 }));
/// assert_eq!(ResourceId::of_name("1160025_VehicleSound").database(), None);
/// # Ok::<(), zenith_formats::Error>(())
/// ```
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct ResourceId(pub u64);

/// An ID with a number from the database in it. `ResourceId::from` puts it together.
///
/// ```
/// use zenith_formats::{DatabaseId, ResourceId};
///
/// // A car's own object, which names everything else about it.
/// assert_eq!(ResourceId::from(DatabaseId::new(1085007)).to_string(), "0100000000108e4f");
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DatabaseId {
    pub number: u32,
    pub kind: u16,
    pub index: u8,
}

impl DatabaseId {
    /// Kind 0 and index 0, as most objects of the database have.
    pub fn new(number: u32) -> Self {
        Self { number, kind: 0, index: 0 }
    }
}

impl From<DatabaseId> for ResourceId {
    fn from(id: DatabaseId) -> Self {
        Self(DATABASE << 56 | u64::from(id.index) << 48 | u64::from(id.kind) << 32 | u64::from(id.number))
    }
}

impl ResourceId {
    /// The ID of a resource that goes by a name. Capitals make no difference.
    pub fn of_name(name: &str) -> Self {
        Self(crc32fast::hash(name.to_lowercase().as_bytes()).into())
    }

    /// The parts of an ID from the database, or `None` if this is the hash of a name.
    pub fn database(self) -> Option<DatabaseId> {
        (self.0 >> 56 == DATABASE).then_some(DatabaseId {
            number: self.0 as u32,
            kind: (self.0 >> 32) as u16,
            index: (self.0 >> 48) as u8,
        })
    }

    /// The same ID with another number, if it has the old one. Otherwise unchanged.
    pub fn renumber(self, old: u32, new: u32) -> Self {
        match self.database() {
            Some(id) if id.number == old => DatabaseId { number: new, ..id }.into(),
            _ => self,
        }
    }

    /// What the ID says, for a person: `1160025/kind1/index2` or `name:0011b359`.
    pub fn describe(self) -> String {
        match self.database() {
            Some(DatabaseId { number, kind, index }) => format!("{number}/kind{kind}/index{index}"),
            None => format!("name:{:08x}", self.0),
        }
    }
}

impl fmt::Display for ResourceId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:016x}", self.0)
    }
}

impl fmt::Debug for ResourceId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

impl FromStr for ResourceId {
    type Err = Error;

    /// Refuses short text without `0x`: `1085007` is far more likely a car's number, and would
    /// otherwise be some other resource without a word.
    fn from_str(text: &str) -> Result<Self, Error> {
        let digits = text.strip_prefix("0x").or_else(|| (text.len() == 16).then_some(text));
        digits
            .filter(|digits| digits.bytes().all(|digit| digit.is_ascii_hexdigit()))
            .and_then(|digits| u64::from_str_radix(digits, 16).ok())
            .map(Self)
            .ok_or_else(|| {
                Error::invalid(format!(
                    "{text:?} isn't the ID of a resource, which has 16 hexadecimal digits, such as 0100000000108e4f"
                ))
            })
    }
}

impl Serialize for ResourceId {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for ResourceId {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Cow::<str>::deserialize(deserializer)?.parse().map_err(serde::de::Error::custom)
    }
}

impl JsonSchema for ResourceId {
    fn schema_name() -> Cow<'static, str> {
        "ResourceId".into()
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({
            "type": "string",
            "description": "The ID of a resource: 16 hexadecimal digits, such as 0100000000108e4f",
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MONO: ResourceId = ResourceId(0x0102_0001_0011_B359);

    #[test]
    fn an_id_wraps_a_number() {
        let parts = DatabaseId { number: 1160025, kind: 1, index: 2 };
        assert_eq!(MONO.database(), Some(parts));
        assert_eq!(ResourceId::from(parts), MONO);
        assert_eq!(MONO.describe(), "1160025/kind1/index2");
    }

    #[test]
    fn a_name_is_hashed_without_its_capitals() {
        // The CRC-32 that everybody has: this value is its usual test.
        assert_eq!(ResourceId::of_name("123456789"), ResourceId(0xCBF4_3926));
        assert_eq!(ResourceId::of_name("Texture"), ResourceId::of_name("tEXTURE"));
        assert_eq!(ResourceId::of_name("anything").database(), None);
        assert_eq!(ResourceId::of_name("123456789").describe(), "name:cbf43926");
    }

    #[test]
    fn only_the_right_number_is_changed() {
        assert_eq!(MONO.renumber(1160025, 5), ResourceId(0x0102_0001_0000_0005));
        assert_eq!(MONO.renumber(7, 5), MONO);
        assert_eq!(ResourceId(7).renumber(7, 5), ResourceId(7));
    }

    #[test]
    fn text_has_to_look_like_an_id() {
        assert_eq!("010200010011b359".parse::<ResourceId>().unwrap(), MONO);
        assert_eq!("0x3".parse::<ResourceId>().unwrap(), ResourceId(3));
        for wrong in ["1085007", "", "0x", "0x110200010011b3591", "010200010011b35g", "+10200010011b359"] {
            assert!(wrong.parse::<ResourceId>().is_err(), "{wrong}");
        }
    }

    #[test]
    fn json_has_the_same_text() {
        let json = serde_json::to_string(&MONO).unwrap();
        assert_eq!(json, "\"010200010011b359\"");
        assert_eq!(serde_json::from_str::<ResourceId>(&json).unwrap(), MONO);
        assert!(serde_json::from_str::<ResourceId>("3").is_err());
    }
}
