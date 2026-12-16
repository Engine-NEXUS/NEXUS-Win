//! Local pointer: a small vision model on this machine (Qwen3-VL 2B through Ollama by default) answers "where is X
//! in this picture?" with one point. Feature 250, phase P3. Opt-in (`localPointer`, default off); when on, Ghost's
//! screen fallback asks it before the cloud model, so the picture never leaves the machine and no quota is spent.
//!
//! Ported from saadkamal/opensky (`saadkamal/opensky` at `ad73c90942dae8d9824d305c5bed1b27b76e501a`,
//! `app/local-vision.js`: the point prompt, the Ollama `/api/chat` request with `think:false`, temperature 0 and 80
//! tokens, the refusal of a reply that stopped early, and the strict `[x,y]` 0..1000 parser; MIT, Copyright (c) 2026
//! Saad Kamal and Opensky contributors; see THIRD_PARTY_NOTICES.md). The author measured Qwen3-VL 2B at 7 of 7
//! targets in about 1.15 s.
//!
//! Modified by NEXUS:
//! - Upstream only ever drew a label from a local guess. NEXUS may click on it, but only through Ghost's full gate
//!   (`ghost_vision`: agreement with OCR and accessibility, floor rule, ring, drift, same window).
//! - The model gets the cropped foreground window, not the whole screen, and the server must be on this machine
//!   (`loopback_only`): a remote "local" URL would send the screen off the machine.
//! - Rust, blocking-thread friendly: the call runs on its own short-lived thread and runtime.

use serde_json::json;

pub(crate) const DEFAULT_URL: &str = "http://127.0.0.1:11434";
pub(crate) const DEFAULT_MODEL: &str = "qwen3-vl:2b-instruct";
/// The longest side of the picture sent to the model.
pub(crate) const LONG_SIDE: u32 = 1280;
const TIMEOUT_SECS: u64 = 20;

/// What `settings.json` says about the local pointer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Config {
    pub enabled: bool,
    pub url: String,
    pub model: String,
}

impl Config {
    pub fn from_settings(json: &serde_json::Value) -> Self {
        let text = |k: &str, d: &str| {
            json.get(k).and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty()).unwrap_or(d).to_string()
        };
        Self {
            enabled: json.get("localPointer").and_then(|v| v.as_bool()).unwrap_or(false),
            url: text("localPointerUrl", DEFAULT_URL),
            model: text("localPointerModel", DEFAULT_MODEL),
        }
    }

    pub fn read(app_data_dir: &std::path::Path) -> Self {
        let json = std::fs::read_to_string(app_data_dir.join("settings.json"))
            .ok()
            .and_then(|c| serde_json::from_str(&c).ok())
            .unwrap_or(serde_json::Value::Null);
        Self::from_settings(&json)
    }
}

/// Only a server on this machine: `http://127.0.0.1`, `http://[::1]` or `http://localhost`, any port, no path tricks.
pub(crate) fn loopback_only(url: &str) -> Result<String, String> {
    let rest = url.trim().strip_prefix("http://").ok_or("The local pointer URL must start with http://")?;
    let host_port = rest.split('/').next().unwrap_or("");
    if rest.contains('@') || host_port.is_empty() {
        return Err("The local pointer URL is not a plain host:port.".into());
    }
    let host = if let Some(v6) = host_port.strip_prefix('[') {
        v6.split(']').next().unwrap_or("")
    } else {
        host_port.split(':').next().unwrap_or("")
    };
    if !matches!(host.to_ascii_lowercase().as_str(), "127.0.0.1" | "::1" | "localhost") {
        return Err("The local pointer must run on this computer (127.0.0.1), so the screen never leaves it.".into());
    }
    Ok(format!("http://{host_port}"))
}

/// The upstream prompt, word for word.
pub(crate) fn prompt(label: &str) -> String {
    format!(
        "Point to the center of the {label} in this screenshot. Return only one [x,y] pair, normalized from 0 to 1000 \
         with origin at the top left. No explanation or markdown."
    )
}

/// The `/api/chat` body: no thinking, deterministic, a short answer.
pub(crate) fn request_body(model: &str, label: &str, jpeg_base64: &str) -> serde_json::Value {
    json!({
        "model": model,
        "stream": false,
        "messages": [{ "role": "user", "content": prompt(label), "images": [jpeg_base64] }],
        "think": false,
        "options": { "temperature": 0, "num_predict": 80 },
    })
}

