//! `youtube profiles list|add|rename|remove|adopt`: the profiles (one
//! channel each) this install keeps. They take no `--profile`: they manage
//! profiles. The command itself is cli-common's; [`Host`] says where youtube
//! keeps a profile's things.
//!
//! A profile's sign-in and upload ledger are vault entries under its name
//! (`<profile>/signin`, `<profile>/upload/…`), and its channel is in its
//! config settings. The profile that adopted the sign-in kept before
//! profiles existed (`profiles adopt <NAME>`) keeps using that sign-in where
//! it was: the vault entry [`vault::SIGNIN`], the ledger under
//! [`vault::UPLOAD_PREFIX`], and the config's top-level `channel` until its
//! next `auth login`. Nothing is moved, so no Keychain dialog appears.

use pk_cli_auth::refresh_lock::RefreshLock;
use pk_cli_config::profile::command::{Change, ProfileHost, ProfilesCommand};
use pk_cli_config::profile::{ProfileName, Profiles};
use pk_cli_config::ConfigStore;
use pk_cli_core::{CliError, CommonArgs};

use super::BIN;
use crate::config::Config;
use crate::vault::{self, ProfileMove, Vault};

/// What the `profiles` command needs of this CLI.
pub struct Host<'a> {
    pub store: &'a ConfigStore,
    pub vault: &'a dyn Vault,
    pub lock: &'a RefreshLock,
    /// Where a note for the person goes (stderr in the binary).
    pub note: &'a dyn Fn(&str),
}

/// What an install keeps from before profiles.
enum Earlier {
    None,
    SignIn,
    /// No sign-in, but entries that can only be its upload ledger.
    Ledger,
    /// No sign-in, and entries that may be a profile's or the ledger's.
    Unknown,
}

impl Host<'_> {
    fn config(&self) -> Result<Config, CliError> {
        self.store.load()
    }

    /// What is kept from before profiles, by files alone. An entry's file
    /// does not say whose it is, so beside profiles' own entries a ledger
    /// with no sign-in is `Unknown`.
    fn earlier(&self) -> Result<Earlier, CliError> {
        if self.vault.contains(vault::SIGNIN)? {
            return Ok(Earlier::SignIn);
        }
        let profiles = self.config()?.profiles;
        if profiles.legacy_owner().is_some() {
            return Ok(Earlier::None);
        }
        let mut others = self.vault.count()?;
        others -= usize::from(self.vault.contains(vault::CLIENT_SECRET)?).min(others);
        for n in profiles.names() {
            others -= usize::from(self.vault.contains(&format!("{n}/signin"))?).min(others);
        }
        Ok(match others {
            0 => Earlier::None,
            _ if profiles.is_empty() => Earlier::Ledger,
            _ => Earlier::Unknown,
        })
    }

    /// Warn, before `profiles add`, of a sign-in or ledger from before
    /// profiles that no profile has adopted: a new profile has its own
    /// ledger, so it would post again what the earlier one records.
    fn unadopted_note(&self) -> Result<Option<String>, CliError> {
        if self.config()?.profiles.legacy_owner().is_some() {
            return Ok(None);
        }
        let what = match self.earlier()? {
            Earlier::SignIn => "a sign-in and its upload ledger",
            Earlier::Ledger => "an upload ledger",
            // `Unknown`: an entry's file does not say whose it is, so a
            // ledger beside a profile's may be that profile's own, and a
            // note must not read the Keychain to find out.
            Earlier::None | Earlier::Unknown => return Ok(None),
        };
        Ok(Some(format!(
            "note: this install keeps {what} from before profiles, which no profile has adopted. \
             A new profile does not use them, so it would not refuse a video posted before. \
             `{BIN} profiles adopt <NAME>`, with a name not yet used, keeps them"
        )))
    }

    /// Say so when the vault holds files that do not decrypt: a rename or
    /// removal cannot tell whose they are, so it leaves them.
    fn unreadable(&self, m: ProfileMove) {
        if m.unreadable > 0 {
            (self.note)(&format!(
                "note: the vault holds {} file(s) that do not decrypt, left as they are; they \
                 may belong to any profile. They are in {}, to delete there by hand",
                m.unreadable,
                self.vault.place()
            ));
        }
    }
}

