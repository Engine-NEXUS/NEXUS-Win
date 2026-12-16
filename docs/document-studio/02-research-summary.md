# 02 — Research summary

Condensed from the full paper, [`docs/research/document-studio/01-document-studio-research-2026-12-10.md`](../research/document-studio/01-document-studio-research-2026-12-10.md), whose sources were re-verified on 2026-12-11. Read the paper for links, versions and the verification log.

## 1. The one design rule

**The language model writes a description of the document as JSON, never the file itself.** Code then checks that description: required fields, arithmetic, and that every value can be traced to its source. A fixed template renders the file. This is how the output stays neat and how wrong numbers get caught before they reach a client.

Why: research on invoice extraction shows that made-up values have the right type, so schema checks alone don't catch them. Values have to be checked against the source (Nutrient, DZone). Measured accuracy varies a lot by method: 63 % for Docling and 94 % for LlamaExtract on 102 hand-labelled invoices (arXiv 2510.15727). Line-item tables are the hardest part.

## 2. Libraries (all run inside NEXUS, no Python)

| Job | Library | Fact that matters |
|---|---|---|
| New Excel files | `rust_xlsxwriter` 0.105 | Formats, formulas, tables, charts. **Write-only** |
| Edit Excel files | `umya-spreadsheet` 3.1.1 | Reads and writes. 3.x broke the 2.x API, so pin the version |
| Read Excel | `calamine` 0.40 | Already in NEXUS (D0) |
| Word files | `docx-rs` 0.4.22 | A writer. Reading isn't confirmed (D0 reads .docx by hand) |
| PDF | Typst via `typst-as-lib` 0.18 or `typst-bake` 0.3.1 | Very neat output, templates are plain text. The API is marked unstable. Indian scripts and font size still need checking |
| Read PDF | `pdf-extract` 0.12 | Already in NEXUS (D0). Glues words on some files |
| Conversion with Office | Word and Excel through COM | Optional. Office is installed on this laptop, but may not be on others |

## 3. Power BI, honestly

- Microsoft's Power BI Modeling MCP server edits **semantic models** (tables, measures, relationships), not report pages. Its local server is generally available; the hosted one is in preview.
- The PBIR report format is generally available and the default. Report JSON can be written as text, but **Power BI Desktop must load and validate it**.
- Power BI Desktop isn't installed on this laptop, and it runs on Windows only.
- So NEXUS can offer three levels: (1) a clean Excel data model, (2) a PBIP folder that Desktop opens, (3) an HTML dashboard instead. It must never say "your dashboard is ready" when only a data file exists.

## 4. Inputs, most to least reliable

1. A structured source: a Gmail message by its thread id (from the browser address), WhatsApp chat text from the bridge, or the file itself.
2. UI Automation text of the window in front.
3. Screen capture plus a vision model (good at tables, but can misread numbers).
4. Windows OCR, offline.

Every value records where it came from. Anything read by vision or OCR is shown back before use.

## 5. Facts about NEXUS found during research

- The old document flow could never run here: the Python libraries it needed were missing. Replaced in D0.
- The WhatsApp bridge is read-only by design. It cannot download attachments.
- Mail watching reads metadata only. Reading an email body for a letter would be a new, explicit use of the existing Gmail scope, for one message, on the user's command.
- `action_kernel/` already writes files safely (allowed folders, never overwrites, journal and undo). New files should go through it.
- The sidebar already has a confirmation card and a markdown plan renderer that draws elements, never HTML.

## 6. Open research questions (check before building)

| Question | Needed for | Status |
|---|---|---|
| Typst's shaping of Devanagari and Telugu names | PDF invoices | Not checked |
| Binary size added by Typst and fonts | Installer size, RAM ceiling | Not measured |
| CGST+SGST versus IGST rule in the IGST Act | Tax split | Primary text not read |
| E-invoicing (IRN) threshold, Rule 48(4) | Whether NEXUS must warn | Source page gone, not verified |
| 16-character invoice-number limit | Numbering format | Not on the CBIC page read |
| How Excel COM behaves when Excel is already open | D4 conversion | Not tested |
| Position-aware PDF text extraction in Rust | Fixing glued words | Not researched |