/// The point from an Ollama reply, on the 0..1000 grid. Only an exact `[x,y]` or `[(x,y)]` counts: anything else (an
/// explanation, a box, two points, a reply that stopped early) is a miss, never a guess.
pub(crate) fn parse_reply(reply: &serde_json::Value) -> Result<(u32, u32), String> {
    if reply.get("done").is_some_and(|d| d != &json!(true)) {
        return Err("The local model stopped before finishing its reply.".into());
    }
    if reply.get("done_reason").is_some_and(|r| r != &json!("stop")) {
        return Err("The local model stopped before finishing its reply.".into());
    }
    let content = reply
        .pointer("/message/content")
        .and_then(|c| c.as_str())
        .ok_or("Missing local model response.")?
        .trim();
    let inner = content
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .map(str::trim)
        .ok_or("The local model did not answer with a point.")?;
    let inner = inner.strip_prefix('(').and_then(|s| s.strip_suffix(')')).map(str::trim).unwrap_or(inner);
    let mut parts = inner.split(',').map(str::trim);
    let (Some(x), Some(y), None) = (parts.next(), parts.next(), parts.next()) else {
        return Err("The local model did not answer with one point.".into());
    };
    let num = |s: &str| -> Option<u32> {
        (!s.is_empty() && s.len() <= 4 && s.chars().all(|c| c.is_ascii_digit())).then(|| s.parse().ok()).flatten()
    };
    match (num(x), num(y)) {
        (Some(x), Some(y)) if x <= 1000 && y <= 1000 => Ok((x, y)),
        _ => Err("The local model's point is not on the 0..1000 grid.".into()),
    }
}

/// A 0..1000 grid point to a pixel of a `w`×`h` picture (the pixel centre's nearest cell, clamped inside).
pub(crate) fn to_pixels(grid: (u32, u32), w: u32, h: u32) -> (i32, i32) {
    let axis = |g: u32, n: u32| ((g as u64 * n as u64) / 1000).min(n.saturating_sub(1) as u64) as i32;
    (axis(grid.0, w), axis(grid.1, h))
}

