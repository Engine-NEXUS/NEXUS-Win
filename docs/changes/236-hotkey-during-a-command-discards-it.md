# 236 — Pressing the call key during a command discards it and closes NEXUS (2026-12-09)

Asked for: after saying a command, pressing the hotkey again must throw the command away and close NEXUS; NEXUS should only start again on "Nexus" or a new press.

## What the log showed (owner, 17:14 UTC)

| Time | Event |
|---|---|
| 17:14:38 | "play host" (for "play Husn") → the Spotify step starts |
| 17:14:39.07 | Copilot key: "agent is active … CANCELING", "cancelled request 693ed8d71075" |
| 17:14:39.50 | The same press again, 0.44 s later: "agent is idle, CALLING agent", so it listened again |
| 17:14:47 | The cancelled request still ran to the end and spoke "I opened a Spotify search for host…" |

Three faults: one press counted twice; cancelling marked the request but nothing stopped the work already running; and the reply of a cancelled request was still spoken.

## What changed

| Where | Change |
|---|---|
| `hotkey.rs` | A call within 0.8 s of a cancel by the call key is ignored ("the same press counted twice"). A deliberate second press later still calls. Test `a_press_that_cancels_does_not_also_call` (0.44 s from the log ignored; 2.7 s calls) |
| `orchestrator.rs` | `cancel_current_request` (hotkey, a new "Nexus", barge-in) remembers the request as cancelled and bumps a cancel count. `say_and_finish` ends a cancelled request in silence, for every local command. A request merely replaced by a newer one inside a flow is not silenced. Test `cancelled_requests_are_remembered_and_the_list_stays_small` |
| `media_player.rs` | Every play reads the cancel count at the start; Spotify's search loop, the press, "play some music" and YouTube stop when it moves, so a cancelled "play" never presses play or opens a video, and the play key is never sent as a fallback after a cancel |

## Also found in the same session

**Two NEXUS apps were listening.** The Windows scheduled task "NEXUS" (logon trigger) starts the everyday build (`target-personal`) at every sign-in, so it ran next to the test copy: both woke on "Nexus" and fought for the microphone. Closed for the test; it returns at the next sign-in.

**Speech cross-check on the owner's own clips** (`turn_crosscheck.py`, audio saved with `NEXUS_SAVE_TURN_AUDIO=1`):

| Clip | turbo, en | large, en (now) | large + word list | large, auto | turbo, auto |
|---|---|---|---|---|---|
| 5.4 s reply | "Dirt." | "Do it." | "Do it." | "Do it." | "Dirt." |
| 0.6 s reply | "Because..." | "Yes." | "Yes?" | "Yes." | "Because..." |
| 2.0 s "play Husn" | "Please, no" | "play host" | "Plehus." | "Plehosno." (Slovenian) | Russian script |
| 2.8 s "play Husn on Spotify" | "Play Husson and Spotify." | "play Hussn and Spotify" | "Play Hussn and Spotify." | same | "Play Husson and Spotify." |

Large-v3 in English is the best setup on plain English; the Hindi word "Husn" said quickly is heard as a blur by every setup; the word list did not fix it; auto language makes it worse.

**Fixes from it:**
* "… and / in / from Spotify (YouTube, Apple Music)" counts as "on …" ("on" was heard as "and"). Test `on_heard_as_and_still_names_the_player`.
* Spotify closed to the tray or minimised: its main window is brought back without focus, behind the other windows, before searching (`restore_if_minimised`, by window class, process and size). A Spotify that was closed is started by the link.
* Spotify ignored the search link when it was starting or had been hidden (live: still its home page after 12 s). The link is now sent again every 3 s until the results show the words asked for (`page_has_words`), with 20 s allowed after a cold start or a hidden window. The sound-alike pick needs the same title in two scans in a row.

Live after these: Spotify closed, "hussn" → started, played, mini player opened, "Done, sir." (13.9 s); "raataan lambiyan" 4.1 s.

## How it was checked

Full library suite: 4018 passed, 0 failed. The hotkey cancel is not yet tried by voice in the app.
