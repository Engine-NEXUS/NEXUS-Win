# 230 — Hands-free typing finds the text box and sends by voice (plan 216 H1-H3, 2026-12-04)

## Problem (owner)

Hands-free typing kept saying "Click into a text box, sir." Saying "send it" did nothing.

Causes found in the code:
- `typing.rs` looked only at the control holding keyboard focus (`read_field` + `is_text_box`); nothing searched for a box.
- The NEXUS sidebar takes the foreground (`dyn_windows.rs` `focus: true`, `commands.rs` `finish_sidebar`), so after any sidebar answer the focused control was NEXUS's own ("The focus is on NEXUS itself").
- Bare "send it" was typed as text inside a session; outside one it became `confirm_send`, an unsupported label ("I can't perform that action yet"). The WhatsApp draft's "Say send when ready" hit the same refusal.

## What changed

**New `src-tauri/src/text_target.rs`**
- Foreground tracker (one `GetForegroundWindow` every 200 ms, started in `lib.rs`): remembers the last window that is not this process. `restore_if_nexus()` gives the foreground back to it (≤ 10 min old) when a NEXUS window is in front.
- `find_and_focus()`: one cached UI Automation query for keyboard-focusable Edit / Document / ComboBox / Custom / Group / Pane controls (≤ 400), then the pure `pick()`:
  1. the box under the mouse (search boxes only if nothing else),
  2. the only editable box,
  3. the only non-search box (never the browser address bar or a chat search over a message box),
  4. the only box named like a message box ("Type a message", "Message body", "Reply"…),
  5. the only editable document, or one box ≥ 3× larger than the rest,
  6. otherwise up to five boxes, top to bottom, offered by number.
  Password, disabled, hidden, read-only and tiny controls are never chosen. Focus by UIA `SetFocus`, a click at the centre only if that did not take and nothing covers the spot.
- Send checks: `focused_text()` (identity + length, never the text), pure `send_landed()`, `press_send_button()` (exactly one enabled, visible button named plainly "Send", including Gmail's "Send (Ctrl-Enter)" with its invisible marks).

**`typing.rs`**
- `ensure_box()` replaces the focused-only check at the start of a session and before each sentence: give the foreground back, focused box, else find the box. Several equal boxes: "I see 2 text boxes, sir. Say one for Search, or two for Type a message." The next sentence "one" / "the second one"… picks (`choice_number`); other speech is dictation.
- Each sentence gives the foreground back from a NEXUS window before the "another window came to the front" check, so a sidebar no longer ends the session.
- Bare "send it" / "send" / "send the message" said as a whole sentence → `SendAsk`: "Send it?"; yes / yeah / go ahead / haan → send; no / not yet / cancel → "Okay, not sent"; anything else is dictation. "Nexus, send" still sends at once. "please send it by Friday" stays text.
- `send_and_check()`: same window still in front, refusals, box not empty, then Enter (Ctrl+Enter for Gmail/Outlook); 700 ms later the same box empty or shorter → "Sent, sir."; the same box still full → one press of a plainly named Send button, then check again, else "the message is still in the box"; the cursor moved elsewhere → "I pressed send, sir." (never guessed). Never presses the key twice.
- `note_ready()` after every typed sentence and held-key dictation; `send_ready_now()` for "send it" after typing ended: same window, within 2 minutes.
- `box_for_oneshot()` for "type …" commands (`orchestrator::run_type_text`): the same box finding, so letters are never typed into a chat list where they act as shortcuts.

**Routing:** `confirm_send` is a supported label (`center.rs`) handled by `orchestrator::run_send_ready` (normal and Ghost lists). The WhatsApp ghost draft calls `typing::note_ready_here()`, so "send" after "Draft ready" sends it.

## Tests

- New unit tests: `text_target` 12 (WhatsApp search vs message box, address bar, mouse, nested boxes, five-choice cap, password/hidden/disabled/read-only/tiny, editor page, much-larger box, spoken numbers, the question, restore rule, send landed, send button names); `typing` bare "send it" vs "please send it by Friday", yes/no answers; the start-of-session source guard updated.
- `cargo test --lib -- --test-threads=1`: 3969 passed, 0 failed, 59 ignored. ipc and turn-end gates pass.

## Not verified

Nothing was run in the app. Not checked live: how WhatsApp Desktop, Gmail, Slack and Teams report their compose boxes to UI Automation (names, Edit vs Group), whether `SetFocus` takes in each, and whether Enter empties the box within 700 ms. Owner script: WhatsApp open on the chat list, "type for me", "hi Rahul, reaching in ten minutes", "send it", "yes", no click; then the same with the NEXUS sidebar open.
