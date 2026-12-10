# Contributing

1. `make verify` must pass: formatting, clippy with warnings denied, the
   offline tests and the smoke run.
2. Test data is invented (`tests/fixtures/README.md`). Never commit a
   capture of a real channel's data, a token, or an upload session's
   address.
3. Change `docs/api.md` with any change to how youtube talks to Google.
4. Keep the `social/v1` documents as the profile defines them; the
   creator portal and the other social CLIs read the same shapes.

Pull requests are reviewed before merge; `main` is protected.
