# 281: WhatsApp by phone number: check the chat before typing

## What was wrong

When NEXUS knows a contact's number, Ghost mode opens the chat with `whatsapp://send?phone=...`. It then waited until
WhatsApp was in front, plus a fixed 400 ms, and typed. If WhatsApp was already in front, the 400 ms was the only wait.
A slower switch would put the text into the chat that was open before. Found by reading the code, not reproduced.

**Does the confirmation catch it?** Only if the owner looks. The draft is never sent by itself: "send it" is always
needed. But NEXUS said "Draft ready, sir. Say send when ready." without naming a chat, and "send it"
(`typing::send_ready_now`) checks the window and that the box is not empty, not whose chat it is. That is unchanged.

## What changed

After the link, NEXUS reads the title of the open chat (`wa_open::confirm_linked_chat`) for at most 3 seconds.

- **Typed only when** the title is the saved name, a learned alias, the spoken name or the number, on two looks in a row
  with WhatsApp in front. The second look is right before typing.
- **Only the first header line counts.** The member list of a group and the first messages can name anybody.
- **A longer name** ("Mummy Office" for "mummy") counts only when another chat was open before the link.
- **Not used as proof:** kinship words ("Amma" for "mummy"), and a short spoken name when the saved one is longer ("raj"
  for "Raj Kumar").
- **Not confirmed:** NEXUS goes on with the search route, now with the full saved name. That route types nothing when it
  finds nobody or cannot confirm the chat.
- **Only opening a chat** works as before. If the header cannot be read at all, NEXUS says it could not confirm the
  chat; before, it said that the chat was open.

| Case (simulated clock, 50 ms per read) | Before | Now |
|---|---|---|
| Another chat was open, the right one shows at once | 400 ms | 300 ms |
| The right chat was open already | 400 ms | 550 ms |
| The right chat shows after 1.5 s | typed into the wrong chat | typed after about 1.8 s |
| The wrong chat stays | typed into the wrong chat | search route after about 3 s |

## Tested

Rust tests in `wa_open.rs` with a simulated WhatsApp: right chat at once, after a delay, wrong chat stays open, only the
number in the header, the chat changes between the two looks, no readable header, another window in front, stop.

## Not tested live

Nothing here ran on Windows with the real WhatsApp. Open questions for a live run:

- How long one header read takes, and whether the first line it returns is really the name. If the reader adds the
  buttons to that line, a chat that was already open is not confirmed, and NEXUS takes the slower search route.
- Names in a script the Windows text reader does not know go through the search route.
- A number that is not on WhatsApp: the app shows a message box, and it is not known how the search route behaves then.
