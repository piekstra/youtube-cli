//! Command implementations. `main` builds a [`Ctx`] and dispatches; the
//! tests build one over an in-memory vault and a local stand-in for Google.

pub mod api;
pub mod auth;
pub mod channel;
pub mod comments;
pub mod config;
pub mod posts;
pub mod profiles;
pub mod quota;

use std::sync::Arc;
use std::time::Duration;

use pk_cli_auth::profile::Slot;
use pk_cli_auth::refresh_lock::RefreshLock;
use pk_cli_config::profile::{ProfileArg, ProfileName, Profiles};
use pk_cli_config::ConfigStore;
use pk_cli_core::transport::Transport;
use pk_cli_core::{CliError, CommonArgs, Reason};
use pk_cli_http::BlockingTransport;

use crate::config::{Channel, Config};
use crate::session::{Client, Session};
use crate::vault::{self, Vault};

pub const BIN: &str = crate::session::BIN;
pub const REPO: &str = "piekstra/youtube-cli";

/// Names the Keychain service a run uses instead of `piekstra.youtube`. For
/// the test suite and for dogfooding error paths: a service that holds
/// nothing reads as signed out without a Keychain prompt. The vault's
/// entries move with it, to `vault.<service>/` beside the config file.
pub const KEYCHAIN_SERVICE_ENV: &str = "YOUTUBE_KEYCHAIN_SERVICE";

/// Opens a sign-in address; whether something was launched.
pub type Opener = Box<dyn Fn(&str) -> bool>;

/// The profile a command acts on (`--profile`), and where what it keeps is
/// in the vault.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Account {
    pub name: ProfileName,
    /// The vault entry holding its sign-in.
    pub signin: String,
    /// The prefix of its upload ledger's vault entries.
    pub uploads: String,
}

impl Account {
    /// Where `name` keeps its sign-in and ledger. youtube kept its earlier
    /// sign-in in the vault, not in a Keychain item of its own, so the slot
    /// of the profile that adopted it names a vault entry ([`vault::SIGNIN`],
    /// with the earlier ledger beside it); every other profile's entries are
    /// `<name>/signin` and `<name>/upload/…`.
    pub fn of(profiles: &Profiles, name: ProfileName) -> Self {
        match Slot::of(profiles, &name, "signin") {
            Slot::Keychain(entry) => Account {
                signin: entry,
                uploads: vault::UPLOAD_PREFIX.to_string(),
                name,
            },
            Slot::Vault(entry) => Account {
                signin: entry,
                uploads: format!("{name}/{}", vault::UPLOAD_PREFIX),
                name,
            },
        }
    }

    /// The sign-in command for this profile, for remedies.
    pub fn login(&self) -> String {
        format!("{BIN} --profile {} auth login", self.name)
    }
}

pub struct Ctx {
    pub common: CommonArgs,
    /// The profile the command acts on, once [`Ctx::require`] found it;
    /// `None` for the commands that touch no account.
    pub account: Option<Account>,
    pub store: ConfigStore,
    pub vault: Arc<dyn Vault>,
    /// The real vault, for `auth key`; `None` in memory.
    pub shared: Option<Arc<pk_cli_auth::vault::Vault>>,
    pub lock: RefreshLock,
    pub open: Opener,
    /// How a wait between tries is spent; the tests pass one that returns.
    pub sleep: fn(Duration),
    /// The size of an upload's pieces (a multiple of 256 KiB).
    pub piece: u64,
}

impl Ctx {
    pub fn for_binary(
        common: CommonArgs,
        config: Option<std::path::PathBuf>,
    ) -> Result<Self, CliError> {
        let store = ConfigStore::new(BIN).with_override(config);
        let test = test_service();
        let (vault, lock) = match &test {
            Some(service) => {
                let path = store.path()?;
                let dir = path
                    .parent()
                    .unwrap_or(std::path::Path::new("."))
                    .to_path_buf();
                (
                    pk_cli_auth::vault::Vault::new(
                        pk_cli_secrets::CredentialStore::new(service.clone()),
                        dir.join(format!("vault.{service}")),
                    ),
                    RefreshLock::at(dir.join("refresh.lock")),
                )
            }
            None => (
                pk_cli_auth::vault::Vault::for_binary(BIN)?,
                RefreshLock::for_binary(BIN)?,
            ),
        };
        let vault = Arc::new(vault);
        Ok(Ctx {
            common,
            account: None,
            store,
            vault: vault.clone(),
            shared: Some(vault),
            lock,
            open: if test.is_some() {
                Box::new(|_: &str| false)
            } else {
                Box::new(pk_cli_auth::oauth::open_browser)
            },
            sleep: std::thread::sleep,
            piece: crate::upload::PIECE,
        })
    }

    pub fn json(&self) -> bool {
        self.common.json
    }

    /// The profile `--profile` names, which must be configured: the first
    /// thing every account command does, before the Keychain or the
    /// network. Without `--profile` it is exit 2 listing the profiles.
    pub fn require(&mut self, arg: &ProfileArg) -> Result<&Account, CliError> {
        let cfg = self.config()?;
        let name = arg.require(&cfg.profiles, BIN)?;
        Ok(self.account.insert(Account::of(&cfg.profiles, name)))
    }

