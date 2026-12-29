//! GridPin Desktop: the commands the window calls. The window is HTML (`../ui`); everything that touches files, the
//! engine or the network is here. Nothing goes out of the computer unless the person pressed Download or Check for
//! updates, or Check the key and Download in the subscription screen: the only network calls
//! are `countries::start` (curl), `check_updates` and the `paid` module.

pub mod analysis;
pub mod answers;
pub mod compare;
pub mod countries;
pub mod extras;
pub mod look;
pub mod map;
pub mod paid;
pub mod places;
pub mod points;
pub mod pro;
pub mod report;
pub mod review;
pub mod run;
pub mod table;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Child;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, Mutex};

use gridpin::query::Index;
use serde::Serialize;
use tauri::ipc::Channel;
use tauri::{Manager, State};

pub struct App {
    data: PathBuf,
    table: Mutex<Option<Arc<table::Table>>>,
    index: Mutex<Option<(String, Arc<Index>)>>,
    /// The place names of the country of `index`, when they are on this computer.
    places: Mutex<Option<(String, Option<Arc<Index>>)>>,
    download: Mutex<Option<(String, Child)>>,
    paused_download: AtomicU8,
    flag: Arc<AtomicU8>,
    paid_flag: AtomicU8,
    /// The process id of a running gridpin-pro writing a review page, to stop it.
    /// The gridpin-pro programs the window waits for (adding columns and finding the rows to check may run together).
    review_pid: Mutex<Vec<u32>>,
}

type Answer<T> = Result<T, String>;

fn text(e: anyhow::Error) -> String {
    format!("{e:#}")
}

fn own_files(data: &Path) -> BTreeMap<String, String> {
    std::fs::read(data.join("own.json"))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

/// The date of the data of each country file, read from its passport when the file is first opened.
fn dates(data: &Path) -> BTreeMap<String, String> {
    std::fs::read(data.join("dates.json"))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

fn note_date(data: &Path, code: &str, idx: &Index) {
    if let Some(d) = look::data_date(idx) {
        let mut all = dates(data);
        if all.get(code) != Some(&d) {
            all.insert(code.to_string(), d);
            let _ = std::fs::write(
                data.join("dates.json"),
                serde_json::to_vec_pretty(&all).unwrap(),
            );
        }
    }
}

#[derive(Serialize)]
pub struct Overview {
    release: String,
    countries: Vec<countries::Country>,
    jobs: Vec<run::Job>,
    used_bytes: u64,
    today: i64,
    dates: BTreeMap<String, String>,
    /// Stopped downloads: how many and how many bytes.
    leftovers: Leftovers,
}

#[tauri::command]
fn overview(app: State<'_, App>) -> Overview {
    let countries = countries::list(&app.data, &own_files(&app.data));
    // the file that answers for the country is counted: the person's own or paid one, else the free one
    let used_bytes = countries
        .iter()
        .filter_map(|c| match &c.own {
            Some(p) => std::fs::metadata(p).ok().map(|m| m.len()),
            None => c.here.then_some(c.size),
        })
        .sum();
    Overview {
        release: countries::release().to_string(),
        countries,
        jobs: run::all(&app.data),
        used_bytes,
        today: countries::today_days(),
        dates: dates(&app.data),
        leftovers: leftovers(&app.data),
    }
}

#[tauri::command(async)]
fn open_table(
    app: State<'_, App>,
    path: String,
    sheet: Option<String>,
    layout: Option<table::Layout>,
) -> Answer<points::Opened> {
    let t = table::open_as(Path::new(&path), sheet.as_deref(), layout).map_err(text)?;
    if t.rows.is_empty() {
        return Err("There are no rows under the first line of this table.".into());
    }
    let opened = points::opened(&t, |code| countries::sheet(code).is_ok());
    *app.table.lock().unwrap() = Some(Arc::new(t));
    Ok(opened)
}

/// Write the pasted addresses to the file the person named; it is then opened as any other table.
#[tauri::command(async)]
fn save_pasted(path: String, text: String) -> Answer<table::Layout> {
    table::save_pasted(Path::new(&path), &text).map_err(|e| format!("{e:#}"))
}

/// The file that answers for a country: the person's own or paid file when there is one, else the release file.
fn sheet_path_of(app: &App, code: &str) -> Answer<PathBuf> {
    let s = countries::sheet(code).map_err(text)?;
    let own = own_files(&app.data);
    let path = match own.get(code).filter(|p| Path::new(p).is_file()) {
        Some(p) => PathBuf::from(p),
        None => countries::file_of(&app.data, s),
    };
    if !path.is_file() {
        return Err(format!("{} is not downloaded yet.", s.name));
    }
    Ok(path)
}

fn index_of(app: &App, code: &str) -> Answer<Arc<Index>> {
    if let Some((c, idx)) = app.index.lock().unwrap().as_ref() {
        if c == code {
            return Ok(idx.clone());
        }
    }
    let path = sheet_path_of(app, code)?;
    let idx = Arc::new(Index::open(&path).map_err(text)?);
    note_date(&app.data, code, &idx);
    *app.index.lock().unwrap() = Some((code.to_string(), idx.clone()));
    Ok(idx)
}

/// The place names of a country, opened once while they stay on this computer.
fn places_of(app: &App, code: &str) -> Option<Arc<Index>> {
    if let Some((c, p)) = app.places.lock().unwrap().as_ref() {
        if c == code {
            return p.clone();
        }
    }
    let p = places::here(&app.data, code)
        .and_then(|f| Index::open_poi(&f).ok())
        .map(Arc::new);
    *app.places.lock().unwrap() = Some((code.to_string(), p.clone()));
    p
}

#[derive(Serialize, Clone)]
#[serde(tag = "event")]
pub enum Download {
    Got { got: u64, total: u64 },
    Done,
    Paused { got: u64 },
}

#[tauri::command(async)]
fn download(app: State<'_, App>, code: String, on: Channel<Download>) -> Answer<()> {
    let s = countries::sheet(&code).map_err(text)?;
    let Some(path) = fetch(&app, &code, s, &on)? else {
        return Ok(());
    };
    if let Ok(idx) = Index::open(&path) {
        note_date(&app.data, &code, &idx);
    }
    let _ = on.send(Download::Done);
    Ok(())
}

/// The free place names of a country, downloaded and checked like its sheet.
#[tauri::command(async)]
fn download_places(app: State<'_, App>, code: String, on: Channel<Download>) -> Answer<()> {
    let s = places::sheet(&code).ok_or("other:This country has no place names in this release.")?;
    if fetch(&app, &format!("{code}:places"), &s, &on)?.is_some() {
        *app.places.lock().unwrap() = None;
        let _ = on.send(Download::Done);
    }
    Ok(())
}

#[tauri::command(async)]
fn remove_places(app: State<'_, App>, code: String) -> u64 {
    *app.places.lock().unwrap() = None;
    places::remove(&app.data, &code)
}

/// Download one file of the release into the country folder, telling the bytes as they come; `None` when paused.
fn fetch(
    app: &App,
    key: &str,
    s: &gridpin::sheets::Sheet,
    on: &Channel<Download>,
) -> Answer<Option<PathBuf>> {
    let code = key.to_string();
    let part = countries::part_of(&app.data, s);
    let have = std::fs::metadata(&part).map(|m| m.len()).unwrap_or(0);
    if have < s.size {
        let child = countries::start(&app.data, s).map_err(text)?;
        app.paused_download.store(0, Ordering::Relaxed);
        *app.download.lock().unwrap() = Some((code.clone(), child));
        loop {
            std::thread::sleep(std::time::Duration::from_millis(250));
            let got = std::fs::metadata(&part).map(|m| m.len()).unwrap_or(0);
            let _ = on.send(Download::Got { got, total: s.size });
            let mut slot = app.download.lock().unwrap();
            let Some((_, child)) = slot.as_mut() else {
                break;
            };
            if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
                let mut err = String::new();
                if let Some(mut e) = child.stderr.take() {
                    use std::io::Read;
                    let _ = e.read_to_string(&mut err);
                }
                *slot = None;
                drop(slot);
                if app.paused_download.load(Ordering::Relaxed) == 1 {
                    let _ = on.send(Download::Paused { got });
                    return Ok(None);
                }
                if !status.success() {
                    return Err(format!("offline:{got}:{}", err.trim()));
                }
                break;
            }
        }
    }
    countries::finish(&app.data, s).map(Some).map_err(text)
}

/// Pause keeps the part of the file already here; Cancel removes it.
#[tauri::command]
fn stop_download(app: State<'_, App>, keep: bool) {
    app.paused_download.store(1, Ordering::Relaxed);
    if let Some((code, child)) = app.download.lock().unwrap().as_mut() {
        let _ = child.kill();
        if !keep {
            let _ = child.wait();
            if let Ok(s) = countries::sheet(code) {
                let _ = std::fs::remove_file(countries::part_of(&app.data, s));
            }
        }
    }
}

/// The stopped downloads on this computer: of the free files in the folder of any release (one of an older release can never
/// go on), of the paid editions, and what a broken unpacking of the Pro tools left.
fn unfinished(data: &Path) -> Vec<PathBuf> {
    let files = |p: &Path| -> Vec<PathBuf> {
        std::fs::read_dir(p)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .collect()
    };
    let mut v = files(&paid::folder(data));
    for release in files(&data.join("countries")) {
        v.extend(files(&release));
    }
    v.retain(|p| p.is_file() && p.extension().is_some_and(|e| e == "part" || e == "piece"));
    let incoming = data.join("pro").join("incoming");
    if incoming.is_dir() {
        v.push(incoming);
    }
    v
}

#[derive(Serialize, Debug, PartialEq)]
pub struct Leftovers {
    files: usize,
    bytes: u64,
}

fn size_of(p: &Path) -> u64 {
    if p.is_dir() {
        dir_size(p)
    } else {
        std::fs::metadata(p).map_or(0, |m| m.len())
    }
}

pub fn leftovers(data: &Path) -> Leftovers {
    let v = unfinished(data);
    Leftovers {
        files: v.len(),
        bytes: v.iter().map(|p| size_of(p)).sum(),
    }
}

/// Delete stopped downloads: the one of the file named, or all of them.
pub fn discard(data: &Path, file: Option<&str>) -> std::io::Result<()> {
    for p in unfinished(data) {
        let name = p.file_name().unwrap_or_default().to_string_lossy();
        if file.is_some_and(|f| name != format!("{f}.part") && name != format!("{f}.piece")) {
            continue;
        }
        if p.is_dir() {
            std::fs::remove_dir_all(&p)?;
        } else {
            std::fs::remove_file(&p)?;
        }
    }
    Ok(())
}

#[tauri::command(async)]
fn discard_download(app: State<'_, App>, file: Option<String>) -> Answer<()> {
    if app.download.lock().unwrap().is_some() {
        return Err("A download is going on. Pause it first.".into());
    }
    discard(&app.data, file.as_deref()).map_err(|e| e.to_string())
}

/// Take a country off this computer: the release file and a stopped download of it, a paid edition the
/// window fetched, and the country's data layers. A file the person opened from a disk is only forgotten, never deleted:
/// it is theirs. Returns the bytes freed.
pub fn remove_country_files(data: &Path, code: &str) -> anyhow::Result<u64> {
    let s = countries::sheet(code)?;
    // the place names of a country go with it: without the sheet nothing reads them
    let mut freed = places::remove(data, code);
    let mut gone = |p: &Path| {
        if let Ok(m) = std::fs::metadata(p) {
            if std::fs::remove_file(p).is_ok() {
                freed += m.len();
            }
        }
    };
    gone(&countries::file_of(data, s));
    gone(&countries::part_of(data, s));
    let mut own = own_files(data);
    if let Some(p) = own.remove(code) {
        let p = PathBuf::from(p);
        if p.parent() == Some(paid::folder(data).as_path()) {
            gone(&p);
        }
        std::fs::write(data.join("own.json"), serde_json::to_vec_pretty(&own)?)?;
    }
    for e in std::fs::read_dir(paid::folder(data))
        .into_iter()
        .flatten()
        .flatten()
    {
        let n = e.file_name().to_string_lossy().into_owned();
        let base = n.trim_end_matches(".piece").trim_end_matches(".part");
        if paid::code_of(base).as_deref() == Some(code) {
            gone(&e.path());
        }
    }
    let layers = pro::layers_dir(data, code);
    if layers.is_dir() {
        freed += dir_size(&layers);
        std::fs::remove_dir_all(&layers)?;
    }
    Ok(freed)
}

fn dir_size(p: &Path) -> u64 {
    std::fs::read_dir(p)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| match e.file_type() {
            Ok(t) if t.is_dir() => dir_size(&e.path()),
            _ => e.metadata().map(|m| m.len()).unwrap_or(0),
        })
        .sum()
}

