//! Paths to a place inside an object.

use std::borrow::Cow;
use std::fmt;
use std::str::FromStr;

use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use super::Value;
use crate::{Error, NameHash, ResourceId, Result};

/// The way from an object to a value inside it, as text: `Item[GameChangerID=995580].VehicleId`.
///
/// | Step | What |
/// |---|---|
/// | `Name` | a field, by its name |
/// | `0x193ad61b` | a field, by the hash of its name: for fields whose name nobody knows |
/// | `[3]` | an element of a list, counted from 0 |
/// | `[Vehicle=1085007]` | the element of a list whose field has this value |
/// | `[=1085007]` | the element that is this value itself |
///
/// Fields after the first have a dot before them. A value in brackets is a number, `true` or
/// `false`, the 16 digits of a resource's ID, the name of a choice, or a text in quotes. It has
/// to fit exactly one element.
///
/// **In a file that stays, such as a mod, name an element by a field and not by its place.** An
/// element's place changes as soon as another mod puts something before it. Most lists of objects
/// have a field for it: `GameChangerID` is the object's own number.
///
/// Two paths are equal if they say the same, whether by name or by hash. So paths are good as
/// keys, to see whether two edits change the same field.
///
/// ```
/// use zenith_formats::genesys::Path;
///
/// let path: Path = "Item[Vehicle=1085007].Speed[2]".parse()?;
/// assert_eq!(path.to_string(), "Item[Vehicle=1085007].Speed[2]");
/// assert_eq!("Name".parse::<Path>()?, "0x4e616d65".parse()?);
/// # Ok::<(), zenith_formats::Error>(())
/// ```
#[derive(Clone, Debug, PartialEq, Eq, Hash, Default)]
pub struct Path(Vec<Step>);

/// One step of a [`Path`].
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Step {
    Field(FieldName),
    Index(usize),
    /// The element whose field, or which itself, has this value.
    Where {
        field: Option<FieldName>,
        value: Literal,
    },
}

/// The name of a field as somebody wrote it. Only its hash counts.
#[derive(Clone, Debug)]
pub struct FieldName {
    text: String,
    hash: NameHash,
}

impl FieldName {
    pub fn hash(&self) -> NameHash {
        self.hash
    }
}

impl From<NameHash> for FieldName {
    fn from(hash: NameHash) -> Self {
        Self { text: crate::Names::shipped().portable(hash), hash }
    }
}

impl PartialEq for FieldName {
    fn eq(&self, other: &Self) -> bool {
        self.hash == other.hash
    }
}

impl Eq for FieldName {}

impl std::hash::Hash for FieldName {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.hash.hash(state);
    }
}

impl FromStr for FieldName {
    type Err = Error;

    fn from_str(text: &str) -> Result<Self> {
        let text = text.trim();
        let hash = text.parse()?;
        Ok(Self { text: text.trim_end_matches([' ', '?', '*']).to_owned(), hash })
    }
}

/// A value in the brackets of a [`Path`].
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Literal {
    Text(String),
    /// A number, `true`, `false`, an ID or a choice, as it's written.
    Word(String),
}

impl Literal {
    /// Is it this value? What the word means depends on the sort of the value.
    pub fn fits(&self, value: &Value) -> bool {
        match (self, value) {
            (Self::Text(text), Value::Text(value)) => text == value,
            (Self::Word(word), Value::Int(value)) => word.parse() == Ok(*value),
            (Self::Word(word), Value::Float(value)) => word.parse() == Ok(*value),
            (Self::Word(word), Value::Bool(value)) => word.parse() == Ok(*value),
            (Self::Word(word), Value::Choice(choice)) => {
                word.parse() == Ok(choice.value) || word.parse::<NameHash>().is_ok_and(|hash| choice.hash == Some(hash))
            }
            (Self::Word(word), Value::Reference(Some(id)) | Value::Id(id)) => {
                word.parse::<ResourceId>().is_ok_and(|word| word == *id)
            }
            _ => false,
        }
    }

    /// The one that fits this value, if there is any.
    pub fn of(value: &Value) -> Option<Self> {
        match value {
            Value::Text(text) => Some(Self::Text(text.clone())),
            Value::Int(value) => Some(Self::Word(value.to_string())),
            Value::Float(value) => Some(Self::Word(value.to_string())),
            Value::Bool(value) => Some(Self::Word(value.to_string())),
            Value::Choice(choice) => Some(Self::Word(choice.value.to_string())),
            Value::Reference(Some(id)) | Value::Id(id) => Some(Self::Word(id.to_string())),
            _ => None,
        }
    }
}

impl Path {
    pub fn new(steps: impl IntoIterator<Item = Step>) -> Self {
        Self(steps.into_iter().collect())
    }

    pub fn steps(&self) -> &[Step] {
        &self.0
    }

    /// The path to a field of what this one leads to. A path without steps is the object itself.
    pub fn field(&self, name: impl Into<FieldName>) -> Self {
        self.with(Step::Field(name.into()))
    }

    /// The path to an element of the list that this one leads to.
    pub fn index(&self, at: usize) -> Self {
        self.with(Step::Index(at))
    }

    pub(super) fn with(&self, step: Step) -> Self {
        Self(self.0.iter().cloned().chain([step]).collect())
    }

    pub(super) fn up_to(&self, steps: usize) -> Self {
        Self(self.0[..steps].to_vec())
    }
}

