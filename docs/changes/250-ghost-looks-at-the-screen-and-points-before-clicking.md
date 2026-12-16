# 250: Ghost looks at the screen when the accessibility tree has no such name, and points before it clicks (2026-12-16)

Source: phase P2 of `docs/features/250-skydive-parity-plan.md`. Builds on change 249. The OCR matcher is copied from
SkydiveKit (MIT, row in `THIRD_PARTY_NOTICES.md`); the cross-check is new.

## Change
- **`ghost_center::run_query`:** when `desktop_control::resolve` finds no control by that name (`Unavailable`),
  a plain spoken name now goes to `ghost_vision::fallback_click`. A learned control, an expected id, or a name inside a
  panel still must match exactly. Previously Ghost stopped with "No matching accessible control is available."
- **`ghost_vision.rs` (new), cheapest signal first:**
  1. a looser name match over the window's interactive elements, which have rects (`screen::list_actionables` +
     `mouse::score_name`, starts-with or better, risky names skipped);
  2. Windows OCR on the window, SkydiveKit's exact whole-label matcher;
  3. the cloud vision model (`vision::locate_with_fallback`). This runs only with a key, and only after
     `capture_block_reason` allows the window to be sent. Its point must agree with the other signals
     (`ghost_locate::agree`):
     - when the label is written on screen, the point must be within half the text box's size of it;
     - when the label is an accessible element elsewhere, or a differently named small control is under the point,
       NEXUS refuses;
     - when nothing else saw the label, the click is reported as "where the vision model says it is" and never as
       verified.

  At any step, a tie or a second match refuses ("I see X in 2 places") instead of guessing. A sensitive or
  unidentified window is never captured.
- **The click gate (every fallback click):**
  - A single-use ticket (`ghost_ticket`, change 249) is bound to the frame.
  - The floor rule runs: no Send, Delete or Pay control may be under the point (`desktop_native::names_at`).
  - The pointer ring (`ghost::point_at_target`, previously dead code) shows for 400 ms.
  - A fresh capture must match the frame near the target. Tiles that were already moving in two captures 150 ms
    apart are skipped (`ghost_locate::busy_regions`: clock, video, the orb).
  - The foreground window must be unchanged.
  - The press itself (`click_at_checked`) re-checks the window and the floor rule, and Esc twice or a stop can still
    cancel it.
  - Afterwards the screen is watched for 800 ms. If it reacted and another signal corroborated the target, the
    receipt is Verified; otherwise it is Unconfirmed, and a compound task stops there.
- **`ocr::recognize_bgra` (new):** word-level OCR of a frame NEXUS already captured, so OCR and the drift check use
  the same frame. Images above the engine limit are scaled down, not refused.
- **`screen_context::collect_target_blocking` (new):** the same probes for callers already on a blocking thread.
- **Cloud call:** runs on a short-lived thread with its own runtime and a fresh HTTP client, so it never blocks or
  re-enters the app's runtime from Ghost's blocking thread.
- **Timing:** `ghost_fallback_click` lines in `ghost-timing.jsonl` record `how`, `corroborated`, `reacted`,
  `busy_tiles`, `lookup_ms`, `locate_ms`, `dispatch_ms` and `total_ms`.

## Verify
- New tests:
  - `ghost_locate` (7): the 2 upstream matcher tests adapted, mentions, unique pick, size-scaled tolerance, the
    agreement table, busy tiles.
  - `ghost_vision::gate_order_tests` (2), which pin the order: sensitive check before capture → accessibility → OCR →
    vetting → cloud → agreement; floor rule → ring → drift → window → press, plus floor rule and stop again at the
    press.
- `ghost_ticket` (13), `ghost_center` (5), `ghost::tests` (17) and `screen_context` (21) pass.
- Full `cargo test --lib`: 4,155 passed, 0 failed.
- Live probes in `ghost_vision::live_probe`, all ignored by default:
  - `locate_label_in_the_foreground_window`: read-only; reports which local signal finds a label in the window in front.
  - `ocr_on_image`: OCR on an image file; no screen is captured.
  - `click_labels_on_a_fixture`: clicks. It runs the real fallback through `BareHost`, and only while a fixture page is
    in front.
