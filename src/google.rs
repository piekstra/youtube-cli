//! Google's OAuth 2.0 endpoints, the YouTube Data API v3's hosts, the scopes
//! a sign-in asks for, and what each call costs. Every value is from
//! Google's public documentation (docs/api.md names the pages).

/// Google's authorization endpoint.
pub const AUTHORIZE_URL: &str = "https://accounts.google.com/o/oauth2/v2/auth";

/// Google's token endpoint.
pub const TOKEN_URL: &str = "https://oauth2.googleapis.com/token";

/// Google's revocation endpoint (RFC 7009).
pub const REVOKE_URL: &str = "https://oauth2.googleapis.com/revoke";

/// The YouTube Data API v3.
pub const API_BASE: &str = "https://www.googleapis.com/youtube/v3";

/// Where `videos.insert` takes the video's bytes.
pub const UPLOAD_BASE: &str = "https://www.googleapis.com/upload/youtube/v3";

/// Where a person sees and removes the apps that hold a grant.
pub const PERMISSIONS_URL: &str = "https://myaccount.google.com/connections";

/// `youtube.upload` for `videos.insert`; `youtube.force-ssl` for the
/// comment methods, which accept no other scope, `channels.update`, and the
/// reads.
pub const SCOPES: &[Scope] = &[
    Scope {
        name: "youtube.upload",
        allows: "upload videos (posts create)",
    },
    Scope {
        name: "youtube.force-ssl",
        allows: "read the channel, its videos and their comments, reply to comments, and change \
                 the channel's description and keywords (channel set)",
    },
];

/// The prefix every YouTube scope shares.
pub const SCOPE_PREFIX: &str = "https://www.googleapis.com/auth/";

#[derive(Debug, Clone, Copy)]
pub struct Scope {
    /// After [`SCOPE_PREFIX`].
    pub name: &'static str,
    /// What it lets the CLI do, for `auth status` and the README.
    pub allows: &'static str,
}

impl Scope {
    pub fn url(&self) -> String {
        format!("{SCOPE_PREFIX}{}", self.name)
    }
}

/// Every scope, space-separated, as the authorization request takes them.
pub fn scope_string() -> String {
    SCOPES.iter().map(Scope::url).collect::<Vec<_>>().join(" ")
}

/// The short names of the scopes in a granted scope string that the CLI
/// asks for, in [`SCOPES`] order.
pub fn granted(scope: &str) -> Vec<&'static str> {
    let words: Vec<&str> = scope.split_whitespace().collect();
    SCOPES
        .iter()
        .filter(|s| words.iter().any(|w| *w == s.url()))
        .map(|s| s.name)
        .collect()
}

/// What one call costs against the project's daily quota, which resets at
/// midnight Pacific time. Since 2026-06-01 `videos.insert` draws on an
/// allowance of its own (100 calls a day, 1 unit each); everything else
/// shares 10,000 units a day.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cost {
    /// One call of the 100 uploads a day.
    Upload,
    /// Units of the shared 10,000.
    Units(u32),
}

pub const COST_READ: Cost = Cost::Units(1);
pub const COST_WRITE: Cost = Cost::Units(50);
pub const COST_INSERT: Cost = Cost::Upload;

/// The daily allowances of a project with the default quota.
pub const DAILY_UNITS: u32 = 10_000;
pub const DAILY_UPLOADS: u32 = 100;

/// A video's address on YouTube. A Short opens in the Shorts player at
/// `/shorts/<id>`, and that address also opens any other video.
pub fn watch_url(id: &str, short: bool) -> String {
    if short {
        format!("https://www.youtube.com/shorts/{id}")
    } else {
        format!("https://www.youtube.com/watch?v={id}")
    }
}

/// A comment's own address: the video with the comment highlighted.
pub fn comment_url(video_id: &str, comment_id: &str) -> String {
    format!("https://www.youtube.com/watch?v={video_id}&lc={comment_id}")
}

/// The channel's address.
pub fn channel_url(channel_id: &str) -> String {
    format!("https://www.youtube.com/channel/{channel_id}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scopes_are_youtubes_and_named_once() {
        assert_eq!(
            scope_string(),
            "https://www.googleapis.com/auth/youtube.upload \
             https://www.googleapis.com/auth/youtube.force-ssl"
        );
        let g = granted(
            "https://www.googleapis.com/auth/youtube.force-ssl \
             https://www.googleapis.com/auth/youtube.readonly",
        );
        assert_eq!(g, ["youtube.force-ssl"]);
        assert!(granted("").is_empty());
    }

    #[test]
    fn addresses() {
        assert_eq!(
            watch_url("vid0000001", true),
            "https://www.youtube.com/shorts/vid0000001"
        );
        assert_eq!(
            watch_url("vid0000001", false),
            "https://www.youtube.com/watch?v=vid0000001"
        );
        assert_eq!(
            comment_url("vid0000001", "Ugx000"),
            "https://www.youtube.com/watch?v=vid0000001&lc=Ugx000"
        );
    }
}
