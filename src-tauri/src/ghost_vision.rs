//! Ghost's look-at-the-screen fallback (feature 250, phase P2). When the accessibility tree has no control with the
//! asked name, Ghost tries, cheapest first:
//!   1. a looser name match over the window's interactive elements (`screen::list_actionables`, with rects);
//!   2. Windows OCR on the window (local, ~100 ms), SkydiveKit's exact whole-label matcher;
//!   3. the cloud vision model (`vision::locate_with_fallback`), only when a key exists and the window may be sent,
//!      and only if its point agrees with what OCR and accessibility saw (`ghost_locate::agree`).
//! A tie or a second match at any step refuses instead of guessing.
//!
//! Every click it makes goes through the same gate: a single-use ticket bound to the captured frame
//! (`ghost_ticket`), the pointer ring shown on the target for 400 ms (point, then click), a fresh capture that must
//! match the frame near the target (parts that were already moving are skipped), the same foreground window, no
//! Send/Delete/Pay control under the point, and Esc twice / a stop able to cancel it until the press. Afterwards a
//! changed screen counts as the click taking effect; an unchanged one is reported as unconfirmed.
//!
//! Windows only. Runs on the caller's blocking thread (Ghost tasks run in `spawn_blocking`); the cloud call runs on
//! a short-lived thread with its own runtime, so it never blocks or re-enters the app's runtime.

use crate::ghost_center::{Outcome, Route};
use std::sync::atomic::AtomicBool;

/// Try the fallback for `label`. `Err` is a spoken refusal or a miss; `Ok` carries the receipt parts.
pub(crate) fn fallback_click(label: &str, cancel: &AtomicBool) -> Result<(Route, Outcome, String), String> {
    imp::fallback_click(label, cancel)
}

/// A stop voids any ticket in flight (`ghost::request_stop`).
pub(crate) fn cancel() {
    imp::cancel()
}

/// Startup: the app handle for the pointer ring, capture exclusion and the vision keys.
pub(crate) fn init(app: tauri::AppHandle<tauri::Wry>) {
    imp::init(app)
}

#[cfg(target_os = "windows")]
mod imp {
    use super::*;
    use crate::ghost_locate::{self as locate, Agreement, Pick, Rect};
    use crate::ghost_ticket::{Controller, TicketError};
    use std::sync::atomic::Ordering;
    use std::sync::{Arc, OnceLock};
    use std::time::{Duration, Instant};
    use tauri::Manager;

    /// How long the ring shows on the target before the press.
    const POINT_MS: u64 = 400;
    /// Gap between the two captures that find parts of the screen already moving.
    const BUSY_PROBE_MS: u64 = 150;
    /// How long to watch for the screen reacting after the press.
    const REACT_MS: u64 = 800;
    const TILE: u32 = 32;

    static APP: OnceLock<tauri::AppHandle<tauri::Wry>> = OnceLock::new();

    pub(crate) struct Frame {
        region: crate::screen_context::Region,
        bgra: Vec<u8>,
    }

    static TICKETS: once_cell::sync::Lazy<Controller<(i32, i32), Frame>> =
        once_cell::sync::Lazy::new(Controller::default);

    pub(super) fn init(app: tauri::AppHandle<tauri::Wry>) {
        let _ = APP.set(app);
    }

    pub(super) fn cancel() {
        TICKETS.cancel();
    }

    fn stopped(cancel: &AtomicBool) -> bool {
        cancel.load(Ordering::Relaxed) || crate::ghost::stop_requested() || crate::ghost_guard::stop_requested()
    }

    /// What the fallback needs from the running app: capture with NEXUS's own windows excluded, the cloud vision
    /// call (keys come from the app), and the pointer ring. A live test runs the same fallback with `BareHost`, which
    /// links none of the app (a test binary lacks the app's Windows manifest, so some app imports cannot load).
    pub(super) trait Host {
        fn capture(&self, region: crate::screen_context::Region) -> Option<Frame>;
        fn vision_point(&self, label: &str) -> Result<(i32, i32), String>;
        /// The local pointer's point (screen pixels) in `frame`, or why there is none (off, not running, no point).
        fn local_point(&self, label: &str, frame: &Frame) -> Result<(i32, i32), String>;
        fn point_at(&self, p: (i32, i32), label: &str, ms: u64);
        fn point_off(&self);
    }

