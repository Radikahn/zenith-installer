//! What's sold separately stays between the player and the game.
//!
//! Later versions of the game have cars and events in their files that belong to packs, and objects that say who owns
//! or can buy what. A mod may not give any of that to somebody, or take a question about it away. This module has the
//! names by which such things are known, and one comparison of a resource before and after: [`refuse`]. Whoever changes
//! or passes on files of the game for somebody asks it, so that there's one rule and not several that drift apart.
//!
//! - **It looks at what comes out,** and not at how somebody got there.
//! - **It goes by names alone:** those of types, fields and conditions. What such an object does isn't looked into.
//! - **What it can't tell, it refuses,** with what to do about it.

pub mod states;

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fmt;

use serde::de::{Deserialize, Deserializer, MapAccess, SeqAccess, Visitor};
use serde_json::Value as Json;

use crate::genesys::{Struct, Types, UNIQUE_ID, Value};
use crate::states::StateMachine;
use crate::vehicles::{Vehicle, VehicleList};
use crate::{Import, NameHash, Names, Resource, ResourceId, ResourceType};

/// The number of the pack that the game itself is.
pub const THE_GAME: u32 = 17_127;

/// A type with one of these in its name is about owning or buying. An unlock is too: one that asks for nothing would
/// give a car to everybody.
const TYPES: [&str; 8] =
    ["entitlement", "nucleus", "gamepack", "gameunlock", "livery", "dlc", "rolloutconfig", "thankyou"];
/// Or one that starts with this.
const STORE: &str = "genesys.gen.store";
/// The one type of the game's objects that has no name, in both versions: a number of its own and a list of any objects,
/// such as all races.
const LIST: ResourceId = ResourceId(0x0100_0000_FFFF_FFF8);
/// The fields that say which pack something belongs to, or what one has to own for it.
const PACK_OF_AN_EVENT: NameHash = NameHash(0x2E1D_66C7);
const FIELDS: [&str; 5] =
    ["Entitlement_Required", "Entitlement", "Entitlements", "EntitlementTag", "NucleusEntitlement"];
/// An object's own number, and that of an element in a list.
const OWN_NUMBER: NameHash = NameHash(0x655D_3F5F);
/// Smaller numbers are amounts and places in lists far more often than cars or events.
const SMALLEST_NUMBER: i64 = 10_000;

const NOT_OURS: &str = "Who has that is between the player and the game";

/// Why a change isn't made, as a sentence for whoever asked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refusal {
    message: String,
    is_about_a_sign: bool,
}

impl Refusal {
    pub fn new(message: impl Into<String>) -> Self {
        Self { message: message.into(), is_about_a_sign: false }
    }

    /// Whether all that's wrong is a lost condition about a pack's [sign](About::Sign), such as whether its icon shows.
    pub fn is_about_a_sign(&self) -> bool {
        self.is_about_a_sign
    }

    /// Keeps one about a sign for the end, so that it hides nothing worse.
    fn put_off(self, kept: &mut Option<Self>) -> Result<(), Self> {
        if !self.is_about_a_sign {
            return Err(self);
        }
        kept.get_or_insert(self);
        Ok(())
    }
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for Refusal {}

/// Something that a resource leads to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Lead {
    Resource(ResourceId),
    /// A number of the game's database, such as a car's.
    Number(u32),
}

impl fmt::Display for Lead {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Resource(id) => id.fmt(f),
            Self::Number(number) => number.fmt(f),
        }
    }
}

/// Says whether what something leads to is sold separately: a car that [isn't the game's own](is_the_games), what's
/// only in such a car's files, or an object that [says so itself](says_so).
pub type IsSold<'a> = dyn Fn(Lead) -> Result<bool, Refusal> + 'a;

/// Whether this row of the car list is a car that comes with the game. In 1.0.0.0 all of them are. Later versions also
/// have a row for each livery of a car, and cars of other packs. A made-up list says nothing about packs.
pub fn is_the_games(row: &Vehicle) -> bool {
    row.number() == row.id && matches!(row.game_pack_id, 0 | THE_GAME)
}

