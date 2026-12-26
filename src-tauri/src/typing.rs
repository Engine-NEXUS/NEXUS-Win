//! Typing by voice, with one key and one name.
//!
//! * **Hold Ctrl+Space** with the cursor in a text box: what you say is typed there; letting go means done. With no
//!   text box under the cursor the same hold is a command (see hotkey.rs). A tap is always a command.
//! * **"Nexus, type for me"**: NEXUS says "Ghostwriter on, sir", then the microphone stays open, sentence after
//!   sentence, and each is typed. **"done"** said
//!   on its own ends it and leaves the text; **"Nexus, send"** presses the send key once, only in the window the
//!   typing went into. Ctrl+Space also ends it, and so do two quiet minutes.
//!
//! The owner check (Voice Lock), the speech-to-text choice and the typing refusals (protected, elevated and password
//! targets, NEXUS itself) are the ordinary ones.
//!
//! Hands-free typing never needs a click (plan 216): if a NEXUS window took the foreground the app comes back, and
//! when the cursor is not in a text box NEXUS finds the app's box and puts it there (`text_target.rs`), or asks
//! "one or two?" when several are equally likely.

use std::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager, Runtime};

/// How long to wait for Ctrl, Alt, Shift and the Windows key to come up before typing.
const MODIFIER_WAIT: Duration = Duration::from_millis(3000);
/// Hands-free typing ends after this long without a sentence.
const IDLE_END: Duration = Duration::from_secs(120);
/// NEXUS must have been quiet this long after speaking before the microphone opens (the tail of its own voice).
const SETTLE: Duration = Duration::from_millis(800);
/// How long to wait for NEXUS to start announcing the typing mode before opening the microphone anyway.
const ANNOUNCE_WAIT: Duration = Duration::from_millis(2500);
/// After the start line the microphone opens this soon: the user speaks as soon as they hear it end.
const START_TAIL: Duration = Duration::from_millis(150);
const START_SETTLE: Duration = Duration::from_millis(150);
/// What NEXUS says when hands-free typing is ready, in turn. Each is a stock voice line (`tts::CACHED_PHRASES`).
const START_LINES: [&str; 2] = ["Ghostwriter on, sir.", "Ghostwriter initialized, sir."];
/// The request ids of the start line begin with this; the frontend and the voice treat that speech differently.
pub(crate) const START_REQUEST_PREFIX: &str = "typing_start_";
/// How long to wait before looking for a text box a second time.
const LOOK_AGAIN: Duration = Duration::from_millis(350);
/// The same for the held key, whose answer is needed by the time the key comes up.
const LOOK_AGAIN_HELD: Duration = Duration::from_millis(200);
/// Short, so the gap between one sentence and the next recording stays under one audio chunk.
const TICK: Duration = Duration::from_millis(20);

// ─── is the cursor in a text box? ───────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Control {
    Edit,
    Document,
    /// Combo boxes, groups, panes and custom controls: text boxes only when they say their value can be changed.
    Container,
    Other,
}

/// Can text be typed into the focused control? `read_only` is what its value pattern says, if it has one. Pure.
pub(crate) fn is_text_box(control: Control, read_only: Option<bool>, editor_app: bool) -> bool {
    match control {
        Control::Edit => read_only != Some(true),
        // a web page is a read-only document; a mail body or an editor's page is not
        Control::Document => read_only == Some(false) || (read_only.is_none() && editor_app),
        Control::Container => read_only == Some(false),
        Control::Other => false,
    }
}

/// Programs whose main page is a document you type into but which expose no editable value.
fn is_editor_app(process: &str) -> bool {
    ["notepad.exe", "winword.exe", "wordpad.exe", "onenote.exe", "soffice.bin"]
        .iter()
        .any(|p| process.eq_ignore_ascii_case(p))
}

/// What the focused control says about itself: enough to decide and to explain a "no" in the log. Never its text.
#[derive(Debug, Clone)]
pub(crate) struct Field {
    pub process: String,
    pub control: String,
    pub read_only: Option<bool>,
    pub typable: bool,
}

#[cfg(target_os = "windows")]
fn read_field() -> Result<Field, String> {
    #[cfg(debug_assertions)]
    if crate::debug_mic::typed_sink().is_some() {
        return Ok(Field { process: "test".into(), control: "test sink".into(), read_only: None, typable: true });
    }
    use uiautomation::patterns::UIValuePattern;
    use uiautomation::types::ControlType;
    let process = crate::browser_url::foreground_process_name().unwrap_or_default();
    let unreadable = |e: uiautomation::Error| format!("app={process} field unreadable: {e}");
    let automation = crate::desktop_native::ui_automation().map_err(unreadable)?;
    let element = automation.get_focused_element().map_err(unreadable)?;
    let kind = element.get_control_type().map_err(unreadable)?;
    let control = match kind {
        ControlType::Edit => Control::Edit,
        ControlType::Document => Control::Document,
        ControlType::ComboBox | ControlType::Group | ControlType::Pane | ControlType::Custom => Control::Container,
        _ => Control::Other,
    };
    let read_only = element.get_pattern::<UIValuePattern>().ok().and_then(|p| p.is_readonly().ok());
    let typable = is_text_box(control, read_only, is_editor_app(&process));
    Ok(Field { process, control: format!("{kind:?}"), read_only, typable })
}
#[cfg(not(target_os = "windows"))]
fn read_field() -> Result<Field, String> {
    Err("reading fields is not supported on this system".into())
}

/// Look for a text box, and once more after `pause` if the first look says no: some apps only describe their fields
/// after they have been asked once. `Err` says what was seen. Pure apart from `look` and the pause.
pub(crate) fn look_twice(mut look: impl FnMut() -> Result<Field, String>, pause: Duration) -> Result<(), String> {
    let mut seen = String::new();
    for attempt in 0..2 {
        if attempt == 1 {
            std::thread::sleep(pause);
        }
        match look() {
            Ok(field) if field.typable => return Ok(()),
            Ok(field) => {
                seen = format!("app={} control={} read_only={:?}", field.process, field.control, field.read_only)
            }
            Err(why) => seen = why,
        }
    }
    Err(seen)
}

fn text_box_now() -> Result<(), String> {
    look_twice(read_field, LOOK_AGAIN)
}

/// Is the keyboard cursor in a text box right now? Only looks, moves nothing. Blocking (UI Automation).
pub(crate) fn in_a_text_box() -> bool {
    text_box_now().is_ok()
}

