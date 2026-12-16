//! Has the screen changed, and has it settled? A cheap, model-free detector over a 64x40 grayscale signature
//! (feature 250, phase P6).
//!
//! Ported from OpenSkydive (`wr-web/openskydive` at `2ca2fcf0a694040e3a7e6f6a53d9f59a2ae679d8`,
//! `openskydive/streaming.py` `ScreenDiffDetector`, Apache-2.0; see THIRD_PARTY_NOTICES.md). Same signature size,
//! 16x10 tile grid, thresholds (pixel 14, tile mean 10, change 0.25 %, keyframe 6 % or 2 s), connected change
//! regions, and states initial -> changing -> settling -> ready (2 stable frames). Changes by NEXUS: works on BGRA or
//! RGBA buffers, a window that changed size starts over instead of comparing different pictures, and two helpers
//! use it: `wait_until_ready` (the Ghost planner waits for an app to settle before its next step, so "type" never
//! lands in the window that was there before "open") and `FrameGate` (Gemini Live's look-at-screen tool does not
//! upload a screen that has not changed since its last look).

use std::time::{Duration, Instant};

pub(crate) const SIG_W: usize = 64;
pub(crate) const SIG_H: usize = 40;
const GRID_X: usize = 16;
const GRID_Y: usize = 10;
const PIXEL_THRESHOLD: u8 = 14;
const TILE_THRESHOLD: f32 = 10.0;
const CHANGE_THRESHOLD: f32 = 0.0025;
const KEYFRAME_FRACTION: f32 = 0.06;
const KEYFRAME_INTERVAL: Duration = Duration::from_secs(2);
const STABLE_FRAMES_REQUIRED: u32 = 2;
const MAX_REGIONS: usize = 8;

