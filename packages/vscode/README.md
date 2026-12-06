# astral for VS Code

- Pluto syntax on top of Lua: `$"…{expr}"` strings, `|x| -> x * 2` lambdas, `switch`, `class`, `enum`, `continue`, `??`, `?.`, `!=` and compound assignments.
- astral API completion and type checks through the Lua language server, set up from the SDK `astral-dev editor settings` installs.
- Saving a file in a plugin folder hot reloads the plugin on a device with Developer mode on. Set `astral.device` to the device's address, or `android`.
- After a push, errors the plugin hits on the device show inline at their source lines.
- astral: Run selection on the device (Cmd+Alt+Enter) evaluates the selection, or the current line, inside the running plugin.
- Commands: astral: Push plugin to the device, Run plugin tests, Lint plugin, Set up completion.

The extension is a thin shell over `astral-dev editor`; install `astral-dev` first:

```sh
cargo install --locked --git https://github.com/astral-app/astral astral-tools --bin astral-dev
```

## Development

`bun install`, then `bun run typecheck`, `bun run test` and `bun run package` for a `.vsix`. The VS Code extension workflow publishes to the Marketplace and Open VSX when dispatched with `publish`.
