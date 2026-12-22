//! Live checks of streamed answers against the real providers (docs/features/195 C1). Test-only, ignored:
//! they use the owner's own API keys (Windows Credential Manager, as the app reads them) and the network.
//!
//!   set NEXUS_REAL_KEYRING=1
//!   cargo test --lib --features custom-protocol,admin-brain stream_bench -- --ignored --nocapture --test-threads=1
//!
//! Writes `docs/testing/runs/stream-answers-live-<date>.json`. Keys are never printed.

use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use crate::router::{self, ProviderKeys};

/// General questions of the kind that reach 9Router: short facts, explanations, multi-sentence answers.
const QUESTIONS: &[&str] = &[
    "what is the capital of australia",
    "how far away is the moon",
    "why is the sky blue",
    "explain how a vaccine trains the immune system",
    "what's a good way to fall asleep faster",
    "give me three tips for a job interview",
    "what is the difference between weather and climate",
    "who wrote pride and prejudice and what is it about",
    "how does a refrigerator keep food cold",
    "what should I cook tonight with rice, eggs and spinach",
    "why do cats purr",
    "what is compound interest",
    "how do I stay focused while studying for exams",
    "what causes earthquakes",
    "tell me a fun fact about octopuses",
    "how many hours of sleep does an adult need",
    "what is the best way to learn a new language quickly",
    "explain what an API is in simple words",
    "what is photosynthesis",
    "how can I reduce stress before a presentation",
];

fn keys() -> ProviderKeys {
    let settings = std::env::var("APPDATA")
        .ok()
        .map(|d| std::path::PathBuf::from(d).join("com.nexus.assistant").join("settings.json"))
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
        .unwrap_or_default();
    let read = |service: &str, camel: &str| {
        crate::auth_vault::get_api_key(service)
            .or_else(|| settings.get(camel).and_then(|v| v.as_str()).map(str::to_string))
            .unwrap_or_default()
    };
    ProviderKeys {
        groq: read("groq", "groqApiKey"),
        gemini: read("gemini", "geminiApiKey"),
        cerebras: read("cerebras", "cerebrasApiKey"),
        ask_refused: false,
        no_backup: false,
    }
}

fn client() -> reqwest::Client {
    reqwest::Client::builder().connect_timeout(Duration::from_secs(5)).build().unwrap()
}

/// Edge synthesis time for `text` (the real cloud voice the app uses first), in ms; `None` if it failed.
/// Time to the first playable piece of the streamed Edge voice (change 203), in ms.
async fn piece_ms(text: &str) -> Option<u64> {
    let t = Instant::now();
    let (_first, mut rest) = crate::tts_edge_stream::stream_sentence(text, "en-GB-RyanNeural").await.ok()?;
    let ms = t.elapsed().as_millis() as u64;
    while rest.recv().await.is_some() {}
    Some(ms)
}

async fn synth_ms(text: &str) -> Option<u64> {
    let t = Instant::now();
    crate::tts_edge::synthesize_to_pcm(text, "en-GB-RyanNeural").await.ok()?;
    Some(t.elapsed().as_millis() as u64)
}

fn median(v: &mut [u64]) -> Option<u64> {
    if v.is_empty() {
        return None;
    }
    v.sort_unstable();
    Some(v[v.len() / 2])
}

fn p95(v: &mut [u64]) -> Option<u64> {
    if v.is_empty() {
        return None;
    }
    v.sort_unstable();
    let rank = ((v.len() as f64) * 0.95).ceil() as usize;
    Some(v[rank.clamp(1, v.len()) - 1])
}

