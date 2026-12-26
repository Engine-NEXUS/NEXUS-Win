//! The sound of a spoken alarm: a bell pattern repeated every 2.5 s until the alarm is stopped, snoozed, Ctrl+Space or
//! Esc twice is pressed (`hotkey::cancel_everything`), or one minute has passed. Silent in a meeting (the alert still
//! shows and is spoken when the meeting allows). The ring skips a beat while NEXUS is speaking so the spoken line is heard.
//!
//! Only `voice_reminders` starts it. The decisions are pure (`should_ring`, `RING_BEATS`) so they are tested without audio.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use tauri::{AppHandle, Manager, Runtime};

/// Time between the starts of two rings.
pub const RING_EVERY_MS: u64 = 2_500;
/// How many rings before it gives up on its own: one minute.
pub const RING_BEATS: u32 = 24;
const RING_GAIN: f32 = 0.85;

static RINGING: AtomicBool = AtomicBool::new(false);
static GENERATION: AtomicU64 = AtomicU64::new(0);

/// Whether an alarm is ringing now (so a bare "stop" or "I'm up" means the alarm).
pub fn ringing() -> bool {
    RINGING.load(Ordering::SeqCst)
}

/// Whether this beat should make a sound. Pure.
pub fn should_ring(still_this_alarm: bool, beat: u32, speaking: bool) -> bool {
    still_this_alarm && beat < RING_BEATS && !speaking
}

/// Stop the ring. Safe to call at any time; returns whether something was ringing.
pub fn stop() -> bool {
    GENERATION.fetch_add(1, Ordering::SeqCst);
    let was = RINGING.swap(false, Ordering::SeqCst);
    if was {
        tracing::info!("[ALARM] ring stopped");
    }
    was
}

/// Start ringing for a fired alarm. A newer alarm replaces the ring of an older one.
pub fn start<R: Runtime>(app: &AppHandle<R>) {
    let meeting = app
        .try_state::<std::sync::Arc<crate::meeting_detect::MeetingState>>()
        .map(|s| s.should_suppress_tts())
        .unwrap_or(false);
    if meeting {
        tracing::info!("[ALARM] in a meeting: no ring, the alert waits");
        return;
    }
    let gen = GENERATION.fetch_add(1, Ordering::SeqCst) + 1;
    RINGING.store(true, Ordering::SeqCst);
    let samples = crate::wake_cue::alarm_samples(crate::wake_cue::SAMPLE_RATE);
    let app = app.clone();
    std::thread::Builder::new()
        .name("alarm-ring".into())
        .spawn(move || {
            tracing::info!("[ALARM] ringing");
            for beat in 0..RING_BEATS {
                let mine = GENERATION.load(Ordering::SeqCst) == gen && RINGING.load(Ordering::SeqCst);
                if !mine {
                    return;
                }
                // `voice_rendering_now` is set by the playback loop itself; the meeting flag is only set by some paths
                // (live run 2026-12-22: the ring did not pause for "Sir, it's 7:39 PM. Your alarm." with the flag alone).
                let speaking = crate::tts::voice_rendering_now()
                    || app
                        .try_state::<std::sync::Arc<crate::meeting_detect::MeetingState>>()
                        .map(|s| s.tts_playing.load(Ordering::Relaxed))
                        .unwrap_or(false);
                if should_ring(mine, beat, speaking) {
                    crate::wake_cue::play_samples(samples.clone(), RING_GAIN);
                } else if speaking {
                    tracing::info!("[ALARM] beat {beat} skipped: NEXUS is speaking");
                }
                std::thread::sleep(Duration::from_millis(RING_EVERY_MS));
            }
            if GENERATION.load(Ordering::SeqCst) == gen {
                RINGING.store(false, Ordering::SeqCst);
                tracing::info!("[ALARM] rang for a minute; stopped by itself");
            }
        })
        .ok();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ring_stops_on_time_and_steps_aside_for_speech() {
        assert!(should_ring(true, 0, false));
        assert!(should_ring(true, RING_BEATS - 1, false));
        assert!(!should_ring(true, RING_BEATS, false), "it gives up after a minute");
        assert!(!should_ring(true, 3, true), "silent while NEXUS speaks");
        assert!(!should_ring(false, 3, false), "a stopped or replaced alarm never rings");
        assert_eq!(RING_EVERY_MS as u32 * RING_BEATS, 60_000);
    }

    #[test]
    fn the_ring_sound_is_short_and_not_silent() {
        let s = crate::wake_cue::alarm_samples(48_000);
        assert!(s.len() > 48_000 / 2 && s.len() < 48_000 * 2, "about a second of sound");
        assert!(s.iter().any(|v| v.abs() > 0.45), "peak is normalised to 0.5, like the wake cues");
    }

    #[test]
    fn stopping_twice_is_harmless() {
        stop();
        assert!(!ringing());
        assert!(!stop());
    }
}
