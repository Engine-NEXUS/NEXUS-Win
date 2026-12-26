//! Which cloud lane (a service and one of its models) is refusing requests, and until when (plan 265, step 2).
//!
//! Asking a service that has just refused costs a round trip on every turn and gets the same answer. Groq counts its free
//! requests per MODEL, so one model's limit must not switch off another: the wake check uses `whisper-large-v3-turbo`,
//! commands use `whisper-large-v3`, answers use two chat models. A rejected key does count for the whole service.
//!
//! Remembered: 429 (until the time the service gives), 401/402 (the key), 403 and 404 (this model). Timeouts, network
//! errors and 5xx are not refusals and change nothing. A success, or saving another key, clears the mark at once. Kept on
//! disk, because a restart used to forget it and the first wake check after it fired a false wake (2026-12-15).

use parking_lot::Mutex;
use std::collections::HashMap;

pub(crate) const GROQ: &str = "groq";
pub(crate) const GEMINI: &str = "gemini";
pub(crate) const CEREBRAS: &str = "cerebras";
pub(crate) const DEEPGRAM: &str = "deepgram";

const MINUTE: u64 = 60 * 1000;
const MAX_MS: u64 = 24 * 60 * MINUTE;
/// A rejected key gives no retry time. Saving a new key ends it at once, so this is only for a key that was repaired on
/// the service's side. The start-up check asks again at every start. Half an hour was too short: after it the warm local
/// engine was unloaded, and the next "Nexus" met a rejected key and a cold engine together.
const KEY_MS: u64 = 6 * 60 * MINUTE;
const BLOCKED_MS: u64 = 30 * MINUTE;
/// A retired model does not come back within the day.
const GONE_MS: u64 = 6 * 60 * MINUTE;
const FILE: &str = "cloud_refusals.json";
/// The single mark for all of Groq's speech models, before 2026-12-22. It was mostly set by the wake check.
const OLD_FILE: &str = "stt_cloud_limited_until";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Refusal {
    /// 429, with the wait in ms when the service gives one.
    Limit(Option<u64>),
    /// 401 or 402: the key, so every model of the service.
    Key,
    /// 403: not allowed for this model.
    Blocked,
    /// 404: the model is retired.
    Gone,
}

/// What an error reply means for the next request; `None` = nothing (try again as usual). Pure.
pub(crate) fn classify(status: u16, retry_after: Option<&str>, body: &str) -> Option<Refusal> {
    match status {
        429 => {
            let header = retry_after.and_then(|h| h.trim().parse::<f64>().ok()).filter(|s| *s >= 0.0).map(|s| (s * 1000.0) as u64);
            Some(Refusal::Limit(header.or_else(|| retry_after_ms(body))))
        }
        401 | 402 => Some(Refusal::Key),
        // Gemini reports a wrong key as a plain 400
        400 if body.contains("API_KEY_INVALID") => Some(Refusal::Key),
        403 => Some(Refusal::Blocked),
        404 => Some(Refusal::Gone),
        _ => None,
    }
}

/// "Please try again in 14m24s" / "in 7.5s" / "in 2h3m" (Groq), "Please retry in 34.07s" (Gemini) -> milliseconds. Pure.
pub(crate) fn retry_after_ms(message: &str) -> Option<u64> {
    let rest = ["try again in ", "retry in "].iter().find_map(|lead| message.split(lead).nth(1))?;
    let spec: String = rest.chars().take_while(|c| c.is_ascii_digit() || matches!(c, '.' | 'h' | 'm' | 's')).collect();
    let (mut total, mut num) = (0f64, String::new());
    let mut any = false;
    let mut chars = spec.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '0'..='9' | '.' => num.push(c),
            'h' | 'm' | 's' => {
                let v: f64 = num.parse().ok()?;
                num.clear();
                let unit = if c == 'h' { 3_600_000.0 } else if c == 'm' && chars.peek() == Some(&'s') { chars.next(); 1.0 } else if c == 'm' { 60_000.0 } else { 1000.0 };
                total += v * unit;
                any = true;
            }
            _ => break,
        }
    }
    any.then_some(total as u64)
}

