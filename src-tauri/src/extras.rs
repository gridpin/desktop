//! Columns from the data layers of a country: district and region, the nearest place of a
//! kind, home or business, the building, the address id. gridpin-pro computes them from the same address text the
//! window geocoded; a cell is kept only where gridpin-pro stands on the same point as the window's answer, so a new
//! column never describes another place than the row's gp_lat and gp_lon.

use crate::pro::{self, Arg};
use crate::table::{self, Table};
use anyhow::{anyhow, bail, Result};
use serde::{Deserialize, Serialize};
use std::path::Path;

/// One kind of place asked for: the category of the layer, the word of the column, the radius in metres.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Near {
    pub kind: String,
    pub word: String,
    pub radius: u32,
}

/// What a person ticked on the Extras step.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Picks {
    #[serde(default)]
    pub region: bool,
    #[serde(default)]
    pub near: Vec<Near>,
    #[serde(default, rename = "use")]
    pub usage: bool,
    #[serde(default)]
    pub building: bool,
    #[serde(default)]
    pub id: bool,
    /// The rows that name one address, however they write it: a group number and its size (gridpin-pro `dedupe`).
    #[serde(default)]
    pub dupes: bool,
    /// The chance the point is wrong, why, and what to ask the customer (gridpin-pro `batch --risk`).
    #[serde(default)]
    pub risk: bool,
    /// The areas and facts only some countries have, by the words of `AREAS`.
    #[serde(default)]
    pub areas: Vec<String>,
}

/// What a country may have beyond district, region and places, and the columns each gives.
const AREAS: &[(&str, &[&str])] = &[
    ("census", &["gp_tract", "gp_vtd", "gp_school_district"]),
    ("cd", &["gp_congress_district"]),
    (
        "town",
        &["gp_muni_place_name", "gp_muni_inside_incorporated"],
    ),
    ("sa2", &["gp_sa2", "gp_sa2_name"]),
    ("da", &["gp_da"]),
    (
        "entities",
        &["gp_entities_active", "gp_entities_registered_12m"],
    ),
];

impl Picks {
    fn has(&self, area: &str) -> bool {
        self.areas.iter().any(|a| a == area)
    }
    pub fn is_empty(&self) -> bool {
        !self.needs_layers() && !self.id && !self.dupes && !self.risk
    }
    pub fn needs_layers(&self) -> bool {
        self.region
            || self.usage
            || self.building
            || !self.near.is_empty()
            || !self.areas.is_empty()
    }
    /// The `--append` value of the layers pass; `congress` is the name of the layer of today's Congress.
    fn append(&self, congress: &str) -> String {
        let cd = format!("regions:{congress}");
        [
            (self.region, "admin"),
            (self.usage || self.building, "building"),
            (self.has("entities"), "entities"),
            (self.has("sa2"), "regions:sa2"),
            (self.has("da"), "regions:da"),
            (self.has("cd"), &cd),
        ]
        .iter()
        .filter(|(on, _)| *on)
        .map(|(_, w)| *w)
        .collect::<Vec<_>>()
        .join(",")
    }
    fn near_value(&self) -> String {
        self.near
            .iter()
            .map(|n| format!("{}:{}", n.kind, n.radius))
            .collect::<Vec<_>>()
            .join(",")
    }
    /// The columns the window adds, in their order in the answer file.
    pub fn columns(&self) -> Vec<String> {
        let mut c = vec![];
        if self.region {
            c.extend(["gp_district", "gp_admin_region", "gp_admin_region_code"].map(String::from));
        }
        for n in &self.near {
            c.push(format!("gp_near_{}", n.word));
            c.push(format!("gp_near_{}_m", n.word));
        }
        if self.usage {
            c.push("gp_use".into());
        }
        if self.building {
            c.extend(["gp_building", "gp_floors", "gp_height_m"].map(String::from));
        }
        for (a, names) in AREAS {
            if self.has(a) {
                c.extend(names.iter().map(|n| n.to_string()));
            }
        }
        if self.id {
            c.push("gp_address_id".into());
        }
        if self.dupes {
            c.extend(["gp_group", "gp_group_size"].map(String::from));
        }
        if self.risk {
            c.extend(["gp_risk", "gp_risk_reason", "gp_ask"].map(String::from));
        }
        c
    }
}

