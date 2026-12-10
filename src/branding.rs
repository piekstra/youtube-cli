//! A channel's description, keywords and default language as `channel set`
//! changes them through `channels.update` on `brandingSettings`, and the
//! request body that carries the channel's other settings along.
//!
//! `channels.update` overwrites every writable member of
//! `brandingSettings.channel`: one a request leaves out is cleared, and a
//! missing `defaultLanguage` becomes `en`. So the body is built from what the
//! channel holds now, with only the asked-for members replaced.

use pk_cli_core::CliError;
use serde::Serialize;
use serde_json::{json, Map, Value};

/// The longest channel description YouTube takes, in characters.
pub const DESCRIPTION_MAX: usize = 1000;

/// The longest the keywords may be together, as sent: a space between two,
/// quotes around one that holds a space.
pub const KEYWORDS_MAX: usize = 500;

/// What `channels.update` sets `defaultLanguage` to when a request gives
/// none.
pub const DEFAULT_LANGUAGE: &str = "en";

/// The writable members of `brandingSettings.channel` that `channel set`
/// does not change, carried over as they are so the update clears none of
/// them.
pub const KEPT: &[&str] = &[
    "country",
    "trackingAnalyticsAccountId",
    "unsubscribedTrailer",
];

/// The members `channel set` changes, as the channel holds them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Settings {
    /// Empty when the channel has none.
    pub description: String,
    pub keywords: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub default_language: Option<String>,
}

impl Settings {
    /// From a `channels.list` item read with the `brandingSettings` part;
    /// the snippet's copy of the description and language when the
    /// branding settings lack them.
    pub fn read(item: &Value) -> Settings {
        let branding = &item["brandingSettings"]["channel"];
        let pick = |key: &str| {
            text(&branding[key])
                .or_else(|| text(&item["snippet"][key]))
                .map(|s| s.replace("\r\n", "\n"))
        };
        Settings {
            description: pick("description").unwrap_or_default(),
            keywords: text(&branding["keywords"])
                .map(|k| parse_keywords(&k))
                .unwrap_or_default(),
            default_language: pick("defaultLanguage"),
        }
    }
}

/// What a `channel set` was asked to change; `None` leaves a member as it
/// is.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Change {
    pub description: Option<String>,
    /// `Some(vec![])` removes every keyword.
    pub keywords: Option<Vec<String>>,
    pub language: Option<String>,
}

impl Change {
    pub fn is_empty(&self) -> bool {
        self.description.is_none() && self.keywords.is_none() && self.language.is_none()
    }

    /// The settings after the update. A channel with no default language
    /// gets `en`, since YouTube sets it when the request names none.
    pub fn apply(&self, before: &Settings) -> Settings {
        Settings {
            description: self
                .description
                .clone()
                .unwrap_or_else(|| before.description.clone()),
            keywords: self
                .keywords
                .clone()
                .unwrap_or_else(|| before.keywords.clone()),
            default_language: self
                .language
                .clone()
                .or_else(|| before.default_language.clone())
                .or_else(|| Some(DEFAULT_LANGUAGE.into())),
        }
    }
}

/// The members that differ, as the document names them.
pub fn changed(before: &Settings, after: &Settings) -> Vec<&'static str> {
    let mut out = Vec::new();
    if before.description != after.description {
        out.push("description");
    }
    if before.keywords != after.keywords {
        out.push("keywords");
    }
    if before.default_language != after.default_language {
        out.push("default_language");
    }
    out
}

/// The members of [`KEPT`] the channel has a value for.
pub fn kept(item: &Value) -> Vec<&'static str> {
    KEPT.iter()
        .copied()
        .filter(|k| present(&item["brandingSettings"]["channel"][*k]))
        .collect()
}

/// The `channels.update` body: the channel's id, and every writable member
/// of `brandingSettings.channel`, `after`'s three in place of the ones it
/// holds now. The title is left out: YouTube ignores it here.
pub fn body(id: &str, item: &Value, after: &Settings) -> Value {
    let now = &item["brandingSettings"]["channel"];
    let mut ch = Map::new();
    for key in KEPT {
        if present(&now[*key]) {
            ch.insert((*key).into(), now[*key].clone());
        }
    }
    if !after.description.is_empty() {
        ch.insert("description".into(), json!(after.description));
    }
    if !after.keywords.is_empty() {
        ch.insert("keywords".into(), json!(encode_keywords(&after.keywords)));
    }
    if let Some(l) = &after.default_language {
        ch.insert("defaultLanguage".into(), json!(l));
    }
    json!({"id": id, "brandingSettings": {"channel": ch}})
}