#[tauri::command(async)]
fn remove_country(app: State<'_, App>, code: String) -> Answer<u64> {
    let mut cached = app.index.lock().unwrap();
    if cached.as_ref().is_some_and(|(c, _)| *c == code) {
        *cached = None;
    }
    drop(cached);
    *app.places.lock().unwrap() = None;
    remove_country_files(&app.data, &code).map_err(text)
}

/// A country file brought on a disk, or a fresh paid one: the engine must open it, and its passport names the country.
#[tauri::command(async)]
fn open_country_file(app: State<'_, App>, path: String) -> Answer<String> {
    let idx = Index::open(Path::new(&path))
        .map_err(|_| "This is not a GridPin country file.".to_string())?;
    let code = idx
        .meta()
        .iter()
        .find(|(k, _)| k == "country")
        .map(|(_, v)| v.to_ascii_lowercase())
        .filter(|c| countries::sheet(c).is_ok())
        .ok_or("This file does not say which country it is for.")?;
    if idx
        .meta()
        .iter()
        .any(|(k, v)| k == "layer" && v != "addresses")
    {
        return Err("This is a layer of places, not the address file of a country.".into());
    }
    let mut own = own_files(&app.data);
    own.insert(code.clone(), path);
    std::fs::create_dir_all(&app.data).map_err(|e| e.to_string())?;
    std::fs::write(
        app.data.join("own.json"),
        serde_json::to_vec_pretty(&own).unwrap(),
    )
    .map_err(|e| e.to_string())?;
    note_date(&app.data, &code, &idx);
    *app.index.lock().unwrap() = Some((code.clone(), Arc::new(idx)));
    Ok(code)
}

