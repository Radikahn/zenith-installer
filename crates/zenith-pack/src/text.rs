//! What a stranger wrote and somebody reads: a title in a pack, or a name out of its list in an error of ours.
//!
//! Nothing may be in there that isn't seen. A person would overlook it, and an agent that reads the same text for them
//! wouldn't.

/// How many letters of an error are kept. The start says what's wrong, and what a pack brings into it stands behind.
const LONGEST: usize = 1_000;

/// How many letters of a name out of a stranger's list stand in a sentence of ours. Enough to find it by, and too few to
/// tell somebody what to do.
const QUOTED: usize = 80;
/// How many are kept of what somebody else's code says about such a list, wherever in there it quotes from it.
const OF_OTHERS: usize = 200;

/// The first sign that one doesn't see, by its place in the text, if there's one.
///
/// Signs that join two letters or choose the look of one are how Persian, Japanese and emoji are written, so they may
/// be there: one of each kind behind a letter that can have it. Text could be hidden in a row of them.
pub(crate) fn hidden_in(text: &str, has_lines: bool) -> Option<(usize, char)> {
    let mut before = Before::Nothing;
    for (at, letter) in text.char_indices() {
        let is_fine = match letter {
            '\n' => has_lines,
            '\u{200C}' | '\u{200D}' => matches!(before, Before::Letter | Before::Look),
            // The keycaps are made from ordinary digits.
            '\u{FE0F}' => matches!(before, Before::Letter | Before::Keycap),
            '\u{FE00}'..='\u{FE0E}' => before == Before::Letter,
            _ => !is_hidden(letter),
        };
        if !is_fine {
            return Some((at, letter));
        }
        before = match letter {
            '\u{200C}' | '\u{200D}' => Before::Nothing,
            '\u{FE00}'..='\u{FE0F}' => Before::Look,
            '0'..='9' | '#' | '*' => Before::Keycap,
            _ if letter.is_ascii() || letter.is_whitespace() => Before::Nothing,
            _ => Before::Letter,
        };
    }
    None
}

/// What stands in front of a sign.
#[derive(Clone, Copy, PartialEq)]
enum Before {
    /// Nothing that such a sign could belong to: the start, a blank, an English letter, or a sign that joins.
    Nothing,
    Keycap,
    Letter,
    /// The sign that chose the look of a letter. One that joins can follow, as in a heart on fire.
    Look,
}

fn is_hidden(letter: char) -> bool {
    letter.is_control()
        || matches!(letter,
            // Lines that aren't one, and signs that turn round the direction of what follows: a title could look as if
            // it ended in another name.
            '\u{2028}' | '\u{2029}' | '\u{200E}' | '\u{200F}' | '\u{061C}' | '\u{202A}'..='\u{202E}'
            // Nothing at all, and what only a program sees. From U+E0000 on lies the alphabet that nobody sees.
            | '\u{00AD}' | '\u{034F}' | '\u{200B}' | '\u{2060}'..='\u{206F}' | '\u{FEFF}' | '\u{FFF0}'..='\u{FFFB}'
            | '\u{17B4}' | '\u{17B5}' | '\u{180B}'..='\u{180F}' | '\u{1D173}'..='\u{1D17A}' | '\u{E0000}'..='\u{E0FFF}'
            // Letters that look like a blank.
            | '\u{115F}' | '\u{1160}' | '\u{2800}' | '\u{3164}' | '\u{FFA0}')
}

/// A message with nothing hidden in it: such a sign is written out as `\u{200b}`, and a new line too. What's too long
/// is cut off.
pub(crate) fn seen(message: String) -> String {
    let mut rest = message.as_str();
    let mut seen = String::new();
    while let Some((at, letter)) = hidden_in(rest, false) {
        seen += &rest[..at];
        seen.extend(letter.escape_unicode());
        rest = &rest[at + letter.len_utf8()..];
        if seen.len() > 4 * LONGEST {
            break;
        }
    }
    seen += rest;
    cut(seen, LONGEST)
}

