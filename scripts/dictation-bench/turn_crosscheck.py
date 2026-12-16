#!/usr/bin/env python3
"""Replay the owner's real command clips through several recogniser setups, side by side.

The clips come from the app itself: start NEXUS with NEXUS_SAVE_TURN_AUDIO=1 and it keeps each command's exact audio
in <app data>/turn-audio/ (stt::save_turn_audio). Then:

    pwsh -File scripts/dictation-bench/with_groq_key.ps1 python -I scripts/dictation-bench/turn_crosscheck.py \
        --dir "%APPDATA%/com.nexus.assistant.contributor/turn-audio" [--last 10] [--words "Husn, Anuv Jain"]

Setups (all temperature 0):
  turbo-en       whisper-large-v3-turbo, English, no prompt   (the command model before 2026-12-09)
  large-en       whisper-large-v3, English, no prompt         (the command model now)
  large-en-words whisper-large-v3, English, prompt = a bare word list (research 10 step 1c)
  large-auto     whisper-large-v3, language detected by Whisper
  turbo-auto     whisper-large-v3-turbo, language detected by Whisper
  large-hi       whisper-large-v3, Hindi (native script, shown with its romanization)      [--indic]
  large-te       whisper-large-v3, Telugu (native script, shown with its romanization)     [--indic]

GROQ_API_KEY must be in the environment (never printed). Paced to stay under 20 requests a minute.
Standard library only.
"""

import argparse
import json
import os
import sys
import time
import urllib.error
import urllib.request
import uuid
from pathlib import Path
import importlib.util

# transliterate.py sits next to this file; -I (isolated mode) leaves this folder off sys.path, so load it by path.
_spec = importlib.util.spec_from_file_location("transliterate", Path(__file__).with_name("transliterate.py"))
transliterate = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(transliterate)

URL = "https://api.groq.com/openai/v1/audio/transcriptions"
DEFAULT_WORDS = ("NEXUS, Spotify, YouTube, Husn, Anuv Jain, Kesariya, Tum Hi Ho, Arijit Singh, Raataan Lambiyan, "
                 "Apna Bana Le, Claude, Antigravity, ghost mode, shut down, WhatsApp, Chrome, Notepad.")


def transcribe(key, wav, model, language=None, prompt=None):
    boundary = uuid.uuid4().hex
    parts = []

    def field(name, value):
        parts.append(f'--{boundary}\r\nContent-Disposition: form-data; name="{name}"\r\n\r\n{value}\r\n'.encode())

    field("model", model)
    field("response_format", "verbose_json")
    field("temperature", "0")
    if language:
        field("language", language)
    if prompt:
        field("prompt", prompt)
    parts.append(f'--{boundary}\r\nContent-Disposition: form-data; name="file"; filename="clip.wav"\r\n'
                 f"Content-Type: audio/wav\r\n\r\n".encode() + wav + b"\r\n")
    parts.append(f"--{boundary}--\r\n".encode())
    req = urllib.request.Request(URL, data=b"".join(parts), method="POST", headers={
        "Authorization": f"Bearer {key}", "Content-Type": f"multipart/form-data; boundary={boundary}",
        "User-Agent": "nexus-stt-bench"})
    for attempt in range(4):
        try:
            with urllib.request.urlopen(req, timeout=60) as r:
                j = json.loads(r.read().decode("utf-8"))
                segs = j.get("segments") or []
                logprob = min((s.get("avg_logprob", 0.0) for s in segs), default=0.0)
                return j.get("text", "").strip(), j.get("language", ""), logprob
        except urllib.error.HTTPError as e:
            if e.code == 429 and attempt < 3:
                time.sleep(20)
                continue
            return f"<HTTP {e.code}>", "", 0.0
        except Exception as e:  # noqa: BLE001
            return f"<{type(e).__name__}>", "", 0.0
    return "<retries exhausted>", "", 0.0


def wav_info(wav):
    """Seconds and peak level of a 16-bit mono WAV (data after the 44-byte header)."""
    data = wav[44:]
    n = len(data) // 2
    if n == 0:
        return 0.0, 0.0
    peak = max(abs(int.from_bytes(data[i:i + 2], "little", signed=True)) for i in range(0, n * 2, 2))
    return n / 16000, peak / 32768


def main():
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
    ap = argparse.ArgumentParser()
    ap.add_argument("--dir", required=True, help="folder with the saved turn WAVs")
    ap.add_argument("--last", type=int, default=10, help="newest N clips")
    ap.add_argument("--words", default=DEFAULT_WORDS, help="word list for the large-en-words setup")
    ap.add_argument("--out", help="optional JSONL file for the results")
    ap.add_argument("--indic", action="store_true", help="also try Hindi and Telugu, romanized")
    args = ap.parse_args()
    key = os.environ.get("GROQ_API_KEY", "")
    if not key:
        sys.exit("GROQ_API_KEY missing (run through with_groq_key.ps1)")
    clips = sorted(Path(os.path.expandvars(args.dir)).glob("*.wav"))[-args.last:]
    if not clips:
        sys.exit(f"no clips in {args.dir} (start NEXUS with NEXUS_SAVE_TURN_AUDIO=1 and speak some commands)")
    setups = [
        ("turbo-en", "whisper-large-v3-turbo", "en", None),
        ("large-en", "whisper-large-v3", "en", None),
        ("large-en-words", "whisper-large-v3", "en", args.words),
        ("large-auto", "whisper-large-v3", None, None),
        ("turbo-auto", "whisper-large-v3-turbo", None, None),
    ]
    if args.indic:
        setups += [("large-hi", "whisper-large-v3", "hi", None), ("large-te", "whisper-large-v3", "te", None)]
    out = open(args.out, "a", encoding="utf-8") if args.out else None
    for clip in clips:
        wav = clip.read_bytes()
        secs, peak = wav_info(wav)
        stamp = time.strftime("%H:%M:%S", time.localtime(int(clip.stem) / 1000)) if clip.stem.isdigit() else clip.stem
        print(f"\n=== {clip.name} ({stamp}, {secs:.1f} s, peak {peak:.2f})")
        for name, model, lang, prompt in setups:
            text, detected, logprob = transcribe(key, wav, model, lang, prompt)
            extra = f" [lang {detected}]" if not lang and detected else ""
            if lang in ("hi", "te") and not text.startswith("<"):
                extra += f"  -> {transliterate.to_casual_latin(text, lang)!r}"
            print(f"  {name:15} {text!r}{extra}  (min avg_logprob {logprob:.2f})")
            if out:
                out.write(json.dumps({"clip": clip.name, "setup": name, "text": text, "language": detected,
                                      "min_avg_logprob": logprob}, ensure_ascii=False) + "\n")
            time.sleep(3.2)  # stay under 20 requests a minute
    if out:
        out.close()


if __name__ == "__main__":
    main()
