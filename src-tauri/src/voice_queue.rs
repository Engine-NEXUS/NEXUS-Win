//! Plays the pieces of one spoken line in order, as they arrive, on an output that may have been opened before the first
//! piece exists (plan 265, step 5). It knows nothing about the app: what happens is told through `Event`s.

use std::collections::VecDeque;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::Duration;

use rodio::{buffer::SamplesBuffer, Sink};

use crate::tts::CaptionTrack;

/// Mono samples, their rate, and the words in them.
pub type Piece = (Vec<f32>, u32, CaptionTrack);

/// How often the position is reported and a stop is noticed.
const TICK: Duration = Duration::from_millis(20);

pub enum Event<'a> {
    /// This piece starts to play or is queued behind the one before. Its times are already on the line's own clock.
    Piece { audio: &'a [f32], rate: u32, caption: &'a CaptionTrack },
    /// The line is under way (also in a gap while the next piece is still being made).
    Tick,
    Position(u64),
    Stopped(u64),
    Finished(u64),
}

/// Plays until `None` arrives or the sender is gone, or until `stopped`. If no piece ever came, nothing is told at the
/// end: nothing was heard, and the caller may still say the line another way.
pub fn play(sink: &Sink, pieces: &Receiver<Option<Piece>>, stopped: impl Fn() -> bool, mut tell: impl FnMut(Event)) {
    let mut queued_ms = VecDeque::<u64>::new();
    let (mut all_ms, mut done_ms) = (0u64, 0u64);
    let (mut started, mut more) = (false, true);
    loop {
        let mut piece = None;
        if more {
            match pieces.recv_timeout(TICK) {
                Ok(Some(p)) => piece = Some(p),
                Ok(None) | Err(RecvTimeoutError::Disconnected) => more = false,
                Err(RecvTimeoutError::Timeout) => {}
            }
        } else {
            std::thread::sleep(TICK);
        }
        if stopped() {
            sink.stop();
            tell(Event::Stopped(done_ms));
            return;
        }
        if let Some((audio, rate, mut caption)) = piece {
            for w in caption.words.iter_mut() {
                w.start_ms += all_ms;
            }
            caption.envelope_start_ms = all_ms;
            tell(Event::Piece { audio: &audio, rate, caption: &caption });
            all_ms += caption.total_ms;
            queued_ms.push_back(caption.total_ms);
            sink.append(SamplesBuffer::new(1, rate, audio));
            started = true;
            continue;
        }
        if !started {
            if more {
                continue;
            }
            return;
        }
        tell(Event::Tick);
        while queued_ms.len() > sink.len() {
            done_ms += queued_ms.pop_front().unwrap_or(0);
        }
        if !sink.empty() {
            tell(Event::Position(done_ms + sink.get_pos().as_millis() as u64));
        } else if !more {
            tell(Event::Finished(all_ms));
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tts::CaptionWord;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc::channel;

    fn piece(word: &str, ms: u64) -> Piece {
        let caption = CaptionTrack {
            words: vec![CaptionWord { text: word.into(), start_ms: 0, duration_ms: ms }],
            total_ms: ms,
            ..Default::default()
        };
        (vec![0.1; ms as usize], 1000, caption)
    }

    /// Runs `play` on a sink without a sound card; a thread takes the samples out as fast as a real one would.
    fn told(pieces: Receiver<Option<Piece>>, stop: &AtomicBool) -> Vec<String> {
        let (sink, mut out) = Sink::new_idle();
        let over = std::sync::Arc::new(AtomicBool::new(false));
        let end = over.clone();
        let card = std::thread::spawn(move || {
            while !end.load(Ordering::SeqCst) {
                for _ in 0..10 {
                    let _ = out.next();
                }
                std::thread::sleep(Duration::from_millis(2));
            }
        });
        let mut log: Vec<String> = Vec::new();
        play(&sink, &pieces, || stop.load(Ordering::SeqCst), |e| {
            let line = match e {
                Event::Piece { caption, .. } => format!("{}@{}", caption.words[0].text, caption.words[0].start_ms),
                Event::Stopped(ms) => format!("stopped@{ms}"),
                Event::Finished(ms) => format!("finished@{ms}"),
                Event::Tick | Event::Position(_) => return,
            };
            log.push(line);
        });
        over.store(true, Ordering::SeqCst);
        card.join().unwrap();
        log
    }

    #[test]
    fn pieces_that_come_late_play_in_order_on_one_clock() {
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(120)); // the player was there first
            tx.send(Some(piece("one", 100))).unwrap();
            tx.send(Some(piece("two", 60))).unwrap();
            std::thread::sleep(Duration::from_millis(400)); // a gap: the next sentence is still being made
            tx.send(Some(piece("three", 50))).unwrap();
            tx.send(None).unwrap();
        });
        assert_eq!(told(rx, &AtomicBool::new(false)), ["one@0", "two@100", "three@160", "finished@210"]);
    }

    #[test]
    fn a_line_that_never_got_a_voice_is_left_open_for_another_try() {
        let (tx, rx) = channel::<Option<Piece>>();
        drop(tx);
        assert!(told(rx, &AtomicBool::new(false)).is_empty());
    }

    #[test]
    fn a_stop_ends_it_also_before_the_first_sound() {
        let (tx, rx) = channel::<Option<Piece>>();
        let started = std::time::Instant::now();
        assert_eq!(told(rx, &AtomicBool::new(true)), ["stopped@0"]);
        assert!(started.elapsed() < Duration::from_millis(200));
        drop(tx);
        let (tx, rx) = channel();
        tx.send(Some(piece("one", 100))).unwrap();
        assert_eq!(told(rx, &AtomicBool::new(true)), ["stopped@0"], "a piece that is ready is not played after a stop");
    }
}
