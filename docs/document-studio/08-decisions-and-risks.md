# 08 — Decisions and risks

## 1. Owner decisions (open)

| # | Decision | Options | Blocks |
|---|---|---|---|
| 1 | Invoice type and seller State | GST / non-GST / both; State | D1 invoices |
| 2 | Sending documents, chats and emails to a cloud model | Per request with a log / off by default / local only | Meaning summaries, D1 spec from words, D2 |
| 3 | WhatsApp bridge downloads attachments | Yes (new tool outside the read allowlist) / no, the user saves the file | Fully automatic "analyse what X sent" |
| 4 | Power BI | Levels 1–2 / HTML dashboard instead | D5 |
| 5 | Output folder | `Documents\NEXUS\<kind>\` (proposed) / other | D1 |
| 6 | Office COM | Use it when installed / always in-process for identical output | D4 conversions |
| 7 | Feature ratings row for document analysis | Add / not yet | Rating log |
| 8 | Grand total rounding | To the rupee / to the paisa | D1 money |

## 2. Risks

| Risk | Likelihood | Impact | Mitigation |
|---|---|---|---|
| Wrong number on an invoice sent to a client | Medium | High | Code computes all totals; provenance check; show back before writing; sending is never automatic |
| Model invents a line item or a GSTIN | Medium | High | Every value must be found in its source or said by the user |
| Misread value from a screenshot | High | Medium | Vision/OCR values always shown back |
| Prompt injection in a document or chat | Medium | High | Content is data; only the approved plan runs; no send/delete/pay steps unless the user said so |
| Client data sent to the cloud | Medium | High | Decision 2; egress log; local-only mode |
| A big sheet or file silently cut | Seen | Medium | D0.1 fix; the card always says what was not read |
| Tax rule built from memory, not the law | Medium | High | Unverified rules (doc 05) blocked until checked |
| Typst API changes or adds too much size | Medium | Low | Pin the version; measure size in the D1 spike; Word COM as a fallback |
| Overwriting or losing a user's file | Low | High | Action Kernel: new files only, edits on copies, undo |
| Promising Power BI and delivering a CSV | Medium | Medium | Say which level was delivered |
| RAM ceiling (600–700 MB) | Low | Medium | Nothing kept loaded; renderers run per request |
