"""
Moonshine STT server for NEXUS — local fallback when Groq cloud is unavailable.

This server runs LOCALLY on the user's device (127.0.0.1:39217).
Audio is sent from the NEXUS Rust client to this local server, transcribed,
and only the resulting TEXT is returned.

Architecture:
  Primary:   Groq Whisper Large v3 (cloud, free tier)
  Fallback:  Moonshine (local, CPU)

Moonshine is used instead of faster-whisper because:
  - Moonshine Small Streaming (123M params) has 7.84% WER vs Whisper tiny.en's ~18%
  - Moonshine is 10-100x faster than Whisper for real-time speech
  - Moonshine uses ONNX Runtime (same as our wake word engine)
  - Moonshine is designed for voice command recognition (low latency, streaming)

Requirements:
  pip install moonshine-voice fastapi uvicorn python-multipart

Run locally on the device:
  uvicorn stt_server:app --host 127.0.0.1 --port 39217

Environment:
  MOONSHINE_MODEL  — model architecture name (default: medium_streaming)
                     Options: tiny_streaming, small_streaming, medium_streaming
  MOONSHINE_LANG   — language code (default: en)

Models (CPU, ONNX Runtime):
  - tiny_streaming:   34M params,  12.00% WER, ~69ms on Linux x86
  - small_streaming:  123M params,  7.84% WER, ~165ms on Linux x86
  - medium_streaming: 245M params,  6.65% WER, ~269ms on Linux x86  (default)
"""

from __future__ import annotations

import os
import sys
import logging
import time
import io
import struct
import wave
import array
import asyncio
import json

from fastapi import FastAPI, UploadFile, File, WebSocket, WebSocketDisconnect
from fastapi.responses import JSONResponse

log = logging.getLogger("NEXUS.stt")
logging.basicConfig(level=logging.INFO, format="%(asctime)s %(levelname)s %(name)s %(message)s")

# ─── Model Configuration ───────────────────────────────────────────────────

# About 720 MB in memory; small_streaming takes about 430 MB (measured on Linux, 2026-12-23).
DEFAULT_MODEL = "medium_streaming"
MODEL_ARCH_NAME = os.getenv("MOONSHINE_MODEL", DEFAULT_MODEL)
LANGUAGE = os.getenv("MOONSHINE_LANG", "en")

app = FastAPI(title="NEXUS STT (Moonshine)", version="0.3.0")

# ─── Model Loading ─────────────────────────────────────────────────────────

_transcriber = None
_model_path = None
_model_arch = None
_model_arch_name = MODEL_ARCH_NAME


def _fetch_model():
    """The files of the model that MOONSHINE_MODEL names, downloaded if needed: (path, architecture).

    The architecture must be passed on and the returned one used. Without it the package answers with its own default,
    medium, and until 2026-12-23 that was loaded under whatever name the setting had.
    """
    from moonshine_voice import ModelArch, get_model_for_language

    wanted = getattr(ModelArch, MODEL_ARCH_NAME.strip().upper(), None)
    if wanted is None:
        log.warning("Unknown MOONSHINE_MODEL='%s', using %s", MODEL_ARCH_NAME, DEFAULT_MODEL)
        wanted = getattr(ModelArch, DEFAULT_MODEL.upper())
    return get_model_for_language(LANGUAGE, wanted)


def _load_model():
    """Load the Moonshine model. Called eagerly at startup."""
    global _transcriber, _model_path, _model_arch, _model_arch_name

    from moonshine_voice import ModelArch, Transcriber, get_model_for_language

    log.info("loading moonshine model=%s language=%s", MODEL_ARCH_NAME, LANGUAGE)
    _load_start = time.monotonic()

    try:
        model_path, arch = _fetch_model()
    except Exception as e:
        # Another size was chosen and cannot be downloaded now. The default is often on the disk already, and a speech
        # engine of the wrong size is better than none.
        log.warning("model %s is not available (%s), trying %s", MODEL_ARCH_NAME, e, DEFAULT_MODEL)
        model_path, arch = get_model_for_language(LANGUAGE, getattr(ModelArch, DEFAULT_MODEL.upper()))

    _transcriber = Transcriber(model_path=model_path, model_arch=arch)
    _teach_names(_transcriber)
    _model_path = model_path
    _model_arch = arch
    _model_arch_name = arch.name.lower()

    log.info("moonshine %s loaded in %.1fs from %s", _model_arch_name, time.monotonic() - _load_start, model_path)


def _get_transcriber():
    """Get the loaded transcriber instance."""
    if _transcriber is None:
        _load_model()
    return _transcriber


