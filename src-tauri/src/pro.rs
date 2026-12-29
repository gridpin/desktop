//! The Pro tools beside the window: the buyer's own `gridpin-pro`, fetched with the key, checked, and run as a program
//! of its own. The window carries no closed code: it knows the names of the commands and keys, which the open page /pro
//! already prints, and nothing else.
//!
//! - The archive is taken only when the signed checksums say so: `gridpin-pro-<version>-SHA256SUMS` is checked with
//!   the minisign public key printed on gridpin.dev/eula (`pro_minisign.pub`), and the archive with its line.
//! - Before every start the program's digest is compared with the one written when it was unpacked.
//! - Archives are unpacked by the window itself: a name outside the archive's folder, a link, or more bytes than a
//!   program or layers could hold, and nothing is kept.
//! - A layers archive carries no signature (the worker serves it as it is); it is checked by size and by its own
//!   `layers/layers.json`, and each country gets a folder of its own (two archives would overwrite one registry).

use std::io::Read;
use std::path::{Component, Path, PathBuf};
use std::process::Command;

use anyhow::{anyhow, bail, Context, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::paid::{self, Refusal, Software, Subscription};

/// The oldest gridpin-pro this window is checked with.
pub const MIN_VERSION: [u64; 3] = [0, 1, 4];

/// Every word the window passes to gridpin-pro, besides paths of files it wrote. Each is named on the open page /pro.
pub const PRO_ARGS: &[&str] = &[
    "--about",
    "batch",
    "--review-data",
    "apply-review",
    "-o",
    // columns from the data layers
    "--append",
    "--layers",
    "--near",
    "--column",
    "address",
    "admin",
    "building",
    "id",
    "categories",
    // the statistical and voting areas of a country, the towns, the businesses at a house
    "entities",
    "census",
    "municipal",
    "regions:",
    // answers the window found while it geocoded, so gridpin-pro does not search again (14.12.2026)
    "--answers",
    "--progress",
    "--help",
    // the checks of the whole table: the risk of each point, the report page, what changed
    "--risk",
    "audit",
    "compare",
];

/// One argument of a run: a word of `PRO_ARGS`, or the path of a file.
pub enum Arg<'a> {
    Word(&'a str),
    Path(&'a Path),
    /// The value of `--near`: `kind:metres` pairs, made by the window, checked letter by letter before it is passed.
    Near(&'a str),
    /// The value of `--append`: layers of one pass, made by the window, checked part by part before it is passed.
    Append(&'a str),
}

/// `admin,building,entities` and layers by name, `regions:sa2`: the name is lower-case letters and digits.
pub fn append_value_ok(v: &str) -> bool {
    !v.is_empty()
        && v.split(',').all(|p| match p.strip_prefix("regions:") {
            Some(n) => {
                !n.is_empty()
                    && n.bytes()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
            }
            None => matches!(p, "admin" | "building" | "entities"),
        })
}

/// `pharmacy_and_drug_store:500,hospital:2000`: kinds of lower-case letters and `_`, radii of digits.
pub fn near_value_ok(v: &str) -> bool {
    !v.is_empty()
        && v.split(',').all(|p| {
            p.split_once(':').is_some_and(|(k, r)| {
                !k.is_empty()
                    && k.bytes().all(|b| b.is_ascii_lowercase() || b == b'_')
                    && !r.is_empty()
                    && r.len() <= 5
                    && r.bytes().all(|b| b.is_ascii_digit())
            })
        })
}

const MINISIGN_PUB: &str = include_str!("../pro_minisign.pub");

/// At most this much is unpacked from an archive of the program, and from one of layers.
const PROGRAM_BYTES: u64 = 400 * 1024 * 1024;
const LAYERS_BYTES: u64 = 8 * 1024 * 1024 * 1024;

/// The platform of this build, in the words of the archive names.
pub fn target() -> Option<&'static str> {
    if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        Some("aarch64-apple-darwin")
    } else if cfg!(all(target_os = "macos", target_arch = "x86_64")) {
        Some("x86_64-apple-darwin")
    } else if cfg!(all(target_os = "windows", target_arch = "x86_64")) {
        Some("x86_64-pc-windows-msvc")
    } else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        Some("x86_64-unknown-linux-gnu")
    } else if cfg!(all(target_os = "linux", target_arch = "aarch64")) {
        Some("aarch64-unknown-linux-gnu")
    } else {
        None
    }
}

fn exe() -> &'static str {
    if cfg!(windows) {
        "gridpin-pro.exe"
    } else {
        "gridpin-pro"
    }
}

