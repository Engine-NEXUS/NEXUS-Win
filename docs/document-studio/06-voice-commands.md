# 06 — Voice commands

✅ = works today (D0). Everything else is planned, with the phase that adds it.

## 1. Reading a document someone sent

| Say | Today | What NEXUS does |
|---|---|---|
| "Analyse the doc Raghav anna sent me" | ✅ | Finds the file, reads it, opens the card, speaks the counts |
| "Raghav anna sent me a doc, analyse it" | ✅ | Same |
| "Check the files my manager has sent" | ✅ | Same |
| "Open the PDF Priya shared" | ✅ | Same |
| "There are docs in the chat with Eesah, download and analyse them" | ✅ | Same. Says it can't download from WhatsApp if no file is found |
| "Raghav sent me a doc" (no action word) | ✅ not a command | Ignored on purpose |
| "Summarise what Raghav wants from me" | D2 + decision 2 | Meaning summary |

What it says when there's no file: "I couldn't find a document from Raghav anna in your Downloads. I can't download files from WhatsApp myself yet, so save it to Downloads and ask me again, sir."

## 2. Making documents (D1)

| Say | Result |
|---|---|
| "Make an invoice for Raghav Traders for web design, 25,000 plus GST" | Asks for missing fields, shows the card, writes PDF + xlsx |
| "Create a non-GST invoice for Priya, 5,000 for the logo" | Simple invoice |
| "Write a letter to the landlord saying I'll move out on 31 January" | docx letter |
| "Make an expense sheet with date, item and amount" | xlsx with a Table and a totals row |
| "My GSTIN is …" / "Save my bank details" | Seller profile, read back and confirmed |
| "Undo that" | Removes the file just written (Action Kernel) |

## 3. From what is on screen (D2)

| Say | Source |
|---|---|
| "Write a reply letter in Word to this email" | Gmail thread from the browser address |
| "Make the Excel sheet my client asked for in this chat" | WhatsApp chat text |
| "Make an invoice from this" | Window text, else the screen |

## 4. Plans (D3)

| Say | Result |
|---|---|
| "Analyse Raghav anna's doc and make a plan" | Plan card with Approve / Change / Cancel |
| "Approve" / "go ahead" | Runs the approved steps |
| "Change step 2 to a PDF" | Plan redrawn |
| "Cancel the plan" | Nothing runs |

## 5. Edit and convert (D4), Power BI (D5)

| Say | Result |
|---|---|
| "Add a GST column to this sheet" | Edits a copy, lists the changes |
| "Convert this to PDF" | docx/xlsx → PDF (Office when installed) |
| "Make this a CSV" | xlsx → csv |
| "Make a Power BI dashboard from this sheet" | Level 1 or 2, and says which |

## 6. Always confirmed, never automatic

Sending a file to anyone, deleting a file, overwriting a file, and anything involving payment.
