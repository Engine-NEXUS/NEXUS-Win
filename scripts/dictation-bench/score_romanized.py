#!/usr/bin/env python3
"""Score Hindi / Telugu dictation whose target is ROMANIZED text (English letters).

    python -I scripts/dictation-bench/score_romanized.py A:/nexus-bench/results-hi-te/*.jsonl [--detail] [--json out.json]

Per engine, overall and per language:
  latin      clips whose output is non-empty and written only in Latin letters (no Devanagari,
             Telugu or other scripts) - the owner's first requirement
  WER exact  voice_eval.rs normalisation (lowercase, punctuation dropped) on the words as spelled
  WER loose  the same after a "sounds-alike" spelling key on BOTH sides, because romanized Hindi and
             Telugu have no fixed spelling: aa->a, ee/ii->i, oo/uu->u, w->v, z->j, ph->f, ei->e,
             aspirates (bh/kh/th/dh/gh/jh) -> plain, doubled letters collapsed, final "h" after a
             vowel dropped. "bhook"="bhuk", "accha"="acha", "mein"="men", "yeh"="ye".
  CER loose  character error rate on that key (spaces kept) - kinder to near-misses
  keys       names / English words in the sentence (mummy, rahul, whatsapp, office...) found
Rows: output of groq_romanized.py (`text`), examples/stt_eval.rs (`raw`) or local runners (`text`).
"""

import argparse
import importlib.util
import json
import re
import sys
from pathlib import Path

_spec = importlib.util.spec_from_file_location("score_bench", Path(__file__).resolve().parent / "score_bench.py")
sb = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(sb)

LATIN_OK = re.compile(r"^[\x00-\x7F\u2018\u2019\u201C\u201D\u2026\u00C0-\u024F]*$")


def key_word(w):
    w = w.lower()
    for a, b in (("aa", "a"), ("ee", "i"), ("ii", "i"), ("oo", "u"), ("uu", "u"), ("ph", "f"), ("ei", "e"),
                 ("w", "v"), ("z", "j"), ("q", "k")):
        w = w.replace(a, b)
    w = re.sub(r"([bkdtgjc])h", r"\1", w)          # aspirates and chh -> plain
    w = re.sub(r"(.)\1+", r"\1", w)                 # doubled letters
    if len(w) > 2 and w.endswith("h") and w[-2] in "aeiou":
        w = w[:-1]
    return w


def loose(text):
    return [key_word(w) for w in sb.normalize_words(text)]


def score_rows(rows):
    n = len(rows)
    if not n:
        return None
    latin = 0
    ex_e = ex_n = lo_e = lo_n = ch_e = ch_n = 0
    keys_ok = keys_n = errors = 0
    lat, detail = [], []
    for r in rows:
        hyp = r.get("text") if r.get("text") is not None else (r.get("raw") or "")
        ref = r["expected_text"]
        if r.get("stt_error") or r.get("error"):
            errors += 1
        is_latin = bool(hyp.strip()) and bool(LATIN_OK.match(hyp))
        latin += is_latin
        e1 = sb.edits(sb.normalize_words(ref), sb.normalize_words(hyp)); ex_e += e1; ex_n += len(sb.normalize_words(ref))
        lr, lh = loose(ref), loose(hyp)
        e2 = sb.edits(lr, lh); lo_e += e2; lo_n += len(lr)
        cr, chh = list(" ".join(lr)), list(" ".join(lh))
        ch_e += sb.edits(cr, chh); ch_n += len(cr)
        missed = []
        for k in r.get("key_terms", []):
            keys_n += 1
            ok = sb.contains(lh, loose(k))
            keys_ok += ok
            if not ok:
                missed.append(k)
        if r.get("stt_ms") is not None:
            lat.append(r["stt_ms"])
        detail.append({"id": r["id"], "ref": ref, "hyp": hyp, "raw": r.get("raw"), "edits_loose": e2,
                       "latin": is_latin, "missed": missed})
    return {
        "clips": n, "latin": f"{latin}/{n}", "latin_n": latin,
        "wer_exact": round(ex_e / ex_n * 100, 1) if ex_n else None,
        "wer_loose": round(lo_e / lo_n * 100, 1) if lo_n else None,
        "cer_loose": round(ch_e / ch_n * 100, 1) if ch_n else None,
        "keys": f"{keys_ok}/{keys_n}", "errors": errors,
        "p50_ms": sb.pct(lat, 50), "p95_ms": sb.pct(lat, 95), "detail": detail,
    }


def load(path):
    rows = []
    for line in Path(path).read_text(encoding="utf-8").splitlines():
        if line.strip():
            r = json.loads(line)
            if "summary" not in r and r.get("expected_text"):
                rows.append(r)
    return rows


def lang_of(r):
    return r.get("language") or r["id"].split("-")[-1][:2]


def main():
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
    ap = argparse.ArgumentParser()
    ap.add_argument("files", nargs="+")
    ap.add_argument("--detail", action="store_true")
    ap.add_argument("--json")
    args = ap.parse_args()
    results = []
    head = ("| Engine | Lang | Clips | English letters | WER exact | WER loose | CER loose | Keys | p50 / p95 ms | Errors |\n"
            "|---|---|---|---|---|---|---|---|---|---|")
    print(head)
    for f in args.files:
        rows = load(f)
        if not rows:
            continue
        eng = rows[0].get("engine") or Path(f).stem
        for lang in ("all", "hi", "te"):
            sub = rows if lang == "all" else [r for r in rows if lang_of(r) == lang]
            s = score_rows(sub)
            if not s:
                continue
            s.update(engine=eng, lang=lang)
            results.append(s)
            print(f"| {eng} | {lang} | {s['clips']} | {s['latin']} | {s['wer_exact']}% | {s['wer_loose']}% | "
                  f"{s['cer_loose']}% | {s['keys']} | {s['p50_ms']} / {s['p95_ms']} | {s['errors']} |")
    if args.detail:
        for s in results:
            if s["lang"] != "all":
                continue
            print(f"\n## {s['engine']}")
            for d in s["detail"]:
                flag = "" if d["latin"] else "  [NOT English letters]"
                print(f"  {d['id'][-4:]} [{d['edits_loose']}]{flag}{' missed ' + ', '.join(d['missed']) if d['missed'] else ''}\n"
                      f"     ref: {d['ref']}\n     hyp: {d['hyp']}" + (f"\n     raw: {d['raw']}" if d['raw'] and d['raw'] != d['hyp'] else ""))
    if args.json:
        Path(args.json).write_text(json.dumps(results, ensure_ascii=False, indent=1), encoding="utf-8")


if __name__ == "__main__":
    sys.exit(main())
