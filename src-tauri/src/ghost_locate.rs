//! Pure decisions for Ghost's look-at-the-screen fallback (feature 250, phase P2): which OCR words spell the asked
//! label, which accessible element is the one asked for, whether a vision model's point agrees with what the
//! other signals saw, and which parts of the screen were already moving before NEXUS acted.
//!
//! The OCR matcher is ported from SkydiveKit (`weishuyue/SkydiveKit` at `100c7473b162436de8c04255f265d36470c8902e`,
//! `src-tauri/src/ocr.rs` `matching`, MIT, Copyright (c) 2026 weishuyue and SkydiveKit contributors; see
//! THIRD_PARTY_NOTICES.md): exact whole-label match only, words joined only within one row of one control, Han
//! characters joined without spaces, a duplicate match refuses. Modified by NEXUS: returns every match with its box
//! (upstream returned one click or an error), so the caller can tell "not there" from "there twice", and adds
//! `mentions` for the cross-check.
//!
//! New in NEXUS (none of the open-source projects does this): `agree` checks a vision model's point against
//! different signals (OCR boxes, accessible element rects) with a tolerance that grows with the target's size.
//! Valen-Team/open-skydive's "dual mode" asked the same model twice, so both answers shared its mistakes.

use crate::ghost_ticket::{Region, NOISE};

/// One OCR word, in pixels of the captured image.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Word {
    pub text: String,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

/// A screen rectangle (physical pixels).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    pub fn center(&self) -> (i32, i32) {
        (self.x + self.w / 2, self.y + self.h / 2)
    }
    pub fn offset(&self, dx: i32, dy: i32) -> Self {
        Self { x: self.x + dx, y: self.y + dy, ..*self }
    }
    /// Is `p` inside, allowing `margin` pixels outside each edge?
    pub fn near(&self, p: (i32, i32), margin: i32) -> bool {
        p.0 >= self.x - margin && p.0 <= self.x + self.w + margin && p.1 >= self.y - margin && p.1 <= self.y + self.h + margin
    }
    /// How far a point may land outside this box and still count as "on it": half the box's larger side, at least
    /// 12 px. A big toolbar button tolerates more than a small icon.
    pub fn tolerance(&self) -> i32 {
        (self.w.max(self.h) / 2).max(12)
    }
}

fn han(c: char) -> bool {
    matches!(c, '\u{3400}'..='\u{4dbf}' | '\u{4e00}'..='\u{9fff}' | '\u{f900}'..='\u{faff}')
}

fn append(text: &mut String, token: &str) {
    // Windows may report each Han character as a separate OCR word.
    for part in token.split_whitespace() {
        if !text.is_empty() && !text.ends_with(han) && !part.starts_with(han) {
            text.push(' ');
        }
        text.push_str(&part.to_lowercase());
    }
}

