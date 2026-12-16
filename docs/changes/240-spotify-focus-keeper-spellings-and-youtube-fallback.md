# 240 — Spotify: focus stays with you, any spelling of a Hindi/Telugu title, YouTube when Spotify is missing (2026-12-10)

Follows [239](239-spotify-play-root-causes.md). Owner: "fix the Spotify transition glitch"; then "not only Tum Hi Ho, Husn, Kesariya: hundreds of Hindi and Telugu songs spelled differently" and "play music / a song name plays on Spotify; without the Spotify app, YouTube; 'play … on YouTube' plays on YouTube".

## What the glitch was (measured, not guessed)

New live test `live_transition_timeline` (ignored, run by hand): a Notepad window it opens stands in for the user's app, two songs play through the real flow, and every 10 ms it logs the foreground window, Spotify's main window (above/below Notepad, minimised, alpha) and the mini player. On the code of 239, the usual case (a song already playing, user in another app):

| ms | What happened |
|---|---|
| 12679–12893 | NEXUS's 220 ms fade-in ran **behind** Notepad: Windows refuses a plain `HWND_TOP` from a background process |
| 13538 | the search link arrived: Spotify **popped up in one frame and took the keyboard** |
| 15470, 16934 | the Windows shell (`ForegroundStaging`, `XamlExplorerHostIslandWindow`) took the focus around the track change |
| 16451 | NEXUS said "Done", focus with Notepad |
| 17089 | **Spotify took the focus again and stayed in front** — the "order flow" bounce |

## Fixes (`media_player.rs`)

* `raise_without_focus`: always-on-top, then back to normal (allowed from the background, no activation). The fade-in is now seen on top of the user's window.
* `FocusKeeper`: one watcher for the whole play, only when the user was in another app. Phases: **show** (a grab is answered by focus back and Spotify kept on top), **hand-off** (focus only; `to_background` is fading), **shrink** (a grab or a pop-up is undone, Spotify kept behind) until 3 s after the hand-off, 40 s at most. Rules are the pure `keeper_step` (unit test).
* It stops the moment the user acts: the mouse moves, a mouse button, Alt or Win is held. Not Windows' last-input time: Spotify takes the focus by simulating a key press, which moved that time and stopped the first version at Spotify's first grab (measured).
* `to_background` skips the fade when Spotify is already behind the user's window (unseen work).
* A failed or cancelled play stops the keeper at once: Spotify stays in front for the user to press play.

After, same test: fade-in visible on top; Spotify's grabs during the search handed back within 60–100 ms (2 in song 2); fade-out, behind; **no grab after "Done"**; focus ends with Notepad. In song 1 of that run the keeper stopped after 1.3 s because the mouse moved (the owner was typing at the time), which is the intended behaviour.

## Any spelling of a Hindi or Telugu title

A title had to BE the heard words or START with them (kept: "case area" once played a podcast). Romanised Hindi and Telugu have no single spelling, so the right song in another spelling fell through to the slower sound-alike step (3 s wait). `fold_spelling` — rules, not a song list: "ph"="f", "w"="v", "z"="j", "q"="k"; breathy h after a consonant dropped ("bh", "kh", "sh", "th"…); "ee"="i", "oo"="u"; doubled letters single; joined/split words equal. Still whole title or first words only, still only titles Spotify returned for the heard words, and an exact spelling still beats a folded one.

Test: 28 real titles (Tum Hee Ho, Kesariyaa, Shrivalli, Samaja Varagamana, Jhume Jo Pathan, Natu Natu, Kalavati, Ni Kannu Nili Samudram …) match; Husn≠Husna, Kesari≠Kesariya, Tum Hi Ho≠Tum Se Hi, the podcast case, Dil≠Dilbar stay 0. Mutation: fold switched off → the test fails.

Known gap: a single "o" vs "oo" (Telugu "Ramuloo Ramulaa" heard as "ramulo ramula") is not folded, because in Hindi "oo" is "u" (Jhoome). The sound-alike step and the Hindi/Telugu second reading (237) still apply there.

## Which player

* No player named, or "on Spotify": Spotify (unchanged default, `defaultMusicPlayer` still wins).
* Spotify app not on this PC (`HKCR\spotify` missing): YouTube plays the first video, reply "Spotify isn't installed, sir, so it's playing on YouTube." Before: "Spotify isn't installed" and nothing. `plays_on_youtube_instead`; "open Spotify" still says it is missing.
* "play X on / in / and / **is** / from YouTube": YouTube ("is" added as a mishearing of "in").

## Checked

Media tests 22 passed, parser 268 passed; live transition test on the real Spotify (above). **Not run**: through the app by voice (daily copy not rebuilt), the YouTube fallback on a PC without Spotify, several monitors, Spotify minimised to the tray before the play.