/// The first rows with the columns chosen, at once and without the sheet: the person sees them before any answer.
/// Open the answer file of a run in the program the computer opens it with. The path comes from the record of the run,
/// never from the page: the window's own scope for opening paths is empty, so "Open the result" did nothing.
#[tauri::command]
fn open_output(app: tauri::AppHandle, state: State<'_, App>, key: String) -> Answer<()> {
    use tauri_plugin_opener::OpenerExt;
    let job = run::load(&state.data, &key).ok_or("This run is not recorded.")?;
    let out = job.output.ok_or("This run has not ended.")?;
    if !Path::new(&out).is_file() {
        return Err("The answer file is no longer there: it was moved or deleted.".into());
    }
    app.opener()
        .open_path(&out, None::<&str>)
        .map_err(|e| e.to_string())
}

/// The earlier results of a run's table, and the comparison made last, if it was of this run.
#[derive(Serialize)]
pub struct CompareView {
    earlier: Vec<compare::Earlier>,
    made: Option<compare::Made>,
}

#[tauri::command(async)]
fn compare_open(app: State<'_, App>, key: String) -> Answer<CompareView> {
    let job = run::load(&app.data, &key).ok_or("This run is no longer here.")?;
    Ok(CompareView {
        earlier: compare::earlier(&job),
        made: compare::kept(&key),
    })
}

/// What changed since an earlier result (gridpin-pro `compare`), the rows matched by address or by a column.
#[tauri::command(async)]
fn compare_make(
    app: State<'_, App>,
    key: String,
    path: String,
    by: Option<String>,
) -> Answer<compare::Made> {
    let job = run::load(&app.data, &key).ok_or("This run is no longer here.")?;
    compare::make(&app.data, &job, Path::new(&path), by.as_deref()).map_err(|e| format!("{e:#}"))
}

#[derive(Serialize)]
pub struct ComparePage {
    total: usize,
    rows: Vec<compare::Change>,
}

#[tauri::command(async)]
fn compare_rows(key: String, kind: String, page: usize) -> Answer<ComparePage> {
    let (total, rows) = compare::page(&key, &kind, page).map_err(text)?;
    Ok(ComparePage { total, rows })
}

#[tauri::command(async)]
fn compare_save(app: State<'_, App>, key: String) -> Answer<String> {
    let job = run::load(&app.data, &key).ok_or("This run is no longer here.")?;
    Ok(compare::save(&job).map_err(text)?.display().to_string())
}

/// Write the page about the health of a run's table (gridpin-pro `audit`) and open it in the browser.
#[tauri::command(async)]
fn table_report(
    app: tauri::AppHandle,
    state: State<'_, App>,
    key: String,
    picture: Option<String>,
) -> Answer<()> {
    use tauri_plugin_opener::OpenerExt;
    let job = run::load(&state.data, &key).ok_or("other:This run is no longer here.")?;
    let sheet = sheet_path_of(&state, &job.country).map_err(|e| format!("other:{e}"))?;
    let t = table::open_as(
        Path::new(&job.input),
        job.sheet.as_deref(),
        Some(job.layout),
    )
    .map_err(|e| format!("other:The table cannot be read again ({e:#})."))?;
    let page =
        report::make(&state.data, &sheet, &job, &t, |c| c).map_err(|e| format!("other:{e:#}"))?;
    if let Some(p) = &picture {
        // the page is whole without the map; a map that does not fit it is left out
        let _ = report::add_map(&page, p, job.none);
    }
    app.opener()
        .open_path(page.display().to_string(), None::<&str>)
        .map_err(|e| format!("other:{e}"))
}

#[tauri::command]
fn trial_rows(app: State<'_, App>, columns: Vec<usize>, points: bool) -> Answer<Vec<String>> {
    let t = app.table.lock().unwrap();
    let t = t.as_ref().ok_or("No table is open.")?;
    Ok(t.rows
        .iter()
        .take(TRIAL_ROWS)
        .map(|r| {
            if points {
                points::query_of(r, &columns)
            } else {
                table::query_of(r, &columns)
            }
        })
        .collect())
}

/// The answer of one first row: the window asks for each row on its own, so the answers come in as they are found.
#[tauri::command(async)]
fn trial_row(
    app: State<'_, App>,
    code: String,
    query: String,
    points: bool,
) -> Answer<look::TrialRow> {
    let idx = index_of(&app, &code)?;
    let pl = places_of(&app, &code);
    Ok(look::trial(&idx, pl.as_deref(), &query, points))
}

/// How many first rows the Columns step shows.
const TRIAL_ROWS: usize = 20;

#[tauri::command(async)]
fn geocode(
    app: State<'_, App>,
    code: String,
    columns: Vec<usize>,
    points: bool,
    on: Channel<run::Progress>,
) -> Answer<run::Job> {
    let idx = index_of(&app, &code)?;
    let pl = places_of(&app, &code);
    let t = app
        .table
        .lock()
        .unwrap()
        .clone()
        .ok_or("No table is open.")?;
    let sheet = match &t.kind {
        table::Kind::Book { sheet, .. } => Some(sheet.clone()),
        table::Kind::Csv { .. } => None,
    };
    let key = run::key_of(&t.path, sheet.as_deref(), &columns, &code, t.layout, points);
    let job = match run::load(&app.data, &key) {
        Some(j) if j.output.is_none() && j.rows == t.rows.len() => j,
        _ => run::Job {
            key,
            input: t.path.display().to_string(),
            name: t
                .path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
            sheet,
            columns,
            country: code,
            rows: t.rows.len(),
            done: 0,
            found: 0,
            check: 0,
            none: 0,
            output: None,
            seconds: 0.0,
            when: run::now(),
            extras: Default::default(),
            layout: t.layout,
            points,
        },
    };
    app.flag.store(run::GO, Ordering::Relaxed);
    let job = run::go(&app.data, &t, &idx, pl.as_deref(), job, &app.flag, |p| {
        let _ = on.send(p.clone());
    })
    .map_err(text)?;
    if app.flag.load(Ordering::Relaxed) == run::CANCEL {
        run::discard(&app.data, &job.key);
    } else if job.output.is_some() {
        // one line per table file: the earlier runs of this file leave the list; their answer files
        // stay where they were written
        for k in older_runs(&run::all(&app.data), &job) {
            run::discard(&app.data, &k);
        }
    }
    Ok(job)
}

/// The other runs of the same table file (same file, same sheet) as `job`.
pub fn older_runs(all: &[run::Job], job: &run::Job) -> Vec<String> {
    all.iter()
        .filter(|j| j.key != job.key && j.input == job.input && j.sheet == job.sheet)
        .map(|j| j.key.clone())
        .collect()
}

#[tauri::command]
fn stop_run(app: State<'_, App>, cancel: bool) {
    app.flag.store(
        if cancel { run::CANCEL } else { run::PAUSE },
        Ordering::Relaxed,
    );
}

#[tauri::command]
fn discard_job(app: State<'_, App>, key: String) {
    run::discard(&app.data, &key);
}

/// The rows of a finished job for the result screen: the input query and its 14 answer cells, read back from the
/// output file is not needed — the window keeps the trial; this returns the rows to check and not found, up to 200.
#[derive(Serialize)]
pub struct Rows {
    rows: Vec<(usize, String, Vec<String>)>,
    /// All the rows with this verdict; `rows` holds one page of them.
    total: usize,
}

/// Rows a page of the result list.
const PAGE: usize = 20;

