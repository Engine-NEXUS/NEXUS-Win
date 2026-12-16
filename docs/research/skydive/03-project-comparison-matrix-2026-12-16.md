# 03: Comparison: Skydive vs the open-source clones vs NEXUS

✅ yes · 🟡 partial / preview / untested · ✗ no · ? not documented. Taken from READMEs and docs (see file 02); no source code was read.

## Basics

| Project | License | Stars (12-16) | Stack | Windows | macOS | Linux |
|---|---|---|---|---|---|---|
| **OpenAI Skydive** | proprietary | — | Swift + LiveKit WebRTC + Electron host | ✗ ("soon") | ✅ 26+ | ✗ |
| walidboulanouar/freefall | MIT | ~11.1k | Swift + Python brain | 🟡 unsigned MSI | ✅ 14+ | 🟡 |
| saadkamal/opensky | MIT | 1.4k | Electron | ✅ signed (no elevated windows) | ✅ notarized | ✅ X11, 🟡 Wayland |
| icodehq/icode-dive | Apache-2.0 | 441 | Go sidecar + Electron | ✅ | ✅ | ✅ |
| lymvista/DeskDive | MIT/Apache | 157 | **Rust**, 16 MB | 🟡 | 🟡 | ✅ X11 |
| Valen-Team/open-skydive | Apache-2.0 | 99 | Electron | 🟡 untested | 🟡 | ✅ X11 |
| Steelman-Labs/open-skydive | Apache-2.0 | 99 | Python + MLX | ✗ | ✅ Apple silicon | ✗ |
| zicojiao/opendive | MIT | 94 | Swift | ✗ | ✅ 14+ | ✗ |
| colonelpanic8/freefall | MIT | 46 | **Rust** (unofficial Skydive client) | ✅ | ✗ | ✅ |
| nafisfaysal/OpenSkydive | MIT | 38 | Swift | ✗ | ✅ 14+ | ✗ |
| weishuyue/SkydiveKit | MIT | 26 | **Rust + Tauri** | 🟡 unsigned | ✗ | ✗ |
| Abhishek764/opensky | MIT | 24 | Python engine + Electron | ✅ primary | 🟡 CLI only | 🟡 CLI only |
| wr-web/openskydive | Apache-2.0 | 9 | Python + Electron (+ LoRA models) | ✅ first-class | 🟡 | 🟡 |
| **NEXUS** | — | — | **Rust + Tauri v2** | ✅ primary | 🟡 code, untested live | 🟡 code, untested live |

## How each one sees and acts

| Project | Screen input | Accessibility tree | OCR | Input on Windows | Streams actions | Local fast commands |
|---|---|---|---|---|---|---|
| Skydive | **Continuous H.264 video** (~30 fps claimed) | ✅ AX | ? | — | ✅ | ? |
| freefall (walid) | Changed frames only; Live ≈1 fps | ✅ `#N` | ✗ | ? | ✅ per line | ✅ ~1 ms |
| opensky (saad) | Screenshots / Gemini Live ≈1 fps | 🟡 local "point to" | ✗ | ? | ? | ✅ 266 ms end to end |
| icode-dive | Active-window screenshot | ✗ | ✗ | ? | ? | ✗ |
| DeskDive | 5.7 ms capture (X11) | ? | ? | ? | ✅ | ? |
| open-skydive (Valen) | Screenshots | ✗ | ✅ Tesseract | ? | ✅ (cancelled by a new utterance) | ✗ |
| freefall (colonel) | H.264 to the real Skydive | ✗ on Windows | ✗ | enigo SendInput | (server) | ✅ `@ff` |
| SkydiveKit | Foreground client area | ✗ | ✅ **Windows OCR** | ? (Rust) | ✗, one action per frame | ✅ Rust parser |
| opensky (Abhishek) | mss 1280 px JPEG after settling | ✅ **UIA numbered list** | ✗ | pyautogui + pynput | ✅ | ✅ ~1 ms |
| openskydive (wr-web) | **dxcam DXGI** 1–30 fps + tile diff | ✗ (gap) | ✗ | **SendInput + WH_MOUSE_LL** | ✅ incremental JSON | ✅ |
| **NEXUS** | GDI BitBlt single frame (1.3–4.3 s to an answer); Gemini Live tool | ✅ **UIA (Ghost)** | ✅ **WinRT OCR** | UIA + shortcuts | ✗ | ✅ regex + 23 shortcuts |

