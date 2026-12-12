//! Non-secret settings (`~/.config/youtube/config.json`).
//!
//! The OAuth client id is configuration, never code: the owner registers a
//! Desktop OAuth client in their own Google Cloud project (README, "Owner
//! steps"). Its secret is kept in the vault (`auth set-client`), never here.
//! The client and the defaults for new posts serve every profile.
//!
//! Each profile (`profiles`, one channel each) keeps its signed-in channel's
//! id, title and uploads playlist in its settings after `auth login`, so
//! reads need no extra call to find them. The top-level `channel` is where
//! the CLI kept it before profiles; the profile that adopted that sign-in
//! reads it until its next `auth login` moves it into its settings.

use pk_cli_config::profile::{ProfileName, Profiles};
use pk_cli_config::ConfigStore;
use pk_cli_core::private_file::{self, Replace};
use pk_cli_core::CliError;
use serde::{Deserialize, Serialize};

pub const KEYS: &str = "client_id, made_for_kids, category_id, default_language, time_zone, \
                        api_base, upload_base, token_url, authorize_url, revoke_url";

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct Config {
    /// The Desktop OAuth client id from the owner's Google Cloud project.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_id: Option<String>,
    /// The channel signed in before profiles existed. Read only for the
    /// profile that adopted that sign-in (`profiles adopt`); a profile's
    /// channel is in its settings ([`ProfileSettings`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channel: Option<Channel>,
    /// The profiles, one channel each; every account command names one with
    /// `--profile`. Written even when empty: a file without this key is one
    /// youtube 0.1 wrote ([`update`]).
    #[serde(default)]
    pub profiles: Profiles,
    /// What `posts create` declares about the audience when neither
    /// `--made-for-kids` nor `--not-made-for-kids` is given. Unset: not
    /// made for kids.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub made_for_kids: Option<bool>,
    /// The category `posts create` files a video under (`categories`
    /// lists them). Unset: YouTube's default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub category_id: Option<String>,
    /// The language of titles and descriptions (BCP-47, `en`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_language: Option<String>,
    /// The time zone a `--publish-at` without an offset is read in (IANA,
    /// `Asia/Tokyo`). Unset: this machine's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time_zone: Option<String>,
    /// Another API base, for a local test server only (`http://127.0.0.1:…`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api_base: Option<String>,
    /// Another upload base, for a local test server only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub upload_base: Option<String>,
    /// Another token endpoint, for a local test server only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token_url: Option<String>,
    /// Another authorization endpoint, for a local test server only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub authorize_url: Option<String>,
    /// Another revocation endpoint, for a local test server only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revoke_url: Option<String>,
}

/// What a profile keeps in the config.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProfileSettings {
    /// The channel its sign-in acts as, recorded by `auth login`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channel: Option<Channel>,
}

/// The channel a sign-in acts as. No token, no email.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Channel {
    pub id: String,
    pub title: String,
    /// The playlist holding every upload (`UU…`), which `posts list` reads.
    pub uploads: String,
    /// The short names of the scopes Google granted.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub scopes: Vec<String>,
}

impl Config {
    /// The channel `name` acts as: its settings' channel, else, for the
    /// profile that adopted the earlier sign-in, the top-level one.
    pub fn channel_of(&self, name: &ProfileName) -> Result<Option<Channel>, CliError> {
        let settings: ProfileSettings = self.profiles.settings(name)?;
        Ok(settings.channel.or_else(|| {
            self.profiles
                .legacy_credential(name)
                .and_then(|_| self.channel.clone())
        }))
    }

    /// Record (or, with `None`, forget) the channel `name` acts as. For the
    /// adopted profile this also drops the top-level channel, so its
    /// settings are where it is kept from then on.
    pub fn set_channel_of(
        &mut self,
        name: &ProfileName,
        channel: Option<Channel>,
    ) -> Result<(), CliError> {
        let mut settings: ProfileSettings = self.profiles.settings(name)?;
        settings.channel = channel;
        self.profiles.set_settings(name, &settings)?;
        if self.profiles.legacy_credential(name).is_some() {
            self.channel = None;
        }
        Ok(())
    }

    // An override outside `endpoint_allowed` (a config edited by hand) is
    // ignored, and `warn_ignored` says so: the token goes only to Google or
    // to this machine.
    fn endpoint<'a>(value: &'a Option<String>, default: &'a str) -> &'a str {
        value
            .as_deref()
            .filter(|u| endpoint_allowed(u))
            .unwrap_or(default)
    }

    pub fn authorize_url(&self) -> &str {
        Self::endpoint(&self.authorize_url, crate::google::AUTHORIZE_URL)
    }

