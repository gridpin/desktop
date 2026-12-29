//! The answer file of a table: the person's columns with the answer columns after them, how it is written, and how its
//! rows are read back for the screens. No disk here: the program writes to a file, the page in a browser to memory.

use std::io::{BufWriter, Seek, Write};

use anyhow::Result;
use rust_xlsxwriter::{ExcelDateTime, Format};
use serde::Serialize;

use crate::points;
use crate::table::{self, added_columns, Cells, Kind};

/// The columns of the answer file of a table with these columns.
pub fn header_of(header: &[String], points: bool) -> Vec<String> {
    header
        .iter()
        .cloned()
        .chain(if points {
            points::columns()
        } else {
            added_columns()
        })
        .collect()
}

/// One row of it: the person's cells, filled up to the header so the answers stand under their names, then the answers.
pub fn row_of(width: usize, row: &[String], answer: &[String]) -> Vec<String> {
    let mut cells = row.to_vec();
    cells.resize(width.max(row.len()), String::new());
    cells.extend(answer.iter().cloned());
    cells
}

/// Any header and rows, in the kind of the table: a CSV with its separator, or a workbook of one sheet whose columns
/// keep their numbers and dates, the coordinates and the confidence being numbers too.
pub fn write(
    kind: &Kind,
    header: &[String],
    rows: &[Vec<String>],
    out: impl Write + Seek + Send,
) -> Result<()> {
    match kind {
        Kind::Csv { delimiter } => {
            let mut w = csv::WriterBuilder::new()
                .delimiter(*delimiter)
                .flexible(true)
                .from_writer(BufWriter::new(out));
            w.write_record(header)?;
            for row in rows {
                w.write_record(row)?;
            }
            w.flush()?;
        }
        Kind::Book { sheet, cells, .. } => {
            let numeric: Vec<usize> = ["gp_lat", "gp_lon", "gp_confidence", points::DISTANCE]
                .iter()
                .filter_map(|n| header.iter().position(|c| c == n))
                .collect();
            let mut book = rust_xlsxwriter::Workbook::new();
            let as_shown = |f: &str| Format::new().set_num_format(f);
            let (day, moment, hour) = (
                as_shown("yyyy-mm-dd"),
                as_shown("yyyy-mm-dd hh:mm:ss"),
                as_shown("hh:mm:ss"),
            );
            let ws = book.add_worksheet();
            ws.set_name(sheet.chars().take(31).collect::<String>())?;
            for (c, h) in header.iter().enumerate() {
                ws.write_string(0, c as u16, h)?;
            }
            for (r, row) in rows.iter().enumerate() {
                let r = (r + 1) as u32;
                for (c, v) in row.iter().enumerate() {
                    if v.is_empty() {
                        continue;
                    }
                    let kind = if numeric.contains(&c) {
                        Some(&Cells::Number)
                    } else {
                        cells.get(c)
                    };
                    let number = (kind == Some(&Cells::Number))
                        .then(|| v.parse::<f64>().ok())
                        .flatten();
                    let date = (kind == Some(&Cells::Date))
                        .then(|| ExcelDateTime::parse_from_str(v).ok())
                        .flatten();
                    if let Some(n) = number {
                        ws.write_number(r, c as u16, n)?;
                    } else if let Some(d) = date {
                        let shown = if v.len() > 10 {
                            &moment
                        } else if v.contains(':') {
                            &hour
                        } else {
                            &day
                        };
                        ws.write_datetime_with_format(r, c as u16, &d, shown)?;
                    } else {
                        ws.write_string(r, c as u16, v)?;
                    }
                }
            }
            book.save_to_writer(out)?;
        }
    }
    Ok(())
}

