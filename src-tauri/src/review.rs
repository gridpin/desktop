//! Review by hand: the rows of a finished run that need a
//! person are shown on a screen of the window, and the choices go back into the answer file.
//!
//! The window decides nothing here: which rows need a person, their candidates and the chosen
//! point all come from gridpin-pro (`batch --review-data`, then `apply-review`). The window gives it the same address
//! text it geocoded, shows the rows, writes the person's choice as a rank (`decisions.csv`, the format of gridpin-pro's
//! own page), and copies what `apply-review` wrote into the columns of its answer. No browser, no Downloads.

use std::path::{Path, PathBuf};

use anyhow::{anyhow, bail, Context, Result};
use serde::{Deserialize, Serialize};

use crate::pro::{self, Arg};
use crate::run::{self, Job};
use crate::table::{self, query_of, Table};

/// The folder of one job's review: `<jobs>/<key>.review/`.
pub fn folder(data: &Path, key: &str) -> PathBuf {
    run::jobs_folder(data).join(format!("{key}.review"))
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Review {
    pub key: String,
    /// Rows to check (action CONFIRM or UNMATCHED in gridpin-pro's file).
    pub rows: usize,
    /// The first line the decisions carry: `# sheet sha256=…`, as gridpin-pro wrote it.
    pub sheet_line: String,
    /// The decisions applied, once they are.
    pub applied: Option<Applied>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct Applied {
    pub chosen: usize,
    pub not_found: usize,
    pub unreviewed: usize,
    pub output: String,
    /// Rows of the answer file by verdict after the review (found, check, not found): the result shows these, not
    /// the counts of the run (14.12.2026: the result said "Check 2" over a file with one row to check).
    #[serde(default)]
    pub verdicts: (usize, usize, usize),
}

/// One candidate as gridpin-pro gives it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Candidate {
    pub rank: u32,
    pub street: String,
    pub housenumber: Option<String>,
    #[serde(default)]
    pub postcode: String,
    pub commune: String,
    pub precision: String,
    pub apart_m: f64,
    #[serde(default)]
    pub lat: f64,
    #[serde(default)]
    pub lon: f64,
}

/// The answer the file holds for a row to check, as gridpin-pro judged it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct Answer {
    pub street: String,
    pub housenumber: String,
    pub commune: String,
    pub precision: String,
    pub lat: f64,
    pub lon: f64,
}

/// One row to check: its number among the data rows (from 1, as `apply-review` reads it), the text, and the candidates.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ToCheck {
    pub row: usize,
    pub action: String,
    pub query: String,
    pub candidates: Vec<Candidate>,
    /// Why the row needs a person, from gridpin-pro's verdicts of its fields: a row may have several reasons.
    #[serde(default)]
    pub reasons: Vec<String>,
    /// The answer in the file, if the row has one, and which candidate it is.
    #[serde(default)]
    pub answer: Option<Answer>,
    #[serde(default)]
    pub current: Option<u32>,
}

#[derive(Deserialize)]
struct Data {
    sheet: String,
    rows: Vec<ToCheck>,
}

pub fn load(data: &Path, key: &str) -> Option<Review> {
    serde_json::from_slice(&std::fs::read(folder(data, key).join("review.json")).ok()?).ok()
}

/// The rows to check of a job, as gridpin-pro wrote them.
pub fn rows(data: &Path, key: &str) -> Result<Vec<ToCheck>> {
    let dir = folder(data, key);
    let mut rows = read_data(&dir.join("rows.json"))?.rows;
    // the reasons stand in the file of verdicts, a line for each data row; an older review without it has none
    if let Ok(mut r) = csv::Reader::from_path(dir.join("checked.csv")) {
        let head = r.headers()?.clone();
        let at = |n: &str| head.iter().position(|h| h == n);
        let cols = [
            "gp_action",
            "gp_verdict_street",
            "gp_verdict_number",
            "gp_verdict_postcode",
            "gp_verdict_city",
            "gp_reason",
        ]
        .map(at);
        let fields = [
            "gp_lat",
            "gp_lon",
            "gp_street",
            "gp_housenumber",
            "gp_commune",
            "gp_precision",
        ]
        .map(at);
        let lines: Vec<csv::StringRecord> = r.records().collect::<std::result::Result<_, _>>()?;
        for t in &mut rows {
            if let Some(l) = t.row.checked_sub(1).and_then(|i| lines.get(i)) {
                let f = cols.map(|c| c.and_then(|c| l.get(c)).unwrap_or(""));
                t.reasons = reasons_of(f[0], f[1], f[2], f[3], f[4], f[5]);
                let g = fields.map(|c| c.and_then(|c| l.get(c)).unwrap_or(""));
                t.answer = answer_of(&g);
                t.current = t.answer.as_ref().and_then(|a| current_of(a, &t.candidates));
            }
        }
    }
    Ok(rows)
}

