//! The Map step: the rows of an answer file over a plain map of the country, without a network.
//!
//! The outlines, main roads and cities of a country are a small file of the window (`ui/map/<code>.json`, Natural
//! Earth). Towns, blocks, streets and houses are drawn from the country file itself, in tiles of the usual web map
//! grid, so the window asks only for what is on screen and the edge around it.
//!
//! A country file lists a street under the one cell of its middle, which loses the ends of long streets, so the first
//! look at a country walks it once on all cores and notes the streets of every cell. That takes part of a second to a
//! couple of seconds (the United States) and is kept while the country is open.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use gridpin::index::cell_of;
use gridpin::query::{cell_corner, Index};
use rayon::prelude::*;
use serde::Serialize;

/// Side of a tile in points of the map.
const SIDE: usize = 256;
/// Up to this zoom a tile is made from the counts of the cells, from the next one on from the houses: a cell of 0.01°
/// is one point of the map at zoom 7.
const CELL_ZOOM: u32 = 7;
/// The zoom of the tiles with houses and street names; the window draws them at this zoom and closer.
pub const HOUSE_ZOOM: u32 = 14;
/// Towns sent to the window at most, the largest first, and the fewest addresses that make a town worth a name.
const TOWNS: usize = 20_000;
const TOWN_MIN: u32 = 150;
/// How far round its label a street is read to find which way it runs, metres.
const LABEL_REACH_M: f64 = 250.0;

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Town(pub String, pub f64, pub f64, pub u32);

/// The streets and the number of points of every cell of 0.01° of a country.
pub struct Ground {
    cells: Vec<u32>,
    counts: Vec<u32>,
    /// `streets[starts[i]..starts[i + 1]]` run through `cells[i]`.
    starts: Vec<u32>,
    streets: Vec<u32>,
    pub towns: Vec<Town>,
}

/// The place of a point on the square map, 0 to 1 from the west and from the north.
pub fn place(lat: f64, lon: f64) -> (f64, f64) {
    let s = lat.clamp(-85.0511, 85.0511).to_radians().sin();
    (
        (lon + 180.0) / 360.0,
        0.5 - ((1.0 + s) / (1.0 - s)).ln() / (4.0 * std::f64::consts::PI),
    )
}

fn lat_at(y: f64) -> f64 {
    (std::f64::consts::PI * (1.0 - 2.0 * y))
        .sinh()
        .atan()
        .to_degrees()
}

impl Ground {
    pub fn of(idx: &Index) -> Ground {
        const CHUNK: u32 = 4096;
        let n = idx.streets();
        type Part = (Vec<(u32, u32, u32)>, HashMap<(u32, u32), (u32, f64, f64)>);
        let parts: Vec<Part> = (0..n.div_ceil(CHUNK))
            .into_par_iter()
            .map(|c| {
                let mut through = Vec::new();
                let mut towns: HashMap<(u32, u32), (u32, f64, f64)> = HashMap::new();
                let mut own: Vec<(u32, u32)> = Vec::new();
                for sid in c * CHUNK..((c + 1) * CHUNK).min(n) {
                    own.clear();
                    let (mut k, mut la, mut lo) = (0u32, 0.0, 0.0);
                    idx.street_points(sid, |h, _| {
                        let cell = cell_of(h.lat, h.lon);
                        // the houses of a street follow each other, so its few cells are found from the last one back
                        match own.iter_mut().rev().find(|(c, _)| *c == cell) {
                            Some((_, n)) => *n += 1,
                            None => own.push((cell, 1)),
                        }
                        k += 1;
                        la += h.lat;
                        lo += h.lon;
                    });
                    through.extend(own.iter().map(|&(cell, n)| (cell, sid, n)));
                    if k > 0 {
                        let (lat, lon) = (la / f64::from(k), lo / f64::from(k));
                        let t = towns
                            .entry((idx.street_name_of(sid).1, quarter(lat, lon)))
                            .or_default();
                        *t = (t.0 + k, t.1 + la, t.2 + lo);
                    }
                }
                (through, towns)
            })
            .collect();
        let mut through = Vec::with_capacity(parts.iter().map(|p| p.0.len()).sum());
        let mut towns: HashMap<(u32, u32), (u32, f64, f64)> = HashMap::new();
        for (p, t) in parts {
            through.extend(p);
            for (k, v) in t {
                let e = towns.entry(k).or_default();
                *e = (e.0 + v.0, e.1 + v.1, e.2 + v.2);
            }
        }
        through.par_sort_unstable();
        let (mut cells, mut counts, mut starts) = (Vec::new(), Vec::<u32>::new(), Vec::new());
        for (i, &(cell, _, n)) in through.iter().enumerate() {
            if cells.last() != Some(&cell) {
                cells.push(cell);
                counts.push(0);
                starts.push(i as u32);
            }
            *counts.last_mut().unwrap() += n;
        }
        starts.push(through.len() as u32);
        Ground {
            cells,
            counts,
            starts,
            streets: through.iter().map(|t| t.1).collect(),
            towns: named(towns, |id| idx.commune_name_of(id).to_string()),
        }
    }

