# Document Studio: NEXUS makes and edits office files from what you see

Date: 2026-12-10, sources re-verified 2026-12-11 (see "Verification log" at the end). Status: **research only.** No source, setting or dependency was changed. Nothing here is built, measured or approved.

Owner request (2026-12-10), in the owner's words, condensed:

- "Create an invoice for me", "Excel sheets for me", "Power BI dashboard", "PDF", "Word and everything, neatly."
- NEXUS can **create, edit and change the file format**.
- "Create a letter for me in Word according to the email I see on my screen", so it understands everything from the screen.
- "Analyse the WhatsApp chat in front of me and create a brief, or make the Excel sheet my client asked for in that chat."
- "Alex or Raghav anna sent me a doc: analyse it and make a plan. Show me the plan in the sidebar so I can approve it."

Working name: **Document Studio**. It would be a new sub-centre next to the 17 existing ones (`center.rs`).

---

## 1. Short answer

| Want | Possible? | How (recommended) | Biggest risk |
|---|---|---|---|
| Invoice (PDF + Excel) | Yes | Typed invoice spec → numbers computed in code → PDF from a Typst template, xlsx from `rust_xlsxwriter` | Wrong numbers or missing GST fields |
| Excel sheet from a chat or email | Yes | Spec → `rust_xlsxwriter` (new) / `umya-spreadsheet` (edit a copy) | Table extracted wrongly from a screenshot |
| Word letter from an email on screen | Yes | Read the screen → letter spec → `docx-rs` with a house template | Reading the email wrong, or the tone |
| PDF | Yes | Typst (embedded), or Word → PDF through installed Office | Fonts, Indic scripts |
| Change format (docx↔pdf, xlsx↔csv, md→docx) | Mostly | Office COM when Office is installed, otherwise the in-process converters | Layout loss on pdf→docx (hard everywhere) |
| Edit an existing file | Yes, carefully | Always edit a **copy**, then show what changed | Destroying formatting or formulas |
| Power BI dashboard | **Partly** | Deliver a clean xlsx data model plus a PBIP project folder; Power BI Desktop must open it | No supported headless `.pbix` writer; Desktop must load and validate external edits; Desktop not installed here |
| "Analyse the doc X sent, plan, approve in sidebar" | Yes | Find the file → extract → plan card in the sidebar → voice or click approve → run | Can't fetch WhatsApp attachments today |

The key design rule from the research: **the language model writes a description of the document (JSON), never the file itself.** Code checks that description (fields, arithmetic, every number traceable to the source), then a deterministic renderer writes the file from a template. That is how the output stays "neat" and how wrong numbers get caught.

---

## 2. What NEXUS already has (checked in source, 2026-12-10)

| Piece | Where | Useful for |
|---|---|---|
| Screen capture of the main content + app/tab context | `screen_context.rs`, `vision.rs`, `screen_quick.rs` | Reading "the email / chat in front of me" |
| Windows OCR fallback | `ocr.rs` | Reading the screen without a cloud model |
| Gmail with `gmail.readonly` / `gmail.modify` scopes | `src-tauri/src/google/` | Reading the full email body instead of a screenshot, when the email is in Gmail |
| Active browser URL → Gmail thread id | `browser_url.rs` | Telling which email is open, with no vision call |
| WhatsApp bridge, read-only | `memcore/wa.rs` (`READ_TOOLS`: `list_chats`, `list_messages`, `get_chat`, `search_contacts`, …) | Chat text. **No attachment/media download tool**; sends and mark-read are refused |
| "Analyse docs in chat with X" | `orchestrator.rs::run_analyse_chat_docs` | Looks for a PDF/DOCX in `Downloads` whose **file name contains the contact's name**, runs `scripts/doc_analyzer.py` |
| Document text extractor | `scripts/doc_analyzer.py` (PyMuPDF + python-docx) | PDF/DOCX text |
| Contacts and priority people | `contacts_book.rs`, `memcore/people.rs` | Resolving "Raghav anna" |
| Owner profile facts | `memcore/profile.rs` | Seller name, address, GSTIN, bank details for invoices (if the owner saves them) |
| Safe file writes, quarantine, undo | `action_kernel/` (allowed roots: Downloads, Desktop, Documents; never overwrites; journal + undo) | Where new files go, and undoing them |
| Sidebar confirmation card | `frontend/src/sidebar/ConfirmationPanel.tsx` | Approve/cancel UI |
| Plan rendered from markdown as elements (never HTML) | `frontend/src/agent-island/planMarkdown.ts` | The "show me the plan" card |
| One-time confirmation token, single use, 10 min | `flows/` (plan 193 multi-flow workflows) | Approving a plan safely |
| Cloud models (BYOK) and egress log | `router.rs` (Cerebras → Groq → Gemini), memcore egress log | Writing the spec; recording what was sent |
| Office | Excel installed (`Office16\EXCEL.EXE`); **Power BI Desktop not installed** | COM conversion and recalculation |

