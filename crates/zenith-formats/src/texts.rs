//! The game's texts: `UI/LANGUAGE/0001.BNDL` to `0014.BNDL`, a resource of type
//! [`LANGUAGE`](crate::ResourceType::LANGUAGE) in each.
//!
//! Each file is one language: a list of texts sorted by number. All fourteen have the same
//! numbers, **so a new text has to go into each of them**. Otherwise it's missing on the screen
//! for whoever plays in another language.
//!
//! ```no_run
//! use zenith_formats::texts::{Language, Texts};
//! use zenith_formats::{Bundle, ResourceType};
//!
//! # fn main() -> zenith_formats::Result<()> {
//! for language in Language::ALL {
//!     let mut bundle = Bundle::read(language.path())?;
//!     let resource = bundle.only_mut(ResourceType::LANGUAGE)?;
//!     let mut texts = Texts::from_bytes(resource.data()?)?;
//!     texts.add(9_000_002, if language == Language::German { "Unser Auto" } else { "Our car" })?;
//!     resource.set_data(texts.to_bytes()?)?;
//! }
//! # Ok(())
//! # }
//! ```
//!
//! A few characters are special: U+E0xx and U+E1xx are symbols of the game's fonts, and U+F0xx
//! start and end bold, colours and sizes. [`printable`] shows them. What they do is
//! from the Burnout Wiki.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::read::{u32_at, u32s_at};
use crate::{Error, Result, Warning};

pub(crate) const HEADER_SIZE: usize = 0x10;
const ENTRY_SIZE: usize = 8;

/// The languages of the game, by the number in their files.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[repr(u8)]
pub enum Language {
    EnglishUs = 1,
    EnglishUk = 2,
    French = 3,
    Spanish = 4,
    Italian = 5,
    German = 6,
    Russian = 7,
    Polish = 8,
    Czech = 9,
    Hungarian = 10,
    Japanese = 11,
    /// With traditional signs.
    Chinese = 12,
    Dutch = 13,
    Arabic = 14,
}

impl Language {
    pub const ALL: [Self; 14] = [
        Self::EnglishUs,
        Self::EnglishUk,
        Self::French,
        Self::Spanish,
        Self::Italian,
        Self::German,
        Self::Russian,
        Self::Polish,
        Self::Czech,
        Self::Hungarian,
        Self::Japanese,
        Self::Chinese,
        Self::Dutch,
        Self::Arabic,
    ];

    pub fn number(self) -> u32 {
        self as u32
    }

    /// Its main file, inside the game.
    pub fn path(self) -> String {
        format!("UI/LANGUAGE/{:04}.BNDL", self.number())
    }
}

/// The texts of one language, by number.
///
/// ```
/// use zenith_formats::texts::Texts;
///
/// let mut texts = Texts::new(1);
/// texts.add(9_000_002, "Our car")?;
/// texts.set(9_000_002, "Our fast car")?;
/// assert_eq!(texts.get(9_000_002), Some("Our fast car"));
/// assert_eq!(Texts::from_bytes(&texts.to_bytes()?)?, texts);
/// # Ok::<(), zenith_formats::Error>(())
/// ```
///
/// Some numbers are in the game's lists more than once, always with the same text. Those stay:
/// [`iter`](Self::iter) gives every entry, and [`set`](Self::set) changes all that have the number.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Texts {
    pub(crate) language: u32,
    /// Sorted by number.
    pub(crate) entries: Vec<(u32, String)>,
}

impl Texts {
    /// An empty list in Most Wanted's 32-bit layout. `language` is the number of a [`Language`].
    pub fn new(language: u32) -> Self {
        Self { language, entries: Vec::new() }
    }

    /// The number of the [`Language`].
    pub fn language(&self) -> u32 {
        self.language
    }