impl ProfileHost for Host<'_> {
    fn bin(&self) -> &str {
        BIN
    }

    fn load(&self) -> Result<Profiles, CliError> {
        Ok(self.config()?.profiles)
    }

    fn save(&self, profiles: &Profiles) -> Result<(), CliError> {
        self.update(&mut |now| {
            *now = profiles.clone();
            Ok(())
        })
    }

    /// The profiles are in the config file every other command writes, so a
    /// change to them is its locked one, which keeps 0.1's file first.
    fn update(&self, change: Change<'_>) -> Result<(), CliError> {
        crate::config::update(self.store, |cfg| change(&mut cfg.profiles))
    }

    fn rename_data(&self, from: &ProfileName, to: &ProfileName) -> Result<(), CliError> {
        // youtube keeps no browser profile: its sign-in opens the person's
        // own browser. The adopted sign-in has no entries under its name and
        // stays where it is (its settings, which point at it, move with the
        // name), so nothing in the vault is touched and its key is not read.
        if self.config()?.profiles.legacy_credential(from).is_some() {
            return Ok(());
        }
        // `hold`, not `forget`: `forget` runs its closure twice when a renewal
        // holds the lock, and the second move would meet the tokens that
        // renewal stored. This waits for it, then moves them once.
        let moved = self
            .lock
            .hold(|| self.vault.rename_profile(from.as_str(), to.as_str()))?;
        self.unreadable(moved);
        Ok(())
    }

    fn remove_data(&self, name: &ProfileName, legacy: Option<&str>) -> Result<(), CliError> {
        let removed = self
            .lock
            .forget(|| self.vault.remove_profile(name.as_str()))?;
        self.unreadable(removed);
        if let Some(entry) = legacy {
            // The adopted sign-in, its ledger and the channel recorded for it
            // before profiles.
            self.lock.forget(|| self.vault.delete(entry))?;
            for n in self.vault.names()? {
                if n.starts_with(vault::UPLOAD_PREFIX) {
                    self.vault.delete(&n)?;
                }
            }
            crate::config::update_dropping_copy(self.store, |cfg| {
                cfg.channel = None;
                Ok((true, ()))
            })?;
        }
        Ok(())
    }

    /// The sign-in kept before profiles: the vault entry [`vault::SIGNIN`],
    /// or where it was when only its upload ledger is left (a logout before
    /// the upgrade), so adopting keeps the ledger. The sign-in is found by its
    /// file, reading no vault key, so nothing asks; so is a ledger while there
    /// are no profiles. Only a ledger beside other profiles' entries takes a
    /// read of the entries' names, which can ask once.
    fn legacy_credential(&self) -> Result<Option<String>, CliError> {
        let found = match self.earlier()? {
            Earlier::None => false,
            Earlier::SignIn | Earlier::Ledger => true,
            Earlier::Unknown => self
                .vault
                .names()?
                .iter()
                .any(|n| n.starts_with(vault::UPLOAD_PREFIX)),
        };
        Ok(found.then(|| vault::SIGNIN.to_string()))
    }
}

/// Refuse a new profile name that would share a vault prefix with what is
/// kept outside any profile (`client/secret`, the earlier `upload/` ledger).
pub fn check_names(cmd: &ProfilesCommand) -> Result<(), CliError> {
    let new = match cmd {
        ProfilesCommand::Add { name } | ProfilesCommand::Adopt { name } => name,
        ProfilesCommand::Rename { to, .. } => to,
        ProfilesCommand::List | ProfilesCommand::Remove { .. } => return Ok(()),
    };
    if vault::RESERVED_PROFILES.contains(&new.as_str()) {
        return Err(CliError::Usage(format!(
            "`{new}` is kept for youtube's own vault entries; choose another profile name"
        )));
    }
    Ok(())
}