#[tauri::command(async)]
fn result_rows(
    app: State<'_, App>,
    key: String,
    verdict: String,
    page: Option<usize>,
) -> Answer<Rows> {
    let job = run::load(&app.data, &key).ok_or("This run is not recorded.")?;
    let out = job.output.clone().ok_or("This run has not ended.")?;
    let t = table::open(Path::new(&out), job.sheet.as_deref()).map_err(text)?;
    let all = answers::answer_rows(&t.header, &t.rows, &job.columns, &verdict);
    let from = page.unwrap_or(1).max(1).saturating_sub(1) * PAGE;
    Ok(Rows {
        total: all.len(),
        rows: all.into_iter().skip(from).take(PAGE).collect(),
    })
}

/// The Analysis step: one page of the answer file under the filters, search and sort, with the statistics of each
/// column.
#[tauri::command(async)]
fn analysis_view(
    app: State<'_, App>,
    key: String,
    query: analysis::Query,
) -> Answer<analysis::View> {
    let job = run::load(&app.data, &key).ok_or("This run is not recorded.")?;
    let out = job.output.clone().ok_or("This run has not ended.")?;
    analysis::view(Path::new(&out), job.sheet.as_deref(), &query).map_err(text)
}

/// The Map step: the rows of a run that have a point, packed (`map::points`).
#[tauri::command(async)]
fn map_points(
    app: State<'_, App>,
    key: String,
    query: Option<analysis::Query>,
) -> Answer<tauri::ipc::Response> {
    let job = run::load(&app.data, &key).ok_or("This run is not recorded.")?;
    let out = job.output.clone().ok_or("This run has not ended.")?;
    let (t, _) = analysis::load(Path::new(&out), job.sheet.as_deref()).map_err(text)?;
    let only = query.map(|q| analysis::rows_left(&t, &q));
    Ok(tauri::ipc::Response::new(map::points(
        &t.header,
        &t.rows,
        only.as_deref(),
    )))
}

#[tauri::command(async)]
fn map_row(app: State<'_, App>, key: String, row: usize) -> Answer<answers::MapRow> {
    let job = run::load(&app.data, &key).ok_or("This run is not recorded.")?;
    let out = job.output.clone().ok_or("This run has not ended.")?;
    let (t, _) = analysis::load(Path::new(&out), job.sheet.as_deref()).map_err(text)?;
    answers::map_row_of(&t.header, &t.rows, &job.columns, row)
        .ok_or_else(|| "The file has no such row.".into())
}

/// One address asked without a table (`look`).
#[tauri::command(async)]
fn look_address(app: State<'_, App>, code: String, text: String) -> Answer<Vec<look::Look>> {
    let idx = index_of(&app, &code)?;
    let pl = places_of(&app, &code);
    Ok(std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        look::by_address(&idx, pl.as_deref(), &text)
    }))
    .unwrap_or_default())
}

/// The addresses nearest to a point of the map.
#[tauri::command(async)]
fn look_point(app: State<'_, App>, code: String, lat: f64, lon: f64) -> Answer<Vec<look::Look>> {
    look::by_point(&*index_of(&app, &code)?, lat, lon)
}

/// Walk the country once and say its towns; the tiles are quick after it.
#[tauri::command(async)]
fn map_ground(app: State<'_, App>, code: String) -> Answer<Vec<map::Town>> {
    let idx = index_of(&app, &code)?;
    Ok(map::ground(&code, &idx).towns.clone())
}

#[tauri::command(async)]
fn map_tile(
    app: State<'_, App>,
    code: String,
    z: u32,
    x: u32,
    y: u32,
) -> Answer<tauri::ipc::Response> {
    map::known(z, x, y)?;
    let idx = index_of(&app, &code)?;
    let counts = map::ground(&code, &idx).density(&idx, z, x, y);
    Ok(tauri::ipc::Response::new(map::bytes(&counts)))
}

#[tauri::command(async)]
fn map_houses(app: State<'_, App>, code: String, x: u32, y: u32) -> Answer<map::Houses> {
    map::known(map::HOUSE_ZOOM, x, y)?;
    let idx = index_of(&app, &code)?;
    Ok(map::ground(&code, &idx).houses(&idx, x, y))
}

/// What Check for updates found, in the order the person meets it: a newer version of the
/// program first (it brings its country files); if none, countries of this computer whose paid data is newer than the
/// data of their file here; if none, nothing to do.
#[derive(Serialize)]
pub struct Update {
    newest: String,
    this: String,
    newer: bool,
    paid: Vec<Fresher>,
    /// The list of paid editions was read; without it nothing is said about paid data.
    editions: bool,
}

#[derive(Serialize)]
pub struct Fresher {
    code: String,
    name: String,
    yours: String,
    paid: String,
    label: String,
}

/// One GET with the system curl; nothing else goes out.
fn get(url: &str) -> Answer<Vec<u8>> {
    let mut cmd = std::process::Command::new("curl");
    cmd.args([
        "-fsSL",
        "--max-time",
        "15",
        "-H",
        "Accept: application/json",
        "-A",
        "gridpin-desktop",
    ]);
    if !url.starts_with("file://") {
        cmd.args(["--proto", "=https"]);
    }
    cmd.arg(url);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let out = cmd.output().map_err(|e| format!("cannot run curl ({e})"))?;
    if !out.status.success() {
        return Err("No internet connection, or the site did not answer. Try again later.".into());
    }
    Ok(out.stdout)
}

#[tauri::command(async)]
fn check_updates(app: State<'_, App>) -> Answer<Update> {
    let release: serde_json::Value = serde_json::from_slice(&get(
        "https://api.github.com/repos/gridpin/desktop/releases/latest",
    )?)
    .map_err(|_| "The answer could not be read.")?;
    let newest = release
        .get("tag_name")
        .and_then(|r| r.as_str())
        .unwrap_or("")
        .to_string();
    let this = env!("CARGO_PKG_VERSION").to_string();
    let newer = newer(&newest, &this);
    let mut paid = Vec::new();
    let mut known_editions = false;
    if !newer {
        let url = std::env::var("GRIDPIN_EDITIONS_URL")
            .unwrap_or_else(|_| "https://gridpin.dev/editions.json".into());
        // The list of editions is a help, not the answer: without it (not published yet, or the site did not
        // answer) the window still says whether a newer version is out, and names no fresher edition.
        let editions: serde_json::Value = get(&url)
            .ok()
            .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
            .unwrap_or_default();
        known_editions = editions.is_object();
        let known = dates(&app.data);
        for c in countries::list(&app.data, &own_files(&app.data))
            .into_iter()
            .filter(|c| c.here || c.own.is_some())
        {
            let Some(yours) = known.get(&c.code) else {
                continue;
            };
            let Some(p) = editions
                .pointer(&format!("/countries/{}/paid_data", c.code))
                .and_then(|p| p.as_str())
            else {
                continue;
            };
            let label = editions
                .pointer(&format!("/countries/{}/paid_label", c.code))
                .and_then(|l| l.as_str())
                .unwrap_or("")
                .to_string();
            if p > yours.as_str() {
                paid.push(Fresher {
                    code: c.code,
                    name: c.name,
                    yours: yours.clone(),
                    paid: p.to_string(),
                    label,
                });
            }
        }
    }
    Ok(Update {
        newest,
        this,
        newer,
        paid,
        editions: known_editions,
    })
}

// ---------------- the subscription ----------------