/// A word of a column name: lower-case letters, digits and `_`.
pub fn column_word(w: &str) -> bool {
    !w.is_empty()
        && w.len() <= 40
        && w.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

fn check(p: &Picks) -> Result<()> {
    for n in &p.near {
        if !column_word(&n.word) || !(1..=50_000).contains(&n.radius) {
            bail!("not a kind of place: {}", n.word);
        }
    }
    if let Some(a) = p.areas.iter().find(|a| !AREAS.iter().any(|(k, _)| k == a)) {
        bail!("not an area of a country: {a}");
    }
    if !p.near.is_empty() && !pro::near_value_ok(&p.near_value()) {
        bail!("not a kind of place");
    }
    Ok(())
}

/// Serbian Cyrillic in the letters a Latin address uses: "Град Београд" → "Grad Beograd".
pub fn latin(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        let low = c.to_lowercase().next().unwrap_or(c);
        let t: &str = match low {
            'а' => "a",
            'б' => "b",
            'в' => "v",
            'г' => "g",
            'д' => "d",
            'ђ' => "đ",
            'е' => "e",
            'ж' => "ž",
            'з' => "z",
            'и' => "i",
            'ј' => "j",
            'к' => "k",
            'л' => "l",
            'љ' => "lj",
            'м' => "m",
            'н' => "n",
            'њ' => "nj",
            'о' => "o",
            'п' => "p",
            'р' => "r",
            'с' => "s",
            'т' => "t",
            'ћ' => "ć",
            'у' => "u",
            'ф' => "f",
            'х' => "h",
            'ц' => "c",
            'ч' => "č",
            'џ' => "dž",
            'ш' => "š",
            _ => {
                out.push(c);
                continue;
            }
        };
        if c != low {
            let mut it = t.chars();
            if let Some(f) = it.next() {
                out.extend(f.to_uppercase());
                out.push_str(it.as_str());
            }
        } else {
            out.push_str(t);
        }
    }
    out
}

fn cyrillic(s: &str) -> bool {
    s.chars().any(|c| ('\u{0400}'..='\u{04FF}').contains(&c))
}

fn latin_letters(s: &str) -> bool {
    s.chars().any(|c| c.is_ascii_alphabetic())
}

/// A name from a layer, in the script of the address of its row.
pub fn in_script_of(name: &str, address: &str) -> String {
    if cyrillic(name) && !cyrillic(address) && latin_letters(address) {
        latin(name)
    } else {
        name.to_string()
    }
}

/// A CSV gridpin-pro wrote: its header and rows.
struct Written {
    header: Vec<String>,
    rows: Vec<Vec<String>>,
}

impl Written {
    fn read(path: &Path) -> Result<Written> {
        let mut rd = csv::Reader::from_path(path)?;
        let header = rd.headers()?.iter().map(str::to_string).collect();
        let rows = rd
            .records()
            .map(|r| r.map(|r| r.iter().map(str::to_string).collect()))
            .collect::<Result<Vec<Vec<String>>, _>>()?;
        Ok(Written { header, rows })
    }
    fn at(&self, name: &str) -> Option<usize> {
        self.header.iter().position(|h| h == name)
    }
}

/// The layer of the Congress sitting on `day`, from the dates the registry of the United States gives its editions.
fn congress_on(registry: &serde_json::Value, day: i64) -> Option<String> {
    let of =
        |l: &serde_json::Value, k: &str| crate::countries::days_from_civil(l.get(k)?.as_str()?);
    registry
        .get("us")?
        .get("regions")?
        .as_object()?
        .iter()
        .find(|(_, l)| {
            l.get("family").and_then(|f| f.as_str()) == Some("cd")
                && of(l, "valid_from").is_some_and(|a| a <= day)
                && of(l, "valid_to").is_some_and(|b| day < b)
        })
        .map(|(k, _)| k.clone())
}

/// A code the layer names twice ("1100102-002;1100102-002") is written once; two codes stay two: the point is on a border.
fn once(v: &str) -> String {
    let mut seen: Vec<&str> = vec![];
    for p in v.split(';') {
        if !seen.contains(&p) {
            seen.push(p);
        }
    }
    seen.join(";")
}

/// The files gridpin-pro wrote, one for a pass.
#[derive(Default)]
pub struct Files<'a> {
    pub layers: Option<&'a Path>,
    pub census: Option<&'a Path>,
    pub town: Option<&'a Path>,
    pub ids: Option<&'a Path>,
    pub risk: Option<&'a Path>,
}

