//! Geocoding a whole table: rows in chunks on all cores, the answers of each chunk appended to a work file, so a run
//! stopped by Pause, by closing the program or by sleep continues from the same row. The output is written at the end,
//! next to the input; the input is never changed.

use std::io::{BufRead, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU8, Ordering};

use anyhow::{Context, Result};
use gridpin::query::{Hit, Index};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::answers;
use crate::look::hit_of;
use crate::table::{answer_cells, output_path, query_of, Kind, Table};

pub const GO: u8 = 0;
pub const PAUSE: u8 = 1;
pub const CANCEL: u8 = 2;
/// Rows between two reports of progress (and two saves of the work file): one per cent of the table, from 10 to 500
/// rows, so the bar moves by one per cent on a large table (on 10 000 rows it moved by five).
pub fn chunk_of(rows: usize) -> usize {
    (rows / 100).clamp(10, 500)
}
/// Answers kept for repeated queries: a table often names the same address many times, and an address the file does
/// not hold costs the engine far more than one it does (half a second against milliseconds on Serbia, 12.12.2026).
const REMEMBER: usize = 200_000;

/// One row's answer cells.
pub fn answer_of(idx: &Index, q: &str) -> Vec<String> {
    answer_cells(hit_of(idx, None, q).as_ref())
}

/// The record of a run, kept in the program's data folder: what to continue, and what was done.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Job {
    pub key: String,
    pub input: String,
    pub name: String,
    pub sheet: Option<String>,
    pub columns: Vec<usize>,
    pub country: String,
    pub rows: usize,
    pub done: usize,
    pub found: usize,
    pub check: usize,
    pub none: usize,
    /// Set when the output is written.
    pub output: Option<String>,
    pub seconds: f64,
    /// Seconds since 1970 of the last change.
    pub when: u64,
    /// The columns from the data layers written into the answer file.
    #[serde(default)]
    pub extras: crate::extras::Picks,
    /// How the lines of the input are read; the runs of before the choice had a first line of names.
    #[serde(default)]
    pub layout: crate::table::Layout,
    /// The columns hold coordinates: the run finds the nearest address of each point.
    #[serde(default)]
    pub points: bool,
}

#[derive(Serialize, Clone)]
pub struct Progress {
    pub done: usize,
    pub rows: usize,
    pub found: usize,
    pub check: usize,
    pub none: usize,
    pub per_second: f64,
}

/// The same table with the same choice of columns and country is the same job: its size, time of change, sheet,
/// columns and country make the key.
pub fn key_of(
    input: &Path,
    sheet: Option<&str>,
    columns: &[usize],
    country: &str,
    layout: crate::table::Layout,
    points: bool,
) -> String {
    let meta = std::fs::metadata(input).ok();
    let size = meta.as_ref().map(|m| m.len()).unwrap_or(0);
    let mtime = meta
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0);
    // the runs of before the choice keep their keys
    let read = if layout == Default::default() {
        String::new()
    } else {
        format!("\n{layout:?}")
    };
    let read = if points {
        format!("{read}\npoints")
    } else {
        read
    };
    let text = format!(
        "{}\n{size}\n{mtime}\n{}\n{columns:?}\n{country}{read}",
        input.display(),
        sheet.unwrap_or("")
    );
    let digest = Sha256::digest(text.as_bytes());
    digest.iter().take(8).map(|b| format!("{b:02x}")).collect()
}

pub fn jobs_folder(data: &Path) -> PathBuf {
    data.join("jobs")
}

fn job_file(data: &Path, key: &str) -> PathBuf {
    jobs_folder(data).join(format!("{key}.json"))
}

fn answers_file(data: &Path, key: &str) -> PathBuf {
    jobs_folder(data).join(format!("{key}.answers.jsonl"))
}

/// The engine's answers of a run, one line per distinct query (`{"q": …, "hit": …}`): gridpin-pro takes them
/// (`batch --answers`) instead of searching every row again for the rows to check, the layer columns and the address
/// ids. Kept with the run.
pub fn hits_file(data: &Path, key: &str) -> PathBuf {
    jobs_folder(data).join(format!("{key}.hits.jsonl"))
}

/// The answers of a run for gridpin-pro, when they were written for this sheet: a sheet changed after the run would
/// answer otherwise, and then gridpin-pro searches as before.
pub fn hits_for(data: &Path, key: &str, sheet: &Path) -> Option<PathBuf> {
    let f = hits_file(data, key);
    let written = std::fs::metadata(&f).ok()?.modified().ok()?;
    let changed = std::fs::metadata(sheet).ok()?.modified().ok()?;
    (written >= changed).then_some(f)
}

