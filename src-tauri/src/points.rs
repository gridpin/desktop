//! A table of coordinates: which columns hold them, and the nearest known address of each point.
//! A run over points is an ordinary run whose queries are "lat, lon"; its file has one column more, the distance.

use gridpin::query::{Hit, Index};
use serde::Serialize;

use crate::table::{
    added_columns, answer_cells, country_of_rows, guess_columns, norm, Summary, Table,
};

pub const DISTANCE: &str = "gp_distance_m";

const LAT: [&str; 9] = [
    "lat",
    "latitude",
    "latitud",
    "latitudine",
    "breitengrad",
    "breedtegraad",
    "szerokość",
    "широта",
    "ширина",
];
const LON: [&str; 12] = [
    "lon",
    "lng",
    "long",
    "longitude",
    "longitud",
    "longitudine",
    "längengrad",
    "lengtegraad",
    "długość",
    "долгота",
    "дужина",
    "dužina",
];

fn named(header: &str, words: &[&str]) -> bool {
    norm(header)
        .split(|c: char| !c.is_alphabetic())
        .any(|w| words.contains(&w))
}

/// Whether the name of a column says latitude or longitude.
pub fn is_point_name(header: &str) -> bool {
    named(header, &LAT) || named(header, &LON)
}

/// One number of a point: "40.7484", "40,7484", "-73.98°", "73.98 W".
fn number(text: &str) -> Option<f64> {
    let t = text.trim().trim_end_matches('°').trim();
    let (t, sign) = match t.chars().last() {
        Some('N' | 'n' | 'E' | 'e') => (&t[..t.len() - 1], 1.0),
        Some('S' | 's' | 'W' | 'w') => (&t[..t.len() - 1], -1.0),
        _ => (t, 1.0),
    };
    let t = t.trim().trim_end_matches('°').trim().replace(',', ".");
    if !t.starts_with(|c: char| c.is_ascii_digit() || matches!(c, '-' | '+' | '.')) {
        return None;
    }
    t.parse::<f64>()
        .ok()
        .filter(|v| v.is_finite())
        .map(|v| v * sign)
}

/// The point of a row: two numbers with a comma, a semicolon or a space between them, the latitude first.
pub fn point_of(text: &str) -> Option<(f64, f64)> {
    let text = text
        .trim()
        .trim_matches(|c| matches!(c, '(' | ')' | '[' | ']'));
    let parts = [", ", ";", ",", "\t", " "].iter().find_map(|s| {
        let p: Vec<&str> = text
            .split(s)
            .map(str::trim)
            .filter(|p| !p.is_empty())
            .collect();
        (p.len() == 2).then_some(p)
    })?;
    let (lat, lon) = (number(parts[0])?, number(parts[1])?);
    (lat.abs() <= 90.0 && lon.abs() <= 180.0).then_some((lat, lon))
}

/// The query of a row: its point cells. Half a point is no point ("40,74" alone would read as two numbers).
pub fn query_of(row: &[String], columns: &[usize]) -> String {
    if columns
        .iter()
        .any(|&c| row.get(c).is_none_or(|s| s.trim().is_empty()))
    {
        return String::new();
    }
    crate::table::query_of(row, columns)
}

/// Most of the filled cells looked at pass `f`; an empty column does not.
fn mostly(t: &Table, col: usize, f: impl Fn(&str) -> bool) -> bool {
    let cells: Vec<&str> = t
        .rows
        .iter()
        .take(200)
        .filter_map(|r| r.get(col))
        .map(|c| c.trim())
        .filter(|c| !c.is_empty())
        .collect();
    !cells.is_empty() && cells.iter().filter(|c| f(c)).count() * 5 >= cells.len() * 4
}

/// The columns that hold the points: latitude and longitude by their names, one column with both, or two columns side
/// by side whose numbers look like a point. Empty when the table has none.
pub fn guess(t: &Table) -> Vec<usize> {
    let within = |max: f64| move |c: &str| number(c).is_some_and(|v| v.abs() <= max);
    let by_name = |words: &[&str], max: f64| {
        (0..t.header.len()).find(|&i| named(&t.header[i], words) && mostly(t, i, within(max)))
    };
    if let (Some(a), Some(b)) = (by_name(&LAT, 90.0), by_name(&LON, 180.0)) {
        if a != b {
            return vec![a, b];
        }
    }
    let fine = |c: &str| {
        c.trim_end_matches(|c: char| !c.is_ascii_digit())
            .rsplit(['.', ','])
            .next()
            .is_some_and(|f| f.len() >= 3 && f.len() < c.len())
    };
    let pair = |c: &str| point_of(c).is_some() && c.matches(['.', ',']).count() >= 2 && fine(c);
    if let Some(i) = (0..t.header.len()).find(|&i| mostly(t, i, pair)) {
        return vec![i];
    }
    let alone = |max: f64| move |c: &str| fine(c) && number(c).is_some_and(|v| v.abs() <= max);
    (1..t.header.len())
        .find(|&i| mostly(t, i - 1, alone(90.0)) && mostly(t, i, alone(180.0)))
        .map(|i| vec![i - 1, i])
        .unwrap_or_default()
}