/// The 64x40 grayscale signature of a `w`x`h` 4-byte-per-pixel picture (area average). `rgba` picks the byte order.
pub(crate) fn signature(px: &[u8], w: u32, h: u32, rgba: bool) -> Option<Vec<u8>> {
    let (w, h) = (w as usize, h as usize);
    if w == 0 || h == 0 || px.len() != w * h * 4 {
        return None;
    }
    let mut out = Vec::with_capacity(SIG_W * SIG_H);
    for sy in 0..SIG_H {
        let (y0, y1) = (sy * h / SIG_H, ((sy + 1) * h / SIG_H).max(sy * h / SIG_H + 1).min(h));
        for sx in 0..SIG_W {
            let (x0, x1) = (sx * w / SIG_W, ((sx + 1) * w / SIG_W).max(sx * w / SIG_W + 1).min(w));
            let (mut sum, mut n) = (0u64, 0u64);
            // sample at most a 4x4 lattice per cell: cheap even on a 4K frame
            let ystep = ((y1 - y0) / 4).max(1);
            let xstep = ((x1 - x0) / 4).max(1);
            for y in (y0..y1).step_by(ystep) {
                for x in (x0..x1).step_by(xstep) {
                    let i = (y * w + x) * 4;
                    let (r, g, b) = if rgba { (px[i], px[i + 1], px[i + 2]) } else { (px[i + 2], px[i + 1], px[i]) };
                    sum += (r as u64 * 299 + g as u64 * 587 + b as u64 * 114) / 1000;
                    n += 1;
                }
            }
            out.push((sum / n.max(1)) as u8);
        }
    }
    Some(out)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum UiState {
    Initial,
    Changing,
    Settling,
    Ready,
}

/// A connected block of changed tiles, in the picture's pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ChangeRegion {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
    pub tiles: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Analysis {
    pub changed: bool,
    pub keyframe: bool,
    pub changed_fraction: f32,
    pub regions: Vec<ChangeRegion>,
    pub stable_frames: u32,
    pub state: UiState,
}

#[derive(Debug, Default)]
pub(crate) struct Detector {
    prev: Option<Vec<u8>>,
    size: (u32, u32),
    stable: u32,
    last_keyframe: Option<Instant>,
}

impl Detector {
    pub fn analyze(&mut self, px: &[u8], w: u32, h: u32, rgba: bool, now: Instant) -> Option<Analysis> {
        let sig = signature(px, w, h, rgba)?;
        if self.size != (w, h) {
            self.prev = None; // a different window or a resized one: start over
            self.size = (w, h);
        }
        Some(self.analyze_signature(sig, w, h, now))
    }

    pub fn analyze_signature(&mut self, sig: Vec<u8>, w: u32, h: u32, now: Instant) -> Analysis {
        let first = self.prev.is_none();
        let mut tile_changed = [[false; GRID_X]; GRID_Y];
        let (mut changed_pixels, mut changed_fraction) = (0usize, 0.0f32);
        if let Some(prev) = &self.prev {
            let diffs: Vec<u8> = sig.iter().zip(prev).map(|(a, b)| a.abs_diff(*b)).collect();
            changed_pixels = diffs.iter().filter(|d| **d >= PIXEL_THRESHOLD).count();
            changed_fraction = changed_pixels as f32 / (SIG_W * SIG_H) as f32;
            for (gy, row) in tile_changed.iter_mut().enumerate() {
                let y0 = gy * SIG_H / GRID_Y;
                let y1 = ((gy + 1) * SIG_H / GRID_Y).max(y0 + 1);
                for (gx, cell) in row.iter_mut().enumerate() {
                    let x0 = gx * SIG_W / GRID_X;
                    let x1 = ((gx + 1) * SIG_W / GRID_X).max(x0 + 1);
                    let (mut total, mut count) = (0u32, 0u32);
                    for y in y0..y1 {
                        for x in x0..x1 {
                            total += diffs[y * SIG_W + x] as u32;
                            count += 1;
                        }
                    }
                    *cell = count > 0 && total as f32 / count as f32 >= TILE_THRESHOLD;
                }
            }
        }
        let regions = if first { Vec::new() } else { regions(&tile_changed, w, h) };
        let changed = !first && (changed_fraction >= CHANGE_THRESHOLD || !regions.is_empty());
        if first || changed {
            self.stable = 0;
        } else {
            self.stable += 1;
        }
        let interval_due = self.last_keyframe.is_none_or(|t| now.duration_since(t) >= KEYFRAME_INTERVAL);
        let keyframe = first || changed_fraction >= KEYFRAME_FRACTION || interval_due;
        if keyframe {
            self.last_keyframe = Some(now);
        }
        let state = if first {
            UiState::Initial
        } else if changed {
            UiState::Changing
        } else if self.stable >= STABLE_FRAMES_REQUIRED {
            UiState::Ready
        } else {
            UiState::Settling
        };
        let _ = changed_pixels;
        self.prev = Some(sig);
        Analysis { changed, keyframe, changed_fraction, regions, stable_frames: self.stable, state }
    }
}

/// Connected components of changed tiles, largest first, in picture pixels.
fn regions(tiles: &[[bool; GRID_X]; GRID_Y], w: u32, h: u32) -> Vec<ChangeRegion> {
    let mut seen = [[false; GRID_X]; GRID_Y];
    let mut raw: Vec<(usize, usize, usize, usize, usize)> = Vec::new();
    for ty in 0..GRID_Y {
        for tx in 0..GRID_X {
            if !tiles[ty][tx] || seen[ty][tx] {
                continue;
            }
            let mut stack = vec![(tx, ty)];
            seen[ty][tx] = true;
            let (mut min_x, mut max_x, mut min_y, mut max_y, mut count) = (tx, tx, ty, ty, 0);
            while let Some((cx, cy)) = stack.pop() {
                count += 1;
                min_x = min_x.min(cx);
                max_x = max_x.max(cx);
                min_y = min_y.min(cy);
                max_y = max_y.max(cy);
                let neighbours = [
                    (cx + 1, cy),
                    (cx.wrapping_sub(1), cy),
                    (cx, cy + 1),
                    (cx, cy.wrapping_sub(1)),
                ];
                for (nx, ny) in neighbours {
                    if nx < GRID_X && ny < GRID_Y && tiles[ny][nx] && !seen[ny][nx] {
                        seen[ny][nx] = true;
                        stack.push((nx, ny));
                    }
                }
            }
            raw.push((min_x, min_y, max_x, max_y, count));
        }
    }
    raw.sort_by(|a, b| b.4.cmp(&a.4));
    let (tw, th) = (w as f32 / GRID_X as f32, h as f32 / GRID_Y as f32);
    raw.into_iter()
        .take(MAX_REGIONS)
        .map(|(x0, y0, x1, y1, tiles)| {
            let x = (x0 as f32 * tw).round() as u32;
            let y = (y0 as f32 * th).round() as u32;
            let x2 = (((x1 + 1) as f32 * tw).round() as u32).min(w);
            let y2 = (((y1 + 1) as f32 * th).round() as u32).min(h);
            ChangeRegion { x, y, w: x2.saturating_sub(x).max(1), h: y2.saturating_sub(y).max(1), tiles }
        })
        .collect()
}

/// How a wait for the screen to settle ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Settled {
    Ready,
    TimedOut,
    Stopped,
    NoPicture,
}