    /// How many entries there are, with those that repeat a number.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn iter(&self) -> impl ExactSizeIterator<Item = (u32, &str)> {
        self.entries.iter().map(|(number, text)| (*number, text.as_str()))
    }

    pub fn get(&self, number: u32) -> Option<&str> {
        self.entries[self.places(number)].first().map(|(_, text)| text.as_str())
    }

    /// Changes a text that's there. [`add`](Self::add) makes a new one.
    pub fn set(&mut self, number: u32, text: &str) -> Result<()> {
        let places = self.places(number);
        if places.is_empty() {
            return Err(Error::missing(format!("there is no text {number}")));
        }
        self.entries[places].iter_mut().for_each(|(_, old)| text.clone_into(old));
        Ok(())
    }

    /// Puts a new text where its number belongs.
    pub fn add(&mut self, number: u32, text: &str) -> Result<()> {
        let places = self.places(number);
        if let Some((_, old)) = self.entries[places.clone()].first() {
            return Err(Error::invalid(format!("the number {number} is taken by the text {:?}", printable(old))));
        }
        self.entries.insert(places.start, (number, text.to_owned()));
        Ok(())
    }

    fn places(&self, number: u32) -> std::ops::Range<usize> {
        let start = self.entries.partition_point(|(each, _)| *each < number);
        let count = self.entries[start..].iter().take_while(|(each, _)| *each == number).count();
        start..start + count
    }

    // ---- the file's form ------------------------------------------------------------------

    /// Reads Most Wanted (32-bit) texts, if [`to_bytes`](Self::to_bytes) would give the same
    /// bytes again.
    pub fn from_bytes(data: &[u8]) -> Result<Self> {
        strict(Self::tolerant_from_bytes(data)?)
    }

    /// Reads Most Wanted (32-bit) texts that another tool may have written, and says what's
    /// unusual about them.
    ///
    /// A text with a zero character in it ends there. Some tools write a shorter text over a
    /// longer one in the file, and fill the rest with zeros.
    ///
    /// All texts together can't be longer than the data. Otherwise a small file could fill the memory with copies of
    /// one long text.
    pub fn tolerant_from_bytes(data: &[u8]) -> Result<(Self, Vec<Warning>)> {
        let cut_off = || Error::damaged("the texts are cut off");
        if data.len() < HEADER_SIZE {
            return Err(cut_off());
        }
        if looks_wide(data) {
            return Err(Error::unsupported("a list of texts with 64-bit offsets, which this build doesn't read"));
        }
        let [language, count, numbers_at, entries_at] = u32s_at(data, 0);
        let (numbers_at, entries_at) = (numbers_at as usize, entries_at as usize);
        let table = |at: usize, size: usize| data.get(at..)?.get(..(count as usize).checked_mul(size)?);
        let numbers = table(numbers_at, 4).ok_or_else(cut_off)?.as_chunks().0;
        let places = table(entries_at, ENTRY_SIZE).ok_or_else(cut_off)?;

        let (mut entries, mut with_zeros, mut broken) = (Vec::with_capacity(numbers.len()), 0, 0);
        let mut left = data.len();
        for (number, place) in numbers.iter().zip(places.as_chunks::<ENTRY_SIZE>().0) {
            let number = u32::from_le_bytes(*number);
            let (at, length) = (u32_at(place, 0) as usize, u32_at(place, 4) as usize);
            let (text, zeroed, bad) = decode_entry(data, number, at, length, &mut left)?;
            with_zeros += usize::from(zeroed);
            broken += usize::from(bad);
            entries.push((number, text));
        }

        let mut warnings = Vec::new();
        if with_zeros > 0 {
            warnings
                .push(Warning::new(format!("{with_zeros} texts have zero characters inside, and end at the first")));
        }
        if broken > 0 {
            warnings.push(Warning::new(format!("{broken} texts have half characters, which are shown as \u{FFFD}")));
        }
        if !entries.is_sorted_by_key(|(number, _)| *number) {
            entries.sort_by_key(|(number, _)| *number);
            warnings.push(Warning::new("the texts aren't sorted, and the game may not find all of them"));
        }
        let result = Self { language, entries };
        if warnings.is_empty() && result.to_bytes()? != data {
            warnings.push(Warning::new("the data is laid out in another way"));
        }
        Ok((result, warnings))
    }

    pub fn to_bytes(&self) -> Result<Vec<u8>> {
        let count = self.entries.len();
        let entries_at = HEADER_SIZE + 4 * count;
        let mut position = entries_at + ENTRY_SIZE * count;
        let (mut places, mut body) = (Vec::with_capacity(ENTRY_SIZE * count), Vec::new());
        for (number, text) in &self.entries {
            if text.contains('\0') {
                return Err(Error::invalid(format!(
                    "the text {number} has a zero character in it, which would end it"
                )));
            }
            let before = body.len();
            body.extend(text.encode_utf16().chain([0]).flat_map(u16::to_le_bytes));
            let size = body.len() - before;
            places.extend((position as u32).to_le_bytes());
            places.extend((size as u32 / 2).to_le_bytes());
            position += size;
        }
        let mut out = Vec::with_capacity(position.next_multiple_of(16));
        out.extend(self.language.to_le_bytes());
        out.extend((count as u32).to_le_bytes());
        out.extend((HEADER_SIZE as u32).to_le_bytes());
        out.extend((entries_at as u32).to_le_bytes());
        out.extend(self.entries.iter().flat_map(|(number, _)| number.to_le_bytes()));
        out.extend(places);
        out.extend(body);
        out.resize(out.len().next_multiple_of(16), 0);
        Ok(out)
    }
}

fn looks_wide(data: &[u8]) -> bool {
    data.len() >= HEADER_SIZE && u32_at(data, 8) == 0x18 && u32_at(data, 12) == 0
}

fn strict((result, warnings): (Texts, Vec<Warning>)) -> Result<Texts> {
    match warnings.first() {
        None => Ok(result),
        Some(warning) => {
            let message = format!("these texts couldn't be written back the same: {}", warning.message);
            Err(Error::unsupported(message))
        }
    }
}

pub(crate) fn decode_entry(
    data: &[u8],
    number: u32,
    at: usize,
    length: usize,
    left: &mut usize,
) -> Result<(String, bool, bool)> {
    // The length counts the zero at the end.
    let size = length.saturating_sub(1).checked_mul(2);
    let text = size.and_then(|size| data.get(at..)?.get(..size));
    let text = text.ok_or_else(|| Error::damaged(format!("the text {number} is cut off")))?;
    let too_long = || Error::damaged("the texts are longer than their file, all together");
    *left = left.checked_sub(text.len()).ok_or_else(too_long)?;
    let mut units: Vec<_> = text.as_chunks().0.iter().map(|unit| u16::from_le_bytes(*unit)).collect();
    let mut zeroed = false;
    if let Some(end) = units.iter().position(|unit| *unit == 0) {
        units.truncate(end);
        zeroed = true;
    }
    let mut bad = false;
    let text = String::from_utf16(&units).unwrap_or_else(|_| {
        bad = true;
        String::from_utf16_lossy(&units)
    });
    Ok((text, zeroed, bad))
}

/// With the characters that only the game can show written as `<E069>`.
///
/// ```
/// assert_eq!(zenith_formats::texts::printable("COBRA\n\u{E069} é"), "COBRA<000A><E069> é");
/// ```
pub fn printable(text: &str) -> String {
    let mut result = String::with_capacity(text.len());
    for letter in text.chars() {
        match letter {
            '\u{E000}'..='\u{F8FF}' | '\0'..='\u{1F}' => result += &format!("<{:04X}>", u32::from(letter)),
            _ => result.push(letter),
        }
    }
    result
}