#[derive(Serialize)]
pub struct PaidFile {
    name: String,
    code: String,
    country: String,
    size: u64,
    version: Option<String>,
    here: bool,
    have: u64,
}

#[derive(Serialize)]
pub struct SubscriptionView {
    /// A key is kept in the password store.
    key: bool,
    plan: Option<String>,
    paid_until: Option<String>,
    countries: Vec<String>,
    tools: bool,
    test: bool,
    checked: Option<i64>,
    files: Vec<PaidFile>,
    /// The Pro tools of this subscription.
    pro: ProView,
}

#[derive(Serialize, Default)]
pub struct ProView {
    /// The subscription offers the program for this computer (its label).
    offered: Option<String>,
    /// Bytes to download for it: the archive, its checksums and signature, and the licence.
    offered_size: u64,
    /// The EULA version to accept on the order page before anything is offered.
    eula: Option<String>,
    /// The version unpacked here, if any.
    installed: Option<String>,
    layers: Vec<LayersFile>,
}

#[derive(Serialize)]
pub struct LayersFile {
    name: String,
    /// The worker's words: "Data layers — Serbia".
    label: String,
    code: String,
    size: u64,
    here: bool,
}

fn pro_view(data: &Path, s: Option<&paid::Subscription>) -> ProView {
    let mut v = ProView {
        installed: pro::installed(data).map(|i| i.version),
        ..Default::default()
    };
    if let Some(s) = s {
        v.eula = s.eula.clone();
        if let Some((a, sums, sig, lic)) = pro::offered(s) {
            v.offered = Some(a.label.clone());
            v.offered_size = a.size + sums.size + sig.size + lic.size;
        }
        v.layers = s
            .software
            .iter()
            .filter_map(|f| {
                let code = pro::layers_country(&f.name)?;
                Some(LayersFile {
                    here: pro::layers_of(data, &code).is_some(),
                    name: f.name.clone(),
                    label: f.label.clone(),
                    code,
                    size: f.size,
                })
            })
            .collect();
    }
    v
}

fn view(data: &Path, key: bool, s: Option<&paid::Subscription>) -> SubscriptionView {
    let best = s.and_then(|s| s.best());
    SubscriptionView {
        key,
        plan: best.map(|p| p.plan.clone()),
        paid_until: best.and_then(|p| p.paid_until.clone()),
        countries: best.map(|p| p.countries.clone()).unwrap_or_default(),
        tools: s.is_some_and(|s| s.has_tools()),
        test: s.is_some_and(|s| s.test),
        checked: s.map(|s| s.checked),
        files: s
            .map(|s| {
                s.files
                    .iter()
                    .map(|f| PaidFile {
                        name: f.name.clone(),
                        code: paid::code_of(&f.name).unwrap_or_default(),
                        country: f.country.clone(),
                        size: f.size,
                        version: f.version.clone(),
                        here: paid::here(data, f),
                        have: paid::have(data, f),
                    })
                    .collect()
            })
            .unwrap_or_default(),
        pro: pro_view(data, s),
    }
}

/// What the program knows of the subscription without asking anyone: read from the last check.
#[tauri::command]
fn subscription(app: State<'_, App>) -> SubscriptionView {
    let key = paid::saved_key().is_some();
    let s = if key { paid::load(&app.data) } else { None };
    view(&app.data, key, s.as_ref())
}

/// Check the key: a new one typed in the window, or the kept one. One request, on the person's press.
#[tauri::command(async)]
fn check_key(app: State<'_, App>, key: Option<String>) -> Answer<SubscriptionView> {
    let key = match key.map(|k| k.trim().to_string()) {
        Some(k) => {
            if !paid::valid_key(&k) {
                return Err("other:This does not look like a key. Copy it again from the email or the order page.".into());
            }
            k
        }
        None => paid::saved_key().ok_or("key:No key is kept on this computer.")?,
    };
    let s = paid::check(&key, countries::today_days()).map_err(|r| r.to_string())?;
    paid::save_key(&key).map_err(|e| format!("other:{e:#}"))?;
    paid::store(&app.data, &s).map_err(|e| format!("other:{e:#}"))?;
    Ok(view(&app.data, true, Some(&s)))
}

/// Fetch one paid file in pieces; when it is whole and read by the engine, it stands in for the free file of its
/// country, as a file opened from a disk does.
#[tauri::command(async)]
fn paid_download(app: State<'_, App>, name: String, on: Channel<Download>) -> Answer<()> {
    let key = paid::saved_key().ok_or("key:No key is kept on this computer.")?;
    let s = paid::load(&app.data).ok_or("key:Check the key first.")?;
    let f = s
        .files
        .iter()
        .find(|f| f.name == name)
        .ok_or("other:This file is not in your subscription.")?
        .clone();
    app.paid_flag.store(paid::GO, Ordering::Relaxed);
    if !paid::here(&app.data, &f) {
        let whole = paid::fetch(&app.data, &key, &f, paid::PIECE, &app.paid_flag, |got| {
            let _ = on.send(Download::Got { got, total: f.size });
        })
        .map_err(|r| r.to_string())?;
        if !whole {
            let _ = on.send(Download::Paused {
                got: paid::have(&app.data, &f),
            });
            return Ok(());
        }
        paid::finish(&app.data, &f).map_err(|e| format!("other:{e:#}"))?;
    }
    let path = paid::file(&app.data, &f.name);
    let code = paid::code_of(&f.name).unwrap_or_default();
    let mut own = own_files(&app.data);
    own.insert(code.clone(), path.display().to_string());
    std::fs::write(
        app.data.join("own.json"),
        serde_json::to_vec_pretty(&own).unwrap(),
    )
    .map_err(|e| format!("other:{e}"))?;
    if let Ok(idx) = Index::open(&path) {
        note_date(&app.data, &code, &idx);
    }
    let mut cached = app.index.lock().unwrap();
    if cached.as_ref().is_some_and(|(c, _)| *c == code) {
        *cached = None;
    }
    let _ = on.send(Download::Done);
    Ok(())
}

#[tauri::command]
fn stop_paid_download(app: State<'_, App>) {
    app.paid_flag.store(paid::PAUSE, Ordering::Relaxed);
}

/// Forget the key: it leaves the password store; the files already here stay.
#[tauri::command]
fn forget_subscription(app: State<'_, App>) -> SubscriptionView {
    paid::forget(&app.data);
    view(&app.data, false, None)
}

/// What the installed Pro tools say of themselves (`gridpin-pro --about`), after their digest is checked.
#[tauri::command(async)]
fn pro_about(app: State<'_, App>) -> Answer<pro::About> {
    pro::about(&app.data).map_err(|e| format!("other:{e:#}"))
}

/// Get, check and unpack the Pro tools of this computer and the licence of the subscription.
#[tauri::command(async)]
fn pro_install(app: State<'_, App>) -> Answer<pro::About> {
    let key = paid::saved_key().ok_or("key:No key is kept on this computer.")?;
    let s = paid::load(&app.data).ok_or("key:Check the key first.")?;
    pro::install(&app.data, &key, &s)
        .map(|(_, a)| a)
        .map_err(|r| r.to_string())
}

