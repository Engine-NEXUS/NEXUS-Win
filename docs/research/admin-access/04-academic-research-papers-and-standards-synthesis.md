# 04 — Academic Research Papers, Standards & Architectural Recommendations for NEXUS

This document catalogs the peer-reviewed **academic papers and international standards** that govern biometric & zero-trust admin identification, and translates them into **concrete, prioritized engineering recommendations** for NEXUS.

---

## Pillar 1: Speaker Verification & Cross-Device Domain Shift

| Paper | Authors & Venue | Core Contribution | Key Numbers & What It Proves for NEXUS |
|---|---|---|---|
| **GE2E** (*Generalized End-to-End Loss for Speaker Verification*) | Wan, Wang, Papir, Moreno (Google), *ICASSP 2018* — [arXiv:1710.10467](https://arxiv.org/abs/1710.10467) | Optimizes cosine similarity directly inside a speaker embedding space | Cuts EER by **> 10%** and training time by **> 60%**; foundational to Voice Match embeddings |
| **ECAPA-TDNN** (*Emphasized Channel Attention, Propagation and Aggregation in TDNN*) | Desplanques, Thienpondt, Demuynck, *Interspeech 2020* — [arXiv:2005.07143](https://arxiv.org/abs/2005.07143) | Channel attention + Squeeze-and-Excitation + Res2Net TDNN architecture | **0.80% EER** on clean VoxCeleb1-O (with s-norm); baseline architecture in SpeechBrain/WeSpeaker |
| **WeSpeaker** (*A Research and Production Oriented Speaker Embedding Learning Toolkit*) | Wang et al. (WeNet / SJTU), *ICASSP 2023* — [arXiv:2210.17016](https://arxiv.org/abs/2210.17016) | Open-source toolkit with AAM-Softmax, ResNet34/293, ECAPA, ONNX export | `ResNet34+LM+AS-Norm` **0.723% EER** (VoxCeleb1-O), `ResNet293` **0.447% EER**, `CN-Celeb` **6.49% EER** |
| **IDLAB Cross-Domain & AS-Norm** | Thienpondt et al., *Interspeech 2020* — [arXiv:2007.07689](https://arxiv.org/abs/2007.07689) | Domain-balanced pooling + adaptive score normalization (top-K impostor cohort) | Reduces cross-lingual/channel EER from **2.38% -> 1.45%**; shows why per-device calibration + AS-Norm matter |
| **3D-Speaker-Toolkit** | Chen et al. (Alibaba Group) — [arXiv:2403.19971](https://arxiv.org/abs/2403.19971) | 10k-speaker multi-device, multi-distance, multi-dialect corpus + acoustic/visual fusion | Confirms room reverberation, mic distance, and noise break audio-only SV in real rooms |

**Connection to NEXUS's Own Measurements (`speaker-phrase-probe-20261122.md`):**  
NEXUS ships `wespeaker_en_voxceleb_resnet34.onnx`, which achieves sub-1% EER on matched VoxCeleb benchmarks, yet measured **1.1–6.0% EER** across real mics/sessions and **11.6–49.1% EER** on 1–2s wake clips against same-phrase synthetic voices. Academic literature and NEXUS's own lab data agree completely: **short single-utterance voice verification cannot serve as an admin gate.**

---

## Pillar 2: Audio Anti-Spoofing & Deepfake Attacks

| Paper | Authors & Venue | Core Contribution | Key Numbers & What It Proves for NEXUS |
|---|---|---|---|
| **AASIST** (*Audio Anti-Spoofing using Integrated Spectro-Temporal Graph Attention Networks*) | Jung et al. (Naver / EURECOM), *ICASSP 2022* — [arXiv:2110.01200](https://arxiv.org/abs/2110.01200) | End-to-end raw-waveform heterogeneous graph attention network | Strong on ASVspoof 2019/2021 LA, but collapses on crowdsourced/unseen `ASVspoof 5` without SSL pretraining |
| **Wav2Vec 2.0 + AASIST** | Tak et al., *Odyssey 2022* — [arXiv:2202.12233](https://arxiv.org/abs/2202.12233) | Uses large self-supervised speech transformer representations before AASIST | Dramatically boosts generalization to unseen spoofers at much higher RAM/compute cost |
| **ASVspoof 5** (*Crowdsourced Speech Data, Deepfakes, and Adversarial Attacks at Scale*) | Wang, Yamagishi et al., *2024* — [arXiv:2408.08739](https://arxiv.org/abs/2408.08739) | First large-scale crowdsourced challenge + codec compression + adversarial attacks (`Malacopula`) + Track 2 SASV (`a-DCF`/`t-EER`) | Legacy baselines collapse (**> 29% EER**); best SSL ensembles hit **2.59% EER** open yet still suffer **16.10% EER** on `YourTTS` (A28) and **~5%** on `Malacopula`; codec-degraded narrowband speech sharply degrades accuracy |

---

## Pillar 3: Face Recognition, Presentation Attack Detection (PAD) & Domain Generalization

| Paper | Authors & Venue | Core Contribution | Key Numbers & What It Proves for NEXUS |
|---|---|---|---|
| **ArcFace** (*Additive Angular Margin Loss for Deep Face Recognition*) | Deng, Guo, Xue, Zafeiriou, *CVPR 2019* — [arXiv:1801.07698](https://arxiv.org/abs/1801.07698) | Additive geodesic angular margin on hypersphere | Standard ~99.8% LFW class accuracy; InsightFace `buffalo_l` weights are **non-commercial only** |
| **SFace** (*Sigmoid-Constrained Hypersphere Loss for Robust Face Recognition*) | Zhong et al., *IEEE TIP 2021* (OpenCV Zoo) | Sigmoid gradient re-scaling handles noisy/lower-quality face samples cleanly | **99.40%–99.60% LFW** (cosine threshold `0.363`), 36.9 MB ONNX, **Apache-2.0 commercial-clean** |
| **AdaFace** (*Quality Adaptive Margin for Face Recognition*) | Kim, Jain, Liu, *CVPR 2022* — [arXiv:2204.00964](https://arxiv.org/abs/2204.00964) | Adapts classification margin based on image quality (feature norm proxy) | Strong advantage on blurry/poorly lit laptop webcams; **commercial license required** from MSU Technologies |
| **Auxiliary Supervision (Depth + rPPG)** | Liu, Jourabloo, Liu, *CVPR 2018* | Supervises anti-spoofing with 3D facial depth + rPPG pulse signals instead of binary labels alone | Exposes cross-dataset reality: `SiW -> Oulu` cross-camera **ACER ≈ 10.0%–14.1%** |
| **CelebA-Spoof** | Zhang et al., *ECCV 2020* — [arXiv:2007.12342](https://arxiv.org/abs/2007.12342) | 625,537 images, 10,177 subjects, >10 sensors, 10 spoof types | Shows intra-dataset saturation hides cross-sensor degradation |
| **Camera Invariant FAS** | Chen et al., *IEEE TIFS 2021* — [arXiv:2101.10075](https://arxiv.org/abs/2101.10075) | High-frequency decomposition decoupling camera noise from spoof artifacts | Identifies camera sensor variance as the dominant failure mode on BYOD laptops |
| **SSAN** & **FLIP** | Wang et al., *CVPR 2022*; Srivatsan et al., *ICCV 2023* | Style shuffling (`SSAN`) and CLIP vision-language semantic prompting (`FLIP`) for unseen-domain PAD | Modern research direction when `MiniFASNet` alone fails across unfamiliar webcams |

---

## Pillar 4: Biometric Template Inversion Privacy Risk

| Paper | Authors & Venue | Finding | Impact on NEXUS |
|---|---|---|---|
| **IdDecoder** (*Face Embedding Inversion*) | Le & Carlsson, *ACM CODASPY 2023* | Black-box inversion reconstructs realistic face images directly from 1D face embeddings | Proves **"we only store vectors, not photos" is NOT safe without encryption at rest** |
| **Partial Template Inversion** | Otroshi Shahreza & Marcel, *ICASSP 2024* (Idiap/EPFL) | Reconstructs faces that re-enter recognition systems (**87% attack success at 0.1% FMR** on ArcFace/LFW) from just **20% partial template leakage** | Validates NEXUS's mandatory rule: encrypt face/voice templates with AEAD + OS-DPAPI/keyring (`voice_profile.rs`), never store raw frames, never sync templates to Worker/cloud |

---

## Pillar 5: Audio-Visual Fusion & Deepfake Benchmarks

| Paper | Authors & Venue | Core Contribution | Key Numbers & What It Proves for NEXUS |
|---|---|---|---|
| **SyncNet** (*Out of Time: Automated Lip Sync in the Wild*) | Chung & Zisserman, *ACCV 2016* | Measures phoneme-to-viseme audio-visual alignment | Lightweight conceptual basis for checking whether the live mouth actually speaks the captured words |
| **POI-Forensics** (*Audio-Visual Person-of-Interest DeepFake Detection*) | Cozzolino et al., *CVPRW 2023* | Contrastive identity consistency trained strictly on real videos of a person | Flags identity shifts when audio and video originate from mismatched/forged sources |
| **AVFF** (*Audio-Visual Feature Fusion*) | Oorloff et al., *CVPR 2024* — [arXiv:2406.02951](https://arxiv.org/abs/2406.02951) | Two-stage self-supervised cross-modal correspondence + fine-tuning | **98.6% acc / 99.1% AUC** on FakeAVCeleb |
| **AV-Deepfake1M / 1M++** | Cai et al., *ACM MM 2024* | >1M (expanded to >2M) LLM-driven word-level audio/visual deepfake clips | Demonstrates sharp detector drop on localized modern deepfakes — **why biometric ceremonies alone cannot protect root credentials** |

---

## Pillar 6: Standards & Formal Specifications

1. **NIST SP 800-63B-4 (§3.2.3 Biometrics):**
   - *"Biometric comparison based on voice SHALL NOT be used."*
   - *"Biometrics SHALL only be used as part of multi-factor authentication with a physical authenticator (i.e., 'something you have')."*
   - Requires Presentation Attack Detection (PAD), `FMR <= 1/10,000`, `FNMR < 5%`, `IAPAR < 0.07`, rate-limiting (`<= 5` consecutive failures -> backoff), and an alternative non-biometric authenticator.
   - Explicitly notes that **sensors without hardware integrity attestation** cannot resist host tampering — matching NEXUS Feature 143's documented boundary.
2. **ISO/IEC 30107-3:** Standardizes PAD testing (`APCER` = Attack Presentation Classification Error Rate, `BPCER` = Bona Fide Presentation Classification Error Rate) — used by iBeta Level 1/2 certifications (e.g., Azure Face Liveness).
3. **NIST SP 800-207 (Zero Trust Architecture):** Formalizes BeyondCorp principles: no implicit trust by network or machine presence; authenticate every session with identity + device posture + least-privilege policy enforcement.
4. **Google Android CDD Biometric Security Tiers:** Enforces `SAR <= 7%` and `FAR <= 1/50,000` for **Class 3 (Strong)** hardware-backed keys, explicitly relegating 2D RGB face and voice to **Class 1/2** (non-cryptographic).

---

## Prioritized Actionable Recommendations for NEXUS

Based on combining the **codebase audit (Doc 01)** with **open-source stacks (Doc 02)**, **industry case studies (Doc 03)**, and **academic papers (above)**:

### Priority 1 — Fix the Pre-STT Voice Lock Blocker (`wakeword_oww.rs`)
* **Current bug:** `verify_turn_audio()` (`wakeword_oww.rs:4702-4770`) drops non-owner audio *before* Groq STT when Voice Lock is enabled, so an Administrator visiting a Voice-Locked family laptop cannot trigger `"Start administrator session"`.
* **Fix:** Add an explicit Administrator candidacy branch *before* the `OwnerHold` drop (or run STT on a dual-profile check / dedicated push-to-verify shortcut so `"Start administrator session"` reaches `admin_privilege::parse_command` without weakening normal TV/ambient blocking).

### Priority 2 — Re-evaluate Possession + Freshness for Cross-Device Admin
* **Current risk:** Feature 143's 2026-11-22 revision dropped the fresh spoken challenge in favor of voice + face only over ordinary laptop webcams. A single screen recording of the owner speaking defeats both voice similarity and face similarity simultaneously unless every passive PAD check (`MiniFASNet`, screen-flash reflection, lip-sync, exact-replay check) works reliably across arbitrary webcams.
* **Best industry upgrade path:**
  1. **Option A (Strongest — Industry/NIST Aligned):** Add a **cryptographic possession factor** for cross-device elevation — either a roaming **FIDO2 / WebAuthn passkey** (security key or phone passkey QR tap) or a short-lived **Worker-signed bootstrap approval** pushed to the owner's paired phone/laptop (matching Tailscale Check Mode / Teleport JIT).
  2. **Option B (Hands-Free Biometric Mode):** Keep biometric-only elevation strictly scoped to **read-only sidebar review** (as already decided in Feature 143's 2026-11-22 revision) and implement **YuNet + SFace + MiniFASNetV2/V1SE + screen-flash reflection + lip-sync + virtual-cam/loopback rejection** inside Rust `ort`, measuring `APCER`/`BPCER` via `scripts/capture_admin_trials.py` before ever enabling `open_session`.

### Priority 3 — Harden Local Voice Verification (`speaker_embed.rs`)
* Follow **IDLAB (`arXiv:2007.07689`)** and **WeSpeaker (`arXiv:2210.17016`)** recipes:
  - Enforce multi-room, multi-microphone enrollment (as `speaker-phrase-probe-20261122.md` proved single-session enrollment degrades up to 56.9% owner rejection across mics).
  - Add **AS-Norm** (top-K impostor cohort score normalization) to stabilize thresholds across unfamiliar laptop microphones.
  - Evaluate over longer 2–4s speech segments rather than 1s wake clips alone.

### Priority 4 — Keep `personal_domain` Deny-List & Paired Export Fail-Closed
* Maintain the **Action Kernel** deterministic boundary (`admin_privilege.rs`), keep `face_scores()` fail-closed until `scripts/capture_admin_trials.py` proves real hardware `APCER`/`BPCER` bounds, and continue keeping biometric templates encrypted locally (AES-256-GCM + DPAPI/keyring) and off the Cloudflare Worker (`IdDecoder` / `ICASSP 2024` protection).

### Priority 5 — Upgrade Owner-Laptop Hardware Gate (Longer Term)
* When moving beyond accidental-feature protection in `laptop_gate.rs`, pair or replace readable Windows Registry strings (`MachineGuid` + BIOS names) with a **TPM 2.0 / OS-Keystore-backed asymmetric device key** (similar to Windows Hello / SPIFFE node attestation), so identity cannot be spoofed by copying Registry values.

---

## Master Reference List

1. Wan et al., *Generalized End-to-End Loss for Speaker Verification*, ICASSP 2018 — [arXiv:1710.10467](https://arxiv.org/abs/1710.10467)
2. Desplanques et al., *ECAPA-TDNN*, Interspeech 2020 — [arXiv:2005.07143](https://arxiv.org/abs/2005.07143)
3. Wang et al., *WeSpeaker*, ICASSP 2023 — [arXiv:2210.17016](https://arxiv.org/abs/2210.17016)
4. Thienpondt et al., *The IDLAB VoxCeleb Speaker Recognition Challenge 2020 System Description*, Interspeech 2020 — [arXiv:2007.07689](https://arxiv.org/abs/2007.07689)
5. Chen et al., *3D-Speaker-Toolkit*, Alibaba Group — [arXiv:2403.19971](https://arxiv.org/abs/2403.19971)
6. Jung et al., *AASIST*, ICASSP 2022 — [arXiv:2110.01200](https://arxiv.org/abs/2110.01200)
7. Tak et al., *Automatic Speaker Verification Spoofing and Deepfake Detection Using Wav2Vec 2.0*, Odyssey 2022 — [arXiv:2202.12233](https://arxiv.org/abs/2202.12233)
8. Wang, Yamagishi et al., *ASVspoof 5: Crowdsourced Speech Data, Deepfakes, and Adversarial Attacks at Scale*, 2024 — [arXiv:2408.08739](https://arxiv.org/abs/2408.08739)
9. Deng et al., *ArcFace: Additive Angular Margin Loss for Deep Face Recognition*, CVPR 2019 — [arXiv:1801.07698](https://arxiv.org/abs/1801.07698)
10. Zhong et al., *SFace: Sigmoid-Constrained Hypersphere Loss for Robust Face Recognition*, IEEE TIP 2021 (OpenCV Zoo Apache-2.0)
11. Kim et al., *AdaFace: Quality Adaptive Margin for Face Recognition*, CVPR 2022 — [arXiv:2204.00964](https://arxiv.org/abs/2204.00964)
12. Liu, Jourabloo, Liu, *Learning Deep Models for Face Anti-Spoofing: Binary or Auxiliary Supervision*, CVPR 2018
13. Zhang et al., *CelebA-Spoof*, ECCV 2020 — [arXiv:2007.12342](https://arxiv.org/abs/2007.12342)
14. Chen et al., *Camera Invariant Feature Learning for Generalized Face Anti-spoofing*, IEEE TIFS 2021 — [arXiv:2101.10075](https://arxiv.org/abs/2101.10075)
15. Wang et al., *Domain Generalization via Shuffled Style Assembly for Face Anti-Spoofing (SSAN)*, CVPR 2022
16. Srivatsan et al., *FLIP: Cross-domain Face Anti-spoofing with Language Guidance*, ICCV 2023
17. Le & Carlsson, *IdDecoder*, ACM CODASPY 2023; Otroshi Shahreza & Marcel, *Partial Template Inversion*, ICASSP 2024
18. Chung & Zisserman, *SyncNet*, ACCV 2016; Cozzolino et al., *POI-Forensics*, CVPRW 2023
19. Oorloff et al., *AVFF: Audio-Visual Feature Fusion for Video Deepfake Detection*, CVPR 2024 — [arXiv:2406.02951](https://arxiv.org/abs/2406.02951)
20. Cai et al., *AV-Deepfake1M*, ACM MM 2024
21. NIST SP 800-63B-4 — [pages.nist.gov/800-63-4/sp800-63b/authenticators/](https://pages.nist.gov/800-63-4/sp800-63b/authenticators/)
22. NIST SP 800-207 (*Zero Trust Architecture*); Ward & Beyer, *BeyondCorp*, USENIX `;login:` (Dec 2014)
23. Android Compatibility Definition Document (Biometric Security Tiers) & Apple Platform Security / Face ID / Personalized Hey Siri & Microsoft Windows Hello ESS / Azure Face Liveness
