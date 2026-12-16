//! Document Studio D0: read a document on this laptop and describe it honestly.
//!
//! Replaces `scripts/doc_analyzer.py` for "analyse the doc Raghav sent". That
//! script needed PyMuPDF and python-docx (absent on the owner laptop, so every
//! run failed) and invented a "rating out of 10" from keyword counts. This
//! module reads PDF, Word (.docx), Excel/ODS and plain text in-process and
//! reports only facts found in the file: size, headings, dates, amounts and
//! lines that ask for something. Nothing is sent online.
//!
//! Pure parts (format detection, docx XML scan, digest, file choice) are free
//! of I/O and tested here; `read_document` and `scan_folders` touch the disk.
//! Plan: docs/research/document-studio/01-document-studio-research-2026-12-10.md (phase D0).

use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// Largest file we will open (bytes).
pub(crate) const MAX_FILE_BYTES: u64 = 40 * 1024 * 1024;
/// Most decompressed XML we read from a .docx (zip-bomb guard).
const MAX_XML_BYTES: u64 = 60 * 1024 * 1024;
/// Text kept after extraction (characters).
const MAX_TEXT_CHARS: usize = 400_000;
/// Rows kept from the top of each spreadsheet sheet.
const MAX_SHEET_ROWS: usize = 2_000;
/// Rows also kept from the bottom of a sheet that was cut, so a totals row
/// at the end is still read.
const SHEET_TAIL_ROWS: usize = 5;
/// A file saved this recently counts as "the one you just got".
pub(crate) const RECENT_SECS: u64 = 20 * 60;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DocKind {
    Pdf,
    Word,
    Spreadsheet,
    Text,
}

impl DocKind {
    pub(crate) fn from_path(path: &Path) -> Option<DocKind> {
        let ext = path.extension()?.to_string_lossy().to_lowercase();
        match ext.as_str() {
            "pdf" => Some(DocKind::Pdf),
            "docx" => Some(DocKind::Word),
            "xlsx" | "xlsm" | "xlsb" | "xls" | "ods" => Some(DocKind::Spreadsheet),
            "txt" | "md" | "csv" => Some(DocKind::Text),
            _ => None,
        }
    }

    fn label(self) -> &'static str {
        match self {
            DocKind::Pdf => "PDF",
            DocKind::Word => "Word document",
            DocKind::Spreadsheet => "spreadsheet",
            DocKind::Text => "text file",
        }
    }

    fn unit(self) -> Option<&'static str> {
        match self {
            DocKind::Pdf => Some("page"),
            DocKind::Spreadsheet => Some("sheet"),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct DocText {
    pub kind: DocKind,
    /// Pages for a PDF, sheets for a spreadsheet, 0 otherwise.
    pub units: usize,
    pub text: String,
    pub truncated: bool,
    /// Headings marked by the document's own styles (Word "Heading 1", "Title").
    pub headings: Vec<String>,
    /// Sheets whose middle rows were not read.
    pub sheet_cuts: Vec<SheetCut>,
}

/// A sheet too long to read whole: the first `MAX_SHEET_ROWS` and the last
/// `SHEET_TAIL_ROWS` rows were read, the rows between were not.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct SheetCut {
    pub sheet: String,
    pub read: usize,
    pub total: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum ReadError {
    Unsupported(String),
    TooLarge(u64),
    Io(String),
    Locked,
    Damaged(String),
    /// Opened fine but holds no text (a scanned PDF, an empty sheet).
    NoText,
}

impl ReadError {
    /// Technical detail for the log (never spoken).
    pub(crate) fn detail(&self) -> String {
        match self {
            ReadError::Unsupported(ext) => format!("unsupported extension .{ext}"),
            ReadError::TooLarge(b) => format!("{b} bytes"),
            ReadError::Io(e) | ReadError::Damaged(e) => e.clone(),
            ReadError::Locked => "password protected".into(),
            ReadError::NoText => "no extractable text".into(),
        }
    }

    /// One spoken sentence, without the address word.
    pub(crate) fn spoken(&self, name: &str) -> String {
        match self {
            ReadError::Unsupported(ext) if ext == "doc" => format!("{name} is an old Word .doc file, which I can't read yet. Saving it as .docx would let me read it"),
            ReadError::Unsupported(ext) => format!("I can't read .{ext} files yet, so I couldn't open {name}"),
            ReadError::TooLarge(b) => format!("{name} is {} megabytes, which is more than I read at once", b / (1024 * 1024)),
            ReadError::Io(_) => format!("I couldn't open {name}; it may be in use by another app"),
            ReadError::Locked => format!("{name} is password protected, so I can't read it"),
            ReadError::Damaged(_) => format!("{name} looks damaged; I couldn't read its contents"),
            ReadError::NoText => format!("{name} has no text I can read. If it's a scanned document, I can't read scans yet"),
        }
    }
}

// ─── Reading ────────────────────────────────────────────────────────────

/// Read a document's text. Blocking; call from `spawn_blocking`.
pub(crate) fn read_document(path: &Path) -> Result<DocText, ReadError> {
    let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    let kind = DocKind::from_path(path).ok_or(ReadError::Unsupported(ext))?;
    let size = std::fs::metadata(path).map_err(|e| ReadError::Io(e.to_string()))?.len();
    if size > MAX_FILE_BYTES {
        return Err(ReadError::TooLarge(size));
    }
    let bytes = std::fs::read(path).map_err(|e| ReadError::Io(e.to_string()))?;
    let mut headings = Vec::new();
    let mut sheet_cuts = Vec::new();
    let (units, raw) = match kind {
        DocKind::Pdf => read_pdf(&bytes)?,
        DocKind::Word => {
            let (text, h) = read_docx_with_headings(&bytes)?;
            headings = h;
            (0, text)
        }
        DocKind::Spreadsheet => {
            let (units, text, cuts) = read_sheets(path)?;
            sheet_cuts = cuts;
            (units, text)
        }
        DocKind::Text => (0, String::from_utf8_lossy(&bytes).into_owned()),
    };
    let mut doc = finish(kind, units, raw)?;
    doc.headings = headings;
    doc.sheet_cuts = sheet_cuts;
    Ok(doc)
}

fn finish(kind: DocKind, units: usize, raw: String) -> Result<DocText, ReadError> {
    let raw = raw.replace("\r\n", "\n").replace('\u{0}', "");
    if raw.chars().filter(|c| c.is_alphanumeric()).count() < 3 {
        return Err(ReadError::NoText);
    }
    let (text, truncated) = cap_chars(&raw, MAX_TEXT_CHARS);
    Ok(DocText { kind, units, text, truncated, headings: Vec::new(), sheet_cuts: Vec::new() })
}

fn cap_chars(s: &str, max: usize) -> (String, bool) {
    match s.char_indices().nth(max) {
        Some((i, _)) => (s[..i].to_string(), true),
        None => (s.to_string(), false),
    }
}

fn read_pdf(bytes: &[u8]) -> Result<(usize, String), ReadError> {
    // pdf-extract can panic on unusual fonts; a panic must not take NEXUS down.
    let result = std::panic::catch_unwind(|| pdf_extract::extract_text_from_mem_by_pages(bytes));
    match result {
        Err(_) => Err(ReadError::Damaged("pdf reader panicked".into())),
        Ok(Err(e)) => {
            let msg = e.to_string();
            let low = msg.to_lowercase();
            if low.contains("encrypt") || low.contains("password") {
                Err(ReadError::Locked)
            } else {
                Err(ReadError::Damaged(msg))
            }
        }
        Ok(Ok(pages)) => Ok((pages.len(), pages.join("\n\n"))),
    }
}

#[cfg(test)]
fn read_docx(bytes: &[u8]) -> Result<String, ReadError> {
    read_docx_with_headings(bytes).map(|(text, _)| text)
}

fn read_docx_with_headings(bytes: &[u8]) -> Result<(String, Vec<String>), ReadError> {
    // A password-protected .docx is an OLE compound file, not a zip.
    if bytes.starts_with(&[0xD0, 0xCF, 0x11, 0xE0]) {
        return Err(ReadError::Locked);
    }
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).map_err(|e| ReadError::Damaged(e.to_string()))?;
    let mut xml = Vec::new();
    zip.by_name("word/document.xml")
        .map_err(|e| ReadError::Damaged(e.to_string()))?
        .take(MAX_XML_BYTES)
        .read_to_end(&mut xml)
        .map_err(|e| ReadError::Damaged(e.to_string()))?;
    Ok(docx_xml_scan(&String::from_utf8_lossy(&xml)))
}

