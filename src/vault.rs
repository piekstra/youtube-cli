//! Where secrets are kept: the CLI's one-key vault in the binary
//! (`pk_cli_auth::vault`: one Keychain item holding its key, and an
//! encrypted file per entry), an in-memory map in the tests.
//!
//! Entries:
//! - [`CLIENT_SECRET`]: the OAuth client's secret (`auth set-client`).
//! - [`SIGNIN`]: the sign-in's `pk_cli_auth::oauth::TokenSet`, as JSON.
//! - `upload/<key>`: one upload in progress or done (`crate::ledger`). Its
//!   session URI lets anyone holding it send bytes into the upload, so it is
//!   kept here and not in a plain file.

use std::collections::HashMap;
use std::sync::Mutex;

use pk_cli_auth::oauth::TokenSet;
use pk_cli_core::{CliError, Reason};
use pk_cli_secrets::Secret;

/// The vault entry holding the OAuth client's secret.
pub const CLIENT_SECRET: &str = "client/secret";

/// The vault entry holding the sign-in.
pub const SIGNIN: &str = "signin";

/// The prefix of the upload ledger's entries.
pub const UPLOAD_PREFIX: &str = "upload/";

pub trait Vault: Send + Sync {
    fn read(&self, name: &str) -> Result<Option<Secret>, CliError>;
    fn write(&self, name: &str, value: &Secret) -> Result<(), CliError>;
    /// `true` when something was removed.
    fn delete(&self, name: &str) -> Result<bool, CliError>;
    /// The names of every entry, without reading the key when there are
    /// none.
    fn names(&self) -> Result<Vec<String>, CliError>;
}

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
}

/// The stored sign-in. A present entry that does not read is an error,
/// never `None`: treating it as absent would read as an unexplained logout.
pub fn load_tokens(vault: &dyn Vault) -> Result<Option<TokenSet>, CliError> {
    let Some(text) = vault.read(SIGNIN)? else {
        return Ok(None);
    };
    serde_json::from_str(text.expose()).map(Some).map_err(|_| {
        CliError::Auth("the stored sign-in does not read".into())
            .because(Reason::CredentialUnreadable)
            .with_remedy(
                "sign in again with `youtube auth login`; the new sign-in replaces it".to_string(),
            )
    })
}

pub fn save_tokens(vault: &dyn Vault, tokens: &TokenSet) -> Result<(), CliError> {
    let text = serde_json::to_string(tokens)
        .map_err(|_| CliError::Other("a sign-in did not serialize".into()))?;
    vault.write(SIGNIN, &Secret::new(text))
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
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_round_trip_and_a_bad_entry_is_an_error() {
        let v = MemoryVault::default();
        assert!(load_tokens(&v).unwrap().is_none());
        let t: TokenSet = serde_json::from_value(serde_json::json!({
            "access_token": "synthetic-access",
            "token_type": "Bearer",
            "refresh_token": "synthetic-refresh",
            "obtained_at": 1
        }))
        .unwrap();
        save_tokens(&v, &t).unwrap();
        assert_eq!(
            load_tokens(&v).unwrap().unwrap().access_token,
            "synthetic-access"
        );
        v.write(SIGNIN, &Secret::new("{nope")).unwrap();
        let e = load_tokens(&v).unwrap_err();
        assert_eq!(e.exit_code(), 3);
        assert!(!e.to_string().contains("nope"));
    }
}
