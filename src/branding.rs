//! A channel's description, keywords and default language as `channel set`
//! changes them through `channels.update` on `brandingSettings`, and the
//! request body that carries the channel's other settings along.
//!
//! `channels.update` overwrites every writable member of
//! `brandingSettings.channel`: one a request leaves out is cleared, and a
//! missing `defaultLanguage` becomes `en`. So the body is the channel's
//! `brandingSettings.channel` as read, every member as it was sent to us,
//! with only the asked-for ones replaced; the read-back checks each one.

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

/// The members of `brandingSettings.channel` that `channel set` changes.
const MANAGED: &[&str] = &["description", "keywords", "defaultLanguage"];

/// The member the update ignores, left out of the body and the check.
const READ_ONLY: &str = "title";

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

    /// The settings after the update. A description that differs only in the
    /// whitespace around it is the one the channel has (Studio keeps a
    /// trailing line end, which is dropped from what is given here). A
    /// channel with no default language gets `en` when something else
    /// changes, since YouTube sets it when the request names none; that
    /// alone is no reason to send one.
    pub fn apply(&self, before: &Settings) -> Settings {
        let description = match &self.description {
            Some(d) if d.trim() != before.description.trim() => d.clone(),
            _ => before.description.clone(),
        };
        let keywords = self
            .keywords
            .clone()
            .unwrap_or_else(|| before.keywords.clone());
        let sends = description != before.description || keywords != before.keywords;
        Settings {
            description,
            keywords,
            default_language: self
                .language
                .clone()
                .or_else(|| before.default_language.clone())
                .or_else(|| sends.then(|| DEFAULT_LANGUAGE.into())),
        }
    }
}

