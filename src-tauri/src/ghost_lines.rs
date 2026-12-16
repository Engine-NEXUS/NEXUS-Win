//! The Ghost planner's line language: one action per line, parsed the moment its newline arrives, so the first
//! action runs while the model is still writing the rest (feature 250, phase P4).
//!
//! Lines (each verb maps to an action Ghost already runs safely, nothing new can touch the desktop):
//!   click "<control name>"     the accessible name, through Ghost's resolver and screen fallback
//!   press <shortcut_id> [n]    a shortcut from `shortcuts::map::Action` (`goto_tab_n 3`)
//!   type "<text>"              typed into the field in front, with dictation's refusals
//!   open "<app or site>"       open an app the way "open X" does
//!   wait <ms>                  up to 3000 ms
//!   done ["<what was done>"]   ends the plan; anything after it is ignored
//!
//! Adapted from freefall (`walidboulanouar/freefall` at `30085234f8fe4fee8a42e2bc31a25843f294ed7a`, MIT, Copyright
//! (c) 2026 Freefall contributors; see THIRD_PARTY_NOTICES.md):
//! - `clients/brain/lines/src/commands.rs`: the line cleaning (bullets, list numbers, code fences, smart quotes, the
//!   `verb(args)` call form), verb aliases, quoting and escapes. Rewritten without freefall's Python-compatible regex
//!   crate and narrowed to the verbs above (freefall's grammar also has coordinates, drag, ink and elements).
//! - `src/freefall/brain/stream_guard.py` (`StreamGuard`): ported in full, so a chunk delivered twice, out of order,
//!   or by a restarted attempt can never run a line twice, and an attempt that disagrees with lines already run stops.
//!
//! NEXUS additions: a click on a Send/Delete/Pay control, or text that would run a destructive shell command, is
//! rejected while parsing, before anything runs.

/// One parsed action.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Line {
    Click { name: String },
    Press { action: String, arg: Option<u32> },
    Type { text: String },
    Open { target: String },
    Wait { ms: u64 },
    Done { summary: String },
}