/// The licence agreement the subscription asks to accept, to read in the window: the Markdown copy of gridpin.dev/eula,
/// only in the version asked.
#[tauri::command(async)]
fn eula_text(app: State<'_, App>) -> Answer<String> {
    let s = paid::load(&app.data).ok_or("key:Check the key first.")?;
    let version = s.eula.ok_or("other:There is no agreement to accept.")?;
    let url = std::env::var("GRIDPIN_EULA_URL")
        .unwrap_or_else(|_| "https://gridpin.dev/md/eula.md".into());
    let md = String::from_utf8_lossy(&get(&url)?).to_string();
    paid::eula_text(&md, &version).ok_or_else(|| {
        format!("other:The text of the agreement, version {version}, could not be read. Try again later.")
    })
}

/// Accept the agreement for the organisation of the key, then ask the server again: the Pro tools are offered after it.
#[tauri::command(async)]
fn eula_accept(app: State<'_, App>, version: String) -> Answer<SubscriptionView> {
    let key = paid::saved_key().ok_or("key:No key is kept on this computer.")?;
    let s = paid::load(&app.data).ok_or("key:Check the key first.")?;
    if s.eula.as_deref() != Some(version.as_str()) {
        return Err("other:The agreement has changed since it was shown. Read it again.".into());
    }
    paid::accept(&key, &version).map_err(|r| r.to_string())?;
    let s = paid::check(&key, countries::today_days()).map_err(|r| r.to_string())?;
    paid::store(&app.data, &s).map_err(|e| format!("other:{e:#}"))?;
    Ok(view(&app.data, true, Some(&s)))
}

/// Remove one country's data layers from this computer (the layers stand in Countries beside their country). Tables already geocoded keep their columns.
#[tauri::command(async)]
fn remove_layers(app: State<'_, App>, code: String) -> Answer<()> {
    pro::remove_layers(&app.data, &code).map_err(text)
}

/// Get one country's layers archive and unpack it beside the Pro tools.
#[tauri::command(async)]
fn pro_layers(app: State<'_, App>, name: String, on: Channel<Download>) -> Answer<()> {
    let key = paid::saved_key().ok_or("key:No key is kept on this computer.")?;
    let s = paid::load(&app.data).ok_or("key:Check the key first.")?;
    let f = s
        .software
        .iter()
        .find(|f| f.name == name && f.kind == "layers")
        .ok_or("other:This file is not in your subscription.")?;
    app.paid_flag.store(paid::GO, Ordering::Relaxed);
    match pro::install_layers(&app.data, &key, f, &mut |got| {
        let _ = on.send(Download::Got { got, total: f.size });
        app.paid_flag.load(Ordering::Relaxed) != paid::PAUSE
    }) {
        Ok(_) | Err(paid::Refusal::Stopped) => Ok(()),
        Err(r) => Err(r.to_string()),
    }
}

// ---------------- columns from the data layers ----------------

#[derive(Serialize)]
pub struct ExtrasTrial {
    columns: Vec<String>,
    queries: Vec<String>,
    /// The new cells of each of the first rows, in the order of `columns`.
    cells: Vec<Vec<String>>,
    /// The window's verdict of each row: a cell of a row to check stands on a doubtful point.
    verdicts: Vec<String>,
}

/// The first 30 rows of the open table with the columns ticked, as gridpin-pro writes them: the counts on the
/// Extras step and the rows shown under it.
#[tauri::command(async)]
fn extras_trial(
    app: State<'_, App>,
    code: String,
    columns: Vec<usize>,
    picks: extras::Picks,
) -> Answer<ExtrasTrial> {
    let idx = index_of(&app, &code)?;
    let sheet = sheet_path_of(&app, &code)?;
    let t = app
        .table
        .lock()
        .unwrap()
        .clone()
        .ok_or("No table is open.")?;
    let queries: Vec<String> = t
        .rows
        .iter()
        .take(30)
        .map(|r| table::query_of(r, &columns))
        .collect();
    let names = table::added_columns();
    let at = |n: &str| names.iter().position(|c| c == n);
    let answers: Vec<Vec<String>> = queries.iter().map(|q| run::answer_of(&idx, q)).collect();
    let cell = |a: &Vec<String>, n: &str| at(n).and_then(|i| a.get(i)).cloned().unwrap_or_default();
    let points: Vec<Option<(f64, f64)>> = answers
        .iter()
        .map(|a| {
            cell(a, "gp_lat")
                .parse()
                .ok()
                .zip(cell(a, "gp_lon").parse().ok())
        })
        .collect();
    let houses: Vec<Option<String>> = answers
        .iter()
        .map(|a| extras::house_key(|n| cell(a, n)))
        .collect();
    let work = std::env::temp_dir().join(format!("gridpin-desktop-extras-{}", std::process::id()));
    let mine = Mutex::new(Vec::new());
    let r = extras::compute(
        &app.data,
        &sheet,
        &code,
        &picks,
        &queries,
        &points,
        &work,
        None,
        &houses,
        |c| {
            app.review_pid.lock().unwrap().push(c.id());
            mine.lock().unwrap().push(c.id());
            c
        },
    );
    app.review_pid
        .lock()
        .unwrap()
        .retain(|p| !mine.lock().unwrap().contains(p));
    let _ = std::fs::remove_dir_all(&work);
    let cells = r.map_err(|e| format!("other:{e:#}"))?;
    Ok(ExtrasTrial {
        columns: picks.columns(),
        verdicts: answers.iter().map(|a| cell(a, "gp_verdict")).collect(),
        queries,
        cells,
    })
}

/// Write the ticked columns into the answer file of a finished run, and remember them with the run.
#[tauri::command(async)]
fn extras_add(app: State<'_, App>, key: String, picks: extras::Picks) -> Answer<run::Job> {
    let mut job = run::load(&app.data, &key).ok_or("other:This run is no longer here.")?;
    let output = job.output.clone().ok_or("other:This run has not ended.")?;
    let sheet = sheet_path_of(&app, &job.country).map_err(|e| format!("other:{e}"))?;
    let out = table::open(Path::new(&output), job.sheet.as_deref())
        .map_err(|e| format!("other:The answer file cannot be read ({e:#})."))?;
    let (points, queries) = extras::points_of(&out, &job.columns);
    let work = review::folder(&app.data, &job.key).with_extension("extras");
    let mine = Mutex::new(Vec::new());
    let r = extras::compute(
        &app.data,
        &sheet,
        &job.country,
        &picks,
        &queries,
        &points,
        &work,
        run::hits_for(&app.data, &job.key, &sheet).as_deref(),
        &extras::houses_of(&out),
        |c| {
            app.review_pid.lock().unwrap().push(c.id());
            mine.lock().unwrap().push(c.id());
            c
        },
    );
    app.review_pid
        .lock()
        .unwrap()
        .retain(|p| !mine.lock().unwrap().contains(p));
    let _ = std::fs::remove_dir_all(&work);
    let cells = r.map_err(|e| format!("other:{e:#}"))?;
    extras::write_into(&out, Path::new(&output), &picks, &cells)
        .map_err(|e| format!("other:{e:#}"))?;
    job.extras = picks;
    run::save(&app.data, &job).map_err(|e| format!("other:{e:#}"))?;
    Ok(job)
}

/// The kinds of places of a country's layers, with how many of each.
#[tauri::command(async)]
fn extras_kinds(app: State<'_, App>, code: String) -> Answer<Vec<(String, u64)>> {
    extras::kinds(&app.data, &code).map_err(|e| format!("other:{e:#}"))
}

// ---------------- the review page ----------------