    pub fn token_url(&self) -> &str {
        Self::endpoint(&self.token_url, crate::google::TOKEN_URL)
    }

    pub fn revoke_url(&self) -> &str {
        Self::endpoint(&self.revoke_url, crate::google::REVOKE_URL)
    }

    pub fn api_base(&self) -> &str {
        Self::endpoint(&self.api_base, crate::google::API_BASE)
    }

    pub fn upload_base(&self) -> &str {
        Self::endpoint(&self.upload_base, crate::google::UPLOAD_BASE)
    }

    /// The overrides `endpoint_allowed` refuses, which the accessors ignore.
    pub fn ignored(&self) -> Vec<(&'static str, &str)> {
        [
            ("api_base", &self.api_base),
            ("upload_base", &self.upload_base),
            ("token_url", &self.token_url),
            ("authorize_url", &self.authorize_url),
            ("revoke_url", &self.revoke_url),
        ]
        .into_iter()
        .filter_map(|(k, v)| {
            v.as_deref()
                .filter(|u| !endpoint_allowed(u))
                .map(|u| (k, u))
        })
        .collect()
    }

    /// Say once per run, on stderr, which overrides are ignored.
    pub fn warn_ignored(&self) {
        static ONCE: std::sync::Once = std::sync::Once::new();
        let ignored = self.ignored();
        if ignored.is_empty() {
            return;
        }
        ONCE.call_once(|| {
            for (k, v) in ignored {
                eprintln!(
                    "warning: ignoring {k}={v}: not Google's own host or this machine; \
                     `youtube config unset {k}` removes it"
                );
            }
        });
    }

    pub fn set(&mut self, key: &str, value: &str) -> Result<(), CliError> {
        let value = value.trim();
        if value.is_empty() {
            return Err(CliError::Usage(format!("`{key}`: the value is empty")));
        }
        match key {
            "client_id" | "client-id" => {
                if !value.ends_with(".apps.googleusercontent.com") {
                    return Err(CliError::Usage(
                        "a Google OAuth client id ends in `.apps.googleusercontent.com`".into(),
                    ));
                }
                self.client_id = Some(value.into());
            }
            "made_for_kids" => {
                self.made_for_kids = Some(match value {
                    "true" | "yes" => true,
                    "false" | "no" => false,
                    _ => return Err(CliError::Usage("made_for_kids is true or false".into())),
                })
            }
            "category_id" => {
                if !value.chars().all(|c| c.is_ascii_digit()) || value.len() > 4 {
                    return Err(CliError::Usage(
                        "a category id is a number (`youtube --profile <NAME> categories` \
                         lists them)"
                            .into(),
                    ));
                }
                self.category_id = Some(value.into());
            }
            "default_language" => {
                if value.len() > 35 || !value.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
                {
                    return Err(CliError::Usage(
                        "default_language is a BCP-47 tag such as `en` or `en-US`".into(),
                    ));
                }
                self.default_language = Some(value.into());
            }
            "time_zone" => {
                jiff::tz::TimeZone::get(value).map_err(|_| {
                    CliError::Usage(format!(
                        "`{value}` is not a time zone this machine knows (IANA, such as \
                         `Asia/Tokyo`)"
                    ))
                })?;
                self.time_zone = Some(value.into());
            }
            "api_base" | "upload_base" | "token_url" | "authorize_url" | "revoke_url" => {
                pk_cli_core::transport::require_secure_url(value)?;
                if !endpoint_allowed(value) {
                    return Err(CliError::Usage(format!(
                        "{key} must be a test server on this machine (http or https on \
                         127.0.0.1, localhost or [::1]) or Google's own host over https: {}",
                        GOOGLE_HOSTS.join(", ")
                    )));
                }
                let v = Some(value.trim_end_matches('/').to_string());
                match key {
                    "api_base" => self.api_base = v,
                    "upload_base" => self.upload_base = v,
                    "token_url" => self.token_url = v,
                    "authorize_url" => self.authorize_url = v,
                    _ => self.revoke_url = v,
                }
            }
            other => {
                return Err(CliError::Usage(format!(
                    "unknown key `{other}` (keys: {KEYS})"
                )))
            }
        }
        Ok(())
    }

    pub fn unset(&mut self, key: &str) -> Result<(), CliError> {
        match key {
            "client_id" | "client-id" => self.client_id = None,
            "made_for_kids" => self.made_for_kids = None,
            "category_id" => self.category_id = None,
            "default_language" => self.default_language = None,
            "time_zone" => self.time_zone = None,
            "api_base" => self.api_base = None,
            "upload_base" => self.upload_base = None,
            "token_url" => self.token_url = None,
            "authorize_url" => self.authorize_url = None,
            "revoke_url" => self.revoke_url = None,
            other => {
                return Err(CliError::Usage(format!(
                    "unknown key `{other}` (keys: {KEYS})"
                )))
            }
        }
        Ok(())
    }

