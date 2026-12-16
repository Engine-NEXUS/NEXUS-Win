# 01 — How NEXUS Identifies the Admin Today (Codebase Audit, 2026-12-11)

This document audits **every mechanism** in the `Engine-NEXUS/WINDOWS` codebase (`src-tauri/src/` and `server/worker/src/`) that identifies an Administrator or Owner, separates **shipped code** from **fail-closed foundations** and **unbuilt specs**, and documents three critical gaps verified directly in source.

---

## 1. High-Level Identity Map

NEXUS splits "admin" into five distinct trust boundaries rather than one monolithic role:

```mermaid
flowchart TB
    subgraph LocalOwner["1. Local Owner Laptop (Shipped)"]
        CF["Cargo Features: owner-laptop + admin-brain"]
        REG["Windows Registry: BIOS + MachineGuid SHA-256"]
        AJ["%APPDATA%/com.nexus.assistant/admin.json"]
        CF --> LG["laptop_gate::is_owner_laptop()"]
        REG --> LG
        LG --> AC["admin_config::is_admin()"]
        AJ --> AC
        AC --> BRAIN["Qwen2.5-0.5B Local Brain (127.0.0.1:39219)"]
        LG --> COPILOT["Copilot Key Hook (VK_F23)"]
    end

    subgraph VoiceLock["2. Local Voice Lock (Shipped)"]
        MIC["16 kHz Mono Capture"] --> FBANK["80-bin Kaldi Log-Mel Filterbank"]
        FBANK --> WES["WeSpeaker ResNet34 ONNX (256-d, SHA-256 pinned)"]
        WES --> COS["Max Cosine vs Encrypted voice_profile.json (τ=0.45)"]
        COS --> TO["TurnOwnership: Verified / Uncertain / Rejected / Unenrolled"]
    end

    subgraph AdminCeremony["3. Cross-Device Admin Ceremony (Fail-Closed)"]
        STT["Native STT Receiver"] -->|1-use 60s proof| CAP["admin_privilege::NativeCapture"]
        STT -->|Exact raw text| PARSE["admin_privilege::parse_command()"]
        TO -->|register_voice| CER["admin_ceremony::evaluate()"]
        CAM["face_scores() -> None (UNBUILT)"] --> CER
        CER -->|BothFactors AND <=10s| SESS["admin_privilege::Session (15m max / 5m idle)"]
    end

    subgraph WorkerAdmin["4. Cloudflare Worker Admin Plane (Shipped)"]
        REQ["HTTPS /v1/admin/*"] --> BEARER["Authorization: Bearer NEXUS_ADMIN_IDENTITY_TOKEN"]
        BEARER -->|Constant-time XOR compare| D1["D1: profiles / devices / entitlements / events"]
    end

    subgraph RemoteGate["5. Remote Channels (Shipped)"]
        TG["Telegram Bot Poll"] -->|msg.chat.id == telegramChatId| ALLOW["center::remote_allows()"]
        WH["Local Webhook 127.0.0.1:39220"] -->|32-byte Keychain Bearer| ORCH["Orchestrator"]
    end
```

---

## 2. Mechanism 1: Owner-Laptop Hardware & Build-Time Gate

**Files:** `src-tauri/src/laptop_gate.rs`, `src-tauri/src/admin_config.rs`, `src-tauri/src/hotkey.rs`, `docs/changes/220-owner-laptop-copilot-button-wakeup.md`  
**Status:** **Shipped & active**

NEXUS protects owner-only laptop features (the Qwen2.5-0.5B local brain and the Windows `VK_F23` Copilot button wake hook) with two layered gates:

1. **Compile-time Cargo features (`admin-brain`, `owner-laptop`):**
   - `admin_config::is_admin()` returns `false` unconditionally unless compiled with `--features admin-brain`.
   - `laptop_gate::is_owner_laptop()` returns `false` unconditionally unless compiled on Windows with `--features owner-laptop`.
   - Per Change 220, local builds check the personal marker file `%USERPROFILE%\.nexus\owner-laptop` automatically (`scripts/contributor-cli.mjs`), while distribution builds (`package`) omit `owner-laptop` so contributor/family packages never include the hook or admin constants.
