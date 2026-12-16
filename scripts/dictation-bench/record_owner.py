#!/usr/bin/env python3
"""Record the owner dictation bench (plan 216 H4) with the voice_eval_set.py conventions.

    python -I scripts/dictation-bench/record_owner.py            # record (resumes where it stopped)
    python -I scripts/dictation-bench/record_owner.py --validate # check the clips

Reads owner-script.txt next to this file. Press Enter to START, speak, press Enter to STOP
(clips are tight, so "end of audio" really is the end of speech). Clips and the manifest go
to the git-ignored eval_set/dictation/ and are never committed. Needs `sounddevice`.
Rows use voice_eval_set.py's fields, kind "command", so examples/stt_eval.rs reads them.
"""

import argparse
import importlib.util
import sys
import threading
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent.parent
_spec = importlib.util.spec_from_file_location("voice_eval_set", ROOT / "scripts" / "voice_eval_set.py")
ves = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(ves)

OUT_DIR = ROOT / "eval_set" / "dictation"
SESSION = "dict20261204"
SPEAKER = "owner"


def load_script(path):
    rows = []
    for line in Path(path).read_text(encoding="utf-8").splitlines():
        if not line.strip() or line.startswith("#"):
            continue
        parts = line.split("\t")
        cid, cat, say, ref = parts[:4]
        keys = [k for k in (parts[4].split(";") if len(parts) > 4 else []) if k]
        rows.append({"cid": cid, "category": cat, "say": say, "expected_text": ref, "keys": keys})
    return rows


def record_until_enter():
    import numpy as np
    import sounddevice as sd
    chunks, stop = [], threading.Event()

    def cb(indata, frames, t, status):  # noqa: ARG001
        chunks.append(indata.copy())

    with sd.InputStream(samplerate=ves.SAMPLE_RATE, channels=1, dtype="int16", callback=cb):
        input("    ...recording - press Enter when you have FINISHED speaking ")
        stop.set()
    return np.concatenate(chunks).tobytes() if chunks else b""


def main(argv=None):
    ap = argparse.ArgumentParser()
    ap.add_argument("--validate", action="store_true")
    ap.add_argument("--device", default="laptop-array")
    ap.add_argument("--accent", default="indian-english")
    ap.add_argument("--script", default=str(HERE / "owner-script.txt"), help="TSV script (default: English bench)")
    ap.add_argument("--out", default=str(OUT_DIR), help="clip + manifest folder (git-ignored eval_set/...)")
    ap.add_argument("--session", default=SESSION)
    ap.add_argument("--bench", default="dictation-2026-12-04")
    args = ap.parse_args(argv)
    out_dir = Path(args.out)
    session = args.session
    manifest = out_dir / "manifest.jsonl"
    if args.validate:
        errors, warnings = ves.validate(out_dir)
        for w in warnings:
            if "speaker(s) with wake clips" not in w:
                print("warning:", w)
        for e in errors:
            print("ERROR:", e)
        print(f"{len(ves.read_manifest(manifest))} clip(s), {len(errors)} error(s)")
        return 1 if errors else 0

    script = load_script(args.script)
    done = {r["id"] for r in ves.read_manifest(manifest)}
    todo = [s for s in script if f"{SPEAKER}-{session}-{s['cid']}" not in done]
    print(f"{len(script) - len(todo)}/{len(script)} already recorded; {len(todo)} to go. Ctrl+C stops - progress is saved.\n")
    for n, s in enumerate(todo, 1):
        iid = f"{SPEAKER}-{session}-{s['cid']}"
        while True:
            input(f"[{n}/{len(todo)}] say:  \"{s['say']}\"\n    Enter to START ")
            pcm = record_until_enter()
            path = out_dir / "audio" / SPEAKER / session / f"{iid}.wav"
            ves._write_wav(path, pcm)
            _, _, secs, rms = ves.wav_stats(path)
            print(f"    {secs:.1f}s  level rms={rms:.4f}" + ("  (very quiet!)" if rms < 0.003 else ""))
            ans = input("    [k]eep / [r]etry > ").strip().lower() or "k"
            if ans.startswith("r"):
                continue
            row = ves._row(iid, "command", s["expected_text"], SPEAKER, session, args.device, args.accent,
                           "quiet", 40, "normal", label="command", take=1, seconds=round(secs, 2),
                           expected_text=s["expected_text"], spoken=s["say"], category=s["category"],
                           key_terms=s["keys"], bench=args.bench, language=s["cid"][:2] if s["cid"][:2] in ("hi", "te") else "en")
            row["audio"] = str(path.relative_to(out_dir)).replace("\\", "/")
            ves.append_manifest(manifest, dict(row))
            break
    print("\nAll done - thank you! Tell Claude the recording is finished.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