    /// The cells between two corners, as positions in `cells`.
    fn between(&self, south: f64, west: f64, north: f64, east: f64) -> Vec<usize> {
        let (a, b) = (cell_of(south, west), cell_of(north, east));
        let (west, east) = (a % 36_000, b % 36_000);
        let mut out = Vec::new();
        for la in a / 36_000..=b / 36_000 {
            let from = self.cells.partition_point(|&c| c < la * 36_000 + west);
            out.extend(
                (from..self.cells.len()).take_while(|&i| self.cells[i] <= la * 36_000 + east),
            );
        }
        out
    }

    fn streets_of(&self, cells: &[usize]) -> Vec<u32> {
        let mut ids: Vec<u32> = cells
            .iter()
            .flat_map(|&i| &self.streets[self.starts[i] as usize..self.starts[i + 1] as usize])
            .copied()
            .collect();
        ids.sort_unstable();
        ids.dedup();
        ids
    }

    /// How many points of the country lie on each point of a tile, row by row from the north-west.
    pub fn density(&self, idx: &Index, z: u32, x: u32, y: u32) -> Vec<u32> {
        let mut out = vec![0u32; SIDE * SIDE];
        let size = f64::from(1u32 << z) * SIDE as f64;
        let (ox, oy) = (f64::from(x) * SIDE as f64, f64::from(y) * SIDE as f64);
        let cells = self.in_tile(z, x, y);
        if z <= CELL_ZOOM {
            for i in cells {
                let (south, west) = cell_corner(self.cells[i]);
                let (x0, y1) = place(south, west);
                let (x1, y0) = place(south + 0.01, west + 0.01);
                // a cell covers the points its edges round to, at least one: no seams between cells
                let span = |a: f64, b: f64, o: f64| {
                    let from = (a * size - o).round() as i64;
                    let to = ((b * size - o).round() as i64).max(from + 1);
                    from.clamp(0, SIDE as i64) as usize..to.clamp(0, SIDE as i64) as usize
                };
                for py in span(y0, y1, oy) {
                    for px in span(x0, x1, ox) {
                        out[py * SIDE + px] += self.counts[i];
                    }
                }
            }
            return out;
        }
        let ids = self.streets_of(&cells);
        let some = ids
            .len()
            .div_ceil(rayon::current_num_threads() * 4)
            .max(256);
        ids.par_chunks(some)
            .map(|ids| {
                let mut part: HashMap<u32, u32> = HashMap::new();
                for &sid in ids {
                    idx.street_points(sid, |h, _| {
                        let (px, py) = place(h.lat, h.lon);
                        let (px, py) = (px * size - ox, py * size - oy);
                        if px >= 0.0 && py >= 0.0 && px < SIDE as f64 && py < SIDE as f64 {
                            *part
                                .entry((py as usize * SIDE + px as usize) as u32)
                                .or_default() += 1;
                        }
                    });
                }
                part
            })
            .collect::<Vec<_>>()
            .into_iter()
            .flatten()
            .for_each(|(i, n)| out[i as usize] += n);
        out
    }