2. **Runtime hardware fingerprint (`laptop_gate.rs:17-114`):**
   - Reads Windows Registry keys under `HKEY_LOCAL_MACHINE`:
     - `HARDWARE\DESCRIPTION\System\BIOS` -> `SystemManufacturer`, `SystemProductName`
     - `SOFTWARE\Microsoft\Cryptography` -> `MachineGuid`
   - Computes `SHA-256("<SystemManufacturer>|<SystemProductName>|<MachineGuid>")` (trimmed) via `compute_fingerprint()` and performs case-insensitive comparison against the compile-time pinned hex digest `OWNER_LAPTOP_FINGERPRINT` (`39f492563238db325f875f66c8bc4264e47347a09a9b53dc7386cc62acbfcd5a`).
   - Cached for process lifetime in `OnceLock<bool>`.
3. **Runtime `admin.json` configuration (`admin_config.rs:20-108`):**
   - Checks `%APPDATA%/com.nexus.assistant/admin.json` (or dev fallback `server/admin/admin_config.json`).
   - Requires `is_admin: true` AND `brain_enabled: true` (and `owner_laptop != false` when `owner-laptop` feature is active).
   - Controls local brain port (`39219`), model (`qwen2.5-0.5b-instruct-q4_k_m.gguf`), `retrain_threshold` (`50`), and `min_confidence` (`0.90`, clamped via `brain_floor()` in `orchestrator.rs:654`).

**Strengths & Limits:**
- **Strength:** Prevents an accidental family/contributor install or copied binary from enabling the Copilot key hook or local brain on another PC.
- **Limit:** BIOS strings and `MachineGuid` are readable registry identifiers, **not** cryptographic hardware attestation (e.g., TPM 2.0 `AK`/`EK` or FIDO2). A user with local admin rights or modified binary can spoof or patch the check — an explicitly accepted boundary in NEXUS docs.

---

## 3. Mechanism 2: Local Voice Lock & Speaker Embedding Engine

**Files:** `src-tauri/src/speaker_embed.rs`, `src-tauri/src/voice_profile.rs`, `src-tauri/src/wakeword_oww.rs`, `docs/testing/runs/speaker-phrase-probe-20261122.md`  
**Status:** **Shipped**

Originally drafted using `openWakeWord`'s speech embedding (`embedding_model.onnx`), testing revealed that the wake embedding model accepted 99–100% of 2,000 non-owner speakers (`speaker_embed.rs:3-4`). NEXUS replaced it with **WeSpeaker ResNet34**.

### Technical Pipeline
1. **Model & Integrity Check (`speaker_embed.rs:16-34, 174-186`):**
   - Model: `wespeaker_en_voxceleb_resnet34.onnx` (`MODEL_ID = "wespeaker-voxceleb-resnet34"`, `DIM = 256`).
   - Enforces an exact **SHA-256 checksum** (`5ef208a9...fe94`) before loading into `ort::session::Session` (2 intra-threads); mismatched or missing files are refused.
2. **Audio Window & Feature Front-End (`speaker_embed.rs:38-154`):**
   - Selects the most energetic segment between `0.5 s` (`MIN_SAMPLES = 8,000`) and `8.0 s` (`MAX_SAMPLES = 128,000`) at 16 kHz mono, rejecting non-finite or out-of-range (`|s| > 1.0`) samples.
   - Extracts a Kaldi-compatible **80-bin log-mel filterbank** (25 ms frame, 10 ms shift, 512-pt FFT, `0.97` pre-emphasis, Povey-like `sin^1.7` / `0.5 - 0.5 cos` raised-cosine window to `0.85` power, per-utterance cepstral/mean normalization).
   - Runs ONNX inference and L2-normalizes the 256-dimensional output vector.
3. **Encrypted Profile Storage & Scoring (`voice_profile.rs:29-200`):**
   - Stored in `voice_profile.json` encrypted with AEAD (`memcore::crypto`) under a dedicated OS-keyring key (`voice_profile_data_key_v1`) separate from the conversation memory key so wiping memory does not break Voice Lock.
   - Holds up to `MAX_ENROLLMENT_VECTORS = 40` unit embeddings (minimum `3` clips to enroll), `DEFAULT_THRESHOLD = 0.45`, and `TURN_REVIEW_MARGIN = 0.10`.
   - `verify_turn_audio()` (`wakeword_oww.rs:5337-5388`) returns `TurnOwnership`:
     - `Verified` (above threshold),
     - `Uncertain` (within review margin / infrastructure error),
     - `Rejected` (ambient/non-owner audio),
     - `Unenrolled` (Voice Lock off or no profile).

