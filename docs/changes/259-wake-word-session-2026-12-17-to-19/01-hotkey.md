# `src-tauri/src/hotkey.rs`: the Copilot key's double press

PR 1, commit "Copilot key: ignore its second press right after a call".

## What was wrong

On this laptop the Copilot key reaches NEXUS as two presses. In the owner's log of 2026-12-17, every "calling" from
the Copilot key was followed 0.40-0.76 s later by a "canceling", with nothing said in between. The first press
opened a listening turn; the second closed it straight away. To the owner the key looked broken: the orb flashed and
disappeared.

The file already had the opposite guard, `ignore_call_after_cancel` (a call right after a cancel is ignored). There
was nothing for a cancel right after a call.

## What the change does

- **`LAST_CALL`**: a new `parking_lot::Mutex<Option<Instant>>`, set to now whenever the call key starts a capture (in
  `dispatch_pressed`, next to `CALL_DOWN`).
- **`CANCEL_AFTER_CALL_MS = 800`**: above the slowest double press seen (0.76 s), below a deliberate second press.
- **`ignore_cancel_after_call(since_ms, had_speech) -> bool`**: pure. It ignores the cancel only if nothing was said
  (`!had_speech`) and the last call was less than 800 ms ago. With no call yet (`None`) it never ignores.
- **A new match arm in `dispatch_pressed`**, before the normal `Press::Cancel` arm. It applies only when all of these
  hold:
  - the call key was pressed (`is_call_key`);
  - a capture is running (`state.capturing`);
  - NEXUS is not speaking (`!state.speaking`);
  - no request is in flight (`!state.has_request`);
  - `ignore_cancel_after_call(LAST_CALL elapsed, stt_capture_had_speech())` is true.

  It then only logs `hotkey (…) → ignored: it just called, this is the same press counted twice`.

## What did not change

- A press while capturing, after speech was heard, still cancels.
- A press while NEXUS speaks still cuts in and listens (`hotkey::decide`, change of 2026-12-15).
- A second press more than 0.8 s later still cancels, as the owner decided on 2026-12-18 ("Cancel, as now").

## Tests

- **`a_cancel_right_after_its_own_call_with_no_speech_is_the_same_press`:**
  - 440 ms, the real log value: ignored;
  - 799 ms: ignored;
  - 800 ms, the boundary: not ignored;
  - speech heard: not ignored;
  - no call yet: not ignored.
- **Deliberate break:** I removed the `!had_speech` check, and the test failed. Caught.

## Not checked

The double press was diagnosed from the log, and the owner confirmed they pressed the key. A fresh live Copilot press
on the new build was not recorded separately.
