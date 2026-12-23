//! Play the Edge voice as its audio arrives (docs/features/195, change 203).
//!
//! Measured 2026-11-25: Edge sends the first audio bytes ~200 ms after the request, but the whole piece
//! takes 260-850 ms; the app waited for all of it before the first sample played. Here the MP3 bytes are
//! decoded while they arrive and handed out in small pieces: the first one as soon as ~120 ms of audio
//! exists, later ones of ~400 ms. Each piece carries its own caption words (from Edge's word-boundary
//! events) relative to the piece start, which is exactly what `voice_queue::play` expects.
//!
//! - [`PieceAssembler`]: pure — PCM + absolute word timings in, pieces out.
//! - [`stream_sentence`]: network + decode glue. The decoder runs on its own thread (symphonia reads
//!   through a blocking channel reader); dropping the piece receiver stops the decoder and the network
//!   stream.

use crate::tts::{CaptionTrack, CaptionWord};

/// The first piece is handed out once this much audio exists (smaller = sooner first sound, but the
/// player must not run dry before the next piece; Edge delivers ~10x faster than real time).
pub const FIRST_PIECE_MS: u64 = 120;
/// Later pieces (fewer caption events, same latency: playback is already running).
pub const NEXT_PIECE_MS: u64 = 400;
/// Longest wait for the first piece before the caller falls back to whole-piece synthesis.
pub const FIRST_PIECE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(4);

/// A piece of decoded audio with the caption words that start inside it (`start_ms` relative to the piece).
#[derive(Debug, Clone, PartialEq)]
pub struct Piece {
    pub samples: Vec<f32>,
    pub sample_rate: u32,
    pub words: Vec<CaptionWord>,
}

impl Piece {
    pub fn total_ms(&self) -> u64 {
        self.samples.len() as u64 * 1000 / (self.sample_rate as u64).max(1)
    }

    /// The `(samples, sample_rate, caption)` triple the player takes.
    pub fn into_track(self, frame_ms: u64) -> (Vec<f32>, u32, CaptionTrack) {
        let total_ms = self.total_ms();
        let envelope = crate::tts::compute_envelope(&self.samples, self.sample_rate, frame_ms);
        let caption = CaptionTrack {
            words: self.words,
            total_ms,
            estimated: false,
            envelope,
            frame_ms,
            envelope_start_ms: 0,
            system: false,
        };
        (self.samples, self.sample_rate, caption)
    }
}

/// Cuts a growing PCM stream into pieces and files each word into the piece where it starts. A word whose
/// timing arrives after its piece was already handed out goes into the next piece at its start (0 ms).
pub struct PieceAssembler {
    sample_rate: u32,
    pending: Vec<f32>,
    /// Absolute start (ms from the start of the sentence) of `pending[0]`.
    pending_start_ms: u64,
    /// Words not yet filed (absolute `start_ms`).
    words: Vec<CaptionWord>,
    emitted: usize,
}

impl PieceAssembler {
    pub fn new(sample_rate: u32) -> Self {
        Self { sample_rate, pending: Vec::new(), pending_start_ms: 0, words: Vec::new(), emitted: 0 }
    }

    pub fn add_word(&mut self, word: CaptionWord) {
        self.words.push(word);
    }

    fn ms(&self, samples: usize) -> u64 {
        samples as u64 * 1000 / (self.sample_rate as u64).max(1)
    }

    /// Add decoded samples; returns a piece once enough audio has collected.
    pub fn push(&mut self, samples: &[f32]) -> Option<Piece> {
        self.pending.extend_from_slice(samples);
        let want = if self.emitted == 0 { FIRST_PIECE_MS } else { NEXT_PIECE_MS };
        (self.ms(self.pending.len()) >= want).then(|| self.cut(false))
    }

    /// The stream ended: whatever is left (and every remaining word).
    pub fn finish(&mut self) -> Option<Piece> {
        (!self.pending.is_empty() || !self.words.is_empty()).then(|| self.cut(true))
    }

