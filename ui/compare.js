// What changed since an earlier result of the same table. The window matches the rows and gridpin-pro judges the pairs; this file only asks and draws.

import { LANG, LOCALE, tErr, tx } from "./i18n.js";
import { pager, PER_PAGE } from "./pager.js";

const $ = (id) => document.getElementById(id);
const el = (tag, cls, text) => Object.assign(document.createElement(tag), cls ? { className: cls } : {}, text === undefined ? {} : { textContent: text });
const fmt = (x) => x.toLocaleString(LOCALE);

/** The kinds of change: their names on the buttons and what each means. */
export const KINDS_OF_CHANGE = {
  moved: [tx("Point moved"), tx("the point of the row is more than 150 m from where it was")],
  gained: [tx("Now found"), tx("the row had no point before and has one now")],
  lost: [tx("No longer found"), tx("the row had a point before and has none now")],
  field: [tx("Other details"), tx("the point is within 150 m; the street, the number, the postcode, the town or how exact it is differs")],
  new: [tx("New rows"), tx("the row is not in the earlier file")],
  gone: [tx("Rows gone"), tx("the row of the earlier file is not here any more")],
};

const FIELD_WORDS = { gp_precision: tx("how exact it is"), gp_match_level: tx("what matched"), gp_housenumber: tx("house number"), gp_street: tx("street"), gp_postcode: tx("postcode"), gp_commune: tx("town") };

/** What a change is, in the cell of its row. */
export function changeWords(c) {
  const m = c.metres;
  const far = m === null || m === undefined ? "" : m >= 1000 ? `${fmt(Math.round(m / 100) / 10)} km` : `${fmt(Math.round(m))} m`;
  if (c.kind === "moved") return tx("Moved {far}", { far });
  if (c.kind === "new") return tx("New row");
  if (c.kind === "gone") return tx("Row gone");
  if (c.kind !== "field") return KINDS_OF_CHANGE[c.kind][0];
  // "how exact" and "what matched" change together: one of them is said
  const names = [...new Set(c.fields.filter((f) => f !== "gp_match_level" || !c.fields.includes("gp_precision")).map((f) => FIELD_WORDS[f] ?? f))];
  const said = names.join(", ");
  return said.charAt(0).toUpperCase() + said.slice(1);
}

const st = { key: null, invoke: null, pick: null, reveal: null, earlier: [], path: null, by: null, made: null, kind: "all", token: 0 };

function err(text) {
  $("cmp-err").hidden = !text;
  $("cmp-err-text").textContent = text || "";
}

/** Open the screen for a run. `pick` asks the person for a file, `reveal` shows one in its folder. */
export async function openCompare(invoke, key, { pick, reveal }) {
  if (st.key !== key) Object.assign(st, { key, earlier: [], path: null, by: null, made: null, kind: "all" });
  Object.assign(st, { invoke, pick, reveal });
  err("");
  $("cmp-saved").textContent = "";
  draw();
  const token = ++st.token;
  let v;
  try {
    v = await invoke("compare_open", { key });
  } catch (e) {
    err(tErr(String(e)));
    return;
  }
  if (token !== st.token) return;
  const own = st.earlier.filter((e) => e.picked && !v.earlier.some((x) => x.path === e.path));
  st.earlier = [...own, ...v.earlier];
  if (!v.made) st.made = null;
  if (st.made && st.path) { draw(); list(1); return; }
  st.path = st.earlier[0]?.path ?? null;
  draw();
  if (st.path) compare();
}

async function compare() {
  const token = ++st.token;
  st.made = null;
  st.kind = "all";
  err("");
  $("cmp-saved").textContent = "";
  draw(tx("Comparing…"));
  try {
    const made = await st.invoke("compare_make", { key: st.key, path: st.path, by: st.by });
    if (token !== st.token) return;
    st.made = made;
    draw();
    await list(1);
  } catch (e) {
    if (token !== st.token) return;
    draw();
    err(tErr(String(e)));
  }
}

const date = (s) => new Date(s * 1000).toLocaleString(LANG === "en" ? "en-GB" : LOCALE, { day: "numeric", month: "short", year: "numeric", hour: "2-digit", minute: "2-digit" });

