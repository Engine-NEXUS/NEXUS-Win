//! Keyboard simulation — type text, press keys, press hotkey combos.
//!
//! Uses `enigo` (cross-platform) for input simulation and `arboard` for
//! clipboard-paste (the OpenDex pattern that avoids autocomplete corruption).
//!
//! Key mapping inspired by OpenDex's `keyFromToken()` in computer/skill.ts.
//! Clipboard-paste pattern inspired by OpenDex's `pasteText()`.
//!
//! Why clipboard paste > character-by-character typing:
//!   Typing "hi what are u doing" into WhatsApp character by character can
//!   trigger autocomplete suggestions that corrupt the text (e.g., "u" →
//!   "you" or "doing" → "doing?"). Clipboard paste is instant and bypasses
//!   autocomplete entirely. We restore the previous clipboard contents
//!   after pasting.

use enigo::{
    Direction::{Click, Press, Release},
    Enigo, Key, Keyboard, Settings,
};
use std::thread;
use std::time::Duration;

/// Is `text` delivered by pasting? Long text, and anything with a line break: typed as keys, a line break presses
/// Enter, which sends a chat message or runs a command. Pure.
pub(crate) fn by_paste(text: &str) -> bool {
    text.len() > 50 || text.contains(['\n', '\r'])
}

/// Pause between typed characters. Without real keys (see [`type_text`]) it only makes garbling rarer: measured live on
/// 2026-12-21, 20 ms was right 12 of 12 times, then 2 of 4 on the same laptop a little later.
pub(crate) const CHAR_GAP: Duration = Duration::from_millis(20);

/// Type text into the currently focused input field.
///
/// Short one-line text is typed, the rest pasted ([`by_paste`]). On Windows it is typed with REAL keys: a character sent as
/// Unicode is only looked up when the app handles the key, so an app that is busy reads a later one ("sentence" became
/// "nnnnnnce" in the new Notepad), while a real key carries itself. Notepad frozen for 300 ms: Unicode 0 of 4 right, real
/// keys 8 of 8. Text the keyboard layout cannot type is pasted.
pub fn type_text(text: &str) -> Result<(), String> {
    tracing::info!("live: typing {} chars", text.len());
    if by_paste(text) {
        return paste_text(text);
    }
    #[cfg(target_os = "windows")]
    return match real_keys::plan(text) {
        Some(keys) => real_keys::send(text, &keys),
        None => paste_text(text),
    };
    #[cfg(not(target_os = "windows"))]
    for (i, c) in text.chars().enumerate() {
        if i > 0 {
            thread::sleep(CHAR_GAP);
        }
        type_unicode(c)?;
    }
    #[cfg(not(target_os = "windows"))]
    Ok(())
}

/// One character, not tied to any key.
fn type_unicode(c: char) -> Result<(), String> {
    Enigo::new(&Settings::default())
        .map_err(|e| format!("enigo init: {e}"))?
        .text(c.encode_utf8(&mut [0; 4]))
        .map_err(|e| format!("type_text failed: {e}"))
}

