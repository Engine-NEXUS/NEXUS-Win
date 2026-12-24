//! Touch control: point with the fingertip, tap the raised fingers with the thumb to click, keep the thumb there to drag.
//! Pure: landmarks and a clock in, a pointer position and button events out.
//!
//! The behaviour was studied on air-draw-91to49.netlify.app (change 278) and written from scratch; no code was copied.
//! Why it is steadier than a fingertip pinch:
//! * The thumb moves to the fingers, the fingers stay where they are, so pressing does not move the pointer.
//! * A press needs the thumb to have been clearly open first, so a hand that merely rests closed never presses.
//! * The press lands where the pointer was when the thumb STARTED to close, the drop where it was when the thumb
//!   started to open.

use super::filter::{OneEuro, OneEuroParams};
use super::pose::{Hand, Pt};
use std::collections::VecDeque;

/// Share of the camera picture's width that covers the whole screen, and its middle.
const BOX_W: f64 = 0.70;
const BOX_MID: (f64, f64) = (0.5, 0.46);
/// Thumb tip to the nearest bone of the index or middle finger, in palm lengths.
const OPEN: f64 = 0.35;
const TOUCH: f64 = 0.29;
/// The thumb must also have come this much closer than it was while open (hands differ).
const CLOSE_BY: f64 = 0.12;
/// While held the thumb lets go only this far beyond the closest it has been.
const LET_GO_BY: f64 = 0.12;
const OPEN_MS: u64 = 80;
/// Thumb open -> thumb closed must happen within this.
const CLOSE_WITHIN_MS: u64 = 700;
/// Both transitions must be seen on more than one frame.
const TOUCH_MS: u64 = 25;
const LET_GO_MS: u64 = 60;
/// Never look further back than this for where a press or a drop began.
const REWIND_MAX_MS: u64 = 300;
/// A thumb that is still within this of its resting distance has not started to move.
const RESTING: f64 = 0.05;
/// How straight index and middle must be to press (0 folded, 1 straight).
const STRAIGHT: f64 = 0.5;
/// After a fist the hand has to settle before it can press.
const AFTER_FIST_MS: u64 = 300;
/// A hand that turns into a fist this soon after the press was closing, not clicking.
const FIST_CANCEL_MS: u64 = 250;

const FILTER: OneEuroParams = OneEuroParams { min_cutoff: 2.2, beta: 9.0, d_cutoff: 1.0 };

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Press {
    /// Button down at this place (0..1 of the screen).
    Down((f64, f64)),
    /// Button up at this place.
    Up((f64, f64)),
    /// The hand was closing into a fist: no click.
    Cancel,
}

#[derive(Debug, Default)]
pub struct Out {
    /// Where the fingertip points, 0..1 across and down the screen. None while a fist hides it.
    pub at: Option<(f64, f64)>,
    pub press: Option<Press>,
}

#[derive(Debug)]
pub struct Touch {
    fx: OneEuro,
    fy: OneEuro,
    fingers: Option<[f64; 4]>,
    gap: Option<f64>,
    seen_at: Option<u64>,
    /// (time, gap, position), oldest first.
    trail: VecDeque<(u64, f64, (f64, f64))>,
    open_since: Option<u64>,
    /// Last time the thumb was open for long enough, and how far open it was.
    ready: Option<(u64, f64)>,
    near_since: Option<u64>,
    held: Option<u64>,
    closest: f64,
    away_since: Option<u64>,
    fist_at: Option<u64>,
}