fn answer_of(g: &[&str; 6]) -> Option<Answer> {
    let (lat, lon) = (g[0].trim().parse().ok()?, g[1].trim().parse().ok()?);
    Some(Answer {
        lat,
        lon,
        street: g[2].into(),
        housenumber: g[3].into(),
        commune: g[4].into(),
        precision: g[5].into(),
    })
}

/// The candidate at the point of the answer: within a metre, the first of them.
pub fn current_of(a: &Answer, candidates: &[Candidate]) -> Option<u32> {
    candidates
        .iter()
        .find(|c| (c.lat - a.lat).abs() < 1e-5 && (c.lon - a.lon).abs() < 1e-5)
        .map(|c| c.rank)
}

/// The kinds of doubt of a row, from the verdicts gridpin-pro gives each field.
pub fn reasons_of(
    action: &str,
    street: &str,
    number: &str,
    postcode: &str,
    city: &str,
    reason: &str,
) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    let add = |out: &mut Vec<String>, k: &str| {
        if !out.iter().any(|x| x == k) {
            out.push(k.to_string())
        }
    };
    if (action == "UNMATCHED" && reason != "no_house")
        || reason == "no_street"
        || street == "unresolved"
    {
        add(&mut out, "no_street");
    }
    if reason == "no_house" || number == "unresolved" {
        add(&mut out, "no_house");
    }
    if street == "corrected" {
        add(&mut out, "street_spelled");
    }
    if number == "replaced" {
        add(&mut out, "other_house");
    }
    if matches!(city, "corrected" | "replaced" | "inferred") {
        add(&mut out, "town");
    }
    if matches!(postcode, "corrected" | "replaced") {
        add(&mut out, "postcode");
    }
    if reason == "ambiguous" {
        add(&mut out, "several_places");
    }
    if out.is_empty() {
        add(&mut out, "other");
    }
    out
}

fn read_data(path: &Path) -> Result<Data> {
    let d: Data =
        serde_json::from_slice(&std::fs::read(path).context("gridpin-pro wrote no rows to check")?)
            .context("the rows gridpin-pro wrote cannot be read")?;
    if !sheet_line_ok(&d.sheet) {
        bail!("the rows gridpin-pro wrote name no sheet");
    }
    Ok(d)
}

fn sheet_line_ok(line: &str) -> bool {
    line.strip_prefix("# sheet sha256=")
        .is_some_and(|h| h.len() == 64 && h.bytes().all(|b| b.is_ascii_hexdigit()))
}

fn store(data: &Path, r: &Review) -> Result<()> {
    std::fs::write(
        folder(data, &r.key).join("review.json"),
        serde_json::to_vec_pretty(r)?,
    )?;
    Ok(())
}

/// The input gridpin-pro reads: one column `address`, the text the window geocoded, row for row.
pub fn write_input(table: &Table, columns: &[usize], path: &Path) -> Result<()> {
    let mut w = csv::Writer::from_path(path)?;
    w.write_record(["address"])?;
    for row in &table.rows {
        w.write_record([query_of(row, columns)])?;
    }
    w.flush()?;
    Ok(())
}

pub(crate) fn wait(child: std::process::Child, what: &str) -> Result<()> {
    wait_telling(child, what, |_, _, _| {})
}

/// The line `progress <stage> <done> <total>` gridpin-pro writes with `--progress`.
pub fn progress_of(line: &str) -> Option<(&str, usize, usize)> {
    let mut w = line.strip_prefix("progress ")?.split(' ');
    let (s, d, t) = (w.next()?, w.next()?.parse().ok()?, w.next()?.parse().ok()?);
    w.next().is_none().then_some((s, d, t))
}