#[tokio::test]
#[ignore = "live: uses the owner's API keys and the network"]
async fn live_streamed_vs_batch_first_sound() {
    let keys = keys();
    println!(
        "keys present: groq={} gemini={} cerebras={}",
        !keys.groq.is_empty(),
        !keys.gemini.is_empty(),
        !keys.cerebras.is_empty()
    );
    assert!(
        !(keys.groq.is_empty() && keys.gemini.is_empty() && keys.cerebras.is_empty()),
        "no provider key found (set NEXUS_REAL_KEYRING=1)"
    );
    let client = client();
    // Warm the Edge connection once so the first question is not charged for it (the app pre-warms at wake).
    let _ = synth_ms("Ready.").await;

    let mut rows = Vec::new();
    let (mut batch_answer, mut batch_sound, mut stream_first, mut stream_sound, mut stream_full) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let mut failures = Vec::new();
    let (mut batch_piece_sound, mut stream_piece_sound) = (Vec::new(), Vec::new());

    for (i, q) in QUESTIONS.iter().enumerate() {
        // Alternate which path goes first so a warm connection does not favour one side.
        let stream_first_order = i % 2 == 0;
        let mut batch: Option<(u64, String, String)> = None;
        let mut streamed: Option<(u64, u64, Vec<String>, String, bool)> = None;
        for pass in 0..2 {
            let do_stream = (pass == 0) == stream_first_order;
            tokio::time::sleep(Duration::from_millis(2500)).await; // stay under the free-tier request rate
            if do_stream {
                let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
                let stop = AtomicBool::new(false);
                let t = Instant::now();
                let collector = tokio::spawn(async move {
                    let mut first_at = None;
                    let mut got = Vec::new();
                    while let Some(c) = rx.recv().await {
                        first_at.get_or_insert_with(Instant::now);
                        got.push(c);
                    }
                    (first_at, got)
                });
                let ans = router::stream_question(q, None, &keys, &client, tx, &stop).await;
                let full = t.elapsed().as_millis() as u64;
                let (first_at, got) = collector.await.unwrap();
                match (ans, first_at) {
                    (Some(a), Some(f)) => {
                        let first = f.duration_since(t).as_millis() as u64;
                        assert_eq!(a.clauses, got, "every clause reached the listener in order");
                        streamed = Some((first, full, got, a.provider.name().to_string(), a.truncated));
                    }
                    _ => failures.push(format!("stream failed: {q}")),
                }
            } else {
                let t = Instant::now();
                match router::route_question(q, None, &keys, &client).await {
                    Some(r) => batch = Some((t.elapsed().as_millis() as u64, r.text, r.provider.name().to_string())),
                    None => failures.push(format!("batch failed: {q}")),
                }
            }
        }
        let mut row = serde_json::json!({ "question": q });
        if let Some((ms, text, provider)) = &batch {
            // Today's path: the whole answer, then the TTS speaks its first planned chunk.
            let first_chunk = crate::tts::plan_chunks(text).into_iter().next().unwrap_or_default();
            let synth = synth_ms(&first_chunk).await;
            let piece = piece_ms(&first_chunk).await;
            batch_answer.push(*ms);
            if let Some(p) = piece {
                batch_piece_sound.push(ms + p);
            }
            if let Some(s) = synth {
                batch_sound.push(ms + s);
            }
            row["batch"] = serde_json::json!({
                "provider": provider, "answer_ms": ms, "first_chunk": first_chunk,
                "first_chunk_synth_ms": synth, "est_first_sound_ms": synth.map(|s| ms + s),
                "first_chunk_piece_ms": piece, "est_first_sound_streamed_audio_ms": piece.map(|p| ms + p),
                "chars": text.chars().count(),
            });
        }
        if let Some((first, full, clauses, provider, truncated)) = &streamed {
            let synth = synth_ms(&clauses[0]).await;
            let piece = piece_ms(&clauses[0]).await;
            if let Some(p) = piece {
                stream_piece_sound.push(first + p);
            }
            stream_first.push(*first);
            stream_full.push(*full);
            if let Some(s) = synth {
                stream_sound.push(first + s);
            }
            row["stream"] = serde_json::json!({
                "provider": provider, "first_clause_ms": first, "full_ms": full,
                "first_clause_synth_ms": synth, "est_first_sound_ms": synth.map(|s| first + s),
                "first_clause_piece_ms": piece, "est_first_sound_streamed_audio_ms": piece.map(|p| first + p),
                "clauses": clauses, "truncated": truncated,
            });
        }
        println!(
            "{:>2}. batch sound ~{:>5}ms | stream first clause {:>5}ms, sound ~{:>5}ms | {}",
            i + 1,
            row["batch"]["est_first_sound_ms"].as_u64().map(|v| v.to_string()).unwrap_or("-".into()),
            row["stream"]["first_clause_ms"].as_u64().map(|v| v.to_string()).unwrap_or("-".into()),
            row["stream"]["est_first_sound_ms"].as_u64().map(|v| v.to_string()).unwrap_or("-".into()),
            q
        );
        rows.push(row);
    }

    let summary = serde_json::json!({
        "questions": QUESTIONS.len(),
        "failures": failures,
        "batch_answer_ms": { "median": median(&mut batch_answer.clone()), "p95": p95(&mut batch_answer.clone()) },
        "batch_est_first_sound_ms": { "median": median(&mut batch_sound.clone()), "p95": p95(&mut batch_sound.clone()) },
        "stream_first_clause_ms": { "median": median(&mut stream_first.clone()), "p95": p95(&mut stream_first.clone()) },
        "stream_est_first_sound_ms": { "median": median(&mut stream_sound.clone()), "p95": p95(&mut stream_sound.clone()) },
        "batch_streamed_audio_est_first_sound_ms": { "median": median(&mut batch_piece_sound.clone()), "p95": p95(&mut batch_piece_sound.clone()) },
        "stream_streamed_audio_est_first_sound_ms": { "median": median(&mut stream_piece_sound.clone()), "p95": p95(&mut stream_piece_sound.clone()) },
        "stream_full_ms": { "median": median(&mut stream_full.clone()), "p95": p95(&mut stream_full.clone()) },
        "note": "est_first_sound = model time + Edge synthesis of the first spoken piece. Excludes speech-to-text, \
                 the frontend hop and audio device start (same for both paths).",
    });
    println!("{}", serde_json::to_string_pretty(&summary).unwrap());
    let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../docs/testing/runs/stream-answers-live-20261125-run3.json");
    std::fs::write(&out, serde_json::to_string_pretty(&serde_json::json!({ "summary": summary, "rows": rows })).unwrap())
        .unwrap();
    println!("wrote {}", out.display());
}