    struct AppHost;

    impl Host for AppHost {
        fn capture(&self, region: crate::screen_context::Region) -> Option<Frame> {
            capture_excluding_nexus(region)
        }
        fn vision_point(&self, label: &str) -> Result<(i32, i32), String> {
            vision_point(label)
        }
        fn local_point(&self, label: &str, frame: &Frame) -> Result<(i32, i32), String> {
            let app = APP.get().ok_or("The local pointer is not ready yet.")?;
            let dir = app.path().app_data_dir().map_err(|e| e.to_string())?;
            local_point_with(&crate::local_pointer::Config::read(&dir), label, frame)
        }
        fn point_at(&self, p: (i32, i32), label: &str, ms: u64) {
            if let Some(app) = APP.get() {
                crate::ghost::point_at_target(app, p.0, p.1, label, ms);
            }
        }
        fn point_off(&self) {
            if let Some(app) = APP.get() {
                crate::ghost::point_off(app);
            }
        }
    }

    /// Plain capture, no cloud, no ring: for the live click test.
    #[cfg(test)]
    pub(super) struct BareHost;

    #[cfg(test)]
    impl Host for BareHost {
        fn capture(&self, region: crate::screen_context::Region) -> Option<Frame> {
            let bgra = crate::sidebar_backdrop::capture_region_bgra_public(region.x, region.y, region.w, region.h)?;
            Some(Frame { region, bgra })
        }
        fn vision_point(&self, _: &str) -> Result<(i32, i32), String> {
            Err("No cloud vision model in the live test.".into())
        }
        /// On when `NEXUS_LOCAL_POINTER_MODEL` names a pulled Ollama model.
        fn local_point(&self, label: &str, frame: &Frame) -> Result<(i32, i32), String> {
            let model = std::env::var("NEXUS_LOCAL_POINTER_MODEL").map_err(|_| "The local pointer is off.".to_string())?;
            let config = crate::local_pointer::Config {
                enabled: true,
                url: crate::local_pointer::DEFAULT_URL.into(),
                model,
            };
            local_point_with(&config, label, frame)
        }
        fn point_at(&self, _: (i32, i32), _: &str, _: u64) {}
        fn point_off(&self) {}
    }

    fn local_point_with(config: &crate::local_pointer::Config, label: &str, frame: &Frame) -> Result<(i32, i32), String> {
        let r = frame.region;
        let (x, y) = crate::local_pointer::locate(config, label, &frame.bgra, r.w as u32, r.h as u32)?;
        Ok((r.x + x, r.y + y))
    }

    /// Capture `region` with NEXUS's own windows (orb, ring) kept out of the picture where Windows honours it.
    fn capture_excluding_nexus(region: crate::screen_context::Region) -> Option<Frame> {
        let app = APP.get();
        if let Some(app) = app {
            crate::stage::set_capture_excluded(app, true);
            std::thread::sleep(Duration::from_millis(20));
        }
        let bgra = crate::sidebar_backdrop::capture_region_bgra_public(region.x, region.y, region.w, region.h);
        if let Some(app) = app {
            crate::stage::set_capture_excluded(app, false);
        }
        Some(Frame { region, bgra: bgra? })
    }