/// Wait for gridpin-pro, telling `on` each progress line as it comes; the other lines of standard error make the
/// reason of a failure.
pub(crate) fn wait_telling(
    mut child: std::process::Child,
    what: &str,
    on: impl Fn(&str, usize, usize),
) -> Result<()> {
    use std::io::{BufRead, Read};
    let mut text = String::new();
    if let Some(err) = child.stderr.take() {
        for line in std::io::BufReader::new(err).lines().map_while(|l| l.ok()) {
            match progress_of(&line) {
                Some((s, d, t)) => on(s, d, t),
                None => {
                    text.push_str(&line);
                    text.push('\n');
                }
            }
        }
    }
    if let Some(mut out) = child.stdout.take() {
        let _ = out.read_to_end(&mut Vec::new());
    }
    let status = child.wait()?;
    let o = std::process::Output {
        status,
        stdout: Vec::new(),
        stderr: text.into_bytes(),
    };
    if !o.status.success() {
        let text = String::from_utf8_lossy(&o.stderr);
        let line = text
            .lines()
            .rfind(|l| !l.contains("warning:"))
            .unwrap_or("")
            .trim()
            .trim_start_matches("Error: ")
            .to_string();
        if o.status.code().is_none() {
            bail!("stopped");
        }
        bail!("gridpin-pro could not {what}: {line}");
    }
    Ok(())
}

/// Find the rows of a finished job that need a person: gridpin-pro judges every row and writes the doubtful ones with
/// their candidates. `started` gets the child, so that the caller can stop it.
pub fn make(
    data: &Path,
    sheet: &Path,
    job: &Job,
    table: &Table,
    started: impl FnOnce(std::process::Child) -> std::process::Child,
    on: impl Fn(&str, usize, usize),
) -> Result<Review> {
    if job.output.is_none() {
        bail!("The run is not finished yet.");
    }
    if table.rows.len() != job.rows {
        bail!("The table has changed since the run: open it and find the addresses again.");
    }
    let dir = folder(data, &job.key);
    std::fs::create_dir_all(&dir)?;
    let input = dir.join("input.csv");
    let checked = dir.join("checked.csv");
    let rows_json = dir.join("rows.json");
    let fresh = dir.join("input.new.csv");
    write_input(table, &job.columns, &fresh)?;
    // the same text, sheet and gridpin-pro as the review kept here: its rows to check stand, gridpin-pro is not asked
    // again
    let stamp = stamp_of(&fresh, sheet, pro::installed(data).map(|i| i.sha256))?;
    if std::fs::read_to_string(dir.join("stamp")).is_ok_and(|s| s == stamp) && checked.is_file() {
        if let Ok(d) = read_data(&rows_json) {
            std::fs::rename(&fresh, &input)?;
            for old in ["decisions.csv", "final.csv"] {
                let _ = std::fs::remove_file(dir.join(old));
            }
            let r = Review {
                key: job.key.clone(),
                rows: d.rows.len(),
                sheet_line: d.sheet,
                applied: None,
            };
            store(data, &r)?;
            return Ok(r);
        }
    }
    for e in std::fs::read_dir(&dir)?.flatten() {
        if e.path() != fresh {
            let _ = std::fs::remove_file(e.path());
        }
    }
    std::fs::rename(&fresh, &input)?;
    let hits = run::hits_for(data, &job.key, sheet).filter(|_| pro::takes_answers(data));
    let mut args = vec![
        Arg::Word("batch"),
        Arg::Path(sheet),
        Arg::Path(&input),
        Arg::Path(&checked),
        Arg::Word("--review-data"),
        Arg::Path(&rows_json),
    ];
    if let Some(h) = &hits {
        args.extend([Arg::Word("--answers"), Arg::Path(h)]);
    }
    if pro::takes(data, "--progress") {
        args.push(Arg::Word("--progress"));
    }
    wait_telling(
        started(pro::spawn(data, &args)?),
        "find the rows to check",
        on,
    )?;
    let d = read_data(&rows_json)?;
    std::fs::write(dir.join("stamp"), &stamp)?;
    let r = Review {
        key: job.key.clone(),
        rows: d.rows.len(),
        sheet_line: d.sheet,
        applied: None,
    };
    store(data, &r)?;
    Ok(r)
}

/// What makes the rows to check the same: the text gridpin-pro reads, the sheet (path, size, time of change) and the
/// program that judges.
fn stamp_of(input: &Path, sheet: &Path, program: Option<String>) -> Result<String> {
    use sha2::{Digest, Sha256};
    let m = std::fs::metadata(sheet)?;
    let changed = m
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let mut h = Sha256::new();
    h.update(std::fs::read(input)?);
    h.update(format!(
        "\n{}\n{}\n{changed}\n{}",
        sheet.display(),
        m.len(),
        program.unwrap_or_default()
    ));
    Ok(format!("{:x}", h.finalize()))
}