### Measured Reality (`speaker-phrase-probe-20261122.md`)
Owner-operated offline probes on wake-phrase clips (442 older clips across 6 sessions + 362 Session A clips on a new mic; 5-clip enrollment; 2,000 real Speech Commands impostors + 4,400 synthetic Piper impostors saying the wake phrase) measured:

| Enrollment -> Test | Impostor Corpus | Measured EER | Owner Rejected at 1% FAR |
|---|---|---|---|
| Older sessions (6 runs) -> Session A | 2,000 real people (other words) | `1.9% – 6.0%` | `7.7% – 56.9%` |
| Older sessions (6 runs) -> Session A | 4,400 synthetic voices (same phrase) | `19.5% – 49.1%` | `58.6% – 100%` |
| Session A -> Older sessions | 2,000 real people (other words) | `1.1%` | `1.1%` |
| Session A -> Older sessions | 4,400 synthetic voices (same phrase) | `11.6%` | `47.5%` |

**Conclusion recorded in NEXUS:** 1–2s wake clips degrade sharply across mics/rooms and against text-matched impostors; voice alone cannot safely grant Admin access.

---

## 4. Mechanism 3: Cross-Device Administrator Biometric Ceremony & Policy Gate

**Files:** `src-tauri/src/admin_privilege.rs`, `src-tauri/src/admin_ceremony.rs`, `src-tauri/src/orchestrator.rs`, `src-tauri/src/wakeword_oww.rs`, `docs/features/143-administrator-review-access.md`, `docs/features/145-administrator-control-implementation.md`  
**Status:** **Partial foundation, Fail-Closed (Session Opener Disabled)**

Designed so the Administrator can walk up to *another* user's NEXUS laptop, authenticate with **voice AND face** (no spoken challenge per 2026-11-22 revision), and run repository/PR analysis sent to the user sidebar or paired admin laptop.

### How the Ceremony Pipeline Works in Code
1. **Strict Command Grammar & Raw Bypass (`admin_privilege.rs:263-393`, `wakeword_oww.rs:4918-4920`):**
   - Recognizes explicit session control phrases (`"Start administrator session"`, `"Open admin session"`, `"Admin access"`, `"End admin session"`, `"Administrator session status"`) and explicit review destinations (`"to my laptop"`, `"to the user sidebar"`, etc.).
   - Rejects unsupported admin requests (e.g., `"revoke administrator access"`, `"admin send the user's files"`, `../.env`) locally as `AdminCommand::Unsupported` so cloud LLMs never interpret them.
   - Bypasses phonetic mishearing normalization (`normalize_phonetic_mishearings`) when `parse_command(&raw_text).is_some()`.
2. **Native Capture Provenance (`admin_privilege.rs:20-73`):**
   - Only Rust's microphone/STT receiver (`wakeword_oww.rs:4561, 5038`) can call `register_captured_turn(session, text)`.
   - Stores at most `MAX_CAPTURE_PROOFS = 8` entries with `CAPTURE_PROOF_TTL = 60 s`.
   - `orchestrator.rs:1159-1161` consumes the proof (`consume_captured_turn`) by exact `(session, text)` match (single-use; cleared on cancel via `invalidate_captured_turns()`). A WebView `turn_context` alone cannot forge a captured turn.
3. **Voice & Face Ceremony (`admin_ceremony.rs:20-191`):**
   - Rust STT registers voice evidence via `admin_ceremony::register_voice(session, verified, score)` (`VOICE_TTL = 60 s`, max 8 entries).
   - `evaluate(voice, face, now)` enforces **AND** semantics:
     - `FaceEvidence::Checked { matched, live, at }` requires `similarity >= 0.363` (`FACE_SIMILARITY_MIN`, OpenCV SFace default — unmeasured placeholder) **and** `liveness >= 0.90` (`FACE_LIVENESS_MIN`), finite floats (`NaN` fails closed).
     - `voice.verified` must be `true`.
     - **Simultaneity window:** `|voice.at - face_at| <= 10 s` (`EVIDENCE_WINDOW`), and the older timestamp must be `<= 20 s` old (`EVIDENCE_WINDOW * 2`).
     - Returns an opaque `BothFactors { _private: () }` token — the **only** type accepted by `admin_privilege::open_session(&proof)`.
   - **Anti-Brute-Force Lockout (`Attempts`):** 3 consecutive failures lock the ceremony for `15 min`; `10` failures within `24 h` permanently disable it (`Gate::Disabled`) until re-enabled.
   - **Uniform Refusal (`orchestrator.rs:1179`):** Every `Outcome::Refused` or `Outcome::Locked` speaks the identical phrase `"Not recognised."` — never leaking whether voice or face failed.