/// The new cells of every row, in the order of `Picks::columns`, from what gridpin-pro wrote.
/// `points` are the window's answers (none for a row without one) and `queries` the address texts.
pub fn cells_of(
    picks: &Picks,
    files: &Files,
    groups: &[(String, String)],
    points: &[Option<(f64, f64)>],
    queries: &[String],
) -> Result<Vec<Vec<String>>> {
    let n = points.len();
    let lw = files.layers.map(Written::read).transpose()?;
    let cw = files.census.map(Written::read).transpose()?;
    let tw = files.town.map(Written::read).transpose()?;
    let iw = files.ids.map(Written::read).transpose()?;
    let rw = files.risk.map(Written::read).transpose()?;
    for w in [&lw, &cw, &tw, &iw, &rw].into_iter().flatten() {
        if w.rows.len() != n {
            bail!("gridpin-pro wrote {} rows for {n}", w.rows.len());
        }
    }
    let width = picks.columns().len();
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let mut c: Vec<String> = Vec::with_capacity(width);
        // gridpin-pro stands on the window's point: the same answer, to the metre
        let same = |w: &Written| -> bool {
            let get = |name: &str| {
                w.at(name)
                    .and_then(|j| w.rows[i].get(j))
                    .and_then(|v| v.parse::<f64>().ok())
            };
            match (points[i], get("gp_lat"), get("gp_lon")) {
                (Some((a, b)), Some(x), Some(y)) => (a - x).abs() < 1e-5 && (b - y).abs() < 1e-5,
                _ => false,
            }
        };
        let q = &queries[i];
        if let Some(w) = &lw {
            let ok = same(w);
            let cell = |name: &str| -> String {
                if !ok {
                    return String::new();
                }
                w.at(name)
                    .and_then(|j| w.rows[i].get(j))
                    .cloned()
                    .unwrap_or_default()
            };
            if picks.region {
                c.push(in_script_of(&cell("gp_county_name"), q));
                c.push(in_script_of(&cell("gp_region_name"), q));
                c.push(cell("gp_region_iso"));
            }
            for nr in &picks.near {
                let name = cell(&format!("gp_near_{}", nr.kind));
                c.push(in_script_of(&name, q));
                c.push(cell(&format!("gp_near_{}_m", nr.kind)));
            }
            if picks.usage {
                c.push(cell("gp_rdi"));
            }
            if picks.building {
                c.push(cell("gp_building_subtype"));
                c.push(cell("gp_levels"));
                c.push(cell("gp_height_m"));
            }
        }
        let area = |w: &Option<Written>, name: &str| -> String {
            w.as_ref()
                .filter(|w| same(w))
                .and_then(|w| w.at(name).and_then(|j| w.rows[i].get(j)).map(|v| once(v)))
                .unwrap_or_default()
        };
        for (a, names) in AREAS.iter().filter(|(a, _)| picks.has(a)) {
            match *a {
                "census" => c.extend(names.iter().map(|n| area(&cw, n))),
                "town" => c.extend(names.iter().map(|n| area(&tw, n))),
                // the column of the program is named after the Congress: gp_cd119
                "cd" => {
                    let n = lw.as_ref().and_then(|w| {
                        w.header.iter().find(|h| {
                            h.strip_prefix("gp_cd").is_some_and(|r| {
                                !r.is_empty() && r.bytes().all(|b| b.is_ascii_digit())
                            })
                        })
                    });
                    c.push(n.map(|n| area(&lw, n)).unwrap_or_default());
                }
                // "106011108|Cessnock": the code and the name
                "sa2" => {
                    let v = area(&lw, "gp_sa2");
                    let (code, name) = v.split_once('|').unwrap_or((&v, ""));
                    c.extend([code.to_string(), name.to_string()]);
                }
                _ => c.extend(names.iter().map(|n| area(&lw, n))),
            }
        }
        if picks.id {
            // the address id is of the house gridpin-pro found; without a point of the window, none
            let v = iw
                .as_ref()
                .filter(|_| points[i].is_some())
                .and_then(|w| {
                    w.at("gp_address_id")
                        .and_then(|j| w.rows[i].get(j))
                        .cloned()
                })
                .unwrap_or_default();
            c.push(v);
        }
        let at = |w: &Written, name: &str| -> String {
            w.at(name)
                .and_then(|j| w.rows[i].get(j))
                .cloned()
                .unwrap_or_default()
        };
        if picks.dupes {
            let (g, k) = groups.get(i).cloned().unwrap_or_default();
            c.extend([g, k]);
        }
        if picks.risk {
            // the risk is of the answer the window found (gridpin-pro reads it with --answers); a row without one
            // says so too: «no answer in the sheet», ask for the full address
            match &rw {
                Some(w) => c.extend([at(w, "gp_risk"), at(w, "gp_risk_reason"), at(w, "gp_ask")]),
                None => c.extend([String::new(), String::new(), String::new()]),
            }
        }
        c.resize(width, String::new());
        out.push(c);
    }
    Ok(out)
}