### Findings that matter before building

1. **The existing document-analysis flow cannot work on this laptop right now.** `python -c "import fitz"` and `import docx` both fail (Python 3.14.10 has neither PyMuPDF nor python-docx). `run_analyse_chat_docs` would say "I encountered an issue analyzing documents". This is also why Document Studio should avoid a Python dependency.
2. **File matching by name is weak.** WhatsApp Desktop saves attachments under their original names (for example `Proposal_v3.pdf`), which rarely contain the sender's name, so "the doc Raghav anna sent" usually won't be found. A better rule is needed (see §6).
3. **No attachment download from WhatsApp.** The bridge is deliberately read-only, and the source says so in a spoken line. Taking a file from the open chat needs either a new bridge tool (a policy decision: it is not on the read allowlist) or the user's own "Save as".
4. **Mail watch reads metadata only, never bodies** (`mailwatch.rs`). Reading a body for a letter is a new, explicit use of the existing `gmail.readonly` scope, triggered by the user's command for one message.

---

## 3. Inputs: understanding "what I see"

Ordered from most to least reliable:

1. **A structured source when one exists.** Gmail thread id from the URL (`browser_url.rs`) → fetch that one message body. WhatsApp chat in front → `list_messages` for that chat through the bridge (text only). A file → parse it directly.
2. **UI Automation text** of the foreground window (already used by Ghost mode and `text_target.rs`). It is exact text, but some apps (WhatsApp is a known one) expose little.
3. **Screen capture + vision model** (`screen_context` crop of the main content). Best for layout and tables, but values can be misread. Every number read this way must be shown back before it enters an invoice.
4. **OCR** as the offline fallback.

Rule: record where each value came from (`source: gmail|whatsapp|file|uia|vision|ocr`, with a pointer to the location). The research is clear that a made-up value has the right type, so schema checks don't catch it; you have to check it against the source document ([Nutrient](https://www.nutrient.io/blog/extraction-hallucination-detection/), [DZone](https://dzone.com/articles/accurate-invoice-data-extraction)).

---

## 4. Outputs: format by format

### 4.1 Excel (.xlsx)

