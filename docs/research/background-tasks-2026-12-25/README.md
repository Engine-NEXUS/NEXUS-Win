# Doing tasks in the background: what is possible on Windows

2026-12-25. The question: can NEXUS do any task behind the owner's work, without taking the mouse, the keyboard or the
screen? "Play this" starts Spotify and shows only the mini player; "send this to Mummy" goes out through the WhatsApp that is
already signed in. The plan is [267](../../features/267-background-tasks-plan.md).

**Short answer.** Yes for most everyday tasks, no for every task in every app. There is no single hook that works
everywhere. What works is a ladder: for each task use the quietest way that app allows, check the result, and ask before
coming to the front. NEXUS already does this for Spotify.

Marks: **[repo]** read in this repository, **[source]** read on the linked page, **[inferred]** my conclusion, not tested.
Nothing here was run on Windows for this research.

## What "hook" can mean

| Kind | Example | Verdict |
|---|---|---|
| A door the app offers | Spotify Web API, `whatsapp://send`, GitHub, Gmail, command-line tools | Best. Nothing is seen |
| A door Windows offers for all apps | media controls (play, pause, title), accessibility (press a named button, fill a named box) | Good. No mouse needed, the window can be behind |
| A second, invisible place to work | own browser, hidden desktop, second Windows session | Good for websites, poor for apps that are already open |
| Code put inside the other app | DLL injection, a modified Spotify | No. Breaks with updates, looks like malware to virus scanners, and both Spotify's [guidelines](https://www.spotify.com/us/legal/user-guidelines/) and WhatsApp's [terms](https://www.whatsapp.com/legal/terms-of-service) forbid modifying the app |

## Who has done it

| Who | How | What it shows |
|---|---|---|
| Microsoft Power Automate, [picture in picture](https://learn.microsoft.com/power-automate/desktop-flows/run-desktop-flows-pip) | the task runs in a second Windows session in a small window | A shipped product. Paid plan; sign-in with a PIN only works the first time |
| [UiPath](https://docs.uipath.com/assistant/standalone/2026.10/user-guide/pip-child-session) | second session, or a separate desktop | A browser profile cannot be open in both places. Office files open in the main session make the task fail |
| Windows [Agent Workspace](https://support.microsoft.com/en-us/windows/experimental-agentic-features-a25ede8a-e4c2-4841-85a8-44839191dfb3) | the agent has its own account and desktop | Preview when that page was last updated. Whether another company's app can use it, and whether the owner's own sign-ins exist inside, was not on the pages read |
| Cua driver on the Mac ([how](https://cua.ai/blog/inside-macos-window-internals)) | sends clicks to one window behind the others | The closest to the wish. Uses private Apple functions; its makers call it "best effort" |
| Codex on Windows ([request 41323](https://github.com/openai/codex/issues/41323)) | takes the real mouse and keyboard | Users ask for a background mode. The request was open when read |
| Small open projects: [computer-use](https://github.com/Fxuemis/computer-use), [windows-bg-gui](https://github.com/hr-huang/windows-bg-gui), [cli-anything-desktop](https://github.com/Skyline7321/cli-anything-desktop), [agent-control-fabric](https://github.com/wszx11/agent-control-fabric) (all MIT, 0 to 2 stars) | accessibility first, window messages second | They agree on the limits below. Two refuse to continue rather than take the screen |

None of the pages read shows Spotify or WhatsApp on Windows being driven this way. NEXUS's own Spotify work is the only
measured case found.

## What works behind other windows

| Technique | Works | Does not work |
|---|---|---|
| Press a named button, fill a named box (accessibility) | classic Windows apps; also Chromium apps, once their accessibility tree is built | drawings, games, buttons without a name |
| Typing by window messages | classic edit boxes | Chromium drops the letters while it is not active ([PR 400](https://github.com/vercel-labs/agent-desktop/pull/400) tricks it, was not merged when read, and fails on covered VS Code and on minimised windows) |
| Clicks at a position by window messages | classic apps | Chromium content |
| Hidden desktop | programs started there, as in NEXUS's own hidden test | an app that is already open: a second start usually only wakes the first one **[inferred]** |
| Any of these on an administrator window | nothing | Windows blocks it on purpose |

Spotify, WhatsApp (its Windows app [moved to WebView2 in 2025](https://green-api.com/en/blog/2025/whatsapp-desktop-beta-for-windows-moved-to-webview2/)),
VS Code, Discord and Slack are Chromium inside. For them: **press named buttons and let a link or a named box carry the text; never type.**

## Spotify

- Built and measured **[repo]**: searches, presses the right Play button, opens the mini player, sends the main window behind,
  gives the focus back ([235](../../changes/235-music-starts-itself-in-the-background.md),
  [240](../../changes/240-spotify-focus-keeper-spellings-and-youtube-fallback.md)). The song starts in about 1 to 4 s.
- What is still seen **[repo]**: a search link makes Spotify pop up and take the keyboard; NEXUS gives it back within 60 to
  100 ms, and shows Spotify on purpose until the song plays.
- The Web API way ([242](../../changes/242-song-matching-and-spotify-web-play.md)) touches no window at all. **But Spotify's new
  [developer policy](https://developer.spotify.com/policy) is effective 7 January 2027 for existing developers.** Its list of
  prohibited applications has "Do not create an agent or assistant (including any AI agent or AI assistant)" and "any SDA that
  enables a user to control Spotify with their voice". No exception for personal use was found on the page. NEXUS is a voice
  assistant, so this way should not be the base of the plan. The page does not say whether the old version had the same rule.
- Pause, next and "what is playing" go through Windows' own media controls, not through Spotify's developer platform.

## WhatsApp

- The way in is a link with the number and the text. WhatsApp [documents](https://faq.whatsapp.com/5913398998672934) it as
  `https://wa.me/<number>?text=<text>` for phones and WhatsApp Web; the Windows app is not mentioned, so it must be tried. The
  text waits in the message box; nothing is sent.
- The last step is the Send button, pressed by name from behind. Not known whether the present app shows its box, its header and
  that button to accessibility: an earlier check on the owner's laptop found the chat list unreadable **[repo]**.
- Opening a chat may show the sender blue ticks. That is a real side effect and must be measured.
- WhatsApp's [terms](https://www.whatsapp.com/legal/terms-of-service) and
  [help page](https://faq.whatsapp.com/5957850900902049/?locale=en_US) forbid bulk and automated messaging and warn of bans. They
  do not say whether one message, asked for and confirmed by its sender, counts. So a small risk to the account stays.

## What must stay in front

Passwords, payments, "are you a human" checks, administrator windows, and every question whose answer sends, deletes or buys.

## Not checked

Everything on a real laptop. The full text of the Spotify policy was read through a tool that returns short quotes; read the
two sentences yourself before deciding about the Web API.
