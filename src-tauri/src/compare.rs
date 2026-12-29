//! What changed between two results of one table: last month's answer file and this one (gridpin-pro `compare`). gridpin-pro judges pairs of rows; which row of the earlier file is which row of this one
//! the window decides itself: a table of the next month has rows added, removed and moved, and may be an Excel file.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use anyhow::{anyhow, bail, Context, Result};
use serde::Serialize;

use crate::pro::{self, Arg};
use crate::run::Job;
use crate::table::{self, Table};

/// Rows a page of the list, as in the other lists of the window.
pub const PAGE: usize = 20;

/// An answer file this one may be compared with.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Earlier {
    pub path: String,
    pub name: String,
    /// Seconds since 1970 of its last change.
    pub when: u64,
}

/// The other answer files of the same table beside it (`<name>_geocoded.csv`, `<name>_geocoded (2).csv`…), newest first.
pub fn earlier(job: &Job) -> Vec<Earlier> {
    let input = Path::new(&job.input);
    let (Some(folder), Some(stem)) = (input.parent(), input.file_stem()) else {
        return Vec::new();
    };
    let start = format!("{}_geocoded", stem.to_string_lossy());
    let now = job.output.as_deref().map(PathBuf::from);
    let mut v: Vec<Earlier> = std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file() && Some(p) != now.as_ref())
        .filter(|p| {
            let s = p
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            s.strip_prefix(&start).is_some_and(|rest| {
                rest.is_empty()
                    || rest
                        .strip_prefix(" (")
                        .and_then(|r| r.strip_suffix(')'))
                        .is_some_and(|n| n.parse::<u32>().is_ok())
            })
        })
        .filter(|p| {
            p.extension().is_some_and(|e| {
                ["csv", "tsv", "txt", "xlsx"]
                    .iter()
                    .any(|x| e.eq_ignore_ascii_case(x))
            })
        })
        .filter_map(|p| {
            let when = std::fs::metadata(&p)
                .ok()?
                .modified()
                .ok()?
                .duration_since(std::time::UNIX_EPOCH)
                .ok()?
                .as_secs();
            Some(Earlier {
                name: p.file_name()?.to_string_lossy().into_owned(),
                path: p.display().to_string(),
                when,
            })
        })
        .collect();
    v.sort_by(|a, b| b.when.cmp(&a.when).then(a.name.cmp(&b.name)));
    v
}

/// One row that is not the same in both files.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Change {
    /// The line in this file; of a row that is gone, the line in the earlier one.
    pub line: usize,
    /// The text of the row's address (and of its key, when the rows are matched by a column).
    pub address: String,
    /// `moved`, `field`, `gained`, `lost`, `new`, `gone`.
    pub kind: String,
    pub metres: Option<f64>,
    /// The fields of the answer that differ, in gridpin-pro's names.
    pub fields: Vec<String>,
    pub before: String,
    pub after: String,
}

#[derive(Serialize, Clone, Debug, Default, PartialEq)]
pub struct Summary {
    /// Rows in both files, and how many of them answer the same.
    pub both: usize,
    pub same: usize,
    pub moved: usize,
    pub field: usize,
    pub gained: usize,
    pub lost: usize,
    pub new: usize,
    pub gone: usize,
}

#[derive(Serialize, Clone, Debug)]
pub struct Made {
    pub earlier: String,
    /// The column the rows were matched by; none when by their address.
    pub by: Option<String>,
    /// The columns that name each row once in both files: the rows may be matched by any of them.
    pub keys: Vec<String>,
    pub summary: Summary,
}

/// The comparison looked at: the run, what was made and every change.
static KEPT: Mutex<Option<(String, Made, Vec<Change>)>> = Mutex::new(None);

/// The person's own columns: everything before the first column GridPin added.
fn own_width(t: &Table) -> usize {
    let added = table::added_columns();
    t.header
        .iter()
        .position(|h| added.contains(h))
        .unwrap_or(t.header.len())
}

fn column(t: &Table, name: &str) -> Option<usize> {
    let name = name.trim().to_lowercase();
    t.header[..own_width(t)]
        .iter()
        .position(|h| h.trim().to_lowercase() == name)
}