/// The nearest known address of the point a row gives.
pub fn nearest(idx: &Index, query: &str) -> Option<Hit> {
    let (lat, lon) = point_of(query)?;
    idx.reverse(lat, lon, 1).ok()?.into_iter().next()
}

/// The answer columns of a table of points: those of every table and the distance.
pub fn columns() -> Vec<String> {
    let mut v = added_columns();
    v.push(DISTANCE.into());
    v
}

/// The cells of a row: an address within 50 m is found (the engine calls it "house"), one farther is to check, with
/// the distance said.
pub fn cells(hit: Option<&Hit>) -> Vec<String> {
    let mut c = answer_cells(hit);
    let Some(h) = hit else {
        c.push(String::new());
        return c;
    };
    let metres = h.distance_m.unwrap_or(0.0);
    let found = h.precision == "house";
    let (verdict, n) = (if found { "found" } else { "check" }, c.len());
    c[n - 2] = verdict.into();
    c[n - 1] = if found {
        String::new()
    } else {
        format!("no address is known at this point, the nearest is {metres:.0} m away")
    };
    c.push(format!("{metres:.0}"));
    c
}

/// What the screens are told of a table just opened.
#[derive(Serialize)]
pub struct Opened {
    pub table: Summary,
    pub columns: Vec<usize>,
    /// The columns of the coordinates, when the table has them, and whether they are what there is to look up: a table
    /// with addresses too is a table of addresses until the person says otherwise.
    pub point_columns: Vec<usize>,
    pub points: bool,
    /// (code, rows naming it, rows naming any country)
    pub country: Option<(String, usize, usize)>,
}