#[derive(Serialize)]
pub struct ReviewView {
    review: Option<review::Review>,
    /// The rows to check with their candidates, as gridpin-pro wrote them.
    rows: Vec<review::ToCheck>,
}

/// What is known of the review of a job: the rows to check and whether the choices are applied.
#[tauri::command]
fn review_status(app: State<'_, App>, key: String) -> ReviewView {
    let r = review::load(&app.data, &key);
    let rows = r
        .as_ref()
        .and_then(|_| review::rows(&app.data, &key).ok())
        .unwrap_or_default();
    ReviewView { review: r, rows }
}

/// How far gridpin-pro is: the stage (`judge`, then `candidates`), done and total.
#[derive(Serialize, Clone)]
pub struct ReviewProgress {
    pub stage: String,
    pub done: usize,
    pub total: usize,
}

/// gridpin-pro judges the rows of a finished job and writes the doubtful ones with their candidates.
#[tauri::command(async)]
fn review_make(
    app: State<'_, App>,
    key: String,
    on: Channel<ReviewProgress>,
) -> Answer<ReviewView> {
    let job = run::load(&app.data, &key).ok_or("other:This run is no longer here.")?;
    let sheet = sheet_path_of(&app, &job.country).map_err(|e| format!("other:{e}"))?;
    let t = table::open_as(
        Path::new(&job.input),
        job.sheet.as_deref(),
        Some(job.layout),
    )
    .map_err(|e| format!("other:The table cannot be read again ({e:#})."))?;
    let mine = Mutex::new(Vec::new());
    let r = review::make(
        &app.data,
        &sheet,
        &job,
        &t,
        |c| {
            app.review_pid.lock().unwrap().push(c.id());
            mine.lock().unwrap().push(c.id());
            c
        },
        |stage, done, total| {
            let _ = on.send(ReviewProgress {
                stage: stage.into(),
                done,
                total,
            });
        },
    );
    app.review_pid
        .lock()
        .unwrap()
        .retain(|p| !mine.lock().unwrap().contains(p));
    let r = r.map_err(|e| format!("other:{e:#}"))?;
    let rows = review::rows(&app.data, &key).map_err(|e| format!("other:{e:#}"))?;
    Ok(ReviewView {
        review: Some(r),
        rows,
    })
}

#[tauri::command]
fn review_stop(app: State<'_, App>) {
    for pid in app.review_pid.lock().unwrap().clone() {
        #[cfg(unix)]
        let _ = std::process::Command::new("kill")
            .arg(pid.to_string())
            .status();
        #[cfg(windows)]
        let _ = std::process::Command::new("taskkill")
            .args(["/PID", &pid.to_string(), "/F"])
            .status();
    }
}

/// Put the person's choices into the answer file.
#[tauri::command(async)]
fn review_apply(
    app: State<'_, App>,
    key: String,
    choices: Vec<review::Choice>,
) -> Answer<review::Applied> {
    let mut job = run::load(&app.data, &key).ok_or("other:This run is no longer here.")?;
    let sheet = sheet_path_of(&app, &job.country).map_err(|e| format!("other:{e}"))?;
    let applied =
        review::apply(&app.data, &sheet, &job, &choices).map_err(|e| format!("other:{e:#}"))?;
    // The answer file now calls a picked row "found" and a row marked not here "none": the run says the same,
    // so the result and the list of tables do not keep the counts from before the review.
    recount(&mut job, &applied);
    // the file decides: rows chosen in an earlier review stay found even when this review skips them
    if applied.verdicts != (0, 0, 0) {
        (job.found, job.check, job.none) = applied.verdicts;
    }
    run::save(&app.data, &job).map_err(|e| format!("other:{e:#}"))?;
    Ok(applied)
}

/// The counts of a run after a review by hand: picked rows are found, rows marked not here are not found.
pub fn recount(job: &mut run::Job, a: &review::Applied) {
    let moved = (a.chosen + a.not_found).min(job.check);
    job.check -= moved;
    job.found += a.chosen.min(moved);
    job.none += moved - a.chosen.min(moved);
}

/// "v0.13.0" is newer than "v0.12.0": numbers compared one by one, never as text (PRINCIPLES 2.8, ninth source).
pub fn newer(a: &str, b: &str) -> bool {
    let nums = |s: &str| {
        s.trim_start_matches('v')
            .split('.')
            .map(|x| x.parse::<u64>().unwrap_or(0))
            .collect::<Vec<_>>()
    };
    nums(a) > nums(b)
}

pub fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let data = app.path().app_data_dir()?;
            std::fs::create_dir_all(&data)?;
            app.manage(App {
                data,
                table: Mutex::new(None),
                index: Mutex::new(None),
                places: Mutex::new(None),
                download: Mutex::new(None),
                paused_download: AtomicU8::new(0),
                flag: Arc::new(AtomicU8::new(run::GO)),
                paid_flag: AtomicU8::new(paid::GO),
                review_pid: Mutex::new(Vec::new()),
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            overview,
            open_table,
            save_pasted,
            download,
            stop_download,
            discard_download,
            open_country_file,
            open_output,
            trial_rows,
            trial_row,
            geocode,
            stop_run,
            discard_job,
            remove_country,
            result_rows,
            analysis_view,
            check_updates,
            subscription,
            check_key,
            paid_download,
            stop_paid_download,
            forget_subscription,
            pro_about,
            pro_install,
            pro_layers,
            remove_layers,
            download_places,
            table_report,
            map_points,
            look_address,
            look_point,
            map_row,
            map_ground,
            map_tile,
            map_houses,
            compare_open,
            compare_make,
            compare_rows,
            compare_save,
            remove_places,
            extras_trial,
            extras_add,
            extras_kinds,
            eula_text,
            eula_accept,
            review_status,
            review_make,
            review_stop,
            review_apply
        ])
        .run(tauri::generate_context!())
        .expect("GridPin Desktop could not start");
}

#[cfg(test)]
mod tests {
    #[test]
    fn versions_compare_by_number() {
        assert!(super::newer("v0.13.0", "v0.12.0"));
        assert!(super::newer("v0.10.0", "v0.9.0"));
        assert!(!super::newer("v0.12.0", "v0.12.0"));
        assert!(!super::newer("", "v0.12.0"));
    }

    #[test]
    fn the_card_of_the_map_says_the_row_asked_for() {
        let mut header = vec!["street".to_string()];
        header.extend(crate::table::added_columns());
        let row = |street: &str, cells: &[(&str, &str)]| {
            let mut r = vec![String::new(); header.len()];
            r[0] = street.into();
            for (n, v) in cells {
                r[header.iter().position(|h| h == n).unwrap()] = v.to_string();
            }
            r
        };
        let rows = [
            row(
                "Krunska 5",
                &[
                    ("gp_street", "Krunska"),
                    ("gp_housenumber", "5"),
                    ("gp_commune", "Vračar"),
                    ("gp_verdict", "found"),
                ],
            ),
            row(
                "Niš",
                &[
                    ("gp_commune", "Niš"),
                    ("gp_verdict", "check"),
                    ("gp_reason", "only the town"),
                ],
            ),
        ];
        let one = |i| super::answers::map_row_of(&header, &rows, &[0], i);
        let a = one(0).unwrap();
        assert_eq!(
            (a.address.as_str(), a.found.as_str(), a.check),
            ("Krunska 5", "Krunska 5, Vračar", false)
        );
        let b = one(1).unwrap();
        assert_eq!(
            (b.found.as_str(), b.check, b.reason.as_str()),
            ("Niš", true, "only the town")
        );
        assert!(one(2).is_none());
    }