    /// The time zone `--publish-at` reads a time without an offset in.
    pub fn zone(&self) -> Result<jiff::tz::TimeZone, CliError> {
        match &self.time_zone {
            Some(name) => jiff::tz::TimeZone::get(name).map_err(|_| {
                CliError::Usage(format!(
                    "the configured time_zone `{name}` is not one this machine knows"
                ))
            }),
            None => Ok(jiff::tz::TimeZone::system()),
        }
    }
}

/// The copy of the config as youtube 0.1 last wrote it:
/// `config.json.pre-profiles`.
pub const PRE_PROFILES_SUFFIX: &str = "pre-profiles";

/// Change the config: the one way youtube writes it. `change` sees the file
/// as it is now, under the store's lock, so two commands at once both land
/// (`ConfigStore::update`). Keep it short: Google, the Keychain and a prompt
/// come before it, and it checks again what they relied on.
///
/// A write that replaces a file youtube 0.1 wrote (it has no `profiles` key,
/// which this version always writes) first copies that file to
/// `config.json.pre-profiles`, the way back to 0.1. After going back and
/// upgrading again, that replaces the earlier copy: the copy is always what
/// 0.1 wrote last, and never a file this version wrote.
pub fn update<R>(
    store: &ConfigStore,
    change: impl FnOnce(&mut Config) -> Result<R, CliError>,
) -> Result<R, CliError> {
    store.update(|cfg: &mut Config| {
        let result = change(cfg)?;
        keep_pre_profiles(store)?;
        Ok(result)
    })
}

/// [`update`] for a change that may remove what the copy is for: the adopted
/// profile's sign-in, or the OAuth client. The copy names the channel and the
/// client, so it goes too rather than outlive them. `change` answers whether
/// it did, beside its own result; a change that did not leaves the copy, the
/// way back to 0.1. Run again after a failure, this removes a copy left
/// behind.
pub fn update_dropping_copy<R>(
    store: &ConfigStore,
    change: impl FnOnce(&mut Config) -> Result<(bool, R), CliError>,
) -> Result<R, CliError> {
    let (drop_copy, result) = update(store, change)?;
    if !drop_copy {
        return Ok(result);
    }
    let copy = pre_profiles_path(store)?;
    match std::fs::remove_file(&copy) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(CliError::Other(format!(
            "the earlier config's copy could not be removed: {}: {e}",
            copy.display()
        ))
        .with_remedy("delete that file; it names the channel and the OAuth client id")),
        _ => Ok(result),
    }
}

fn pre_profiles_path(store: &ConfigStore) -> Result<std::path::PathBuf, CliError> {
    let mut name = store.path()?.into_os_string();
    name.push(format!(".{PRE_PROFILES_SUFFIX}"));
    Ok(name.into())
}

/// Copy the config file, not yet written, to `config.json.pre-profiles` when
/// youtube 0.1 wrote it, replacing an earlier copy. If the write then fails,
/// the file is still 0.1's, and the next run copies it again.
fn keep_pre_profiles(store: &ConfigStore) -> Result<(), CliError> {
    let path = store.path()?;
    let copy = pre_profiles_path(store)?;
    let failed =
        |e: std::io::Error| CliError::Other(format!("keeping a copy at {}: {e}", copy.display()));
    let bytes = match std::fs::read(&path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        read => read.map_err(failed)?,
    };
    let file: serde_json::Value =
        serde_json::from_slice(&bytes).map_err(|e| failed(std::io::Error::other(e)))?;
    if file.get("profiles").is_some() {
        return Ok(());
    }
    // Owner-only, and whole or not at all: a torn copy is no way back.
    private_file::write(&copy, &bytes, Replace::Always).map_err(failed)
}

/// Google's hosts an override may name.
pub const GOOGLE_HOSTS: &[&str] = &[
    "accounts.google.com",
    "oauth2.googleapis.com",
    "www.googleapis.com",
    "youtube.googleapis.com",
];

/// Hosts the sign-in and the API may be pointed at: Google's own, over
/// https, or this machine (a test server).
pub fn endpoint_allowed(url: &str) -> bool {
    match host_of(url) {
        Some((https, host)) => {
            matches!(host.as_str(), "127.0.0.1" | "localhost" | "::1")
                || https && GOOGLE_HOSTS.contains(&host.as_str())
        }
        None => false,
    }
}

