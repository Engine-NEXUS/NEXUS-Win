#!/usr/bin/env python3
"""Casual romanization of Devanagari (Hindi) and Telugu script - the way people type in chat.

    to_casual_latin("मुझे बहुत भूख लगी है", "hi")  -> "mujhe bahut bhookh lagee hai"
    to_casual_latin("నాకు చాలా ఆకలిగా ఉంది", "te") -> "naaku chaalaa aakaligaa undi"

Not a scholarly scheme (no diacritics): aa / ee / oo for long vowels, sh / ch / chh, anusvara as
n (m before p/b/m, and at the end of a Telugu word), Hindi word-final and medial schwa deletion
("karte", not "karate"). Latin text and digits pass through unchanged. Stdlib only.

The Devanagari (U+0900) and Telugu (U+0C00) blocks share one layout, so one table indexed by
the offset inside the block serves both.
"""

import re
import sys

BASES = {"hi": 0x0900, "te": 0x0C00}

VOWELS = {0x05: "a", 0x06: "aa", 0x07: "i", 0x08: "ee", 0x09: "u", 0x0A: "oo", 0x0B: "ri", 0x0D: "e",
          0x0E: "e", 0x0F: "e", 0x10: "ai", 0x11: "o", 0x12: "o", 0x13: "o", 0x14: "au"}
CONS = {0x15: "k", 0x16: "kh", 0x17: "g", 0x18: "gh", 0x19: "n", 0x1A: "ch", 0x1B: "chh", 0x1C: "j",
        0x1D: "jh", 0x1E: "n", 0x1F: "t", 0x20: "th", 0x21: "d", 0x22: "dh", 0x23: "n", 0x24: "t",
        0x25: "th", 0x26: "d", 0x27: "dh", 0x28: "n", 0x29: "n", 0x2A: "p", 0x2B: "ph", 0x2C: "b",
        0x2D: "bh", 0x2E: "m", 0x2F: "y", 0x30: "r", 0x31: "r", 0x32: "l", 0x33: "l", 0x34: "l",
        0x35: "v", 0x36: "sh", 0x37: "sh", 0x38: "s", 0x39: "h",
        # Devanagari precomposed nukta letters
        0x58: "k", 0x59: "kh", 0x5A: "g", 0x5B: "z", 0x5C: "r", 0x5D: "rh", 0x5E: "f", 0x5F: "y"}
NUKTA = {"k": "k", "kh": "kh", "g": "g", "j": "z", "d": "r", "dh": "rh", "ph": "f", "y": "y"}
MATRAS = {0x3E: "aa", 0x3F: "i", 0x40: "ee", 0x41: "u", 0x42: "oo", 0x43: "ri", 0x44: "ri", 0x45: "e",
          0x46: "e", 0x47: "e", 0x48: "ai", 0x49: "o", 0x4A: "o", 0x4B: "o", 0x4C: "au"}
VIRAMA, NUKTA_SIGN, ANUSVARA, CANDRA, VISARGA = 0x4D, 0x3C, 0x02, 0x01, 0x03
# Common Hindi words whose chat spelling the rules cannot guess.
HI_WORDS = {"में": "mein", "हूँ": "hoon", "हूं": "hoon", "नहीं": "nahi", "यह": "yeh", "वह": "woh",
            "क्या": "kya", "हैं": "hain", "मैं": "main", "है": "hai", "और": "aur"}


def _units(word, base):
    """[(kind, latin)] with kind in C (consonant, inherent a pending), V (vowel), N (nasal), X (other)."""
    out = []
    for ch in word:
        off = ord(ch) - base
        if off in CONS:
            out.append(["C", CONS[off], True])  # True: inherent 'a' still attached
        elif off == NUKTA_SIGN and out and out[-1][0] == "C":
            out[-1][1] = NUKTA.get(out[-1][1], out[-1][1])
        elif off in MATRAS and out and out[-1][0] == "C":
            out[-1][2] = False
            out.append(["V", MATRAS[off], False])
        elif off == VIRAMA and out and out[-1][0] == "C":
            out[-1][2] = False
        elif off in VOWELS:
            out.append(["V", VOWELS[off], False])
        elif off in (ANUSVARA, CANDRA):
            out.append(["N", "n", False])
        elif off == VISARGA:
            out.append(["X", "h", False])
        elif 0x66 <= off <= 0x6F:
            out.append(["X", str(off - 0x66), False])
        elif off in (0x64, 0x65):
            out.append(["X", ".", False])
        else:
            out.append(["X", ch, False])
    return out


def _has_vowel_after(units, i):
    """Unit i is a consonant: is it followed by a vowel sound (its own inherent a counts)?"""
    if units[i][2]:
        return True
    return i + 1 < len(units) and units[i + 1][0] == "V"


def _word(word, lang):
    if lang == "hi" and word in HI_WORDS:
        return HI_WORDS[word]
    base = BASES[lang]
    if not any(0 <= ord(c) - base < 0x80 for c in word):
        return word
    u = _units(word, base)
    cons = [i for i, x in enumerate(u) if x[0] == "C"]
    if lang == "hi" and cons:
        # word-final schwa: "bahut", "pahunch"
        last = cons[-1]
        if u[last][2] and len(u) > 1 and all(x[0] != "V" for x in u[last + 1:]):
            u[last][2] = False
        # medial schwa, right to left: V C(a) C V -> drop that a ("karte", "kitne", "samajhna")
        for k in range(len(cons) - 2, 0, -1):
            i, j = cons[k], cons[k + 1]
            if not u[i][2] or j != i + 1:
                continue
            prev_vowel = i > 0 and (u[i - 1][0] == "V" or (u[i - 1][0] == "C" and u[i - 1][2]))
            if prev_vowel and _has_vowel_after(u, j):
                u[i][2] = False
    s = []
    for n, (kind, lat, inherent) in enumerate(u):
        if kind == "N":
            nxt = u[n + 1][1] if n + 1 < len(u) else ""
            if nxt[:1] in ("p", "b", "m") or (lang == "te" and n + 1 == len(u)):
                lat = "m"
        s.append(lat + ("a" if kind == "C" and inherent else ""))
    return "".join(s)


def to_casual_latin(text, lang):
    if lang not in BASES:
        return text
    text = text.replace("॥", ".").replace("।", ".")
    return re.sub(r"\S+", lambda m: _split_punct(m.group(0), lang), text)


def _split_punct(tok, lang):
    # Vowel signs are combining marks, which \W would treat as punctuation: list punctuation explicitly.
    punct = r"[\s.,!?;:'\"()\[\]।॥-]*"
    m = re.match(rf"^({punct})(.*?)({punct})$", tok)
    pre, core, post = m.groups() if m else ("", tok, "")
    return pre + _word(core, lang) + post


if __name__ == "__main__":
    sys.stdout.reconfigure(encoding="utf-8")
    for lang, t in (("hi", "मुझे बहुत भूख लगी है। मैं रास्ते में हूँ, दस मिनट में पहुंच जाऊंगा। कितने बजे? समझना करते"),
                    ("te", "నాకు చాలా ఆకలిగా ఉంది. నేను దారిలో ఉన్నాను, కొంచెం సేపట్లో వస్తాను. భోజనం చేశావా")):
        print(to_casual_latin(t, lang))
