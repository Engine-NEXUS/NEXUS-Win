# Background check

Phase 0 of [plan 267](../../../docs/features/267-background-tasks-plan.md): which buttons and boxes of Spotify and WhatsApp can
be used while the app is behind another window, or minimised? And can a WhatsApp message to yourself be sent from behind?

It never uses the mouse or the keyboard, and it presses nothing in Spotify.

## Run it

1. Get `nexus-background-check.exe`: on GitHub, Actions, "Background check tool", newest green run, Artifacts. Or build it here:
   `cargo run --release`. The file is not signed, so Windows may ask before it starts.
2. Open Spotify and WhatsApp.
3. Start the check, make its window full size, type `y`.
4. For the WhatsApp part, type your own number with country code. Enter skips it.
5. Before anything is sent it asks again. Look at WhatsApp if you like; only `yes` sends.

About two minutes. NEXUS does not have to run. Let it finish: if it is closed halfway, a window can be left at the right edge of the
screen (click it in the taskbar, then Windows key + Up brings it back).

## What it does

| Step | Spotify | WhatsApp |
|---|---|---|
| Read as it is, then behind, then with only a thin strip at the right edge of the screen, then minimised; put back | yes | yes |
| Open a link with a test text for your own number | no | yes, after you typed the number |
| Press Send | no | once, after `yes`, and only if the top of the chat says it is your own |

If the chat's header, the box or the button cannot be read, it does not press Send. The text then stays in
the box; delete it. Opening the link brings WhatsApp to the front for a moment; the check gives the keyboard back.

## What the report holds

Counts, times, yes or no, and a fixed list of button names such as "Send" and "Play". No chat names, messages, songs or
numbers. It is shown on screen and saved in your temp folder; nothing is uploaded.

## Self-test

`--self-test` runs the same steps against a page in Edge, behind Notepad. GitHub does this on every change.
