# 03 — Implementation plan

Status: **proposed, not approved.** D0 is built. Each phase ends with a live gate in the daily app, and a phase isn't done until its gate passes.

## Overview

```
D0   reader (built)
D0.1 reader fixes            (built 2026-12-14; live gate open)
D1   spec + renderers + invoice counter + seller profile
D2   "from what I see": Gmail body, WhatsApp chat text, screen, OCR
D3   plan card: Approve / Change / Cancel
D4   edit existing files, convert formats
D5   Power BI levels 1–2
D6   accuracy set and scores
```

D1 and D2 can be built in parallel after D0.1. D3 needs D1. D4 and D5 need D1.

---

## D0.1 — Reader fixes (built 2026-12-14, live gate not yet passed)

| Step | Change | File |
|---|---|---|
| 1 | Set `truncated` when the 2,000-row cap is hit; the card and voice say "I read the first 2,000 rows of N" | `doc_reader.rs::read_sheets`, `report` |
| 2 | Keep oversized files as candidates, then refuse with `ReadError::TooLarge` and a spoken reason | `doc_reader.rs::scan_folders` |
| 3 | Read Word heading styles (`w:pStyle` starting with `Heading`, `Title`) | `doc_reader.rs::docx_xml_to_text` |
| 4 | Look in Downloads, Desktop and `Documents\WhatsApp` (if present) | `orchestrator.rs::run_analyse_chat_docs` |
| 5 | Tests for each, plus break checks | `doc_reader.rs` tests |

**Live gate:** in the daily app, the owner says "analyse the doc &lt;name&gt; sent me" on a real received file and the card is correct.

---

## D1 — Make documents (the invoice generator)

### Module layout

```
src-tauri/src/doc_studio/
  mod.rs          entry points, DocStudioCenter (18th sub-centre in center.rs)
  spec.rs         typed specs: InvoiceSpec, LetterSpec, SheetSpec (serde)
  validate.rs     field checklist, arithmetic, provenance, Rule 46 checklist
  money.rs        rust_decimal amounts, rounding, tax split
  counter.rs      invoice number per financial year (sealed store)
  seller.rs       seller profile (name, address, GSTIN, bank/UPI, logo)
  render_xlsx.rs  rust_xlsxwriter
  render_docx.rs  docx-rs
  render_pdf.rs   Typst template → PDF
  templates/      invoice.typ, letter.typ, styles
```

### Steps

| # | Step | Done when |
|---|---|---|
| 1 | Add crates: `rust_xlsxwriter`, `docx-rs`, `rust_decimal`, Typst (choose `typst-as-lib` or `typst-bake` after a size and Indic-script spike) | Spike numbers written down |
| 2 | `spec.rs` and `validate.rs` (see doc 04) | Unit tests: bad sums, missing fields, invented values all refused |
| 3 | `money.rs` and `counter.rs` | Counter survives restart, never reuses a number, resets each 1 April |
| 4 | `seller.rs`: "my GSTIN is …" saved with a read-back confirmation | Stored sealed, shown in Command Hub |
| 5 | Renderers for invoice (PDF + xlsx), letter (docx), simple sheet (xlsx) | Golden-file tests: the same spec gives the same bytes (PDF compared by its text) |
| 6 | Output through `action_kernel`: `Documents\NEXUS\<kind>\<date>-<name>.<ext>`, never overwrite, undo | "Undo that" removes the file |
| 7 | Intents: `CreateInvoice`, `CreateLetter`, `CreateSheet` (doc 06) | Parser tests |
| 8 | Asking for missing fields one at a time, by voice | "What's the client's GSTIN, sir, or are they unregistered?" |
| 9 | Result card: file list, Open, Show in folder | Card shown, files open |

Where the model is used in D1: only to turn the user's words into a spec (one call on the owner's key), and only if owner decision 2 allows it. Without it, D1 still works by asking for each field.

**Live gate:** the owner makes 3 invoices and 2 letters by voice; every number and every required field is right.

---

## D2 — From what I see

| # | Source | How |
|---|---|---|
| 1 | Gmail in the browser | `browser_url.rs` thread id → fetch that one message body (`gmail.readonly`) |
| 2 | WhatsApp chat in front | Bridge `list_messages` for that chat (text only) |
| 3 | Any other window | UI Automation text, else `screen_context` capture + vision |
| 4 | Scanned PDF | `ocr.rs` page by page |
| 5 | Provenance | Every value carries `source` and a pointer; vision/OCR values are shown back before use |

**Live gate:** a Word letter from a real email on screen, and an Excel sheet from a real client chat.

---

## D3 — Plan card and approval

| # | Step |
|---|---|
| 1 | Plan markdown (goal, steps, files to make, questions, what NEXUS will not do), drawn with the existing `planMarkdown` renderer |
| 2 | Approve / Change / Cancel buttons and voice ("approve", "change step 2 to …", "cancel") |
| 3 | One-time token, single use, 10 minutes (as in `flows/`) |
| 4 | Only approved steps run; a plan may never contain send, delete or payment steps the user did not ask for in their own words |

**Live gate:** "analyse Raghav anna's doc and make a plan", approved by voice, runs and produces files.

---

## D4 — Edit and convert

- Edits always work on a copy (`umya-spreadsheet` for xlsx, an XML-level edit for docx) and show a short "what changed" list.
- Conversions: xlsx↔csv in process. docx→pdf and xlsx→pdf through Office COM when Office is installed. pdf→docx is text and tables only, and NEXUS says so.

**Live gate:** edit a real xlsx and docx without losing formatting or formulas; docx→pdf.

## D5 — Power BI

Level 1: a typed Excel data model. Level 2: a PBIP folder (model in TMDL plus a starter report). NEXUS says which level it delivered.

**Live gate:** the folder opens in Power BI Desktop on a machine that has it.

## D6 — Accuracy

30–50 of the owner's real emails, chats and documents, labelled privately (not in git), scored per field. Required before any rating above 3 stars for D1/D2.

## Effort guess

| Phase | Rough size |
|---|---|
| D0.1 | ½ day |
| D1 | 4–6 days |
| D2 | 3–4 days |
| D3 | 2–3 days |
| D4 | 3–4 days |
| D5 | 2–3 days |
| D6 | 1 day of tooling plus the owner's labelling |

These are guesses, not measurements.