# Names the engine would otherwise write as everyday words: "track Claude" came back as "track clod" and "Codex" as
# "codec" (80 spoken commands, 2026-12-26). They only tip the balance; an ordinary "cloud" stays "cloud".
KEY_TERMS = ["Claude", "Codex", "Antigravity", "Gemini", "NEXUS", "WhatsApp", "GitHub", "CodeRabbit", "Spotify"]


def _teach_names(transcriber) -> None:
    try:
        transcriber.set_keyterms(KEY_TERMS)
    except Exception as e:  # an older package, or a model that cannot: speech works without it
        log.warning("key terms are not used (%s)", e)


# ─── Endpoints ─────────────────────────────────────────────────────────────


@app.get("/health")
async def health() -> JSONResponse:
    return JSONResponse({
        "ok": True,
        "model": f"moonshine-{_model_arch_name}",
        "language": LANGUAGE,
        "engine": "moonshine-voice (ONNX Runtime)",
        "model_loaded": _transcriber is not None,
    })


@app.post("/transcribe")
async def transcribe(audio: UploadFile = File(...)) -> JSONResponse:
    """Transcribe raw audio bytes. Returns {"text": "transcript"}.

    Accepts WAV (16kHz, mono, 16-bit PCM) or raw 16-bit LE mono PCM.
    """
    audio_bytes = await audio.read()
    if not audio_bytes:
        return JSONResponse({"text": ""}, status_code=400)

    # Check if the bytes start with a RIFF/WAV header. If not, assume raw
    # 16-bit LE mono PCM at 16kHz and wrap it in a WAV header.
    is_wav = len(audio_bytes) >= 12 and audio_bytes[:4] == b"RIFF" and audio_bytes[8:12] == b"WAVE"
    if not is_wav:
        sample_rate = 16000
        num_channels = 1
        bits_per_sample = 16
        data_len = len(audio_bytes)
        header = struct.pack(
            "<4sI4s4sIHHIIHH4sI",
            b"RIFF",
            36 + data_len,
            b"WAVE",
            b"fmt ",
            16,  # fmt chunk size
            1,   # PCM
            num_channels,
            sample_rate,
            sample_rate * num_channels * bits_per_sample // 8,  # byte rate
            num_channels * bits_per_sample // 8,  # block align
            bits_per_sample,
            b"data",
            data_len,
        )
        audio_bytes = header + audio_bytes
        log.info("wrapped raw PCM (%d bytes) in WAV header", data_len)

    # Parse WAV to extract raw float samples for Moonshine
    try:
        audio_data, sample_rate = _wav_to_float_samples(audio_bytes)
    except Exception as e:
        log.error("WAV parsing failed: %s", e)
        return JSONResponse({"text": "", "error": str(e)}, status_code=500)

    if len(audio_data) == 0:
        return JSONResponse({"text": ""})

    # Transcribe using Moonshine
    transcriber = _get_transcriber()
    _transcribe_start = time.monotonic()
    try:
        transcript = transcriber.transcribe_without_streaming(
            audio_data=audio_data,
            sample_rate=sample_rate,
        )
        # Join all transcript lines
        text = " ".join(line.text for line in transcript.lines).strip()
    except Exception as e:
        log.error("transcription failed: %s", e)
        return JSONResponse({"text": "", "error": str(e)}, status_code=500)

    _elapsed = time.monotonic() - _transcribe_start
    log.info(
        "transcribed %d samples → %d chars in %.2fs: '%s'",
        len(audio_data), len(text), _elapsed, text,
    )
    return JSONResponse({"text": text})