pub fn opened(t: &Table, known_country: impl Fn(&str) -> bool) -> Opened {
    let point_columns = guess(t);
    let columns = guess_columns(&t.header);
    let one = t.header.len() == 1;
    Opened {
        points: !point_columns.is_empty() && (one || columns.is_empty()),
        point_columns,
        // a table of one column is a list of addresses, whatever its column is called
        columns: if one { vec![0] } else { columns },
        country: country_of_rows(t).filter(|(code, _, _)| known_country(code)),
        table: t.summary(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::table::{open_as, Layout};

    fn table(text: &str, layout: Option<Layout>) -> Table {
        static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let p = std::env::temp_dir().join(format!("gp-points-{}-{n}.csv", std::process::id()));
        std::fs::write(&p, text).unwrap();
        let t = open_as(&p, None, layout).unwrap();
        std::fs::remove_file(&p).unwrap();
        t
    }

    #[test]
    fn a_point_is_read_as_people_write_it_and_nothing_else_is_a_point() {
        for (t, p) in [
            ("40.7484, -73.9857", (40.7484, -73.9857)),
            ("40.7484,-73.9857", (40.7484, -73.9857)),
            ("40,7484, -73,9857", (40.7484, -73.9857)),
            ("40,7484; -73,9857", (40.7484, -73.9857)),
            ("40.7484 -73.9857", (40.7484, -73.9857)),
            ("(40.7484, -73.9857)", (40.7484, -73.9857)),
            ("40.7484° N, 73.9857° W", (40.7484, -73.9857)),
            ("33.86 S, 151.2 E", (-33.86, 151.2)),
        ] {
            assert_eq!(point_of(t), Some(p), "{t}");
        }
        for t in [
            "",
            "40.7484",
            "Main Street 5, Boston",
            "91.0, 20.0",
            "40.0, 181.0",
            "40.7, abc",
            "1, 2, 3",
            "nan, inf",
        ] {
            assert_eq!(point_of(t), None, "{t}");
        }
    }

    #[test]
    fn the_columns_of_the_points_are_found_by_their_names_or_their_numbers() {
        let g = |text: &str| guess(&table(text, None));
        assert_eq!(g("id,lat,lon\n7,40.7484,-73.9857\n"), [1, 2]);
        assert_eq!(g("Longitude,Latitude,shop\n-73.9857,40.7484,A\n"), [1, 0]);
        assert_eq!(g("GPS_LAT;GPS_LNG\n40,7484;-73,9857\n"), [0, 1]);
        assert_eq!(g("shop,coordinates\nA,\"40.7484, -73.9857\"\n"), [1]);
        // no names at all
        assert_eq!(g("40.7484,-73.9857\n40.7829,-73.9654\n"), [0, 1]);
        assert_eq!(g("40.7484, -73.9857\n40.7829, -73.9654\n"), [0]);
        // not points: whole numbers, prices, addresses, a name without numbers below
        for t in [
            "house,floor\n12,3\n5,1\n",
            "price,tax\n12.50,2.10\n9.99,1.20\n",
            "address\n\"Main Street 5, Boston\"\n",
            "lat,lon\nnorth,west\n",
            "street,number,zip\nMain Street,5,02101\n",
        ] {
            assert!(g(t).is_empty(), "{t}");
        }
        assert!(
            table("lat,lon\n40.7484,-73.9857\n", None).layout.header,
            "the line of names is no row"
        );
        // with a space after the comma the line looks like one address, but for its names
        let t = table("lat, lon\n40.7484, -73.9857\n", None);
        assert_eq!((guess(&t), t.rows.len()), (vec![0, 1], 1));
        assert_eq!(
            table("40.7484,-73.9857\n40.7829,-73.9654\n", None)
                .rows
                .len(),
            2
        );
    }

    #[test]
    fn the_nearest_address_is_found_within_fifty_metres_and_to_check_farther() {
        let Some(d) = std::env::var_os("GRIDPIN_TEST_DATA") else {
            return;
        };
        let Ok(idx) = Index::open(&std::path::Path::new(&d).join("rs.bin")) else {
            return;
        };
        let at = |q: &str| cells(nearest(&idx, q).as_ref());
        let name =
            |c: &[String], n: &str| c[columns().iter().position(|x| x == n).unwrap()].clone();
        let a = at("44.81545, 20.45939");
        assert_eq!(a.len(), columns().len());
        assert_eq!(
            (
                name(&a, "gp_verdict").as_str(),
                name(&a, "gp_housenumber").as_str()
            ),
            ("found", "5")
        );
        assert!(
            name(&a, DISTANCE).parse::<u32>().unwrap() <= 50 && name(&a, "gp_reason").is_empty()
        );
        // in the park of Kalemegdan
        let b = at("44.8245, 20.4480");
        let metres: u32 = name(&b, DISTANCE).parse().unwrap();
        assert!(metres > 50 && name(&b, "gp_verdict") == "check", "{b:?}");
        assert!(
            name(&b, "gp_reason").contains(&format!("{metres} m away")),
            "{b:?}"
        );
        // round Belgrade, houses and fields: the verdict is the distance and nothing else
        let mut far = 0;
        for i in 0..400 {
            let c = at(&format!(
                "{}, {}",
                44.70 + 0.01 * f64::from(i % 20),
                20.30 + 0.01 * f64::from(i / 20)
            ));
            let Ok(m) = name(&c, DISTANCE).parse::<u32>() else {
                continue;
            };
            far += u32::from(m > 250);
            if m != 50 {
                assert_eq!(name(&c, "gp_verdict") == "found", m < 50, "{c:?}");
            }
        }
        assert!(far > 0, "the grid holds points far from every address");
        for none in ["45.2, 1.0", "", "north"] {
            let c = at(none);
            assert_eq!(
                (name(&c, "gp_verdict").as_str(), c.len()),
                ("none", columns().len()),
                "{none}"
            );
            assert!(name(&c, DISTANCE).is_empty());
        }
    }
    #[test]
    fn half_a_point_is_no_point() {
        let row = |a: &str, b: &str| vec!["shop".to_string(), a.into(), b.into()];
        assert_eq!(query_of(&row("44,81", "20,45"), &[1, 2]), "44,81, 20,45");
        assert_eq!(query_of(&row("44.81", "20.45"), &[2, 1]), "20.45, 44.81");
        for r in [
            row("44,81", ""),
            row("", "20,45"),
            vec!["shop".to_string(), "44,81".into()],
        ] {
            assert_eq!(query_of(&r, &[1, 2]), "");
        }
    }

    #[test]
    fn a_run_over_points_keeps_the_columns_of_the_table_and_adds_the_distance() {
        use crate::run::{go, key_of, Job, GO};
        let Some(d) = std::env::var_os("GRIDPIN_TEST_DATA") else {
            return;
        };
        let Ok(idx) = Index::open(&std::path::Path::new(&d).join("rs.bin")) else {
            return;
        };
        let dir = std::env::temp_dir().join(format!("gp-points-run-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let input = dir.join("gps.csv");
        std::fs::write(
            &input,
            "id;lat;lon\n1;44,81545;20,45939\n2;44,8245;20,4480\n3;;20,4\n",
        )
        .unwrap();
        let t = crate::table::open(&input, None).unwrap();
        let columns = guess(&t);
        let key = |points| key_of(&input, None, &columns, "rs", Default::default(), points);
        assert_ne!(key(true), key(false), "the two directions are two runs");
        let job: Job = serde_json::from_value(serde_json::json!({
            "key": key(true), "input": input, "name": "gps.csv", "sheet": null, "columns": columns, "country": "rs",
            "rows": 3, "done": 0, "found": 0, "check": 0, "none": 0, "output": null, "seconds": 0.0, "when": 0,
            "points": true
        }))
        .unwrap();
        let flag = std::sync::atomic::AtomicU8::new(GO);
        let done = go(&dir.join("data"), &t, &idx, None, job, &flag, |_| {}).unwrap();
        assert_eq!((done.found, done.check, done.none), (1, 1, 1));
        let out = crate::table::open(std::path::Path::new(&done.output.unwrap()), None).unwrap();
        assert_eq!(out.header[..3], t.header[..]);
        assert_eq!(out.header.last().unwrap(), DISTANCE);
        assert_eq!(
            out.rows[0][..3],
            t.rows[0][..],
            "the coordinates of the table do not change"
        );
        assert!(out.rows[0].last().unwrap().parse::<u32>().unwrap() <= 50);
        assert_eq!(out.rows[2].last().unwrap(), "");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
