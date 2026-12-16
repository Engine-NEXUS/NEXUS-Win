# 01 — Analysis of the current state

Date: 2026-12-14. Everything here was read in source or measured on the owner laptop.

## 1. Short answer

NEXUS can **read** a document someone sent you and tell you the facts in it (type, pages, words, headings, dates, amounts, lines that ask for something). It **cannot create, edit or convert any file yet**: there is no invoice, Excel, Word, PDF or Power BI output. That is phase D1 onward.

## 2. How the reader works today (D0)

```
voice: "analyse the doc Raghav anna sent me"
  └─ intent_parser.rs
       parse_sent_document_contact()  → ParsedIntent::AnalyseChatDocs { contact: "raghav anna" }
       (older pattern "docs in the chat with X" also lands here, punctuation ignored)
  └─ orchestrator.rs::run_analyse_chat_docs
       1. folder  = Downloads (dirs_next::download_dir)
       2. scan_folders()   → candidate files (skips ~$, .crdownload, .part, .tmp, files over 40 MB)
       3. pick_document()  → Named  (newest file whose name has the contact as a whole word)
                             Recent (else newest document saved in the last 20 minutes)
                             Nothing
       4. read_document()  on a blocking thread, 25 s timeout
       5. digest()         → headings, dates, amounts, asks, opening 60 words (never a rating)
       6. report()         → sidebar card "Document: <name>" + one spoken line with counts
```

| Piece | File | Notes |
|---|---|---|
| Phrase parsing | `src-tauri/src/intent_parser.rs` | Needs an action word (analyse, read, check, review, summarise, plan, look at, go through, open) |
| File choice and reading | `src-tauri/src/doc_reader.rs` | PDF `pdf-extract`, .docx zip + hand XML scan, Excel/ODS `calamine`, plain text |
| Turn handling | `src-tauri/src/orchestrator.rs::run_analyse_chat_docs` | Logs `[DOC]` lines, uses the persona address ("sir") |
| Sidebar card | `show_sidebar_with_content` (markdown, escaped) | Document text cannot inject links or images |

Limits in code: 40 MB per file, 60 MB of unpacked Word XML, 400,000 characters kept, 2,000 rows per sheet.

Privacy: nothing leaves the laptop. No cloud model reads the document.

## 3. Test results

### 3.1 Automated

14 tests (13 in `doc_reader`, 1 parser test). Two break checks were caught: removing markdown escaping, and letting "jay" match "sanjay".

### 3.2 Real files made with Word and Excel (2026-12-11)

A .docx, a Word-exported .pdf and an .xlsx: all read in 20–62 ms. The .docx and its PDF gave identical counts, and Excel's formula total was read.

### 3.3 Test copy of the app (2026-12-11/12)

| Sentence | Result |
|---|---|
| "analyse the doc lakshya sent me" | Found `Lakshya-resume.pdf` by name, spoke the counts, opened the card |
| "raghav anna sent me a doc, analyse it" | No match, so it asked for the file to be saved to Downloads |
| "there are docs in the chat with eesah, download and analyse them" | Failed at first: a comma broke the pattern. After the fix it was handled locally |

### 3.4 Hard files (2026-12-14)

| File | Result |
|---|---|
| Invoice .docx (table, ₹ and Rs amounts, Hindi line) | Read in 32 ms: 58 words, 2 asks, 2 dates, 4 amounts. The "Tax Invoice" heading was **not** found |
| The same invoice as a PDF | Read in 105 ms: 1 page, 1 heading, same counts |
| Password-protected .docx and .xlsx | Said they're password protected |
| Picture-only (scanned) PDF | "No extractable text" |
| Broken PDF, empty PDF, half-cut .docx | An error each time, no crash |
| Old .doc | Asks for .docx |
| CSV with Rs and ₹ | Read, 2 amounts |
| Ledger with 3,001 rows and a formula total | **Only 2,000 rows read. The total was lost and neither the card nor the voice said so** |
| 45 MB PDF | **Skipped by the folder scan**, so NEXUS would say "I couldn't find it" instead of "it's too big" |

**After D0.1 (same day, same files):** the invoice .docx now finds "Tax Invoice" (heading style read), the ledger says "The sheet has 3002 rows; I read the first 2000 and the last 5, not the 997 in between" and its bottom total is read, and the 45 MB PDF is refused as too large.

### 3.5 Daily app

The daily log (12–14 Dec) has no document command yet. There's no live voice evidence.

## 4. Gaps, ranked

| # | Gap | Effect | Fix (phase) |
|---|---|---|---|
| 1 | ~~Row cap was silent~~ | ~~Totals at the bottom of big sheets vanished~~ | **Fixed in D0.1**: last 5 rows kept, cut spoken |
| 2 | ~~Oversized files dropped~~ | ~~Misleading "couldn't find"~~ | **Fixed in D0.1** |
| 3 | ~~Word heading styles ignored~~ | ~~Headings missing in .docx~~ | **Fixed in D0.1** |
| 4 | `pdf-extract` glues words on some PDFs | Dirty opening, missed dates/amounts | Later: position-aware extraction |
| 5 | No OCR for scanned PDFs | Scans can't be read | D2: `ocr.rs` page by page |
| 6 | No meaning summary | Facts only, no "what they want from you" | Needs owner decision 2 (cloud use) |
| 7 | Cannot download WhatsApp attachments | The user must save the file first | Needs owner decision 3 |
| 8 | ~~Only looked in Downloads~~ | | **Fixed in D0.1**: Desktop and Documents\WhatsApp too (not run in the app) |
| 9 | No file writing at all | Invoice generator doesn't exist | D1 |

## 5. Rating

| Feature | Stars | Why |
|---|---|---|
| Document reader (D0) | **3 / 5** | Reliable on normal files and safe on broken ones. Ran in the real app in the test copy. D0.1 fixed the two silent-failure bugs; still no OCR, no meaning summary, never used by voice in the daily app |
| Invoice / file generator | **not rated** | Not built |

Per the project rule, a rating above 3 needs live use in the daily app plus the gaps above fixed. The feature has no row in `docs/testing/feature-ratings.json` yet; adding one is the owner's decision.
