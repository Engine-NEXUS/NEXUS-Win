# 03 — Company & Product Case Studies: How Industry Identifies Admins and Owners

To benchmark NEXUS's design against production reality, this document examines how **seven major companies and security platforms** identify an owner or administrator across voice, face, device hardware, and remote networks — and what rules they enforce when biometrics are weak.

---

## Summary Comparison Matrix

| Company / Product | Primary Admin/Owner Identity Mechanism | Sensor / Hardware Requirement | Can Voice Alone Unlock Admin / Keys? | Can 2D RGB Webcam Alone Unlock Admin / Keys? |
|---|---|---|---|---|
| **Apple** (Siri + Face ID) | TrueDepth 30k+ IR dots + Neural Engine + Attention Awareness inside **Secure Enclave (`sepOS`)**; Personalized Hey Siri 2-pass DNN/HMM | Custom IR dot projector + flood illuminator + Secure Enclave coprocessor | **No** (voice wakes/personalizes only; sensitive items prompt iPhone unlock) | **No** (Apple requires TrueDepth IR 3D depth map, never 2D RGB) |
| **Microsoft** (Windows Hello + ESS) | Illuminated **IR camera** + **TPM 2.0** asymmetric key pair + **Virtualization-based Security (VBS)** (`Enhanced Sign-in Security`); Azure Face Liveness in cloud | Dedicated IR sensor + TPM 2.0 (VBS/ESS for hardware isolation) | **No** | **No** (standard RGB webcams cannot satisfy Windows Hello / ESS) |
| **Google** (BeyondCorp + Android + Voice Match) | **BeyondCorp:** device inventory trust + user SSO/FIDO2; **Android Class 3 (`Strong`):** `SAR <= 7%`, `FAR <= 1/50,000`; **Voice Match:** GE2E embeddings | Hardware-backed Keystore/StrongBox + Class 3 sensor | **No** (Voice Match is personalization only; never unlocks Keystore) | **No** (2D RGB face is Class 1/2 `Weak/Convenience`; barred from Keystore) |
| **Amazon** (Alexa Voice ID) | Neural household voiceprint + mandatory **Voice Code / PIN confirmation** for sensitive skills & locks | Echo far-field mic array + AWS cloud backend | **No** (high-privilege skills require spoken PIN or app confirmation) | N/A |
| **Cloudflare** (Zero Trust / Access) | Edge IdP auth (OTP/OIDC/FIDO2) -> **`RS256` JWT** (`Cf-Access-Jwt-Assertion`) verified by origin against `/cdn-cgi/access/certs` JWKS + device posture | Browser/client + Edge TLS + JWKS signature verification | N/A | N/A |
| **Tailscale & Teleport** | WireGuard/proxy node identity + **Check Mode** (Tailscale step-up SSO) or **short-lived FIDO2-gated certificates** (Teleport) | OS identity + WebAuthn/FIDO2 hardware token | N/A | N/A |
| **FIDO Alliance** (FIDO2 / WebAuthn / CTAP2) | Asymmetric cryptographic challenge-response bound to exact origin (`RP ID`), unlocked locally by biometric or PIN | Hardware authenticator / TPM / Secure Enclave / USB YubiKey | **No** | **Only if sensor meets FIDO / OS hardware security bar** |

---

## 1. Apple: Personalized "Hey Siri", Face ID & the Secure Enclave