/// Whether `url` is https (or http) and its host, lowercased; `None` for a
/// URL with userinfo or another scheme.
pub fn host_of(url: &str) -> Option<(bool, String)> {
    let (https, rest) = match url.split_once("://") {
        Some((s, r)) if s.eq_ignore_ascii_case("https") => (true, r),
        Some((s, r)) if s.eq_ignore_ascii_case("http") => (false, r),
        _ => return None,
    };
    let authority = rest.split(['/', '?', '#', '\\']).next().unwrap_or("");
    if authority.contains('@') {
        return None;
    }
    let host = if let Some(v6) = authority.strip_prefix('[') {
        v6.split(']').next().unwrap_or("")
    } else {
        authority.split(':').next().unwrap_or("")
    };
    Some((https, host.to_ascii_lowercase()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_client_id_must_be_googles_shape() {
        let mut c = Config::default();
        assert_eq!(c.set("client_id", "abc").unwrap_err().exit_code(), 2);
        c.set("client_id", "000-example.apps.googleusercontent.com")
            .unwrap();
        assert!(c.client_id.is_some());
        c.unset("client_id").unwrap();
        assert!(c.client_id.is_none());
    }

    #[test]
    fn an_endpoint_must_be_https_google_or_this_machine() {
        let mut c = Config::default();
        assert!(c.set("api_base", "http://www.googleapis.com").is_err());
        assert!(c
            .set("token_url", "https://collector.example/token")
            .is_err());
        assert!(c
            .set(
                "upload_base",
                "https://www.googleapis.com@collector.example/"
            )
            .is_err());
        c.set(
            "upload_base",
            "https://www.googleapis.com/upload/youtube/v3/",
        )
        .unwrap();
        assert_eq!(
            c.upload_base(),
            "https://www.googleapis.com/upload/youtube/v3"
        );
        c.set("authorize_url", "http://[::1]:8/auth").unwrap();
        // One edited into the file by hand is not used.
        c.api_base = Some("https://collector.example".into());
        assert_eq!(c.api_base(), crate::google::API_BASE);
        assert_eq!(c.ignored(), vec![("api_base", "https://collector.example")]);
        c.set("api_base", "http://127.0.0.1:9/").unwrap();
        assert_eq!(c.api_base(), "http://127.0.0.1:9");
        assert_eq!(c.set("nope", "x").unwrap_err().exit_code(), 2);
    }

    fn channel(id: &str) -> Channel {
        Channel {
            id: id.into(),
            title: "Test Channel".into(),
            uploads: format!("UU{id}"),
            scopes: vec![],
        }
    }

    #[test]
    fn a_profile_reads_its_own_channel_and_the_adopted_one_the_earlier() {
        let name = |s: &str| ProfileName::parse(s).unwrap();
        let mut c = Config {
            channel: Some(channel("earlier")),
            ..Config::default()
        };
        c.profiles.add(name("home"));
        c.profiles.adopt_legacy(name("work"), "signin").unwrap();
        // A profile added since does not see the earlier channel.
        assert_eq!(c.channel_of(&name("home")).unwrap(), None);
        assert_eq!(c.channel_of(&name("work")).unwrap().unwrap().id, "earlier");
        c.set_channel_of(&name("home"), Some(channel("h"))).unwrap();
        assert_eq!(c.channel_of(&name("home")).unwrap().unwrap().id, "h");
        assert!(c.channel.is_some());
        // A sign-in of the adopted profile moves its channel into its
        // settings, keeping the pointer to its credential.
        c.set_channel_of(&name("work"), Some(channel("w"))).unwrap();
        assert!(c.channel.is_none());
        assert_eq!(c.channel_of(&name("work")).unwrap().unwrap().id, "w");
        assert_eq!(c.profiles.legacy_credential(&name("work")), Some("signin"));
        c.set_channel_of(&name("work"), None).unwrap();
        assert_eq!(c.channel_of(&name("work")).unwrap(), None);
    }

    /// The config as youtube 0.1 writes it: no `profiles` key.
    fn written_by_0_1(path: &std::path::Path, id: &str, zone: &str) -> Vec<u8> {
        let file = serde_json::json!({"channel": channel(id), "time_zone": zone});
        let bytes = serde_json::to_vec_pretty(&file).unwrap();
        std::fs::write(path, &bytes).unwrap();
        bytes
    }

    #[test]
    fn the_copy_is_what_the_earlier_version_wrote_last() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        let store = ConfigStore::new("youtube")
            .with_override(Some(path.clone()))
            .with_lock_dir(dir.path());
        let copy = dir.path().join("config.json.pre-profiles");
        let work = ProfileName::parse("work").unwrap();
        let adopt = || update(&store, |c| c.profiles.adopt_legacy(work.clone(), "signin"));
        let sign_in = |id| update(&store, |c| c.set_channel_of(&work, Some(channel(id))));

        let first = written_by_0_1(&path, "earlier", "Asia/Tokyo");
        // A change that fails writes neither the config nor the copy.
        let refused: Result<(), _> = update(&store, |_| Err(CliError::Other("refused".into())));
        assert!(refused.is_err() && !copy.exists());
        assert_eq!(std::fs::read(&path).unwrap(), first);

        // Upgraded: the first write keeps the file, and later ones, over a
        // file this version wrote, leave the copy as it is.
        adopt().unwrap();
        assert_eq!(std::fs::read(&copy).unwrap(), first);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&copy).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        sign_in("w").unwrap();
        assert!(store.load::<Config>().unwrap().channel.is_none());
        assert_eq!(std::fs::read(&copy).unwrap(), first);

        // Gone back, changed there, upgraded again: the newer state.
        std::fs::copy(&copy, &path).unwrap();
        let second = written_by_0_1(&path, "other", "Europe/Paris");
        adopt().unwrap();
        sign_in("again").unwrap();
        assert_eq!(std::fs::read(&copy).unwrap(), second);

        // Every profile removed: the file is still this version's.
        for _ in 0..2 {
            update(&store, |c| Ok(c.profiles.remove(&work))).unwrap();
        }
        assert!(store.load::<Config>().unwrap().profiles.is_empty());
        assert_eq!(std::fs::read(&copy).unwrap(), second);

        // Gone with the client or the profile it would go back to, and not
        // made again.
        update_dropping_copy(&store, |_| Ok((false, ()))).unwrap();
        assert!(copy.exists());
        update_dropping_copy(&store, |_| Ok((true, ()))).unwrap();
        assert!(!copy.exists());
        update(&store, |c| c.set("time_zone", "Asia/Tokyo")).unwrap();
        assert!(!copy.exists());
    }

    #[test]
    fn a_write_that_fails_after_the_copy_keeps_the_earlier_file_to_copy_again() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        let store = ConfigStore::new("youtube")
            .with_override(Some(path.clone()))
            .with_lock_dir(dir.path());
        let copy = dir.path().join("config.json.pre-profiles");
        let old = written_by_0_1(&path, "earlier", "Asia/Tokyo");
        // The copy is taken, and then the write does not happen.
        let failed: Result<(), CliError> = store.update(|_: &mut Config| {
            keep_pre_profiles(&store)?;
            Err(CliError::Other("injected failure".into()))
        });
        assert!(failed.is_err());
        assert_eq!(std::fs::read(&copy).unwrap(), old);
        assert_eq!(std::fs::read(&path).unwrap(), old);
        for zone in ["Europe/Paris", "Asia/Seoul"] {
            update(&store, |c| c.set("time_zone", zone)).unwrap();
            assert_eq!(std::fs::read(&copy).unwrap(), old);
        }
    }

    #[test]
    fn changes_made_at_once_all_land() {
        let dir = tempfile::tempdir().unwrap();
        let store = || {
            ConfigStore::new("youtube")
                .with_override(Some(dir.path().join("config.json")))
                .with_lock_dir(dir.path())
        };
        let start = std::sync::Barrier::new(8);
        std::thread::scope(|scope| {
            for i in 0..8 {
                let (store, start) = (store(), &start);
                scope.spawn(move || {
                    let name = ProfileName::parse(&format!("p{i}")).unwrap();
                    start.wait();
                    update(&store, |c| {
                        c.profiles.add(name.clone());
                        c.set_channel_of(&name, Some(channel(&format!("c{i}"))))
                    })
                    .unwrap();
                });
            }
        });
        let c: Config = store().load().unwrap();
        for i in 0..8 {
            let name = ProfileName::parse(&format!("p{i}")).unwrap();
            assert_eq!(c.channel_of(&name).unwrap().unwrap().id, format!("c{i}"));
        }
    }

    #[test]
    fn post_defaults_are_checked() {
        let mut c = Config::default();
        c.set("made_for_kids", "false").unwrap();
        assert_eq!(c.made_for_kids, Some(false));
        assert!(c.set("made_for_kids", "maybe").is_err());
        c.set("category_id", "1").unwrap();
        assert!(c.set("category_id", "film").is_err());
        assert!(c.set("time_zone", "Mars/Olympus").is_err());
        c.set("time_zone", "Asia/Tokyo").unwrap();
        assert!(c.zone().is_ok());
        assert!(c.set("default_language", "en US").is_err());
    }
}
