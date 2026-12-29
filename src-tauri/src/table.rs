//! The person's table: a CSV (any of the separators Excel writes) or a workbook sheet, read into rows of text.
//!
//! The rules of which columns make the address, how a row becomes a query and what verdict a person reads are here. The
//! page of gridpin.dev compiles this very file for the browser (integrations/browser-app/engine); the verdict of a single
//! answer is also in ui/table.js, and the tests hold the two equal.

use std::path::{Path, PathBuf};

use anyhow::{anyhow, bail, Context, Result};
use calamine::{open_workbook_auto, open_workbook_auto_from_rs, Data, Reader, Sheets};
use gridpin::query::{hit_is_weak, Hit};
use serde::{Deserialize, Serialize};

/// What the program keeps of an opened table.
#[derive(Clone, Debug)]
pub struct Table {
    pub path: PathBuf,
    pub kind: Kind,
    pub header: Vec<String>,
    pub rows: Vec<Vec<String>>,
    pub layout: Layout,
    /// The file has a separator in its lines, so it could be read either as columns or as one address per line.
    pub can_split: bool,
}

/// How the lines of a file are read.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Layout {
    /// The first line holds the names of the columns.
    pub header: bool,
    /// Each line is one address: its commas do not cut it into columns.
    pub list: bool,
}

/// What every file was before the choice existed, and what every answer file is.
impl Default for Layout {
    fn default() -> Self {
        Layout {
            header: true,
            list: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Csv {
        delimiter: u8,
    },
    /// `cells`: what each column of the sheet holds, so that the answer file keeps its numbers and dates.
    Book {
        sheet: String,
        sheets: Vec<String>,
        cells: Vec<Cells>,
    },
}

/// What every filled cell of a workbook's column is; a column of several kinds is text.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Cells {
    Text,
    Number,
    Date,
}

impl Cells {
    fn of(c: &Data) -> Option<Cells> {
        match c {
            Data::Empty => None,
            Data::Float(_) | Data::Int(_) => Some(Cells::Number),
            Data::DateTime(d) if d.is_datetime() => Some(Cells::Date),
            _ => Some(Cells::Text),
        }
    }
}

/// What the screen shows of a table before any geocoding.
#[derive(Serialize)]
pub struct Summary {
    pub name: String,
    pub path: String,
    pub kind: &'static str,
    pub sheet: Option<String>,
    pub sheets: Vec<String>,
    pub header: Vec<String>,
    pub first: Vec<Vec<String>>,
    pub rows: usize,
    pub layout: Layout,
    pub can_split: bool,
}

const BOOKS: [&str; 5] = ["xlsx", "xlsm", "xlsb", "xls", "ods"];

pub fn is_book(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| BOOKS.contains(&e.to_ascii_lowercase().as_str()))
}

/// Open a table whose first line holds the names of its columns: the answer files are always such.
pub fn open(path: &Path, sheet: Option<&str>) -> Result<Table> {
    open_as(path, sheet, Some(Layout::default()))
}

/// Open a table the way the person said, or, with no `layout`, the way its first lines look. The first sheet of a
/// workbook unless `sheet` names another.
pub fn open_as(path: &Path, sheet: Option<&str>, layout: Option<Layout>) -> Result<Table> {
    let meta =
        std::fs::metadata(path).with_context(|| format!("cannot open {}", path.display()))?;
    if meta.len() == 0 {
        bail!("The file is empty.");
    }
    if is_book(path) {
        read_book(open_workbook_auto(path), path, sheet, layout)
    } else {
        let bytes =
            std::fs::read(path).with_context(|| format!("cannot read {}", path.display()))?;
        read_csv(&bytes, path, layout)
    }
}

/// The same for a file whose bytes are here already: the page in a browser has no disk to read from.
pub fn read(
    name: &str,
    bytes: &[u8],
    sheet: Option<&str>,
    layout: Option<Layout>,
) -> Result<Table> {
    let path = Path::new(name);
    if bytes.is_empty() {
        bail!("The file is empty.");
    }
    if is_book(path) {
        read_book(
            open_workbook_auto_from_rs(std::io::Cursor::new(bytes)),
            path,
            sheet,
            layout,
        )
    } else {
        read_csv(bytes, path, layout)
    }
}