/// The marks themselves: lane -> unix ms until which it refuses. Time is passed in, so every rule is testable.
#[derive(Debug, Default, Clone, PartialEq)]
struct Book(HashMap<String, u64>);

fn lane(service: &str, model: &str) -> String {
    format!("{service}/{model}")
}

impl Book {
    fn note(&mut self, service: &str, model: &str, why: Refusal, now: u64) {
        let (key, wait) = match why {
            // Speech models without a time: a used-up day is the usual reason. Chat models: a full minute is.
            Refusal::Limit(ms) => (lane(service, model), ms.unwrap_or(if model.starts_with("whisper") { 30 * MINUTE } else { MINUTE })),
            Refusal::Key => (lane(service, "*"), KEY_MS),
            Refusal::Blocked => (lane(service, model), BLOCKED_MS),
            Refusal::Gone => (lane(service, model), GONE_MS),
        };
        let until = now + wait.min(MAX_MS);
        let slot = self.0.entry(key).or_insert(0);
        *slot = until.max(*slot);
    }

    fn key_refused(&self, service: &str, now: u64) -> bool {
        self.0.get(&lane(service, "*")).is_some_and(|t| now < *t)
    }

    fn until(&self, service: &str, model: &str) -> u64 {
        let at = |m| self.0.get(&lane(service, m)).copied().unwrap_or(0);
        at(model).max(at("*"))
    }

    fn refused(&self, service: &str, model: &str, now: u64) -> bool {
        now < self.until(service, model)
    }

    /// The service answered: neither this model nor the key is refused. `true` when a mark was removed.
    fn answered(&mut self, service: &str, model: &str) -> bool {
        let a = self.0.remove(&lane(service, model)).is_some();
        self.0.remove(&lane(service, "*")).is_some() || a
    }

    fn clear(&mut self, service: &str) -> bool {
        let before = self.0.len();
        let prefix = format!("{service}/");
        self.0.retain(|k, _| !k.starts_with(&prefix));
        self.0.len() != before
    }

    /// Marks that still hold; a time further away than any real refusal (a changed clock) is cut.
    fn load(json: &str, now: u64) -> Self {
        let map: HashMap<String, u64> = serde_json::from_str(json).unwrap_or_default();
        Book(map.into_iter().filter(|(_, t)| *t > now).map(|(k, t)| (k, t.min(now + MAX_MS))).collect())
    }

    /// The lanes worth asking, in order. When every lane refuses: the one that is free again first, but never one whose
    /// key was rejected. So a wrong mark can cost time, not the answer.
    fn worth_asking<T: Copy>(&self, lanes: &[T], id: impl Fn(T) -> (&'static str, &'static str), now: u64) -> Vec<T> {
        let open: Vec<T> = lanes.iter().copied().filter(|l| !self.refused(id(*l).0, id(*l).1, now)).collect();
        if !open.is_empty() {
            return open;
        }
        lanes.iter().copied().filter(|l| !self.key_refused(id(*l).0, now)).min_by_key(|l| self.until(id(*l).0, id(*l).1)).into_iter().collect()
    }
}

static BOOK: Mutex<Option<Book>> = Mutex::new(None);

/// Tests that set or clear the process-wide marks take this lock (they run in parallel).
#[cfg(test)]
pub(crate) static TEST_GUARD: Mutex<()> = Mutex::new(());

fn unix_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_millis() as u64
}

fn file(name: &str) -> Option<std::path::PathBuf> {
    if cfg!(test) {
        return None;
    }
    crate::app_dirs::nexus_data_dir().map(|d| d.join(name))
}