/// Typing with the keys of the keyboard layout the front window uses.
#[cfg(target_os = "windows")]
mod real_keys {
    use crate::shortcuts::{exec::send_events, keys::KeyEvent};
    use std::time::Duration;
    use windows::Win32::UI::{
        TextServices::HKL,
        Input::KeyboardAndMouse::{GetAsyncKeyState, GetKeyState, GetKeyboardLayout, ToUnicodeEx, VkKeyScanExW},
        WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId},
    };

    const SHIFT: u16 = 0x10;
    const CAPS: i32 = 0x14;
    const GAP: Duration = Duration::from_millis(5);
    /// Primary languages whose keyboards may compose Latin letters into another script (Japanese, Chinese, Korean,
    /// Vietnamese and the Indian ones): a real "a" may not arrive as "a" there.
    const COMPOSING: [u16; 17] = [
        0x04, 0x11, 0x12, 0x2A, 0x39, 0x45, 0x46, 0x47, 0x48, 0x49, 0x4A, 0x4B, 0x4C, 0x4D, 0x4E, 0x57, 0x61,
    ];

    /// The key and Shift state for `c`. `key_of` proposes a key, `types` says what it really types; Caps Lock can turn the
    /// Shift state around. Pure.
    pub(super) fn key_for(
        c: char,
        key_of: impl Fn(char) -> Option<(u16, bool)>,
        types: impl Fn(u16, bool) -> Option<char>,
    ) -> Option<(u16, bool)> {
        if c.is_control() {
            return None; // Tab or Enter would leave the field or send it
        }
        let (vk, shift) = key_of(c)?;
        [shift, !shift].into_iter().find(|s| types(vk, *s) == Some(c)).map(|s| (vk, s))
    }

    /// Keys for the whole text, or `None` when a character has no plain or Shift key (AltGr, accents, other scripts).
    pub(super) fn plan(text: &str) -> Option<Vec<(u16, bool)>> {
        let (layout, caps) = unsafe {
            let thread = GetWindowThreadProcessId(GetForegroundWindow(), std::ptr::null_mut());
            let layout = match GetKeyboardLayout(thread) {
                HKL(0) => GetKeyboardLayout(0), // some console windows do not say
                l => l,
            };
            (layout, GetKeyState(CAPS) & 1 != 0)
        };
        plan_on(layout, caps, text)
    }

    pub(super) fn plan_on(layout: HKL, caps: bool, text: &str) -> Option<Vec<(u16, bool)>> {
        if COMPOSING.contains(&(layout.0 as u16 & 0x3FF)) {
            return None;
        }
        let key_of = |c: char| {
            let found = unsafe { VkKeyScanExW(u16::try_from(c as u32).ok()?, layout) };
            matches!(found >> 8, 0 | 1).then_some((found as u16 & 0xFF, found >> 8 == 1))
        };
        let types = |vk: u16, shift: bool| {
            let (mut state, mut out) = ([0u8; 256], [0u16; 4]);
            state[SHIFT as usize] = if shift { 0x80 } else { 0 };
            state[CAPS as usize] = caps as u8;
            // flag 4: do not disturb the keyboard state; a dead key returns a negative number
            let n = unsafe { ToUnicodeEx(vk as u32, 0, &state, &mut out, 4, layout) };
            (n == 1).then(|| char::from_u32(out[0] as u32)).flatten()
        };
        text.chars().map(|c| key_for(c, key_of, types)).collect()
    }

    /// Ctrl, Alt, Shift or Windows is down (the Copilot key holds Windows and Shift): a real letter would be a shortcut.
    fn modifier_down() -> bool {
        [0x10, 0x11, 0x12, 0x5B, 0x5C].into_iter().any(|vk| unsafe { GetAsyncKeyState(vk) } < 0)
    }

    pub(super) fn events((vk, shift): (u16, bool)) -> Vec<KeyEvent> {
        let key = |vk, up| KeyEvent { vk, extended: false, up };
        match shift {
            true => vec![key(SHIFT, false), key(vk, false), key(vk, true), key(SHIFT, true)],
            false => vec![key(vk, false), key(vk, true)],
        }
    }

    pub(super) fn send(text: &str, keys: &[(u16, bool)]) -> Result<(), String> {
        for (c, key) in text.chars().zip(keys) {
            if modifier_down() {
                super::type_unicode(c)?;
                std::thread::sleep(super::CHAR_GAP);
            } else {
                send_events(&events(*key))?;
                std::thread::sleep(GAP);
            }
        }
        Ok(())
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        /// An English layout that is loaded on this computer: Windows answers nothing for one that is not.
        fn english() -> HKL {
            let mut all = [HKL(0); 32];
            let n = unsafe { windows::Win32::UI::Input::KeyboardAndMouse::GetKeyboardLayoutList(&mut all) } as usize;
            *all[..n].iter().find(|l| l.0 & 0x3FF == 0x09).expect("an English keyboard layout")
        }

        #[test]
        fn every_plain_character_has_its_own_key() {
            let text = "Good Morning, it's 5:30 - 100% \"ok\"? (a+b)=c/d & me@x_y!";
            for caps in [false, true] {
                let keys = plan_on(english(), caps, text).expect("all of it is on an English keyboard");
                assert_eq!(keys.len(), text.chars().count());
                assert_eq!(keys[0], (b'G' as u16, !caps), "Caps Lock turns Shift around for letters");
                assert_eq!(keys[1], (b'O' as u16, caps));
                assert_eq!(keys[12], (0xBC, false), "but not for a comma");
            }
        }

        #[test]
        fn what_the_keyboard_cannot_type_is_not_pressed() {
            assert!(plan_on(english(), false, "cafe").is_some());
            for text in ["caf\u{e9}", "\u{928}\u{92e}", "ok \u{1F600}", "a\tb", "a\nb"] {
                assert_eq!(plan_on(english(), false, text), None, "{text:?}");
            }
            for composing in [0x0411_0411, 0xE001_0412u32 as isize, 0x0409_044A] {
                assert_eq!(plan_on(HKL(composing), false, "hello"), None);
            }
            // a dead key (US International apostrophe) types nothing by itself
            assert_eq!(key_for('\'', |_| Some((0xDE, false)), |_, _| None), None);
        }

        #[test]
        fn shift_is_let_go_with_every_letter_and_a_held_modifier_is_asked_about_first() {
            let e = events((b'A' as u16, true));
            assert_eq!(e.iter().map(|e| (e.vk, e.up)).collect::<Vec<_>>(), [(16, false), (65, false), (65, true), (16, true)]);
            assert_eq!(events((b'A' as u16, false)).len(), 2);
            let send = include_str!("keyboard.rs").split("fn send(text").nth(1).unwrap();
            assert!(send.find("modifier_down()").unwrap() < send.find("send_events(").unwrap());
        }
    }
}

