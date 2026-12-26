# 262: Spoken alarms (2026-12-22)

Owner asked for "set an alarm for this time" with the time box rolling from now to the alarm and the countdown shown.
Before this, NEXUS had spoken reminders and timers but deliberately ignored "set an alarm" (a test pinned it).

## What was built

- `voice_reminders.rs`: `Cmd::Alarm` and `Cmd::AlarmOff`.
  - Understood: "set an alarm for 7 am", "set a alarm for 7", "alarm for 7 am tomorrow", "set an alarm for tomorrow
    at 6", "set an alarm for 6 tomorrow morning", "set an alarm for 9 tonight", "set an alarm in 20 minutes",
    "set an alarm for 6 am for the gym" / "called school", "wake me up at 7", "wake me at 6:30 tomorrow".
    "Set an alarm" with no time: NEXUS asks for one.
  - A bare hour takes the next such time, except "wake me up at 7" and "... tomorrow", which mean the morning.
    NEXUS always says the time back ("Alarm set for 7 PM, sir.").
  - Stopping: "stop the alarm", "turn off the alarm", "snooze" (9 minutes). While one rings, a bare "stop", "ok",
    "I'm up", "five more minutes" also work (`parse_alarm_off`, checked first in `intent_parser` only while ringing).
    "Cancel the alarm" while ringing stops it. "Cancel the 7 am alarm", "what time is my alarm", "list my alarms".
  - Left alone: "open the alarm app", "the alarm is broken", "alarm clock", "set an alarm clock on amazon",
    "wake me up inside".
- `alarm_ring.rs` (new): when an alarm fires, a bell pattern (`wake_cue::alarm_samples`) plays every 2.5 s through the
  cue output, skips a beat while NEXUS speaks, and stops on "stop"/"snooze", Ctrl+Space or Esc twice
  (`hotkey::cancel_everything`), or by itself after one minute. In a meeting it does not ring; the alert waits as
  for any reminder. An alarm that came due while NEXUS was off is only said ("late"), not rung.
- The reminder roll draws alarms: kind `alarm` (`reminder.rs` KINDS), label "Alarm at" over the clock
  (`reminderModel.rollLabel`), pill "Alarm", chip beside the orb.

## Checked

- Rust: `voice_reminders:: alarm_ring:: reminder:: wake_cue:: intent_parser:: hotkey::` 328 passed. New tests cover
  the phrasings, the not-alarm sentences, stop/snooze with and without ringing, morning resolution, spoken lines,
  listing and cancelling, the full parser routing, and the ring's stop rules.
- Two deliberate breaks (no morning rule; bare "stop" counted with nothing ringing) each failed the tests.
- Frontend: reminderModel tests 20 passed, `tsc` clean.

## Live run in the isolated test copy (2026-12-22, owner's NEXUS stopped with permission, then restarted)

Sentences sent through the real `orchestrator_process` of the contributor build on its hidden desktop (quiet mode):

| Said | NEXUS answered |
|---|---|
| set an alarm for 7 am | Alarm set for 7 AM tomorrow, sir. (it was 7:38 PM) |
| wake me up at 6:30 tomorrow | Alarm set for 6:30 AM tomorrow, sir. |
| set an alarm | For what time, sir? Say: set an alarm for 7 am. |
| set an alarm in 1 minute | Alarm set for 1 minute from now, sir. |
| what alarms do I have | You have 3 alarms, sir. An alarm at 7:39 PM. An alarm at 6:30 AM. An alarm at 7 AM. |
| cancel the 7 am alarm | Cancelled the alarm, sir. |
| stop the alarm (nothing ringing) | No alarm is ringing, sir. |
| (one minute later) | `[ALARM] ringing`, "Sir, it's 7:39 PM. Your alarm.", the box and chip events sent |
| stop (bare, while ringing) | Alarm off, sir. (`[ALARM] ring stopped`) |
| five more minutes (while ringing) | first run: "Snoozed for 9 minutes" (wrong: fixed, the said number is used); after the fix: "Snoozed for 5 minutes, sir." |
| cancel all alarms | Cancelled 2 alarms, sir. |
| snooze (nothing ringing) | No alarm is ringing, sir. |

Second finding from the run: 8 rings in 18 s, none skipped while the alert was spoken. The ring now also checks
`tts::voice_rendering_now()` (set by the playback loop) and logs `[ALARM] beat N skipped`. Not confirmed: in the
re-run the alert's voice started only after the snooze, so there was nothing to pause for.

## Not checked

- **Not heard.** The test copy runs in quiet mode on a hidden desktop: the ring sound, its loudness at the owner's
  volume and the box drawn on a real screen were not seen or heard. The owner's daily copy does not have alarms yet
  (needs a rebuild).
- The ring pausing while NEXUS speaks (see above).
- The alarm list does not say "tomorrow" ("An alarm at 6:30 AM").
- The ring plays at the system volume (gain 0.85); a muted or very low system volume makes it quiet.
- No listening window opens while it rings: saying "stop" still needs the wake word or Ctrl+Space (Ctrl+Space alone
  stops it).
