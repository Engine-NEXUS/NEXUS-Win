//! "Shut down the laptop at 10 pm", "restart it in half an hour": a power command for a set time.
//!
//! One such plan is held, in memory only: a shutdown must not come back from the dead after NEXUS was restarted. The words
//! are read by `parse` (strict: the whole sentence has to be a power command and a time), the instant is worked out by
//! `voice_reminders::resolve_when`, and `Engine::step` decides second by second what happens. All three are pure.
//!
//! When the time comes NEXUS announces it 30 seconds ahead, and "cancel" stops it. It asks instead of acting when the
//! moment was missed (the laptop was asleep) or when a meeting or a running task is in the way.
//! A plan that waits for a coding agent is a different thing (`power_plan.rs`); the owner may hold both.

use crate::power_cmd::{self, PowerKind};
use crate::power_plan::{action_words, Card, PlanCommand};
use crate::voice_reminders::{clock_of_ms, day_part, duration_phrase, parse_clock, parse_duration, resolve_when, When};
use serde::{Deserialize, Serialize};
use std::sync::Mutex;

/// Further ahead than this nobody remembers the plan.
const MAX_AHEAD_MS: i64 = 24 * 3600 * 1000;
/// Announced this long before the time.
const NOTICE_MS: i64 = 30_000;
/// Even "in one second" leaves this long to say cancel.
const MIN_LEAD_MS: i64 = 10_000;
/// A time so close that what NEXUS answers is the announcement already.
const SHORT_LEAD_MS: i64 = 60_000;
/// Found this long after the time: the laptop was asleep. NEXUS asks, it does not act.
const LATE_MS: i64 = 60_000;
/// A plan made well ahead gets a reminder this long before the time, so work can be saved.
const HEADS_UP_MS: i64 = 5 * 60_000;
const HEADS_UP_LEAD_MS: i64 = 15 * 60_000;
/// "Cancel that", "make it 11 pm" and "ten more minutes" mean the plan for this long after NEXUS spoke of it.
const JUST_SAID_MS: i64 = 60_000;
/// The laptop is kept from falling asleep by itself for at most this long before a shutdown.
const KEEP_UP_MS: i64 = 3 * 3600 * 1000;

// ── the command ─────────────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Cmd {
    /// `kind` = `PowerKind::as_str`. No `when`: the time was not said, and NEXUS asks.
    Set { kind: String, when: Option<When> },
    /// "Turn it off in ten minutes": it may be the music.
    Unclear,
    /// "Every day at 10 pm", "on Friday at 9": more than one time, or too far away.
    NotOnce,
    Cancel,
    Status,
    /// "Move the shutdown to 11 pm". No `when`: asks.
    Move { when: Option<When> },
    /// "Postpone the shutdown by half an hour".
    Delay { secs: u32 },
}

// ── parsing words ───────────────────────────────────────────────────────────

const POLITE_TAILS: &[&str] = &[" please", " for me", " nexus", " thanks", " thank you", " okay", " ok", " will you", " sir", " sharp", " exactly"];
const EXTRA_LEADS: &[&str] = &["then ", "and ", "also ", "actually ", "no ", "yes ", "automatically ", "auto "];

/// Lower case, one space between words, no punctuation except inside a time ("10:30"), no polite words around it.
fn clean(text: &str) -> String {
    let lower = text.to_lowercase().replace('\u{2019}', "'").replace("p.m", "pm").replace("a.m", "am");
    // "in an hour's time"
    let lower = lower.replace("hour's time", "hour").replace("hours' time", "hours").replace("minutes' time", "minutes").replace("minutes time", "minutes");
    let mut t = lower
        .split_whitespace()
        .map(|w| w.trim_matches(|c: char| matches!(c, '.' | ',' | '!' | '?' | ';' | ':')))
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    loop {
        let before = t.len();
        for p in power_cmd::POLITE_PREFIXES.iter().chain(EXTRA_LEADS) {
            if let Some(rest) = t.strip_prefix(p) {
                t = rest.to_string();
            }
        }
        for s in POLITE_TAILS {
            if let Some(rest) = t.strip_suffix(s) {
                t = rest.to_string();
            }
        }
        if t.len() == before {
            return t;
        }
    }
}

fn hour_word(w: &str) -> Option<u16> {
    const HOURS: &[&str] = &["one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve"];
    HOURS.iter().position(|h| *h == w).map(|i| i as u16 + 1).or_else(|| w.parse().ok().filter(|h| (1..=12).contains(h)))
}

fn minute_words(w: &[&str]) -> Option<(u16, usize)> {
    let one = |w: &str| {
        Some(match w {
            "ten" | "10" => 10,
            "fifteen" | "15" => 15,
            "twenty" | "20" => 20,
            "thirty" | "30" => 30,
            "forty" | "40" => 40,
            "forty-five" | "45" => 45,
            "fifty" | "50" => 50,
            _ => return None,
        })
    };
    let first = one(w.first()?)?;
    if first % 10 == 0 && first >= 20 && w.get(1) == Some(&"five") {
        return Some((first + 5, 2));
    }
    Some((first, 1))
}

/// "1030" with a "pm" behind it.
fn with_colon(w: &str) -> Option<String> {
    let digits = matches!(w.len(), 3 | 4) && w.bytes().all(|b| b.is_ascii_digit());
    digits.then(|| format!("{}:{}", &w[..w.len() - 2], &w[w.len() - 2..]))
}

/// A clock time at the start of `w`: what `voice_reminders` reads ("10 pm", "22:00", "midnight"), and also "ten thirty",
/// "10 30 pm", "half past ten" and "quarter to eleven". Minutes since midnight, ambiguous am/pm, words used.
fn clock_at(w: &[&str]) -> Option<(u16, bool, usize)> {
    if let [n, half @ ("am" | "pm"), ..] = w {
        if let Some(n) = with_colon(n) {
            return parse_clock(&[&n, half]);
        }
    }
    let (hour, min, used) = match w {
        ["half", "past", h, ..] => (hour_word(h)?, 30, 3),
        ["a", "quarter", "past", h, ..] => (hour_word(h)?, 15, 4),
        ["quarter", "past", h, ..] => (hour_word(h)?, 15, 3),
        ["a", "quarter", "to", h, ..] => ((hour_word(h)? + 10) % 12 + 1, 45, 4),
        ["quarter", "to", h, ..] => ((hour_word(h)? + 10) % 12 + 1, 45, 3),
        [h, rest @ ..] if hour_word(h).is_some() && minute_words(rest).is_some() => {
            let (m, n) = minute_words(rest)?;
            (hour_word(h)?, m, 1 + n)
        }
        [h, ..] if h.chars().all(|c| c.is_ascii_alphabetic()) && hour_word(h).is_some() => (hour_word(h)?, 0, 1),
        _ => return parse_clock(w),
    };
    let spelled = format!("{hour}:{min:02}");
    let mut words = vec![spelled.as_str()];
    words.extend(w[used..].first());
    let (at, ambiguous, n) = parse_clock(&words)?;
    Some((at, ambiguous, used + n - 1))
}

/// How the time was introduced, where that decides whether it is one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Lead {
    Plain,
    /// "for 30 minutes" is a time only after "set a shutdown timer".
    For,
}

