# Phone call handling: NEXUS announces, answers or screens calls (Phone Link)

Date: 2026-12-10. Status: **research only.** Nothing built or changed.

Idea: when the owner's phone rings and the laptop is linked through Microsoft Phone Link, NEXUS says who is calling, answers or declines by voice, and (stretch) screens unknown callers.

## 1. Short answer

| Want | Possible? | Notes |
|---|---|---|
| "Mom is calling, sir" | Probably | Read the Phone Link incoming-call toast. Needs a notification reader NEXUS doesn't have yet |
| "Answer" / "decline" by voice | Fragile | No public API. Only by pressing the toast's buttons through UI Automation; Microsoft can change it at any time |
| Pause music, treat the call as a meeting | Yes | Reuse `meeting_detect.rs` (Phone Link takes the mic during a call) and `media_hold.rs` |
| NEXUS talks to an unknown caller (AI screening) | **Not through Phone Link** | Needs an Android app as default dialer/screening app; legal and consent questions |
| Block or silence spam on the phone | Yes, on Android | `CallScreeningService` can block, reject or silence, not converse |

## 2. What exists

- **Phone Link has no public developer API.** On Microsoft Q&A a Microsoft staff member answered (2024-04-29) that "there is no so-called Phone link APIs" ([thread 1](https://learn.microsoft.com/en-gb/answers/questions/1301943/phone-link-api)); the other thread has no surviving answer ([thread 2](https://learn.microsoft.com/en-us/answers/questions/1186447/windows-11-phone-link-api)).
- `Windows.ApplicationModel.Calls.PhoneCall` has `AcceptIncoming()` / `RejectIncoming()` (Windows 10.0.20348+, restricted `phoneCall` capability) ([docs](https://learn.microsoft.com/en-us/uwp/api/windows.applicationmodel.calls.phonecall)). Its page does **not** say it can control calls routed through Phone Link; treat that as unsupported unless a probe proves otherwise. The older `AccessoryManager.AcceptPhoneCall` is Windows Phone era.
- **Notification reading:** WinRT `UserNotificationListener` reads "all of the user's notifications, including notifications sent by other apps", only after the user grants access (revocable; the APIs then fail silently). It needs the User Notification Listener capability declared in the app manifest (`Package.appxmanifest`), which implies a packaged app; whether an unpackaged Tauri app can use it (e.g. via a sparse package) is **unverified** ([docs](https://learn.microsoft.com/en-us/windows/apps/design/shell/tiles-and-notifications/notification-listener)). **NEXUS has no toast reader today.**
- **Android (10+):** `CallScreeningService` gets new calls from numbers **not in contacts** (contacts too only with `READ_CONTACTS`), must answer within 5 s, and can block, reject, silence, skip the call log or skip the missed-call notification. The user picks one app for the `ROLE_CALL_SCREENING` role ([guide](https://developer.android.com/develop/connectivity/telecom/dialer-app/screen-calls), [reference](https://developer.android.com/reference/android/telecom/CallScreeningService)). Nothing in it answers a call or plays audio to the caller; that needs a full dialer app — a different product.
- NEXUS already has `meeting_detect.rs` (another app using the mic → stay quiet), `media_hold.rs`, `proactive_policy.rs`, the Telegram phone gate (plan 210) and Device Links pairing (change 144).

## 3. Legal / consent (India)

India has no specific law on recording phone calls. A participant recording a call is described as not criminal but possibly open to civil action; recording by a non-participant without consent is described as violating Article 21 ([Wikipedia](https://en.wikipedia.org/wiki/Telephone_call_recording_laws)). *R.M. Malkani v. State of Maharashtra* (1973) is about **admissibility** (recordings admitted as evidence despite a Telegraph Act breach), not a consent rule ([iPleaders](https://blog.ipleaders.in/is-call-recording-legal-in-india-and-admissible-in-courts/)). *K.S. Puttaswamy v. Union of India* (2017) made privacy a fundamental right "emerging primarily from Article 21", which supports a civil privacy claim; the Telegraph Act and IT Act s.66E do not appear to criminalise a party's own recording ([LiveLaw, 2018](https://www.livelaw.in/phone-tapping-and-recording-of-a-phone-conversation-by-a-private-party-issues-relating-to-legality-and-admissibility)). How the **Digital Personal Data Protection Act 2023** applies to processing a caller's voice was **not covered** by any source read; it is an open question. An AI that answers, records or transcribes a caller should announce itself and not store audio by default. Not legal advice; ask a lawyer before shipping screening.

## 4. Proposed phases (not approved)

| Phase | Scope | Gate |
|---|---|---|
| P0 | Probe: can NEXUS (unpackaged) read Phone Link's call toast? What does its UIA tree expose (caller, Accept/Decline)? Read-only dev tool | A real call shows the caller name in the log |
| P1 | Announce the caller (contacts lookup, priority people), honour meeting/quiet policy | Owner hears "Raghav anna is calling" within 2 s |
| P2 | Voice answer/decline by pressing the toast button through UIA, with focus checks; pause media and suppress the wake word during the call | 10 calls, no wrong button |
| P3 (optional) | Android companion: spam silencing via `CallScreeningService`, synced block list | Separate app, separate decision |
| — | AI talks to callers | Not planned without a legal decision |

## 5. Owner decisions

1. Is announce + answer/decline enough, or is screening a must?
2. Is building an Android app acceptable?
3. Should calls ever be transcribed? (Default proposal: no.)

## Verification log (2026-12-11)

Re-read at source. Corrected: "threads have no answer" → a Microsoft staff answer says no Phone Link API exists; `PhoneCall` "for VoIP apps" → its page doesn't say, so marked unverified; Android role, 5-second deadline and contacts rule added; the Malkani case is about admissibility, not consent; an earlier "Delhi High Court" claim could not be found in any source and was removed; DPDP Act 2023 marked open.

## Sources

https://learn.microsoft.com/en-us/windows/apps/design/shell/tiles-and-notifications/notification-listener · https://developer.android.com/reference/android/telecom/CallScreeningService · https://www.livelaw.in/phone-tapping-and-recording-of-a-phone-conversation-by-a-private-party-issues-relating-to-legality-and-admissibility · https://learn.microsoft.com/en-gb/answers/questions/1301943/phone-link-api · https://learn.microsoft.com/en-us/answers/questions/1186447/windows-11-phone-link-api · https://learn.microsoft.com/en-us/uwp/api/windows.applicationmodel.calls.phonecall · https://developer.android.com/develop/connectivity/telecom/dialer-app/screen-calls · https://en.wikipedia.org/wiki/Telephone_call_recording_laws · https://blog.ipleaders.in/is-call-recording-legal-in-india-and-admissible-in-courts/
