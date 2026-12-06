# astral

- Run `cargo astral check` before committing: it runs the lint and test steps for the files changed since `origin/main` (`--staged` for the index, or name files). `cargo astral format`, `lint` and `test --only lua|rust|native` run whole parts. There is no pre-commit hook, and CI runs the full suite. The ViewWire rewriter test, `packages/core/tests/wire_harness.rs`, runs with core's Rust tests and nightly under Miri.
- Use mr-boxington (`mbx`) for Rust builds, checks and tests, including cross compilation and release builds. Run `mbx setup --yes` locally so plain Cargo commands use it too.
- Versions are semver below 1.0: features and breaking changes bump the minor, everything else the patch. Bump an addon with `cargo astral bump [--minor] <folder>`; cut a beta with `cargo astral release`, merge it, then push the `v0.X.Y` tag, which builds and publishes it.
- astral is always written lowercase in visible text, docs and commits.
- Commit as `type(scope): subject`, with scope `ios`, `core`, `plugins`, `sdk`, `themes`, `catalog`, `tools` or `docs`.
- Plugins are Lua only; new capabilities go into the `astral` API, never into native plugin code.
- Keep Discord account data, screenshots, IPAs and decrypted binaries out of the repository.
- Everything in `packages/tools` is Rust; new tooling becomes an `astral` subcommand, never a shell script.
- Every install, jailed or jailbroken, runs the same code path; never add anything that needs a jailbreak (code patching, ElleKit, `/var/jb` only features).
- Skills in `.claude/skills` cover plugin authoring (`astral-plugins`), porting (`astral-porting`), device proof (`astral-device`) and releases (`astral-release`); load the one for the task before starting.