/// Whether a type with this name is about owning or buying something.
pub fn is_about_owning(type_name: &str) -> bool {
    let name = type_name.to_ascii_lowercase();
    name.starts_with(STORE) || TYPES.iter().any(|word| name.contains(word))
}

/// Whether an object is about owning or buying, or says of itself or of a part of it that it belongs to another pack
/// than the game itself. Nothing is copied from such a one, and nothing new leads to it.
pub fn says_so(object: &Struct) -> bool {
    object.ty().name().is_some_and(is_about_owning)
        || Marks::of(object).all.keys().any(|mark| matches!(mark.what, What::Whole(_) | What::Pack(_)))
}

/// The text of a resource of type [`TEXT_FILE`](ResourceType::TEXT_FILE): its length, the text, and zeros behind it.
/// `None` if it's laid out in another way.
pub fn text_in(data: &[u8]) -> Option<&str> {
    let (length, rest) = data.split_first_chunk()?;
    let (text, zeros) = rest.split_at_checked(u32::from_le_bytes(*length) as usize)?;
    let text = std::str::from_utf8(text).ok()?;
    zeros.iter().all(|byte| *byte == 0).then(|| text.trim_end_matches('\0'))
}

/// The first name that stands twice in one object of this JSON, at any depth. `None` too if it isn't JSON.
///
/// Whoever reads such a text takes the one or the other, and says nothing. So what's in the first would be hidden from
/// us, and the game may well take that one. A name and its hash are the same name.
pub fn said_twice(text: &str) -> Option<String> {
    /// A value that keeps nothing of itself but such a name.
    struct Twice(Option<String>);

    impl<'de> Deserialize<'de> for Twice {
        fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
            from.deserialize_any(Look)
        }
    }

    struct Look;

    impl<'de> Visitor<'de> for Look {
        type Value = Twice;

        fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
            f.write_str("JSON")
        }

        fn visit_bool<E>(self, _: bool) -> Result<Twice, E> {
            Ok(Twice(None))
        }

        fn visit_i64<E>(self, _: i64) -> Result<Twice, E> {
            Ok(Twice(None))
        }

        fn visit_u64<E>(self, _: u64) -> Result<Twice, E> {
            Ok(Twice(None))
        }

        fn visit_f64<E>(self, _: f64) -> Result<Twice, E> {
            Ok(Twice(None))
        }

        fn visit_str<E>(self, _: &str) -> Result<Twice, E> {
            Ok(Twice(None))
        }

        fn visit_unit<E>(self) -> Result<Twice, E> {
            Ok(Twice(None))
        }

        fn visit_seq<A: SeqAccess<'de>>(self, mut items: A) -> Result<Twice, A::Error> {
            let mut found = None;
            while let Some(Twice(inside)) = items.next_element()? {
                found = found.or(inside);
            }
            Ok(Twice(found))
        }

        fn visit_map<A: MapAccess<'de>>(self, mut entries: A) -> Result<Twice, A::Error> {
            let (mut found, mut known) = (None, HashSet::new());
            while let Some((name, Twice(inside))) = entries.next_entry::<String, Twice>()? {
                let is_new = known.insert(name.parse().unwrap_or_else(|_| NameHash::of(&name)));
                found = found.or(inside).or((!is_new).then_some(name));
            }
            Ok(Twice(found))
        }
    }

    serde_json::from_str::<Twice>(text).ok()?.0
}