/// The public key the checksums are checked with. A test worker on this computer may bring its own test key
/// (`GRIDPIN_PRO_MINISIGN_PUB`, a file); against any other address the key printed on gridpin.dev is the only one.
fn public_key() -> String {
    if paid::local(&paid::api()) {
        if let Some(p) = std::env::var_os("GRIDPIN_PRO_MINISIGN_PUB") {
            if let Ok(k) = std::fs::read_to_string(p) {
                return k;
            }
        }
    }
    MINISIGN_PUB.to_string()
}

pub fn folder(data: &Path) -> PathBuf {
    data.join("pro")
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Installed {
    pub version: String,
    pub program: String,
    pub sha256: String,
    pub licence: String,
}

pub fn installed(data: &Path) -> Option<Installed> {
    serde_json::from_slice(&std::fs::read(folder(data).join("pro.json")).ok()?).ok()
}

pub fn sha256_file(path: &Path) -> Result<String> {
    let mut f =
        std::fs::File::open(path).with_context(|| format!("cannot read {}", path.display()))?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 16];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(format!("{:x}", h.finalize()))
}

/// The signature of the checksums, by the key given.
pub fn verify_sums(sums: &[u8], signature: &str, public: &str) -> Result<()> {
    let key_line = public
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty() && !l.starts_with("untrusted comment"))
        .ok_or_else(|| anyhow!("no public key"))?;
    let pk = minisign_verify::PublicKey::from_base64(key_line)
        .map_err(|e| anyhow!("public key: {e}"))?;
    let sig =
        minisign_verify::Signature::decode(signature).map_err(|e| anyhow!("signature: {e}"))?;
    pk.verify(sums, &sig, false)
        .map_err(|_| anyhow!("the signature of the checksums is not ours"))
}

/// The digest the checksums give for `name`.
pub fn sum_of(sums: &str, name: &str) -> Option<String> {
    sums.lines().find_map(|l| {
        let (h, n) = l.split_once("  ")?;
        (n.trim() == name && h.len() == 64 && h.bytes().all(|b| b.is_ascii_hexdigit()))
            .then(|| h.to_ascii_lowercase())
    })
}

/// A path inside an archive, kept only when it lies under `top/` and has plain parts: never `..`, a root, or a drive.
fn inside(top: &str, name: &Path) -> Option<PathBuf> {
    let rel = name.strip_prefix(top).ok()?;
    let mut out = PathBuf::new();
    for c in rel.components() {
        match c {
            Component::Normal(p) => out.push(p),
            Component::CurDir => {}
            _ => return None,
        }
    }
    Some(out)
}

/// Unpack `archive` (.tar.gz or .zip), whose entries must all lie under `top/`, into `into` (which must not exist).
pub fn extract(archive: &Path, top: &str, into: &Path, max: u64) -> Result<()> {
    if into.exists() {
        bail!("{} is in the way", into.display());
    }
    std::fs::create_dir_all(into)?;
    let r = extract_into(archive, top, into, max);
    if r.is_err() {
        let _ = std::fs::remove_dir_all(into);
    }
    r
}

fn write_entry(into: &Path, rel: &Path, mut from: impl Read, budget: &mut u64) -> Result<()> {
    let path = into.join(rel);
    if let Some(p) = path.parent() {
        std::fs::create_dir_all(p)?;
    }
    let mut out = std::fs::File::create(&path)?;
    let n = std::io::copy(&mut (&mut from).take(*budget + 1), &mut out)?;
    if n > *budget {
        bail!("the archive holds more than it may");
    }
    *budget -= n;
    Ok(())
}

