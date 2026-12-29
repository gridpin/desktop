// The Analysis step: the answer file as a table to sort and filter, with quick statistics of every column. The window counts; this file only draws.

import { LOCALE, tErr, tn, tx } from "./i18n.js";
import { pager, PER_PAGE } from "./pager.js";

const $ = (id) => document.getElementById(id);
const el = (tag, cls, text) => Object.assign(document.createElement(tag), cls ? { className: cls } : {}, text === undefined ? {} : { textContent: text });
const fmt = (x) => x.toLocaleString(LOCALE);
const pct = (part, whole) => {
  if (!whole) return "—";
  const d = part * 1000 < whole ? 2 : 1;
  return (part / whole).toLocaleString(LOCALE, { style: "percent", minimumFractionDigits: d, maximumFractionDigits: d });
};
const num = (x) => (Math.abs(x) >= 1000 || Number.isInteger(x) ? fmt(Math.round(x * 100) / 100) : (Math.round(x * 10000) / 10000).toLocaleString(LOCALE, { maximumFractionDigits: 4 }));
export const shown = (v) => (v === "" ? tx("(empty)") : v);

const st = { key: null, invoke: null, q: null, view: null, listSearch: "", busy: 0 };

const fresh = () => ({ filters: [], search: "", searches: [], sort: null, page: 1, column: null });

/** Open the step for a run; the filters of the same run stay as the person left them. */
export function openAnalysis(invoke, key) {
  if (st.key !== key) {
    st.key = key;
    st.q = fresh();
    st.listSearch = "";
    $("an-search").value = "";
  }
  st.invoke = invoke;
  // the first look reads the whole answer file: say so instead of an empty screen
  if (!st.view || st.view.key !== key) {
    $("an-sub").textContent = tx("Reading the answer file…");
    $("an-table").replaceChildren();
    $("an-pager").replaceChildren();
    $("an-panel").hidden = true;
  }
  return ask();
}

async function ask() {
  const mine = ++st.busy;
  try {
    const v = await st.invoke("analysis_view", { key: st.key, query: st.q });
    if (mine !== st.busy) return;
    st.view = { ...v, key: st.key };
    st.q.page = v.page;
    $("an-err").hidden = true;
    draw();
  } catch (e) {
    if (mine !== st.busy) return;
    $("an-err").hidden = false;
    $("an-err-text").textContent = tErr(String(e));
  }
}

function setFilter(col, f) {
  st.q.filters = st.q.filters.filter((x) => x.col !== col);
  if (f) st.q.filters.push({ col, ...f });
  st.q.page = 1;
  return ask();
}

const filterOf = (col) => st.q.filters.find((f) => f.col === col);

function kindLine(c) {
  if (!c.filled) return tx("empty");
  if (c.kind === "number") return tx("number");
  return c.kind === "classes" ? tn(c.distinct, "{n} value", "{n} values") : tn(c.distinct, "text · {n} value", "text · {n} values");
}

/** The small picture under a column name: bars of a number column, the shares of the top values of the others. */
function chart(c, col) {
  const box = el("div", "an-chart");
  const rows = st.view.shown;
  if (c.hist) {
    const h = c.hist;
    const top = Math.max(...h.bins);
    const step = (h.max - h.min) / h.bins.length;
    h.bins.forEach((n, i) => {
      const lo = h.min + i * step;
      const hi = i === h.bins.length - 1 ? h.max : lo + step;
      const b = el("button", "an-bin");
      b.type = "button";
      b.style.height = `${n ? Math.max(6, (100 * n) / top) : 2}%`;
      b.dataset.tip = tn(n, "{lo} – {hi}: {n} row", "{lo} – {hi}: {n} rows", { lo: num(lo), hi: num(hi) });
      b.title = b.dataset.tip;
      const f = filterOf(col);
      if (f && f.min != null && f.max != null && lo >= f.min - 1e-9 && hi <= f.max + 1e-9) b.classList.add("in");
      box.append(b);
    });
    // press on a bar and drag across: the bars from the first to the last become the range
    brush(box, ".an-bin", (i, j) => setFilter(col, { min: h.min + i * step, max: j === h.bins.length - 1 ? h.max : h.min + (j + 1) * step }));
    box.append(el("div", "an-range", `${num(h.min)} … ${num(h.max)}`));
    return box;
  }
  const bar = el("div", "an-bar");
  for (const [v, n] of c.top) {
    const s = el("button", `an-seg${v === "" ? " empty" : ""}`);
    s.type = "button";
    s.style.flexGrow = String(n);
    s.title = tn(n, "{value}: {n} row · {share}", "{value}: {n} rows · {share}", { value: shown(v), share: pct(n, rows) });
    if (filterOf(col)?.values?.includes(v)) s.classList.add("in");
    bar.append(s);
  }
  // the same drag across the shares keeps the rows with any of the values passed over
  brush(bar, "button.an-seg", (i, j) => setFilter(col, { values: c.top.slice(i, j + 1).map(([v]) => v) }));
  const rest = rows - c.top.reduce((a, [, n]) => a + n, 0);
  if (rest > 0) {
    const s = el("span", "an-seg rest");
    s.style.flexGrow = String(rest);
    s.title = tn(rest, "other values: {n} row · {share}", "other values: {n} rows · {share}", { share: pct(rest, rows) });
    bar.append(s);
  }
  box.append(bar);
  const [v, n] = c.top[0] ?? ["", 0];
  box.append(el("div", "an-range", rows ? `${shown(v)} ${pct(n, rows)}` : ""));
  return box;
}