/// Why hands-free typing has nowhere to type yet.
enum BoxMiss {
    /// No text box anywhere; what was seen, for the log.
    NoBox(String),
    /// Several equal boxes: the user picks one by number.
    Several(Vec<crate::text_target::Choice>),
}

/// Make sure the keyboard cursor is in a text box, without asking the user to click (plan 216 H1/H2): give the
/// foreground back if a NEXUS window took it, use the focused box if there is one, else find the app's box and put
/// the cursor in it. Blocking (UI Automation).
fn ensure_box() -> Result<(), BoxMiss> {
    crate::text_target::restore_if_nexus();
    let seen = match text_box_now() {
        Ok(()) => return Ok(()),
        Err(seen) => seen,
    };
    let editor = is_editor_app(&crate::browser_url::foreground_process_name().unwrap_or_default());
    match crate::text_target::find_and_focus(editor) {
        Ok(label) => match read_field() {
            Ok(f) if f.typable => {
                tracing::info!("[TYPE] put the cursor in a text box ({label}); the focused control was not one ({seen})");
                Ok(())
            }
            _ => Err(BoxMiss::NoBox(format!("chose {label}, but it did not take the cursor ({seen})"))),
        },
        Err(crate::text_target::Miss::NoBox(why)) => Err(BoxMiss::NoBox(format!("{seen}; {why}"))),
        Err(crate::text_target::Miss::Several(list)) if list.is_empty() => Err(BoxMiss::NoBox(seen)),
        Err(crate::text_target::Miss::Several(list)) => Err(BoxMiss::Several(list)),
    }
}

/// For a one-shot "type …" command: make sure there is a text box to type into. `Err` is the line to say instead
/// (several equal boxes cannot be offered by number outside hands-free typing). Blocking.
pub(crate) fn box_for_oneshot() -> Result<(), String> {
    match ensure_box() {
        Ok(()) => Ok(()),
        Err(BoxMiss::NoBox(seen)) => {
            tracing::warn!("[TYPE] one-shot: no text box ({seen})");
            Err("I can't find a text box here, sir. Click where you want the text.".into())
        }
        Err(BoxMiss::Several(list)) => {
            tracing::info!("[TYPE] one-shot: {} equal text boxes", list.len());
            Err(format!("I see {} text boxes here, sir. Click the one you want, then say it again.", list.len()))
        }
    }
}

/// Several boxes: remember them for "one" / "two"… and ask once. Returns the question.
fn offer_choices(list: Vec<crate::text_target::Choice>) -> String {
    let labels: Vec<String> = list.iter().map(|c| c.label.clone()).collect();
    if let Some(s) = STREAM.lock().as_mut() {
        s.choices = list;
    }
    crate::text_target::choices_line(&labels)
}

#[cfg(target_os = "windows")]
fn foreground_window() -> u64 {
    unsafe { windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow().0 as u64 }
}
#[cfg(not(target_os = "windows"))]
fn foreground_window() -> u64 {
    0
}

#[cfg(target_os = "windows")]
fn modifiers_down() -> bool {
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_CONTROL, VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT};
    [VK_CONTROL, VK_MENU, VK_SHIFT, VK_LWIN, VK_RWIN].iter().any(|k| unsafe { GetAsyncKeyState(k.0 as i32) } as u16 & 0x8000 != 0)
}
#[cfg(not(target_os = "windows"))]
fn modifiers_down() -> bool {
    false
}

/// Why text must not be typed (or send pressed) now; `None` = go on. Pure.
pub(crate) fn typing_block(modifiers_down: bool, window_before: u64, window_now: u64) -> Option<&'static str> {
    if modifiers_down {
        // typed letters would arrive as Ctrl or Alt shortcuts
        Some("Ctrl, Alt, Shift or the Windows key is still held")
    } else if window_before != 0 && window_now != window_before {
        Some("another window came to the front")
    } else {
        None
    }
}

fn wait_for_modifiers() {
    let deadline = Instant::now() + MODIFIER_WAIT;
    while modifiers_down() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn dictionary<R: Runtime>(app: &AppHandle<R>) -> Vec<(String, String)> {
    app.path().app_data_dir().ok().map(|d| crate::dictation::load_dictionary(&d)).unwrap_or_default()
}

// ─── hold Ctrl+Space ────────────────────────────────────────────────────────

const BOX_UNKNOWN: u8 = 0;
const BOX_YES: u8 = 1;
const BOX_NO: u8 = 2;
static BOX_AT_PRESS: AtomicU8 = AtomicU8::new(BOX_UNKNOWN);
/// The window in front when the key went down: held text is typed only if it is still in front.
static WINDOW_AT_PRESS: AtomicU64 = AtomicU64::new(0);

/// The talk key went down: note the window, and look (off this thread) whether the cursor is in a text box.
pub(crate) fn note_key_down() {
    BOX_AT_PRESS.store(BOX_UNKNOWN, Ordering::SeqCst);
    WINDOW_AT_PRESS.store(foreground_window(), Ordering::SeqCst);
    std::thread::spawn(|| {
        let found = match look_twice(read_field, LOOK_AGAIN_HELD) {
            Ok(()) => BOX_YES,
            Err(seen) => {
                tracing::info!("[TYPE] key down: no text box ({seen})");
                BOX_NO
            }
        };
        BOX_AT_PRESS.store(found, Ordering::SeqCst);
    });
}

/// Was the cursor in a text box when the key went down? Waits briefly for the look; unknown counts as no.
pub(crate) fn box_at_press() -> bool {
    let deadline = Instant::now() + Duration::from_millis(500);
    while BOX_AT_PRESS.load(Ordering::SeqCst) == BOX_UNKNOWN && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(5));
    }
    BOX_AT_PRESS.load(Ordering::SeqCst) == BOX_YES
}

#[cfg(not(target_os = "linux"))]
fn talk_key_down() -> bool {
    crate::hotkey::call_key_down()
}
#[cfg(target_os = "linux")]
fn talk_key_down() -> bool {
    false
}

/// What is known right now about the cursor being in a text box, without waiting (the audio thread asks).
pub(crate) fn box_seen() -> bool {
    BOX_AT_PRESS.load(Ordering::SeqCst) == BOX_YES
}

pub(crate) fn window_at_press() -> u64 {
    WINDOW_AT_PRESS.load(Ordering::SeqCst)
}