/// A person's choice for one row: the rank of a candidate, 0 for "not found", none for a row left alone.
#[derive(Deserialize, Clone, Debug)]
pub struct Choice {
    pub row: usize,
    pub rank: Option<u32>,
}

/// The decisions file `apply-review` reads, in the format of gridpin-pro's own page: the sheet line, a header, one line
/// per row to check. A choice for a row that is not to be checked, or a rank with no candidate, is refused here, before
/// gridpin-pro is asked.
pub fn write_decisions(
    path: &Path,
    sheet_line: &str,
    rows: &[ToCheck],
    choices: &[Choice],
) -> Result<()> {
    let mut out = format!("{sheet_line}\nrow,chosen_rank,note\n");
    for c in choices {
        let Some(r) = rows.iter().find(|r| r.row == c.row) else {
            bail!("Row {} is not among the rows to check.", c.row);
        };
        if let Some(k) = c.rank {
            if k as usize > r.candidates.len() {
                bail!("Row {} has no candidate {k}.", c.row);
            }
        }
    }
    for r in rows {
        let rank = choices
            .iter()
            .rfind(|c| c.row == r.row)
            .and_then(|c| c.rank)
            .map(|k| k.to_string())
            .unwrap_or_default();
        out.push_str(&format!("{},{rank},\"\"\n", r.row));
    }
    std::fs::write(path, out)?;
    Ok(())
}

/// The columns the answer takes from `apply-review`, and the window's own verdict columns.
const TAKEN: [&str; 5] = [
    "gp_lat",
    "gp_lon",
    "gp_street",
    "gp_housenumber",
    "gp_commune",
];

/// Put the person's choices into the answer file: the window writes them as ranks, `apply-review` asks the sheet again
/// for each chosen candidate; the window copies its columns into the answer, clears the answer columns `apply-review`
/// does not give (they belonged to the first answer), and adds `gp_review` as gridpin-pro wrote it.
pub fn apply(data: &Path, sheet: &Path, job: &Job, choices: &[Choice]) -> Result<Applied> {
    let mut r =
        load(data, &job.key).ok_or_else(|| anyhow!("There are no rows to check for this run."))?;
    let output = PathBuf::from(
        job.output
            .as_deref()
            .ok_or_else(|| anyhow!("The run is not finished yet."))?,
    );
    let dir = folder(data, &job.key);
    let d = read_data(&dir.join("rows.json"))?;
    let decisions = dir.join("decisions.csv");
    write_decisions(&decisions, &d.sheet, &d.rows, choices)?;
    let input = dir.join("input.csv");
    let fin = dir.join("final.csv");
    let child = pro::spawn(
        data,
        &[
            Arg::Word("apply-review"),
            Arg::Path(sheet),
            Arg::Path(&decisions),
            Arg::Path(&input),
            Arg::Word("-o"),
            Arg::Path(&fin),
        ],
    )?;
    wait(child, "apply the decisions")?;
    let applied = merge(&output, job.sheet.as_deref(), &fin, job.rows)?;
    r.applied = Some(applied.clone());
    store(data, &r)?;
    Ok(applied)
}