/** Press on one item of `box` and drag over the others: the items between are marked as the pointer moves, and on
 * release `done(first, last)` gets their numbers in order. A click without moving is a range of one. */
function brush(box, sel, done) {
  const items = () => [...box.querySelectorAll(sel)];
  let from = null;
  let to = null;
  const mark = () => items().forEach((x, k) => x.classList.toggle("brush", from !== null && k >= Math.min(from, to) && k <= Math.max(from, to)));
  const at = (e) => items().indexOf(e.target.closest(sel));
  box.addEventListener("pointerdown", (e) => {
    const k = at(e);
    if (k < 0) return;
    e.preventDefault();
    from = to = k;
    mark();
    const move = (m) => {
      // the item under the pointer, also when the pointer leaves the bars sideways
      const r = box.getBoundingClientRect();
      const hit = document.elementFromPoint(Math.min(Math.max(m.clientX, r.left + 1), r.right - 1), r.top + r.height / 2);
      const k2 = hit ? items().indexOf(hit.closest(sel)) : -1;
      if (k2 >= 0 && k2 !== to) { to = k2; mark(); }
    };
    const up = () => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", up);
      const [i, j] = [Math.min(from, to), Math.max(from, to)];
      from = to = null;
      done(i, j);
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up);
  });
}

/** What a column GridPin added holds, in words, for the tip over its name. A column of the person's own
 * table has no tip. */
const SAID = {
  gp_lat: tx("Latitude of the answer"), gp_lon: tx("Longitude of the answer"),
  gp_precision: tx("How exact the point is: house, interpolated, street, town"), gp_confidence: tx("How sure GridPin is, 0 to 1"),
  gp_weak: tx("Yes when the answer is a guess to check"), gp_street: tx("Street of the answer"), gp_housenumber: tx("House number of the answer"),
  gp_postcode: tx("Postcode of the answer"), gp_commune: tx("Town of the answer"), gp_region: tx("Region of the answer"),
  gp_match_level: tx("What matched: house, street or town"), gp_match_status: tx("M matched, T tied, U unmatched"),
  gp_verdict: tx("found, check or not found"), gp_distance_m: tx("Metres from your point to the address"), gp_review: tx("What you chose for this row on the Review step"),
  gp_district: tx("District"), gp_admin_region: tx("Region"), gp_admin_region_code: tx("Region code"),
  gp_use: tx("Home or business"), gp_building: tx("Kind of building"), gp_floors: tx("Floors of the building"), gp_height_m: tx("Height of the building, metres"),
  gp_tract: tx("Census tract"), gp_vtd: tx("Voting district"), gp_school_district: tx("School district"), gp_congress_district: tx("Congressional district"),
  gp_muni_place_name: tx("Town the point lies in"), gp_muni_inside_incorporated: tx("Inside an incorporated town"), gp_sa2: tx("Statistical area (SA2), code"), gp_sa2_name: tx("Statistical area (SA2)"),
  gp_da: tx("Census dissemination area"), gp_entities_active: tx("Active businesses at the house"), gp_entities_registered_12m: tx("Businesses registered there in the last year"),
  gp_address_id: tx("Identifier of the address in the source data"),
  gp_verdict_street: tx("Street: same, corrected or not found"), gp_verdict_number: tx("House number: same, other or not found"),
  gp_verdict_postcode: tx("Postcode: same, other or missing"), gp_verdict_city: tx("Town: same, other or missing"),
  gp_action: tx("What to do with the row: accept, confirm or fix"), gp_reason: tx("Why the row needs a look"),
  gp_group: tx("Duplicates: rows with one number name one house"), gp_group_size: tx("Duplicates: how many rows name this house"),
  gp_risk: tx("Chance the point is wrong, 0 to 1"), gp_risk_reason: tx("Why the point may be wrong"), gp_ask: tx("What to ask the customer to make the address sure"),
};
export function said(name) {
  if (SAID[name]) return SAID[name];
  const near = /^gp_near_(.+?)(_m)?$/.exec(name || "");
  if (!near) return "";
  const kind = near[1].replace(/_/g, " ");
  return near[2] ? tx("Distance to the nearest {kind}, metres", { kind }) : tx("Name of the nearest {kind}", { kind });
}