/// Rows of one sheet as text. Keeps the first `MAX_SHEET_ROWS` rows and, when
/// the sheet is longer, the last `SHEET_TAIL_ROWS` too (totals usually sit at
/// the bottom), with a marker for the rows in between.
pub(crate) fn sheet_rows_text<I: Iterator<Item = String>>(rows: I) -> (String, usize, usize) {
    let mut out = String::new();
    let mut tail: std::collections::VecDeque<String> = std::collections::VecDeque::with_capacity(SHEET_TAIL_ROWS);
    let mut total = 0usize;
    for row in rows {
        total += 1;
        if total <= MAX_SHEET_ROWS {
            out.push_str(&row);
            out.push('\n');
        } else {
            if tail.len() == SHEET_TAIL_ROWS {
                tail.pop_front();
            }
            tail.push_back(row);
        }
    }
    let skipped = total.saturating_sub(MAX_SHEET_ROWS + tail.len());
    if skipped > 0 {
        out.push_str(&format!("({skipped} rows not read)\n"));
    }
    let read = total.min(MAX_SHEET_ROWS) + tail.len();
    for row in tail {
        out.push_str(&row);
        out.push('\n');
    }
    (out, read, total)
}

fn read_sheets(path: &Path) -> Result<(usize, String, Vec<SheetCut>), ReadError> {
    use calamine::Reader;
    let mut book = calamine::open_workbook_auto(path).map_err(|e| {
        let msg = e.to_string();
        if msg.to_lowercase().contains("password") || msg.to_lowercase().contains("encrypt") {
            ReadError::Locked
        } else {
            ReadError::Damaged(msg)
        }
    })?;
    let names = book.sheet_names();
    let mut out = String::new();
    let mut cuts = Vec::new();
    for name in &names {
        let Ok(range) = book.worksheet_range(name) else { continue };
        out.push_str(&format!("Sheet: {name}\n"));
        let rows = range.rows().filter_map(|row| {
            let cells: Vec<String> = row.iter().map(|c| c.to_string().trim().to_string()).collect();
            if cells.iter().all(|c| c.is_empty()) {
                None
            } else {
                Some(cells.join("\t").trim_end().to_string())
            }
        });
        let (text, read, total) = sheet_rows_text(rows);
        out.push_str(&text);
        if read < total {
            cuts.push(SheetCut { sheet: name.clone(), read, total });
        }
        out.push('\n');
    }
    Ok((names.len(), out, cuts))
}

/// Text of a Word `document.xml`: runs (`w:t`), tabs, breaks, paragraph and
/// table structure. Hand-scanned so a schema surprise degrades, never fails.
#[cfg(test)]
pub(crate) fn docx_xml_to_text(xml: &str) -> String {
    docx_xml_scan(xml).0
}

/// Is this Word paragraph style a heading? Word's built-in style ids are
/// "Title", "Heading1" … "Heading9" (English ids, also used by most
/// non-English Word installs for the built-in styles).
fn is_heading_style(val: &str) -> bool {
    let v = val.to_ascii_lowercase();
    v == "title" || (v.starts_with("heading") && v[7..].chars().all(|c| c.is_ascii_digit()) && v.len() > 7)
}

fn attr_value<'a>(tag: &'a str, attr: &str) -> Option<&'a str> {
    let key = format!("{attr}=\"");
    let start = tag.find(&key)? + key.len();
    let end = tag[start..].find('"')?;
    Some(&tag[start..start + end])
}