    fn in_tile(&self, z: u32, x: u32, y: u32) -> Vec<usize> {
        let t = f64::from(1u32 << z);
        self.between(
            lat_at((f64::from(y) + 1.0) / t),
            f64::from(x) / t * 360.0 - 180.0,
            lat_at(f64::from(y) / t),
            (f64::from(x) + 1.0) / t * 360.0 - 180.0,
        )
    }

    /// The houses of a tile of `HOUSE_ZOOM` and the names of its streets.
    pub fn houses(&self, idx: &Index, x: u32, y: u32) -> Houses {
        let t = f64::from(1u32 << HOUSE_ZOOM);
        let (tx, ty) = (f64::from(x), f64::from(y));
        let mut out = Houses::default();
        for sid in self.streets_of(&self.in_tile(HOUSE_ZOOM, x, y)) {
            let mut here = Vec::new();
            idx.street_points(sid, |h, range| {
                let (px, py) = place(h.lat, h.lon);
                let (px, py) = (px * t - tx, py * t - ty);
                if !(0.0..1.0).contains(&px) || !(0.0..1.0).contains(&py) {
                    return;
                }
                here.push((px, py));
                let number = if range {
                    String::new()
                } else {
                    idx.number_of(h)
                };
                // a place of the tile to 1/8192 of its side, 30 cm
                out.houses
                    .push(((px * 8192.0) as u16, (py * 8192.0) as u16, number));
            });
            if let Some((at, turn)) = label(&here, LABEL_REACH_M / tile_metres(y)) {
                out.streets.push((
                    idx.street_name_of(sid).0.to_string(),
                    (at.0 * 8192.0) as u16,
                    (at.1 * 8192.0) as u16,
                    (turn * 100.0).round() / 100.0,
                    here.len(),
                ));
            }
        }
        out.streets
            .sort_by(|a, b| b.4.cmp(&a.4).then_with(|| a.0.cmp(&b.0)));
        out
    }
}

/// Houses as (x, y, number) and streets as (name, x, y, turn, houses) inside a tile; x and y of 8192. A point sampled
/// from an address range has no number: it is not an address.
#[derive(Serialize, Default, Debug, PartialEq)]
pub struct Houses {
    pub houses: Vec<(u16, u16, String)>,
    pub streets: Vec<(String, u16, u16, f64, usize)>,
}

fn tile_metres(y: u32) -> f64 {
    let lat = lat_at((f64::from(y) + 0.5) / f64::from(1u32 << HOUSE_ZOOM));
    40_030_173.6 * lat.to_radians().cos() / f64::from(1u32 << HOUSE_ZOOM)
}

/// Where the name of a street goes and how it is turned (radians, clockwise, never upside down): at the house nearest
/// to the middle of its houses, along the line of the houses within `reach`.
fn label(at: &[(f64, f64)], reach: f64) -> Option<((f64, f64), f64)> {
    let mid = |f: fn(&(f64, f64)) -> f64| {
        let mut v: Vec<f64> = at.iter().map(f).collect();
        v.sort_by(f64::total_cmp);
        v.get(v.len() / 2).copied()
    };
    let (mx, my) = (mid(|p| p.0)?, mid(|p| p.1)?);
    let far = |p: &(f64, f64), x: f64, y: f64| (p.0 - x).powi(2) + (p.1 - y).powi(2);
    let c = at
        .iter()
        .min_by(|a, b| far(a, mx, my).total_cmp(&far(b, mx, my)))?;
    let near: Vec<_> = at
        .iter()
        .filter(|p| far(p, c.0, c.1) <= reach * reach)
        .collect();
    let n = near.len() as f64;
    let (cx, cy) = (
        near.iter().map(|p| p.0).sum::<f64>() / n,
        near.iter().map(|p| p.1).sum::<f64>() / n,
    );
    let (mut xx, mut xy, mut yy) = (0.0, 0.0, 0.0);
    for p in &near {
        let (dx, dy) = (p.0 - cx, p.1 - cy);
        xx += dx * dx;
        xy += dx * dy;
        yy += dy * dy;
    }
    Some(((cx, cy), 0.5 * (2.0 * xy).atan2(xx - yy)))
}

/// A quarter of a degree: towns of one name in different parts of a country are different towns.
fn quarter(lat: f64, lon: f64) -> u32 {
    (((lat + 90.0) * 4.0) as u32) * 1440 + ((lon + 180.0) * 4.0) as u32
}

