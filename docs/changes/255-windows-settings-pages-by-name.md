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

## Live check (2026-12-17, same day)

Every page was opened on this laptop: `ms-settings:<page>` launched, then the Settings breadcrumb read with UI Automation. Only titles were recorded, nothing personal. The results are in `src-tauri/src/windows_settings/live_build_26300.tsv`, and the test `spoken_names_match_the_pages_windows_showed` ties each spoken name to the title Windows showed.

- **All 66 pages open a real page.** For example, `bluetooth` → "Bluetooth & devices > Devices" and `privacy-microphone` → "Privacy & security > Microphone".
- **Fixed: the home page.** Bare `ms-settings:` only brought the open Settings window forward on its old page. It is now `ms-settings:home`, which opens Home (checked).
- **Fixed: names that did not match what Windows shows** (the page itself was right):

  | Link | Was | Now |
  |---|---|---|
  | `batterysaver`, `powersleep` | Battery saver, Power | "Power and battery" |
  | `camera` | Camera | "Cameras" |
  | `devices` | Devices | "Bluetooth and devices" |
  | `emailandaccounts` | Email and accounts | "Your accounts" |
  | `defaultbrowsersettings` | Default browser | "Default apps" |
  | `startupapps` | Startup apps | "Startup" |
  | `developers` | For developers | "Advanced" (Windows 11 moved the developer settings under System > Advanced) |

- ~~Known redirect: `network-ethernet` shows Wi-Fi~~ **wrong, corrected below**: that reading was the page left over from the step before.

## Research and fixes (2026-12-17/18)

**Parser research.** 50 phrasings were run through `parse_deterministic`, saved in `docs/testing/app-knowledge/settings-phrases.jsonl` with results in `settings-parser-2026-12-17.jsonl`.

- 32 already worked.
- "show me bluetooth settings" kept "me" in the target.
- These had no rule at all, so they went to the cloud model:
  - "bluetooth settings" with no verb;
  - "airplane mode settings";
  - "take me to …" and "can you open …";
  - "check for windows updates", "update windows", "windows update";
  - "change my screen resolution", "change my wallpaper".

**Fix: a Settings rule in the parser** (`windows_settings::spoken_request`, called right after the Command Hub check, Windows only).

- It strips request words ("can you", "take me to", "show me"…) and leading room words ("yeah", "okay", "thank you"…).
- It maps a few task phrases (check for/update Windows, change resolution, change wallpaper, change default browser) to their page.
- It returns the same open request "open X settings" makes.
- Plain "check for updates" is left alone on purpose: it could mean NEXUS's own updates.
- "installed apps" and "apps and features" now work without the word "settings".
- A test runs all 52 phrasings (the 50 above plus 2 real transcripts) through the real parser and the table: all land on the right page, NEXUS's Command Hub, or an app.

**Voice run in the isolated copy** (contributor profile, its own data; Windows' synthetic voice played into the debug-only fake microphone, so the real capture, local speech-to-text, parser and executor all ran).

- **7 of 9 spoken sentences opened the right page**, read back from the Settings window: "show me bluetooth settings", "take me to wifi settings", "can you open display settings", "check for windows updates", "change my wallpaper", "open installed apps", "open ethernet settings" (the link was opened).
- The other 2 failed because room audio from the real microphone came before the speech: "**thank you** airplane mode settings", "**yeah.** open windows settings". Fixed by the room-word stripping above, and both transcripts are now in the parser test.
- The rerun after the fix could not start. The isolated copy refuses to start while port 39217 is in use, and by then the owner's daily NEXUS had started its speech server. It was not stopped.

**Ethernet, corrected.**

- Rechecked from Display and from Sound: with no Ethernet adapter, `ms-settings:network-ethernet` **does nothing**. Settings stays on the current page, or opens Home from cold.
- NEXUS now checks for a physical wired adapter (`Get-NetAdapter -Physical`, medium 802.3; 0 on this laptop). With none, it opens Network & internet and says: "This PC has no Ethernet adapter, sir, so I opened Network and internet settings instead."
- If the check fails, the page opens as asked.
- The other two pages that showed the same title as the page before them were rechecked from Display and are real: `batterysaver` → Power & battery, `defaultbrowsersettings` → Default apps.

**Voice rerun (2026-12-18).** The owner closed the daily NEXUS so the isolated copy could start. Each sentence started from an unrelated Settings page, so a page that does not change cannot pass:

| Sentence | Page opened | NEXUS said |
|---|---|---|
| "airplane mode settings" | Network & internet > Airplane mode | |
| "open windows settings" | Home | |
| "open ethernet settings" | Network & internet | "This PC has no Ethernet adapter, sir, so I opened Network and internet settings instead." |
| "yeah, open windows settings" | — | |

- "yeah, open windows settings" failed first: room audio again came before the speech ("**getting my** yeah open windows settings").
- Fix: `request_after_room_noise`. When an open verb sits inside the sentence and the words after it name a Settings page, that part is used. It is skipped when "not", "never", "don't" or "stop" comes before the verb. Ordinary sentences ("my bluetooth settings are broken", "i opened bluetooth settings yesterday") are not claimed.
- After a rebuild the sentence opened Home by voice.
- The daily NEXUS was restarted afterwards with the same build and `--background`. The test copy's orphaned speech server was stopped first.

**Totals:** 11 of 13 spoken sentences reached the right page by voice. The 2 misses were room audio, both fixed and passing by voice after the fix.

## Not done / not verified

- Speech came from Windows' synthetic voice through the debug fake microphone, not a person. Room audio from the real microphone was present, which is how the room-word problems were found.
- The daily NEXUS still runs the old build. It needs a rebuild to get any of this.
- Nothing was said to the owner's daily NEXUS. It needs a rebuild to get any of this.
- Pages that exist on build 26300 may be missing on older Windows 10 builds. There Windows opens the Settings home page instead (Windows' own behaviour for an unknown page).
- Requests that are not "open X" do not reach the table yet. This needs a parser rule in A3: "check for windows updates", "turn on bluetooth" (toggling is out of scope).