    fn sleep_unless_stopped(ms: u64, cancel: &AtomicBool) -> bool {
        let until = Instant::now() + Duration::from_millis(ms);
        while Instant::now() < until {
            if stopped(cancel) {
                return false;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        !stopped(cancel)
    }

    fn rect_of(el: &crate::screen::UiElement) -> Rect {
        Rect { x: el.x, y: el.y, w: el.w, h: el.h }
    }

    /// The cloud vision point for `label`, or why there is none. Runs on its own thread and runtime with a fresh
    /// HTTP client (a pooled client is tied to the runtime that opened its connections).
    fn vision_point(label: &str) -> Result<(i32, i32), String> {
        let app = APP.get().ok_or("Vision is not ready yet.")?;
        let groq = crate::commands::read_groq_api_key(app);
        let gemini = crate::commands::read_api_key(app, "gemini");
        let dir = app.path().app_data_dir().map_err(|e| e.to_string())?;
        let order = crate::vision::read_vision_provider(&dir);
        if !crate::vision::has_usable_vision_key(&order, &groq, &gemini) {
            return Err("No vision key is set, so I only looked for its text.".into());
        }
        let label = label.to_string();
        let located = std::thread::scope(|s| {
            s.spawn(move || {
                let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().ok()?;
                let client = reqwest::Client::builder().timeout(Duration::from_secs(6)).build().ok()?;
                rt.block_on(crate::vision::locate_with_fallback(&label, &groq, &gemini, &order, &dir, &client))
            })
            .join()
            .ok()
            .flatten()
        });
        located
            .map(|t| crate::live::commands::mouse::element_center(&t.el))
            .ok_or_else(|| "The vision model could not find it either.".into())
    }

    /// Is a small, named, clickable control under `p` whose name has nothing to do with `label`?
    fn other_control_at(p: (i32, i32), label: &str, elements: &[crate::screen::UiElement]) -> bool {
        elements.iter().any(|e| {
            let r = rect_of(e);
            r.near(p, 0)
                && r.w * r.h <= 240 * 80
                && !e.name.trim().is_empty()
                && crate::live::commands::mouse::score_name(&e.name, label).is_none()
        })
    }

    pub(super) fn fallback_click(label: &str, cancel: &AtomicBool) -> Result<(Route, Outcome, String), String> {
        run(&AppHost, label, cancel)
    }

    pub(super) fn run(host: &dyn Host, label: &str, cancel: &AtomicBool) -> Result<(Route, Outcome, String), String> {
        let started = Instant::now();
        let wanted = locate::label(label)?;
        if crate::ghost_center::is_risky_target(label) {
            return Err("That looks like a button that sends, deletes or pays, so I won't press it.".into());
        }
        let (mw, mh) = crate::screen::primary_monitor_size().unwrap_or((1920, 1080));
        let ctx = crate::screen_context::collect_target_blocking(mw, mh);
        if ctx.sensitive {
            return Err("This window is sensitive, so I won't look at it.".into());
        }
        if !ctx.region_verified || ctx.app.trim().is_empty() {
            return Err("I couldn't identify the foreground window.".into());
        }
        let identity = crate::desktop_native::foreground().ok_or("I couldn't identify the foreground window.")?;
        let region = ctx.region;

        // Two captures a moment apart: what was already moving is skipped by the drift check.
        let id = TICKETS.start();
        let first = host.capture(region).ok_or("I couldn't capture the window.")?;
        if !sleep_unless_stopped(BUSY_PROBE_MS, cancel) {
            return Ok((Route::CursorCenter, Outcome::Stopped, "The task was stopped.".into()));
        }
        let frame = host.capture(region).ok_or("I couldn't capture the window.")?;
        let (w, h) = (region.w as u32, region.h as u32);
        let busy = locate::busy_regions(&first.bgra, &frame.bgra, w, h, TILE);
        TICKETS.preview(id, Arc::new(frame)).map_err(|e| e.to_string())?;
        let frame = TICKETS.plan(id).map_err(|e| e.to_string())?;
        let lookup_ms = crate::ghost_timing::ms_since(started);

        // 1. A looser accessibility match, over elements that have rects.
        let elements = crate::screen::list_actionables();
        let scored: Vec<(u8, Rect)> = elements
            .iter()
            .filter(|e| !crate::ghost_center::is_risky_target(&e.name))
            .filter_map(|e| crate::live::commands::mouse::score_name(&e.name, label).map(|s| (s, rect_of(e))))
            .collect();
        let (point, how, corroborated) = match locate::pick_best(&scored, 2) {
            Pick::One(r) => (r.center(), "by its accessible name", true),
            Pick::Many(n) => return Err(format!("I see {n} controls that could be {label}; name it more exactly.")),
            Pick::Nothing => {
                // 2. Text on screen.
                let words = crate::ocr::recognize_bgra(&frame.bgra, w, h).unwrap_or_default();
                let hits = locate::ocr_matches(&words, &wanted, w, h);
                match hits.as_slice() {
                    [one] => (one.offset(region.x, region.y).center(), "by its text on screen", true),
                    [_, _, ..] => {
                        return Err(format!("I see \"{label}\" in {} places; name it more exactly.", hits.len()))
                    }
                    [] => {
                        // 3. A vision model, checked against what the other two saw: the local one first (opt-in,
                        // the picture stays on this computer), then the cloud.
                        if stopped(cancel) {
                            return Ok((Route::CursorCenter, Outcome::Stopped, "The task was stopped.".into()));
                        }
                        let ocr_boxes: Vec<Rect> =
                            locate::mentions(&words, &wanted, w, h).iter().map(|r| r.offset(region.x, region.y)).collect();
                        let weak: Vec<Rect> = scored.iter().map(|(_, r)| *r).collect();
                        let judge = |p: (i32, i32)| locate::agree(p, &ocr_boxes, &weak, other_control_at(p, label, &elements));
                        let local = host.local_point(label, &frame).map(|p| (p, judge(p)));
                        let local_miss = match &local {
                            Ok((_, Agreement::Disagrees(what))) => format!("the {what} disagreed with the local model"),
                            Ok(_) => String::new(),
                            Err(e) => e.clone(),
                        };
                        match local {
                            Ok((p, Agreement::Corroborated(_))) => {
                                (p, "with the local vision model, checked against the screen", true)
                            }
                            Ok((p, Agreement::Uncorroborated)) => (p, "where the local vision model says it is", false),
                            _ => {
                                tracing::info!("ghost fallback: local pointer not used ({local_miss})");
                                if stopped(cancel) {
                                    return Ok((Route::CursorCenter, Outcome::Stopped, "The task was stopped.".into()));
                                }
                                if let Some(reason) = crate::screen_context::capture_block_reason(&ctx) {
                                    return Err(reason.into());
                                }
                                let p = host.vision_point(label)?;
                                match judge(p) {
                                    Agreement::Disagrees(what) => {
                                        return Err(format!(
                                            "The vision model pointed somewhere the {what} doesn't agree with, so I didn't click."
                                        ))
                                    }
                                    Agreement::Corroborated(_) => {
                                        (p, "with the vision model, checked against the screen", true)
                                    }
                                    Agreement::Uncorroborated => (p, "where the vision model says it is", false),
                                }
                            }
                        }
                    }
                }
            }
        };
        let located_ms = crate::ghost_timing::ms_since(started);

        let inside = |p: &(i32, i32), f: &Frame| {
            let r = f.region;
            if p.0 >= r.x && p.0 < r.x + r.w && p.1 >= r.y && p.1 < r.y + r.h {
                Ok(())
            } else {
                Err("the point is outside the window".to_string())
            }
        };
        TICKETS.propose(id, Ok(point), inside, |_| false).map_err(|e| e.to_string())?;
        TICKETS.approve(id).map_err(|e| e.to_string())?;

        // Floor rule: whatever was asked for, never press a Send/Delete/Pay control.
        let risky_here = || crate::desktop_native::names_at(point.0, point.1).into_iter().find(|n| crate::ghost_center::is_risky_target(n));
        if let Some(name) = risky_here() {
            TICKETS.cancel();
            return Err(format!("The control there is \"{name}\", which sends, deletes or pays, so I didn't press it."));
        }

        // Point, then click.
        host.point_at(point, label, POINT_MS + 600);
        let pointed = sleep_unless_stopped(POINT_MS, cancel);
        host.point_off();
        if !pointed {
            TICKETS.cancel();
            return Ok((Route::CursorCenter, Outcome::Stopped, "The task was stopped.".into()));
        }
        std::thread::sleep(Duration::from_millis(40)); // let the ring leave the screen before looking again
        let now = host.capture(region).ok_or("I couldn't capture the window again.")?;
        let target = ((point.0 - region.x) as u32, (point.1 - region.y) as u32);
        if !crate::ghost_ticket::unchanged(&frame.bgra, &now.bgra, w, h, Some(target), &busy) {
            TICKETS.cancel();
            return Err("The screen changed while I was pointing, so I didn't click.".into());
        }
        let same_window = || crate::desktop_native::foreground().is_some_and(|f| f == identity);
        if !same_window() {
            TICKETS.cancel();
            return Err("The window changed, so I didn't click.".into());
        }

        let dispatch_at = Instant::now();
        let pressed = TICKETS.commit(id, |_| {
            crate::live::commands::mouse::click_at_checked(point.0, point.1, || stopped(cancel), || {
                if !same_window() {
                    return Err("The window changed, so I didn't click.".into());
                }
                if let Some(name) = risky_here() {
                    return Err(format!("The control there is \"{name}\", so I didn't press it."));
                }
                Ok(())
            })
        });
        let dispatch_ms = crate::ghost_timing::ms_since(dispatch_at);
        if let Err(e) = pressed {
            if stopped(cancel) {
                return Ok((Route::CursorCenter, Outcome::Stopped, "The task was stopped.".into()));
            }
            return Err(match e {
                TicketError::Send(why) => why,
                other => other.to_string(),
            });
        }

        // Did the screen react?
        let mut reacted = false;
        let until = Instant::now() + Duration::from_millis(REACT_MS);
        while Instant::now() < until && !reacted {
            std::thread::sleep(Duration::from_millis(100));
            if let Some(after) = host.capture(region) {
                reacted = !crate::ghost_ticket::unchanged(&now.bgra, &after.bgra, w, h, None, &busy);
            }
        }
        crate::ghost_timing::log(
            "ghost_fallback_click",
            serde_json::json!({
                "how": how,
                "corroborated": corroborated,
                "reacted": reacted,
                "busy_tiles": busy.len(),
                "lookup_ms": lookup_ms,
                "locate_ms": located_ms,
                "dispatch_ms": dispatch_ms,
                "total_ms": crate::ghost_timing::ms_since(started),
            }),
        );
        let detail = format!("Clicked {label} {how}");
        Ok((Route::CursorCenter, if reacted && corroborated { Outcome::Verified } else { Outcome::Unconfirmed }, detail))
    }
}

/// LIVE probe, read-only (no click, nothing sent): which local signal finds a label in the window in front?
/// Bring a window forward, then, from src-tauri, within 5 s:
///   $env:NEXUS_PROBE_LABEL="File"; cargo test --lib ghost_vision::live_probe -- --ignored --nocapture
#[cfg(all(test, target_os = "windows"))]
mod live_probe {
    #[test]
    #[ignore]
    fn locate_label_in_the_foreground_window() {
        use crate::ghost_locate as locate;
        let label = std::env::var("NEXUS_PROBE_LABEL").unwrap_or_else(|_| "File".into());
        std::thread::sleep(std::time::Duration::from_secs(5));
        let (mw, mh) = crate::screen::primary_monitor_size().unwrap_or((1920, 1080));
        let ctx = crate::screen_context::collect_target_blocking(mw, mh);
        println!("window: {} | {} | region {:?} verified={} sensitive={}", ctx.app, ctx.window_title, ctx.region, ctx.region_verified, ctx.sensitive);
        let r = ctx.region;
        let t = std::time::Instant::now();
        let elements = crate::screen::list_actionables();
        let scored: Vec<(u8, locate::Rect)> = elements
            .iter()
            .filter_map(|e| crate::live::commands::mouse::score_name(&e.name, &label).map(|s| (s, locate::Rect { x: e.x, y: e.y, w: e.w, h: e.h })))
            .collect();
        println!("accessibility: {} elements, pick {:?} in {:.0} ms", elements.len(), locate::pick_best(&scored, 2), t.elapsed().as_secs_f64() * 1000.0);
        let t = std::time::Instant::now();
        let bgra = crate::sidebar_backdrop::capture_region_bgra_public(r.x, r.y, r.w, r.h).expect("capture");
        let words = crate::ocr::recognize_bgra(&bgra, r.w as u32, r.h as u32).unwrap_or_default();
        let wanted = locate::label(&label).unwrap();
        let hits: Vec<_> = locate::ocr_matches(&words, &wanted, r.w as u32, r.h as u32).iter().map(|b| b.offset(r.x, r.y)).collect();
        println!("ocr: {} lines, exact matches {:?} in {:.0} ms", words.len(), hits, t.elapsed().as_secs_f64() * 1000.0);
        for line in words.iter().filter(|l| l.iter().any(|w| w.text.to_lowercase().contains(&wanted))) {
            println!("  line containing it: {:?}", line.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" "));
        }
    }

    /// OFFLINE: the OCR step on an image file, no screen involved. Render the fixture with
    ///   msedge --headless=new --window-size=960,480 --screenshot=C:\path\canvas.png file:///.../canvas-fixture.html
    ///   $env:NEXUS_OCR_IMAGE="C:\path\canvas.png"; $env:NEXUS_PROBE_LABELS="Play,Shuffle,Leaderboard,Next,Delete"
    ///   cargo test --lib ghost_vision::live_probe::ocr_on_image -- --ignored --nocapture
    #[test]
    #[ignore]
    fn ocr_on_image() {
        use crate::ghost_locate as locate;
        let path = std::env::var("NEXUS_OCR_IMAGE").expect("NEXUS_OCR_IMAGE");
        let labels = std::env::var("NEXUS_PROBE_LABELS").expect("NEXUS_PROBE_LABELS");
        let img = image::open(&path).expect("image").to_rgba8();
        let (w, h) = img.dimensions();
        let bgra: Vec<u8> = img.pixels().flat_map(|p| [p[2], p[1], p[0], 255]).collect();
        for pass in 0..3 {
            let t = std::time::Instant::now();
            let words = crate::ocr::recognize_bgra(&bgra, w, h).expect("ocr");
            println!("pass {pass}: {} lines in {:.0} ms", words.len(), t.elapsed().as_secs_f64() * 1000.0);
            if pass == 0 {
                for label in labels.split(',').map(str::trim) {
                    let hits = locate::ocr_matches(&words, &locate::label(label).unwrap(), w, h);
                    let centers: Vec<_> = hits.iter().map(|r| r.center()).collect();
                    println!("  {label}: {} match(es) at {centers:?}; risky={}", hits.len(), crate::ghost_center::is_risky_target(label));
                }
            }
        }
    }

    /// OFFLINE, needs Ollama: how well does the local pointer find each button of the canvas fixture image (rendered
    /// as in `ocr_on_image`)? A hit is a point inside the button. Buttons of the 960x480 render: x 64 + 230 k, width 200,
    /// rows y 84 and 204, height 70.
    ///   $env:NEXUS_OCR_IMAGE="C:\path\canvas.png"; $env:NEXUS_LOCAL_POINTER_MODEL="qwen3-vl:2b-instruct"
    ///   cargo test --lib ghost_vision::live_probe::local_pointer_on_image -- --ignored --nocapture
    #[test]
    #[ignore]
    fn local_pointer_on_image() {
        let path = std::env::var("NEXUS_OCR_IMAGE").expect("NEXUS_OCR_IMAGE");
        let model = std::env::var("NEXUS_LOCAL_POINTER_MODEL").expect("NEXUS_LOCAL_POINTER_MODEL");
        let img = image::open(&path).expect("image").to_rgba8();
        let (w, h) = img.dimensions();
        let bgra: Vec<u8> = img.pixels().flat_map(|p| [p[2], p[1], p[0], 255]).collect();
        let config = crate::local_pointer::Config { enabled: true, url: crate::local_pointer::DEFAULT_URL.into(), model };
        let targets = [("Play", 0, 0), ("Shuffle", 1, 0), ("Leaderboard", 2, 0), ("Delete", 2, 1)];
        let (mut hits, mut total_ms) = (0, 0.0);
        for (label, col, row) in targets {
            let (bx, by) = (64 + 230 * col, 84 + 120 * row);
            let t = std::time::Instant::now();
            let got = crate::local_pointer::locate(&config, &format!("{label} button"), &bgra, w, h);
            let ms = t.elapsed().as_secs_f64() * 1000.0;
            total_ms += ms;
            let hit = got.as_ref().is_ok_and(|(x, y)| *x >= bx && *x <= bx + 200 && *y >= by && *y <= by + 70);
            hits += hit as u32;
            println!("{label}: {got:?} in {ms:.0} ms -> {}", if hit { "HIT" } else { "MISS" });
        }
        println!("{hits}/{} hits, {:.0} ms average", targets.len(), total_ms / targets.len() as f64);
    }

    /// LIVE, CLICKS: runs the real fallback (look, ticket, floor rule, drift, window check, press, reaction) for
    /// each label in `NEXUS_PROBE_LABELS` (comma-separated) on the window in front, which must be one of the
    /// fixtures (`docs/testing/desktop-control/canvas-fixture.html`): any other window is skipped, never clicked.
    /// It runs with `BareHost`: no ring, no capture exclusion, no cloud model (accessibility and OCR only). Bring the fixture
    /// forward, then within 5 s:
    ///   $env:NEXUS_PROBE_LABELS="Play,Next,Delete"
    ///   cargo test --lib ghost_vision::live_probe::click -- --ignored --nocapture
    /// (Bringing the window forward from here would link `desktop_native::focus_executable`, whose Windows import
    /// a test binary without the app's manifest cannot load.)
    #[test]
    #[ignore]
    fn click_labels_on_a_fixture() {
        use std::sync::atomic::AtomicBool;
        let labels = std::env::var("NEXUS_PROBE_LABELS").expect("NEXUS_PROBE_LABELS");
        let cancel = AtomicBool::new(false);
        // The app runs per-monitor DPI aware (Tauri sets it at startup): physical pixels everywhere. A test binary
        // is not, and on a scaled display its capture, cursor and SendInput coordinates are virtualized and round
        // differently, so the exact-arrival check refuses. Run the way the app runs.
        unsafe {
            use windows::Win32::UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
            let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        }
        std::thread::sleep(std::time::Duration::from_secs(5));
        let (mw, mh) = crate::screen::primary_monitor_size().unwrap_or((1920, 1080));
        println!("primary monitor {mw}x{mh}, cursor {:?}", crate::live::commands::mouse::current_pos());
        for label in labels.split(',').map(str::trim).filter(|l| !l.is_empty()) {
            let title = crate::screen_context::collect_target_blocking(mw, mh).window_title;
            if !title.contains("NEXUS canvas fixture") && !title.contains("NEXUS desktop-control fixture") {
                println!("[{label}] skipped: the window in front is '{title}', not a fixture");
                continue;
            }
            let t = std::time::Instant::now();
            let result = super::imp::run(&super::imp::BareHost, label, &cancel);
            println!("[{label}] {:.0} ms -> {result:?}", t.elapsed().as_secs_f64() * 1000.0);
            std::thread::sleep(std::time::Duration::from_millis(600));
        }
    }
}

/// The fallback needs a real screen, so its safety order is pinned by reading the source, as
/// `orchestrator::vision_click_gate_tests` does for the one-shot vision click.
#[cfg(test)]
mod gate_order_tests {
    fn body() -> String {
        let src = include_str!("ghost_vision.rs");
        let start = src.find("pub(super) fn run(host: &dyn Host, label: &str, cancel: &AtomicBool)").unwrap();
        src[start..].split("#[cfg(not(target_os = \"windows\"))]").next().unwrap().to_string()
    }