/// A time at the start of `w`, the words it used, and how it was introduced. Pure.
fn time_at(w: &[&str]) -> Option<(When, usize, Lead)> {
    if let Some((secs, n)) = parse_duration(w) {
        let behind = if w[n..].starts_with(&["from", "now"]) { 2 } else { usize::from(w.get(n) == Some(&"later")) };
        if behind > 0 {
            return Some((When { in_secs: Some(secs), ..When::default() }, n + behind, Lead::Plain));
        }
    }
    let about = |i: usize| if matches!(w.get(i), Some(&"about" | &"around" | &"exactly" | &"another" | &"approximately")) { i + 1 } else { i };
    if matches!(w.first(), Some(&"in" | &"after" | &"within" | &"for")) {
        let i = about(1);
        if let Some((secs, n)) = parse_duration(&w[i..]) {
            let lead = if w[0] == "for" { Lead::For } else { Lead::Plain };
            return Some((When { in_secs: Some(secs), ..When::default() }, i + n, lead));
        }
    }
    // a day in front: "tonight at 11", "tomorrow morning at 7"
    let (mut i, mut tomorrow, mut part) = day_at(w);
    let (lead, after) = match w.get(i)? {
        &"at" | &"by" | &"before" | &"around" | &"about" | &"exactly" => (Lead::Plain, false),
        &"after" => (Lead::Plain, true),
        &"for" => (Lead::For, false),
        &"once" | &"when" | &"as" => {
            let rest = w[i..].join(" ");
            let said = ["once it's ", "when it's ", "once it is ", "when it is ", "as soon as it's ", "as soon as it is "].into_iter().find(|p| rest.starts_with(p))?;
            i += said.split_whitespace().count() - 1;
            (Lead::Plain, false)
        }
        // "tomorrow 7 am" needs no "at"
        _ if i > 0 => {
            i -= 1;
            (Lead::Plain, false)
        }
        _ => return None,
    };
    i += 1;
    i = about(i);
    if w.get(i) == Some(&"at") {
        i += 1; // "around at 10"
    }
    let (at, ambiguous, n) = clock_at(&w[i..])?;
    if after && ambiguous {
        return None; // "after 10" may be minutes
    }
    i += n;
    let (mut at, mut ambiguous) = (at, ambiguous);
    if w[i..].starts_with(&["at", "night"]) {
        part = Some(Part::Night);
        i += 2;
    } else if w.get(i) == Some(&"in") {
        let (min, amb, n) = day_part(&w[i..], at, ambiguous);
        (at, ambiguous) = (min, amb);
        i += n;
    }
    // ... or behind it: "at 7 tomorrow morning"
    let (n, later, behind) = day_at(&w[i..]);
    i += n;
    tomorrow |= later;
    part = part.or(behind);
    let (at, ambiguous) = match part {
        Some(Part::Morning) if ambiguous => (at % 720, false),
        // "tonight at 12" is midnight, "tonight at 1" is one in the morning
        Some(Part::Night) if ambiguous => (if at / 60 == 12 || at / 60 < 5 { at % 720 } else { at + 720 }, false),
        Some(Part::Evening) if ambiguous => (if at / 60 == 12 { at } else { at + 720 }, false),
        _ => (at, ambiguous),
    };
    Some((When { in_secs: None, at_min: Some(at), ambiguous, tomorrow }, i, lead))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Part {
    Morning,
    Evening,
    Night,
}

/// "today", "tonight", "this evening", "tomorrow", "tomorrow morning" at the start: words used, tomorrow, part of the day.
fn day_at(w: &[&str]) -> (usize, bool, Option<Part>) {
    let part = |s: &str| match s {
        "morning" => Some(Part::Morning),
        "afternoon" | "evening" => Some(Part::Evening),
        "night" => Some(Part::Night),
        _ => None,
    };
    match (w.first(), w.get(1).and_then(|s| part(s))) {
        (Some(&"tonight"), _) => (1, false, Some(Part::Night)),
        (Some(&"today"), _) => (1, false, None),
        (Some(&"this"), Some(p)) => (2, false, Some(p)),
        (Some(&"tomorrow"), Some(p)) => (2, true, Some(p)),
        (Some(&"tomorrow"), None) => (1, true, None),
        _ => (0, false, None),
    }
}

/// "later", "tomorrow", "in a bit": a time was meant, but not said.
const NO_TIME: &[&str] = &[
    "later", "later on", "later today", "later tonight", "soon", "tomorrow", "tomorrow morning", "tomorrow evening", "tomorrow night", "in the morning",
    "in the evening", "at night", "this evening", "in a bit", "in a while", "in a moment", "in some time", "after some time", "after a while",
    "in a few minutes", "after a few minutes", "in a few hours", "in a couple of minutes", "in a couple of hours", "at some point", "at a set time",
    "at a certain time", "after a few hours",
];

/// The rest of the sentence and the time, when the time stands at the very end or the very start.
fn split_time(t: &str) -> Option<(String, Option<When>, Lead)> {
    let w: Vec<&str> = t.split(' ').collect();
    for i in 1..w.len() {
        if let Some((when, _, lead)) = time_at(&w[i..]).filter(|(_, n, _)| i + n == w.len()) {
            return Some((w[..i].join(" "), Some(when), lead));
        }
    }
    if let Some((when, n, lead)) = time_at(&w).filter(|(_, n, lead)| *n < w.len() && *lead == Lead::Plain) {
        return Some((clean(&w[n..].join(" ")), Some(when), lead));
    }
    // "set a timer for half an hour and then shut down the laptop", "wait ten minutes and restart the pc"
    if let ["set" | "start", "a" | "the", "timer", rest @ ..] | ["wait", rest @ ..] | ["give", "me", rest @ ..] = w.as_slice() {
        let rest = rest.strip_prefix(&["for"]).unwrap_or(rest);
        if let Some((secs, n)) = parse_duration(rest).filter(|(_, n)| *n < rest.len()) {
            let then = rest[n..].join(" ");
            let then = ["to ", "and then ", "and ", "then "].iter().find_map(|p| then.strip_prefix(p)).unwrap_or(&then);
            return Some((then.to_string(), Some(When { in_secs: Some(secs), ..When::default() }), Lead::Plain));
        }
    }
    NO_TIME.iter().find_map(|v| t.strip_suffix(v)?.strip_suffix(' ').map(|rest| (rest.to_string(), None, Lead::Plain)))
}

const LAPTOP: &str = "(?:laptop|computer|pc|system|machine|notebook)";
const POWER_VERB: &str = "(shut ?down|shut off|turn off|power off|power down|switch off|restart|reboot|go to sleep|sleep|lock|sign out|log out|log off)";
const POWER_NOUN: &str = "(shut ?down|power ?off|restart|reboot|sleep|lock|sign ?out|log ?out)";

fn kind_of(verb: &str) -> PowerKind {
    match verb {
        "restart" | "reboot" => PowerKind::Restart,
        "sleep" | "go to sleep" => PowerKind::Sleep,
        "lock" => PowerKind::Lock,
        "sign out" | "signout" | "log out" | "logout" | "log off" => PowerKind::SignOut,
        _ => PowerKind::Shutdown,
    }
}

fn regex(slot: &'static once_cell::sync::OnceCell<regex::Regex>, pattern: impl FnOnce() -> String) -> &'static regex::Regex {
    slot.get_or_init(|| regex::Regex::new(&pattern()).expect("power timer pattern"))
}

enum Head {
    Kind(PowerKind),
    /// It might not be about the computer.
    Unclear,
}

/// "Schedule a shutdown", "set a shutdown timer", "plan a restart of my laptop". "A sleep timer" stops music, so it is none.
fn noun_head(h: &str) -> Option<PowerKind> {
    static NOUN: once_cell::sync::OnceCell<regex::Regex> = once_cell::sync::OnceCell::new();
    let noun = regex(&NOUN, || {
        format!("^(?:schedule|plan|set|set up|start|arrange|create|make) (?:a |an |the )?(?:laptop |computer |pc )?(shut ?down|power ?off|restart|reboot)(?: timer)?(?: (?:of|for) (?:my|the|this) {LAPTOP})?$")
    });
    noun.captures(h).map(|c| kind_of(&c[1]))
}

/// "Set a 20 minute shutdown timer", "shutdown timer 20 minutes": the time without its little word.
fn timer_words(t: &str) -> Option<Cmd> {
    static BEHIND: once_cell::sync::OnceCell<regex::Regex> = once_cell::sync::OnceCell::new();
    static BEFORE: once_cell::sync::OnceCell<regex::Regex> = once_cell::sync::OnceCell::new();
    let behind = regex(&BEHIND, || "^(?:(?:set|start|create) )?(?:a |the )?(shut ?down|restart) timer (?:for |of )?(.+)$".to_string());
    let before = regex(&BEFORE, || "^(?:set|start|create) (?:a |an )?(.+) (shut ?down|restart) timer$".to_string());
    let (kind, time) = match (behind.captures(t), before.captures(t)) {
        (Some(c), _) => (kind_of(c.get(1)?.as_str()), c.get(2)?.as_str()),
        (_, Some(c)) => (kind_of(c.get(2)?.as_str()), c.get(1)?.as_str()),
        _ => return None,
    };
    let when = whole_time(&time.split(' ').collect::<Vec<_>>())?;
    Some(Cmd::Set { kind: kind.as_str().to_string(), when: Some(when) })
}

/// The sentence without "every day" or "on Friday". `None` when it says neither.
fn without_repeat(t: &str) -> Option<String> {
    static REPEAT: once_cell::sync::OnceCell<regex::Regex> = once_cell::sync::OnceCell::new();
    let re = regex(&REPEAT, || {
        "(?:^| )(?:(?:every|each) (?:day|night|evening|morning|weekday|week|hour)|daily|(?:on|every|next|this) (?:monday|tuesday|wednesday|thursday|friday|saturday|sunday|weekday|weekend)s?|next week|the day after tomorrow)( |$)".to_string()
    });
    re.is_match(t).then(|| re.replace_all(t, "$1").trim().to_string())
}

/// What the sentence without its time orders. `None` = no power command.
fn head(h: &str, lead: Lead) -> Option<Head> {
    static SUBJECT: once_cell::sync::OnceCell<regex::Regex> = once_cell::sync::OnceCell::new();
    if let Some(k) = noun_head(h) {
        return Some(Head::Kind(k));
    }
    if lead == Lead::For {
        return None; // "lock the computer for 10 minutes" is no time to lock it at
    }
    const WRAPPERS: &[&str] = &["set a timer to ", "set a timer and ", "schedule to ", "plan to ", "make sure to ", "remember to ", "schedule "];
    let h = WRAPPERS.iter().find_map(|p| h.strip_prefix(p)).unwrap_or(h);
    let h = h.strip_suffix(" automatically").unwrap_or(h);
    // "have my laptop shut down", "schedule the laptop to restart", "the laptop should sleep"
    let subject = regex(&SUBJECT, || {
        format!(
            "^(?:(?:have|make|let|get|want|need|tell|i want|i need) (?:the|my|this) {LAPTOP}(?: to)?|(?:the|my|this) {LAPTOP} (?:to|should|must|has to|needs to)) {POWER_VERB}$"
        )
    });
    if let Some(c) = subject.captures(h) {
        return Some(Head::Kind(kind_of(&c[1])));
    }
    if let Some(k) = power_cmd::parse(h) {
        return Some(Head::Kind(k));
    }
    // with a time behind it "shut down" can only be the computer; "turn it off" can be anything
    const CLEAR: &[&str] = &[
        "shut down", "shutdown", "shut everything down", "power off", "power down", "restart", "reboot", "sign out", "sign me out", "log out", "log me out", "log off",
    ];
    match power_cmd::parse_weak(h) {
        Some(k) if CLEAR.contains(&h) => Some(Head::Kind(k)),
        Some(_) => Some(Head::Unclear),
        None => (power_cmd::parse_unclear(h).is_some() || matches!(h, "sleep" | "go to sleep" | "shut down everything")).then_some(Head::Unclear),
    }
}

fn is_cancel(t: &str) -> bool {
    static CANCEL: once_cell::sync::OnceCell<regex::Regex> = once_cell::sync::OnceCell::new();
    static NEGATED: once_cell::sync::OnceCell<regex::Regex> = once_cell::sync::OnceCell::new();
    let time = "(?:\\d{1,2}(?::\\d\\d)?(?: ?[ap]m)? )?";
    if regex(&CANCEL, || {
        format!("^(?:(?:cancel|forget|drop|abort|never ?mind|call off)(?: about)?(?: (?:the|that|this|my|all|all the|any))? {time}(?:(?:planned|scheduled|timed|automatic|laptop|computer|pc) )*{time}{POWER_NOUN}s?|(?:delete|remove|stop|clear|turn off) (?:the|that|this|my) {time}(?:(?:planned|scheduled|timed|automatic) )*(?:shut ?down|restart|reboot))(?: timer)?(?: of (?:the|my) {LAPTOP})?(?: (?:at|for|in) .+)?$")
    })
    .is_match(t)
    {
        return true;
    }
    // "don't restart my laptop at 11" (but "don't shut down before 11" wants it later, see `parse_move`)
    let not = regex(&NEGATED, || "^(?:don't|dont|do not|you don't have to|no need to) (.+)$".to_string());
    not.captures(t).filter(|_| !t.contains(" before ")).is_some_and(|c| match split_time(&c[1]) {
        Some((h, Some(_), lead)) => matches!(head(&h, lead), Some(Head::Kind(_))),
        _ => false,
    })
}

fn is_status(t: &str) -> bool {
    static STATUS: once_cell::sync::OnceCell<regex::Regex> = once_cell::sync::OnceCell::new();
    regex(&STATUS, || {
        format!(
            "^(?:(?:when|at what time|what time) (?:is|does|will|are|do) (?:(?:the|my|a) )?(?:(?:planned|scheduled|next) )?(?:(?:{LAPTOP}|you) (?:going to )?)?(?:be )?(?:shut ?down|shutting down|shut off|turn off|turning off|power off|restart|restarting|go to sleep|sleep)(?: (?:the|my) {LAPTOP})?(?: planned| scheduled| set)?(?: for)?\
             |what(?:'s| is) the (?:shut ?down|restart) time|what(?:'s| is) the time (?:of|for) the (?:shut ?down|restart)\
             |how (?:long|much time|much longer)(?: is left| is there| do i have| have i got)? (?:until|till|before) (?:the |my |you )?(?:{LAPTOP} )?(?:shut ?down|shuts? down|restarts?|sleeps?)(?: (?:the|my) {LAPTOP})?\
             |(?:is|will|are) (?:(?:the|my) {LAPTOP}|you) (?:still )?(?:going to )?(?:be )?(?:shut ?down|shutting down|restart|restarting)(?: (?:the|my) {LAPTOP})?(?: still)?(?: tonight| today| later| soon)\
             |is (?:the|my) {LAPTOP} (?:still )?(?:going to |set to |about to )(?:be )?(?:shut ?down|restart|sleep)\
             |(?:is|do you have|are you holding|is there) (?:a|the|any) (?:(?:planned|scheduled) )?(?:shut ?down|restart)(?: timer)?(?: still)?(?: planned| scheduled| set| on| running)?)$"
        )
    })
    .is_match(t)
}

fn parse_move(t: &str) -> Option<Cmd> {
    static MOVE: once_cell::sync::OnceCell<regex::Regex> = once_cell::sync::OnceCell::new();
    // "don't shut down my laptop before 11", "don't shut down until 11"
    for (word, not) in [" before ", " until ", " till "].iter().flat_map(|w| ["don't ", "dont ", "do not "].map(|n| (w, n))) {
        if let Some((order, time)) = t.strip_prefix(not).and_then(|rest| rest.split_once(word)) {
            head(order, Lead::Plain)?;
            return Some(Cmd::Move { when: Some(whole_time(&time.split(' ').collect::<Vec<_>>())?) });
        }
    }
    let c = regex(&MOVE, || {
        format!("^(make|move|change|set|push|push back|postpone|delay|snooze|reschedule|extend|bring|shift) (?:the time (?:of|for) )?(?:the|my|that) (?:(?:planned|scheduled) )?(?:(?:laptop|computer|pc) )?{POWER_NOUN}(?: timer)?(?: back)?(?: (.+))?$")
    })
    .captures(t)?;
    let later = matches!(&c[1], "push" | "push back" | "postpone" | "delay" | "snooze" | "extend" | "shift");
    let Some(rest) = c.get(3).map(|m| m.as_str()) else {
        return matches!(&c[1], "move" | "push back" | "postpone" | "delay" | "snooze" | "reschedule").then_some(Cmd::Move { when: None });
    };
    let w: Vec<&str> = rest.split(' ').collect();
    // "by half an hour", "half an hour", "for another 20 minutes"; "make the shutdown 20 minutes later"
    if let Some(secs) = more_time(&w).filter(|_| later || w.last() == Some(&"later")) {
        return Some(Cmd::Delay { secs });
    }
    // "to 11 pm", "until tomorrow at 7", "at 11 pm", "11 pm"
    let when = whole_time(if matches!(w[0], "to" | "until" | "till") { &w[1..] } else { &w })?;
    match &c[1] {
        // "set the shutdown to 10 pm" may be the first word about it
        "set" | "make" => Some(Cmd::Set { kind: kind_of(&c[2]).as_str().to_string(), when: Some(when) }),
        _ => Some(Cmd::Move { when: Some(when) }),
    }
}

/// "By ten minutes", "another half hour", "ten more minutes", "20 minutes later": how much later, in seconds.
fn more_time(w: &[&str]) -> Option<u32> {
    let w: Vec<&str> = w.iter().copied().skip_while(|x| matches!(*x, "by" | "for" | "another")).filter(|x| *x != "more").collect();
    parse_duration(&w).filter(|(_, n)| matches!(w[*n..], [] | ["later"])).map(|(secs, _)| secs)
}

/// `w` is a time and nothing else: "at 11 pm", or without its little word "11 pm", "20 minutes".
fn whole_time(w: &[&str]) -> Option<When> {
    let with = |lead: Option<&'static str>| -> Vec<&str> { lead.into_iter().chain(w.iter().copied()).collect() };
    [with(None), with(Some("at")), with(Some("in"))].iter().find_map(|w| time_at(w).filter(|(_, n, _)| *n == w.len()).map(|(when, ..)| when))
}

/// A power command for a set time, or a request about one. The whole sentence has to be that. Pure.
pub fn parse(text: &str) -> Option<Cmd> {
    let t = clean(text);
    // the short forms ("cancel the shutdown") are `power_plan`'s, which hands them on to `about_every_plan`
    if crate::power_plan::parse_command(text).is_some() {
        return None;
    }
    if is_cancel(&t) {
        return Some(Cmd::Cancel);
    }
    if is_status(&t) {
        return Some(Cmd::Status);
    }
    if let Some(once) = without_repeat(&t) {
        return matches!(parse(&once), Some(Cmd::Set { .. })).then_some(Cmd::NotOnce);
    }
    if let Some(cmd) = parse_move(&t).or_else(|| timer_words(&t)) {
        return Some(cmd);
    }
    if let Some(kind) = noun_head(&t) {
        return Some(Cmd::Set { kind: kind.as_str().to_string(), when: None });
    }
    let (h, when, lead) = split_time(&t)?;
    match head(&h, lead)? {
        Head::Kind(k) => Some(Cmd::Set { kind: k.as_str().to_string(), when }),
        Head::Unclear => Some(Cmd::Unclear),
    }
}

/// Right after NEXUS spoke of the plan, the short words that can only mean it: "cancel that", "make it 11 pm", "give me ten
/// more minutes". Pure.
fn parse_followup(text: &str) -> Option<Cmd> {
    let t = clean(text);
    if matches!(t.as_str(), "cancel" | "cancel that" | "cancel it" | "never mind" | "nevermind" | "forget it" | "forget that" | "undo that" | "don't do that") {
        return Some(Cmd::Cancel);
    }
    let later = ["delay it ", "delay that ", "postpone it ", "postpone that ", "snooze it ", "snooze ", "push it back ", "give me ", "i need "];
    let (asked, rest) = later.iter().find_map(|p| t.strip_prefix(p)).map_or((false, t.as_str()), |rest| (true, rest));
    let w: Vec<&str> = rest.split(' ').collect();
    // "ten minutes" alone is no request for more of them
    let more = w.contains(&"more") || w[0] == "another" || asked && !t.starts_with("give me ") && !t.starts_with("i need ");
    if let Some(secs) = more_time(&w).filter(|_| more) {
        return Some(Cmd::Delay { secs });
    }
    let rest = ["make it ", "make that ", "change it to ", "change that to ", "i meant ", "i said "].iter().find_map(|p| t.strip_prefix(p))?;
    let w: Vec<&str> = rest.strip_suffix(" instead").unwrap_or(rest).split(' ').collect();
    let when = whole_time(&w)?;
    Some(Cmd::Move { when: Some(when) })
}

// ── the plan and its words ──────────────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Plan {
    kind: PowerKind,
    at_ms: i64,
    /// When this time was agreed.
    set_ms: i64,
    /// Changes with every new time, so a running countdown for the old one ends.
    id: u64,
}

fn noun(kind: PowerKind) -> &'static str {
    match kind {
        PowerKind::Shutdown | PowerKind::Hibernate => "shutdown",
        PowerKind::Restart => "restart",
        PowerKind::Sleep => "sleep",
        PowerKind::Lock => "lock",
        PowerKind::SignOut => "sign out",
    }
}

