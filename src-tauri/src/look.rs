//! One address or one point, asked without a table. The answers are those of the table: the same engine, the same verdict.

use gridpin::extras::{postal, postal_layout_of, SHEET_LAYOUT};
use gridpin::query::{hit_is_weak, query_cascade, Hit, Index};
use serde::Serialize;

use crate::{points, table};

/// How many answers the card lists: the best one and what else it may be.
const ANSWERS: usize = 4;

#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct Look {
    pub lat: f64,
    pub lon: f64,
    /// The street and the number the way the country writes them; the town alone when no street was found.
    pub address: String,
    /// The rest of the address: postcode, town, region.
    pub town: String,
    pub precision: String,
    pub check: bool,
    pub reason: String,
    /// From the point asked to this address; none when an address was asked.
    pub metres: Option<f64>,
}

fn look_of(idx: &Index, h: &Hit, check: bool, reason: String) -> Look {
    let whole = postal(h, Some(postal_layout_of(SHEET_LAYOUT, idx)));
    let mut lines = whole
        .split(['\n'])
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(str::to_string);
    Look {
        lat: h.lat,
        lon: h.lon,
        address: lines.next().unwrap_or_default(),
        town: lines.collect::<Vec<_>>().join(", "),
        precision: h.precision.to_string(),
        check,
        reason,
        metres: h.distance_m,
    }
}

/// The engine's first answer to a query. A panic inside the engine is no answer, never a crash (as `batch` does,
/// R7-H08).
pub fn hit_of(idx: &Index, places: Option<&Index>, q: &str) -> Option<Hit> {
    if q.is_empty() {
        return None;
    }
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        query_cascade(idx, places, q, 1)
    }))
    .unwrap_or_default()
    .into_iter()
    .next()
}

/// The answer to an address as a row of a table gets it, then the other places of that address: those the engine stands
/// behind, or the list would name streets that only look like it.
pub fn by_address(idx: &Index, places: Option<&Index>, text: &str) -> Vec<Look> {
    let text = text.trim();
    // the first answer is asked alone, as for a row: asked with others, the engine may put another one first
    let first = query_cascade(idx, places, text, 1);
    let Some(best) = first.first() else {
        return Vec::new();
    };
    let look = |h: &Hit| {
        look_of(
            idx,
            h,
            table::verdict(Some(h)) == "check",
            table::check_reason(Some(h)).to_string(),
        )
    };
    let mut out = vec![look(best)];
    for h in query_cascade(idx, places, text, ANSWERS) {
        let one = look(&h);
        let known = out.iter().any(|o| {
            (o.address == one.address && o.town == one.town)
                || (o.lat == one.lat && o.lon == one.lon)
        });
        if !known && !hit_is_weak(&h) && !matches!(h.precision, "city") && out.len() < ANSWERS {
            out.push(one);
        }
    }
    out
}

/// The known addresses nearest to a point, the nearest first.
pub fn by_point(idx: &Index, lat: f64, lon: f64) -> Result<Vec<Look>, String> {
    Ok(idx
        .reverse(lat, lon, ANSWERS)?
        .iter()
        .map(|h| {
            let far = h.precision != "house";
            let reason = if far {
                "no address is known at this point, this is the nearest one"
            } else {
                ""
            };
            look_of(idx, h, far, reason.to_string())
        })
        .collect())
}

#[derive(Serialize)]
pub struct TrialRow {
    pub hit: serde_json::Value,
    pub data_date: Option<String>,
    /// The verdict and the reason of a point: they are not those of an address.
    pub point: Option<(String, String)>,
}

/// The answer of one first row, the same the run will give it. A panic inside the engine is no answer, never a crash.
pub fn trial(idx: &Index, places: Option<&Index>, query: &str, of_points: bool) -> TrialRow {
    let hit = if of_points {
        points::nearest(idx, query)
    } else {
        hit_of(idx, places, query)
    };
    let mut cells = points::cells(hit.as_ref());
    let n = cells.len();
    TrialRow {
        hit: serde_json::to_value(&hit).unwrap_or_default(),
        data_date: data_date(idx),
        point: of_points.then(|| (cells.remove(n - 3), cells.remove(n - 3))),
    }
}

