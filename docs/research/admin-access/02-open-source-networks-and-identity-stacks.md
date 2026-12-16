# 02 — Open-Source Neural Networks, Voice Assistants & Zero-Trust Identity Networks

This document researches the **open-source ecosystem** across both meanings of "open-source network":
1. **Part A — Open-Source Neural Networks & Biometric Stacks** (speaker verification, voice anti-spoofing, face detection/recognition, face liveness/PAD, audio-visual fusion, and open-source voice assistants).
2. **Part B — Open-Source Zero-Trust Networking & Admin Access Systems** (Tailscale/Headscale, Teleport, SPIFFE/SPIRE, OpenZiti, Cloudflare Access/Tunnel, Keycloak + OPA).

---

## Part A: Open-Source Biometric Neural Networks & Voice Stacks

### 1. Speaker Verification Networks (Who Is Speaking?)

| Network / Toolkit | Architecture & Features | Benchmark Performance | Code License | Weights License & Commercial Fit |
|---|---|---|---|---|
| **WeSpeaker** (`wenet-e2e/wespeaker`) *(used in NEXUS)* | ResNet34 / ResNet152 / ResNet293, ECAPA-TDNN, CAM++, RepVGG; AAM-Softmax / large-margin fine-tuning; Cosine & PLDA + AS-Norm; official ONNX export | `ECAPA512+LM+AS-Norm`: **0.957%** EER (VoxCeleb1-O); `ResNet34+LM+AS-Norm`: **0.723%** EER; `ResNet293`: **0.447%** EER; `CN-Celeb`: **6.49%** EER | **Apache-2.0** | Pretrained VoxCeleb models follow VoxCeleb **CC-BY 4.0** (verify per model card) — **commercial-friendly with attribution** |
| **sherpa-onnx** (`k2-fsa/sherpa-onnx`) *(used in NEXUS)* | C++/Rust/ONNX Runtime packaging of WeSpeaker & 3D-Speaker ONNX models (no Python runtime needed) | Inherits underlying WeSpeaker / 3D-Speaker ONNX model accuracy | **Apache-2.0** | **Check per model card** (supports Apache-2.0 / CC-BY 4.0 exports) |
| **SpeechBrain** (`speechbrain/spkrec-ecapa-voxceleb`) | ECAPA-TDNN (TDNN + Squeeze-and-Excitation + Res2Net channels) | **0.80%** EER (VoxCeleb1-O with s-norm), **0.90%** without s-norm | **Apache-2.0** | PyTorch-first (requires ONNX export for Rust `ort`) |
| **3D-Speaker / FunASR** (`alibaba-damo-academy/3D-Speaker`) | CAM++ acoustic embeddings + multimodal audio/visual/semantic diarization (RFB-Net + TalkNet + CurricularFace) | Trained on 10k-speaker multi-device/multi-distance/multi-dialect corpus | **Apache-2.0** | **Best reference for multi-device acoustic + visual fusion** |

**Key lesson for NEXUS:** NEXUS already ships `wespeaker_en_voxceleb_resnet34.onnx` via `ort` (`speaker_embed.rs`). Its `11.6–49.1%` EER failure in `speaker-phrase-probe-20261122.md` was **not** because WeSpeaker ResNet34 is broken in general — it is because single short wake clips (1–2s) compared across microphones against text-matched impostors hit the cross-domain ceiling seen in `CN-Celeb` (`6.49%`) and `NIST SRE16` (`6.6%`). Mitigations proven in WeSpeaker/IDLAB recipes are **per-device calibration**, **top-K Adaptive Score Normalization (AS-Norm)**, and **longer 3–4s continuous speech windows**.

---

### 2. Audio Anti-Spoofing & Deepfake Detection Networks (Is the Voice Live?)

| Network / Toolkit | Mechanism | Benchmark Reality (`ASVspoof 5`) | Practical Fit for Local Desktop |
|---|---|---|---|
| **AASIST** (`clovaai/aasist`) | Raw-waveform heterogeneous stacking graph attention network across spectral and temporal domains | Strong on ASVspoof 2019/2021 LA, but collapses on crowdsourced/unseen `ASVspoof 5` baselines (**> 29% EER**, `minDCF > 0.7`) without SSL pretraining | Lightweight enough for CPU ONNX, **cannot catch unseen TTS clones reliably alone** |
| **Wav2Vec2 / WavLM + AASIST** | Self-supervised transformer acoustic front-end feeding AASIST graph backend | Top open-condition `ASVspoof 5` ensembles reach **2.59% EER / 0.0750 minDCF**, yet still fail on outliers (e.g., `YourTTS` A28 **16.10% EER**, `Malacopula` adversarial attacks **~5%**, narrowband Speex-8k/MP3+Encodec degradation) | Heavy (hundreds of MB RAM/weights); exceeds NEXUS idle RAM budget if kept warm |
| **SASV / Joint ASV+CM Fusion** (`ASVspoof 5 Track 2`) | Fuses speaker identity score + countermeasure spoof score (`a-DCF` / `t-EER`) | Best fused systems reach **~2–4% t-EER** in-element; organizers conclude single integrated models underperform two-branch fusion | Confirms NEXUS should fuse scores rather than rely on a single threshold |