/// "at 10 PM", "tomorrow at 7 AM", "at midnight" (the coming one: "tomorrow at 12 AM" would leave everyone guessing).
fn at_phrase(at_ms: i64, now_ms: i64) -> String {
    let clock = match clock_of_ms(at_ms).as_str() {
        "12 AM" => return "at midnight".to_string(),
        "12 PM" => "noon".to_string(),
        other => other.to_string(),
    };
    use chrono::TimeZone;
    let day = |ms| chrono::Local.timestamp_millis_opt(ms).single().map(|d| d.date_naive());
    let other_day = match day(at_ms).cmp(&day(now_ms)) {
        std::cmp::Ordering::Less => "yesterday ",
        std::cmp::Ordering::Equal => "",
        std::cmp::Ordering::Greater => "tomorrow ",
    };
    format!("{other_day}at {clock}")
}

/// "20 minutes", "2 hours 5 minutes".
fn left(at_ms: i64, now_ms: i64) -> String {
    let secs = ((at_ms - now_ms).max(0) + 999) / 1000;
    // nobody wants the seconds of an hour
    let secs = if secs >= 300 { (secs + 30) / 60 * 60 } else { secs };
    duration_phrase(secs as u32)
}

/// The instant that was meant, or what to say instead. Pure.
fn resolve(when: When, now: chrono::DateTime<chrono::Local>) -> Result<i64, String> {
    let now_ms = now.timestamp_millis();
    let r = resolve_when(now, when.in_secs, when.at_min, when.ambiguous, when.tomorrow)
        .map(|r| r.epoch_ms)
        .map_err(|e| if e.contains("week") { too_far() } else { "I couldn't work out that time, sir. Nothing is planned.".to_string() })?;
    if r - now_ms > MAX_AHEAD_MS {
        return Err(too_far());
    }
    Ok(r.max(now_ms + MIN_LEAD_MS))
}

fn too_far() -> String {
    "I can only plan that up to 24 hours ahead, sir. Nothing is planned.".to_string()
}