let tip = null;
function showTip(target, text) {
  if (!tip) { tip = el("div", "an-tip"); document.body.append(tip); }
  tip.textContent = text;
  const r = target.getBoundingClientRect();
  tip.style.left = `${Math.max(8, Math.min(r.left, innerWidth - 320))}px`;
  tip.style.top = `${r.bottom + 6}px`;
  tip.hidden = false;
}
const hideTip = () => { if (tip) tip.hidden = true; };

function head() {
  const tr = el("tr");
  tr.append(el("th", "an-line", tx("Row")));
  st.view.columns.forEach((c, col) => {
    const th = el("th");
    const top = el("div", "an-head");
    const name = el("button", "an-name", c.name || tx("Column {i}", { i: col + 1 }));
    name.type = "button";
    name.onclick = () => { hideTip(); openPanel(col); };
    const words = said(c.name);
    if (words) {
      name.onmouseenter = () => showTip(name, words);
      name.onmouseleave = hideTip;
    }
    const sorted = st.q.sort && st.q.sort[0] === col ? (st.q.sort[1] ? "↓" : "↑") : "↕";
    const sort = el("button", `an-sort${st.q.sort && st.q.sort[0] === col ? " on" : ""}`, sorted);
    sort.type = "button";
    sort.title = tx("Sort by this column");
    // up, down, then the order of the file
    sort.onclick = () => {
      const s = st.q.sort;
      st.q.sort = !s || s[0] !== col ? [col, false] : s[1] ? null : [col, true];
      st.q.page = 1;
      ask();
    };
    const funnel = el("button", `an-filter${filterOf(col) ? " on" : ""}`, "▾");
    funnel.type = "button";
    funnel.title = tx("Filter by values");
    funnel.onclick = () => openPanel(col);
    top.append(name, funnel, sort);
    th.append(top, el("div", "an-kind", kindLine(c)), chart(c, col));
    tr.append(th);
  });
  return tr;
}

function body() {
  return st.view.rows.map(([line, cells]) => {
    const tr = el("tr");
    tr.append(el("td", "an-line", fmt(line)));
    st.view.columns.forEach((c, i) => {
      const td = el("td", c.kind === "number" ? "num" : "", cells[i] ?? "");
      td.title = cells[i] ?? "";
      tr.append(td);
    });
    return tr;
  });
}

/** The filters and searches as chips; `after` runs when one is taken away. */
function chipsOf(after) {
  return [...st.q.filters.map((f) => {
    const c = st.view.columns[f.col];
    const what = f.values ? f.values.map(shown).join(", ") : `${f.min === undefined || f.min === null ? "…" : num(f.min)} – ${f.max === undefined || f.max === null ? "…" : num(f.max)}`;
    const chip = el("span", "an-chip");
    chip.append(el("b", "", `${c.name}: `), el("span", "", what.length > 60 ? `${what.slice(0, 60)}…` : what));
    const x = el("button", "", "×");
    x.type = "button";
    x.title = tx("Remove this filter");
    x.onclick = () => { st.q.filters = st.q.filters.filter((o) => o !== f); st.q.page = 1; after(); };
    chip.append(x);
    return chip;
  }), ...st.q.searches.map((w, i) => {
    const chip = el("span", "an-chip");
    chip.append(el("b", "", `${tx("Contains:")} `), el("span", "", w.length > 60 ? `${w.slice(0, 60)}…` : w));
    const x = el("button", "", "×");
    x.type = "button";
    x.title = tx("Remove this filter");
    x.onclick = () => { st.q.searches.splice(i, 1); st.q.page = 1; after(); };
    chip.append(x);
    return chip;
  })];
}

const any = () => !!(st.q.filters.length || st.q.search.trim() || st.q.searches.length);

function chips() {
  $("an-chips").replaceChildren(...chipsOf(ask));
  $("an-clear").hidden = !any();
}