    fn cut(&mut self, last: bool) -> Piece {
        let samples = std::mem::take(&mut self.pending);
        let start = self.pending_start_ms;
        let end = start + self.ms(samples.len());
        let mut inside = Vec::new();
        self.words.retain(|w| {
            if last || w.start_ms < end {
                inside.push(CaptionWord {
                    text: w.text.clone(),
                    start_ms: w.start_ms.saturating_sub(start),
                    duration_ms: w.duration_ms,
                });
                false
            } else {
                true
            }
        });
        inside.sort_by_key(|w| w.start_ms);
        self.pending_start_ms = end;
        self.emitted += 1;
        Piece { samples, sample_rate: self.sample_rate, words: inside }
    }
}

/// `Read` over byte chunks arriving on a channel; blocks until the next chunk, EOF when the sender is gone.
struct ChannelReader {
    // In a Mutex only to be `Sync` (symphonia's source bound); one thread ever reads it.
    rx: std::sync::Mutex<std::sync::mpsc::Receiver<Vec<u8>>>,
    buf: Vec<u8>,
    pos: usize,
}

impl std::io::Read for ChannelReader {
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        while self.pos >= self.buf.len() {
            let next = self.rx.lock().map_err(|_| std::io::Error::other("reader lock"))?.recv();
            match next {
                Ok(b) => {
                    self.buf = b;
                    self.pos = 0;
                }
                Err(_) => return Ok(0),
            }
        }
        let n = out.len().min(self.buf.len() - self.pos);
        out[..n].copy_from_slice(&self.buf[self.pos..self.pos + n]);
        self.pos += n;
        Ok(n)
    }
}

/// What the decoder thread needs besides the audio bytes.
enum Feed {
    Word(CaptionWord),
}

