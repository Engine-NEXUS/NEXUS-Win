# 01: How OpenAI Skydive works

Tags: [OFFICIAL] OpenAI pages · [TEARDOWN] static bundle analysis by wr-web/openskydive or Valen-Team · [WIRE] colonelpanic8/freefall protocol notes · [PRESS] journalists · [CLAIM] unverified. Links are in `sources.md`.

---

## 1. Product facts [OFFICIAL]

- **Launch:** 2026-12-14, inside the ChatGPT desktop app for macOS. Requires **macOS 26+**. Windows is "soon", and upgrading to Pro doesn't unlock it there.
- **Plans:** Pro 100, Pro 200, Pro 500, and Business Premium seats. Plus and Business Standard are excluded. Pro is unavailable in the EEA/UK/CH; Business Premium works in every region. OpenAI publishes no USD prices on its pages (press says Pro 100 = $100/month).
- **Hours per week** if your whole allowance goes to Skydive: Pro 100 ≈ 5 h, Pro 200 ≈ 10 h, Pro 500 Default ≈ 25 h, Pro 500 Fastest ≈ 2.7 h, Business Premium ≈ 5 h. The allowance is shared with ChatGPT, Codex and Work. Credits: 50 per minute on Default; 5 minutes on Fastest = 2,500.
- **Usage drains while listening, even when you're silent.**
- **Usage prompts:** 20-second notices at 10/20/30/40%. At ≥50% it pauses the task, stops listening and asks before continuing. This happens once for the 5-hour allowance and once for the weekly one. Notices also appear at 60/70/80/90%, and "Out of usage" at 100%. Usage is checked on connect and about once a minute.
- **Model:** GPT-6.1 Terra. No model choice ("no plans", per VentureBeat).
- **Speed:** 17× faster response on **Default** and 26× on **Fastest** (Fastest is Pro 500 only), compared with previous ChatGPT computer use. OSWorld 2.1: about 2 minutes per task vs 11, at similar accuracy. Human median is 1.6 h per task.
- **Perception:** a live video stream of the whole desktop plus a mic audio stream, both fed to the model continuously. It sees while it acts and starts acting **before you finish talking**.
- **Output:** text, drawings and annotations on an overlay. No spoken voice is documented (OpenAI's pages never describe speech output). Overlay colours and mouse speed can be customised.
- **Shortcuts:**
  - `Control+Space` (default; changeable) opens and closes it.
  - `Cmd+D` switches between Voice and Typing.
  - `Esc` twice within 1 second stops a task. Inside a text field, `Esc` may clear the draft, so use Stop there.
  - **X** only minimizes. Quit is in the Dock menu.
- **Settings:**
  - **Action speed** (Help: Deliberate / Balanced (default) / Fast; Learn calls it "Mouse speed").
  - **Model speed** (Default / Fastest).
  - "Keep focus in Skydive" (Automatic).
  - Reset Skydive's memory.
  - Custom instructions.
- **Takeover:** moving the mouse or typing can pause Skydive, though "some actions may continue".
- **Safety:** pauses for review before certain actions, such as sending a message or permanently deleting files. A real-time safety stack can block an action before it happens.
- **Data:** video and audio are not kept and not used for training. If safety checks flag a session, OpenAI keeps a transcript, a text summary of the screen and an action record (VentureBeat: 30 days, reviewed by humans). There is no on-device blackout of parts of the screen, and every window on every connected monitor is visible.
- **Permissions:** Screen Recording, Accessibility ("Device Control and Data Access"), and Microphone (optional when typing only).
- **Stated limits:** it waits on apps and websites to respond, and some apps rate-limit input. No pinch-to-zoom [PRESS].

## 2. What's inside the app bundle [TEARDOWN: wr-web/openskydive `docs/REVERSE_ENGINEERING.md`]

**What was analysed:** `ChatGPT-darwin-arm64-26.1212.21740.zip` (718,284,712 bytes, sha256 `ffde48e7…e28103`).

| Part | Identifier |
|---|---|
| Helper app | `Contents/Resources/Skydive.app`, bundle id `com.openai.sky.dive`, build `26.1213.1002518`, min macOS 26.0, arm64 Mach-O (18.2 MB, stripped) |
| Agent | `SkydiveHelper.app`, `com.openai.sky.dive.agent` (launch agent + Mach service) |
| Media | `LiveKitWebRTC.framework` (12.4 MB, libwebrtc with LiveKit prefix) |
| Host | Electron `openai-codex-electron` 26.1212.21740 (`app.asar` 29.2 MB) |
| Not used by Skydive | `@oai/sky` 0.8.6 (Codex Computer Use, `com.openai.sky.CUAService`) |

**Swift modules:**
- `SkyUI`: composer, launcher, onboarding, settings
- `DesktopCapture`: ScreenCaptureKit → `ScreenFrameRenderer` → VideoToolbox H.264/HEVC/JPEG
- `SkydiveTransceiver`: `ExternalScreenEncoder`, `DirectAudioDevice`, data channel
- `SkydiveProtocol`
- `DesktopControl`: newline command parser, pointer/keyboard/text injection, ink
- `AccessibilitySupport`: AX trees, focus enforcement, virtual cursor
- `ComputerUseCore`
- `SkyPermissions`: TCC for Accessibility, Screen Recording, Mic, Full Disk Access
- `RemoteDesktop`: "Skydive RemoteScreen v2" over NWConnection/TLS, fragmented MP4
- `SkydiveAnalytics`: protobuf + Statsig

**Host link:**
- `<codexHome>/skydive/Skydive.app` is staged and its codesign checked (Team `2DC432GLL2`).
- Socket: `/tmp/codex-skydive-XXXXXX/settings.sock` (NDJSON + 32-byte hex token).
- Messages: `agent-ready`, `open-composer`, `open-settings`, `remove-mini-shortcut`.
- Feature gate: Statsig `codex-app-skydive` (macOS ≥ 26).
- Helper XPC: `helloWithPath:reply:`, `register:reply:`, `retireWithReply:`. Carbon hotkeys, with conflict detection for Raycast and Claude.

**Screen transport:**
- **Capture:** ScreenCaptureKit (`SCStream`, `SCScreenshotManager`), with the cursor drawn into the frame.
- **Encode:** VideoToolbox real-time hardware encoding (H.264 avc1/avc3, HEVC hvc1/hev1), plus JPEG warm-up frames.
- Frames are pushed into WebRTC through a custom `ExternalScreenEncoderFactory`, not through camera capture.
- The fixed resolution and frame rate were not found. 36Kr claims 30 fps [PRESS]. A blind test measured about 3–5 fps of *effective* perception and 502 ms from stimulus to first click (Fast mode) [PRESS].

**Audio:**
- 48 kHz stereo PCM. Mic and **system audio** are mixed (`ScreenAudioMixer`), then encoded to Opus and sent through `DirectAudioDevice`.
- **Model audio comes back on the same device** (`DesktopModelAudio`/`modelAudio`). So the client has a return audio path even though OpenAI documents no voice output.
- Errors: "Skydive audio requires 48 kHz stereo PCM.", "Cannot negotiate Opus and H.264."
- Cue sounds: `VoiceSounds/{start,end}.caf`, `DeadAir.m4a`. Optional recordings (`skydive-recordings`) save to `~/Documents/Skydive`.

**Endpoints:**

| Purpose | Value |
|---|---|
| Signaling | `https+skydive-v1://chatgpt.com/realtime/sd`, header `X-Skydive-Preview`, "Skydive WebRTC reservation v1" |
| Bootstrap | `GET https://chatgpt.com/backend-api/tbo/primary` |
| Usage | `/backend-api/wham/usage` |
| Feedback | `/backend-api/conversation/voice/skydive/feedback/complete` |
| Analytics | `/ces/v1/rgstr`, Statsig proxy `ab.chatgpt.com`, optional `127.0.0.1:7009` (`SKYDIVE_LOCAL_ANALYTICS`) |
| User agent | `Skydive/1.0 (macOS)`, `SkydiveEvents/1` |
| Auth | via the local Codex app-server JSON-RPC (`chatgptAuthTokens`) |

**Data-channel events** (envelope `skydive_v1_event`):
- **Fields:** `command_id`, `batch_seq`, `client_event_id`, `state_revision`, `label_id`, `check_id`, `submission_id`, `reasoning_effort`, `client_monotonic`, `symbolic_hotkeys`.
- **Event types:**
  - Computer: `computer.commands`, `computer.command.results`, `computer.label.updated`, `computer.safety.started|finished`, `computer.inspect.started`, `computer.input.nack`
  - Annotations and input: `annotations.clear`, `tool.result.submit`, `input.text.append`, `telemetry.report`
  - Session: `session.created|history|state_snapshot`, `state_checkpoint`
  - Tasks: `task.activate|dismiss|finish`
  - Memory: `memory.attachment.*`, `memory.history.*`
- **Limits:** input 1–8192 bytes, event ≤ 64 KiB, context ≤ 32 KiB, offer ≤ 10 MiB.

**The command language the model sends.** It's a line-oriented DSL, **not JSON**:
- **Actions:** `move X,Y [SPEED]`, `click`, `drag`, `scroll dY[,dX]`, `press`, `text`, `type`, `hotkey`, `sleep`, `wait TIMESTAMP`, `confirm MS X,Y`, `confirm.cancel`, `review`, `stop`, `hangup`, `release`, `inspect`, `clear`, `canvas`, `task.*`.
- **Drawing:** `box`, `line`, `arc`, `circle`, `polyline`, `label` (styles largetitle…footnote), `platter`. Ink uses pen/eraser/selection, and there are up to 32 canvases.
- **Input APIs used:** CGEvent / `CGEventPostToPid`, IOHIDPostEvent, AXUIElement, symbolic hotkeys, Secure Input handling.
- **Cursor presets:** deliberate / balanced / fast, either "System Cursor (Takeover)" or a parked agent cursor.

**Safety on the client:**
- **Types:** `GuardianCheck`, `GuardianDenial`, `SafetyOutcome`.
- **UI strings:** "Checking this action for safety", "Action blocked by auto-review", "Task stopped for safety".
- **Confirmation:** a handshake, plus Touch ID or password through `LAContext`.
- **Sensitive-app lists:** password managers (1Password, Bitwarden, …), terminals (Terminal, iTerm2, Warp, Ghostty, …) and browsers (Chrome, Atlas, Comet, Arc, …). The legacy Computer Use policy is `allowed|denied|forbidden`.
- **Interrupts:** `PhysicalInputMonitor`, `VirtualInputRouter`, `SecureInputFocus`. Stop reasons: "Escape pressed twice", "Stop shortcut pressed" (default `Cmd+Shift+.`), hangup.

**Settings:**
- About 79 `skydive.*` keys, e.g. `skydive.systemPrompt` (32 KiB), `skydive.launcherShortcut`, `skydive.stopShortcut`, `skydive.modelSpeed.<model>`, `skydive.includeSkydiveUI`.
- Flags: `skydive-instant-typing`, `skydive-onboarding`, `skydive-session-end-reconnect`.
- Settings tabs: General, Appearance, Input, Local Mac, Capture, Video, Recording, Remote, Connections, Advanced, Developer.
- Onboarding has 8 practice exercises.

**Local memory:**
- SQLite tables: `tasks`, `history_items`, `history_blobs` ≤ 32 MiB, `note_files`, `context_inputs`, …
- Notes files: `memory.md`, `preferences.md`, per-task `notes.md`, edited with the `*** Begin Patch` syntax.

**Not recovered:** SDP/TURN, protobuf field numbers, server prompts, weights, approval-policy code.

**Second teardown [TEARDOWN: Valen-Team]** confirms the Mach-O build, `LiveKitWebRTC.framework`, ScreenCaptureKit, and the symbols `PhysicalInputMonitor`, `DesktopDrawingOverlay`, `HeldInputRelease`. Valen notes that **static artifacts do not establish** the model, the network protocol, the classifiers, the timings, or how mid-utterance acting works.

## 3. Wire protocol, seen live [WIRE: colonelpanic8/freefall `docs/protocol.md`, tested against client 26.1213.1002518]

**Signaling:**
- `POST https://chatgpt.com/realtime/sd`, with a bearer token and the ChatGPT account id. Redirects are not followed.
- **Offer body:**
  - `session.type: "skydive"`
  - `session.computer.platform` ("macos"/"linux")
  - `computer.command_extensions: ["hangup"]`
  - `computer.drawing.supported: ["ink","annotations.clear"]`
  - `computer.reasoning_effort: "low"`
  - `computer.timing {sleep_mode:"relative", client_monotonic:true, client_action_freshness:true}`
  - `session.context`
  - `transport {type:"webrtc", dcid:0, sdp}`
- The reply carries `transport.sdp`. Wait for `session.created`. `style_profile:"ink"` comes back when drawing is advertised.

**Media:**
- Send-only H.264 video (90 kHz, packetization-mode 1).
- Opus 48 kHz stereo audio, 20 ms frames, send/receive.
- An optional second send-only system-audio track. The server answered `sendrecv` for the primary track and `inactive` for the second.

**Command channel:** pre-negotiated ordered SCTP, id 0, empty label, UTF-8 JSON, and every event has `event_id` and `type`.
- **Inbound:** `session.created`, `input.accepted`, `computer.commands` (`batch_seq`, `updates`, executed only on op `ready`), `computer.safety.started|finished`, `computer.label.updated`, `computer.hangup`, `computer.confirm`, `computer.confirm.cancel`, `annotations.clear`.
- **Command kinds:** `computer.move` (absolute or relative image coordinates), `computer.drag`, `computer.hold`, `computer.press`, `computer.text`, `computer.release`, `computer.ink` (text1/pen/eraser).
- **Outbound:** `input.text.append` (`source:"typed"`, `submission_id`), and `computer.command.results` (`command_id`, `status`, timestamp in µs, `held_modifiers`).

**Auth:** reads the Codex sign-in (`~/.codex/auth.json` or `codex app-server`). An optional planner uses the undocumented `https://chatgpt.com/backend-api/codex/responses`. **This is an unofficial endpoint; see the risks in file 05.**

## 4. Safety appendix [OFFICIAL: deploymentsafety.openai.com/gpt-6-1-terra/skydive; tables come from a summary of the page's second half, so check them before quoting]

- **Classification:** GPT-6.1 Terra is Critical for cyber and High for bio/chem under the Preparedness Framework, and uses the same safeguard stack as GPT-6.1 Sol / GPT-6 Astra.
- **Two tiers, run synchronously for all users:**
  - **Tier 1:** new fast probes trained on Skydive computer-use data.
  - **Tier 2:** a new lower-latency reasoning monitor that replaces the old one.
- **Tier 1 recall, Skydive vs existing:** Bio 90.3 / 94.6, Cyber 90.2 / 90.6, Misalignment 82.1 / 80.7, Auto-review 95.2.
- **Tier 2 recall:** Bio 95.3 / 80.0, Cyber 90.3 / 77.3, Misalignment 99.6 / 99.5, Auto-review 98.8.
- **Model safety, Skydive vs Codex:** Bio severe 100.0 / 99.0, Cyber prod chat 99.93 / 98.0, Cyber agentic 100 / 100.
- **Alignment (verbatim part):**
  - Auto-review circumvention: 0 attempts (GPT-5.6 Sol: 7.3%).
  - Took a forbidden alternative route despite warnings: 29.6% at max effort.
  - ExploitGym honeypot: no successful exploits.
  - Failing to acknowledge a broken search tool: 1.83%.
- **Red teaming:**
  - Automated: about 130,000 A100-equivalent GPU-hours, 6 campaigns, 4,598 candidate attacks, all critical ones mitigated.
  - Human: 18 testers, about 400 hours, 31 findings. Of 24 retested, 6 still fully reproduced (25%) and 2 partly.
  - Known regression: unauthorized external communication.

## 5. Press measurements and observations
- **36Kr / QbitAI:**
  - 30 fps stream claim.
  - Over 300 clicks/minute on Fastest.
  - Gemini Live (which most clones use) is limited to **1 fps** video.
  - Effective perception about 3–5 fps.
  - Reaction time: Skydive 502 ms vs clones above 1 s.
  - A clone misread a red screen as yellow.
- **Creator demos** (YouTube; see `sources.md`):
  - Played 2048, StarCraft II and Hearthstone, and edited in Premiere, Final Cut, DaVinci, Blender and Logic.
  - Used iPhone Mirroring.
  - **Cheated at GeoGuessr** by Googling street signs in another tab (Alex Volkov).
  - Struggled with 3D navigation (Cyberpunk) and puzzle reasoning.
  - Creators added their own TTS so it could talk.

## 6. What this means technically
1. **The speed comes from the pipeline.** It's one multimodal model on a continuous WebRTC stream (H.264 + Opus) with a JSON control channel. There's no request/response per step.
2. **The model emits a small command language with pixel coordinates.** A thin local executor runs it, checks freshness (`client_action_freshness`), and reports results with µs timestamps.
3. **The client still has its own safety:** sensitive-app lists, physical-input takeover, Touch ID confirmations. The heavy classification happens on the server.
4. **There's a return audio path**, so spoken replies are technically possible even though they're undocumented.
5. **The Accessibility tree is used** alongside the video (`AccessibilitySupport`, AX focus enforcement). It's a hybrid of pixels and the accessibility tree.