function draw() {
  const v = st.view;
  $("an-sub").textContent = v.shown === v.total ? tx("{rows} rows · {cols} columns. Click a column name for its values and statistics.", { rows: fmt(v.total), cols: fmt(v.columns.length) })
    : tx("{shown} of {total} rows ({share}) · {cols} columns. The statistics count the rows the filters leave.", { shown: fmt(v.shown), total: fmt(v.total), share: pct(v.shown, v.total), cols: fmt(v.columns.length) });
  if (st.q.sort) {
    const [col, down] = st.q.sort;
    const name = v.columns[col]?.name ?? "";
    const how = v.columns[col]?.kind === "number" ? (down ? tx("largest first") : tx("smallest first")) : (down ? "Z → A" : "A → Z");
    $("an-sub").textContent += ` ${tx("Sorted by {name}, {how}; empty cells last.", { name, how })}`;
  }
  chips();
  $("an-table").replaceChildren(el("thead"), el("tbody"));
  // a new page or filter starts at its first row, with the title back
  document.querySelector("#s-analysis .an-wrap").scrollTop = 0;
  $("s-analysis").classList.remove("an-down");
  $("an-table").tHead.append(head());
  $("an-table").tBodies[0].append(...body());
  $("an-none").hidden = v.shown > 0;
  const pages = Math.max(1, Math.ceil(v.shown / PER_PAGE));
  $("an-pager").replaceChildren(pager(v.page, pages, v.shown, (p) => {
    st.q.page = p;
    ask();
  }));
  drawPanel();
}

// ---------------- the panel of one column: its numbers, its values with shares, the filter ----------------

function openPanel(col) {
  st.q.column = col;
  st.listSearch = "";
  return ask();
}

function closePanel() {
  st.q.column = null;
  $("an-panel").hidden = true;
}

function drawPanel() {
  const v = st.view.values;
  const p = $("an-panel");
  if (!v) {
    p.hidden = true;
    return;
  }
  p.hidden = false;
  const c = st.view.columns[v.col];
  const f = filterOf(v.col);
  const filled = v.list.filter(([x]) => x !== "").reduce((a, [, n]) => a + n, 0);
  const x = el("button", "an-x", "×");
  x.type = "button";
  x.title = tx("Close");
  x.onclick = closePanel;
  const top = el("div", "an-ptop");
  top.append(el("h4", "", c.name), x);
  const facts = el("div", "an-facts");
  const fact = (label, value) => facts.append(el("span", "", label), el("b", "", value));
  fact(tx("Rows"), fmt(v.rows));
  fact(tx("Filled"), `${fmt(filled)} (${pct(filled, v.rows)})`);
  fact(tx("Values"), fmt(v.distinct));
  if (v.numbers) {
    fact(tx("Smallest"), num(v.numbers.min));
    fact(tx("Median"), num(v.numbers.median));
    fact(tx("Mean"), num(v.numbers.mean));
    fact(tx("Largest"), num(v.numbers.max));
  }
  const parts = [top, el("p", "an-kind", kindLine({ ...c, filled, distinct: v.distinct })), facts];
  if (c.kind === "number") parts.push(rangeBox(v.col, f));
  const sorts = el("div", "an-row");
  const words = c.kind === "number" ? [[tx("Smallest first"), false], [tx("Largest first"), true]] : [["A → Z", false], ["Z → A", true]];
  for (const [label, down] of words) {
    const on = !!st.q.sort && st.q.sort[0] === v.col && st.q.sort[1] === down;
    const b = el("button", `btn sm${on ? " main" : ""}`, label);
    // a second click on the sort in force turns it off: the order of the file again
    b.onclick = () => { st.q.sort = on ? null : [v.col, down]; st.q.page = 1; ask(); };
    sorts.append(b);
  }
  parts.push(sorts, valueList(v, f));
  p.replaceChildren(...parts);
}

function rangeBox(col, f) {
  const box = el("div", "an-rangebox");
  const from = Object.assign(el("input"), { type: "number", placeholder: tx("from"), value: f?.min ?? "" });
  const to = Object.assign(el("input"), { type: "number", placeholder: tx("to"), value: f?.max ?? "" });
  const go = el("button", "btn sm", tx("Apply"));
  go.onclick = () => {
    const min = from.value === "" ? null : Number(from.value);
    const max = to.value === "" ? null : Number(to.value);
    setFilter(col, min === null && max === null ? null : { min, max });
  };
  box.append(from, el("span", "", "–"), to, go);
  return box;
}