const ASK_TIME: &str = "At what time, sir? Say the whole thing, for example: shut down the laptop at 10 PM, or in 30 minutes.";
const ASK_WHAT: &str = "I'm not sure you mean the laptop, sir, so nothing is planned. Say for example: shut down the laptop in 30 minutes.";
const ONLY_ONCE: &str = "I can only plan one time within the next 24 hours, sir. Nothing is planned.";
const NO_PLAN: &str = "Nothing is planned for a set time, sir.";

/// What NEXUS answers when the plan is made or moved.
fn set_line(p: &Plan, before: Option<&Plan>, in_secs: bool) -> String {
    let does = action_words(p.kind);
    let lead = p.at_ms - p.set_ms;
    if lead <= SHORT_LEAD_MS {
        return format!("Okay, sir. I'll {does} in {}. Say cancel to stop me.", left(p.at_ms, p.set_ms));
    }
    let when = if in_secs { format!("in {}, {}", left(p.at_ms, p.set_ms), at_phrase(p.at_ms, p.set_ms)) } else { at_phrase(p.at_ms, p.set_ms) };
    match before {
        Some(b) if b.kind == p.kind => format!("Changed, sir. I'll {does} {when}, not {}.", at_phrase(b.at_ms, p.set_ms)),
        Some(b) => format!("Changed, sir. I'll {does} {when}. The {} {} is off.", noun(b.kind), at_phrase(b.at_ms, p.set_ms)),
        None => format!("Okay, sir. I'll {does} {when}. Say cancel the {} to stop it.", noun(p.kind)),
    }
}

fn status_line(p: &Plan, now_ms: i64) -> String {
    if now_ms >= p.at_ms {
        return format!("The {} was due {}, sir. I'll ask you as soon as nothing is in the way.", noun(p.kind), at_phrase(p.at_ms, now_ms));
    }
    format!("I'll {} {}, sir. That's in {}.", action_words(p.kind), at_phrase(p.at_ms, now_ms), left(p.at_ms, now_ms))
}

fn cancelled_line(p: &Plan, now_ms: i64) -> String {
    format!("Done, sir. The {} {} is cancelled.", noun(p.kind), at_phrase(p.at_ms, now_ms))
}

/// "Claude Code is still working." for the announcement; empty when nobody is.
fn still_working(agents: &[String]) -> String {
    match agents {
        [] => String::new(),
        [one] => format!(" {one} is still working."),
        many => format!(" {} are still working.", many.join(" and ")),
    }
}

fn notice_line(p: &Plan, now_ms: i64, agents: &[String]) -> String {
    let secs = ((p.at_ms - now_ms + 999) / 1000).max(1) as u32;
    format!("It's time, sir.{} I'll {} in {}. Say cancel to stop me.", still_working(agents), action_words(p.kind), duration_phrase(secs))
}

fn heads_up_line(p: &Plan, agents: &[String]) -> String {
    format!("Sir, I'll {} in 5 minutes. Please save your work.{} Say cancel the {}, or give me ten more minutes.", action_words(p.kind), still_working(agents), noun(p.kind))
}

fn ask_line(p: &Plan, why: Why, now_ms: i64) -> String {
    let when = at_phrase(p.at_ms, now_ms);
    let reason = match why {
        Why::Missed => format!("The laptop was asleep when the {} was due {when}, sir.", noun(p.kind)),
        Why::InTheWay => format!("The {} was due {when}, sir, but you were busy, so I waited.", noun(p.kind)),
    };
    format!("{reason} Shall I {} now?", action_words(p.kind))
}

// ── what happens, second by second ──────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Why {
    Missed,
    InTheWay,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    Wait,
    /// Five minutes left.
    HeadsUp,
    /// Cancellable from now on. `speak`: false when the answer just given said it already.
    Countdown { speak: bool },
    Fire,
    /// Drop the plan and ask.
    Ask(Why),
    /// Cancelled, or not allowed any more: drop the plan.
    End,
}

#[derive(Debug, Clone, Copy)]
struct Obs {
    now_ms: i64,
    /// "Cancel" was heard since the countdown began.
    cancelled: bool,
    /// A meeting, or a task NEXUS is carrying out.
    busy: bool,
    /// The `powerCommands` setting.
    allowed: bool,
}

#[derive(Debug, Default)]
struct Engine {
    id: u64,
    heads_up: bool,
    /// The countdown runs until this moment.
    fires_at: Option<i64>,
    /// The time came while something was in the way.
    held: bool,
    last_ms: Option<i64>,
}

impl Engine {
    fn step(&mut self, p: &Plan, o: &Obs) -> Step {
        if self.id != p.id {
            *self = Engine { id: p.id, ..Engine::default() };
        }
        // the loop looks every second: a long gap means the laptop slept through it
        let slept = self.last_ms.is_some_and(|l| o.now_ms - l > LATE_MS);
        self.last_ms = Some(o.now_ms);
        let left = p.at_ms - o.now_ms;
        if let Some(fires_at) = self.fires_at {
            return if o.cancelled || !o.allowed {
                Step::End
            } else if o.busy {
                self.fires_at = None;
                self.held = true;
                Step::Wait
            } else if slept || o.now_ms > fires_at + LATE_MS {
                Step::Ask(Why::Missed)
            } else if o.now_ms >= fires_at {
                Step::Fire
            } else {
                Step::Wait
            };
        }
        if self.held {
            return if o.busy { Step::Wait } else { Step::Ask(Why::InTheWay) };
        }
        if left < -LATE_MS || (slept && left <= 0) {
            return Step::Ask(Why::Missed);
        }
        if left <= NOTICE_MS || p.at_ms - p.set_ms <= SHORT_LEAD_MS {
            if !o.allowed {
                return Step::End;
            }
            if o.busy {
                self.held = left <= 0;
                return Step::Wait;
            }
            let short = p.at_ms - p.set_ms <= SHORT_LEAD_MS;
            // announced late: the full notice still counts from now
            self.fires_at = Some(if short { p.at_ms } else { p.at_ms.max(o.now_ms + NOTICE_MS / 2) });
            return Step::Countdown { speak: !short };
        }
        if !self.heads_up && left <= HEADS_UP_MS {
            self.heads_up = true;
            if p.kind != PowerKind::Lock && p.at_ms - p.set_ms >= HEADS_UP_LEAD_MS && left > HEADS_UP_MS - LATE_MS {
                return Step::HeadsUp;
            }
        }
        Step::Wait
    }
}

/// Worth keeping the laptop from dozing off by itself: it would sleep through its own shutdown.
fn keep_up(p: &Plan, now_ms: i64) -> bool {
    p.kind.ends_session() && (0..=KEEP_UP_MS).contains(&(p.at_ms - now_ms))
}

// ── state ───────────────────────────────────────────────────────────────────

struct Held {
    plan: Option<Plan>,
    /// The loop runs.
    running: bool,
    /// The countdown runs.
    counting: bool,
    next_id: u64,
    /// When NEXUS last spoke of the plan.
    said_ms: i64,
}

static HELD: Mutex<Held> = Mutex::new(Held { plan: None, running: false, counting: false, next_id: 1, said_ms: 0 });

fn held() -> std::sync::MutexGuard<'static, Held> {
    HELD.lock().unwrap_or_else(|e| e.into_inner())
}

impl Held {
    /// A new plan or a new time. Returns the plan and what was held before.
    fn set(&mut self, kind: PowerKind, at_ms: i64, now_ms: i64) -> (Plan, Option<Plan>) {
        let plan = Plan { kind, at_ms, set_ms: now_ms, id: self.next_id };
        self.next_id += 1;
        (self.counting, self.said_ms) = (false, now_ms);
        (plan, self.plan.replace(plan))
    }
}

/// Do what was asked with the held plan; the line to say. Pure apart from `held`.
fn apply(held: &mut Held, cmd: &Cmd, now: chrono::DateTime<chrono::Local>) -> String {
    let now_ms = now.timestamp_millis();
    match cmd {
        Cmd::Unclear => ASK_WHAT.to_string(),
        Cmd::NotOnce => match held.plan {
            Some(p) => ONLY_ONCE.replace("Nothing is planned.", &format!("The {} stays {}.", noun(p.kind), at_phrase(p.at_ms, now_ms))),
            None => ONLY_ONCE.to_string(),
        },
        Cmd::Set { when: None, .. } => ASK_TIME.to_string(),
        Cmd::Set { kind, when: Some(when) } => {
            let Some(kind) = PowerKind::from_str(kind) else { return ASK_WHAT.to_string() };
            match resolve(*when, now) {
                Err(line) => line,
                Ok(at) => {
                    let (plan, before) = held.set(kind, at, now_ms);
                    set_line(&plan, before.as_ref(), when.in_secs.is_some())
                }
            }
        }
        Cmd::Status => held.plan.map_or(NO_PLAN.to_string(), |p| status_line(&p, now_ms)),
        Cmd::Cancel => match held.plan.take() {
            Some(p) => cancelled_line(&p, now_ms),
            None => format!("{NO_PLAN} The laptop stays on."),
        },
        Cmd::Move { when } => {
            let Some(p) = held.plan else { return NO_PLAN.to_string() };
            let Some(when) = when else { return format!("To what time, sir? It's set for {}.", at_phrase(p.at_ms, now_ms).trim_start_matches("at ")) };
            match resolve(*when, now) {
                Err(line) => line.replace("Nothing is planned.", &format!("It stays {}.", at_phrase(p.at_ms, now_ms))),
                Ok(at) => {
                    let (plan, before) = held.set(p.kind, at, now_ms);
                    set_line(&plan, before.as_ref(), when.in_secs.is_some())
                }
            }
        }
        Cmd::Delay { secs } => {
            let Some(p) = held.plan else { return NO_PLAN.to_string() };
            let at = p.at_ms.max(now_ms) + i64::from(*secs) * 1000;
            if at - now_ms > MAX_AHEAD_MS {
                return too_far().replace("Nothing is planned.", &format!("It stays {}.", at_phrase(p.at_ms, now_ms)));
            }
            let (plan, before) = held.set(p.kind, at, now_ms);
            set_line(&plan, before.as_ref(), false)
        }
    }
}