pub fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub fn save(data: &Path, job: &Job) -> Result<()> {
    std::fs::create_dir_all(jobs_folder(data))?;
    let tmp = job_file(data, &job.key).with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_vec_pretty(job)?)?;
    std::fs::rename(tmp, job_file(data, &job.key))?;
    Ok(())
}

pub fn load(data: &Path, key: &str) -> Option<Job> {
    serde_json::from_slice(&std::fs::read(job_file(data, key)).ok()?).ok()
}

/// Every recorded job, the newest first.
pub fn all(data: &Path) -> Vec<Job> {
    let mut v: Vec<Job> = std::fs::read_dir(jobs_folder(data))
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
        .filter_map(|e| serde_json::from_slice(&std::fs::read(e.path()).ok()?).ok())
        .collect();
    v.sort_by(|a: &Job, b: &Job| b.when.cmp(&a.when));
    v
}

pub fn discard(data: &Path, key: &str) {
    let _ = std::fs::remove_file(answers_file(data, key));
    let _ = std::fs::remove_file(job_file(data, key));
    let _ = std::fs::remove_file(hits_file(data, key));
    let _ = std::fs::remove_dir_all(jobs_folder(data).join(format!("{key}.review")));
    let _ = std::fs::remove_dir_all(jobs_folder(data).join(format!("{key}.report")));
}

/// Answers already written for a job: the rows done before a stop. A line cut short by a crash is dropped, and the
/// job continues from the last whole line.
fn written_answers(data: &Path, key: &str) -> Vec<Vec<String>> {
    let Ok(f) = std::fs::File::open(answers_file(data, key)) else {
        return Vec::new();
    };
    std::io::BufReader::new(f)
        .lines()
        .map_while(|l| l.ok())
        .map_while(|l| serde_json::from_str::<Vec<String>>(&l).ok())
        .collect()
}

/// Run or continue a job until it ends, is paused or cancelled; `tell` hears the progress after every chunk.
/// Returns the job as it stands.
pub fn go(
    data: &Path,
    table: &Table,
    idx: &Index,
    places: Option<&Index>,
    mut job: Job,
    flag: &AtomicU8,
    mut tell: impl FnMut(&Progress),
) -> Result<Job> {
    let mut answers = written_answers(data, &job.key);
    answers.truncate(job.rows);
    let (mut found, mut check, mut none) = (0, 0, 0);
    for a in &answers {
        match a.get(12).map(String::as_str) {
            Some("found") => found += 1,
            Some("check") => check += 1,
            _ => none += 1,
        }
    }
    // the answers file holds exactly the rows counted
    let file = answers_file(data, &job.key);
    std::fs::create_dir_all(jobs_folder(data))?;
    {
        let mut w = BufWriter::new(std::fs::File::create(&file)?);
        for a in &answers {
            serde_json::to_writer(&mut w, a)?;
            w.write_all(b"\n")?;
        }
    }
    let mut out = std::fs::OpenOptions::new().append(true).open(&file)?;
    // a run that starts over writes its answers anew; one that continues keeps the whole lines of the rows done (a
    // line cut short by a crash is dropped, as for the answers)
    let kept: Vec<u8> = if answers.is_empty() {
        Vec::new()
    } else {
        std::fs::read(hits_file(data, &job.key))
            .unwrap_or_default()
            .split(|b| *b == b'\n')
            .filter(|l| serde_json::from_slice::<serde_json::Value>(l).is_ok())
            .flat_map(|l| l.iter().copied().chain([b'\n']))
            .collect()
    };
    std::fs::write(hits_file(data, &job.key), &kept)?;
    let mut hits = std::fs::OpenOptions::new()
        .append(true)
        .open(hits_file(data, &job.key))?;
    let started = std::time::Instant::now();
    let before = job.seconds;
    let from = answers.len();
    let mut done = from;
    let mut remembered: std::collections::HashMap<String, Vec<String>> = Default::default();
    while done < job.rows {
        if flag.load(Ordering::Relaxed) != GO {
            break;
        }
        let end = (done + chunk_of(job.rows)).min(job.rows);
        let queries: Vec<String> = table.rows[done..end]
            .iter()
            .map(|r| {
                if job.points {
                    crate::points::query_of(r, &job.columns)
                } else {
                    query_of(r, &job.columns)
                }
            })
            .collect();
        let mut new: Vec<&String> = queries
            .iter()
            .filter(|q| !remembered.contains_key(*q))
            .collect();
        new.sort();
        new.dedup();
        let fresh: Vec<(String, Option<Hit>)> = new
            .par_iter()
            .map(|q| {
                let hit = if job.points {
                    crate::points::nearest(idx, q)
                } else {
                    hit_of(idx, places, q)
                };
                ((*q).clone(), hit)
            })
            .collect();
        let mut lines = Vec::new();
        for (q, h) in &fresh {
            serde_json::to_writer(&mut lines, &serde_json::json!({"q": q, "hit": h}))?;
            lines.push(b'\n');
        }
        hits.write_all(&lines)?;
        let answered: Vec<(String, Vec<String>)> = fresh
            .into_iter()
            .map(|(q, h)| {
                let cells = if job.points {
                    crate::points::cells(h.as_ref())
                } else {
                    answer_cells(h.as_ref())
                };
                (q, cells)
            })
            .collect();
        if remembered.len() + answered.len() > REMEMBER {
            remembered.clear();
        }
        remembered.extend(answered);
        let chunk: Vec<Vec<String>> = queries.iter().map(|q| remembered[q].clone()).collect();
        let mut buf = Vec::new();
        for a in &chunk {
            match a[12].as_str() {
                "found" => found += 1,
                "check" => check += 1,
                _ => none += 1,
            }
            serde_json::to_writer(&mut buf, a)?;
            buf.push(b'\n');
        }
        out.write_all(&buf)?;
        out.sync_data()?;
        done = end;
        job.done = done;
        (job.found, job.check, job.none) = (found, check, none);
        job.seconds = before + started.elapsed().as_secs_f64();
        job.when = now();
        save(data, &job)?;
        let ran = started.elapsed().as_secs_f64();
        tell(&Progress {
            done,
            rows: job.rows,
            found,
            check,
            none,
            per_second: if ran > 0.0 {
                (done - from) as f64 / ran
            } else {
                0.0
            },
        });
    }
    if done == job.rows && job.output.is_none() {
        let answers = written_answers(data, &job.key);
        let path = output_path(&table.path, &table.kind);
        write_output(table, &answers, &path, job.points)?;
        job.output = Some(path.display().to_string());
        job.when = now();
        save(data, &job)?;
        let _ = std::fs::remove_file(&file);
    }
    Ok(job)
}

