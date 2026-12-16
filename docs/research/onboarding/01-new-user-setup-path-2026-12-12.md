# What a new user goes through to set NEXUS up, and how to make it smooth (2026-12-12)

Owner: "as a new user who installs NEXUS on the laptop, how does it set up every hook in the coding agents, Spotify and whatever else is needed, so it works without delay and smoothly? Analyse and research."

Read from the code on branch `feat/mcp-server` (uncommitted work included). Nothing was run for this note.

## 1. What happens today, in order

| When | What | Automatic? | Where |
|---|---|---|---|
| Installer | WebView2 if missing | yes | `installer/nexus-installer.nsi` |
| Installer | Python 3.12 (downloaded, SHA-256 checked) if none, then `pip install` of the speech/understanding packages | yes, but several minutes and needs internet; on failure a message asks the user to install Python themselves | same |
| Installer | wake word, NLU, VAD, turn, speaker models | bundled | `tauri.conf.json` resources |
| First start | Setup window, 4 steps: voice and persona, microphone, preferences (with the optional free Groq / Gemini key card), accounts (Google, GitHub) | user clicks through | `frontend/src/setup/SetupApp.tsx` |
| First start + 25 s, then every 30 min | Finds coding agents (settings folder or CLI on PATH) and adds NEXUS's hook to each, backup first, foreign hooks left alone; says one line ("I found X and connected it, restart it once") | **yes** | `agent_autohook.rs`, `agent_hooks.rs` (13 agents) |
| First use of offline speech | Local voice (Kokoro) and local speech model (Moonshine, ~250 MB) download | on demand; the speech model does not start by itself | `tts_swap.rs`, `stt_model.rs` |
| Music | Spotify desktop app, logged in | nothing to set up: the window path searches and presses Play | `media_player.rs` |
| Music, exact song (new, change 242) | Own Spotify developer app + Client ID + "Connect Spotify" | **manual, about 5 min, Premium needed** | `spotify_web.rs`, Command Hub card |
| WhatsApp | A local bridge program on port 8765, paired with a QR code | manual, outside NEXUS | `mcp_client.rs` |
| Google mail/calendar | Through the Worker in setup, or the user's own Google OAuth client in Command Hub | Worker path is a click; own-client path is manual | `google/oauth.rs` |

## 2. Where a new user gets stuck or waits

1. **Agents need one restart.** The hook is written into the agent's settings, but a running agent reads them only at start. The line NEXUS says covers this; nothing reminds again if the user ignores it.
2. **IDE agents are partly blind.** Antigravity's global hook file is the documented place but was not exercised; Kiro's IDE reads only a project's `.kiro/hooks`; Trae has no hooks at all (watched only). A new user cannot tell which of their agents really report.
3. **Hooks exist only for agents found at scan time.** An agent installed later is found within 30 minutes. A "Connect now" button exists (`agent_connect_now`), but the user has to know about it.
4. **Python is the slowest and most fragile part.** Download + install + pip can take minutes; the 2026-11-17 Sandbox run stalled about 20 minutes. If it fails, local speech and understanding are off, and the message asks the user to run pip.
5. **Cloud keys decide speed.** Without a Groq key, speech recognition is the local model and answers are slower; the key card is optional, so a user who skips it gets the slow path without knowing why.
6. **Spotify's exact-song path cannot be offered to everyone.** Spotify's rules (Feb 2026) limit a Development Mode app to its owner plus 5 users, and the owner needs Premium. Extended quota (unlimited users) is only for registered businesses, reported at 250,000 monthly users. So NEXUS cannot ship one shared Spotify app: each user who wants it must make their own developer app. For most users the window path stays the default.
7. **Google has the same shape.** An unverified Google app in Testing mode allows 100 test users and its sign-ins expire after 7 days; a user's own client avoids the cap but takes about 10 minutes in Google Cloud Console.
8. **First offline use waits on downloads.** The local voice and speech model download when first needed, so the first offline reply can be silent or slow.

## 3. How other products make this smooth

Common patterns, from general knowledge (not re-checked for this note):

- **One-time consent, then silent.** Raycast and Alfred ask once per integration in a single settings list with a green tick per item, and re-check in the background.
- **Bring your own app, guided.** Tools that cannot ship a shared OAuth app (self-hosted Home Assistant's Spotify integration, Spicetify-style tools) walk the user through the developer dashboard with the exact values to paste, and check the result immediately.
- **Warm up while the user reads.** Installers that need large models start the download during the setup wizard, not on first use.
- **A health page.** A single "Everything NEXUS needs" list with a status and a fix button per item beats scattered cards.

## 4. Recommended changes (not built)

1. **Setup step "Connections check"** at the end of the wizard: one list, each with a live status and a fix button.
   - Coding agents: run the scan now (not after 25 s), show each found agent as connected / restart needed / watch-only, with "restart needed" until its first event arrives.
   - Speech key (Groq): say plainly "without it, replies are about X s slower".
   - Spotify: "Spotify app found / logged in" (window path, nothing to do); exact-song mode listed as optional with its 5-minute guide.
   - WhatsApp, Google: optional, each with its guide.
2. **Start the offline downloads during setup** (Kokoro voice, Moonshine model) in the background, with progress, so the first offline reply is not a wait.
3. **Confirm hooks by their first event.** Mark an agent "reporting" only after NEXUS has received one event from it; remind once a day while it is "restart needed".
4. **Python: check after install, repair from the app.** A "Repair speech engine" button that runs the same pinned pip install and shows the error, instead of an installer message box.
5. **Spotify exact-song mode stays opt-in.** Default for every user remains the window path (works with any Spotify account, no setup). The guided card offers the Web API path to users with Premium who want exact songs; a check right after connecting (one search, no play) proves it works.
6. **Measure the first five minutes.** A first-run log line per step (time to setup done, hooks found, keys present, downloads finished) so "smooth" becomes a number.

## Sources

- Spotify: [quota modes](https://developer.spotify.com/documentation/web-api/concepts/quota-modes), [criteria for extended access (2025-04-15)](https://developer.spotify.com/blog/2025-04-15-updating-the-criteria-for-web-api-extended-access), [February 2026 changes](https://developer.spotify.com/documentation/web-api/tutorials/february-2026-migration-guide), [TechCrunch on the Premium requirement](https://techcrunch.com/2026/02/06/spotify-changes-developer-mode-api-to-require-premium-accounts-limits-test-users/).
- NEXUS code and records: `agent_autohook.rs`, `agent_hooks.rs`, `installer/nexus-installer.nsi`, `frontend/src/setup/SetupApp.tsx`, changes 196, 201, 242; AGENTS.md entries "Agents connected automatically", "Installer / release pipeline", "Google Sign-In Fix".