fn read_book<R: std::io::Read + std::io::Seek>(
    book: Result<Sheets<R>, calamine::Error>,
    path: &Path,
    sheet: Option<&str>,
    layout: Option<Layout>,
) -> Result<Table> {
    let mut book = book.map_err(|e| {
        let text = e.to_string();
        if text.to_lowercase().contains("password") || text.to_lowercase().contains("encrypt") {
            anyhow!("This file is protected by a password. Open it in Excel, save a copy without the password and choose the copy.")
        } else {
            anyhow!("This workbook cannot be read ({text}).")
        }
    })?;
    let sheets = book.sheet_names().to_vec();
    let name = match sheet {
        Some(s) if sheets.iter().any(|n| n == s) => s.to_string(),
        _ => sheets
            .first()
            .cloned()
            .ok_or_else(|| anyhow!("The workbook has no sheets."))?,
    };
    let range = book
        .worksheet_range(&name)
        .map_err(|e| anyhow!("The sheet “{name}” cannot be read ({e})."))?;
    let lines: Vec<Vec<String>> = range
        .rows()
        .map(|r| r.iter().map(cell_text).collect())
        .collect();
    // a sheet has its cells already: only its first row is a question
    let layout = Layout {
        header: layout.map_or_else(
            || first_is_header(&lines, lines.iter().all(|r| r.len() < 2)),
            |l| l.header,
        ),
        list: false,
    };
    let below = usize::from(layout.header);
    let cells = (0..range.width())
        .map(|c| {
            let mut kinds = range.rows().skip(below).filter_map(|r| Cells::of(&r[c]));
            let first = kinds.next().unwrap_or(Cells::Text);
            if kinds.all(|k| k == first) {
                first
            } else {
                Cells::Text
            }
        })
        .collect();
    let (header, rows) = shape(lines, layout);
    Ok(Table {
        path: path.to_path_buf(),
        kind: Kind::Book {
            sheet: name,
            sheets,
            cells,
        },
        header,
        rows,
        layout,
        can_split: false,
    })
}

/// The text of a cell as Excel shows it: whole numbers without ".0" (postal codes, house numbers), a date as a date and
/// not as the number of days it is kept as.
pub fn cell_text(c: &Data) -> String {
    match c {
        Data::Empty => String::new(),
        Data::String(s) => s.clone(),
        Data::Float(f) if f.fract() == 0.0 && f.abs() < 1e15 => format!("{}", *f as i64),
        Data::Float(f) => f.to_string(),
        Data::Int(i) => i.to_string(),
        Data::Bool(b) => b.to_string(),
        Data::DateTime(d) if d.is_datetime() => {
            let (y, mo, da, h, mi, s, _) = d.to_ymd_hms_milli();
            match (d.as_f64() < 1.0, d.as_f64().fract() == 0.0) {
                (true, _) => format!("{h:02}:{mi:02}:{s:02}"),
                (_, true) => format!("{y:04}-{mo:02}-{da:02}"),
                _ => format!("{y:04}-{mo:02}-{da:02} {h:02}:{mi:02}:{s:02}"),
            }
        }
        other => other.to_string(),
    }
}

/// The separator of a CSV: the one of comma, semicolon and tab that occurs most in the first line.
pub fn sniff(first_line: &str) -> u8 {
    [b',', b';', b'\t']
        .into_iter()
        .max_by_key(|d| first_line.bytes().filter(|b| b == d).count())
        .unwrap_or(b',')
}

fn read_csv(bytes: &[u8], path: &Path, layout: Option<Layout>) -> Result<Table> {
    let text = std::str::from_utf8(bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes)).map_err(|_| {
        anyhow!("This CSV is not in UTF-8, the way older Excel saves it. Save it as an Excel workbook (.xlsx) and choose that file instead.")
    })?;
    let t = read_text(text, layout)?;
    Ok(Table {
        path: path.to_path_buf(),
        kind: Kind::Csv {
            delimiter: t.delimiter,
        },
        header: t.header,
        rows: t.rows,
        layout: t.layout,
        can_split: t.can_split,
    })
}

struct Text {
    delimiter: u8,
    header: Vec<String>,
    rows: Vec<Vec<String>>,
    layout: Layout,
    can_split: bool,
}