fn load() -> Book {
    let now = unix_ms();
    let mut book = file(FILE).and_then(|f| std::fs::read_to_string(f).ok()).map(|t| Book::load(&t, now)).unwrap_or_default();
    if let Some(old) = file(OLD_FILE).filter(|f| f.exists()) {
        if let Some(until) = std::fs::read_to_string(&old).ok().and_then(|t| t.trim().parse::<u64>().ok()).filter(|t| *t > now) {
            book.note(GROQ, crate::stt_groq::GROQ_MODEL_TURBO, Refusal::Limit(Some(until - now)), now);
        }
        let _ = std::fs::remove_file(old);
    }
    book
}

/// Run `f` on the marks; `true` from `f` = they changed, so save them.
fn with<R>(f: impl FnOnce(&mut Book) -> (R, bool)) -> R {
    let mut guard = BOOK.lock();
    let book = guard.get_or_insert_with(load);
    let (out, changed) = f(book);
    if changed {
        if let (Some(path), Ok(json)) = (file(FILE), serde_json::to_string(&book.0)) {
            let _ = std::fs::write(path, json);
        }
    }
    out
}

/// An error reply from `service`/`model`: remember it when it is a refusal.
pub(crate) fn note_reply(service: &str, model: &str, status: u16, retry_after: Option<&str>, body: &str) {
    if let Some(why) = classify(status, retry_after, body) {
        let now = unix_ms();
        let until = with(|b| {
            b.note(service, model, why, now);
            (b.until(service, model), true)
        });
        tracing::warn!("[REFUSED] {service} {model}: HTTP {status}, not asked again for {} s", until.saturating_sub(now) / 1000);
    }
}

/// `service`/`model` answered.
pub(crate) fn note_answer(service: &str, model: &str) {
    if with(|b| { let c = b.answered(service, model); (c, c) }) {
        tracing::info!("[REFUSED] {service} {model} answers again");
    }
}

/// The key of `service` changed: what was refused with the old key says nothing any more.
pub(crate) fn clear(service: &str) {
    with(|b| ((), b.clear(service)));
    // another key can belong to another account
    if let Some(left) = LEFT.lock().as_mut() {
        left.retain(|k, _| !k.starts_with(&format!("{service}/")));
    }
}

pub(crate) fn refused(service: &str, model: &str) -> bool {
    with(|b| (b.refused(service, model, unix_ms()), false))
}

/// The key of `service` was rejected and nothing has shown since that it works.
pub(crate) fn key_refused(service: &str) -> bool {
    with(|b| (b.key_refused(service, unix_ms()), false))
}

/// Unix ms until which `service`/`model` refuses; `None` when it does not.
pub(crate) fn refused_until(service: &str, model: &str) -> Option<u64> {
    let now = unix_ms();
    Some(with(|b| (b.until(service, model), false))).filter(|t| *t > now)
}

/// A test showed that the key of `service` works. A model's own limit stays.
pub(crate) fn note_key_works(service: &str) {
    with(|b| ((), b.0.remove(&lane(service, "*")).is_some()));
}

/// [`Book::worth_asking`] on the live marks.
pub(crate) fn worth_asking<T: Copy>(lanes: &[T], id: impl Fn(T) -> (&'static str, &'static str)) -> Vec<T> {
    with(|b| (b.worth_asking(lanes, id, unix_ms()), false))
}

/// The value of the `retry-after` header.
pub(crate) fn retry_header(headers: &reqwest::header::HeaderMap) -> Option<String> {
    headers.get("retry-after").and_then(|v| v.to_str().ok()).map(str::to_string)
}

/// What each lane said it has left: lane -> (left, limit, unix ms). In memory only.
static LEFT: Mutex<Option<HashMap<String, (u32, u32, u64)>>> = Mutex::new(None);
/// The allowance fills up again during the day, so an old figure says nothing.
const LEFT_FRESH_MS: u64 = 60 * MINUTE;

