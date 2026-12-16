# NEXUS Admin Access & Identification — Complete Research Suite (2026-12-11)

This suite explains **how NEXUS currently identifies the Administrator/Owner**, audits **what is shipped vs. fail-closed vs. blocked**, and synthesizes **open-source neural networks, zero-trust network stacks, real-world company/product architectures, and academic research papers** with full sources.

---

## Executive Summary

NEXUS does **not** use a single "admin login." Across the public desktop/Worker codebase (`Engine-NEXUS/WINDOWS`), administrative identity is split into **five separate mechanisms**, each protecting a different trust boundary:

| Mechanism | Where It Lives | How Admin Is Identified | Current Status (2026-12-11) |
|---|---|---|---|
| **1. Owner-Laptop Hardware Gate** | `src-tauri/src/laptop_gate.rs`, `admin_config.rs` | Compile-time Cargo features (`owner-laptop`, `admin-brain`) + SHA-256 of Windows Registry `SystemManufacturer \| SystemProductName \| MachineGuid` + `admin.json` | **Shipped & active** (gates Copilot hardware key + local Qwen 0.5B brain) |
| **2. Local Voice Lock (Owner Filter)** | `src-tauri/src/speaker_embed.rs`, `voice_profile.rs`, `wakeword_oww.rs` | `WeSpeaker ResNet34` ONNX (256-d cosine similarity against encrypted `voice_profile.json` via OS keyring) | **Shipped** (known limitation: 11.6–49.1% EER on short wake clips vs. same-phrase synthetic voices) |
| **3. Cross-Device Admin Biometric Ceremony** | `src-tauri/src/admin_ceremony.rs`, `admin_privilege.rs`, `orchestrator.rs` | Spoken grammar + 1-use 60s Rust `NativeCapture` proof + simultaneous `VoiceEvidence` **AND** `FaceEvidence` inside 10s (`EVIDENCE_WINDOW`) | **Fail-closed / Blocked** (`face_scores()` returns `None` -> `NotSetUp`; pre-STT Voice Lock drops non-owner audio on other laptops) |
| **4. Cloudflare Worker Admin Plane** | `server/worker/src/admin.ts`, `index.ts` | Static secret `NEXUS_ADMIN_IDENTITY_TOKEN` in `Authorization: Bearer` compared via constant-time XOR loop | **Shipped** (gates `/v1/admin/*` profile approval, suspension, revocation, entitlements) |
| **5. Remote Phone Gate & Local Webhook** | `src-tauri/src/telegram.rs`, `webhook.rs` | Telegram `msg.chat.id == telegramChatId` (silent drop for others) + `center::remote_allows`; localhost `127.0.0.1:39220` + 32-byte CSPRNG bearer token | **Shipped** |

> **Scope note:** Home-server owner/developer web-panel controls live in the separate private `nexus-admin` repository and are documented inside that private repository only, in accordance with repository separation rules.

---

## Core Findings from Research

### 1. Why No Major Company Trusts Voice or 2D Webcam Face Alone for Admin Access
* **NIST SP 800-63B-4** explicitly mandates: *"Biometric comparison based on voice SHALL NOT be used"* for conforming authentication, and biometrics *"SHALL only be used as part of multi-factor authentication with a physical authenticator."*
* **Google Android Biometric Tiers (CDD)** classify biometrics by **Spoof Acceptance Rate (SAR)** and **False Acceptance Rate (FAR)**: only **Class 3 (Strong)** (`SAR <= 7%`, `FAR <= 1/50,000`) can unlock cryptographic keys. Voice and standard 2D RGB webcam face match fall into **Class 1/2 (Weak/Convenience)** and are barred from releasing keys.
* **Apple Face ID** (`< 1 in 1,000,000` random FAR) and **Microsoft Windows Hello Enhanced Sign-in Security (ESS)** do **not** run on plain 2D webcams: Apple projects >30,000 IR dots via TrueDepth into the hardware-isolated Secure Enclave (`sepOS`); Microsoft requires illuminated **IR cameras** plus **TPM 2.0 + VBS**.
* **Amazon Alexa Voice ID** and **Google Assistant Voice Match (GE2E)** identify household speakers for personalization, **not** silent admin elevation — sensitive actions (locks, purchases) require an explicit spoken PIN/confirmation code or app confirmation.