4. **Session & Policy Limits (`admin_privilege.rs:11-125, 396-435`):**
   - `SESSION_MAX = 15 min`, `SESSION_IDLE = 5 min`.
   - Policy checks (`review_allowed`) do **not** extend `last_action`.
   - `Capability::ReviewExport` requires both `paired_laptop == true` and per-session `export_approved == true`.

### Three Critical Gaps Found in Current Code
1. **Face Verifier Unimplemented (`admin_ceremony.rs:155`):** `fn face_scores() -> Option<FaceScores> { None }` hardcodes `FaceEvidence::Unavailable`, so `admin_ceremony::begin` always returns `Outcome::NotSetUp` in production.
2. **Pre-STT Voice Lock Drops Visiting Admins (`wakeword_oww.rs:4702-4770`):**
   - `verify_turn_audio()` checks audio against the *device owner's* `voice_profile.json` **before** calling Groq STT.
   - When `read_speaker_verification()` is `true`, any turn where `ownership != TurnOwnership::Verified` hits `continue;` (`Outcome::OwnerHold`) at line 4769 — **without ever transcribing the audio**.
   - Therefore, on any laptop where the device user enabled Voice Lock, an Administrator speaking `"Start administrator session"` is dropped as non-owner ambient noise before `parse_command` or `register_voice` can execute! (Feature 143 noted this requirement: *"this candidate branch must be added at capture time"* — it is still unbuilt.)
3. **No Paired Export / Action Execution (`orchestrator.rs:1192`):** Calls `review_allowed(&command, captured.as_ref(), false)` with `paired_laptop` hardcoded to `false` and speaks refusal lines only; no review executor or paired-laptop encrypted relay exists yet.

---

## 5. Mechanism 4: Cloudflare Worker Admin Control Plane & Device Identity

**Files:** `server/worker/src/admin.ts`, `server/worker/src/identity.ts`, `server/worker/src/route_auth.ts`, `server/worker/src/index.ts`, `src-tauri/src/identity_state.rs`  
**Status:** **Shipped** (Worker routes + Rust client claim/poll flows; remote deployment runbook in Change 71)

Controls **which laptops may consume Cloudflare Workers AI & OAuth/credential routes** (Feature 88):

1. **Admin Identification (`admin.ts:17-31`, `index.ts:1989-1990`):**
   - All `/v1/admin/*` endpoints check `adminAuth(request, env)` against the Worker secret `env.NEXUS_ADMIN_IDENTITY_TOKEN` passed as `Authorization: Bearer <token>`.
   - Uses a constant-time XOR comparison loop padded to `max(a.length, b.length)` so neither token length nor prefix bytes leak via timing.
   - Fails closed (`false` -> HTTP `401`) if `NEXUS_ADMIN_IDENTITY_TOKEN` is unset.
2. **Admin Capabilities (`admin.ts:49-229`):**
   - `GET /v1/admin/profiles/pending`, `GET /v1/admin/profiles/list`, `GET /v1/admin/profiles/events`
   - `POST /v1/admin/profiles/approve`, `suspend`, `revoke` (cascades to revoke all active devices and delete `oauth_tokens` rows in D1)
   - `POST /v1/admin/devices/revoke`, `POST /v1/admin/entitlements/set`
   - Every mutation writes an audit row to `profile_events`.
3. **Client Device Identity vs. Admin (`identity.ts`, `route_auth.ts`, `identity_state.rs`):**
   - Ordinary laptops call `POST /v1/profiles/claim` -> receive Worker-issued `profile_id`, `device_id`, and a one-time `device_token`.
   - D1 stores only the **SHA-256 hash** of `device_token`; the laptop keeps the raw token in the OS keyring (`auth_vault`, service `"device_token"`).
   - Authenticated routes validate `Authorization: Bearer`, `X-Nexus-Profile-Id`, and `X-Nexus-Device-Id` via `timingSafeEqualHex(sha256Hex(token), device.device_token_hash)`.
   - Crucially, a laptop's approved device token grants **usage entitlement** only — it **never** grants `/v1/admin/*` authority or cross-device Administrator access.

---

