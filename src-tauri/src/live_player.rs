//! Streaming player for Gemini Live audio (docs/features/212, Part B4): 24 kHz mono PCM16 into one rodio sink.
//!
//! Like the normal speech path it feeds the echo canceller (`barge_gate::push_render_audio`), holds the speech volume
//! lease (volume + other apps' media) with its heartbeat while audio plays, marks "NEXUS is speaking" for the meeting
//! gate, and respects meeting mute. `stop()` flushes the queue at once (the local cut-in and the server's `interrupted`).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager, Runtime};

/// Mic level (post echo cancellation, full scale 1.0) that counts as the user talking over her.
pub const CUTIN_RMS: f32 = 0.04;
/// How long it must hold before playback is cut locally.
pub const CUTIN_MS: u32 = 150;
/// Silence in the sink for this long releases the volume lease and the speaking flag.
const RELEASE_AFTER: Duration = Duration::from_millis(600);

/// The local cut-in rule. Pure: feed one mic chunk at a time.
#[derive(Debug, Default)]
pub struct CutIn {
    acc_ms: u32,
}

impl CutIn {
    /// True exactly when the mic has been above `CUTIN_RMS` for `CUTIN_MS` while she is playing.
    pub fn feed(&mut self, rms: f32, chunk_ms: u32, playing: bool) -> bool {
        if !playing || rms < CUTIN_RMS {
            self.acc_ms = 0;
            return false;
        }
        self.acc_ms += chunk_ms;
        if self.acc_ms >= CUTIN_MS {
            self.acc_ms = 0;
            return true;
        }
        false
    }
}

enum Cmd {
    Pcm(Vec<i16>, u32),
    Stop,
    Shutdown,
}

pub struct LivePlayer {
    tx: Sender<Cmd>,
    playing: Arc<AtomicBool>,
}

impl LivePlayer {
    /// Opens the output device on its own thread (the stream is not `Send`). `None` when there is no device.
    pub fn start<R: Runtime>(app: &AppHandle<R>) -> Option<Self> {
        let volume = crate::tts::read_tts_volume(app);
        let pause_media = crate::commands::read_pause_media(app);
        let meeting = app.try_state::<Arc<crate::meeting_detect::MeetingState>>().map(|s| s.inner().clone());
        let (tx, rx) = std::sync::mpsc::channel::<Cmd>();
        let (ready_tx, ready_rx) = std::sync::mpsc::channel::<bool>();
        let playing = Arc::new(AtomicBool::new(false));
        let flag = playing.clone();
        std::thread::Builder::new()
            .name("live-player".into())
            .spawn(move || player_thread(rx, ready_tx, flag, volume, pause_media, meeting))
            .ok()?;
        match ready_rx.recv_timeout(Duration::from_secs(3)) {
            Ok(true) => Some(Self { tx, playing }),
            _ => {
                tracing::warn!("live_player: no audio output device");
                None
            }
        }
    }

    pub fn push(&self, pcm: Vec<i16>, rate: u32) {
        self.playing.store(true, Ordering::SeqCst);
        let _ = self.tx.send(Cmd::Pcm(pcm, rate));
    }

    /// Flush everything queued, now.
    pub fn stop(&self) {
        self.playing.store(false, Ordering::SeqCst);
        let _ = self.tx.send(Cmd::Stop);
    }

    pub fn shutdown(&self) {
        self.playing.store(false, Ordering::SeqCst);
        let _ = self.tx.send(Cmd::Shutdown);
    }

    pub fn is_playing(&self) -> bool {
        self.playing.load(Ordering::SeqCst)
    }
}

fn player_thread(
    rx: Receiver<Cmd>,
    ready: Sender<bool>,
    playing: Arc<AtomicBool>,
    volume: u8,
    pause_media: bool,
    meeting: Option<Arc<crate::meeting_detect::MeetingState>>,
) {
    use rodio::buffer::SamplesBuffer;
    use rodio::{OutputStream, Sink};
    let Ok((_stream, handle)) = OutputStream::try_default() else {
        let _ = ready.send(false);
        return;
    };
    let Ok(mut sink) = Sink::try_new(&handle) else {
        let _ = ready.send(false);
        return;
    };
    crate::quiet::mute_sink(&sink);
    let _ = ready.send(true);
    let mut lease: Option<crate::volume::TtsVolumeLease> = None;
    let mut speaking = false;
    let mut empty_since: Option<Instant> = None;
    let set_speaking = |on: bool| {
        if let Some(m) = &meeting {
            m.set_tts_playing(on);
        }
    };
    loop {
        match rx.recv_timeout(Duration::from_millis(20)) {
            Ok(Cmd::Pcm(pcm, rate)) => {
                if meeting.as_ref().is_some_and(|m| m.should_suppress_tts()) {
                    continue; // a meeting started mid-call: stay silent
                }
                if !speaking {
                    speaking = true;
                    lease = crate::volume::ensure_live_speech_lease(volume, pause_media);
                    set_speaking(true);
                }
                let f: Vec<f32> = pcm.iter().map(|s| *s as f32 / 32768.0).collect();
                crate::barge_gate::push_render_audio(rate, &f);
                sink.append(SamplesBuffer::new(1, rate, pcm));
                empty_since = None;
            }
            Ok(Cmd::Stop) => {
                sink.stop();
                match Sink::try_new(&handle) {
                    Ok(s) => {
                        crate::quiet::mute_sink(&s);
                        sink = s;
                    }
                    Err(_) => break,
                }
                crate::barge_gate::reset_aec();
                empty_since = Some(Instant::now());
            }
            Ok(Cmd::Shutdown) | Err(RecvTimeoutError::Disconnected) => break,
            Err(RecvTimeoutError::Timeout) => {}
        }
        if !sink.empty() {
            crate::tts::apply_duck(&sink);
            crate::volume::heartbeat();
            crate::keep_awake::heartbeat();
            playing.store(true, Ordering::SeqCst);
            empty_since = None;
        } else if speaking {
            let since = *empty_since.get_or_insert_with(Instant::now);
            if since.elapsed() >= RELEASE_AFTER {
                speaking = false;
                lease = None;
                set_speaking(false);
                playing.store(false, Ordering::SeqCst);
                empty_since = None;
            }
        }
    }
    sink.stop();
    drop(lease);
    set_speaking(false);
    playing.store(false, Ordering::SeqCst);
    crate::barge_gate::reset_aec();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cut_in_needs_loud_mic_for_150_ms_while_she_speaks() {
        let mut c = CutIn::default();
        assert!(!c.feed(0.5, 80, false), "nothing playing: nothing to cut");
        assert!(!c.feed(0.5, 80, true), "80 ms is not enough");
        assert!(c.feed(0.5, 80, true), "160 ms of loud mic cuts");
        assert!(!c.feed(0.5, 80, true), "the counter restarts after a cut");
    }

    #[test]
    fn a_quiet_chunk_or_the_end_of_playback_resets_the_cut_in() {
        let mut c = CutIn::default();
        assert!(!c.feed(0.5, 80, true));
        assert!(!c.feed(CUTIN_RMS / 2.0, 80, true));
        assert!(!c.feed(0.5, 80, true), "one loud chunk after a quiet one is not sustained");
        assert!(!c.feed(0.5, 80, false));
        assert!(!c.feed(0.5, 80, true));
        assert!(c.feed(CUTIN_RMS, 80, true), "the threshold itself counts");
    }

    #[test]
    fn thresholds_are_the_documented_ones() {
        assert_eq!((CUTIN_RMS, CUTIN_MS), (0.04, 150));
    }
}