/// A description as given: line ends made `\n`, a leading byte-order mark
/// and the whitespace around it dropped, within [`DESCRIPTION_MAX`]
/// characters, and no control character but a line end or a tab.
pub fn description(given: &str) -> Result<String, CliError> {
    let d = given
        .trim_start_matches('\u{feff}')
        .replace("\r\n", "\n")
        .trim()
        .to_string();
    if d.is_empty() {
        return Err(CliError::Usage(
            "the description is empty; YouTube would clear the channel's".into(),
        ));
    }
    if let Some(c) = d
        .chars()
        .find(|c| c.is_control() && !matches!(c, '\n' | '\t'))
    {
        return Err(CliError::Usage(format!(
            "the description holds a control character (U+{:04X})",
            c as u32
        )));
    }
    let n = d.chars().count();
    if n > DESCRIPTION_MAX {
        return Err(CliError::Usage(format!(
            "the description is {n} characters; YouTube takes {DESCRIPTION_MAX}"
        )));
    }
    Ok(d)
}

/// Keywords as given: split at commas, spaces inside one made single, empty
/// ones and repeats (ignoring case) dropped, none with a quotation mark,
/// and together within [`KEYWORDS_MAX`] as sent.
pub fn keywords(given: &[String]) -> Result<Vec<String>, CliError> {
    let mut out: Vec<String> = Vec::new();
    for k in given.iter().flat_map(|k| k.split(',')) {
        let k = k.split_whitespace().collect::<Vec<_>>().join(" ");
        if k.is_empty() {
            continue;
        }
        if k.contains('"') {
            return Err(CliError::Usage(format!(
                "the keyword `{k}` holds a quotation mark, which YouTube cuts keywords at"
            )));
        }
        if k.chars().any(char::is_control) {
            return Err(CliError::Usage(
                "a keyword holds a control character".into(),
            ));
        }
        if !out.iter().any(|o| o.to_lowercase() == k.to_lowercase()) {
            out.push(k);
        }
    }
    if out.is_empty() {
        return Err(CliError::Usage(
            "--keyword was given no keyword; --no-keywords removes them all".into(),
        ));
    }
    let n = encode_keywords(&out).chars().count();
    if n > KEYWORDS_MAX {
        return Err(CliError::Usage(format!(
            "the keywords come to {n} characters as YouTube counts them; it takes {KEYWORDS_MAX}"
        )));
    }
    Ok(out)
}

