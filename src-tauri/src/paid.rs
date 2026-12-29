//! The subscription: the key, what the key gives, and the paid country files.
//!
//! - The key lives in this user's password store (Keychain on macOS, Credential Manager on Windows), never in a file
//!   of the program, never in the arguments of a process: curl reads it from its standard input (`-K -`).
//! - Nothing goes out unless the person pressed a button: Check the key, Download.
//! - A paid file is fetched in pieces (`Range`): the worker charges the bytes a request asks for before it sends them,
//!   so a broken download of the whole file costs a whole copy of the daily limit, a broken piece costs a piece.
//! - The worker gives no digest of a paid file (each buyer's bytes differ); the size and the engine's own reading of
//!   every section are the check.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU8, Ordering};

use anyhow::{anyhow, bail, Context, Result};
use serde::{Deserialize, Serialize};

const SERVICE: &str = "dev.gridpin.desktop";
const ACCOUNT: &str = "subscription key";

/// One request of a paid file asks for this much at most.
pub const PIECE: u64 = 32 * 1024 * 1024;

pub const GO: u8 = 0;
pub const PAUSE: u8 = 1;

/// The worker. `GRIDPIN_API_URL` points the program at a test worker; plain http is allowed only on this computer.
pub fn api() -> String {
    std::env::var("GRIDPIN_API_URL").unwrap_or_else(|_| "https://api.gridpin.dev".into())
}

pub fn local(url: &str) -> bool {
    url.starts_with("http://127.0.0.1:") || url.starts_with("http://localhost:")
}

/// A key is what the order page shows: letters, digits and dashes. Anything else is refused before it reaches curl's
/// configuration, where a quote or a line break would change the request.
pub fn valid_key(key: &str) -> bool {
    (16..=128).contains(&key.len())
        && key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'.')
}

// ---------------- the password store ----------------

fn entry() -> Result<keyring::Entry> {
    keyring::Entry::new(SERVICE, ACCOUNT).map_err(|e| anyhow!("the password store: {e}"))
}

/// Test builds of the window only: GRIDPIN_KEY_FILE keeps the key in that file instead of the password store.
/// A build signed with a home-made certificate has no Apple team, and macOS asks for the password again after every
/// rebuild (13.12.2026); the people who buy the program never set this variable.
fn key_file() -> Option<std::path::PathBuf> {
    std::env::var_os("GRIDPIN_KEY_FILE").map(Into::into)
}

pub fn saved_key() -> Option<String> {
    if let Some(f) = key_file() {
        return std::fs::read_to_string(f)
            .ok()
            .map(|k| k.trim().to_string())
            .filter(|k| !k.is_empty());
    }
    entry().ok()?.get_password().ok()
}

pub fn save_key(key: &str) -> Result<()> {
    if let Some(f) = key_file() {
        return std::fs::write(f, key).map_err(|e| anyhow!("the key file: {e}"));
    }
    entry()?
        .set_password(key)
        .map_err(|e| anyhow!("the key could not be kept in the password store: {e}"))
}

pub fn forget_key() {
    if let Some(f) = key_file() {
        let _ = std::fs::remove_file(f);
        return;
    }
    if let Ok(e) = entry() {
        let _ = e.delete_credential();
    }
}

// ---------------- requests ----------------

/// curl with the key in its configuration on standard input; the caller adds the rest. `-w` prints the HTTP code.
fn curl(key: &str, url: &str, args: &[&str]) -> Result<std::process::Child> {
    if !valid_key(key) {
        bail!("This does not look like a key.");
    }
    curl_config(
        &format!("header = \"Authorization: Bearer {key}\"\n"),
        url,
        args,
    )
}

/// A link of the order page carries a short-lived token of its own: like the key, it reaches curl on standard input,
/// never as an argument. Only plain characters pass, so that the line cannot change curl's configuration.
fn plain_url(url: &str) -> bool {
    !url.is_empty()
        && url
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"/:?=&._%-~".contains(&b))
}