fn read_text(text: &str, layout: Option<Layout>) -> Result<Text> {
    let delimiter = sniff(text.lines().find(|l| !l.trim().is_empty()).unwrap_or(""));
    let mut lines: Vec<Vec<String>> = Vec::new();
    for r in csv::ReaderBuilder::new()
        .delimiter(delimiter)
        .has_headers(false)
        .flexible(true)
        .from_reader(text.as_bytes())
        .records()
    {
        let r = r.context("cannot read a line of the file")?;
        lines.push(r.iter().map(str::to_string).collect());
    }
    if lines.is_empty() {
        bail!("The file is empty.");
    }
    let can_split = lines.iter().any(|r| r.len() > 1);
    let layout = layout.unwrap_or_else(|| {
        let list = can_split && is_list(text, delimiter, &lines);
        let header = first_is_header(&lines, list || !can_split);
        Layout {
            header,
            list: list && !header,
        }
    });
    if layout.list {
        lines = text.lines().map(|l| vec![unquoted(l.trim())]).collect();
    }
    let (header, rows) = shape(lines, layout);
    Ok(Text {
        // one column has no separator of its own: its answer file is an ordinary CSV, not one of tabs
        delimiter: if header.len() == 1 { b',' } else { delimiter },
        header,
        rows,
        layout,
        can_split,
    })
}

/// A line that is wholly one quoted cell, without its quotes.
fn unquoted(line: &str) -> String {
    match line.strip_prefix('"').and_then(|l| l.strip_suffix('"')) {
        Some(inner) if !inner.replace("\"\"", "").contains('"') => inner.replace("\"\"", "\""),
        _ => line.to_string(),
    }
}

/// The lines as a header and rows; empty lines are left out. A file without names gets its own: "address" when
/// there is one column, "Column 1", "Column 2"… otherwise.
fn shape(lines: Vec<Vec<String>>, layout: Layout) -> (Vec<String>, Vec<Vec<String>>) {
    let full = |r: &Vec<String>| r.iter().any(|c| !c.trim().is_empty());
    let mut lines = lines.into_iter();
    if layout.header {
        let header = lines.next().unwrap_or_default();
        return (header, lines.filter(full).collect());
    }
    let rows: Vec<Vec<String>> = lines.filter(full).collect();
    let width = rows.iter().map(Vec::len).max().unwrap_or(0);
    let header = match width {
        1 => vec!["address".to_string()],
        w => (1..=w).map(|i| format!("Column {i}")).collect(),
    };
    (header, rows)
}

/// How many lines are looked at to tell how a file is written.
const LOOK: usize = 200;

/// A word of the cell is a number, like a house number or a postcode; years are left out ("Sales 2025" is a name).
fn has_number(cell: &str) -> bool {
    cell.split(|c: char| !c.is_alphanumeric()).any(|w| {
        w.starts_with(|c: char| c.is_ascii_digit())
            && !w
                .parse::<u32>()
                .is_ok_and(|n| w.len() == 4 && (1900..2100).contains(&n))
    })
}

/// Whether the first line holds the names of the columns. It does not when it is written as the lines below it: a
/// street with a number above streets with numbers, a value that comes again below. Known names outweigh that. With
/// no sign either way the answer is `listed`: an address taken for a name is lost, a name taken for an address is one
/// row without an answer, so one column of unknown words is all rows.
fn first_is_header(lines: &[Vec<String>], listed: bool) -> bool {
    let Some(first) = lines
        .iter()
        .position(|r| r.iter().any(|c| !c.trim().is_empty()))
    else {
        return true;
    };
    let rest = &lines[first + 1..lines.len().min(first + 1 + LOOK)];
    let first = &lines[first];
    let known = |c: &str| {
        crate::points::is_point_name(c)
            || !guess_columns(&[c.to_string()]).is_empty()
            || COUNTRY_HEADERS.contains(&norm(c).as_str())
    };
    let letters = |c: &str| c.chars().any(char::is_alphabetic);
    let mut names = 0;
    let mut data = 0;
    let mut again = false;
    for (i, c) in first
        .iter()
        .enumerate()
        .filter(|(_, c)| !c.trim().is_empty())
    {
        if known(c) {
            names += 1;
            continue;
        }
        let below: Vec<&str> = rest
            .iter()
            .filter_map(|r| r.get(i))
            .map(|c| c.trim())
            .filter(|c| !c.is_empty())
            .collect();
        let same = below
            .iter()
            .filter(|b| has_number(b) && letters(b) == letters(c))
            .count();
        // an only line has nothing to be compared with: its number speaks for itself
        if has_number(c) && (same * 2 >= below.len()) {
            data += 1;
        }
        again |= below.contains(&c.trim());
    }
    if data > 0 {
        return names >= 2 && names >= data;
    }
    names > 0 || !(again || listed)
}

