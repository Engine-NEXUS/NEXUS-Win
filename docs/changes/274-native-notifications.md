# 274: alerts are the computer's own notifications

2026-12-24. Phase 6 (6.1 to 6.4) of [plan 266](../features/266-understanding-and-actions-plan.md). 6.5, removing the old NEXUS
box from the code, waits until this was seen working on real machines.

## What was wrong

- NEXUS showed alerts in a box of its own; the system's notification was only the way out.
- Ten reports on one subject were ten entries in the Windows list, and an opened alert stayed there.
- A click on an entry did nothing once NEXUS was closed: the handler lived in its memory.
- The system's notification ignored the privacy setting and the meeting rule. The own box followed both.
- Linux and macOS had no notification at all.

## What changed

- `notify_native.rs` is the one interface (`show`, `remove`, `clear`, `at_exit`); `notify_native/` holds one file per system.
- **One entry per subject.** A repeated failure gives no new banner, but its entry gets the newest text and a count, if it is
  still in the list. Opening, dismissing or clearing an alert takes its entry away.
- **Windows:** tag and group per subject. A click opens the `nexus://` link, which also starts a closed NEXUS. That is used only
  when the link is registered to this very program; otherwise NEXUS removes its entries when it closes. A click that arrives
  twice opens the alert once.
- **Linux:** the desktop's service over D-Bus (`zbus`), asked first what it can do. NEXUS removes its entries when it closes.
- **macOS:** Apple's UserNotifications. macOS asks for permission at the first real alert, once.
- **Refused by the system:** the alert stays in history and a small dot appears on the orb until the alerts were looked at. The
  Alerts page says why. No NEXUS box is shown instead.
- **Settings:** the old box is off by default, and a saved `notifyToast: true` is changed once at start
  (`notifyMovedToSystem` remembers it). Who had only the box on now gets system notifications; who had both off stays silent.
  The old box can be switched on again until 6.5.
- New direct dependencies for macOS only: `objc2`, `objc2-foundation`, `objc2-user-notifications`, `block2` (all usable under MIT; they were
  already in the lock file).

## Tested

- Linux, in a container with a real D-Bus session and the `dunst` service, using this file set in a small program: one entry after
  three reports, click, removal, clear, an entry closed by hand is not brought back, entries gone at exit, and the refusal
  when no service runs.
- The dot on the orb: in a browser with a stand-in for the Rust side.
- Unit tests for the texts, privacy, count, tag, link owner, refusal, double click and the settings change.

## Not tested live

- **Windows:** the Windows file compiles for Windows, but nothing was shown on a Windows machine. To check: banner and name, three
  reports as one entry, a click with NEXUS running and closed, Do Not Disturb, notifications switched off.
  `cargo test --lib -- --ignored manual_toast_smoke --nocapture` shows, updates and removes a real entry.
- **macOS:** only type-checked. Permission, banner, click and click after closing were never run. It needs a signed app bundle.
- **Linux:** GNOME and KDE. The whole app was run later, in a container ([change 275](275-linux-build.md)).