/// Capture every `poll` until the picture is ready (2 stable frames), `max` passes, or `stop` says so. `capture`
/// returns a BGRA picture and its size; it may return a different size when another window comes to the front.
pub(crate) fn wait_until_ready(
    mut capture: impl FnMut() -> Option<(Vec<u8>, u32, u32)>,
    poll: Duration,
    max: Duration,
    stop: impl Fn() -> bool,
) -> (Settled, Duration) {
    let start = Instant::now();
    let mut detector = Detector::default();
    let mut got_any = false;
    loop {
        if stop() {
            return (Settled::Stopped, start.elapsed());
        }
        if let Some((px, w, h)) = capture() {
            got_any = true;
            if detector.analyze(&px, w, h, false, Instant::now()).is_some_and(|a| a.state == UiState::Ready) {
                return (Settled::Ready, start.elapsed());
            }
        }
        if start.elapsed() >= max {
            return (if got_any { Settled::TimedOut } else { Settled::NoPicture }, start.elapsed());
        }
        std::thread::sleep(poll);
    }
}

/// Upload a screen only when it changed since the last one sent (or the last one is old).
#[derive(Debug, Default)]
pub(crate) struct FrameGate {
    last: Option<(Vec<u8>, (i32, i32, i32, i32), Instant)>,
}

/// After this long, a screen is sent again even if it looks the same.
pub(crate) const FRAME_GATE_MAX_AGE: Duration = Duration::from_secs(60);

impl FrameGate {
    /// Should a picture with this signature, of this screen region, be sent now?
    pub fn should_send(&self, sig: &[u8], region: (i32, i32, i32, i32), now: Instant) -> bool {
        let Some((prev, prev_region, at)) = &self.last else { return true };
        if *prev_region != region || now.duration_since(*at) >= FRAME_GATE_MAX_AGE || prev.len() != sig.len() {
            return true;
        }
        let changed = sig.iter().zip(prev).filter(|(a, b)| a.abs_diff(**b) >= PIXEL_THRESHOLD).count();
        changed as f32 / sig.len().max(1) as f32 >= CHANGE_THRESHOLD
    }

    pub fn sent(&mut self, sig: Vec<u8>, region: (i32, i32, i32, i32), now: Instant) {
        self.last = Some((sig, region, now));
    }

