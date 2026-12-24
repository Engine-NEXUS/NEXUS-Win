# 277: Window and key commands work in every mode (2026-12-24)

Source: the owner asked how well NEXUS controls the desktop, and to reuse Opensky (`saadkamal/opensky`, MIT) instead of
building from scratch.

## What was wrong

160 everyday desktop sentences were run through both parsers (`parse_deterministic`, and Opensky's `local()`).

- NEXUS understood 70. No sentence about moving, resizing or snapping a window worked.
- "Close this window", "show desktop" and "open a new window" were read as app names.
- "Next tab", "copy this", "scroll down" and the rest of the 23 shortcuts worked only in Ghost Mode.
- "Switch to Chrome" and "can you open Calculator" were not understood.
- Opensky matched 22, and 3 of those would type the wrong words ("type for me" types "for me"). It sends the rest to a
  cloud model with a screenshot; its own benchmark gives a median of 9 to 14 s per task.

So the app was not copied in. Its phrase table for text and pages was, and the window commands were built on what NEXUS had.

## What changed

New `src-tauri/src/desktop_keys.rs`. A phrase must match the whole sentence.

| Say | What happens | Claimed only when |
|---|---|---|
| "snap this window to the left / right", "center this window", "make this window bigger / smaller" | Moves the window on its own screen (`window_tile`) | its new position was read back |
| "move this window to my other monitor" | Win+Shift+Right | the window moved |
| "close this window" | What the X button does | the window is gone; else it says it may be asking to save |
| "restore this window" | Normal size | it is no longer maximized |
| "open a new window" (browser, Explorer, VS Code, Notepad) | The app's own shortcut | another window came forward |
| "show desktop", "alt tab", "new / next / previous desktop" | The Windows shortcut | another window came forward |
| "take a screenshot" | Win+PrintScreen | a new picture is in Pictures, Screenshots |
| "scroll to the bottom", "delete the last word", "make it bold", "select the next word" ... | One key press | never: it says "I pressed Ctrl+B, sir." |

- The 23 Ghost shortcuts now work without Ghost Mode, from the same list (`ghost_center::shortcut_phrase`). A lone "back",
  "forward" or "find" still needs Ghost Mode.
- "Switch to X", "bring X to the front", "focus on X" and "can you open / close X" work for a closed list of known apps.
- "Minimise" and "maximise" are understood.
- Keys go through the Action Router: nothing is sent to a protected or administrator window, or if the window changed.
  Editing keys are refused in terminals and password fields.

## Tested

- The same 160 sentences: 70 before, 111 after; 41 changed, all to the right command. The phrases were written with this list
  in view, so this is a regression check, not a measure of how it does on new wording.
- New unit tests: phrases, routing, sizes on a second screen, no false success, no keys in terminals or password fields.
- `cargo check` for a Windows target: no errors or warnings.

- Live on Wine 9 (a stand-in for Windows, not Windows itself), `src-tauri/src/desktop_keys_live.rs`: each sentence went
  through the parser, was carried out on a real Notepad window and the window or text was read back, twice each. Snap,
  center, bigger, smaller (also on a second screen), restore, close, close with unsaved text, nothing in front, the start /
  end / select / delete-word keys, copy, cut, paste and undo all passed.
- That run found one bug, now fixed: "delete the last word" did nothing in a classic text box, which does not know
  Ctrl+Backspace. There the word is now selected and removed; other apps still get Ctrl+Backspace.
- Wine cannot say whether a field is a password field, so there the test answered that question itself.

- Live on GitHub's Windows Server 2025 machine (`.github/workflows/desktop-live-windows.yml`): all 15 checks passed in the third
  run, each command twice. Everything Wine showed, and also switch window, show desktop, a new window (Notepad, Edge), take a
  screenshot, new / previous / next desktop, and in Edge bold, italic, underline, zoom, tabs, page top and bottom. With one
  screen, "move this window to my other monitor" said it could not confirm it, which was right.
- The runs there found a fault older than this change, now fixed: `focus_window` tapped Alt to be allowed to bring a window
  forward, and a bare Alt tap opens the menu of the window in front. After "switch to X" the next keys could go to that menu
  instead of the page or text. Alt is now masked with an unassigned key, and nothing is pressed when the window is already in
  front. `live_f` fails on the old code and passes on the new.
- "Open a new window" now waits up to 5 s, as the app may have to start first.

## Not tested live

Nothing here has run by voice, on Windows 11, or with two screens on real Windows, so moving a window to the other monitor
has never been seen to work.

On a Windows desktop nobody is using, from `src-tauri` (opens and closes its own Notepad windows, uses the clipboard):

```
cargo test --lib -- desktop_keys_live --ignored --nocapture --test-threads=1
```

A window that is only hidden to the tray or asks to save counts as "still open".

## Still missing

Volume and brightness by voice, two named windows side by side, minimizing a named app, always on top, replacing or rewriting
selected text, and sending mail, Slack or Telegram messages ("send a telegram to Raj" still drafts a WhatsApp message).
