//! The JSON of a widget without the blanks that the game has in it, so that pieces can come from it.
//!
//! The game's is written with tabs and in lines, and what a build changes in one is written without. As text they have
//! hardly a row in common that's worth a piece, and all that they do have would be the pack's own. Nothing is read as
//! numbers and written again here: another program, or a later one, could print those in another way.

use bytes::Bytes;
use serde_json::Value as Json;
use zenith_formats::{Resource, ResourceType, sold};

use crate::{Error, Result};

/// The data of a widget as a build would write it: the length of the text, the text without a blank outside of its
/// strings, at least one 0, and zeros up to a multiple of 16.
pub fn plain_widget(resource: &Resource) -> Result<Bytes> {
    let is_text = resource.kind() == ResourceType::TEXT_FILE;
    let is_json = |text: &&str| matches!(serde_json::from_str(text), Ok(Json::Object(_) | Json::Array(_)));
    let text = sold::text_in(resource.data()?).filter(|text| is_text && is_json(text));
    let text = text.ok_or_else(|| Error::new("it isn't a widget, so it has no JSON"))?;
    let mut data = vec![0; 4];
    let (mut is_string, mut is_escaped) = (false, false);
    for byte in text.bytes() {
        if is_string || !matches!(byte, b' ' | b'\t' | b'\r' | b'\n') {
            data.push(byte);
        }
        is_string ^= byte == b'"' && !is_escaped;
        is_escaped = is_string && byte == b'\\' && !is_escaped;
    }
    // It's no longer than it was, and that was in four bytes.
    let length = data.len() as u32 - 4;
    data[..4].copy_from_slice(&length.to_le_bytes());
    data.resize((data.len() + 1).next_multiple_of(16), 0);
    Ok(data.into())
}

#[cfg(test)]
mod tests {
    use zenith_formats::ResourceId;

    use super::*;

    fn widget(text: &str) -> Resource {
        let data = [&(text.len() as u32).to_le_bytes(), text.as_bytes(), &[0; 2]].concat();
        Resource::new(ResourceId(1), ResourceType::TEXT_FILE, data)
    }

    #[test]
    fn only_blanks_go() {
        let text =
            "{\r\n\t\"a b\" : [ 1.50, -2e+05 ],\n \"c \\\" d\\\\\" : \" \\\\\\\" {\\/\" , \"\u{fc} \":\tnull }\n";
        let data = plain_widget(&widget(text)).unwrap();
        let expected = "{\"a b\":[1.50,-2e+05],\"c \\\" d\\\\\":\" \\\\\\\" {\\/\",\"\u{fc} \":null}";
        assert_eq!(sold::text_in(&data), Some(expected));
        assert!(data.len().is_multiple_of(16) && data.ends_with(&[0]));
        let read = |text: &str| serde_json::from_str::<Json>(text).unwrap();
        assert_eq!(read(text), read(expected));
        assert_eq!(plain_widget(&widget(expected)).unwrap(), data);
        // Always a zero behind it.
        assert_eq!(plain_widget(&widget("[1234567890]")).unwrap().len(), 32);
    }

    #[test]
    fn only_a_widget_has_some() {
        for text in ["print('a script')", "\"a text\"", "12", "{\"a\": 1} {}", ""] {
            assert!(plain_widget(&widget(text)).is_err(), "{text}");
        }
        assert!(plain_widget(&widget("{}").copy_as(ResourceId(2))).is_ok());
        assert!(plain_widget(&Resource::new(ResourceId(1), ResourceType::LUA_DATA, &b"\x02\0\0\0{}"[..])).is_err());
    }
}