/// Whether the commas of the lines belong to the addresses: a program writes a comma with no space after it and as
/// many in every line, a person writes "Main Street 5, Boston".
fn is_list(text: &str, delimiter: u8, lines: &[Vec<String>]) -> bool {
    if delimiter != b','
        || text
            .lines()
            .take(LOOK)
            .any(|l| l.trim_start().starts_with('"') || l.contains(",\""))
    {
        return false;
    }
    let look: Vec<&str> = text
        .lines()
        .filter(|l| !l.trim().is_empty())
        .take(LOOK)
        .collect();
    let commas: usize = look.iter().map(|l| l.matches(',').count()).sum();
    let spaced: usize = look.iter().map(|l| l.matches(", ").count()).sum();
    let width = lines.first().map_or(0, Vec::len);
    spaced * 5 >= commas * 4
        || lines
            .iter()
            .take(LOOK)
            .any(|r| r.len() != width && r.iter().any(|c| !c.trim().is_empty()))
}

/// A list pasted into the window, or cells copied from a workbook, written as a CSV the window then opens: the way
/// it was read goes with it, so the file is not guessed at a second time.
pub fn save_pasted(path: &Path, text: &str) -> Result<Layout> {
    let (bytes, layout) = pasted(text)?;
    std::fs::write(path, bytes).with_context(|| format!("cannot write {}", path.display()))?;
    Ok(layout)
}

/// The CSV of a pasted list and how it is to be read.
pub fn pasted(text: &str) -> Result<(Vec<u8>, Layout)> {
    let t = read_text(text, None)?;
    if t.rows.is_empty() {
        bail!("There are no addresses in the pasted text.");
    }
    let mut w = csv::WriterBuilder::new()
        .flexible(true)
        .from_writer(Vec::new());
    if t.layout.header {
        w.write_record(&t.header)?;
    }
    for r in &t.rows {
        w.write_record(r)?;
    }
    let bytes = w.into_inner().map_err(|e| anyhow!("{e}"))?;
    Ok((
        bytes,
        Layout {
            header: t.layout.header,
            list: false,
        },
    ))
}

/// A cell that is a number as a program writes it.
pub fn number(s: &str) -> Option<f64> {
    let s = s.trim();
    if s.is_empty() || s.len() > 32 {
        return None;
    }
    s.parse::<f64>().ok().filter(|x| x.is_finite())
}

impl Table {
    pub fn summary(&self) -> Summary {
        let (kind, sheet, sheets) = match &self.kind {
            Kind::Csv { .. } => ("csv", None, Vec::new()),
            Kind::Book { sheet, sheets, .. } => ("book", Some(sheet.clone()), sheets.clone()),
        };
        Summary {
            name: self
                .path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
            path: self.path.display().to_string(),
            kind,
            sheet,
            sheets,
            header: self.header.clone(),
            first: self.rows.iter().take(20).cloned().collect(),
            rows: self.rows.len(),
            layout: self.layout,
            can_split: self.can_split,
        }
    }
}

/// The query of one row: the chosen cells joined by ", ", empty cells left out.
pub fn query_of(row: &[String], columns: &[usize]) -> String {
    columns
        .iter()
        .map(|&c| row.get(c).map(|s| s.trim()).unwrap_or(""))
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(", ")
}

// ---- which columns make the address ----