/// curl with `config` (and the address) on standard input; the caller adds the rest. `-w` prints the HTTP code.
fn curl_config(config: &str, url: &str, args: &[&str]) -> Result<std::process::Child> {
    if !url.starts_with("https://") && !local(url) {
        bail!("refusing a plain http address");
    }
    if !plain_url(url) {
        bail!("refusing an address with unusual characters");
    }
    let bin = std::env::var_os("GRIDPIN_CURL").unwrap_or_else(|| "curl".into());
    let mut cmd = Command::new(bin);
    cmd.args([
        "-sS",
        "-K",
        "-",
        "-A",
        "gridpin-desktop",
        "-w",
        "%{http_code}",
    ]);
    if !local(url) {
        cmd.args(["--proto", "=https", "--proto-redir", "=https"]);
    }
    cmd.args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let mut child = cmd.spawn().map_err(|e| anyhow!("cannot run curl ({e})"))?;
    let mut stdin = child.stdin.take().expect("piped");
    writeln!(stdin, "{config}url = \"{url}\"")?;
    drop(stdin);
    Ok(child)
}

/// The HTTP code curl printed last, and the text before it.
fn split_code(out: &[u8]) -> (u16, String) {
    let s = String::from_utf8_lossy(out);
    let cut = s.len().saturating_sub(3);
    let code = s.get(cut..).and_then(|c| c.parse().ok()).unwrap_or(0);
    (code, s.get(..cut).unwrap_or("").to_string())
}

// ---------------- what the key gives ----------------

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Plan {
    pub plan: String,
    #[serde(rename = "paidUntil", default)]
    pub paid_until: Option<String>,
    #[serde(default)]
    pub countries: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Offered {
    pub name: String,
    #[serde(default)]
    pub country: String,
    pub size: u64,
    #[serde(default)]
    pub version: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Software {
    pub name: String,
    #[serde(default)]
    pub label: String,
    pub size: u64,
    /// "licence", "software" or "layers".
    #[serde(default)]
    pub kind: String,
}

/// What `POST /order/status` says, as the program keeps it between runs (no key in it).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct Subscription {
    pub plans: Vec<Plan>,
    pub files: Vec<Offered>,
    #[serde(default)]
    pub test: bool,
    /// The Pro tools, their licence and the layers archives (Starter and Pro, after the EULA is accepted).
    #[serde(default)]
    pub software: Vec<Software>,
    /// The version of the EULA still to accept on the order page before the software is offered.
    #[serde(default)]
    pub eula: Option<String>,
    /// Days since 1970 when the key was last checked.
    #[serde(default)]
    pub checked: i64,
}

impl Subscription {
    /// "pro" over "starter" over "snapshot".
    pub fn best(&self) -> Option<&Plan> {
        let rank = |p: &str| match p {
            "pro" => 3,
            "starter" => 2,
            "snapshot" => 1,
            _ => 0,
        };
        self.plans.iter().max_by_key(|p| rank(&p.plan))
    }

    /// Starter and Pro carry the Pro tools; Snapshot is files only.
    pub fn has_tools(&self) -> bool {
        self.plans
            .iter()
            .any(|p| p.plan == "pro" || p.plan == "starter")
    }
}

/// Why a request failed, in the words the window shows.
#[derive(Debug, PartialEq)]
pub enum Refusal {
    Key,
    Ended,
    Limit(String),
    Offline(String),
    Other(String),
    /// The person stopped the download.
    Stopped,
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Refusal::Key => write!(f, "key:This key is not valid. It may have been replaced: the newest key is on your order page."),
            Refusal::Ended => write!(f, "ended:This subscription has ended. Renew it on your order page to get the files again."),
            Refusal::Limit(t) => write!(f, "limit:{t}"),
            Refusal::Offline(t) => write!(f, "offline:{t}"),
            Refusal::Other(t) => write!(f, "other:{t}"),
            Refusal::Stopped => write!(f, "stopped:"),
        }
    }
}