/// The date of the data of a country file: the Overture release it was built from ("2026-11-18.0" → "2026-11-18").
pub fn data_date(idx: &Index) -> Option<String> {
    idx.meta()
        .iter()
        .find(|(k, _)| k == "source_release")
        .map(|(_, v)| v.chars().take(10).collect::<String>())
        .filter(|d| d.len() == 10 && d.as_bytes()[4] == b'-')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sheet(name: &str) -> Option<Index> {
        let d = std::env::var_os("GRIDPIN_TEST_DATA")?;
        Index::open(&std::path::Path::new(&d).join(name)).ok()
    }

    #[test]
    fn an_address_gives_its_point_and_the_other_places_of_that_address() {
        let Some(idx) = sheet("rs.bin") else { return };
        let a = by_address(&idx, None, " Knez Mihailova 5, Beograd ");
        assert_eq!(
            (a[0].address.as_str(), a[0].check, a[0].metres),
            ("Kneza Mihaila 5", false, None)
        );
        assert!(a[0].town.starts_with("Stari Grad"), "{:?}", a[0]);
        assert!(
            (a[0].lat - 44.81545).abs() < 1e-3 && (a[0].lon - 20.45939).abs() < 1e-3,
            "{:?}",
            a[0]
        );
        // streets of the same name in the villages round the city
        assert!(
            a.len() > 1 && a[1..].iter().all(|o| o.town != a[0].town),
            "{a:?}"
        );
        // a number the street does not have is the nearest house, and the card says so
        let b = by_address(&idx, None, "Terazije 999, Beograd");
        assert!(b[0].check && b[0].reason.contains("nearest house"), "{b:?}");
        assert!(by_address(&idx, None, "Moonlight Street 7, Beograd").is_empty());
        assert!(by_address(&idx, None, "  ").is_empty());
    }

    #[test]
    fn a_point_gives_the_nearest_addresses_with_their_distance() {
        let Some(idx) = sheet("rs.bin") else { return };
        let a = by_point(&idx, 44.8125, 20.4612).unwrap();
        assert_eq!(a[0].address, "Terazije 26");
        assert!(!a[0].check && a[0].reason.is_empty());
        let m: Vec<f64> = a.iter().map(|x| x.metres.unwrap()).collect();
        assert!(m[0] < 30.0 && m.windows(2).all(|w| w[0] <= w[1]), "{m:?}");
        // in a field: the address is there, with a word that it is not at the point
        let f = by_point(&idx, 44.2, 21.3).unwrap();
        assert!(f[0].check && f[0].metres.unwrap() > 50.0, "{f:?}");
        assert!(by_point(&idx, 43.0, 15.0).unwrap().is_empty(), "the sea");
        assert!(by_point(&idx, 91.0, 0.0).is_err());
    }

    /// The examples Tab fills in show every outcome: the first is found, some are to check, one is not found.
    #[test]
    fn the_examples_of_each_country_show_every_verdict() {
        let all: std::collections::BTreeMap<String, Vec<String>> =
            serde_json::from_str(include_str!("../../ui/examples.json")).unwrap();
        for (code, list) in &all {
            let name = match code.as_str() {
                "fr" => "france.bin".to_string(),
                "de" => "de_next.bin".to_string(),
                c => format!("{c}.bin"),
            };
            let Some(idx) = sheet(&name) else { continue };
            let v: Vec<&str> = list
                .iter()
                .map(|q| table::verdict(query_cascade(&idx, None, q, 1).first()))
                .collect();
            let k = |w: &str| v.iter().filter(|x| **x == w).count();
            assert_eq!(v[0], "found", "{code}: {}", list[0]);
            assert!(
                k("found") >= 4 && k("check") >= 1 && k("none") == 1,
                "{code}: {v:?}"
            );
        }
    }
}
