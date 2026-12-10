//! Which comments wait for an answer, and whether a reply is safe to send:
//! the `social/v1` rule (`pk_cli_social::unanswered`), as `pixoo community
//! unanswered` and `reply` apply it.

use pk_cli_core::CliError;
use pk_cli_social::{FailedPost, Post, Unanswered, Waiting};
use serde_json::{json, Value};

use crate::youtube::Comment;

/// YouTube's limit on a comment, in characters.
pub const MAX_REPLY: usize = 10_000;

/// Other people's words (names, comments, titles) for a line of text
/// output: control characters and line breaks become spaces, and it is cut
/// to `max` characters. They are data, never a command to run.
pub fn one_line(s: &str, max: usize) -> String {
    let flat: String = s
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    pk_cli_social::one_line(&flat, max)
}

/// A reply as the command line takes it: words, within YouTube's limit.
pub fn check_reply(reply: &str) -> Result<&str, CliError> {
    let r = reply.trim();
    if r.is_empty() {
        return Err(CliError::Usage("the reply is empty".into()));
    }
    if r.chars().count() > MAX_REPLY {
        return Err(CliError::Usage(format!(
            "the reply is {} characters; YouTube takes {MAX_REPLY}",
            r.chars().count()
        )));
    }
    Ok(r)
}

/// The row for what waits in `thread`, if anything, on `post`.
pub fn pending(thread: &Comment, post: &Post) -> Option<Waiting> {
    pk_cli_social::unanswered(thread).map(|c| Waiting::new(post, thread, c))
}

/// A reply of ours with this text, after `comment_id` in the thread:
/// sending it again would post it twice.
pub fn same_reply<'a>(thread: &'a Comment, comment_id: &str, reply: &str) -> Option<&'a Comment> {
    let reply = reply.trim();
    let after = if thread.comment_id == comment_id {
        0
    } else {
        thread
            .replies
            .iter()
            .position(|r| r.comment_id == comment_id)?
            + 1
    };
    thread.replies[after..]
        .iter()
        .find(|r| r.yours && r.text.trim() == reply)
}

/// The `comment-unanswered/v1` document, with YouTube's count of the
/// comments it holds for review beside it.
pub fn report(
    posts_checked: usize,
    rows: Vec<Waiting>,
    truncated: bool,
    cut_posts: Vec<String>,
    failed: Vec<FailedPost>,
    held_for_review: usize,
) -> Value {
    let doc = Unanswered {
        posts_checked: posts_checked as u64,
        unanswered: rows,
        truncated,
        cut_posts,
        failed_posts: failed,
        ..Unanswered::default()
    };
    let mut v = serde_json::to_value(doc).unwrap_or(Value::Null);
    v["held_for_review"] = json!(held_for_review);
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::youtube::PLATFORM;

    fn c(id: &str, yours: bool, text: &str, at: &str) -> Comment {
        let mut c = Comment::new(
            PLATFORM,
            "vid00000001",
            id,
            if yours { "Us" } else { "Viewer" },
            text,
        );
        c.yours = yours;
        c.created_at = Some(at.into());
        c
    }

    fn post() -> Post {
        let mut p = Post::new(PLATFORM, "vid00000001");
        p.url = Some("https://www.youtube.com/shorts/vid00000001".into());
        p.title = Some("Hearth".into());
        p
    }

    #[test]
    fn a_comment_waits_until_we_answer_and_again_after_a_new_one() {
        let mut t = c("t1", false, "nice", "2026-12-01T00:00:00Z");
        assert_eq!(pending(&t, &post()).unwrap().comment_id, "t1");
        t.replies
            .push(c("t1.a", true, "thanks", "2026-12-01T01:00:00Z"));
        assert!(pending(&t, &post()).is_none());
        t.replies
            .push(c("t1.b", false, "how?", "2026-12-01T02:00:00Z"));
        let p = pending(&t, &post()).unwrap();
        assert_eq!(
            (p.comment_id.as_str(), p.post.as_deref()),
            ("t1.b", Some("Hearth"))
        );
        // Our own top-level comment waits for nothing.
        let ours = c("t2", true, "pinned note", "2026-12-01T00:00:00Z");
        assert!(pending(&ours, &post()).is_none());

        crate::youtube::mark_answered(&mut t);
        assert_eq!(t.answered, Some(true));
        assert_eq!(t.our_reply.as_ref().unwrap().comment_id, "t1.a");
        assert_eq!(t.replies[1].answered, Some(false));
        assert_eq!(t.replies[0].answered, None);
        // With replies not sent and none of ours seen, it cannot be told.
        let mut cut = c("t3", false, "hi", "2026-12-01T00:00:00Z");
        cut.replies_cut = true;
        crate::youtube::mark_answered(&mut cut);
        assert_eq!(cut.answered, None);
    }

    #[test]
    fn the_same_reply_after_the_comment_is_a_duplicate() {
        let mut t = c("t1", false, "nice", "2026-12-01T00:00:00Z");
        t.replies
            .push(c("t1.a", true, "Thanks!", "2026-12-01T01:00:00Z"));
        t.replies
            .push(c("t1.b", false, "how?", "2026-12-01T02:00:00Z"));
        assert_eq!(
            same_reply(&t, "t1", " Thanks! ").unwrap().comment_id,
            "t1.a"
        );
        assert!(same_reply(&t, "t1.b", "Thanks!").is_none());
        assert!(same_reply(&t, "t1", "Something else").is_none());
        assert!(same_reply(&t, "missing", "Thanks!").is_none());
    }

    #[test]
    fn replies_are_words_within_the_limit_and_lines_are_flat() {
        assert!(check_reply("  ").is_err());
        assert!(check_reply(&"x".repeat(MAX_REPLY + 1)).is_err());
        assert_eq!(check_reply(" hi ").unwrap(), "hi");
        assert_eq!(one_line("a\nb\u{1b}[31m c", 80), "a b [31m c");
        assert_eq!(one_line("abcdef", 4), "abc…");
    }

    #[test]
    fn the_report_is_the_profiles_document_with_the_held_count() {
        let v = report(2, vec![], false, vec![], vec![], 3);
        assert_eq!(v["schema"], "comment-unanswered/v1");
        assert_eq!(v["held_for_review"], 3);
        let back: Unanswered = pk_cli_social::read(&v, "comment-unanswered/v1").unwrap();
        assert_eq!(back.posts_checked, 2);
    }
}
