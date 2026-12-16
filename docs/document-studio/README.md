# Document Studio — documentation set

NEXUS reads documents people send you and, later, makes and edits invoices, Excel sheets, Word letters, PDFs and Power BI starters from what is on your screen.

Last updated: 2026-12-14.

## Where things stand

| Part | Phase | Status | Rating |
|---|---|---|---|
| Read a document someone sent (PDF, Word, Excel, text) | D0 + D0.1 | Built (D0.1 fixes 2026-12-14), tested in the test copy of the app and on 13 hard files; never used by voice in the daily app | 3 / 5 |
| Make invoices, Excel sheets, Word letters, PDFs | D1 | Not built | — |
| Work from the email / WhatsApp chat on screen | D2 | Not built | — |
| Plan card in the sidebar with Approve / Change / Cancel | D3 | Not built | — |
| Edit existing files, convert formats | D4 | Not built | — |
| Power BI starter (data model + PBIP folder) | D5 | Not built | — |
| Accuracy set and per-field scores | D6 | Not built | — |

## The documents, in reading order

| # | File | What it answers |
|---|---|---|
| 01 | [Analysis of the current state](01-current-state-analysis.md) | What exists today, how it works, what the tests showed, every known gap |
| 02 | [Research summary](02-research-summary.md) | The findings that shape the design, with links to the full research paper |
| 03 | [Implementation plan](03-implementation-plan.md) | D0.1 to D6: files, modules, order of work, live gate for each phase |
| 04 | [Document spec and templates](04-document-spec-and-templates.md) | The JSON the model writes, the checks code runs, how templates render |
| 05 | [Invoice rules (India, GST)](05-invoice-rules.md) | What an invoice must contain, numbering, money and tax handling, what is still unverified |
| 06 | [Voice commands](06-voice-commands.md) | Every phrasing NEXUS should understand, and what it says back |
| 07 | [Test plan and rating rubric](07-test-plan-and-rating.md) | How each phase is tested "in all ways" and how stars are given |
| 08 | [Decisions and risks](08-decisions-and-risks.md) | The owner's open decisions and the risk register |

## Related records

- Full research paper (sources and verification log): [`docs/research/document-studio/01-document-studio-research-2026-12-10.md`](../research/document-studio/01-document-studio-research-2026-12-10.md)
- Public research paper: `research/document-studio/research-paper.md` in the NEXUS-PAPERS repo
- Change record for D0: [`docs/changes/241-document-reader-d0.md`](../changes/241-document-reader-d0.md)
- Superseded design: [`docs/features/109-whatsapp-document-downloader-and-analyzer.md`](../features/109-whatsapp-document-downloader-and-analyzer.md)