/// A command about "the shutdown" (`power_plan`) when the timed one is meant, or meant too. `None` = nothing here to say.
/// `agent_plan`: a plan that waits for a coding agent is held as well.
fn apply_plan_command(held: &mut Held, cmd: &PlanCommand, agent_plan: bool, now_ms: i64) -> Option<String> {
    let p = held.plan?;
    match cmd {
        PlanCommand::Cancel => {
            held.plan = None;
            Some(cancelled_line(&p, now_ms))
        }
        PlanCommand::Status => Some(status_line(&p, now_ms)),
        _ if agent_plan => None,
        PlanCommand::NotifyOnly => {
            held.plan = None;
            Some(cancelled_line(&p, now_ms))
        }
        PlanCommand::EvenIfFails => Some(status_line(&p, now_ms)),
        PlanCommand::SetKind(k) => {
            held.set(*k, p.at_ms, p.set_ms);
            let plan = Plan { kind: *k, ..p };
            Some(format!("Changed, sir. I'll {} {}.", action_words(plan.kind), at_phrase(plan.at_ms, now_ms)))
        }
        PlanCommand::SetMode(_) | PlanCommand::ModeStatus => None,
    }
}

/// The card on the agent island: the plan that will really happen comes first.
fn pick_card(agent: Option<Card>, timed: Option<Card>) -> (Option<Card>, bool) {
    match (agent, timed) {
        (Some(a), _) if a.armed => (Some(a), false),
        (_, Some(t)) => (Some(t), true),
        (a, None) => (a, false),
    }
}

fn timed_card(p: &Plan, now_ms: i64) -> Card {
    let does = match p.kind {
        PowerKind::Shutdown => "Shuts down",
        PowerKind::Restart => "Restarts",
        PowerKind::Sleep => "Sleeps",
        PowerKind::Hibernate => "Hibernates",
        PowerKind::Lock => "Locks",
        PowerKind::SignOut => "Signs out",
    };
    Card { text: format!("{does} {}", at_phrase(p.at_ms, now_ms)), armed: true }
}

// ── the app around it ───────────────────────────────────────────────────────

use crate::google::types::AlertUrgency;
use crate::orchestrator::{install_new_request, say_and_finish, ProcessResult, Subsystem};
use tauri::{AppHandle, Manager, Runtime};

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

fn allowed<R: Runtime>(app: &AppHandle<R>) -> bool {
    app.path().app_data_dir().map_or(true, |d| crate::memcore::flag(&d, "powerCommands", true))
}

const CHIP: &str = "power_timer";

/// The countdown chip on the stage, and the loop.
fn follow<R: Runtime>(app: &AppHandle<R>, spoken: &str) {
    let (plan, start) = {
        let mut h = held();
        let start = h.plan.is_some() && !h.running;
        h.running |= start;
        (h.plan, start)
    };
    match plan {
        Some(p) => {
            let mut title = action_words(p.kind).replace("your", "the");
            title[..1].make_ascii_uppercase();
            let ev = crate::reminder::ReminderEvent {
                id: CHIP.to_string(),
                kind: "timer".to_string(),
                alert: title.clone(),
                title,
                at_ms: p.at_ms,
                spoken: spoken.to_string(),
                source: "power".to_string(),
                display: Default::default(),
            };
            if let Err(e) = crate::reminder::announce(app, ev) {
                tracing::warn!("power timer: the countdown is not shown: {e}");
            }
        }
        None => {
            crate::reminder::cancel(app, CHIP);
        }
    }
    if start {
        let app = app.clone();
        tauri::async_runtime::spawn(run_loop(app));
    }
}

/// Carry out a spoken command and return the line to say.
pub(crate) fn command<R: Runtime>(app: &AppHandle<R>, cmd: &Cmd) -> String {
    if matches!(cmd, Cmd::Set { .. } | Cmd::Move { .. } | Cmd::Delay { .. }) && !allowed(app) {
        return "Power commands are switched off, sir.".to_string();
    }
    let (line, changed) = {
        let mut h = held();
        let before = h.plan;
        (apply(&mut h, cmd, chrono::Local::now()), h.plan != before)
    };
    println!("[POWER-TIMER] {cmd:?}: {line}");
    if changed {
        follow(app, &line);
    }
    line
}

/// The spoken entry point. Cancelling and asking are about every shutdown that is held, also one that waits for an agent.
pub(crate) async fn run<R: Runtime>(app: AppHandle<R>, cmd: Cmd) -> Result<ProcessResult, String> {
    let (request_id, _) = install_new_request(Subsystem::LocalCommand);
    let other = match cmd {
        Cmd::Cancel => Some(PlanCommand::Cancel),
        Cmd::Status => Some(PlanCommand::Status),
        _ => None,
    };
    let line = match other {
        Some(c) if crate::power_plan::current().is_some() => about_every_plan(&app, &c),
        _ => command(&app, &cmd),
    };
    say_and_finish(&app, request_id, line)
}

/// "Cancel the shutdown", "is the shutdown still planned": both kinds of plan, in one answer.
pub(crate) fn about_every_plan<R: Runtime>(app: &AppHandle<R>, cmd: &PlanCommand) -> String {
    let agent_plan = crate::power_plan::current().is_some();
    let timed = apply_plan_command(&mut held(), cmd, agent_plan, now_ms());
    if timed.is_some() && *cmd != PlanCommand::Status {
        println!("[POWER-TIMER] {cmd:?}");
        follow(app, "");
    }
    match timed {
        Some(line) if !agent_plan => line,
        Some(line) => {
            let agents = crate::power_plan::run(cmd, crate::watch_runner::read_mode(app));
            format!("{agents} {}", line.trim_start_matches("Done, sir. "))
        }
        None => crate::power_plan::run(cmd, crate::watch_runner::read_mode(app)),
    }
}

/// The short words right after NEXUS spoke of the plan ("cancel that", "make it 11 pm", "ten more minutes").
pub(crate) fn followup(text: &str) -> Option<Cmd> {
    let said_ms = {
        let h = held();
        h.plan?;
        h.said_ms
    };
    (now_ms() - said_ms <= JUST_SAID_MS).then(|| parse_followup(text)).flatten()
}

/// "Cancel" stopped a countdown. If it was this one the plan is over; if it was another, the owner must hear that this
/// one still stands.
pub(crate) fn countdown_cancelled<R: Runtime>(app: &AppHandle<R>) -> String {
    let (over, plan) = {
        let mut h = held();
        let over = h.counting;
        if over {
            h.plan = None;
        }
        (over, h.plan)
    };
    if over {
        follow(app, "");
    }
    plan.map_or(String::new(), |p| format!(" The {} {} still stands.", noun(p.kind), at_phrase(p.at_ms, now_ms())))
}

/// The card of the plan the agent island shows.
pub(crate) fn card(setting: crate::power_plan::WatchPowerMode) -> Option<Card> {
    let timed = held().plan.map(|p| timed_card(&p, now_ms()));
    pick_card(crate::power_plan::card(setting), timed).0
}

/// The cancel button on that card drops the plan it shows, and only that one.
pub(crate) fn cancel_shown<R: Runtime>(app: &AppHandle<R>) {
    let timed = held().plan.map(|p| timed_card(&p, now_ms()));
    if pick_card(crate::power_plan::card(crate::watch_runner::read_mode(app)), timed).1 {
        held().plan = None;
        follow(app, "");
    } else {
        crate::power_plan::clear();
    }
}

/// Windows counts its idle time from now again. Without ES_CONTINUOUS nothing stays set, and the display may still go off.
fn stay_up() {
    #[cfg(target_os = "windows")]
    if !crate::quiet::on() {
        use windows::Win32::System::Power::{SetThreadExecutionState, ES_SYSTEM_REQUIRED};
        // SAFETY: plain Win32 call with no pointers.
        unsafe { SetThreadExecutionState(ES_SYSTEM_REQUIRED) };
    }
}

/// If the loop ever panics, the next plan must be able to start it again.
struct LoopGuard;
impl Drop for LoopGuard {
    fn drop(&mut self) {
        if std::thread::panicking() {
            let mut h = held();
            (h.plan, h.running, h.counting) = (None, false, false);
        }
    }
}

async fn run_loop<R: Runtime>(app: AppHandle<R>) {
    let _guard = LoopGuard;
    let mut engine = Engine::default();
    // (plan, generation of the cancel window, cancels heard when it opened)
    let mut window: Option<(u64, u64, u64)> = None;
    let mut looks = 0u32;
    loop {
        let plan = {
            let mut h = held();
            h.running = h.plan.is_some();
            h.plan
        };
        // cancelled, moved or finished: its cancel window closes with it
        if let Some((_, generation, _)) = window.filter(|(id, ..)| plan.map(|p| p.id) != Some(*id)) {
            power_cmd::finish(generation);
            window = None;
        }
        let Some(plan) = plan else { break };
        let now = now_ms();
        let obs = Obs {
            now_ms: now,
            cancelled: window.is_some_and(|(.., at)| power_cmd::cancel_count() > at),
            busy: crate::orchestrator::shutdown_blocker(&app).is_some(),
            allowed: allowed(&app),
        };
        let step = engine.step(&plan, &obs);
        if step != Step::Wait {
            println!("[POWER-TIMER] {} {}: {step:?}", plan.kind.as_str(), at_phrase(plan.at_ms, now));
        }
        match step {
            Step::Wait => {
                if engine.fires_at.is_none() {
                    held().counting = false;
                    if let Some((_, generation, _)) = window.take() {
                        power_cmd::finish(generation);
                    }
                }
            }
            Step::HeadsUp => {
                let line = heads_up_line(&plan, &crate::battery_guard::working_agents());
                held().said_ms = now;
                crate::proactive_policy::submit(&app, format!("power_timer_{now}"), line, AlertUrgency::High);
            }
            Step::Countdown { speak } => {
                let cancels = power_cmd::cancel_count();
                window = Some((plan.id, power_cmd::begin(), cancels));
                {
                    let mut h = held();
                    (h.counting, h.said_ms) = (true, now);
                }
                if speak {
                    let mut said = plan;
                    said.at_ms = engine.fires_at.unwrap_or(plan.at_ms);
                    crate::orchestrator::speak_unprompted(&app, notice_line(&said, now, &crate::battery_guard::working_agents()));
                }
            }
            Step::Fire => {
                if !take(plan.id) {
                    continue; // cancelled a moment ago
                }
                crate::reminder::cancel(&app, CHIP);
                let (_, generation, before) = window.take().unwrap_or_default();
                if !plan.kind.ends_session() {
                    // nothing to close or to note, and it was announced: no second countdown (sleep returns on waking up)
                    power_cmd::finish(generation);
                    let done = tauri::async_runtime::spawn_blocking(move || power_cmd::execute_now(plan.kind)).await;
                    if !matches!(done, Ok(Ok(()))) {
                        tracing::error!("power timer: {} failed: {done:?}", plan.kind.as_str());
                        crate::orchestrator::speak_unprompted(&app, format!("I couldn't {}, sir.", action_words(plan.kind)));
                    }
                    continue;
                }
                // the cancel window stays open while `start_power` notes what is open; from then on it has its own
                let line = crate::orchestrator::start_power(&app, plan.kind).await;
                if power_cmd::cancel_count() > before {
                    power_cmd::cancel();
                    println!("[POWER-TIMER] cancelled at the last moment");
                } else {
                    crate::orchestrator::speak_unprompted(&app, line);
                }
            }
            Step::Ask(why) => {
                if take(plan.id) {
                    crate::reminder::cancel(&app, CHIP);
                    crate::memcore::offer::set(crate::memcore::offer::Offer::Power { kind: plan.kind.as_str().to_string() }, false);
                    crate::proactive_policy::submit(&app, format!("sentinel_offer_power_timer_{now}"), ask_line(&plan, why, now), AlertUrgency::High);
                }
            }
            Step::End => {
                if take(plan.id) {
                    crate::reminder::cancel(&app, CHIP);
                    if !obs.allowed {
                        let line = format!("Power commands are switched off, sir, so I left out the {} that was planned.", noun(plan.kind));
                        crate::proactive_policy::submit(&app, format!("power_timer_{now}"), line, AlertUrgency::High);
                    }
                }
            }
        }
        looks += 1;
        if looks % 30 == 1 && keep_up(&plan, now) {
            stay_up();
        }
        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
    }
}

