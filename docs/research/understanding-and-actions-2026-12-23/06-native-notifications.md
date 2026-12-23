# 06. Native notifications on Windows, macOS and Linux

## What the owner wants

No message box made by NEXUS. Use the one that belongs to the computer.

## Today

`notify_hub::publish_event` chooses one of three ways:

| Way | When |
|---|---|
| **NEXUS's own window** (`notify-toast`) | the owner is present and `notifyToast` is on. It is on by default |
| Windows notification (`notify_native.rs`) | the owner is away, or full screen, or the own window failed |
| History only | muted, or notifications switched off |

So the native way exists and works in principle on Windows, but it is the exception.

| | Show | Click opens the panel | Buttons | Replace an old one | Remove |
|---|---|---|---|---|---|
| Windows | yes | while NEXUS runs | no | **no** | no |
| macOS | **no**, returns an error | | | | |
| Linux | **no**, returns an error | | | | |

On macOS and Linux an alert therefore never leaves the history when the own window is switched off. Simply changing the
default would make them silent.

## Three findings on Windows

1. No tag or group is set. Ten reports about one pull request become ten entries.
2. A click is handled by an object in memory. When NEXUS has been closed, a click on an old entry does nothing.
3. The identity is registered only by name. Development and installed copies must keep different ones (they do today).

## Design

One small interface with three implementations. The rest of NEXUS does not know which one runs.

```
show(id, title, text, urgency, buttons, replaces)   remove(id)   can_do()
```

| | Windows | macOS | Linux |
|---|---|---|---|
| System | WinRT, as today | UserNotifications | the desktop's notification service over D-Bus |
| Permission | none; the owner can switch it off in Windows | must be asked **once**; ask at the first real alert and say why | none |
| Same subject again | tag and group | same identifier | `replaces_id` |
| Click | `launch` text with the event id | the id in the response | action named `default` |
| Not guaranteed | shown during Do Not Disturb | anything without permission or from an unsigned build | buttons, sound, staying in a list: ask the service what it can do |

Rules for all three:

- Only the event id travels with the message. The click is looked up in the history, as today.
- Private text follows `notifyPrivacy`.
- Failures may be "urgent". A recovery never is.
- If the system refuses, keep the alert in the history and show a small mark on the orb. **No** NEXUS box as a way out.

### Ready-made parts

| Part | For | Against |
|---|---|---|
| Keep `notify_native.rs`; add macOS and Linux beside it | Windows code is finished; `zbus` is already in use | two new implementations |
| Tauri's official plugin | all three | its page says buttons work on phones only, its change list says also on desktop since 2.6.0. Windows: installed apps only |
| `notify-rust` | Linux complete; macOS mostly | on Windows no buttons, no replacing |

Recommendation: keep the Windows code, use the D-Bus library we have for Linux, and Apple's own interface for macOS.

## Moving over

1. Add tag and group on Windows. Make the native way the default there. Keep `notifyToast` for one release, off.
2. Linux. 3. macOS.
4. When all three have been seen working, remove the own window, its page, its events and its settings.

**A saved setting stays.** The owner's `settings.json` probably holds `notifyToast: true`, because saving writes every field.
A new default alone would change nothing for the owner. A one-time change of the saved value is needed.

Questions that need an answer (confirmations for sending, deleting) are not notifications. They stay in the sidebar.