/// Holds a resource against what the game has there, and says why the change can't be made if it touches what's sold
/// separately.
///
/// `before` is the resource in whose place the new one comes, and for one in a new place the game's own with the same
/// ID, if there is any. Without `after`, it's taken out. `types` has to have the types of both objects.
pub fn refuse(
    before: Option<&Resource>,
    after: Option<&Resource>,
    types: &Types,
    is_sold: &IsSold,
) -> Result<(), Refusal> {
    let Some(after) = after else {
        return before.map_or(Ok(()), |before| taken_out(before, types));
    };
    if let Some(before) = before {
        if before.same_content(after).map_err(cant_tell)? {
            return Ok(());
        }
        if before.kind() != after.kind() {
            return Err(Refusal::new(format!("it would be a {} where the game has a {}", after.kind(), before.kind())));
        }
    }
    match after.kind() {
        ResourceType::VEHICLE_LIST => {
            Err(Refusal::new(format!("the list of cars says which pack a car belongs to. {NOT_OURS}")))
        }
        ResourceType::GENESYS_TYPE => {
            Err(Refusal::new("a type of the game's database can't be changed: nobody could tell what its objects are"))
        }
        ResourceType::HSM_DATA => {
            let Some(before) = before else {
                return Err(Refusal::new("the game has only the state machines that it has"));
            };
            let read =
                |resource: &Resource| StateMachine::from_bytes(resource.data().map_err(cant_tell)?).map_err(cant_tell);
            states::refuse(&read(before)?, &read(after)?, is_sold).map_err(|refused| refused.why)
        }
        ResourceType::GENESYS_OBJECT => {
            let read = |resource| types.read_unchecked(resource).map_err(cant_tell);
            in_object(before.map(read).transpose()?.as_ref(), &read(after)?, is_sold)
        }
        _ => in_others(before, after, is_sold),
    }
}

fn cant_tell(error: impl fmt::Display) -> Refusal {
    Refusal::new(format!("it can't be read, so nobody can tell whether it's about what's sold separately: {error}"))
}

fn nameless(what: &str) -> Refusal {
    Refusal::new(format!(
        "{what} has no name that can be read, so nobody can tell whether it's about owning or buying something. Leave it \
         as the game has it"
    ))
}

fn about_owning(name: &str) -> Refusal {
    Refusal::new(format!("it's a {name}, which is about owning or buying something. {NOT_OURS}"))
}

fn taken_out(before: &Resource, types: &Types) -> Result<(), Refusal> {
    match before.kind() {
        ResourceType::VEHICLE_LIST => Err(Refusal::new("the list of cars can't be taken out")),
        ResourceType::GENESYS_OBJECT if says_so(&types.read_unchecked(before).map_err(cant_tell)?) => {
            Err(Refusal::new(format!("it belongs to what's sold separately, so it can't be taken out. {NOT_OURS}")))
        }
        ResourceType::GENESYS_OBJECT | ResourceType::LANGUAGE => Ok(()),
        ResourceType::GENESYS_TYPE => match types.get(before.id()).and_then(|ty| ty.name()) {
            Some(name) if is_about_owning(name) => Err(about_owning(name)),
            _ => Ok(()),
        },
        ResourceType::HSM_DATA => Err(Refusal::new("the state machine can't be taken out")),
        // Its object may go too, and then nobody would see it. That isn't looked at, so it stays.
        _ => match words(before.data().map_err(cant_tell)?).keys().next() {
            Some(word) => {
                Err(Refusal::new(format!("it has the condition {word:?}, so it can't be taken out. {NOT_OURS}")))
            }
            None => Ok(()),
        },
    }
}

fn in_object(before: Option<&Struct>, after: &Struct, is_sold: &IsSold) -> Result<(), Refusal> {
    for object in before.into_iter().chain([after]) {
        match object.ty().name() {
            // It's a list of whatever is in it. That has types with names, and is looked at one by one.
            None if object.ty().id() == LIST => {}
            None => {
                return Err(nameless(&format!("its type {}", object.ty().id())));
            }
            Some(name) if is_about_owning(name) => return Err(about_owning(name)),
            Some(_) => {}
        }
    }
    Marks::of(after).hold_against(&before.map(Marks::of).unwrap_or_default(), is_sold)
}