/// Paste text via clipboard (Ctrl+V / Cmd+V on macOS).
/// Restores the previous clipboard contents after pasting.
pub(crate) fn paste_text(text: &str) -> Result<(), String> {
    let mut clipboard = arboard::Clipboard::new()
        .map_err(|e| format!("clipboard init: {e}"))?;

    // Save previous clipboard contents
    let prev = clipboard.get_text().unwrap_or_default();

    // Set new text
    clipboard
        .set_text(text.to_string())
        .map_err(|e| format!("clipboard set: {e}"))?;

    // Small delay to ensure clipboard is ready
    thread::sleep(Duration::from_millis(50));

    // Press Ctrl+V (or Cmd+V on macOS)
    let mut enigo = Enigo::new(&Settings::default())
        .map_err(|e| format!("enigo init: {e}"))?;

    let modifier = if cfg!(target_os = "macos") {
        Key::Meta
    } else {
        Key::Control
    };

    enigo
        .key(modifier, Press)
        .map_err(|e| format!("press modifier: {e}"))?;
    enigo
        .key(Key::Unicode('v'), Click)
        .map_err(|e| format!("press V: {e}"))?;
    enigo
        .key(modifier, Release)
        .map_err(|e| format!("release modifier: {e}"))?;

    // Wait for paste to complete
    thread::sleep(Duration::from_millis(120));

    // Restore previous clipboard
    let _ = clipboard.set_text(prev);

    tracing::info!("live: pasted {} chars via clipboard", text.len());
    Ok(())
}

/// Press a single key (e.g., "enter", "escape", "tab").
pub fn press_key(key: &str) -> Result<(), String> {
    tracing::info!("live: pressing key: {key}");
    let mut enigo = Enigo::new(&Settings::default())
        .map_err(|e| format!("enigo init: {e}"))?;

    let k = parse_key(key).ok_or_else(|| format!("unknown key: {key}"))?;
    enigo
        .key(k, Click)
        .map_err(|e| format!("press_key failed: {e}"))?;

    Ok(())
}

/// Press a key combination (e.g., Ctrl+A, Ctrl+Shift+Tab).
/// The last key in the slice is the "main" key; all others are modifiers
/// that are held down during the press.
pub fn press_hotkey(keys: &[&str]) -> Result<(), String> {
    if keys.is_empty() {
        return Err("press_hotkey: no keys provided".to_string());
    }

    tracing::info!("live: pressing hotkey: {:?}", keys);

    let mut enigo = Enigo::new(&Settings::default())
        .map_err(|e| format!("enigo init: {e}"))?;

    // Parse all keys
    let parsed: Vec<Key> = keys
        .iter()
        .map(|k| parse_key(k))
        .collect::<Option<Vec<_>>>()
        .ok_or_else(|| format!("unknown key in hotkey: {:?}", keys))?;

    // Press all modifier keys (all except the last)
    for k in &parsed[..parsed.len() - 1] {
        enigo
            .key(k.clone(), Press)
            .map_err(|e| format!("press modifier: {e}"))?;
    }

    // Click the last key
    enigo
        .key(parsed[parsed.len() - 1].clone(), Click)
        .map_err(|e| format!("click main key: {e}"))?;

    // Release all modifiers in reverse order
    for k in parsed[..parsed.len() - 1].iter().rev() {
        enigo
            .key(k.clone(), Release)
            .map_err(|e| format!("release modifier: {e}"))?;
    }

    Ok(())
}

