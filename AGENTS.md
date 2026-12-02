# astral

- Run the checks a change needs before committing (`cargo astral format`, `lint`, `test --only lua|rust|native`); there is no pre-commit hook, and CI runs the full suite. The native tests build the ViewWire host test under ASan and UBSan.
- Use mr-boxington (`mbx`) for Rust builds, checks and tests, including cross compilation and release builds. Run `mbx setup --yes` locally so plain Cargo commands use it too.
- astral is always written lowercase in visible text, docs and commits.
- Commit as `type(scope): subject`, with scope `ios`, `core`, `plugins`, `sdk`, `themes`, `catalog`, `tools` or `docs`.
- Plugins are Lua only; new capabilities go into the `astral` API, never into native plugin code.
- Keep Discord account data, screenshots, IPAs and decrypted binaries out of the repository.
- Everything in `packages/tools` is Rust; new tooling becomes an `astral` subcommand, never a shell script.
- Every install, jailed or jailbroken, runs the same code path; never add anything that needs a jailbreak (code patching, ElleKit, `/var/jb` only features).
