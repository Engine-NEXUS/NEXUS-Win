#!/usr/bin/env python3
"""Hindi / Telugu clips through Groq Whisper, aiming for ROMANIZED (English-letter) text.

    pwsh -File scripts/dictation-bench/with_groq_key.ps1 A:\\nexus-bench\\venv\\Scripts\\python.exe -I \
        scripts/dictation-bench/groq_romanized.py --manifest eval_set/dictation-hi-te/manifest.jsonl \
        --root eval_set/dictation-hi-te --out-dir A:\\nexus-bench\\results-hi-te

GROQ_API_KEY must be in the environment (with_groq_key.ps1 reads it from Credential Manager; it is
never printed). Strategies, each for whisper-large-v3 and whisper-large-v3-turbo:

  auto        no language, NEXUS's neutral situation: whatever Whisper does by itself
  roman       no language, a short romanized Hindi+Telugu prompt nudging Latin-letter output
  lang        language=hi|te (known per clip), native-script output -> casual romanization
              (transliterate.py), i.e. "the user picked their language in Settings"

Output: <out-dir>/<model>-<strategy>.jsonl, the manifest row plus raw (what Groq returned),
text (what would be typed: raw, or its romanization for `lang`), stt_ms (request round trip).
Paced to 20 requests/minute (Groq free tier).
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

sys.path.insert(0, str(Path(__file__).resolve().parent))  # transliterate.py (repo code, not downloaded)
import transliterate  # noqa: E402

URL = "https://api.groq.com/openai/v1/audio/transcriptions"
MODELS = {"large": "whisper-large-v3", "turbo": "whisper-large-v3-turbo"}
ROMAN_PROMPT = ("haan main ghar pahunch gaya, tum kahan ho? nenu intiki vachesanu, nuvvu ekkada unnavu? "
                "theek hai, sare, baad mein baat karte hain.")


def transcribe(key, wav_bytes, model, language=None, prompt=None):
    boundary = uuid.uuid4().hex
    parts = []

    def field(name, value):
        parts.append(f'--{boundary}\r\nContent-Disposition: form-data; name="{name}"\r\n\r\n{value}\r\n'.encode())

    field("model", model)
    field("response_format", "json")
    field("temperature", "0")
    if language:
        field("language", language)
    if prompt:
        field("prompt", prompt)
    parts.append(f'--{boundary}\r\nContent-Disposition: form-data; name="file"; filename="clip.wav"\r\n'
                 f"Content-Type: audio/wav\r\n\r\n".encode() + wav_bytes + b"\r\n")
    parts.append(f"--{boundary}--\r\n".encode())
    req = urllib.request.Request(URL, data=b"".join(parts), method="POST", headers={
        "Authorization": f"Bearer {key}", "Content-Type": f"multipart/form-data; boundary={boundary}",
        "User-Agent": "nexus-stt-bench"})
    for attempt in range(4):
        try:
            with urllib.request.urlopen(req, timeout=60) as r:
                return json.loads(r.read().decode("utf-8")).get("text", ""), None
        except urllib.error.HTTPError as e:
            if e.code == 429 and attempt < 3:
                time.sleep(20)
                continue
            return "", f"HTTP {e.code}"
        except Exception as e:  # noqa: BLE001
            return "", type(e).__name__
    return "", "retries exhausted"


def main():
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
    ap = argparse.ArgumentParser()
    ap.add_argument("--manifest", required=True)
    ap.add_argument("--root", required=True)
    ap.add_argument("--out-dir", required=True)
    ap.add_argument("--models", default="large,turbo")
    ap.add_argument("--strategies", default="auto,roman,lang")
    args = ap.parse_args()
    key = os.environ.get("GROQ_API_KEY", "")
    if not key:
        print("GROQ_API_KEY missing (run through with_groq_key.ps1)")
        return 2
    rows = [json.loads(l) for l in Path(args.manifest).read_text(encoding="utf-8").splitlines() if l.strip()]
    out_dir = Path(args.out_dir)
    out_dir.mkdir(parents=True, exist_ok=True)
    for m in args.models.split(","):
        for strat in args.strategies.split(","):
            path = out_dir / f"groq-{m}-{strat}.jsonl"
            with open(path, "w", encoding="utf-8") as out:
                for r in rows:
                    lang = r.get("language") or r["id"].split("-")[-1][:2]
                    wav = (Path(args.root) / r["audio"]).read_bytes()
                    t = time.perf_counter()
                    raw, err = transcribe(key, wav, MODELS[m],
                                          language=lang if strat == "lang" else None,
                                          prompt=ROMAN_PROMPT if strat == "roman" else None)
                    ms = round((time.perf_counter() - t) * 1000)
                    text = transliterate.to_casual_latin(raw, lang) if strat == "lang" else raw
                    row = dict(r, engine=f"groq-{m}-{strat}", raw=raw, text=text, stt_ms=ms)
                    if err:
                        row["stt_error"] = err
                    out.write(json.dumps(row, ensure_ascii=False) + "\n")
                    print(f"{row['engine']} {r['id'][-4:]}: {ms} ms  {text}" + (f"  [{err}]" if err else ""))
                    time.sleep(3.2)
    return 0


if __name__ == "__main__":
    sys.exit(main())
