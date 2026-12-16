# Meeting notes: transcribe and summarise meetings

Date: 2026-12-10. Status: **research only.** Nothing built or changed.

Idea: today `meeting_detect.rs` only keeps NEXUS quiet when another app uses the microphone. Instead (opt-in), NEXUS could transcribe the meeting and afterwards give a summary, decisions and action items, with tasks offered as reminders.

## 1. Short answer

Possible, and the most mature of the four ideas. Bot-free capture (the laptop's own audio, no bot joins the call) is the standard approach. The hard parts are consent, telling speakers apart, and keeping RAM and cloud cost in budget.

## 2. How others do it

- **Granola:** no bot ("bots don't work for in-person meetings" and are awkward); captures the device's **microphone and system audio**; "can't isolate audio from a single application" (it takes the combined system stream); streams audio to a transcription provider in real time and says it "doesn't record or save audio or video"; asks users to check that it uses the same audio devices as the meeting app ([Granola docs](https://docs.granola.ai/help-center/taking-notes/transcription), [why no bot](https://www.granola.ai/blog/why-granola-doesnt-use-a-bot)). Trade-off it admits: notes aren't automatically visible to other participants.
- On Windows the system-audio side is **WASAPI loopback**: a client "can capture the audio stream that is being played by a rendering endpoint device", in shared mode only, and by default it is "the mix of all audio being played" ([Microsoft Learn](https://learn.microsoft.com/en-us/windows/win32/coreaudio/loopback-recording)). Per-process loopback was not verified in this pass. NEXUS has no loopback capture today (only mic capture via cpal; `meeting_detect.rs` uses `IAudioSessionManager2` to *detect* sessions).
- **Speaker separation:** two channels (mic = owner, loopback = everyone else) gives "me vs them" for free. Separating the others needs diarization: pyannote **speaker-diarization-community-1** (CC-BY-4.0; files gated behind accepting conditions; runs on CPU by default) ([model card](https://huggingface.co/pyannote/speaker-diarization-community-1)). The card says it is "much better" than 3.1; its own table is mixed: DER 18.8 → 17.0 % on AMI IHM and 24.5 → 20.3 % on AliMeeting, unchanged on VoxConverse (11.2 %), worse on REPERE (7.9 → 8.9 %). No CPU speed is published; cost on this laptop must be measured.

## 3. What NEXUS already has

- Meeting detection (`meeting_detect.rs`, WASAPI sessions + process names).
- Cloud STT (Groq Whisper, 266–299 ms per command) and Deepgram streaming (`stt_stream.rs`, `stt_deepgram.rs`), local Moonshine.
- Speaker embeddings for Voice Lock (`speaker_embed.rs`): could mark the owner's turns.
- Calendar read (`memcore/agenda.rs`): meeting title and attendees.
- Reminders, sidebar cards, memory store (sealed).

## 4. Design sketch

1. Meeting detected **and** the setting is on → a small "Notes on · stop" chip; a spoken prompt only the first time.
2. Capture mic + loopback into two streams, in chunks (e.g. 30 s) → STT → text segments with source and time. Audio is never written to disk unless the owner chooses to keep it.
3. After the meeting: summary, decisions, action items (with owner), open questions → sidebar card + saved note in memory; "remind me about the action items" → reminders.
4. Ask during or after: "what did they say about the budget?"
5. Later: export as Word/PDF through Document Studio.

Cost check (Groq): the rate-limits page lists whisper-large-v3-turbo at 20 requests/min, 2,000/day, 7,200 audio-seconds/hour and 28,800/day (8 hours), described as **Developer-plan base limits**; the free-plan numbers were not confirmed and the real per-account limits are on the account's limits page ([Groq](https://console.groq.com/docs/rate-limits)). At 28,800 s/day a 1-hour meeting is 12.5 % of the daily audio, shared with commands. Long meeting days would hit the limit, so a local fallback (Moonshine measured at 2.2–2.6 s per command on this laptop, slower but viable for batches) is needed.

## 5. Consent and law

India has no specific recording law; a participant's own recording is described as not criminal but open to civil privacy claims (privacy is a fundamental right under *Puttaswamy*, 2017) ([Wikipedia](https://en.wikipedia.org/wiki/Telephone_call_recording_laws), [LiveLaw](https://www.livelaw.in/phone-tapping-and-recording-of-a-phone-conversation-by-a-private-party-issues-relating-to-legality-and-admissibility)). The DPDP Act 2023's effect on transcribing other people was not covered by the sources read. Other participants may be in two-party-consent places. Proposal: off by default, a visible indicator while on, an optional "I'm taking AI notes" line the owner can paste, never auto-on for calls marked private.

## 6. Proposed phases (not approved)

| Phase | Scope | Gate |
|---|---|---|
| M0 | WASAPI loopback probe + measure: CPU, RAM, echo/duplication when the speakers leak into the mic | Clean two-stream capture of a real call |
| M1 | Transcript (cloud STT, chunks), "me vs others", sidebar live view | 30-minute real meeting transcribed |
| M2 | Summary, decisions, action items, reminders | Owner rates 3 real meetings useful |
| M3 | Diarization of the others (community-1 ONNX) if needed | Speaker labels right on a 3-person call |
| M4 | Q&A over past meetings; Document Studio export | — |

## 7. Owner decisions

1. Automatic start in every meeting, or only when told?
2. Cloud STT allowed for meeting audio?
3. Keep audio ever, or text only?

## Verification log (2026-12-11)

Re-read at source. Corrected: Granola "uses default devices" (not on the page; replaced with its own advice); pyannote "much better than 3.1" now shown with the card's mixed numbers; Groq limits marked as Developer-plan base limits; WASAPI loopback facts added from Microsoft Learn.

## Sources

https://learn.microsoft.com/en-us/windows/win32/coreaudio/loopback-recording · https://console.groq.com/docs/rate-limits · https://docs.granola.ai/help-center/taking-notes/transcription · https://www.granola.ai/blog/why-granola-doesnt-use-a-bot · https://huggingface.co/pyannote/speaker-diarization-community-1 · https://en.wikipedia.org/wiki/Telephone_call_recording_laws
