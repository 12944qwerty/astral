---
name: astral-plugins
description: Write or change an astral plugin (Pluto code in packages/addons/plugins). Use when scaffolding a plugin, adding a feature or setting, gating on a new plugin API, writing its mocked tests, or signing and pushing it to a device.
---

# astral plugins

A plugin is a folder in `packages/addons/plugins/<folder>`: `manifest.toml`, `main.lua` (Pluto 0.13, a superset of Lua 5.5), `i18n/<locale>.toml`, `tests/<folder>-test.lua`, and the generated `main.luac` and `signature`. The API reference is `docs/plugins.md`; the typed surface is `packages/sdk/library/astral.lua`.

## Rules

- Lua only. A missing capability becomes a generic `astral.*` API in core with both platform adapters, never plugin-specific native code.
- Declare every permission the code calls. `cargo astral lint` checks calls against `packages/sdk/permissions.toml` and `res://` icons against `packages/sdk/res-images.txt`.
- A plugin that calls an API newer than its current floor sets `min_api_version` in both `manifest.toml` and its `packages/catalog/index.toml` entry; the test run fails when they differ.
- `snake_case` names, `UPPER_SNAKE` constants, `PascalCase` only for classes and enums. Strings go through `astral.i18n.t`.
- Credit the original authors before adrian in `[[authors]]`.

## Workflow

1. `cargo astral create --name "<Name>" <id>` for a new plugin; add it to the catalog.
2. Edit, then `cargo astral bump <folder>` (patch) or `--minor` for a feature.
3. `cargo astral format`, `cargo astral sign`, `cargo astral test --only lua`, `cargo astral lint --only lua`. Signing rebuilds `main.luac`; the test run rebuilds every `.luac` and fails when one differs from the signed copy.
4. `cargo astral dev push packages/addons/plugins/<folder>` (full path) hot-reloads it on the connected device; `cargo astral dev eval <id> '<lua>'` runs code inside it; `cargo astral dev status` lists every plugin with its errors and recorded conflicts; `cargo astral dev logs -f` follows the log.

## Tests

`tests/<folder>-test.lua` runs against mocks of the `astral` API. Cover each setting and each path the plugin takes on a Discord payload; mock only what the plugin calls.

Test: `cargo astral test --only lua` and `cargo astral lint --only lua` pass, and the plugin behaves on a device (see the `astral-device` skill).
