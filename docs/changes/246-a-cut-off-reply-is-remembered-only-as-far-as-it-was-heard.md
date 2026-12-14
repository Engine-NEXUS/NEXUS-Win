# 246: A cut-off reply is remembered only as far as it was heard (2026-12-14)

Source: R5 of `docs/research/voice-duplex/01-how-gemini-chatgpt-listen-and-talk-vs-nexus-2026-12-14.md` (plan 195 C4);
NEXUS's counterpart of OpenAI's `conversation.item.truncate`.

## Problem
When the owner talked over a reply and it was stopped, `conversation.jsonl` still held the whole reply, so the next
cloud prompt treated words the owner never heard as said ("as I told you...").

## Change
- `speech_sync::heard_text()` / pure `heard_text_of`: the words of the playing reply that had started, in order.
- `barge_stats::note_onset` keeps that text; `heard_at_onset()` returns it (the point where the owner started talking, not the later moment the voice actually stopped).
- `conversation::cut_response_to_heard` (pure) and `cut_last_response_to_heard`: the newest turn's response is cut after the last heard word and marked ` ...[cut off]`. Left unchanged when nothing was heard, everything was heard, the heard words are not the start of that response (a different line, e.g. an ack or a proactive alert), or the newest turn is older than 5 minutes.
- `wakeword_oww.rs`: `remember_only_what_was_heard` runs on the `StopOnly` and `StopAndRoute` barge outcomes, before the new request is processed. `Resume` (echo, filler) changes nothing.

## Verify
3 new tests (heard text across chunks, the cut rules, only a fresh newest turn is cut); 23 tests in conversation, speech_sync and barge_stats pass.

## Not done / not run
- Not run live. Only `conversation.jsonl` is cut; the raw `episodes.jsonl` log and the memory store keep the full reply.
- Matching is by words: a response stored truncated to 300 characters, or a reply whose spoken text differs from the stored one (name masking), is left whole rather than cut wrongly.
- A reply recorded after the barge (not before) is not found; the cut then does nothing.
