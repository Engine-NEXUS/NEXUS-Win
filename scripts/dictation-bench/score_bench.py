#!/usr/bin/env python3
"""Score the owner dictation bench: same WER for every engine.

    python -I scripts/dictation-bench/score_bench.py A:/nexus-bench/results/parakeet.jsonl \
        A:/nexus-bench/results/groq.jsonl A:/nexus-bench/results/groq-large.jsonl A:/nexus-bench/results/local.jsonl \
        [--peaks A:/nexus-bench/results] [--json scores.json] [--md table.md] [--detail]

Input rows: the output of examples/stt_eval.rs or parakeet_bench.py (`raw`, `stt_ms`,
`expected_text`, `key_terms`, `category`). Stdlib only.

Two word error rates:
  * wer_strict - exactly src-tauri/src/voice_eval.rs normalize_words + word_edits (lowercase,
    punctuation -> space, apostrophes dropped), so "6:30" vs "six thirty" counts as errors;
  * wer        - the same after a formatting-neutral canonicalisation applied to BOTH sides
    (number words -> digits, adjacent digit groups merged, e-mail "@"/"." spoken as at/dot,
    "p m" -> "pm", ordinal suffixes and spelled letters joined). This is the headline number:
    a dictation engine should not be penalised for writing "6:30" instead of "six thirty".
names_right   - alphabetic key terms (people, places, apps) found as words in the transcript.
numbers_right - numeric / e-mail key terms found after canonicalisation.
"""

import argparse
import json
import math
import re
import sys
from pathlib import Path


# ─── voice_eval.rs normalize_words / word_edits, ported 1:1 ──────────────
def normalize_words(text):
    out = []
    for c in text.lower():
        if c.isalnum():
            out.append(c)
        elif c in ("'", "\u2019"):
            continue
        else:
            out.append(" ")
    return "".join(out).split()


def edits(r, h):
    prev = list(range(len(h) + 1))
    for i in range(1, len(r) + 1):
        cur = [i] * (len(h) + 1)
        for j in range(1, len(h) + 1):
            cur[j] = min(prev[j - 1] + (r[i - 1] != h[j - 1]), prev[j] + 1, cur[j - 1] + 1)
        prev = cur
    return prev[len(h)]


# ─── canonicalisation ────────────────────────────────────────────────────
UNITS = {w: i for i, w in enumerate("zero one two three four five six seven eight nine".split())}
TEENS = {w: i + 10 for i, w in enumerate("ten eleven twelve thirteen fourteen fifteen sixteen seventeen eighteen nineteen".split())}
TENS = {w: (i + 2) * 10 for i, w in enumerate("twenty thirty forty fifty sixty seventy eighty ninety".split())}
ORD = {"first": 1, "second": 2, "third": 3, "fourth": 4, "fifth": 5, "sixth": 6, "seventh": 7, "eighth": 8,
       "ninth": 9, "tenth": 10, "eleventh": 11, "twelfth": 12, "thirteenth": 13, "fourteenth": 14,
       "fifteenth": 15, "sixteenth": 16, "seventeenth": 17, "eighteenth": 18, "nineteenth": 19,
       "twentieth": 20, "thirtieth": 30}
EMAIL = re.compile(r"([\w.+-]+)@([\w-]+(?:\.[\w-]+)+)")


def words_to_digits(tokens):
    """'six thirty' -> ['6','30']; 'two thousand five hundred' -> ['2500']; 'forty five' -> ['45']."""
    out, cur, total, last = [], 0, 0, None  # last: kind of the previous number word

    def flush():
        nonlocal cur, total, last
        if last is not None:
            out.append(str(total + cur))
        cur, total, last = 0, 0, None

    for t in tokens:
        if t in UNITS:
            if last in ("unit", "teen", "ord"):
                flush()
            cur += UNITS[t]; last = "unit"
        elif t in TEENS:
            if last in ("unit", "teen", "tens", "ord"):
                flush()
            cur += TEENS[t]; last = "teen"
        elif t in TENS:
            if last in ("unit", "teen", "tens", "ord"):
                flush()
            cur += TENS[t]; last = "tens"
        elif t in ORD:
            if last in ("unit", "teen", "ord") or (last == "tens" and ORD[t] >= 10):
                flush()
            cur += ORD[t]; last = "ord"
        elif t == "hundred" and last is not None:
            cur = max(cur, 1) * 100; last = "hundred"
        elif t == "thousand" and last is not None:
            total += max(cur, 1) * 1000; cur = 0; last = "thousand"
        else:
            flush()
            out.append(t)
    flush()
    return out


