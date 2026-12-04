---
name: astral-porting
description: Port an Unbound, Vencord or Equicord plugin to astral. Use when asked to port a plugin, compare a port with the original, or close a parity gap listed in docs/plugin-parity.md.
---

# Porting to astral

Load the `astral-plugins` skill for the mechanics. A port is done when it does what the original does, with the same UI, on both platforms.

## Before writing code

- Read the original's source and list what it does: every setting, every screen it touches, every request it makes.
- Compare that list with astral's existing plugins and with what Discord already does natively. Drop features Discord ships and fold features another plugin already covers; say which.
- Check each needed capability against `docs/plugins.md`. A missing one becomes a generic `astral.*` primitive in core, with the iOS and Android adapters and a core test, in its own change before the plugin.

## While porting

- Match the original's UI one to one: Discord's own design-module components, the same labels, the same order of settings.
- Credit the original authors first in `[[authors]]`, with their Discord IDs (the Vencord and Equicord `Devs` constants list them), then adrian.
- Carry the original's translations into `i18n/` where it has them.

## After

- Add the plugin to `packages/catalog/index.toml` and `docs/plugin-parity.md`.
- Screenshot every screen the port changes on a device for sign-off.
- Before the device, preview a sheet or toast headlessly: save its spec table as JSON and run `cargo astral render sheet spec.json --output preview.png` (or `toast`); attach the PNG to the PR. It draws core's own Phoenix node tree, so layout and colours match; images load from https PNGs unless `--offline`.

Test: every item on the original's feature list is either working on the device or named as dropped, with the reason.