    /// The profile this command acts on.
    pub fn account(&self) -> Result<&Account, CliError> {
        self.account.as_ref().ok_or_else(|| {
            CliError::Other("internal: an account command ran without its profile".into())
        })
    }

    pub fn config(&self) -> Result<Config, CliError> {
        let cfg: Config = self.store.load()?;
        cfg.warn_ignored();
        Ok(cfg)
    }

    pub fn update_config(&self, change: impl FnOnce(&mut Config)) -> Result<(), CliError> {
        let mut cfg = self.config()?;
        change(&mut cfg);
        crate::config::save(&self.store, &cfg)
    }

    pub fn note(&self, msg: impl AsRef<str>) {
        if !self.common.quiet {
            eprintln!("{}", msg.as_ref());
        }
    }

    /// The configured client id, or the error that says how to set one,
    /// before anything is read from the Keychain.
    pub fn client_id(&self, cfg: &Config) -> Result<String, CliError> {
        cfg.client_id.clone().ok_or_else(|| {
            CliError::Usage("no OAuth client is configured".into()).with_remedy(format!(
                "create a Desktop OAuth client in your Google Cloud project (README, Owner \
                 steps), then `{BIN} auth set-client --json-stdin < client_secret.json`"
            ))
        })
    }

    /// The OAuth client, its secret read from the vault.
    pub fn client(&self, cfg: &Config) -> Result<Client, CliError> {
        let id = self.client_id(cfg)?;
        let secret = self.vault.read(vault::CLIENT_SECRET)?.ok_or_else(|| {
            CliError::Usage("the OAuth client's secret is not stored".into()).with_remedy(format!(
                "`{BIN} auth set-client --json-stdin < client_secret.json`, or `{BIN} auth \
                 set-client --stdin` with the secret on standard input"
            ))
        })?;
        Ok(Client {
            id,
            secret,
            token_url: cfg.token_url().to_string(),
        })
    }

    /// The profile's signed-in channel, from the config: no Keychain read,
    /// so a signed-out run stops here.
    pub fn channel(&self) -> Result<Channel, CliError> {
        let account = self.account()?;
        self.config()?.channel_of(&account.name)?.ok_or_else(|| {
            CliError::Auth(format!("profile `{}` is not signed in", account.name))
                .because(Reason::NoCredential)
                .with_remedy(format!("`{}`", account.login()))
        })
    }

    /// Record (or forget) the profile's channel in the config.
    pub fn set_channel(&self, channel: Option<Channel>) -> Result<(), CliError> {
        let account = self.account()?;
        let mut cfg = self.config()?;
        cfg.set_channel_of(&account.name, channel)?;
        crate::config::save(&self.store, &cfg)
    }

    /// A session over `t`, the profile's tokens read from the vault.
    pub fn session<'a, T: Transport>(&'a self, t: &'a T) -> Result<Session<'a, T>, CliError> {
        let account = self.account()?;
        let cfg = self.config()?;
        let client = self.client(&cfg)?;
        let tokens =
            vault::load_tokens(self.vault.as_ref(), &account.signin)?.ok_or_else(|| {
                CliError::Auth(format!(
                    "the sign-in of profile `{}` is not stored",
                    account.name
                ))
                .because(Reason::NoCredential)
                .with_remedy(format!("`{}`", account.login()))
            })?;
        let mut s = Session::new(
            t,
            self.vault.as_ref(),
            &self.lock,
            client,
            cfg.api_base().to_string(),
            cfg.upload_base().to_string(),
            account.signin.clone(),
            tokens,
        );
        s.sleep = self.sleep;
        Ok(s)
    }
}

fn test_service() -> Option<String> {
    std::env::var(KEYCHAIN_SERVICE_ENV)
        .ok()
        .filter(|s| !s.trim().is_empty())
}

pub fn transport() -> Result<BlockingTransport, CliError> {
    BlockingTransport::new()
}

pub fn to_json<T: serde::Serialize>(dto: &T) -> Result<serde_json::Value, CliError> {
    serde_json::to_value(dto).map_err(|e| CliError::Other(format!("serializing the output: {e}")))
}

/// A YouTube id as the command line takes it: letters, digits, `-`, `_` and
/// `.` (a reply's id is `<thread>.<reply>`), so it goes into a query as it
/// is and cannot reach another path.
pub fn check_id(what: &str, id: &str) -> Result<(), CliError> {
    let ok = !id.is_empty()
        && id.len() <= 128
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'));
    if ok {
        Ok(())
    } else {
        Err(CliError::Usage(format!(
            "`{id}` is not a YouTube {what} id"
        )))
    }
}

/// Exit with `e`'s code after a document was already printed, so stdout
/// holds exactly one JSON document.
pub fn exit_after_document(e: &CliError) -> ! {
    eprintln!("error: {e}");
    std::process::exit(e.exit_code())
}

/// Bytes as people read them (`23.4 MB`).
pub fn size(bytes: u64) -> String {
    const MB: f64 = 1_000_000.0;
    if bytes as f64 >= MB {
        format!("{:.1} MB", bytes as f64 / MB)
    } else {
        format!("{:.0} KB", (bytes as f64 / 1000.0).max(1.0))
    }
}
