//! Casual romanization of Devanagari (Hindi) and Telugu script: the way people type in chat.
//!
//! `to_casual_latin("मुझे बहुत भूख लगी है", Lang::Hi)` → "mujhe bahut bhookh lagee hai". A port of
//! `scripts/dictation-bench/transliterate.py` (same rules, same tests): long vowels aa / ee / oo, sh / ch / chh,
//! anusvara as n (m before p/b/m, and at the end of a Telugu word), Hindi word-final and medial schwa deletion
//! ("karte", not "karate"). Latin text and digits pass through. The Devanagari (U+0900) and Telugu (U+0C00) blocks
//! share one layout, so one table indexed by the offset inside the block serves both.
//!
//! Used to read a Hindi/Telugu name heard in a command (`stt::reheard_names`) in English letters, so it can be
//! matched against song titles and the owner's word list by sound.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    Hi,
    Te,
}

impl Lang {
    fn base(self) -> u32 {
        match self {
            Lang::Hi => 0x0900,
            Lang::Te => 0x0C00,
        }
    }
    pub fn code(self) -> &'static str {
        match self {
            Lang::Hi => "hi",
            Lang::Te => "te",
        }
    }
}

fn vowel(off: u32) -> Option<&'static str> {
    Some(match off {
        0x05 => "a",
        0x06 => "aa",
        0x07 => "i",
        0x08 => "ee",
        0x09 => "u",
        0x0A => "oo",
        0x0B => "ri",
        0x0D | 0x0E | 0x0F => "e",
        0x10 => "ai",
        0x11 | 0x12 | 0x13 => "o",
        0x14 => "au",
        _ => return None,
    })
}

fn consonant(off: u32) -> Option<&'static str> {
    Some(match off {
        0x15 => "k",
        0x16 => "kh",
        0x17 => "g",
        0x18 => "gh",
        0x19 => "n",
        0x1A => "ch",
        0x1B => "chh",
        0x1C => "j",
        0x1D => "jh",
        0x1E => "n",
        0x1F => "t",
        0x20 => "th",
        0x21 => "d",
        0x22 => "dh",
        0x23 => "n",
        0x24 => "t",
        0x25 => "th",
        0x26 => "d",
        0x27 => "dh",
        0x28 | 0x29 => "n",
        0x2A => "p",
        0x2B => "ph",
        0x2C => "b",
        0x2D => "bh",
        0x2E => "m",
        0x2F => "y",
        0x30 | 0x31 => "r",
        0x32 | 0x33 | 0x34 => "l",
        0x35 => "v",
        0x36 | 0x37 => "sh",
        0x38 => "s",
        0x39 => "h",
        // Devanagari precomposed nukta letters
        0x58 => "k",
        0x59 => "kh",
        0x5A => "g",
        0x5B => "z",
        0x5C => "r",
        0x5D => "rh",
        0x5E => "f",
        0x5F => "y",
        _ => return None,
    })
}

fn nukta(lat: &str) -> &str {
    match lat {
        "j" => "z",
        "d" => "r",
        "dh" => "rh",
        "ph" => "f",
        other => other,
    }
}

fn matra(off: u32) -> Option<&'static str> {
    Some(match off {
        0x3E => "aa",
        0x3F => "i",
        0x40 => "ee",
        0x41 => "u",
        0x42 => "oo",
        0x43 | 0x44 => "ri",
        0x45 | 0x46 | 0x47 => "e",
        0x48 => "ai",
        0x49 | 0x4A | 0x4B => "o",
        0x4C => "au",
        _ => return None,
    })
}

const VIRAMA: u32 = 0x4D;
const NUKTA_SIGN: u32 = 0x3C;
const ANUSVARA: u32 = 0x02;
const CANDRA: u32 = 0x01;
const VISARGA: u32 = 0x03;

/// Common Hindi words whose chat spelling the rules cannot guess.
fn hindi_word(w: &str) -> Option<&'static str> {
    Some(match w {
        "में" => "mein",
        "हूँ" | "हूं" => "hoon",
        "नहीं" => "nahi",
        "यह" => "yeh",
        "वह" => "woh",
        "क्या" => "kya",
        "हैं" => "hain",
        "मैं" => "main",
        "है" => "hai",
        "और" => "aur",
        _ => return None,
    })
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    C,
    V,
    N,
    X,
}

struct Unit {
    kind: Kind,
    lat: String,
    /// Consonant still carrying its inherent "a".
    inherent: bool,
}

fn units(word: &str, base: u32) -> Vec<Unit> {
    let mut out: Vec<Unit> = Vec::new();
    for ch in word.chars() {
        let off = (ch as u32).wrapping_sub(base);
        let last_is_c = out.last().is_some_and(|u| u.kind == Kind::C);
        if let Some(c) = consonant(off) {
            out.push(Unit { kind: Kind::C, lat: c.into(), inherent: true });
        } else if off == NUKTA_SIGN && last_is_c {
            let l = out.last_mut().unwrap();
            l.lat = nukta(&l.lat).to_string();
        } else if let (Some(m), true) = (matra(off), last_is_c) {
            out.last_mut().unwrap().inherent = false;
            out.push(Unit { kind: Kind::V, lat: m.into(), inherent: false });
        } else if off == VIRAMA && last_is_c {
            out.last_mut().unwrap().inherent = false;
        } else if let Some(v) = vowel(off) {
            out.push(Unit { kind: Kind::V, lat: v.into(), inherent: false });
        } else if off == ANUSVARA || off == CANDRA {
            out.push(Unit { kind: Kind::N, lat: "n".into(), inherent: false });
        } else if off == VISARGA {
            out.push(Unit { kind: Kind::X, lat: "h".into(), inherent: false });
        } else if (0x66..=0x6F).contains(&off) {
            out.push(Unit { kind: Kind::X, lat: (off - 0x66).to_string(), inherent: false });
        } else if off == 0x64 || off == 0x65 {
            out.push(Unit { kind: Kind::X, lat: ".".into(), inherent: false });
        } else {
            out.push(Unit { kind: Kind::X, lat: ch.to_string(), inherent: false });
        }
    }
    out
}

