# 235 — "Play X" starts the music itself, in the background (2026-12-09)

Asked for: "play the music" opened a Spotify search and NEXUS said "Press play on the result"; every player should start by itself, accurately, and without disturbing the work in front (Spotify's mini player instead of the main window).

## What changed (`media_player.rs`, plus small hooks)

| Request | Before | Now |
|---|---|---|
| "play husn" (Spotify) | search page, "Press play on the result" | Opens the search, presses the play button whose title best matches (exact title > "starts with" > all words; first on ties), confirms the player bar shows **Pause**, then says "Playing Husn on Spotify" |
| Spotify ignores the search link | waited forever on the old page | Link sent again after 3 s; after 8 s it says honestly to press play |
| "play the music for me", "play some music" | searched Spotify for "the music for me" | No title in it (`real_query`): presses Spotify's own Play (starting Spotify if needed); "Music is already playing" if it plays; the play key only as a last resort |
| Background | Spotify's main window came to the front | Focus is given back to the window you were in, Spotify's mini player is opened if closed ("Open Miniplayer"), the main window is minimised without activation. Skipped when you were working in Spotify |
| "play husn on youtube" / "on youtube music" / "watch … on youtube" | not understood, went to chat | Reads YouTube's results page, takes the first real video (ads, Shorts and playlists skipped; id must be 11 safe characters), opens it so it plays; falls back to the results page and says so |
| Older routes (`command_executor` `SpotifyPlay`, `YoutubePlay`) | opened a search and said "Playing …" | Use the same code; "Playing" only when it plays |
| Apple Music | search | Unchanged search (not installed here, so not checked), wording no longer implies playback |

How the Spotify part works: Windows UI Automation (the `uiautomation` crate already used for hands-free typing) reads Spotify's buttons, named "Play <title>", and invokes one. No Spotify login or Web API. The search link is opened with `ShellExecuteW` (`app_registry::launch_shell_execute`, now `pub(crate)`) instead of `explorer.exe`: Spotify reacted in 0.46 s against 1.7 s. Button names are fetched in one UI Automation call (cache request). `app_registry::focus_window` is now `pub(crate)` for the focus hand-back.

"play X on youtube" with a vague X ("the video", "it", "this") still falls through as before.

## How it was checked

* Unit tests: matching on the real button list from the owner's Spotify ("husn" picks "Husn", not "Let Her Go x Husn"; "my liked songs"; no match on another search's page), filler-only requests, YouTube page reading (ads and Shorts skipped, unsafe ids skipped, cut-off page), parser phrases, plans. 385 related tests pass; the full suite has one failure in `google::auth` (environment variable clash, file not touched).
* Live on the owner's laptop (`live_play`, ignored test that really plays):

| Request | Result | Time |
|---|---|---|
| Tum Hi Ho, Husn, Kesariya, Apna Bana Le, Tum Se Hi, Raataan Lambiyan (Spotify) | the right song played | 1.4–4.0 s (first versions 8 s, before the faster link and single-call read) |
| "the music for me" while playing | "Music is already playing" | 0.4 s |
| "some music" after pausing | resumed | 0.9 s |
| "husn anuv jain" on YouTube | "Anuv Jain - HUSN (Official Video)" opened | 2.0 s |
| Kesariya with Notepad in front | played; main window minimised; mini player on top | 4.0 s |

## Fixes after the owner's voice try (same day)

The owner said "play Husn" five times in the rebuilt app. Heard: "play a host no", "play a post note", "Plea husn." (twice), "plus plus" (all with whisper-large-v3, 258–329 ms, no prompt).

| Problem | Fix | Proof |
|---|---|---|
| 2nd try: "Cannot change thread mode after it is set": `UIAutomation::new()` sets COM to multithreaded and fails on a pooled thread already in single-threaded COM | `spotify_ui::automation()` falls back to `new_direct()` (COM as it is) | Test reproduces it: on such a thread `new()` fails, the helper succeeds |
| "Plea husn." went to chat | `normalize_phonetic_mishearings`: "plea / plei / pley / plae <words>" at the start → "play <words>" (a bare "plea" is untouched) | Unit test |
| "a host no" found no matching title | When no title has the words, after 1.5 s the result whose title **sounds** like them is played, through `sound_match` limits (close enough, clear margin); leading "a/the" dropped | On the real page: "host no", "hussin" → Husn; "a post note", "bohemian rhapsody", "kesariya" → nothing |