const WHOLE: [&str; 16] = [
    "address",
    "query",
    "q",
    "full address",
    "full_address",
    "adresse",
    "adres",
    "adresa",
    "dirección",
    "direccion",
    "endereço",
    "endereco",
    "indirizzo",
    "anschrift",
    "location",
    "адрес",
];
const WHOLE_WORDS: [&str; 11] = [
    "address",
    "adresse",
    "adres",
    "adresa",
    "dirección",
    "direccion",
    "endereço",
    "endereco",
    "indirizzo",
    "anschrift",
    "адрес",
];
const NOT: [&str; 8] = ["email", "e", "mail", "ip", "web", "url", "mac", "почта"];
const PARTS: [&[&str]; 5] = [
    &[
        "street",
        "улица",
        "straße",
        "strasse",
        "calle",
        "rue",
        "via",
        "rua",
        "ulica",
        "ulice",
        "address 1",
        "address1",
        "address line 1",
    ],
    &[
        "number",
        "house number",
        "housenumber",
        "no",
        "nr",
        "número",
        "numero",
        "hausnummer",
        "numer",
        "číslo",
    ],
    &[
        "postcode",
        "postal code",
        "zip",
        "zip code",
        "zipcode",
        "plz",
        "cp",
        "cep",
        "code postal",
        "cap",
        "psč",
        "kod pocztowy",
    ],
    &[
        "city",
        "town",
        "город",
        "locality",
        "ville",
        "stadt",
        "ort",
        "ciudad",
        "cidade",
        "città",
        "citta",
        "miasto",
        "obec",
        "municipality",
        "suburb",
    ],
    &[
        "state",
        "region",
        "province",
        "provincia",
        "estado",
        "bundesland",
        "województwo",
        "kraj",
    ],
];

pub fn norm(h: &str) -> String {
    let lower = h.trim().to_lowercase();
    let spaced: String = lower
        .chars()
        .map(|c| if matches!(c, '_' | '-' | '.') { ' ' } else { c })
        .collect();
    spaced.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn guess_columns(header: &[String]) -> Vec<usize> {
    let names: Vec<String> = header.iter().map(|h| norm(h)).collect();
    let whole: Vec<String> = WHOLE.iter().map(|w| norm(w)).collect();
    if let Some(i) = names.iter().position(|n| whole.contains(n)) {
        return vec![i];
    }
    let words = |n: &str| {
        n.split(|c: char| !c.is_alphabetic())
            .map(str::to_string)
            .collect::<Vec<_>>()
    };
    if let Some(i) = names.iter().position(|n| {
        let w = words(n);
        WHOLE_WORDS.iter().any(|x| w.iter().any(|y| y == x))
            && !NOT.iter().any(|x| w.iter().any(|y| y == x))
    }) {
        return vec![i];
    }
    let mut picked = Vec::new();
    for part in PARTS {
        let part: Vec<String> = part.iter().map(|w| norm(w)).collect();
        if let Some(i) = names
            .iter()
            .enumerate()
            .position(|(j, n)| !picked.contains(&j) && part.contains(n))
        {
            picked.push(i);
        }
    }
    picked
}

// ---- the country of the rows, from a column that names it ----

const COUNTRY_HEADERS: [&str; 12] = [
    "country",
    "country code",
    "land",
    "pays",
    "país",
    "pais",
    "paese",
    "kraj",
    "země",
    "zeme",
    "država",
    "drzava",
];

/// The country most rows name, if a column names countries: (code, rows that name it, rows that name any).
pub fn country_of_rows(t: &Table) -> Option<(String, usize, usize)> {
    let at = t
        .header
        .iter()
        .position(|h| COUNTRY_HEADERS.contains(&norm(h).as_str()))?;
    let mut counts: std::collections::BTreeMap<String, usize> = Default::default();
    let mut named = 0;
    for r in &t.rows {
        let cell = r.get(at).map(|s| s.trim()).unwrap_or("");
        if cell.is_empty() {
            continue;
        }
        let code = if cell.len() == 2 {
            Some(cell.to_ascii_lowercase())
        } else {
            gridpin::country_names::code_of(cell)
        };
        if let Some(code) = code {
            named += 1;
            *counts.entry(code.to_ascii_lowercase()).or_default() += 1;
        }
    }
    let (code, n) = counts.into_iter().max_by_key(|(_, n)| *n)?;
    Some((code, n, named))
}

// ---- the verdict a person reads: `verdict` and `checkReason` of table.js ----

const EXACT: [&str; 3] = ["house", "approximate", "interp"];

pub fn verdict(hit: Option<&Hit>) -> &'static str {
    let Some(h) = hit else { return "none" };
    if hit_is_weak(h) || h.flags.contains(&"ambiguous_far") {
        return "check";
    }
    if EXACT.contains(&h.precision) {
        "found"
    } else {
        "check"
    }
}