#[tokio::test]
#[ignore = "live: uses the owner's API keys and the network"]
async fn live_stopping_mid_answer_ends_the_model_stream_quickly() {
    let keys = keys();
    let client = client();
    let q = "explain in detail, in at least eight sentences, how the internet routes a message across the world";

    // 1. The speaker goes away after the first clause (barge-in closes the clause channel).
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<String>();
    let stop = AtomicBool::new(false);
    let t = Instant::now();
    let stream = router::stream_question(q, None, &keys, &client, tx, &stop);
    let listener = async {
        let first = rx.recv().await;
        let at = Instant::now();
        drop(rx);
        (first, at)
    };
    let (ans, (first, closed_at)) = tokio::join!(stream, listener);
    let after_close = closed_at.elapsed().as_millis();
    let a = ans.expect("something was streamed");
    println!(
        "closed after first clause: {:?} | stream returned {}ms after the close | {} clause(s) sent | total {}ms",
        first,
        after_close,
        a.clauses.len(),
        t.elapsed().as_millis()
    );
    assert!(a.truncated, "a stopped stream is marked truncated");
    assert!(a.clauses.len() <= 2, "at most the clause in flight after the close");

    tokio::time::sleep(Duration::from_millis(2500)).await;

    // 2. The turn is cancelled (stop flag) after the first clause.
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<String>();
    let stop = std::sync::Arc::new(AtomicBool::new(false));
    let stop2 = stop.clone();
    let t = Instant::now();
    let canceller = async move {
        let _ = rx.recv().await;
        stop2.store(true, std::sync::atomic::Ordering::SeqCst);
        let at = Instant::now();
        let mut later = 0;
        while rx.recv().await.is_some() {
            later += 1;
        }
        (at, later)
    };
    let (ans, (cancel_at, later)) = tokio::join!(router::stream_question(q, None, &keys, &client, tx, &stop), canceller);
    println!(
        "cancelled after first clause: stream returned {}ms after the cancel, {} more clause(s) arrived, total {}ms",
        cancel_at.elapsed().as_millis(),
        later,
        t.elapsed().as_millis()
    );
    assert!(ans.map(|a| a.truncated).unwrap_or(true));
    assert!(later <= 1, "at most the clause already in flight");
}

#[tokio::test]
#[ignore = "live: uses the network"]
async fn live_bad_keys_fail_fast_and_stream_nothing() {
    let keys = ProviderKeys { groq: "gsk_invalid_test_key".into(), gemini: "invalid".into(), ..Default::default() };
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<String>();
    let stop = AtomicBool::new(false);
    let t = Instant::now();
    let ans = router::stream_question("what is the capital of france", None, &keys, &client(), tx, &stop).await;
    let ms = t.elapsed().as_millis();
    println!("bad keys: result {:?}, {}ms", ans.as_ref().map(|a| a.clauses.len()), ms);
    assert!(ans.is_none(), "nothing streamed, so the app falls back to the normal path");
    assert!(rx.recv().await.is_none());
    assert!(ms < 8_000, "all providers refused quickly ({ms}ms)");
}

