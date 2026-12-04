# astral for VS Code

- Pluto syntax on top of Lua: `$"…{expr}"` strings, `|x| -> x * 2` lambdas, `switch`, `class`, `enum`, `continue`, `??`, `?.`, `!=` and compound assignments.
- astral API completion and type checks through the Lua language server, set up from the SDK `astral-dev sdk` installs.
- Saving a file in a plugin folder runs `astral-dev push <folder>`, which hot reloads it on a device with Developer mode on. Set `astral.device` to the device's address, or `android`.
- Commands: astral: Push plugin to the device, Run plugin tests, Lint plugin, Set up completion.

Install `astral-dev` first:

```sh
cargo install --locked --git https://github.com/astral-app/astral astral-tools --bin astral-dev
```

Build the extension with `bunx @vscode/vsce package` in this folder and install the `.vsix` with `code --install-extension`.