## Voice

| Project | Wake word | ASR | Early / partial transcript | Talks back |
|---|---|---|---|---|
| Skydive | ✗ (shortcut) | Raw audio to the model | ✅ native | ✗ documented (return audio path exists) |
| freefall (walid) | ✗ push-to-talk | Parakeet / Canary / Whisper / cloud | ✅ partials | 🟡 optional |
| opensky (saad) | ✗ | whisper.cpp `:8178` | ✅ | ? |
| icode-dive | ✗ hold-to-talk | whisper.cpp | ? | 🟡 "agent voice" |
| DeskDive | ? | Gemini Live / Whisper | ✅ (Live) | ✅ Gemini audio |
| open-skydive (Valen) | ✗ | local 134 MB | ✅ stable clauses | ? |
| freefall (colonel) | ✅ **Zipformer KWS (tract-onnx)** | (server) | (server) | ? |
| opensky (Abhishek) | 🟡 "Sky" | **Parakeet TDT 0.6B v3** ~0.1 s | ✅ re-run on resume | ? |
| openskydive (wr-web) | ✗ | SenseVoice / Paraformer + Silero | ✅ | ? |
| **NEXUS** | ✅ openWakeWord (2.0★) | Groq / Deepgram / Moonshine | 🟡 dictation-live branch | ✅ **5 engines, 10 personas** |

## Safety and integrations

| Project | Confirm before send/delete/pay | Takeover on mouse move | `Esc` twice | Single-use / expiring approval | MCP server | Memory |
|---|---|---|---|---|---|---|
| Skydive | ✅ + Touch ID | ✅ | ✅ | ? | ✗ | ✅ SQLite + notes |
| freefall (walid) | ✅ | ✅ (Drive) | ✅ | ? | ✅ 8 tools | ✗ |
| opensky (saad) | ✅ Allow once | ✅ >6 px | ✅ (single Esc) | ? | ✗ | 4 exchanges |
| icode-dive | ✅ Confirm Pill | ? | ✅ | ✅ | ✗ | journal |
| DeskDive | ✅ local-only Confirm | ✅ | ✅ | ? | ✅ stdio | ? |
| open-skydive (Valen) | ✅ by default | ✅ | ✅ | Stop cancels approvals | ✅ | ✗ |
| freefall (colonel) | ✅ fail closed | ? | ✅ | ? | ✗ | ✗ |
| SkydiveKit | — | ✅ | 🟡 hold Esc | ✅ **120 s ticket** | ✗ | ✗ |
| opensky (Abhishek) | ✅ + named controls | ✅ >40 px + corner | ✅ | ✗ | ✗ | ✗ |
| openskydive (wr-web) | ✅ two tiers | ✅ >16 px | ✅ | request_id | ✗ | SQLite |
| **NEXUS** | ✅ Action Kernel + origin trust | 🟡 orb moves away from cursor; no Ghost takeover | ✗ | ✗ | ✅ `mcp_server.rs` (3 read tools) | ✅ encrypted memcore |

## Measured latency (each project's own claim and hardware; not comparable across projects)

| What | Number | Source |
|---|---|---|
| Skydive stimulus → first click | 502 ms | 36Kr blind test |
| Clones stimulus → first click | >1 s | 36Kr |
| Local "scroll down", end of speech → pixels | 266 ms | saadkamal/opensky (M3 Max) |
| UIA press vs mouse click | 9 ms vs 365 ms | Abhishek764/opensky |
| Label click vs OCR vs VLM | 65 / 88 / 2,490 ms | nafisfaysal (M4 Pro) |
| Qwen3-VL 2B pointing | 1.14 s, 7/7 | saadkamal via 36Kr |
| Gemini Live, end of speech → first action | 1.16–1.31 s | saadkamal via 36Kr |
| Screen capture 1080p | 5.74 ms p50 | DeskDive (X11, 4090) |
| L2 LoRA DSL call | 218–304 ms | wr-web (vLLM) |
| Parakeet short command (CPU) | ~0.1 s | Abhishek764 |
| NEXUS screen Q&A | 1.3–4.3 s | NEXUS docs |
| NEXUS Edge TTS time to first audio | 189–871 ms | NEXUS docs |
