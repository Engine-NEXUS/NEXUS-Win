# `src-tauri/src/lazy_stt.rs`: keep the local speech engine warm while Groq refuses

PR 1, commit "Wake word: stop uncalled wakes, keep real calls when no check can run".

## What was wrong

`lazy_stt.rs` starts the local speech engine (the Moonshine Python sidecar on port 39217) when needed and kills it
after `STT_IDLE_TIMEOUT` with no requests, to save about 300 MB of memory.

When Groq refuses for its daily cap (100 requests on the owner's key), every wake check runs on this local engine.
The owner's log of 2026-12-17, 00:46-00:51 shows what happened:

1. The engine was killed while idle.
2. The next "Nexus" found it cold.
3. Starting it took about 4.5 s, longer than the check's wait.
4. The check timed out, and the real call was refused.

## What the change does

- **`idle_kill_due(idle, ghost_session_active, cloud_limited)`** has a new third input. It now returns true only
  when all of these hold:
  - no Ghost session is running;
  - Groq is not refusing;
  - the engine has been idle longer than the timeout.
- **`check_stt_idle`** passes `crate::stt::cloud_stt_limited()`. That is true for 30 minutes after Groq's last 429
  reply, or until the retry time Groq gave (`stt_cloud_limited_until`, change of 2026-12-15).

Once Groq answers again, the old rule comes back and the engine is freed as before.

## Related changes in other files

- `wakeword_oww.rs` also calls `ensure_stt_running()` when a candidate is suppressed while the local path is in use,
  so the next call finds the engine warm.
- The check gives the local engine 2.5 s instead of 1.2 s (see [04-wakeword_oww.md](04-wakeword_oww.md)).

## Tests

- **`test_idle_kill_waits_for_ghost_session_to_end`:** updated to the new signature; the old behaviour is unchanged.
- **New `the_local_engine_stays_warm_while_the_cloud_check_is_used_up`:** with Groq refusing, the engine is kept;
  with Groq answering, it is freed.

## Not checked

- **Memory cost:** about 300 MB stays in use for as long as Groq refuses, at most the rest of a day. This stays
  inside the 600-700 MB budget, because the engine was already counted in it.
- **The deliberate break for this rule was not run.** The session record says so; the earlier fixes A/B/C/D had
  their breaks run.