/// The name of a stranger's file, on one line, with nothing hidden in it and not longer than one reads.
pub fn on_one_line(name: &str) -> String {
    quoted(seen(name.to_owned()))
}

/// A name out of a stranger's list, cut by itself, so that our sentence around it stays whole.
pub(crate) fn quoted(name: impl ToString) -> String {
    cut(name.to_string(), QUOTED)
}

/// A message that wasn't written here, and can quote something of any length.
pub(crate) fn of_others(message: impl ToString) -> String {
    cut(message.to_string(), OF_OTHERS)
}

fn cut(text: String, longest: usize) -> String {
    match text.char_indices().nth(longest) {
        Some((at, _)) => format!("{}…", &text[..at]),
        None => text,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whatever_people_write_goes_through() {
        for text in [
            "Zebra paint, 2nd edition!",
            "日本の夜",
            "辻\u{fe00}",
            "طلاء جديد",
            "می\u{200c}خواهم",
            "क्\u{200d}ष",
            "한글 이름",
            "Größe, Ærø, Łódź, Ελλάδα, Москва",
            "🚗💨",
            "❤\u{fe0f}",
            "☀\u{fe0e}",
            "1\u{fe0f}\u{20e3} #\u{fe0f}\u{20e3}",
            "👨\u{200d}👩\u{200d}👧",
            "❤\u{fe0f}\u{200d}🔥",
            "👩🏽\u{200d}🚀",
            "🇯🇵",
        ] {
            assert_eq!(hidden_in(text, false), None, "{text}");
            assert_eq!(seen(text.to_owned()), text);
        }
        assert_eq!(hidden_in("one\ntwo", true), None);
    }

    #[test]
    fn what_nobody_sees_doesnt() {
        for hidden in [
            "\u{200b}",
            "\u{2060}",
            "\u{2064}",
            "\u{feff}",
            "\u{e0000}",
            "\u{e0041}",
            "\u{e007f}",
            "\u{e0100}",
            "\u{e01ef}",
            "\u{ad}",
            "\u{180e}",
            "\u{115f}",
            "\u{1160}",
            "\u{3164}",
            "\u{202e}",
            "\u{2066}",
            "\u{200f}",
            "\u{1b}",
            "\0",
            "\r",
            "\t",
            "\n",
            "\u{85}",
            "\u{2028}",
            "\u{2800}",
            "\u{ffa0}",
            "\u{34f}",
        ] {
            for text in [format!("a{hidden}b"), format!("日{hidden}本"), hidden.to_owned()] {
                let letter = hidden.chars().next().unwrap();
                assert_eq!(hidden_in(&text, false).unwrap().1, letter, "{text:?}");
                assert!(hidden_in(&seen(text.clone()), false).is_none(), "{text:?}");
            }
        }
        // Signs that may be there, in rows and where they mean nothing.
        for text in [
            "日\u{fe00}\u{fe01}",
            "❤\u{fe0f}\u{fe0f}",
            "می\u{200c}\u{200c}خ",
            "👨\u{200d}\u{200d}👩",
            "❤\u{200d}\u{fe0f}🔥",
            "❤\u{fe0f}\u{200d}\u{fe0f}\u{200d}",
            "a\u{fe00}b\u{fe01}",
            "a\u{200d}b",
            "\u{200d}",
            " \u{fe0f}",
            "1\u{fe00}",
            "1\u{200d}",
        ] {
            assert!(hidden_in(text, false).is_some(), "{text:?}");
        }
    }

    #[test]
    fn an_error_is_written_out_and_not_endless() {
        assert_eq!(seen("no field `a\u{200b}b\nc`".to_owned()), "no field `a\\u{200b}b\\u{a}c`");
        let long = seen("日".repeat(5_000));
        assert_eq!((long.chars().count(), long.ends_with('…')), (LONGEST + 1, true));
        assert_eq!(seen("\u{200b}".repeat(1_000_000)).chars().count(), LONGEST + 1);
        assert_eq!((quoted("日".repeat(80)), quoted("日".repeat(81))), ("日".repeat(80), "日".repeat(80) + "…"));
    }
}
