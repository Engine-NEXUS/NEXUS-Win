# 232 — A wake check that does not depend on one word being written right (2026-12-05)

## What went wrong, from the daily copy's log
* Without a cloud key the speech check ran on the laptop and did not answer inside its 3 s: of 101 detected calls since 1:05 PM none woke NEXUS.
* With a Groq key, 5 of 7 calls woke it; the other two single words were written "But so" and "Nixon" and thrown away.

## The change: `"wakeVerifyMode": "smart"` (opt-in)
A deliberate call is a short word with quiet before it; a television or a conversation is not (`src-tauri/src/wake_check.rs`).

| Case | A call that stands alone (word at most 1.2 s, at least 0.8 s quiet before) | Audio full of talk |
|---|---|---|
| wake model very sure (0.90+) | wakes at once | speech check, as before |
| no cloud engine | wakes at once (0.68+), the slow local engine is not waited for | speech check, as before |
| transcript has the name | wakes | wakes |
| transcript is one or two other words (0.72+) | wakes, unless it is an everyday word such as "next", "okay", "thank you" | refused |
| transcript is a sentence | refused | refused |
| engine fails or times out | wakes | the older rule (0.90+ in a quiet room) |

Detections with no wake model score (speech heard while NEXUS talks) are not affected. Other modes and the default are unchanged. Every smart decision is logged as `[WAKE-CHECK]` with the score and the two timings, never the words.

## Checks
* 149 wake tests passed (release, `admin-brain`, `owner-laptop`), plus one added afterwards that passed on the module alone.
* 11 rules broken on purpose, each caught (one only after a test was added).
* Turn-end, hygiene, IPC contract and dead-code gates passed.

## Not done, and not production ready yet
* **No accuracy number.** There are no wake recordings on this laptop; the numbers 1.2 s, 0.8 s, 0.72 and 0.90 are reasoned, not measured. Needed: the owner's calls at several distances, other people's calls, soundalikes, and hours of television and room noise.
* **Known cost:** a single short soundalike said on its own that is not in the everyday list can now wake NEXUS.
* Not run in the app. Not on by default, and no Command Hub switch.
* Possible separate fault, unproven: the microphone is brought from 48 kHz to 16 kHz by keeping every third sample with no filter first.

## 2026-12-06: it woke on things nobody said to it, so two rules were tightened
The `[WAKE-CHECK]` log showed 35 smart wakes in a day. 16 came from "a short call may overrule the speech check" and the words it overruled included "Alexa?" (twice), "Exactly", "Good night", "See?" and empty noise; 19 came from "very sure and alone wakes without asking".
* Overruling now needs words within two letter changes of "nexus" (closest stretch, word pairs joined), so "Henixes", "The Enexes", "Inexistence" and "Can exist" still wake and "Alexa", "Exactly" and "Good night" do not. Three letters let "Exactly" in as easily as a real call, so a few real calls ("Henrikus") need a second try.
* A very sure call is no longer woken without asking when a fast engine (a Groq key) is available; the check costs about 0.25 s. Without a key it still wakes at once.
* 14 rules broken on purpose, all caught; the corpus is the 16 real log lines above. Still no recordings, so the false-wake rate is not measured.
