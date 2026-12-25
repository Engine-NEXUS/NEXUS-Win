//! The decisions, without Windows: what is a message box, which button is Send, is this the owner's own chat, and what
//! may be written into the report.

use std::collections::BTreeSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Button,
    Box,
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Area {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Area {
    pub fn is_empty(&self) -> bool {
        self.right <= self.left || self.bottom <= self.top
    }
    pub fn covers(&self, other: &Area) -> bool {
        // a maximised window reaches a few pixels past the screen, and so may the one behind it
        const SLACK: i32 = 12;
        !self.is_empty()
            && self.left <= other.left + SLACK
            && self.top <= other.top + SLACK
            && self.right + SLACK >= other.right
            && self.bottom + SLACK >= other.bottom
    }
    fn middle(&self) -> (i32, i32) {
        ((self.left + self.right) / 2, (self.top + self.bottom) / 2)
    }
}

/// One control as the accessibility tree shows it. `name` and `text` never leave the program.
#[derive(Debug, Clone)]
pub struct Control {
    pub kind: Kind,
    pub name: String,
    /// What a box holds (empty for everything else).
    pub text: String,
    pub area: Area,
    pub enabled: bool,
    pub offscreen: bool,
    /// Can be pressed without the mouse.
    pub pressable: bool,
    /// Can be filled without the keyboard.
    pub fillable: bool,
}

/// The only names that may be written down: fixed words of the apps' own buttons. Everything else could be a person, a
/// chat or a song.
const LABELS: &[&str] = &[
    "Send", "Play", "Pause", "Next", "Previous", "Search", "Attach", "Emoji", "Voice message", "Type a message", "Open Miniplayer",
    "Close Miniplayer", "New chat", "Home", "Search or start a new chat",
];

pub fn known_label(name: &str) -> Option<&'static str> {
    let name = name.trim();
    LABELS.iter().find(|l| l.eq_ignore_ascii_case(name)).copied()
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Summary {
    pub controls: usize,
    pub buttons: usize,
    pub named_buttons: usize,
    pub pressable_buttons: usize,
    pub boxes: usize,
    pub fillable_boxes: usize,
    pub offscreen_buttons: usize,
    pub labels: BTreeSet<&'static str>,
}

pub fn summary(controls: &[Control]) -> Summary {
    let mut s = Summary { controls: controls.len(), ..Summary::default() };
    for c in controls {
        match c.kind {
            Kind::Button => {
                s.buttons += 1;
                s.named_buttons += usize::from(!c.name.trim().is_empty());
                s.pressable_buttons += usize::from(c.pressable);
                s.offscreen_buttons += usize::from(c.offscreen);
            }
            Kind::Box => {
                s.boxes += 1;
                s.fillable_boxes += usize::from(c.fillable);
            }
            Kind::Other => continue,
        }
        s.labels.extend(known_label(&c.name));
    }
    s
}

/// Rich text boxes add line ends and invisible marks of their own.
pub fn plain(text: &str) -> String {
    text.chars().filter(|c| !matches!(c, '\u{200b}' | '\u{feff}' | '\u{fffc}' | '\u{2060}')).collect::<String>().trim().to_string()
}

/// The box that holds exactly the test text. More than one: none, because then it is not clear which.
pub fn box_with(controls: &[Control], text: &str) -> Option<usize> {
    only(controls.iter().enumerate().filter(|(_, c)| c.kind == Kind::Box && plain(&c.text) == text).map(|(i, _)| i))
}

/// The one enabled, pressable button named Send in the row of the box, right of its middle.
pub fn send_button(controls: &[Control], message_box: usize) -> Option<usize> {
    let row = controls[message_box].area;
    if row.is_empty() {
        return None;
    }
    only(controls.iter().enumerate().filter(|(_, c)| {
        let (x, y) = c.area.middle();
        c.kind == Kind::Button
            && c.enabled
            && c.pressable
            && c.name.trim().eq_ignore_ascii_case("send")
            && !c.area.is_empty()
            && y >= row.top - 40
            && y <= row.bottom + 40
            && x >= row.middle().0
    }).map(|(i, _)| i))
}

/// Does the top of the open chat say that it is the owner's own ("Name (You)", "Message yourself", or the number)?
/// Only what stands above the message box counts, never the chat list on the left.
pub fn is_own_chat(controls: &[Control], message_box: usize, window: Area, number: &str) -> bool {
    let row = controls[message_box].area;
    if row.is_empty() || window.is_empty() {
        return false;
    }
    let head_ends = window.top + (window.bottom - window.top) / 4;
    controls.iter().any(|c| {
        let (_, y) = c.area.middle();
        c.kind != Kind::Box
            && !c.area.is_empty()
            && c.area.left >= row.left - 160
            && y < head_ends
            && c.area.bottom <= row.top
            && names_the_owner(&c.name, number)
    })
}

fn names_the_owner(name: &str, number: &str) -> bool {
    let lower = name.to_lowercase();
    let digits: String = name.chars().filter(char::is_ascii_digit).collect();
    lower.contains("(you)") || lower.contains("message yourself") || (number.len() >= 8 && digits == number)
}

fn only(mut found: impl Iterator<Item = usize>) -> Option<usize> {
    let first = found.next()?;
    found.next().is_none().then_some(first)
}

/// A number with its country code, digits only.
pub fn phone(raw: &str) -> Option<String> {
    if raw.chars().any(|c| !(c.is_ascii_digit() || " +-()".contains(c))) {
        return None;
    }
    let digits: String = raw.chars().filter(char::is_ascii_digit).collect();
    ((8..=15).contains(&digits.len()) && !digits.starts_with('0')).then_some(digits)
}

pub fn whatsapp_link(number: &str, text: &str) -> String {
    let mut link = format!("whatsapp://send?phone={number}&text=");
    for b in text.bytes() {
        match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' => link.push(b as char),
            _ => link.push_str(&format!("%{b:02X}")),
        }
    }
    link
}