/// Text of a Word `document.xml` plus the paragraphs styled as headings.
pub(crate) fn docx_xml_scan(xml: &str) -> (String, Vec<String>) {
    let mut out = String::new();
    let mut headings: Vec<String> = Vec::new();
    let mut in_text = false;
    let mut cell_depth = 0usize;
    let mut para_start = 0usize;
    let mut para_heading = false;
    let mut rest = xml;
    while let Some(lt) = rest.find('<') {
        if in_text {
            out.push_str(&unescape_xml(&rest[..lt]));
        }
        let Some(gt_rel) = rest[lt..].find('>') else { break };
        let tag = &rest[lt + 1..lt + gt_rel];
        rest = &rest[lt + gt_rel + 1..];
        let closing = tag.starts_with('/');
        let self_closing = tag.ends_with('/');
        let name = tag.trim_start_matches('/').split(|c: char| c.is_whitespace() || c == '/').next().unwrap_or("");
        match (name, closing) {
            ("w:t", false) => in_text = !self_closing,
            ("w:t", true) => in_text = false,
            ("w:tab", false) => out.push('\t'),
            ("w:br", false) | ("w:cr", false) => out.push('\n'),
            ("w:tc", false) => cell_depth += 1,
            ("w:tc", true) => {
                cell_depth = cell_depth.saturating_sub(1);
                trim_trailing_spaces(&mut out);
                out.push('\t');
            }
            ("w:tr", true) => {
                trim_trailing_spaces(&mut out);
                while out.ends_with('\t') {
                    out.pop();
                }
                out.push('\n');
            }
            ("w:p", false) => {
                para_start = out.len();
                para_heading = false;
            }
            ("w:pStyle", false) => {
                para_heading = cell_depth == 0 && attr_value(tag, "w:val").is_some_and(is_heading_style);
            }
            ("w:p", true) => {
                if para_heading && headings.len() < LIST_MAX {
                    let h = out.get(para_start..).unwrap_or("").trim().to_string();
                    push_unique(&mut headings, h);
                }
                para_heading = false;
                out.push(if cell_depth > 0 { ' ' } else { '\n' });
            }
            _ => {}
        }
    }
    (out, headings)
}

fn trim_trailing_spaces(s: &mut String) {
    while s.ends_with(' ') {
        s.pop();
    }
}

fn unescape_xml(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        let after = &rest[amp + 1..];
        let Some(semi) = after.find(';').filter(|&i| i <= 10) else {
            out.push('&');
            rest = after;
            continue;
        };
        let ent = &after[..semi];
        let ch = match ent {
            "lt" => Some('<'),
            "gt" => Some('>'),
            "amp" => Some('&'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ if ent.starts_with("#x") || ent.starts_with("#X") => u32::from_str_radix(&ent[2..], 16).ok().and_then(char::from_u32),
            _ if ent.starts_with('#') => ent[1..].parse::<u32>().ok().and_then(char::from_u32),
            _ => None,
        };
        match ch {
            Some(c) => out.push(c),
            None => {
                out.push('&');
                out.push_str(ent);
                out.push(';');
            }
        }
        rest = &after[semi + 1..];
    }
    out.push_str(rest);
    out
}

// ─── Digest (facts only) ────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Digest {
    pub words: usize,
    pub headings: Vec<String>,
    pub dates: Vec<String>,
    pub amounts: Vec<String>,
    pub requests: Vec<String>,
    pub opening: String,
}

const LIST_MAX: usize = 8;

pub(crate) fn digest(text: &str) -> Digest {
    let words = text.split_whitespace().count();
    let lines: Vec<&str> = text.lines().map(str::trim).filter(|l| !l.is_empty()).collect();

    let mut headings = Vec::new();
    for l in &lines {
        if headings.len() >= LIST_MAX {
            break;
        }
        if looks_like_heading(l) {
            push_unique(&mut headings, l.trim_end_matches(':').trim().to_string());
        }
    }

    let date_re = regex::Regex::new(
        r"(?i)\b(?:\d{4}-\d{2}-\d{2}|\d{1,2}[/.-]\d{1,2}[/.-]\d{2,4}|\d{1,2}(?:st|nd|rd|th)?\s+(?:jan|feb|mar|apr|may|jun|jul|aug|sep|sept|oct|nov|dec)[a-z]*\.?,?(?:\s+\d{4})?|(?:jan|feb|mar|apr|may|jun|jul|aug|sep|sept|oct|nov|dec)[a-z]*\.?\s+\d{1,2}(?:st|nd|rd|th)?(?:,?\s+\d{4})?)\b",
    )
    .expect("date regex");
    let amount_re = regex::Regex::new(
        r"(?i)(?:₹|\brs\.?|\binr|\$|\busd|€|\beur)\s?\d[\d,]*(?:\.\d+)?(?:\s?(?:lakh|lakhs|crore|crores|k|million))?|\b\d[\d,]*(?:\.\d+)?\s?(?:rupees|lakh|lakhs|crore|crores)\b",
    )
    .expect("amount regex");
    let mut dates = Vec::new();
    for m in date_re.find_iter(text) {
        if dates.len() >= LIST_MAX {
            break;
        }
        push_unique(&mut dates, m.as_str().trim().to_string());
    }
    let mut amounts = Vec::new();
    for m in amount_re.find_iter(text) {
        if amounts.len() >= LIST_MAX {
            break;
        }
        push_unique(&mut amounts, m.as_str().trim().to_string());
    }

    let ask_re = regex::Regex::new(
        r"(?i)\b(?:please|kindly|required|requested|must|need(?:s|ed)?\s+to|deadline|due\s+(?:on|by|date)|submit|asap|before\s+the)\b",
    )
    .expect("ask regex");
    let mut requests = Vec::new();
    for sentence in sentences(text) {
        if requests.len() >= 6 {
            break;
        }
        if ask_re.is_match(&sentence) {
            let (s, cut) = cap_chars(&sentence, 200);
            push_unique(&mut requests, if cut { format!("{s}…") } else { s });
        }
    }

    let opening_words: Vec<&str> = text.split_whitespace().take(60).collect();
    let mut opening = opening_words.join(" ");
    if words > 60 {
        opening.push('…');
    }

    Digest { words, headings, dates, amounts, requests, opening }
}