    #[test]
    fn cheapest_signal_first_and_the_cloud_only_after_the_window_is_vetted() {
        let f = body();
        let at = |n: &str| f.find(n).unwrap_or_else(|| panic!("missing `{n}`"));
        assert!(at("ctx.sensitive") < at("capture(region)"), "a sensitive window is never captured");
        assert!(at("list_actionables()") < at("recognize_bgra("), "accessibility before OCR");
        assert!(at("recognize_bgra(") < at("vision_point(label)"), "OCR before the cloud");
        assert!(at("capture_block_reason(&ctx)") < at("vision_point(label)"), "vet before anything is sent");
        assert!(at("host.local_point(") < at("host.vision_point(label)"), "the local model before the cloud");
        assert!(at("let judge") < at("host.local_point("), "both models are judged by the same cross-check");
        assert!(at("host.vision_point(label)") < at("match judge(p)"), "a cloud point is always cross-checked");
    }

    #[test]
    fn point_then_check_then_press() {
        let f = body();
        let at = |n: &str| f.find(n).unwrap_or_else(|| panic!("missing `{n}`"));
        let floor = at("let risky_here");
        let ring = at("host.point_at(");
        let drift = at("crate::ghost_ticket::unchanged(&frame.bgra, &now.bgra");
        let window = at("if !same_window()");
        let press = at("TICKETS.commit(");
        assert!(floor < ring && ring < drift && drift < window && window < press);
        assert!(f[press..].contains("risky_here()"), "the floor rule runs again at the press");
        assert!(f[press..].contains("stopped(cancel)"), "a stop can still cancel the press");
    }
}

#[cfg(not(target_os = "windows"))]
mod imp {
    use super::*;
    pub(super) fn fallback_click(_: &str, _: &AtomicBool) -> Result<(Route, Outcome, String), String> {
        Err("Looking at the screen for a control requires Windows.".into())
    }
    pub(super) fn cancel() {}
    pub(super) fn init(_: tauri::AppHandle<tauri::Wry>) {}
}