/// Map a string key name to an enigo Key.
/// Inspired by OpenDex's `keyFromToken()` in computer/skill.ts.
fn parse_key(token: &str) -> Option<Key> {
    let t = token.trim().to_lowercase();

    // Special keys
    let special: &[(&str, Key)] = &[
        ("enter", Key::Return),
        ("return", Key::Return),
        ("tab", Key::Tab),
        ("escape", Key::Escape),
        ("esc", Key::Escape),
        ("space", Key::Space),
        ("spacebar", Key::Space),
        ("backspace", Key::Backspace),
        ("delete", Key::Delete),
        ("del", Key::Delete),
        ("up", Key::UpArrow),
        ("arrowup", Key::UpArrow),
        ("down", Key::DownArrow),
        ("arrowdown", Key::DownArrow),
        ("left", Key::LeftArrow),
        ("arrowleft", Key::LeftArrow),
        ("right", Key::RightArrow),
        ("arrowright", Key::RightArrow),
        ("home", Key::Home),
        ("end", Key::End),
        ("pageup", Key::PageUp),
        ("pgup", Key::PageUp),
        ("pagedown", Key::PageDown),
        ("pgdn", Key::PageDown),
        ("ctrl", Key::Control),
        ("control", Key::Control),
        ("alt", Key::Alt),
        ("option", Key::Alt),
        ("shift", Key::Shift),
        ("cmd", Key::Meta),
        ("command", Key::Meta),
        ("meta", Key::Meta),
        ("win", Key::Meta),
        ("windows", Key::Meta),
        ("super", Key::Meta),
    ];

    for (name, key) in special {
        if t == *name {
            return Some(key.clone());
        }
    }

    // Single character (letters, digits, symbols)
    if t.len() == 1 {
        if let Some(c) = t.chars().next() {
            return Some(Key::Unicode(c));
        }
    }

    // Function keys F1-F12
    if let Some(num) = t.strip_prefix('f') {
        if let Ok(n) = num.parse::<u8>() {
            if (1..=12).contains(&n) {
                return Some(match n {
                    1 => Key::F1,
                    2 => Key::F2,
                    3 => Key::F3,
                    4 => Key::F4,
                    5 => Key::F5,
                    6 => Key::F6,
                    7 => Key::F7,
                    8 => Key::F8,
                    9 => Key::F9,
                    10 => Key::F10,
                    11 => Key::F11,
                    12 => Key::F12,
                    _ => return None,
                });
            }
        }
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_break_is_pasted_never_pressed_as_enter() {
        for text in ["\n", "one\ntwo", "one\r\ntwo", "para\n\n"] {
            assert!(by_paste(text), "{text:?}");
        }
        assert!(!by_paste("a short line"));
        assert!(by_paste(&"long ".repeat(11)));
        // the typing function asks this rule before it presses any key
        let body = include_str!("keyboard.rs").split("pub fn type_text").nth(1).unwrap().split("fn type_unicode").next().unwrap();
        assert!(body.find("if by_paste(text)").unwrap() < body.find("real_keys::plan").unwrap());
    }

    #[test]
    fn test_parse_key_special() {
        assert_eq!(parse_key("enter"), Some(Key::Return));
        assert_eq!(parse_key("Enter"), Some(Key::Return));
        assert_eq!(parse_key("RETURN"), Some(Key::Return));
        assert_eq!(parse_key("esc"), Some(Key::Escape));
        assert_eq!(parse_key("escape"), Some(Key::Escape));
        assert_eq!(parse_key("tab"), Some(Key::Tab));
        assert_eq!(parse_key("space"), Some(Key::Space));
        assert_eq!(parse_key("ctrl"), Some(Key::Control));
        assert_eq!(parse_key("shift"), Some(Key::Shift));
        assert_eq!(parse_key("alt"), Some(Key::Alt));
        assert_eq!(parse_key("cmd"), Some(Key::Meta));
        assert_eq!(parse_key("win"), Some(Key::Meta));
    }

    #[test]
    fn test_parse_key_single_char() {
        assert_eq!(parse_key("a"), Some(Key::Unicode('a')));
        assert_eq!(parse_key("A"), Some(Key::Unicode('a')));
        assert_eq!(parse_key("v"), Some(Key::Unicode('v')));
        assert_eq!(parse_key("1"), Some(Key::Unicode('1')));
    }

    #[test]
    fn test_parse_key_function_keys() {
        assert_eq!(parse_key("f1"), Some(Key::F1));
        assert_eq!(parse_key("f12"), Some(Key::F12));
        // F13-F24 exist in enigo 0.5 but we only map F1-F12
    }

    #[test]
    fn test_parse_key_unknown() {
        assert_eq!(parse_key("unknown"), None);
        assert_eq!(parse_key("xyz"), None);
        assert_eq!(parse_key(""), None);
    }
}
