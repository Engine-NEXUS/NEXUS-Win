# 242 — Song matching measured, Spotify freeze fixed, "play X" through Spotify's Web API

Dates: 2026-12-10 to 2026-12-12. Follows [240](240-spotify-focus-keeper-spellings-and-youtube-fallback.md). Research: [voice-accuracy 12](../research/voice-accuracy/12-how-big-assistants-resolve-song-names-2026-12-10.md).

## Why

Owner: "play" must work for hundreds of Hindi and Telugu songs, whatever the spelling, not only Tum Hi Ho, Husn and Kesariya. Spotify by default, YouTube when the Spotify app is missing or when asked.

## 1. Measured on the owner's Spotify (before the fixes below)

`media_player::tests::live_song_measurement` (ignored; 50 Hindi + 50 Telugu titles spoken by computer voices into the real path, judged strictly by the title Windows says is playing). Pass A, normal speed:

| | Hindi | Telugu |
|---|---|---|
| right song | 29 | 19 |
| wrong song | 13 | 3 |
| nothing played | 9 | 10 |
| not read as "play" | 9 | 8 |

About half right and about one in six wrong. Causes found: "ple"/"plea" and "play, X" not read as play; album cards preferred over song rows; a short prefix pressed before the full results arrived; "-iya"/"-ia" endings spelled differently.

Fixed in source: the parser maps ple/plea/plee/pley/plei to play and drops punctuation after it; song rows ("Play X by Y") rank above cards; a prefix-only match waits for the full results; `fold_spelling` folds iya/eya/ia/ea.

## 2. Spotify froze during a re-run

Nine "Spotify is not responding" windows. Cause: search links piling up as `Spotify.exe --protocol-uri=...` launchers that Spotify had not taken, and the focus keeper and resends adding more. Fixed: `stuck_links()` and `can_take_a_search()` refuse a new link while one is pending; resends are capped at 2 and skipped while a link is pending; a hung main window ends the play with "Spotify stopped responding"; the focus keeper gives up after 3 hand-backs and 40 s. Re-run: 48 plays, no hang. The owner then asked to stop testing on their Spotify; nothing after this point touched it.

## 3. Picking the song: `song_resolve.rs`

The way large assistants do it (research 12): several readings of the request (the English transcript plus the Telugu and Hindi re-readings, `stt::reheard_names`), each scored against every candidate title by spelling rule and by sound; a reading that names a title clearly votes for it; a small prior for songs the owner knows and for Spotify's own order. It picks only when the winner is at least 0.62 and 0.08 ahead of the best different title, otherwise it says "unsure" with the close ones, or nothing.

Offline measurement, no Spotify (`song_resolve::measurement::live_resolver_measurement`, ignored): readings recorded once from Groq, matched against an open catalogue of 6,927 Hindi and Telugu titles from MusicBrainz (core data CC0, 37 singers), 124 recordings of songs the catalogue holds:

| | old matching | new resolver |
|---|---|---|
| right song | 52 | **111** |
| unsure, right song among the options | — | 9 |
| unsure, right song not among them | — | 3 |
| wrong song played | — | **1** ("Mere Yaaraa" heard as "me a yara" -> "Aaja Yaara") |
| nothing | 65 | — |
| not read as "play" | 7 | — |

Limits: the catalogue covers 62 of the 100 test songs and has fewer lookalike titles than Spotify, so on Spotify expect more "unsure" and a few more wrong. Groq's free limit (20 requests a minute) needed a paced re-record. Catalogue and readings are kept outside the repository (`src-tauri/target-check/song-resolver-data/`).

## 4. "play X" through Spotify's Web API: `spotify_web.rs`

Owner chose Spotify search and has Premium (Development Mode apps need the owner's Premium since February 2026; search returns at most 10 results per request; popularity was removed).

- Setup, once: a Spotify developer app; redirect `http://127.0.0.1:49153/callback` (Spotify refuses "localhost"); its Client ID in Command Hub > Actions & Permissions > "Spotify: play the exact song" (stored as API key slot `spotify_client`); "Connect Spotify" logs in with PKCE in the browser. No secret is stored. Scopes: `user-read-playback-state user-modify-playback-state`. Access and refresh tokens in the OS keychain (`spotify_web`, `spotify_web_refresh`), refreshed when needed, the refresh token dropped when Spotify refuses it.
- `orchestrator::play_through_spotify_web`, before the window path: search with the heard name (market from the account); if that is not a clear pick, fetch the Telugu/Hindi re-readings, search with each, decide again. A clear pick plays with `PUT /me/player/play` on this PC's Spotify app (the active computer, else the one named like this PC, else any computer; never a phone). Close songs: "Did you mean A or B, sir? Say it again with the singer's name." Nothing played on a guess. "by <singer>" keeps only that singer's songs when there are any.
- Not connected, offline, Spotify not running as a device, any API error: the old window path runs unchanged. Cancelled: silent.
- Spotify's window is never touched on this path: no search typed, no focus taken.

Tests: 9 in `spotify_web` (two against a stand-in Spotify server: a clear song is searched, picked and played on this PC with a refreshed token; close songs are asked about after the extra readings and nothing is played), 10 in `song_resolve`. IPC, turn-end, hygiene and opacity gates pass; frontend `tsc` and 170 Command Hub tests pass; the card checked in the browser preview with stand-in data.

## Not done or not tried

- **No live Spotify API call yet**: needs the owner's developer app and login. First check: search only, then one play.
- The "unsure" question has no follow-up answer: the owner repeats the request with the singer.
- Re-readings cost about 1-2 s and only run when the first search is not clear.
- Not tried by voice in the app; the daily copy is not rebuilt; nothing committed.
