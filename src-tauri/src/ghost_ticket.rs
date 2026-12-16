//! Single-use action tickets and the screen-drift check for clicks NEXUS finds by looking at the screen.
//!
//! A click found in a screenshot is only right for that screenshot. A ticket ties the action to the frame it was
//! planned on: it expires 120 s after capture, a stop or a newer capture voids it, and it can be spent once (even if
//! sending the input then fails). Before spending it, `unchanged` compares the frame with a fresh capture: any change
//! near the target refuses the click; elsewhere only a text-caret-sized change is tolerated.
//!
//! Copied from SkydiveKit (`weishuyue/SkydiveKit` at `100c7473b162436de8c04255f265d36470c8902e`,
//! `src-tauri/src/lib.rs` `Controller` and `src-tauri/src/desktop.rs` `checks`, MIT, Copyright (c) 2026 weishuyue
//! and SkydiveKit contributors; see THIRD_PARTY_NOTICES.md). Upstream tests are kept below.
//!
//! Modified by NEXUS:
//! - Generic over the action and the frame (SkydiveKit's own `Action`/`Frame` types stay upstream), and the action
//!   is checked by a caller-supplied validator.
//! - `commit`/`dispatch` release the lock before sending input, so a stop is never blocked behind a slow SendInput
//!   (upstream held the mutex for the whole send). The ticket is still consumed first.
//! - Errors are a typed enum instead of strings.
//! - `unchanged` works on BGRA (what NEXUS captures) instead of RGB, ignores per-channel noise up to
//!   `NOISE` (video compression, ClearType shimmer), and can skip regions already known to be animating; upstream
//!   failed on any one-unit change anywhere.
//!
//! Used by Ghost's screen fallback (`ghost_vision`, feature 250 P2). `dispatch` (spend and reserve a readback
//! ticket) is kept from upstream for the streamed actions of P4.
#![allow(dead_code)]

use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

pub(crate) const MAX_AGE: Duration = Duration::from_secs(120);

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum TicketError {
    /// Stopped, superseded by a newer capture, or already spent.
    Stale,
    /// The frame it was planned on is older than `MAX_AGE`.
    Expired,
    /// The proposed action failed validation against the frame.
    Rejected(String),
    /// Sending the input failed (the ticket is spent anyway).
    Send(String),
}

impl std::fmt::Display for TicketError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Stale => f.write_str("This request was stopped, superseded or already used. Look again."),
            Self::Expired => f.write_str("The captured screen is more than two minutes old. Look again."),
            Self::Rejected(why) => write!(f, "Action rejected: {why}"),
            Self::Send(why) => f.write_str(why),
        }
    }
}

enum Stage<A> {
    Idle,
    Capturing,
    Preview,
    Thinking,
    Review(A),
    Countdown,
}

struct Session<A, F> {
    generation: u64,
    stage: Stage<A>,
    observed: Option<(Instant, Arc<F>)>,
}

impl<A, F> Session<A, F> {
    fn clear(&mut self) {
        self.generation += 1;
        self.observed = None;
        self.stage = Stage::Idle;
    }
    fn current(&self, id: u64) -> Result<(), TicketError> {
        if id != self.generation || matches!(self.stage, Stage::Idle) {
            return Err(TicketError::Stale);
        }
        if self.observed.as_ref().is_some_and(|(at, _)| at.elapsed() > MAX_AGE) {
            return Err(TicketError::Expired);
        }
        Ok(())
    }
}

/// One capture → plan → review → countdown → send cycle at a time. Every step names the ticket it belongs to.
pub(crate) struct Controller<A, F>(Mutex<Session<A, F>>);

impl<A, F> Default for Controller<A, F> {
    fn default() -> Self {
        Self(Mutex::new(Session { generation: 0, stage: Stage::Idle, observed: None }))
    }
}