/// Digest of a read document: the text digest, with the document's own
/// styled headings first (they are certain; text guesses are not).
pub(crate) fn digest_doc(doc: &DocText) -> Digest {
    let mut d = digest(&doc.text);
    if !doc.headings.is_empty() {
        let mut merged = Vec::new();
        for h in doc.headings.iter().chain(d.headings.iter()) {
            if merged.len() >= LIST_MAX {
                break;
            }
            push_unique(&mut merged, h.clone());
        }
        d.headings = merged;
    }
    d
}

fn push_unique(v: &mut Vec<String>, s: String) {
    if !s.is_empty() && !v.iter().any(|x| x.eq_ignore_ascii_case(&s)) {
        v.push(s);
    }
}

fn looks_like_heading(l: &str) -> bool {
    let len = l.chars().count();
    if !(3..=80).contains(&len) || l.split_whitespace().count() > 10 || l.ends_with('.') || l.ends_with(',') {
        return false;
    }
    if l.contains('\t') {
        return false; // a table row
    }
    let letters: Vec<char> = l.chars().filter(|c| c.is_alphabetic()).collect();
    if letters.len() < 3 {
        return false;
    }
    let all_caps = letters.iter().all(|c| !c.is_lowercase());
    let numbered = regex::Regex::new(r"^\d{1,2}(?:\.\d{1,2})*\.?\s+\p{Lu}").expect("heading regex").is_match(l);
    all_caps || l.ends_with(':') || numbered
}

fn sentences(text: &str) -> Vec<String> {
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut out = Vec::new();
    let mut cur = String::new();
    for ch in flat.chars() {
        cur.push(ch);
        if matches!(ch, '.' | '!' | '?') && cur.trim().len() > 1 {
            out.push(cur.trim().to_string());
            cur.clear();
        }
    }
    if !cur.trim().is_empty() {
        out.push(cur.trim().to_string());
    }
    out
}

/// Escape document text before it goes into sidebar markdown, so a file
/// cannot inject links, images or formatting.
pub(crate) fn md_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '\\' | '`' | '*' | '_' | '[' | ']' | '(' | ')' | '#' | '<' | '>' | '!' | '|' | '~' | '{' | '}' => {
                out.push('\\');
                out.push(ch);
            }
            '\n' | '\r' | '\t' => out.push(' '),
            _ => out.push(ch),
        }
    }
    out
}

fn plural(n: usize, one: &str, many: &str) -> String {
    if n == 1 {
        format!("1 {one}")
    } else {
        format!("{n} {many}")
    }
}

/// How the file was chosen, shown at the top of the card.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Chosen {
    NamedFor(String),
    NewestRecent { contact: String, age_secs: u64 },
}

fn age_words(secs: u64) -> String {
    let mins = secs / 60;
    if mins < 1 {
        "just now".into()
    } else if mins == 1 {
        "1 minute ago".into()
    } else {
        format!("{mins} minutes ago")
    }
}

/// Sidebar markdown and the spoken line (without the address word).
pub(crate) fn report(file_name: &str, found_in: &str, doc: &DocText, d: &Digest, chosen: &Chosen) -> (String, String) {
    let safe_name = md_escape(file_name);
    let mut md = format!("## {safe_name}\n\n");
    let mut facts = vec![format!("**Type:** {}", doc.kind.label())];
    if let Some(unit) = doc.kind.unit() {
        facts.push(format!("**{}s:** {}", capitalise(unit), doc.units));
    }
    facts.push(format!("**Words:** about {}", d.words));
    md.push_str(&facts.join(" · "));
    md.push_str("\n\n");
    match chosen {
        Chosen::NamedFor(c) => md.push_str(&format!("Found in {} by the name *{}*.\n\n", md_escape(found_in), md_escape(c))),
        Chosen::NewestRecent { contact, age_secs } => md.push_str(&format!(
            "No file carries *{}*'s name, so this is the newest document in {} (saved {}). If it is the wrong file, save the right one and ask again.\n\n",
            md_escape(contact),
            md_escape(found_in),
            age_words(*age_secs)
        )),
    }
    md.push_str("Read on this laptop; nothing was sent online. This lists what the file says, it does not judge it.\n\n");
    if doc.truncated {
        md.push_str("The file is long; only the first part was read.\n\n");
    }
    for cut in &doc.sheet_cuts {
        md.push_str(&format!(
            "**Sheet {}:** {} rows. I read the first {MAX_SHEET_ROWS} and the last {}; the {} rows between were not read, so anything only in them is missing here.\n\n",
            md_escape(&cut.sheet),
            cut.total,
            cut.read.saturating_sub(MAX_SHEET_ROWS),
            cut.total.saturating_sub(cut.read)
        ));
    }
    let section = |md: &mut String, title: &str, items: &[String]| {
        if items.is_empty() {
            return;
        }
        md.push_str(&format!("### {title}\n"));
        for i in items {
            md.push_str(&format!("- {}\n", md_escape(i)));
        }
        md.push('\n');
    };
    section(&mut md, "Headings", &d.headings);
    section(&mut md, "Asks and deadlines", &d.requests);
    section(&mut md, "Dates mentioned", &d.dates);
    section(&mut md, "Amounts mentioned", &d.amounts);
    if !d.opening.is_empty() {
        md.push_str(&format!("### Opening\n> {}\n", md_escape(&d.opening)));
    }

    let spoken_name = spoken_file_name(file_name);
    let size = match doc.kind.unit() {
        Some(unit) => format!("a {}-{unit} {}", doc.units, doc.kind.label()),
        None => format!("a {}", doc.kind.label()),
    };
    let mut speech = match chosen {
        Chosen::NamedFor(_) => format!("{spoken_name} is {size} of about {} words.", d.words),
        Chosen::NewestRecent { contact, age_secs } => format!(
            "I didn't find a file with {contact}'s name, so I read the newest document in {found_in}, {spoken_name}, saved {}. It's {size} of about {} words.",
            age_words(*age_secs),
            d.words
        ),
    };
    match doc.sheet_cuts.as_slice() {
        [] => {}
        [cut] => speech.push_str(&format!(
            " The sheet has {} rows; I read the first {MAX_SHEET_ROWS} and the last {}, not the {} in between.",
            cut.total,
            cut.read.saturating_sub(MAX_SHEET_ROWS),
            cut.total.saturating_sub(cut.read)
        )),
        cuts => speech.push_str(&format!(" {} sheets were too long to read whole; the sidebar says which rows I skipped.", cuts.len())),
    }
    let mut counts = Vec::new();
    if !d.requests.is_empty() {
        counts.push(plural(d.requests.len(), "line that asks for something", "lines that ask for something"));
    }
    if !d.dates.is_empty() {
        counts.push(plural(d.dates.len(), "date", "dates"));
    }
    if !d.amounts.is_empty() {
        counts.push(plural(d.amounts.len(), "amount", "amounts"));
    }
    if !counts.is_empty() {
        speech.push_str(&format!(" It has {}.", join_and(&counts)));
    }
    speech.push_str(" The details are in your sidebar");
    (md, speech)
}