/// Take the plan with this id out. False when it was cancelled or changed meanwhile.
fn take(id: u64) -> bool {
    let mut h = held();
    if h.plan.is_none_or(|p| p.id != id) {
        return false;
    }
    (h.plan, h.counting) = (None, false);
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn at(h: u32, m: u32) -> chrono::DateTime<chrono::Local> {
        chrono::Local.with_ymd_and_hms(2026, 11, 14, h, m, 0).unwrap()
    }
    fn none() -> Held {
        Held { plan: None, running: false, counting: false, next_id: 1, said_ms: 0 }
    }
    /// The answer to a sentence said at this moment, through the grammar the app uses.
    fn say(h: &mut Held, now: chrono::DateTime<chrono::Local>, text: &str) -> String {
        apply(h, &parse(text).unwrap_or_else(|| panic!("not understood: {text}")), now)
    }
    /// (kind, minutes from `now`) of the plan a sentence makes.
    fn plan_of(now: chrono::DateTime<chrono::Local>, text: &str) -> (PowerKind, i64) {
        let mut h = none();
        let line = say(&mut h, now, text);
        let p = h.plan.unwrap_or_else(|| panic!("no plan from {text}: {line}"));
        (p.kind, (p.at_ms - now.timestamp_millis()) / 60_000)
    }

    #[test]
    fn many_wordings_make_the_same_plan() {
        use PowerKind::*;
        // said at 9 PM
        for (text, kind, mins) in [
            ("shut down my laptop at 10 pm", Shutdown, 60),
            ("Nexus, shut down the laptop at 10 p.m.", Shutdown, 60),
            ("Shut down the PC at 10:30 PM, please.", Shutdown, 90),
            ("can you turn off my computer at 10 30 pm", Shutdown, 90),
            ("power off the laptop at 22:15", Shutdown, 75),
            ("switch the laptop off at ten", Shutdown, 60),
            ("turn my computer off at half past ten tonight", Shutdown, 90),
            ("shut down at quarter to eleven", Shutdown, 105),
            ("shut down tonight at 11", Shutdown, 120),
            ("shut down my laptop at 11 tonight", Shutdown, 120),
            ("shut down my laptop at 12 tonight", Shutdown, 180),
            ("shut down my laptop at midnight", Shutdown, 180),
            ("shut down the laptop at 11 at night", Shutdown, 120),
            ("shut down the computer by 11 pm", Shutdown, 120),
            ("shut down my laptop around 11 pm", Shutdown, 120),
            ("shut down my laptop when it's 11 pm", Shutdown, 120),
            ("once it's 11 pm shut down my laptop", Shutdown, 120),
            ("shut down my laptop after 11 pm", Shutdown, 120),
            ("shut down the laptop in ten minutes", Shutdown, 10),
            ("Turn off my computer in half an hour.", Shutdown, 30),
            ("shut down in 5 minutes", Shutdown, 5),
            ("shutdown in an hour and a half", Shutdown, 90),
            ("shut down the laptop in about 20 minutes", Shutdown, 20),
            ("shut down my laptop after 30 minutes", Shutdown, 30),
            ("after 30 minutes shut down my laptop", Shutdown, 30),
            ("in 30 minutes, please shut down my laptop", Shutdown, 30),
            ("shut down my laptop 20 minutes from now", Shutdown, 20),
            ("20 minutes from now shut down my laptop", Shutdown, 20),
            ("at 11 pm restart the pc", Restart, 120),
            ("tonight at 11 shut down the pc", Shutdown, 120),
            ("i want you to shut down my laptop in 1 hour", Shutdown, 60),
            ("schedule a shutdown for 10 pm", Shutdown, 60),
            ("schedule a shutdown at 10 pm", Shutdown, 60),
            ("set a shutdown timer for 45 minutes", Shutdown, 45),
            ("set the shutdown to 10 pm", Shutdown, 60),
            ("plan a restart of my laptop in 2 hours", Restart, 120),
            ("schedule the laptop to shut down at 11 pm", Shutdown, 120),
            ("have my laptop shut down at 11 pm", Shutdown, 120),
            ("i want my laptop to turn off at 11 pm", Shutdown, 120),
            ("my laptop should go to sleep in 30 minutes", Sleep, 30),
            ("set a timer to shut down the laptop in 30 minutes", Shutdown, 30),
            ("set a timer for 30 minutes and then shut down my laptop", Shutdown, 30),
            ("restart the pc at 11 pm", Restart, 120),
            ("reboot in 15 minutes", Restart, 15),
            ("put the laptop to sleep at 11 pm", Sleep, 120),
            ("lock my computer in 5 minutes", Lock, 5),
            ("lock the screen in 5 minutes", Lock, 5),
            ("sign me out of windows in 10 minutes", SignOut, 10),
            ("log out in 10 minutes", SignOut, 10),
            ("make the laptop sleep in 10 minutes", Sleep, 10),
            ("shut down the laptop in half hour", Shutdown, 30),
            ("shut down the laptop in an hour's time", Shutdown, 60),
            ("shut down my laptop at 1030 pm", Shutdown, 90),
            ("shut down my laptop at 10 pm sharp", Shutdown, 60),
            ("shut down my laptop within ten minutes", Shutdown, 10),
            ("shut down my laptop before 11 pm", Shutdown, 120),
            ("shut down one hour later", Shutdown, 60),
            ("wait 10 minutes and shut down the laptop", Shutdown, 10),
            ("give me 10 minutes and then shut down the laptop", Shutdown, 10),
            ("automatically shut down my laptop at 10 pm", Shutdown, 60),
            ("shut down my laptop automatically at 10 pm", Shutdown, 60),
            ("auto shutdown at 11 pm", Shutdown, 120),
            ("set shutdown timer 20 minutes", Shutdown, 20),
            ("set a 20 minute shutdown timer", Shutdown, 20),
            ("shutdown timer for 20 minutes", Shutdown, 20),
            // speech-to-text
            ("turn of my laptop at 10 pm", Shutdown, 60),
            ("set down my laptop in ten minutes", Shutdown, 10),
            // the next one that comes
            ("shut down the laptop at 8", Shutdown, 11 * 60),
            ("shut down the laptop tomorrow at 7 am", Shutdown, 10 * 60),
            ("shut down the laptop tomorrow morning at 7", Shutdown, 10 * 60),
            ("shut down the laptop at 7 tomorrow morning", Shutdown, 10 * 60),
            ("shut down the laptop at 7 in the morning", Shutdown, 10 * 60),
        ] {
            assert_eq!(plan_of(at(21, 0), text), (kind, mins), "{text}");
            // and nothing in front of this grammar takes the sentence, or does it at once
            match crate::intent_parser::parse_deterministic(text).map(|r| r.intent) {
                Some(crate::intent_parser::ParsedIntent::TimedPower { cmd }) => assert_eq!(Some(cmd), parse(text), "{text}"),
                other => panic!("{text}: {other:?}"),
            }
        }
    }

    #[test]
    fn sentences_that_are_something_else_stay_what_they_are() {
        for t in [
            "shut down my laptop", "shut down my laptop now", "shut down my laptop tonight", "restart the computer", "lock my laptop",
            "remind me to shut down the laptop at 10 pm", "remind me in ten minutes", "remind me to restart the pc in 20 minutes",
            "set a timer for 10 minutes", "set a timer for 10 minutes for the tea", "set a sleep timer for 30 minutes",
            "turn off the lights at ten", "close chrome in ten minutes", "shut down notepad at 10 pm", "shut down the server at 10 pm",
            "what happens in ten minutes", "what is the time in 10 minutes", "why did my laptop shut down at 10 pm", "my laptop shut down at 10 pm",
            "how do i shut down my laptop at 10 pm", "did you shut down my laptop at 10 pm",
            "when claude finishes shut down the laptop", "shut down the laptop when codex is done", "in 10 minutes when claude is done shut down the laptop",
            "when the battery is under 5 percent shut down the laptop", "lock the computer for 10 minutes", "shut down the laptop after 10",
            "meet me at 10 pm", "play music at 10 pm", "cancel the meeting at 10 pm", "cancel the timer", "cancel my reminder", "will my laptop shut down if i close the lid", "is the laptop on", "move the meeting to 11 pm",
            "delay the email by ten minutes", "set the volume to 10", "unlock the phone at 10", "open the lock screen settings",
            "is there a meeting at 10", "when is the meeting", "when will the build finish", "how long until the meeting",
        ] {
            assert_eq!(parse(t), None, "{t}");
        }
        let label = |t: &str| crate::intent_parser::parse_deterministic(t).map(|r| crate::intent_parser::intent_to_label(&r.intent));
        assert_eq!(label("shut down my laptop"), Some("power_action"));
        assert_eq!(label("remind me to shut down the laptop at 10 pm"), Some("voice_reminders"));
        assert_eq!(label("when claude finishes shut down the laptop"), Some("watch_then_power"));
        assert_eq!(label("set a timer for 10 minutes"), Some("voice_reminders"));
    }

    #[test]
    fn a_missing_time_is_asked_for_and_an_unclear_thing_is_never_planned() {
        for t in ["power off the laptop later", "shut down my laptop tomorrow", "restart the pc in a few minutes", "schedule a shutdown", "set a shutdown timer", "shut down the laptop in a bit"] {
            let mut h = none();
            assert_eq!(say(&mut h, at(21, 0), t), ASK_TIME, "{t}");
            assert_eq!(h.plan, None, "{t}");
        }
        for t in ["turn it off in ten minutes", "switch it off at 10 pm", "lock it in 5 minutes", "sit down my laptop in ten minutes", "close the laptop in ten minutes", "laptop off at 10 pm", "go to sleep at 11 pm", "shut down everything at 11 pm"] {
            let mut h = none();
            assert_eq!(say(&mut h, at(21, 0), t), ASK_WHAT, "{t}");
            assert_eq!(h.plan, None, "{t}");
        }
        for t in ["shut down my laptop every day at 10 pm", "shut down at 10 pm every night", "shut down the laptop on monday at 9", "restart the pc next friday at 10 am"] {
            assert_eq!(say(&mut none(), at(21, 0), t), ONLY_ONCE, "{t}");
        }
        // what the lines tell the owner to say works
        for t in ["shut down the laptop at 10 PM", "shut down the laptop in 30 minutes"] {
            plan_of(at(21, 0), t);
        }
    }

    #[test]
    fn the_answer_names_the_time_and_the_way_back() {
        let mut h = none();
        assert_eq!(say(&mut h, at(21, 0), "shut down my laptop at 10"), "Okay, sir. I'll shut down your laptop at 10 PM. Say cancel the shutdown to stop it.");
        assert_eq!(say(&mut none(), at(21, 0), "shut down my laptop at midnight"), "Okay, sir. I'll shut down your laptop at midnight. Say cancel the shutdown to stop it.");
        assert_eq!(say(&mut none(), at(21, 0), "shut down my laptop at noon"), "Okay, sir. I'll shut down your laptop tomorrow at noon. Say cancel the shutdown to stop it.");
        assert_eq!(say(&mut none(), at(21, 0), "restart the pc in 90 minutes"), "Okay, sir. I'll restart your laptop in 1 hour 30 minutes, at 10:30 PM. Say cancel the restart to stop it.");
        assert_eq!(say(&mut none(), at(22, 30), "shut down my laptop at 10"), "Okay, sir. I'll shut down your laptop tomorrow at 10 AM. Say cancel the shutdown to stop it.");
        assert_eq!(say(&mut none(), at(21, 0), "shut down the laptop in 2 seconds"), "Okay, sir. I'll shut down your laptop in 10 seconds. Say cancel to stop me.");
    }

    #[test]
    fn too_far_and_impossible_times_plan_nothing_and_leave_the_old_plan() {
        let mut h = none();
        assert_eq!(say(&mut h, at(9, 0), "shut down the laptop tomorrow at 11 am"), too_far());
        assert_eq!(say(&mut h, at(9, 0), "shut down the laptop in 200 hours"), too_far());
        assert_eq!(h.plan, None);
        say(&mut h, at(9, 0), "shut down the laptop at 10 pm");
        let before = h.plan;
        assert_eq!(say(&mut h, at(9, 0), "move the shutdown to tomorrow at 11 pm"), "I can only plan that up to 24 hours ahead, sir. It stays at 10 PM.");
        assert_eq!(say(&mut h, at(9, 0), "delay the shutdown by 12 hours"), "I can only plan that up to 24 hours ahead, sir. It stays at 10 PM.");
        assert_eq!(h.plan, before);
    }

    #[test]
    fn a_new_time_replaces_the_old_one_and_says_so() {
        let mut h = none();
        say(&mut h, at(21, 0), "shut down my laptop at 10 pm");
        let first = h.plan.unwrap();
        assert_eq!(say(&mut h, at(21, 0), "shut down my laptop at 11 pm"), "Changed, sir. I'll shut down your laptop at 11 PM, not at 10 PM.");
        assert_ne!(h.plan.unwrap().id, first.id, "a countdown for the old time must not go on");
        assert_eq!(say(&mut h, at(21, 0), "restart the laptop at 9:30 pm"), "Changed, sir. I'll restart your laptop at 9:30 PM. The shutdown at 11 PM is off.");
        for (t, mins) in [
            ("move the restart to 11 pm", 120), ("change the restart to 10 pm", 60), ("postpone the restart by half an hour", 90), ("delay the restart 10 minutes", 100),
            ("push back the restart by 20 minutes", 120), ("reschedule the restart for 10:15 pm", 75), ("postpone the restart until 11 pm", 120), ("push the restart to 11:30", 150),
            ("make the restart 20 minutes later", 170), ("snooze the restart for 10 minutes", 180), ("change the time of the restart to 11 pm", 120), ("don't restart the laptop before 11:30 pm", 150),
        ] {
            say(&mut h, at(21, 0), t);
            let p = h.plan.unwrap();
            assert_eq!((p.kind, (p.at_ms - at(21, 0).timestamp_millis()) / 60_000), (PowerKind::Restart, mins), "{t}");
        }
        assert_eq!(say(&mut h, at(21, 0), "postpone the shutdown"), "To what time, sir? It's set for 11:30 PM.");
        // nothing to move
        for t in ["move the shutdown to 11 pm", "delay the shutdown by ten minutes", "postpone the shutdown"] {
            assert_eq!(say(&mut none(), at(21, 0), t), NO_PLAN, "{t}");
        }
    }

    #[test]
    fn every_way_to_cancel_ends_it() {
        for t in [
            "cancel the 10 pm shutdown", "cancel the shutdown at 10 pm", "cancel the shutdown timer", "cancel the timed shutdown", "cancel my 10 pm shutdown",
            "stop the shutdown timer", "don't shut down my laptop at 10 pm", "do not restart the pc in 20 minutes", "forget about the shutdown timer", "cancel the sleep", "cancel the sign out", "cancel all shutdowns",
        ] {
            let mut h = none();
            say(&mut h, at(21, 0), "shut down my laptop at 10 pm");
            assert_eq!(say(&mut h, at(21, 1), t), "Done, sir. The shutdown at 10 PM is cancelled.", "{t}");
            assert_eq!(h.plan, None, "{t}");
        }
        // the short words belong to `power_plan`, and reach this plan through it
        for t in ["cancel the shutdown", "don't shut down my laptop", "cancel the restart", "never mind the shutdown", "cancel the shutdown plan", "cancel my scheduled restart"] {
            let Some(crate::intent_parser::ParsedIntent::WatchPlanCommand { command }) = crate::intent_parser::parse_deterministic(t).map(|r| r.intent) else { panic!("{t}") };
            let cmd = PlanCommand::from_str(&command).unwrap();
            let mut h = none();
            say(&mut h, at(21, 0), "shut down my laptop at 10 pm");
            assert!(apply_plan_command(&mut h, &cmd, false, at(21, 1).timestamp_millis()).unwrap().contains("cancelled"), "{t}");
            assert_eq!(h.plan, None, "{t}");
        }
        // what NEXUS tells the owner to say works for every kind
        for k in [PowerKind::Shutdown, PowerKind::Restart, PowerKind::Sleep, PowerKind::Lock, PowerKind::SignOut] {
            let t = format!("cancel the {}", noun(k));
            let heard = crate::intent_parser::parse_deterministic(&t).map(|r| r.intent);
            use crate::intent_parser::ParsedIntent::{TimedPower, WatchPlanCommand};
            assert!(matches!(&heard, Some(TimedPower { cmd: Cmd::Cancel })) || matches!(&heard, Some(WatchPlanCommand { command }) if command == "cancel"), "{t}: {heard:?}");
        }
    }

    #[test]
    fn the_owner_can_ask_about_it() {
        let mut h = none();
        assert_eq!(say(&mut h, at(21, 0), "when will the laptop shut down"), NO_PLAN);
        say(&mut h, at(21, 0), "shut down my laptop at 11 pm");
        for t in [
            "when will the laptop shut down", "when is the shutdown", "what time is the shutdown", "when are you shutting down my laptop", "at what time will you shut down the laptop",
            "how long until the shutdown", "how much time is left until the laptop shuts down", "is there a shutdown planned", "is there a shutdown timer", "is a shutdown scheduled", "when does my laptop shut down", "what's the shutdown time",
            "is my laptop going to shut down", "will my laptop shut down tonight", "what time will you turn off my laptop", "how long till you shut down",
        ] {
            assert_eq!(say(&mut h, at(21, 55), t), "I'll shut down your laptop at 11 PM, sir. That's in 1 hour 5 minutes.", "{t}");
        }
        let status = apply_plan_command(&mut h, &PlanCommand::Status, false, at(22, 59).timestamp_millis());
        assert_eq!(status.as_deref(), Some("I'll shut down your laptop at 11 PM, sir. That's in 1 minute."));
    }

    #[test]
    fn with_a_plan_for_an_agent_as_well_only_cancel_and_status_touch_both() {
        let now = at(21, 0).timestamp_millis();
        let mut h = none();
        assert_eq!(apply_plan_command(&mut h, &PlanCommand::Cancel, false, now), None);
        say(&mut h, at(21, 0), "shut down my laptop at 10 pm");
        assert_eq!(apply_plan_command(&mut h, &PlanCommand::SetKind(PowerKind::Sleep), true, now), None, "that one is about the agent's plan");
        assert_eq!(apply_plan_command(&mut h, &PlanCommand::SetKind(PowerKind::Sleep), false, now).as_deref(), Some("Changed, sir. I'll put your laptop to sleep at 10 PM."));
        assert_eq!(h.plan.unwrap().kind, PowerKind::Sleep);
        assert_eq!(apply_plan_command(&mut h, &PlanCommand::ModeStatus, false, now), None);
        assert!(apply_plan_command(&mut h, &PlanCommand::Status, true, now).is_some());
        assert!(apply_plan_command(&mut h, &PlanCommand::Cancel, true, now).is_some());
        assert_eq!(h.plan, None);
    }

    #[test]
    fn short_words_count_only_right_after_the_read_back() {
        for t in ["cancel that", "Cancel.", "never mind", "no, cancel it"] {
            assert_eq!(parse_followup(t), Some(Cmd::Cancel), "{t}");
        }
        for (t, min) in [("make it 11 pm", 23 * 60), ("no, make it 11 pm instead", 23 * 60), ("I meant 9 pm", 21 * 60), ("change it to 10:30 pm", 22 * 60 + 30)] {
            assert!(matches!(parse_followup(t), Some(Cmd::Move { when: Some(When { at_min: Some(m), .. }) }) if m == min), "{t}: {:?}", parse_followup(t));
        }
        assert!(matches!(parse_followup("make it 20 minutes"), Some(Cmd::Move { when: Some(When { in_secs: Some(1200), .. }) })));
        for (t, mins) in [("give me ten more minutes", 10), ("another 20 minutes please", 20), ("delay it by half an hour", 30), ("postpone that 5 minutes", 5), ("i need five more minutes", 5)] {
            assert_eq!(parse_followup(t), Some(Cmd::Delay { secs: mins * 60 }), "{t}");
        }
        for t in ["give me ten minutes", "give me three more ideas", "make it louder", "stop", "what is the time", "make it so", "cancel the timer"] {
            assert_eq!(parse_followup(t), None, "{t}");
        }
        assert_eq!(parse("cancel that"), None, "on its own it is not about a shutdown");
        assert_eq!(parse("make it 11 pm"), None);
    }

    // ── second by second ──

    fn plan(kind: PowerKind, lead_secs: i64) -> Plan {
        Plan { kind, at_ms: lead_secs * 1000, set_ms: 0, id: 7 }
    }
    fn obs(secs: i64) -> Obs {
        Obs { now_ms: secs * 1000, cancelled: false, busy: false, allowed: true }
    }
    /// Look every second from `from` to `to`; what happened, with the second it happened in.
    fn watch(e: &mut Engine, p: &Plan, from: i64, to: i64, o: impl Fn(i64) -> Obs) -> Vec<(i64, Step)> {
        let mut out = Vec::new();
        for s in from..=to {
            let step = e.step(p, &o(s));
            if step != Step::Wait {
                out.push((s, step));
                if matches!(step, Step::Fire | Step::Ask(_) | Step::End) {
                    break;
                }
            }
        }
        out
    }

    #[test]
    fn a_warning_an_announcement_and_then_exactly_on_time() {
        let p = plan(PowerKind::Shutdown, 3600);
        assert_eq!(watch(&mut Engine::default(), &p, 0, 4000, obs), [(3300, Step::HeadsUp), (3570, Step::Countdown { speak: true }), (3600, Step::Fire)]);
        // ten minutes ahead needs no warning, and a lock never
        let p = plan(PowerKind::Shutdown, 600);
        assert_eq!(watch(&mut Engine::default(), &p, 0, 4000, obs), [(570, Step::Countdown { speak: true }), (600, Step::Fire)]);
        let p = plan(PowerKind::Lock, 3600);
        assert_eq!(watch(&mut Engine::default(), &p, 0, 4000, obs), [(3570, Step::Countdown { speak: true }), (3600, Step::Fire)]);
        // twenty seconds: the answer was the announcement
        let p = plan(PowerKind::Shutdown, 20);
        assert_eq!(watch(&mut Engine::default(), &p, 0, 4000, obs), [(0, Step::Countdown { speak: false }), (20, Step::Fire)]);
    }

    #[test]
    fn cancel_and_a_switched_off_setting_stop_the_countdown() {
        let p = plan(PowerKind::Shutdown, 600);
        let got = watch(&mut Engine::default(), &p, 0, 700, |s| Obs { cancelled: s >= 580, ..obs(s) });
        assert_eq!(got, [(570, Step::Countdown { speak: true }), (580, Step::End)]);
        let got = watch(&mut Engine::default(), &p, 0, 700, |s| Obs { allowed: s < 580, ..obs(s) });
        assert_eq!(got, [(570, Step::Countdown { speak: true }), (580, Step::End)]);
        assert_eq!(watch(&mut Engine::default(), &p, 0, 700, |s| Obs { allowed: false, ..obs(s) }), [(570, Step::End)]);
        // an old "cancel" from before the countdown does not count
        assert_eq!(watch(&mut Engine::default(), &p, 0, 500, |s| Obs { cancelled: true, ..obs(s) }), []);
    }

    #[test]
    fn a_meeting_is_never_cut_off() {
        let p = plan(PowerKind::Shutdown, 600);
        // busy at the time, free an hour later: a question, no shutdown
        let got = watch(&mut Engine::default(), &p, 0, 9000, |s| Obs { busy: (500..4200).contains(&s), ..obs(s) });
        assert_eq!(got, [(4200, Step::Ask(Why::InTheWay))]);
        // it starts during the countdown
        let got = watch(&mut Engine::default(), &p, 0, 9000, |s| Obs { busy: (580..700).contains(&s), ..obs(s) });
        assert_eq!(got, [(570, Step::Countdown { speak: true }), (700, Step::Ask(Why::InTheWay))]);
        // it ends just before the time: announced late, but still announced
        let got = watch(&mut Engine::default(), &p, 0, 9000, |s| Obs { busy: s < 595, ..obs(s) });
        assert_eq!(got, [(595, Step::Countdown { speak: true }), (610, Step::Fire)]);
    }

    #[test]
    fn a_laptop_that_slept_through_the_time_is_not_shut_down_on_waking() {
        let p = plan(PowerKind::Shutdown, 3600);
        for woke in [3601, 3620, 3700, 40_000] {
            let mut e = Engine::default();
            assert_eq!(watch(&mut e, &p, 0, 100, obs), []);
            assert_eq!(e.step(&p, &obs(woke)), Step::Ask(Why::Missed), "{woke}");
        }
        // asleep in the middle of the countdown
        let mut e = Engine::default();
        watch(&mut e, &p, 3560, 3580, obs);
        assert_eq!(e.step(&p, &obs(3580 + 61)), Step::Ask(Why::Missed));
        // awake again before the time: everything as planned
        let mut e = Engine::default();
        watch(&mut e, &p, 0, 100, obs);
        assert_eq!(watch(&mut e, &p, 3400, 4000, obs), [(3570, Step::Countdown { speak: true }), (3600, Step::Fire)]);
    }

    #[test]
    fn a_new_time_starts_from_the_beginning() {
        let old = plan(PowerKind::Shutdown, 600);
        let mut e = Engine::default();
        assert_eq!(watch(&mut e, &old, 0, 590, obs), [(570, Step::Countdown { speak: true })]);
        let new = Plan { at_ms: 1_200_000, set_ms: 590_000, id: 8, ..old };
        assert_eq!(watch(&mut e, &new, 591, 2000, obs), [(1170, Step::Countdown { speak: true }), (1200, Step::Fire)]);
    }

    #[test]
    fn the_lines_say_what_is_going_on() {
        let p = Plan { kind: PowerKind::Shutdown, at_ms: at(22, 0).timestamp_millis(), set_ms: 0, id: 1 };
        let claude = vec!["Claude Code".to_string()];
        assert_eq!(notice_line(&p, p.at_ms - 30_000, &claude), "It's time, sir. Claude Code is still working. I'll shut down your laptop in 30 seconds. Say cancel to stop me.");
        assert!(notice_line(&p, p.at_ms - 29_300, &[]).contains("in 30 seconds"));
        assert_eq!(heads_up_line(&p, &[]), "Sir, I'll shut down your laptop in 5 minutes. Please save your work. Say cancel the shutdown, or give me ten more minutes.");
        assert_eq!(still_working(&["Claude Code".into(), "Codex".into()]), " Claude Code and Codex are still working.");
        let morning = p.at_ms + 9 * 3_600_000;
        assert_eq!(ask_line(&p, Why::Missed, morning), "The laptop was asleep when the shutdown was due yesterday at 10 PM, sir. Shall I shut down your laptop now?");
        assert_eq!(set_line(&Plan { set_ms: p.at_ms - 20_000, ..p }, None, true), "Okay, sir. I'll shut down your laptop in 20 seconds. Say cancel to stop me.");
        assert_eq!(set_line(&Plan { set_ms: p.at_ms - 1_800_000, ..p }, None, true), "Okay, sir. I'll shut down your laptop in 30 minutes, at 10 PM. Say cancel the shutdown to stop it.");
        assert_eq!(timed_card(&p, p.at_ms - 1).text, "Shuts down at 10 PM");
    }

    #[test]
    fn the_card_shows_what_will_really_happen() {
        let card = |t: &str, armed| Some(Card { text: t.into(), armed });
        assert_eq!(pick_card(card("agent", true), card("timed", true)), (card("agent", true), false));
        assert_eq!(pick_card(card("agent", false), card("timed", true)), (card("timed", true), true));
        assert_eq!(pick_card(None, card("timed", true)), (card("timed", true), true));
        assert_eq!(pick_card(card("agent", false), None), (card("agent", false), false));
        assert_eq!(pick_card(None, None), (None, false));
    }

    #[test]
    fn the_laptop_is_kept_up_only_for_the_last_hours_before_it_goes_off() {
        let p = plan(PowerKind::Shutdown, 10 * 3600);
        assert!(!keep_up(&p, 0) && keep_up(&p, 7 * 3_600_000) && !keep_up(&p, 10 * 3_600_000 + 1));
        assert!(!keep_up(&Plan { kind: PowerKind::Sleep, ..p }, 9 * 3_600_000), "a laptop that sleeps early is no loss");
    }

    /// The power call has one door, and it is behind the plan.
    #[test]
    fn only_a_plan_that_is_still_held_can_fire() {
        let src = include_str!("power_timer.rs").split("#[cfg(test)]").next().unwrap();
        assert_eq!(src.matches("start_power(").count(), 1);
        assert!(src.matches("execute_now(").count() == 1 && !src.contains("power_cmd::schedule("));
        let fire = src.split("Step::Fire => {").nth(1).unwrap();
        assert!(fire.trim_start().starts_with("if !take(plan.id)"));
    }
}
