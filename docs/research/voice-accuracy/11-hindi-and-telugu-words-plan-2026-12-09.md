# Hindi and Telugu words in commands: what is wrong, and the plan (2026-12-09)

Owner: "the Hindi and Telugu words it cannot understand and proceed." Follows [research 10](10-why-commands-are-misheard-and-the-best-fix-2026-12-09.md) (English commands) and the owner's language needs (English, Hindi, Telugu; Hindi and Telugu written in English letters).

## 1. What was measured today (owner's own voice, own laptop)

The app saved the exact audio of each command (`NEXUS_SAVE_TURN_AUDIO=1`, `stt::save_turn_audio`), and `scripts/dictation-bench/turn_crosscheck.py --indic` replayed each clip through seven setups on Groq.

| What was said | Old (turbo, en) | **Now (large, en)** | Large + word list | Large, auto language | Large, Hindi → English letters | Large, Telugu → English letters |
|---|---|---|---|---|---|---|
| "play Kesariya" (3.0 s) | play case area | **play case area** | **Play Kesariya.** | play que sería (Spanish) | ple ke saryaa | pleke sariyaa |
| "play Husn" (2.0 s, fast) | Please, no | **play host** | Plehus. | Plehosno. (Slovenian) | plehosnaa | plehusnaa |
| "play Husn on Spotify" (2.8 s) | Play Husson and Spotify | **play Hussn and Spotify** | Play Hussn and Spotify | play Hussn and Spotify | Play Huston and Spotify | ple **husn** aans paadiphens |
| plain English replies | "Dirt.", "Because..." | **"Do it.", "Yes."** | same | same | – | – |

What it shows:

1. **The microphone and audio are fine.** Every setup hears the right sounds. English mode forces them into English words ("case area", "host"); Hindi and Telugu modes write the sounds faithfully, in their scripts.
2. **The English model is right for English** (large beats turbo: "Do it" vs "Dirt"). The failures are Hindi/Telugu **names inside an English sentence**: song titles, artists, people.
3. **A word list fixes a word that is on it** ("Kesariya" was on the test list and came out perfect). "Husn" was on it too but, said fast, still came out "Plehus": a list helps a lot, not always.
4. **Auto language detection is harmful** for short mixed commands (Spanish, Slovenian, Russian).
5. **Hindi/Telugu mode is a good second chance for the name**: its romanized sounds ("ke saryaa", "husn") are close enough to match by sound against real titles.

Also fixed today because of it: a "contains the words" match played a podcast for "case area"; titles must now equal the words or start with them (`play_match_score`).

## 2. Why this happens

Whisper is asked for English (`language=en`, fixed for commands). Given Hindi sounds and nothing else, it picks the most likely **English** spelling. It has no idea that the owner's world contains Kesariya, Husn, Arijit Singh, Amma, Rohit. Every later step (parser, Spotify search, matcher) then works on the wrong words.

## 3. The plan

Four steps, each measured on the owner's saved clips with `turn_crosscheck.py` before and after, then tried by voice.

### Step 1: the owner's own word list in the recogniser (biggest win, cheap)

* Build a short **bare list** of the owner's names, at most ~60 words and under Groq's 896-character prompt limit: songs and artists from the owner's Spotify (the library and recent plays that NEXUS can already read from Spotify's window: playlists, artists, liked songs), contact names (WhatsApp/Gmail favourites already in memory), app names, NEXUS words ("Nexus", "ghost mode", "Claude", "Antigravity").
* Sent as Whisper's `prompt` for command turns. A **bare list**, never an instruction (the instruction was echoed on silence; a bare list measured clean in change 202).
* Ordered by use: the most played and most said first, refreshed daily, kept on the PC.
* Measure: Kesariya-type words should flip to the right spelling; plain English and silence must not change (the cross-check shows both).

### Step 2: a second chance in Hindi and Telugu for names

When a command is understood (for example "play …", "call …", "message …") but its **name** finds nothing:

1. Send the same audio again with `language=hi`, and with `te`, in parallel (~300 ms each, no extra waiting for the user beyond one round trip).
2. Turn the native script into English letters (port `transliterate.py`, already written and tested, to Rust).
3. Match those sounds against the real candidates: Spotify's results page and the owner's word list (`sound_match`, the same limits as today: close enough and clearly ahead).
4. Never guess wide: if no candidate is clearly ahead, ask "Kesariya or Kesariya Rangu?" instead of playing something.

### Step 3: matching built for Indian names

* Teach `sound_match` the usual romanization variants so they count as the same sound: aa/a, ee/i, oo/u, sh/s, v/w, ph/f, double letters, a final "a" ("Kesariya" = "Kesariyaa" = "kesaria").
* Add an alias list: when the owner corrects a name once ("no, Kesariya"), store how it was heard, so the same mishearing maps straight to the right name next time (research 10, step 3c).

### Step 4: a dedicated Indian-language recogniser (bench before any switch)

* Candidate: **Sarvam Saaras v3** (Indian languages and accents, code-mixed Hinglish/Tanglish; modes transcribe, translate, verbatim, translit, codemix). Docs say about ₹100 of free credit for new users and quote ₹30 to ₹90 per hour of audio; pages disagree, so check the dashboard.
* Not yet verified: whether `translit` or `codemix` gives Hindi and Telugu **in English letters** (the owner's need), and its real latency from here. Bench it on the same saved clips plus the Hindi/Telugu dictation script already written (`owner-script-hi-te.txt`), against Groq large + word list.
* Only switch if it wins on the owner's clips; it would also serve dictation in romanized Hindi and Telugu.

## 4. What "fixed" means (measured on the owner's clips)

| Measure | Today | Target |
|---|---|---|
| Hindi/Telugu names in commands spelled right (or matched to the right item) | about 0 of 3 clips | 9 of 10 |
| Wrong item played or sent | 1 (podcast) before today's fix | 0: ask instead |
| Plain English commands | right on large | unchanged |
| Extra delay | – | at most one extra round trip (~0.3–0.6 s), only when the first try found nothing |

## 5. Order and size

| Step | Work | Needs the owner |
|---|---|---|
| 1 word list | Rust: gather names (Spotify window, memory, apps), build and send the prompt, measure | say 10 commands with Indian names once (audio saving is on) |
| 2 second chance | Rust: parallel hi/te request, transliteration port, sound match on candidates, "A or B?" | nothing new |
| 3 matching | Rust: variant rules + alias memory | correct NEXUS once when it is wrong |
| 4 Sarvam bench | script: same clips through Saaras v3 | a Sarvam API key (free credit) |

Recommended order: 1, then 2 (together they cover the measured failures), 3 alongside, 4 as a bench.

## Sources

* Owner clips and results: `turn_crosscheck.py --indic` run of 2026-12-09 (clips in `%APPDATA%\com.nexus.assistant.contributor\turn-audio`, not committed).
* [Sarvam speech-to-text](https://www.sarvam.ai/speech-to-text) · [Saaras model docs](https://docs.sarvam.ai/api/getting-started/models/saaras.md) · [Sarvam pricing](https://sarvam.ai/api-pricing) · [Sarvam changelog](https://docs.sarvam.ai/api/changelog.md)
* Groq prompt limit (896 characters): `stt_groq.rs`, `vocabulary_fits_groqs_prompt_character_limit`.
