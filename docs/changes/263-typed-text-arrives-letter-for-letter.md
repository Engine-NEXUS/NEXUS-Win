# 263: Typed text arrives letter for letter (2026-12-21)

Source: the live test left open by change 260 ("the typing itself, on a real screen"). Seven recorded sentences, a debug
test copy, the real desktop, on battery, Windows 11's new Notepad: `scripts/test-open-and-type-e2e.mjs`.

## What was wrong

1. **Short text was garbled** ("hello" became "oooo"). NEXUS sent letters as Unicode input. Windows gives the app the
   letter only when the app handles the key, so an app that is busy reads a later one. A pause between letters does not
   cure it: 20 ms was right 12 of 12 times, then 2 of 4 the same day.
2. **Text went into Paint's Zoom box**, the only box Paint has.
3. **NEXUS read the box right after the last key.** Notepad loses letters that arrive while its text is being read.

## What changed

- `live/commands/keyboard.rs`: on Windows, short text is typed with real keys of the front window's keyboard layout; each
  key is checked against what it really types (Shift, Caps Lock, dead keys). While Ctrl, Alt, Shift or Windows is down the
  letter is sent as before, because a real one would be a shortcut (the Copilot key holds Windows and Shift). Text the
  layout cannot type, and layouts that compose letters (Indian, Chinese, Japanese, Korean, Vietnamese), are pasted.
- `text_target.rs`: boxes named zoom, font, size, width, height, opacity, brush or volume are never chosen. A box the
  user clicked into still works.
- `desktop_native.rs`: 150 ms pause before the first read-back.

The same typing is used for dictation, Windows search, WhatsApp names and messages, and web addresses.

## Measured

| "Good morning everyone" in Notepad | Right |
|---|---|
| Unicode, one burst | 0 of 4 |
| Unicode, 20 ms apart, Notepad frozen for 300 ms | 0 of 4 |
| Real keys, Notepad frozen for 300 ms | 8 of 8 |
| Real keys, Notepad left alone, test copy running | 5 of 5 |
| Real keys, Notepad's text being read meanwhile | 7 of 10 |

| Live run | Passed |
|---|---|
| 1, before the fix | 1 of 7 |
| 2, Unicode 20 ms apart | 3 of 7 |
| 3, real keys; the test script read Notepad during typing | 4 of 7 |
| 4, real keys; the script waits for NEXUS's log line | 7 of 7, each typed line confirmed by NEXUS |

## Not checked

- Any app other than Notepad and Paint, including WhatsApp and Windows search.
- Typing while a modifier key is held (still the old way, so garbling is possible), Caps Lock on, other layouts, live.
- A screen reader or similar tool reading the box can still cost a letter; NEXUS then says it could not verify the text.
- Mains power, and the owner's own voice.
- The live runs used the code before change 261 was merged in. That change adds a space when typing after existing text
  (run 4 wrote "worldOne"); the two together passed the unit tests but were not run live.