Limit: this only helps when Spotify's own search for the misheard words still lists the song. A Hindi or Urdu title heard by an English-only recogniser stays the weak spot; the lasting fixes are research 10 step 1c (a word list of the owner's own names and songs) and the Hindi/Telugu engine bench (1d).

## Second voice try (same day)

| Seen | Cause | Fix |
|---|---|---|
| Mini player never opened ("mini player not opened") | Spotify's "Open Miniplayer" is a **toggle** button; NEXUS only tried Invoke | `press` falls back to the Toggle pattern. Live: mini player "Husn • Anuv Jain" opened, always on top |
| Mini player skipped when Spotify was the window in front | `to_background` left everything alone if the user was "in Spotify" | The mini player now opens every time; only minimising and the focus hand-back are skipped when the user was in Spotify |
| "Plea husn." corrected to "play husn", then refused: "I may have misheard that action or name. Please say it again." | `center::correction_needs_repeat` asks for a repeat whenever a correction changed the words | Music and media keys are exempt (harmless, undone by the next request); every other action still needs the repeat. Unit test |
| "who's not" (for Husn) played nothing | Spotify's own search for the misheard words did not list Husn | Not fixable after the fact; needs better hearing (research 10, 1c/1d) |

Third try (the owner tested the previous build, before the toggle fix): mini player again not opened, and every request needed the search link twice (5.6–6.5 s) because the minimised Spotify spent the first link on restoring itself. Now:

* the main Spotify window is sent **behind** the other windows (`SetWindowPos` bottom, no activation) instead of being minimised, and a Spotify that is already minimised is restored behind the others before searching (`restore_if_minimised`);
* a successful play answers only **"Done, sir."** (`DONE`, owner's wording); failures still say what went wrong.

Live, from a minimised Spotify with the mini player closed: found on the first scan (0.8 s), mini player opened, "Done, sir.", 3.3 s in all.

Fourth try (final build of 14:53): "play Huston on Spotify" pressed a real song called "Huston" but was judged "not started"; "play Husnu" played "Husnu ka ashiq husnu ka dushman" with "Done, sir." but the mini-player step logged nothing. Cause of both: Spotify rebuilds its window right after a song starts (0 → 4 → 184 → 340 buttons), and NEXUS looked exactly then. Now:

* Playback is confirmed through **Windows' own media status** (`GlobalSystemMediaTransportControls`, the source behind the volume flyout: Spotify's play state and title), not Spotify's "Pause" button. "Started" means a new title, paused → playing, or the pressed song now playing. Queried on its own thread with a 2 s limit. "Play some music" resumes through it (`TryPlayAsync`) and reads "already playing" from it.
* The mini-player toggle is looked for during 4 s, with a log line for every outcome including "not found".
* The sound-alike pick only runs on a results page that has stopped changing (two identical scans, after 3 s). Live: at 1.5 s a half-loaded page had "Kamariya" but not yet "Kesariya", and the old rule played Kamariya.
* Opt-in audio saving for diagnosis: with `NEXUS_SAVE_TURN_AUDIO=1`, each command's exact audio is kept in `<app data>/turn-audio/` (newest 50, never uploaded anywhere new). `scripts/dictation-bench/turn_crosscheck.py` replays them through turbo/large, with and without a word list, English or auto language.

Live after these: "kesariya" 2.1 s, "husn" 4.4 s, "tum hi ho" 3.9 s, each "Done, sir."; "some music" while playing → "already playing" (60 ms); mini player opened from closed.

Measured: minimising Spotify does not hide its buttons from UI Automation (383 normal, 379 minimised).

## Microphone deaf for five minutes after a start

Three starts of the test copy on 2026-12-09 found both microphones giving bit-exact zeros (the Intel SST lock-out after the other NEXUS copy let go of the mic). `classify_stream_health` only restarts a mic that never gave sound after 300 s, so the wake word was deaf for five minutes each time; the restart then fixed it at once.

Now (`wakeword_oww.rs`, `early_start_restart`): 10 s of digital silence since start from a mic that never gave sound earns **one** early restart. Every later restart keeps the old rules (a mic muted in Windows costs one extra restart, never a loop; a mic that has worked is handled by the 60 s dropout rule). Unit test `test_one_early_restart_for_a_mic_dead_since_start`.

**Not checked:** whether the focus really returns to your window. The test harness itself moves focus to the Claude window after every command (shown by a test that does nothing), so this needs a voice try in the rebuilt app. Opening a closed mini player was not exercised (it was already open). YouTube's video was opened; whether the browser started its sound was not measured.