impl Line {
    /// Does this line change the desktop? (`wait` and `done` do not.)
    pub fn acts(&self) -> bool {
        !matches!(self, Line::Wait { .. } | Line::Done { .. })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Parsed {
    Line(Line),
    Rejected { raw: String, reason: String },
}

pub(crate) const MAX_WAIT_MS: u64 = 3000;
pub(crate) const MAX_TYPE_CHARS: usize = 500;
pub(crate) const MAX_NAME_CHARS: usize = 80;

const ALIASES: &[(&str, &str)] = &[
    ("key", "press"),
    ("hotkey", "press"),
    ("shortcut", "press"),
    ("write", "type"),
    ("launch", "open"),
    ("start", "open"),
    ("sleep", "wait"),
    ("finish", "done"),
    ("tap", "click"),
    ("select", "click"),
];

/// Smart quotes to plain ones, list markers and code-fence ticks off, `verb("x")` to `verb "x"` (freefall's `clean`).
fn clean(line: &str) -> String {
    let s: String = line
        .chars()
        .map(|c| match c {
            '\u{201c}' | '\u{201d}' | '\u{201e}' => '"',
            '\u{2018}' | '\u{2019}' => '\'',
            c => c,
        })
        .collect();
    let mut s = s.trim();
    // list markers: "-", "*", "•", ">" and "1." / "1)"
    s = s.trim_start_matches(['-', '*', '\u{2022}', '>']).trim_start();
    if let Some(pos) = s.find(['.', ')']) {
        if pos > 0 && pos <= 3 && s[..pos].chars().all(|c| c.is_ascii_digit()) && s[pos + 1..].starts_with(' ') {
            s = s[pos + 1..].trim_start();
        }
    }
    let s = s.trim_matches('`').trim();
    // call form: click("Save") / wait(500)
    if let Some(open) = s.find('(') {
        let verb = &s[..open];
        if !verb.is_empty() && verb.chars().all(|c| c.is_ascii_alphabetic() || c == '_') && s.ends_with(')') {
            let inner = &s[open + 1..s.len() - 1];
            return format!("{verb} {}", inner.trim().trim_end_matches(';'));
        }
    }
    s.trim_end_matches(';').to_string()
}

/// Drop matching quotes and read `\n`, `\t`, `\"`, `\\` (freefall's `unquote`). `None` when not one quoted string.
fn unquote(text: &str) -> Option<String> {
    let s = text.trim();
    let chars: Vec<char> = s.chars().collect();
    if chars.len() < 2 || !(chars[0] == '"' || chars[0] == '\'') || chars[chars.len() - 1] != chars[0] {
        return None;
    }
    let inner = &chars[1..chars.len() - 1];
    let mut out = String::new();
    let mut i = 0;
    while i < inner.len() {
        if inner[i] == '\\' && i + 1 < inner.len() {
            match inner[i + 1] {
                'n' => out.push('\n'),
                't' => out.push('\t'),
                '"' => out.push('"'),
                '\'' => out.push('\''),
                '\\' => out.push('\\'),
                other => {
                    out.push('\\');
                    out.push(other);
                }
            }
            i += 2;
            continue;
        }
        if inner[i] == chars[0] {
            return None; // an unescaped quote inside: not one string
        }
        out.push(inner[i]);
        i += 1;
    }
    Some(out)
}

/// Typed text that would run something destructive if it landed in a terminal.
fn destructive_text(text: &str) -> bool {
    let t = text.to_lowercase();
    ["rm -rf", "del /", "rd /s", "format ", "mkfs", "drop table", "drop database", "shutdown", "reg delete", "diskpart"]
        .iter()
        .any(|p| t.contains(p))
}

/// Parse one complete line. Blank lines and code fences are `None`.
pub(crate) fn parse_line(raw: &str) -> Option<Parsed> {
    let line = clean(raw);
    if line.is_empty() || line.starts_with("```") {
        return None;
    }
    let reject = |reason: &str| Some(Parsed::Rejected { raw: raw.trim().to_string(), reason: reason.to_string() });
    let (verb, rest) = match line.split_once(char::is_whitespace) {
        Some((v, r)) => (v.to_lowercase(), r.trim().to_string()),
        None => (line.to_lowercase(), String::new()),
    };
    let verb = ALIASES.iter().find(|(a, _)| *a == verb).map(|(_, b)| b.to_string()).unwrap_or(verb);
    let quoted = || unquote(&rest);
    let printable = |s: &str| !s.chars().any(|c| c.is_control() && c != '\n' && c != '\t');
    match verb.as_str() {
        "click" => {
            let Some(name) = quoted().map(|n| n.split_whitespace().collect::<Vec<_>>().join(" ")) else {
                return reject("click needs one quoted control name");
            };
            if name.chars().count() < 2 || name.chars().count() > MAX_NAME_CHARS || !printable(&name) {
                return reject("the control name is empty or too long");
            }
            if crate::ghost_center::is_risky_target(&name) {
                return reject("that control sends, deletes or pays");
            }
            Some(Parsed::Line(Line::Click { name }))
        }
        "press" => {
            let mut parts = rest.split_whitespace();
            let Some(action) = parts.next().map(str::to_lowercase) else { return reject("press needs a shortcut id") };
            let Some(known) = crate::shortcuts::map::Action::from_id(&action) else {
                return reject("unknown shortcut id");
            };
            let arg = match parts.next() {
                Some(n) => match n.parse::<u32>() {
                    Ok(n) if (1..=9).contains(&n) => Some(n),
                    _ => return reject("the shortcut number must be 1 to 9"),
                },
                None => None,
            };
            if parts.next().is_some() || known.takes_number() != arg.is_some() {
                return reject("wrong arguments for that shortcut");
            }
            Some(Parsed::Line(Line::Press { action, arg }))
        }
        "type" => {
            let Some(text) = quoted() else { return reject("type needs one quoted text") };
            if text.is_empty() || text.chars().count() > MAX_TYPE_CHARS || !printable(&text) {
                return reject("the text is empty, too long or has control characters");
            }
            if destructive_text(&text) {
                return reject("that text would run a destructive command");
            }
            Some(Parsed::Line(Line::Type { text }))
        }
        "open" => {
            let Some(target) = quoted() else { return reject("open needs one quoted app or site") };
            if target.trim().chars().count() < 2 || target.chars().count() > MAX_NAME_CHARS || !printable(&target) {
                return reject("the app name is empty or too long");
            }
            Some(Parsed::Line(Line::Open { target: target.trim().to_string() }))
        }
        "wait" => match rest.trim_end_matches("ms").trim().parse::<u64>() {
            Ok(ms) if ms <= MAX_WAIT_MS => Some(Parsed::Line(Line::Wait { ms })),
            _ => reject("wait takes 0 to 3000 milliseconds"),
        },
        "done" => {
            let summary = if rest.is_empty() { String::new() } else { quoted().unwrap_or(rest) };
            Some(Parsed::Line(Line::Done { summary: summary.chars().take(160).collect() }))
        }
        _ => reject("unknown verb"),
    }
}

/// Splits streamed text into complete lines and parses each one as soon as its newline arrives.
#[derive(Debug, Default)]
pub(crate) struct LineParser {
    partial: String,
}

impl LineParser {
    pub fn push(&mut self, text: &str) -> Vec<Parsed> {
        self.partial.push_str(text);
        let mut out = Vec::new();
        while let Some(nl) = self.partial.find('\n') {
            let line: String = self.partial.drain(..=nl).collect();
            out.extend(parse_line(line.trim_end_matches(['\n', '\r'])));
        }
        out
    }

    /// The last line, which has no newline.
    pub fn finish(&mut self) -> Option<Parsed> {
        let line = std::mem::take(&mut self.partial);
        parse_line(&line)
    }
}

/// A streamed chunk with its place in the reply. Plain text (no position) passes through unchanged.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Chunk {
    /// Text with no position (the model may repeat a line on purpose). The planner always sends positions.
    #[cfg(test)]
    Plain(String),
    At { attempt: u32, offset: usize, text: String },
}

/// freefall's `StreamGuard`: turns streamed chunks back into the reply's text, in order and once.
#[derive(Debug, Default)]
pub(crate) struct StreamGuard {
    /// What was passed on (the reply as the parser sees it).
    pub text: String,
    attempt: u32,
    got: String,
    pending: std::collections::BTreeMap<usize, String>,
    pub repeats: usize,
    pub reordered: usize,
    pub restarts: usize,
    /// Why the stream can no longer be trusted.
    pub diverged: Option<&'static str>,
}

const MAX_PENDING: usize = 256;

impl StreamGuard {
    /// The new text to pass on ("" when the chunk adds nothing yet).
    pub fn feed(&mut self, chunk: Chunk) -> String {
        if self.diverged.is_some() {
            return String::new();
        }
        let (attempt, o, s) = match chunk {
            #[cfg(test)]
            Chunk::Plain(s) => {
                self.got.push_str(&s);
                return self.emit();
            }
            Chunk::At { attempt, offset, text } => (attempt, offset, text),
        };
        if attempt < self.attempt {
            self.repeats += 1; // a late chunk from an attempt that was replaced
            return String::new();
        }
        if attempt > self.attempt {
            self.attempt = attempt;
            self.restarts += 1;
            self.got.clear();
            self.pending.clear();
        }
        let have = self.got.len();
        let end = o + s.len();
        if end <= have {
            if self.got.get(o..end) != Some(s.as_str()) {
                return self.stop("the same part of the reply arrived with different text");
            }
            self.repeats += 1;
            return String::new();
        }
        if o > have {
            match self.pending.get(&o) {
                Some(p) if *p != s => return self.stop("the same part of the reply arrived with different text"),
                Some(_) => {
                    self.repeats += 1;
                    return String::new();
                }
                None => {}
            }
            if self.pending.len() >= MAX_PENDING {
                return self.stop("too many chunks out of order");
            }
            self.pending.insert(o, s);
            self.reordered += 1;
            return String::new();
        }
        let overlap = have - o;
        if self.got.get(o..) != s.get(..overlap) {
            return self.stop("the same part of the reply arrived with different text");
        }
        self.got.push_str(&s[overlap..]);
        self.drain();
        self.emit()
    }