fn has_vowel_after(u: &[Unit], i: usize) -> bool {
    u[i].inherent || (i + 1 < u.len() && u[i + 1].kind == Kind::V)
}

fn word(w: &str, lang: Lang) -> String {
    if lang == Lang::Hi {
        if let Some(h) = hindi_word(w) {
            return h.into();
        }
    }
    let base = lang.base();
    if !w.chars().any(|c| (c as u32).wrapping_sub(base) < 0x80) {
        return w.into();
    }
    let mut u = units(w, base);
    let cons: Vec<usize> = u.iter().enumerate().filter(|(_, x)| x.kind == Kind::C).map(|(i, _)| i).collect();
    if lang == Lang::Hi && !cons.is_empty() {
        // word-final schwa: "bahut", "pahunch"
        let last = *cons.last().unwrap();
        if u[last].inherent && u.len() > 1 && u[last + 1..].iter().all(|x| x.kind != Kind::V) {
            u[last].inherent = false;
        }
        // medial schwa, right to left: V C(a) C V -> drop that a ("karte", "kitne", "samajhna")
        if cons.len() >= 3 {
            for k in (1..=cons.len() - 2).rev() {
                let (i, j) = (cons[k], cons[k + 1]);
                if !u[i].inherent || j != i + 1 {
                    continue;
                }
                let prev_vowel = i > 0 && (u[i - 1].kind == Kind::V || (u[i - 1].kind == Kind::C && u[i - 1].inherent));
                if prev_vowel && has_vowel_after(&u, j) {
                    u[i].inherent = false;
                }
            }
        }
    }
    let mut s = String::new();
    for n in 0..u.len() {
        let mut lat = u[n].lat.clone();
        if u[n].kind == Kind::N {
            let next = u.get(n + 1).map(|x| x.lat.as_str()).unwrap_or("");
            if next.starts_with(['p', 'b', 'm']) || (lang == Lang::Te && n + 1 == u.len()) {
                lat = "m".into();
            }
        }
        s.push_str(&lat);
        if u[n].kind == Kind::C && u[n].inherent {
            s.push('a');
        }
    }
    s
}

fn is_punct(c: char) -> bool {
    c.is_whitespace() || ".,!?;:'\"()[]।॥-".contains(c)
}

/// Romanize Hindi or Telugu script; everything else passes through.
pub fn to_casual_latin(text: &str, lang: Lang) -> String {
    let text = text.replace('॥', ".").replace('।', ".");
    let mut out = String::with_capacity(text.len());
    for (i, tok) in text.split_whitespace().enumerate() {
        if i > 0 {
            out.push(' ');
        }
        let start = tok.char_indices().find(|(_, c)| !is_punct(*c)).map(|(i, _)| i).unwrap_or(tok.len());
        let end = tok.char_indices().rev().find(|(_, c)| !is_punct(*c)).map(|(i, c)| i + c.len_utf8()).unwrap_or(start);
        out.push_str(&tok[..start]);
        out.push_str(&word(&tok[start..end.max(start)], lang));
        out.push_str(&tok[end.max(start)..]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The Python original's own examples, and the owner's clips of 2026-12-09.
    #[test]
    fn same_output_as_the_python_original() {
        assert_eq!(
            to_casual_latin("मुझे बहुत भूख लगी है। मैं रास्ते में हूँ, दस मिनट में पहुंच जाऊंगा। कितने बजे? समझना करते", Lang::Hi),
            "mujhe bahut bhookh lagee hai. main raaste mein hoon, das minat mein pahunch jaaoongaa. kitne baje? samajhnaa karte"
        );
        assert_eq!(
            to_casual_latin("నాకు చాలా ఆకలిగా ఉంది. నేను దారిలో ఉన్నాను, కొంచెం సేపట్లో వస్తాను. భోజనం చేశావా", Lang::Te),
            "naaku chaalaa aakaligaa undi. nenu daarilo unnaanu, konchem sepatlo vastaanu. bhojanam cheshaavaa"
        );
        // what Groq wrote for "play Kesariya" and "play Husn on Spotify"
        assert_eq!(to_casual_latin("प्ले के सर्या", Lang::Hi), "ple ke saryaa");
        assert_eq!(to_casual_latin("ప్లేకె సరియా", Lang::Te), "pleke sariyaa");
        assert_eq!(to_casual_latin("ప్లే హుస్న్ ఆంస్ పాడిఫేంస్", Lang::Te), "ple husn aans paadiphens");
        // Latin and digits pass through
        assert_eq!(to_casual_latin("Play Huston and Spotify 2", Lang::Hi), "Play Huston and Spotify 2");
    }
}