/// Ask the local model where `label` is in a BGRA picture of `w`×`h`. Returns a pixel of that picture. Blocking:
/// runs the request on its own thread and runtime.
pub(crate) fn locate(config: &Config, label: &str, bgra: &[u8], w: u32, h: u32) -> Result<(i32, i32), String> {
    if !config.enabled {
        return Err("The local pointer is off.".into());
    }
    let base = loopback_only(&config.url)?;
    if bgra.len() != (w as usize) * (h as usize) * 4 || w == 0 || h == 0 {
        return Err("No picture to look at.".into());
    }
    let rgba: Vec<u8> = bgra.chunks_exact(4).flat_map(|p| [p[2], p[1], p[0], 255]).collect();
    let img = image::RgbaImage::from_raw(w, h, rgba).ok_or("No picture to look at.")?;
    let b64 = crate::screen_quick::encode_jpeg_base64(&img, LONG_SIDE, 85).ok_or("Could not encode the picture.")?;
    let body = request_body(&config.model, label, &b64);
    let url = format!("{base}/api/chat");
    let reply: Result<serde_json::Value, String> = std::thread::scope(|s| {
        s.spawn(|| {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|e| e.to_string())?;
            rt.block_on(async {
                let client = reqwest::Client::builder()
                    .timeout(std::time::Duration::from_secs(TIMEOUT_SECS))
                    .redirect(reqwest::redirect::Policy::none())
                    .no_proxy()
                    .build()
                    .map_err(|e| e.to_string())?;
                let resp = client.post(&url).json(&body).send().await.map_err(|_| {
                    format!("The local pointer is not answering at {base}. Is Ollama running?")
                })?;
                if !resp.status().is_success() {
                    return Err(format!("Ollama returned {}. Is the model {} pulled?", resp.status(), config.model));
                }
                resp.json::<serde_json::Value>().await.map_err(|_| "Invalid local model response.".to_string())
            })
        })
        .join()
        .unwrap_or_else(|_| Err("The local pointer stopped unexpectedly.".into()))
    });
    let grid = parse_reply(&reply?)?;
    Ok(to_pixels(grid, w, h))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn off_unless_turned_on_and_defaults_to_ollama_qwen() {
        let c = Config::from_settings(&json!({}));
        assert!(!c.enabled);
        assert_eq!((c.url.as_str(), c.model.as_str()), (DEFAULT_URL, DEFAULT_MODEL));
        let c = Config::from_settings(&json!({ "localPointer": true, "localPointerModel": " qwen3-vl:4b " }));
        assert!(c.enabled);
        assert_eq!(c.model, "qwen3-vl:4b");
    }

    #[test]
    fn the_screen_only_goes_to_this_computer() {
        for ok in ["http://127.0.0.1:11434", "http://localhost:11434/", "http://[::1]:11434", "http://LOCALHOST"] {
            assert!(loopback_only(ok).is_ok(), "{ok}");
        }
        assert_eq!(loopback_only("http://127.0.0.1:11434/api/../x").unwrap(), "http://127.0.0.1:11434");
        for bad in [
            "https://127.0.0.1:11434",
            "http://192.168.1.5:11434",
            "http://ollama.example.com",
            "http://127.0.0.1.evil.com:80",
            "http://user@127.0.0.1:11434",
            "http://evil.com@localhost",
            "127.0.0.1:11434",
            "http://",
        ] {
            assert!(loopback_only(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn the_request_matches_upstream() {
        let b = request_body("m", "Save button", "QUJD");
        assert_eq!(b["think"], false);
        assert_eq!(b["stream"], false);
        assert_eq!(b["options"]["temperature"], 0);
        assert_eq!(b["options"]["num_predict"], 80);
        assert_eq!(b["messages"][0]["images"][0], "QUJD");
        assert!(b["messages"][0]["content"].as_str().unwrap().starts_with("Point to the center of the Save button"));
    }

    fn reply(content: &str) -> serde_json::Value {
        json!({ "message": { "content": content }, "done": true, "done_reason": "stop" })
    }

    #[test]
    fn only_one_exact_point_is_an_answer() {
        assert_eq!(parse_reply(&reply("[512, 300]")), Ok((512, 300)));
        assert_eq!(parse_reply(&reply(" [(12,1000)] ")), Ok((12, 1000)));
        for bad in [
            "The button is at [512, 300]",
            "[512, 300, 600, 340]",
            "[512]",
            "[1001, 5]",
            "[-3, 5]",
            "[5.5, 3]",
            "```[1,2]```",
            "",
            "[,]",
            "[00012, 3]",
        ] {
            assert!(parse_reply(&reply(bad)).is_err(), "{bad:?}");
        }
        let cut = json!({ "message": { "content": "[512, 300]" }, "done": true, "done_reason": "length" });
        assert!(parse_reply(&cut).is_err(), "a reply cut at the token limit is not trusted");
        let open = json!({ "message": { "content": "[512, 300]" }, "done": false });
        assert!(parse_reply(&open).is_err());
        assert_eq!(parse_reply(&json!({ "message": { "content": "[1,2]" } })), Ok((1, 2)), "older servers omit done");
    }

    #[test]
    fn grid_points_map_inside_the_picture() {
        assert_eq!(to_pixels((0, 0), 900, 420), (0, 0));
        assert_eq!(to_pixels((500, 500), 900, 420), (450, 210));
        assert_eq!(to_pixels((1000, 1000), 900, 420), (899, 419), "the far edge stays inside");
    }

    #[test]
    fn nothing_is_sent_when_off_or_remote() {
        let px = vec![0u8; 4 * 4 * 4];
        let off = Config { enabled: false, url: DEFAULT_URL.into(), model: DEFAULT_MODEL.into() };
        assert_eq!(locate(&off, "x", &px, 4, 4), Err("The local pointer is off.".into()));
        let remote = Config { enabled: true, url: "http://10.0.0.2:11434".into(), model: DEFAULT_MODEL.into() };
        assert!(locate(&remote, "x", &px, 4, 4).unwrap_err().contains("this computer"));
        let on = Config { enabled: true, url: DEFAULT_URL.into(), model: DEFAULT_MODEL.into() };
        assert_eq!(locate(&on, "x", &px[..8], 4, 4), Err("No picture to look at.".into()));
    }
}
