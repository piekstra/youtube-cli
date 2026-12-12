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
  ledger and its recorded channel stay as they were. Adopt it before adding
  profiles: a profile added instead has a ledger of its own, so it would not
  refuse a video posted before. `profiles add` says so while an
  earlier sign-in is unadopted. If only an upload ledger is left, it says so
  only before the first profile is added, so adopt first. A ledger left by an `auth
  logout` before the upgrade can be adopted too.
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
- Commands that change the config at the same time no longer undo each
  other: every change is a locked read-modify-write of the file as it is
  then (`ConfigStore::update`). The lock is an empty `.lock` file in
  `~/.config/youtube/`. A command that waits 10 seconds for it exits 5,
  with the config unchanged; run it again. A copy of youtube older than 0.2.0
  takes no lock, so do not keep one running beside this one.
- `auth login` and `auth logout` exit 1 and leave the config as it is when
  their profile was removed or renamed while they ran. `auth login` does so
  too when the OAuth client was changed meanwhile. A refused `auth login`
  puts back the sign-in it had replaced, so a profile never acts as one
  channel while its record names another.
- `posts create` stops, with nothing sent, when its profile was renamed,
  removed or signed out before the upload is recorded. A rename while the
  file is going up takes the record along.
- `posts forget` removes a ledger entry that does not read; its document
  then has no `title`. Such an entry's error has the reason
  `ledger_entry_unreadable`.
- `auth logout --forget` removes the shared OAuth client only when no other
  sign-in is stored, and says why it is kept
  (`client_kept` in its document). It used to remove it
  always, which would leave every other profile unable to renew. Once the
  vault is empty it also removes the vault's Keychain key
  (`vault_key_removed` in its document). The upload ledger stays, and keeps
  the key: delete it with `profiles remove`.
- A note about vault files that do not decrypt names their directory.
- Commands named in messages, remedies and help carry `--profile`.
- cli-common v0.46.0 to v0.51.0.

### Rolling back to 0.1.x

The first change to a config that 0.1.x wrote copies that file, as it was,
to `config.json.pre-profiles` beside it. After going back to 0.1.x and
upgrading again, the first change replaces the copy, so it always holds what
0.1.x wrote last. `adopt` changes nothing 0.1.x reads, so until the adopted
profile's first `auth login`, `auth logout` or `profiles remove`, which
moves the channel from the config's top level into the profile or removes
it, 0.1.x still works as before. `auth logout --forget` of that profile, or
one that removes the OAuth client, and `profiles remove` of that profile
delete the copy, since it names the channel and the OAuth client id; after
any of these, going back means signing in again. `--forget` of another
profile that leaves the client leaves the copy. Otherwise, to go back,
install 0.1.x and restore that copy over `config.json`. Without the copy,
0.1.x finds the sign-in but no channel, and asks for `auth login` again.
0.1.x does not know `profiles`: its next write to the config drops them, and
the sign-ins of profiles added since stay in the vault, unreachable from
0.1.x.