/// The towns to name on the map. One town may be several communes of one name (a commune for each postcode), and one
/// commune several towns of one name, so the addresses of a name are gathered round their densest quarter degree, then
/// round the next one left.
fn named(parts: HashMap<(u32, u32), (u32, f64, f64)>, name: impl Fn(u32) -> String) -> Vec<Town> {
    let mut of: HashMap<String, HashMap<u32, (u32, f64, f64)>> = HashMap::new();
    for ((id, q), v) in parts {
        let e = of.entry(name(id)).or_default().entry(q).or_default();
        *e = (e.0 + v.0, e.1 + v.1, e.2 + v.2);
    }
    let mut out = Vec::new();
    for (name, mut left) in of {
        while let Some((&q, _)) = left
            .iter()
            .max_by_key(|(q, v)| (v.0, std::cmp::Reverse(**q)))
        {
            let (mut n, mut la, mut lo) = (0, 0.0, 0.0);
            for d in [0, 1, -1, 1440, 1439, 1441, -1440, -1439, -1441i64] {
                if let Some(v) = left.remove(&((i64::from(q) + d) as u32)) {
                    (n, la, lo) = (n + v.0, la + v.1, lo + v.2);
                }
            }
            if n >= TOWN_MIN {
                let (lat, lon) = (la / f64::from(n), lo / f64::from(n));
                out.push(Town(name.clone(), round4(lat), round4(lon), n));
            }
        }
    }
    out.retain(|t| !t.0.trim().is_empty());
    out.sort_by(|a, b| {
        b.3.cmp(&a.3)
            .then_with(|| a.0.cmp(&b.0))
            .then(a.1.total_cmp(&b.1))
    });
    out.truncate(TOWNS);
    out
}

fn round4(x: f64) -> f64 {
    (x * 1e4).round() / 1e4
}

/// A tile of the grid the window may ask for; anything else is refused before it is read.
pub fn known(z: u32, x: u32, y: u32) -> Result<(), String> {
    if z <= HOUSE_ZOOM && x < 1 << z && y < 1 << z {
        Ok(())
    } else {
        Err("There is no such piece of the map.".into())
    }
}

/// The counts of a tile as one byte each, by the logarithm (a tenth of the steps between 1 and a million); nothing at
/// all for an empty tile.
pub fn bytes(counts: &[u32]) -> Vec<u8> {
    if counts.iter().all(|&c| c == 0) {
        return Vec::new();
    }
    counts
        .iter()
        .map(|&c| (18.0 * f64::from(c).ln_1p()).round().min(255.0) as u8)
        .collect()
}

static KEPT: Mutex<Option<(String, Arc<Ground>)>> = Mutex::new(None);

/// The ground of a country, made at the first look and kept while that country is looked at. Two looks at once wait for
/// one walk.
pub fn ground(code: &str, idx: &Index) -> Arc<Ground> {
    let key = format!("{code} {:p}", idx);
    let mut kept = KEPT.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((k, g)) = kept.as_ref() {
        if *k == key {
            return g.clone();
        }
    }
    // the old country goes before the new one is made: the two need not fit in memory together
    *kept = None;
    let g = Arc::new(Ground::of(idx));
    *kept = Some((key, g.clone()));
    g
}