### 2. What Open-Source Biometrics & Networks Prove
* **Voice & Anti-Spoofing (`ASVspoof 5`, `WeSpeaker`, `3D-Speaker`):** While `WeSpeaker ResNet34` hits `< 1%` EER on clean matched VoxCeleb benchmarks, cross-domain datasets (`CN-Celeb` ~6.49% EER) and NEXUS's own `speaker-phrase-probe-20261122.md` show **2–10x** degradation across rooms/mics, and up to **11.6–49.1% EER** on short 1–2s wake clips against same-phrase synthetic voices. Even top `ASVspoof 5` `Wav2Vec2`/`WavLM` + `AASIST` countermeasures struggle with unseen TTS/codec-degraded audio (`YourTTS` A28 up to 16.10% EER).
* **Face & PAD (`YuNet`, `SFace`, `AdaFace`, `MiniFASNet`, `FLIP`):** Commercial licensing separates `OpenCV Zoo YuNet + SFace` (**Apache-2.0**, LFW `99.40%–99.60%`) and `Silent-Face-Anti-Spoofing / MiniFASNet` (**Apache-2.0**) from `InsightFace` (`buffalo_l`) and `AdaFace` (code permissive, **weights non-commercial by default**). Cross-camera PAD remains hard (~10–14% ACER cross-dataset in Liu et al. CVPR 2018), requiring ensembles (e.g., `MiniFASNet` + `rPPG` + lip-sync `SyncNet`/`AVFF` + vision-language DG like `FLIP`).
* **Zero-Trust Admin Networks (`Tailscale`, `Headscale`, `Teleport`, `Cloudflare Access`, `SPIFFE/SPIRE`):** Industry infrastructure never identifies an admin purely by local biometric guesswork or static machine Registry hashes. Instead, it separates:
  1. **Cryptographic possession** (FIDO2/WebAuthn passkey, TPM-attested key, or SPIRE SVID),
  2. **Step-up freshness** (Tailscale SSH **Check Mode** forcing fresh IdP/MFA re-auth, or Teleport short-lived certificates), and
  3. **Edge/API signed assertions** (Cloudflare Access `RS256` JWTs verified against `/cdn-cgi/access/certs`).

### 3. Critical Architectural Risks Discovered in NEXUS Today
1. **Pre-STT Voice Lock Blocker (`wakeword_oww.rs:4718–4770`):** If the target laptop has Voice Lock enabled for its device user, `verify_turn_audio` drops an unfamiliar speaker's audio *before* Groq transcription runs (`Outcome::OwnerHold`). As a result, a visiting Administrator cannot even trigger `"Start administrator session"` on a Voice-Locked laptop!
2. **Removal of Fresh Spoken Challenge (2026-11-22 Revision):** Feature 143 moved to *"voice and face only, with no fresh spoken challenge."* Because a single screen-played video of the Administrator contains both voice and face, removing challenge freshness places heavy weight on unbuilt audio-visual liveness (lip-sync, screen-reflection, replay detection) over standard 2D laptop webcams.
3. **Static Registry Fingerprint (`laptop_gate.rs`):** Hashing BIOS strings + Windows `MachineGuid` is effective as an accidental-feature-leakage guard across family laptops, not as cryptographic hardware attestation (unlike TPM 2.0 / FIDO2 / SPIRE).

---

## Documents in This Suite

| # | File | What It Covers |
|---|---|---|
| **01** | [01-how-nexus-identifies-admin-codebase-audit.md](01-how-nexus-identifies-admin-codebase-audit.md) | Complete line-verified audit of all 5 admin identification layers in `Engine-NEXUS/WINDOWS`, exact trust boundaries, data flows, and code gaps |
| **02** | [02-open-source-networks-and-identity-stacks.md](02-open-source-networks-and-identity-stacks.md) | Deep research on open-source neural networks (voice, face, PAD, AV-fusion), open-source voice assistants (OVOS, Home Assistant), and open-source Zero Trust networks (Tailscale/Headscale, Teleport, SPIFFE/SPIRE, OpenZiti, Cloudflare Access) |
| **03** | [03-company-and-product-admin-identification-case-studies.md](03-company-and-product-admin-identification-case-studies.md) | How Apple, Microsoft, Google, Amazon, Cloudflare, Tailscale, Teleport, and FIDO2/Passkeys identify admins/owners and enforce security boundaries |
| **04** | [04-academic-research-papers-and-standards-synthesis.md](04-academic-research-papers-and-standards-synthesis.md) | Peer-reviewed research papers, standards (`NIST SP 800-63B-4`, `ISO 30107-3`, `NIST SP 800-207`, `Android CDD`), template inversion literature, and prioritized engineering roadmap for NEXUS |

---

## Related Internal Docs

* Earlier 9-doc research suite (2026-10-19): [../admin-privilege/README.md](../admin-privilege/README.md)
* Product contract & 2026-11-22 revision: [../../features/143-administrator-review-access.md](../../features/143-administrator-review-access.md)
* Build plan & trust-boundary gates: [../../features/145-administrator-control-implementation.md](../../features/145-administrator-control-implementation.md)
* Worker identity & admin control plane (Feature 88): [../worker-identity/01-admin-gated-worker-identity-and-byok-architecture-2026-10-03.md](../worker-identity/01-admin-gated-worker-identity-and-byok-architecture-2026-10-03.md)
* Owner-laptop Copilot hardware gate (Change 220): [../../changes/220-owner-laptop-copilot-button-wakeup.md](../../changes/220-owner-laptop-copilot-button-wakeup.md)
* Measured speaker-probe results (2026-11-22): [../../testing/runs/speaker-phrase-probe-20261122.md](../../testing/runs/speaker-phrase-probe-20261122.md)