pub fn check_reason(hit: Option<&Hit>) -> &'static str {
    if verdict(hit) != "check" {
        return "";
    }
    let h = hit.expect("a check has a hit");
    if hit_is_weak(h) {
        return "a weak answer: the engine does not stand behind it";
    }
    if h.flags.contains(&"ambiguous_far") {
        return "streets of this name lie far apart: add the town";
    }
    match h.precision {
        "near" => "the number asked is not in the file: this is the nearest house of the street",
        "intersection" => "a crossing of two streets, not a house",
        "street" => "only the street was found, not the house",
        "city" => "only the town was found",
        _ => "not an exact house",
    }
}

/// The 14 answer cells of a row: those of `gridpin batch` (`hit_cells`), then the verdict and why to check.
pub fn answer_cells(hit: Option<&Hit>) -> Vec<String> {
    let mut cells: Vec<String> = match hit {
        Some(h) => gridpin::tabular::hit_cells(h).to_vec(),
        None => gridpin::tabular::GP_COLUMNS
            .iter()
            .map(|c| {
                if *c == "gp_match_status" {
                    "U".to_string()
                } else {
                    String::new()
                }
            })
            .collect(),
    };
    cells.push(verdict(hit).to_string());
    cells.push(check_reason(hit).to_string());
    cells
}

pub fn added_columns() -> Vec<String> {
    let mut v: Vec<String> = gridpin::tabular::GP_COLUMNS
        .iter()
        .map(|c| c.to_string())
        .collect();
    v.push("gp_verdict".into());
    v.push("gp_reason".into());
    v
}

/// `<name>_geocoded.<ext>` next to the input, never over an existing file: `<name>_geocoded (2).<ext>` and so on.
/// A `.txt` without tabs gives a `.csv`: a text editor would open the other.
pub fn output_path(input: &Path, kind: &Kind) -> PathBuf {
    let stem = input
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "table".into());
    let ext = if is_book(input) {
        "xlsx".to_string()
    } else {
        input
            .extension()
            .map(|e| e.to_string_lossy().into_owned())
            .filter(|e| {
                !e.eq_ignore_ascii_case("txt") || matches!(kind, Kind::Csv { delimiter: b'\t' })
            })
            .unwrap_or_else(|| "csv".into())
    };
    let folder = input.parent().unwrap_or(Path::new("."));
    let mut path = folder.join(format!("{stem}_geocoded.{ext}"));
    let mut n = 2;
    while path.exists() {
        path = folder.join(format!("{stem}_geocoded ({n}).{ext}"));
        n += 1;
    }
    path
}

#[cfg(test)]
mod tests {
    use super::*;