fn extract_into(archive: &Path, top: &str, into: &Path, max: u64) -> Result<()> {
    let mut budget = max;
    let name = archive.to_string_lossy();
    if name.ends_with(".zip") {
        let mut z = zip::ZipArchive::new(std::fs::File::open(archive)?)?;
        for i in 0..z.len() {
            let e = z.by_index(i)?;
            let p = PathBuf::from(e.name().map_err(|err| anyhow!("{err}"))?.into_owned());
            let rel = inside(top, &p).ok_or_else(|| anyhow!("refusing {:?} in the archive", p))?;
            if e.is_dir() {
                std::fs::create_dir_all(into.join(&rel))?;
            } else if e.is_file() && !rel.as_os_str().is_empty() {
                write_entry(into, &rel, e, &mut budget)?;
            } else {
                bail!("refusing {:?} in the archive", p);
            }
        }
    } else if name.ends_with(".tar.gz") {
        let gz = flate2::read::GzDecoder::new(std::fs::File::open(archive)?);
        let mut t = tar::Archive::new(gz);
        for e in t.entries()? {
            let e = e?;
            let p = e.path()?.into_owned();
            let rel = inside(top, &p).ok_or_else(|| anyhow!("refusing {:?} in the archive", p))?;
            match e.header().entry_type() {
                tar::EntryType::Directory => std::fs::create_dir_all(into.join(&rel))?,
                tar::EntryType::Regular if !rel.as_os_str().is_empty() => {
                    let mode = e.header().mode().unwrap_or(0o644);
                    write_entry(into, &rel, e, &mut budget)?;
                    #[cfg(unix)]
                    {
                        use std::os::unix::fs::PermissionsExt;
                        std::fs::set_permissions(
                            into.join(&rel),
                            std::fs::Permissions::from_mode(mode & 0o755),
                        )?;
                    }
                    #[cfg(not(unix))]
                    let _ = mode;
                }
                tar::EntryType::XHeader | tar::EntryType::XGlobalHeader => {}
                _ => bail!("refusing {:?} in the archive", p),
            }
        }
    } else {
        bail!("not an archive this program reads");
    }
    Ok(())
}

/// "0.1.10" ≥ "0.1.4": numbers, never text.
pub fn version_at_least(v: &str, min: [u64; 3]) -> bool {
    let n: Vec<u64> = v.split('.').map(|x| x.parse().unwrap_or(0)).collect();
    n.len() == 3 && [n[0], n[1], n[2]] >= min
}

/// What `gridpin-pro --about` says, read line by line.
#[derive(Serialize, Clone, Debug, PartialEq, Default)]
pub struct About {
    pub version: String,
    pub org: String,
    pub until: String,
    pub expired: bool,
    pub development: bool,
    pub problem: Option<String>,
}

pub fn read_about(text: &str) -> About {
    let mut a = About::default();
    for l in text.lines().map(str::trim) {
        if let Some(v) = l.strip_prefix("gridpin-pro ") {
            if a.version.is_empty() {
                a.version = v.split_whitespace().next().unwrap_or("").to_string();
            }
        } else if let Some(rest) = l.strip_prefix("issued to: ") {
            a.org = rest.split_whitespace().next().unwrap_or("").to_string();
            a.until = rest
                .split("valid until ")
                .nth(1)
                .map(|u| u.trim().chars().take(10).collect())
                .unwrap_or_default();
        } else if l.starts_with("development build") {
            a.development = true;
        } else if l.starts_with("the licence has expired") {
            a.expired = true;
        } else if l.starts_with("licence:") {
            a.problem = Some(l.trim_start_matches("licence:").trim().to_string());
        }
    }
    a
}

/// Run the installed program with `args` (each one of `PRO_ARGS`), after checking its digest.
pub fn run(data: &Path, args: &[&str]) -> Result<std::process::Output> {
    let args: Vec<Arg> = args.iter().map(|a| Arg::Word(a)).collect();
    let child = spawn(data, &args)?;
    child.wait_with_output().map_err(|e| anyhow!("{e}"))
}

