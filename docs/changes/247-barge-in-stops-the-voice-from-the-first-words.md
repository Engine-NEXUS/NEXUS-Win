# 247: A barge-in stop word stops the voice from the first words, not after the batch transcript (2026-12-14)

Source: R4 of `docs/research/voice-duplex/01-how-gemini-chatgpt-listen-and-talk-vs-nexus-2026-12-14.md`.

## Problem
Talking over NEXUS ducks the voice to 25 %. It stopped only after the 400 ms endpoint, the batch Groq transcription and
`barge_classify` (estimated 0.9 to 1.5 s, not measured). The streaming recogniser (`stt_stream.rs`) was used for captions
only and was switched off while NEXUS speaks.

## Change
- `stt_stream::Gates.barge` / `plan_for`: a barge capture may stream while NEXUS speaks, using the warm local speech server (or
  `localSttOnly`), or the owner's Deepgram key only when captions are also on. Never Groq progressive requests; never in a
  meeting or Ghost hot mic. Normal turns keep their gates (still silent while NEXUS speaks).
- `barge_classify::early_stop(partial, spoken)`: true only for an unmistakable stop (`StopOnly`: "stop", "wait", "hold on",
  "be quiet", ...) in at most 6 words; echo handling is the existing `classify`. Replies, commands and "resume" wait for the final transcript.
- `wakeword_oww::barge_early_partial`: on such a partial, once per capture, `request_barge_in("barge-stop-early")`, un-duck, `tts:stop`.
  The final `StopOnly` path later finds nothing left to stop (the calls are idempotent). Partials of a barge capture are not
  shown as captions while NEXUS speaks (they are partly its own echo).
- Hidden off switch `bargeEarlyStop` (default on). Without a streaming server nothing changes.

## Verify
New tests: `barge_classify` early-stop table, `stt_stream` barge plan gates; 37 tests in `stt_stream` and `barge_classify` pass.

## Not done / not run
- Not run live; nothing measured. It only helps an owner whose local speech server is already warm (the default is Groq, which has no streaming), so most turns are unchanged. Starting the local server for this was deliberately not added (RAM).
- A partial can be wrong ("stop" that the final transcript shows was not a stop): the voice is already cut and cannot be resumed (the final `Resume` path unducks nothing). Hence only stop words qualify.
- Replies and commands ("yes", "open notepad") still wait for the final transcript; using the partial for early intent is not built.
