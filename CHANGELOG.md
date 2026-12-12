# Changelog

## 0.2.0

**Breaking: every command that touches a channel or its sign-in now needs
`--profile <NAME>`.** Callers must pass it: `auth login`, `auth status`,
`auth logout`, `auth key`, `channel` (and `channel show`/`set`), `accounts
list`, `posts create|list|get|uploads|forget`, `comments
list|unanswered|reply`, `categories` and `api`. There is no default
profile, no environment variable or config value picks one, and a lone
profile is not picked. Without it the command exits 2 before any Keychain
read or request, naming the profiles that exist.

These need no profile: `--help`, `--version`, `info`, `profiles …`,
`quota`, `config path|show|set|unset`, `auth set-client`, `self-update`
and `completions`. The OAuth client and the defaults for new posts are
shared by every profile.

- **Adopting the existing sign-in.** An install that was signed in before
  this release keeps that sign-in where it is. Name it once, then pass the
  name:

  ```sh
  youtube profiles adopt work
  youtube --profile work auth status
  ```

  `adopt` finds the sign-in by its vault file without reading the Keychain,
  so it raises no dialog, and nothing is moved: the sign-in, its upload
  ledger and its recorded channel stay as they were.
- New: `profiles list|add|rename|remove|adopt` (`profile-list/v1`,
  `profile-change/v1`), from cli-common. A profile added since keeps its
  sign-in and upload ledger in the vault under its name, and its channel in
  its config settings; `rename` moves them, `remove` (asks; `--force`)
  deletes them from this machine without revoking the grant at Google. The
  names `client` and `upload` are refused.
- Each profile has its own upload ledger, so a file posted to one channel
  is not refused on another.
- `auth status`, `auth login` and `auth logout` add `profile` to their
  documents. Sign-in remedies name `youtube --profile <NAME> auth login`.
- cli-common v0.46.0 to v0.49.0.