**Critical takeaway:** Even the best 2024–2025 open-source voice anti-spoofing networks still fail at 2–16% on novel voice clones and codec-compressed laptop microphones. **Audio-only anti-spoofing cannot replace multimodal liveness.**

---

### 3. Face Detection, Recognition & Anti-Spoofing (PAD) Networks

| Component | Open-Source Project | Accuracy / Benchmark | Code License | Model Weights License (Ship Gate!) |
|---|---|---|---|---|
| **Face Detector** | **OpenCV Zoo YuNet** (`opencv/opencv_zoo`) | WIDER Face val AP: **0.834 Easy / 0.824 Medium / 0.708 Hard**; ~338 KB ONNX + 5 landmarks | **MIT / Apache-2.0** | **Permissive (Commercial-OK)** |
| **Face Embedder** | **OpenCV Zoo SFace** (`opencv/opencv_zoo`) | LFW **99.40%–99.60%** (cosine threshold `0.363`), CALFW 93.95%, CFP-FP 94.80%, ~36.9 MB ONNX | **Apache-2.0** | **Apache-2.0 (Commercial-OK)** |
| **Face Embedder (High Acc)** | **InsightFace** (`buffalo_l` / `ArcFace R50`) | ~99.8% LFW class, 512-d | **MIT** (code only) | **Non-commercial research only** (requires paid InsightFace license to ship commercially) |
| **Face Embedder (Low-Qual)** | **AdaFace** (`mk-minchul/AdaFace`) | ~99.1%–99.3%+ LFW; quality-adaptive margin excels on blurry/low-res webcams | Open source | **Non-commercial by default** (MSU Technologies license required for commercial use) |
| **Passive Face PAD** | **Silent-Face-Anti-Spoofing / MiniFASNet** (`minivision-ai/Silent-Face-Anti-Spoofing`) | Dual-scale `MiniFASNetV1SE` + `MiniFASNetV2` (`80x80` crop + Fourier spectrum auxiliary supervision) | **Apache-2.0** | **Apache-2.0 (Commercial-OK)**; ONNX inference wrappers available (e.g., `yakhyo/face-anti-spoofing`) |
| **Domain-Generalized PAD** | **SSAN** (`wangzhuo2019/SSAN`, CVPR 2022) & **FLIP** (`koushiksrivats/FLIP`, ICCV 2023) | Disentangles domain style from liveness (`SSAN`) or uses CLIP vision-language prompting (`FLIP`) for cross-camera generalization | Research repos | Must verify weights & VRAM/CPU cost (CLIP-based `FLIP` is much heavier than `MiniFASNet`) |
| **Audio-Visual Sync & Consistency** | **SyncNet**, **POI-Forensics** (`grip-unina/poi-forensics`, CVPRW 2023), **AVFF** (`arXiv:2406.02951`) | `AVFF`: **98.6% acc / 99.1% AUC** on FakeAVCeleb; `POI-Forensics`: contrastive identity consistency on real videos only | Research repos | Heavy for real-time CPU desktop; best adapted as lightweight mouth-landmark vs. phoneme sync |

Also note two important full-stack open-source face products studied in prior NEXUS research (`admin-privilege/02`):
* **DeepFace (`serengil/deepface`):** MIT wrapper chaining `detect -> align -> normalize -> represent -> verify` with an `anti_spoofing` flag (wrapping MiniFASNet) and `LightPHE` homomorphic encryption support (inherits per-model licenses).
* **Exadel CompreFace:** Apache-2.0 REST server (`subjects -> faces -> faceprint`), notable for a major privacy warning: its default configuration saves raw images unless `save_images_to_db` is explicitly disabled.

---

### 4. How Open-Source Voice Assistants Handle Admin & Multi-User Identity