/// Copy `apply-review`'s answer into the answer file at `output`, row for row.
pub fn merge(output: &Path, sheet: Option<&str>, fin: &Path, rows: usize) -> Result<Applied> {
    let out = table::open(output, sheet)
        .with_context(|| format!("cannot read the answer {}", output.display()))?;
    if out.rows.len() != rows {
        bail!(
            "The answer file has changed since the run ({} rows, the run wrote {rows}).",
            out.rows.len()
        );
    }
    let mut rd = csv::Reader::from_path(fin)?;
    let head: Vec<String> = rd.headers()?.iter().map(str::to_string).collect();
    let src = |n: &str| head.iter().position(|h| h == n);
    let review_col = src("gp_review").ok_or_else(|| anyhow!("apply-review wrote no gp_review"))?;
    let decided: Vec<csv::StringRecord> = rd.records().collect::<Result<_, _>>()?;
    if decided.len() != rows {
        bail!("apply-review wrote {} rows for {rows}", decided.len());
    }
    let mut header = out.header.clone();
    let dst = |h: &[String], n: &str| h.iter().position(|x| x == n);
    let review_at = match dst(&header, "gp_review") {
        Some(i) => i,
        None => {
            header.push("gp_review".into());
            header.len() - 1
        }
    };
    let answer: Vec<usize> = table::added_columns()
        .iter()
        .filter_map(|n| dst(&header, n))
        .collect();
    // columns from the data layers describe the point of the run: a row whose point a person changes loses them
    let extra: Vec<usize> = header
        .iter()
        .enumerate()
        .filter(|(_, h)| crate::extras::is_extra_column(h))
        .map(|(i, _)| i)
        .collect();
    let verdict = dst(&header, "gp_verdict");
    let reason = dst(&header, "gp_reason");
    let mut a = Applied {
        output: output.display().to_string(),
        ..Default::default()
    };
    let mut cells_out = Vec::with_capacity(rows);
    for (row, rec) in out.rows.into_iter().zip(&decided) {
        let mut cells = row;
        cells.resize(header.len(), String::new());
        let mut what = rec.get(review_col).unwrap_or("");
        // a row a person decided in an earlier review and skips now keeps that decision: its cells already hold the
        // choice, and the file must not call it "unreviewed" (14.12.2026: "chosen by hand" with "unreviewed")
        let before = cells[review_at].clone();
        let decided_before = before.parse::<u32>().is_ok() || before == "not_found";
        if what == "unreviewed" && decided_before {
            what = "";
        }
        let chosen = what.parse::<u32>().is_ok();
        if chosen || what == "not_found" {
            for &c in answer.iter().chain(&extra) {
                cells[c].clear();
            }
            if chosen {
                for n in TAKEN {
                    if let (Some(s), Some(d)) = (src(n), dst(&header, n)) {
                        cells[d] = rec.get(s).unwrap_or("").to_string();
                    }
                }
            }
            if let Some(v) = verdict {
                // the run writes "none" for a row without an answer; a row marked not here by hand is the same verdict, so
                // the list "Not found" of the result shows it (14.12.2026)
                cells[v] = if chosen { "found" } else { "none" }.into();
            }
            if let Some(v) = reason {
                cells[v] = if chosen {
                    "chosen by hand"
                } else {
                    "marked not found by hand"
                }
                .into();
            }
            if chosen {
                a.chosen += 1;
            } else {
                a.not_found += 1;
            }
        } else if what == "unreviewed" {
            a.unreviewed += 1;
        }
        if !what.is_empty() {
            cells[review_at] = what.to_string();
        }
        if let Some(v) = verdict {
            match cells[v].as_str() {
                "found" => a.verdicts.0 += 1,
                "check" => a.verdicts.1 += 1,
                _ => a.verdicts.2 += 1,
            }
        }
        cells_out.push(cells);
    }
    run::write_rows(&out.kind, &header, &cells_out, output)?;
    Ok(a)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_answer_is_the_candidate_at_its_point_and_none_when_no_candidate_is_there() {
        let at = |rank, lat, lon| Candidate {
            lat,
            lon,
            ..cand(rank)
        };
        let a = Answer {
            lat: 44.5,
            lon: 20.5,
            ..Default::default()
        };
        assert_eq!(
            current_of(&a, &[at(1, 44.0, 20.0), at(2, 44.5, 20.5)]),
            Some(2)
        );
        assert_eq!(current_of(&a, &[at(1, 44.0, 20.0)]), None);
        let g = ["44.5", "20.5", "Kosovska", "29", "Odžaci", "near"];
        assert_eq!(answer_of(&g).map(|a| a.street), Some("Kosovska".into()));
        assert_eq!(
            answer_of(&["", "", "", "", "", ""]),
            None,
            "a row not found has no answer"
        );
    }

    #[test]
    fn each_kind_of_doubt_is_named_once_and_a_row_without_one_is_other() {
        assert_eq!(
            reasons_of(
                "CONFIRM",
                "confirmed",
                "replaced",
                "absent",
                "confirmed",
                ""
            ),
            ["other_house"]
        );
        assert_eq!(
            reasons_of(
                "CONFIRM",
                "corrected",
                "replaced",
                "absent",
                "corrected",
                "ambiguous"
            ),
            ["street_spelled", "other_house", "town", "several_places"]
        );
        assert_eq!(
            reasons_of(
                "UNMATCHED",
                "unresolved",
                "absent",
                "absent",
                "confirmed",
                ""
            ),
            ["no_street"]
        );
        assert_eq!(
            reasons_of("UNMATCHED", "", "", "", "", "no_house"),
            ["no_house"]
        );
        assert_eq!(
            reasons_of(
                "CONFIRM",
                "confirmed",
                "confirmed",
                "absent",
                "confirmed",
                ""
            ),
            ["other"]
        );
    }

    #[test]
    fn a_progress_line_of_gridpin_pro_is_read_and_nothing_else_is() {
        assert_eq!(
            progress_of("progress candidates 12 300"),
            Some(("candidates", 12, 300))
        );
        assert_eq!(progress_of("progress judge 1"), None);
        assert_eq!(progress_of("progress judge 1 2 3"), None);
        assert_eq!(progress_of("10000 rows"), None);
    }

    #[cfg(unix)]
    #[test]
    fn progress_comes_while_the_program_runs_and_a_failure_keeps_its_reason() {
        let c = std::process::Command::new("sh")
            .args([
                "-c",
                "echo 'progress judge 5 10' >&2; echo 'Error: the sheet is broken' >&2; exit 3",
            ])
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let seen = std::sync::Mutex::new(vec![]);
        let e = wait_telling(c, "judge", |s, d, t| {
            seen.lock().unwrap().push((s.to_string(), d, t))
        })
        .unwrap_err()
        .to_string();
        assert_eq!(*seen.lock().unwrap(), vec![("judge".to_string(), 5, 10)]);
        assert!(e.ends_with("the sheet is broken"), "{e}");
    }

    #[test]
    fn the_rows_to_check_are_kept_only_for_the_same_text_sheet_and_program() {
        let d = tmp("stamp");
        let (input, sheet) = (d.join("input.csv"), d.join("rs.gpin"));
        std::fs::write(&input, "address\nKnez Mihailova 5, Beograd\n").unwrap();
        std::fs::write(&sheet, b"sheet").unwrap();
        let one = stamp_of(&input, &sheet, Some("aa".into())).unwrap();
        assert_eq!(
            one,
            stamp_of(&input, &sheet, Some("aa".into())).unwrap(),
            "the same: kept"
        );
        assert_ne!(
            one,
            stamp_of(&input, &sheet, Some("bb".into())).unwrap(),
            "another gridpin-pro"
        );
        std::fs::write(&input, "address\nKnez Mihailova 7, Beograd\n").unwrap();
        let other_text = stamp_of(&input, &sheet, Some("aa".into())).unwrap();
        assert_ne!(one, other_text, "another text");
        std::fs::write(&sheet, b"sheet, a new edition").unwrap();
        assert_ne!(
            other_text,
            stamp_of(&input, &sheet, Some("aa".into())).unwrap(),
            "another sheet"
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    fn tmp(tag: &str) -> PathBuf {
        let d =
            std::env::temp_dir().join(format!("gp-desktop-review-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[cfg(unix)]
    #[test]
    fn a_stopped_program_is_said_to_be_stopped() {
        let c = std::process::Command::new("sleep")
            .arg("5")
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        std::process::Command::new("kill")
            .arg(c.id().to_string())
            .status()
            .unwrap();
        assert_eq!(wait(c, "x").unwrap_err().to_string(), "stopped");
    }

    fn cand(rank: u32) -> Candidate {
        Candidate {
            rank,
            street: "S".into(),
            housenumber: None,
            postcode: String::new(),
            commune: "C".into(),
            precision: "street".into(),
            apart_m: 0.0,
            lat: 0.0,
            lon: 0.0,
        }
    }

    #[test]
    fn the_rows_are_read_with_their_sheet_and_a_file_without_a_sheet_is_refused() {
        let d = tmp("data");
        let p = d.join("rows.json");
        let h = "9e".repeat(32);
        std::fs::write(
            &p,
            format!(r##"{{"sheet":"# sheet sha256={h}","rows":[{{"row":3,"action":"CONFIRM","query":"q","candidates":[{{"rank":1,"street":"S","housenumber":"5","postcode":"","commune":"C","precision":"near","lat":1.0,"lon":2.0,"apart_m":0.0}}]}}]}}"##),
        )
        .unwrap();
        let got = read_data(&p).unwrap();
        assert_eq!(got.sheet, format!("# sheet sha256={h}"));
        assert_eq!(got.rows[0].row, 3);
        assert_eq!(got.rows[0].candidates[0].housenumber.as_deref(), Some("5"));
        std::fs::write(&p, r##"{"sheet":"# sheet sha256=abc","rows":[]}"##).unwrap();
        assert!(read_data(&p).is_err(), "a short digest is no sheet");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn the_decisions_name_every_row_to_check_and_a_row_left_alone_stays_empty() {
        let d = tmp("decide");
        let p = d.join("decisions.csv");
        let line = format!("# sheet sha256={}", "ab".repeat(32));
        let rows = vec![
            ToCheck {
                row: 3,
                action: "UNMATCHED".into(),
                query: "a".into(),
                candidates: vec![cand(1)],
                reasons: vec![],
                answer: None,
                current: None,
            },
            ToCheck {
                row: 5,
                action: "CONFIRM".into(),
                query: "b".into(),
                candidates: vec![cand(1), cand(2)],
                reasons: vec![],
                answer: None,
                current: None,
            },
            ToCheck {
                row: 7,
                action: "CONFIRM".into(),
                query: "c".into(),
                candidates: vec![cand(1)],
                reasons: vec![],
                answer: None,
                current: None,
            },
        ];
        write_decisions(
            &p,
            &line,
            &rows,
            &[
                Choice {
                    row: 5,
                    rank: Some(2),
                },
                Choice {
                    row: 3,
                    rank: Some(0),
                },
            ],
        )
        .unwrap();
        assert_eq!(
            std::fs::read_to_string(&p).unwrap(),
            format!("{line}\nrow,chosen_rank,note\n3,0,\"\"\n5,2,\"\"\n7,,\"\"\n")
        );
        let e = write_decisions(
            &p,
            &line,
            &rows,
            &[Choice {
                row: 4,
                rank: Some(1),
            }],
        )
        .unwrap_err();
        assert!(e.to_string().contains("not among"), "{e}");
        let e = write_decisions(
            &p,
            &line,
            &rows,
            &[Choice {
                row: 5,
                rank: Some(3),
            }],
        )
        .unwrap_err();
        assert!(e.to_string().contains("no candidate 3"), "{e}");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_row_whose_point_a_person_changes_loses_the_columns_of_the_layers() {
        let d = tmp("extras");
        let mut header: Vec<String> = vec!["address".into()];
        header.extend(table::added_columns());
        header.extend(["gp_district".to_string(), "gp_near_pharmacy".into()]);
        let w = header.len();
        let row = || {
            let mut r = vec!["x".to_string()];
            r.resize(w, String::new());
            r[w - 2] = "Grad Beograd".into();
            r[w - 1] = "Apoteka".into();
            r
        };
        let out = d.join("out.csv");
        run::write_rows(
            &table::Kind::Csv { delimiter: b',' },
            &header,
            &[row(), row(), row()],
            &out,
        )
        .unwrap();
        let fin = d.join("final.csv");
        std::fs::write(
            &fin,
            "address,gp_lat,gp_lon,gp_street,gp_housenumber,gp_commune,gp_review\nx,1,1,S,1,C,2\nx,,,,,,not_found\nx,4,4,S,4,C,unreviewed\n",
        )
        .unwrap();
        merge(&out, None, &fin, 3).unwrap();
        let t = table::open(&out, None).unwrap();
        let col = |n: &str| t.header.iter().position(|h| h == n).unwrap();
        for (i, kept) in [(0, false), (1, false), (2, true)] {
            assert_eq!(
                t.rows[i][col("gp_district")] == "Grad Beograd",
                kept,
                "row {i}"
            );
            assert_eq!(
                t.rows[i][col("gp_near_pharmacy")] == "Apoteka",
                kept,
                "row {i}"
            );
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_row_decided_before_and_skipped_now_keeps_the_decision_and_the_counts_follow_the_file() {
        let d = tmp("again");
        let mut header: Vec<String> = vec!["name".into(), "address".into()];
        header.extend(table::added_columns());
        let w = header.len();
        let at = |n: &str| header.iter().position(|h| h == n).unwrap();
        let row = |lat: &str, v: &str| {
            let mut r = vec!["n".to_string(), "x".into()];
            r.resize(w, String::new());
            r[at("gp_lat")] = lat.into();
            r[at("gp_verdict")] = v.into();
            r
        };
        let out = d.join("out.csv");
        run::write_rows(
            &table::Kind::Csv { delimiter: b';' },
            &header,
            &[row("1", "check"), row("2", "check")],
            &out,
        )
        .unwrap();
        let fin = d.join("final.csv");
        let head = "address,gp_lat,gp_lon,gp_street,gp_housenumber,gp_commune,gp_review\n";
        std::fs::write(
            &fin,
            format!("{head}x,1,1,S,1,C,unreviewed\nx,44.8,20.4,Kneza Mihaila,56a,Stari Grad,2\n"),
        )
        .unwrap();
        let a = merge(&out, None, &fin, 2).unwrap();
        assert_eq!(a.verdicts, (1, 1, 0));
        // the second review skips both rows: the row chosen before stays chosen and is not called unreviewed
        std::fs::write(
            &fin,
            format!("{head}x,1,1,S,1,C,unreviewed\nx,9,9,Other,140,Nova Pazova,unreviewed\n"),
        )
        .unwrap();
        let a = merge(&out, None, &fin, 2).unwrap();
        let t = table::open(&out, None).unwrap();
        let col = |n: &str| t.header.iter().position(|h| h == n).unwrap();
        assert_eq!(t.rows[1][col("gp_lat")], "44.8");
        assert_eq!(t.rows[1][col("gp_verdict")], "found");
        assert_eq!(t.rows[1][col("gp_review")], "2");
        assert_eq!(t.rows[0][col("gp_review")], "unreviewed");
        assert_eq!((a.chosen, a.not_found, a.unreviewed), (0, 0, 1));
        assert_eq!(a.verdicts, (1, 1, 0));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_choice_replaces_the_answer_and_not_found_clears_it() {
        let d = tmp("merge");
        let mut header: Vec<String> = vec!["name".into(), "address".into()];
        header.extend(table::added_columns());
        let w = header.len();
        let row = |name: &str, lat: &str, v: &str| {
            let mut r = vec![name.to_string(), "x".into()];
            r.resize(w, String::new());
            r[header.iter().position(|h| h == "gp_lat").unwrap()] = lat.into();
            r[header.iter().position(|h| h == "gp_precision").unwrap()] = "near".into();
            r[header.iter().position(|h| h == "gp_verdict").unwrap()] = v.into();
            r
        };
        let out = d.join("out.csv");
        run::write_rows(
            &table::Kind::Csv { delimiter: b';' },
            &header,
            &[
                row("a", "1", "found"),
                row("b", "2", "check"),
                row("c", "3", "check"),
                row("d", "4", "none"),
            ],
            &out,
        )
        .unwrap();
        let fin = d.join("final.csv");
        std::fs::write(
            &fin,
            "address,gp_lat,gp_lon,gp_street,gp_housenumber,gp_commune,gp_review\nx,1,1,S,1,C,kept\nx,44.8,20.4,Kneza Mihaila,56a,Stari Grad,3\nx,,,,,,not_found\nx,4,4,S,4,C,unreviewed\n",
        )
        .unwrap();
        let a = merge(&out, None, &fin, 4).unwrap();
        assert_eq!((a.chosen, a.not_found, a.unreviewed), (1, 1, 1));
        let t = table::open(&out, None).unwrap();
        let col = |n: &str| t.header.iter().position(|h| h == n).unwrap();
        assert_eq!(t.header.last().unwrap(), "gp_review");
        assert_eq!(t.rows[0][col("gp_lat")], "1");
        assert_eq!(t.rows[0][col("gp_review")], "kept");
        assert_eq!(t.rows[1][col("gp_lat")], "44.8");
        assert_eq!(t.rows[1][col("gp_housenumber")], "56a");
        assert_eq!(
            t.rows[1][col("gp_precision")],
            "",
            "a column apply-review does not give is cleared"
        );
        assert_eq!(t.rows[1][col("gp_verdict")], "found");
        assert_eq!(t.rows[2][col("gp_lat")], "");
        assert_eq!(t.rows[2][col("gp_verdict")], "none");
        assert_eq!(t.rows[3][col("gp_lat")], "4", "unreviewed keeps the answer");
        assert_eq!(t.rows[3][col("gp_precision")], "near");
        // a second review writes over the same column, it does not add another
        merge(&out, None, &fin, 4).unwrap();
        let t = table::open(&out, None).unwrap();
        assert_eq!(t.header.iter().filter(|h| *h == "gp_review").count(), 1);
        // the answer file lost a row since the run, apply-review wrote all five
        let fin5 = d.join("final5.csv");
        let mut t5 = std::fs::read_to_string(&fin).unwrap();
        t5.push_str("x,5,5,S,5,C,kept\n");
        std::fs::write(&fin5, t5).unwrap();
        let e = merge(&out, None, &fin5, 5).unwrap_err().to_string();
        assert!(e.contains("has changed since the run"), "{e}");
        let _ = std::fs::remove_dir_all(&d);
    }
}