impl fmt::Display for Path {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (n, step) in self.0.iter().enumerate() {
            match step {
                Step::Field(name) if n == 0 => f.write_str(&name.text)?,
                Step::Field(name) => write!(f, ".{}", name.text)?,
                Step::Index(at) => write!(f, "[{at}]")?,
                Step::Where { field, value } => {
                    let name = field.as_ref().map_or("", |name| &name.text);
                    match value {
                        // JSON's way to write a text, which the reader below takes apart again.
                        Literal::Text(text) => write!(f, "[{name}={}]", serde_json::Value::from(text.as_str()))?,
                        Literal::Word(word) => write!(f, "[{name}={word}]")?,
                    }
                }
            }
        }
        Ok(())
    }
}

impl FromStr for Path {
    type Err = Error;

    fn from_str(text: &str) -> Result<Self> {
        let wrong = |what: &str| Error::invalid(format!("{text:?} isn't a path into an object: {what}"));
        let mut steps = Vec::new();
        let mut rest = text;
        while !rest.is_empty() {
            if let Some(inside) = rest.strip_prefix('[') {
                let end = end_of_brackets(inside).ok_or_else(|| wrong("a bracket isn't closed"))?;
                steps.push(in_brackets(&inside[..end]).map_err(|error| wrong(&error.to_string()))?);
                rest = &inside[end + 1..];
                if !rest.is_empty() && !rest.starts_with(['.', '[']) {
                    return Err(wrong("after a bracket comes a dot, or another bracket"));
                }
            } else {
                if !steps.is_empty() {
                    // Without a dot, only a bracket could have come.
                    rest = &rest[1..];
                }
                let end = rest.find(['.', '[']).unwrap_or(rest.len());
                steps.push(Step::Field(rest[..end].parse().map_err(|error: Error| wrong(&error.to_string()))?));
                rest = &rest[end..];
            }
        }
        match steps.first() {
            Some(Step::Field(_)) => Ok(Self(steps)),
            _ => Err(wrong("it has to start with the name of a field")),
        }
    }
}

/// Where the bracket ends that was just opened. One in a text in quotes doesn't count.
fn end_of_brackets(inside: &str) -> Option<usize> {
    let (mut quoted, mut escaped) = (false, false);
    inside.bytes().position(|byte| {
        match byte {
            _ if escaped => escaped = false,
            b'\\' if quoted => escaped = true,
            b'"' => quoted = !quoted,
            b']' if !quoted => return true,
            _ => {}
        }
        false
    })
}

fn in_brackets(inside: &str) -> Result<Step> {
    let Some((name, value)) = inside.split_once('=') else {
        let place = inside.trim().parse().map_err(|_| {
            Error::invalid(format!("[{inside}] is neither a place, such as [3], nor a value, such as [Name=\"x\"]"))
        })?;
        return Ok(Step::Index(place));
    };
    let field = if name.trim().is_empty() { None } else { Some(name.parse()?) };
    let value = value.trim();
    let value = if value.starts_with('"') {
        let text = serde_json::from_str(value);
        Literal::Text(text.map_err(|_| Error::invalid(format!("{value} isn't a text in quotes")))?)
    } else if value.is_empty() {
        return Err(Error::invalid(format!("[{inside}] has no value")));
    } else {
        Literal::Word(value.to_owned())
    };
    Ok(Step::Where { field, value })
}

impl Serialize for Path {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Path {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Cow::<str>::deserialize(deserializer)?.parse().map_err(serde::de::Error::custom)
    }
}

impl JsonSchema for Path {
    fn schema_name() -> Cow<'static, str> {
        "Path".into()
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({
            "type": "string",
            "description": "The way to a value inside a GeneSys object: fields by name or by the hash of their name, \
                with dots between them, and elements of lists in brackets, by place or by the value of a field. \
                Examples: \"Item[3].VehicleId\", \"Item[GameChangerID=995580].0x193ad61b\", \"Colours[=0100000000108e4f]\"",
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn path(text: &str) -> Path {
        text.parse().unwrap()
    }

    #[test]
    fn every_step_can_be_written() {
        let text = r#"Item[3].0x193ad61b[Vehicle=1085007][Name="a ] \"b\".c"].Values[=-1.5]"#;
        assert_eq!(path(text).to_string(), text);
        let steps = path(text).steps().to_vec();
        assert_eq!(steps.len(), 7);
        assert_eq!(steps[1], Step::Index(3));
        assert_eq!(steps[2], Step::Field(NameHash(0x193A_D61B).into()));
        let text = Literal::Text("a ] \"b\".c".to_owned());
        assert_eq!(steps[4], Step::Where { field: Some("Name".parse().unwrap()), value: text });
        assert_eq!(steps[6], Step::Where { field: None, value: Literal::Word("-1.5".to_owned()) });
    }

    #[test]
    fn a_name_and_its_hash_are_the_same_path() {
        assert_eq!(path("GameChangerID.Name"), path("0x655d3f5f.0x4e616d65"));
        assert_ne!(path("GameChangerID"), path("Name"));
        // As labels have it, with marks behind the name.
        assert_eq!(path("Font_Asset ?[0]").to_string(), "Font_Asset[0]");
    }

    #[test]
    fn paths_are_put_together() {
        let item = Path::default().field(NameHash::of("GameChangerID")).index(2);
        let expected = "0x655d3f5f[2].0x12345678";
        assert_eq!(item.field(NameHash(0x1234_5678)).to_string(), expected);
    }

    #[test]
    fn what_is_not_a_path_is_refused() {
        for wrong in
            ["", "[0]", ".a", "a.", "a..b", "a[", "a[b]", "a[-1]", "a[b=]", "a[0]b", "a[=\"x]", "a b", "a[a b=1]"]
        {
            assert!(wrong.parse::<Path>().is_err(), "{wrong:?}");
        }
        let error = "Item[three]".parse::<Path>().unwrap_err();
        assert!(error.to_string().contains("neither a place"), "{error}");
    }
}