## 6. Mechanism 5: Remote Phone Gate (Telegram) & Local Webhook Auth

**Files:** `src-tauri/src/telegram.rs`, `src-tauri/src/webhook.rs`  
**Status:** **Shipped**

1. **Telegram Owner Gate (`telegram.rs:26-34, 167-250`):**
   - Long-polls Telegram using a bot token from `auth_vault` (`"telegram"` service) — requires no public IP/port.
   - Identifies the owner strictly by numeric Telegram `chat.id` matched against `telegramChatId` in `settings.json`.
   - Unknown chats receive **complete silence** (not even an error reply, preventing probing/oracles).
   - Owner messages pass through `gate(text)` -> `center::remote_allows(&intent)` (blocks laptop-only destructive/app-closing actions and blocks `mcp_confirm`, `flows::live`, `github_execute`, `resume_compound` from remote confirmation).
2. **Local Webhook Listener (`webhook.rs:1-55`):**
   - Binds strictly to `127.0.0.1:39220` (never `0.0.0.0`).
   - Authenticates callers with a 32-byte OS-CSPRNG hex bearer token (`ring::rand::SystemRandom`) stored in the OS keyring (`auth_vault` `"webhook"` service) to prevent untrusted local processes or browser DNS-rebinding attacks from triggering assistant actions.

---

## Summary Table: Current Verification Strength per Threat

| Threat | Mechanism Tested | Outcome Today |
|---|---|---|
| Family laptop accidentally runs Copilot key or local brain | `laptop_gate.rs` + Cargo features | **Blocked** cleanly |
| WebView XSS / prompt injection tries `"open admin session"` | `admin_privilege::NativeCapture` + `parse_command` | **Blocked** (requires Rust STT proof) |
| Stranger tries to claim `/v1/admin/*` on Worker | `admin.ts::adminAuth` | **Blocked** (`NEXUS_ADMIN_IDENTITY_TOKEN` constant-time check) |
| Stranger messages NEXUS Telegram bot | `telegram.rs` `msg.chat.id != owner` | **Ignored silently** |
| Local admin tries cross-device `"Start admin session"` | `admin_ceremony::begin` | **Fail-closed (`NotSetUp`)** — no face verifier, plus Voice Lock drops non-owner audio pre-STT |
| Same-phrase synthetic voice spoofs short wake check | `speaker-phrase-probe-20261122.md` | **Vulnerable (11.6–49.1% EER)** if voice were ever used alone |

---

## Sources (Internal Verified Files)

* [src-tauri/src/laptop_gate.rs](../../../src-tauri/src/laptop_gate.rs)
* [src-tauri/src/admin_config.rs](../../../src-tauri/src/admin_config.rs)
* [src-tauri/src/admin_privilege.rs](../../../src-tauri/src/admin_privilege.rs)
* [src-tauri/src/admin_ceremony.rs](../../../src-tauri/src/admin_ceremony.rs)
* [src-tauri/src/speaker_embed.rs](../../../src-tauri/src/speaker_embed.rs)
* [src-tauri/src/voice_profile.rs](../../../src-tauri/src/voice_profile.rs)
* [src-tauri/src/wakeword_oww.rs](../../../src-tauri/src/wakeword_oww.rs)
* [src-tauri/src/orchestrator.rs](../../../src-tauri/src/orchestrator.rs)
* [src-tauri/src/identity_state.rs](../../../src-tauri/src/identity_state.rs)
* [src-tauri/src/telegram.rs](../../../src-tauri/src/telegram.rs)
* [src-tauri/src/webhook.rs](../../../src-tauri/src/webhook.rs)
* [server/worker/src/admin.ts](../../../server/worker/src/admin.ts)
* [server/worker/src/identity.ts](../../../server/worker/src/identity.ts)
* [server/worker/src/route_auth.ts](../../../server/worker/src/route_auth.ts)
* [server/worker/src/index.ts](../../../server/worker/src/index.ts)
* [docs/testing/runs/speaker-phrase-probe-20261122.md](../../testing/runs/speaker-phrase-probe-20261122.md)
* [docs/changes/220-owner-laptop-copilot-button-wakeup.md](../../changes/220-owner-laptop-copilot-button-wakeup.md)
* [docs/features/143-administrator-review-access.md](../../features/143-administrator-review-access.md)
* [docs/features/145-administrator-control-implementation.md](../../features/145-administrator-control-implementation.md)