impl<A: Clone, F> Controller<A, F> {
    fn lock(&self) -> MutexGuard<'_, Session<A, F>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
    pub fn cancel(&self) {
        self.lock().clear()
    }
    pub fn cancel_if_current(&self, id: u64) {
        let mut s = self.lock();
        if s.generation == id {
            s.clear()
        }
    }
    pub fn current(&self, id: u64) -> Result<(), TicketError> {
        self.lock().current(id)
    }
    pub fn start(&self) -> u64 {
        let mut s = self.lock();
        s.clear();
        s.stage = Stage::Capturing;
        s.generation
    }
    pub fn preview(&self, id: u64, frame: Arc<F>) -> Result<(), TicketError> {
        let mut s = self.lock();
        s.current(id)?;
        if !matches!(s.stage, Stage::Capturing) {
            return Err(TicketError::Stale);
        }
        s.observed = Some((Instant::now(), frame));
        s.stage = Stage::Preview;
        Ok(())
    }
    pub fn plan(&self, id: u64) -> Result<Arc<F>, TicketError> {
        let mut s = self.lock();
        s.current(id)?;
        if !matches!(s.stage, Stage::Preview) {
            return Err(TicketError::Stale);
        }
        s.stage = Stage::Thinking;
        Ok(s.observed.as_ref().ok_or(TicketError::Stale)?.1.clone())
    }
    /// The model's answer for this ticket. `is_final` actions (a "done") are returned but never armed.
    pub fn propose(
        &self,
        id: u64,
        result: Result<A, String>,
        validate: impl FnOnce(&A, &F) -> Result<(), String>,
        is_final: impl FnOnce(&A) -> bool,
    ) -> Result<A, TicketError> {
        let mut s = self.lock();
        s.current(id)?;
        if !matches!(s.stage, Stage::Thinking) {
            return Err(TicketError::Stale);
        }
        s.stage = Stage::Preview;
        let action = result.map_err(TicketError::Rejected)?;
        validate(&action, &s.observed.as_ref().ok_or(TicketError::Stale)?.1).map_err(TicketError::Rejected)?;
        if !is_final(&action) {
            s.stage = Stage::Review(action.clone())
        }
        Ok(action)
    }
    pub fn approve(&self, id: u64) -> Result<A, TicketError> {
        let mut s = self.lock();
        s.current(id)?;
        if let Stage::Review(action) = &s.stage {
            let a = action.clone();
            s.stage = Stage::Countdown;
            Ok(a)
        } else {
            Err(TicketError::Stale)
        }
    }
    /// Spend the ticket. Only the Rust caller holds the approved action: a ticket id never carries a replacement.
    pub fn commit<T>(&self, id: u64, send: impl FnOnce(&F) -> Result<T, String>) -> Result<T, TicketError> {
        let frame = {
            let mut s = self.lock();
            s.current(id)?;
            if !matches!(s.stage, Stage::Countdown) {
                return Err(TicketError::Stale);
            }
            let frame = s.observed.take().ok_or(TicketError::Stale)?.1;
            s.clear();
            frame
        };
        send(&frame).map_err(TicketError::Send)
    }
    /// Spend the ticket and reserve a new one only for reading back the result. A stop or new capture that lands
    /// while the input is being sent voids the readback ticket too.
    pub fn dispatch(
        &self,
        id: u64,
        send: impl FnOnce(&F, &A) -> Result<(), String>,
        action: &A,
    ) -> Result<(u64, Arc<F>), TicketError> {
        let (frame, generation) = {
            let mut s = self.lock();
            s.current(id)?;
            if !matches!(s.stage, Stage::Countdown) {
                return Err(TicketError::Stale);
            }
            let frame = s.observed.take().ok_or(TicketError::Stale)?.1;
            s.clear();
            (frame, s.generation)
        };
        send(&frame, action).map_err(TicketError::Send)?;
        let mut s = self.lock();
        if s.generation != generation || !matches!(s.stage, Stage::Idle) {
            return Err(TicketError::Stale);
        }
        s.stage = Stage::Capturing;
        Ok((generation, frame))
    }
}

/// Per-channel difference treated as noise, not change.
pub(crate) const NOISE: u8 = 8;
/// Any change this close to the target (in pixels, each axis) refuses the click.
pub(crate) const TARGET_GUARD_PX: u32 = 24;

/// A region `unchanged` skips (already animating before the action was planned).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Region {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

impl Region {
    fn contains(&self, x: u32, y: u32) -> bool {
        x >= self.x && y >= self.y && x - self.x < self.w && y - self.y < self.h
    }
}