/// The label as OCR text is compared: one line, lowercase, single spaces.
pub(crate) fn label(input: &str) -> Result<String, String> {
    let mut text = String::new();
    if input.chars().count() > 128
        || input.chars().any(|c| c.is_control() || matches!(c, '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
    {
        return Err("Name one line of visible text, up to 128 characters.".into());
    }
    append(&mut text, input);
    if text.is_empty() {
        return Err("Name the visible label to find.".into());
    }
    Ok(text)
}

fn valid(word: &Word, width: u32, height: u32) -> bool {
    [word.x, word.y, word.w, word.h].iter().all(|v| v.is_finite())
        && word.x >= 0.0
        && word.y >= 0.0
        && word.w > 0.0
        && word.h > 0.0
        && word.x + word.w <= width as f32
        && word.y + word.h <= height as f32
}

/// Every place the words spell exactly `label` (already passed through `label`). Boxes are in image pixels.
pub(crate) fn ocr_matches(lines: &[Vec<Word>], label: &str, width: u32, height: u32) -> Vec<Rect> {
    let mut found: Vec<Rect> = Vec::new();
    for line in lines {
        for (start, first) in line.iter().enumerate() {
            let mut text = String::new();
            let (mut left, mut top) = (first.x, first.y);
            let (mut right, mut bottom) = (first.x, first.y);
            for word in &line[start..] {
                if word.text.trim().is_empty() || !valid(word, width, height) {
                    break;
                }
                if !text.is_empty()
                    && (word.x < left || word.x - right > word.h || word.y >= bottom || word.y + word.h <= top)
                {
                    break; // never join labels across a row of separate buttons
                }
                append(&mut text, &word.text);
                if !label.starts_with(&text) {
                    break;
                }
                left = left.min(word.x);
                top = top.min(word.y);
                right = right.max(word.x + word.w);
                bottom = bottom.max(word.y + word.h);
                if text == label {
                    let rect = Rect {
                        x: left.floor() as i32,
                        y: top.floor() as i32,
                        w: (right - left).ceil().max(1.0) as i32,
                        h: (bottom - top).ceil().max(1.0) as i32,
                    };
                    if !found.contains(&rect) {
                        found.push(rect);
                    }
                    break;
                }
            }
        }
    }
    found
}

/// Lines whose text contains `label` anywhere (looser than `ocr_matches`): where the label is written on screen,
/// for checking a vision point. Boxes are whole lines, in image pixels.
pub(crate) fn mentions(lines: &[Vec<Word>], label: &str, width: u32, height: u32) -> Vec<Rect> {
    lines
        .iter()
        .filter_map(|line| {
            let words: Vec<&Word> = line.iter().filter(|w| valid(w, width, height)).collect();
            let mut text = String::new();
            for w in &words {
                append(&mut text, &w.text);
            }
            if words.is_empty() || !text.contains(label) {
                return None;
            }
            let left = words.iter().map(|w| w.x).fold(f32::MAX, f32::min);
            let top = words.iter().map(|w| w.y).fold(f32::MAX, f32::min);
            let right = words.iter().map(|w| w.x + w.w).fold(0.0, f32::max);
            let bottom = words.iter().map(|w| w.y + w.h).fold(0.0, f32::max);
            Some(Rect { x: left as i32, y: top as i32, w: (right - left) as i32, h: (bottom - top) as i32 })
        })
        .collect()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Pick {
    One(Rect),
    /// Several equally good matches: refuse rather than guess.
    Many(usize),
    Nothing,
}

/// The single best-scoring element, if it is the only one with that score. `min_score` drops weak matches.
pub(crate) fn pick_best(scored: &[(u8, Rect)], min_score: u8) -> Pick {
    let Some(best) = scored.iter().map(|(s, _)| *s).filter(|s| *s >= min_score).max() else {
        return Pick::Nothing;
    };
    let top: Vec<Rect> = scored.iter().filter(|(s, _)| *s == best).map(|(_, r)| *r).collect();
    match top.as_slice() {
        [one] => Pick::One(*one),
        many => Pick::Many(many.len()),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Agreement {
    /// Another signal saw the label where the model pointed.
    Corroborated(&'static str),
    /// Nothing else saw the label at all: the model's point is all there is.
    Uncorroborated,
    /// Another signal saw the label somewhere else, or a differently named control is at the point.
    Disagrees(&'static str),
}

/// Does a vision model's `point` agree with what OCR (`ocr`, boxes where the label is written) and accessibility
/// (`uia`, elements whose name matches the label) saw? `other_control_at_point`: a small, named control that does
/// NOT match the label sits under the point.
pub(crate) fn agree(point: (i32, i32), ocr: &[Rect], uia: &[Rect], other_control_at_point: bool) -> Agreement {
    let on = |boxes: &[Rect]| boxes.iter().any(|b| b.near(point, b.tolerance()));
    if !ocr.is_empty() {
        return if on(ocr) { Agreement::Corroborated("text") } else { Agreement::Disagrees("text on screen") };
    }
    if !uia.is_empty() {
        return if on(uia) {
            Agreement::Corroborated("accessibility")
        } else {
            Agreement::Disagrees("accessibility tree")
        };
    }
    if other_control_at_point {
        return Agreement::Disagrees("control under that point");
    }
    Agreement::Uncorroborated
}

/// Tiles (in image pixels) whose pixels changed between two captures taken a moment apart: a clock, a spinner, a
/// video, the orb. The drift check skips them (except right at the target). BGRA, row-major.
pub(crate) fn busy_regions(a: &[u8], b: &[u8], width: u32, height: u32, tile: u32) -> Vec<Region> {
    let tile = tile.max(1);
    if a.len() != b.len() || a.len() != (width as usize) * (height as usize) * 4 {
        return Vec::new();
    }
    let mut out = Vec::new();
    for ty in (0..height).step_by(tile as usize) {
        for tx in (0..width).step_by(tile as usize) {
            let (tw, th) = (tile.min(width - tx), tile.min(height - ty));
            let changed = (ty..ty + th).any(|y| {
                let row = (y * width + tx) as usize * 4;
                a[row..row + tw as usize * 4]
                    .chunks_exact(4)
                    .zip(b[row..row + tw as usize * 4].chunks_exact(4))
                    .any(|(p, q)| p[..3].iter().zip(&q[..3]).any(|(m, n)| m.abs_diff(*n) > NOISE))
            });
            if changed {
                out.push(Region { x: tx, y: ty, w: tw, h: th });
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn word(text: &str, x: f32) -> Word {
        Word { text: text.into(), x, y: 20.0, w: 32.0, h: 20.0 }
    }

    // ---- upstream SkydiveKit tests, adapted to return boxes ----

    #[test]
    fn unique_whole_label_not_substring_and_duplicates_are_counted() {
        let mut rows = vec![vec![word("Save", 2.0), word("As", 40.0)]];
        let target = label(" SAVE   AS ").unwrap();
        let hits = ocr_matches(&rows, &target, 200, 80);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].center(), (37, 30));
        assert!(ocr_matches(&rows, "sav", 200, 80).is_empty());
        rows.push(vec![word("SAVE", 5.0), word("AS", 39.0)]);
        assert_eq!(ocr_matches(&rows, &target, 200, 80).len(), 2, "twice on screen: the caller refuses");
    }

    #[test]
    fn adjacent_han_tokens_and_invalid_geometry() {
        let row = vec![word("保", 10.0), word("存", 43.0)];
        assert_eq!(ocr_matches(&[row], "保存", 100, 60)[0].center(), (42, 30));
        for x in [f32::NAN, -1.0, 89.0] {
            assert!(ocr_matches(&[vec![word("ok", x)]], "ok", 100, 60).is_empty());
        }
        assert!(ocr_matches(&[vec![word("A", 1.0), word("B", 145.0)]], "a b", 200, 60).is_empty(), "two buttons");
        assert!(label("   ").is_err());
        assert!(label("X\nY").is_err());
        assert!(label("a\u{202e}b").is_err());
    }

    // ---- NEXUS ----

    #[test]
    fn mentions_find_the_label_inside_longer_lines() {
        let rows = vec![vec![word("Open", 0.0), word("recent", 40.0), word("files", 80.0)], vec![word("Close", 0.0)]];
        let m = mentions(&rows, "recent", 200, 80);
        assert_eq!(m.len(), 1);
        assert_eq!(m[0], Rect { x: 0, y: 20, w: 112, h: 20 });
    }

    #[test]
    fn the_best_pick_must_be_alone() {
        let r = |x| Rect { x, y: 0, w: 10, h: 10 };
        assert_eq!(pick_best(&[(3, r(0)), (2, r(20))], 2), Pick::One(r(0)));
        assert_eq!(pick_best(&[(2, r(0)), (2, r(20)), (1, r(40))], 2), Pick::Many(2));
        assert_eq!(pick_best(&[(1, r(0))], 2), Pick::Nothing, "a weak contains-match is not enough");
        assert_eq!(pick_best(&[], 1), Pick::Nothing);
    }

    #[test]
    fn tolerance_grows_with_the_target() {
        let icon = Rect { x: 100, y: 100, w: 16, h: 16 };
        let bar = Rect { x: 100, y: 100, w: 300, h: 40 };
        assert_eq!(icon.tolerance(), 12);
        assert_eq!(bar.tolerance(), 150);
        assert!(icon.near((128, 108), 12));
        assert!(!icon.near((140, 108), 12), "24 px off a 16 px icon is the next icon");
    }

    #[test]
    fn a_vision_point_must_agree_with_other_signals() {
        let text = [Rect { x: 500, y: 300, w: 60, h: 20 }];
        assert_eq!(agree((530, 310), &text, &[], false), Agreement::Corroborated("text"));
        assert_eq!(agree((535, 340), &text, &[], false), Agreement::Corroborated("text"), "within 30 px of a 60 px label");
        assert_eq!(agree((900, 310), &text, &[], false), Agreement::Disagrees("text on screen"));
        let el = [Rect { x: 10, y: 10, w: 40, h: 40 }];
        assert_eq!(agree((30, 30), &[], &el, false), Agreement::Corroborated("accessibility"));
        assert_eq!(agree((300, 300), &[], &el, false), Agreement::Disagrees("accessibility tree"));
        assert_eq!(agree((1, 1), &[], &[], true), Agreement::Disagrees("control under that point"));
        assert_eq!(agree((1, 1), &[], &[], false), Agreement::Uncorroborated);
        // text outranks accessibility: it is what the owner sees
        assert_eq!(agree((30, 30), &text, &el, false), Agreement::Disagrees("text on screen"));
    }

    #[test]
    fn busy_regions_mark_only_the_tiles_that_moved() {
        let (w, h) = (64u32, 32u32);
        let a = vec![0u8; (w * h * 4) as usize];
        let mut b = a.clone();
        let i = ((5 * w + 40) * 4) as usize;
        b[i] = 200; // one pixel in the tile at (32, 0)
        let mut noisy = a.clone();
        noisy[0] = NOISE; // compression noise
        assert_eq!(busy_regions(&a, &b, w, h, 32), vec![Region { x: 32, y: 0, w: 32, h: 32 }]);
        assert!(busy_regions(&a, &noisy, w, h, 32).is_empty());
        assert!(busy_regions(&a, &b[..8], w, h, 32).is_empty(), "malformed input marks nothing");
        let edge = busy_regions(&a, &b, w, h, 48);
        assert_eq!(edge, vec![Region { x: 0, y: 0, w: 48, h: 32 }], "edge tiles are clipped to the image");
    }
}