/// Run a `profiles` command.
pub fn run(cmd: &ProfilesCommand, host: &Host<'_>, common: &CommonArgs) -> Result<(), CliError> {
    check_names(cmd)?;
    // Looked for first, while any entries are still known to be the earlier
    // ones; said once the profile is there.
    let note = match cmd {
        ProfilesCommand::Add { .. } => host.unadopted_note()?,
        _ => None,
    };
    pk_cli_config::profile::command::run(cmd, host, common)?;
    if let Some(note) = note {
        (host.note)(&note);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vault::MemoryVault;
    use pk_cli_secrets::Secret;

    fn name(s: &str) -> ProfileName {
        ProfileName::parse(s).unwrap()
    }

    struct Fixture {
        _dir: tempfile::TempDir,
        store: ConfigStore,
        vault: MemoryVault,
        lock: RefreshLock,
    }

    fn fixture() -> Fixture {
        let dir = tempfile::tempdir().unwrap();
        let store = ConfigStore::new(BIN)
            .with_override(Some(dir.path().join("config.json")))
            .with_lock_dir(dir.path());
        let lock = RefreshLock::at(dir.path().join("refresh.lock"));
        Fixture {
            _dir: dir,
            store,
            vault: MemoryVault::default(),
            lock,
        }
    }

    fn host(f: &Fixture) -> Host<'_> {
        Host {
            store: &f.store,
            vault: &f.vault,
            lock: &f.lock,
            note: &|_| {},
        }
    }

    fn put(v: &MemoryVault, n: &str) {
        v.write(n, &Secret::new(format!("value of {n}"))).unwrap();
    }

    fn has(v: &MemoryVault, n: &str) -> bool {
        v.contains(n).unwrap()
    }

    #[test]
    fn the_earlier_sign_in_is_found_by_its_entry_without_the_key() {
        let f = fixture();
        assert_eq!(host(&f).legacy_credential().unwrap(), None);
        put(&f.vault, vault::CLIENT_SECRET);
        assert_eq!(host(&f).legacy_credential().unwrap(), None);
        put(&f.vault, vault::SIGNIN);
        assert_eq!(
            host(&f).legacy_credential().unwrap().as_deref(),
            Some("signin")
        );
    }

    #[test]
    fn rename_moves_the_profiles_entries_and_nothing_else() {
        let f = fixture();
        for n in [
            "home/signin",
            "home/upload/aa",
            "work/signin",
            vault::SIGNIN,
            "upload/bb",
            vault::CLIENT_SECRET,
        ] {
            put(&f.vault, n);
        }
        host(&f).rename_data(&name("home"), &name("own")).unwrap();
        assert!(has(&f.vault, "own/signin") && has(&f.vault, "own/upload/aa"));
        assert!(!has(&f.vault, "home/signin") && !has(&f.vault, "home/upload/aa"));
        for n in [
            "work/signin",
            vault::SIGNIN,
            "upload/bb",
            vault::CLIENT_SECRET,
        ] {
            assert!(has(&f.vault, n), "{n}");
        }
    }

    #[test]
    fn remove_takes_the_profiles_entries_and_for_the_adopted_one_the_earlier() {
        let f = fixture();
        for n in [
            "home/signin",
            "home/upload/aa",
            "work/signin",
            vault::SIGNIN,
            "upload/bb",
            vault::CLIENT_SECRET,
        ] {
            put(&f.vault, n);
        }
        let cfg = Config {
            channel: Some(crate::config::Channel::default()),
            ..Config::default()
        };
        f.store.save(&cfg).unwrap();
        let copy = f.store.path().unwrap().with_extension("json.pre-profiles");
        std::fs::write(&copy, "{}").unwrap();
        host(&f).remove_data(&name("home"), None).unwrap();
        assert!(copy.exists());
        assert!(!has(&f.vault, "home/signin") && !has(&f.vault, "home/upload/aa"));
        assert!(has(&f.vault, vault::SIGNIN) && has(&f.vault, "upload/bb"));
        assert!(f.store.load::<Config>().unwrap().channel.is_some());

        host(&f)
            .remove_data(&name("old"), Some(vault::SIGNIN))
            .unwrap();
        assert!(!has(&f.vault, vault::SIGNIN) && !has(&f.vault, "upload/bb"));
        assert!(f.store.load::<Config>().unwrap().channel.is_none());
        // So does the copy of the earlier config, which names its channel.
        assert!(!copy.exists());
        // Another profile's sign-in and the shared client stay.
        assert!(has(&f.vault, "work/signin") && has(&f.vault, vault::CLIENT_SECRET));
    }

    /// A vault that fails once: on the delete of one entry, or on the
    /// first profile rename.
    struct Flaky {
        inner: MemoryVault,
        fail_delete: std::sync::Mutex<Option<String>>,
        fail_rename: std::sync::atomic::AtomicBool,
    }

    impl Flaky {
        fn new() -> Self {
            Flaky {
                inner: MemoryVault::default(),
                fail_delete: std::sync::Mutex::new(None),
                fail_rename: std::sync::atomic::AtomicBool::new(false),
            }
        }
    }

    fn injected() -> CliError {
        CliError::Other("injected failure".into())
    }

    impl Vault for Flaky {
        fn read(&self, name: &str) -> Result<Option<Secret>, CliError> {
            self.inner.read(name)
        }
        fn write(&self, name: &str, value: &Secret) -> Result<(), CliError> {
            self.inner.write(name, value)
        }
        fn delete(&self, name: &str) -> Result<bool, CliError> {
            let mut fail = self.fail_delete.lock().unwrap();
            if fail.as_deref() == Some(name) {
                *fail = None;
                return Err(injected());
            }
            self.inner.delete(name)
        }
        fn names(&self) -> Result<Vec<String>, CliError> {
            self.inner.names()
        }
        fn contains(&self, name: &str) -> Result<bool, CliError> {
            self.inner.contains(name)
        }
        fn count(&self) -> Result<usize, CliError> {
            self.inner.count()
        }
        fn clear_if_empty(&self) -> Result<bool, CliError> {
            self.inner.clear_if_empty()
        }
        fn place(&self) -> String {
            self.inner.place()
        }
        fn rename_profile(&self, from: &str, to: &str) -> Result<ProfileMove, CliError> {
            if self
                .fail_rename
                .swap(false, std::sync::atomic::Ordering::SeqCst)
            {
                return Err(injected());
            }
            self.inner.rename_profile(from, to)
        }
        fn remove_profile(&self, name: &str) -> Result<ProfileMove, CliError> {
            self.inner.remove_profile(name)
        }
    }

    fn quiet() -> CommonArgs {
        CommonArgs {
            quiet: true,
            ..CommonArgs::default()
        }
    }

    #[test]
    fn a_remove_that_fails_partway_is_finished_by_running_it_again() {
        let f = fixture();
        let flaky = Flaky::new();
        for n in [vault::SIGNIN, "upload/aa", "upload/bb", "home/signin"] {
            flaky.write(n, &Secret::new("v")).unwrap();
        }
        let mut cfg = Config {
            channel: Some(crate::config::Channel::default()),
            ..Config::default()
        };
        cfg.profiles
            .adopt_legacy(name("work"), vault::SIGNIN)
            .unwrap();
        cfg.profiles.add(name("home"));
        f.store.save(&cfg).unwrap();
        let h = Host {
            store: &f.store,
            vault: &flaky,
            lock: &f.lock,
            note: &|_| {},
        };
        let remove = ProfilesCommand::Remove {
            name: "work".into(),
            force: true,
        };
        // Fails after the sign-in went, before the ledger did.
        *flaky.fail_delete.lock().unwrap() = Some("upload/bb".into());
        assert!(run(&remove, &h, &quiet()).is_err());
        assert!(!flaky.contains(vault::SIGNIN).unwrap());
        assert!(f
            .store
            .load::<Config>()
            .unwrap()
            .profiles
            .contains(&name("work")));
        // The same command again finishes it: what is gone already counts.
        run(&remove, &h, &quiet()).unwrap();
        assert_eq!(flaky.names().unwrap(), ["home/signin"]);
        let cfg: Config = f.store.load().unwrap();
        assert!(!cfg.profiles.contains(&name("work")) && cfg.channel.is_none());
    }

    #[test]
    fn a_rename_that_fails_leaves_the_old_name_and_runs_again() {
        let f = fixture();
        let flaky = Flaky::new();
        for n in ["home/signin", "home/upload/aa"] {
            flaky.write(n, &Secret::new("v")).unwrap();
        }
        let mut cfg = Config::default();
        cfg.profiles.add(name("home"));
        cfg.profiles.add(name("work"));
        f.store.save(&cfg).unwrap();
        let h = Host {
            store: &f.store,
            vault: &flaky,
            lock: &f.lock,
            note: &|_| {},
        };
        // A taken target is refused before anything moves.
        let taken = ProfilesCommand::Rename {
            from: "home".into(),
            to: "work".into(),
        };
        assert_eq!(run(&taken, &h, &quiet()).unwrap_err().exit_code(), 2);
        assert!(flaky.contains("home/signin").unwrap());
        let rename = ProfilesCommand::Rename {
            from: "home".into(),
            to: "own".into(),
        };
        flaky
            .fail_rename
            .store(true, std::sync::atomic::Ordering::SeqCst);
        assert!(run(&rename, &h, &quiet()).is_err());
        let cfg: Config = f.store.load().unwrap();
        assert!(cfg.profiles.contains(&name("home")) && !cfg.profiles.contains(&name("own")));
        run(&rename, &h, &quiet()).unwrap();
        assert_eq!(flaky.names().unwrap(), ["own/signin", "own/upload/aa"]);
        let cfg: Config = f.store.load().unwrap();
        assert!(cfg.profiles.contains(&name("own")) && !cfg.profiles.contains(&name("home")));
    }

    #[test]
    fn a_rename_waits_for_a_renewal_and_moves_what_it_stored() {
        let f = fixture();
        for n in ["home/signin", "home/upload/aa"] {
            put(&f.vault, n);
        }
        let held = std::sync::Barrier::new(2);
        std::thread::scope(|scope| {
            scope.spawn(|| {
                f.lock
                    .hold(|| {
                        held.wait();
                        std::thread::sleep(std::time::Duration::from_millis(300));
                        f.vault.write("home/signin", &Secret::new("renewed"))
                    })
                    .unwrap();
            });
            held.wait();
            let h = Host {
                store: &f.store,
                vault: &f.vault,
                lock: &f.lock,
                note: &|_| {},
            };
            h.rename_data(&name("home"), &name("own")).unwrap();
        });
        assert_eq!(f.vault.names().unwrap(), ["own/signin", "own/upload/aa"]);
        let moved = f.vault.read("own/signin").unwrap().unwrap();
        assert_eq!(moved.expose(), "renewed");
    }

    /// The notes `profiles add home` prints over `entries`.
    fn notes_on_add(entries: &[&str], adopted: bool) -> Vec<String> {
        let f = fixture();
        for n in entries {
            put(&f.vault, n);
        }
        if adopted {
            crate::config::update(&f.store, |c| {
                c.profiles.adopt_legacy(name("work"), vault::SIGNIN)
            })
            .unwrap();
        }
        let notes = std::cell::RefCell::new(Vec::new());
        let note = |m: &str| notes.borrow_mut().push(m.to_string());
        let h = Host {
            note: &note,
            ..host(&f)
        };
        let add = ProfilesCommand::Add {
            name: "home".into(),
        };
        run(&add, &h, &quiet()).unwrap();
        notes.into_inner()
    }

    #[test]
    fn add_says_so_when_nothing_has_adopted_the_earlier_sign_in_or_ledger() {
        let client = vault::CLIENT_SECRET;
        for (entries, what) in [
            (&[client, vault::SIGNIN, "upload/aa"][..], "a sign-in"),
            (&[client, "upload/aa"][..], "an upload ledger"),
        ] {
            let notes = notes_on_add(entries, false);
            assert_eq!(notes.len(), 1, "{what}");
            assert!(notes[0].contains(what) && notes[0].contains("youtube profiles adopt"));
        }
        assert!(notes_on_add(&[client], false).is_empty());
        assert!(notes_on_add(&[client, vault::SIGNIN, "upload/aa"], true).is_empty());
    }

    #[test]
    fn a_ledger_left_by_a_logout_before_profiles_can_be_adopted() {
        let f = fixture();
        put(&f.vault, "upload/aa");
        let h = host(&f);
        assert_eq!(h.legacy_credential().unwrap().as_deref(), Some("signin"));
        // Beside another profile's entries too.
        crate::config::update(&f.store, |c| Ok(c.profiles.add(name("home")))).unwrap();
        put(&f.vault, "home/signin");
        assert_eq!(h.legacy_credential().unwrap().as_deref(), Some("signin"));
        f.vault.delete("upload/aa").unwrap();
        put(&f.vault, "home/upload/aa");
        assert_eq!(h.legacy_credential().unwrap(), None);
    }

    #[test]
    fn names_that_share_a_vault_prefix_are_refused() {
        for cmd in [
            ProfilesCommand::Add {
                name: "client".into(),
            },
            ProfilesCommand::Adopt {
                name: "upload".into(),
            },
            ProfilesCommand::Rename {
                from: "work".into(),
                to: "client".into(),
            },
        ] {
            assert_eq!(check_names(&cmd).unwrap_err().exit_code(), 2);
        }
        assert!(check_names(&ProfilesCommand::Add {
            name: "work".into()
        })
        .is_ok());
    }
}
