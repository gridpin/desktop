//! The place names of a country (`<cc>_poi.bin` of the release): a free file beside the address sheet, so that a row
//! naming a station, a museum or a shop is found by its name when the address answer is empty or weak.
//!
//! The files, their sizes and SHA-256 come from `places.json`, written at each release by `places_registry.py` from
//! the release's SHA256SUMS; a file is downloaded and checked the way an address sheet is (`countries::start/finish`).

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use gridpin::sheets::Sheet;
use serde::Deserialize;

const REGISTRY: &str = include_str!("../places.json");

#[derive(Deserialize)]
pub struct Registry {
    pub release: String,
    pub files: Vec<File>,
}

#[derive(Deserialize, Clone)]
pub struct File {
    pub code: String,
    pub file: String,
    pub size: u64,
    pub sha256: String,
}

pub fn registry() -> &'static Registry {
    static PARSED: OnceLock<Registry> = OnceLock::new();
    PARSED.get_or_init(|| {
        serde_json::from_str(REGISTRY).expect("places.json is checked in the tests")
    })
}

/// The place-name file of a country as a sheet of the release: the download and its check are those of a sheet.
pub fn sheet(code: &str) -> Option<Sheet> {
    let f = registry().files.iter().find(|f| f.code == code)?;
    Some(Sheet {
        code: f.code.clone(),
        name: format!("{} place names", f.code),
        file: f.file.clone(),
        size: f.size,
        sha256: f.sha256.clone(),
        doi: String::new(),
    })
}

/// The file on this computer, when the whole of it is here.
pub fn here(data: &Path, code: &str) -> Option<PathBuf> {
    let s = sheet(code)?;
    let p = crate::countries::file_of(data, &s);
    std::fs::metadata(&p)
        .is_ok_and(|m| m.len() == s.size)
        .then_some(p)
}

/// Delete the place names of a country and a stopped download of them; the address sheet stays.
pub fn remove(data: &Path, code: &str) -> u64 {
    let Some(s) = sheet(code) else { return 0 };
    let mut freed = 0;
    for p in [
        crate::countries::file_of(data, &s),
        crate::countries::part_of(data, &s),
    ] {
        if let Ok(m) = std::fs::metadata(&p) {
            if std::fs::remove_file(&p).is_ok() {
                freed += m.len();
            }
        }
    }
    freed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_place_names_are_of_the_release_of_the_sheets_and_of_its_countries() {
        let r = registry();
        assert_eq!(
            r.release,
            gridpin::sheets::registry().release,
            "run places_registry.py with the new release"
        );
        for f in &r.files {
            assert!(
                crate::countries::sheet(&f.code).is_ok(),
                "{} is no country of the release",
                f.code
            );
            assert_eq!(f.file, format!("{}_poi.bin", f.code));
            assert_eq!(f.sha256.len(), 64);
            assert!(f.size > 0);
        }
        assert!(!r.files.is_empty());
    }

    #[test]
    fn the_place_names_are_downloaded_from_the_release_and_lie_beside_the_sheet() {
        let s = sheet("rs").unwrap();
        assert!(s.url().ends_with("/rs_poi.bin"), "{}", s.url());
        assert_eq!(sheet("xx"), None);
        let data = std::env::temp_dir().join(format!("gp-places-{}", std::process::id()));
        let p = crate::countries::file_of(&data, &s);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, b"short").unwrap();
        assert_eq!(
            here(&data, "rs"),
            None,
            "a file of another size is not the release file"
        );
        assert_eq!(remove(&data, "rs"), 5);
        assert!(!p.exists());
        std::fs::remove_dir_all(&data).unwrap();
    }

    /// The window finds a place by its name only with the place names: «Hram Svetog Save, Beograd» is the street of
    /// Svetog Save in Surčin, 11 km away, on the sheet alone, and the church with them.
    #[test]
    fn a_row_naming_a_place_is_found_by_its_name_only_with_the_place_names() {
        let Some(dir) = std::env::var_os("GRIDPIN_TEST_DATA").map(PathBuf::from) else {
            eprintln!("GRIDPIN_TEST_DATA is not set: the sheets of Serbia are needed");
            return;
        };
        let sheet = gridpin::query::Index::open(&dir.join("rs.bin")).unwrap();
        let places = gridpin::query::Index::open_poi(&dir.join("rs_poi.bin")).unwrap();
        let q = "Hram Svetog Save, Beograd";
        let far = |h: &gridpin::query::Hit| {
            let (dy, dx) = (
                (h.lat - 44.79807) * 111_000.0,
                (h.lon - 20.46892) * 79_000.0,
            );
            (dy * dy + dx * dx).sqrt()
        };
        let alone = crate::look::hit_of(&sheet, None, q).unwrap();
        let with = crate::look::hit_of(&sheet, Some(&places), q).unwrap();
        assert!(
            far(&alone) > 5_000.0,
            "the sheet alone answered {} m away",
            far(&alone)
        );
        assert!(
            far(&with) < 300.0,
            "with the place names the answer is {} m away",
            far(&with)
        );
        assert!(with.flags.iter().any(|f| *f == "poi_layer"));
    }
}
