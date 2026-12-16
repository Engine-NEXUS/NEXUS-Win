# 239 — Why "play X" failed after the first song, and the fixes (2026-12-10)

Owner: "check why it can't start Spotify and play on its own"; an independent review was asked of Opus 5.5 (read-only).

## What the evidence showed

* Owner's log 08:27 UTC: "Play Kesariya" was **heard right** (the word list worked), yet NEXUS sent the search three times and reported "Spotify never showed results"; the second chance then replaced the correct "kesariya" with "caseariya".
* From outside NEXUS, the same links changed Spotify's page at once.
* Opus 5.5's lead suspect (ShellExecute on a multithreaded-COM thread) was **ruled out** by a live test: links from threads with no COM, MTA, STA and MTA again all reached Spotify (`live_link_by_com_mode`).
* A five-song run in one process (`live_play_sequence`, like the app) reproduced the failure, and logging Spotify's page at every look found the cause: **while a song plays, Spotify names its Document after the song** ("Apna Bana Le • Sachin-Jigar…") and the page name ("Search for apna+bana+le | Spotify") sits on the "main" Group; also, the **mini player window keeps the name of an older search**. NEXUS only read Documents and took the first name, so after the first song it never saw the new search page.
* A first look opened a new UI Automation connection each time; Spotify rebuilt its accessibility tree (the first look took 15 s).

## Fixes (`media_player.rs`, `orchestrator.rs`)

| Fix | From |
|---|---|
| The search is confirmed by Spotify's own page name, read from Documents **and** Groups in all its windows, accepted when **any** of them is the search (`page_is_search_for`, `current_pages_with`) | live finding |
| The page and buttons are read on the one UI Automation connection of the search, not a new one per look | live finding (15 s first look) |
| A search not taken is resent after 1.5 s, alternating a separate `explorer.exe` process and the shell | Opus 5.5 |
| A press that fails because Spotify redrew the results ("The operation completed successfully") looks again and presses the new button, up to 3 times | live finding |
| The second chance runs only when results for the words were shown and none matched, and never replaces a query that is already a known name | Opus 5.5 (2a) |
| "Play <title>" keeps the media NEXUS paused paused, instead of resuming the old song first (which also could fake "started") | Opus 5.5 (2b) |
| Looks at Spotify every 0.7 s (was 0.4 s); the page is not re-read once the search is confirmed | the freeze below |

## Live results (before the freeze)

Five songs in a row in one process (Kesariya, Tum Hi Ho, Raataan Lambiyan, Husn, Apna Bana Le): every one started by itself in 3.0–4.7 s, each confirmed by Windows' media status, mini player open. Before the fixes, every song after the first failed.

## Incident: Spotify stopped responding during testing

Dozens of back-to-back live runs, ending with a debug test that read every element of every Spotify window, flooded Spotify's UI thread and Windows offered to close it. All tests were stopped at once; the whole-window debug test was deleted; looks were paced (above). Further live runs on the owner's Spotify only with the owner's go-ahead.

## After Spotify was restarted (owner's voice try, 09:17 UTC)

"Play Kesariya." was heard right; NEXUS saw only 4 of Spotify's buttons and gave up at ~9.6 s. Spotify had been restarted after the freeze; Chromium publishes its controls to Windows only after a program first asks, and building that tree takes 10-15 s. Now:

* while Spotify shows fewer than 30 buttons, the search waits up to the slow-start 20 s (`LOADING_BUTTONS`);
* on every wake, a Spotify with new process ids gets one light request (`warm_up`: one FindFirst per window), so it builds its tree while the owner is still speaking.

## Owner's verdict and the transition (2026-12-10)

Owner after the 09:29 build: "it is working great". Then asked for a smooth, neat transition: search, open, click play, move to the mini player. Choice offered and taken: **show, then shrink**.

* `bring_forward_for_search` (was `restore_if_minimised`): a minimised or tray-hidden Spotify is restored with Windows' own animation and a covered one raised to the top, both without activation, so the keyboard stays in the owner's app and the search and the play click are visible.
* After the song is confirmed: focus back to the owner's window, the mini player opens, a 350 ms beat, then the main window is minimised with Windows' animation (`SW_SHOWMINNOACTIVE`) instead of jumping behind. The next search brings it back first, so a minimised Spotify no longer loses a link.

Owner after trying it: "working great, but I don't see any smooth transition, it glitches". Windows' own animations were on (`SPI_GETANIMATION` = 1); the jumps were NEXUS's own one-frame raise and hide, which Windows never animates. Now `media_player::fade` fades Spotify's main window through its alpha: in over 220 ms when it comes forward (raised or restored while transparent; skipped when Spotify is already in front), out over 300 ms after the mini player opens, then minimised while invisible. The window is layered only during a fade and its original style is put back (checked live on a Notepad window the test opened and closed itself: 500 ms out+in, style restored). Easing is smoothstep (test `the_fade_eases_from_start_to_end`).

Owner after the fades: focus bounced between his app and Spotify, "like an order flow". The log showed it: Spotify takes focus when it receives a search link; NEXUS gave it back, the mini player took it again, NEXUS gave it back again; and every song needed a second link (~2.5 s) because the minimised Spotify spent the first one restoring itself. Now `to_background` opens the mini player first while Spotify is still in front (300 ms beat, was 700), fades the main window out, sends it **behind** (not minimised) while invisible, and gives focus back to the owner's window **once**, at the end.

## Checked

Full library suite: 4025 passed (the `google::auth` env-var pair fails only when run in parallel with each other; passes with one thread; file not touched). Not yet tried by voice in the app.