/// Texts of the interface have the same in another form. Of other types only what they point at is known, and the words
/// in them.
fn in_others(before: Option<&Resource>, after: &Resource, is_sold: &IsSold) -> Result<(), Refusal> {
    let old = before.map(|before| before.data().map_err(cant_tell)).transpose()?;
    let new = after.data().map_err(cant_tell)?;
    let mut sign = None;
    // Texts for people, where such a word is only a word.
    if after.kind() != ResourceType::LANGUAGE {
        let (had, has) = (words(old.map_or(&[], |data| data)), words(new));
        for (word, _) in had.iter().filter(|(word, count)| has.get(*word).is_none_or(|now| now < count)) {
            let message = format!(
                "it had the condition {word:?} in the game, and has it less often now. Leave those conditions as they \
                 are. {NOT_OURS}"
            );
            lost(word, message).put_off(&mut sign)?;
        }
    }
    if after.kind() == ResourceType::TEXT_FILE {
        if let Some(name) = text_in(new).and_then(said_twice) {
            return Err(Refusal::new(format!(
                "it says {name:?} twice in one object, so nobody can tell which one counts. Leave one of them out"
            )));
        }
        let json = |data: &[u8]| text_in(data).and_then(|text| serde_json::from_str::<Json>(text).ok());
        let before = old.and_then(|data| json(data)).map(|json| Marks::of_json(&json)).unwrap_or_default();
        if let Some(after) = json(new) {
            Marks::of_json(&after).hold_against(&before, is_sold).or_else(|refusal| refusal.put_off(&mut sign))?;
        }
    }
    let targets = |resource: &Resource| -> Result<BTreeSet<ResourceId>, Refusal> {
        Ok(resource.imports().map_err(cant_tell)?.iter().map(|Import { id, .. }| *id).collect())
    };
    let had = before.map(targets).transpose()?.unwrap_or_default();
    targets(after)?.difference(&had).try_for_each(|id| leads_to(Lead::Resource(*id), is_sold))?;
    sign.map_or(Ok(()), Err)
}

fn leads_to(lead: Lead, is_sold: &IsSold) -> Result<(), Refusal> {
    // Things of the game itself say with this number that they are.
    if matches!(lead, Lead::Number(THE_GAME)) || matches!(lead, Lead::Resource(id) if is_the_games_id(id)) {
        return Ok(());
    }
    match is_sold(lead)? {
        true => Err(Refusal::new(format!(
            "it leads to {lead}, which is sold separately, and didn't in the game. {NOT_OURS}"
        ))),
        false => Ok(()),
    }
}

// ---- what's sold in a game ----------------------------------------------------------------------

/// The cars and the packs that aren't the game's own, by their numbers.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Separate {
    cars: BTreeSet<u32>,
    packs: BTreeSet<u32>,
}

impl Separate {
    pub fn of(list: &VehicleList) -> Self {
        let mut found = Self::default();
        for row in list.vehicles().iter().filter(|row| !is_the_games(row)) {
            found.cars.insert(row.number());
            if ![0, THE_GAME].contains(&row.game_pack_id) {
                found.packs.insert(row.game_pack_id);
            }
        }
        found
    }

    pub fn has(&self, number: u32) -> bool {
        self.cars.contains(&number) || self.packs.contains(&number)
    }

    /// Whether a file belongs to one of them: it has the number in its name then.
    pub fn has_file(&self, path: &str) -> bool {
        let numbers = path.split(|letter: char| !letter.is_ascii_digit()).filter_map(|digits| digits.parse().ok());
        // Smaller ones count something, as in `SCREENS2`.
        numbers.filter(|number| i64::from(*number) >= SMALLEST_NUMBER).any(|number| self.has(number))
    }
}

/// What [`is_sold`] has to know of somebody's game. The errors are for a person.
pub trait Look {
    fn separate(&self) -> Result<&Separate, String>;
    /// Every resource that has this number of the database in its ID.
    fn with_number(&self, number: u32) -> Result<Vec<ResourceId>, String>;
    /// The files that have it. None if the game doesn't.
    fn files(&self, id: ResourceId) -> Result<Vec<String>, String>;
    /// If it's an object, all copies of it that differ.
    fn objects(&self, id: ResourceId) -> Result<Vec<Struct>, String>;
}