| Open-Source Assistant | How User / Admin Is Identified | Limitations & Lessons for NEXUS |
|---|---|---|
| **OpenVoiceOS (OVOS)** (`ovos-voice-embeddings-plugin`) | Uses neural voice embeddings (`Resemblyzer`) stored in vector DBs (`ovos-chromadb-embeddings-plugin`) via `add_voice()` and `predict()` | Identifies household users for personalization; lacks hardware-backed crypto or face PAD, so cannot defend against replay/clones for root admin privileges |
| **Home Assistant Assist** (`home-assistant-assist-speaker-id`) | Runs a **Wyoming protocol proxy** in front of `faster-whisper`, extracting **CAM++ embeddings via `sherpa-onnx`** on the first seconds of audio to inject `"The person speaking is X"` or filter TV audio | Drops unrecognized/TV audio before ASR — **exact same architectural pattern** causing NEXUS's pre-STT blocker in `wakeword_oww.rs` if applied indiscriminately when a visiting admin speaks! |
| **Home Assistant / OVOS Admin Patterns** | Sensitive actions (locks/alarms) rely on HA user permissions + custom automation requiring a **spoken security PIN** | Shows why open-source home automation separates *speaker hint* from *explicit PIN / app approval* |

---

## Part B: Open-Source Zero-Trust Networks & Admin Access Architectures

When engineers say "open-source network" for admin access across distributed machines, four open-source/hybrid systems define modern best practice:

### 1. Tailscale & Headscale (`juanfont/headscale`)
* **Network Layer:** Encrypted peer-to-peer **WireGuard** mesh; `Headscale` is the open-source (BSD-3-Clause) self-hosted control plane implementing Tailscale's coordination server.
* **How Admin Is Identified:**
  - Nodes receive cryptographic WireGuard identities tied to an **SSO Identity Provider (OIDC)** (GitHub, Google, Okta).
  - **Tailscale SSH "Check Mode" (Step-Up Auth):** Even if a developer's laptop is already connected to the tailnet, ACL rules with `action: "check"` require **interactive re-authentication** (browser SSO + hardware MFA) on a short check period (e.g., 12 hours or every session) before an admin shell opens.
* **Lesson for NEXUS:** Never treat "already logged-in device" or "same WireGuard/WebRTC link" as enough for admin privileges. Step-up verification (`check mode`) at the moment of elevation stops unattended-laptop or background-process hijacking.

### 2. Teleport (`gravitational/teleport`)
* **Architecture:** Open-source (Apache-2.0 core) identity-aware access plane replacing static SSH keys, database passwords, and VPNs.
* **How Admin Is Identified:**
  - Enforces **FIDO2 / WebAuthn** hardware keys (YubiKey, Touch ID, Windows Hello) at login and per-session elevation.
  - Issues **ephemeral short-lived X.509 / SSH certificates** bound to user identity and RBAC roles ("zero standing privileges").
  - Supports **Just-In-Time (JIT) Access Requests** (peer or owner approval) and records full session audit logs.
* **Lesson for NEXUS:** Matches NEXUS Feature 143's short-lived session + device-user approval + audit log design, except NEXUS currently lacks a hardware possession key (`FIDO2`/TPM signature) for the visiting Administrator.

### 3. SPIFFE & SPIRE (`spiffe/spire`)
* **Architecture:** CNCF graduated open-source workload identity framework.
* **How Machine/Admin Nodes Are Identified:**
  - Instead of trusting static identifiers (like reading BIOS strings and `MachineGuid` from Windows Registry in `laptop_gate.rs`), SPIRE performs **node attestation** (TPM, AWS/GCP/K8s cryptographic proofs) and issues short-lived **SVIDs** (X.509 certificates or JWTs) with automatic rotation.
* **Lesson for NEXUS:** Contrasts sharply with `laptop_gate.rs` — Registry hashes are fine for UI feature-gating, whereas TPM-backed keys or Worker-signed asymmetric certificates are required for cryptographic machine trust.

### 4. Cloudflare Tunnel (`cloudflared`) + Access & OpenZiti (`openziti/ziti`)
* **Cloudflare Access + `cloudflared`:** Outbound-only encrypted tunnel from private machine to Cloudflare edge (zero open inbound ports), enforcing IdP auth at the edge and passing an **`RS256`-signed JWT** (`Cf-Access-Jwt-Assertion`) whose signature, `aud`, `iss`, and `exp` are verified locally against `/cdn-cgi/access/certs` JWKS.
* **OpenZiti:** Open-source (Apache-2.0) zero-trust network overlay embedded directly into application SDKs with dark (non-listening) services and X.509 mTLS identity.

