# 241 — Document Studio D0: an honest local document reader

Date: 2026-12-11. Plan: phase D0 of [Document Studio research](../research/document-studio/01-document-studio-research-2026-12-10.md). Owner asked: "Yes, start D0".

## What was wrong

"Analyse the docs in the chat with Eesah" ran `scripts/doc_analyzer.py`:

1. **It could not run here.** The script needs PyMuPDF and python-docx; the owner laptop's Python 3.14 has neither, so every run said "I encountered an issue analyzing documents".
2. **Its analysis was invented.** It guessed a document type from keywords, then said "I rate it 7.5 out of 10" from word counts and keyword hits. Nothing in the score came from reading the document's meaning.
3. **It almost never found the file.** It only accepted a PDF/DOCX in Downloads whose *file name contained the contact's name*. Attachments saved from WhatsApp keep their original names (`Proposal_v3.pdf`).
4. **It only understood one phrasing** ("docs in the chat with X"), not "Raghav anna sent me a doc, analyse it".

## What changed

- **New `src-tauri/src/doc_reader.rs`** reads PDF (`pdf-extract`), Word .docx (zip + a hand scan of `word/document.xml`: runs, tabs, breaks, tables, XML entities), Excel/ODS (`calamine`) and plain text, all in-process, no Python. Guards: 40 MB file limit, 60 MB decompressed XML limit (zip bomb), 400k characters kept, 2,000 rows per sheet, a PDF reader panic is caught, password-protected files and scans are named as such, old binary `.doc` asks for `.docx`.
- **Facts, not judgements.** The sidebar card lists type, pages/sheets, words, headings, lines that ask for something (please, kindly, deadline, due…), dates and amounts (₹, Rs, lakh, $…), and the opening. No rating. Document text is markdown-escaped, so a file cannot put links or images in the sidebar. The spoken line gives counts only, e.g. "raghav plan is a 4-page PDF of about 1200 words. It has 1 line that asks for something and 1 date. The details are in your sidebar, sir."
- **Which file.** Newest file in Downloads whose name contains the contact as a whole word (kinship words like *anna*, *akka*, *bhai*, *ji*, *garu* dropped; camelCase and digits split, so "jay" never matches "sanjay"). Otherwise the newest document saved in the last 20 minutes, and NEXUS says so out loud and on the card ("I didn't find a file with Raghav anna's name, so I read the newest document in Downloads, Proposal v3, saved 3 minutes ago"). Never an older unnamed file. Nothing found: it says WhatsApp downloads aren't possible yet and asks you to save the file.
- **New phrasings** (`parse_sent_document_contact`): "Raghav anna sent me a doc, analyse it", "analyse the document that Raghav anna sent me", "check the files my manager has sent", "open the pdf Priya shared". It needs an action word, so "Raghav sent me a doc" alone, "check if the file has been sent", "send the file to Raghav" are not commands.
- `scripts/doc_analyzer.py` deleted (no other caller). Feature 109 doc marked as superseded.
- Dependencies (all MIT): `pdf-extract 0.12` (pulls `lopdf 0.42`), `calamine 0.40`, `zip 9` (shared with calamine).
- Log lines: `[DOC] reading …`, `[DOC] read … words=… truncated=…`, `[DOC] could not read …` (technical detail, never spoken).

## Privacy

Everything is read on the laptop. Nothing is sent to a cloud model; a real AI summary waits for owner decision 2 (cloud use for documents) in the research doc.

## Verification (2026-12-11/12)