#[tokio::test]
#[ignore = "live: uses the network"]
async fn live_edge_synthesis_time_by_length() {
    let texts = [
        "Canberra, sir.",
        "The capital of Australia is Canberra.",
        "Because molecules in the air scatter blue light more than red light,",
        "The Moon is about 384,400 kilometers from Earth on average, though its distance varies a little over the month.",
    ];
    let _ = synth_ms("Ready.").await;
    let mut out = Vec::new();
    for t in texts {
        let mut v = Vec::new();
        for _ in 0..5 {
            tokio::time::sleep(Duration::from_millis(400)).await;
            if let Some(ms) = synth_ms(t).await {
                v.push(ms);
            }
        }
        let mut s = v.clone();
        println!("{:>3} chars: {:?} median {:?}", t.chars().count(), v, median(&mut s));
        out.push(serde_json::json!({ "chars": t.chars().count(), "ms": v, "median": median(&mut s) }));
    }
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../docs/testing/runs/edge-synth-by-length-20261125.json");
    std::fs::write(path, serde_json::to_string_pretty(&out).unwrap()).unwrap();
}

#[tokio::test]
#[ignore = "live: uses the network"]
async fn live_edge_first_audio_bytes_vs_whole_piece() {
    let texts = [
        "The capital of Australia is Canberra.",
        "Because molecules in the air scatter blue light more than red light,",
        "The Moon is about 384,400 kilometers from Earth on average, though its distance varies a little over the month.",
    ];
    let _ = crate::tts_edge::first_audio_timing("Ready.", "en-GB-RyanNeural").await;
    let mut rows = Vec::new();
    for t in texts {
        let (mut firsts, mut fulls) = (Vec::new(), Vec::new());
        for _ in 0..5 {
            tokio::time::sleep(Duration::from_millis(400)).await;
            if let Ok((first, full, chunks, bytes)) = crate::tts_edge::first_audio_timing(t, "en-GB-RyanNeural").await {
                println!("{:>3} chars: first audio {first:>4}ms, whole {full:>4}ms ({chunks} chunks, {bytes} bytes)", t.chars().count());
                firsts.push(first);
                fulls.push(full);
            }
        }
        rows.push(serde_json::json!({
            "chars": t.chars().count(),
            "first_audio_ms": firsts.clone(), "whole_ms": fulls.clone(),
            "median_first": median(&mut firsts), "median_whole": median(&mut fulls),
        }));
    }
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../docs/testing/runs/edge-first-audio-20261125.json");
    std::fs::write(path, serde_json::to_string_pretty(&rows).unwrap()).unwrap();
}

/// Change 203: first piece of the streamed Edge voice vs the whole-piece synthesis the app used, same text,
/// alternating order; also checks the streamed pieces carry the whole audio and every caption word.
#[tokio::test]
#[ignore = "live: uses the network"]
async fn live_edge_streamed_first_piece_vs_whole_piece() {
    let texts = [
        "The capital of Australia is Canberra.",
        "Because molecules in the air scatter blue light more than red light,",
        "The Moon is about 384,400 kilometers from Earth on average, though its distance varies a little over the month.",
        "Cats purr by rapidly contracting the muscles in their larynx,",
    ];
    let voice = "en-GB-RyanNeural";
    let _ = synth_ms("Ready.").await;
    let (mut first_piece, mut whole) = (Vec::new(), Vec::new());
    let mut rows = Vec::new();
    for (i, t) in texts.iter().enumerate() {
        for rep in 0..5 {
            let stream_first = (i + rep) % 2 == 0;
            let mut s_ms = 0;
            let mut w_ms = 0;
            let mut streamed = (0usize, 0usize, 0usize);
            let mut reference = (0usize, 0usize);
            for pass in 0..2 {
                tokio::time::sleep(Duration::from_millis(400)).await;
                if (pass == 0) == stream_first {
                    let t0 = Instant::now();
                    let (p, mut rest) = crate::tts_edge_stream::stream_sentence(t, voice).await.expect("streamed");
                    s_ms = t0.elapsed().as_millis() as u64;
                    let (mut samples, mut words, mut pieces) = (p.samples.len(), p.words.len(), 1);
                    while let Some(item) = rest.recv().await {
                        let p = item.expect("no mid-stream error");
                        samples += p.samples.len();
                        words += p.words.len();
                        pieces += 1;
                    }
                    streamed = (samples, words, pieces);
                } else {
                    let t0 = Instant::now();
                    let (samples, _, b) = crate::tts_edge::synthesize_to_pcm(t, voice).await.expect("whole");
                    w_ms = t0.elapsed().as_millis() as u64;
                    reference = (samples.len(), b.len());
                }
            }
            println!(
                "{:>3} chars: first piece {s_ms:>4}ms vs whole {w_ms:>4}ms | samples {} vs {} | words {} vs {} | {} pieces",
                t.chars().count(), streamed.0, reference.0, streamed.1, reference.1, streamed.2
            );
            assert_eq!(streamed.1, reference.1, "every caption word arrives");
            assert!((streamed.0 as i64 - reference.0 as i64).abs() <= 2304, "same audio within two frames");
            first_piece.push(s_ms);
            whole.push(w_ms);
            rows.push(serde_json::json!({ "chars": t.chars().count(), "first_piece_ms": s_ms, "whole_ms": w_ms,
                "samples": [streamed.0, reference.0], "words": [streamed.1, reference.1], "pieces": streamed.2 }));
        }
    }
    let summary = serde_json::json!({
        "first_piece_ms": { "median": median(&mut first_piece.clone()), "p95": p95(&mut first_piece.clone()) },
        "whole_piece_ms": { "median": median(&mut whole.clone()), "p95": p95(&mut whole.clone()) },
    });
    println!("{}", serde_json::to_string_pretty(&summary).unwrap());
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../docs/testing/runs/edge-audio-stream-live-20261125.json");
    std::fs::write(path, serde_json::to_string_pretty(&serde_json::json!({ "summary": summary, "rows": rows })).unwrap()).unwrap();
}

