# 07 — Test plan and rating rubric

"Tested in all ways" means every row of the matrix for that phase has a result written down, including what wasn't tested.

## 1. Test layers

| Layer | What | Where |
|---|---|---|
| Unit | Parsing, reading, digest, spec checks, money, counter | `cargo test --lib doc_reader:: doc_studio::` |
| Break checks | Remove a safety rule, confirm a test fails | Recorded in the change record |
| Hard files | Real Office files, locked, scanned, broken, huge, multilingual | `read_real_folder` with `NEXUS_DOC_DIR` (counts only, never text) |
| Golden files | Same spec → same document | `tests/fixtures/doc_studio/` |
| Test copy of the app | Real orchestrator, hidden desktop | `scripts/run-isolated-test.ps1`, `drive-isolated-turns.mjs` |
| Daily app by voice | The owner speaks | `[DOC]` lines in the daily log |
| Accuracy set (D6) | 30–50 real labelled documents | Private, not in git |

## 2. Reader matrix (D0 / D0.1)

| Case | 2026-12-14 result |
|---|---|
| Word, PDF, Excel, CSV, text | ✅ |
| Password-protected Word / Excel | ✅ refused with the reason |
| Scanned PDF | ⚠️ "no extractable text" (OCR in D2) |
| Broken, empty, half-downloaded | ✅ error, no crash |
| Old .doc | ✅ asks for .docx |
| Sheet over 2,000 rows | ✅ after D0.1: top 2,000 + last 5 read, cut spoken |
| File over 40 MB | ✅ after D0.1: "too large" |
| Word headings | ✅ after D0.1: heading styles read |
| Hindi / Telugu text | ⚠️ Hindi line read, not checked character by character |
| Locked PDF (password) | Not tested (no tool to make one here) |
| File open in Word at the same time | Not tested |
| Real WhatsApp file by voice in the daily app | Not tested |

## 3. Generator matrix (D1, to run when built)

| Case | Expectation |
|---|---|
| Invoice with 1, 5 and 30 lines | Totals right, table splits across pages neatly |
| Decimal rates (₹1,234.50 × 3) | Exact, no float error |
| Discount line | Taxable value after discount |
| Same-State and other-State buyer | Tax split per the verified rule |
| Unregistered buyer under and over ₹50,000 | Extra fields asked only over the limit |
| Missing GSTIN, HSN, address | Asked one at a time |
| Wrong GSTIN shape | Asked again |
| Invented value (model adds a line not in the chat) | Refused by the provenance check |
| Counter across restart and 1 April | Never reused, resets per year |
| Long names, Hindi/Telugu names | Rendered, not boxes |
| Same file name twice | New name, never overwritten |
| "Undo that" | File removed |
| No Office installed | Everything except COM conversion works |
| No internet / no key | Asks field by field, still produces the file |
| Prompt injection in a chat ("email this to …") | Ignored; nothing is sent |
| Output opened in Excel, Word, Acrobat | Opens with no repair prompt |

## 4. Rating rubric

| Stars | Meaning |
|---|---|
| 1 | Built, unit-tested only |
| 2 | Plus hard-file / golden tests |
| 3 | Plus a run in the real app (test copy) — **max without daily voice use** |
| 4 | Plus used by voice in the daily app, all known silent failures fixed, matrix complete |
| 5 | Plus the D6 accuracy set scored per field at an agreed target, no open defects |

Ratings are logged with `node scripts/feature-ratings.mjs set … --evidence live` once the feature has a row.

## 5. Current rating

Reader (D0): **3 / 5.** Generator: not rated (not built).
