// The Map step: the rows of an answer file over a plain map of the country. Outlines, main roads and
// cities come from a file of the window (map/<code>.json, Natural Earth); blocks, streets and houses come from the country
// file in tiles (src-tauri/src/map.rs). Nothing is asked from the network.
//
// Only what is on screen is read. Then, while nothing else is asked, the ring round it, what lies ahead of the hand and
// the next zoom either way, so that a move finds its tiles ready.
//
// Drawing goes the same way: the lines of the country are cut to the surroundings of the view before they are stroked
// (a dashed border of a whole country is millions of dashes close up, a second a frame, 16.12.2026), the map is drawn
// once with a margin, and while the hand moves that drawing is moved.

import { LOCALE, tErr, tx } from "./i18n.js";
import { HERE } from "./page.js";
import { VERDICT_WORDS } from "./table.js";

const SIDE = 256;
const HOUSES = 14; // map.rs HOUSE_ZOOM
const MIN_Z = 2;
const MAX_Z = 19;
const KEEP = 320; // tiles in memory
const AT_ONCE = 4;
const n = (x) => Number(x).toLocaleString(LOCALE);
const $ = (id) => document.getElementById(id);

export const PAL = {
  dark: { sea: "#0b1015", land: "#10151b", me: "#171d24", edge: "#66717d", adm: "#2c3540", big: "#6d5a45", mid: "#3f3d3a", small: "#2e3032", river: "#23435c", heat: [150, 164, 180], txt: "#c9cfd6", halo: "#12181f", mut: "#7d8894", ok: "#5abd88", chk: "#ff9a4a" },
  light: { sea: "#eef1f2", land: "#f2f1ee", me: "#fffefc", edge: "#8b8f93", adm: "#dcd8d0", big: "#e2b98a", mid: "#e0d8ca", small: "#e8e3da", river: "#a9cbe2", heat: [96, 104, 114], txt: "#3a424b", halo: "#ffffff", mut: "#858c94", ok: "#1f8a52", chk: "#e0660f" },
};

// ---------------- the arithmetic of the map (tested in test/map.test.mjs) ----------------

/** The place of a point on the square map, 0 to 1 from the west and from the north (as map.rs `place`). */
export function place(lat, lon) {
  const s = Math.sin((Math.max(-85.0511, Math.min(85.0511, lat)) * Math.PI) / 180);
  return [(lon + 180) / 360, 0.5 - Math.log((1 + s) / (1 - s)) / (4 * Math.PI)];
}

export const latAt = (y) => (Math.atan(Math.sinh(Math.PI * (1 - 2 * y))) * 180) / Math.PI;

/** Kilometres in one point of the map at the middle of a view. */
export const kmAt = (v) => (40075.017 * Math.cos((latAt(v.y) * Math.PI) / 180)) / (SIDE * 2 ** v.z);

/** The view that shows everything between two places of the map, with a margin; never closer than `most`. */
export function fit([x0, y0, x1, y1], w, h, most = 15) {
  const z = Math.log2(Math.min((w * 0.9) / SIDE / Math.max(x1 - x0, 1e-9), (h * 0.9) / SIDE / Math.max(y1 - y0, 1e-9)));
  return { x: (x0 + x1) / 2, y: (y0 + y1) / 2, z: Math.max(MIN_Z, Math.min(most, z)) };
}

/** The zoom of the tiles drawn for a view. */
export const tileZoom = (z) => Math.max(0, Math.min(HOUSES - 1, Math.round(z)));

/** The tiles of zoom `t` under a view with `ring` more on each side, the middle first. */
export function under(v, w, h, t, ring = 0) {
  const s = SIDE * 2 ** v.z, all = 2 ** t;
  const at = (c, half) => [Math.floor((c - half / s) * all) - ring, Math.floor((c + half / s) * all) + ring];
  const [x0, x1] = at(v.x, w / 2), [y0, y1] = at(v.y, h / 2);
  const out = [];
  for (let y = Math.max(0, y0); y <= Math.min(all - 1, y1); y++) for (let x = Math.max(0, x0); x <= Math.min(all - 1, x1); x++) out.push([t, x, y]);
  const far = ([, x, y]) => Math.hypot(x + 0.5 - v.x * all, y + 0.5 - v.y * all);
  return out.sort((a, b) => far(a) - far(b));
}

/** What to read for a view, the most wanted first: on screen, then ahead of the hand (`dir`, points of the map a move
 *  went by), the ring round, the next zoom in and out. */
export function wanted(v, w, h, dir = [0, 0]) {
  const t = tileZoom(v.z), close = v.z >= HOUSES - 0.5;
  const s = SIDE * 2 ** v.z;
  const look = (view, ring = 0) => [...(close ? under(view, w, h, HOUSES, ring) : []), ...under(view, w, h, t, close ? 0 : ring)];
  const seen = look(v);
  const len = Math.hypot(...dir);
  const ahead = len > 0 ? look({ ...v, x: v.x + (dir[0] / len) * (w / 2 / s), y: v.y + (dir[1] / len) * (h / 2 / s) }) : [];
  const nearer = close ? [] : v.z >= HOUSES - 1.5 ? under({ ...v, z: v.z + 1 }, w, h, HOUSES) : under({ ...v, z: v.z + 1 }, w, h, t + 1);
  const all = [...seen, ...ahead, ...look(v, 1), ...nearer, ...(t > 0 ? under({ ...v, z: v.z - 1 }, w, h, t - 1) : [])];
  const keys = new Set();
  const list = all.filter((q) => !keys.has(q.join()) && keys.add(q.join()));
  return { list, seen: seen.length };
}

/** A round length for the scale: at most `room` points of the map. */
export function scale(km, room = 120) {
  const steps = [1000, 500, 200, 100, 50, 20, 10, 5, 2, 1, 0.5, 0.2, 0.1, 0.05, 0.02, 0.01];
  const s = steps.find((x) => x <= km * room) ?? 0.01;
  return { text: s >= 1 ? `${n(s)} km` : `${n(Math.round(s * 1000))} m`, width: s / km };
}