/// Whether something that a resource leads to is sold separately.
pub fn is_sold(game: &dyn Look, lead: Lead) -> Result<bool, Refusal> {
    let is_itself = |id: ResourceId| -> Result<bool, String> {
        let (separate, files) = (game.separate()?, game.files(id)?);
        Ok(id.database().is_some_and(|own| separate.has(own.number))
            || !files.is_empty() && files.iter().all(|file| separate.has_file(file))
            || game.objects(id)?.iter().any(says_so))
    };
    let look = || match lead {
        Lead::Number(number) if game.separate()?.has(number) => Ok(true),
        Lead::Number(number) => {
            game.with_number(number)?.into_iter().try_fold(false, |is, id| Ok(is || is_itself(id)?))
        }
        Lead::Resource(id) => is_itself(id),
    };
    look().map_err(|error: String| {
        Refusal::new(format!("nobody can tell whether {lead}, which it leads to, is sold separately: {error}"))
    })
}

// ---- conditions ---------------------------------------------------------------------------------

/// What a text of the game's interface asks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum About {
    /// Whether the player owns something, or can buy it.
    Owned,
    /// Which pack's sign something has.
    Sign,
}

pub fn about(text: &str) -> Option<About> {
    let (mut found, sign) = (words_of(text), text.to_ascii_lowercase().contains("gamepack"));
    if found.any(asks_for_owning) { Some(About::Owned) } else { sign.then_some(About::Sign) }
}

fn lost(condition: &str, message: String) -> Refusal {
    Refusal { message, is_about_a_sign: about(condition) == Some(About::Sign) }
}

fn asks_for_owning(word: &str) -> bool {
    word.contains("IsEntitledTo") || word.starts_with("Is") && word.ends_with("Purchasable")
}

fn is_condition(word: &str) -> bool {
    about(word).is_some()
}

fn words_of(text: &str) -> impl Iterator<Item = &str> {
    text.split(|letter: char| !letter.is_ascii_alphanumeric() && letter != '_').filter(|word| !word.is_empty())
}

/// How often each word about owning is in some data, whatever else is in there.
fn words(data: &[u8]) -> BTreeMap<String, usize> {
    let mut found = BTreeMap::new();
    for word in data.split(|byte| !byte.is_ascii_alphanumeric() && *byte != b'_') {
        // The shortest one is longer than this, and most of what isn't text is in short pieces.
        if let Ok(word) = std::str::from_utf8(word)
            && word.len() >= 8
            && is_condition(word)
        {
            *found.entry(word.to_owned()).or_default() += 1;
        }
    }
    found
}

// ---- what an object says ------------------------------------------------------------------------

/// Something in an object that counts here, and where it is: in which element, by that one's own number, and through
/// which fields. Places in lists don't count, because an element moves when another one comes before it.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Mark {
    /// `None` for the object itself, whatever its number is. With another number it would otherwise count as gone, and
    /// its conditions with it.
    element: Option<i64>,
    fields: Vec<NameHash>,
    what: What,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum What {
    /// A struct whose type is about owning, with all that's in it.
    Whole(String),
    /// Something in a [`LIST`] whose type has no name, with all that's in it: nobody can tell what it's about.
    Nameless(String),
    /// A field that says which pack it belongs to, if that's another than the game itself.
    Pack(String),
    /// A text that asks what somebody owns.
    Condition(String),
    Lead(Lead),
}

#[derive(Default)]
struct Marks {
    /// How often there's each.
    all: BTreeMap<Mark, usize>,
    /// Every element that there is, also those without a mark.
    elements: BTreeSet<Option<i64>>,
}

/// Where the walk through an object is.
#[derive(Clone, Default)]
struct Here {
    element: Option<i64>,
    fields: Vec<NameHash>,
}

impl Here {
    fn with(&self, field: NameHash) -> Self {
        let mut deeper = self.clone();
        deeper.fields.push(field);
        deeper
    }

    fn element(number: i64) -> Self {
        Self { element: Some(number), fields: Vec::new() }
    }
}

fn says_the_pack(field: NameHash) -> bool {
    field == PACK_OF_AN_EVENT || FIELDS.iter().any(|name| NameHash::of(name) == field)
}