    fn h(xs: &[&str]) -> Vec<String> {
        xs.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn a_whole_address_column_wins_over_parts() {
        assert_eq!(
            guess_columns(&h(&["Name", "Street", "Full address", "City"])),
            vec![2]
        );
    }

    #[test]
    fn an_email_address_is_not_where_one_lives() {
        assert_eq!(
            guess_columns(&h(&["Email address", "Street", "ZIP", "City"])),
            vec![1, 2, 3]
        );
    }

    #[test]
    fn parts_come_in_the_order_of_a_line() {
        assert_eq!(
            guess_columns(&h(&["City", "ZIP", "Street", "State"])),
            vec![2, 1, 0, 3]
        );
    }

    #[test]
    fn the_query_skips_empty_cells() {
        assert_eq!(
            query_of(&h(&["5 Main St", " ", "Springfield"]), &[0, 1, 2]),
            "5 Main St, Springfield"
        );
    }

    #[test]
    fn the_separator_is_the_most_frequent_one() {
        assert_eq!(sniff("a;b;c,d"), b';');
        assert_eq!(sniff("a\tb\tc"), b'\t');
        assert_eq!(sniff("a,b"), b',');
    }

    #[test]
    fn no_answer_is_eleven_empty_cells_u_and_none() {
        let c = answer_cells(None);
        assert_eq!(c.len(), 14);
        assert_eq!(c[11], "U");
        assert_eq!(c[12], "none");
        assert!(c[..11].iter().all(String::is_empty));
    }

    #[test]
    fn a_whole_number_cell_has_no_point_zero() {
        assert_eq!(cell_text(&Data::Float(11000.0)), "11000");
        assert_eq!(cell_text(&Data::Float(44.5)), "44.5");
    }

    #[test]
    fn the_output_never_overwrites() {
        let dir = std::env::temp_dir().join(format!("gp-desktop-out-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let input = dir.join("shops.csv");
        assert_eq!(
            output_path(&input, &Kind::Csv { delimiter: b',' }),
            dir.join("shops_geocoded.csv")
        );
        std::fs::write(dir.join("shops_geocoded.csv"), "x").unwrap();
        assert_eq!(
            output_path(&input, &Kind::Csv { delimiter: b',' }),
            dir.join("shops_geocoded (2).csv")
        );
        assert_eq!(
            output_path(&dir.join("book.xls"), &Kind::Csv { delimiter: b',' }),
            dir.join("book_geocoded.xlsx")
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// The same answers as ui/table.js judges in test/verdict.test.mjs: both verdicts agree case for case.
    #[test]
    fn the_verdict_is_the_one_of_the_js_table_case_for_case() {
        let cases: serde_json::Value =
            serde_json::from_str(include_str!("../../verdict_cases.json")).unwrap();
        for c in cases["cases"].as_array().unwrap() {
            let leak = |s: &str| -> &'static str { Box::leak(s.to_string().into_boxed_str()) };
            let h = Hit {
                lat: 44.8,
                lon: 20.4,
                precision: leak(c["precision"].as_str().unwrap()),
                score: 1.0,
                confidence: c["confidence"].as_f64().unwrap() as f32,
                street: "Kneza Mihaila".into(),
                housenumber: Some("5".into()),
                commune: "Stari Grad".into(),
                postcode: String::new(),
                flags: c["flags"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|f| leak(f.as_str().unwrap()))
                    .collect(),
                region: None,
                distance_m: None,
            };
            let written = serde_json::to_value(&h).unwrap();
            assert_eq!(
                written["weak"], c["weak"],
                "the engine writes weak as the case says: {c}"
            );
            assert_eq!(verdict(Some(&h)), c["verdict"].as_str().unwrap(), "{c}");
            assert_eq!(check_reason(Some(&h)), c["reason"].as_str().unwrap(), "{c}");
        }
    }

    fn read(text: &str) -> Text {
        read_text(text, None).unwrap()
    }

    /// The first address is a row too, and the commas do not cut an address.
    #[test]
    fn a_list_of_addresses_keeps_its_first_line_and_its_commas() {
        for text in [
            "Đure Jakšića 68, Veliki Gaj\nHajduk Veljkova 6, Adrani\nPirot\nMačekova 23, 19000, Brestovac\n",
            // no space after the comma, but not as many commas in every line
            "105 Main St,Boston\n7 Elm St,Suite 4,Salem\n12 Oak Ave,Lynn\n",
            // the first line has no number, but its town comes again
            "Trg Republike, Beograd\nKnez Mihailova 5, Beograd\nBulevar 7, Niš\n",
            "Storgata 5, Oslo, NO\nKirkegata 12, Oslo, NO\n",
        ] {
            let t = read(text);
            assert_eq!(t.layout, Layout { header: false, list: true }, "{text}");
            assert_eq!(t.header, ["address"]);
            let lines: Vec<_> = text.lines().map(|l| vec![l.to_string()]).collect();
            assert_eq!(t.rows, lines);
            assert!(t.can_split);
        }
        // the first line has no comma: nothing cuts the lines, and towns alone are rows too
        let t = read("Beograd\nNiš\nNovi Sad, Srbija\n");
        assert_eq!(
            (t.header.len(), t.rows.len(), t.rows[2][0].as_str()),
            (1, 3, "Novi Sad, Srbija")
        );
        // quoted lines are one column already, and one address alone is a list of one
        let t = read("\"Main 5, Boston\"\n\"Elm 7, Salem\"\n");
        assert_eq!(
            (t.header.len(), t.rows.len(), t.rows[0][0].as_str()),
            (1, 2, "Main 5, Boston")
        );
        assert_eq!(read("Main 5, Boston").rows, [["Main 5, Boston"]]);
        // the answer file of one column is separated by commas, not by the tabs nobody wrote
        assert_eq!(read("address\nMain 5\n").delimiter, b',');
    }

    #[test]
    fn names_of_columns_stay_names() {
        for text in [
            "Name,Street,City\nShop 1,Main 5,Boston\nShop 2,Elm 7,Salem\n",
            "address\n\"Main 5, Boston\"\n",
            "address\nMain 5, Boston\nElm 7, Salem\n",
            "Line 1,Line 2,City,Zip\nMain 5,Apt 3,Boston,02101\n",
            "Phone 1,Kupac\n+381 11 22,Ana\n+381 11 23,Iva\n",
            "Address,Sales 2025\nMain 5,100\nElm 7,200\n",
            "Kupac;Mesto\nAna;Niš\nIva;Bor\n",
        ] {
            let t = read(text);
            assert_eq!(t.layout, Layout::default(), "{text}");
            assert_eq!(t.rows.len(), text.lines().count() - 1);
        }
    }

    #[test]
    fn a_table_without_names_gets_names_and_the_person_may_say_otherwise() {
        let text = "1,Main 5,Boston\n2,Elm 7,Salem\n3,Oak 9,Lynn\n";
        let t = read(text);
        assert_eq!(
            t.layout,
            Layout {
                header: false,
                list: false
            }
        );
        assert_eq!(t.header, ["Column 1", "Column 2", "Column 3"]);
        assert_eq!(t.rows.len(), 3);
        // no number to tell by, but the town of the first line comes again below
        assert!(!read("Ana,Niš\nIva,Bor\nMia,Niš\n").layout.header);
        let t = read_text(text, Some(Layout::default())).unwrap();
        assert_eq!((t.header[1].as_str(), t.rows.len()), ("Main 5", 2));
        let t = read_text(
            text,
            Some(Layout {
                header: false,
                list: true,
            }),
        )
        .unwrap();
        assert_eq!(t.rows[0], ["1,Main 5,Boston"]);
    }

    /// Pasted text is written as a CSV that opens the way it was read: a list, and cells copied from a workbook.
    #[test]
    fn pasted_addresses_open_as_they_were_read() {
        let f = std::env::temp_dir().join(format!("gridpin-pasted-{}.csv", std::process::id()));
        for (text, header, rows) in [
            (
                "Beograd\nMain 5, Boston\n\nElm \"B\" 7, Salem\n",
                vec!["address"],
                vec![
                    vec!["Beograd"],
                    vec!["Main 5, Boston"],
                    vec!["Elm \"B\" 7, Salem"],
                ],
            ),
            (
                "Main 5, Boston\nElm 7, Salem\n",
                vec!["address"],
                vec![vec!["Main 5, Boston"], vec!["Elm 7, Salem"]],
            ),
            (
                "Street\tCity\nMain 5, b\tBoston\n",
                vec!["Street", "City"],
                vec![vec!["Main 5, b", "Boston"]],
            ),
            (
                "Main 5\tBoston\nElm 7\tSalem\n",
                vec!["Column 1", "Column 2"],
                vec![vec!["Main 5", "Boston"], vec!["Elm 7", "Salem"]],
            ),
        ] {
            let l = save_pasted(&f, text).unwrap();
            let t = open_as(&f, None, Some(l)).unwrap();
            assert_eq!(t.header, header, "{text}");
            assert_eq!(t.rows, rows, "{text}");
        }
        assert!(save_pasted(&f, " \n\n").is_err());
        std::fs::remove_file(&f).unwrap();
    }

    #[test]
    fn the_answers_of_a_text_file_are_a_csv() {
        let d = Path::new("/nowhere");
        assert_eq!(
            output_path(&d.join("a.txt"), &Kind::Csv { delimiter: b',' }),
            d.join("a_geocoded.csv")
        );
        assert_eq!(
            output_path(&d.join("a.txt"), &Kind::Csv { delimiter: b'\t' }),
            d.join("a_geocoded.txt")
        );
    }
}