/// Start the installed program, after checking its digest; the caller waits for it or stops it.
pub fn spawn(data: &Path, args: &[Arg]) -> Result<std::process::Child> {
    for a in args {
        if let Arg::Word(w) = a {
            if !PRO_ARGS.contains(w) {
                bail!("the window does not pass {w} to gridpin-pro");
            }
        }
        if let Arg::Near(v) = a {
            if !near_value_ok(v) {
                bail!("the window does not pass {v} to gridpin-pro");
            }
        }
        if let Arg::Append(v) = a {
            if !append_value_ok(v) {
                bail!("the window does not pass {v} to gridpin-pro");
            }
        }
    }
    let i = installed(data).ok_or_else(|| anyhow!("The Pro tools are not on this computer."))?;
    let program = PathBuf::from(&i.program);
    if !program.starts_with(folder(data)) || sha256_file(&program)? != i.sha256 {
        bail!("The Pro tools on this computer have changed since they were checked. Get them again from your subscription.");
    }
    let mut cmd = Command::new(&program);
    for a in args {
        match a {
            Arg::Word(w) => cmd.arg(w),
            Arg::Path(p) => cmd.arg(p),
            Arg::Near(v) | Arg::Append(v) => cmd.arg(v),
        };
    }
    cmd.env("GRIDPIN_PRO_LICENSE", &i.licence)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    cmd.spawn().map_err(|e| {
        anyhow!(
            "The Pro tools could not start ({e}). An antivirus may have stopped {}.",
            program.display()
        )
    })
}

/// Whether the installed gridpin-pro takes an option of `batch` (`--answers`, `--progress`): its `batch --help` names
/// it. Older versions do not, and then the window does not pass it and gridpin-pro works as before. Asked once per
/// installed program.
pub fn takes(data: &Path, option: &str) -> bool {
    static SEEN: std::sync::Mutex<Option<(String, String)>> = std::sync::Mutex::new(None);
    let Some(i) = installed(data) else {
        return false;
    };
    let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    if seen.as_ref().is_none_or(|(sha, _)| *sha != i.sha256) {
        let help = run(data, &["batch", "--help"])
            .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
            .unwrap_or_default();
        *seen = Some((i.sha256, help));
    }
    help_names(&seen.as_ref().unwrap().1, option)
}

pub fn takes_answers(data: &Path) -> bool {
    takes(data, "--answers")
}

fn help_names(help: &str, option: &str) -> bool {
    help.lines().any(|l| {
        l.trim_start()
            .strip_prefix(option)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with(' ') || rest.starts_with('\t'))
    })
}

pub fn about(data: &Path) -> Result<About> {
    let o = run(data, &["--about"])?;
    let mut text = String::from_utf8_lossy(&o.stdout).into_owned();
    text.push_str(&String::from_utf8_lossy(&o.stderr));
    let a = read_about(&text);
    if a.version.is_empty() {
        bail!("The Pro tools did not say their version.");
    }
    Ok(a)
}

/// The files of this platform in the subscription: (archive, checksums, signature, licence).
pub fn offered(s: &Subscription) -> Option<(Software, Software, Software, Software)> {
    let t = target()?;
    let find = |f: &dyn Fn(&Software) -> bool| s.software.iter().find(|x| f(x)).cloned();
    let archive = find(&|x| {
        x.kind == "software"
            && x.name.contains(t)
            && (x.name.ends_with(".tar.gz") || x.name.ends_with(".zip"))
    })?;
    let sums = find(&|x| x.name.ends_with("-SHA256SUMS"))?;
    let sig = find(&|x| x.name.ends_with("-SHA256SUMS.minisig"))?;
    let lic = find(&|x| x.kind == "licence")?;
    Some((archive, sums, sig, lic))
}

/// Get, check and unpack the Pro tools of this platform and the licence; then ask the program who it is. Whatever the
/// outcome, nothing half-fetched stays behind.
pub fn install(data: &Path, key: &str, s: &Subscription) -> Result<(Installed, About), Refusal> {
    let r = install_inner(data, key, s);
    let _ = std::fs::remove_dir_all(folder(data).join("incoming"));
    r
}

