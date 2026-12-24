# 279: Three open pull requests, numbers for the wake check, shorter WhatsApp waits

## Pull requests brought up to date with `main`

- **93, the volume you set while NEXUS speaks stays.** Its conflict with the media pause is solved. Added: a new speech
  volume in Settings counts at once; before, the level moved by hand would have hidden it until the next start.
- **117, typing with real keys.** "hello" arrived as "oooo" in Notepad. Its long entry in `AGENTS.md` is left out; the
  one rule that lasts is kept.
- **127, the speaker opens while the voice is still being made.** No conflicts.

## Numbers for the on-device wake check (plan 264, step 4.3)

`node scripts/summarize-wake-local.mjs <log>` reads a day of normal use and shows, for each pair of cut-offs, how many
real calls NEXUS would answer at once and how many false wakes that would cost.

- A wake with words after it counts as real, also a dropped call that was repeated within 8 s and then used.
- The rest cannot be settled from a log. It is listed with a number and a time, and left out until you say which were
  real calls (`--real 3,7`) and which were not (`--room 4,5`).
- With fewer than 20 of each kind it says that this is too little to decide on.
- What was said is never printed.
- The `[WAKE-LOCAL]` line now also holds the voice score that was needed (`need=`). Without it the cut-offs cannot be
  tried out afterwards, so older logs do not count.

## Shorter waits in WhatsApp (plan 265, step 7)

The old wait stays as the longest one, so a slow laptop behaves as before.

| Step | Before | Now |
|---|---|---|
| Cursor in the search box after Ctrl+F | 450 ms | as soon as the search box has it |
| Chat open after Enter (keyboard route) | 800 ms | as soon as the header names the person, 350 ms at the earliest |
| WhatsApp in front | checked every 250 ms | every 50 ms |
| An app started through the Windows search | 1500 ms | checked every 250 ms |

Two cases that must not go faster, each with a test: the cursor still in the message box is not taken for the search
box, and a chat that was already open is not taken for the one that is about to open.

**Less than the plan hoped for** (1 to 3 s): at most about 0.8 s on the keyboard route. Left as they are:

- `live/commands/whatsapp.rs` and most of `browser.rs`: no spoken command uses these waits.
- The wait after Ctrl+L: nothing cheap shows that the address bar has the cursor.
- The 400 ms after opening a chat by phone number: nothing there checks which chat is open, so it must not be shorter.

## Tested

Rust, frontend and script tests; the new waits with a simulated clock.

## Not tested live

Everything here: Windows typing, the volume, the earlier speaker, and every WhatsApp time in the table. The wake numbers
need a day of normal use with the ten recordings in place.