/// (requests left, limit) as `service`/`model` last said; `None` when that is unknown or older than an hour.
pub(crate) fn requests_left(service: &str, model: &str) -> Option<(u32, u32)> {
    let (left, limit, at) = *LEFT.lock().as_ref()?.get(&lane(service, model))?;
    (unix_ms().saturating_sub(at) < LEFT_FRESH_MS).then_some((left, limit))
}

/// One line per reply with what is left of the request allowance, when the service says (Groq does). A day of these shows
/// what a turn really costs. The figure is also kept for [`requests_left`].
pub(crate) fn log_remaining(service: &str, model: &str, headers: &reqwest::header::HeaderMap) {
    let get = |name: &str| headers.get(name).and_then(|v| v.to_str().ok());
    if let Some(left) = get("x-ratelimit-remaining-requests") {
        let limit = get("x-ratelimit-limit-requests");
        tracing::info!("[QUOTA] {service} {model}: {left} of {} requests left", limit.unwrap_or("?"));
        if let (Ok(left), Some(Ok(limit))) = (left.trim().parse(), limit.map(|l| l.trim().parse())) {
            LEFT.lock().get_or_insert_with(HashMap::new).insert(lane(service, model), (left, limit, unix_ms()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const T: u64 = 1_800_000_000_000;
    const TURBO: &str = "whisper-large-v3-turbo";
    const LARGE: &str = "whisper-large-v3";

    #[test]
    fn retry_times_are_read() {
        let m = "Rate limit reached ... requests per day (RPD): Limit 100, Used 100, Requested 1. Please try again in 14m24s. Need more";
        assert_eq!(retry_after_ms(m), Some(864_000));
        assert_eq!(retry_after_ms("Please try again in 7.5s."), Some(7_500));
        assert_eq!(retry_after_ms("Please try again in 2h3m."), Some(7_380_000));
        assert_eq!(retry_after_ms("Please try again in 250ms."), Some(250));
        assert_eq!(retry_after_ms("Quota exceeded. Please retry in 34.5s."), Some(34_500));
        assert_eq!(retry_after_ms("no time here"), None);
    }

    #[test]
    fn only_refusals_are_remembered() {
        assert_eq!(classify(429, Some("12"), "Please try again in 5s."), Some(Refusal::Limit(Some(12_000))), "the header wins");
        assert_eq!(classify(429, None, "Please try again in 5s."), Some(Refusal::Limit(Some(5_000))));
        assert_eq!(classify(429, Some("Wed, 21 Oct"), "x"), Some(Refusal::Limit(None)));
        assert_eq!(classify(401, None, ""), Some(Refusal::Key));
        assert_eq!(classify(400, None, r#"{"reason": "API_KEY_INVALID"}"#), Some(Refusal::Key));
        assert_eq!(classify(403, None, ""), Some(Refusal::Blocked));
        assert_eq!(classify(404, None, ""), Some(Refusal::Gone));
        for status in [400, 408, 413, 500, 502, 503] {
            assert_eq!(classify(status, None, "server trouble"), None, "{status}");
        }
    }

    #[test]
    fn one_models_limit_leaves_the_others_alone_and_a_key_does_not() {
        let mut b = Book::default();
        b.note(GROQ, TURBO, Refusal::Limit(Some(10 * MINUTE)), T);
        assert!(b.refused(GROQ, TURBO, T) && !b.refused(GROQ, LARGE, T), "a used-up wake check must not slow commands down");
        assert!(b.refused(GROQ, TURBO, T + 10 * MINUTE - 1) && !b.refused(GROQ, TURBO, T + 10 * MINUTE), "until the given time");
        b.note(GROQ, LARGE, Refusal::Key, T);
        assert!(b.refused(GROQ, "openai/gpt-oss-120b", T), "one key for speech and answers");
        assert!(!b.refused(DEEPGRAM, "nova-2", T), "another service has another key");
    }

    #[test]
    fn without_a_time_speech_waits_half_an_hour_and_chat_one_minute() {
        let mut b = Book::default();
        b.note(GROQ, LARGE, Refusal::Limit(None), T);
        b.note(GROQ, "openai/gpt-oss-20b", Refusal::Limit(None), T);
        assert!(b.refused(GROQ, LARGE, T + 29 * MINUTE));
        assert!(!b.refused(GROQ, "openai/gpt-oss-20b", T + MINUTE));
        b.note(GEMINI, "m", Refusal::Limit(Some(90 * 24 * 60 * MINUTE)), T);
        assert!(!b.refused(GEMINI, "m", T + MAX_MS), "never longer than a day");
    }

    #[test]
    fn an_answer_or_a_new_key_ends_it() {
        let mut b = Book::default();
        b.note(GROQ, TURBO, Refusal::Limit(None), T);
        b.note(GROQ, LARGE, Refusal::Key, T);
        assert!(b.answered(GROQ, LARGE), "an answer proves the key works");
        assert!(!b.refused(GROQ, LARGE, T) && b.refused(GROQ, TURBO, T), "but says nothing about another model's limit");
        assert!(!b.answered(GROQ, LARGE), "nothing left to remove");
        assert!(b.answered(GROQ, TURBO) && !b.refused(GROQ, TURBO, T), "an answer ends this model's own limit");
        b.note(GROQ, TURBO, Refusal::Limit(None), T);
        b.note(GEMINI, "m", Refusal::Key, T);
        assert!(b.clear(GROQ) && !b.refused(GROQ, TURBO, T) && b.refused(GEMINI, "m", T));
    }

    #[test]
    fn marks_survive_a_restart_but_not_their_time() {
        let mut b = Book::default();
        b.note(GROQ, LARGE, Refusal::Limit(Some(MINUTE)), T);
        b.note(GROQ, TURBO, Refusal::Limit(Some(5 * MINUTE)), T);
        let saved = serde_json::to_string(&b.0).unwrap();
        let later = Book::load(&saved, T + 2 * MINUTE);
        assert!(!later.refused(GROQ, LARGE, T + 2 * MINUTE) && later.refused(GROQ, TURBO, T + 2 * MINUTE));
        assert!(!Book::load(&saved, T - 40 * MAX_MS).refused(GROQ, TURBO, T), "a wrong clock cannot block for weeks");
        assert_eq!(Book::load("not json", T), Book::default());
    }

    #[test]
    fn what_is_left_is_read_from_the_reply() {
        let mut h = reqwest::header::HeaderMap::new();
        log_remaining("left-test", "m", &h);
        assert_eq!(requests_left("left-test", "m"), None);
        h.insert("x-ratelimit-remaining-requests", "37".parse().unwrap());
        h.insert("x-ratelimit-limit-requests", "100".parse().unwrap());
        log_remaining("left-test", "m", &h);
        assert_eq!(requests_left("left-test", "m"), Some((37, 100)));
        assert_eq!(requests_left("left-test", "other"), None);
    }

    #[test]
    fn refused_lanes_are_skipped_and_never_all_of_them() {
        let lanes = [(GROQ, "a"), (GROQ, "b"), (GEMINI, "g")];
        let ask = |b: &Book| b.worth_asking(&lanes, |l| l, T);
        let mut b = Book::default();
        assert_eq!(ask(&b), lanes);
        b.note(GROQ, "a", Refusal::Limit(Some(10 * MINUTE)), T);
        assert_eq!(ask(&b), [(GROQ, "b"), (GEMINI, "g")]);
        b.note(GROQ, "b", Refusal::Limit(Some(2 * MINUTE)), T);
        b.note(GEMINI, "g", Refusal::Limit(Some(5 * MINUTE)), T);
        assert_eq!(ask(&b), [(GROQ, "b")], "all refuse: only the one that is free first");
        b.note(GROQ, "b", Refusal::Key, T);
        assert_eq!(ask(&b), [(GEMINI, "g")], "never with a rejected key");
        b.note(GEMINI, "g", Refusal::Key, T);
        assert!(ask(&b).is_empty());
    }
}