### Comparison Matrix: Mapping Open-Source Stacks to NEXUS Needs

| Need in NEXUS | Open-Source Best Fit | Why |
|---|---|---|
| Local speaker filtering on CPU (Rust `ort`) | **WeSpeaker ResNet34 / CAM++ via `sherpa-onnx` patterns** | Already in `speaker_embed.rs`; Apache-2.0 / CC-BY 4.0; needs multi-session + AS-Norm calibration |
| Commercial-clean local face ID + PAD | **YuNet + SFace + MiniFASNet** (+ `rPPG` + mouth sync) | All Apache-2.0/MIT; avoids InsightFace/AdaFace non-commercial model-weight traps |
| Cross-device admin verification without deepfake risk | **Teleport / Tailscale Check Mode + FIDO2 Passkey** | Cryptographic proof beats 2D RGB webcam + voice alone |
| Remote server / device-to-device transport | **Headscale / Tailscale or Cloudflare Tunnel + Access JWT** | Zero inbound ports, short-lived cryptographic assertions |

---

## Sources

* **WeSpeaker:** Wang et al., *WeSpeaker: A Research and Production Oriented Speaker Embedding Learning Toolkit*, ICASSP 2023 ([arXiv:2210.17016](https://arxiv.org/abs/2210.17016), [github.com/wenet-e2e/wespeaker](https://github.com/wenet-e2e/wespeaker))
* **sherpa-onnx:** Next-gen Kaldi ONNX speaker recognition runtime ([github.com/k2-fsa/sherpa-onnx](https://github.com/k2-fsa/sherpa-onnx))
* **SpeechBrain:** `speechbrain/spkrec-ecapa-voxceleb` & ECAPA-TDNN ([arXiv:2005.07143](https://arxiv.org/abs/2005.07143))
* **3D-Speaker:** Chen et al., *3D-Speaker-Toolkit: An Open-Source Toolkit for Multimodal Speaker Verification and Diarization* ([arXiv:2403.19971](https://arxiv.org/abs/2403.19971))
* **AASIST & ASVspoof 5:** Jung et al., *AASIST* ([arXiv:2110.01200](https://arxiv.org/abs/2110.01200)); Wang, Yamagishi et al., *ASVspoof 5* ([arXiv:2408.08739](https://arxiv.org/abs/2408.08739))
* **OpenCV Zoo (YuNet & SFace):** [github.com/opencv/opencv_zoo](https://github.com/opencv/opencv_zoo) (Apache-2.0 / MIT)
* **InsightFace License Model Notice:** [github.com/deepinsight/insightface](https://github.com/deepinsight/insightface) (MIT code; non-commercial research weights)
* **AdaFace:** Kim et al., CVPR 2022 ([arXiv:2204.00964](https://arxiv.org/abs/2204.00964), [github.com/mk-minchul/AdaFace](https://github.com/mk-minchul/AdaFace))
* **Silent-Face-Anti-Spoofing / MiniFASNet:** [github.com/minivision-ai/Silent-Face-Anti-Spoofing](https://github.com/minivision-ai/Silent-Face-Anti-Spoofing) (Apache-2.0); ONNX port [github.com/yakhyo/face-anti-spoofing](https://github.com/yakhyo/face-anti-spoofing)
* **Domain-Generalized FAS:** Wang et al., *SSAN* CVPR 2022 ([github.com/wangzhuo2019/SSAN](https://github.com/wangzhuo2019/SSAN)); Srivatsan et al., *FLIP* ICCV 2023 ([github.com/koushiksrivats/FLIP](https://github.com/koushiksrivats/FLIP)); Awesome-FAS ([github.com/Awesome-FAS/Face-Anti-Spoofing](https://github.com/Awesome-FAS/Face-Anti-Spoofing))
* **Audio-Visual Deepfake Detection:** *POI-Forensics* (CVPRW 2023); *AVFF* ([arXiv:2406.02951](https://arxiv.org/abs/2406.02951))
* **OpenVoiceOS & Home Assistant:** `ovos-voice-embeddings-plugin` (PyPI / OpenVoiceOS); Home Assistant Assist & `home-assistant-assist-speaker-id` (Wyoming + `sherpa-onnx` CAM++)
* **Zero-Trust Open-Source Networks:** Tailscale SSH Check Mode ([tailscale.com](https://tailscale.com)); Headscale ([github.com/juanfont/headscale](https://github.com/juanfont/headscale)); Teleport ([goteleport.com](https://goteleport.com)); SPIFFE/SPIRE; OpenZiti; Cloudflare Access JWT validation