- **Unit tests:** 14 in `doc_reader` and the parser (a real docx through zip, a real one-page PDF, the docx XML scan with tables and entities, digest, report escaping, file choice, folder scan, old `.doc`, missing file). `cargo test --lib -- sent_document_phrasings executive_assistant doc_reader::`: 14 passed, 1 ignored (the opt-in real-folder check). No compiler warnings from the new code (3 unrelated ones in `media_player.rs`).
- **Break checks:** turning off markdown escaping, and letting a name match inside a longer word ("alex" in "alexandria"), each fail a test (2/2 caught).
- **Real Office files:** Word and Excel on this laptop made a `.docx`, a Word-exported `.pdf` and an `.xlsx`; the reader read all three (20-62 ms), the docx and its PDF gave identical counts, Excel's formula total was read.
- **Real Downloads files** (3 PDFs, counts only): 1, 3 and 12 pages read in 0.3-1.7 s (debug build).
- **Isolated app (contributor copy on a hidden desktop, real `orchestrator_process`):**
  - "analyse the doc lakshya sent me" → found `Lakshya-resume.pdf` by name, said "Lakshya resume is a 1-page PDF of about 611 words. The details are in your sidebar, sir.", and the sidebar showed the card (type, pages, words, how the file was chosen, "read on this laptop", headings, opening).
  - "raghav anna sent me a doc, analyse it" → no file named for him and nothing saved in the last 20 minutes, so it said it couldn't find one and asked to save it to Downloads.
  - "there are docs in the chat with eesah, download and analyse them" → **failed on the first run**: the comma after "eesah" broke the old pattern, the sentence went to the cloud model, which said it could not analyse files. Fixed (the chat-docs patterns read a punctuation-free copy; also accept doc/file and "analyze"), two comma cases added to the test, re-run in the isolated app: now handled locally.
- **Gates:** `cargo check --lib`, turn-end, repo hygiene and IPC contract pass.

## Hard-file test (2026-12-14)

13 files made with Word, Excel and by hand, read by `read_real_folder` (debug build):

| File | Result |
|---|---|
| Invoice .docx (table, ₹/Rs amounts, Hindi line) | read, 58 words, 2 asks, 2 dates, 4 amounts, 32 ms; heading "Tax Invoice" not found (PDF copy found it) |
| Same invoice as PDF | read, 1 page, 1 heading, same counts, 105 ms |
| Password-protected .docx and .xlsx | refused as "password protected" |
| Scanned (picture-only) PDF | "no extractable text" (no OCR yet) |
| Broken PDF, empty PDF, half-cut .docx | refused with an error, no crash |
| Old .doc | "unsupported .doc" |
| CSV with Rs/₹ | read, 2 amounts |
| 3,001-row ledger with a formula total | **only 2,000 rows read and the total row lost; the card and the spoken line do not say so** (`truncated` is not set for the row cap) |
| 45 MB PDF | skipped by the folder scan, so NEXUS would say it found nothing rather than "too large" |

Daily log (12–14 Dec): no document command was spoken yet.

## D0.1 fixes (2026-12-14)

| Fix | Change | Proof |
|---|---|---|
| Long sheets | `sheet_rows_text` keeps the first 2,000 rows **and the last 5** (where totals sit); `DocText.sheet_cuts` records it; card and voice say "The sheet has 3002 rows; I read the first 2000 and the last 5, not the 997 in between." | Hard file: ledger total now read and the cut is spoken |
| Oversized files | `scan_folders` keeps them, so `read_document` refuses with "… is 45 megabytes, which is more than I read at once" instead of "couldn't find" | Hard file: `Huge.pdf` → too large |
| Word headings | `docx_xml_scan` reads `w:pStyle` Title / Heading1–9 (not inside table cells); `digest_doc` puts them first | Hard file: invoice .docx now has its "Tax Invoice" heading |
| More folders | Downloads, Desktop and `Documents\WhatsApp` (if it exists); the card and the "newest document" line name the folder (`folder_label`) | Unit test; not run in the app |

Tests: `doc_reader` 16 passed + the hard-file run (17 with `--include-ignored`). Break checks: removing the tail rows, skipping big files again, and ignoring heading styles each fail a test (3/3). Repo hygiene and turn-end gates pass. **Not run:** the daily app by voice, the test copy of the app with these changes.

## Known limits found while testing

- `pdf-extract` runs some words together on PDFs whose text is laid out in separate pieces (seen on a real résumé: the opening line came out as one string). Counts and the opening are then less clean and dates or amounts glued to other words can be missed. A position-aware extractor is a later fix.
- Document analysis has no row in the feature ratings table (69 features); adding one is the owner's decision.

## Not tested

The daily app by voice, a real document received on WhatsApp and saved to Downloads, password-protected files, a scanned PDF, an old `.doc`, very large files.

## Not done (later phases)

AI summary of meaning (needs the cloud decision), WhatsApp attachment download (needs a bridge tool, owner decision 3), OCR for scanned PDFs, the plan card with Approve/Change (D3), writing files (D1).