/// Run gridpin-pro for the picks on the address texts `queries` (row for row); `work` is a folder of the job.
/// `started` gets each child, so that the caller can stop it.
pub fn compute(
    data: &Path,
    sheet: &Path,
    code: &str,
    picks: &Picks,
    queries: &[String],
    points: &[Option<(f64, f64)>],
    work: &Path,
    answers: Option<&Path>,
    houses: &[Option<String>],
    mut started: impl FnMut(std::process::Child) -> std::process::Child,
) -> Result<Vec<Vec<String>>> {
    // the answers the run found (`batch --answers`), when the installed gridpin-pro takes them
    let answers = answers.filter(|_| pro::takes_answers(data));
    check(picks)?;
    std::fs::create_dir_all(work)?;
    let input = work.join("extras_input.csv");
    {
        let mut w = csv::Writer::from_path(&input)?;
        w.write_record(["address"])?;
        for q in queries {
            w.write_record([q])?;
        }
        w.flush()?;
    }
    let mut layers_out = None;
    let mut layers_child = None;
    let mut ids_child = None;
    let mut area_runs: Vec<(&str, std::process::Child, std::path::PathBuf)> = vec![];
    if picks.needs_layers() {
        let dir = pro::layers_of(data, code)
            .ok_or_else(|| anyhow!("The data layers of this country are not on this computer."))?;
        let registry = dir.join("layers.json");
        let out = work.join("extras_layers.csv");
        let near = picks.near_value();
        // the United States census areas and towns are passes of their own, over the folder of the country
        for (a, word) in [("census", "census"), ("town", "municipal")] {
            if !picks.has(a) {
                continue;
            }
            let out = work.join(format!("extras_{a}.csv"));
            let folder = dir.join(code);
            let mut args = vec![
                Arg::Word("batch"),
                Arg::Path(sheet),
                Arg::Path(&input),
                Arg::Path(&out),
                Arg::Word("--append"),
                Arg::Word(word),
                Arg::Word("--layers"),
                Arg::Path(&folder),
                Arg::Word("--column"),
                Arg::Word("address"),
            ];
            if let Some(h) = answers {
                args.extend([Arg::Word("--answers"), Arg::Path(h)]);
            }
            area_runs.push((a, started(pro::spawn(data, &args)?), out));
        }
        let congress = if picks.has("cd") {
            let reg = serde_json::from_slice(&std::fs::read(&registry)?)?;
            congress_on(&reg, crate::countries::today_days()).ok_or_else(|| {
                anyhow!("The layers hold no districts of the Congress sitting today.")
            })?
        } else {
            String::new()
        };
        let append = picks.append(&congress);
        let mut args = vec![
            Arg::Word("batch"),
            Arg::Path(sheet),
            Arg::Path(&input),
            Arg::Path(&out),
            Arg::Word("--layers"),
            Arg::Path(&registry),
            Arg::Word("--column"),
            Arg::Word("address"),
        ];
        if !append.is_empty() {
            args.extend([Arg::Word("--append"), Arg::Append(&append)]);
        }
        if !picks.near.is_empty() {
            args.extend([Arg::Word("--near"), Arg::Near(&near)]);
        }
        if let Some(h) = answers {
            args.extend([Arg::Word("--answers"), Arg::Path(h)]);
        }
        if !append.is_empty() || !picks.near.is_empty() {
            layers_child = Some(started(pro::spawn(data, &args)?));
            layers_out = Some(out);
        }
    }
    let mut ids_out = None;
    if picks.id {
        let out = work.join("extras_ids.csv");
        let mut args = vec![
            Arg::Word("batch"),
            Arg::Path(sheet),
            Arg::Path(&input),
            Arg::Path(&out),
            Arg::Word("--append"),
            Arg::Word("id"),
            Arg::Word("--column"),
            Arg::Word("address"),
        ];
        if let Some(h) = answers {
            args.extend([Arg::Word("--answers"), Arg::Path(h)]);
        }
        ids_child = Some(started(pro::spawn(data, &args)?));
        ids_out = Some(out);
    }
    let mut risk_out = None;
    let mut risk_child = None;
    if picks.risk {
        let out = work.join("extras_risk.csv");
        let mut args = vec![
            Arg::Word("batch"),
            Arg::Path(sheet),
            Arg::Path(&input),
            Arg::Path(&out),
            Arg::Word("--risk"),
            Arg::Word("--column"),
            Arg::Word("address"),
        ];
        if let Some(h) = answers {
            args.extend([Arg::Word("--answers"), Arg::Path(h)]);
        }
        risk_child = Some(started(pro::spawn(data, &args)?));
        risk_out = Some(out);
    }
    // the passes run at once: none waits for another
    let layers_done = layers_child.map(|c| crate::review::wait(c, "add the columns"));
    let ids_done = ids_child.map(|c| crate::review::wait(c, "add the address ids"));
    let risk_done = risk_child.map(|c| crate::review::wait(c, "weigh the risk"));
    let mut areas_out = std::collections::HashMap::new();
    let mut areas_done = vec![];
    for (a, child, out) in area_runs {
        areas_done.push(crate::review::wait(child, "add the areas"));
        areas_out.insert(a, out);
    }
    layers_done.transpose()?;
    areas_done.into_iter().collect::<Result<Vec<_>>>()?;
    ids_done.transpose()?;
    risk_done.transpose()?;
    cells_of(
        picks,
        &Files {
            layers: layers_out.as_deref(),
            census: areas_out.get("census").map(|p| p.as_path()),
            town: areas_out.get("town").map(|p| p.as_path()),
            ids: ids_out.as_deref(),
            risk: risk_out.as_deref(),
        },
        &groups_of(houses),
        points,
        queries,
    )
}