/// Is `after` still the screen `before` was? BGRA, row-major, no padding. Refuses any change within
/// `TARGET_GUARD_PX` of the target (even inside an ignored region); elsewhere tolerates one text-caret-sized change
/// (under 3 px wide and 40 px tall) plus anything inside `ignore`.
pub(crate) fn unchanged(
    before: &[u8],
    after: &[u8],
    width: u32,
    height: u32,
    target: Option<(u32, u32)>,
    ignore: &[Region],
) -> bool {
    let size = (width as usize).checked_mul(height as usize).and_then(|n| n.checked_mul(4));
    if width == 0 || height == 0 || size != Some(before.len()) || before.len() != after.len() {
        return false;
    }
    if let Some((x, y)) = target {
        if x >= width || y >= height {
            return false;
        }
    }
    if before == after {
        return true;
    }
    let (mut min_x, mut min_y, mut max_x, mut max_y) = (width, height, 0, 0);
    for (i, (a, b)) in before.chunks_exact(4).zip(after.chunks_exact(4)).enumerate() {
        if a[..3].iter().zip(&b[..3]).all(|(p, q)| p.abs_diff(*q) <= NOISE) {
            continue;
        }
        let (x, y) = ((i % width as usize) as u32, (i / width as usize) as u32);
        if let Some((tx, ty)) = target {
            if x.abs_diff(tx) <= TARGET_GUARD_PX && y.abs_diff(ty) <= TARGET_GUARD_PX {
                return false;
            }
        }
        if ignore.iter().any(|r| r.contains(x, y)) {
            continue;
        }
        min_x = min_x.min(x);
        min_y = min_y.min(y);
        max_x = max_x.max(x);
        max_y = max_y.max(y);
        if max_x - min_x >= 3 || max_y - min_y >= 40 {
            return false;
        }
    }
    true
}