fn plain(s: &str) -> String {
    s.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// The columns both files have whose every cell is filled and met once in each: an id, a customer number. The columns
/// `address` of the address are left out: matching by the address is what is done without a key.
pub fn key_columns(old: &Table, new: &Table, address: &[usize]) -> Vec<String> {
    let once = |t: &Table, c: usize| {
        let mut seen = HashSet::new();
        !t.rows.is_empty()
            && t.rows.iter().all(|r| {
                r.get(c)
                    .is_some_and(|v| !v.trim().is_empty() && seen.insert(v.trim()))
            })
    };
    (0..own_width(new))
        .filter(|&c| !address.contains(&c) && once(new, c))
        .filter_map(|c| {
            let name = &new.header[c];
            (!name.trim().is_empty() && once(old, column(old, name)?)).then(|| name.clone())
        })
        .collect()
}

/// For each row of `new`, its row in `old`: the first of `passes` that names both, each row of `old` taken once, rows
/// with the same name in their order.
fn pair(old: &[Vec<String>], new: &[Vec<String>]) -> Vec<Option<usize>> {
    let mut found: Vec<Option<usize>> = vec![None; new.first().map_or(0, Vec::len)];
    let mut taken = vec![false; old.first().map_or(0, Vec::len)];
    for (o, n) in old.iter().zip(new) {
        let mut at: HashMap<&str, VecDeque<usize>> = HashMap::new();
        for (i, k) in o.iter().enumerate().filter(|(i, _)| !taken[*i]) {
            at.entry(k).or_default().push_back(i);
        }
        for (j, k) in n.iter().enumerate() {
            if found[j].is_none() {
                if let Some(i) = at.get_mut(k.as_str()).and_then(VecDeque::pop_front) {
                    found[j] = Some(i);
                    taken[i] = true;
                }
            }
        }
    }
    found
}

/// Which row of `old` each row of `new` is: by the column `by`, or by the address, the rows alike in every column of
/// the person first (two shops in one house stay apart).
pub fn match_rows(
    old: &Table,
    new: &Table,
    columns: &[usize],
    by: Option<&str>,
) -> Result<Vec<Option<usize>>> {
    if let Some(name) = by {
        let (Some(o), Some(n)) = (column(old, name), column(new, name)) else {
            bail!("The column {name} is not in both files.");
        };
        let k = |t: &Table, c: usize| -> Vec<String> {
            t.rows
                .iter()
                .map(|r| r.get(c).map(|v| v.trim().to_string()).unwrap_or_default())
                .collect()
        };
        return Ok(pair(&[k(old, o)], &[k(new, n)]));
    }
    let mut at = Vec::new();
    for &c in columns {
        let name = new.header.get(c).cloned().unwrap_or_default();
        at.push(column(old, &name).ok_or_else(|| {
            anyhow!("The earlier file has no column {name}, which is part of the address here. Choose a result of the same table.")
        })?);
    }
    let common: Vec<(usize, usize)> = (0..own_width(new))
        .filter_map(|c| Some((column(old, &new.header[c])?, c)))
        .collect();
    let text = |r: &[String], cs: &mut dyn Iterator<Item = usize>| {
        cs.map(|c| plain(r.get(c).map(String::as_str).unwrap_or("")))
            .collect::<Vec<_>>()
            .join("\u{1f}")
    };
    let all = |t: &Table, old_side: bool| -> Vec<String> {
        t.rows
            .iter()
            .map(|r| {
                text(
                    r,
                    &mut common.iter().map(|&(o, n)| if old_side { o } else { n }),
                )
            })
            .collect()
    };
    let address = |t: &Table, cs: &[usize]| -> Vec<String> {
        t.rows
            .iter()
            .map(|r| text(r, &mut cs.iter().copied()))
            .collect()
    };
    Ok(pair(
        &[all(old, true), address(old, &at)],
        &[all(new, false), address(new, columns)],
    ))
}

/// What a row says of its answer: "Knez Mihailova 40, Beograd", or the verdict when there is no address in it.
fn said(t: &Table, r: &[String]) -> String {
    let get = |n: &str| {
        t.header
            .iter()
            .position(|h| h == n)
            .and_then(|i| r.get(i))
            .map(|s| s.trim())
            .unwrap_or("")
            .to_string()
    };
    if get("gp_lat").is_empty() {
        return String::new();
    }
    let street = [get("gp_street"), get("gp_housenumber")]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    [street, get("gp_postcode"), get("gp_commune")]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(", ")
}

/// The answer columns of rows `at` of a table, in one order: what gridpin-pro reads, row against row.
fn write_side(t: &Table, at: impl Iterator<Item = usize>, path: &Path) -> Result<()> {
    let names = gridpin::tabular::GP_COLUMNS;
    let cols: Vec<Option<usize>> = names
        .iter()
        .map(|n| t.header.iter().position(|h| h == n))
        .collect();
    let mut w = csv::Writer::from_path(path)?;
    w.write_record(names)?;
    for i in at {
        w.write_record(cols.iter().map(|c| {
            c.and_then(|c| t.rows[i].get(c))
                .map(String::as_str)
                .unwrap_or("")
        }))?;
    }
    w.flush()?;
    Ok(())
}

fn open(path: &Path, sheet: Option<&str>) -> Result<Table> {
    let t = table::open(path, sheet).or_else(|_| table::open(path, None))?;
    for n in ["gp_lat", "gp_lon"] {
        if !t.header.iter().any(|h| h == n) {
            bail!(
                "{} is not a result of GridPin: it has no column {n}.",
                path.file_name().unwrap_or_default().to_string_lossy()
            );
        }
    }
    Ok(t)
}

/// Compare a run's result with an earlier one and keep the changes for the list.
pub fn make(data: &Path, job: &Job, before: &Path, by: Option<&str>) -> Result<Made> {
    let out = job.output.as_deref().context("This run has not ended.")?;
    let new = open(Path::new(out), job.sheet.as_deref())?;
    let old = open(before, job.sheet.as_deref())?;
    let pairs = match_rows(&old, &new, &job.columns, by)?;
    let both: Vec<(usize, usize)> = pairs
        .iter()
        .enumerate()
        .filter_map(|(n, o)| Some(((*o)?, n)))
        .collect();
    let work = crate::run::jobs_folder(data).join(format!("{}.compare", job.key));
    std::fs::create_dir_all(&work)?;
    let made = judged(data, &old, &new, &both, &work);
    let _ = std::fs::remove_dir_all(&work);
    let mut changes = made?;
    let address = |t: &Table, r: &[String], cs: &[usize]| {
        let a = table::query_of(r, cs);
        match by.and_then(|b| column(t, b)).and_then(|c| r.get(c)) {
            Some(k) => format!("{} · {a}", k.trim()),
            None => a,
        }
    };
    for c in &mut changes {
        let (o, n) = both[c.line];
        c.line = n + 2;
        c.address = address(&new, &new.rows[n], &job.columns);
        c.before = said(&old, &old.rows[o]);
        c.after = said(&new, &new.rows[n]);
    }
    let mut s = Summary {
        both: both.len(),
        same: both.len() - changes.len(),
        ..Default::default()
    };
    for c in &changes {
        match c.kind.as_str() {
            "moved" => s.moved += 1,
            "field" => s.field += 1,
            "gained" => s.gained += 1,
            _ => s.lost += 1,
        }
    }
    let blank = |line, address, kind: &str, before, after| Change {
        line,
        address,
        kind: kind.into(),
        metres: None,
        fields: vec![],
        before,
        after,
    };
    for (n, _) in pairs.iter().enumerate().filter(|(_, o)| o.is_none()) {
        let r = &new.rows[n];
        changes.push(blank(
            n + 2,
            address(&new, r, &job.columns),
            "new",
            String::new(),
            said(&new, r),
        ));
        s.new += 1;
    }
    let kept: HashSet<usize> = both.iter().map(|(o, _)| *o).collect();
    let old_columns: Vec<usize> = job
        .columns
        .iter()
        .filter_map(|&c| column(&old, new.header.get(c)?))
        .collect();
    for (o, r) in old
        .rows
        .iter()
        .enumerate()
        .filter(|(o, _)| !kept.contains(o))
    {
        changes.push(blank(
            o + 2,
            address(&old, r, &old_columns),
            "gone",
            said(&old, r),
            String::new(),
        ));
        s.gone += 1;
    }
    // the farthest moves first: they are what a person looks for; the rest in the order of the file
    changes.sort_by(|a, b| {
        let m = |c: &Change| {
            if c.kind == "moved" {
                c.metres.unwrap_or(0.0)
            } else {
                -1.0
            }
        };
        m(b).total_cmp(&m(a))
    });
    let made = Made {
        earlier: before
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned(),
        by: by.map(Into::into),
        keys: key_columns(&old, &new, &job.columns),
        summary: s,
    };
    *KEPT.lock().unwrap() = Some((job.key.clone(), made.clone(), changes));
    Ok(made)
}

/// The pairs gridpin-pro calls changed; `line` is the place of the pair in `both`.
fn judged(
    data: &Path,
    old: &Table,
    new: &Table,
    both: &[(usize, usize)],
    work: &Path,
) -> Result<Vec<Change>> {
    let (a, b, out) = (
        work.join("a.csv"),
        work.join("b.csv"),
        work.join("changes.csv"),
    );
    write_side(old, both.iter().map(|p| p.0), &a)?;
    write_side(new, both.iter().map(|p| p.1), &b)?;
    let args = [
        Arg::Word("compare"),
        Arg::Path(&a),
        Arg::Path(&b),
        Arg::Word("-o"),
        Arg::Path(&out),
    ];
    crate::review::wait(pro::spawn(data, &args)?, "compare the results")?;
    changes_of(&out, both.len())
}

/// Read gridpin-pro's file: its key is the number of the pair, from 1.
fn changes_of(path: &Path, pairs: usize) -> Result<Vec<Change>> {
    let mut v = Vec::new();
    for r in csv::Reader::from_path(path)?.records() {
        let r = r?;
        let g = |i: usize| r.get(i).unwrap_or("");
        let n: usize = g(0)
            .parse()
            .context("gridpin-pro named a row that is not a number")?;
        if n == 0 || n > pairs {
            bail!("gridpin-pro named row {n} of {pairs}");
        }
        v.push(Change {
            line: n - 1,
            address: String::new(),
            kind: g(1).into(),
            metres: g(2).parse().ok(),
            fields: g(3)
                .split(';')
                .filter(|s| !s.is_empty())
                .map(Into::into)
                .collect(),
            before: String::new(),
            after: String::new(),
        });
    }
    Ok(v)
}

/// What was made last for a run, so that coming back to the screen does not compare again.
pub fn kept(key: &str) -> Option<Made> {
    KEPT.lock()
        .unwrap()
        .as_ref()
        .filter(|(k, ..)| k == key)
        .map(|(_, m, _)| m.clone())
}

/// One page of the changes of a kind (`all` for every kind) and how many there are.
pub fn page(key: &str, kind: &str, page: usize) -> Result<(usize, Vec<Change>)> {
    let k = KEPT.lock().unwrap();
    let (_, _, all) = k
        .as_ref()
        .filter(|(k, ..)| k == key)
        .context("Nothing has been compared yet.")?;
    let of: Vec<&Change> = all
        .iter()
        .filter(|c| kind == "all" || c.kind == kind)
        .collect();
    let rows = of
        .iter()
        .skip(page.max(1).saturating_sub(1) * PAGE)
        .take(PAGE)
        .map(|c| (*c).clone())
        .collect();
    Ok((of.len(), rows))
}

/// Write the changes as a CSV beside the result, never over a file: `<name>_changes.csv`, `<name>_changes (2).csv`…
pub fn save(job: &Job) -> Result<PathBuf> {
    let k = KEPT.lock().unwrap();
    let (_, _, all) = k
        .as_ref()
        .filter(|(k, ..)| *k == job.key)
        .context("Nothing has been compared yet.")?;
    let input = Path::new(&job.input);
    let stem = input
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let folder = input.parent().unwrap_or(Path::new("."));
    let mut path = folder.join(format!("{stem}_changes.csv"));
    let mut n = 2;
    while path.exists() {
        path = folder.join(format!("{stem}_changes ({n}).csv"));
        n += 1;
    }
    // Excel reads a CSV as UTF-8 only with this mark
    let mut bytes = b"\xef\xbb\xbf".to_vec();
    {
        let mut w = csv::Writer::from_writer(&mut bytes);
        w.write_record([
            "row",
            "address",
            "change",
            "distance_m",
            "fields",
            "before",
            "after",
        ])?;
        for c in all {
            w.write_record([
                c.line.to_string(),
                c.address.clone(),
                c.kind.clone(),
                c.metres.map(|m| format!("{m:.1}")).unwrap_or_default(),
                c.fields.join(";"),
                c.before.clone(),
                c.after.clone(),
            ])?;
        }
        w.flush()?;
    }
    std::fs::write(&path, bytes)?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(text: &str) -> Table {
        let mut r = csv::ReaderBuilder::new()
            .has_headers(false)
            .from_reader(text.as_bytes());
        let mut rows: Vec<Vec<String>> = r
            .records()
            .map(|x| x.unwrap().iter().map(String::from).collect())
            .collect();
        let header = rows.remove(0);
        Table {
            path: PathBuf::new(),
            kind: table::Kind::Csv { delimiter: b',' },
            header,
            rows,
            layout: Default::default(),
            can_split: false,
        }
    }

    #[test]
    fn rows_are_matched_by_address_whatever_their_order_and_twins_by_their_other_cells() {
        let old = t("Name,Street,City,gp_lat\nA,Main 1,Niš,1\nB,Main 1,Niš,2\nC,Side 2,Niš,3\n");
        // the columns in another order, a row added at the top, the twins turned round, C renamed, letters changed
        let new = t("Street,Name,City,gp_lat\nNew 9,N,Niš,0\nMain 1,B,Niš,2\nmain  1,A,Niš,1\nSide 2,Cc,Niš,3\n");
        let m = match_rows(&old, &new, &[0, 2], None).unwrap();
        assert_eq!(m, [None, Some(1), Some(0), Some(2)]);
        // one row of the earlier file is one row of this one: the second shop of the house is new
        let one = t("Name,Street,City,gp_lat\nA,Main 1,Niš,1\n");
        let two = t("Name,Street,City,gp_lat\nA,Main 1,Niš,1\nB,Main 1,Niš,1\n");
        assert_eq!(
            match_rows(&one, &two, &[1, 2], None).unwrap(),
            [Some(0), None]
        );
        let e = match_rows(&t("Addr,gp_lat\nx,1\n"), &new, &[0], None)
            .unwrap_err()
            .to_string();
        assert!(e.contains("no column Street"), "{e}");
    }

    #[test]
    fn a_row_whose_address_was_corrected_is_the_same_row_by_its_id_and_a_new_one_by_its_address() {
        let old = t("id,Street,gp_lat\n7,Main 1,1\n8,Main 2,2\n");
        let new = t("id,Street,gp_lat\n8,Main 2,2\n7,Main 10,5\n");
        assert_eq!(
            match_rows(&old, &new, &[1], Some("id")).unwrap(),
            [Some(1), Some(0)]
        );
        assert_eq!(match_rows(&old, &new, &[1], None).unwrap(), [Some(1), None]);
        assert_eq!(key_columns(&old, &new, &[1]), ["id"]);
        // a column with an empty or a repeated cell names no row
        let twice = t("id,Street,gp_lat\n7,Main 1,1\n7,,2\n");
        assert!(key_columns(&old, &twice, &[1]).is_empty());
    }

    #[test]
    fn the_earlier_files_are_the_other_answer_files_of_the_same_table() {
        let d = std::env::temp_dir().join(format!("gp-compare-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        for f in [
            "shops.csv",
            "shops_geocoded.csv",
            "shops_geocoded (2).csv",
            "shops_geocoded (old).csv",
            "shops_geocoded.tmp",
            "shops2_geocoded.csv",
        ] {
            std::fs::write(d.join(f), "x").unwrap();
        }
        let job: Job = serde_json::from_value(serde_json::json!({
            "key": "k", "input": d.join("shops.csv"), "name": "shops.csv", "sheet": null, "columns": [0], "country": "rs",
            "rows": 1, "done": 1, "found": 1, "check": 0, "none": 0, "output": d.join("shops_geocoded (2).csv"),
            "seconds": 1.0, "when": 0
        })).unwrap();
        let names: Vec<String> = earlier(&job).into_iter().map(|e| e.name).collect();
        assert_eq!(names, ["shops_geocoded.csv"]);
        std::fs::remove_dir_all(d).unwrap();
    }
}
