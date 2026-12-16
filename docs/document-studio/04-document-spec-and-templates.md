# 04 — Document spec and templates

Status: **design, not built.**

## 1. Pipeline

```
words / screen / chat / file
        │
        ▼
  model writes a SPEC (JSON)          ← the only thing the model produces
        │
        ▼
  validate.rs                         ← code decides; refuses or asks
   - required fields present
   - every value traced to a source, or marked computed / user said
   - arithmetic recomputed in code
   - invoice checklist (doc 05)
        │
        ▼
  show back (sidebar card)            ← always for vision/OCR values
        │
        ▼
  renderer + template → file          ← deterministic, same spec = same output
        │
        ▼
  action_kernel write (new file, never overwrite, undo)
```

## 2. Invoice spec (draft)

```json
{
  "kind": "invoice",
  "template": "gst" ,
  "seller": "profile",
  "buyer": {
    "name":    { "value": "Raghav Traders", "source": "whatsapp", "ref": "msg:3EB0…" },
    "gstin":   { "value": "36ABCDE1234F1Z5", "source": "user_said" },
    "address": { "value": "Hyderabad", "source": "whatsapp", "ref": "msg:3EB0…" },
    "state":   { "value": "Telangana", "source": "computed" }
  },
  "date":     { "value": "2026-12-14", "source": "computed" },
  "due_date": { "value": "2026-12-28", "source": "user_said" },
  "lines": [
    { "description": { "value": "Web design", "source": "whatsapp", "ref": "msg:…" },
      "hsn_sac": { "value": "998314", "source": "user_said" },
      "qty": "1", "unit": "job", "rate": "25000.00", "tax_rate": "18" }
  ],
  "notes": "Please pay by UPI."
}
```

Rules:

- `seller: "profile"` means the saved seller profile is used. The model never writes the seller's details.
- **The model never writes**: the invoice number, line totals, subtotal, tax amounts or grand total. Code computes them.
- Money is a decimal string, never a float.
- `source` is one of `user_said`, `gmail`, `whatsapp`, `file`, `uia`, `vision`, `ocr`, `computed`, `profile`. A value with no source is refused.
- `ref` points to where the value came from (a message id, a page and line, a screen region).

## 3. Checks in `validate.rs`

| Check | Failure |
|---|---|
| Required field missing | Ask the user for that one field |
| Value with source `whatsapp`/`gmail`/`file` not found in that source text | Refuse the value, ask |
| Value from `vision`/`ocr` | Show back, wait for "yes" |
| Quantity × rate ≠ line amount (if the source gave an amount) | Show both, ask which is right |
| Date order (due date before invoice date) | Ask |
| GSTIN shape (15 characters, state code matches the state) | Ask |
| Grand total over a limit the owner sets | Extra confirmation |

## 4. Letter and sheet specs

- **Letter:** recipient block, subject, body paragraphs (the model writes the body), sign-off. Sender details come from the profile.
- **Sheet:** column names and types, rows, optional totals row (formulas, not pasted numbers), sheet name.

## 5. Templates

| Template | Output | Neatness rules |
|---|---|---|
| `invoice-gst.typ` | PDF | Seller block top left, "Tax Invoice" title, number and date top right, line table with HSN/SAC, tax summary, total in words, bank/UPI, signature line |
| `invoice-simple.typ` | PDF | For non-GST: no tax columns |
| invoice register | xlsx | Excel Table, frozen header, ₹ number format, formula totals |
| `letter.docx` | docx | Letterhead, date, recipient, subject in bold, body, sign-off |
| `sheet` | xlsx | Excel Table, frozen header, column widths fitted, typed cells |

Templates live in `src-tauri/src/doc_studio/templates/` as plain text so they can be reviewed in git.

## 6. Golden tests

Each template has fixed specs in `tests/fixtures/doc_studio/` and expected outputs. PDFs are compared by extracted text and page count. xlsx files are compared by cell values and formulas.