/// Change 204: the chosen replacement voices against their real APIs. Groq uses the owner's key; ElevenLabs and
/// OpenAI are only checked with a bad key (no keys on this laptop): they must fail fast with a readable reason, which
/// is what hands the line to Edge.
#[tokio::test]
#[ignore = "live: uses the owner's Groq key and the network"]
async fn live_chosen_voices() {
    use crate::tts_voice_provider::{synthesize_api, VoiceChoice, VoiceProvider, GROQ_TTS_MODEL, OPENAI_TTS_MODEL};
    let groq = keys().groq;
    let lines = ["The capital of Australia is Canberra.", "Cats purr by contracting the muscles in their larynx."];
    let mut out = serde_json::json!({});
    if !groq.is_empty() {
        let choice = VoiceChoice { provider: VoiceProvider::Groq, voice: "daniel".into(), model: GROQ_TTS_MODEL.into(), key: Some(groq) };
        let mut rows = Vec::new();
        for l in lines {
            for _ in 0..3 {
                tokio::time::sleep(Duration::from_millis(2500)).await;
                let t = Instant::now();
                let r = synthesize_api(&choice, l).await;
                let ms = t.elapsed().as_millis() as u64;
                let edge = synth_ms(l).await;
                match &r {
                    Ok((s, sr, cap)) => println!(
                        "groq ok {ms}ms (edge whole {edge:?}ms) | {} samples @ {sr} Hz = {}ms audio, {} caption words",
                        s.len(), cap.total_ms, cap.words.len()
                    ),
                    Err(e) => println!("groq failed after {ms}ms: {e}"),
                }
                rows.push(serde_json::json!({ "text": l, "ms": ms, "edge_whole_ms": edge, "ok": r.is_ok(),
                    "error": r.as_ref().err(), "audio_ms": r.as_ref().ok().map(|x| x.2.total_ms) }));
            }
        }
        out["groq"] = serde_json::json!(rows);
    }
    for (provider, model, voice) in [
        (VoiceProvider::ElevenLabs, "eleven_flash_v2_5", "JBFqnCBsd6RMkjVDRZzb"),
        (VoiceProvider::OpenAi, OPENAI_TTS_MODEL, "onyx"),
    ] {
        let choice = VoiceChoice { provider, voice: voice.into(), model: model.into(), key: Some("invalid-test-key".into()) };
        let t = Instant::now();
        let r = synthesize_api(&choice, "Hello there.").await;
        let ms = t.elapsed().as_millis();
        println!("{} with a bad key: {:?} after {ms}ms", provider.label(), r.as_ref().err());
        assert!(r.is_err());
        assert!(ms < 5_000, "a refused key must not stall the line");
        out[provider.label()] = serde_json::json!({ "error": r.err(), "ms": ms });
    }
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../docs/testing/runs/chosen-voices-live-20261126.json");
    std::fs::write(path, serde_json::to_string_pretty(&out).unwrap()).unwrap();
}