pub fn yes_no(v: bool) -> &'static str {
    if v { "yes" } else { "NO" }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WINDOW: Area = Area { left: 0, top: 0, right: 1200, bottom: 800 };

    fn c(kind: Kind, name: &str, text: &str, (left, top, right, bottom): (i32, i32, i32, i32)) -> Control {
        Control {
            kind, name: name.into(), text: text.into(), area: Area { left, top, right, bottom }, enabled: true, offscreen: false,
            pressable: kind == Kind::Button, fillable: kind == Kind::Box,
        }
    }

    /// Chat list on the left, the open chat on the right.
    fn chat(head: &str, text: &str) -> Vec<Control> {
        vec![
            c(Kind::Box, "Search or start a new chat", "", (20, 60, 380, 90)),
            c(Kind::Other, "Asha (You)", "", (20, 120, 380, 180)),
            c(Kind::Other, head, "", (460, 20, 700, 50)),
            c(Kind::Button, "Attach", "", (420, 740, 450, 780)),
            c(Kind::Box, "Type a message", text, (460, 740, 1100, 780)),
            c(Kind::Button, "Send", "", (1120, 740, 1160, 780)),
        ]
    }

    #[test]
    fn the_message_box_is_the_one_box_that_holds_the_text() {
        assert_eq!(box_with(&chat("Asha (You)", "NEXUS test 1\n\u{feff}"), "NEXUS test 1"), Some(4));
        assert_eq!(box_with(&chat("Asha (You)", "old draft NEXUS test 1"), "NEXUS test 1"), None, "a draft was there before");
        let mut two = chat("Asha (You)", "NEXUS test 1");
        two[0].text = "NEXUS test 1".into();
        assert_eq!(box_with(&two, "NEXUS test 1"), None);
    }

    #[test]
    fn only_one_plain_send_button_beside_the_box_counts() {
        let good = chat("x", "t");
        assert_eq!(send_button(&good, 4), Some(5));
        for change in [
            (|v: &mut Vec<Control>| v[5].enabled = false) as fn(&mut Vec<Control>),
            |v| v[5].pressable = false,
            |v| v[5].name = "Voice message".into(),
            |v| v[5].name = "Send money".into(),
            |v| v[5].area = Area { left: 1120, top: 200, right: 1160, bottom: 240 },
            |v| v[5].area = Area::default(),
            |v| v.push(v[5].clone()),
        ] {
            let mut v = good.clone();
            change(&mut v);
            assert_eq!(send_button(&v, 4), None);
        }
    }

    #[test]
    fn the_chat_list_never_proves_whose_chat_is_open() {
        assert!(is_own_chat(&chat("Asha (You)", "t"), 4, WINDOW, "919876543210"));
        assert!(is_own_chat(&chat("+91 98765 43210", "t"), 4, WINDOW, "919876543210"));
        // "Asha (You)" stands in the list in every one of these
        for head in ["Mummy", "", "+91 98765 43211", "Thank you", "3210"] {
            assert!(!is_own_chat(&chat(head, "t"), 4, WINDOW, "919876543210"), "{head}");
        }
        let mut said = chat("Mummy", "t");
        said.push(c(Kind::Other, "see (you) there", "", (460, 400, 700, 430)));
        assert!(!is_own_chat(&said, 4, WINDOW, "919876543210"), "a message is not the header");
        assert!(!is_own_chat(&chat("Asha (You)", "t"), 4, Area::default(), "919876543210"));
    }

    #[test]
    fn the_report_can_hold_only_fixed_words() {
        let mut v = chat("Mummy", "secret text");
        v.push(c(Kind::Button, "Play Tum Hi Ho by Arijit", "", (0, 0, 9, 9)));
        v.push(c(Kind::Button, "", "", (0, 0, 9, 9)));
        let s = summary(&v);
        assert_eq!((s.controls, s.buttons, s.named_buttons, s.boxes), (8, 4, 3, 2));
        let shown = format!("{s:?}");
        for private in ["Mummy", "secret", "Asha", "Tum Hi Ho"] {
            assert!(!shown.contains(private), "{shown}");
        }
        assert!(s.labels.contains("Send") && s.labels.contains("Attach"));
    }

    #[test]
    fn numbers_and_links() {
        assert_eq!(phone("+91 98765-43210").as_deref(), Some("919876543210"));
        for bad in ["", "12345", "098765 43210", "my number", "91987654321098765", "919876543210&text=x"] {
            assert_eq!(phone(bad), None, "{bad}");
        }
        assert_eq!(whatsapp_link("919876543210", "NEXUS test 1&2"), "whatsapp://send?phone=919876543210&text=NEXUS%20test%201%262");
    }

    #[test]
    fn a_maximised_window_covers_the_one_behind_it() {
        let screen = Area { left: -8, top: -8, right: 1928, bottom: 1048 };
        assert!(screen.covers(&Area { left: 100, top: 100, right: 900, bottom: 700 }));
        assert!(screen.covers(&screen));
        assert!(!Area { left: 0, top: 0, right: 500, bottom: 500 }.covers(&screen));
        assert!(!Area::default().covers(&Area::default()));
    }
}