/// The house a row's answer stands on, when it is sure: the house itself (precision `house`), not weak, with its street
/// and number. Two rows with one key name one house, however they were written: the window counts duplicates on its own
/// answers, the ones the person sees, rather than letting gridpin-pro `dedupe` search the rows again (14.12.2026: with a
/// shop's name before the address, `dedupe` found 31 of 40 written-again rows and left 24 rows without an answer the
/// window had found).
pub fn house_key(get: impl Fn(&str) -> String) -> Option<String> {
    let (street, number) = (get("gp_street"), get("gp_housenumber"));
    (get("gp_precision") == "house"
        && get("gp_weak") != "true"
        && !street.is_empty()
        && !number.is_empty())
    .then(|| {
        format!(
            "{}|{}|{}",
            street.to_lowercase(),
            number.to_lowercase(),
            get("gp_commune").to_lowercase()
        )
    })
}

/// Group numbers of the rows whose house is named by two rows or more, in the order the groups first appear, and the
/// size of each; a row alone and a row without a sure house get nothing.
pub fn groups_of(houses: &[Option<String>]) -> Vec<(String, String)> {
    let mut count: std::collections::HashMap<&str, usize> = std::collections::HashMap::new();
    for h in houses.iter().flatten() {
        *count.entry(h).or_default() += 1;
    }
    let mut number: std::collections::HashMap<&str, usize> = std::collections::HashMap::new();
    houses
        .iter()
        .map(|h| match h.as_deref().filter(|h| count[h] > 1) {
            Some(h) => {
                let next = number.len() + 1;
                let g = *number.entry(h).or_insert(next);
                (g.to_string(), count[h].to_string())
            }
            None => (String::new(), String::new()),
        })
        .collect()
}

/// The sure houses of the rows of an answer file (see `house_key`).
pub fn houses_of(out: &Table) -> Vec<Option<String>> {
    let at = |n: &str| out.header.iter().position(|h| h == n);
    out.rows
        .iter()
        .map(|r| house_key(|n| at(n).and_then(|i| r.get(i)).cloned().unwrap_or_default()))
        .collect()
}

/// The answer points and texts of an answer file, row for row.
pub fn points_of(out: &Table, columns: &[usize]) -> (Vec<Option<(f64, f64)>>, Vec<String>) {
    let at = |n: &str| out.header.iter().position(|h| h == n);
    let (la, lo) = (at("gp_lat"), at("gp_lon"));
    let width = table::added_columns()
        .iter()
        .filter_map(|n| at(n))
        .min()
        .unwrap_or(out.header.len());
    let mut p = vec![];
    let mut q = vec![];
    for r in &out.rows {
        let g = |i: Option<usize>| i.and_then(|i| r.get(i)).and_then(|v| v.parse::<f64>().ok());
        p.push(g(la).zip(g(lo)));
        q.push(table::query_of(&r[..width.min(r.len())], columns));
    }
    (p, q)
}

/// Write the new columns into the answer file: columns of an earlier pass with the same names are replaced.
pub fn write_into(out: &Table, path: &Path, picks: &Picks, cells: &[Vec<String>]) -> Result<()> {
    let names = picks.columns();
    // never over a column of the answer itself (13.12.2026: a layer's region wrote over the engine's gp_region)
    let answer = table::added_columns();
    if let Some(n) = names.iter().find(|n| answer.contains(n)) {
        bail!("{n} is a column of the answer");
    }
    let mut header = out.header.clone();
    let at: Vec<usize> = names
        .iter()
        .map(|n| match header.iter().position(|h| h == n) {
            Some(i) => i,
            None => {
                header.push(n.clone());
                header.len() - 1
            }
        })
        .collect();
    let rows: Vec<Vec<String>> = out
        .rows
        .iter()
        .zip(cells)
        .map(|(r, c)| {
            let mut r = r.clone();
            r.resize(header.len(), String::new());
            for (k, &i) in at.iter().enumerate() {
                r[i] = c.get(k).cloned().unwrap_or_default();
            }
            r
        })
        .collect();
    crate::run::write_rows(&out.kind, &header, &rows, path)
}