fn capitalise(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

fn join_and(items: &[String]) -> String {
    match items.len() {
        0 => String::new(),
        1 => items[0].clone(),
        _ => format!("{} and {}", items[..items.len() - 1].join(", "), items[items.len() - 1]),
    }
}

/// File stem made speakable: separators to spaces, capped.
pub(crate) fn spoken_file_name(file_name: &str) -> String {
    let stem = Path::new(file_name).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let words = stem.replace(['_', '-', '.'], " ").split_whitespace().collect::<Vec<_>>().join(" ");
    let (s, cut) = cap_chars(&words, 48);
    if cut { format!("{s}…") } else { s }
}

// ─── Which file did they send? ──────────────────────────────────────────

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Candidate {
    pub path: PathBuf,
    pub modified: SystemTime,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Pick {
    Named(PathBuf),
    Recent { path: PathBuf, age_secs: u64 },
    Nothing,
}

/// Kinship and respect words that are part of how a name is said, not of
/// how a file is named ("Raghav anna" sends "raghav_notes.pdf").
const NAME_SUFFIXES: &[&str] = &[
    "anna", "akka", "bhai", "bhaiya", "didi", "di", "sir", "madam", "mam", "maam", "ji", "garu", "uncle", "aunty", "auntie", "bro", "sis",
];

pub(crate) fn name_tokens(contact: &str) -> Vec<String> {
    let words: Vec<String> = contact
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.len() >= 3)
        .map(str::to_string)
        .collect();
    let core: Vec<String> = words.iter().filter(|w| !NAME_SUFFIXES.contains(&w.as_str())).cloned().collect();
    if core.is_empty() { words } else { core }
}

/// Choose the document: newest file named for the contact, else the newest
/// document saved in the last `RECENT_SECS`, else nothing (never older files).
pub(crate) fn pick_document(cands: &[Candidate], contact: &str, now: SystemTime) -> Pick {
    let tokens = name_tokens(contact);
    let mut sorted: Vec<&Candidate> = cands.iter().collect();
    sorted.sort_by(|a, b| b.modified.cmp(&a.modified));
    if !tokens.is_empty() {
        let named = sorted.iter().find(|c| {
            let stem = c.path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            let words = stem_words(&stem);
            tokens.iter().any(|t| words.iter().any(|w| w == t))
        });
        if let Some(c) = named {
            return Pick::Named(c.path.clone());
        }
    }
    if let Some(c) = sorted.first() {
        let age = now.duration_since(c.modified).unwrap_or(Duration::ZERO).as_secs();
        if age <= RECENT_SECS {
            return Pick::Recent { path: c.path.clone(), age_secs: age };
        }
    }
    Pick::Nothing
}

/// Words of a file name: split on separators, camelCase and letter/digit
/// changes ("RaghavProposal2" -> raghav, proposal, 2). Whole words only, so
/// "jay" never matches "sanjay".
fn stem_words(stem: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut cur = String::new();
    let mut prev: Option<char> = None;
    for ch in stem.chars() {
        if !ch.is_alphanumeric() {
            if !cur.is_empty() {
                words.push(std::mem::take(&mut cur).to_lowercase());
            }
            prev = None;
            continue;
        }
        if let Some(p) = prev {
            let camel = p.is_lowercase() && ch.is_uppercase();
            let digit_edge = p.is_ascii_digit() != ch.is_ascii_digit();
            if (camel || digit_edge) && !cur.is_empty() {
                words.push(std::mem::take(&mut cur).to_lowercase());
            }
        }
        cur.push(ch);
        prev = Some(ch);
    }
    if !cur.is_empty() {
        words.push(cur.to_lowercase());
    }
    words
}

/// Folder name for the card and the spoken line ("Downloads", "Desktop").
pub(crate) fn folder_label(path: &Path) -> String {
    path.parent()
        .and_then(|p| p.file_name())
        .map(|n| n.to_string_lossy().into_owned())
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| "your files".into())
}

