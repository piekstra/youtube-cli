//! Where secrets are kept: the CLI's one-key vault in the binary
//! (`pk_cli_auth::vault`: one Keychain item holding its key, and an
//! encrypted file per entry), an in-memory map in the tests.
//!
//! Entries:
//! - [`CLIENT_SECRET`]: the OAuth client's secret (`auth set-client`). One
//!   for every profile: the client belongs to the Google Cloud project, and
//!   every channel signs in through it.
//! - `<profile>/signin`: a profile's sign-in, its
//!   `pk_cli_auth::oauth::TokenSet` as JSON.
//! - `<profile>/upload/<key>`: one upload in progress or done
//!   (`crate::ledger`). Its session URI lets anyone holding it send bytes
//!   into the upload, so it is kept here and not in a plain file.
//!
//! The profile that adopted the sign-in kept before profiles existed
//! (`profiles adopt`) keeps using that sign-in's entries where they were:
//! [`SIGNIN`] and `upload/<key>`. Nothing is moved, so its renewals and its
//! ledger carry on untouched.

use std::collections::HashMap;
use std::sync::Mutex;

use pk_cli_auth::oauth::TokenSet;
use pk_cli_core::{CliError, Reason};
use pk_cli_secrets::Secret;

/// The vault entry holding the OAuth client's secret.
pub const CLIENT_SECRET: &str = "client/secret";

/// The vault entry holding the sign-in kept before profiles existed, which
/// `profiles adopt` names; a profile's own is `<profile>/signin`.
pub const SIGNIN: &str = "signin";

/// The prefix of the upload ledger kept before profiles existed; a
/// profile's own is `<profile>/upload/`.
pub const UPLOAD_PREFIX: &str = "upload/";

/// Profile names that would share a prefix with an entry kept outside any
/// profile ([`CLIENT_SECRET`], the earlier ledger), so `profiles add`,
/// `rename` and `adopt` refuse them.
pub const RESERVED_PROFILES: &[&str] = &["client", "upload"];

pub trait Vault: Send + Sync {
    fn read(&self, name: &str) -> Result<Option<Secret>, CliError>;
    fn write(&self, name: &str, value: &Secret) -> Result<(), CliError>;
    /// `true` when something was removed.
    fn delete(&self, name: &str) -> Result<bool, CliError>;
    /// The names of every entry, without reading the key when there are
    /// none.
    fn names(&self) -> Result<Vec<String>, CliError>;
    /// Whether an entry's file exists. Reads no key, so it raises no
    /// Keychain dialog.
    fn contains(&self, name: &str) -> Result<bool, CliError>;
    /// How many entries there are, by their files: reads no key.
    fn count(&self) -> Result<usize, CliError>;
    /// Remove the key when no entry is left; whether it did. Reads no key.
    fn clear_if_empty(&self) -> Result<bool, CliError>;
    /// Where the entries' files are, for a message about ones only their
    /// owner can remove.
    fn place(&self) -> String;
    /// Move every `<from>/…` entry to `<to>/…`.
    fn rename_profile(&self, from: &str, to: &str) -> Result<ProfileMove, CliError>;
    /// Remove every `<name>/…` entry.
    fn remove_profile(&self, name: &str) -> Result<ProfileMove, CliError>;
}

pub use pk_cli_auth::vault::ProfileMove;

impl Vault for pk_cli_auth::vault::Vault {
    fn read(&self, name: &str) -> Result<Option<Secret>, CliError> {
        self.get(name)
    }
    fn write(&self, name: &str, value: &Secret) -> Result<(), CliError> {
        self.put(name, value)
    }
    fn delete(&self, name: &str) -> Result<bool, CliError> {
        pk_cli_auth::vault::Vault::delete(self, name)
    }
    fn names(&self) -> Result<Vec<String>, CliError> {
        pk_cli_auth::vault::Vault::names(self)
    }
    fn contains(&self, name: &str) -> Result<bool, CliError> {
        pk_cli_auth::vault::Vault::contains(self, name)
    }
    fn count(&self) -> Result<usize, CliError> {
        let failed =
            |e: std::io::Error| CliError::Other(format!("listing {}: {e}", self.dir().display()));
        let files = match std::fs::read_dir(self.dir()) {
            Ok(files) => files,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(0),
            Err(e) => return Err(failed(e)),
        };
        let mut n = 0;
        for f in files {
            if f.map_err(failed)?.path().extension() == Some("pkv".as_ref()) {
                n += 1;
            }
        }
        Ok(n)
    }
    fn clear_if_empty(&self) -> Result<bool, CliError> {
        pk_cli_auth::vault::Vault::clear_if_empty(self)
    }
    fn place(&self) -> String {
        self.dir().display().to_string()
    }
    fn rename_profile(&self, from: &str, to: &str) -> Result<ProfileMove, CliError> {
        pk_cli_auth::vault::Vault::rename_profile(self, from, to)
    }
    fn remove_profile(&self, name: &str) -> Result<ProfileMove, CliError> {
        pk_cli_auth::vault::Vault::remove_profile(self, name)
    }
}

/// The stored sign-in. A present entry that does not read is an error,
/// never `None`: treating it as absent would read as an unexplained logout.
pub fn load_tokens(vault: &dyn Vault, entry: &str) -> Result<Option<TokenSet>, CliError> {
    let Some(text) = vault.read(entry)? else {
        return Ok(None);
    };
    serde_json::from_str(text.expose()).map(Some).map_err(|_| {
        CliError::Auth("the stored sign-in does not read".into())
            .because(Reason::CredentialUnreadable)
            .with_remedy(
                "sign in again with `youtube --profile <NAME> auth login`; the new sign-in \
                 replaces it"
                    .to_string(),
            )
    })
}