def canon(text):
    text = EMAIL.sub(lambda m: m.group(1).replace(".", " dot ") + " at " + m.group(2).replace(".", " dot "), text)
    text = re.sub(r"(\d)([a-zA-Z])", r"\1 \2", text)
    text = re.sub(r"([a-zA-Z])(\d)", r"\1 \2", text)
    toks = words_to_digits(normalize_words(text))
    # drop ordinal suffixes after a number, join spelled letters ("o t p" -> "otp", "p m" -> "pm")
    res = []
    for t in toks:
        if t in ("st", "nd", "rd", "th") and res and res[-1].isdigit():
            continue
        if t.isdigit() and res and res[-1].isdigit():
            res[-1] += t
            continue
        res.append(t)
    # second pass: runs of >=2 single letters join ("o t p" -> "otp")
    joined, run = [], []
    for t in res + [None]:
        if t is not None and len(t) == 1 and t.isalpha():
            run.append(t)
            continue
        if len(run) >= 2:
            joined.append("".join(run))
        else:
            joined.extend(run)
        run = []
        if t is not None:
            joined.append(t)
    return joined


def contains(hay, needle):
    n = len(needle)
    return n > 0 and any(hay[i:i + n] == needle for i in range(len(hay) - n + 1))


def pct(xs, p):
    if not xs:
        return None
    xs = sorted(xs)
    k = max(0, min(len(xs) - 1, math.ceil(p / 100 * len(xs)) - 1))
    return xs[k]


def score(path):
    rows, summary = [], None
    for line in Path(path).read_text(encoding="utf-8").splitlines():
        if not line.strip():
            continue
        r = json.loads(line)
        if "summary" in r:
            summary = r["summary"]
        elif r.get("expected_text"):
            rows.append(r)
    eng = rows[0].get("engine") if rows and rows[0].get("engine") else Path(path).stem
    agg = {"engine": eng, "clips": len(rows), "errors": 0}
    strict_e = strict_n = e = n = 0
    names_ok = names_n = nums_ok = nums_n = 0
    by_cat, lat, detail = {}, [], []
    for r in rows:
        hyp = r.get("raw") or ""
        if r.get("stt_error") or r.get("error"):
            agg["errors"] += 1
        ref = r["expected_text"]
        se = edits(normalize_words(ref), normalize_words(hyp)); sn = len(normalize_words(ref))
        cr, ch = canon(ref), canon(hyp)
        ce = edits(cr, ch)
        strict_e += se; strict_n += sn; e += ce; n += len(cr)
        c = by_cat.setdefault(r.get("category", "?"), [0, 0])
        c[0] += ce; c[1] += len(cr)
        missed = []
        for k in r.get("key_terms", []):
            kc = canon(k)
            numeric = any(ch_.isdigit() for ch_ in k) or "@" in k
            ok = contains(ch, kc)
            if numeric:
                nums_n += 1; nums_ok += ok
            else:
                names_n += 1; names_ok += ok
            if not ok:
                missed.append(k)
        if r.get("stt_ms") is not None:
            lat.append(r["stt_ms"])
        detail.append({"id": r["id"], "ref": ref, "hyp": hyp, "edits": ce, "missed": missed, "ms": r.get("stt_ms")})
    agg.update(
        wer=round(e / n * 100, 1) if n else None,
        wer_strict=round(strict_e / strict_n * 100, 1) if strict_n else None,
        wer_by_category={k: round(v[0] / v[1] * 100, 1) for k, v in by_cat.items() if v[1]},
        names_right=f"{names_ok}/{names_n}", numbers_right=f"{nums_ok}/{nums_n}",
        names_ok=names_ok, names_n=names_n, nums_ok=nums_ok, nums_n=nums_n,
        latency_p50_ms=pct(lat, 50), latency_p95_ms=pct(lat, 95),
        peak_mb=max((r.get("peak_rss_mb", 0) for r in rows), default=None) or None,
        summary=summary, detail=detail,
    )
    return agg


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("files", nargs="+")
    ap.add_argument("--json")
    ap.add_argument("--md")
    ap.add_argument("--detail", action="store_true")
    args = ap.parse_args()
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
    res = [score(f) for f in args.files]
    lines = ["| Engine | Clips | WER | WER strict | Names right | Numbers right | Latency p50 / p95 (ms) | Errors |",
             "|---|---|---|---|---|---|---|---|"]
    for a in res:
        lines.append(f"| {a['engine']} | {a['clips']} | {a['wer']}% | {a['wer_strict']}% | {a['names_right']} | "
                     f"{a['numbers_right']} | {a['latency_p50_ms']} / {a['latency_p95_ms']} | {a['errors']} |")
    table = "\n".join(lines)
    print(table)
    for a in res:
        print(f"\n{a['engine']}: WER by category {a['wer_by_category']}")
        if args.detail:
            for d in a["detail"]:
                if d["edits"] or d["missed"]:
                    print(f"  {d['id']}: [{d['edits']} edits{', missed ' + ', '.join(d['missed']) if d['missed'] else ''}]\n"
                          f"     ref: {d['ref']}\n     hyp: {d['hyp']}")
    if args.json:
        Path(args.json).write_text(json.dumps(res, indent=1, ensure_ascii=False), encoding="utf-8")
    if args.md:
        Path(args.md).write_text(table + "\n", encoding="utf-8")


if __name__ == "__main__":
    sys.exit(main())