/// Absolute SendInput coordinate (0..65535) for the centre of pixel `value`, including displays left of or above
/// the primary monitor (negative origin).
pub(crate) fn absolute(value: i32, origin: i32, span: i32) -> Result<i32, String> {
    let offset = i64::from(value) - i64::from(origin);
    if !(1..=65536).contains(&span) || !(0..i64::from(span)).contains(&offset) {
        return Err("Target is outside the addressable virtual desktop.".into());
    }
    Ok((((2 * offset + 1) * 65536) / (2 * i64::from(span))) as i32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug, Clone, PartialEq)]
    enum Act {
        Click(u32, u32),
        Done,
    }
    struct Frame {
        width: u32,
        height: u32,
    }
    type C = Controller<Act, Frame>;

    fn validate(a: &Act, f: &Frame) -> Result<(), String> {
        match a {
            Act::Click(x, y) if *x < f.width && *y < f.height => Ok(()),
            Act::Click(..) => Err("outside the window".into()),
            Act::Done => Ok(()),
        }
    }
    fn is_final(a: &Act) -> bool {
        *a == Act::Done
    }
    fn preview(c: &C) -> u64 {
        let id = c.start();
        c.preview(id, Arc::new(Frame { width: 100, height: 80 })).unwrap();
        id
    }
    fn review(c: &C) -> u64 {
        let id = preview(c);
        c.plan(id).unwrap();
        c.propose(id, Ok(Act::Click(10, 10)), validate, is_final).unwrap();
        id
    }

    // ---- upstream SkydiveKit tests, adapted to the generic controller ----

    #[test]
    fn one_shot_approval_even_when_driver_fails() {
        let c = C::default();
        let id = review(&c);
        assert!(c.commit(id, |_| Ok(())).is_err(), "not approved yet");
        assert_eq!(c.approve(id).unwrap(), Act::Click(10, 10));
        assert!(c.approve(id).is_err());
        assert!(c.commit::<()>(id, |_| Err("changed".into())).is_err());
        assert!(c.commit(id, |_| Ok(())).is_err(), "spent even though sending failed");
        assert!(c.approve(id).is_err());
    }

    #[test]
    fn late_model_result_cannot_arm_a_new_window() {
        let c = C::default();
        let old = preview(&c);
        c.plan(old).unwrap();
        let new = preview(&c);
        assert!(c.propose(old, Ok(Act::Click(1, 1)), validate, is_final).is_err());
        assert!(c.approve(new).is_err());
    }

    #[test]
    fn stop_during_countdown_prevents_dispatch() {
        let c = C::default();
        let id = review(&c);
        c.approve(id).unwrap();
        c.cancel();
        assert!(c.commit::<()>(id, |_| panic!("must never dispatch")).is_err());
    }

    #[test]
    fn expired_request_cleanup_cannot_discard_a_newer_frame() {
        let c = C::default();
        let old = preview(&c);
        let new = preview(&c);
        c.cancel_if_current(old);
        assert!(c.plan(new).is_ok());
        c.cancel_if_current(new);
        assert!(c.current(new).is_err());
    }

    #[test]
    fn expiry_is_checked_again_at_dispatch() {
        let c = C::default();
        let id = review(&c);
        c.approve(id).unwrap();
        c.lock().observed.as_mut().unwrap().0 = Instant::now() - Duration::from_secs(121);
        assert_eq!(c.commit::<()>(id, |_| panic!("expired")), Err(TicketError::Expired));
    }

    #[test]
    fn validation_rejects_and_permits_retry() {
        let c = C::default();
        let id = preview(&c);
        for bad in [Act::Click(100, 0), Act::Click(0, 80)] {
            c.plan(id).unwrap();
            assert!(c.propose(id, Ok(bad), validate, is_final).is_err());
            assert!(c.approve(id).is_err());
        }
        c.plan(id).unwrap();
        c.propose(id, Ok(Act::Click(99, 79)), validate, is_final).unwrap();
        assert_eq!(c.approve(id).unwrap(), Act::Click(99, 79));
        assert_eq!(c.commit(id, |f| Ok(f.width)).unwrap(), 100);
    }

    #[test]
    fn post_input_frame_cannot_rearm_after_stop() {
        let c = C::default();
        let id = review(&c);
        let action = c.approve(id).unwrap();
        let (next, frame) = c.dispatch(id, |_, _| Ok(()), &action).unwrap();
        assert!(c.approve(id).is_err());
        assert!(c.plan(next).is_err());
        c.cancel();
        assert!(c.preview(next, frame).is_err());
    }

    #[test]
    fn done_is_not_an_action() {
        let c = C::default();
        let id = preview(&c);
        c.plan(id).unwrap();
        c.propose(id, Ok(Act::Done), validate, is_final).unwrap();
        assert!(c.approve(id).is_err());
    }

    // ---- NEXUS additions ----

    #[test]
    fn a_stop_while_input_is_being_sent_voids_the_readback_ticket() {
        let c = Arc::new(C::default());
        let id = review(&c);
        let action = c.approve(id).unwrap();
        let c2 = c.clone();
        // the lock is free during send: a stop from another thread lands, and the readback ticket is void
        let r = c.dispatch(
            id,
            move |_, _| {
                c2.cancel();
                Ok(())
            },
            &action,
        );
        assert_eq!(r.err(), Some(TicketError::Stale));
    }

    fn bgra(w: u32, h: u32) -> Vec<u8> {
        vec![0; (w * h * 4) as usize]
    }
    fn set(px: &mut [u8], w: u32, x: u32, y: u32, v: u8) {
        let i = ((y * w + x) * 4) as usize;
        px[i] = v;
    }

    #[test]
    fn drift_allows_a_distant_caret_but_protects_the_target() {
        let (w, h) = (96, 64);
        let before = bgra(w, h);
        let mut after = before.clone();
        for row in 0..20 {
            set(&mut after, w, 3, row, 255);
        }
        assert!(unchanged(&before, &after, w, h, Some((80, 50)), &[]));
        assert!(!unchanged(&before, &after, w, h, Some((3, 30)), &[]));
        set(&mut after, w, 60, 0, 255);
        assert!(!unchanged(&before, &after, w, h, None, &[]), "a second change elsewhere");
    }

    #[test]
    fn drift_ignores_noise_and_known_animation_but_never_near_the_target() {
        let (w, h) = (96, 64);
        let before = bgra(w, h);
        let mut after = before.clone();
        for x in 0..w {
            set(&mut after, w, x, 10, NOISE);
        }
        assert!(unchanged(&before, &after, w, h, Some((50, 50)), &[]), "compression noise is not change");
        let mut spinner = before.clone();
        for y in 0..10 {
            for x in 0..10 {
                set(&mut spinner, w, x, y, 200);
            }
        }
        let busy = [Region { x: 0, y: 0, w: 10, h: 10 }];
        assert!(!unchanged(&before, &spinner, w, h, Some((80, 50)), &[]));
        assert!(unchanged(&before, &spinner, w, h, Some((80, 50)), &busy), "an animating region is skipped");
        assert!(!unchanged(&before, &spinner, w, h, Some((5, 5)), &busy), "but never at the target");
    }

    #[test]
    fn drift_rejects_malformed_frames_and_out_of_bounds_targets() {
        let px = [0u8; 16];
        assert!(unchanged(&px, &px, 2, 2, Some((1, 1)), &[]));
        assert!(!unchanged(&px, &px, 2, 2, Some((2, 1)), &[]));
        assert!(!unchanged(&px, &px, 2, 3, None, &[]));
        assert!(!unchanged(&px, &px[..15], 2, 2, None, &[]));
    }

    #[test]
    fn pointer_math_handles_negative_virtual_desktop_and_edges() {
        for x in [-1920, -1, 0, 1919] {
            let n = absolute(x, -1920, 3840).unwrap();
            assert_eq!(n * 3840 / 65536 - 1920, x);
        }
        assert!(absolute(-1921, -1920, 3840).is_err());
        assert!(absolute(1920, -1920, 3840).is_err());
        assert!(absolute(0, 0, 0).is_err());
    }
}