pub fn save_tokens(vault: &dyn Vault, entry: &str, tokens: &TokenSet) -> Result<(), CliError> {
    let text = serde_json::to_string(tokens)
        .map_err(|_| CliError::Other("a sign-in did not serialize".into()))?;
    vault.write(entry, &Secret::new(text))
}

/// An in-memory vault for tests.
#[derive(Default)]
pub struct MemoryVault {
    items: Mutex<HashMap<String, String>>,
}

impl MemoryVault {
    fn items(&self) -> std::sync::MutexGuard<'_, HashMap<String, String>> {
        self.items.lock().unwrap_or_else(|p| p.into_inner())
    }

    pub fn len(&self) -> usize {
        self.items().len()
    }

    pub fn is_empty(&self) -> bool {
        self.items().is_empty()
    }
}

impl Vault for MemoryVault {
    fn read(&self, name: &str) -> Result<Option<Secret>, CliError> {
        Ok(self.items().get(name).map(|v| Secret::new(v.clone())))
    }
    fn write(&self, name: &str, value: &Secret) -> Result<(), CliError> {
        self.items().insert(name.into(), value.expose().to_string());
        Ok(())
    }
    fn delete(&self, name: &str) -> Result<bool, CliError> {
        Ok(self.items().remove(name).is_some())
    }
    fn names(&self) -> Result<Vec<String>, CliError> {
        let mut v: Vec<String> = self.items().keys().cloned().collect();
        v.sort();
        Ok(v)
    }
    fn contains(&self, name: &str) -> Result<bool, CliError> {
        Ok(self.items().contains_key(name))
    }
    fn count(&self) -> Result<usize, CliError> {
        Ok(self.len())
    }
    fn clear_if_empty(&self) -> Result<bool, CliError> {
        Ok(self.is_empty())
    }
    fn place(&self) -> String {
        "memory".into()
    }
    fn rename_profile(&self, from: &str, to: &str) -> Result<ProfileMove, CliError> {
        let (from, to) = (format!("{from}/"), format!("{to}/"));
        let mut items = self.items();
        let sources: Vec<String> = items
            .keys()
            .filter(|n| n.starts_with(&from))
            .cloned()
            .collect();
        for name in &sources {
            let target = format!("{to}{}", &name[from.len()..]);
            if items.get(&target).is_some_and(|v| v != &items[name]) {
                return Err(CliError::Usage(format!(
                    "the vault already holds a different `{target}`"
                )));
            }
        }
        for name in &sources {
            let value = items.remove(name).unwrap_or_default();
            items.insert(format!("{to}{}", &name[from.len()..]), value);
        }
        Ok(ProfileMove {
            moved: sources.len(),
            unreadable: 0,
        })
    }
    fn remove_profile(&self, name: &str) -> Result<ProfileMove, CliError> {
        let prefix = format!("{name}/");
        let mut items = self.items();
        let before = items.len();
        items.retain(|n, _| !n.starts_with(&prefix));
        Ok(ProfileMove {
            moved: before - items.len(),
            unreadable: 0,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `count` goes by how cli-common's vault lays out its files, which is
    /// its own business: this fails if that changes.
    #[test]
    fn count_sees_every_entry_the_real_vault_writes() {
        let dir = tempfile::tempdir().unwrap();
        let keys = pk_cli_auth::vault::MemoryKeys::new();
        let sealed = pk_cli_auth::vault::Vault::new(keys, dir.path().join("vault"));
        let v: &dyn Vault = &sealed;
        assert_eq!(v.count().unwrap(), 0);
        let names = [CLIENT_SECRET, SIGNIN, "upload/aa", "work/upload/bb"];
        for (i, n) in names.iter().enumerate() {
            v.write(n, &Secret::new("synthetic")).unwrap();
            assert_eq!(v.count().unwrap(), i + 1, "{n}");
        }
        // Written again is the same entry, and one deleted is gone.
        v.write(SIGNIN, &Secret::new("synthetic again")).unwrap();
        assert_eq!(v.count().unwrap(), v.names().unwrap().len());
        v.delete(SIGNIN).unwrap();
        assert_eq!(v.count().unwrap(), names.len() - 1);
    }

    #[test]
    fn tokens_round_trip_and_a_bad_entry_is_an_error() {
        let v = MemoryVault::default();
        assert!(load_tokens(&v, "work/signin").unwrap().is_none());
        let t: TokenSet = serde_json::from_value(serde_json::json!({
            "access_token": "synthetic-access",
            "token_type": "Bearer",
            "refresh_token": "synthetic-refresh",
            "obtained_at": 1
        }))
        .unwrap();
        save_tokens(&v, "work/signin", &t).unwrap();
        assert!(load_tokens(&v, SIGNIN).unwrap().is_none());
        assert_eq!(
            load_tokens(&v, "work/signin")
                .unwrap()
                .unwrap()
                .access_token,
            "synthetic-access"
        );
        v.write(SIGNIN, &Secret::new("{nope")).unwrap();
        let e = load_tokens(&v, SIGNIN).unwrap_err();
        assert_eq!(e.exit_code(), 3);
        assert!(!e.to_string().contains("nope"));
    }
}