/// Type the transcript of a held capture. Blocking (waits for the talk key and the modifier keys to come up). Every way
/// of not typing says why.
pub(crate) fn deliver_held<R: Runtime>(
    app: &AppHandle<R>,
    heard: crate::stt::Dictated,
    held: &crate::wakeword_oww::FinishedHold,
) {
    if held.capped {
        say(app, "That's ten minutes, sir. Let go of the key and I'll type it.");
    }
    // The user may already be holding the key for the next sentence: letters typed now would arrive as shortcuts.
    while crate::wakeword_oww::hold_live() || talk_key_down() {
        std::thread::sleep(Duration::from_millis(20));
    }
    if crate::wakeword_oww::hold_cancelled(held.session) {
        keep(app, &heard.text);
        return;
    }
    if heard.text.trim().is_empty() {
        tracing::info!("[TYPE] held: nothing to type ({})", heard.dropped.unwrap_or("silence"));
        say(app, nothing_line(heard.dropped));
        return;
    }
    if heard.incomplete {
        tracing::warn!("[TYPE] held: part of it could not be transcribed, the rest is kept");
        not_typed(app, &heard.text, "I lost part of that, sir, so I didn't type it.", true);
        return;
    }
    wait_for_modifiers();
    if let Some(why) = typing_block(modifiers_down(), held.window, foreground_window()) {
        tracing::warn!("[TYPE] held: not typed, {why}");
        not_typed(app, &heard.text, &blocked_line(why), true);
        return;
    }
    let outcome = crate::dictation::dictate_oneshot(&heard.text, dictionary(app));
    if matches!(outcome, crate::dictation::Outcome::Typed(_) | crate::dictation::Outcome::Unconfirmed) {
        note_ready(held.window);
    }
    // key up -> words in the window; the words themselves are never logged
    tracing::info!("[TYPE] held: release->done {} ms, {}", held.released_at.elapsed().as_millis(), outcome_note(&outcome));
    if let crate::dictation::Outcome::Refused { why, keep } = outcome {
        not_typed(app, &heard.text, &why, keep);
    }
}

/// The held key recorded nothing worth sending to speech-to-text.
pub(crate) fn held_nothing<R: Runtime>(app: &AppHandle<R>) {
    say(app, nothing_line(None));
}

/// Speech-to-text failed for a held capture: there is no text to keep.
pub(crate) fn held_failed<R: Runtime>(app: &AppHandle<R>) {
    say(app, "I couldn't turn that into text, sir.");
}

/// Voice Lock did not recognise the speaker of a held capture.
pub(crate) fn held_refused_voice<R: Runtime>(app: &AppHandle<R>) {
    say(app, "That didn't sound like you, sir, so I didn't type it.");
}

/// What to say when there is nothing to type. Pure.
pub(crate) fn nothing_line(dropped: Option<&str>) -> &'static str {
    match dropped {
        None | Some("quiet" | "too_short") => "I didn't hear anything, sir.",
        Some(_) => "I didn't catch any words, sir.",
    }
}

fn blocked_line(why: &str) -> String {
    format!("I didn't type that, sir: {why}.")
}

fn outcome_note(outcome: &crate::dictation::Outcome) -> &'static str {
    use crate::dictation::Outcome;
    match outcome {
        Outcome::Typed(_) => "typed",
        Outcome::Unconfirmed => "sent once, not confirmed in the field",
        Outcome::Undone => "undid the previous text",
        Outcome::Nothing => "nothing to type",
        Outcome::Refused { .. } => "refused",
    }
}

// ─── words that could not be typed ──────────────────────────────────────────

/// How long words that could not be typed are kept.
const KEEP_FOR: Duration = Duration::from_secs(10 * 60);
/// The words that could not be typed, as they would have been typed, and when the last of them arrived. In memory
/// only; never logged or written to disk.
static KEPT: parking_lot::Mutex<Option<(String, Instant)>> = parking_lot::Mutex::new(None);

/// Add `heard` to the kept words (a later sentence never replaces an earlier one). Returns everything kept.
fn add_kept(slot: &mut Option<(String, Instant)>, heard: &str) -> Option<String> {
    let new = readable(heard);
    if new.is_empty() {
        return None;
    }
    let all = match slot.take().filter(|(_, at)| at.elapsed() < KEEP_FOR) {
        Some((old, _)) if old.ends_with('\n') => format!("{old}{new}"),
        Some((old, _)) => format!("{old} {new}"),
        None => new,
    };
    *slot = Some((all.clone(), Instant::now()));
    Some(all)
}

/// Put `heard` aside and show everything kept on screen, with Copy and Type again.
pub(crate) fn keep<R: Runtime>(app: &AppHandle<R>, heard: &str) {
    let all = add_kept(&mut KEPT.lock(), heard);
    if let Some(all) = all {
        let _ = tauri::Emitter::emit(app, "typing:kept", all);
    }
}

/// The words as they would have been typed into a document.
fn readable(heard: &str) -> String {
    let ctx = crate::dictation_text::Ctx { at_sentence_start: true, ..Default::default() };
    crate::dictation_text::clean(heard, &ctx).text
}

fn kept() -> Option<String> {
    let mut slot = KEPT.lock();
    if slot.as_ref().is_some_and(|(_, at)| at.elapsed() >= KEEP_FOR) {
        *slot = None;
    }
    slot.as_ref().map(|(text, _)| text.clone())
}

/// The line to say when words were not typed. They are kept on screen unless they were meant for a password or
/// protected place.
pub(crate) fn refusal_line<R: Runtime>(app: &AppHandle<R>, heard: &str, why: &str, may_keep: bool) -> String {
    if !may_keep {
        return why.to_string();
    }
    keep(app, heard);
    format!("{why} The words are on screen.")
}

/// Say why nothing was typed; keep the words unless they were meant for a password or protected place.
fn not_typed<R: Runtime>(app: &AppHandle<R>, heard: &str, why: &str, may_keep: bool) {
    let line = refusal_line(app, heard, why, may_keep);
    say(app, &line);
}

