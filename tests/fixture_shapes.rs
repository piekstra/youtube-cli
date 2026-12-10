//! The fields the commands read, in the shapes YouTube and Google answer
//! with (tests/fixtures), so a renamed field fails here instead of emptying
//! a column. And the fixtures' identity-bearing values are dummies.

use serde_json::Value;

use youtube::youtube::{channel_info, comment, extra, post, thread};

fn fixture(name: &str) -> Value {
    let path = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap()
}

fn fixtures() -> Vec<(String, Value)> {
    let dir = format!("{}/tests/fixtures", env!("CARGO_MANIFEST_DIR"));
    let mut out: Vec<(String, Value)> = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(|e| {
            let name = e.unwrap().file_name().into_string().unwrap();
            name.ends_with(".json")
                .then(|| (name.clone(), fixture(&name)))
        })
        .collect();
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

#[test]
fn the_channel_reads_with_its_uploads_playlist_and_counts() {
    let v = fixture("channels_mine.json");
    let c = channel_info(&v["items"][0]).unwrap();
    assert_eq!(c.id, "UCtestchannel00000000001");
    assert_eq!(c.uploads, "UUtestchannel00000000001");
    assert_eq!(c.handle.as_deref(), Some("@testchannel"));
    assert_eq!(
        (c.subscribers, c.videos, c.views),
        (Some(56), Some(2), Some(1234))
    );
    assert_eq!(c.keywords, ["pixel", "test channel"]);
    // What `channel set` carries over: an update clears the members it
    // leaves out.
    assert_eq!(
        youtube::branding::kept(&v["items"][0]),
        ["country", "unsubscribedTrailer"]
    );
    assert!(fixture("channels_none.json").get("items").is_none());
}

#[test]
fn the_uploads_playlist_names_each_video_and_when_it_went_up() {
    let v = fixture("playlist_items.json");
    for item in v["items"].as_array().unwrap() {
        assert!(item["contentDetails"]["videoId"].is_string());
        assert!(item["snippet"]["publishedAt"].is_string());
    }
}

#[test]
fn a_video_reads_as_a_post() {
    let v = fixture("videos_list.json");
    let items = v["items"].as_array().unwrap();
    let short = post(&items[0]).unwrap();
    assert_eq!(short.kind.as_deref(), Some("short"));
    assert_eq!(short.extra["duration_seconds"], 12);
    assert_eq!(
        (
            short.counts.views,
            short.counts.likes,
            short.counts.comments
        ),
        (Some(120), Some(9), Some(4))
    );
    assert_eq!(extra(&short, "upload_status"), Some("processed"));
    assert_eq!((short.counts.shares, short.counts.saves), (None, None));
    let scheduled = post(&items[1]).unwrap();
    assert_eq!(extra(&scheduled, "privacy"), Some("private"));
    assert_eq!(
        scheduled.scheduled_at.as_deref(),
        Some("2026-12-20T23:00:00Z")
    );
    assert!(scheduled.published_at.is_none());
    // A finished upload's answer reads too, before YouTube has the frame.
    let up = post(&fixture("video_insert.json")).unwrap();
    assert_eq!(extra(&up, "upload_status"), Some("uploaded"));
    assert_eq!(up.kind, None);
}

#[test]
fn threads_and_replies_read_as_comments() {
    let mine = "UCtestchannel00000000001";
    let v = fixture("comment_threads.json");
    for t in v["items"].as_array().unwrap() {
        let (c, total) = thread(t, mine).unwrap();
        assert!(!c.text.is_empty() && c.created_at.is_some());
        assert!(c.replies.len() as u64 <= total);
        assert_eq!(c.post_id, "vid00000002");
    }
    for c in fixture("comment_replies.json")["items"].as_array().unwrap() {
        let r = comment(c, "vid00000002", mine).unwrap();
        assert!(c["snippet"]["parentId"].is_string());
        assert_eq!(r.yours, c["snippet"]["authorChannelId"]["value"] == mine);
    }
    let made = comment(&fixture("comment_insert.json"), "vid00000002", mine).unwrap();
    assert!(made.yours);
    let held = fixture("comment_threads_held.json");
    let (h, _) = thread(&held["items"][0], mine).unwrap();
    assert_eq!(h.held_for_review, Some(true));
}

#[test]
fn errors_carry_their_reason() {
    for (file, reason) in [
        ("error_quota.json", "quotaExceeded"),
        ("error_upload_limit.json", "uploadLimitExceeded"),
        ("error_comments_disabled.json", "commentsDisabled"),
        ("error_unauthorized.json", "authError"),
        ("error_rate_limit.json", "rateLimitExceeded"),
    ] {
        let v = fixture(file);
        assert_eq!(
            youtube::session::error_reason(&v).as_deref(),
            Some(reason),
            "{file}"
        );
    }
    assert_eq!(
        fixture("error_invalid_grant.json")["error"],
        "invalid_grant"
    );
}

#[test]
fn token_answers_carry_what_the_sign_in_keeps() {
    let t = fixture("token.json");
    assert!(t["refresh_token"].is_string() && t["expires_in"].is_number());
    let granted = youtube::google::granted(t["scope"].as_str().unwrap());
    assert_eq!(granted.len(), 2);
    assert!(fixture("token_refresh.json").get("refresh_token").is_none());
}

/// Whether an identity-bearing value is one of the README's dummy shapes.
fn dummy(key: &str, s: &str) -> bool {
    let lower = s.to_ascii_lowercase();
    let video = |v: &str| {
        v.len() == 11 && v.starts_with("vid") && v[3..].chars().all(|c| c.is_ascii_digit())
    };
    match key {
        "videoId" => video(s),
        "id" => video(s) || lower.contains("test") || s.chars().all(|c| c.is_ascii_digit()),
        "url" | "authorProfileImageUrl" | "authorChannelUrl" => {
            lower.contains("test") || lower.contains("viewer") || s.split('/').any(video)
        }
        _ => lower.contains("test") || lower.contains("viewer") || s.is_empty(),
    }
}

const IDENTITY: &[&str] = &[
    "id",
    "channelId",
    "value",
    "videoId",
    "playlistId",
    "uploads",
    "videoOwnerChannelId",
    "authorDisplayName",
    "channelTitle",
    "videoOwnerChannelTitle",
    "customUrl",
    "url",
    "authorProfileImageUrl",
    "authorChannelUrl",
    "access_token",
    "refresh_token",
    "etag",
    "parentId",
    "fileName",
];

fn walk(path: &str, v: &Value, bad: &mut Vec<String>) {
    match v {
        Value::Object(m) => {
            for (k, x) in m {
                if let Value::String(s) = x {
                    if IDENTITY.contains(&k.as_str()) && !dummy(k, s) {
                        bad.push(format!("{path}.{k}"));
                    }
                }
                walk(&format!("{path}.{k}"), x, bad);
            }
        }
        Value::Array(a) => {
            for (i, x) in a.iter().enumerate() {
                walk(&format!("{path}[{i}]"), x, bad);
            }
        }
        _ => {}
    }
}

#[test]
fn identity_bearing_values_are_dummies() {
    let mut bad = Vec::new();
    for (name, v) in fixtures() {
        walk(&name, &v, &mut bad);
    }
    assert!(
        bad.is_empty(),
        "values that are not dummy shapes:\n{}",
        bad.join("\n")
    );
    let readme = std::fs::read_to_string(format!(
        "{}/tests/fixtures/README.md",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap();
    assert!(readme.contains("Scrubbing policy") && readme.contains("2026-12-09"));
}