/// The rows of an answer file with one verdict: the address of each, and its answer cells in the order of
/// `table::added_columns`. The cells are found by their names, not by counting from the end: a review by hand adds
/// `gp_review` after them (13.12.2026: the result after a review showed the wrong cells).
pub fn answer_rows(
    header: &[String],
    rows: &[Vec<String>],
    columns: &[usize],
    verdict: &str,
) -> Vec<(usize, String, Vec<String>)> {
    // the distance of a table of points is the last; the cell is empty in a table of addresses
    let added = points::columns();
    let at: Vec<Option<usize>> = added
        .iter()
        .map(|n| header.iter().position(|h| h == n))
        .collect();
    let width = at.iter().flatten().min().copied().unwrap_or(header.len());
    let v = header.iter().position(|h| h == "gp_verdict");
    rows.iter()
        .enumerate()
        .filter(|(_, r)| {
            verdict == "all" || v.and_then(|i| r.get(i)).is_some_and(|x| *x == verdict)
        })
        .map(|(i, r)| {
            let cell = |c: &Option<usize>| c.and_then(|c| r.get(c)).cloned().unwrap_or_default();
            (
                i + 2,
                table::query_of(&r[..width.min(r.len())], columns),
                at.iter().map(cell).collect(),
            )
        })
        .collect()
}

#[derive(Serialize, Debug, PartialEq)]
pub struct MapRow {
    pub address: String,
    pub found: String,
    pub check: bool,
    pub reason: String,
}

/// One row of an answer file for the card of the map; `row` counts from 0.
pub fn map_row_of(
    header: &[String],
    rows: &[Vec<String>],
    columns: &[usize],
    row: usize,
) -> Option<MapRow> {
    let one = std::slice::from_ref(rows.get(row)?);
    let (_, address, cells) = answer_rows(header, one, columns, "all").pop()?;
    let at = |n: &str| {
        let i = added_columns().iter().position(|c| *c == n)?;
        cells.get(i).cloned()
    };
    let cell = |n: &str| at(n).unwrap_or_default();
    let house = [cell("gp_street"), cell("gp_housenumber")].join(" ");
    let found = [house.trim(), &cell("gp_commune")]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(", ");
    Some(MapRow {
        address,
        found,
        check: cell("gp_verdict") == "check",
        reason: cell("gp_reason"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    /// A workbook keeps what its columns are: numbers stay numbers, dates stay dates, a code with a zero in front and a
    /// column of both kinds stay text; and reading the answer file again changes nothing (the review does that).
    #[test]
    fn the_answer_workbook_keeps_the_numbers_and_dates_of_the_table() {
        let mut book = rust_xlsxwriter::Workbook::new();
        let ws = book.add_worksheet();
        for (c, h) in ["id", "zip", "when", "at", "both", "street"]
            .iter()
            .enumerate()
        {
            ws.write_string(0, c as u16, *h).unwrap();
        }
        let f = Format::new().set_num_format("yyyy-mm-dd");
        for (r, when, at) in [
            (1, "2026-12-16", "2026-12-16 18:40:05"),
            (2, "1999-01-02", "2000-02-29 00:00:01"),
        ] {
            ws.write_number(r, 0, f64::from(r) + 0.5).unwrap();
            ws.write_string(r, 1, "01067").unwrap();
            ws.write_datetime_with_format(r, 2, ExcelDateTime::parse_from_str(when).unwrap(), &f)
                .unwrap();
            ws.write_datetime_with_format(r, 3, ExcelDateTime::parse_from_str(at).unwrap(), &f)
                .unwrap();
            ws.write_string(r, 5, "Main St 5").unwrap();
        }
        ws.write_number(1, 4, 7).unwrap();
        ws.write_string(2, 4, "7a").unwrap();
        let mut bytes = book.save_to_buffer().unwrap();
        for _ in 0..2 {
            let t = table::read("t.xlsx", &bytes, None, Some(table::Layout::default())).unwrap();
            assert_eq!(
                t.rows[0],
                [
                    "1.5",
                    "01067",
                    "2026-12-16",
                    "2026-12-16 18:40:05",
                    "7",
                    "Main St 5"
                ]
            );
            let Kind::Book { cells, .. } = &t.kind else {
                panic!("a workbook")
            };
            use Cells::{Date, Number, Text};
            assert_eq!(cells[..], [Number, Text, Date, Date, Text, Text]);
            let mut out = Cursor::new(Vec::new());
            write(&t.kind, &t.header, &t.rows, &mut out).unwrap();
            bytes = out.into_inner();
        }
    }
}