function draw(busy = "") {
  const sel = el("select");
  sel.id = "cmp-file";
  for (const e of st.earlier) sel.append(Object.assign(el("option", "", `${e.when ? `${date(e.when)} · ` : ""}${e.name}`), { value: e.path, selected: e.path === st.path }));
  sel.onchange = () => { st.path = sel.value; st.by = null; compare(); };
  const other = Object.assign(el("button", "btn sm", st.earlier.length ? tx("Another file…") : tx("Choose the earlier result…")), { type: "button" });
  other.onclick = async () => {
    const path = await st.pick();
    if (!path) return;
    if (!st.earlier.some((e) => e.path === path)) st.earlier.unshift({ path, name: path.split(/[\\/]/).pop(), when: 0, picked: true });
    st.path = path;
    st.by = null;
    compare();
  };
  const file = el("label", "", `${tx("Earlier result")} `);
  file.append(sel);
  const line = [...(st.earlier.length ? [file] : []), other];
  if (st.made?.keys.length) {
    const by = el("select");
    by.id = "cmp-by";
    for (const [v, w] of [["", tx("their address")], ...st.made.keys.map((k) => [k, tx("the column {name}", { name: k })])]) by.append(Object.assign(el("option", "", w), { value: v, selected: (st.by ?? "") === v }));
    by.onchange = () => { st.by = by.value || null; compare(); };
    const pair = el("label", "", `${tx("Rows matched by")} `);
    pair.append(by);
    line.push(pair);
  }
  $("cmp-pick").replaceChildren(...line);
  const s = st.made?.summary;
  $("cmp-sub").textContent = busy || (s
    ? tx("{same} of {both} rows in both files answer the same.", { same: fmt(s.same), both: fmt(s.both) })
    : st.earlier.length ? "" : tx("No earlier result of this table lies beside it. Choose the answer file of last month: the same table geocoded before."));
  $("cmp-kinds").hidden = $("cmp-foot").hidden = !s;
  $("cmp-rows").replaceChildren();
  $("cmp-pager").replaceChildren();
  if (!s) return;
  const total = s.moved + s.field + s.gained + s.lost + s.new + s.gone;
  const chip = (kind, label, k) => {
    const b = Object.assign(el("button", `tab${st.kind === kind ? " on" : ""}`, `${label} ${fmt(k)}`), { type: "button" });
    b.onclick = () => { st.kind = kind; draw(); list(1); };
    return b;
  };
  const kinds = Object.entries(KINDS_OF_CHANGE).filter(([k]) => s[k] > 0);
  $("cmp-kinds").replaceChildren(...(total ? [chip("all", tx("All changes"), total), ...kinds.map(([k, [w]]) => chip(k, w, s[k]))] : [el("p", "note", tx("Nothing changed."))]));
  if (st.kind !== "all") {
    const w = KINDS_OF_CHANGE[st.kind][1];
    $("cmp-kinds").append(el("p", "note", `${w.charAt(0).toUpperCase()}${w.slice(1)}.`));
  }
  $("cmp-save").disabled = !total;
}

async function list(page) {
  const token = st.token;
  const kind = st.kind;
  let r;
  try {
    r = await st.invoke("compare_rows", { key: st.key, kind, page });
  } catch (e) {
    err(tErr(String(e)));
    return;
  }
  if (token !== st.token || kind !== st.kind || !r.total) return;
  const head = el("tr");
  for (const h of [tx("Row"), tx("Your address"), tx("What changed"), tx("Before"), tx("Now")]) head.append(el("th", "", h));
  $("cmp-rows").replaceChildren(head, ...r.rows.map((c) => {
    const tr = el("tr");
    const none = (x, gone) => (gone ? "—" : x || tx("not found"));
    for (const [x, cls] of [[fmt(c.line), "m"], [c.address, ""], [changeWords(c), "cmp-what"], [none(c.before, c.kind === "new"), ""], [none(c.after, c.kind === "gone"), ""]]) tr.append(el("td", cls, x));
    return tr;
  }));
  $("cmp-pager").replaceChildren(pager(page, Math.max(1, Math.ceil(r.total / PER_PAGE)), r.total, list));
}

export function wireCompare() {
  $("cmp-save").onclick = async () => {
    err("");
    try {
      const path = await st.invoke("compare_save", { key: st.key });
      const show = Object.assign(el("a", "link", tx("Show in folder")));
      show.onclick = () => st.reveal(path).catch((e) => err(tErr(String(e))));
      $("cmp-saved").replaceChildren(`${tx("Saved as {name}.", { name: path.split(/[\\/]/).pop() })} `, show);
    } catch (e) {
      err(tErr(String(e)));
    }
  };
}
