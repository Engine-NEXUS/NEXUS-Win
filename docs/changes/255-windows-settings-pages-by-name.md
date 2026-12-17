# 255 — Windows Settings pages by name (plan 251, A2) (2026-12-17)

Plan: `docs/features/251-app-and-website-knowledge-plan.md`.

## Why

The A0 probe (change 253) found that "open bluetooth settings", "open display settings" and "open wifi settings" were parsed as **open an app called "bluetooth settings"**. Windows has a direct link for every Settings page (`ms-settings:bluetooth`, …).

## What changed

- New `src-tauri/src/windows_settings/mod.rs`: a table of 66 Settings pages plus the home page. Each page has its `ms-settings:` link, the name NEXUS says, and the spoken names that open it. A pure matcher, `page_for(target)`, finds the page.
- `command_executor::resolve_and_open_app` asks the table first, on Windows only. Every open path gets it: voice "open X", Ghost's open, planner `open` lines and act-while-speaking.
  - On a match it opens the link and says "Opening Bluetooth settings, sir."
  - If the link fails to open, it says so.

## Matching rules

- A phrase matches only when it says "settings" (or "options", "page", "panel"):
  - "camera settings" opens the page; "camera" still opens the Camera app;
  - "settings for bluetooth" also works.
- A short list of names that are only ever Settings pages matches without the word: "windows update", "airplane mode", "night light", "lock screen", "date and time", and a few more.
- Bare "settings" stays NEXUS's own Command Hub; that parse rule runs first and is unchanged.
- "windows settings", "pc settings" and "system settings" open the Settings home page.
- Aliases that could steal another app's request were left out: "zoom" (the Zoom app) and "voice" (NEXUS's own voice settings).
- An unknown page ("spotify settings") is not guessed; it goes to the normal open-app path.

## Where the links come from

- The table was written for NEXUS from the Settings app; no third-party data.
- Every link is checked by a test against `src-tauri/src/windows_settings/seen_on_build_26300.txt`. That file lists the 271 `ms-settings:` links found by a read-only scan of Windows' own Settings program files (`C:\Windows\ImmersiveControlPanel`, `SystemResources\Windows.UI.SettingsAppThreshold`) on this laptop, Windows 11 build 26300.
- A page missing from that list fails the build.

## Verification

- `cargo test --lib windows_settings`: 7 passed, plus `settings_pages_open_as_settings_not_as_apps` through the real `resolve_and_open_app` (launching is a no-op in tests).
- Regression: `command_executor::` + `intent_parser::` + `windows_settings`: 287 passed. Dead-code ratchet OK (129 known, none new).
- Mutation: removing the "must say settings" rule fails `app_names_and_nexus_settings_are_left_alone`.

## Not done / not verified

- No Settings page was opened on screen.
- Pages that exist on build 26300 may be missing on older Windows 10 builds. There Windows opens the Settings home page instead (Windows' own behaviour for an unknown page).
- Requests that are not "open X" do not reach the table yet. This needs a parser rule in A3: "check for windows updates", "turn on bluetooth" (toggling is out of scope).