#[tauri::command]
pub fn typing_kept_copy() -> Result<(), String> {
    let words = kept().ok_or("There is nothing kept to copy.")?;
    arboard::Clipboard::new()
        .and_then(|mut c| c.set_text(words))
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn typing_kept_type() -> Result<(), String> {
    let words = kept().ok_or("There is nothing kept to type.")?;
    tauri::async_runtime::spawn_blocking(move || {
        wait_for_modifiers();
        // The user asked for it where they clicked, so a field NEXUS does not recognise still gets the words, by
        // paste: outside a text field a paste does nothing, while key presses could run shortcuts.
        let found = text_box_now();
        if let Err(seen) = &found {
            tracing::info!("[TYPE] type again: no text box recognised ({seen}), pasting");
        }
        use crate::dictation::Outcome;
        match crate::dictation::type_kept(&words, found.is_err()) {
            Outcome::Refused { why, .. } => Err(why),
            Outcome::Unconfirmed if found.is_err() => {
                Err("Pasted where you clicked, but I couldn't confirm it. The words are still here.".to_string())
            }
            _ => {
                *KEPT.lock() = None;
                Ok(())
            }
        }
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub fn typing_kept_dismiss() {
    *KEPT.lock() = None;
}

// ─── hands-free typing ──────────────────────────────────────────────────────

/// What one sentence of hands-free typing means.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Sentence {
    Text,
    Done,
    Send,
    /// "send it" said on its own, without the name: NEXUS asks "Send it?" first (owner, plan 216).
    SendAsk,
}

/// Orders count only as the whole sentence. "done" ends it; sending needs the name ("Nexus, send"), because a sent
/// message cannot be taken back. Everything else, including "send me the file", is text. Pure.
pub(crate) fn classify(text: &str) -> Sentence {
    let lower = text.to_lowercase();
    let mut words: Vec<&str> = lower.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    while words.first().is_some_and(|w| matches!(*w, "okay" | "ok" | "hey")) {
        words.remove(0);
    }
    let named = words.first().is_some_and(|w| matches!(*w, "nexus" | "nexas" | "nexis" | "nexes"));
    if named {
        words.remove(0);
    }
    match words.join(" ").as_str() {
        "done" | "done typing" | "stop typing" | "stop dictation" | "stop ghostwriter" | "stop ghost writer"
        | "close ghostwriter" | "close ghost writer" => Sentence::Done,
        "stop" if named => Sentence::Done,
        "send" | "send it" | "send the message" | "send message" if named => Sentence::Send,
        "send" | "send it" | "send the message" | "send message" | "send it now" => Sentence::SendAsk,
        _ => Sentence::Text,
    }
}

static STREAMING: AtomicBool = AtomicBool::new(false);
/// Captures numbered from here on belong to the running stream (0 = none opened yet).
static FIRST_CAPTURE: AtomicU64 = AtomicU64::new(0);
static GENERATION: AtomicU64 = AtomicU64::new(0);
/// Counts notices NEXUS is about to speak during a stream: the pump waits for each before listening again.
static NOTICES: AtomicU64 = AtomicU64::new(0);
/// Hands-free sessions announced so far: picks the next start line.
static STARTS: AtomicU64 = AtomicU64::new(0);

#[derive(Default)]
struct Stream {
    last_sentence: Option<Instant>,
    /// The window the text went into (0 = nothing typed yet).
    window: u64,
    told_no_box: bool,
    /// Boxes offered by number when several were equally good; the next "one", "two"… picks.
    choices: Vec<crate::text_target::Choice>,
    /// NEXUS asked "Send it?"; the next sentence answers.
    asking_send: bool,
}
static STREAM: parking_lot::Mutex<Option<Stream>> = parking_lot::Mutex::new(None);

pub(crate) fn active() -> bool {
    STREAMING.load(Ordering::SeqCst)
}

/// Does capture `session` belong to the running stream? Its audio stays valid although later captures have started.
pub(crate) fn owns(session: u64) -> bool {
    let first = FIRST_CAPTURE.load(Ordering::SeqCst);
    active() && first != 0 && session >= first
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Step {
    Wait,
    Listen,
    End,
}

/// The start line for the `n`th hands-free session. Pure.
pub(crate) fn start_line(n: u64) -> &'static str {
    START_LINES[(n % START_LINES.len() as u64) as usize]
}

/// How long the voice stays marked as speaking after the audio of `request_id` has ended. `None` = the usual time.
pub(crate) fn speech_tail(request_id: Option<&str>) -> Option<Duration> {
    request_id.filter(|id| id.starts_with(START_REQUEST_PREFIX)).map(|_| START_TAIL)
}

/// Did the microphone pick up NEXUS's own start line? Only the whole line counts. Pure.
fn is_start_line(text: &str) -> bool {
    let plain = |s: &str| {
        s.to_lowercase().replace("ghost writer", "ghostwriter").replace("initialised", "initialized")
            .chars().filter(|c| c.is_alphanumeric()).collect::<String>()
    };
    let heard = plain(text);
    START_LINES.iter().any(|line| plain(line) == heard)
}

/// One pump decision. `quiet_for` is `None` while NEXUS has not yet spoken in this stream. Pure.
pub(crate) fn decide(
    wanted: bool,
    blocked: bool,
    capturing: bool,
    speaking: bool,
    since_start: Duration,
    quiet_for: Option<Duration>,
    idle_for: Duration,
    // how long to wait for NEXUS to start speaking, while it has not yet
    wait_for_voice: Duration,
    // how long NEXUS must have been quiet after speaking
    settle: Duration,
) -> Step {
    if !wanted || blocked || idle_for >= IDLE_END {
        return Step::End;
    }
    let settled = match quiet_for {
        Some(quiet) => quiet >= settle,
        None => since_start >= wait_for_voice,
    };
    if capturing || speaking || !settled {
        Step::Wait
    } else {
        Step::Listen
    }
}

/// Start hands-free typing (the dictation flag is already set by the caller).
pub(crate) fn start_stream<R: Runtime>(app: &AppHandle<R>) {
    let generation = GENERATION.fetch_add(1, Ordering::SeqCst) + 1;
    FIRST_CAPTURE.store(0, Ordering::SeqCst);
    *STREAM.lock() = Some(Stream { last_sentence: Some(Instant::now()), ..Default::default() });
    STREAMING.store(true, Ordering::SeqCst);
    tracing::info!("[TYPE] hands-free typing started");
    let app = app.clone();
    std::thread::spawn(move || {
        let mut started = Instant::now();
        let mut notices = NOTICES.load(Ordering::SeqCst);
        let mut spoke = false;
        let mut quiet_since: Option<Instant> = None;
        let mut settle = SETTLE;
        // Before anything is said: is there somewhere to type? Finds the app's box itself when the cursor is not in
        // one (asking also wakes apps that describe fields late).
        match ensure_box() {
            Err(BoxMiss::NoBox(seen)) => {
                tracing::warn!("[TYPE] start: no text box ({seen})");
                if let Some(s) = STREAM.lock().as_mut() {
                    s.told_no_box = true;
                }
                say(&app, "I can't find a text box here, sir. Click where you want the text.");
            }
            Err(BoxMiss::Several(list)) => {
                tracing::info!("[TYPE] start: {} equal text boxes, asking which", list.len());
                let line = offer_choices(list);
                say(&app, &line);
            }
            // Typing may have been ended while the box was looked for: then nothing is announced.
            Ok(()) if active() && GENERATION.load(Ordering::SeqCst) == generation => {
                settle = START_SETTLE;
                let line = start_line(STARTS.fetch_add(1, Ordering::SeqCst));
                crate::orchestrator::announce_typing_start(&app, line);
                started = Instant::now();
            }
            Ok(()) => {}
        }
        while active() && GENERATION.load(Ordering::SeqCst) == generation {
            let meeting_state = app.try_state::<std::sync::Arc<crate::meeting_detect::MeetingState>>();
            let speaking = meeting_state.as_ref().is_some_and(|m| m.tts_playing.load(Ordering::Relaxed));
            let latest = NOTICES.load(Ordering::SeqCst);
            if latest != notices {
                // a notice is on its way to the speaker: wait for it as for the first announcement
                notices = latest;
                settle = SETTLE;
                started = Instant::now();
                spoke = false;
                quiet_since = None;
            }
            if speaking {
                // never record NEXUS's own voice, whoever asked it to speak
                if crate::wakeword_oww::stt_capturing() {
                    crate::wakeword_oww::abort_stt_capture();
                }
                spoke = true;
                quiet_since = None;
            } else if spoke && quiet_since.is_none() {
                quiet_since = Some(Instant::now());
            }
            let blocked = crate::ghost::session_active() || meeting_state.as_ref().is_some_and(|m| m.is_meeting_active());
            let idle_for = STREAM.lock().as_ref().and_then(|s| s.last_sentence).map_or(Duration::ZERO, |t| t.elapsed());
            let quiet_for = spoke.then(|| quiet_since.map_or(Duration::ZERO, |t| t.elapsed()));
            let wanted = crate::orchestrator::is_dictation_active();
            let capturing = crate::wakeword_oww::stt_capturing();
            match decide(wanted, blocked, capturing, speaking, started.elapsed(), quiet_for, idle_for, ANNOUNCE_WAIT, settle) {
                Step::End => {
                    end(&app, "stopped, idle, a meeting or Ghost mode");
                    if idle_for >= IDLE_END {
                        say(&app, "I stopped typing, sir. I heard nothing for two minutes.");
                    }
                    break;
                }
                Step::Listen => {
                    if let Some(session) = crate::wakeword_oww::start_typing_capture() {
                        // No wake sound here: the owner wants it only for the hotkey and the wake word "Nexus".
                        let _ = FIRST_CAPTURE.compare_exchange(0, session, Ordering::SeqCst, Ordering::SeqCst);
                        crate::window_manager::show_orb_interactive(&app);
                        let _ = tauri::Emitter::emit(&app, "orb:key_held", true);
                        let _ = tauri::Emitter::emit(&app, "orb:hold", ());
                    }
                }
                Step::Wait => {}
            }
            std::thread::sleep(TICK);
        }
    });
}

/// End hands-free typing, if it is running. The text stays where it is.
pub(crate) fn end<R: Runtime>(app: &AppHandle<R>, why: &str) {
    if !STREAMING.swap(false, Ordering::SeqCst) {
        return;
    }
    GENERATION.fetch_add(1, Ordering::SeqCst);
    *STREAM.lock() = None;
    crate::orchestrator::set_dictation_active(false);
    crate::wakeword_oww::abort_stt_capture();
    let _ = tauri::Emitter::emit(app, "orb:key_held", false);
    let _ = tauri::Emitter::emit(app, "orb:hold_end", ());
    tracing::info!("[TYPE] hands-free typing ended: {why}");
}

fn say<R: Runtime>(app: &AppHandle<R>, line: &str) {
    if active() {
        NOTICES.fetch_add(1, Ordering::SeqCst);
        crate::wakeword_oww::abort_stt_capture();
    }
    crate::orchestrator::announce(app, line);
}

/// Speech-to-text failed during hands-free typing: end it, and say so.
pub(crate) fn stream_stt_failed<R: Runtime>(app: &AppHandle<R>) {
    end(app, "speech-to-text failed");
    say(app, "I couldn't reach speech recognition, sir, so I stopped typing.");
}

/// One transcribed sentence of the stream, in the order spoken. Blocking.
pub(crate) fn sentence<R: Runtime>(app: &AppHandle<R>, heard: crate::stt::Dictated) {
    if heard.text.trim().is_empty() {
        // silence or engine noise between sentences: nothing was said
        if let Some(reason) = heard.dropped {
            tracing::info!("[TYPE] sentence dropped ({reason})");
        }
        return;
    }
    let text = heard.text.as_str();
    if !active() {
        // typing ended while this sentence was being transcribed: keep it rather than lose it
        keep(app, text);
        return;
    }
    let (window, told_no_box) = match STREAM.lock().as_mut() {
        Some(s) => {
            s.last_sentence = Some(Instant::now());
            (s.window, s.told_no_box)
        }
        None => {
            keep(app, text);
            return;
        }
    };
    if window == 0 && is_start_line(text) {
        tracing::info!("[TYPE] sentence dropped (own start line)");
        return;
    }
    // Several boxes were offered: "one", "two"… picks one (anything else is dictation and the offer is dropped).
    let pending = STREAM.lock().as_mut().map(|s| std::mem::take(&mut s.choices)).unwrap_or_default();
    if !pending.is_empty() {
        if let Some(n) = crate::text_target::choice_number(text) {
            crate::text_target::restore_if_nexus();
            match pending.get(n - 1).map(crate::text_target::focus_choice) {
                Some(Ok(())) => say(app, "Got it, sir. Go ahead."),
                Some(Err(why)) => {
                    tracing::warn!("[TYPE] chosen box not focused: {why}");
                    say(app, "I couldn't put the cursor there, sir. Click where you want the text.");
                }
                None => {
                    // keep the offer for a valid number
                    if let Some(s) = STREAM.lock().as_mut() {
                        s.choices = pending;
                    }
                    say(app, &format!("There's no box number {n}, sir."));
                }
            }
            return;
        }
    }
    // "Send it?" was asked: yes sends, no keeps typing, anything else is dictation (and the question is dropped).
    let asking = STREAM.lock().as_mut().map(|s| std::mem::take(&mut s.asking_send)).unwrap_or(false);
    if asking {
        match yes_or_no(text) {
            Some(true) => {
                end(app, "send");
                let line = send_and_check(window);
                say(app, &line);
                return;
            }
            Some(false) => {
                say(app, "Okay, not sent, sir.");
                return;
            }
            None => {}
        }
    }
    match classify(text) {
        Sentence::Done => {
            end(app, "done");
            say(app, "Done, sir.");
        }
        Sentence::Send => {
            end(app, "send");
            let line = send_and_check(window);
            say(app, &line);
        }
        Sentence::SendAsk => {
            if window == 0 {
                say(app, "I haven't typed anything yet, sir.");
            } else {
                if let Some(s) = STREAM.lock().as_mut() {
                    s.asking_send = true;
                }
                say(app, "Send it?");
            }
        }
        Sentence::Text => {
            wait_for_modifiers();
            // a NEXUS window (the sidebar) that took the foreground is not "another window": give it back first
            crate::text_target::restore_if_nexus();
            let now = foreground_window();
            if let Some(why) = typing_block(modifiers_down(), window, now) {
                tracing::warn!("[TYPE] not typed: {why}");
                end(app, why);
                not_typed(app, text, &format!("I stopped typing, sir: {why}."), true);
                return;
            }
            match ensure_box() {
                Ok(()) => {}
                Err(BoxMiss::NoBox(seen)) => {
                    tracing::warn!("[TYPE] not typed: no text box ({seen})");
                    keep(app, text);
                    if !told_no_box {
                        if let Some(s) = STREAM.lock().as_mut() {
                            s.told_no_box = true;
                        }
                        say(app, "I can't find a text box here, sir. Click where you want the text.");
                    }
                    return;
                }
                Err(BoxMiss::Several(list)) => {
                    // the words are kept on screen (Copy / Type again); the user picks the box, then goes on
                    keep(app, text);
                    let line = offer_choices(list);
                    say(app, &line);
                    return;
                }
            }
            let outcome = crate::dictation::dictate(text, dictionary(app));
            tracing::info!("[TYPE] sentence {}", outcome_note(&outcome));
            match outcome {
                crate::dictation::Outcome::Refused { why, keep } => not_typed(app, text, &why, keep),
                crate::dictation::Outcome::Typed(_) | crate::dictation::Outcome::Unconfirmed => {
                    if let Some(s) = STREAM.lock().as_mut() {
                        s.window = now;
                    }
                    note_ready(now);
                }
                _ => {}
            }
        }
    }
}

/// "send it" said after typing has ended still sends, for this long, in the window the text went into.
const READY_WITHIN: Duration = Duration::from_secs(120);
/// How long an app gets to take a sent message out of its box before NEXUS looks again.
const SEND_SETTLE: Duration = Duration::from_millis(700);
/// The window NEXUS last typed into, and when (for "send it" after typing ended).
static READY: parking_lot::Mutex<Option<(u64, Instant)>> = parking_lot::const_mutex(None);

/// NEXUS typed into `window`: a "send it" in the next two minutes sends there (also used by drafts NEXUS wrote).
pub(crate) fn note_ready(window: u64) {
    if window != 0 {
        *READY.lock() = Some((window, Instant::now()));
    }
}

/// A draft NEXUS wrote is in the window in front: "send it" in the next two minutes sends it.
pub(crate) fn note_ready_here() {
    note_ready(foreground_window());
}

/// The answer to "Send it?": `Some(true)` send, `Some(false)` don't, `None` it was not an answer. Pure.
pub(crate) fn yes_or_no(text: &str) -> Option<bool> {
    let lower = text.to_lowercase();
    let words: Vec<&str> = lower.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    match words.join(" ").as_str() {
        "yes" | "yeah" | "yep" | "yup" | "yes please" | "yes send" | "yes send it" | "send" | "send it" | "sure"
        | "do it" | "go ahead" | "haan" | "ha" | "han" => Some(true),
        "no" | "nope" | "not yet" | "don t" | "dont" | "don t send" | "do not send" | "cancel" | "wait" | "nahi" => {
            Some(false)
        }
        _ => None,
    }
}

/// Press the app's send key in `window` (where the text went) and check the message left the box. The line to say.
/// Never presses twice: after the key, only a single, plainly named "Send" button in the same box's window.
fn send_and_check(window: u64) -> String {
    if window == 0 {
        return "I haven't typed anything, sir, so I didn't send.".into();
    }
    wait_for_modifiers();
    crate::text_target::restore_if_nexus();
    if typing_block(modifiers_down(), window, foreground_window()).is_some() {
        return "You've moved to another window, sir, so I didn't send.".into();
    }
    if let Some(why) = crate::dictation::refusal_now() {
        return why;
    }
    let before = crate::text_target::focused_text();
    if before.as_ref().is_some_and(|b| b.len == 0) {
        return "The message box is empty, sir, so I didn't send.".into();
    }
    if let Err(e) = press_send() {
        tracing::warn!("[TYPE] send key failed: {e}");
        return "I couldn't press send, sir.".into();
    }
    *READY.lock() = None;
    std::thread::sleep(SEND_SETTLE);
    let landed = crate::text_target::send_landed(before.as_ref(), crate::text_target::focused_text().as_ref());
    tracing::info!("[TYPE] send: key pressed, landed={landed:?}");
    match landed {
        Some(true) => "Sent, sir.".into(),
        None => "I pressed send, sir.".into(),
        Some(false) => {
            if crate::text_target::press_send_button() {
                std::thread::sleep(SEND_SETTLE);
                let again = crate::text_target::send_landed(before.as_ref(), crate::text_target::focused_text().as_ref());
                tracing::info!("[TYPE] send: button pressed, landed={again:?}");
                if again != Some(false) {
                    return "Sent, sir.".into();
                }
            }
            "I pressed send, sir, but the message is still in the box. Please check it.".into()
        }
    }
}

/// "send it" said after typing ended (or after a draft NEXUS wrote): sends in that window if it was in the last two
/// minutes. The line to say. Blocking.
pub(crate) fn send_ready_now() -> String {
    let ready = *READY.lock();
    match ready {
        Some((window, at)) if at.elapsed() <= READY_WITHIN => send_and_check(window),
        _ => "There's nothing ready to send, sir.".into(),
    }
}

/// Mail apps send with Ctrl+Enter; chats send with Enter. Pure.
pub(crate) fn sends_with_ctrl_enter(title: &str, process: &str) -> bool {
    let title = title.to_lowercase();
    process.eq_ignore_ascii_case("outlook.exe") || title.contains("gmail") || title.contains("outlook")
}

fn press_send() -> Result<(), String> {
    let title = crate::browser_url::foreground_window_title().unwrap_or_default();
    let process = crate::browser_url::foreground_process_name().unwrap_or_default();
    if sends_with_ctrl_enter(&title, &process) {
        crate::live::commands::keyboard::press_hotkey(&["ctrl", "enter"])
    } else {
        crate::live::commands::keyboard::press_key("enter")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: Duration = Duration::from_secs(1);

    #[test]
    fn only_a_place_you_can_write_counts_as_a_text_box() {
        assert!(is_text_box(Control::Edit, None, false));
        assert!(is_text_box(Control::Edit, Some(false), false));
        assert!(!is_text_box(Control::Edit, Some(true), false), "a read-only field");
        assert!(!is_text_box(Control::Document, Some(true), false), "a web page");
        assert!(is_text_box(Control::Document, Some(false), false), "a mail body");
        assert!(is_text_box(Control::Document, None, true), "an editor's page");
        assert!(!is_text_box(Control::Document, None, false));
        assert!(is_text_box(Control::Container, Some(false), false));
        assert!(!is_text_box(Control::Container, None, true));
        assert!(!is_text_box(Control::Other, Some(false), true), "a list item or a button");
    }

    #[test]
    fn done_ends_and_sending_needs_the_name() {
        for t in ["done", "Done.", "Nexus, done", "stop typing", "okay done typing", "Nexus stop", "Close ghost writer.",
            "stop ghostwriter"] {
            assert_eq!(classify(t), Sentence::Done, "{t}");
        }
        for t in ["Nexus, send.", "nexus send it", "Hey Nexus, send the message"] {
            assert_eq!(classify(t), Sentence::Send, "{t}");
        }
    }

    #[test]
    fn a_bare_send_it_asks_first_but_inside_a_sentence_it_is_text() {
        for t in ["send", "Send it.", "send the message", "okay send it"] {
            assert_eq!(classify(t), Sentence::SendAsk, "{t}");
        }
        for t in ["please send it by Friday", "send it to Ravi tomorrow", "can you send it"] {
            assert_eq!(classify(t), Sentence::Text, "{t}");
        }
        for t in ["Yes.", "yeah", "yes, send it", "go ahead", "Haan"] {
            assert_eq!(yes_or_no(t), Some(true), "{t}");
        }
        for t in ["No.", "not yet", "don't send", "cancel"] {
            assert_eq!(yes_or_no(t), Some(false), "{t}");
        }
        for t in ["yes I will be there", "no problem at all", "hello"] {
            assert_eq!(yes_or_no(t), None, "{t}");
        }
    }

    #[test]
    fn everything_else_is_text() {
        for t in [
            "stop",
            "cancel",
            "send me the file tomorrow",
            "I am done with the report",
            "Nexus, send me the file",
            "see you tomorrow, Nexus send",
            "Nexus is the name of the app",
            "next send",
        ] {
            assert_eq!(classify(t), Sentence::Text, "{t}");
        }
    }

    #[test]
    fn the_microphone_opens_after_the_announcement_and_reopens_at_once() {
        let none = Duration::ZERO;
        let ask = |capturing, speaking, since, quiet, settle| {
            decide(true, false, capturing, speaking, since, quiet, none, ANNOUNCE_WAIT, settle)
        };
        // not announced yet: wait, but not for ever
        assert_eq!(ask(false, false, S, None, SETTLE), Step::Wait);
        assert_eq!(ask(false, false, ANNOUNCE_WAIT, None, SETTLE), Step::Listen);
        assert_eq!(ask(false, true, S, Some(none), START_SETTLE), Step::Wait, "NEXUS is speaking");
        assert_eq!(ask(false, false, S, Some(Duration::from_millis(300)), SETTLE), Step::Wait, "a notice's echo");
        assert_eq!(ask(false, false, S, Some(SETTLE), SETTLE), Step::Listen);
        assert_eq!(ask(false, false, S, Some(START_SETTLE), START_SETTLE), Step::Listen, "right after the start line");
        assert_eq!(ask(true, false, S, Some(S), SETTLE), Step::Wait, "already recording");
    }

    #[test]
    fn typing_ends_when_stopped_blocked_or_quiet() {
        assert_eq!(decide(false, false, false, false, S, Some(S), Duration::ZERO, ANNOUNCE_WAIT, SETTLE), Step::End);
        assert_eq!(decide(true, true, false, false, S, Some(S), Duration::ZERO, ANNOUNCE_WAIT, SETTLE), Step::End);
        assert_eq!(decide(true, false, true, false, S, Some(S), IDLE_END, ANNOUNCE_WAIT, SETTLE), Step::End);
    }

    #[test]
    fn nothing_is_typed_or_sent_with_modifiers_held_or_in_another_window() {
        assert!(typing_block(true, 5, 5).is_some(), "letters would become shortcuts");
        assert!(typing_block(false, 5, 6).is_some(), "the window changed");
        assert_eq!(typing_block(false, 5, 5), None);
        assert_eq!(typing_block(false, 0, 7), None, "nothing typed yet");
    }

    #[test]
    fn mail_sends_with_ctrl_enter() {
        assert!(sends_with_ctrl_enter("Inbox - Gmail - Brave", "brave.exe"));
        assert!(sends_with_ctrl_enter("Re: hello", "OUTLOOK.EXE"));
        assert!(!sends_with_ctrl_enter("WhatsApp", "whatsapp.exe"));
    }

    #[test]
    fn every_empty_result_has_a_line_that_says_what_happened() {
        assert_eq!(nothing_line(None), nothing_line(Some("quiet")));
        assert_eq!(nothing_line(Some("too_short")), "I didn't hear anything, sir.");
        assert_eq!(nothing_line(Some("prompt_echo")), "I didn't catch any words, sir.");
    }

    #[test]
    fn kept_words_are_shown_as_they_would_have_been_typed() {
        assert_eq!(readable("dear sam comma new line thanks"), "Dear sam,\nThanks");
        assert_eq!(readable("um"), "", "nothing worth keeping");
    }

    /// The paths that receive a transcript must each end by typing, keeping or saying something.
    #[test]
    fn no_dictation_path_ends_in_silence() {
        let src = include_str!("typing.rs");
        let held = src.split("pub(crate) fn deliver_held").nth(1).unwrap().split("pub(crate) fn held_nothing").next().unwrap();
        for exit in held.split("return;").take(held.matches("return;").count()) {
            assert!(exit.contains("say(app") || exit.contains("not_typed(app"), "a held capture returns without a word");
        }
        let wake = include_str!("wakeword_oww.rs");
        for call in ["typing::deliver_held(", "typing::held_failed(", "typing::held_nothing(", "typing::held_refused_voice(",
            "typing::keep(", "typing::sentence(", "typing::stream_stt_failed("] {
            assert!(wake.contains(call), "the capture thread no longer calls {call}");
        }
        let dictation = wake.split("                if stream_sentence {").nth(1).unwrap().split("crate::turn_pending::mark(session").next().unwrap();
        assert_eq!(dictation.matches("crate::stt::transcribe_dictation(").count(), 2, "both typing paths");
        assert!(!dictation.contains("transcribe_samples(") && !dictation.contains("transcribe_local("),
            "dictation must not use the command filter");
        let muted = wake.split("let suppressed = hand_muted").nth(1).unwrap().split(';').next().unwrap();
        assert!(muted.contains("crate::typing::active()"), "a wake word during hands-free typing starts a second turn");
    }

    fn field(typable: bool) -> Field {
        Field { process: "app.exe".into(), control: "Document".into(), read_only: Some(!typable), typable }
    }

    #[test]
    fn a_field_described_late_is_found_on_the_second_look() {
        let mut looks = vec![Ok(field(true)), Ok(field(false))];
        assert_eq!(look_twice(|| looks.pop().unwrap(), Duration::ZERO), Ok(()));
        let mut looks = vec![Ok(field(true)), Err("app=a.exe field unreadable".to_string())];
        assert_eq!(look_twice(|| looks.pop().unwrap(), Duration::ZERO), Ok(()), "an error is looked at again too");
        let mut count = 0;
        let seen = look_twice(|| { count += 1; Ok(field(false)) }, Duration::ZERO).unwrap_err();
        assert_eq!(count, 2, "exactly two looks");
        assert_eq!(seen, "app=app.exe control=Document read_only=Some(true)", "the log says what was seen");
        let mut count = 0;
        assert_eq!(look_twice(|| { count += 1; Ok(field(true)) }, Duration::ZERO), Ok(()));
        assert_eq!(count, 1, "no second look when the first finds it");
    }

    #[test]
    fn every_kept_sentence_survives_the_next_one() {
        let mut slot = None;
        assert_eq!(add_kept(&mut slot, "meet at five").as_deref(), Some("Meet at five"));
        assert_eq!(add_kept(&mut slot, "bring the notes.").as_deref(), Some("Meet at five Bring the notes."));
        assert_eq!(add_kept(&mut slot, "um"), None, "nothing to add");
        assert_eq!(slot.as_ref().map(|(t, _)| t.as_str()), Some("Meet at five Bring the notes."));
        slot = Some(("old words".into(), Instant::now().checked_sub(KEEP_FOR).unwrap_or_else(Instant::now)));
        if slot.as_ref().unwrap().1.elapsed() >= KEEP_FOR {
            assert_eq!(add_kept(&mut slot, "new words").as_deref(), Some("New words"), "expired words are dropped");
        }
    }

    #[test]
    fn the_start_line_alternates_and_the_microphone_follows_it_closely() {
        assert_eq!(start_line(0), "Ghostwriter on, sir.");
        assert_eq!(start_line(1), "Ghostwriter initialized, sir.");
        assert_eq!(start_line(2), start_line(0));
        assert!(START_TAIL + START_SETTLE <= Duration::from_millis(400), "words said right after the line are not lost");
        assert_eq!(speech_tail(Some("typing_start_7")), Some(START_TAIL));
        assert_eq!(speech_tail(Some("5f2cd5e79f18")), None, "every other line keeps the usual time");
        assert_eq!(speech_tail(None), None);
        let voices = include_str!("tts.rs");
        for line in START_LINES {
            assert!(voices.contains(&format!("\"{}\",", line.trim_end_matches('.'))), "not a stock voice line: {line}");
        }
        assert!(voices.contains("crate::typing::speech_tail("), "the voice no longer shortens the tail");
        let screen = include_str!("../../frontend/src/net/orchestrator.ts");
        assert!(screen.contains(&format!("\"{START_REQUEST_PREFIX}\"")), "the screen no longer knows the start line");
    }

    #[test]
    fn nexus_never_types_its_own_start_line() {
        for t in ["Ghostwriter on, sir.", "ghost writer on sir", "Ghostwriter initialised, sir."] {
            assert!(is_start_line(t), "{t}");
        }
        for t in ["sir", "Ghostwriter on, sir, and then some", "the ghostwriter is on", ""] {
            assert!(!is_start_line(t), "{t}");
        }
    }

    #[test]
    fn hands_free_typing_looks_for_the_box_then_says_it_is_on() {
        let src = include_str!("typing.rs");
        let start = src.split("pub(crate) fn start_stream").nth(1).unwrap().split("while active()").next().unwrap();
        let look = start.find("match ensure_box()").expect("the box is looked for (and found) first");
        let line = start.find("announce_typing_start(&app, line)").expect("then it says it is on");
        let none = start.find("I can't find a text box here").expect("or it says where to click");
        let several = start.find("offer_choices(list)").expect("or it asks which box");
        assert!(look < none && none < several && several < line);
        assert!(!start.contains("play_for_wake"), "the spoken line is the signal, not the wake sound again");
        assert!(start.contains("settle = START_SETTLE;"), "the microphone follows the start line at once");
        assert!(
            src[..src.find("#[cfg(test)]").unwrap()].contains("if window == 0 && is_start_line(text) {"),
            "an echo of the start line is not typed"
        );
        // the shipping code only: this test would otherwise find its own strings
        let prod = &src[..src.find("#[cfg(test)]").unwrap()];
        // The wake sound belongs to the hotkey and the word "Nexus" only (owner): typing never plays it, voice or not.
        assert!(!prod.contains("wake_cue::"), "hands-free typing plays no wake sound");
        let again = src.split("pub async fn typing_kept_type").nth(1).unwrap().split("pub fn typing_kept_dismiss").next().unwrap();
        assert!(again.contains("type_kept(&words, found.is_err())"), "outside a recognised box the words are pasted, never keyed");
        let router = include_str!("orchestrator.rs");
        let arm = router.split("ParsedIntent::StartDictation => {").nth(1).unwrap().split("ParsedIntent::StopDictation").next().unwrap();
        assert!(arm.contains("if crate::ghost::session_active()"), "outside Ghost Mode the router adds no second line");
    }

    #[test]
    fn the_words_are_never_logged() {
        let src = include_str!("typing.rs");
        let prod = &src[..src.find("#[cfg(test)]").unwrap_or(src.len())];
        for line in prod.lines().filter(|l| l.contains("tracing::")) {
            assert!(!line.contains("{text") && !line.contains(", text"), "{line}");
        }
    }
}
