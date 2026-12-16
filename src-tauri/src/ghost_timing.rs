//! Timing log for on-screen actions: one JSON object per line in `<app data>/ghost-timing.jsonl`.
//!
//! The record shape follows freefall's per-action clocks (`walidboulanouar/freefall` at
//! `30085234f8fe4fee8a42e2bc31a25843f294ed7a`, `src/freefall/clock.py`, MIT; see THIRD_PARTY_NOTICES.md): every
//! event carries a type, a wall-clock timestamp and millisecond fields named after the stage they time, so runs can
//! be compared and replayed. Only the clocks NEXUS has today are filled (lookup, locate, dispatch, total, and the
//! stop latency of Esc twice); the model-streaming clocks arrive with phase P4.
//!
//! Best effort: a write that fails is dropped silently (timing must never break an action). The file is capped at
//! `MAX_BYTES` by starting it over.

use std::io::Write;
use std::path::PathBuf;

const FILE: &str = "ghost-timing.jsonl";
const MAX_BYTES: u64 = 2 * 1024 * 1024;

static DIR: parking_lot::Mutex<Option<PathBuf>> = parking_lot::Mutex::new(None);

/// Where the log lives. Called once at startup.
pub(crate) fn init(app_data_dir: PathBuf) {
    *DIR.lock() = Some(app_data_dir);
}

/// One event line: `{"type": kind, "at": <unix ms>, ...fields}`.
pub(crate) fn line(kind: &str, fields: serde_json::Value) -> String {
    let mut obj = serde_json::Map::new();
    obj.insert("type".into(), kind.into());
    obj.insert("at".into(), chrono::Utc::now().timestamp_millis().into());
    if let serde_json::Value::Object(extra) = fields {
        for (k, v) in extra {
            obj.entry(k).or_insert(v);
        }
    }
    serde_json::Value::Object(obj).to_string()
}

/// Append one event. Never fails the caller.
pub(crate) fn log(kind: &str, fields: serde_json::Value) {
    let Some(dir) = DIR.lock().clone() else { return };
    let path = dir.join(FILE);
    let text = line(kind, fields);
    tracing::info!("[LAT] {text}");
    let truncate = std::fs::metadata(&path).map(|m| m.len() > MAX_BYTES).unwrap_or(false);
    let file = std::fs::OpenOptions::new().create(true).append(!truncate).write(true).truncate(truncate).open(&path);
    if let Ok(mut f) = file {
        let _ = writeln!(f, "{text}");
    }
}

/// Milliseconds since `t`, rounded to 0.1 ms.
pub(crate) fn ms_since(t: std::time::Instant) -> f64 {
    (t.elapsed().as_secs_f64() * 10_000.0).round() / 10.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_is_one_json_object_with_type_and_time_first_class() {
        let l = line("esc_kill", serde_json::json!({ "stop_ms": 3.5, "type": "spoofed" }));
        assert!(!l.contains('\n'));
        let v: serde_json::Value = serde_json::from_str(&l).unwrap();
        assert_eq!(v["type"], "esc_kill", "a field cannot overwrite the event type");
        assert_eq!(v["stop_ms"], 3.5);
        assert!(v["at"].as_i64().unwrap() > 1_700_000_000_000);
    }

    #[test]
    fn logging_writes_a_line_and_caps_the_file() {
        let dir = std::env::temp_dir().join(format!("nexus-ghost-timing-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(FILE);
        std::fs::write(&path, vec![b'x'; (MAX_BYTES + 1) as usize]).unwrap();
        init(dir.clone());
        log("click", serde_json::json!({ "total_ms": 1.0 }));
        let text = std::fs::read_to_string(&path).unwrap();
        assert_eq!(text.lines().count(), 1, "an oversized file starts over");
        let v: serde_json::Value = serde_json::from_str(text.trim()).unwrap();
        assert_eq!(v["type"], "click");
        *DIR.lock() = None;
        let _ = std::fs::remove_dir_all(dir);
    }
}