impl Marks {
    fn of(object: &Struct) -> Self {
        let mut marks = Self::default();
        marks.fields(object, &Here::default());
        if object.ty().id() == LIST {
            // Each of these could be an object of its own, and is judged like one. Parts of other objects often have no
            // name, such as what an element of a screen is drawn with.
            for (field, value) in object.fields() {
                let items = if let Value::List(items) = value { items.as_slice() } else { &[] };
                for item in
                    items.iter().filter(|item| matches!(item, Value::Struct(item) if item.ty().name().is_none()))
                {
                    marks.add(&Here::default().with(field.hash), What::Nameless(plain(item)));
                }
            }
        }
        marks
    }

    fn of_json(json: &Json) -> Self {
        let mut marks = Self::default();
        match json {
            Json::Object(entries) => marks.entries(entries, &Here::default()),
            _ => marks.json(json, &Here::default()),
        }
        marks
    }

    fn add(&mut self, here: &Here, what: What) {
        let mark = Mark { element: here.element, fields: here.fields.clone(), what };
        *self.all.entry(mark).or_default() += 1;
    }

    fn object(&mut self, object: &Struct, here: &Here) {
        let number = match object.find_field(OWN_NUMBER) {
            Some(Value::Int(number)) => Some(*number),
            _ => None,
        };
        self.fields(object, &number.map_or_else(|| here.clone(), Here::element));
    }

    fn fields(&mut self, object: &Struct, here: &Here) {
        self.elements.insert(here.element);
        for (field, value) in object.fields() {
            let there = here.with(field.hash);
            if says_the_pack(field.hash) {
                if !is_the_game_itself(value) {
                    self.add(&there, What::Pack(plain(value)));
                }
            } else {
                self.value(value, field.type_id == Some(UNIQUE_ID), &there);
            }
        }
    }

    fn value(&mut self, value: &Value, is_number_of_the_database: bool, here: &Here) {
        match value {
            Value::Struct(object) if object.ty().name().is_some_and(is_about_owning) => {
                self.add(here, What::Whole(plain(value)));
            }
            Value::Struct(object) => self.object(object, here),
            Value::List(values) => {
                values.iter().for_each(|value| self.value(value, is_number_of_the_database, here));
            }
            Value::Text(text) => self.text(text, here),
            Value::Int(number) => self.number(*number, is_number_of_the_database, here),
            Value::Id(id) | Value::Reference(Some(id)) => self.add(here, What::Lead(Lead::Resource(*id))),
            Value::Reference(None) | Value::Nothing | Value::Float(_) | Value::Bool(_) | Value::Choice(_) => {}
        }
    }

    fn number(&mut self, number: i64, is_number_of_the_database: bool, here: &Here) {
        if let Ok(number @ 1..) = u32::try_from(number)
            && (is_number_of_the_database || i64::from(number) >= SMALLEST_NUMBER)
        {
            self.add(here, What::Lead(Lead::Number(number)));
        }
    }

    fn text(&mut self, text: &str, here: &Here) {
        if words_of(text).any(is_condition) {
            self.add(here, What::Condition(text.to_owned()));
        }
        // Texts can name things by their number too, or by their ID.
        for word in words_of(text) {
            if word.len() == 16
                && let Ok(id) = word.parse()
            {
                self.add(here, What::Lead(Lead::Resource(id)));
            } else if let Ok(number) = word.parse() {
                self.number(number, false, here);
            }
        }
    }

    /// The JSON of a widget has the same fields as its object, by name.
    fn json(&mut self, json: &Json, here: &Here) {
        match json {
            Json::Object(entries) => {
                let number = entries.iter().find(|(name, _)| NameHash::of(name) == OWN_NUMBER);
                let number = number.and_then(|(_, number)| number.as_i64());
                self.entries(entries, &number.map_or_else(|| here.clone(), Here::element));
            }
            Json::Array(values) => values.iter().for_each(|value| self.json(value, here)),
            Json::String(text) => self.text(text, here),
            Json::Number(number) => {
                if let Some(number) = number.as_i64() {
                    self.number(number, false, here);
                }
            }
            Json::Null | Json::Bool(_) => {}
        }
    }

