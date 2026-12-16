# 233 — Fixes from the feature ranking (2026-12-06)

A live test of every feature ([ratings page](https://claude.ai/artifact/2a5XDRi2eHYWwxaZZWW5bt), private) found the faults below. The plan came from Opus 5.5 (read-only); each cause was checked in the code before it was fixed.

| Fault | Cause | Fix | Proof |
|---|---|---|---|
| Crash at every Windows sign-out | On `WM_ENDSESSION` tao ends its event loop, then panics ("cannot move state from Destroyed") on the next message and the process aborts | `lib.rs`: leave with `cleanup_before_exit` and `process::exit(0)` at `RunEvent::Exit`, after the existing restores | Simulated sign-out on the test copy: old build exit 0xC0000409 with the panic in the log, fixed build exit 0 |
| Tray Quit did nothing | `ExitRequested` was always prevented, which also blocked `app.exit(0)` | Prevent only when `code` is `None` (last window closed) | Unit test; not tried by hand |
| Voice forget never forgot | Stored key `my_favourite_colour`, forget looked for `favourite_colour` | `memory::forget_candidates` / `forget_spoken`: exact keys with and without `my_`, "that", a trailing "is value"; never a substring | Live: three phrasings and "my dog is Rex" forgotten, recall then empty |
| 3,099 km for "Charminar from Hyderabad airport" | The origin was geocoded alone, top hit only | `open_routing`: five candidates, the one nearest the other end wins, and a far pair in different countries is refused | Live: 18 km, 24 min |
| Hand mode said "on" then failed | Reply spoken before the camera opens | "Starting hand mode" | Live |
| GitHub watcher log hid the cause | `e.to_string()` only | Transport errors keep their whole chain, retry in 60 s without counting as GitHub failing, a success is logged. **My earlier claim that it never succeeded was wrong**: successes were never logged | Unit tests |
| Features gate failed | `pauseMediaWhileSpeaking` had no row | Row added in the Voice group | Gate passes |

## Checks
9 rules broken on purpose, all caught. Library suite 3,900 passed, 0 failed (the agent-hook tests that open terminal windows were skipped); frontend 1,409 passed; every quality gate passes. The earlier 29 spoken commands were repeated on the fixed build with no new fault.

## Not done
Not in the daily copy until it is rebuilt. Not committed. Camera tracking, a real tray Quit and a real sign-out are untested. The wake model still missed 2 of 7 calls (needs recordings).
