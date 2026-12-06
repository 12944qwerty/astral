---
name: astral-device
description: Prove an astral change on the iOS vphone or the Android emulator. Use when deploying the tweak or module, pushing a plugin, evaluating Lua on a device, taking screenshots, tapping, or reading device logs.
---

# Proving changes on a device

"It builds" is not "it works": a client or plugin change is done when it is seen working on a device.

## iOS (vphone)

- `cargo astral vphone boot`, then `cargo astral vphone deploy` builds the tweak, installs it and relaunches Discord (about three minutes).
- `cargo astral vphone screenshot` writes `vphone-screenshot.jpg`; delete it afterwards, screenshots never go into the repository.
- `cargo astral vphone shell` opens a shell; `push` and `pull` copy files.

## Android (AVD)

- `cargo astral avd boot`, `cargo astral avd deploy`, `cargo astral avd launch`, `cargo astral avd screenshot`, `cargo astral avd tap <x> <y>`, `cargo astral avd logs`.
- `avd deploy` builds only the AVD's ABI and signs the module in Rust; it packages the committed entry-stub dex, so it needs no JDK and a Rust change deploys in about 20 seconds. After editing the Java stub in `packages/android/module/src/main/java`, rebuild the dex once with `cargo astral android stub` (needs a JDK); lint fails while it is stale.
- Discord drops back to React Native after three unhealthy launches; wait about 20 seconds after a launch before checking.

## Plugins on either device

`cargo astral dev push packages/addons/plugins/<folder>`, `cargo astral dev eval <id> '<lua>'`, `cargo astral dev status`, `cargo astral dev logs -f`. Set `DEVICE=android` to reach the emulator.

## Rules

- Run one device at a time: never the vphone and the emulator together.
- Take a screenshot before every tap and check where it lands; never chain taps blind.
- Send test messages only in a test channel or to a bot, never in a direct message with a person, and mention no one but yourself or a bot.
- Never spend anything: no purchases, Super Reactions or Nitro features that bill.

Test: a screenshot or an eval result shows the change working, and the log shows no new errors.
