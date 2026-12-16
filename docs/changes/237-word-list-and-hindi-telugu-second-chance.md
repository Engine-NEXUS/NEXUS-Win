# 237 — The owner's word list in the recogniser, and a Hindi/Telugu second chance for names (2026-12-10)

Plan: [research 11](../research/voice-accuracy/11-hindi-and-telugu-words-plan-2026-12-09.md), steps 1 and 2.

## Step 1: the owner's word list (`vocabulary.rs`)

* `<app data>/vocabulary.json`: names with a use count and last time. Filled by every song NEXUS plays (`note_played`, cleaned: "Kesariya (From \"Brahmastra\")" → "Kesariya") and, once a day, the artists and playlists in Spotify's "Your Library" list read through UI Automation (`note_library`; generic entries such as "Liked Songs", "Hindi" and labels with brackets or digits are skipped). Kept to 300.
* Sent with every command turn as Whisper's `prompt`: NEXUS's own words, then the owner's names by use, then the most-used apps, as a **bare list** under 600 characters (`prompt_text`; Groq's limit is 896). Off with `NEXUS_NO_VOCABULARY=1`.
* Guard: a transcript that is three or more comma-separated known names is the list written back on silence and is dropped (`is_list_echo`).

Evidence for it: on the owner's "play Kesariya" clip, English gave "play case area"; the same audio with "Kesariya" in a bare list gave "Play Kesariya.".

## Step 2: a second reading in Telugu and Hindi (`translit.rs`, `stt.rs`, `orchestrator.rs`)

* The last command's audio is kept in memory only (`remember_turn_audio`).
* When "play X" finds no matching title (`media_player::last_play_not_found`), the same audio is read again in Telugu and Hindi at the same time (`stt_groq::transcribe_in_language`, 6 s limit), turned into English letters (`translit`, a Rust port of `scripts/dictation-bench/transliterate.py` with the same outputs), and the name is cut out ("pleke sariyaa" → "ke sariyaa", "ple husn aans paadiphens" → "husn"; `stt::name_part`).
* The known name that sounds like it wins (`vocabulary::closest_known`, sound-match limits); otherwise a plain spelling ("ke sariyaa" → "kesariya"). Tried once more; the reply is the retry's.
* Spotify gives up after 4.5 s (not 8) when it shows results for the words but none match, so the second chance comes sooner.

Owner's saved clips through the second chance (`live_second_chance`):

| Clip | English reading | Second reading → tried |
|---|---|---|
| "play Kesariya" | play case area | "ke sariyaa", "ke saryaa" → kesariya (574 ms) |
| "play Husn on Spotify" | play Hussn and Spotify | "husn", "huston" → husn (540 ms) |
| "play Husn" (fast) | play host | "husnaa", "hosnaa" → husna (398 ms) |

The third would find a different song called "Husna" until "Husn" is in the word list; then the sound match maps it to Husn.

## First voice try (2026-12-10 05:59 UTC) and fixes

"play Kesariya" → "Play case area." again: the word list was still empty (it only filled after a song played), and the second chance never ran because Spotify had been hidden, so NEXUS allowed it 20 s and the owner cancelled at 10 s. The hotkey cancel itself worked (nothing pressed, no reply, the double press ignored).

* The library is read into the word list on every wake ("Nexus" or the hotkey), in the background, once a day while Spotify is open (`media_player::learn_library_soon`), so it is ready before the command is transcribed.
* Once Spotify shows results for the heard words and none match, NEXUS stops after 4.5 s even after waking Spotify (live: "case area" now 5.0 s, was 20 s), so the second chance follows straight away.

## Checked

Full library suite 4025 passed, 0 failed. Converter tested against the Python original's examples and the owner's clips. **Not yet tried by voice** in the rebuilt app; the word list is empty on a fresh PC until songs are played (or the library is read after the first successful play).