/// The input's rows with the answer columns added, written to `path`.
pub fn write_output(
    table: &Table,
    answers: &[Vec<String>],
    path: &Path,
    points: bool,
) -> Result<()> {
    let header = answers::header_of(&table.header, points);
    let rows: Vec<Vec<String>> = table
        .rows
        .iter()
        .zip(answers)
        .map(|(row, a)| answers::row_of(table.header.len(), row, a))
        .collect();
    write_rows(&table.kind, &header, &rows, path)
}

/// Any header and rows, in the kind of the table. Written beside and then renamed: a failed write leaves the old file.
pub fn write_rows(kind: &Kind, header: &[String], rows: &[Vec<String>], path: &Path) -> Result<()> {
    let tmp = match kind {
        Kind::Csv { .. } => path.with_extension("tmp"),
        Kind::Book { .. } => path.with_extension("tmp.xlsx"),
    };
    answers::write(kind, header, rows, std::fs::File::create(&tmp)?)?;
    std::fs::rename(&tmp, path).context("cannot save the result")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A real run on the Serbia sheet of this checkout, when it is there (`code/data/rs.bin`): pause after the first
    /// chunk, continue, and the output equals one uninterrupted run. Skipped without the sheet.
    #[test]
    fn the_progress_moves_by_one_per_cent_of_a_large_table() {
        assert_eq!(chunk_of(10_000), 100);
        assert_eq!(chunk_of(1_200), 12);
        assert_eq!(chunk_of(30), 10, "a small table is not reported row by row");
        assert_eq!(
            chunk_of(5_000_000),
            500,
            "nor a huge one in steps of 50 000 rows"
        );
    }

    #[test]
    fn a_paused_run_continues_from_the_same_row_and_writes_what_one_run_writes() {
        // the sheet of this checkout, or of the checkout named by GRIDPIN_TEST_DATA (a worktree has no `code/data`)
        let sheet = std::env::var_os("GRIDPIN_TEST_DATA")
            .map(PathBuf::from)
            .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../data"))
            .join("rs.bin");
        if !sheet.is_file() {
            eprintln!("skipped: no {}", sheet.display());
            return;
        }
        let idx = Index::open(&sheet).unwrap();
        let dir = std::env::temp_dir().join(format!("gp-desktop-run-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let input = dir.join("shops.csv");
        let mut text = String::from("name;street;city\n");
        for i in 0..1200 {
            let street = [
                "Knez Mihailova 5",
                "Bulevar oslobođenja 10",
                "Nepostojeća ulica 999",
            ][i % 3];
            text.push_str(&format!(
                "shop {i};{street};{}\n",
                ["Beograd", "Novi Sad", "Novi Sad"][i % 3]
            ));
        }
        std::fs::write(&input, text).unwrap();
        let table = crate::table::open(&input, None).unwrap();
        let columns = vec![1, 2];
        let fresh = |_data: &Path| Job {
            key: key_of(&input, None, &columns, "rs", Default::default(), false),
            input: input.display().to_string(),
            name: "shops.csv".into(),
            sheet: None,
            columns: columns.clone(),
            country: "rs".into(),
            rows: table.rows.len(),
            done: 0,
            found: 0,
            check: 0,
            none: 0,
            output: None,
            seconds: 0.0,
            when: now(),
            extras: Default::default(),
            layout: Default::default(),
            points: false,
        };

        // stopped after the first chunk
        let data_a = dir.join("a");
        let flag = AtomicU8::new(GO);
        let job = go(&data_a, &table, &idx, None, fresh(&data_a), &flag, |p| {
            if p.done >= chunk_of(1200) {
                flag.store(PAUSE, Ordering::Relaxed);
            }
        })
        .unwrap();
        assert_eq!(job.done, chunk_of(1200));
        assert!(job.output.is_none());
        // a line of the answers for gridpin-pro cut short by a crash is dropped when the run continues
        {
            use std::io::Write as _;
            let mut f = std::fs::OpenOptions::new()
                .append(true)
                .open(hits_file(&data_a, &job.key))
                .unwrap();
            f.write_all(br#"{"q":"cut sh"#).unwrap();
        }
        // continued from the record, as the program does after a restart
        let again = load(&data_a, &job.key).unwrap();
        flag.store(GO, Ordering::Relaxed);
        let mut first = None;
        let job = go(&data_a, &table, &idx, None, again, &flag, |p| {
            first.get_or_insert(p.done);
        })
        .unwrap();
        assert_eq!(
            first,
            Some(2 * chunk_of(1200)),
            "the second run starts after the rows done"
        );
        let out_a = std::fs::read_to_string(job.output.as_ref().unwrap()).unwrap();
        std::fs::remove_file(job.output.as_ref().unwrap()).unwrap();

        // one run without a stop
        let data_b = dir.join("b");
        let flag = AtomicU8::new(GO);
        let one = go(&data_b, &table, &idx, None, fresh(&data_b), &flag, |_| {}).unwrap();
        let out_b = std::fs::read_to_string(one.output.as_ref().unwrap()).unwrap();
        assert_eq!(out_a, out_b);
        // the answers gridpin-pro is given: every query of the table once, as the engine answers it, whole lines only,
        // the same after a stop as without one; kept after the run
        let hits = |data: &Path, key: &str| -> std::collections::BTreeMap<String, String> {
            let text = std::fs::read_to_string(hits_file(data, key)).unwrap();
            let mut m = std::collections::BTreeMap::new();
            for l in text.lines() {
                let v: serde_json::Value = serde_json::from_str(l).expect("a whole JSON line");
                m.insert(v["q"].as_str().unwrap().to_string(), v["hit"].to_string());
            }
            m
        };
        let (a, b) = (hits(&data_a, &job.key), hits(&data_b, &one.key));
        assert_eq!(a, b);
        let queries: std::collections::BTreeSet<String> =
            table.rows.iter().map(|r| query_of(r, &columns)).collect();
        assert_eq!(
            a.keys().cloned().collect::<std::collections::BTreeSet<_>>(),
            queries
        );
        for (q, h) in &a {
            assert_eq!(
                *h,
                serde_json::to_value(hit_of(&idx, None, q))
                    .unwrap()
                    .to_string(),
                "{q}"
            );
        }
        assert!(
            a.values().any(|h| h == "null"),
            "a query with no answer is written as null"
        );
        assert_eq!(
            hits_for(&data_b, &one.key, &sheet),
            Some(hits_file(&data_b, &one.key))
        );
        discard(&data_b, &one.key);
        assert!(
            !hits_file(&data_b, &one.key).exists(),
            "a run taken off the list takes its answers"
        );
        assert_eq!((one.found + one.check + one.none), 1200);
        assert!(one.found >= 400, "found {}", one.found);
        assert!(out_b
            .lines()
            .next()
            .unwrap()
            .ends_with(";gp_verdict;gp_reason"));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