- New fixture `docs/testing/desktop-control/canvas-fixture.html`: buttons drawn on a canvas, so the accessibility tree
  cannot see them. "Next" appears twice and there is a "Delete".
- **Offline OCR run (2026-12-16):** the fixture rendered by headless Edge at 960×480, then `ocr_on_image`.
  - Play, Shuffle and Leaderboard: 1 match each, at the button centre.
  - Next: 2 matches, so Ghost refuses the tie.
  - Delete: `is_risky_target`, so Ghost refuses before looking.
  - OCR took 155–200 ms per pass (debug build).
  - A full 1440×785 browser window took 1.0–1.3 s in the debug build: the PNG encode/decode path is the cost.
    SkydiveKit's `SoftwareBitmap::CreateCopyFromBuffer` route would skip it.
- `ghost_vision` takes a `Host` (capture with exclusion, cloud call, ring). The app passes `AppHost`; the live click test
  passes `BareHost`. Linking the app-side pieces into a unit-test binary made it fail to load
  (`STATUS_ENTRYPOINT_NOT_FOUND`, because the test binary has no app manifest).

## Live run (2026-12-16, owner away, 2880×1800 at 200 %, debug build)
`click_labels_on_a_fixture` on `canvas-fixture.html` in Edge, through `BareHost` (no ring, no cloud model):
- **First run: every click refused** with "The pointer moved before I could click".
  - The test binary was not DPI aware. The app is: Tauri sets per-monitor v2 at startup, so the test now does the
    same.
  - Separately, enigo maps a pixel to the 0..65535 range by its edge, not its centre, so at 200 % some targets land
    1 px short (for example 1248 → 1247).
  - **Fixed in `mouse::move_eased`:** when the glide ends off target, one tagged SendInput (`move_exact`) lands on the
    pixel centre using SkydiveKit's `absolute`. This applies to every NEXUS glide, not only the fallback.
- **Before that fix:**
  - 10 of 13 clicks were made, with no wrong clicks.
  - The 3 misses were refusals. Two were "The screen changed while I was pointing", when an opening Edge window or
    another app's window really did change the screen. One was the off-by-one arrival.
- **After the fix:**
  - **10 of 10** clicks (Play, Shuffle and Leaderboard in rotation), each **Verified**: OCR found the button and the
    page redrew "Clicked: …".
  - "Next" was refused (2 places). "Delete" was refused before looking.
  - P2's target was 8 of 10 with 0 wrong clicks: **met** on the canvas fixture.
- **Speed:**
  - 7.6 s per click at first. Then OCR moved to `SoftwareBitmap::CreateCopyFromBuffer` (SkydiveKit's route, no PNG
    round trip): offline OCR went from 155–200 ms to 87–98 ms, and a live click to **5.5 s**.
  - About 1.6 s of each click is deliberate: glide, 400 ms ring, reaction watch.
  - The rest is mostly pixel loops over the 2880×1570 frame (scaling it for OCR, busy tiles, drift), which are slow in
    a debug build. A release build was not measured.
- If the window in front was not the fixture, the clicks were skipped. One run lost the foreground to another
  window and skipped 6.

## Not done / not run
- **Not run in the app.** The ring, capture exclusion and the cloud vision step (with its agreement check) run only in
  the app (`AppHost`). Paint was not tried. Re-rate "Vision-grounded click" (2.5 now) after a spoken Ghost run in the
  app.
- Primary monitor only, like the rest of NEXUS's capture. A window on a second monitor gets "I couldn't identify the
  foreground window".
- `WDA_EXCLUDEFROMCAPTURE` is toggled around each capture, but BitBlt does not always honour it. When the orb
  animates, its tiles are skipped as busy; if it sits right on the target, the drift check refuses.
- The vision step still sends the whole primary monitor (the existing `locate_with_fallback` capture), not the
  cropped window.
- Risky targets are still refused rather than asked about by voice. That is the next step on top of the ring.
