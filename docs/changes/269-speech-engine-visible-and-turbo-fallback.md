# 269. The speech engine is visible, and a used-up limit no longer means the weakest engine

Plan 266, phase 1, steps 1.1 to 1.5.

## What was wrong

- When Groq refused the key, or the 100 free requests of the large model were used up, commands went to the local engine
  without a word. On the owner's voice that engine got half of the command words wrong, Groq's large model none (bench
  2026-12-04, six commands).
- Settings said "Cloud speech-to-text is on" for any text in the key field.
- "Test" on the API Keys page was fake: it waited 600 ms and always said "Connection active, Latency 112ms".
- The local speech server ignored the size in the setting. It always loaded medium, also when the setting said small.

## What changed

- **Used-up limit:** the same command goes to Groq's smaller model (turbo), then to the local engine. Turbo also does the
  wake check, so commands stop using it when two fifths of its day or less are left. Live captions and talk over NEXUS's
  voice never use it. A rejected key or a server error costs no second request.
- **Rejected key:** found at the free warm-up request that every wake already made, and right after saving in Settings.
- **Said once a day** for each reason (key, limit of 10 minutes or more), only when a command really went to the local
  engine. Never in privacy mode.
- **Settings** (API Keys, and Advanced) shows a rejected key, a used-up limit with its end, and which engine heard the
  last command. "Test" asks the service itself with a request that runs no model (Groq, Gemini, Cerebras, Deepgram).
- **Saving on the API Keys page:** a key that its service rejects is not saved. Without internet it is saved unchecked.
- **Local model:** the server loads the size it is asked for and reports the real one; if that cannot be downloaded it
  uses medium. Default is now medium, which is what always ran. The old saved value `small_streaming` stays medium, so
  an update downloads nothing and changes nothing. Small is the new value `small`. Settings shows measured memory:
  about 720 MB for medium, 430 MB for small (Linux). It used to say 400 and 300.
- The `stt_path` in the turn log has a new value, `groq_turbo`.

## Tested

- All Rust unit tests, on Linux, in a copy with the three compile fixes that Linux needs: 4,249 passed, 7 failed. The 7 are in
  files that this change does not touch (`agent_hooks` 2, `command_executor` 2, `action_kernel::paths`, `agent_watching`,
  `battery_guard`); at least 5 of them test Windows paths. They were not run on the commit before this one.
- Large to turbo with real requests against a stand-in server: used up, known to be used up, wake check's share reached,
  key rejected, server error.
- Local server on Linux: medium, small, an unknown name, the prefetch mode, and a size that cannot be downloaded.
- TypeScript, build, all front-end tests and the front-end gates. The API Keys page looked at in a browser with test data.

## Not tested live

- Nothing ran on Windows, with a microphone, or with a working Groq key.
- That turbo hears the owner better than the local engine rests on the bench of 2026-12-04 (37.5 % against 50 % wrong
  words in six commands): a small difference on few recordings. Over all 29 recordings it was 11.8 % against 28.7 %.
- Step 1.6, 60 recorded commands of the owner, is still open. It decides about hints and Deepgram.