    pub fn reset(&mut self) {
        self.last = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bgra(w: u32, h: u32, v: u8) -> Vec<u8> {
        vec![v; (w * h * 4) as usize]
    }
    fn paint(px: &mut [u8], w: u32, x0: u32, y0: u32, x1: u32, y1: u32, v: u8) {
        for y in y0..y1 {
            for x in x0..x1 {
                let i = ((y * w + x) * 4) as usize;
                px[i..i + 3].copy_from_slice(&[v, v, v]);
            }
        }
    }

    #[test]
    fn signature_is_64_by_40_and_reads_both_byte_orders() {
        let mut px = bgra(640, 400, 0);
        let s = signature(&px, 640, 400, false).unwrap();
        assert_eq!(s.len(), SIG_W * SIG_H);
        paint(&mut px, 640, 0, 0, 640, 400, 255);
        assert!(signature(&px, 640, 400, true).unwrap().iter().all(|v| *v == 255));
        assert!(signature(&px, 640, 401, false).is_none(), "wrong size refused");
    }

    #[test]
    fn states_go_initial_changing_settling_ready() {
        let (w, h) = (640, 400);
        let mut d = Detector::default();
        let t = Instant::now();
        let a = bgra(w, h, 30);
        let mut b = a.clone();
        paint(&mut b, w, 100, 100, 300, 250, 220);
        assert_eq!(d.analyze(&a, w, h, false, t).unwrap().state, UiState::Initial);
        let changed = d.analyze(&b, w, h, false, t + Duration::from_millis(50)).unwrap();
        assert_eq!(changed.state, UiState::Changing);
        assert!(!changed.regions.is_empty() && changed.regions[0].x <= 100 && changed.regions[0].w >= 150);
        assert_eq!(d.analyze(&b, w, h, false, t + Duration::from_millis(100)).unwrap().state, UiState::Settling);
        assert_eq!(d.analyze(&b, w, h, false, t + Duration::from_millis(150)).unwrap().state, UiState::Ready);
    }

    #[test]
    fn a_blinking_caret_is_not_a_change_but_a_new_window_size_starts_over() {
        let (w, h) = (640, 400);
        let mut d = Detector::default();
        let t = Instant::now();
        let a = bgra(w, h, 30);
        let mut caret = a.clone();
        paint(&mut caret, w, 300, 200, 302, 216, 250);
        d.analyze(&a, w, h, false, t);
        assert!(!d.analyze(&caret, w, h, false, t).unwrap().changed, "a 2x16 px caret is below every threshold");
        let other = bgra(800, 600, 30);
        assert_eq!(d.analyze(&other, 800, 600, false, t).unwrap().state, UiState::Initial);
    }

    #[test]
    fn waiting_returns_once_the_screen_settles() {
        let (w, h) = (320, 200);
        let mut frames = vec![bgra(w, h, 10), bgra(w, h, 200), bgra(w, h, 200), bgra(w, h, 200), bgra(w, h, 200)].into_iter();
        let (end, _) =
            wait_until_ready(|| frames.next().map(|f| (f, w, h)), Duration::from_millis(1), Duration::from_secs(1), || false);
        assert_eq!(end, Settled::Ready);

        let mut n = 0u8;
        let (end, waited) = wait_until_ready(
            || {
                n = n.wrapping_add(80);
                Some((bgra(w, h, n), w, h))
            },
            Duration::from_millis(5),
            Duration::from_millis(60),
            || false,
        );
        assert_eq!(end, Settled::TimedOut, "an animation never settles");
        assert!(waited >= Duration::from_millis(60));
        assert_eq!(wait_until_ready(|| None, Duration::from_millis(1), Duration::from_millis(5), || false).0, Settled::NoPicture);
        assert_eq!(wait_until_ready(|| None, Duration::from_millis(1), Duration::from_secs(5), || true).0, Settled::Stopped);
    }

    #[test]
    fn the_frame_gate_skips_an_unchanged_screen_until_it_is_old() {
        let mut g = FrameGate::default();
        let t = Instant::now();
        let s = vec![40u8; SIG_W * SIG_H];
        let r = (0, 0, 800, 600);
        assert!(g.should_send(&s, r, t), "first look");
        g.sent(s.clone(), r, t);
        assert!(!g.should_send(&s, r, t + Duration::from_secs(5)), "same screen");
        let mut changed = s.clone();
        for v in changed.iter_mut().take(200) {
            *v = 200;
        }
        assert!(g.should_send(&changed, r, t + Duration::from_secs(5)), "changed");
        assert!(g.should_send(&s, (0, 0, 640, 480), t + Duration::from_secs(5)), "another window");
        assert!(g.should_send(&s, r, t + FRAME_GATE_MAX_AGE), "old enough to send again");
        g.reset();
        assert!(g.should_send(&s, r, t));
    }
}