fn install_inner(data: &Path, key: &str, s: &Subscription) -> Result<(Installed, About), Refusal> {
    let other = |e: anyhow::Error| Refusal::Other(format!("{e:#}"));
    let (archive, sums, sig, lic) = offered(s).ok_or_else(|| {
        Refusal::Other(match target() {
            Some(t) => format!("Your subscription offers no Pro tools for this computer ({t})."),
            None => "There are no Pro tools for this kind of computer.".into(),
        })
    })?;
    let top = archive
        .name
        .trim_end_matches(".tar.gz")
        .trim_end_matches(".zip")
        .to_string();
    let version = top
        .strip_prefix("gridpin-pro-")
        .and_then(|r| r.split('-').next())
        .filter(|v| version_at_least(v, [0, 0, 0]))
        .ok_or_else(|| Refusal::Other(format!("cannot read the version of {}", archive.name)))?
        .to_string();
    if !version_at_least(&version, MIN_VERSION) {
        return Err(Refusal::Other(format!(
            "Your subscription offers Pro tools {version}; this window needs {}.{}.{} or newer.",
            MIN_VERSION[0], MIN_VERSION[1], MIN_VERSION[2]
        )));
    }
    let dir = folder(data);
    let incoming = dir.join("incoming");
    let _ = std::fs::remove_dir_all(&incoming);
    std::fs::create_dir_all(&incoming).map_err(|e| other(e.into()))?;
    for f in [&sums, &sig, &archive, &lic] {
        paid::fetch_linked(key, &f.name, &incoming.join(&f.name), f.size, &mut |_| true)?;
    }
    let sums_bytes = std::fs::read(incoming.join(&sums.name)).map_err(|e| other(e.into()))?;
    let sig_text =
        std::fs::read_to_string(incoming.join(&sig.name)).map_err(|e| other(e.into()))?;
    verify_sums(&sums_bytes, &sig_text, &public_key()).map_err(other)?;
    let want = sum_of(&String::from_utf8_lossy(&sums_bytes), &archive.name).ok_or_else(|| {
        Refusal::Other(format!("{} is not in the signed checksums", archive.name))
    })?;
    let got = sha256_file(&incoming.join(&archive.name)).map_err(other)?;
    if got != want {
        return Err(Refusal::Other(format!(
            "{} does not match its signed checksum and was not kept.",
            archive.name
        )));
    }
    let new = dir.join(format!("{version}.new"));
    let _ = std::fs::remove_dir_all(&new);
    extract(&incoming.join(&archive.name), &top, &new, PROGRAM_BYTES).map_err(other)?;
    let program_new = new.join(exe());
    if !program_new.is_file() {
        let _ = std::fs::remove_dir_all(&new);
        return Err(Refusal::Other("The archive holds no program.".into()));
    }
    let target_dir = dir.join(&version);
    let _ = std::fs::remove_dir_all(&target_dir);
    std::fs::rename(&new, &target_dir).map_err(|e| other(e.into()))?;
    let licence = dir.join("gridpin-pro.lic");
    std::fs::rename(incoming.join(&lic.name), &licence).map_err(|e| other(e.into()))?;
    let program = target_dir.join(exe());
    let i = Installed {
        version,
        sha256: sha256_file(&program).map_err(other)?,
        program: program.display().to_string(),
        licence: licence.display().to_string(),
    };
    std::fs::write(dir.join("pro.json"), serde_json::to_vec_pretty(&i).unwrap())
        .map_err(|e| other(e.into()))?;
    let _ = std::fs::remove_dir_all(&incoming);
    let a = about(data).map_err(other)?;
    Ok((i, a))
}

pub fn layers_dir(data: &Path, cc: &str) -> PathBuf {
    folder(data).join("layers").join(cc)
}

/// The folder gridpin-pro takes with `--layers` for a country, when its archive is unpacked.
pub fn layers_of(data: &Path, cc: &str) -> Option<PathBuf> {
    let p = layers_dir(data, cc).join("layers");
    p.join("layers.json").is_file().then_some(p)
}

