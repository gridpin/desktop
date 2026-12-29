//! The country files: the list of the release this program ships with, where they are kept, and the download.
//!
//! The list is the engine's own (`gridpin/sheets.json`): the program and the files of one release go together
//! (PRINCIPLES 5.2, fourth source). Files are kept in the program's data folder under the release, so a later release
//! does not mix with this one. The download runs the system `curl`, as `gridpin sheets fetch` does: no network code
//! in the program, and `-C -` continues a broken download where it stopped.

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

use anyhow::{anyhow, bail, Context, Result};
use gridpin::sheets::{self, Sheet, Verdict};
use serde::Serialize;

#[derive(Serialize, Clone)]
pub struct Country {
    pub code: String,
    pub name: String,
    pub size: u64,
    /// The whole file is here with the size of the release.
    pub here: bool,
    /// Bytes of a stopped download, kept to continue it.
    pub part: u64,
    /// A file the person opened from a disk stands in for the release file.
    pub own: Option<String>,
    /// The own file is a paid edition fetched with the key: its file name ("fr-2026.11.gpin").
    pub paid: Option<String>,
    /// The free place names of the country (`<cc>_poi.bin`): size, whole here, bytes of a stopped download.
    pub places_size: u64,
    pub places_here: bool,
    pub places_part: u64,
    /// The names of the two free files, to discard a stopped download of one.
    pub file: String,
    pub places_file: String,
}

pub fn release() -> &'static str {
    &sheets::registry().release
}

pub fn folder(data: &Path) -> PathBuf {
    data.join("countries").join(release())
}

pub fn file_of(data: &Path, s: &Sheet) -> PathBuf {
    folder(data).join(&s.file)
}

pub fn part_of(data: &Path, s: &Sheet) -> PathBuf {
    folder(data).join(format!("{}.part", s.file))
}

/// The countries by name, as the site lists them.
pub fn list(data: &Path, own: &std::collections::BTreeMap<String, String>) -> Vec<Country> {
    let mut v: Vec<Country> = sheets::registry()
        .sheets
        .iter()
        .map(|s| Country {
            code: s.code.clone(),
            name: s.name.clone(),
            size: s.size,
            here: std::fs::metadata(file_of(data, s)).is_ok_and(|m| m.len() == s.size),
            part: std::fs::metadata(part_of(data, s))
                .map(|m| m.len())
                .unwrap_or(0),
            own: own.get(&s.code).filter(|p| Path::new(p).is_file()).cloned(),
            paid: own
                .get(&s.code)
                .map(Path::new)
                .filter(|p| p.is_file() && p.parent() == Some(crate::paid::folder(data).as_path()))
                .and_then(|p| p.file_name())
                .map(|n| n.to_string_lossy().into_owned()),
            places_size: crate::places::sheet(&s.code).map_or(0, |p| p.size),
            places_here: crate::places::here(data, &s.code).is_some(),
            places_part: crate::places::sheet(&s.code)
                .and_then(|p| std::fs::metadata(part_of(data, &p)).ok())
                .map_or(0, |m| m.len()),
            file: s.file.clone(),
            places_file: crate::places::sheet(&s.code).map_or(String::new(), |p| p.file),
        })
        .collect();
    v.sort_by(|a, b| a.name.cmp(&b.name));
    v
}

pub fn sheet(code: &str) -> Result<&'static Sheet> {
    sheets::registry()
        .sheets
        .iter()
        .find(|s| s.code == code)
        .ok_or_else(|| anyhow!("no country {code} in this release"))
}

/// Free bytes on the disk of `path` (its nearest existing folder).
pub fn free_space(path: &Path) -> Result<u64> {
    let mut p = path.to_path_buf();
    while !p.exists() {
        if !p.pop() {
            bail!("no folder for {}", path.display());
        }
    }
    Ok(fs4::available_space(&p)?)
}

/// Start or continue the download of one country; the caller watches the size of the part file and waits for
/// the child. Refuses before starting when the disk cannot hold the rest of the file.
pub fn start(data: &Path, s: &Sheet) -> Result<Child> {
    std::fs::create_dir_all(folder(data))
        .context("cannot create the folder of the country files")?;
    let part = part_of(data, s);
    let have = std::fs::metadata(&part).map(|m| m.len()).unwrap_or(0);
    let need = s.size.saturating_sub(have) + 64 * 1024 * 1024;
    let free = free_space(&part)?;
    if free < need {
        bail!("not enough space:{}:{}", need, free);
    }
    let curl = std::env::var_os("GRIDPIN_CURL").unwrap_or_else(|| "curl".into());
    let mut cmd = Command::new(&curl);
    cmd.args([
        "-fsSL",
        "--retry",
        "3",
        "--proto",
        "=https",
        "--proto-redir",
        "=https",
        "-C",
        "-",
        "-o",
    ])
    .arg(&part)
    .arg(s.url())
    .stdin(Stdio::null())
    .stdout(Stdio::null())
    .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW: no black console window over the program
    }
    cmd.spawn().map_err(|e| anyhow!("cannot run curl ({e})"))
}

/// After curl has ended well: the digest of the signed release, then the file gets its name.
pub fn finish(data: &Path, s: &Sheet) -> Result<PathBuf> {
    let part = part_of(data, s);
    match sheets::verify(&part, s)? {
        Verdict::Ok => {
            let target = file_of(data, s);
            std::fs::rename(&part, &target)?;
            Ok(target)
        }
        Verdict::WrongSize(n) if n < s.size => {
            bail!("The download stopped early. Try again: it continues where it stopped.")
        }
        _ => {
            let _ = std::fs::remove_file(&part);
            bail!("The downloaded file does not match the release and was not kept. Try again.")
        }
    }
}

/// Days from an ISO date to today by this computer's clock.
pub fn age_days(date: &str, today_days: i64) -> Option<i64> {
    days_from_civil(date).map(|d| today_days - d)
}

pub fn today_days() -> i64 {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    secs.div_euclid(86_400)
}

/// Days since 1970-01-01 of "YYYY-MM-DD" (H. Hinnant's days_from_civil).
pub fn days_from_civil(date: &str) -> Option<i64> {
    let mut it = date.split('-');
    let y: i64 = it.next()?.parse().ok()?;
    let m: i64 = it.next()?.parse().ok()?;
    let d: i64 = it.next()?.parse().ok()?;
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some(era * 146_097 + doe - 719_468)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days_count_from_the_epoch() {
        assert_eq!(days_from_civil("1970-01-01"), Some(0));
        assert_eq!(
            days_from_civil("2026-12-12").unwrap() - days_from_civil("2026-11-18").unwrap(),
            24
        );
        assert_eq!(days_from_civil("2026-13-01"), None);
    }

    #[test]
    fn the_list_is_by_name_and_has_every_country_of_the_release() {
        let dir = std::env::temp_dir().join(format!("gp-desktop-list-{}", std::process::id()));
        let v = list(&dir, &Default::default());
        assert_eq!(v.len(), sheets::registry().sheets.len());
        assert!(v.windows(2).all(|w| w[0].name <= w[1].name));
        assert!(v.iter().all(|c| !c.here && c.part == 0));
    }
}