/** Every value with its rows, share and running share (top-1, top-2…), each with a box to filter by, as in a sheet. */
function valueList(v, f) {
  const box = el("div", "an-values");
  const find = Object.assign(el("input", "an-find"), { type: "search", placeholder: tn(v.list.length, "Search {n} value", "Search {n} values"), value: st.listSearch });
  const picked = new Set(f?.values ?? []);
  const table = el("table", "an-vt");
  const fill = () => {
    const w = find.value.trim().toLowerCase();
    st.listSearch = find.value;
    const tr = el("tr");
    for (const [h, words, tip] of [["", "", ""], ["Value", tx("Value"), ""], ["Rows", tx("Rows"), ""], ["Share", tx("Share"), tx("of the rows the other filters leave")], ["Top 1…N", tx("Top 1…N"), tx("the share of this value and all above it together")]]) {
      const th = el("th", h && h !== "Value" ? "num" : "", words);
      if (tip) th.title = tip;
      tr.append(th);
    }
    let run = 0;
    const lines = [];
    v.list.forEach(([value, n], i) => {
      run += n;
      if (w && !shown(value).toLowerCase().includes(w)) return;
      const r = el("tr");
      const tick = Object.assign(el("input"), { type: "checkbox", checked: picked.has(value) });
      tick.onchange = () => (tick.checked ? picked.add(value) : picked.delete(value));
      const td = el("td");
      td.append(tick);
      const name = el("td", value === "" ? "an-empty" : "", shown(value));
      name.title = shown(value);
      name.onclick = () => { tick.checked = !tick.checked; tick.onchange(); };
      r.append(td, name, el("td", "num", fmt(n)), el("td", "num", pct(n, v.rows)), Object.assign(el("td", "num", pct(run, v.rows)), { title: tn(i + 1, "the top {n} value together", "the top {n} values together") }));
      lines.push(r);
    });
    table.replaceChildren(tr, ...lines);
  };
  find.oninput = fill;
  fill();
  const more = v.distinct + (v.list.some(([x]) => x === "") ? 1 : 0) > v.list.length ? el("p", "note", tx("The {shown} most frequent of {total} values.", { shown: fmt(v.list.length), total: fmt(v.distinct) })) : "";
  const apply = el("button", "btn sm main", tx("Show only the ticked"));
  apply.onclick = () => setFilter(v.col, picked.size ? { values: [...picked] } : null);
  const clear = el("button", "btn sm", tx("Clear this filter"));
  clear.disabled = !f;
  clear.onclick = () => setFilter(v.col, null);
  const row = el("div", "an-row");
  row.append(apply, clear);
  box.append(find, row, el("div", "an-vwrap", undefined), more);
  box.querySelector(".an-vwrap").append(table);
  return box;
}

function clearAll() {
  st.q.filters = [];
  st.q.searches = [];
  st.q.search = "";
  $("an-search").value = "";
  st.q.page = 1;
}

/** What the filters of a run leave, for the map of the same run: the question for the program, the chips to show over the map and how many rows it is; null without filters. */
export function filtersOf(key, after) {
  if (st.key !== key || !st.q || !any() || !st.view) return null;
  // a search being typed holds too; over the map it stands as a kept one, so that it can be taken away there
  const typed = st.q.search.trim();
  if (typed) { if (!st.q.searches.includes(typed)) st.q.searches.push(typed); st.q.search = ""; $("an-search").value = ""; }
  const clear = Object.assign(el("button", "btn sm", tx("Clear filters")), { type: "button", onclick: () => { clearAll(); after(); } });
  return { query: { filters: st.q.filters, searches: st.q.searches }, chips: [...chipsOf(after), clear] };
}

export function wireAnalysis() {
  // once the rows move, the title and the words above the table give their place to it; the search stays
  const wrap = document.querySelector("#s-analysis .an-wrap");
  wrap.addEventListener("scroll", () => $("s-analysis").classList.toggle("an-down", wrap.scrollTop > 0), { passive: true });
  let t = 0;
  $("an-search").oninput = () => {
    clearTimeout(t);
    t = setTimeout(() => { st.q.search = $("an-search").value; st.q.page = 1; ask(); }, 250);
  };
  // Enter keeps the search as a filter of its own and clears the box for the next one; the filters all hold at once
  $("an-search").onkeydown = (e) => {
    if (e.key !== "Enter") return;
    const w = $("an-search").value.trim();
    clearTimeout(t);
    if (w && !st.q.searches.includes(w)) st.q.searches.push(w);
    st.q.search = "";
    $("an-search").value = "";
    st.q.page = 1;
    ask();
  };
  $("an-clear").onclick = () => {
    clearAll();
    ask();
  };
}