/// Decode MP3 from `bytes` as it arrives; send pieces on `out`. Runs on its own thread.
fn decode_thread(
    bytes: std::sync::mpsc::Receiver<Vec<u8>>,
    words: std::sync::mpsc::Receiver<Feed>,
    out: tokio::sync::mpsc::UnboundedSender<Result<Piece, String>>,
) {
    use symphonia::core::audio::SampleBuffer;
    use symphonia::core::codecs::DecoderOptions;
    use symphonia::core::formats::FormatOptions;
    use symphonia::core::io::{MediaSourceStream, ReadOnlySource};
    use symphonia::core::meta::MetadataOptions;
    use symphonia::core::probe::Hint;

    let fail = |e: String| {
        let _ = out.send(Err(e));
    };
    let source = ReadOnlySource::new(ChannelReader { rx: std::sync::Mutex::new(bytes), buf: Vec::new(), pos: 0 });
    let mss = MediaSourceStream::new(Box::new(source), Default::default());
    let mut hint = Hint::new();
    hint.with_extension("mp3");
    let probed = match symphonia::default::get_probe().format(&hint, mss, &FormatOptions::default(), &MetadataOptions::default()) {
        Ok(p) => p,
        Err(e) => return fail(format!("mp3 probe failed: {e}")),
    };
    let mut format = probed.format;
    let Some(track) = format.default_track() else { return fail("mp3 stream has no track".into()) };
    let track_id = track.id;
    let sample_rate = track.codec_params.sample_rate.unwrap_or(24_000);
    let mut decoder = match symphonia::default::get_codecs().make(&track.codec_params, &DecoderOptions::default()) {
        Ok(d) => d,
        Err(e) => return fail(format!("mp3 decoder failed: {e}")),
    };
    let mut asm = PieceAssembler::new(sample_rate);
    let mut buf: Option<SampleBuffer<f32>> = None;
    loop {
        while let Ok(Feed::Word(w)) = words.try_recv() {
            asm.add_word(w);
        }
        let packet = match format.next_packet() {
            Ok(p) => p,
            Err(symphonia::core::errors::Error::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => break,
            Err(e) => {
                // A truncated final frame also ends here; anything decoded so far is still played.
                tracing::debug!("tts-edge-stream: packet read ended: {e}");
                break;
            }
        };
        if packet.track_id() != track_id {
            continue;
        }
        let decoded = match decoder.decode(&packet) {
            Ok(d) => d,
            Err(symphonia::core::errors::Error::DecodeError(e)) => {
                tracing::debug!("tts-edge-stream: skipped a bad frame: {e}");
                continue;
            }
            Err(e) => return fail(format!("mp3 decode failed: {e}")),
        };
        let spec = *decoded.spec();
        let b = buf.get_or_insert_with(|| SampleBuffer::<f32>::new(decoded.capacity() as u64, spec));
        if b.capacity() < decoded.capacity() {
            *b = SampleBuffer::<f32>::new(decoded.capacity() as u64, spec);
        }
        b.copy_interleaved_ref(decoded);
        let channels = spec.channels.count().max(1);
        let mono: Vec<f32> = if channels == 1 {
            b.samples().to_vec()
        } else {
            b.samples().chunks(channels).map(|f| f.iter().sum::<f32>() / channels as f32).collect()
        };
        if let Some(piece) = asm.push(&mono) {
            if out.send(Ok(piece)).is_err() {
                return; // the player is gone (stopped): dropping `bytes` stops the network side too
            }
        }
    }
    while let Ok(Feed::Word(w)) = words.try_recv() {
        asm.add_word(w);
    }
    if let Some(piece) = asm.finish() {
        let _ = out.send(Ok(piece));
    }
}

/// Start the Edge voice for `text` and return its first piece as soon as it exists, plus a receiver for the
/// rest. `Err` (before any audio) means the caller should use whole-piece synthesis instead. An `Err` item on
/// the receiver means the stream broke after some audio was handed out.
pub async fn stream_sentence(
    text: &str,
    voice: &str,
) -> Result<(Piece, tokio::sync::mpsc::UnboundedReceiver<Result<Piece, String>>), String> {
    use futures_util::StreamExt;
    let mut events = crate::tts_edge::open_stream(text, voice).await?;
    let (bytes_tx, bytes_rx) = std::sync::mpsc::channel::<Vec<u8>>();
    let (words_tx, words_rx) = std::sync::mpsc::channel::<Feed>();
    let (out_tx, mut out_rx) = tokio::sync::mpsc::unbounded_channel::<Result<Piece, String>>();
    let err_tx = out_tx.clone();
    std::thread::Builder::new()
        .name("tts-edge-decode".into())
        .spawn(move || decode_thread(bytes_rx, words_rx, out_tx))
        .map_err(|e| format!("decoder thread: {e}"))?;
    tokio::spawn(async move {
        let mut got_audio = false;
        while let Some(ev) = events.next().await {
            match ev {
                Ok(edge_tts_rust::SynthesisEvent::Audio(a)) => {
                    got_audio = true;
                    if bytes_tx.send(a.to_vec()).is_err() {
                        return; // decoder stopped
                    }
                }
                Ok(edge_tts_rust::SynthesisEvent::Boundary(b)) => {
                    for w in crate::tts::boundaries_to_words(&[b], 0) {
                        let _ = words_tx.send(Feed::Word(w));
                    }
                }
                Err(e) => {
                    crate::tts_edge::note_stream_failed();
                    let _ = err_tx.send(Err(format!("edge stream broke: {e}")));
                    return;
                }
            }
        }
        if got_audio {
            crate::tts_edge::note_stream_ok();
        } else {
            let _ = err_tx.send(Err("edge stream sent no audio".into()));
        }
        // Dropping bytes_tx ends the decoder's input: it flushes the last piece.
    });
    match tokio::time::timeout(FIRST_PIECE_TIMEOUT, out_rx.recv()).await {
        Ok(Some(Ok(first))) => Ok((first, out_rx)),
        Ok(Some(Err(e))) => Err(e),
        Ok(None) => Err("edge stream ended before any audio".into()),
        Err(_) => Err("edge stream: no audio in time".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn word(text: &str, start_ms: u64) -> CaptionWord {
        CaptionWord { text: text.into(), start_ms, duration_ms: 100 }
    }

    /// 24 kHz: 24 samples per ms.
    fn ms_of_audio(ms: usize) -> Vec<f32> {
        vec![0.1; ms * 24]
    }

    #[test]
    fn the_first_piece_is_small_and_later_pieces_are_bigger() {
        let mut a = PieceAssembler::new(24_000);
        assert!(a.push(&ms_of_audio(100)).is_none(), "not yet 120 ms");
        let p1 = a.push(&ms_of_audio(40)).expect("first piece at 140 ms");
        assert_eq!(p1.total_ms(), 140);
        assert!(a.push(&ms_of_audio(300)).is_none(), "later pieces wait for 400 ms");
        let p2 = a.push(&ms_of_audio(150)).expect("second piece");
        assert_eq!(p2.total_ms(), 450);
        assert!(a.finish().is_none(), "nothing left");
        a.push(&ms_of_audio(10));
        assert_eq!(a.finish().unwrap().total_ms(), 10, "a short tail is still played");
    }

    #[test]
    fn words_land_in_the_piece_where_they_start_relative_to_it() {
        let mut a = PieceAssembler::new(24_000);
        a.add_word(word("The", 0));
        a.add_word(word("capital", 90));
        a.add_word(word("of", 300));
        let p1 = a.push(&ms_of_audio(150)).unwrap(); // covers 0..150
        assert_eq!(p1.words, vec![word("The", 0), word("capital", 90)]);
        a.add_word(word("Australia", 420));
        let p2 = a.push(&ms_of_audio(400)).unwrap(); // covers 150..550
        assert_eq!(p2.words, vec![word("of", 150), word("Australia", 270)]);
    }

    #[test]
    fn a_word_that_arrives_late_goes_into_the_next_piece_at_its_start() {
        let mut a = PieceAssembler::new(24_000);
        let p1 = a.push(&ms_of_audio(150)).unwrap();
        assert!(p1.words.is_empty());
        a.add_word(word("late", 100)); // its audio was already handed out
        let rest = a.finish().unwrap();
        assert_eq!(rest.words, vec![word("late", 0)]);
    }

    #[test]
    fn nothing_in_nothing_out() {
        assert!(PieceAssembler::new(24_000).finish().is_none());
    }

    #[test]
    fn the_channel_reader_returns_chunks_in_order_then_eof() {
        use std::io::Read;
        let (tx, rx) = std::sync::mpsc::channel();
        tx.send(vec![1, 2, 3]).unwrap();
        tx.send(vec![]).unwrap();
        tx.send(vec![4]).unwrap();
        drop(tx);
        let mut r = ChannelReader { rx: std::sync::Mutex::new(rx), buf: Vec::new(), pos: 0 };
        let mut all = Vec::new();
        r.read_to_end(&mut all).unwrap();
        assert_eq!(all, vec![1, 2, 3, 4]);
    }

    /// The real decoder over a real MP3 delivered in small byte chunks gives the same audio as decoding the
    /// whole file at once (rodio, as the app does today). The MP3 is made by the live Edge voice.
    #[tokio::test]
    #[ignore = "live: uses the network"]
    async fn live_incremental_decode_matches_whole_file_decode() {
        let mp3 = crate::tts_edge::synthesize_to_mp3("The capital of Australia is Canberra, sir.", "en-GB-RyanNeural")
            .await
            .unwrap();
        let whole: Vec<f32> = rodio::Decoder::new(std::io::Cursor::new(mp3.clone()))
            .unwrap()
            .map(|s: i16| s as f32 / i16::MAX as f32)
            .collect();
        let (bytes_tx, bytes_rx) = std::sync::mpsc::channel();
        let (_words_tx, words_rx) = std::sync::mpsc::channel();
        let (out_tx, mut out_rx) = tokio::sync::mpsc::unbounded_channel();
        let t = std::thread::spawn(move || decode_thread(bytes_rx, words_rx, out_tx));
        for c in mp3.chunks(700) {
            bytes_tx.send(c.to_vec()).unwrap();
        }
        drop(bytes_tx);
        t.join().unwrap();
        let mut pieces = Vec::new();
        while let Some(p) = out_rx.recv().await {
            pieces.push(p.unwrap());
        }
        let streamed: Vec<f32> = pieces.iter().flat_map(|p| p.samples.clone()).collect();
        println!("whole {} samples, streamed {} samples in {} pieces", whole.len(), streamed.len(), pieces.len());
        assert!(pieces.len() >= 3);
        let diff = (whole.len() as i64 - streamed.len() as i64).abs();
        assert!(diff <= 1152 * 2, "lengths agree within two MP3 frames ({diff})");
        let n = whole.len().min(streamed.len());
        let max_err = whole[..n].iter().zip(&streamed[..n]).map(|(a, b)| (a - b).abs()).fold(0.0f32, f32::max);
        assert!(max_err < 0.01, "same samples (max difference {max_err})");
    }
}