    #[test]
    fn the_result_reads_answer_cells_by_name_after_a_review_added_a_column() {
        let added = crate::table::added_columns();
        let mut header = vec!["name".to_string(), "street".to_string()];
        header.extend(added.iter().cloned());
        header.push("gp_review".into());
        let mut row = vec!["Shop".to_string(), "Cara Dušana bb".to_string()];
        row.extend(added.iter().map(|n| format!("<{n}>")));
        row.push("unreviewed".into());
        let v = added.iter().position(|n| n == "gp_verdict").unwrap();
        row[2 + v] = "check".into();
        let got = super::answers::answer_rows(&header, &[row], &[1], "check");
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].0, 2);
        assert_eq!(got[0].1, "Cara Dušana bb");
        assert_eq!(got[0].2.len(), added.len() + 1);
        assert_eq!(
            got[0].2[added.len()],
            "",
            "no distance in a table of addresses"
        );
        let street = added.iter().position(|n| n == "gp_street").unwrap();
        assert_eq!(got[0].2[street], "<gp_street>");
        assert_eq!(got[0].2[added.len() - 1], "<gp_reason>");
        assert!(super::answers::answer_rows(&header, &[got[0].2.clone()], &[1], "none").is_empty());
    }

    #[test]
    fn discarding_takes_the_stopped_downloads_only_and_one_when_it_is_named() {
        let dir = std::env::temp_dir().join(format!("gp-discard-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let put = |p: &std::path::Path, n: usize| {
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, vec![1u8; n]).unwrap();
        };
        assert_eq!(super::leftovers(&dir).files, 0);
        let s = crate::countries::sheet("rs").unwrap();
        let whole = crate::countries::file_of(&dir, s);
        let part = crate::countries::part_of(&dir, s);
        let old = dir.join("countries/0.1/serbia.bin.part");
        let paid = crate::paid::folder(&dir).join("fr-2026.12.gpin.part");
        let have = crate::paid::folder(&dir).join("fr-2026.11.gpin");
        let pro = dir.join("pro/incoming/a/b");
        for (p, n) in [
            (&whole, 9),
            (&part, 1),
            (&old, 2),
            (&paid, 4),
            (&have, 9),
            (&pro, 8),
        ] {
            put(p, n);
        }
        assert_eq!(
            super::leftovers(&dir),
            super::Leftovers {
                files: 4,
                bytes: 15
            }
        );
        super::discard(&dir, Some("fr-2026.12.gpin")).unwrap();
        assert!(!paid.exists() && part.exists() && old.exists() && pro.exists());
        super::discard(&dir, None).unwrap();
        assert_eq!(
            super::leftovers(&dir),
            super::Leftovers { files: 0, bytes: 0 }
        );
        assert!(whole.exists() && have.exists(), "whole files stay");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn removing_a_country_deletes_what_the_window_fetched_and_only_forgets_a_file_of_the_person() {
        let dir = std::env::temp_dir().join(format!("gp-remove-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let s = crate::countries::sheet("rs").unwrap();
        let free = crate::countries::file_of(&dir, s);
        std::fs::create_dir_all(free.parent().unwrap()).unwrap();
        std::fs::write(&free, b"free").unwrap();
        std::fs::write(crate::countries::part_of(&dir, s), b"pa").unwrap();
        let paid_dir = crate::paid::folder(&dir);
        std::fs::create_dir_all(&paid_dir).unwrap();
        let paid = paid_dir.join("rs-2026.11.gpin");
        std::fs::write(&paid, b"paid!").unwrap();
        std::fs::write(paid_dir.join("rs-2026.12.gpin.part"), b"p").unwrap();
        std::fs::write(paid_dir.join("fr-2026.11.gpin"), b"other").unwrap();
        let layers = crate::pro::layers_dir(&dir, "rs").join("layers");
        std::fs::create_dir_all(&layers).unwrap();
        std::fs::write(layers.join("layers.json"), b"{}").unwrap();
        std::fs::write(
            dir.join("own.json"),
            format!(r#"{{"rs":"{}"}}"#, paid.display()),
        )
        .unwrap();
        let freed = super::remove_country_files(&dir, "rs").unwrap();
        assert_eq!(freed, 4 + 2 + 5 + 1 + 2);
        assert!(!free.exists() && !paid.exists() && !crate::pro::layers_dir(&dir, "rs").exists());
        assert!(
            paid_dir.join("fr-2026.11.gpin").exists(),
            "another country stays"
        );
        assert!(super::own_files(&dir).is_empty());

        // a file opened from a disk is the person's: it is forgotten, not deleted
        let mine = dir.join("my-serbia.gpin");
        std::fs::write(&mine, b"mine").unwrap();
        std::fs::write(
            dir.join("own.json"),
            format!(r#"{{"rs":"{}"}}"#, mine.display()),
        )
        .unwrap();
        assert_eq!(super::remove_country_files(&dir, "rs").unwrap(), 0);
        assert!(mine.exists());
        assert!(super::own_files(&dir).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_finished_run_replaces_the_earlier_runs_of_the_same_file_and_sheet_only() {
        let job = |key: &str, input: &str, sheet: Option<&str>| crate::run::Job {
            key: key.into(),
            input: input.into(),
            name: "t".into(),
            sheet: sheet.map(Into::into),
            columns: vec![1],
            country: "rs".into(),
            rows: 1,
            done: 1,
            found: 1,
            check: 0,
            none: 0,
            output: Some("o".into()),
            seconds: 1.0,
            when: 0,
            extras: Default::default(),
            layout: Default::default(),
            points: false,
        };
        let new = job("new", "/a/shops.xlsx", Some("May"));
        let all = vec![
            new.clone(),
            job("same", "/a/shops.xlsx", Some("May")),
            job("other-sheet", "/a/shops.xlsx", Some("June")),
            job("other-file", "/b/shops.xlsx", Some("May")),
        ];
        assert_eq!(super::older_runs(&all, &new), vec!["same".to_string()]);
    }

    #[test]
    fn a_review_moves_picked_rows_to_found_and_rows_not_here_to_not_found() {
        let mut job = crate::run::Job {
            key: "k".into(),
            input: "in.csv".into(),
            name: "in.csv".into(),
            sheet: None,
            columns: vec![1],
            country: "rs".into(),
            rows: 10,
            done: 10,
            found: 6,
            check: 3,
            none: 1,
            output: Some("out.csv".into()),
            seconds: 1.0,
            when: 0,
            extras: Default::default(),
            layout: Default::default(),
            points: false,
        };
        let applied = |chosen, not_found, unreviewed| crate::review::Applied {
            chosen,
            not_found,
            unreviewed,
            output: "out.csv".into(),
            verdicts: (0, 0, 0),
        };
        super::recount(&mut job, &applied(1, 1, 1));
        assert_eq!((job.found, job.check, job.none), (7, 1, 2));
        // a second apply of the same file never takes more rows than are left to check
        super::recount(&mut job, &applied(5, 0, 0));
        assert_eq!((job.found, job.check, job.none), (8, 0, 2));
        assert_eq!(job.found + job.check + job.none, job.done);
    }
}