/// Every column a pass of extras can add: a review by hand clears them on a row whose point it changes.
pub fn is_extra_column(name: &str) -> bool {
    matches!(
        name,
        "gp_district"
            | "gp_admin_region"
            | "gp_admin_region_code"
            | "gp_use"
            | "gp_building"
            | "gp_floors"
            | "gp_height_m"
            | "gp_address_id"
            | "gp_group"
            | "gp_group_size"
            | "gp_risk"
            | "gp_risk_reason"
            | "gp_ask"
    ) || name.starts_with("gp_near_")
        || AREAS.iter().any(|(_, c)| c.contains(&name))
}

/// The kinds of places of a country's layer, with the count of each, most first.
pub fn kinds(data: &Path, code: &str) -> Result<Vec<(String, u64)>> {
    let dir = pro::layers_of(data, code)
        .ok_or_else(|| anyhow!("The data layers of this country are not on this computer."))?;
    let reg: serde_json::Value = serde_json::from_slice(&std::fs::read(dir.join("layers.json"))?)?;
    let cat = reg
        .get(code)
        .and_then(|c| c.get("poi_categories"))
        .and_then(|v| v.as_str())
        .ok_or_else(|| anyhow!("This country has no places in its layers."))?;
    let child = pro::spawn(data, &[Arg::Word("categories"), Arg::Path(&dir.join(cat))])?;
    let out = child.wait_with_output()?;
    if !out.status.success() {
        bail!("gridpin-pro could not list the kinds of places");
    }
    Ok(String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|l| {
            let (k, n) = l.rsplit_once(',')?;
            Some((k.to_string(), n.trim().parse().ok()?))
        })
        .filter(|(k, _)| column_word(k))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cyrillic_name_is_written_in_latin_beside_a_latin_address_only() {
        assert_eq!(latin("Град Београд"), "Grad Beograd");
        assert_eq!(
            latin("Јужнобачки управни округ"),
            "Južnobački upravni okrug"
        );
        assert_eq!(latin("Љубовија Њ Џ"), "Ljubovija Nj Dž");
        assert_eq!(
            in_script_of("Град Београд", "Knez Mihailova 40, Beograd"),
            "Grad Beograd"
        );
        assert_eq!(
            in_script_of("Град Београд", "Кнез Михаилова 40, Београд"),
            "Град Београд"
        );
        assert_eq!(
            in_script_of("Apoteka Tilia", "Кнез Михаилова 40"),
            "Apoteka Tilia"
        );
    }

    #[test]
    fn the_near_value_lets_through_only_kinds_and_metres() {
        assert!(pro::near_value_ok(
            "pharmacy_and_drug_store:500,hospital:2000"
        ));
        for bad in [
            "",
            "pharmacy",
            "pharmacy:",
            ":500",
            "Pharmacy:500",
            "a:500;b:1",
            "a:500,--layers:1",
            "a:123456",
            "a b:5",
        ] {
            assert!(!pro::near_value_ok(bad), "{bad}");
        }
    }

    fn dir(tag: &str) -> std::path::PathBuf {
        let d =
            std::env::temp_dir().join(format!("gp-desktop-extras-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn write(path: &Path, text: &str) {
        std::fs::write(path, text).unwrap();
    }

    #[test]
    fn a_cell_is_kept_only_where_gridpin_pro_stands_on_the_point_of_the_window() {
        let d = dir("cells");
        let l = d.join("l.csv");
        write(&l, "address,gp_lat,gp_lon,gp_region_iso,gp_region_name,gp_county_name,gp_building_id,gp_building_subtype,gp_height_m,gp_levels,gp_rdi,gp_near_pharmacy_and_drug_store,gp_near_pharmacy_and_drug_store_m\n\
a,44.8183808,20.4562998,,Централна Србија,Град Београд,,,,,commercial?,Apoteka Tilia,186\n\
b,45.0,19.0,RS-VO,Војводина,Јужнобачки управни округ,x,residential,,6,residential,Апотека,20\n\
c,,,,,,,,,,,,\n");
        let i = d.join("i.csv");
        write(&i, "address,gp_address_id\na,4d32\nb,77aa\nc,\n");
        let picks = Picks {
            region: true,
            near: vec![Near {
                kind: "pharmacy_and_drug_store".into(),
                word: "pharmacy".into(),
                radius: 500,
            }],
            usage: true,
            building: true,
            id: true,
            dupes: false,
            risk: false,
            areas: vec![],
        };
        let points = [Some((44.8183808, 20.4562998)), Some((45.3, 19.8)), None];
        let q = [
            "Knez Mihailova 40, Beograd".to_string(),
            "Zmaj Jovina 22, Novi Sad".into(),
            "x".into(),
        ];
        let c = cells_of(
            &picks,
            &Files {
                layers: Some(&l),
                ids: Some(&i),
                ..Default::default()
            },
            &[],
            &points,
            &q,
        )
        .unwrap();
        assert_eq!(picks.columns().len(), 10);
        // row 1: the same point; names in Latin as the address
        assert_eq!(c[0][0], "Grad Beograd");
        assert_eq!(c[0][1], "Centralna Srbija");
        assert_eq!(c[0][3], "Apoteka Tilia");
        assert_eq!(c[0][4], "186");
        assert_eq!(c[0][5], "commercial?");
        assert_eq!(c[0][9], "4d32");
        // row 2: gridpin-pro stood elsewhere: its layer cells say nothing of the window's point
        assert!(c[1][..9].iter().all(String::is_empty), "{:?}", c[1]);
        assert_eq!(c[1][9], "77aa");
        // row 3: no answer of the window, nothing at all
        assert!(c[2].iter().all(String::is_empty));
        let _ = std::fs::remove_dir_all(d);
    }

    /// Duplicates are the rows whose sure answer is one house, however they were written; a group holds two rows or more;
    /// the risk, of the answer the window found, comes as gridpin-pro wrote it, the question to the customer with it.
    #[test]
    fn rows_of_one_sure_house_share_a_group_and_the_risk_says_what_to_ask() {
        let d = dir("dupes");
        let house = |p: &str, w: &str, st: &str, n: &str, c: &str| {
            house_key(|k| {
                match k {
                    "gp_precision" => p,
                    "gp_weak" => w,
                    "gp_street" => st,
                    "gp_housenumber" => n,
                    "gp_commune" => c,
                    _ => "",
                }
                .to_string()
            })
        };
        // one house written twice (the case of the letters is not a difference), one alone, one only near a house
        let houses = [
            house("house", "false", "Đure Jakšića", "68", "Veliki Gaj"),
            house("house", "false", "đure jakšića", "68", "VELIKI GAJ"),
            house("house", "false", "Šumska", "63", "Bogojevo"),
            house("near", "false", "Đure Jakšića", "68", "Veliki Gaj"),
        ];
        assert!(
            houses[3].is_none(),
            "a point near a house is no house of the row"
        );
        assert!(
            house("house", "true", "Šumska", "63", "Bogojevo").is_none(),
            "a weak answer names no house"
        );
        let r = d.join("r.csv");
        write(
            &r,
            "address,gp_risk,gp_risk_reason,gp_ask\n\
a,0.039,the house is in the sheet,\n\
b,0.039,the house is in the sheet,\n\
c,0.950,only the town is found,the street and the house number\n\
d,1.000,no answer in the sheet,\"the full address: street, number, town\"\n",
        );
        let picks = Picks {
            dupes: true,
            risk: true,
            ..Default::default()
        };
        let points = [
            Some((44.8, 20.4)),
            Some((44.8, 20.4)),
            Some((45.0, 19.0)),
            Some((45.3, 19.8)),
        ];
        let q = ["a", "b", "c", "d"].map(String::from);
        let c = cells_of(
            &picks,
            &Files {
                risk: Some(&r),
                ..Default::default()
            },
            &groups_of(&houses),
            &points,
            &q,
        )
        .unwrap();
        assert_eq!(
            picks.columns(),
            [
                "gp_group",
                "gp_group_size",
                "gp_risk",
                "gp_risk_reason",
                "gp_ask"
            ]
        );
        assert_eq!((c[0][0].as_str(), c[0][1].as_str()), ("1", "2"));
        assert_eq!(c[1][0], "1", "both rows of one house have its group");
        assert!(c[2][0].is_empty(), "a row alone is no duplicate");
        assert!(
            c[3][0].is_empty(),
            "a row only near the house is not in its group"
        );
        assert_eq!(
            c[2][2..],
            [
                "0.950",
                "only the town is found",
                "the street and the house number"
            ]
        );
        assert_eq!(c[3][4], "the full address: street, number, town");
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn the_areas_of_a_country_come_from_their_passes_at_the_point_of_the_window_only() {
        let d = dir("areas");
        let (l, c, t) = (d.join("l.csv"), d.join("c.csv"), d.join("t.csv"));
        write(&l, "address,gp_lat,gp_lon,gp_cd119,gp_sa2,gp_da,gp_entities_active,gp_entities_registered_12m\na,38.9,-77.0,1198,106011108|Cessnock,35204826,48,3\nb,38.9,-77.0,1198,1|X,2,3,4\n");
        write(&c, "address,gp_lat,gp_lon,gp_tract,gp_vtd,gp_school_district\na,38.9,-77.0,11001980000,1100102-002;1100102-002,1100030\nb,38.9,-77.0,9,8;7,6\n");
        write(&t, "address,gp_lat,gp_lon,gp_muni_place_name,gp_muni_inside_incorporated\na,38.9,-77.0,Washington,undetermined\nb,38.9,-77.0,Y,yes\n");
        let picks = Picks {
            areas: AREAS.iter().map(|(a, _)| a.to_string()).collect(),
            ..Default::default()
        };
        assert!(picks.needs_layers() && !picks.is_empty());
        assert_eq!(
            picks.append("cd119"),
            "entities,regions:sa2,regions:da,regions:cd119"
        );
        assert!(pro::append_value_ok(&picks.append("cd119")));
        let files = Files {
            layers: Some(&l),
            census: Some(&c),
            town: Some(&t),
            ..Default::default()
        };
        let q = ["a".to_string(), "b".to_string()];
        let got = cells_of(
            &picks,
            &files,
            &[],
            &[Some((38.9, -77.0)), Some((40.0, -77.0))],
            &q,
        )
        .unwrap();
        assert_eq!(
            got[0],
            [
                "11001980000",
                "1100102-002",
                "1100030",
                "1198",
                "Washington",
                "undetermined",
                "106011108",
                "Cessnock",
                "35204826",
                "48",
                "3"
            ]
        );
        assert_eq!(got[0].len(), picks.columns().len());
        assert!(
            got[1].iter().all(String::is_empty),
            "another point than the window's: {:?}",
            got[1]
        );
        assert_eq!(once("8;7;8"), "8;7");
        assert!(check(&Picks {
            areas: vec!["--layers".into()],
            ..Default::default()
        })
        .is_err());
        for bad in [
            "",
            "admin,",
            "regions:",
            "regions:../x",
            "census,--risk",
            "regions:SA2",
        ] {
            assert!(!pro::append_value_ok(bad), "{bad}");
        }
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn the_congress_of_a_day_is_the_one_sitting_on_it() {
        let reg = serde_json::json!({"us": {"regions": {"region": "us/us_region.bin",
            "cd119": {"family": "cd", "valid_from": "2025-01-03", "valid_to": "2027-01-03"},
            "cd120": {"family": "cd", "valid_from": "2027-01-03", "valid_to": "2029-01-03"}}}});
        let on = |d: &str| congress_on(&reg, crate::countries::days_from_civil(d).unwrap());
        assert_eq!(on("2026-12-16").as_deref(), Some("cd119"));
        assert_eq!(on("2027-01-03").as_deref(), Some("cd120"));
        assert_eq!(on("2031-01-01"), None);
    }

    #[test]
    fn no_new_column_is_named_as_a_column_of_the_answer() {
        let all = Picks {
            region: true,
            near: vec![Near {
                kind: "hospital".into(),
                word: "hospital".into(),
                radius: 500,
            }],
            usage: true,
            building: true,
            id: true,
            dupes: true,
            risk: true,
            areas: AREAS.iter().map(|(a, _)| a.to_string()).collect(),
        };
        let answer = table::added_columns();
        for c in all.columns() {
            assert!(!answer.contains(&c), "{c} would write over the answer");
            assert!(is_extra_column(&c), "{c} is not cleared by a review");
        }
        for c in &answer {
            assert!(
                !is_extra_column(c),
                "{c} of the answer would be taken for a new column"
            );
        }
    }

    #[test]
    fn new_columns_are_written_once_and_replaced_by_a_later_pass() {
        let d = dir("write");
        let f = d.join("a.csv");
        write(&f, "address,gp_lat\nx,1\ny,2\n");
        let t = table::open(&f, None).unwrap();
        let p = Picks {
            usage: true,
            ..Default::default()
        };
        write_into(&t, &f, &p, &[vec!["home".into()], vec!["".into()]]).unwrap();
        let t = table::open(&f, None).unwrap();
        write_into(&t, &f, &p, &[vec!["business".into()], vec!["home".into()]]).unwrap();
        let t = table::open(&f, None).unwrap();
        assert_eq!(t.header, ["address", "gp_lat", "gp_use"]);
        assert_eq!(t.rows[0][2], "business");
        assert_eq!(t.rows[1][2], "home");
        let _ = std::fs::remove_dir_all(d);
    }
}
