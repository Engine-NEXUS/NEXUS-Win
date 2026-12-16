# 05 — Invoice rules (India, GST)

Status: **reference for D1.** NEXUS gives no tax advice. It fills the format the owner chose. Anything marked unverified must be checked against the primary text before it's built.

## 1. What a tax invoice must contain (verified)

Source: the CBIC "Invoice Rules" page (updated 2026-09-21), which sets out Rule 46 of the CGST Rules 2017. Links are in the research paper.

| # | Particular | Where NEXUS gets it |
|---|---|---|
| 1 | Supplier name, address, GSTIN | Seller profile |
| 2 | Consecutive serial number, unique for the financial year; one or more series; letters, digits, hyphen or slash | `counter.rs` |
| 3 | Date of issue | Today, unless the user says otherwise |
| 4 | Recipient name, address, GSTIN/UIN if registered | Chat, email, file or asked |
| 5 | Unregistered recipient, taxable value ₹50,000 or more: name, address, delivery address with State name and code | Asked when it applies |
| 6 | HSN code (goods) or SAC (services) | Asked, then remembered per item |
| 7 | Description | Source or asked |
| 8 | Quantity and unit | Source or asked |
| 9 | Total value | Computed |
| 10 | Taxable value after discount | Computed |
| 11 | Tax rate and amount (central, State, integrated, UT, cess) | Computed from rates |
| 12 | Place of supply with State name (inter-State) | Asked or from the address |
| 13 | Delivery address if different | Asked when relevant |
| 14 | Whether reverse charge applies | Default "No", shown on the card |
| 15 | Signature or digital signature | Signature line or image from the profile |
| 16 | Export endorsement (exports only) | Separate template, later |

## 2. Numbering

- One counter per financial year (1 April to 31 March), stored sealed, starting at 1.
- Format set once by the owner, for example `INV/2026-27/0001`.
- A number is used only when the file is written. A cancelled draft does not use one.
- The model never chooses the number.

## 3. Money

- `rust_decimal`, never floating point.
- Rounding: per line to 2 decimals. Whether to round the grand total to the rupee is an owner setting, defaulting to off.
- Amount in words (Indian system: lakh, crore) is generated in code.

## 4. Tax split (unverified, check first)

The common rule is CGST + SGST when the seller and buyer are in the same State, and IGST across States. This lives in the IGST Act, which **has not been read yet**. Don't build it until it's verified against the primary text.

## 5. Not verified, don't rely on

| Claim | Status |
|---|---|
| Invoice number limited to 16 characters | Not on the CBIC page read |
| E-invoicing (IRN) rules and turnover threshold, Rule 48(4) | Source page gone. NEXUS will never generate an IRN |

## 6. Non-GST invoices

A simpler template for people who aren't registered: no GSTIN, no tax columns, and titled "Invoice" (what title an unregistered person must use hasn't been checked). The owner chooses GST or non-GST (owner decision 1).