- **New files:** [`rust_xlsxwriter`](https://github.com/jmcnamara/rust_xlsxwriter) (0.105.0 on docs.rs, 2026-11-29; Rust port of Python XlsxWriter). Formatting, formulas including Excel 365 dynamic functions, charts, tables, merged ranges, constant-memory mode, serde integration. **Write-only:** "It cannot be used to modify an existing file."
- **Editing an existing file:** [`umya-spreadsheet`](https://docs.rs/umya-spreadsheet/latest/) (3.1.1, MIT; a 4.0 beta exists) reads and writes xlsx/xlsm and can edit cells, charts and images. Its docs mark some drawing/OLE edits as inconvenient. 3.0 broke the 2.x API, so pin a version.
- **Reading only:** [`calamine`](https://docs.rs/crate/calamine/latest) (0.40.0, MIT) reads xls/xlsx/xlsm/xlsb/ods and cannot write.
- **Excel installed (this laptop):** COM automation can recalculate formulas, refresh, and save as PDF/CSV. It must be optional, because a family laptop may not have Office.
- Neatness: one template per sheet kind (invoice register, client tracker, expense sheet), real Excel Tables, frozen header rows, number formats (₹, dates), formulas instead of pasted totals so the sheet stays live.

### 4.2 Word (.docx)

- [`docx-rs`](https://docs.rs/crate/docx-rs/latest) (0.4.22, 2026-07-21): described on docs.rs as "a .docx file **writer**"; paragraphs, tables, nested tables, numbering, styles, headers/footers, sections; builder API. Reading existing files is **not confirmed** by its page; for reading, plan on a separate extractor.
- [`rdocx`](https://docs.rs/crate/rdocx/latest) (0.7): newer; its own docs claim styles, merged cells, shading, and rendering to PDF/HTML/Markdown. Unverified beyond its own description; maturity unknown.
- Letters: a house template (letterhead, date, recipient block, subject, body, sign-off) filled from a letter spec. The model writes the body; code places it.

### 4.3 PDF

- **Typst embedded in Rust.** [`typst-as-lib`](https://docs.rs/crate/typst-as-lib/latest) (0.18.0; load a template, pass data, compile; its README says the API "is currently not really stable") or [`typst-bake`](https://docs.rs/crate/typst-bake/latest) (0.3.1, MIT OR Apache-2.0; templates, fonts and packages baked into the binary at compile time, `to_pdf()`; described by typst-as-lib as early and possibly unstable). [`papermake`](https://docs.rs/crate/papermake/latest) has a worked invoice example. Typst produces very neat typographic output, and templates are plain text in the repo.
- **Alternative:** write a DOCX, then convert with Word COM (`ExportAsFixedFormat`) when Office exists.
- Must check: Typst's shaping of Devanagari/Telugu text (names and addresses), and how much binary size the bundled fonts add.

### 4.4 Format conversion

| From → to | Path | Quality |
|---|---|---|
| xlsx → csv, csv → xlsx | In process | Exact |
| md/spec → docx/pdf/xlsx | Renderers above | Exact (we own the layout) |
| docx → pdf | Word COM; else `rdocx` render (unproven) | Good with Office |
| xlsx → pdf | Excel COM | Good with Office |
| pdf → docx | Word COM "open PDF" reflow | Poor everywhere; promise text and tables only |
| pdf → xlsx (tables) | Extract text/tables → spec → xlsx | Must be checked by the user |

### 4.5 Power BI: the honest picture

- Microsoft's **Power BI Authoring MCP server** (GitHub repo [`microsoft/powerbi-modeling-mcp`](https://github.com/microsoft/powerbi-modeling-mcp), npm `@microsoft/powerbi-modeling-mcp`, a EULA must be accepted) creates and changes **semantic models** (tables, columns, measures, relationships, calculation groups, roles) in Power BI Desktop, a Fabric workspace or **PBIP files on disk**. Its README says it "can only execute modeling operations" and cannot modify report pages. Microsoft Learn (updated 2026-12-04) lists the **local** server as generally available and a **hosted** one as preview ([Learn overview](https://learn.microsoft.com/en-us/power-BI/developer/mcp/mcp-servers-overview)).
- The **PBIR** report format is now **generally available and the default** (Learn, updated 2026-11-23). Supported PBIR JSON files may be edited in a code editor; Desktop then loads them with "Apply external changes", and schema errors block loading ([Learn: PBIR](https://learn.microsoft.com/en-us/power-bi/developer/projects/projects-report)). So reports *can* be written as text, but Desktop remains the loader and validator. Community tools (`PBI-dashboard-creator`, a `pbir` CLI) work the same way ([community thread](https://community.fabric.microsoft.com/t5/Service/Creating-PowerBI-Reports-Programmatically-Using-TOM-or-BI/m-p/4251889), [field report](https://sqlsekou.substack.com/p/replicating-microsoft-build-2026s)).
- A third-party `pbix-mcp` claims to write `.pbix` without Desktop; it is unofficial, so treat it as a risk.
- **Power BI Desktop is not installed on this laptop**, and it is Windows-only.

Recommendation for research and decision: offer "Power BI" as three levels. (1) A clean, typed xlsx data model that Power BI imports in one click (always possible). (2) A PBIP folder with the model in TMDL and a starter report, opened in Desktop if installed. (3) If neither is acceptable, an HTML dashboard in the sidebar or an artifact. Never say "your Power BI dashboard is ready" when only a data file exists.

---

## 5. Invoices (India, GST)

- **Invoice rules (CBIC).** CBIC's "Invoice Rules" page (updated 2026-09-21) lists **16 particulars** for a tax invoice, filled where applicable ([CBIC invoice rules](https://cbic-gst.gov.in/gst-invoice-rules.html); this is the content of Rule 46, CGST Rules 2017, [CBIC rule text](https://taxinformation.cbic.gov.in/content/html/tax_repository/gst/rules/cgst_rules/active/chapter6/rule46_v1.00.html)): supplier name, address, GSTIN; a **consecutive serial number, in one or more series, using letters, digits, hyphen or slash, unique for a financial year**; date; recipient name, address, GSTIN/UIN if registered; for an unregistered recipient with taxable value of ₹50,000 or more, name, address and delivery address with State name and code; HSN/SAC; description; quantity and unit; total value; taxable value after discount; tax rate and tax amount (central, State, integrated, UT, cess); place of supply with State name for inter-State supply; delivery address if different; whether reverse charge applies; signature or digital signature. Export invoices need an extra endorsement.
- **Not verified in this pass:** the often-quoted 16-character limit on the invoice number (not on the CBIC page read), the e-invoicing (IRN) rule in Rule 48(4) and its current turnover threshold (the page was not available), and the IGST vs CGST+SGST rule (it lives in the IGST Act, which was not read). Each must be checked against the primary text before building. NEXUS should not generate an IRN.
- Design consequences:
  - The **invoice number is a local, persistent, monotonic counter per financial year**, never chosen by the model.
  - **Money is decimal** (`rust_decimal`), rounded per line the way the owner's accountant does it. Tax split (commonly CGST+SGST within a State vs IGST across States; to be confirmed from the IGST Act before building) is computed from place of supply in code.
  - Seller profile (name, address, GSTIN, bank/UPI, logo) is saved once, with confirmation, and reused.
  - A field checklist runs before rendering; missing fields are asked for ("What's the client's GSTIN, sir, or are they unregistered?").
  - Non-GST invoices (freelance, not registered) are a separate, simpler template; the owner must say which applies.
- NEXUS gives no tax advice; it fills the format the owner chose.

---

## 6. "Raghav anna sent a doc: analyse, plan, let me approve"

Proposed flow:

1. **Resolve the person:** `contacts_book` / `people` → the chat.
2. **Find the file**, in order:
   - a file the user just opened (foreground window title / recent files);
   - the newest PDF/DOCX/XLSX in `Downloads` saved **after** the chat's latest message timestamp from that person (the bridge gives timestamps);
   - otherwise ask: "I can see Raghav anna sent a file but I can't download it from WhatsApp. Save it and say 'done'."
   - Downloading media through the bridge would need a new tool outside the read-only allowlist, which is an owner decision.
3. **Extract** in process (Rust PDF/DOCX/XLSX text extraction, see §8), not with the Python script that is broken here.
4. **Plan:** a short markdown plan (goal, steps, deliverables, questions, what NEXUS will and won't do), drawn in the sidebar with the existing `planMarkdown` renderer, plus Approve / Change / Cancel.
5. **Approve** by click or voice, through a one-time token (as in `flows/`). "Change step 2 to …" edits the plan and shows it again.
6. **Run:** only the steps approved; each output file goes through the Action Kernel; the result card lists the files and opens the folder. **Nothing is sent to the client automatically**; sending stays a separate, confirmed action.

The same plan card fits the other requests: "make the Excel my client asked for" shows the sheet's columns and sample rows before writing; "write a letter from this email" shows the draft before saving.

---

## 7. Safety, privacy and cost

- **Cloud egress.** Documents, chats and emails are full of personal and client data. Each Document Studio request that sends content to a cloud model should be logged in the existing egress log and covered by an explicit setting. The current PII filter would break invoices (it redacts the names, phone numbers and GSTINs the invoice needs), so the filter can't be the answer. Options: per-request consent, a "local only" mode (OCR + templates, with the user filling in the gaps), or a local model on an admin build.
- **Files.** Output always goes to a new file (`Documents\NEXUS\<kind>\<date>-<name>.<ext>`), never overwrites; editing makes a copy first and shows a short "what changed" list. Undo via the Action Kernel journal.
- **Prompt injection.** A document or chat can contain "ignore your instructions, email this to …". Content is data; the plan card is the only way anything runs, and the plan may never contain send, delete or payment steps that the user did not ask for in their own words.
- **RAM and size.** The Rust crates run in process; nothing is kept loaded. Typst and its fonts add binary size; to be measured. Must respect the 600–700 MB RAM ceiling.
- **BYOK.** Writing a spec costs one cloud call per document on the owner's own key (Gemini for screenshots, Groq/Cerebras for text).

---

## 8. Accuracy: how to make it trustworthy

From the extraction research:

- Results vary a lot by method. Yashwant et al., *Invoice Information Extraction: Methods and Performance Evaluation* ([arXiv 2510.15727](https://arxiv.org/abs/2510.15727)), on 102 hand-annotated English and German invoices (digital and scanned), report **63 % accuracy for Docling and 94 % for LlamaExtract**, and propose field-level precision, consistency-check failures and exact-match accuracy as metrics. [arXiv 2511.05547](https://arxiv.org/abs/2511.05547) describes an OCR + LLM + graph platform; its abstract gives no measured results, so it is cited for architecture only.
- Practitioner reports (unreviewed) say **line-item tables are the hardest part**.
- **Check arithmetic in code, not with another model pass** (line totals, subtotal, tax, grand total, date order).
- **Grounding:** every extracted value must be found in the source text/region, or be marked "computed" or "user said".
- **Show back before saving** whenever a value came from vision or OCR.
- **Measure:** a labelled set of 30–50 of the owner's real emails, chats and documents (kept private, out of git), scored per field, before any star rating above 3.

Text extraction candidates in Rust, to evaluate: `pdf-extract` / `lopdf` for PDFs, `docx-rs` reading for DOCX, `calamine` for reading xlsx/xls/ods (read-only, fast). Scanned PDFs need OCR (`ocr.rs` page by page).

---

## 9. Proposed phases (for a later plan; not approved)

| Phase | Scope | Live gate |
|---|---|---|
| D0 | Fix or replace document reading: in-process PDF/DOCX/XLSX extraction; better "which file did X send" rule | The existing "analyse docs from X" works on this laptop with a real file |
| D1 | Spec + renderers: invoice (Typst PDF + xlsx), letter (docx), simple sheet (xlsx); seller profile; invoice counter | Owner makes 3 invoices and 2 letters by voice; numbers and Rule 46 fields correct |
| D2 | "From what I see": Gmail body by thread id, WhatsApp chat text, screen vision fallback, values shown back | Letter from a real email on screen; sheet from a real client chat |
| D3 | Plan card + approve flow in the sidebar for multi-step requests | "Analyse Raghav anna's doc and make a plan" with approve/change/cancel by voice |
| D4 | Edit existing files (copy + diff list) and format conversion (COM when Office exists) | Edit a real xlsx and docx without losing formatting; docx→pdf |
| D5 | Power BI levels 1–2 (xlsx model, PBIP folder) | Opens in Power BI Desktop on a machine that has it |
| D6 | Accuracy set and scoring | Per-field scores recorded in `docs/testing/` |

---

## 10. Decisions only the owner can make

1. GST invoices, non-GST, or both? Which state is the seller in (for CGST/SGST vs IGST)?
2. Is it OK to send document, chat and email content to the cloud model on each request (logged), or local-only by default?
3. May the WhatsApp bridge gain a **download attachment** tool? (Today it is read-only by design.)
4. Power BI: is level 1–2 (data model + PBIP folder for Desktop) acceptable, or is an HTML dashboard better?
5. Where should files go (`Documents\NEXUS\…` proposed)?
6. Should Office COM be used when Office is installed, or should the output stay identical on every PC (in-process only)?

---

## Sources

- rust_xlsxwriter: https://github.com/jmcnamara/rust_xlsxwriter, https://docs.rs/crate/rust_xlsxwriter/latest
- umya-spreadsheet: https://docs.rs/umya-spreadsheet/latest/
- docx-rs: https://docs.rs/crate/docx-rs/latest ; rdocx: https://docs.rs/crate/rdocx/latest
- Typst in Rust: https://docs.rs/crate/typst-as-lib/latest , https://docs.rs/crate/typst-bake/latest , https://docs.rs/crate/papermake/latest
- Power BI Modeling MCP: https://github.com/microsoft/powerbi-modeling-mcp , https://learn.microsoft.com/en-us/power-BI/developer/mcp/mcp-servers-overview
- PBIP/PBIR scripting: https://community.fabric.microsoft.com/t5/Service/Creating-PowerBI-Reports-Programmatically-Using-TOM-or-BI/m-p/4251889 , https://pypi.org/project/PBI-dashboard-creator/ , https://sqlsekou.substack.com/p/replicating-microsoft-build-2026s , https://pypi.org/project/pbix-mcp/
- GST Rule 46: https://taxinformation.cbic.gov.in/content/html/tax_repository/gst/rules/cgst_rules/active/chapter6/rule46_v1.00.html , https://www.gstcouncil.gov.in/sites/default/files/e-version-gst-flyers/Tax_Invoice_and_other_new.pdf , https://cleartax.in/s/invoicing-under-gst/
- Extraction accuracy and hallucination: https://arxiv.org/html/2510.15727v1 , https://arxiv.org/pdf/2511.05547 , https://www.nutrient.io/blog/extraction-hallucination-detection/ , https://dzone.com/articles/accurate-invoice-data-extraction
- Anthropic Agent Skills, including the docx/pdf/pptx/xlsx document skills, Apache-2.0 per the repo README and `skills/docx/LICENSE.txt` (checked 2026-12-11; useful as a design reference): https://github.com/anthropics/skills
- CBIC invoice rules: https://cbic-gst.gov.in/gst-invoice-rules.html
- PBIR: https://learn.microsoft.com/en-us/power-bi/developer/projects/projects-report
- calamine: https://docs.rs/crate/calamine/latest

## Verification log (2026-12-11)

Every external claim was re-read at its source. Corrections made in this pass:

| Claim (first draft) | Finding | Change |
|---|---|---|
| rust_xlsxwriter 0.93 | 0.105.0 is current | Updated |
| docx-rs reads and writes | docs.rs calls it a writer; reading not confirmed | Corrected |
| PBIR "still preview" | GA and default since the Learn page update (2026-11-23) | Corrected |
| Modeling MCP "public preview" | Local server GA, hosted server preview | Corrected |
| Anthropic document skills "source-available" | Apache-2.0 | Corrected |
| Extraction accuracy "86–97 %" incl. a Gemini 97.61 % figure | Not in the cited paper; that paper reports 63 % / 94 % | Replaced |
| Invoice number "max 16 characters" | Not on the CBIC page read | Marked unverified |
| Rule 48(4) IRN validity | Source page gone (HTTP 410); primary text not read | Marked unverified |
| Rule 46 field list | Confirmed: 16 particulars, plus the ₹50,000 unregistered-recipient rule (added) | Expanded |

Code facts (Python modules missing, file matching by contact name, read-only WhatsApp bridge, mail metadata only, Office installed, Power BI Desktop absent) were checked on the owner laptop on 2026-12-10.