@app.websocket("/stream")
async def stream(websocket: WebSocket) -> None:
    """Live partial-transcript stream (plan Phase 4 — additive, best-effort).

    Runs ENTIRELY PARALLEL to /transcribe: this is for the on-screen live
    caption only (the user's own words growing while they still talk) and
    never feeds intent parsing/NLU/brain — that stays the batch /transcribe
    path, untouched. A dropped or failed connection here must never affect
    command execution; the Rust client treats every error as a silent no-op.

    Protocol: client sends raw 16-bit LE mono PCM @ 16kHz binary frames
    (same convention as /transcribe's raw-PCM branch); server pushes
    {"text": "<growing line>"} whenever Moonshine's LineTextChanged fires
    (the full current line, not a delta — Moonshine's own semantics).
    A text frame {"cmd": "stop"} or a client disconnect ends the stream.

    Uses a FRESH `Stream` per connection (one per NEXUS turn) off the
    existing global transcriber (reuses the already-loaded model — never
    loads a second one), so no text state bleeds between turns.
    """
    await websocket.accept()
    transcriber = _get_transcriber()
    stream_handle = transcriber.create_stream()
    pending_texts: list[str] = []
    # Moonshine reports ONE line at a time and starts a new line after a pause. A caption that showed only the current
    # line would drop everything said before the pause, so keep every line (by id, in order) and send them all joined:
    # the text only ever grows.
    lines_by_id: dict[int, str] = {}

    def _running_text() -> str:
        return " ".join(t for _, t in sorted(lines_by_id.items()) if t).strip()

    def _on_event(event) -> None:
        from moonshine_voice import LineTextChanged
        if isinstance(event, LineTextChanged):
            lines_by_id[event.line.line_id] = (event.line.text or "").strip()
            pending_texts.append(_running_text())

    stream_handle.add_listener(_on_event)
    stream_handle.start()
    log.info("stream: client connected")
    try:
        while True:
            message = await websocket.receive()
            if message.get("type") == "websocket.disconnect":
                break
            audio_bytes = message.get("bytes")
            if audio_bytes:
                try:
                    samples = array.array("h", audio_bytes)
                    float_samples = [s / 32768.0 for s in samples]
                    await asyncio.to_thread(stream_handle.add_audio, float_samples, 16000)
                except Exception as e:
                    log.warning("stream: add_audio failed — %s", e)
                for text in pending_texts:
                    await websocket.send_json({"text": text})
                pending_texts.clear()
                continue
            text_msg = message.get("text")
            if text_msg:
                try:
                    payload = json.loads(text_msg)
                except Exception:
                    payload = {}
                if payload.get("cmd") == "stop":
                    break
    except WebSocketDisconnect:
        log.info("stream: client disconnected")
    except Exception as e:
        log.warning("stream: unexpected error — %s", e)
    finally:
        try:
            # stop() transcribes whatever audio is left and fires the final
            # LineTextChanged/LineCompleted events into pending_texts via
            # _on_event — without flushing those here, the LAST (often most
            # complete) partial would be silently dropped.
            await asyncio.to_thread(stream_handle.stop)
        except Exception:
            pass
        try:
            for text in pending_texts:
                await websocket.send_json({"text": text})
        except Exception:
            pass
        try:
            await websocket.close()
        except Exception:
            pass
        log.info("stream: closed")


def _wav_to_float_samples(wav_bytes: bytes):
    """Parse WAV bytes and return (float_samples, sample_rate).

    Converts 16-bit signed PCM to float32 in range [-1.0, 1.0].
    """
    wf = wave.open(io.BytesIO(wav_bytes), "rb")
    sample_rate = wf.getframerate()
    n_channels = wf.getnchannels()
    sample_width = wf.getsampwidth()
    n_frames = wf.getnframes()
    raw = wf.readframes(n_frames)
    wf.close()

    if sample_width == 2:
        # 16-bit signed PCM → float32
        import array
        samples = array.array("h", raw)
        if n_channels > 1:
            # Downmix to mono by averaging channels
            mono = []
            for i in range(0, len(samples), n_channels):
                chunk = samples[i:i + n_channels]
                mono.append(sum(chunk) // n_channels)
            samples = array.array("h", mono)
        float_samples = [s / 32768.0 for s in samples]
    elif sample_width == 4:
        # 32-bit signed PCM → float32
        import array
        samples = array.array("i", raw)
        if n_channels > 1:
            mono = []
            for i in range(0, len(samples), n_channels):
                chunk = samples[i:i + n_channels]
                mono.append(sum(chunk) // n_channels)
            samples = array.array("i", mono)
        float_samples = [s / 2147483648.0 for s in samples]
    else:
        raise ValueError(f"Unsupported sample width: {sample_width} bytes")

    return float_samples, sample_rate


# ─── Startup ───────────────────────────────────────────────────────────────


@app.on_event("startup")
async def _startup():
    """Eagerly load the model at startup so the first transcription is fast."""
    _load_model()


if __name__ == "__main__":
    if "--prefetch" in sys.argv:
        # Download the model files into the cache and exit (no server, no model in memory). NEXUS runs this in the
        # background from the Command Hub so the first spoken command never waits for a 250 MB download.
        _p, _a = _fetch_model()
        print("READY", _p, flush=True)
        sys.exit(0)
    import uvicorn
    port = int(os.environ.get("NEXUS_STT_PORT", "39217"))
    uvicorn.run(app, host="127.0.0.1", port=port, log_level="warning")