/// The rows of an answer file that have a point: latitude and longitude in units of 1e-7 degree, then the number of the
/// row doubled, plus one when the row is to be checked; three little-endian numbers of four bytes each. `only`: the rows
/// the filters of the Analysis step leave (the filters hold on the map too).
pub fn points(header: &[String], rows: &[Vec<String>], only: Option<&[usize]>) -> Vec<u8> {
    let at = |n: &str| header.iter().position(|h| h == n);
    let (Some(la), Some(lo)) = (at("gp_lat"), at("gp_lon")) else {
        return Vec::new();
    };
    let v = at("gp_verdict");
    let mut out = Vec::with_capacity(rows.len() * 12);
    let mut one = |i: usize| {
        let Some(r) = rows.get(i) else { return };
        let num = |c: usize| r.get(c).and_then(|s| crate::table::number(s));
        let (Some(lat), Some(lon)) = (num(la), num(lo)) else {
            return;
        };
        if lat.abs() > 90.0 || lon.abs() > 180.0 {
            return;
        }
        let check = v.and_then(|c| r.get(c)).is_some_and(|x| x == "check");
        out.extend(((lat * 1e7).round() as i32).to_le_bytes());
        out.extend(((lon * 1e7).round() as i32).to_le_bytes());
        out.extend(((i as u32) * 2 + u32::from(check)).to_le_bytes());
    };
    match only {
        Some(list) => list.iter().for_each(|&i| one(i)),
        None => (0..rows.len()).for_each(one),
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use gridpin::query::{BBox, HouseFilter};

    fn sheet(name: &str) -> Option<Index> {
        let d = std::env::var_os("GRIDPIN_TEST_DATA")?;
        Some(Index::open(&std::path::Path::new(&d).join(name)).unwrap())
    }

    fn tile_of(lat: f64, lon: f64, z: u32) -> (u32, u32) {
        let (x, y) = place(lat, lon);
        let t = f64::from(1u32 << z);
        ((x * t) as u32, (y * t) as u32)
    }

    fn box_of(z: u32, x: u32, y: u32) -> BBox {
        let t = f64::from(1u32 << z);
        BBox {
            min_lon: f64::from(x) / t * 360.0 - 180.0,
            min_lat: lat_at((f64::from(y) + 1.0) / t),
            max_lon: (f64::from(x) + 1.0) / t * 360.0 - 180.0,
            max_lat: lat_at(f64::from(y) / t),
        }
    }

    #[test]
    fn a_place_on_the_map_turns_back_into_its_latitude() {
        for lat in [-43.7, 0.0, 44.8, 69.3] {
            let (x, y) = place(lat, 20.5);
            assert!((lat_at(y) - lat).abs() < 1e-9 && (x - 200.5 / 360.0).abs() < 1e-12);
        }
        assert_eq!(place(0.0, 0.0), (0.5, 0.5));
    }

    /// The streets noted for each cell lose no house: the walk over the whole country for the same box says the same.
    #[test]
    fn a_tile_holds_every_house_the_whole_walk_finds_there() {
        let Some(idx) = sheet("rs.bin") else { return };
        let g = Ground::of(&idx);
        for (z, lat, lon) in [(9, 44.8, 20.46), (12, 45.25, 19.85), (14, 44.8035, 20.4725)] {
            let (x, y) = tile_of(lat, lon, z);
            let f = HouseFilter {
                bbox: Some(box_of(z, x, y)),
                ..Default::default()
            };
            let stats = idx.walk_houses(&f, &mut |_| std::ops::ControlFlow::Continue(()));
            let whole = stats.kept;
            let mine: u64 = g.density(&idx, z, x, y).iter().map(|&c| u64::from(c)).sum();
            assert!(whole > 1000, "{z}: {whole}");
            // a house on the very edge may round to either side of it
            assert!(mine.abs_diff(whole) <= 2, "zoom {z}: {mine} of {whole}");
            if z == HOUSE_ZOOM {
                let h = g.houses(&idx, x, y);
                assert_eq!(h.houses.len() as u64, mine);
                assert!(
                    h.streets.iter().any(|s| s.0 == "Krunska"),
                    "{:?}",
                    &h.streets[..9]
                );
                assert!(h.houses.iter().all(|h| !h.2.is_empty()));
            }
        }
        let all: u64 = g.counts.iter().map(|&c| u64::from(c)).sum();
        let mut n = 0u64;
        (0..idx.streets()).for_each(|s| idx.street_points(s, |_, _| n += 1));
        assert_eq!(all, n);
    }

    #[test]
    fn a_tile_of_cells_covers_the_country_without_seams() {
        let Some(idx) = sheet("rs.bin") else { return };
        let g = Ground::of(&idx);
        // from afar a cell is less than a point, and none is lost but those of the edge, drawn in the next tile
        let (x, y) = tile_of(44.0, 20.5, 5);
        let all: u64 = g
            .in_tile(5, x, y)
            .iter()
            .map(|&i| u64::from(g.counts[i]))
            .sum();
        let d: u64 = g.density(&idx, 5, x, y).iter().map(|&c| u64::from(c)).sum();
        assert!(all > 1_000_000 && d >= all * 99 / 100, "{d} of {all}");
        // around Novi Sad every cell holds addresses, so every point of the map there does
        let (x, y) = tile_of(45.25, 19.85, CELL_ZOOM);
        let d = g.density(&idx, CELL_ZOOM, x, y);
        let (px, py) = place(45.25, 19.85);
        let t = f64::from(1u32 << CELL_ZOOM);
        let (px, py) = (
            ((px * t).fract() * 256.0) as usize,
            ((py * t).fract() * 256.0) as usize,
        );
        for a in py - 2..py + 3 {
            for b in px - 2..px + 3 {
                assert!(d[a * SIDE + b] > 0, "{a} {b}");
            }
        }
    }

    #[test]
    fn a_street_name_lies_along_its_houses_and_never_upside_down() {
        let line = |dx: f64, dy: f64| -> Vec<(f64, f64)> {
            (0..21)
                .map(|i| (0.5 + f64::from(i - 10) * dx, 0.5 + f64::from(i - 10) * dy))
                .collect()
        };
        let ((x, y), t) = label(&line(0.001, 0.001), 1.0).unwrap();
        assert!((x - 0.5).abs() < 1e-9 && (y - 0.5).abs() < 1e-9);
        assert!((t - std::f64::consts::FRAC_PI_4).abs() < 1e-9);
        let (_, t) = label(&line(-0.001, 0.0001), 1.0).unwrap();
        assert!(t.abs() < 0.2, "{t}");
        assert!(label(&[], 1.0).is_none());
        // a street that turns is named along the part where the name stands
        let mut bent = line(0.001, 0.0);
        bent.extend((1..8).map(|i| (0.51, 0.5 + f64::from(i) * 0.02)));
        let (_, t) = label(&bent, 0.012).unwrap();
        assert!(t.abs() < 0.2, "{t}");
    }

    #[test]
    fn towns_of_one_name_far_apart_are_two_and_a_town_on_a_quarter_line_is_one() {
        let mut p = HashMap::new();
        let mut add = |id: u32, lat: f64, lon: f64, n: u32| {
            p.insert(
                (id, quarter(lat, lon)),
                (n, lat * f64::from(n), lon * f64::from(n)),
            );
        };
        add(1, 39.8, -89.6, 900);
        add(1, 42.1, -72.6, 500);
        add(2, 44.99, 20.01, 300);
        add(2, 45.01, 20.01, 100);
        add(3, 10.0, 10.0, TOWN_MIN - 1);
        // one town in two communes of one name
        add(4, 50.1, 10.1, 100);
        add(5, 50.2, 10.2, 100);
        let t = named(p, |id| format!("T{}", if id == 5 { 4 } else { id }));
        assert_eq!(
            t.iter().map(|t| (t.0.as_str(), t.3)).collect::<Vec<_>>(),
            vec![("T1", 900), ("T1", 500), ("T2", 400), ("T4", 200)]
        );
        assert!((t[2].1 - 44.995).abs() < 1e-3);
    }

    #[test]
    fn the_points_of_rows_keep_their_row_and_their_verdict_and_skip_rows_without_one() {
        let h: Vec<String> = ["a", "gp_lat", "gp_lon", "gp_verdict"]
            .map(String::from)
            .to_vec();
        let row = |r: [&str; 4]| r.map(String::from).to_vec();
        let b = points(
            &h,
            &[
                row(["x", "44.8035001", "-20.5", "found"]),
                row(["y", "", "", "none"]),
                row(["z", "1", "2", "check"]),
                row(["w", "95", "2", "found"]),
            ],
            None,
        );
        let n: Vec<i32> = b
            .chunks(4)
            .map(|c| i32::from_le_bytes(c.try_into().unwrap()))
            .collect();
        assert_eq!(
            n,
            vec![448_035_001, -205_000_000, 0, 10_000_000, 20_000_000, 5]
        );
        // the rows the filters leave keep the numbers they have in the file
        let two = [row(["x", "1", "1", "found"]), row(["z", "1", "2", "check"])];
        let left = points(&h, &two, Some(&[1]));
        assert_eq!(
            (left.len(), &left[8..]),
            (12, 3u32.to_le_bytes().as_slice())
        );
        assert!(points(&h, &two, Some(&[])).is_empty());
        assert!(points(&h[..1], &[vec!["x".into()]], None).is_empty());
    }

    #[test]
    fn a_tile_outside_the_grid_is_refused() {
        assert!(known(0, 0, 0).is_ok() && known(14, 16383, 16383).is_ok());
        assert!(known(15, 0, 0).is_err() && known(3, 8, 0).is_err() && known(3, 0, 8).is_err());
    }

    #[test]
    fn an_empty_tile_is_nothing_and_a_count_grows_with_its_byte() {
        assert!(bytes(&[0, 0]).is_empty());
        assert_eq!(bytes(&[0, 1, 1_000_000]), vec![0, 12, 249]);
    }

    /// The time of the largest country; run by hand: `cargo test --release -- --ignored --nocapture map_time`.
    #[test]
    #[ignore]
    fn map_time_of_the_united_states() {
        let idx = sheet("us.bin").expect("GRIDPIN_TEST_DATA");
        let t = std::time::Instant::now();
        let g = Ground::of(&idx);
        println!(
            "ground {:?}: {} cells, {} streets in them, {} towns",
            t.elapsed(),
            g.cells.len(),
            g.streets.len(),
            g.towns.len()
        );
        for (name, lat, lon) in [
            ("Los Angeles", 34.05, -118.25),
            ("New York", 40.75, -73.98),
            ("Kansas", 38.5, -98.3),
        ] {
            for z in [4, 7, 8, 9, 10, 12, 13] {
                let (x, y) = tile_of(lat, lon, z);
                let t = std::time::Instant::now();
                let n: u64 = g.density(&idx, z, x, y).iter().map(|&c| u64::from(c)).sum();
                println!("{name} zoom {z}: {n} points in {:?}", t.elapsed());
            }
            let (x, y) = tile_of(lat, lon, HOUSE_ZOOM);
            let t = std::time::Instant::now();
            let h = g.houses(&idx, x, y);
            println!(
                "{name} houses: {} and {} streets in {:?}",
                h.houses.len(),
                h.streets.len(),
                t.elapsed()
            );
        }
    }

    /// The pieces round a place as files, to draw the map outside the window; run by hand with GRIDPIN_MAP_DUMP.
    #[test]
    #[ignore]
    fn map_dump() {
        let dir = std::path::PathBuf::from(std::env::var_os("GRIDPIN_MAP_DUMP").expect("a folder"));
        let at = std::env::var("GRIDPIN_MAP_PLACE").unwrap_or("us.bin,39.163,-84.455".into());
        let at: Vec<&str> = at.split(',').collect();
        let idx = sheet(at[0]).expect("GRIDPIN_TEST_DATA");
        let (lat, lon) = (at[1].parse().unwrap(), at[2].parse().unwrap());
        let g = Ground::of(&idx);
        std::fs::write(
            dir.join("towns.json"),
            serde_json::to_vec(&g.towns).unwrap(),
        )
        .unwrap();
        for z in 3..=HOUSE_ZOOM {
            let (x, y) = tile_of(lat, lon, z);
            let r = if z < 6 { 2 } else { 5 };
            for a in x.saturating_sub(r)..=x + r {
                for b in y.saturating_sub(r)..=y + r {
                    if known(z, a, b).is_err() {
                        continue;
                    }
                    if z == HOUSE_ZOOM {
                        let h = serde_json::to_vec(&g.houses(&idx, a, b)).unwrap();
                        std::fs::write(dir.join(format!("{z}-{a}-{b}.json")), h).unwrap();
                    } else {
                        std::fs::write(
                            dir.join(format!("{z}-{a}-{b}")),
                            bytes(&g.density(&idx, z, a, b)),
                        )
                        .unwrap();
                    }
                }
            }
        }
        let t = crate::table::open(&dir.join("rows.csv"), None).unwrap();
        std::fs::write(dir.join("points"), points(&t.header, &t.rows, None)).unwrap();
    }
}