/// Read the answer of `/order/status`.
pub fn read_status(code: u16, body: &str, today: i64) -> Result<Subscription, Refusal> {
    if code == 403 {
        return Err(Refusal::Key);
    }
    if code != 200 {
        return Err(Refusal::Other(format!(
            "The server answered {code}. Try again later."
        )));
    }
    let v: serde_json::Value = serde_json::from_str(body)
        .map_err(|_| Refusal::Other("The answer could not be read.".into()))?;
    match v.get("state").and_then(|s| s.as_str()) {
        Some("ready") => {}
        Some("ended") | Some("denied") => return Err(Refusal::Ended),
        Some(other) => {
            return Err(Refusal::Other(format!(
                "The order is {other}. Open your order page."
            )))
        }
        None => return Err(Refusal::Other("The answer could not be read.".into())),
    }
    let plans: Vec<Plan> =
        serde_json::from_value(v.get("plans").cloned().unwrap_or_default()).unwrap_or_default();
    let files: Vec<Offered> =
        serde_json::from_value(v.get("files").cloned().unwrap_or_default()).unwrap_or_default();
    if plans.is_empty() {
        return Err(Refusal::Ended);
    }
    Ok(Subscription {
        plans,
        files: files
            .into_iter()
            .filter(|f| code_of(&f.name).is_some())
            .collect(),
        test: v.get("test").and_then(|t| t.as_bool()).unwrap_or(false),
        software: serde_json::from_value::<Vec<Software>>(
            v.get("software").cloned().unwrap_or_default(),
        )
        .unwrap_or_default()
        .into_iter()
        .filter(|s| plain_name(&s.name))
        .collect(),
        eula: v
            .get("eulaToAccept")
            .and_then(|e| e.as_str())
            .map(str::to_string),
        checked: today,
    })
}

pub fn check(key: &str, today: i64) -> Result<Subscription, Refusal> {
    let url = format!("{}/order/status", api());
    let child = curl(
        key,
        &url,
        &[
            "--max-time",
            "20",
            "-X",
            "POST",
            "-H",
            "content-type: application/json",
            "--data",
            "{}",
        ],
    )
    .map_err(|e| Refusal::Other(e.to_string()))?;
    let out = child
        .wait_with_output()
        .map_err(|e| Refusal::Other(e.to_string()))?;
    if !out.status.success() {
        return Err(Refusal::Offline(
            "No internet connection, or the server did not answer.".into(),
        ));
    }
    let (code, body) = split_code(&out.stdout);
    read_status(code, &body, today)
}

/// Accept the gridpin-pro licence agreement of `version` for the organisation of the key: `POST /order/accept`, the same
/// call the order page makes (the person stays in the window).
pub fn accept(key: &str, version: &str) -> Result<(), Refusal> {
    let url = format!("{}/order/accept", api());
    let body = serde_json::json!({ "eula": version }).to_string();
    let child = curl(
        key,
        &url,
        &[
            "--max-time",
            "20",
            "-X",
            "POST",
            "-H",
            "content-type: application/json",
            "--data",
            &body,
        ],
    )
    .map_err(|e| Refusal::Other(e.to_string()))?;
    let out = child
        .wait_with_output()
        .map_err(|e| Refusal::Other(e.to_string()))?;
    if !out.status.success() {
        return Err(Refusal::Offline(
            "No internet connection, or the server did not answer.".into(),
        ));
    }
    let (code, _) = split_code(&out.stdout);
    match code {
        200 => Ok(()),
        403 => Err(Refusal::Key),
        410 => Err(Refusal::Ended),
        _ => Err(Refusal::Other(format!(
            "The server did not take the acceptance (answer {code}). Try again later."
        ))),
    }
}

/// The text of the licence agreement to show before accepting: the Markdown copy of gridpin.dev/eula, from its title on,
/// only when it names the `version` the server asks for (another version is never shown as this one).
pub fn eula_text(md: &str, version: &str) -> Option<String> {
    let start = md.find("# gridpin-pro End-User Licence Agreement")?;
    let body = &md[start..];
    let named = body
        .lines()
        .find_map(|l| l.strip_prefix("Version "))
        .and_then(|l| l.split([',', ' ']).next())?;
    (named == version).then(|| body.trim_end().to_string())
}

/// A file name the program writes as it is: letters, digits, dots, dashes, underscores; no folder.
pub fn plain_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 120
        && !name.starts_with('.')
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-' || b == b'_')
}