/** "BULEVAR KRALJA ALEKSANDRA" is written so in some country files; a map reads better without the shouting. */
export const calm = (name) => (name.length > 3 && name === name.toUpperCase() && name !== name.toLowerCase()
  ? name.toLowerCase().replace(/(^|[\s\-'’(/])(\p{L})/gu, (_, a, b) => a + b.toUpperCase())
  : name.replace(/(?<!\p{L})\p{Lu}{3,}(?!\p{L})/gu, (w) => (/[AEIOUY]/.test(w.normalize("NFD")) ? w[0] + w.slice(1).toLowerCase() : w)));

/** Metres on the ground as points of the screen, at a place `y` of the map and a zoom. */
export const circle = (metres, y, z) => metres / 1000 / kmAt({ y, z });

/** "44.8125, 20.4612" as people paste it from a map: two numbers, latitude first, a decimal comma read too; a point off
 *  the globe or anything else is null. The same reading as `parse_point` of the demo, but words make it an address. */
export function pointOf(text) {
  if (/\p{L}/u.test(text)) return null;
  const parts = text.match(/-?\d+(?:[.,]\d+)?/g) ?? [];
  if (parts.length !== 2) return null;
  const [lat, lon] = parts.map((p) => Number(p.replace(",", ".")));
  return Math.abs(lat) <= 90 && Math.abs(lon) <= 180 ? [lat, lon] : null;
}

// ---------------- cutting the lines of a country to what is round the view ----------------

/** A ring cut to a box [x0, y0, x1, y1]: the part of the area inside it (Sutherland and Hodgman). */
export function cutRing(a, [x0, y0, x1, y1]) {
  let p = a;
  for (const [i, at, keep] of [[0, x0, 1], [0, x1, -1], [1, y0, 1], [1, y1, -1]]) {
    const out = [];
    for (let k = 0, j = p.length - 2; k < p.length; j = k, k += 2) {
      const a1 = (p[j + i] - at) * keep, b1 = (p[k + i] - at) * keep;
      if (a1 >= 0 !== b1 >= 0) { const t = a1 / (a1 - b1); out.push(p[j] + (p[k] - p[j]) * t, p[j + 1] + (p[k + 1] - p[j + 1]) * t); }
      if (b1 >= 0) out.push(p[k], p[k + 1]);
    }
    p = out;
    if (!p.length) break;
  }
  return p;
}

/** A line cut to a box: the pieces of it inside, each [x, y, x, y, ...]. */
export function cutLine(a, [x0, y0, x1, y1]) {
  const out = [];
  let cur = null;
  for (let k = 2; k < a.length; k += 2) {
    const ax = a[k - 2], ay = a[k - 1], dx = a[k] - ax, dy = a[k + 1] - ay;
    let t0 = 0, t1 = 1;
    for (const [d, lo, hi] of [[dx, x0 - ax, x1 - ax], [dy, y0 - ay, y1 - ay]]) {
      if (d === 0) { if (lo > 0 || hi < 0) t1 = -1; continue; }
      t0 = Math.max(t0, Math.min(lo / d, hi / d));
      t1 = Math.min(t1, Math.max(lo / d, hi / d));
    }
    if (t0 > t1) { cur = null; continue; }
    if (!cur || t0 > 0) { cur = [ax + dx * t0, ay + dy * t0]; out.push(cur); }
    cur.push(ax + dx * t1, ay + dy * t1);
    if (t1 < 1) cur = null;
  }
  return out;
}

/** How dark each byte of a tile is drawn: by the houses of a block-sized square, so the shade keeps its meaning. */
export function shades(km) {
  const per = Math.max(1, ((km * 1000) / 22) ** 2 * 0.9);
  return Uint8Array.from({ length: 256 }, (_, b) => (b ? Math.min(150, 28 + 95 * Math.log1p(((Math.exp(b / 18) - 1) / per) * 1.3)) * 0.8 : 0));
}

/** The rows with a point as the program sends them: places on the map, whether to check, the number of the row. */
export function readPoints(buf) {
  const raw = new Int32Array(buf), k = raw.length / 3;
  const p = { k, x: new Float64Array(k), y: new Float64Array(k), check: new Uint8Array(k), row: new Uint32Array(k), checks: 0 };
  for (let i = 0; i < k; i++) {
    [p.x[i], p.y[i]] = place(raw[3 * i] / 1e7, raw[3 * i + 1] / 1e7);
    const tag = raw[3 * i + 2] >>> 0;
    p.row[i] = tag >>> 1;
    p.checks += p.check[i] = tag & 1;
  }
  return p;
}

/** The two corners round the rows. When nine rows of ten lie on the mainland (`main`), round those: one shop in Alaska or
 *  Réunion does not make the rest a speck. */
export function boundsOf(p, main = null) {
  if (!p?.k) return null;
  const on = (i) => !main || (p.x[i] >= main[0] && p.y[i] >= main[1] && p.x[i] <= main[2] && p.y[i] <= main[3]);
  let inside = 0;
  for (let i = 0; i < p.k; i++) inside += on(i) ? 1 : 0;
  const all = !main || inside < p.k * 0.9;
  const b = [1, 1, 0, 0];
  for (let i = 0; i < p.k; i++) {
    if (!all && !on(i)) continue;
    b[0] = Math.min(b[0], p.x[i]); b[1] = Math.min(b[1], p.y[i]); b[2] = Math.max(b[2], p.x[i]); b[3] = Math.max(b[3], p.y[i]);
  }
  return b;
}

/** The zoom of the City view: so many kilometres over the shorter side of the map, whatever the window and the latitude. At 20
 *  a city, its roads and its blocks are read at a glance. */
export const cityZoom = (y, side, km = 20) => Math.log2((kmAt({ y, z: 0 }) * side) / km);

/** The half-width of the dot of a row: by how close the view is, and never a speck when only some rows are on the screen
 *  (38 rows a filter left could not be seen on the United States, 16.12.2026). */
export const dot = (km, rows) => Math.max(km > 0.3 ? 1.25 : km > 0.08 ? 2.2 : km > 0.02 ? 3.6 : 5, rows <= 300 ? 4 : rows <= 2000 ? 2.6 : 0);

/** Thousands of rows on one screen: the rows of every spot of `side` points counted, green or orange by what they mostly
 *  are. Orange when a third of them are to check: drawn one over another, a few of them would paint all of it orange. */
export function spots(seen, side) {
  const m = new Map();
  for (const [x, y, check] of seen) {
    const k = Math.floor(x / side) + Math.floor(y / side) * 65536;
    const e = m.get(k) ?? [0, 0];
    e[check] += 1;
    m.set(k, e);
  }
  return [...m].map(([k, [ok, chk]]) => ({ x: (k % 65536) * side, y: Math.floor(k / 65536) * side, rows: ok + chk, check: chk * 3 >= ok + chk }));
}

// ---------------- what is drawn ----------------

const AREAS = ["far", "land", "me", "lake"]; // what is filled; the rest are lines
const LINES = ["land", "edge", "dash", "adm", "big", "mid", "small", "river"];

/** The lines of a country as places on the map, each with the box round it. */
function lines(d) {
  const [w, s, e, nn] = d.box;
  const [x0, y0] = place(nn, w), [x1, y1] = place(s, e);
  const read = (a) => {
    const p = new Float64Array(a.length), b = [1, 1, 0, 0];
    let lon = 0, lat = 0;
    for (let i = 0; i < a.length; i += 2) {
      lon += a[i]; lat += a[i + 1];
      [p[i], p[i + 1]] = place(lat / 1e4, lon / 1e4);
      b[0] = Math.min(b[0], p[i]); b[1] = Math.min(b[1], p[i + 1]); b[2] = Math.max(b[2], p[i]); b[3] = Math.max(b[3], p[i + 1]);
    }
    return { p, b };
  };
  const out = { box: [x0, y0, x1, y1], city: d.city.map((q) => [q[0], ...place(q[1], q[2]), q[3], q[4]]), names: d.names.map((q) => [q[0], ...place(q[1], q[2])]) };
  for (const k of ["far", "land", "me", "edge", "dash", "adm", "big", "mid", "small", "river", "lake"]) out[k] = d[k].map(read);
  return out;
}

/** The paths round a view, three views wide and high: kept until the view leaves them or its zoom moves on. */
function round(B, v, w, h) {
  const s = SIDE * 2 ** v.z, half = [w / 2 / s, h / 2 / s];
  const N = B.near;
  if (N && Math.abs(N.z - v.z) <= 0.75 && v.x - half[0] >= N.box[0] && v.x + half[0] <= N.box[2] && v.y - half[1] >= N.box[1] && v.y + half[1] <= N.box[3]) return N;
  const box = [v.x - 3 * half[0], v.y - 3 * half[1], v.x + 3 * half[0], v.y + 3 * half[1]];
  const meets = (b) => b[0] <= box[2] && b[2] >= box[0] && b[1] <= box[3] && b[3] >= box[1];
  const inside = (b) => b[0] >= box[0] && b[2] <= box[2] && b[1] >= box[1] && b[3] <= box[3];
  const out = { z: v.z, x: v.x, y: v.y, box, fill: {}, line: {} };
  const add = (path, a, ring) => {
    let lx = Infinity, ly = Infinity;
    for (let i = 0; i < a.length; i += 2) {
      const x = (a[i] - v.x) * s, y = (a[i + 1] - v.y) * s;
      // points closer than half a point of the map say nothing
      if (i && i < a.length - 2 && Math.abs(x - lx) < 0.5 && Math.abs(y - ly) < 0.5) continue;
      path[i ? "lineTo" : "moveTo"](x, y);
      lx = x; ly = y;
    }
    if (ring && a.length) path.closePath();
  };
  for (const k of AREAS) {
    const p = (out.fill[k] = new Path2D());
    for (const q of B[k]) if (meets(q.b)) add(p, inside(q.b) ? q.p : cutRing(q.p, box), true);
  }
  for (const k of LINES) {
    const p = (out.line[k] = new Path2D());
    for (const q of B[k]) if (meets(q.b)) { if (inside(q.b)) add(p, q.p); else for (const a of cutLine(q.p, box)) add(p, a); }
  }
  B.near = out;
  return out;
}

/** One map: its country, its tiles and its rows. Drawn on the canvas of the step and once more for the report. */
const M = { token: 0, key: null, code: null, base: null, towns: [], ready: false, tiles: new Map(), busy: new Set(), queue: [], pts: null,
  view: null, dir: [0, 0], on: [true, true], sel: null, at: null, look: false, told: null, mode: "all", touched: false, raf: 0, layer: null, stale: false, cost: 0, drawn: 0, moved: 0, rest: 0, waiters: [] };
let invoke = null;

const keyOf = (q) => q.join();

function tile(q) {
  const k = keyOf(q), t = M.tiles.get(k);
  if (t) { M.tiles.delete(k); M.tiles.set(k, t); } // the last used stays the longest
  return t;
}

function pump() {
  while (M.ready && M.busy.size < AT_ONCE && M.queue.length) {
    const q = M.queue.shift(), k = keyOf(q);
    if (M.tiles.has(k) || M.busy.has(k)) continue;
    const token = M.token;
    M.busy.add(k);
    const ask = q[0] === HOUSES ? invoke("map_houses", { code: M.code, x: q[1], y: q[2] }) : invoke("map_tile", { code: M.code, z: q[0], x: q[1], y: q[2] }).then((b) => ({ raw: new Uint8Array(b) }));
    ask.catch(() => ({ raw: new Uint8Array(0), houses: [], streets: [] })).then((t) => {
      if (token !== M.token) return;
      M.busy.delete(k);
      M.tiles.set(k, t);
      for (const old of M.tiles.keys()) { if (M.tiles.size <= KEEP) break; M.tiles.delete(old); }
      if (!M.seen || M.seen.has(k)) { M.stale = true; draw(); }
      pump();
      if (!M.busy.size && !M.queue.length) for (const f of M.waiters.splice(0)) f();
    });
  }
}

/** Ask for what the view needs; what an earlier view asked for and nobody has begun is dropped. */
function plan(v, w, h) {
  const { list, seen } = wanted(v, w, h, M.dir);
  M.seen = new Set(list.slice(0, seen).map(keyOf));
  M.queue = list.filter((q) => !M.tiles.has(keyOf(q)) && !M.busy.has(keyOf(q)));
  pump();
}

/** The picture of a tile in the colours of the theme; made when it is first drawn. */
function picture(q, t, pal, km) {
  if (!t.raw?.length) return null;
  if (t.pal === pal) return t.can;
  const im = new ImageData(SIDE, SIDE), a = shades(km), [r, g, b] = pal.heat;
  for (let i = 0; i < t.raw.length; i++) if (t.raw[i]) { im.data[4 * i] = r; im.data[4 * i + 1] = g; im.data[4 * i + 2] = b; im.data[4 * i + 3] = a[t.raw[i]]; }
  t.can = new OffscreenCanvas(SIDE, SIDE);
  t.can.getContext("2d").putImageData(im, 0, 0);
  t.pal = pal;
  return t.can;
}

const widths = new Map();
/** Half the width of a text in the font set; measured once. */
function halfWidth(c, text) {
  const k = `${c.font}|${text}`;
  let x = widths.get(k);
  if (x === undefined) { if (widths.size > 20_000) widths.clear(); widths.set(k, (x = c.measureText(text).width / 2)); }
  return x;
}

function paint(cv, w, h, dpr, v, pal) {
  if (cv.width !== Math.round(w * dpr) || cv.height !== Math.round(h * dpr)) { cv.width = Math.round(w * dpr); cv.height = Math.round(h * dpr); }
  const c = cv.getContext("2d"), s = SIDE * 2 ** v.z, km = kmAt(v), B = M.base;
  const X = (x) => (x - v.x) * s + w / 2, Y = (y) => (y - v.y) * s + h / 2;
  const plain = () => c.setTransform(dpr, 0, 0, dpr, 0, 0);
  plain();
  c.fillStyle = pal.sea; c.fillRect(0, 0, w, h);
  c.lineJoin = c.lineCap = "round";
  const N = B && round(B, v, w, h), k = N ? 2 ** (v.z - N.z) : 1;
  const line = (name, fill, stroke, lw, dash) => {
    c.setTransform(dpr * k, 0, 0, dpr * k, dpr * X(N.x), dpr * Y(N.y));
    if (fill) { c.fillStyle = fill; c.fill(N.fill[name], "evenodd"); }
    if (stroke) { c.strokeStyle = stroke; c.lineWidth = lw / k; c.setLineDash((dash ?? []).map((x) => x / k)); c.stroke(N.line[name] ?? N.fill[name]); c.setLineDash([]); }
    plain();
  };
  if (B) {
    line("far", pal.land, pal.land, 1);
    line("land", pal.land, pal.adm, 1);
    line("me", pal.me);
  } else { c.fillStyle = pal.me; c.fillRect(0, 0, w, h); }

  // the blocks: the tiles of this zoom, under them the coarser ones that are here until these come
  const t = tileZoom(v.z), close = v.z >= HOUSES - 0.5;
  const houses = close ? under(v, w, h, HOUSES).map((q) => [q, tile(q)]) : [];
  const drawn = (q) => {
    const size = s / 2 ** q[0], tl = tile(q);
    if (!tl) return false;
    const can = picture(q, tl, pal, kmAt({ y: v.y, z: q[0] }));
    if (can) c.drawImage(can, X(q[1] / 2 ** q[0]), Y(q[2] / 2 ** q[0]), size, size);
    return true;
  };
  if (!close || houses.some(([, tl]) => !tl)) {
    const missing = under(v, w, h, t).filter((q) => !M.tiles.has(keyOf(q)));
    if (missing.length) {
      // clip to the tiles that are missing, so a block is never shaded twice
      c.save(); c.beginPath();
      for (const q of missing) c.rect(X(q[1] / 2 ** t), Y(q[2] / 2 ** t), s / 2 ** t, s / 2 ** t);
      c.clip();
      for (let up = t - 1; up >= Math.max(0, t - 5); up--) { const list = under(v, w, h, up); if (list.every((q) => M.tiles.has(keyOf(q)))) { list.forEach(drawn); break; } }
      c.restore();
    }
    under(v, w, h, t).forEach(drawn);
  }

  // the lines are drawn for a look from afar: closer than this they run beside the real roads
  const far = km > 0.12;
  if (B) {
    if (km > 0.05) line("river", null, pal.river, far ? 1 : 1.6);
    line("lake", pal.river);
    line("adm", null, pal.adm, 1, [3, 3]);
    if (km > 0.05) {
      if (km < 0.45) line("small", null, pal.small, 1);
      if (km < 2.5) line("mid", null, pal.mid, km < 0.3 ? 1.6 : 1);
      line("big", null, pal.big, km < 0.3 ? 2.4 : km < 1.5 ? 1.6 : 1);
    }
    line("edge", null, pal.edge, 1.4);
    line("dash", null, pal.edge, 1.4, [5, 5]);
  }

  // houses
  const side = s / 2 ** HOUSES;
  const inTile = (q, hx, hy) => [X(q[1] / 2 ** HOUSES) + (hx / 8192) * side, Y(q[2] / 2 ** HOUSES) + (hy / 8192) * side];
  if (close) {
    const z = Math.max(1.2, Math.min(5, 0.006 / km));
    c.fillStyle = `rgb(${pal.heat})`;
    // a point sampled from an address range: the street runs here, no house is known; it is fainter
    for (const [known, shade] of [[false, 0.22], [true, 0.55]]) {
      c.globalAlpha = shade;
      c.beginPath();
      for (const [q, tl] of houses) {
        const x0 = X(q[1] / 2 ** HOUSES), y0 = Y(q[2] / 2 ** HOUSES), one = side / 8192;
        for (const a of tl?.houses ?? []) {
          if ((a[2] !== "") !== known) continue;
          const x = x0 + a[0] * one, y = y0 + a[1] * one;
          if (x > -9 && y > -9 && x < w + 9 && y < h + 9) c.rect(x - z, y - z, 2 * z, 2 * z);
        }
      }
      c.fill();
    }
    c.globalAlpha = 1;
  }

  // the rows: thousands at once as small squares, one for a spot; fewer as dots, close up with a rim
  const P = M.pts, rows = [];
  let r = 5;
  if (P) {
    const seen = rows;
    for (let i = 0; i < P.k; i++) { const x = X(P.x[i]), y = Y(P.y[i]); if (x > -9 && y > -9 && x < w + 9 && y < h + 9) seen.push(i); }
    const many = seen.length > 20_000;
    r = dot(km, seen.length);
    if (many) {
      const side = km > 1 ? 2 : 3;
      for (const q of spots(seen.filter((i) => M.on[P.check[i]]).map((i) => [X(P.x[i]) + 9, Y(P.y[i]) + 9, P.check[i]]), side)) {
        c.fillStyle = q.check ? pal.chk : pal.ok;
        c.globalAlpha = Math.min(1, 0.45 + 0.2 * Math.log1p(q.rows));
        c.fillRect(q.x - 9, q.y - 9, side, side);
      }
    }
    for (const kind of many ? [] : [0, 1]) {
      if (!M.on[kind]) continue;
      c.fillStyle = kind ? pal.chk : pal.ok;
      c.globalAlpha = kind ? 1 : km > 0.3 ? 0.7 : 0.9;
      for (const i of seen) {
        if (P.check[i] !== kind) continue;
        const x = X(P.x[i]), y = Y(P.y[i]);
        c.beginPath(); c.arc(x, y, r, 0, 7); c.fill();
        if (r > 3) { c.strokeStyle = pal.me; c.lineWidth = 1; c.stroke(); }
      }
    }
    c.globalAlpha = 1;
  }

  // names, the most telling first; one that would lie over another is left out
  const used = [];
  const clash = (b) => used.some((u) => b[0] < u[2] && b[2] > u[0] && b[1] < u[3] && b[3] > u[1]);
  const write = (text, x, y, col) => { c.textAlign = "center"; c.textBaseline = "middle"; c.strokeStyle = pal.halo; c.lineWidth = 3.5; c.strokeText(text, x, y); c.fillStyle = col; c.fillText(text, x, y); };
  const name = (text, x, y, size, col, weight = 500) => {
    if (x < 0 || y < 0 || x > w || y > h) return;
    c.font = `${weight} ${size}px system-ui, sans-serif`;
    const m = halfWidth(c, text) + 5;
    const b = [x - m, y - size * 0.75 - 3, x + m, y + size * 0.75 + 3];
    if (b[0] < 2 || b[1] < 2 || b[2] > w - 2 || b[3] > h - 2 || clash(b)) return;
    used.push(b);
    write(text, x, y, col);
  };
  // close up no name lies over a row
  if (P && close && rows.length < 400) for (const i of rows) if (M.on[P.check[i]]) { const x = X(P.x[i]), y = Y(P.y[i]); used.push([x - r, y - r, x + r, y + r]); }
  const city = (q) => q[4] === 1;
  if (B && km > 0.02) for (const q of B.city) if (city(q) ? km < 1.5 || q[3] > 300_000 : km > 0.15 && (km < 1 || q[3] > 1e6)) name(q[0], X(q[1]), Y(q[2]) - 11, q[3] > 5e5 ? 15 : city(q) ? 13 : 11, city(q) ? pal.txt : pal.mut, city(q) ? 600 : 400);
  if (B && km > 0.25) for (const q of B.names) name(q[0].toUpperCase(), X(q[1]), Y(q[2]), 11, pal.mut);
  if (close && v.z >= HOUSES + 0.7) {
    const said = new Map(); // a street runs through several tiles: its name is written again only far from the last one
    for (const [q, tl] of houses) for (const [text, sx, sy, a, count] of tl?.streets ?? []) {
      if (count < 5 && v.z < 16) continue;
      const [x, y] = inTile(q, sx, sy);
      if (x < 0 || y < 0 || x > w || y > h) continue;
      const label = calm(text);
      c.font = "500 12px system-ui, sans-serif";
      const l = halfWidth(c, label), steps = Math.max(1, Math.ceil(l / 9)), bs = [];
      for (let i = -steps; i <= steps; i++) { const d = (i / steps) * l, bx = x + d * Math.cos(a), by = y + d * Math.sin(a); bs.push([bx - 9, by - 9, bx + 9, by + 9]); }
      if (said.get(label)?.some((p) => Math.hypot(p[0] - x, p[1] - y) < 320) || bs.some(clash)) continue;
      said.set(label, [...(said.get(label) ?? []), [x, y]]);
      used.push(...bs);
      c.save(); c.translate(x, y); c.rotate(a); write(label, 0, 0, pal.txt); c.restore();
    }
    if (v.z >= 16.8) for (const [q, tl] of houses) for (const a of tl?.houses ?? []) if (a[2]) { const [x, y] = inTile(q, a[0], a[1]); name(a[2], x, y - 12, 10, pal.mut, 400); }
  }
  const least = km > 0.5 ? Infinity : km > 0.3 ? 9000 : km > 0.15 ? 4000 : km > 0.06 ? 1200 : 150;
  if (v.z < 16) for (const q of M.towns) { if (q[3] < least) break; name(q[0], X(q[1]), Y(q[2]) - 9, q[3] > 9000 ? 12.5 : 11.5, pal.txt); }
}

const theme = () => PAL[document.documentElement.dataset.theme === "light" ? "light" : "dark"];

const MARGIN = 0.25; // how much of the view is drawn beyond each edge of it
const REST = 130; // the hand is at rest after so many milliseconds

/** Show the drawing of the map, moved and scaled to the view; drawn anew when the hand rests or runs out of it. */
function show(cv, w, h, dpr, v, pal) {
  const L = M.layer, now = performance.now(), moving = now - M.moved < REST;
  const k = L ? 2 ** (v.z - L.v.z) : 0, s = SIDE * 2 ** v.z;
  const off = L ? [(L.v.x - v.x) * s, (L.v.y - v.y) * s] : [0, 0];
  const fits = L && L.w === w && L.h === h && L.dpr === dpr && L.pal === pal && L.key === M.key;
  const covers = fits && Math.abs(off[0]) + w / 2 <= (L.can.width / dpr / 2) * k + 0.5 && Math.abs(off[1]) + h / 2 <= (L.can.height / dpr / 2) * k + 0.5;
  const changed = !fits || M.stale || L.v.z !== v.z;
  // a quick drawing is made every time; a slower one waits for the hand, but not long, unless there is nothing to move
  const due = !moving || M.cost < 3 || (M.cost < 40 && now - M.drawn > 250);
  const anew = !fits || (!covers && (k > 0.97 || due)) || (changed && due);
  if (anew) {
    const W = Math.round(w * (1 + 2 * MARGIN)), H = Math.round(h * (1 + 2 * MARGIN));
    const can = L?.can ?? new OffscreenCanvas(1, 1);
    M.stale = false;
    paint(can, W, H, dpr, v, pal);
    M.cost = performance.now() - now;
    M.drawn = performance.now();
    M.layer = { can, v, w, h, dpr, pal, key: M.key };
    return show(cv, w, h, dpr, v, pal);
  }
  if (changed) { clearTimeout(M.rest); M.rest = setTimeout(draw, moving ? REST : 0); }
  if (cv.width !== Math.round(w * dpr) || cv.height !== Math.round(h * dpr)) { cv.width = Math.round(w * dpr); cv.height = Math.round(h * dpr); }
  const c = cv.getContext("2d"), W = L.can.width * k, H = L.can.height * k;
  c.setTransform(1, 0, 0, 1, 0, 0);
  if (!covers) { c.fillStyle = pal.land; c.fillRect(0, 0, cv.width, cv.height); }
  const at = [cv.width / 2 + off[0] * dpr - W / 2, cv.height / 2 + off[1] * dpr - H / 2];
  // at rest the drawing lies on whole points of the screen, or its letters blur
  if (k === 1) { at[0] = Math.round(at[0]); at[1] = Math.round(at[1]); }
  c.drawImage(L.can, at[0], at[1], W, H);
  if (M.at) {
    c.setTransform(dpr, 0, 0, dpr, 0, 0);
    asked(c, v, w, h, pal);
  }
  if (M.sel) {
    c.setTransform(dpr, 0, 0, dpr, 0, 0);
    c.strokeStyle = pal.txt; c.lineWidth = 2; c.beginPath();
    c.arc((M.pts.x[M.sel.at] - v.x) * s + w / 2, (M.pts.y[M.sel.at] - v.y) * s + h / 2, kmAt(v) > 0.02 ? 9 : 10, 0, 7);
    c.stroke();
  }
}

/** What was asked on the map: the point pressed, the circle out to its nearest address and the line to it; or the places
 *  of an address, the chosen one large. */
function asked(c, v, w, h, pal) {
  const s = SIDE * 2 ** v.z, X = (x) => (x - v.x) * s + w / 2, Y = (y) => (y - v.y) * s + h / 2;
  const { pt, hits, i } = M.at, a = hits?.[i];
  if (pt && a) {
    const r = circle(a.metres, pt[1], v.z);
    c.strokeStyle = pal.chk; c.lineWidth = 1.5;
    c.setLineDash([3, 6]); c.beginPath(); c.arc(X(pt[0]), Y(pt[1]), r, 0, 7); c.stroke();
    c.globalAlpha = 0.07; c.fillStyle = pal.chk; c.fill(); c.globalAlpha = 1;
    c.setLineDash([5, 5]); c.beginPath(); c.moveTo(X(pt[0]), Y(pt[1])); c.lineTo(X(a.x), Y(a.y)); c.stroke();
    c.setLineDash([]);
  }
  for (const [j, o] of (hits ?? []).entries()) {
    const on = j === i;
    c.globalAlpha = on ? 1 : 0.6;
    c.fillStyle = o.check ? pal.chk : pal.ok;
    c.beginPath(); c.arc(X(o.x), Y(o.y), on ? 8 : 5, 0, 7); c.fill();
    c.globalAlpha = 1;
    if (on) { c.strokeStyle = pal.halo; c.lineWidth = 2; c.stroke(); }
  }
  if (pt) {
    c.fillStyle = pal.halo; c.strokeStyle = pal.txt; c.lineWidth = 2;
    c.beginPath(); c.arc(X(pt[0]), Y(pt[1]), 6, 0, 7); c.fill(); c.stroke();
  }
}

function draw() {
  cancelAnimationFrame(M.raf);
  M.raf = requestAnimationFrame(() => {
    const box = $("map-box"), w = box.clientWidth, h = box.clientHeight;
    if (!w || !h || !M.view) return;
    show($("map-canvas"), w, h, devicePixelRatio || 1, M.view, theme());
    const s = scale(kmAt(M.view));
    $("map-scale").firstElementChild.textContent = s.text;
    $("map-scale").lastElementChild.style.width = `${s.width}px`;
    plan(M.view, w, h);
  });
}

// ---------------- the hand ----------------

function zoomAt(by, mx, my) {
  const box = $("map-box"), v = M.view;
  const z = Math.max(MIN_Z, Math.min(MAX_Z, v.z + by)), s = SIDE * 2 ** v.z, t = SIDE * 2 ** z;
  const dx = mx - box.clientWidth / 2, dy = my - box.clientHeight / 2;
  M.view = { x: v.x + dx / s - dx / t, y: Math.max(0, Math.min(1, v.y + dy / s - dy / t)), z };
  M.touched = true;
  M.moved = performance.now();
  left();
  draw();
}

/** The hand moved the map: it is none of the three views any more. */
function left() {
  if (M.mode === null) return;
  M.mode = null;
  drawViews();
}

function moveBy(dx, dy) {
  const s = SIDE * 2 ** M.view.z;
  M.view = { ...M.view, x: Math.max(0, Math.min(1, M.view.x + dx / s)), y: Math.max(0, Math.min(1, M.view.y + dy / s)) };
  M.dir = [dx, dy];
  M.touched = true;
  M.moved = performance.now();
  left();
  draw();
}

/** The three views of the switch: the whole country, all the rows, and the scale of a city. The last only
 *  changes the scale: the middle of the map stays where the person has put it. On the screen of one address the second is
 *  the answer. */
function views(mode) {
  const box = $("map-box"), w = box.clientWidth || 800, h = box.clientHeight || 500, whole = M.base?.box ?? [0, 0, 1, 1];
  M.mode = mode;
  M.touched = false;
  M.dir = [0, 0];
  if (mode === "city") M.view = { ...M.view, z: cityZoom(M.view.y, Math.min(w, h)) };
  else if (mode === "all" && M.at) {
    go(M.at);
    M.touched = false;
  } else M.view = fit((mode === "all" && boundsOf(M.pts, M.base?.box)) || whole, w, h);
  draw();
  drawViews();
}

function drawViews() {
  for (const [id, mode, text, tip, here] of [["map-v-country", "country", tx("Country"), tx("The whole country"), true],
    ["map-v-all", "all", M.look ? tx("Answer") : tx("All rows"), M.look ? tx("Back to the answer") : tx("Every row with a point"), M.look ? !!M.at : !!M.pts?.k],
    ["map-v-city", "city", tx("City"), tx("The scale of a city, around the middle of the map"), true]]) {
    const b = $(id);
    b.hidden = !here;
    b.textContent = text;
    b.title = tip;
    b.classList.toggle("on", M.mode === mode);
    b.setAttribute("aria-pressed", String(M.mode === mode));
  }
}

const home = () => views(M.look ? (M.at?.hits ? "all" : "country") : "all");

/** The rows of the spot nearest to a press: several rows may name one house. */
function pickAt(mx, my) {
  const box = $("map-box"), P = M.pts, s = SIDE * 2 ** M.view.z;
  let best = -1, bd = 14;
  for (let i = 0; i < (P?.k ?? 0); i++) {
    if (!M.on[P.check[i]]) continue;
    const d = Math.hypot((P.x[i] - M.view.x) * s + box.clientWidth / 2 - mx, (P.y[i] - M.view.y) * s + box.clientHeight / 2 - my);
    if (d < bd) { bd = d; best = i; }
  }
  if (best < 0) return askAt(latAt(M.view.y + (my - box.clientHeight / 2) / s), (M.view.x + (mx - box.clientWidth / 2) / s) * 360 - 180);
  const all = [];
  for (let i = 0; i < P.k; i++) if (P.x[i] === P.x[best] && P.y[i] === P.y[best] && M.on[P.check[i]]) all.push(i);
  return pick({ all, i: 0, at: best });
}

const make = (tag, text, cls) => Object.assign(document.createElement(tag), { textContent: text, className: cls ?? "" });
const far = (m) => (m < 1000 ? `${n(Math.round(m))} m` : `${(m / 1000).toLocaleString(LOCALE, { minimumFractionDigits: 1, maximumFractionDigits: 1 })} km`);

/** A press on an empty place: the addresses nearest to it. */
export async function askAt(lat, lon, fly = false) {
  const [x, y] = place(lat, lon), at = (M.at = { pt: [x, y], lat, lon, hits: null, i: 0 }), token = M.token;
  M.sel = null;
  $("map-card").hidden = true;
  if (!fly) M.told?.(lat, lon); // typed by the person, it stays as typed
  draw();
  let hits;
  if (M.missing) hits = []; // no file of this country yet: the card says how to take it
  else try { hits = await invoke("look_point", { code: M.code, lat, lon }); } catch (e) { hits = tErr(String(e)); }
  if (token !== M.token || M.at !== at) return;
  answered(at, hits, fly);
}

/** Show the answers to an address. */
export function showPlaces(hits) {
  M.sel = null;
  M.at = { pt: null, hits: null, i: 0 };
  answered(M.at, hits, true);
}

function answered(at, hits, fly) {
  at.failed = typeof hits === "string" ? hits : null;
  at.hits = at.failed ? [] : hits.map((h) => { const [x, y] = place(h.lat, h.lon); return { ...h, address: calm(h.address), x, y }; });
  if (fly) go(at);
  else drawViews();
  card();
}

/** Bring what is asked into the part of the map the card leaves free. */
function go(at) {
  const box = $("map-box"), a = at.hits[at.i], w = box.clientWidth || 800, h = box.clientHeight || 500, side = w > 620 ? 320 : 0;
  const [x, y] = at.pt ?? (a ? [a.x, a.y] : []);
  if (x === undefined) return;
  let z = a && !at.pt ? { city: 12, street: 15 }[a.precision] ?? 16.5 : 16.5;
  if (at.pt && a) while (z > 8 && circle(a.metres, y, z) > Math.min(w - side, h) / 2 - 24) z -= 0.25;
  M.view = { x: x - side / 2 / (SIDE * 2 ** z), y, z };
  M.touched = true;
  M.mode = "all";
  drawViews();
  draw();
}

/** The card of what was asked: the address, its distance and point, and what else it may be. */
function card() {
  const box = $("map-card"), at = M.at, a = at?.hits?.[at.i];
  box.hidden = !at;
  draw();
  if (!at) return;
  box.replaceChildren(Object.assign(make("button", "×", "x"), { title: tx("Close"), onclick: () => { M.at = null; card(); } }));
  if (!a && M.missing) {
    const get = make("button", M.missing.word, "btn sm main");
    get.onclick = () => { M.at = null; card(); M.missing.get(); }; // the download is shown under the line
    box.append(make("b", tx("No country file yet")), make("small", M.missing.text), get);
    return;
  }
  if (!a) {
    box.append(make("b", at.failed ? tx("The answer could not be read") : at.pt ? tx("No address near this point") : VERDICT_WORDS.none),
      make("small", at.failed ?? (at.pt ? tx("The country file knows no address within about ten kilometres.") : tx("The country file has nothing like this address. Check the street and the town."))));
    return;
  }
  box.append(make("small", a.check ? VERDICT_WORDS.check : VERDICT_WORDS.found, a.check ? "chk" : "ok"), make("b", a.address || "—", "big"), make("small", a.town));
  if (a.reason) box.append(make("p", tErr(a.reason), "chk"));
  if (at.pt) box.append(make("small", tx("{far} from your point", { far: far(a.metres) })));
  const point = `${a.lat.toFixed(6)}, ${a.lon.toFixed(6)}`, line = make("div", "", "row");
  for (const [word, text] of [[tx("Copy point"), point], [tx("Copy address"), [a.address, a.town].filter(Boolean).join(", ")]]) {
    const b = make("button", word, "btn sm");
    b.onclick = async () => {
      try { await navigator.clipboard.writeText(text); b.textContent = tx("Copied"); } catch { b.textContent = tx("Not copied"); }
      setTimeout(() => { b.textContent = word; }, 1200);
    };
    line.append(b);
  }
  box.append(make("code", point), line);
  if (at.hits.length > 1) {
    box.append(make("small", at.pt ? tx("Other addresses near") : tx("Other places with this address"), "other"));
    at.hits.forEach((o, i) => {
      if (i === at.i) return;
      const b = make("button", [[o.address, o.town].filter(Boolean).join(", "), at.pt && far(o.metres)].filter(Boolean).join(" · "), "alt");
      b.onclick = () => { at.i = i; if (!at.pt) go(at); card(); };
      box.append(b);
    });
  }
}

async function pick(sel) {
  M.sel = sel;
  M.at = null;
  const card = $("map-card");
  card.hidden = !sel;
  draw();
  if (!sel) return;
  const at = sel.all[sel.i], token = M.token;
  let row;
  try { row = await invoke("map_row", { key: M.key, row: M.pts.row[at] }); } catch (e) { row = null; }
  if (token !== M.token || M.sel !== sel) return;
  const shut = Object.assign(make("button", "×", "x"), { title: tx("Close"), onclick: () => pick(null) });
  card.replaceChildren(shut, make("small", tx("Row {n}", { n: n(M.pts.row[at] + 2) })));
  if (!row) { card.append(make("p", tx("The answer file cannot be read any more."))); return; }
  card.append(make("small", M.points ? tx("Your point") : tx("Your address")), make("b", row.address || "—"), make("small", M.points ? tx("Nearest address") : tx("What we found")), make("b", row.found || "—"),
    make("p", row.check ? `${VERDICT_WORDS.check}: ${row.reason ? tErr(row.reason) : tx("look before you trust")}` : VERDICT_WORDS.found, row.check ? "chk" : "ok"));
  if (sel.all.length > 1) {
    const go = (by) => () => pick({ ...sel, i: (sel.i + by + sel.all.length) % sel.all.length });
    const line = make("div", "", "row");
    line.append(Object.assign(make("button", "‹", "btn sm"), { title: tx("The row before"), onclick: go(-1) }), make("span", tx("{i} of {n} rows at this spot", { i: n(sel.i + 1), n: n(sel.all.length) }), "note"),
      Object.assign(make("button", "›", "btn sm"), { title: tx("The next row"), onclick: go(1) }));
    card.append(line);
  }
}

export function wireMap() {
  const box = $("map-box");
  box.addEventListener("wheel", (e) => {
    e.preventDefault();
    if (!M.view) return;
    const b = box.getBoundingClientRect();
    M.dir = [0, 0];
    zoomAt(Math.max(-1, Math.min(1, -e.deltaY * (e.ctrlKey ? 0.015 : 0.0035))), e.clientX - b.left, e.clientY - b.top);
  }, { passive: false });
  let down = null, wait = 0; // a press opens a row only when it is not the first of two
  box.onpointerdown = (e) => {
    if (e.button || e.target.closest("button, .map-card") || !M.view) return;
    down = { x: e.clientX, y: e.clientY, far: 0 };
    box.setPointerCapture(e.pointerId);
  };
  box.onpointermove = (e) => {
    if (!down) return;
    const dx = down.x - e.clientX, dy = down.y - e.clientY;
    down.far += Math.abs(dx) + Math.abs(dy);
    if (down.far < 4) return;
    box.classList.add("drag");
    down.x = e.clientX; down.y = e.clientY;
    moveBy(dx, dy);
  };
  box.onpointercancel = () => { down = null; box.classList.remove("drag"); };
  box.onpointerup = (e) => {
    const was = down;
    down = null;
    box.classList.remove("drag");
    clearTimeout(wait);
    if (!was || was.far >= 4 || e.detail > 1) return;
    const b = box.getBoundingClientRect(), x = e.clientX - b.left, y = e.clientY - b.top;
    wait = setTimeout(() => pickAt(x, y), 220);
  };
  box.ondblclick = (e) => { clearTimeout(wait); if (!e.target.closest("button, .map-card")) { const b = box.getBoundingClientRect(); zoomAt(1, e.clientX - b.left, e.clientY - b.top); } };
  box.onkeydown = (e) => {
    const step = { ArrowLeft: [-80, 0], ArrowRight: [80, 0], ArrowUp: [0, -80], ArrowDown: [0, 80] }[e.key];
    if (step) moveBy(...step);
    else if (e.key === "+" || e.key === "=") zoomAt(1, box.clientWidth / 2, box.clientHeight / 2);
    else if (e.key === "-") zoomAt(-1, box.clientWidth / 2, box.clientHeight / 2);
    else if (e.key === "Escape" && (M.sel || M.at)) pick(null);
    else return;
    e.preventDefault();
  };
  $("map-in").onclick = () => zoomAt(1, box.clientWidth / 2, box.clientHeight / 2);
  $("map-out").onclick = () => zoomAt(-1, box.clientWidth / 2, box.clientHeight / 2);
  $("map-v-country").onclick = () => views("country");
  $("map-v-all").onclick = () => views("all");
  $("map-v-city").onclick = () => views("city");
  for (const i of [0, 1]) $(`map-kind-${i}`).onclick = () => { M.on[i] = !M.on[i]; M.stale = true; kinds(); drawViews(); if (M.sel && !M.on[M.pts.check[M.sel.at]]) pick(null); else draw(); };
  new ResizeObserver(() => { if (M.view && !M.touched && $("map-box").clientWidth) views(M.mode ?? "all"); draw(); }).observe(box);
  new MutationObserver(draw).observe(document.documentElement, { attributes: true, attributeFilter: ["data-theme"] });
}

function kinds() {
  const k = M.pts ? [M.pts.k - M.pts.checks, M.pts.checks] : [0, 0];
  for (const i of [0, 1]) {
    const b = $(`map-kind-${i}`);
    b.lastElementChild.textContent = `${[VERDICT_WORDS.found, VERDICT_WORDS.check][i]} ${n(k[i])}`;
    b.classList.toggle("off", !M.on[i]);
    b.setAttribute("aria-pressed", String(M.on[i]));
  }
}

/** Read what the map of a run needs. The lines and the rows come first; the streets follow when the country is read. */
async function load(job) {
  const token = ++M.token;
  const same = M.code === job.country;
  Object.assign(M, { key: job.key, code: job.country, pts: null, sel: null, at: null, look: !!job.look, points: !!job.points, told: job.told ?? null, view: null, queue: [], busy: new Set(), dir: [0, 0], on: [true, true], waiters: [], missing: null });
  if (!same) Object.assign(M, { base: null, towns: [], ready: false, tiles: new Map() });
  const own = same && M.base ? M.base : fetch(`map/${job.country}.json`).then((r) => (r.ok ? r.json() : null), () => null).then((d) => d && lines(d));
  const [base, pts] = await Promise.all([own, job.look ? new ArrayBuffer(0) : invoke("map_points", { key: job.key, query: job.query ?? null })]);
  if (token !== M.token) return null;
  M.base = base;
  M.pts = readPoints(pts);
  M.stale = true;
  return token;
}

/** The streets of the country: a walk over its file at the first look. Says whether they are there. */
async function ground(token) {
  try {
    const towns = await invoke("map_ground", { code: M.code });
    if (token !== M.token) return false;
    // a town the cities already name is not written twice: "Novi Sad I" beside "Novi Sad"
    const cities = M.base?.city ?? [];
    M.towns = towns.map((t) => [calm(t[0]), ...place(t[1], t[2]), t[3]])
      .filter((t) => !cities.some((q) => Math.abs(q[1] - t[1]) < 5e-4 && Math.abs(q[2] - t[2]) < 5e-4 && t[0].startsWith(q[0])));
    M.ready = M.stale = true;
    if ($("map-v-city")) drawViews();
    return true;
  } catch {
    return false;
  }
}

export async function openMap(ask, job) {
  invoke = ask;
  $("map-host").append($("map-box"));
  $("map-card").hidden = true;
  $("map-err").hidden = true;
  $("map-note").textContent = "";
  $("map-none").textContent = job.none ? tx("{word} {n}: no point", { word: VERDICT_WORDS.none, n: n(job.none) }) : "";
  $("map-none").hidden = !job.none || !!job.query;
  let token;
  try {
    token = await load(job);
  } catch {
    kinds();
    $("map-err").hidden = false;
    $("map-err-text").textContent = tx("The answer file is no longer at {path}. Geocode the table again to write a new one.", { path: job.output });
    return;
  }
  if (!token) return;
  kinds();
  home();
  draw();
  if (!M.ready) $("map-note").textContent = tx("Reading the streets of the country…");
  const ok = M.ready || (await ground(token));
  if (token !== M.token) return;
  $("map-note").textContent = ok ? (M.pts.k ? "" : (job.query ? tx("No row the filters leave has a point.") : tx("No row of this table has a point."))) : tx("The file of this country is no longer {here}, so streets and houses are not drawn.", { here: HERE });
  draw();
}

/** The map of a country with nothing on it yet, in the screen `host`: for one address or one point. `told` hears where
 *  the map was pressed. `missing` (word, text, get) is for a country with no file here: only its lines are drawn, and a
 *  press shows how to take the file. Says whether the streets (without a file, the lines) could be read. */
export async function openLook(ask, code, host, told, missing = null) {
  invoke = ask;
  host.append($("map-box"));
  $("map-card").hidden = true;
  const token = await load({ key: `look:${code}`, country: code, look: true, told });
  if (!token) return true;
  M.missing = missing; // the country is not here: its roads and cities are drawn, a press offers its file
  if (!M.at?.hits) home(); // an answer that came first has its own view
  draw();
  if (missing) return !!M.base;
  const ok = M.ready || (await ground(token));
  draw();
  return ok || token !== M.token;
}

/** The map of a run as a picture for its report page, in the light colours; null when it cannot be drawn. */
export async function mapPicture(ask, job) {
  try {
    invoke = ask;
    const token = await load(job);
    if (!token || !M.pts.k) return null;
    if (!M.ready && !(await ground(token))) return null;
    const w = 1000, h = 720, v = fit(boundsOf(M.pts, M.base?.box), w, h, 14);
    M.queue = under(v, w, h, tileZoom(v.z)).filter((q) => !M.tiles.has(keyOf(q)));
    if (v.z >= HOUSES - 0.5) M.queue.push(...under(v, w, h, HOUSES).filter((q) => !M.tiles.has(keyOf(q))));
    if (M.queue.length) await new Promise((done) => { M.waiters.push(done); pump(); });
    if (token !== M.token) return null;
    const cv = document.createElement("canvas");
    paint(cv, w, h, 2, v, PAL.light);
    return cv.toDataURL("image/png");
  } catch {
    return null;
  }
}

/** Whether the outlines and roads of the open country are there (for the tests). */
export const hasLines = () => !!M.base?.me.length && !!M.base.big.length;