/// Keywords as `brandingSettings.channel.keywords` takes them: separated by
/// spaces, one that holds a space in quotation marks.
pub fn encode_keywords(k: &[String]) -> String {
    k.iter()
        .map(|k| {
            if k.contains(' ') {
                format!("\"{k}\"")
            } else {
                k.clone()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// `brandingSettings.channel.keywords` as a list: words separated by
/// whitespace, a quoted phrase as one.
pub fn parse_keywords(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quoted = false;
    let mut push = |cur: &mut String| {
        let k = cur.split_whitespace().collect::<Vec<_>>().join(" ");
        if !k.is_empty() {
            out.push(k);
        }
        cur.clear();
    };
    for c in s.chars() {
        if c == '"' {
            push(&mut cur);
            quoted = !quoted;
        } else if c.is_whitespace() && !quoted {
            push(&mut cur);
        } else {
            cur.push(c);
        }
    }
    push(&mut cur);
    out
}

fn text(v: &Value) -> Option<String> {
    v.as_str().filter(|s| !s.is_empty()).map(str::to_string)
}

fn present(v: &Value) -> bool {
    !v.is_null() && v.as_str() != Some("")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item() -> Value {
        json!({
            "id": "UCtestchannel00000000001",
            "snippet": {"title": "Test Channel", "description": "Old words."},
            "brandingSettings": {"channel": {
                "title": "Test Channel",
                "description": "Old words.",
                "keywords": "pixel \"test channel\"",
                "country": "US",
                "unsubscribedTrailer": "vid00000001"
            }}
        })
    }

    #[test]
    fn keywords_round_trip_through_youtubes_form() {
        let k = keywords(&[
            "pixel art, pixoo".into(),
            "Pixel Art".into(),
            "  led   panel ".into(),
        ])
        .unwrap();
        assert_eq!(k, ["pixel art", "pixoo", "led panel"]);
        let sent = encode_keywords(&k);
        assert_eq!(sent, "\"pixel art\" pixoo \"led panel\"");
        assert_eq!(parse_keywords(&sent), k);
        assert_eq!(
            parse_keywords("one  \"two three\"four"),
            ["one", "two three", "four"]
        );
        assert!(parse_keywords("").is_empty());
    }

    #[test]
    fn keywords_that_youtube_would_cut_are_refused() {
        assert_eq!(keywords(&["say \"hi\"".into()]).unwrap_err().exit_code(), 2);
        assert_eq!(keywords(&[", ,".into()]).unwrap_err().exit_code(), 2);
        let long: Vec<String> = (0..100).map(|i| format!("word{i}")).collect();
        let e = keywords(&long).unwrap_err();
        assert!(e.message().contains("500"), "{}", e.message());
    }

    #[test]
    fn a_description_is_trimmed_and_held_to_youtubes_limit() {
        assert_eq!(
            description("\u{feff}\r\nLine one\r\nLine two\n\n").unwrap(),
            "Line one\nLine two"
        );
        assert_eq!(description(" \n ").unwrap_err().exit_code(), 2);
        assert_eq!(description("a\u{7}b").unwrap_err().exit_code(), 2);
        assert!(description(&"é".repeat(DESCRIPTION_MAX)).is_ok());
        let e = description(&"x".repeat(DESCRIPTION_MAX + 1)).unwrap_err();
        assert!(e.message().contains("1001"), "{}", e.message());
    }

    #[test]
    fn the_body_carries_every_setting_it_does_not_change() {
        let before = Settings::read(&item());
        assert_eq!(before.keywords, ["pixel", "test channel"]);
        assert_eq!(before.default_language, None);
        let change = Change {
            description: Some("New words.".into()),
            ..Change::default()
        };
        let after = change.apply(&before);
        // YouTube sets `en` when an update names no language.
        assert_eq!(after.default_language.as_deref(), Some("en"));
        assert_eq!(
            changed(&before, &after),
            ["description", "default_language"]
        );
        let b = body("UCtestchannel00000000001", &item(), &after);
        assert_eq!(b["id"], "UCtestchannel00000000001");
        let ch = &b["brandingSettings"]["channel"];
        assert_eq!(ch["description"], "New words.");
        assert_eq!(ch["keywords"], "pixel \"test channel\"");
        assert_eq!(ch["country"], "US");
        assert_eq!(ch["unsubscribedTrailer"], "vid00000001");
        assert_eq!(ch["defaultLanguage"], "en");
        assert!(ch.get("title").is_none());
        assert!(ch.get("trackingAnalyticsAccountId").is_none());
        assert_eq!(kept(&item()), ["country", "unsubscribedTrailer"]);

        let none = Change {
            keywords: Some(vec![]),
            language: Some("nl".into()),
            ..Change::default()
        }
        .apply(&before);
        let b = body("UCtestchannel00000000001", &item(), &none);
        assert!(b["brandingSettings"]["channel"].get("keywords").is_none());
        assert_eq!(
            b["brandingSettings"]["channel"]["description"],
            "Old words."
        );
        assert_eq!(b["brandingSettings"]["channel"]["defaultLanguage"], "nl");
    }

    #[test]
    fn the_snippet_stands_in_for_missing_branding_text() {
        let s = Settings::read(&json!({
            "snippet": {"description": "From the snippet.", "defaultLanguage": "nl"},
            "brandingSettings": {"channel": {"title": "Test Channel"}}
        }));
        assert_eq!(s.description, "From the snippet.");
        assert_eq!(s.default_language.as_deref(), Some("nl"));
        assert!(s.keywords.is_empty());
    }
}