    fn drain(&mut self) {
        loop {
            let have = self.got.len();
            let Some((&o, _)) = self.pending.iter().find(|(o, _)| **o <= have) else { return };
            let s = self.pending.remove(&o).unwrap_or_default();
            if o + s.len() <= self.got.len() {
                if self.got.get(o..o + s.len()) != Some(s.as_str()) {
                    self.stop("the same part of the reply arrived with different text");
                    return;
                }
                continue;
            }
            let overlap = self.got.len() - o;
            if self.got.get(o..) != s.get(..overlap) {
                self.stop("the same part of the reply arrived with different text");
                return;
            }
            self.got.push_str(&s[overlap..]);
        }
    }

    fn emit(&mut self) -> String {
        if self.diverged.is_some() {
            return String::new();
        }
        let n = self.text.len();
        if self.got.len() <= n {
            if self.text.get(..self.got.len()) != Some(self.got.as_str()) {
                return self.stop("the model started its reply over with different lines");
            }
            return String::new();
        }
        if self.got.get(..n) != Some(self.text.as_str()) {
            return self.stop("the model started its reply over with different lines");
        }
        let new = self.got[n..].to_string();
        self.text = self.got.clone();
        new
    }

    fn stop(&mut self, why: &'static str) -> String {
        self.diverged = Some(why);
        self.pending.clear();
        String::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(s: &str) -> Line {
        match parse_line(s) {
            Some(Parsed::Line(l)) => l,
            other => panic!("{s:?} -> {other:?}"),
        }
    }
    fn rejected(s: &str) -> String {
        match parse_line(s) {
            Some(Parsed::Rejected { reason, .. }) => reason,
            other => panic!("{s:?} should be rejected, got {other:?}"),
        }
    }

    #[test]
    fn every_verb_and_its_forms() {
        assert_eq!(line(r#"click "Play""#), Line::Click { name: "Play".into() });
        assert_eq!(line(r#"- click("Leader  board")"#), Line::Click { name: "Leader board".into() });
        assert_eq!(line("2. press new_tab"), Line::Press { action: "new_tab".into(), arg: None });
        assert_eq!(line("hotkey goto_tab_n 3"), Line::Press { action: "goto_tab_n".into(), arg: Some(3) });
        assert_eq!(line(r#"type "hello\nworld""#), Line::Type { text: "hello\nworld".into() });
        assert_eq!(line("open \u{201c}Notepad\u{201d}"), Line::Open { target: "Notepad".into() });
        assert_eq!(line("`wait 500ms`"), Line::Wait { ms: 500 });
        assert_eq!(line(r#"done "opened it""#), Line::Done { summary: "opened it".into() });
        assert_eq!(line("finish"), Line::Done { summary: String::new() });
        assert!(parse_line("").is_none());
        assert!(parse_line("```").is_none());
    }

    #[test]
    fn unsafe_or_malformed_lines_are_rejected_before_anything_runs() {
        assert!(rejected(r#"click "Send""#).contains("sends"));
        assert!(rejected(r#"click "Ｄｅｌｅｔｅ""#).contains("sends"), "disguised names too");
        assert!(rejected(r#"type "rm -rf /""#).contains("destructive"));
        assert!(rejected("click Play").contains("quoted"));
        assert!(rejected("press launch_missiles").contains("unknown"));
        assert!(rejected("press goto_tab_n").contains("wrong"), "needs its number");
        assert!(rejected("press new_tab 3").contains("wrong"));
        assert!(rejected("wait 9000").contains("3000"));
        assert!(rejected("drag 10 20").contains("unknown verb"));
        assert!(rejected(r#"type "a"b""#).contains("quoted"));
        assert!(rejected("type \"a\u{7}b\"").contains("control"));
    }

    #[test]
    fn lines_are_parsed_the_moment_their_newline_arrives() {
        let mut p = LineParser::default();
        assert!(p.push(r#"click "Pl"#).is_empty(), "half a line runs nothing");
        assert_eq!(p.push("ay\"\npress ne"), vec![Parsed::Line(Line::Click { name: "Play".into() })]);
        assert_eq!(p.push("w_tab\r\n\n"), vec![Parsed::Line(Line::Press { action: "new_tab".into(), arg: None })]);
        assert_eq!(p.push("done"), vec![]);
        assert_eq!(p.finish(), Some(Parsed::Line(Line::Done { summary: String::new() })));
    }

    fn at(attempt: u32, offset: usize, text: &str) -> Chunk {
        Chunk::At { attempt, offset, text: text.into() }
    }

    // ---- freefall StreamGuard behaviour ----

    #[test]
    fn plain_text_passes_through_even_when_repeated_on_purpose() {
        let mut g = StreamGuard::default();
        assert_eq!(g.feed(Chunk::Plain("press scroll_down\n".into())), "press scroll_down\n");
        assert_eq!(g.feed(Chunk::Plain("press scroll_down\n".into())), "press scroll_down\n");
    }

    #[test]
    fn a_repeated_chunk_is_dropped_and_a_gap_waits() {
        let mut g = StreamGuard::default();
        assert_eq!(g.feed(at(0, 0, "click ")), "click ");
        assert_eq!(g.feed(at(0, 0, "click ")), "", "the same chunk again");
        assert_eq!(g.repeats, 1);
        assert_eq!(g.feed(at(0, 12, "\n")), "", "ahead of a gap");
        assert_eq!(g.feed(at(0, 6, "\"Play\"")), "\"Play\"\n", "the gap filled, both pass on");
        assert_eq!(g.text, "click \"Play\"\n");
    }

    #[test]
    fn a_restarted_attempt_passes_on_only_what_is_new_or_stops_if_it_disagrees() {
        let mut g = StreamGuard::default();
        g.feed(at(0, 0, "click \"Play\"\n"));
        assert_eq!(g.feed(at(1, 0, "click \"Play\"\npress new_tab\n")), "press new_tab\n");
        assert_eq!(g.restarts, 1);
        assert_eq!(g.feed(at(0, 13, "late")), "", "a late chunk of the replaced attempt");
        let mut h = StreamGuard::default();
        h.feed(at(0, 0, "click \"Play\"\n"));
        assert_eq!(h.feed(at(1, 0, "click \"Stop\"\n")), "");
        assert!(h.diverged.is_some(), "a different plan after a line already ran");
        assert_eq!(h.feed(Chunk::Plain("anything".into())), "", "nothing after divergence");
    }

    #[test]
    fn conflicting_text_for_the_same_place_stops() {
        let mut g = StreamGuard::default();
        g.feed(at(0, 0, "click \"Play\"\n"));
        assert_eq!(g.feed(at(0, 0, "click \"Stop\"\n")), "");
        assert_eq!(g.diverged, Some("the same part of the reply arrived with different text"));
    }
}