/// The `brandingSettings.channel` member a name in `changed` stands for.
pub fn member(changed: &str) -> &str {
    match changed {
        "default_language" => "defaultLanguage",
        other => other,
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

/// The members of the channel's `brandingSettings.channel` that the body
/// carries over as they are (`country`, `unsubscribedTrailer`, …), sorted.
pub fn kept(item: &Value) -> Vec<String> {
    item["brandingSettings"]["channel"]
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(k, v)| k.as_str() != READ_ONLY && !MANAGED.contains(&k.as_str()) && present(v))
        .map(|(k, _)| k.clone())
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect()
}

/// The `channels.update` body: the channel's id and its
/// `brandingSettings.channel` as read, less the title YouTube ignores
/// there. A member `after` changes is replaced; the rest go back
/// exactly as YouTube sent them, keywords included, so nothing is cleared
/// or rewritten that was not asked for. A description or language the
/// branding settings lacked but the snippet had is sent too.
pub fn body(id: &str, item: &Value, after: &Settings) -> Value {
    let before = Settings::read(item);
    let mut ch: Map<String, Value> = item["brandingSettings"]["channel"]
        .as_object()
        .cloned()
        .unwrap_or_default();
    ch.remove(READ_ONLY);
    ch.retain(|_, v| present(v));
    let mut put = |key: &str, value: Option<Value>, changes: bool| {
        if changes || !ch.contains_key(key) {
            match value {
                Some(v) => ch.insert(key.into(), v),
                None => ch.remove(key),
            };
        }
    };
    put(
        "description",
        (!after.description.is_empty()).then(|| json!(after.description)),
        after.description != before.description,
    );
    put(
        "keywords",
        (!after.keywords.is_empty()).then(|| json!(encode_keywords(&after.keywords))),
        after.keywords != before.keywords,
    );
    put(
        "defaultLanguage",
        after.default_language.as_ref().map(|l| json!(l)),
        after.default_language != before.default_language,
    );
    json!({"id": id, "brandingSettings": {"channel": ch}})
}

/// The members of `body`'s `brandingSettings.channel` that `back` (a
/// `channels.list` item read after the update) holds differently, and the
/// ones it holds that the body left out. Keywords are compared as a list
/// and text with its line ends made `\n`, so YouTube's own spelling of the
/// same value is not a difference.
pub fn mismatched(body: &Value, back: &Value) -> Vec<String> {
    let sent = body["brandingSettings"]["channel"]
        .as_object()
        .cloned()
        .unwrap_or_default();
    let got = back["brandingSettings"]["channel"]
        .as_object()
        .cloned()
        .unwrap_or_default();
    let same = |key: &str, a: &Value, b: &Value| match key {
        "keywords" => {
            parse_keywords(a.as_str().unwrap_or_default())
                == parse_keywords(b.as_str().unwrap_or_default())
        }
        _ => match (a.as_str(), b.as_str()) {
            (Some(x), Some(y)) => x.replace("\r\n", "\n") == y.replace("\r\n", "\n"),
            _ => a == b,
        },
    };
    let mut out: Vec<String> = sent
        .iter()
        .filter(|(k, v)| !same(k, v, got.get(k.as_str()).unwrap_or(&Value::Null)))
        .map(|(k, _)| k.clone())
        .collect();
    out.extend(
        got.iter()
            .filter(|(k, v)| {
                k.as_str() != READ_ONLY && present(v) && !sent.contains_key(k.as_str())
            })
            .map(|(k, _)| k.clone()),
    );
    out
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

        let change = Change {
            keywords: Some(vec![]),
            language: Some("nl".into()),
            ..Change::default()
        };
        let none = change.apply(&before);
        let b = body("UCtestchannel00000000001", &item(), &none);
        assert!(b["brandingSettings"]["channel"].get("keywords").is_none());
        assert_eq!(
            b["brandingSettings"]["channel"]["description"],
            "Old words."
        );
        assert_eq!(b["brandingSettings"]["channel"]["defaultLanguage"], "nl");
    }

    #[test]
    fn whitespace_around_it_or_an_unset_language_alone_is_no_change() {
        let mut it = item();
        it["brandingSettings"]["channel"]["description"] = json!("Old words.\n");
        let before = Settings::read(&it);
        let same = Change {
            description: Some("Old words.".into()),
            ..Change::default()
        };
        assert!(changed(&before, &same.apply(&before)).is_empty());

        // With a real change beside it, the description stays as it was read,
        // and the language YouTube will set is shown.
        let more = Change {
            keywords: Some(vec!["pixoo".into()]),
            ..same
        };
        let after = more.apply(&before);
        assert_eq!(changed(&before, &after), ["keywords", "default_language"]);
        let b = body("UCtestchannel00000000001", &it, &after);
        assert_eq!(
            b["brandingSettings"]["channel"]["description"],
            "Old words.\n"
        );

        // A language asked for is a change of its own.
        let language = Change {
            language: Some("en".into()),
            ..Change::default()
        };
        assert_eq!(
            changed(&before, &language.apply(&before)),
            ["default_language"]
        );
    }

    #[test]
    fn what_was_not_asked_for_goes_back_exactly_as_read() {
        let mut it = item();
        let ch = &mut it["brandingSettings"]["channel"];
        // Keywords this CLI would spell differently, a description with
        // Windows line ends, and a member the docs do not list.
        ch["keywords"] = json!("\"foo  bar  pixel");
        ch["description"] = json!("Line one\r\nLine two");
        ch["someNewSetting"] = json!("on");
        let change = Change {
            language: Some("nl".into()),
            ..Change::default()
        };
        let before = Settings::read(&it);
        let after = change.apply(&before);
        assert_eq!(changed(&before, &after), ["default_language"]);
        let b = body("UCtestchannel00000000001", &it, &after);
        let sent = &b["brandingSettings"]["channel"];
        assert_eq!(sent["keywords"], "\"foo  bar  pixel");
        assert_eq!(sent["description"], "Line one\r\nLine two");
        assert_eq!(sent["someNewSetting"], "on");
        assert_eq!(
            kept(&it),
            ["country", "someNewSetting", "unsubscribedTrailer"]
        );

        // The read-back checks every member sent, and one it did not send.
        let mut back = it.clone();
        back["brandingSettings"]["channel"] = sent.clone();
        back["brandingSettings"]["channel"]["title"] = json!("Test Channel");
        assert!(mismatched(&b, &back).is_empty());
        back["brandingSettings"]["channel"]["description"] = json!("Line one\nLine two");
        back["brandingSettings"]["channel"]["keywords"] = json!("\"foo bar pixel\"");
        assert!(mismatched(&b, &back).is_empty());
        back["brandingSettings"]["channel"]
            .as_object_mut()
            .unwrap()
            .remove("someNewSetting");
        back["brandingSettings"]["channel"]["extra"] = json!("x");
        assert_eq!(mismatched(&b, &back), ["someNewSetting", "extra"]);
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
