# Learning from your screen over time: activity-aware suggestions

Date: 2026-12-10. Status: **research only.** Nothing built or changed.

Idea: NEXUS learns from what the owner does (apps, sites, times, repeated sequences) and offers timely, useful suggestions: "You usually open LeetCode at 9; start?", "You've been on this error for 20 minutes; want me to look?", "Your client asked for a sheet yesterday and it isn't done."

## 1. What NEXUS already records (checked in source)

| Module | Records | Limits |
|---|---|---|
| `memcore/resume.rs` | Foreground window every 30 s, one record per change, 7-day ring | Titles + host/path only; sensitive windows, lock screen, NEXUS skipped; switch `memcoreActivity` |
| `memcore/routines.rs` | Safe repeatable commands (open app/site/music); 2–4 steps seen in 3 sessions on 3 days → one offer a day | Commands only, never content |
| `device_activity.rs` | Opt-in app-only time per day; separate opt-in for site domains | No titles, paths or queries |
| `memcore/timetable.rs`, `briefing.rs`, `offer.rs` | Slot reminders, "Shall I start?" offers, boot briefing | — |
| `proactive_policy.rs` | When NEXUS may speak unprompted (idle, breakpoints, rate limits, snooze) | Thresholds are untested hypotheses |

Finding: AGENTS.md (change 78, 2026-10-05) describes a `habits.rs` ("local self-learning → suggestions the user confirms"). **That file no longer exists** in `src-tauri/src`; routines (M3) and resume points cover part of it. Anything new should build on `routines.rs` + `resume.rs`, not on the old note.

## 2. How others do it

- **Microsoft Recall** (still "preview", Copilot+ PCs only): off unless the user opts in; processed locally with "no internet or cloud connections" used to save and analyse snapshots; Windows Hello to view; sensitive-information filtering on by default; DRM content not stored; heavily criticised at launch for capturing everything ([Microsoft privacy page](https://support.microsoft.com/windows/privacy-and-control-over-your-recall-experience-d404f672-7647-41e5-886c-a3c59680af15), [architecture post](https://blogs.windows.com/windowsexperience/2024/09/27/update-on-recall-security-and-privacy-architecture/)).
- **screenpipe:** captures the accessibility tree first with OCR as fallback, plus transcription, keyboard input and app switches; "Local SQLite with FTS5 full-text search and media files on disk". Its README now states a source-available **Screenpipe Commercial License** (personal non-commercial use permitted, commercial use needs a licence), not MIT as older pages claim, and product analytics (PostHog) is **on by default** ([README](https://raw.githubusercontent.com/screenpipe/screenpipe/main/README.md)). Not usable as a NEXUS dependency; design reference only.

Lesson: the useful signal is mostly **which app/site/document, when, for how long, in what order**. Full screenshots are a large privacy cost for little extra value. NEXUS should stay at the metadata level it already has, and look at the screen only when the user asks.

## 3. Candidate suggestions (ranked by value ÷ risk)

1. **Time-of-day starters** (from resume + routines): "It's 9 — LeetCode where you left off?" Low risk; mostly built (offers).
2. **Stalled-task nudge:** same window/title for N minutes with no progress + a known context (an error in a terminal, a PR) → "Want me to look?" Uses the existing screen tour only after a yes.
3. **Open-loop reminders:** a client request seen in a chat/email (Document Studio, mail triage) with no output file after X hours → one reminder.
4. **Context switch help:** "You switched to the Zync repo — open its PR list?"
5. **Weekly reflection:** "This week: 11 h VS Code, 4 h YouTube, LeetCode 3 of 5 days" (from `device_activity`, opt-in).

## 4. Rules (proposed)

- Everything stays local and sealed; nothing about activity goes to the cloud unless the user asks a question about it.
- Suggestions go through `proactive_policy` (never mid-speech, never in meetings, daily caps); each suggestion type can be muted ("stop suggesting that").
- Accept/ignore/mute counts feed back: a suggestion ignored 3 times is retired (like the curator does for routines).
- Every suggestion says why ("because you did this on 4 of the last 5 weekdays").

## 5. Proposed phases (not approved)

| Phase | Scope | Gate |
|---|---|---|
| L0 | Read-only report from existing data: what patterns exist in the owner's 7-day resume ring and routines | Owner agrees the patterns are real |
| L1 | Time-of-day starters + "why" line + mute | 2 weeks of use; acceptance rate logged |
| L2 | Stalled-task and open-loop nudges | False-nudge rate below an agreed limit |
| L3 | Weekly reflection (opt-in) | — |

## 6. Owner decisions

1. Which suggestion types are wanted at all?
2. Daily cap (proposal: 3)?
3. Keep the 7-day ring, or longer (e.g. 30 days) for weekly patterns?

## Verification log (2026-12-11)

Re-read at source: Recall facts confirmed (and its preview status added); screenpipe licence confirmed as commercial/source-available, default-on analytics added; an earlier "encryption at rest on the roadmap" line (from a third-party page) was dropped as unverified.

## Sources

https://raw.githubusercontent.com/screenpipe/screenpipe/main/README.md · https://support.microsoft.com/windows/privacy-and-control-over-your-recall-experience-d404f672-7647-41e5-886c-a3c59680af15 · https://blogs.windows.com/windowsexperience/2024/09/27/update-on-recall-security-and-privacy-architecture/ · https://cdn.jsdelivr.net/gh/screenpipe/screenpipe@main/README.md
