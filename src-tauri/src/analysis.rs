//! The Analysis step: the answer file as a table to sort and filter, with quick statistics of every column.
//!
//! The file is read once and kept while it is the one looked at; each question (filters, search, sort, page) is
//! answered from memory. The statistics count the rows the filters leave, so a filter on one column shows how the
//! others split under it.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use anyhow::Result;
use serde::{Deserialize, Serialize};

use crate::table::{self, number, Table};

/// Rows a page of the table (the same twenty as the other lists of the window).
pub const PAGE: usize = 20;
/// Values a column header shows; the column panel shows up to `VALUES`.
const TOP: usize = 8;
const VALUES: usize = 500;
/// Bars of a number column.
const BINS: usize = 20;

/// One condition: the column holds one of `values` (an empty text is an empty cell), or a number from `min` to `max`.
#[derive(Deserialize, Clone, Debug, Default)]
pub struct Filter {
    pub col: usize,
    #[serde(default)]
    pub values: Option<Vec<String>>,
    #[serde(default)]
    pub min: Option<f64>,
    #[serde(default)]
    pub max: Option<f64>,
}

#[derive(Deserialize, Clone, Debug, Default)]
pub struct Query {
    #[serde(default)]
    pub filters: Vec<Filter>,
    #[serde(default)]
    pub search: String,
    /// Searches kept as filters by Enter: a row stays when it holds every word of each, as with the search being typed.
    #[serde(default)]
    pub searches: Vec<String>,
    /// The column to sort by and whether downwards.
    #[serde(default)]
    pub sort: Option<(usize, bool)>,
    #[serde(default)]
    pub page: usize,
    /// The column whose values the panel lists.
    #[serde(default)]
    pub column: Option<usize>,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Hist {
    pub min: f64,
    pub max: f64,
    pub bins: Vec<usize>,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Column {
    pub name: String,
    /// `number`, `classes` (few values) or `text`.
    pub kind: &'static str,
    /// Cells with something in them, among the rows the filters leave.
    pub filled: usize,
    pub distinct: usize,
    /// The most frequent values with their rows, the empty cell counted as "".
    pub top: Vec<(String, usize)>,
    pub hist: Option<Hist>,
}

/// The numbers of a number column, among the rows the filters leave.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Numbers {
    pub min: f64,
    pub median: f64,
    pub mean: f64,
    pub max: f64,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Values {
    pub col: usize,
    /// Rows the other filters leave: the share of each value is of these.
    pub rows: usize,
    pub distinct: usize,
    pub list: Vec<(String, usize)>,
    pub numbers: Option<Numbers>,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct View {
    pub total: usize,
    pub shown: usize,
    pub page: usize,
    pub columns: Vec<Column>,
    /// The line of each row in the file (the header is line 1) and its cells.
    pub rows: Vec<(usize, Vec<String>)>,
    pub values: Option<Values>,
}

struct Loaded {
    path: PathBuf,
    sheet: Option<String>,
    stamp: Option<SystemTime>,
    table: Arc<Table>,
    kinds: Vec<&'static str>,
}

static KEPT: Mutex<Option<Loaded>> = Mutex::new(None);

fn stamp(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

/// The answer file, read once while it does not change.
pub fn load(path: &Path, sheet: Option<&str>) -> Result<(Arc<Table>, Vec<&'static str>)> {
    let mut kept = KEPT.lock().unwrap_or_else(|e| e.into_inner());
    let now = stamp(path);
    if let Some(k) = kept.as_ref() {
        if k.path == path && k.sheet.as_deref() == sheet && k.stamp == now {
            return Ok((k.table.clone(), k.kinds.clone()));
        }
    }
    let t = Arc::new(table::open(path, sheet)?);
    let kinds = (0..t.header.len())
        .map(|c| kind_of(&t.rows, c))
        .collect::<Vec<_>>();
    *kept = Some(Loaded {
        path: path.to_path_buf(),
        sheet: sheet.map(str::to_string),
        stamp: now,
        table: t.clone(),
        kinds: kinds.clone(),
    });
    Ok((t, kinds))
}

fn cell(r: &[String], c: usize) -> &str {
    r.get(c).map(|s| s.trim()).unwrap_or("")
}

/// A number column: nearly every filled cell is a number and the values are many or hardly repeat (a short table has
/// few of anything). Few values, each in several rows: classes. Otherwise text.
fn kind_of(rows: &[Vec<String>], c: usize) -> &'static str {
    let mut filled = 0usize;
    let mut numbers = 0usize;
    let mut seen: HashMap<&str, ()> = HashMap::new();
    for r in rows {
        let v = cell(r, c);
        if v.is_empty() {
            continue;
        }
        filled += 1;
        if number(v).is_some() {
            numbers += 1;
        }
        if seen.len() <= 1000 {
            seen.insert(v, ());
        }
    }
    let numeric = filled > 0 && numbers * 100 >= filled * 95;
    if numeric && seen.len() > 12 {
        "number"
    } else if seen.len() * 2 <= filled && (seen.len() <= 50 || seen.len() * 20 <= filled) {
        "classes"
    } else if numeric {
        "number"
    } else {
        "text"
    }
}

fn passes(f: &Filter, v: &str) -> bool {
    if let Some(list) = &f.values {
        if !list.iter().any(|x| x.trim() == v) {
            return false;
        }
    }
    if f.min.is_some() || f.max.is_some() {
        let Some(x) = number(v) else { return false };
        if f.min.is_some_and(|m| x < m) || f.max.is_some_and(|m| x > m) {
            return false;
        }
    }
    true
}

/// The rows the filters and the search leave, in the order of the file: what the map draws.
pub fn rows_left(t: &Table, q: &Query) -> Vec<usize> {
    kept_rows(t, q, None)
}

/// The rows a query leaves, without the filter on `skip` (the panel of a column lists what its own filter may add).
fn kept_rows(t: &Table, q: &Query, skip: Option<usize>) -> Vec<usize> {
    let words: Vec<String> = q
        .searches
        .iter()
        .chain(std::iter::once(&q.search))
        .flat_map(|s| s.split_whitespace())
        .map(str::to_lowercase)
        .collect();
    (0..t.rows.len())
        .filter(|&i| {
            let r = &t.rows[i];
            q.filters
                .iter()
                .filter(|f| Some(f.col) != skip)
                .all(|f| passes(f, cell(r, f.col)))
                && (words.is_empty() || {
                    let line = r.join("\u{1f}").to_lowercase();
                    words.iter().all(|w| line.contains(w.as_str()))
                })
        })
        .collect()
}

fn counts(t: &Table, rows: &[usize], c: usize) -> Vec<(String, usize)> {
    let mut m: HashMap<&str, usize> = HashMap::new();
    for &i in rows {
        *m.entry(cell(&t.rows[i], c)).or_default() += 1;
    }
    let mut v: Vec<(String, usize)> = m.into_iter().map(|(k, n)| (k.to_string(), n)).collect();
    // most frequent first; a tie by the value, so the order does not change from one look to the next
    v.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    v
}

fn hist(t: &Table, rows: &[usize], c: usize) -> Option<Hist> {
    let xs: Vec<f64> = rows
        .iter()
        .filter_map(|&i| number(cell(&t.rows[i], c)))
        .collect();
    let (min, max) = xs
        .iter()
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), &x| {
            (a.min(x), b.max(x))
        });
    if xs.is_empty() {
        return None;
    }
    let mut bins = vec![0usize; BINS];
    for x in xs {
        let at = if max > min {
            (((x - min) / (max - min)) * BINS as f64) as usize
        } else {
            0
        };
        bins[at.min(BINS - 1)] += 1;
    }
    Some(Hist { min, max, bins })
}

fn numbers(t: &Table, rows: &[usize], c: usize) -> Option<Numbers> {
    let mut xs: Vec<f64> = rows
        .iter()
        .filter_map(|&i| number(cell(&t.rows[i], c)))
        .collect();
    if xs.is_empty() {
        return None;
    }
    xs.sort_by(f64::total_cmp);
    let n = xs.len();
    let median = if n % 2 == 1 {
        xs[n / 2]
    } else {
        (xs[n / 2 - 1] + xs[n / 2]) / 2.0
    };
    Some(Numbers {
        min: xs[0],
        median,
        mean: xs.iter().sum::<f64>() / n as f64,
        max: xs[n - 1],
    })
}

/// Order of two cells: numbers as numbers in a number column, text without case; an empty cell last either way.
fn order(kind: &str, a: &str, b: &str) -> std::cmp::Ordering {
    use std::cmp::Ordering::*;
    match (a.is_empty(), b.is_empty()) {
        (true, true) => return Equal,
        (true, false) => return Greater,
        (false, true) => return Less,
        _ => {}
    }
    // few values may be numbers too: floors 2 and 10, not 10 and 2
    if kind != "text" {
        match (number(a), number(b)) {
            (Some(x), Some(y)) => return x.total_cmp(&y),
            (Some(_), None) => return Less,
            (None, Some(_)) => return Greater,
            _ => {}
        }
    }
    a.to_lowercase()
        .cmp(&b.to_lowercase())
        .then_with(|| a.cmp(b))
}

pub fn view_of(t: &Table, kinds: &[&'static str], q: &Query) -> View {
    let mut kept = kept_rows(t, q, None);
    if let Some((c, down)) = q.sort {
        let kind = kinds.get(c).copied().unwrap_or("text");
        // a stable sort: rows that tie keep the order of the file
        kept.sort_by(|&a, &b| {
            let (x, y) = (cell(&t.rows[a], c), cell(&t.rows[b], c));
            let o = order(kind, x, y);
            // downwards the values turn round, the empty cells stay last
            if down && !x.is_empty() && !y.is_empty() {
                o.reverse()
            } else {
                o
            }
        });
    }
    let columns = (0..t.header.len())
        .map(|c| {
            let all = counts(t, &kept, c);
            let filled = all
                .iter()
                .filter(|(v, _)| !v.is_empty())
                .map(|(_, n)| n)
                .sum();
            Column {
                name: t.header[c].clone(),
                kind: kinds[c],
                filled,
                distinct: all.iter().filter(|(v, _)| !v.is_empty()).count(),
                top: all.into_iter().take(TOP).collect(),
                hist: if kinds[c] == "number" {
                    hist(t, &kept, c)
                } else {
                    None
                },
            }
        })
        .collect();
    let pages = kept.len().div_ceil(PAGE).max(1);
    let page = q.page.clamp(1, pages);
    let rows = kept
        .iter()
        .skip((page - 1) * PAGE)
        .take(PAGE)
        .map(|&i| (i + 2, t.rows[i].clone()))
        .collect();
    let values = q.column.filter(|&c| c < t.header.len()).map(|c| {
        let under = kept_rows(t, q, Some(c));
        let all = counts(t, &under, c);
        Values {
            col: c,
            rows: under.len(),
            distinct: all.iter().filter(|(v, _)| !v.is_empty()).count(),
            list: all.into_iter().take(VALUES).collect(),
            numbers: if kinds[c] == "number" {
                numbers(t, &under, c)
            } else {
                None
            },
        }
    });
    View {
        total: t.rows.len(),
        shown: kept.len(),
        page,
        columns,
        rows,
        values,
    }
}

/// The view of an answer file for a query.
pub fn view(path: &Path, sheet: Option<&str>, q: &Query) -> Result<View> {
    let (t, kinds) = load(path, sheet)?;
    Ok(view_of(&t, &kinds, q))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::table::Kind;

    fn t(rows: &[&[&str]]) -> Table {
        Table {
            path: PathBuf::new(),
            kind: Kind::Csv { delimiter: b',' },
            header: vec!["name".into(), "district".into(), "metres".into()],
            rows: rows
                .iter()
                .map(|r| r.iter().map(|s| s.to_string()).collect())
                .collect(),
            layout: Default::default(),
            can_split: false,
        }
    }

    fn kinds(t: &Table) -> Vec<&'static str> {
        (0..t.header.len()).map(|c| kind_of(&t.rows, c)).collect()
    }

    fn sample() -> Table {
        let mut rows: Vec<Vec<String>> = vec![];
        for i in 0..40 {
            let d = ["Vračar", "Vračar", "Zemun", ""][i % 4];
            rows.push(vec![format!("Shop {i}"), d.into(), format!("{}", i * 10)]);
        }
        Table { rows, ..t(&[]) }
    }

    #[test]
    fn a_column_is_numbers_few_values_or_text() {
        let s = sample();
        assert_eq!(kinds(&s), vec!["text", "classes", "number"]);
    }

    #[test]
    fn the_top_values_count_the_rows_the_filters_leave_and_the_empty_cell_is_a_value() {
        let s = sample();
        let v = view_of(&s, &kinds(&s), &Query::default());
        assert_eq!(
            v.columns[1].top,
            vec![("Vračar".into(), 20), ("".into(), 10), ("Zemun".into(), 10)]
        );
        assert_eq!((v.columns[1].filled, v.columns[1].distinct), (30, 2));
        let q = Query {
            filters: vec![Filter {
                col: 2,
                min: Some(200.0),
                ..Default::default()
            }],
            ..Default::default()
        };
        let v = view_of(&s, &kinds(&s), &q);
        assert_eq!(v.shown, 20, "metres 200 to 390");
        assert_eq!(v.columns[1].top[0], ("Vračar".into(), 10));
    }

    #[test]
    fn a_filter_by_values_keeps_the_rows_that_hold_one_of_them_and_the_panel_ignores_its_own_filter(
    ) {
        let s = sample();
        let q = Query {
            filters: vec![Filter {
                col: 1,
                values: Some(vec!["Zemun".into(), "".into()]),
                ..Default::default()
            }],
            column: Some(1),
            ..Default::default()
        };
        let v = view_of(&s, &kinds(&s), &q);
        assert_eq!(v.shown, 20);
        assert!(v
            .rows
            .iter()
            .all(|(_, r)| r[1] == "Zemun" || r[1].is_empty()));
        let p = v.values.unwrap();
        assert_eq!(
            p.rows, 40,
            "the panel of the district lists every district, to add one"
        );
        assert_eq!(p.list.len(), 3);
    }

    #[test]
    fn the_numbers_of_a_short_table_are_numbers_and_few_numbers_sort_as_numbers() {
        let s = t(&[
            &["44.81", "10"],
            &["43.32", "2"],
            &["", "10"],
            &["45.25", "2"],
        ]);
        let k = kinds(&s);
        assert_eq!(k[..2], ["number", "classes"]);
        let by = |c| {
            view_of(
                &s,
                &k,
                &Query {
                    sort: Some((c, false)),
                    ..Default::default()
                },
            )
            .rows
            .iter()
            .map(|(_, r)| r[c].clone())
            .collect::<Vec<_>>()
        };
        assert_eq!(by(0), vec!["43.32", "44.81", "45.25", ""]);
        assert_eq!(by(1), vec!["2", "2", "10", "10"]);
    }

    #[test]
    fn numbers_sort_as_numbers_text_without_case_and_empty_cells_stay_last_both_ways() {
        let s = t(&[
            &["b", "", "9"],
            &["A", "x", "10"],
            &["c", "y", ""],
            &["a", "", "-1"],
        ]);
        let k = vec!["text", "classes", "number"];
        let by = |c, down| {
            view_of(
                &s,
                &k,
                &Query {
                    sort: Some((c, down)),
                    ..Default::default()
                },
            )
            .rows
            .iter()
            .map(|(_, r)| r[c].clone())
            .collect::<Vec<_>>()
        };
        assert_eq!(by(2, false), vec!["-1", "9", "10", ""]);
        assert_eq!(by(2, true), vec!["10", "9", "-1", ""]);
        assert_eq!(by(0, false), vec!["A", "a", "b", "c"]);
        assert_eq!(by(1, true), vec!["y", "x", "", ""]);
    }

    #[test]
    fn a_page_holds_twenty_rows_with_their_lines_in_the_file_and_the_search_reads_every_cell() {
        let s = sample();
        let v = view_of(
            &s,
            &kinds(&s),
            &Query {
                page: 2,
                ..Default::default()
            },
        );
        assert_eq!((v.page, v.rows.len(), v.rows[0].0), (2, 20, 22));
        let v = view_of(
            &s,
            &kinds(&s),
            &Query {
                page: 9,
                ..Default::default()
            },
        );
        assert_eq!(v.page, 2, "a page past the end is the last one");
        let v = view_of(
            &s,
            &kinds(&s),
            &Query {
                search: "zemun shop".into(),
                ..Default::default()
            },
        );
        assert_eq!(v.shown, 10); // kept searches hold together with the one being typed: «zemun» kept, «shop» typed is the same rows
        let v = view_of(
            &s,
            &kinds(&s),
            &Query {
                searches: vec!["zemun".into()],
                search: "shop".into(),
                ..Default::default()
            },
        );
        assert_eq!(v.shown, 10);
        let v = view_of(
            &s,
            &kinds(&s),
            &Query {
                searches: vec!["zemun".into(), "shop".into()],
                ..Default::default()
            },
        );
        assert_eq!(
            v.shown, 10,
            "two kept searches narrow the rows together, not one after the other"
        );
    }

    #[test]
    fn a_number_column_gives_its_bars_and_its_numbers() {
        let s = sample();
        let v = view_of(
            &s,
            &kinds(&s),
            &Query {
                column: Some(2),
                ..Default::default()
            },
        );
        let h = v.columns[2].hist.clone().unwrap();
        assert_eq!(
            (h.min, h.max, h.bins.iter().sum::<usize>()),
            (0.0, 390.0, 40)
        );
        assert_eq!(
            v.values.unwrap().numbers,
            Some(Numbers {
                min: 0.0,
                median: 195.0,
                mean: 195.0,
                max: 390.0
            })
        );
    }
}
