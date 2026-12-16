#!/usr/bin/env python3
"""Run NVIDIA Parakeet TDT 0.6B v3 (int8 ONNX, CPU, via onnx-asr) over a dictation manifest.

    A:\\nexus-bench\\venv\\Scripts\\python.exe -I scripts/dictation-bench/parakeet_bench.py \
        --manifest eval_set/dictation/manifest.jsonl --root eval_set/dictation \
        --model A:\\nexus-bench\\models\\parakeet-tdt-0.6b-v3-int8 --out A:\\nexus-bench\\results\\parakeet.jsonl

One JSONL row per clip: the manifest row plus `engine`, `raw` (transcript), `stt_ms` (decode time
from the end of the audio to text: the whole clip is decoded after it ends, as in batch dictation),
`rss_mb` / `private_mb` (this process now) and `peak_rss_mb` (peak working set so far). A final
`{"summary": ...}` row has load time and memory after load / at the end.
The venv lives OUTSIDE the repo; run it with `python -I` (isolated mode).
"""

import argparse
import json
import sys
import time
import wave
from pathlib import Path

import numpy as np
import psutil


def mem():
    mi = psutil.Process().memory_info()
    return {
        "rss_mb": round(mi.rss / 2**20, 1),
        "private_mb": round(getattr(mi, "private", 0) / 2**20, 1),
        "peak_rss_mb": round(getattr(mi, "peak_wset", mi.rss) / 2**20, 1),
    }


def load_wav(path):
    with wave.open(str(path), "rb") as w:
        sr, ch, width = w.getframerate(), w.getnchannels(), w.getsampwidth()
        raw = w.readframes(w.getnframes())
    if width != 2:
        raise ValueError(f"{path}: expected 16-bit PCM")
    a = np.frombuffer(raw, dtype="<i2").astype(np.float32) / 32768.0
    if ch > 1:
        a = a.reshape(-1, ch).mean(axis=1)
    if sr != 16000:
        raise ValueError(f"{path}: expected 16 kHz (got {sr})")
    return a


def main():
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
    ap = argparse.ArgumentParser()
    ap.add_argument("--manifest", required=True)
    ap.add_argument("--root", required=True)
    ap.add_argument("--model", required=True, help="folder with encoder/decoder_joint int8 ONNX, nemo128.onnx, vocab.txt")
    ap.add_argument("--out", required=True)
    ap.add_argument("--threads", type=int, default=4, help="onnxruntime intra-op threads (0 = ORT default)")
    ap.add_argument("--arena", action="store_true", help="keep ORT's CPU memory arena on (default off: less RAM)")
    args = ap.parse_args()

    base = mem()
    t0 = time.perf_counter()
    import onnx_asr  # noqa: E402  (import counted in load time/memory)
    import onnxruntime as ort
    so = ort.SessionOptions()
    # Measured 2026-12-04: the CPU memory arena keeps ~110 MB of activation buffers after
    # a decode (peak working set 872 -> ~800 MB with it off, decode time unchanged).
    so.enable_cpu_mem_arena = args.arena
    if args.threads:
        so.intra_op_num_threads = args.threads
    model = onnx_asr.load_model("nemo-parakeet-tdt-0.6b-v3", args.model, quantization="int8",
                                providers=["CPUExecutionProvider"], sess_options=so)
    load_ms = round((time.perf_counter() - t0) * 1000)
    after_load = mem()
    # Warm-up so the first clip's latency is not a one-off graph initialisation.
    model.recognize(np.zeros(16000, dtype=np.float32), sample_rate=16000)
    after_warm = mem()

    rows = [json.loads(l) for l in Path(args.manifest).read_text(encoding="utf-8").splitlines() if l.strip()]
    with open(args.out, "w", encoding="utf-8") as out:
        for r in rows:
            audio = load_wav(Path(args.root) / r["audio"])
            t = time.perf_counter()
            text = model.recognize(audio, sample_rate=16000)
            ms = round((time.perf_counter() - t) * 1000)
            r.update(engine="parakeet-tdt-0.6b-v3-int8", raw=text, stt_ms=ms,
                     audio_s=round(len(audio) / 16000, 2), **mem())
            out.write(json.dumps(r, ensure_ascii=False) + "\n")
            print(f"{r['id']}: {ms} ms  {text}")
        end = mem()
        out.write(json.dumps({"summary": {
            "engine": "parakeet-tdt-0.6b-v3-int8", "onnxruntime": ort.__version__,
            "onnx_asr": getattr(onnx_asr, "__version__", "?"), "load_ms": load_ms, "threads": args.threads, "arena": args.arena,
            "baseline": base, "after_load": after_load, "after_warmup": after_warm, "end": end,
            "cpu_count": psutil.cpu_count(logical=True),
        }}) + "\n")
    print(f"load {load_ms} ms; after load {after_load}; end {end}")


if __name__ == "__main__":
    main()