### How Apple Identifies the Owner by Voice ("Personalized Hey Siri")
* Published in Apple Machine Learning Research (*Personalized Hey Siri*, April 2018; followed by *Multi-Task Learning for Speaker Verification and Voice Trigger Detection*, Sigtia et al., IEEE ICASSP 2020):
  1. **Two-pass trigger:** A low-power always-on DNN/HMM detects `"Hey Siri"` acoustically; a second-pass verification checks speaker similarity against enrolled vectors (NEXUS mirrors Siri's 40-vector limit in `voice_profile.rs:39-41`).
  2. **Multi-style & curriculum training:** Models are trained across varied room acoustics and noise so enrollment captures generalize across environments.
  3. **Hard privilege ceiling:** Even with Apple's multi-pass models, voice alone **cannot** unlock the Mac/iPhone, release Keychain passwords, approve Apple Pay, or perform device administration — Siri tells the user *"You'll need to unlock your iPhone first."*

### How Apple Identifies the Owner by Face (Face ID)
* Per Apple's Face ID Security Whitepaper / Platform Security documentation:
  - **TrueDepth Hardware:** Projects **> 30,000 invisible infrared dots** alongside a flood illuminator and IR camera to build a 3D depth map + 2D IR image, randomizing projection patterns to defeat printed photos, screens, and silicone masks.
  - **Attention Awareness:** Checks that the user's eyes are open and looking at the device (blocks sleeping/unwitting unlock).
  - **Statistical Bar:** Random-person False Acceptance Rate is **< 1 in 1,000,000** (vs. ~1 in 50,000 for Touch ID), explicitly degrading for identical twins, close biological siblings, and children under 13.
  - **5-Attempt Lockout:** Five failed matches lock biometrics and force the fallback passcode.
  - **Secure Enclave (`sepOS`):** Raw face images are never stored; templates are encrypted inside the isolated Secure Enclave coprocessor and never leave the device or sync to iCloud.
* **Mac/Developer Admin Gate:** On macOS, `LAPolicy.deviceOwnerAuthentication` falls back to Touch ID or the local OS password.

**Lesson for NEXUS:** Apple refuses to trust **any** 2D RGB camera for admin/unlock security, even on MacBooks, because 2D cameras lack 3D dot-projected depth and IR liveness.

---

## 2. Microsoft: Windows Hello, Enhanced Sign-in Security (ESS) & Azure Face Liveness

### Windows Hello & Enhanced Sign-in Security (ESS)
* **Cryptographic Foundation:** Windows Hello is not "just a face match." Matching unlocks an asymmetric private key stored inside **TPM 2.0** (Next Generation Credentials / FIDO2), which then signs a challenge.
* **IR Camera Requirement:** Windows Hello Face requires a dedicated **illuminated near-infrared (IR)** camera so lighting changes and flat RGB photos/screens fail. Standard RGB webcams are rejected because they are trivially spoofed by photos/videos.
* **Enhanced Sign-in Security (ESS):** On Secured-core PCs, ESS pairs TPM 2.0 with **Virtualization-based Security (VBS)** to isolate sensor capture, matching, and biometric templates in secure kernel memory, blocking kernel-level malware from injecting fake frames or replaying templates.
* **Desktop Consent API:** `UserConsentVerifier.RequestVerificationAsync` enforces local OS owner verification (referenced in NEXUS Feature 145 for trusted enrollment).

### Microsoft Azure AI Face Liveness
* For scenarios where dedicated IR hardware is **absent** (ordinary laptops/phones via RGB cameras), Microsoft's cloud product **Azure AI Face Liveness** implements **ISO/IEC 30107-3 Presentation Attack Detection (PAD)** certified at **iBeta Level 1 and Level 2** (0% penetration rate), offering passive and passive-active (screen-flash / motion) modes with zero post-session media retention.
* **Lesson for NEXUS:** Notice the contrast! When Microsoft **cannot** rely on a Windows Hello IR camera (remote/BYOD RGB webcam), it uses multi-cue active/passive PAD (such as screen-flash illumination reflection, which NEXUS Feature 143's 2026-11-22 revision explicitly lists as a required compensating control!).

---

## 3. Google: BeyondCorp, Voice Match (GE2E) & Android Biometric Tiers

### Google BeyondCorp (Zero Trust Enterprise Admin Access)
* Introduced by Rory Ward & Betsy Beyer (*BeyondCorp: A New Approach to Enterprise Security*, USENIX `;login:`, Dec 2014):
  - **Core Thesis:** Network perimeter / VPN location grants **zero implicit trust**.
  - **Access Decision Formula:** Every admin/internal request is evaluated by an Access Proxy combining:
    1. **User Identity** (SSO + FIDO2 security key),
    2. **Device Inventory & Posture** (cryptographic device certificate + OS patch/security state), and
    3. **Context-Aware Policy** (role + sensitivity of target action).
* **NEXUS Contrast:** NEXUS Worker Feature 88 (`route_auth.ts` + `identity.ts`) mirrors a lightweight BeyondCorp pattern (`profile_id` + `device_id` + bearer token hash + entitlement gate), whereas `laptop_gate.rs` only hashes readable Registry strings rather than verifying a device-bound private key.

### Google Assistant Voice Match & GE2E (`arXiv:1710.10467`)
* Wan, Wang, Papir & Moreno (Google, ICASSP 2018) introduced **Generalized End-to-End (GE2E) Loss**, cutting speaker verification EER by >10% and training time by >60% for embedding vectors like Google Voice Match.
* Yet Google strictly limits Voice Match to personalization (calendars, reminders, tailored results) — payments and sensitive device controls require explicit confirmation or non-voice authentication.

### Android Biometric Classification (CDD)
Google publishes explicit numerical security gates in the Android Compatibility Definition Document (CDD):

| Android Tier | Spoof Acceptance Rate (SAR) | Imposter / False Acceptance Rate (FAR) | Can Unlock Hardware Keystore Keys? | Typical Modalities |
|---|---|---|---|---|
| **Class 3 (Strong)** | `<= 7%` | `<= 1 / 50,000` | **Yes** (FIDO2 / banking / crypto) | Capacitive/ultrasonic fingerprint, 3D IR Face ID, iris |
| **Class 2 (Weak)** | `> 7%` and `<= 20%` | `<= 1 / 50,000` | **No** | Harder 2D face pipelines with basic PAD |
| **Class 1 (Convenience)** | `> 20%` | `<= 1 / 50,000` | **No** (not even usable in `BiometricPrompt` apps) | Standard 2D RGB webcam face unlock, voice unlock |

**Direct impact on NEXUS:** Under Google's engineering classification, a voice check (`11.6–49.1%` EER on short clips) plus an unmeasured 2D RGB laptop webcam cannot qualify as **Class 3 Strong** — which is why Feature 143/145 restricts NEXUS's Administrator scope strictly and bars raw credential/token theft.

---

## 4. Amazon: Alexa Voice ID + Spoken PIN Confirmation

* **Alexa Voice ID** extracts acoustic embeddings to distinguish household members for music, shopping lists, and messaging.
* **Privilege Separation:** For high-impact actions (unlocking smart door locks, garage doors, or purchases), Amazon does **not** trust Voice ID alone; skills enforce **PIN Confirmation / Voice Codes** (requiring the user to speak a 4-digit secret code) or block voice unlocking entirely unless explicitly enabled with a PIN.
* **Lesson for NEXUS:** Requiring a secret PIN or possession token on top of voice kills *impostor* and *accidental activation*, though a recorded playback of someone speaking a static PIN still fails unless the challenge/token changes (freshness).

---

## 5. Cloudflare Zero Trust (Access)

* **Architecture:** Sits in front of self-hosted or cloud admin panels behind an outbound-only `cloudflared` tunnel.
* **Identity Verification:**
  1. User authenticates via IdP (Email OTP, GitHub, Okta, hardware passkey).
  2. Cloudflare injects an **`RS256`-signed JWT** (`Cf-Access-Jwt-Assertion`) into every proxied request.
  3. Origin validates the JWT **locally** using the public JWKS keys at `https://<team>.cloudflareaccess.com/cdn-cgi/access/certs`, checking signature, `aud` (Application Audience tag), `iss` (Issuer), `exp`/`nbf`, and the verified `email` claim — **never** trusting plain unsigned email headers alone, and re-checking an internal RBAC allowlist on the origin.

---

## 6. Tailscale & Teleport (Step-Up Admin Identification)

* **Tailscale SSH Check Mode:** Distinguishes *ambient device presence* from *active admin intent*. Even on an authenticated tailnet device, starting an administrative SSH session triggers an ephemeral browser SSO + MFA challenge on a configurable timer (`check`).
* **Teleport:** Combines **FIDO2/WebAuthn** physical possession with **short-lived certificates** and **Just-In-Time (JIT) Access Requests** (a second person / owner approves elevated access for a bounded window).
* **Overlap with NEXUS:** NEXUS Feature 143 already mirrors Teleport's **JIT + TTL + audit** model (15-min max / 5-min idle session + once-per-session device-user export approval), while lacking the **FIDO2 hardware key** factor.

---

## 7. FIDO2 / WebAuthn / CTAP2 (The Cross-Device Industry Standard)

If an Administrator walks up to **someone else's laptop** in industry today (GitHub, Google, AWS, Cloudflare), how do they prove they are the Administrator?
* **Not** by letting the stranger's laptop camera/mic guess their face and voice!
* Instead, they plug in or tap a **roaming FIDO2 hardware key (e.g., YubiKey / NFC / Passkey)** over **CTAP2 / WebAuthn**:
  1. The target device / Worker generates a fresh cryptographic nonce (cannot be replayed).
  2. The Admin unlocks the hardware key locally with a touch + PIN or on-token fingerprint ("something you have" + "something you know/are").
  3. The key signs the nonce + exact origin inside hardware that **cannot be extracted**, proving identity **cryptographically** (`0%` false match rate from biometrics crossing untrusted microphones or cameras).

---

## Sources

* **Apple Machine Learning Research:** Siri Team, *Personalized Hey Siri* (April 2018); Sigtia et al., *Multi-Task Learning for Speaker Verification and Voice Trigger Detection* (IEEE ICASSP 2020) — [machinelearning.apple.com](https://machinelearning.apple.com)
* **Apple Face ID Security:** *About Face ID advanced technology* (< 1 in 1,000,000 FAR, TrueDepth 30k+ IR dots, Secure Enclave, Attention Awareness, 5-attempt limit) — [support.apple.com](https://support.apple.com) & [developer.apple.com/documentation/localauthentication/lapolicy/deviceownerauthentication](https://developer.apple.com/documentation/localauthentication/lapolicy/deviceownerauthentication)
* **Microsoft Windows Hello & ESS:** *Windows Hello Enhanced Sign-in Security (ESS)* (TPM 2.0 + VBS + IR camera requirements) & `UserConsentVerifier` — [learn.microsoft.com](https://learn.microsoft.com)
* **Microsoft Azure AI Face Liveness:** ISO/IEC 30107-3 iBeta Level 1 & 2 PAD — [learn.microsoft.com](https://learn.microsoft.com)
* **Google BeyondCorp:** Ward & Beyer, *BeyondCorp: A New Approach to Enterprise Security*, USENIX `;login:` Vol. 39 No. 6 (Dec 2014) — [usenix.org](https://www.usenix.org) / [research.google](https://research.google)
* **Google GE2E / Voice Match:** Wan et al., *Generalized End-to-End Loss for Speaker Verification*, ICASSP 2018 ([arXiv:1710.10467](https://arxiv.org/abs/1710.10467))
* **Google Android Biometric Tiers (CDD):** Class 3 (`SAR <= 7%`, `FAR <= 1/50,000`), Class 2 (`7%–20%`), Class 1 (`> 20%`) — [source.android.com](https://source.android.com)
* **Amazon Alexa:** Alexa Voice ID & PIN Confirmation documentation — [developer.amazon.com](https://developer.amazon.com)
* **Cloudflare Access JWTs:** `Cf-Access-Jwt-Assertion`, RS256, `/cdn-cgi/access/certs` — [developers.cloudflare.com](https://developers.cloudflare.com)
* **Tailscale & Teleport:** Tailscale SSH Check Mode ([tailscale.com](https://tailscale.com)); Teleport FIDO2/WebAuthn & JIT Access ([goteleport.com](https://goteleport.com))
* **NIST SP 800-63B-4 & FIDO2/CTAP2:** [pages.nist.gov/800-63-4/sp800-63b/authenticators/](https://pages.nist.gov/800-63-4/sp800-63b/authenticators/)