fn sub(a: Pt, b: Pt) -> [f64; 3] {
    [a.x - b.x, a.y - b.y, a.z - b.z]
}
fn len(v: [f64; 3]) -> f64 {
    (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt()
}

/// 1 = straight, 0 = folded: how much of the finger's own length lies between its base and its tip.
fn straight(h: &Hand, base: usize) -> f64 {
    let path: f64 = (base..base + 3).map(|i| len(sub(h[i + 1], h[i]))).sum();
    ((len(sub(h[base + 3], h[base])) / path.max(1e-9) - 0.55) / 0.35).clamp(0.0, 1.0)
}

fn to_bone(p: Pt, a: Pt, b: Pt) -> f64 {
    let (ab, ap) = (sub(b, a), sub(p, a));
    let along = (ab[0] * ap[0] + ab[1] * ap[1] + ab[2] * ap[2]) / len(ab).powi(2).max(1e-12);
    let k = along.clamp(0.0, 1.0);
    len([ap[0] - ab[0] * k, ap[1] - ab[1] * k, ap[2] - ab[2] * k])
}

/// Thumb tip to the nearest bone of the index or middle finger, in palm lengths.
fn thumb_gap(h: &Hand) -> f64 {
    let bones = [5, 6, 7, 9, 10, 11];
    let nearest = bones.iter().map(|&i| to_bone(h[4], h[i], h[i + 1])).fold(f64::MAX, f64::min);
    nearest / len(sub(h[9], h[0])).max(1e-9)
}

/// Image points in one unit on both axes (`aspect` = picture height / width).
fn square(h: &Hand, aspect: f64, depth: f64) -> Hand {
    h.map(|p| Pt { x: p.x, y: p.y * aspect, z: p.z * depth })
}

impl Default for Touch {
    fn default() -> Self {
        Self {
            fx: OneEuro::new(FILTER),
            fy: OneEuro::new(FILTER),
            fingers: None,
            gap: None,
            seen_at: None,
            trail: VecDeque::new(),
            open_since: None,
            ready: None,
            near_since: None,
            held: None,
            closest: 1.0,
            away_since: None,
            fist_at: None,
        }
    }
}

impl Touch {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// The smoothed thumb distance, for the on-screen state.
    pub fn gap(&self) -> f64 {
        self.gap.unwrap_or(1.0)
    }

    /// One frame. `world`: the hand's real 3-D shape from the tracker, when it is sent. `aspect`: picture height / width.
    /// `screen`: width / height of the monitor.
    pub fn step(&mut self, t: u64, h: &Hand, world: Option<&Hand>, aspect: f64, screen: f64, mirror: bool) -> Out {
        let flat = square(h, aspect, 0.0);
        let shape = world.copied().unwrap_or_else(|| square(h, aspect, 1.0));

        // The same calming per second at any camera rate, or a slow camera would miss quick taps.
        let frames = self.seen_at.map_or(1.0, |old| t.saturating_sub(old) as f64 / 33.0);
        self.seen_at = Some(t);
        let follow = |per_frame: f64| 1.0 - (1.0 - per_frame).powf(frames);
        let now = [5, 9, 13, 17].map(|b| straight(&shape, b));
        let f = self.fingers.map_or(now, |old| std::array::from_fn(|i| old[i] + follow(0.65) * (now[i] - old[i])));
        self.fingers = Some(f);
        // Depth is the camera's weakest guess and the flat picture is blind to it: use half of each.
        let raw = 0.5 * thumb_gap(&shape) + 0.5 * thumb_gap(&flat);
        let gap = self.gap.map_or(raw, |old| old + follow(0.6) * (raw - old));
        self.gap = Some(gap);

        let fist = f.iter().all(|v| *v < 0.35);
        if fist {
            self.fist_at = Some(t);
            if self.held.is_some_and(|since| t.saturating_sub(since) < FIST_CANCEL_MS) {
                self.let_go();
                return Out { at: None, press: Some(Press::Cancel) };
            }
        }
        // In a fist the fingertip is hidden and its place is a guess: the pointer waits. A held thing keeps following.
        if fist && self.held.is_none() {
            self.fx.reset();
            self.fy.reset();
            self.trail.clear();
            self.open_since = None;
            self.ready = None;
            self.near_since = None;
            return Out::default();
        }

        let at = self.point(t, h[8], aspect, screen, mirror);
        self.trail.push_back((t, gap, at));
        while self.trail.front().is_some_and(|(t0, ..)| t.saturating_sub(*t0) > 2 * REWIND_MAX_MS) {
            self.trail.pop_front();
        }
        let press = if self.held.is_some() { self.holding(t, gap) } else { self.closing(t, gap, f) };
        Out { at: Some(at), press }
    }

    /// Fingertip -> screen: a fixed part of the picture covers the whole screen, with the same scale both ways.
    fn point(&mut self, t: u64, tip: Pt, aspect: f64, screen: f64, mirror: bool) -> (f64, f64) {
        let box_h = (BOX_W / (aspect * screen)).min(0.92);
        let box_w = box_h * aspect * screen;
        let top = (BOX_MID.1 - box_h / 2.0).clamp(0.02, 0.98 - box_h);
        let across = (tip.x - (BOX_MID.0 - box_w / 2.0)) / box_w;
        let x = if mirror { 1.0 - across } else { across };
        let y = (tip.y - top) / box_h;
        let s = t as f64 / 1000.0;
        // Filtered in screen heights, so both directions are equally calm.
        let (x, y) = (self.fx.filter(x * screen, s) / screen, self.fy.filter(y, s));
        (x.clamp(0.0, 1.0), y.clamp(0.0, 1.0))
    }

    fn closing(&mut self, t: u64, gap: f64, f: [f64; 4]) -> Option<Press> {
        if self.fist_at.is_some_and(|at| t.saturating_sub(at) < AFTER_FIST_MS) {
            return None;
        }
        if gap > OPEN {
            self.near_since = None;
            let since = *self.open_since.get_or_insert(t);
            if t.saturating_sub(since) >= OPEN_MS {
                // the usual open distance, following slowly when the thumb comes a little closer
                let level = self.ready.map_or(gap, |(_, old)| gap.max(old - 0.004));
                self.ready = Some((t, level));
            }
            return None;
        }
        self.open_since = None;
        let (ready_at, level) = self.ready?;
        let touching = gap < TOUCH.min(level - CLOSE_BY) && f[0] > STRAIGHT && f[1] > STRAIGHT;
        if !touching || t.saturating_sub(ready_at) > CLOSE_WITHIN_MS {
            self.near_since = None;
            return None;
        }
        let since = *self.near_since.get_or_insert(t);
        if t.saturating_sub(since) < TOUCH_MS {
            return None;
        }
        let place = self.before(t, |g| g >= level - RESTING);
        self.held = Some(t);
        self.closest = gap;
        self.near_since = None;
        self.ready = None;
        Some(Press::Down(place))
    }

    fn holding(&mut self, t: u64, gap: f64) -> Option<Press> {
        self.closest = self.closest.min(gap);
        if gap <= OPEN.max(self.closest + LET_GO_BY) {
            self.away_since = None;
            return None;
        }
        let since = *self.away_since.get_or_insert(t);
        if t.saturating_sub(since) < LET_GO_MS {
            return None;
        }
        let closed = self.closest + RESTING;
        let place = self.before(t, |g| g <= closed);
        self.let_go();
        self.open_since = Some(since); // the thumb has been open since then: a quick second tap may follow
        Some(Press::Up(place))
    }

    fn let_go(&mut self) {
        self.held = None;
        self.closest = 1.0;
        self.away_since = None;
        self.open_since = None;
        self.ready = None;
        self.near_since = None;
    }

    /// Where the pointer was the last time the thumb was still at rest.
    fn before(&self, t: u64, at_rest: impl Fn(f64) -> bool) -> (f64, f64) {
        let recent = || self.trail.iter().filter(|(t0, ..)| t.saturating_sub(*t0) <= REWIND_MAX_MS);
        recent()
            .rev()
            .find(|(_, g, _)| at_rest(*g))
            .or_else(|| recent().next())
            .map_or((0.5, 0.5), |(.., p)| *p)
    }
}

/// Where to draw the pointer between two camera frames: a little further along the way it was going, and back on the
/// last real position once frames stop coming. `step_ms` = time between the last two positions.
pub fn glide(prev: (i32, i32), last: (i32, i32), step_ms: u64, age_ms: u64) -> (i32, i32) {
    const AHEAD_MS: u64 = 35;
    const STALE_MS: u64 = 70;
    if step_ms == 0 || step_ms > 120 || age_ms > STALE_MS {
        return last;
    }
    let k = 0.6 * age_ms.min(AHEAD_MS) as f64 / step_ms as f64;
    (last.0 + ((last.0 - prev.0) as f64 * k).round() as i32, last.1 + ((last.1 - prev.1) as f64 * k).round() as i32)
}

#[cfg(test)]
mod tests {
    use super::super::engine::{Action, Button, Config, Engine};
    use super::super::pose::fixtures;
    use super::*;

    /// Deterministic noise in [-1, 1].
    struct Noise(u32);
    impl Noise {
        fn next(&mut self) -> f64 {
            self.0 = self.0.wrapping_mul(1664525).wrapping_add(1013904223);
            f64::from(self.0 >> 8) / f64::from(u32::MAX >> 8) * 2.0 - 1.0
        }
    }

    /// Two raised fingers with the fingertip at `tip`; `thumb` 0 = open, 1 = touching the index finger's side.
    fn pointing(tip: (f64, f64), thumb: f64) -> Hand {
        let mut h = fixtures::hand([true, true, false, false], false);
        let to = Pt { x: h[6].x - 0.012, y: h[6].y + 0.01, z: 0.0 };
        for (i, share) in [(3, 0.6), (4, 1.0)] {
            h[i].x += (to.x - h[i].x) * thumb * share;
            h[i].y += (to.y - h[i].y) * thumb * share;
        }
        let (dx, dy) = (tip.0 - h[8].x, tip.1 - h[8].y);
        h.map(|p| Pt { x: p.x + dx, y: p.y + dy, z: p.z })
    }

    struct Rig {
        e: Engine,
        t: u64,
        step: u64,
        noise: Noise,
        size: f64,
        did: Vec<Action>,
        cursor: (i32, i32),
    }

    impl Rig {
        fn new(step: u64, size: f64) -> Self {
            let mut e = Engine::new(Config { touch: true, gestures: true, ..Config::new((1920.0, 1080.0)) });
            e.set_armed(true, "test");
            e.seed_cursor(960, 540);
            Self { e, t: 1000, step, noise: Noise(7), size, did: vec![], cursor: (960, 540) }
        }
        fn frame(&mut self, h: &Hand) {
            let (all, size) = ((self.noise.next(), self.noise.next()), self.size);
            let h = h.map(|p| Pt { x: p.x + size * (all.0 + self.noise.next()), y: p.y + size * (all.1 + self.noise.next()), z: p.z });
            let (a, s) = self.e.step(self.t, Some(&h));
            self.did.extend(a.into_iter().filter(|a| !matches!(a, Action::Move { .. } | Action::PoseChanged { .. })));
            self.cursor = s.cursor;
            self.t += self.step;
        }
        /// Move from `a` to `b` (camera picture) and the thumb from `k0` to `k1` over `ms`.
        fn go(&mut self, a: (f64, f64), b: (f64, f64), k0: f64, k1: f64, ms: u64) {
            let n = (ms / self.step).max(1);
            for i in 1..=n {
                let u = i as f64 / n as f64;
                let s = u * u * (3.0 - 2.0 * u);
                self.frame(&pointing((a.0 + (b.0 - a.0) * s, a.1 + (b.1 - a.1) * s), k0 + (k1 - k0) * u));
            }
        }
        fn tap(&mut self, at: (f64, f64)) {
            self.go(at, at, 0.0, 1.0, 100);
            self.go(at, at, 1.0, 1.0, 100);
            self.go(at, at, 1.0, 0.0, 100);
            self.go(at, at, 0.0, 0.0, 170);
        }
    }

    const A: (f64, f64) = (0.60, 0.40);
    const B: (f64, f64) = (0.35, 0.50);
    /// Camera noise per point: a still hand's landmarks shake by about this share of the picture.
    const SHAKE: f64 = 0.0012;
    const RATES: [u64; 2] = [33, 66];

    fn off(a: (i32, i32), b: (i32, i32)) -> f64 {
        f64::from(a.0 - b.0).hypot(f64::from(a.1 - b.1))
    }

    #[test]
    fn the_finger_reaches_every_corner_and_right_is_right() {
        let mut r = Rig::new(33, 0.0);
        for (tip, want) in [((0.13, 0.15), (1919, 0)), ((0.87, 0.15), (0, 0)), ((0.13, 0.80), (1919, 1079)), ((0.87, 0.80), (0, 1079))] {
            r.go(tip, tip, 0.0, 0.0, 700);
            assert_eq!(r.cursor, want, "{tip:?}");
        }
        assert!(r.did.is_empty(), "{:?}", r.did);
    }

    #[test]
    fn a_tap_is_one_click_where_the_finger_pointed() {
        for step in RATES {
            let mut r = Rig::new(step, SHAKE);
            r.go(A, A, 0.0, 0.0, 800);
            for _ in 0..20 {
                let aimed = r.cursor;
                r.did.clear();
                r.tap(A);
                r.go(A, A, 0.0, 0.0, 700);
                let [Action::Click { x, y, button: Button::Left }] = r.did[..] else { panic!("{step} ms: {:?}", r.did) };
                assert!(off((x, y), aimed) < 14.0, "{step} ms: {} px away", off((x, y), aimed));
            }
        }
    }

    #[test]
    fn two_quick_taps_land_on_the_same_pixel_so_windows_sees_a_double_click() {
        for step in RATES {
            let mut r = Rig::new(step, SHAKE);
            r.go(A, A, 0.0, 0.0, 800);
            r.tap(A);
            r.tap(A);
            assert_eq!(r.did.len(), 2, "{step} ms: {:?}", r.did);
            assert_eq!(r.did[0], r.did[1]);
        }
    }

    #[test]
    fn a_drag_starts_where_the_thumb_closed_and_drops_where_it_opened() {
        for step in RATES {
            let mut r = Rig::new(step, SHAKE);
            r.go(A, A, 0.0, 0.0, 800);
            let from = r.cursor;
            r.go(A, A, 0.0, 1.0, 100);
            r.go(A, B, 1.0, 1.0, 700);
            r.go(B, B, 1.0, 1.0, 400);
            let to = r.cursor;
            // Opening the thumb drags the hand along a little, as real hands do.
            let slip = (B.0 + 0.02, B.1 + 0.02);
            r.go(B, slip, 1.0, 0.0, 130);
            r.go(slip, slip, 0.0, 0.0, 500);
            let [Action::DragStart { x, y }, Action::DragEnd { x: x2, y: y2 }] = r.did[..] else { panic!("{step} ms: {:?}", r.did) };
            assert!(off((x, y), from) < 14.0, "{step} ms: picked up {} px away", off((x, y), from));
            assert!(off((x2, y2), to) < 25.0, "{step} ms: dropped {} px away", off((x2, y2), to));
        }
    }

    #[test]
    fn a_drag_begins_as_soon_as_the_hand_moves() {
        let mut r = Rig::new(33, SHAKE);
        r.go(A, A, 0.0, 0.0, 800);
        r.go(A, A, 0.0, 1.0, 100);
        let t0 = r.t;
        while r.did.is_empty() && r.t < t0 + 1000 {
            let u = (r.t - t0) as f64 / 700.0;
            r.go((A.0 - 0.25 * u, A.1), (A.0 - 0.25 * u, A.1), 1.0, 1.0, 33);
        }
        assert!(matches!(r.did[..], [Action::DragStart { .. }]), "{:?}", r.did);
        assert!(r.t - t0 <= 200, "took {} ms", r.t - t0);
    }

    #[test]
    fn a_missed_picture_or_bent_fingers_do_not_drop_what_is_held() {
        let mut r = Rig::new(33, SHAKE);
        r.go(A, A, 0.0, 0.0, 800);
        r.go(A, A, 0.0, 1.0, 100);
        r.go(A, B, 1.0, 1.0, 500);
        for _ in 0..6 {
            r.did.extend(r.e.step(r.t, None).0);
            r.t += 33;
        }
        r.go(B, B, 1.0, 1.0, 300);
        assert!(matches!(r.did[..], [Action::DragStart { .. }]), "{:?}", r.did);
        // the hand leaves for good: the button is let go
        for _ in 0..30 {
            r.did.extend(r.e.step(r.t, None).0);
            r.t += 33;
        }
        assert!(matches!(r.did[..], [Action::DragStart { .. }, Action::DragEnd { .. }]), "{:?}", r.did);
    }

    #[test]
    fn moving_resting_or_closing_the_hand_never_clicks() {
        for step in RATES {
            let mut r = Rig::new(step, SHAKE);
            r.go(A, A, 0.0, 0.0, 500);
            for i in 0..12 {
                let (a, b) = if i % 2 == 0 { (A, B) } else { (B, A) };
                r.go(a, b, 0.0, 0.0, 400);
            }
            // open two fingers -> fist -> two fingers, over and over
            for _ in 0..10 {
                let (open, fist) = (pointing(A, 0.0), fixtures::fist());
                for k in [0.25, 0.5, 0.75, 1.0, 1.0, 1.0, 1.0, 0.75, 0.5, 0.25, 0.0, 0.0, 0.0, 0.0] {
                    r.frame(&std::array::from_fn(|i| Pt {
                        x: open[i].x + (fist[i].x - open[i].x) * k,
                        y: open[i].y + (fist[i].y - open[i].y) * k,
                        z: 0.0,
                    }));
                }
            }
            // a thumb that was never open
            let mut r2 = Rig::new(step, SHAKE);
            r2.go(A, B, 1.0, 1.0, 2000);
            assert!(r.did.is_empty() && r2.did.is_empty(), "{step} ms: {:?} {:?}", r.did, r2.did);
        }
    }

    #[test]
    fn the_glide_runs_ahead_a_little_and_always_comes_back() {
        let (prev, last) = ((100, 100), (130, 100));
        assert_eq!(glide(prev, last, 33, 0), last);
        assert!(glide(prev, last, 33, 16).0 > 130);
        assert!(glide(prev, last, 33, 33).0 <= 150, "never further than about half a step");
        assert_eq!(glide(prev, last, 33, 80), last, "no new picture: back to the last real place");
        assert_eq!(glide(prev, last, 0, 16), last);
    }
}