    fn entries(&mut self, entries: &serde_json::Map<String, Json>, here: &Here) {
        self.elements.insert(here.element);
        for (name, value) in entries {
            let field = name.parse().unwrap_or_else(|_| NameHash::of(name));
            let there = here.with(field);
            if !says_the_pack(field) {
                self.json(value, &there);
            } else if !is_the_game_itself_in_json(value) {
                self.add(&there, What::Pack(value.to_string()));
            }
        }
    }

    fn hold_against(&self, before: &Self, is_sold: &IsSold) -> Result<(), Refusal> {
        let has_less = |this: &Self, mark: &Mark, count: usize| this.all.get(mark).is_none_or(|there| *there < count);
        let mut sign = None;
        for (mark, _) in before.all.iter().filter(|(mark, count)| has_less(self, mark, **count)) {
            // Who takes out a whole element takes its conditions out with it: then nobody sees it.
            let is_gone = mark.element.is_some() && !self.elements.contains(&mark.element);
            let place = mark.place();
            match &mark.what {
                What::Lead(_) => {}
                What::Whole(_) => {
                    return Err(Refusal::new(format!(
                        "{place} is about owning or buying something, and changes. {NOT_OURS}"
                    )));
                }
                What::Nameless(_) => return Err(nameless(&format!("the type of something in {place}"))),
                What::Pack(_) | What::Condition(_) if is_gone => {}
                What::Pack(_) => {
                    return Err(Refusal::new(format!("{place} says what it belongs to, and changes. {NOT_OURS}")));
                }
                What::Condition(text) => {
                    let message = format!(
                        "{place} had the condition {text:?} in the game, and has it no more. Leave it as it is. {NOT_OURS}"
                    );
                    lost(text, message).put_off(&mut sign)?;
                }
            }
        }
        for (mark, _) in self.all.iter().filter(|(mark, count)| has_less(before, mark, **count)) {
            match &mark.what {
                What::Condition(_) => {}
                What::Lead(lead) => leads_to(*lead, is_sold)?,
                What::Nameless(_) => return Err(nameless(&format!("the type of something in {}", mark.place()))),
                What::Whole(_) | What::Pack(_) => {
                    return Err(Refusal::new(format!(
                        "{} is new, and about owning something or belonging to a pack. {NOT_OURS}",
                        mark.place()
                    )));
                }
            }
        }
        sign.map_or(Ok(()), Err)
    }
}

impl Mark {
    fn place(&self) -> String {
        let fields: Vec<_> = self.fields.iter().map(|field| Names::shipped().portable(*field)).collect();
        match self.element {
            Some(number) => format!("{} of {number}", fields.join(".")),
            None => fields.join("."),
        }
    }
}

fn is_the_game_itself(value: &Value) -> bool {
    match value {
        Value::Int(number) => [0, i64::from(THE_GAME)].contains(number),
        Value::Id(id) | Value::Reference(Some(id)) => is_the_games_id(*id),
        Value::Text(text) => text.is_empty(),
        Value::List(values) => values.iter().all(is_the_game_itself),
        Value::Reference(None) | Value::Nothing => true,
        Value::Struct(_) | Value::Float(_) | Value::Bool(_) | Value::Choice(_) => false,
    }
}

fn is_the_game_itself_in_json(value: &Json) -> bool {
    match value {
        Json::Null => true,
        Json::Number(number) => number.as_u64().is_some_and(|number| [0, u64::from(THE_GAME)].contains(&number)),
        Json::String(text) => text.is_empty() || text.parse().is_ok_and(is_the_games_id),
        Json::Array(values) => values.iter().all(is_the_game_itself_in_json),
        Json::Bool(_) | Json::Object(_) => false,
    }
}

fn is_the_games_id(id: ResourceId) -> bool {
    id.0 == 0 || id.database().is_some_and(|own| own.number == THE_GAME)
}

/// By hashes, so that it doesn't depend on which names somebody knows.
fn plain(value: &Value) -> String {
    value.to_json(&Names::default()).to_string()
}