/// Supported documents directly inside `dirs` (not recursive), skipping
/// partial downloads and Office lock files. Oversized files are kept, so the
/// reader can say "too large" instead of "I couldn't find it".
pub(crate) fn scan_folders(dirs: &[PathBuf]) -> Vec<Candidate> {
    let mut out = Vec::new();
    for dir in dirs {
        let Ok(entries) = std::fs::read_dir(dir) else { continue };
        for e in entries.flatten() {
            let path = e.path();
            let name = e.file_name().to_string_lossy().to_lowercase();
            if name.starts_with("~$") || name.ends_with(".crdownload") || name.ends_with(".part") || name.ends_with(".tmp") {
                continue;
            }
            if DocKind::from_path(&path).is_none() && !name.ends_with(".doc") {
                continue;
            }
            let Ok(meta) = e.metadata() else { continue };
            if !meta.is_file() {
                continue;
            }
            if let Ok(modified) = meta.modified() {
                out.push(Candidate { path, modified });
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(secs_ago: u64, now: SystemTime) -> SystemTime {
        now - Duration::from_secs(secs_ago)
    }

    #[test]
    fn kind_from_extension() {
        assert_eq!(DocKind::from_path(Path::new("a/B.PDF")), Some(DocKind::Pdf));
        assert_eq!(DocKind::from_path(Path::new("x.docx")), Some(DocKind::Word));
        assert_eq!(DocKind::from_path(Path::new("x.xlsx")), Some(DocKind::Spreadsheet));
        assert_eq!(DocKind::from_path(Path::new("x.ods")), Some(DocKind::Spreadsheet));
        assert_eq!(DocKind::from_path(Path::new("x.doc")), None);
        assert_eq!(DocKind::from_path(Path::new("noext")), None);
    }

    #[test]
    fn docx_text_keeps_paragraphs_tabs_tables_and_entities() {
        let xml = r#"<w:document><w:body>
            <w:p><w:r><w:t>Hello</w:t></w:r><w:r><w:t xml:space="preserve"> world &amp; co</w:t></w:r></w:p>
            <w:p><w:r><w:t>A</w:t><w:tab/><w:t>B</w:t><w:br/><w:t>C &#8377;5 &#x41;</w:t></w:r></w:p>
            <w:tbl><w:tr><w:tc><w:p><w:r><w:t>Item</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>Qty</w:t></w:r></w:p></w:tc></w:tr>
            <w:tr><w:tc><w:p><w:r><w:t>Pen</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>2</w:t></w:r></w:p></w:tc></w:tr></w:tbl>
            <w:p><w:r><w:t/><w:t>&lt;x&gt; &bogus; &</w:t></w:r></w:p>
        </w:body></w:document>"#;
        let t = docx_xml_to_text(xml);
        assert!(t.contains("Hello world & co\n"), "{t:?}");
        assert!(t.contains("A\tB\nC ₹5 A\n"), "{t:?}");
        assert!(t.contains("Item\tQty\n"), "{t:?}");
        assert!(t.contains("Pen\t2\n"), "{t:?}");
        assert!(t.contains("<x> &bogus; &"), "{t:?}");
        // Text outside w:t (attributes, other tags) never leaks.
        assert!(!t.contains("preserve"));
    }

    #[test]
    fn real_docx_round_trip_through_zip() {
        use std::io::Write;
        let mut buf = std::io::Cursor::new(Vec::new());
        {
            let mut w = zip::ZipWriter::new(&mut buf);
            let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
            w.start_file("word/document.xml", opts).unwrap();
            w.write_all(b"<w:document><w:body><w:p><w:r><w:t>Invoice due 15 Jan 2027</w:t></w:r></w:p></w:body></w:document>").unwrap();
            w.finish().unwrap();
        }
        let text = read_docx(buf.get_ref()).unwrap();
        assert_eq!(text, "Invoice due 15 Jan 2027\n");
        assert!(matches!(read_docx(b"not a zip"), Err(ReadError::Damaged(_))));
        assert_eq!(read_docx(&[0xD0, 0xCF, 0x11, 0xE0, 0, 0]), Err(ReadError::Locked));
    }

    #[test]
    fn real_pdf_text_and_pages() {
        // Smallest valid one-page PDF with a Helvetica text line.
        let pdf = minimal_pdf("Quarterly plan due 3 March 2027");
        let (pages, text) = read_pdf(&pdf).unwrap();
        assert_eq!(pages, 1);
        assert!(text.contains("Quarterly plan due 3 March 2027"), "{text:?}");
        assert!(read_pdf(b"%PDF-1.4 garbage").is_err());
    }

    fn minimal_pdf(line: &str) -> Vec<u8> {
        let content = format!("BT /F1 12 Tf 72 720 Td ({line}) Tj ET");
        let objs = [
            "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
            "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_string(),
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 4 0 R /Resources << /Font << /F1 5 0 R >> >> >>".to_string(),
            format!("<< /Length {} >>\nstream\n{}\nendstream", content.len(), content),
            "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_string(),
        ];
        let mut out = b"%PDF-1.4\n".to_vec();
        let mut offsets = Vec::new();
        for (i, o) in objs.iter().enumerate() {
            offsets.push(out.len());
            out.extend_from_slice(format!("{} 0 obj\n{}\nendobj\n", i + 1, o).as_bytes());
        }
        let xref = out.len();
        out.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", objs.len() + 1).as_bytes());
        for off in offsets {
            out.extend_from_slice(format!("{off:010} 00000 n \n").as_bytes());
        }
        out.extend_from_slice(format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n", objs.len() + 1).as_bytes());
        out
    }

    #[test]
    fn empty_text_is_no_text_and_long_text_is_capped() {
        assert_eq!(finish(DocKind::Text, 0, "  \n\t ".into()), Err(ReadError::NoText));
        let long = "a".repeat(MAX_TEXT_CHARS + 10);
        let d = finish(DocKind::Text, 0, long).unwrap();
        assert!(d.truncated);
        assert_eq!(d.text.chars().count(), MAX_TEXT_CHARS);
    }

    #[test]
    fn digest_finds_facts_without_inventing_any() {
        let text = "PROJECT PROPOSAL\n1. Scope\nWe will build the app.\nPlease send the signed copy by 15 Jan 2027. The fee is ₹45,000 or Rs. 2 lakh for both.\nPayment due on 2027-02-01.\nBudget:\nNothing else here.";
        let d = digest(text);
        assert_eq!(d.headings, vec!["PROJECT PROPOSAL", "1. Scope", "Budget"]);
        assert!(d.dates.contains(&"15 Jan 2027".to_string()), "{:?}", d.dates);
        assert!(d.dates.contains(&"2027-02-01".to_string()), "{:?}", d.dates);
        assert!(d.amounts.contains(&"₹45,000".to_string()), "{:?}", d.amounts);
        assert!(d.amounts.iter().any(|a| a.eq_ignore_ascii_case("rs. 2 lakh")), "{:?}", d.amounts);
        assert_eq!(d.requests.len(), 2, "{:?}", d.requests);
        assert!(d.requests[0].starts_with("Please send the signed copy"));

        let plain = digest("just some words with nothing special in them");
        assert!(plain.headings.is_empty() && plain.dates.is_empty() && plain.amounts.is_empty() && plain.requests.is_empty());
        assert_eq!(plain.words, 8);
    }

    #[test]
    fn report_never_rates_and_escapes_markdown() {
        let doc = DocText { kind: DocKind::Pdf, units: 4, text: String::new(), truncated: false, headings: vec![], sheet_cuts: vec![] };
        let d = Digest {
            words: 1200,
            headings: vec!["[click](http://evil) ![x](y)".into()],
            dates: vec!["3 March".into()],
            amounts: vec![],
            requests: vec!["Please reply.".into()],
            opening: "# Title".into(),
        };
        let (md, speech) = report("raghav_plan.pdf", "Downloads", &doc, &d, &Chosen::NamedFor("raghav anna".into()));
        assert!(md.contains("\\[click\\]\\(http://evil\\)"), "{md}");
        assert!(!md.contains("](http"), "{md}");
        assert!(md.contains("> \\# Title"));
        assert!(md.contains("**Pages:** 4"));
        let low = (md.clone() + &speech).to_lowercase();
        assert!(!low.contains("rate") && !low.contains("/10") && !low.contains("out of 10"));
        assert_eq!(
            speech,
            "raghav plan is a 4-page PDF of about 1200 words. It has 1 line that asks for something and 1 date. The details are in your sidebar"
        );
    }

    #[test]
    fn report_says_when_it_guessed_the_file() {
        let doc = DocText { kind: DocKind::Word, units: 0, text: String::new(), truncated: true, headings: vec![], sheet_cuts: vec![] };
        let d = digest("hello there");
        let (md, speech) = report("Proposal_v3.docx", "Downloads", &doc, &d, &Chosen::NewestRecent { contact: "raghav anna".into(), age_secs: 180 });
        assert!(md.contains("No file carries *raghav anna*'s name"));
        assert!(md.contains("only the first part was read"));
        assert!(speech.starts_with("I didn't find a file with raghav anna's name, so I read the newest document in Downloads, Proposal v3, saved 3 minutes ago."), "{speech}");
    }

    #[test]
    fn honorifics_are_dropped_from_name_matching() {
        assert_eq!(name_tokens("Raghav anna"), vec!["raghav"]);
        assert_eq!(name_tokens("anna"), vec!["anna"]);
        assert_eq!(name_tokens("Alex"), vec!["alex"]);
        assert!(name_tokens("a b").is_empty());
    }

    #[test]
    fn pick_prefers_named_then_recent_never_old() {
        let now = SystemTime::now();
        let c = |name: &str, ago: u64| Candidate { path: PathBuf::from(name), modified: at(ago, now) };
        let files = vec![c("Proposal_v3.pdf", 60), c("raghav_notes_old.docx", 9_000), c("Raghav-plan.pdf", 4_000)];
        assert_eq!(pick_document(&files, "raghav anna", now), Pick::Named(PathBuf::from("Raghav-plan.pdf")));
        assert_eq!(pick_document(&files, "alex", now), Pick::Recent { path: PathBuf::from("Proposal_v3.pdf"), age_secs: 60 });
        let old = vec![c("Report.pdf", RECENT_SECS + 1)];
        assert_eq!(pick_document(&old, "alex", now), Pick::Nothing);
        assert_eq!(pick_document(&[], "alex", now), Pick::Nothing);
        // Whole words only: no match inside a longer name.
        let f = vec![c("alexandria_history.pdf", 99_999), c("sanjay.pdf", 99_999)];
        assert_eq!(pick_document(&f, "alex", now), Pick::Nothing);
        assert_eq!(pick_document(&f, "jay", now), Pick::Nothing);
        // camelCase and digits still split.
        let g = vec![c("RaghavProposal2.pdf", 99_999)];
        assert_eq!(pick_document(&g, "raghav", now), Pick::Named(PathBuf::from("RaghavProposal2.pdf")));
        assert_eq!(stem_words("RaghavProposal2-final v3"), vec!["raghav", "proposal", "2", "final", "v", "3"]);
    }

    #[test]
    fn scan_skips_partials_locks_and_other_types() {
        let dir = std::env::temp_dir().join(format!("nexus_docscan_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for n in ["a.pdf", "b.docx", "c.doc", "~$b.docx", "d.pdf.crdownload", "e.png", "f.xlsx"] {
            std::fs::write(dir.join(n), b"x").unwrap();
        }
        let mut names: Vec<String> =
            scan_folders(&[dir.clone()]).into_iter().map(|c| c.path.file_name().unwrap().to_string_lossy().into_owned()).collect();
        names.sort();
        assert_eq!(names, vec!["a.pdf", "b.docx", "c.doc", "f.xlsx"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Live check on real files (e.g. made by Word/Excel):
    /// `NEXUS_DOC_DIR=<folder> cargo test --lib doc_reader::tests::read_real_folder -- --ignored --nocapture`.
    /// Prints counts and the spoken line only, never document text.
    #[test]
    #[ignore]
    fn read_real_folder() {
        let dir = PathBuf::from(std::env::var("NEXUS_DOC_DIR").expect("set NEXUS_DOC_DIR"));
        let cands = scan_folders(&[dir]);
        assert!(!cands.is_empty(), "no documents in NEXUS_DOC_DIR");
        for c in cands {
            let name = c.path.file_name().unwrap().to_string_lossy().into_owned();
            let started = std::time::Instant::now();
            match read_document(&c.path) {
                Ok(doc) => {
                    let d = digest_doc(&doc);
                    let (_, speech) = report(&name, "test folder", &doc, &d, &Chosen::NamedFor("test".into()));
                    println!(
                        "{name}: {:?} units={} words={} headings={} asks={} dates={} amounts={} in {} ms\n  says: {speech}",
                        doc.kind,
                        doc.units,
                        d.words,
                        d.headings.len(),
                        d.requests.len(),
                        d.dates.len(),
                        d.amounts.len(),
                        started.elapsed().as_millis()
                    );
                }
                Err(e) => println!("{name}: ERROR {}", e.detail()),
            }
        }
    }

    #[test]
    fn long_sheet_keeps_top_and_bottom_and_says_what_it_skipped() {
        let rows = (1..=3001).map(|i| if i == 3001 { "Total\t4504500".to_string() } else { format!("Row {i}\t{i}") });
        let (text, read, total) = sheet_rows_text(rows);
        assert_eq!(total, 3001);
        assert_eq!(read, MAX_SHEET_ROWS + SHEET_TAIL_ROWS);
        assert!(text.contains("Row 2000\t2000\n"), "top kept");
        assert!(!text.contains("Row 2001\t"), "middle skipped");
        assert!(text.contains("(996 rows not read)\n"), "{}", &text[text.len() - 200..]);
        assert!(text.ends_with("Total\t4504500\n"), "the totals row at the bottom is read");
        // Short sheets are read whole, with no marker.
        let (short, read, total) = sheet_rows_text((1..=10).map(|i| format!("r{i}")));
        assert_eq!((read, total), (10, 10));
        assert!(!short.contains("not read"));
        // Just over the cap: tail overlaps nothing, nothing skipped.
        let (_, read, total) = sheet_rows_text((1..=MAX_SHEET_ROWS + 3).map(|i| format!("r{i}")));
        assert_eq!((read, total), (MAX_SHEET_ROWS + 3, MAX_SHEET_ROWS + 3));
    }

    #[test]
    fn sheet_cut_is_said_out_loud_and_on_the_card() {
        let doc = DocText {
            kind: DocKind::Spreadsheet,
            units: 1,
            text: String::new(),
            truncated: false,
            headings: vec![],
            sheet_cuts: vec![SheetCut { sheet: "Ledger".into(), read: 2005, total: 3001 }],
        };
        let d = digest("x y z");
        let (md, speech) = report("Big-ledger.xlsx", "Desktop", &doc, &d, &Chosen::NamedFor("raghav".into()));
        assert!(md.contains("**Sheet Ledger:** 3001 rows. I read the first 2000 and the last 5; the 996 rows between were not read"), "{md}");
        assert!(md.contains("Found in Desktop"), "{md}");
        assert!(speech.contains("The sheet has 3001 rows; I read the first 2000 and the last 5, not the 996 in between."), "{speech}");
    }

    #[test]
    fn word_heading_styles_become_headings() {
        let xml = r#"<w:document><w:body>
            <w:p><w:pPr><w:pStyle w:val="Title"/></w:pPr><w:r><w:t>Tax Invoice</w:t></w:r></w:p>
            <w:p><w:r><w:t>Invoice No: INV-1. Date 1 Jan 2027.</w:t></w:r></w:p>
            <w:p><w:pPr><w:pStyle w:val="Heading2"/></w:pPr><w:r><w:t>Payment </w:t></w:r><w:r><w:t>terms</w:t></w:r></w:p>
            <w:p><w:pPr><w:pStyle w:val="HeadingNotes"/></w:pPr><w:r><w:t>Not a heading</w:t></w:r></w:p>
            <w:tbl><w:tr><w:tc><w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:r><w:t>In a cell</w:t></w:r></w:p></w:tc></w:tr></w:tbl>
        </w:body></w:document>"#;
        let (text, headings) = docx_xml_scan(xml);
        assert_eq!(headings, vec!["Tax Invoice", "Payment terms"]);
        assert!(text.starts_with("Tax Invoice\n"), "{text:?}");
        let doc = DocText { kind: DocKind::Word, units: 0, text, truncated: false, headings, sheet_cuts: vec![] };
        let d = digest_doc(&doc);
        assert_eq!(d.headings[0], "Tax Invoice");
        assert_eq!(d.headings[1], "Payment terms");
        assert!(is_heading_style("heading9") && !is_heading_style("Heading") && !is_heading_style("Normal"));
    }

    #[test]
    fn oversized_files_are_found_then_refused_as_too_large() {
        let dir = std::env::temp_dir().join(format!("nexus_docbig_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("Huge.pdf");
        std::fs::File::create(&p).unwrap().set_len(MAX_FILE_BYTES + 1).unwrap();
        let cands = scan_folders(&[dir.clone()]);
        assert_eq!(cands.len(), 1, "a big file must still be found");
        let e = read_document(&p).unwrap_err();
        assert!(matches!(e, ReadError::TooLarge(_)));
        assert!(e.spoken("Huge").contains("more than I read at once"));
        assert_eq!(folder_label(&p), dir.file_name().unwrap().to_string_lossy());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn old_doc_and_missing_files_explain_themselves() {
        let dir = std::env::temp_dir().join(format!("nexus_docread_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("old.doc");
        std::fs::write(&p, b"x").unwrap();
        let e = read_document(&p).unwrap_err();
        assert_eq!(e, ReadError::Unsupported("doc".into()));
        assert!(e.spoken("old").contains(".docx"));
        assert!(matches!(read_document(&dir.join("missing.pdf")), Err(ReadError::Io(_))));
        let t = dir.join("notes.txt");
        std::fs::write(&t, "Meeting on 5 Feb 2027").unwrap();
        let d = read_document(&t).unwrap();
        assert_eq!(d.kind, DocKind::Text);
        assert!(d.text.contains("5 Feb"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