/// Delete a country's unpacked layers; nothing else of the Pro tools is touched.
pub fn remove_layers(data: &Path, cc: &str) -> Result<()> {
    if cc.is_empty() || !cc.bytes().all(|b| b.is_ascii_lowercase()) {
        bail!("no such country: {cc}");
    }
    let d = layers_dir(data, cc);
    if d.exists() {
        std::fs::remove_dir_all(&d)?;
    }
    Ok(())
}

/// "us-layers-2026.12.2.tar.gz" → "us".
pub fn layers_country(name: &str) -> Option<String> {
    let (cc, rest) = name.split_once("-layers-")?;
    (cc.len() == 2
        && cc.bytes().all(|b| b.is_ascii_lowercase())
        && rest.ends_with(".tar.gz")
        && paid::plain_name(name))
    .then(|| cc.to_string())
}

/// Get one country's layers archive and unpack it into a folder of its own.
pub fn install_layers(
    data: &Path,
    key: &str,
    f: &Software,
    got: &mut dyn FnMut(u64) -> bool,
) -> Result<PathBuf, Refusal> {
    let r = install_layers_inner(data, key, f, got);
    let _ = std::fs::remove_dir_all(folder(data).join("incoming"));
    r
}

fn install_layers_inner(
    data: &Path,
    key: &str,
    f: &Software,
    got: &mut dyn FnMut(u64) -> bool,
) -> Result<PathBuf, Refusal> {
    let other = |e: anyhow::Error| Refusal::Other(format!("{e:#}"));
    let cc =
        layers_country(&f.name).ok_or_else(|| Refusal::Other(format!("refusing {}", f.name)))?;
    let incoming = folder(data).join("incoming");
    std::fs::create_dir_all(&incoming).map_err(|e| other(e.into()))?;
    let archive = incoming.join(&f.name);
    if let Ok(free) = crate::countries::free_space(&incoming) {
        if free < f.size.saturating_mul(3) {
            return Err(Refusal::Other(format!(
                "not enough space:{}:{free}",
                f.size.saturating_mul(3)
            )));
        }
    }
    paid::fetch_linked(key, &f.name, &archive, f.size, got)?;
    got(f.size);
    let new = folder(data).join("layers").join(format!("{cc}.new"));
    let _ = std::fs::remove_dir_all(&new);
    let r = extract(&archive, "", &new, LAYERS_BYTES);
    let _ = std::fs::remove_file(&archive);
    r.map_err(other)?;
    let registry = new.join("layers").join("layers.json");
    let ok = std::fs::read(&registry)
        .ok()
        .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
        .is_some();
    if !ok {
        let _ = std::fs::remove_dir_all(&new);
        return Err(Refusal::Other(
            "The layers archive holds no readable layers.json and was not kept.".into(),
        ));
    }
    let dest = layers_dir(data, &cc);
    let _ = std::fs::remove_dir_all(&dest);
    std::fs::rename(&new, &dest).map_err(|e| other(e.into()))?;
    Ok(dest.join("layers"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vector() -> serde_json::Value {
        serde_json::from_str(include_str!("../testdata/minisign_vector.json")).unwrap()
    }

    #[test]
    fn only_checksums_signed_by_the_key_given_are_taken() {
        let v = vector();
        let (public, sums, sig) = (
            v["public"].as_str().unwrap(),
            v["sums"].as_str().unwrap(),
            v["signature"].as_str().unwrap(),
        );
        verify_sums(sums.as_bytes(), sig, public).unwrap();
        let mut forged = sums.to_string();
        forged.replace_range(0..1, "b");
        assert!(
            verify_sums(forged.as_bytes(), sig, public).is_err(),
            "a changed checksum line"
        );
        assert!(
            verify_sums(sums.as_bytes(), sig, MINISIGN_PUB).is_err(),
            "the release key does not take a test signature"
        );
    }

    #[test]
    fn the_release_key_is_the_one_printed_for_buyers() {
        assert!(MINISIGN_PUB.contains("RWQd+RBsUbJ7HAPpSQPk+/gKUtz3wqoF6qbZnNJ63mS3acMNVmA6zOUh"));
    }

    #[test]
    fn a_checksum_is_read_for_the_exact_name_only() {
        let h = "ab".repeat(32);
        let sums = format!("{h}  gridpin-pro-0.1.4-aarch64-apple-darwin.tar.gz\n{}  gridpin-pro-0.1.4-x86_64-apple-darwin.tar.gz\n", "cd".repeat(32));
        assert_eq!(
            sum_of(&sums, "gridpin-pro-0.1.4-aarch64-apple-darwin.tar.gz"),
            Some(h)
        );
        assert_eq!(
            sum_of(&sums, "gridpin-pro-0.1.4-aarch64-apple-darwin"),
            None
        );
        assert_eq!(sum_of("zz  x.tar.gz\n", "x.tar.gz"), None);
    }

    fn tar_gz(path: &Path, entries: &[(&str, &[u8], tar::EntryType)]) {
        let f = std::fs::File::create(path).unwrap();
        let gz = flate2::write::GzEncoder::new(f, flate2::Compression::fast());
        let mut b = tar::Builder::new(gz);
        for (name, data, kind) in entries {
            let mut h = tar::Header::new_gnu();
            h.set_entry_type(*kind);
            h.set_size(data.len() as u64);
            h.set_mode(0o755);
            if *kind == tar::EntryType::Symlink {
                h.set_link_name("/etc/passwd").unwrap();
            }
            // set_path refuses "..": write the raw name as an archive made elsewhere would carry it
            let bytes = name.as_bytes();
            h.as_old_mut().name[..bytes.len()].copy_from_slice(bytes);
            h.set_cksum();
            b.append(&h, *data).unwrap();
        }
        b.into_inner().unwrap().finish().unwrap();
    }

    fn tmp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("gp-desktop-pro-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn an_archive_unpacks_only_inside_its_own_folder() {
        let d = tmp("tar");
        let good = d.join("good.tar.gz");
        tar_gz(
            &good,
            &[
                ("top/gridpin-pro", b"bin", tar::EntryType::Regular),
                ("top/EULA.md", b"eula", tar::EntryType::Regular),
            ],
        );
        extract(&good, "top", &d.join("out"), 1000).unwrap();
        assert_eq!(std::fs::read(d.join("out/gridpin-pro")).unwrap(), b"bin");
        for (tag, name, kind) in [
            ("dotdot", "top/../evil", tar::EntryType::Regular),
            ("abs", "/tmp/evil", tar::EntryType::Regular),
            ("other", "elsewhere/x", tar::EntryType::Regular),
            ("link", "top/link", tar::EntryType::Symlink),
        ] {
            let a = d.join(format!("{tag}.tar.gz"));
            tar_gz(&a, &[(name, b"x", kind)]);
            let out = d.join(format!("out-{tag}"));
            assert!(extract(&a, "top", &out, 1000).is_err(), "{tag}");
            assert!(!out.exists(), "{tag}: nothing is kept");
        }
        let big = d.join("big.tar.gz");
        tar_gz(
            &big,
            &[
                ("top/a", &[0u8; 600], tar::EntryType::Regular),
                ("top/b", &[0u8; 600], tar::EntryType::Regular),
            ],
        );
        assert!(
            extract(&big, "top", &d.join("out-big"), 1000).is_err(),
            "more than the budget"
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn about_is_read_line_by_line() {
        let a = read_about("gridpin-pro 0.1.4\ndevelopment build (sample line)\nissued to: o-0123456789abcdef0123 (pro), valid until 2026-12-11\nthe licence has expired; commands stop after 2027-01-10. Renew…\nproprietary software; use is governed by the gridpin-pro EULA 1.0\n");
        assert_eq!(
            (a.version.as_str(), a.org.as_str(), a.until.as_str()),
            ("0.1.4", "o-0123456789abcdef0123", "2026-12-11")
        );
        assert!(a.expired && a.development && a.problem.is_none());
        let none = read_about(
            "gridpin-pro 0.1.4\nlicence: no licence file found. Download gridpin-pro.lic …\n",
        );
        assert!(none.org.is_empty() && none.problem.is_some());
    }

    #[test]
    fn versions_compare_by_number() {
        assert!(version_at_least("0.1.10", [0, 1, 4]));
        assert!(version_at_least("0.1.4", [0, 1, 4]));
        assert!(!version_at_least("0.1.3", [0, 1, 4]));
        assert!(!version_at_least("0.1", [0, 1, 4]));
    }

    #[test]
    fn a_changed_program_is_not_started() {
        let d = tmp("run");
        let dir = folder(&d).join("0.1.4");
        std::fs::create_dir_all(&dir).unwrap();
        let program = dir.join(exe());
        std::fs::write(&program, b"#!/bin/sh\necho gridpin-pro 0.1.4\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let i = Installed {
            version: "0.1.4".into(),
            sha256: sha256_file(&program).unwrap(),
            program: program.display().to_string(),
            licence: folder(&d).join("gridpin-pro.lic").display().to_string(),
        };
        std::fs::write(folder(&d).join("pro.json"), serde_json::to_vec(&i).unwrap()).unwrap();
        #[cfg(unix)]
        assert_eq!(about(&d).unwrap().version, "0.1.4");
        let e = run(&d, &["--secret"]).unwrap_err().to_string();
        assert!(
            e.contains("does not pass --secret"),
            "an argument outside PRO_ARGS: {e}"
        );
        std::fs::write(&program, b"#!/bin/sh\necho gridpin-pro 9.9.9\n").unwrap();
        let e = about(&d).unwrap_err().to_string();
        assert!(e.contains("changed since they were checked"), "{e}");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// Every word a file of the window hands to `spawn` is one `spawn` lets through (15.12.2026: `--risk` and `audit`
    /// were written into the runs and not into the list, and the window refused its own step).
    #[test]
    fn every_word_the_window_hands_to_gridpin_pro_is_in_the_list() {
        let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut seen = 0;
        for f in std::fs::read_dir(src).unwrap().flatten() {
            let text = std::fs::read_to_string(f.path()).unwrap();
            for part in text.split("Arg::Word(\"").skip(1) {
                let w = part.split('"').next().unwrap();
                assert!(
                    PRO_ARGS.contains(&w),
                    "{} hands over {w}",
                    f.path().display()
                );
                seen += 1;
            }
        }
        assert!(seen > 20, "only {seen} words were read");
    }

    #[test]
    fn the_answers_are_passed_only_to_a_gridpin_pro_whose_help_names_them() {
        let new = "Options:\n      --column <COLUMN>\n      --answers <ANSWERS>\n          answers found before\n";
        assert!(help_names(new, "--answers"));
        assert!(
            !help_names(new, "--answer"),
            "the start of another option is not the option"
        );
        let old = "Options:\n      --column <COLUMN>\n          the address column, see --answers elsewhere\n";
        assert!(
            !help_names(old, "--answers"),
            "a word in a description is no option"
        );
        assert!(!help_names("", "--answers"));
    }

    #[test]
    fn the_layers_of_a_country_go_alone() {
        let data = std::env::temp_dir().join(format!("gp-layers-{}", std::process::id()));
        let d = layers_dir(&data, "rs").join("layers");
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(
            d.join("layers.json"),
            r#"{"rs":{"poi":"rs/p.bin","regions":{"county":"c"}}}"#,
        )
        .unwrap();
        std::fs::create_dir_all(layers_dir(&data, "fr")).unwrap();
        assert!(layers_of(&data, "rs").is_some());
        remove_layers(&data, "rs").unwrap();
        assert!(layers_of(&data, "rs").is_none());
        assert!(
            layers_dir(&data, "fr").exists(),
            "another country's layers stay"
        );
        assert!(remove_layers(&data, "../x").is_err());
        std::fs::remove_dir_all(&data).unwrap();
    }

    #[test]
    fn layers_archives_are_named_by_country() {
        assert_eq!(
            layers_country("us-layers-2026.12.2.tar.gz").as_deref(),
            Some("us")
        );
        assert_eq!(layers_country("gridpin-pro.lic"), None);
        assert_eq!(layers_country("../us-layers-2026.12.tar.gz"), None);
    }
}
