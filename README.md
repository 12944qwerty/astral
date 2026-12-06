<div align="center">

<img src="./docs/assets/logo.png" width="120" alt="astral logo" />

<h1>astral</h1>

<b>A native client mod for Discord on iOS and Android.</b>

Lua plugins, themes, icon packs and emoji packs, drawn by Discord's own components.

<br />

[![Stars](https://img.shields.io/github/stars/astral-app/astral?style=for-the-badge&labelColor=0c0c0c&color=7c6cf2)](https://github.com/astral-app/astral/stargazers)
[![Plugins](https://img.shields.io/badge/plugins-Lua%205.4-7c6cf2?style=for-the-badge&labelColor=0c0c0c)](packages/addons/plugins/README.md)
[![Platforms](https://img.shields.io/badge/platforms-iOS%20%7C%20Android-7c6cf2?style=for-the-badge&labelColor=0c0c0c)](#installation)

**[astral.llc](https://astral.llc)** · [Discord](https://discord.astral.llc) · [Plugins](packages/addons/plugins/README.md) · [Plugin API](docs/plugins.md) · [Roadmap](docs/roadmap.md)

</div>

<!-- TODO: add a hero screenshot or demo GIF of astral running here. -->

## Contents

- **For Users:** [What Is astral?](#what-is-astral) · [Features](#features) · [Installation](#installation)
- **For Developers:** [Writing Plugins](#writing-plugins) · [Developing astral](#developing-astral) · [Architecture](#architecture)
- **Project:** [Contributing](#contributing) · [License](#license) · [Acknowledgements](#acknowledgements) · [Star History](#star-history)

## For Users

### What Is astral?

astral mods Discord's Phoenix engine. It rewrites the UI batches Discord's Rust guest sends to the native host, so everything it adds is a real Discord component.

Jailed and jailbroken installs run the same path. The one piece of code it patches is Phoenix's access gate, so accounts outside Discord's test group can open Phoenix too. Plugins are sandboxed Lua, so a plugin cannot crash Discord.

### Features

| Feature              | Description                                                                         |
| -------------------- | ----------------------------------------------------------------------------------- |
| Plugins              | [40+ bundled Lua plugins](packages/addons/plugins/README.md), signed and verified. |
| Native settings      | An astral category in Discord's Settings.                                           |
| Themes and packs     | Themes, Liquid Glass icons and Fluent emoji.                                        |
| Marketplace          | A signed catalog of plugins and themes.                                             |
| Cross-platform       | iOS and Android share one core.                                                     |

### Installation

astral is in beta: every release is versioned `0.MINOR.PATCH` until 1.0. Get the newest one from [Releases](https://github.com/astral-app/astral/releases), the AltStore source `https://astral.llc/app-repo.json` or the APT repo `https://astral.llc/repo/`.

| Platform              | Package                                                    |
| --------------------- | ---------------------------------------------------------- |
| iOS, sideloaded       | Sideload IPA. Installs next to stock Discord.              |
| iOS, jailbroken       | `.deb` package: `iphoneos-arm64` (rootless), `iphoneos-arm64e` (roothide). |
| Android, with Xposed  | astral module, scoped to Discord in Vector.                |
| Android, without root | LSPatch-patched Discord APK.                               |

## For Developers

### Writing Plugins

1. Scaffold a plugin: `astral create <id>`.
2. Write it against the [`astral` API](docs/plugins.md).
3. Turn on Developer mode, then hot reload on every save: `DEVICE=<udid> astral dev watch <plugin folder>`.

Outside this repository, `astral sdk install` adds the API types to lua-language-server.

### Developing astral

Requirements: Rust and [mr-boxington](https://mr-boxington.jdx.dev/). Xcode for iOS (on Linux, `astral prepare-ios` fetches the iOS SDK and toolchain), JDK 21 and the Android SDK for Android. With [blaze](https://github.com/indexable-inc/blaze) installed, `astral lint` type-checks the workspace with it first for sub-second errors (`ASTRAL_BLAZE=0` skips it).

```bash
git submodule update --init
cargo install mbx --locked --version 1.31.0
mbx setup --yes
cargo install cargo-nextest --locked
mbx astral test
mbx astral build-deb
```

`cargo astral` builds the `astral` CLI; run it with no arguments to list every command.

`cargo astral mcp` serves the device tools (status, plugin push and eval, logs, network, open, tap, screenshot, wire capture, any CLI command) to coding agents over MCP stdio, plus headless tools that need no device: a plugin's mocked tests, a stand-in Phoenix run and sheet or toast renders. The repository's `.mcp.json` registers it.

Add the Cargo shim directory printed by `mbx setup` to your shell's `PATH` so plain Cargo and editor builds share the cache. The CLI, commit hook, native package builds and CI use mbx directly. Run `mbx doctor` to inspect setup and `mbx stats` to inspect reuse.

### Architecture

<a href="https://excalidraw.com/#json=i80fBPjWvrkRYb3DnAl7w,NYn7C2i784yPCK2yc9k8Pg">
	<picture>
		<source media="(prefers-color-scheme: dark)" srcset="./docs/assets/architecture-overview-dark.svg" />
		<img src="./docs/assets/architecture-overview-light.svg" alt="astral's architecture: the build pipeline, the four layers on the phone, the catalog, and the developer tooling" />
	</picture>
</a>

1. The platform layer finds Phoenix's host-call entry at runtime and swaps it for astral's own.
2. astral core rewrites each UI batch on its way to the native host, and sends its own.
3. Add-ons reach the core through the sandboxed `astral` Lua API.
4. Plugins and the catalog are signed; astral verifies them against [`keys`](keys).

Click the diagram to open it on Excalidraw.

| Path                                         | Contents                                            |
| -------------------------------------------- | --------------------------------------------------- |
| [`packages/core`](packages/core)             | ViewWire rewriter, Lua host, settings pages.        |
| [`packages/ios`](packages/ios), [`packages/android`](packages/android) | Platform layers.          |
| [`packages/addons`](packages/addons)         | Bundled plugins, themes, icon and emoji packs.      |
| [`packages/catalog`](packages/catalog)       | The default marketplace catalog.                    |
| [`packages/sdk`](packages/sdk)               | Plugin API types for lua-language-server.           |
| [`packages/tools`](packages/tools)           | The `astral` CLI, in Rust.                          |

## Project

### Contributing

1. Run `cargo astral format`, `lint` and `test` before committing.
2. Commit as `type(scope): subject`.
3. Write astral in lowercase.
4. Keep account data, IPAs and decrypted binaries out of the repository.

### License

astral is licensed under the [GNU Affero General Public License v3.0](LICENSE).

### Acknowledgements

The [plugin parity tracker](docs/plugin-parity.md) tracks remaining capabilities.

<div align="center">

<a href="https://github.com/astral-app/astral/graphs/contributors">
	<img src="https://contrib.rocks/image?repo=astral-app/astral" alt="Contributors" />
</a>

</div>

### Star History

<div align="center">

<a href="https://star-history.com/#astral-app/astral&Date">
	<img src="https://api.star-history.com/svg?repos=astral-app/astral&type=Date" alt="Star history chart" width="600" />
</a>

</div>
