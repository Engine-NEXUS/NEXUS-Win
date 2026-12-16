# 251: A local vision model can point at a control before the cloud is asked (2026-12-16)

Source: phase P3 of `docs/features/250-skydive-parity-plan.md`. Builds on change 250. The prompt, request and reply
parser come from saadkamal/opensky (MIT, row in `THIRD_PARTY_NOTICES.md`).

## Change
- **`local_pointer.rs` (new):** asks a vision model on this computer, by default Qwen3-VL 2B through Ollama
  (`qwen3-vl:2b-instruct`), where a control is. It gets the cropped foreground window, at most 1280 px on the long
  side, as JPEG.
  - Uses upstream's prompt, word for word, and its request: `think: false`, temperature 0, 80 tokens.
  - Only an exact `[x,y]` or `[(x,y)]` on the 0..1000 grid is accepted. Anything else is a miss, never a guess: an
    explanation, a box, two points, a reply cut at the token limit (`done_reason` other than `stop`), or a number
    above 1000.
  - **Opt-in:** settings `localPointer` (default `false`), `localPointerModel` and `localPointerUrl` (default
    `http://127.0.0.1:11434`).
  - **The screen never leaves the computer:** `loopback_only` refuses any URL that is not 127.0.0.1, `::1` or
    localhost, including `127.0.0.1.evil.com`, a `user@` part and https to elsewhere. The client follows no
    redirects and uses no proxy.
- **`ghost_vision` (Ghost's screen fallback):** after the accessibility and OCR steps miss, the local pointer is asked
  first. Its point goes through the same cross-check as the cloud's (`let judge` → `ghost_locate::agree`) and the same
  click gate. If it is off, not running, has no point, or disagrees with OCR or accessibility, the cloud step runs as
  before. The receipt says which model found the control ("with the local vision model, checked against the
  screen").
- **`Host::local_point`:** in the app it reads the settings. The live test (`BareHost`) is on when
  `NEXUS_LOCAL_POINTER_MODEL` names a pulled model.

## Verify
- `local_pointer` tests (6): off by default; loopback-only URL table; request matches upstream; the strict reply
  parser (11 rejected forms, a cut-off reply refused); grid-to-pixel mapping stays inside the picture; nothing is sent
  when off or remote.
- `ghost_vision::gate_order_tests` now also pin that the local model is asked before the cloud and that both go
  through the same cross-check.
- Full `cargo test --lib`: 4,161 passed, 0 failed.

## Not done / not run
- **Accuracy and speed not measured:** Ollama is not installed on the owner laptop. Once it is (`ollama pull
  qwen3-vl:2b-instruct`), `ghost_vision::live_probe::local_pointer_on_image` scores the model on the canvas fixture
  image, and P3's target is p50 under 1.5 s with 7 of 10 correct.
- The fixture's labels are also found by OCR, so in a real Ghost run the local model is only reached for icons and
  graphics without readable text. A fixture with icon-only buttons would test that case better.
- Not run by voice in the app.