/// One file the order page offers by a signed link (`POST /order/link`): the link is asked with the key, the file is
/// fetched with the link alone. `max` bounds what is written. The file lands at `out` only when whole.
///
/// `got` hears how many bytes are here several times a second; its `false` stops the download and leaves no part. A slow
/// line is no reason to stop (the layers of the United States are 1.8 GB), a line that stays silent for a minute is.
pub fn fetch_linked(
    key: &str,
    name: &str,
    out: &Path,
    size: u64,
    got: &mut dyn FnMut(u64) -> bool,
) -> Result<(), Refusal> {
    if !plain_name(name) {
        return Err(Refusal::Other(format!("refusing the file name {name:?}")));
    }
    let body = format!("{{\"sheet\":\"{name}\"}}");
    let child = curl(
        key,
        &format!("{}/order/link", api()),
        &[
            "--max-time",
            "20",
            "-X",
            "POST",
            "-H",
            "content-type: application/json",
            "--data",
            &body,
        ],
    )
    .map_err(|e| Refusal::Other(e.to_string()))?;
    let o = child
        .wait_with_output()
        .map_err(|e| Refusal::Other(e.to_string()))?;
    if !o.status.success() {
        return Err(Refusal::Offline("0".into()));
    }
    let (code, text) = split_code(&o.stdout);
    let v: serde_json::Value = serde_json::from_str(&text).unwrap_or_default();
    let error = v.get("error").and_then(|e| e.as_str()).unwrap_or("");
    match code {
        200 => {}
        403 => return Err(Refusal::Key),
        429 => {
            return Err(Refusal::Limit(
                "This file has reached its download limit for today. Try again tomorrow.".into(),
            ))
        }
        410 if error == "not-accepted" => {
            return Err(Refusal::Other(
                "Accept the gridpin-pro licence agreement on your order page first.".into(),
            ))
        }
        410 => return Err(Refusal::Ended),
        _ => {
            return Err(Refusal::Other(format!(
                "The server answered {code}: {error}"
            )))
        }
    }
    let link = v
        .get("url")
        .and_then(|u| u.as_str())
        .filter(|u| u.starts_with('/'))
        .ok_or_else(|| Refusal::Other("The answer could not be read.".into()))?;
    let tmp = out.with_extension("download");
    let tmp_s = tmp.to_string_lossy().into_owned();
    let max = (size + 1).to_string();
    let mut child = curl_config(
        "",
        &format!("{}{link}", api()),
        &[
            "--speed-limit",
            "1000",
            "--speed-time",
            "60",
            "--max-filesize",
            &max,
            "-o",
            &tmp_s,
        ],
    )
    .map_err(|e| Refusal::Other(e.to_string()))?;
    while child
        .try_wait()
        .map_err(|e| Refusal::Other(e.to_string()))?
        .is_none()
    {
        if !got(std::fs::metadata(&tmp).map(|m| m.len()).unwrap_or(0)) {
            let _ = child.kill();
            let _ = child.wait();
            let _ = std::fs::remove_file(&tmp);
            return Err(Refusal::Stopped);
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
    let o = child
        .wait_with_output()
        .map_err(|e| Refusal::Other(e.to_string()))?;
    let (code, _) = split_code(&o.stdout);
    let got = std::fs::metadata(&tmp).map(|m| m.len()).unwrap_or(0);
    if !o.status.success() || code == 0 {
        let _ = std::fs::remove_file(&tmp);
        return Err(Refusal::Offline("0".into()));
    }
    if code != 200 || got != size {
        let t = String::from_utf8_lossy(&std::fs::read(&tmp).unwrap_or_default())
            .trim()
            .chars()
            .take(300)
            .collect::<String>();
        let _ = std::fs::remove_file(&tmp);
        return Err(if code == 429 {
            Refusal::Limit(t)
        } else {
            Refusal::Other(format!(
                "The server answered {code} with {got} of {size} bytes. {t}"
            ))
        });
    }
    std::fs::rename(&tmp, out).map_err(|e| Refusal::Other(e.to_string()))?;
    Ok(())
}

/// "fr-2026.11.gpin" → "fr"; a name the program does not understand is not offered.
pub fn code_of(name: &str) -> Option<String> {
    let (cc, rest) = name.split_once('-')?;
    (cc.len() == 2
        && cc.bytes().all(|b| b.is_ascii_lowercase())
        && rest.ends_with(".gpin")
        && !name.contains(['/', '\\']))
    .then(|| cc.to_string())
}

// ---------------- the files ----------------

pub fn folder(data: &Path) -> PathBuf {
    data.join("paid")
}

pub fn file(data: &Path, name: &str) -> PathBuf {
    folder(data).join(name)
}

pub fn part(data: &Path, name: &str) -> PathBuf {
    folder(data).join(format!("{name}.part"))
}

fn piece(data: &Path, name: &str) -> PathBuf {
    folder(data).join(format!("{name}.piece"))
}

pub fn here(data: &Path, f: &Offered) -> bool {
    std::fs::metadata(file(data, &f.name)).is_ok_and(|m| m.len() == f.size)
}

pub fn have(data: &Path, f: &Offered) -> u64 {
    std::fs::metadata(part(data, &f.name))
        .map(|m| m.len())
        .unwrap_or(0)
}

pub fn load(data: &Path) -> Option<Subscription> {
    serde_json::from_slice(&std::fs::read(data.join("subscription.json")).ok()?).ok()
}

pub fn store(data: &Path, s: &Subscription) -> Result<()> {
    std::fs::create_dir_all(data)?;
    std::fs::write(
        data.join("subscription.json"),
        serde_json::to_vec_pretty(s)?,
    )?;
    Ok(())
}

pub fn forget(data: &Path) {
    forget_key();
    let _ = std::fs::remove_file(data.join("subscription.json"));
}

/// The ranges of the requests that fetch the rest of a file of `size` bytes when `have` are here.
pub fn pieces(have: u64, size: u64, piece: u64) -> Vec<(u64, u64)> {
    let mut v = Vec::new();
    let mut a = have;
    while a < size {
        let b = (a + piece).min(size) - 1;
        v.push((a, b));
        a = b + 1;
    }
    v
}

/// Fetch the rest of one paid file, piece by piece, appending to its `.part`. `got` is told the bytes here after every
/// tick. Returns Ok(true) when the whole file is here, Ok(false) when paused (the pieces done are kept).
pub fn fetch(
    data: &Path,
    key: &str,
    f: &Offered,
    piece_size: u64,
    flag: &AtomicU8,
    mut got: impl FnMut(u64),
) -> Result<bool, Refusal> {
    let dir = folder(data);
    std::fs::create_dir_all(&dir).map_err(|e| Refusal::Other(e.to_string()))?;
    let part = part(data, &f.name);
    let start = have(data, f);
    if start > f.size {
        let _ = std::fs::remove_file(&part);
        return Err(Refusal::Other(
            "The part of the file here was larger than the file. It was removed; try again.".into(),
        ));
    }
    let need = f.size - start + 64 * 1024 * 1024;
    if let Ok(free) = crate::countries::free_space(&dir) {
        if free < need {
            return Err(Refusal::Other(format!("not enough space:{need}:{free}")));
        }
    }
    let url = format!("{}/dl/{}", api(), f.name);
    let tmp = piece(data, &f.name);
    for (a, b) in pieces(start, f.size, piece_size) {
        let _ = std::fs::remove_file(&tmp);
        let range = format!("{a}-{b}");
        let tmp_s = tmp.to_string_lossy().into_owned();
        let mut child = curl(
            key,
            &url,
            &["--max-time", "600", "-r", &range, "-o", &tmp_s],
        )
        .map_err(|e| Refusal::Other(e.to_string()))?;
        let status = loop {
            if flag.load(Ordering::Relaxed) == PAUSE {
                let _ = child.kill();
                let _ = child.wait();
                let _ = std::fs::remove_file(&tmp);
                return Ok(false);
            }
            if let Some(s) = child
                .try_wait()
                .map_err(|e| Refusal::Other(e.to_string()))?
            {
                break s;
            }
            let now = std::fs::metadata(&tmp).map(|m| m.len()).unwrap_or(0);
            got(a + now.min(b - a + 1));
            std::thread::sleep(std::time::Duration::from_millis(200));
        };
        let mut out = Vec::new();
        if let Some(mut o) = child.stdout.take() {
            use std::io::Read;
            let _ = o.read_to_end(&mut out);
        }
        let (code, _) = split_code(&out);
        if !status.success() || code == 0 {
            let _ = std::fs::remove_file(&tmp);
            return Err(Refusal::Offline(format!("{a}")));
        }
        let body = std::fs::read(&tmp).unwrap_or_default();
        match code {
            206 | 200 if body.len() as u64 == b - a + 1 => {}
            403 => return Err(Refusal::Key),
            410 => return Err(Refusal::Ended),
            429 => {
                let t = String::from_utf8_lossy(&body).trim().to_string();
                return Err(Refusal::Limit(if t.is_empty() {
                    "This file has reached its download limit for today. Try again tomorrow.".into()
                } else {
                    t
                }));
            }
            206 | 200 => {
                return Err(Refusal::Other(format!(
                    "The server sent {} bytes instead of {}. Try again.",
                    body.len(),
                    b - a + 1
                )))
            }
            other => {
                return Err(Refusal::Other(format!(
                    "The server answered {other}: {}",
                    String::from_utf8_lossy(&body).trim()
                )))
            }
        }
        append(&part, &body).map_err(|e| Refusal::Other(e.to_string()))?;
        let _ = std::fs::remove_file(&tmp);
        got(b + 1);
    }
    Ok(true)
}

fn append(path: &Path, bytes: &[u8]) -> Result<()> {
    let mut f = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .with_context(|| format!("cannot write {}", path.display()))?;
    f.write_all(bytes)?;
    f.sync_data()?;
    Ok(())
}

/// The whole file is here: the engine must read every section, and the passport must name the country of the name.
/// Then it gets its name. A file that fails is removed: its bytes cannot be trusted.
pub fn finish(data: &Path, f: &Offered) -> Result<PathBuf> {
    let part = part(data, &f.name);
    let len = std::fs::metadata(&part).map(|m| m.len()).unwrap_or(0);
    if len != f.size {
        bail!(
            "The file is {len} bytes, not {}. Try again: it continues where it stopped.",
            f.size
        );
    }
    let bad = |why: &str| {
        let _ = std::fs::remove_file(&part);
        anyhow!("The downloaded file {why} and was not kept. Try again.")
    };
    let idx = gridpin::query::Index::open(&part).map_err(|_| bad("could not be read"))?;
    let cc = idx
        .meta()
        .iter()
        .find(|(k, _)| k == "country")
        .map(|(_, v)| v.to_ascii_lowercase());
    if cc != code_of(&f.name) {
        return Err(bad("is for another country"));
    }
    drop(idx);
    let target = file(data, &f.name);
    std::fs::rename(&part, &target)?;
    Ok(target)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_with_a_quote_or_a_line_break_never_reaches_curl() {
        assert!(valid_key("6f1c2d3e-4b5a-4c6d-8e7f-0123456789ab"));
        assert!(!valid_key("6f1c2d3e-4b5a\"\nurl = \"https://evil"));
        assert!(!valid_key("short"));
        assert!(!valid_key("6f1c2d3e 4b5a 4c6d 8e7f 0123456789ab"));
        assert!(curl("bad\"key-0123456789", "https://api.gridpin.dev/x", &[]).is_err());
    }

    #[test]
    fn an_address_or_a_name_with_a_quote_never_reaches_curl_or_the_disk() {
        assert!(plain_url(
            "https://api.gridpin.dev/d/gridpin-pro.lic?t=o-1.2.3.ab"
        ));
        assert!(!plain_url(
            "https://api.gridpin.dev/d/x\"\nurl = \"https://evil"
        ));
        assert!(curl_config("", "https://api.gridpin.dev/d/x\"y", &[]).is_err());
        assert!(plain_name("gridpin-pro-0.1.4-aarch64-apple-darwin.tar.gz"));
        assert!(plain_name("us-layers-2026.12.2.tar.gz"));
        assert!(!plain_name("../gridpin-pro.lic"));
        assert!(!plain_name("a/b"));
        assert!(!plain_name(".hidden"));
    }

    #[test]
    fn plain_http_is_refused_outside_this_computer() {
        assert!(curl(
            "6f1c2d3e-4b5a-4c6d-8e7f-0123456789ab",
            "http://api.gridpin.dev/x",
            &[]
        )
        .is_err());
        assert!(local("http://127.0.0.1:8787/order/status"));
        assert!(!local("http://127.0.0.1.evil.example/"));
    }

    #[test]
    fn pieces_cover_the_rest_of_the_file_and_nothing_more() {
        assert_eq!(pieces(0, 10, 4), vec![(0, 3), (4, 7), (8, 9)]);
        assert_eq!(pieces(4, 10, 4), vec![(4, 7), (8, 9)]);
        assert_eq!(pieces(10, 10, 4), vec![]);
        let p = pieces(123, 1_000_003, 4096);
        assert_eq!(p.first().unwrap().0, 123);
        assert_eq!(p.last().unwrap().1, 1_000_002);
        assert!(p.windows(2).all(|w| w[0].1 + 1 == w[1].0));
        assert!(p.iter().all(|(a, b)| b - a < 4096));
    }

    #[test]
    fn the_country_comes_from_a_plain_file_name_only() {
        assert_eq!(code_of("fr-2026.11.gpin").as_deref(), Some("fr"));
        assert_eq!(code_of("us-2026.12.2.gpin").as_deref(), Some("us"));
        assert_eq!(code_of("gridpin-pro.lic"), None);
        assert_eq!(code_of("FR-2026.11.gpin"), None);
        assert_eq!(code_of("fr-../../x.gpin"), None);
        assert_eq!(code_of("us-layers-2026.12.2.tar.gz"), None);
    }

    #[test]
    fn the_status_says_why_in_words() {
        let ok = r#"{"state":"ready","test":false,"org":"o-1","plans":[{"plan":"starter","expires":"2027-01-20T00:00:00Z","paidUntil":"2027-01-14T00:00:00.000Z","countries":["France"]},{"plan":"pro","paidUntil":"2027-02-01T00:00:00.000Z"}],
            "files":[{"name":"fr-2026.11.gpin","country":"France","size":123,"version":"2026.11","lifetimeMs":1},{"name":"../evil.gpin","country":"x","size":1}],"limits":{"dayCopies":5},
            "software":[{"name":"gridpin-pro.lic","label":"licence","size":10,"kind":"licence"},{"name":"../x","size":1,"kind":"software"}],"eulaToAccept":"1.0"}"#;
        let s = read_status(200, ok, 20_000).unwrap();
        assert_eq!(s.software.len(), 1);
        assert_eq!(s.software[0].kind, "licence");
        assert_eq!(s.eula.as_deref(), Some("1.0"));
        assert_eq!(s.best().unwrap().plan, "pro");
        assert!(s.has_tools());
        assert_eq!(s.files.len(), 1);
        assert_eq!(s.checked, 20_000);
        assert_eq!(read_status(403, "", 0), Err(Refusal::Key));
        assert_eq!(
            read_status(
                200,
                r#"{"state":"ended","test":true,"plans":[{"plan":"pro"}],"files":[]}"#,
                0
            ),
            Err(Refusal::Ended)
        );
        assert_eq!(
            read_status(200, r#"{"state":"ready","plans":[],"files":[]}"#, 0),
            Err(Refusal::Ended)
        );
        assert!(matches!(read_status(503, "", 0), Err(Refusal::Other(_))));
        let snap = read_status(
            200,
            r#"{"state":"ready","plans":[{"plan":"snapshot","paidUntil":null}],"files":[]}"#,
            0,
        )
        .unwrap();
        assert!(!snap.has_tools());
    }

    #[test]
    fn the_agreement_is_shown_only_in_the_version_asked() {
        let md = "<!-- copy -->\nTitle: x\n\nLegal\n\n# gridpin-pro End-User Licence Agreement\n\nVersion 1.0, 2026-11-08. The same text.\n\n## 1. Grant\n\nYou may.\n";
        let t = eula_text(md, "1.0").unwrap();
        assert!(t.starts_with("# gridpin-pro End-User Licence Agreement"));
        assert!(t.ends_with("You may."));
        assert_eq!(
            eula_text(md, "1.1"),
            None,
            "another version is not shown as this one"
        );
        assert_eq!(eula_text("Version 1.0", "1.0"), None, "no agreement title");
    }

    #[test]
    fn the_http_code_is_read_from_the_end_of_curls_output() {
        assert_eq!(split_code(b"{\"a\":1}200"), (200, "{\"a\":1}".into()));
        assert_eq!(split_code(b"429"), (429, String::new()));
        assert_eq!(split_code(b""), (0, String::new()));
    }
}
