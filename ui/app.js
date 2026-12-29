// The window of GridPin Desktop: a panel on the left with the tables, the steps
// of the open table, countries, updates and the subscription; the work of the current step on the right. Files, the
// engine and the network live in the program (src-tauri); this file only asks it and shows the answers. The verdict words are
// in table.js. The page gridpin.dev/geocode-spreadsheet is this window in a browser: page.js says where they differ.

import { VERDICT_WORDS, checkReason, timeLeft, verdict } from "./table.js";
import { AREAS, areasOf, fitPicks, hasBuildings, hasLayers, layerWords, readLayers } from "./layers.js";
import { STEP_TOPIC, TOPICS } from "./help.js";
import { openCompare, wireCompare } from "./compare.js";
import { pager, PER_PAGE } from "./pager.js";
import { examplesOf, keepLine, onTab, openLookUp, wireLook } from "./look.js";
import { filtersOf, openAnalysis as drawAnalysis, wireAnalysis } from "./analysis.js";
import { HERE, KEY, OnHere, PAGE, TOUCH } from "./page.js";
import { mapPicture, openMap as drawMap, wireMap } from "./map.js";
import { LANG, LANGS, LOCALE, countryName, tErr, tn, translatePage, tx } from "./i18n.js";

translatePage();

const T = window.__TAURI__;
const invoke = T.core.invoke;
const $ = (id) => document.getElementById(id);
const n = (x) => Number(x).toLocaleString(LOCALE);
const [MB, GB] = LANG === "fr" ? ["Mo", "Go"] : ["MB", "GB"];
const mb = (b) => (b >= 1e9 ? `${(b / 1e9).toLocaleString(LOCALE, { minimumFractionDigits: 2, maximumFractionDigits: 2 })} ${GB}` : `${Math.round(b / 1e6)} ${MB}`);
const rows = (k) => tn(k, "{n} row", "{n} rows");

// cur: what the panel has open — "new" (a table being set up), the key of a run, or null. stage: the step on screen.
// wantReview: the Extras choice of a subscriber, ticked by default.
const state = { ov: null, opened: null, code: null, columns: [], points: false, trialToken: 0, job: null, downloading: null, sub: null, paidLoading: null,
  cur: null, stage: null, folded: null, running: null, lastStep: "s-country", changing: null, backTo: null, removingJob: false, applied: {}, wantReview: true, extras: null, extrasTrial: null, extrasToken: 0, kinds: null, kindsCode: null, kindSearch: "", openCountries: new Map(), extrasBack: "s-columns", ranWithReview: {} };

const NAME = PAGE ? "GridPin" : "GridPin Desktop";
/** The steps of the program that the page only names: a press says what the program does there. */
const DESKTOP_STEPS = ["review", "analysis"];

const STAGE = { "s-country": "country", "s-columns": "columns", "s-extras": "extras", "s-run": "run", "s-review": "review", "s-result": "result", "s-map": "map", "s-analysis": "analysis", "s-compare": "result" };

function show(id) {
  for (const s of document.querySelectorAll(".screen")) s.hidden = s.id !== id;
  // the agreement shown on the way to the review belongs to the review step of the table
  state.stage = STAGE[id] ?? (id === "s-eula" && focusJob() ? "review" : null);
  state.screen = id;
  if (state.cur === "new" && ["s-country", "s-columns", "s-extras"].includes(id)) state.lastStep = id;
  remember(id);
  drawStrip();
  const list = steps();
  for (const k of document.querySelectorAll("[data-kick]")) {
    const i = list.findIndex(([key]) => key === k.dataset.kick);
    k.textContent = i >= 0 ? tx("Step {i} of {n}", { i: i + 1, n: list.length }) : "";
  }
  drawSide();
}

// ---------------- back and forward between the screens ----------------

const hist = { list: [], at: -1, moving: false };

/** Each screen the person comes to is a place to go back to; a new one drops what was ahead. */
function remember(id) {
  if (hist.moving) return;
  const e = { screen: id, cur: state.cur, key: state.job?.key ?? null, topic: id === "s-help" ? state.helpTopic : null };
  const top = hist.list[hist.at];
  if (top && top.screen === e.screen && top.cur === e.cur && top.key === e.key && top.topic === e.topic) return;
  hist.list = hist.list.slice(0, hist.at + 1);
  hist.list.push(e);
  if (hist.list.length > 50) hist.list.shift();
  hist.at = hist.list.length - 1;
  drawArrows();
}

function drawArrows() {
  if (!$("nav-back")) return;
  $("nav-back").disabled = hist.at <= 0;
  $("nav-fwd").disabled = hist.at >= hist.list.length - 1;
}

/** Open a remembered screen again; false when it cannot be opened any more (its table was removed, the run ended). */
function reopen(e) {
  const job = e.key && state.ov?.jobs.find((j) => j.key === e.key);
  const setup = { "s-country": () => { drawCountry(); show("s-country"); }, "s-columns": () => { drawColumns(); show("s-columns"); trial(); },
    "s-extras": () => openExtras(state.extrasBack) };
  if (setup[e.screen]) {
    if (e.cur !== "new" || !state.opened || state.running) return false;
    state.cur = "new";
    setup[e.screen]();
    return true;
  }
  switch (e.screen) {
    case "s-start": if (state.running) return false; state.cur = null; show("s-start"); return true;
    case "s-paste": if (state.running) return false; state.cur = null; openPaste(); return true;
    case "s-look": openLook(); return true;
    case "s-countries": openCountries(false); return true;
    case "s-key": openAccount(false); return true;
    case "s-help": openHelp(e.topic); return true;
    case "s-desktop": openDesktop(); return true;
    case "s-run": if (!state.running) return false; state.cur = "new"; show("s-run"); return true;
    case "s-result": if (!job?.output) return false; openResult(job); return true;
    case "s-stopped": if (!job || job.output) return false; openStopped(job); return true;
    case "s-map": if (!job?.output) return false; openMap(job); return true;
    case "s-analysis": if (!job?.output) return false; openAnalysis(job); return true;
    case "s-compare": if (!job?.output) return false; openChanges(job); return true;
    case "s-review": if (!job?.output) return false; state.cur = job.key; state.job = job; openReview(); return true;
    default: return false;
  }
}

function step(by) {
  let at = hist.at + by;
  while (at >= 0 && at < hist.list.length) {
    hist.moving = true;
    let ok = false;
    try { ok = reopen(hist.list[at]); } finally { hist.moving = false; }
    if (ok) { hist.at = at; break; }
    hist.list.splice(at, 1);
    if (by < 0) at -= 1;
  }
  hist.at = Math.max(0, Math.min(hist.at, hist.list.length - 1));
  drawArrows();
}

function fail(prefix, title, text, buttons = []) {
  $(`${prefix}-err`).hidden = !title;
  if (!title) return;
  $(`${prefix}-err-title`).textContent = tErr(title);
  $(`${prefix}-err-text`).textContent = tErr(text);
  const box = $(`${prefix}-err-buttons`);
  if (box) {
    box.replaceChildren(...buttons.map(([label, fn, main]) => {
      const b = document.createElement("button");
      b.className = `btn sm${main ? " main" : ""}`;
      b.textContent = label;
      b.onclick = fn;
      return b;
    }));
  }
}

/** The line above the work: changing a geocoded table, or a run that was cancelled. */
function drawStrip() {
  const strip = $("strip");
  const setup = ["s-country", "s-columns", "s-extras"].includes(state.screen) && state.cur === "new";
  if (state.cancelled && setup) {
    strip.className = "banner calm";
    $("strip-text").textContent = tx("Cancelled. Nothing was saved.");
    $("strip-buttons").replaceChildren(button(tx("Close"), () => { state.cancelled = false; drawStrip(); }));
  } else if (state.changing && setup) {
    const j = state.changing;
    strip.className = "banner";
    const [before, after] = tx("You are changing the settings of {table}, geocoded {when}. Geocode again writes a new answer file; the earlier one stays.", { when: whenOf(j.when) }).split("{table}");
    $("strip-text").replaceChildren(before, Object.assign(document.createElement("b"), { textContent: j.name }), after);
    $("strip-buttons").replaceChildren(button(tx("Leave as it was"), () => { state.changing = null; openResult(j); }));
  } else {
    strip.hidden = true;
    return;
  }
  strip.hidden = false;
}

/** "today at 18:40", "on 12 December" — the time a run ended, in the person's words. */
function whenOf(secs) {
  const d = new Date(secs * 1000);
  const time = d.toLocaleTimeString(LOCALE, { hour: "2-digit", minute: "2-digit" });
  return d.toDateString() === new Date().toDateString() ? tx("today at {time}", { time }) : tx("on {day}", { day: d.toLocaleDateString(LANG === "en" ? "en-GB" : LOCALE, { day: "numeric", month: "long" }) });
}

/** One table is geocoded at a time: while it runs, what would start another is shut, with the reason. */
function drawLocks() {
  const r = state.running;
  $("nav-new").disabled = $("q-new").disabled = !!r;
  $("busy").hidden = !r;
  if (r) $("busy").textContent = tx("One table at a time: {name} is being geocoded.", { name: r.name });
  for (const id of ["another", "again"]) if ($(id)) $(id).disabled = !!r;
  const go = $("extras-foot")?.querySelector("button");
  if (go) go.disabled = !!r;
  // a new language draws the screens again: not while a table or a file is under way
  $("nav-lang").disabled = !!(r || state.downloading || state.paidLoading || state.placesLoading || state.layersLoading || state.proBusy);
}

const country = (code) => state.ov.countries.find((c) => c.code === code);
const isHere = (c) => c && (c.here || c.own);

// ---------------- start (A1, A6) ----------------

async function refresh() {
  state.ov = await invoke("overview");
  for (const c of state.ov.countries) c.name = countryName(c.code, c.name);
  const here = state.ov.countries.filter(isHere);
  state.sub = await invoke("subscription");
  const thisMonth = monthNow();
  // Once the key was checked this month and the server offers no newer edition of a country than the one here, the
  // guess is answered: no new edition yet, and the line stays away until next month.
  const checkedMonth = state.sub.checked ? new Date(state.sub.checked * 86400000).toISOString().slice(0, 7).replace("-", ".") : "";
  const paying = !!(state.sub.key && state.sub.plan);
  const offered = (c) => paying && (state.sub.files || []).some((f) => f.code === c.code && !f.here && editionOf(f.name) > editionOf(c.paid || ""));
  const answered = (c) => paying && checkedMonth === thisMonth && !offered(c);
  // the subscription already offers a newer file of a country here: say so, the row in Countries has Update
  const ready = here.filter(offered);
  // A subscriber's file is an edition of a month: in a later month a new edition is probably out (by the clock of this computer, without asking anyone).
  const stale = state.sub.key ? here.filter((c) => c.paid && editionOf(c.paid) < thisMonth && !answered(c) && !offered(c)) : [];
  // Any other file is judged by the date of its data; a subscriber whose check this month offers nothing newer is not
  // told to look again (13.12.2026: the line stayed on with the newest files here).
  // A file downloaded this month is the newest free one of this program: the line would send the person for the same file.
  const old = here
    .filter((c) => !(c.paid && state.sub.key) && !answered(c) && !offered(c) && localStorage.getItem(`taken-${c.code}`) !== monthNow())
    .map((c) => [c, state.ov.dates[c.code]])
    .filter(([, d]) => d && state.ov.today - daysOf(d) > 31);
  // the same question was answered this month: nothing newer is out, and the line does not ask it again
  if (localStorage.getItem("free-checked") === `${state.ov.release} ${thisMonth}`) old.length = 0;
  $("old-banner").hidden = !ready.length && !old.length && !stale.length;
  if (ready.length) {
    $("old-text").textContent = ready.length === 1 ? tx("A newer edition of {name} is ready for your subscription.", { name: ready[0].name })
      : tx("Newer editions of {n} of your countries are ready for your subscription.", { n: ready.length });
    $("old-check").textContent = tx("See it");
    $("old-check").onclick = () => openCountries(false);
  } else if (stale.length) {
    $("old-text").textContent = tx("A new monthly edition is probably out: yours is {month}.", { month: monthOf(`${editionOf(stale[0].paid).replace(".", "-")}-01`) });
    $("old-check").textContent = tx("Look for it");
    $("old-check").onclick = () => openCountries(true);
  } else if (old.length) {
    $("old-text").textContent = tx("Your country files are more than a month old (data of {month}). Newer ones may be out.", { month: monthOf(old[0][1]) });
    $("old-check").textContent = tx("Check for updates");
    $("old-check").onclick = checkUpdates;
  }
  drawSide();
}

const monthNow = () => new Date().toISOString().slice(0, 7).replace("-", ".");

/** "fr-2026.11.gpin" → "2026.11"; "us-2026.12.2.gpin" → "2026.12". */
function editionOf(name) {
  const m = /-(\d{4}\.\d{2})/.exec(name || "");
  return m ? m[1] : "";
}

function daysOf(iso) {
  return Math.floor(Date.UTC(+iso.slice(0, 4), +iso.slice(5, 7) - 1, +iso.slice(8, 10)) / 86400000);
}

function monthOf(iso) {
  return new Date(`${iso}T00:00:00Z`).toLocaleDateString(LANG === "en" ? "en-GB" : LOCALE, { month: "long", year: "numeric", timeZone: "UTC" });
}

const subscribed = () => !!(state.sub && state.sub.key && state.sub.tools);

/** The steps of the table the panel has open. Extras is a step of everyone: without a subscription it shows what the
 *  table goes without. Review is a step only when it was ticked. */
function steps() {
  const job = focusJob();
  const W = { table: tx("Table"), country: tx("Country"), columns: tx("Columns"), extras: tx("Extras"), run: tx("Geocode"), find: tx("Find addresses"),
    review: tx("Review"), result: tx("Result"), map: tx("Map"), analysis: tx("Analysis") };
  if (PAGE) return [["table", W.table], ["country", W.country], ["columns", W.columns], ["run", pointsNow() ? W.find : W.run], ["result", W.result], ["map", W.map],
    ...(pointsNow() ? [] : [["review", W.review]]), ["analysis", W.analysis]];
  if (pointsNow()) return [["table", W.table], ["country", W.country], ["columns", W.columns], ["run", W.find], ["result", W.result], ["map", W.map], ["analysis", W.analysis]];
  const review = subscribed() && (job ? job.check > 0 : state.wantReview);
  return [["table", W.table], ["country", W.country], ["columns", W.columns], ["extras", W.extras], ["run", W.run],
    ...(review ? [["review", W.review]] : []), ["result", W.result], ["map", W.map], ["analysis", W.analysis]];
}

/** The table in the panel holds coordinates: it gets addresses, and no step that needs an address a person wrote. */
const pointsNow = () => !!(focusJob() ? state.job.points : state.points);

const focusJob = () => (state.cur && state.cur !== "new" ? state.job : null);

function stepValue(key) {
  if (PAGE && DESKTOP_STEPS.includes(key)) return "";
  const job = focusJob();
  const o = state.opened;
  switch (key) {
    case "table": return job ? rows(job.rows) : o ? rows(o.table.rows) : "";
    case "country": return country(job ? job.country : state.code)?.name ?? "";
    case "columns": {
      const header = o && (!job || o.table.path === job.input) ? o.table.header : null;
      const cols = job ? job.columns : state.columns;
      return header ? cols.map((i) => header[i] || tx("Column {i}", { i: i + 1 })).join(", ") : tn(cols.length, "{n} column", "{n} columns");
    }
    case "extras": {
      const review = job ? state.ranWithReview[job.key] : state.wantReview;
      if (!subscribed() || review === undefined) return "";
      const cols = extraGroups(job ? job.extras : picks()).length;
      if (review && !cols) return tx("Review by hand");
      const parts = [review ? tx("review") : "", cols ? tn(cols, "{n} column more", "{n} columns more") : ""].filter(Boolean);
      return parts.length ? parts.join(", ") : tx("none");
    }
    case "run": return job ? tx("{found} found · {check} to check", { found: n(job.found), check: n(job.check) }) : "";
    case "review": {
      const a = job && state.applied[job.key];
      return a ? tx("{chosen} picked · {gone} not here · {kept} kept", { chosen: n(a.chosen), gone: n(a.not_found), kept: n(a.unreviewed) }) : job && rv.key === job.key ? rows(rv.rows.length) : "";
    }
    default: return "";
  }
}

/** Where a press on a step goes: only back to a step already passed, and never into a run already made. */
function stepTarget(key, kind) {
  // the table being geocoded: its settings are fixed until the run ends; its run is open to look at
  if (state.running && state.cur === "new") return key === "run" ? () => show("s-run") : null;
  if (PAGE && DESKTOP_STEPS.includes(key)) return openDesktop;
  if (kind !== "done") return null;
  const job = focusJob();
  if (job) {
    // a finished table without a subscription: the page of what a subscription adds, the table stays as it is
    if (key === "extras" && !subscribed()) return () => openExtras(state.screen);
    if (key === "result" || key === "run") return () => openResult(job);
    if (key === "review") return () => openReview();
    if (key === "map") return () => openMap(job);
    if (key === "analysis") return () => openAnalysis(job);
    if (key === "table") return startNew;
    // a passed step of a finished table opens the table again with the same choices at that step; the first answer stays
    if (key === "country" || key === "columns" || key === "extras") return () => again(job, key);
    return null;
  }
  return { country: () => { drawCountry(); show("s-country"); }, columns: () => { drawColumns(); show("s-columns"); trial(); },
    extras: () => openExtras("s-columns") }[key] ?? null;
}

function drawSteps() {
  const list = steps();
  const at = state.running && state.cur === "new" ? list.findIndex(([k]) => k === "run") : list.findIndex(([k]) => k === state.stage);
  const box = Object.assign(document.createElement("div"), { className: "steps" });
  for (const [i, [key, name]] of list.entries()) {
    // a finished run has every step behind it; a table being set up has the steps after the current one ahead
    const kind = PAGE && DESKTOP_STEPS.includes(key) ? "next" : i === at ? "cur" : focusJob() || (at >= 0 && i < at) ? "done" : "next";
    const b = Object.assign(document.createElement("button"), { className: `st ${kind}` });
    // every walked step keeps its number in a circle whatever its state; only its colour says done, current or ahead
    b.append(Object.assign(document.createElement("span"), { className: "m num", textContent: String(i + 1) }));
    const words = Object.assign(document.createElement("span"), { textContent: name });
    if (key === "extras") words.append(" ", Object.assign(document.createElement("span"), { className: "tag", textContent: tx("Pro") }));
    if (PAGE && DESKTOP_STEPS.includes(key)) words.append(" ", Object.assign(document.createElement("span"), { className: "tag", textContent: "Desktop" }));
    b.append(words);
    const v = kind === "next" ? "" : stepValue(key);
    if (v) b.append(Object.assign(document.createElement("span"), { className: "v", textContent: v }));
    const go = stepTarget(key, kind);
    if (go) { b.classList.add("go"); b.onclick = go; } else b.disabled = kind !== "cur";
    box.append(b);
  }
  return box;
}

function sideItem(title, small, on, fn, open) {
  const b = Object.assign(document.createElement("button"), { className: `item${on ? " on" : ""}${open === undefined ? "" : " table"}` });
  if (open !== undefined) {
    b.append(Object.assign(document.createElement("span"), { className: "tw", textContent: open ? "▾" : "▸" }));
    b.setAttribute("aria-expanded", String(open));
  }
  const sm = document.createElement("small");
  // the only markup a line carries is the live mark of a run, made here, never from a file name
  if (small.startsWith('<span class="live">')) sm.innerHTML = small; else sm.textContent = small;
  b.append(Object.assign(document.createElement("b"), { textContent: title }), sm);
  b.onclick = fn;
  return b;
}

/** A table in the panel: the open one folds and unfolds its steps; another one is opened, and only it is unfolded. */
function tableItem(key, title, small, on, go) {
  const mine = state.cur === key;
  const open = mine && !!state.stage && state.folded !== key;
  const item = sideItem(title, small, on, () => {
    if (mine && state.stage) {
      state.folded = open ? key : null;
      drawSide();
    } else {
      state.folded = null;
      go();
    }
  }, open);
  return [item, open];
}

/** The panel on the left: the tables with the steps of the open one, countries, updates, the subscription.
 *  One line per table file: the latest run of it; the table being set up stands for its file. */
function drawSide() {
  if (!state.ov) return;
  const box = $("side-tables");
  const items = [];
  const atTable = !!state.stage || (state.running && state.cur === "new");
  const fileOf = (input, sheet) => `${input}\u0000${sheet ?? ""}`;
  const shown = new Set();
  if (state.cur === "new" && state.opened) {
    const t = state.opened.table;
    shown.add(fileOf(t.path, t.sheet));
    const r = state.running;
    const small = r ? `<span class="live">${tx("Geocoding · {pct} %", { pct: r.pct })}</span> · ${country(state.code)?.name ?? ""}`
      : state.changing ? tx("Changing · geocoded {when}", { when: whenOf(state.changing.when) }) : tx("New · {rows}", { rows: rows(t.rows) });
    const [item, open] = tableItem("new", t.name, small, atTable || state.screen === "s-run", () => (r ? show("s-run") : reopenNew()));
    items.push(item);
    if (open) items.push(drawSteps());
  } else if (state.running) {
    // the run goes on while another table or screen is looked at: it stays first in the list
    const r = state.running;
    shown.add(fileOf(r.input, r.sheet));
    items.push(sideItem(r.name, `<span class="live">${tx("Geocoding · {pct} %", { pct: r.pct })}</span>`, false, () => { state.cur = "new"; show("s-run"); }, false));
  }
  for (const j of state.ov.jobs) {
    if (shown.has(fileOf(j.input, j.sheet))) continue;
    shown.add(fileOf(j.input, j.sheet));
    const mine = state.cur === j.key;
    const where = country(j.country)?.name ?? j.country;
    const small = j.output ? `${where} · ${rows(j.rows)}${j.check ? ` · ${tx("{n} to check", { n: n(j.check) })}` : ""}` : `${where} · ${tx("stopped at row {done} of {rows}", { done: n(j.done), rows: n(j.rows) })}`;
    const [item, open] = tableItem(j.key, j.name, small, mine && (atTable || state.screen === "s-stopped"), () => (j.output ? openResult(j) : openStopped(j)));
    items.push(item);
    if (open) items.push(drawSteps());
  }
  if (!items.length) items.push(Object.assign(document.createElement("p"), { className: "note", style: "padding:4px 8px", textContent: tx("Your tables appear here.") }));
  const top = box.scrollTop;
  box.replaceChildren(...items);
  box.scrollTop = top;
  // a new step on screen is brought into view in the panel; a redraw on the same step leaves the scroll as the person left it
  const mark = `${state.cur}:${state.stage}`;
  if (mark !== state.scrolledTo) {
    state.scrolledTo = mark;
    box.querySelector(".st.cur")?.scrollIntoView({ block: "nearest" });
  }
  drawLocks();
  const here = state.ov.countries.filter(isHere);
  for (const id of ["nav-look", "q-look"]) $(id).classList.toggle("on", state.screen === "s-look");
  $("countries-small").textContent = here.length ? `${here.length} ${HERE} · ${mb(state.ov.used_bytes)}` : tx("None yet");
  $("nav-countries").classList.toggle("on", state.screen === "s-countries");
  $("nav-desktop").classList.toggle("on", state.screen === "s-desktop");
  const s = state.sub;
  const acct = $("nav-account");
  const paid = !!(s && s.key && s.plan);
  acct.classList.toggle("on", state.screen === "s-key");
  acct.classList.toggle("paid", paid);
  $("acct-av").textContent = paid ? (PLAN[s.plan] ?? s.plan).slice(0, 3) : "↗";
  $("acct-title").textContent = paid ? `${tx("{plan} subscription", { plan: PLAN[s.plan] ?? s.plan })}${s.test ? ` · ${tx("test")}` : ""}` : tx("Free plan");
  $("acct-sub").textContent = paid ? (s.paid_until ? tx("paid until {day}", { day: day(s.paid_until.slice(0, 10)) }) : tx("paid")) : tx("What a subscription adds");
}

/** A full-size button, for the foot of a screen. */
function btn(label, fn, main) {
  const b = button(label, fn, main);
  b.className = `btn${main ? " main" : ""}`;
  return b;
}

function button(label, fn, main) {
  const b = document.createElement("button");
  b.className = `btn sm${main ? " main" : ""}`;
  b.textContent = label;
  b.onclick = fn;
  return b;
}

async function chooseTable() {
  const path = await T.dialog.open({
    multiple: false,
    filters: [{ name: tx("Tables"), extensions: ["xlsx", "xlsm", "xlsb", "xls", "ods", "csv", "tsv", "txt"] }],
  });
  if (path) await openTable(path);
}

async function openTable(path, sheet = null, layout = null) {
  fail("start", "");
  try {
    state.opened = await invoke("open_table", { path, sheet, layout });
  } catch (e) {
    show("s-start");
    fail("start", tx("This file cannot be used"), String(e));
    return;
  }
  state.points = state.opened.points;
  state.columns = state.points ? state.opened.point_columns : state.opened.columns;
  if (!sheet && !layout) state.code = state.opened.country ? state.opened.country[0] : null;
  state.cur = "new";
  state.job = null;
  state.wantReview = true;
  state.changing = null;
  state.cancelled = false;
  state.lastStep = "s-country";
  state.extrasTrial = null;
  state.kinds = null;
  drawCountry();
  show("s-country");
}

/** The table of a finished run, opened again with the country, columns and extras of that run, at the step asked:
 *  change what is needed and geocode again. The answer of the first run stays where it is. */
async function again(job, step = "country") {
  if (state.running) return;
  try {
    state.opened = await invoke("open_table", { path: job.input, sheet: job.sheet, layout: job.layout });
  } catch (e) {
    await startNew();
    fail("start", tx("The table cannot be opened again"), `${tErr(String(e))} ${tx("Was it moved or renamed? Choose it again.")}`);
    return;
  }
  state.code = job.country;
  state.columns = job.columns;
  state.points = !!job.points;
  state.wantReview = state.ranWithReview[job.key] ?? job.check > 0;
  // the columns of the earlier run, or the default ones when it had none
  state.extras = extraGroups(job.extras).length ? JSON.parse(JSON.stringify(job.extras)) : null;
  state.extrasTrial = null;
  state.cur = "new";
  state.job = null;
  state.folded = null;
  state.changing = job;
  state.cancelled = false;
  if (step === "columns") { drawColumns(); show("s-columns"); trial(); }
  else if (step === "extras") openExtras("s-columns");
  else { drawCountry(); show("s-country"); }
}

/** Back to the table being set up, at the step where it was left. */
function reopenNew() {
  const id = state.lastStep;
  if (id === "s-columns") { drawColumns(); show("s-columns"); trial(); }
  else if (id === "s-extras" && !state.points) openExtras("s-columns");
  else { drawCountry(); show("s-country"); }
}

/** A run that stopped before the end: where it stopped, and Continue or Discard. */
function openStopped(job) {
  state.cur = job.key;
  state.job = job;
  $("stopped-title").textContent = `${job.name}: ${tx("stopped at row {done} of {rows}", { done: n(job.done), rows: n(job.rows) })}`;
  $("stopped-sub").textContent = `${country(job.country)?.name ?? job.country} · ${tx("{found} found and {check} to check so far. Continue goes on from the same row.", { found: n(job.found), check: n(job.check) })}`;
  fail("stopped", "");
  show("s-stopped");
}

async function resume(job) {
  if (state.running) return;
  try {
    state.opened = await invoke("open_table", { path: job.input, sheet: job.sheet, layout: job.layout });
  } catch (e) {
    fail("stopped", tx("The table cannot be opened"), `${tErr(String(e))} ${tx("Was it moved or changed? Discard this run and start again.")}`);
    return;
  }
  state.code = job.country;
  state.columns = job.columns;
  state.points = !!job.points;
  state.cur = "new";
  state.job = null;
  run();
}

// ---------------- country (A2) ----------------

function drawCountry() {
  $("country-title").textContent = state.points ? tx("Where are these points?") : tx("Where are these addresses?");
  const t = state.opened.table;
  $("file-kind").textContent = t.kind === "csv" ? "CSV" : "XLSX";
  $("file-name").textContent = t.name;
  $("file-info").textContent = `${t.sheet ? `· ${tx("sheet “{sheet}”", { sheet: t.sheet })} ` : ""}· ${rows(t.rows)}`;
  const sel = $("sheet");
  sel.hidden = t.sheets.length < 2;
  sel.replaceChildren(...t.sheets.map((s) => new Option(s, s, false, s === t.sheet)));
  drawLayout();
  const named = state.opened.country;
  $("country-sub").textContent = named && named[0] === state.code
    ? tx("The column “Country” says {name} in {k} of {rows}.", { name: country(state.code).name, k: n(named[1]), rows: rows(named[2]) })
    : state.points ? tx("Choose the country of these points. It is downloaded once, then works without the internet.")
      : tx("Choose the country of these addresses. It is downloaded once, then works without the internet.");
  fail("country", "");
  $("country-list").hidden = !!state.code;
  drawList();
  drawPick();
}

/** How the file was read, and the two ways to say otherwise: a guess is never silent. */
function drawLayout() {
  const t = state.opened.table;
  $("layout-header").checked = t.layout.header;
  $("layout-split-box").hidden = !t.can_split;
  $("layout-split").value = t.layout.list ? "list" : "columns";
  // the first two lines as `head` would print them: nobody remembers what is inside the file
  $("layout-head").replaceChildren(...firstLines(t).map((text, i) =>
    Object.assign(document.createElement(i === 0 && t.layout.header ? "b" : "span"), { textContent: text })));
}

const WIDE = 32;

/** The first two lines of the file as text, the columns one under another; the names are the first line when it holds them. */
function firstLines(t) {
  const lines = (t.layout.header ? [t.header, ...t.first] : t.first).slice(0, 2)
    .map((l) => l.map((c) => c.trim().replace(/\s+/g, " ")).map((c) => (l.length > 1 && c.length > WIDE ? `${c.slice(0, WIDE - 1)}…` : c)));
  const width = Math.max(0, ...lines.map((l) => l.length));
  const pads = Array.from({ length: width }, (_, i) => Math.max(...lines.map((l) => (l[i] ?? "").length)));
  return lines.map((l) => pads.map((w, i) => (l[i] ?? "").padEnd(w)).join(" │ ").trimEnd());
}

/** The person says how the file is written: it is read again, the country stays. */
function readAs(change) {
  const t = state.opened.table;
  openTable(t.path, t.sheet, { ...t.layout, ...change });
}

function drawList() {
  const sorted = [...state.ov.countries].sort((a, b) => (isHere(b) - isHere(a)) || a.name.localeCompare(b.name));
  $("country-list").replaceChildren(...sorted.map((c) => {
    const li = document.createElement("div");
    li.className = `li${c.code === state.code ? " on" : ""}`;
    const name = document.createElement("span");
    const f = paidFor(c.code);
    name.append(c.name, " ", Object.assign(document.createElement("span"), { className: "s",
      textContent: f && !isHere(c) ? `· ${tx("{month} edition of your subscription", { month: editionMonth(editionOf(f.name)) })} · ${mb(f.size)}` : `· ${mb(c.size)}` }));
    const right = document.createElement("span");
    if (isHere(c)) { right.className = "have"; right.textContent = `✓ ${OnHere}`; }
    li.append(name, right);
    if (c.too_big) { right.className = "note"; right.textContent = tx("too large for a page"); li.classList.add("off"); return li; }
    li.style.cursor = "pointer";
    li.onclick = () => { state.code = c.code; $("country-list").hidden = true; drawCountry(); };
    return li;
  }));
}

/** A country a page cannot hold (the United States, 1.45 GB): said at once, with the way that can. */
function tooBig(c) {
  $("pick-card").hidden = true;
  $("country-next").disabled = true;
  fail("country", tx("{name} is too large for a page", { name: c.name }), tx("Its file is {size}: more than a page in a browser can hold. On your computer GridPin reads it.", { size: mb(c.size) }), [[tx("Ways to use GridPin"), () => window.open("/try", "_top"), true]]);
}

function drawPick() {
  const c = state.code && country(state.code);
  if (c?.too_big) return tooBig(c);
  $("pick-card").hidden = !c;
  $("country-next").disabled = !c;
  if (!c) return;
  $("pick-name").textContent = c.name;
  const buttons = $("pick-buttons");
  buttons.replaceChildren();
  if (isHere(c)) {
    $("pick-note").innerHTML = `<span class="have">✓ ${OnHere}</span>${c.paid ? ` · ${tx("paid edition {month}", { month: editionOf(c.paid) })}` : c.own ? ` · ${tx("opened from a disk")}` : ""}`;
    $("pick-progress").hidden = true;
    $("country-hint").textContent = "";
  } else if (state.downloading === c.code || (paidFor(c.code) && state.paidLoading === paidFor(c.code).name)) {
    $("pick-note").textContent = tx("Downloaded once, then works without the internet.");
    buttons.append(button(PAGE ? tx("Stop") : tx("Pause"), () => (state.downloading ? invoke("stop_download", { keep: true }) : invoke("stop_paid_download"))));
    $("country-hint").textContent = tx("You can choose the columns while it downloads.");
  } else if (paidFor(c.code)) {
    // a subscriber gets the edition of the subscription straight away, not the free file first
    const f = paidFor(c.code);
    $("pick-note").textContent = `${tx("{month} edition of your subscription", { month: editionMonth(editionOf(f.name)) })} · ${mb(f.size)}. ${tx("Downloaded once, then works without the internet.")}`;
    buttons.append(button(f.have ? tx("Continue the download") : tx("Download"), () => paidDownload(f), true), ...discardLink(f.name, f.have));
    $("pick-progress").hidden = !f.have;
    if (f.have) { $("pick-bar").style.width = `${(100 * f.have) / f.size}%`; $("pick-status").textContent = ""; }
    $("country-hint").textContent = "";
  } else {
    $("pick-note").textContent = c.part
      ? tx("{part} of {size} is here from before.", { part: mb(c.part), size: mb(c.size) })
      : `${mb(c.size)}. ${tx("Downloaded once, then works without the internet.")}${c.slow ? ` ${tx("A large one for a page: it takes as much memory, and long tables are slow. GridPin on your computer is faster.")}` : ""}`;
    buttons.append(button(c.part ? tx("Continue the download") : tx("Download"), () => download(c), true), ...discardLink(c.file, c.part));
    $("pick-progress").hidden = !c.part;
    if (c.part) { $("pick-bar").style.width = `${(100 * c.part) / c.size}%`; $("pick-status").textContent = ""; }
    $("country-hint").textContent = "";
  }
}

/** The screen a country file is taken from: Countries, Look up, or the country step of a table. */
const takenAt = () => ({ "s-countries": "cl", "s-look": "take" })[state.screen] ?? "country";

/** A download has begun: the screen it was asked on shows it. */
function drawTaking(where, code) {
  if (where === "cl") drawCountries();
  else if (where === "take") drawOffer(code, true);
  else { drawPick(); $("pick-progress").hidden = false; }
}

/** A download is over: the screen it was asked on, and the one open by now, show what is here. */
function drawTaken(where, code) {
  if (where === "country") {
    drawCountry();
    if (isHere(country(code)) && !$("s-columns").hidden) trial();
  }
  if (state.screen === "s-look") { keepLine(); fillLook(); }
  else if (where !== "country") drawCountries();
}

/** Look up, with no file of the country here: the words of the button, a line beside it, and what a press does. */
function offerOf(code) {
  const c = country(code), f = paidFor(code);
  if (c.too_big) return { word: tx("See the countries"), big: true, note: `${c.name}: ${mb(c.size)}, ${tx("too large for a page")}.`, get: () => openCountries(false) };
  const part = (f ? f.have : c.part) || 0, size = (f ? f.size : c.size) - part;
  return { word: part ? tx("Continue {name}, {size}", { name: c.name, size: mb(size) }) : tx("Download {name}, {size}", { name: c.name, size: mb(size) }), note: tx("Free. Downloaded once, then works without the internet."),
    get: () => { if (!state.downloading && !state.paidLoading) f ? paidDownload(f) : download(c); } };
}

/** The line under Look up: the file to take, or the download going on. */
function drawOffer(code, asked) {
  const c = code && country(code), f = code && paidFor(code), box = $("look-take");
  const free = c && state.downloading === code, paid = f && state.paidLoading === f.name;
  box.hidden = !c || isHere(c) || !(asked || free || paid);
  if (box.hidden) return;
  const o = offerOf(code), b = button(o.word, o.get, true);
  if (state.downloading || state.paidLoading) b.disabled = true;
  box.replaceChildren(free ? progressRow(label(c.name, ""), c.part, c.size, () => invoke("stop_download", { keep: true }), PAGE ? tx("Stop") : tx("Pause"))
    : paid ? progressRow(label(c.name, ""), f.have, f.size, () => invoke("stop_paid_download"))
    : listRow(working(b.disabled ? tx("Another country is downloading.") : o.note), [b]));
}

async function download(c) {
  const where = takenAt();
  fail(where, "");
  state.downloading = c.code;
  drawTaking(where, c.code);
  const started = Date.now();
  const startedAt = c.part;
  const on = new T.core.Channel();
  on.onmessage = (m) => {
    if (m.event !== "Got") return;
    const rate = (m.got - startedAt) / Math.max(1, (Date.now() - started) / 1000);
    showProgress(m.got, m.total, timeLeft(rate > 0 ? (m.total - m.got) / rate : NaN));
  };
  try {
    await invoke("download", { code: c.code, on });
    localStorage.setItem(`taken-${c.code}`, monthNow());
  } catch (e) {
    const text = String(e);
    if (text.startsWith("offline:")) {
      const got = Number(text.split(":")[1]);
      fail(where, tx("No internet connection"),
        tx("{name} is downloaded once ({size}). The part already here is kept: {got}.", { name: c.name, size: mb(c.size), got: mb(got) }),
        [[tx("Try again"), () => download(country(c.code)), true], [tx("Open the file from a disk…"), fromDisk]]);
    } else if (text.startsWith("not enough space:")) {
      const [, need, free] = text.split(":").map(Number);
      fail(where, tx("Not enough free space"),
        tx("{name} needs {need}, this disk has {free} free. Free {more} more and try again.", { name: c.name, need: mb(need), free: mb(free), more: mb(need - free) }),
        [[tx("Check again"), () => download(country(c.code)), true]]);
    } else {
      fail(where, tx("The download did not finish"), text, [[tx("Try again"), () => download(country(c.code)), true]]);
    }
  }
  state.downloading = null;
  await refresh();
  drawTaken(where, c.code);
}

async function fromDisk() {
  const where = takenAt();
  const path = await T.dialog.open({ multiple: false, filters: [{ name: tx("GridPin country file"), extensions: ["gpin", "bin"] }] });
  if (!path) return;
  let code;
  try {
    code = await invoke("open_country_file", { path });
  } catch (e) {
    fail(where, tx("This file cannot be used"), String(e));
    return;
  }
  await refresh();
  if (where !== "country") { drawTaken(where, code); return; }
  state.code = code;
  drawCountry();
}

// ---------------- columns and the trial (A3) ----------------

/** Headers of a column that holds the name of a shop, a company or a person, in the languages of the sheets. */
const NAME_HEADERS = /^(name|names|title|company|company name|business|business name|organi[sz]ation|firm|firma|shop|store|naziv|ime|nom|nome|nombre|razón social|razon social|empresa|raison sociale|enseigne|unternehmen|firmenname|bedrijf|bedrijfsnaam|naam|nazwa|název|název firmy|denominazione|ragione sociale|nazwa firmy|customer|client|kunde|cliente|klant)$/i;

/** What the table is asked for: a point for each address, or an address for each point. */
function drawWay() {
  $("way").replaceChildren(...[[false, tx("Addresses → coordinates")], [true, tx("Coordinates → addresses")]].map(([points, text]) => {
    const b = Object.assign(document.createElement("button"), { className: `tab${state.points === points ? " on" : ""}`, textContent: text });
    b.onclick = () => {
      if (state.points === points) return;
      state.points = points;
      state.columns = points ? state.opened.point_columns : state.opened.columns;
      drawColumns();
      drawSide();
      trial();
    };
    return b;
  }));
  $("columns-title").textContent = state.points ? tx("Which columns hold the coordinates?") : tx("Which columns make the address?");
  $("columns-next").textContent = state.points ? `${tn(state.opened.table.rows, "Find the address", "Find {n} addresses")} →` : PAGE ? `${tx("Geocode {rows}", { rows: rows(state.opened.table.rows) })} →` : `${tx("Continue")} →`;
}

/** The columns of the points: the latitude and the longitude, or one column with both. */
function pointChips() {
  const t = state.opened.table;
  const [a, b] = state.columns;
  const part = (i) => (state.columns.length < 2 ? "" : i === a ? tx("latitude") : i === b ? tx("longitude") : "");
  $("columns-sub").textContent = !state.columns.length ? tx("Tick the latitude, then the longitude; or the one column that holds both.")
    : `${state.opened.points ? `${tx("Your table has coordinates.")} ` : ""}${tx("GridPin adds the nearest known address to each point, its town and postcode, and how far it is. Your coordinates do not change.")}`;
  if (state.columns.length === 2) {
    const swap = button(tx("Swap latitude and longitude"), () => { state.columns = [b, a]; drawColumns(); trial(); });
    swap.classList.add("sm");
    $("chips").append(swap);
  }
  for (const [i, chip] of [...$("chips").querySelectorAll(".chip")].entries()) {
    // a column already called so needs no second word, until it is taken for the other one
    if (part(i) && part(i) !== (t.header[i] || "").trim().toLowerCase()) chip.append(" ", Object.assign(document.createElement("small"), { textContent: part(i) }));
    chip.onclick = () => {
      const on = state.columns.includes(i);
      state.columns = on ? state.columns.filter((x) => x !== i) : state.columns.length === 2 ? [i] : [...state.columns, i];
      drawColumns();
      trial();
    };
  }
  $("name-note").hidden = true;
  $("columns-next").disabled = !state.columns.length;
}

function drawColumns() {
  const t = state.opened.table;
  drawWay();
  $("chips").replaceChildren(...t.header.map((h, i) => {
    const chip = document.createElement("span");
    chip.className = `chip${state.columns.includes(i) ? " on" : ""}`;
    // a table without names shows what is in the column
    const sample = t.layout.header || t.header.length === 1 ? "" : t.first.map((r) => (r[i] || "").trim()).find(Boolean) || "";
    chip.textContent = `${h || tx("Column {i}", { i: i + 1 })}${sample ? ` · ${sample.length > 28 ? `${sample.slice(0, 27)}…` : sample}` : ""}`;
    chip.onclick = () => {
      state.columns = state.columns.includes(i) ? state.columns.filter((x) => x !== i) : [...state.columns, i].sort((a, b) => a - b);
      drawColumns();
      trial();
    };
    return chip;
  }));
  if (state.points) return pointChips();
  // a ticked column that names a place or a company (not a part of the address) makes every search try much more
  const named = state.columns.filter((i) => NAME_HEADERS.test((t.header[i] || "").trim()));
  $("name-note").hidden = !named.length;
  if (named.length) $("name-note").textContent = tx("“{names}” is a name, not a part of the address. With it ticked, geocoding takes several times longer, and fewer rows are found. Untick it unless the rows have no street.", { names: named.map((i) => t.header[i]).join("”, “") });
  $("columns-sub").textContent = t.header.length === 1 ? tx("The table has one column: each row is one address. The answers for the first rows are below.")
    : state.columns.length ? tx("We ticked the ones that look like an address. Change them if the answers below look wrong.")
      : tx("Tick the ones that make the address: the street, the number, the postcode, the town.");
  $("columns-next").disabled = !state.columns.length;
}

async function trial() {
  const token = ++state.trialToken;
  fail("trial", "");
  const c = country(state.code);
  if (!state.columns.length) {
    $("trial").replaceChildren();
    $("trial-sum").textContent = state.points ? "" : tx("Tick at least one column.");
    return;
  }
  if (!isHere(c)) {
    $("trial-wait").hidden = false;
    $("trial-wait").textContent = tx("The answers appear here when {name} has downloaded.", { name: c.name });
    $("columns-next").disabled = true;
    return;
  }
  $("trial-wait").hidden = true;
  // the rows are shown at once; each answer comes in on its own, and Continue never waits for them
  let queries;
  try {
    queries = await invoke("trial_rows", { columns: state.columns, points: state.points });
  } catch (e) {
    fail("trial", tx("The trial did not run"), String(e));
    return;
  }
  if (token !== state.trialToken) return;
  $("columns-next").disabled = false;
  const head = document.createElement("tr");
  const points = state.points;
  head.replaceChildren(...(points ? [tx("Your point"), tx("Nearest address"), tx("Distance"), ""] : [tx("Your first rows"), tx("What we found"), ""])
    .map((w) => Object.assign(document.createElement("th"), { textContent: w })));
  const t = { found: 0, check: 0, none: 0 };
  const cells = queries.map((q) => {
    const tr = document.createElement("tr");
    const a = Object.assign(document.createElement("td"), { textContent: q || (points ? tx("(no point)") : tx("(empty)")) });
    const b = Object.assign(document.createElement("td"), { textContent: "…", className: "m" });
    const v2 = document.createElement("td");
    v2.append(Object.assign(document.createElement("span"), { className: "v w", textContent: tx("Searching") }));
    const far = Object.assign(document.createElement("td"), { className: "m" });
    tr.append(a, b, ...(points ? [far] : []), v2);
    return { tr, b, far, v2 };
  });
  $("trial").replaceChildren(head, ...cells.map((x) => x.tr));
  let done = 0, date = null;
  const sum = () => {
    $("trial-sum").textContent = done < queries.length
      ? tx("First {n} rows: {done} answered so far. You can go on without waiting.", { n: queries.length, done })
      : `${tx("First {n} rows: {found} found, {check} to check, {none} not found.", { n: queries.length, found: t.found, check: t.check, none: t.none })}${date ? ` ${tx("{name}: addresses of {month}.", { name: c.name, month: monthOf(date) })}` : ""}`;
  };
  sum();
  const one = async (i) => {
    let r;
    try {
      r = await invoke("trial_row", { code: state.code, query: queries[i], points });
    } catch (e) {
      if (token !== state.trialToken) return;
      cells[i].b.textContent = "—";
      cells[i].v2.replaceChildren(Object.assign(document.createElement("span"), { className: "v n", textContent: tx("Error") }));
      done++; sum();
      return;
    }
    if (token !== state.trialToken) return;
    const h = r.hit;
    if (r.data_date) date = r.data_date;
    const v = r.point ? r.point[0] : verdict(h);
    t[v]++;
    if (points && h) cells[i].far.textContent = `${n(Math.round(h.distance_m ?? 0))} m`;
    const { b, v2 } = cells[i];
    if (h) { b.className = ""; b.textContent = [h.street && `${h.street}${h.housenumber ? ` ${h.housenumber}` : ""}`, h.commune].filter(Boolean).join(", "); }
    else b.textContent = "—";
    const badge = Object.assign(document.createElement("span"), { className: `v ${v === "found" ? "f" : v === "check" ? "c" : "n"}`, textContent: VERDICT_WORDS[v] });
    v2.replaceChildren(badge);
    // the distance of a point stands in its own column
    const why = r.point ? "" : tErr(checkReason(h));
    if (why) v2.append(Object.assign(document.createElement("span"), { className: "note", textContent: ` ${why}` }));
    done++; sum();
  };
  // a few rows at a time, top first: the answers fill the table from the top while the window stays free
  let next = 0;
  const worker = async () => { while (next < queries.length && token === state.trialToken) await one(next++); };
  await Promise.all(Array.from({ length: Math.min(4, queries.length) }, worker));
  if (token !== state.trialToken) return;
  if (date) $("trial-sum").dataset.date = monthOf(date);
  drawSide();
  if (queries.length && t.found + t.check <= Math.max(1, queries.length / 10)) {
    fail("trial", tx("Only {k} of {n} rows were found in {name}", { k: t.found + t.check, n: queries.length, name: c.name }),
      points ? tx("Are these points in this country, and is the latitude the first of the two columns? Change the country or the columns before the whole table is done.")
        : tx("Are these addresses in this country, and are the right columns ticked? Change the country or the columns before geocoding the whole table."),
      [[tx("Change the country"), () => { state.code = null; drawCountry(); show("s-country"); }, true]]);
  }
}

// ---------------- the run (A4) and the result (A5) ----------------

async function run() {
  if (state.running) return;
  const t = state.opened.table;
  state.running = { name: t.name, input: t.path, sheet: t.sheet, pct: 0 };
  state.cancelled = false;
  show("s-run");
  $("pause").disabled = false;
  $("cancel").disabled = false;
  $("pct").textContent = "0%";
  $("run-bar").style.width = "0%";
  $("run-status").textContent = tx("Starting…");
  const on = new T.core.Channel();
  on.onmessage = (p) => {
    const pct = Math.floor((100 * p.done) / p.rows);
    $("pct").textContent = `${pct}%`;
    $("run-bar").style.width = `${pct}%`;
    $("run-status").textContent = `${tx("{done} of {rows}", { done: n(p.done), rows: rows(p.rows) })}${timeLeft(p.per_second > 0 ? (p.rows - p.done) / p.per_second : NaN)}`;
    $("run-found").textContent = `${VERDICT_WORDS.found} ${n(p.found)}`;
    $("run-check").textContent = `${VERDICT_WORDS.check} ${n(p.check)}`;
    $("run-none").textContent = `${VERDICT_WORDS.none} ${n(p.none)}`;
    document.title = `${NAME} — ${pct}%`;
    if (pct !== state.running.pct) { state.running.pct = pct; drawSide(); }
  };
  let job;
  try {
    job = await invoke("geocode", { code: state.code, columns: state.columns, points: state.points, on });
  } catch (e) {
    state.running = null;
    document.title = NAME;
    await refresh();
    drawColumns();
    show("s-columns");
    fail("trial", tx("The run stopped"), String(e));
    return;
  }
  document.title = NAME;
  state.running = null;
  const watching = state.screen === "s-run";
  // Cancel throws the run away: back to the step it was started from, and the strip says so (13.12.2026)
  if (state.cancelRequested) {
    state.cancelRequested = false;
    state.cancelled = true;
    await refresh();
    if (watching || state.cur === "new") {
      state.cur = "new";
      if (state.points || PAGE) reopenNew(); else openExtras("s-columns");
    } else drawSide();
    return;
  }
  state.ranWithReview[job.key] = subscribed() && state.wantReview;
  state.changing = null;
  await refresh();
  // the window takes the person to the run's end only when they are watching it
  if (!watching) {
    if (state.cur === "new") { state.cur = null; state.opened = null; }
    drawSide();
    return;
  }
  state.cur = job.key;
  state.job = job;
  if (!job.output) { openStopped(job); return; }
  if (job.points) { openResult(job); return; }
  // The columns from the layers come first (they stand on the run's points), then the review, then the result.
  if (subscribed() && extraGroups(runPicks()).length) {
    if (state.sub?.pro?.eula && !state.sub.pro.installed) return openEula(() => addExtras(job).then((ok) => ok && goOnAfterExtras(state.job)), () => openResult(job));
    // the rows to check are found while the columns are added: two programs at once, the person waits for the longer. The
    // first time the Pro tools are still to come with the columns, so the rows wait for them
    if (state.wantReview && job.check > 0 && state.sub.pro.installed) rv.pending = { key: job.key, answer: invoke("review_make", { key: job.key, on: reviewChannel() }).then((v) => ({ v }), (e) => ({ e })) };
    if (await addExtras(job)) goOnAfterExtras(state.job);
    return;
  }
  goOnAfterExtras(job);
}

/** Take a finished table off the list: its line goes, the table and its answer file stay. */
function drawRemoveLine() {
  const j = state.job;
  const box = $("remove-line");
  if (!state.removingJob) {
    box.replaceChildren(linkButton(tx("Remove from this list"), () => { state.removingJob = true; drawRemoveLine(); }),
      Object.assign(document.createElement("span"), { className: "note", textContent: ` · ${PAGE ? tx("your table stays where it is") : tx("your files stay where they are")}` }));
    return;
  }
  const ask = Object.assign(document.createElement("div"), { className: "confirm-box" });
  const r = Object.assign(document.createElement("span"), { className: "row" });
  r.append(button(tx("Remove from the list"), async () => {
    state.removingJob = false;
    await invoke("discard_job", { key: j.key });
    startNew();
  }, true), button(tx("Keep"), () => { state.removingJob = false; drawRemoveLine(); }));
  ask.append(Object.assign(document.createElement("b"), { textContent: tx("Remove {name} from this list?", { name: j.name }) }),
    Object.assign(document.createElement("p"), { className: "note", textContent: PAGE ? tx("The answers go from this page with the line. Your table and the files you downloaded stay where they are.") : tx("Only the line in this window goes. Your table and the answer file stay where they are.") }), r);
  box.replaceChildren(ask);
}

/** The Map step of a finished run: its rows over a plain map of the country. */
function openMap(job) {
  state.cur = job.key;
  state.job = job;
  show("s-map");
  // the filters of the Analysis step hold here too; one taken away here is gone there
  const f = filtersOf(job.key, () => openMap(job));
  $("map-chips").replaceChildren(...(f?.chips ?? []));
  drawMap(invoke, { ...job, query: f?.query });
}

/** One address or one point, without a table. */
function openLook() {
  state.cur = null;
  show("s-look");
  fillLook();
}

function fillLook() {
  const byName = (a, b) => a.name.localeCompare(b.name);
  openLookUp(invoke, state.ov.countries.filter(isHere).sort(byName), [...state.ov.countries].sort(byName), offerOf, drawOffer);
}

/** The Analysis step of a finished run: its answer file as a table to sort and filter, with column statistics. */
function openAnalysis(job) {
  state.cur = job.key;
  state.job = job;
  show("s-analysis");
  drawAnalysis(invoke, job.key);
}

/** What changed since an earlier result of the same table (gridpin-pro compare). */
function openChanges(job) {
  state.cur = job.key;
  state.job = job;
  show("s-compare");
  openCompare(invoke, job.key, {
    pick: () => T.dialog.open({ multiple: false, filters: [{ name: tx("Results"), extensions: ["csv", "tsv", "txt", "xlsx"] }] }),
    reveal: (path) => T.opener.revealItemInDir(path),
  });
}

function openResult(job) {
  $("open-err").hidden = true;
  state.removingJob = false;
  state.cur = job.key;
  state.job = job;
  drawProButtons();
  // the list that has rows: "Check 0" over an empty table says nothing
  result(!job.check && job.none ? "none" : "check");
  show("s-result");
}

/** The two pages of the Pro tools on the Result step are always there, with the Pro tag for whoever has no subscription yet. */
const PRO_BUTTONS = [["report-result", tx("Table report")], ["compare-result", tx("Compare with an earlier result")]];
function drawProButtons() {
  for (const [id, text] of PRO_BUTTONS) {
    // both read the address a person wrote: a table of coordinates has none
    $(id).hidden = !!state.job?.points;
    $(id).disabled = false;
    $(id).replaceChildren(text);
    if (!subscribed()) $(id).append(" ", Object.assign(document.createElement("span"), { className: "tag", textContent: tx("Pro") }));
  }
}

/** Do `go` with the Pro tools: without a subscription the press says what it adds, the first press of a subscriber
 * shows the agreement and gets the tools. */
async function withPro(id, go) {
  const job = state.job;
  $("open-err").hidden = true;
  if (!subscribed()) return openExtras("s-result");
  if (!state.sub.pro.installed) {
    if (state.sub.pro.eula) return openEula(() => { openResult(job); withPro(id, go); }, () => openResult(job));
    for (const [x] of PRO_BUTTONS) $(x).disabled = true;
    $(id).textContent = tx("Getting the Pro tools…");
    let why = "";
    try {
      state.about = await invoke("pro_install");
      state.sub = await invoke("subscription");
    } catch (e) {
      why = `${tx("The Pro tools could not be got.")} ${tErr(String(e).replace(/^\w+:/, ""))}`;
    }
    drawProButtons();
    // the person went to another table or screen meanwhile: nothing opens over it
    if (state.job !== job || state.screen !== "s-result") return;
    if (why) { $("open-err").textContent = why; $("open-err").hidden = false; return; }
  }
  return go(job);
}

async function result(v, page = 1) {
  const j = state.job;
  const min = Math.max(1, Math.round(j.seconds / 60));
  const took = j.seconds < 60 ? tn(Math.max(1, Math.round(j.seconds)), "{n} second", "{n} seconds") : tn(min, "{n} minute", "{n} minutes");
  $("done-title").textContent = tx("Done: {rows} in {time}", { rows: rows(j.rows), time: took });
  $("done-sub").innerHTML = "";
  const [before, after] = (PAGE ? tx("Press Download to save {file}. Your file is not changed.") : tx("Saved next to your file as {file}. Your file is not changed.")).split("{file}");
  $("done-sub").append(before, Object.assign(document.createElement("b"), { textContent: j.output.split(/[\\/]/).pop() }), after);
  const added = extraGroups(j.extras);
  if (added.length) $("done-sub").append(` ${tx("Added: {what}.", { what: added.join(", ") })}`);
  $("t-found").textContent = n(j.found);
  $("t-check").textContent = n(j.check);
  $("t-none").textContent = n(j.none);
  const says = j.points ? [tx("Found — an address within 50 m of the point"), tx("Check — the nearest address is farther"), tx("Not found — no address is known there")]
    : [tx("Found — coordinates you can trust"), tx("Check — look before you trust"), tx("Not found — the cell is left empty")];
  ["t-found-says", "t-check-says", "t-none-says"].forEach((id, i) => { $(id).textContent = says[i]; });
  $("tab-check").textContent = `${VERDICT_WORDS.check} ${n(j.check)}`;
  // Review by hand from the result: a subscriber's way back to the rows; everyone else sees what it is, with its lock.
  const again = $("review-again");
  again.hidden = !j.check || !!j.points;
  again.replaceChildren(tx("Review {rows} by hand", { rows: rows(j.check) }));
  if (!subscribed()) again.append(" ", Object.assign(document.createElement("span"), { className: "tag", textContent: tx("Pro") }));
  again.onclick = () => (subscribed() ? openReview() : openExtras("s-result"));
  $("tab-none").textContent = `${VERDICT_WORDS.none} ${n(j.none)}`;
  for (const t of document.querySelectorAll(".tab")) t.classList.toggle("on", t.dataset.v === v);
  drawRemoveLine();
  let r;
  try {
    r = await invoke("result_rows", { key: j.key, verdict: v, page });
  } catch {
    // the answer file was moved or deleted after the run (13.12.2026): say so, the rest of the screen stays
    $("result-rows").replaceChildren();
    $("open-result").disabled = $("reveal-result").disabled = true;
    $("result-more").textContent = tx("The answer file is no longer at {path}. Geocode the table again to write a new one.", { path: j.output });
    return;
  }
  $("open-result").disabled = $("reveal-result").disabled = false;
  if (!r.total) {
    $("result-rows").replaceChildren();
    $("result-more").textContent = v === "check" ? tx("No rows to check.") : tx("Every row has an answer.");
    return;
  }
  const head = document.createElement("tr");
  const heads = j.points ? (v === "check" ? [tx("Row"), tx("Your point"), tx("Nearest address"), tx("Distance")] : [tx("Row"), tx("Your point")])
    : v === "check" ? [tx("Row"), tx("Your address"), tx("What we found"), tx("Why check")] : [tx("Row"), tx("Your address")];
  head.replaceChildren(...heads.map((w) => Object.assign(document.createElement("th"), { textContent: w })));
  $("result-rows").replaceChildren(head, ...r.rows.map(([line, q, cells]) => {
    const tr = document.createElement("tr");
    const cellsOut = v === "check"
      ? [line, q, [cells[5] && `${cells[5]}${cells[6] ? ` ${cells[6]}` : ""}`, cells[8]].filter(Boolean).join(", "), j.points ? `${n(Number(cells[14]))} m` : tErr(cells[13])]
      : [line, q];
    for (const [i, x] of cellsOut.entries()) {
      const td = document.createElement("td");
      td.textContent = x;
      if (i === 0 || i === 3) td.className = "m";
      tr.append(td);
    }
    return tr;
  }));
  // twenty rows a page; the pages count the rows of the file
  const pages = Math.max(1, Math.ceil(r.total / PER_PAGE));
  $("result-more").replaceChildren(pager(page, pages, r.total, (p) => result(v, p)));
}

// ---------------- the subscription: what I have, or what a subscription adds ----------------

const PLAN = { pro: "Pro", starter: "Starter", snapshot: "Snapshot" };

function openAccount(recheck, from = null) {
  state.backTo = from;
  fail("key", "");
  $("key-input").value = "";
  drawKey();
  show("s-key");
  if (recheck && state.sub?.key) checkKey(null);
  else if (!state.sub?.key) $("key-input").focus();
  if (state.sub?.pro?.installed && !state.about) proAbout();
}

const label = (main, small) => {
  const n = document.createElement("span");
  n.append(Object.assign(document.createElement("b"), { textContent: main }), " ", Object.assign(document.createElement("span"), { className: "s", textContent: small }));
  return n;
};
const listRow = (left, right) => {
  const li = Object.assign(document.createElement("div"), { className: "li" });
  const r = Object.assign(document.createElement("span"), { className: "row" });
  r.append(...right);
  li.append(left, r);
  return li;
};
const haveMark = (text = `✓ ${OnHere}`) => Object.assign(document.createElement("span"), { className: "have", textContent: text });
const working = (text) => Object.assign(document.createElement("span"), { className: "note", textContent: text });
const linkButton = (text, fn) => Object.assign(document.createElement("a"), { className: "link", textContent: text, onclick: fn });

function drawKey() {
  const s = state.sub;
  const have = !!(s && s.key && s.plan);
  $("key-enter").hidden = have;
  $("key-have").hidden = !have;
  $("key-foot").hidden = !have;
  drawSide();
  if (!have) return;
  const plan = PLAN[s.plan] ?? s.plan;
  // came here from a table to enter the key: the way back to it (13.12.2026)
  const back = state.backTo && (state.cur === "new" ? state.opened?.table.name : state.job?.name);
  $("key-back").hidden = !back;
  if (back) {
    $("key-back-text").textContent = tx("The key is accepted. Review by hand is now a step of your table.");
    const b = button(`← ${tx("Back to {name}", { name: back })}`, () => {
      const to = state.backTo;
      state.backTo = null;
      if (to === "s-result" && state.job) openResult(state.job);
      else if (state.points) reopenNew();
      else openExtras("s-columns");
    }, true);
    $("key-back-button").replaceChildren(b);
  }
  $("sub-title").textContent = `${plan}${s.paid_until ? ` · ${tx("paid until {day}", { day: day(s.paid_until.slice(0, 10)) })}` : ""}`;
  const items = [];
  const fresh = s.files.filter((f) => !f.here).length;
  items.push(listRow(label(tx("Fresh country files every month"), s.files.length ? `· ${fresh ? tx("{n} in your subscription, {k} not downloaded yet", { n: s.files.length, k: fresh }) : tx("{n} in your subscription, all on this computer", { n: s.files.length })}` : `· ${tx("none to download right now")}`),
    [linkButton(tx("Open Countries"), () => openCountries(false))]));
  if (s.tools) {
    items.push(listRow(label(tx("Extras for your tables"), `· ${tx("review uncertain rows by hand — a step of every table")}`), [haveMark(`✓ ${tx("Ready")}`)]));
    items.push(proToolsRow());
  }
  items.push(listRow(label(tx("Your key"), `· ${tx("kept in this computer's password store")}`), []));
  $("sub-list").replaceChildren(...items);
}

/** The Pro tools in one line: the agreement to accept, the program to get, or the program here with its licence. */
function proToolsRow() {
  const p = state.sub?.pro ?? {};
  const busy = state.proBusy;
  if (p.eula && !p.installed) {
    return listRow(label(tx("Pro tools"), `· ${tx("licence agreement {v} not accepted yet", { v: p.eula })}`),
      [button(tx("Read and accept"), () => openEula(() => { openAccount(false); proInstall(); }, () => openAccount(false)), true)]);
  }
  if (p.installed) {
    const a = state.about;
    const until = a && a.until ? ` · ${tx("licence until {day}", { day: day(a.until) })}${a.expired ? ` (${tx("expired")})` : ""}` : "";
    const left = label(tx("Pro tools"), `· gridpin-pro ${p.installed}${until}${a && a.development ? ` · ${tx("test build")}` : ""}`);
    if (busy === "program") return listRow(left, [working(tx("Downloading and checking…"))]);
    // After Check, the line says what was checked and when, so the press visibly did something.
    const said = state.proChecked ? `✓ ${tx("Signature checked at {time}", { time: state.proChecked })}` : `✓ ${tx("On this computer")}`;
    // Each download takes one of the day's copies of the archive: offer it again only for another version.
    const newer = p.offered && !p.offered.startsWith(`gridpin-pro ${p.installed} `) ? /^gridpin-pro (\S+)/.exec(p.offered)?.[1] : null;
    const again = button(newer ? tx("Get version {v}", { v: newer }) : tx("Check"), () => (newer ? proInstall() : proAbout()));
    if (busy) again.disabled = true;
    return listRow(left, [haveMark(said), again]);
  }
  if (p.offered) {
    const left = label(tx("Pro tools"), `· ${p.offered} · ${mb(p.offered_size)} · ${tx("the window gets them the first time a table needs them")}`);
    if (busy === "program") return listRow(left, [working(tx("Downloading and checking…"))]);
    const b = button(`${tx("Get now")} · ${mb(p.offered_size)}`, proInstall);
    if (busy) b.disabled = true;
    return listRow(left, [b]);
  }
  return listRow(label(tx("Pro tools"), `· ${tx("not offered for this computer yet")}`), []);
}

async function proStep(tag, call, where = "key") {
  fail(where, "");
  state.proBusy = tag;
  redrawPaid();
  try {
    await call();
  } catch (e) {
    keyFail(e, where);
  }
  state.proBusy = null;
  state.sub = await invoke("subscription");
  redrawPaid();
}

/** The screens that show paid things, redrawn after a step changed them. */
function redrawPaid() {
  if (state.screen === "s-countries") drawCountries();
  else drawKey();
}

const proInstall = () => proStep("program", async () => { state.about = await invoke("pro_install"); });
const proAbout = () => proStep("about", async () => {
  state.proChecked = null;
  state.about = await invoke("pro_about");
  state.proChecked = new Date().toLocaleTimeString(LOCALE, { hour: "2-digit", minute: "2-digit" });
});

function keyFail(e, where = "key") {
  const text = String(e);
  const [kind, ...rest] = text.split(":");
  const body = rest.join(":");
  const titles = { key: tx("The key was not accepted"), ended: tx("The subscription has ended"), limit: tx("Today's limit for this file is used"), offline: tx("No internet connection") };
  if (kind === "offline") {
    fail(where, titles.offline, tx("The part already downloaded is kept. Try again when you are online."), [[tx("Try again"), () => fail(where, ""), true]]);
  } else if (kind === "other" && body.startsWith("not enough space:")) {
    const [, need, free] = body.split(":").map(Number);
    fail(where, tx("Not enough free space"), tx("This file needs {need}, this disk has {free} free.", { need: mb(need), free: mb(free) }));
  } else if (kind === "key") {
    fail(where, titles.key, body, [[tx("Paste another key"), () => { state.sub = { ...state.sub, plan: null }; openAccount(false); }, true]]);
  } else if (kind === "ended") {
    fail(where, titles.ended, body, [[tx("See plans"), seePlans, true]]);
  } else if (titles[kind]) {
    fail(where, titles[kind], body);
  } else {
    fail(where, tx("Something went wrong"), kind === "other" ? body : text);
  }
}

const seePlans = () => T.opener.openUrl("https://gridpin.dev/from/desktop/buy");

async function checkKey(key) {
  fail("key", "");
  $("key-check").disabled = true;
  $("key-recheck").disabled = true;
  try {
    state.sub = await invoke("check_key", { key });
    $("key-input").value = "";
  } catch (e) {
    // nothing is being downloaded here, and the server may be silent while the internet is there
    if (String(e).startsWith("offline:")) {
      fail("key", tx("GridPin did not answer"), tx("The key was not checked. Try again; if your internet works, our server may be down for a few minutes."),
        [[tx("Try again"), () => checkKey(key), true]]);
    } else keyFail(e);
  } finally {
    $("key-check").disabled = false;
    $("key-recheck").disabled = false;
  }
  await refresh();
  drawKey();
}

// ---------------- countries: free, paid editions and data layers ----------------

function openCountries(recheck) {
  fail("cl", "");
  state.removing = null;
  show("s-countries");
  drawCountries();
  if (recheck && state.sub?.key) checkKey(null).then(drawCountries);
}

/** "2026.12" → "December 2026". */
const editionMonth = (e) => (e ? monthOf(`${e.replace(".", "-")}-01`) : "");

/** The paid edition of a country the subscription offers, if any. */
const paidFor = (code) => (state.sub?.key && state.sub.plan ? (state.sub.files || []).find((f) => f.code === code) : null);

/** A short bright button, and what it fetches in quiet words beside it. */
function act(words, label, fn, main = false) {
  const b = button(label, fn, main);
  if (state.downloading || state.paidLoading) b.disabled = true;
  return [Object.assign(document.createElement("span"), { className: "note", textContent: words }), b];
}

/** Beside Continue of a stopped download: delete the part that is here. */
function discardLink(file, bytes) {
  if (!bytes || state.downloading || state.paidLoading || state.placesLoading) return [];
  return [Object.assign(linkButton(tx("Discard"), () => discard(file)), { title: tx("Delete the {size} downloaded so far", { size: mb(bytes) }) })];
}

async function discard(file) {
  fail("cl", "");
  try { await invoke("discard_download", { file }); } catch (e) { fail("cl", tx("The unfinished download was not deleted"), String(e)); }
  await refresh();
  if (state.sub?.key) state.sub = await invoke("subscription");
  if (state.screen === "s-countries") drawCountries(); else drawPick();
}

/** A download going on in a row: its bar, what is got so far, Pause. */
function progressRow(left, have, size, pause, word = tx("Pause")) {
  const bar = Object.assign(document.createElement("div"), { className: "bar" });
  bar.append(Object.assign(document.createElement("i"), { className: "live-bar", style: `width:${size ? (100 * have) / size : 0}%` }));
  return listRow(left, [bar, Object.assign(document.createElement("span"), { className: "note live-status", textContent: tx("{have} of {size}", { have: mb(have), size: mb(size) }) }),
    button(word, pause)]);
}

/** A country is one line; opened, it shows what there is for it: addresses, place names, data layers, the monthly edition. */
function countryRow(c) {
  const f = paidFor(c.code);
  const here = isHere(c);
  const busy = state.downloading === c.code || (f && state.paidLoading === f.name);
  const inside = state.placesLoading === c.code || state.layersLoading === c.code;
  const open = inside || (state.openCountries.get(c.code) ?? (c.places_part > 0 || state.removing === c.code));
  const name = (small) => {
    const left = label(c.name, small);
    const b = Object.assign(document.createElement("button"), { className: "fold", textContent: "▸", title: open ? tx("Close") : tx("What there is for {name}", { name: c.name }) });
    b.setAttribute("aria-expanded", String(open));
    b.setAttribute("aria-label", tx("What there is for {name}", { name: c.name }));
    if (open) b.classList.add("open");
    left.prepend(b);
    left.className = "ctry";
    left.onclick = () => { state.openCountries.set(c.code, !open); drawCountries(); };
    return left;
  };
  let row;
  if (c.too_big) row = listRow(name(""), [working(`${mb(c.size)} · ${tx("too large for a page")}`)]);
  else if (state.downloading === c.code) row = progressRow(name(""), c.part, c.size, () => invoke("stop_download", { keep: true }), PAGE ? tx("Stop") : tx("Pause"));
  else if (busy) row = progressRow(name(""), f.have, f.size, () => invoke("stop_paid_download"));
  else if (!here) {
    row = listRow(name(""), f
      ? act(`${tx("{month} edition", { month: editionMonth(editionOf(f.name)) })} · ${mb(f.size)}${f.have ? ` · ${tx("{size} left", { size: mb(f.size - f.have) })}` : ""}`, f.have ? tx("Continue") : tx("Download"), () => paidDownload(f)).concat(discardLink(f.name, f.have))
      : act(c.part ? tx("{left} left of {size}", { left: mb(c.size - c.part), size: mb(c.size) }) : mb(c.size), c.part ? tx("Continue") : tx("Download"), () => download(c)).concat(discardLink(c.file, c.part)));
  } else {
    const newer = f && !f.here && editionOf(f.name) > editionOf(c.paid || "");
    const also = [c.places_here && tx("place names"), layersOf(c.code)?.here && tx("data layers")].filter(Boolean);
    const right = newer
      ? act(`${editionMonth(editionOf(f.name))} · ${mb(f.size)}`, f.have ? tx("Continue") : tx("Update"), () => paidDownload(f), true).concat(discardLink(f.name, f.have))
      : [haveMark(state.sub?.key && state.sub.plan && f ? `✓ ${tx("Newest")}` : `✓ ${OnHere}`)];
    row = listRow(name(`· ${editionWords(c)}${also.length ? ` · ${also.join(" · ")}` : ""}`),
      [...right, linkButton(tx("Remove"), () => { state.removing = c.code; drawCountries(); })]);
  }
  const rows = open ? [row, addressesRow(c, f), ...(PAGE ? [] : [placesRow(c), layersRow(c), monthlyRow()])].filter(Boolean) : [row];
  return state.removing === c.code && here ? [...rows, removeAsk(c)] : rows;
}

const editionWords = (c) => (c.paid ? tx("paid edition {month}", { month: editionMonth(editionOf(c.paid)) }) : c.own ? tx("opened from a disk")
  : state.ov.dates[c.code] ? tx("addresses of {month}", { month: monthOf(state.ov.dates[c.code]) }) : tx("free edition"));

/** One line inside an open country: what it is, its words, and what can be done with it. */
function partRow(title, words, right) {
  const left = Object.assign(document.createElement("span"), { className: "sublayer" });
  left.append(Object.assign(document.createElement("b"), { textContent: title }), Object.assign(document.createElement("span"), { className: "note", textContent: words && ` · ${words}` }));
  return right ? listRow(left, right) : left;
}

/** What a subscription opens: the plans that have it, and the way to them. */
const locked = () => [Object.assign(document.createElement("span"), { className: "tag", textContent: tx("Starter and Pro") }), linkButton(tx("See plans"), seePlans)];

function addressesRow(c, f) {
  const size = isHere(c) ? (c.paid && f?.name === c.paid ? f.size : c.size) : f ? f.size : c.size;
  return partRow(tx("Addresses"), `${tx("houses, streets, towns, postcodes")} · ${c.paid ? tx("paid edition") : f ? tx("your subscription") : tx("free")} · ${mb(size)}`,
    isHere(c) ? [haveMark()] : c.too_big ? [linkButton(tx("Ways to use GridPin"), () => window.open("/try", "_top"))] : [working(tx("Download the country first"))]);
}

const monthlyRow = () => (state.sub?.key && state.sub.plan ? null : partRow(tx("A fresh edition every month"), tx("the same country with newer addresses"), locked()));

function removeAsk(c) {
  const ask = Object.assign(document.createElement("div"), { className: "li confirm" });
  const text = c.own && !c.paid
    ? tx("The window forgets this file; the file on your disk stays where it is.")
    : `${PAGE ? tx("The file is deleted from this browser.") : c.places_here ? tx("The file and its place names are deleted from this computer.") : tx("The file is deleted from this computer.")} ${tx("Tables already geocoded keep their answers.")} ${c.paid ? tx("You can download it again; a paid file takes one of the day's copies.") : tx("You can download it again at any time.")}`;
  ask.append(Object.assign(document.createElement("b"), { textContent: PAGE ? tx("Remove {name} from this browser?", { name: c.name }) : tx("Remove {name} from this computer?", { name: c.name }) }),
    Object.assign(document.createElement("p"), { className: "note", textContent: text }));
  const r = Object.assign(document.createElement("span"), { className: "row" });
  r.append(button(tx("Remove"), () => removeCountry(c), true), button(tx("Keep"), () => { state.removing = null; drawCountries(); }));
  ask.append(r);
  return ask;
}

/** The free place names of a country: a row naming a station, a museum or a shop is then found by its name. */
function placesRow(c) {
  if (!c.places_size) return null;
  const words = `${tx("stations, museums, shops, schools by their name")} · ${tx("free")} · ${mb(c.places_size)}`;
  if (state.placesLoading === c.code) {
    return progressRow(partRow(tx("Place names"), ""), state.placesGot ?? c.places_part, c.places_size, () => invoke("stop_download", { keep: true }));
  }
  if (c.places_here) {
    return partRow(tx("Place names"), words, [haveMark(), linkButton(tx("Remove"), async () => {
      fail("cl", "");
      await invoke("remove_places", { code: c.code });
      await refresh();
      drawCountries();
    })]);
  }
  // without its addresses a country answers nothing, its place names neither
  if (!isHere(c) && !c.places_part) return partRow(tx("Place names"), words, []);
  return partRow(tx("Place names"), words, [...act(c.places_part ? tx("{size} left", { size: mb(c.places_size - c.places_part) }) : "", c.places_part ? tx("Continue") : tx("Download"), () => placesDownload(c)),
    ...discardLink(c.places_file, c.places_part)]);
}

async function placesDownload(c) {
  fail("cl", "");
  state.placesLoading = c.code;
  state.placesGot = c.places_part;
  drawCountries();
  const on = new T.core.Channel();
  on.onmessage = (m) => {
    if (m.event !== "Got") return;
    state.placesGot = m.got;
    showProgress(m.got, m.total, "");
  };
  try {
    await invoke("download_places", { code: c.code, on });
  } catch (e) {
    const text = String(e);
    if (text.startsWith("offline:")) fail("cl", tx("No internet connection"), tx("The part already here is kept. Try again when you are online."));
    else if (text.startsWith("not enough space:")) {
      const [, need, free] = text.split(":").map(Number);
      fail("cl", tx("Not enough free space"), tx("The place names need {need}, this disk has {free} free.", { need: mb(need), free: mb(free) }));
    } else fail("cl", tx("The download did not finish"), text.replace(/^other:/, ""));
  }
  state.placesLoading = null;
  await refresh();
  drawCountries();
}

/** The data layers of a country for the Extras columns: what they hold is said to everyone, the download is the subscriber's. */
function layersRow(c) {
  if (!hasLayers(c.code)) return null;
  const lay = layersOf(c.code), words = layerWords(c.code);
  if (!subscribed()) return partRow(tx("Data layers"), words, locked());
  if (!lay && state.sub.pro.eula) {
    return partRow(tx("Data layers"), words, [button(tx("Read and accept the licence"), () => openEula(() => {
      openCountries(false);
      const now = layersOf(c.code);
      if (now && isHere(c)) layersDownload(c, now);
    }, () => openCountries(false)))]);
  }
  if (!lay) return partRow(tx("Data layers"), words, [working(tx("not in your subscription"))]);
  const sized = `${words} · ${mb(lay.size)}`;
  if (state.layersLoading === c.code) {
    return progressRow(partRow(tx("Data layers"), ""), 0, lay.size, () => invoke("stop_paid_download"), tx("Stop"));
  }
  if (lay.here) {
    return partRow(tx("Data layers"), sized, [haveMark(), linkButton(tx("Remove"), async () => {
      fail("cl", "");
      try { await invoke("remove_layers", { code: c.code }); } catch (e) { fail("cl", tx("The data layers could not be removed"), String(e)); }
      state.sub = await invoke("subscription");
      drawCountries();
    })]);
  }
  return partRow(tx("Data layers"), sized, isHere(c) ? act("", tx("Download"), () => layersDownload(c, lay)) : []);
}

/** The bytes of the layers archive on the bar; the whole archive here, the window unpacks it. */
function layersProgress() {
  const on = new T.core.Channel();
  on.onmessage = (m) => { if (m.event === "Got") showProgress(m.got, m.total, m.got >= m.total ? ` · ${tx("unpacking")}` : ""); };
  return on;
}

async function layersDownload(c, lay) {
  let why = "";
  fail("cl", "");
  state.layersLoading = c.code;
  if (state.screen === "s-extras") drawExtras(); else drawCountries();
  try {
    await invoke("pro_layers", { name: lay.name, on: layersProgress() });
  } catch (e) {
    if (state.screen === "s-extras") why = `${tx("The data layers were not downloaded:")} ${tErr(String(e).replace(/^(offline:.*|\w+:)/, "")) || tx("no internet connection")}`;
    else keyFail(e, "cl");
  }
  state.layersLoading = null;
  state.sub = await invoke("subscription");
  if (state.screen === "s-extras") {
    state.extrasWhy = why;
    drawExtras();
    if (!why) extrasCount();
  } else drawCountries();
}

async function removeCountry(c) {
  fail("cl", "");
  try {
    await invoke("remove_country", { code: c.code });
  } catch (e) {
    fail("cl", tx("{name} could not be removed", { name: c.name }), String(e));
  }
  state.removing = null;
  if (state.code === c.code && state.cur === "new") state.code = null;
  await refresh();
  drawCountries();
}

function drawCountries() {
  const s = state.sub;
  const paid = !!(s && s.key && s.plan);
  $("cl-sub").textContent = `${tx("A country is downloaded once, then works without the internet.")}${paid ? ` ${s.plan === "starter" ? tx("Your {plan} subscription brings a fresh edition of your country each month.", { plan: PLAN[s.plan] ?? s.plan }) : tx("Your {plan} subscription brings a fresh edition of every country each month.", { plan: PLAN[s.plan] ?? s.plan })}` : ""}`;
  const here = state.ov.countries.filter(isHere);
  $("cl-here").replaceChildren(...(here.length ? here.flatMap(countryRow)
    : [listRow(working(tx("No country yet. A country is downloaded the first time a table needs it.")), [])]));
  const rest = state.ov.countries.filter((c) => !isHere(c)).sort((a, b) => a.name.localeCompare(b.name));
  $("cl-all").replaceChildren(...rest.flatMap(countryRow));
  // everything left of stopped downloads in one line, also what no row shows: of an older release or a past month
  const left = state.ov.leftovers, busy = state.downloading || state.paidLoading || state.placesLoading || state.layersLoading || state.proBusy;
  $("cl-left").hidden = !left.files || !!busy;
  $("cl-left").replaceChildren(`${tx("Unfinished downloads take {size}.", { size: mb(left.bytes) })} `, linkButton(tx("Delete them"), () => discard(null)));
  $("cl-free").hidden = paid || PAGE;
  drawSide();
}

async function paidDownload(f) {
  const where = takenAt();
  fail(where, "");
  state.paidLoading = f.name;
  drawTaking(where, f.code);
  const on = new T.core.Channel();
  on.onmessage = (m) => {
    if (m.event !== "Got") return;
    showProgress(m.got, m.total, "");
  };
  try {
    await invoke("paid_download", { name: f.name, on });
  } catch (e) {
    keyFail(e, where);
  }
  state.paidLoading = null;
  await refresh();
  state.sub = await invoke("subscription");
  drawTaken(where, f.code);
}

/** The progress of a download, wherever it is shown: the country step or the row of Countries. */
function showProgress(got, total, words) {
  const said = `${tx("{have} of {size}", { have: mb(got), size: mb(total) })}${words}`;
  for (const bar of document.querySelectorAll("#pick-bar, .live-bar")) bar.style.width = `${(100 * got) / total}%`;
  for (const st of document.querySelectorAll("#pick-status, .live-status")) st.textContent = said;
}

// ---------------- the Extras step: what else the subscription does with this table ----------------

/** A subscriber ticks what else to do; anyone else sees what a subscription adds, with a lock. */
// ---------------- the Extras step: review by hand and columns from the data layers ----------------

/** The seven common kinds of places, in people's words; a country shows those its layers hold. */
const KINDS = [[tx("Pharmacy"), "pharmacy_and_drug_store", "pharmacy"], [tx("Hospital"), "hospital", "hospital"],
  [tx("School"), "elementary_school", "school"], [tx("Bank"), "bank_or_credit_union", "bank"], [tx("Gas station"), "gas_station", "gas_station"],
  [tx("Train station"), "train_station", "train_station"], [tx("Police"), "police_station", "police"]];
const RADII = [[500, tx("within {d}", { d: "500 m" })], [1000, tx("within {d}", { d: "1 km" })], [2000, tx("within {d}", { d: "2 km" })], [5000, tx("within {d}", { d: "5 km" })]];
/** A noun in the middle of a phrase: German keeps its capital. */
const lower = (s) => (LANG === "de" ? s : s.toLowerCase());
const kindWords = (kind) => KINDS.find(([, k]) => k === kind)?.[0] ?? kind.replace(/_/g, " ").replace(/^./, (c) => c.toUpperCase());

/** What is ticked; the first time, the accepted default: district and region, the nearest pharmacy, home or business. */
function picks() {
  if (!state.extras) state.extras = { region: true, near: [{ kind: "pharmacy_and_drug_store", word: "pharmacy", radius: 500 }], use: true, building: false, id: false, dupes: false, risk: false, areas: [] };
  return fitPicks(state.extras, state.cur === "new" ? state.code : state.job?.country);
}

/** The groups of columns ticked, in the words of the step. */
function extraGroups(p) {
  if (!p) return [];
  return [p.region && tx("district and region"), ...(p.near || []).map((x) => tx("nearest {kind}", { kind: lower(kindWords(x.kind)) })),
    p.use && tx("home or business"), p.building && tx("building"), ...AREAS.filter(([k]) => (p.areas || []).includes(k)).map(([, t]) => lower(t)), p.id && tx("address id"), p.dupes && tx("duplicates"), p.risk && tx("risk")].filter(Boolean);
}

/** The layers of the table's country in the subscription, if any: {name, label, code, size, here}. */
const layersOf = (code) => (state.sub?.pro?.layers || []).find((l) => l.code === code) || null;
const needsLayers = (p) => p.region || p.use || p.building || (p.near || []).length > 0 || (p.areas || []).length > 0;

function openExtras(back) {
  state.extrasBack = back && back !== "s-extras" ? back : "s-columns";
  const sub = subscribed();
  const t = state.opened?.table;
  const list = steps();
  const step = state.cur === "new" ? tx("Step {i} of {n}", { i: list.findIndex(([k]) => k === "extras") + 1, n: list.length }) : "";
  $("extras-kick").textContent = [step, sub ? "" : tx("Included in Starter and Pro")].filter(Boolean).join(" · ");
  $("extras-title").textContent = sub ? tx("Anything else for this table?") : tx("What a subscription adds to this table");
  $("extras-sub").textContent = sub
    ? tx("Included in your {plan} subscription. Everything runs on this computer; your table is not sent anywhere.", { plan: PLAN[state.sub.plan] ?? state.sub.plan })
    : tx("It runs on this computer, like the rest. Geocoding itself stays free, with no row limit.");
  drawExtras();
  const p = state.sub?.pro ?? {};
  if (sub) {
    $("extras-buttons").replaceChildren();
    $("extras-note").textContent = p.installed ? ""
      : p.eula ? tx("The first time, you read and accept the licence agreement of the Pro tools, and the window gets them by itself.")
        : p.offered_size ? tx("The first time, the window gets the Pro tools ({size}) and checks their signature by itself.", { size: mb(p.offered_size) })
          : tx("The first time, the window gets the Pro tools and checks their signature by itself.");
  } else {
    $("extras-buttons").replaceChildren(button(tx("See plans"), seePlans, true), button(tx("I have a key"), () => openAccount(false, state.extrasBack === "s-result" ? "s-result" : "s-extras")));
    $("extras-note").textContent = tx("See plans opens gridpin.dev/buy in your browser.");
  }
  // The main action of a table being set up: geocode. Without a subscription the button says what the table goes
  // without.
  const go = state.cur === "new" && t ? button(`${sub ? tx("Geocode {rows}", { rows: rows(t.rows) }) : tx("Geocode {rows} without extras", { rows: rows(t.rows) })} →`, run, true) : null;
  if (go) go.className = "btn main";
  $("extras-foot").replaceChildren(...(go ? [go] : []));
  show("s-extras");
  if (sub && state.cur === "new") extrasCount();
}

/** One line of the step: its box, its words, and on the right what the first rows say of it. */
function optLine(on, title, small, right, toggle, extra = null) {
  const sub = subscribed();
  // a line with its own controls inside (kinds, radius, search) is not a button: an input cannot live in one
  const opt = Object.assign(document.createElement(sub && !extra ? "button" : "div"), { className: `opt${sub ? (extra ? " clk" : "") : " lock"}` });
  const box = Object.assign(document.createElement("span"), { className: `box${sub && on ? " on" : ""}`, textContent: sub && on ? "✓" : "" });
  const words = document.createElement("div");
  words.append(Object.assign(document.createElement("b"), { textContent: title }), Object.assign(document.createElement("small"), { textContent: small }));
  if (extra && sub) words.append(extra);
  const r = Object.assign(document.createElement("span"), { className: "cov" });
  if (right) r.replaceChildren(right);
  opt.append(box, words, sub ? r : Object.assign(document.createElement("span"), { textContent: "🔒" }));
  if (sub) opt.onclick = (e) => { if (e.target.closest(".sub-row")) return; toggle(); };
  return opt;
}

function drawExtras() {
  const sub = subscribed();
  const p = picks();
  const code = state.cur === "new" ? state.code : state.job?.country;
  const lay = layersOf(code);
  const tr = state.extrasTrial;
  // what the first rows of the table say of a group of columns
  const filled = (names) => {
    if (!tr || state.cur !== "new") return null;
    const at = names.map((n) => tr.columns.indexOf(n)).filter((i) => i >= 0);
    if (!at.length) return null;
    return [tr.cells.filter((c) => at.some((i) => c[i])).length, tr.cells.length];
  };
  const counting = () => Object.assign(document.createElement("span"), { textContent: tx("counting…") });
  const counted = (names, warnBelow = 0.2) => {
    const f = filled(names);
    if (!f) return state.extrasCounting && state.cur === "new" ? counting() : null;
    const [k, of] = f;
    return Object.assign(document.createElement("span"), { textContent: tx("{k} of {n} rows", { k: n(k), n: n(of) }), className: of && k / of < warnBelow ? "warn" : "" });
  };
  const redraw = () => { drawExtras(); drawSide(); extrasCount(); };
  const review = optLine(sub && state.wantReview, tx("Review uncertain rows by hand"),
    tx("After geocoding you see each row marked “check” with up to five places it could be, and pick the right one. Your answer file is rewritten with your choices."),
    null, () => { state.wantReview = !state.wantReview; drawExtras(); drawSide(); });
  const parts = [Object.assign(document.createElement("h4"), { className: "grp", textContent: tx("Check by hand") }), wrapList([review])];
  // the buttons of the Result step lead here without a subscription: what each of them gives
  if (!sub) {
    const pages = [optLine(false, tx("Table report"), tx("One page about the whole table, opened in your browser: repeated addresses, rows without an answer and why, the verdict of each field, where the answers lie on the map."), null, null),
      optLine(false, tx("Compare with an earlier result"), tx("What changed since last month: points that moved and how far, rows found now or no longer, new rows and rows gone."), null, null)];
    const group = [Object.assign(document.createElement("h4"), { className: "grp", textContent: tx("Pages about the result") }), wrapList(pages)];
    if (state.extrasBack === "s-result") parts.unshift(...group); else parts.push(...group);
  }
  // the table checked as a whole
  let dupRight = null;
  // the counts on hand may be of the ticks before this one: without its column there is nothing to say yet
  const has = (name) => tr && state.cur === "new" && tr.columns.includes(name);
  if (p.dupes && has("gp_group")) {
    const i = tr.columns.indexOf("gp_group");
    const g = new Set(tr.cells.map((c) => c[i]).filter(Boolean));
    const k = tr.cells.filter((c) => c[i]).length;
    dupRight = Object.assign(document.createElement("span"), { textContent: k ? tx("{k} rows in {g} groups", { k: n(k), g: n(g.size) }) : tx("no duplicates in the first rows") });
  }
  let riskRight = null;
  if (p.risk && has("gp_ask")) {
    const i = tr.columns.indexOf("gp_ask");
    const k = tr.cells.filter((c) => c[i]).length;
    riskRight = Object.assign(document.createElement("span"), { textContent: tx("{k} of {n} rows to ask about", { k: n(k), n: n(tr.cells.length) }) });
  }
  const checks = [
    optLine(p.dupes, tx("Duplicates"), tx("Rows that name one house, however they are written, get one group number: gp_group, and gp_group_size rows in the group. A row alone stays empty."),
      dupRight ?? (p.dupes && state.extrasCounting ? counting() : null), () => { p.dupes = !p.dupes; redraw(); }),
    optLine(p.risk, tx("Chance the point is wrong"), tx("gp_risk from 0 to 1, gp_risk_reason in words, and gp_ask: what to ask the customer to make the address sure (the house number, the town…)."),
      riskRight ?? (p.risk && state.extrasCounting ? counting() : null), () => { p.risk = !p.risk; redraw(); }),
  ];
  parts.push(Object.assign(document.createElement("h4"), { className: "grp", textContent: tx("Check the whole table") }), wrapList(checks));

  const lines = [];
  if (lay || !sub) {
    lines.push(optLine(p.region, tx("District and region"), tx("Columns gp_district and gp_admin_region; gp_admin_region_code where the layer has a code. Written in the letters of your addresses."),
      p.region ? counted(["gp_district", "gp_admin_region"]) : null, () => { p.region = !p.region; redraw(); }));
    // the kinds of places: chips of the common ones the layer holds, More kinds… to search the rest, one radius
    const row = Object.assign(document.createElement("div"), { className: "sub-row" });
    const have = new Set((state.kinds || []).map(([k]) => k));
    const shown = KINDS.filter(([, k]) => !state.kinds || have.has(k));
    for (const x of p.near) if (!shown.some(([, k]) => k === x.kind)) shown.push([kindWords(x.kind), x.kind, x.word]);
    for (const [label, kind, word] of shown) {
      const on = p.near.some((x) => x.kind === kind);
      const c = Object.assign(document.createElement("span"), { className: `chip${on ? " on" : ""}`, textContent: label });
      c.onclick = () => {
        p.near = on ? p.near.filter((x) => x.kind !== kind) : [...p.near, { kind, word, radius: p.near[0]?.radius ?? 500 }];
        redraw();
      };
      row.append(c);
    }
    const more = linkButton(state.kindSearch === null ? tx("Close") : tx("More kinds…"), () => { state.kindSearch = state.kindSearch === null ? "" : null; drawExtras(); });
    row.append(more);
    const sel = document.createElement("select");
    for (const [m, w] of RADII) sel.append(Object.assign(document.createElement("option"), { value: m, textContent: w, selected: (p.near[0]?.radius ?? 500) === m }));
    sel.onchange = () => { for (const x of p.near) x.radius = Number(sel.value); redraw(); };
    row.append(sel);
    if (state.kindSearch === null) {
      // the search of every kind the layer holds
      const box = Object.assign(document.createElement("div"), { className: "kind-search" });
      const input = Object.assign(document.createElement("input"), { placeholder: tx("Search the kinds of places…"), value: state.kindQuery || "" });
      const out = document.createElement("div");
      const fill = () => {
        const q = input.value.trim().toLowerCase();
        state.kindQuery = input.value;
        const found = (state.kinds || []).filter(([k]) => !q || k.replace(/_/g, " ").includes(q)).slice(0, 12);
        out.replaceChildren(...found.map(([k, count]) => {
          const on = p.near.some((x) => x.kind === k);
          const c = Object.assign(document.createElement("span"), { className: `chip${on ? " on" : ""}`, textContent: `${kindWords(k)} · ${n(count)}` });
          c.onclick = () => { p.near = on ? p.near.filter((x) => x.kind !== k) : [...p.near, { kind: k, word: k, radius: p.near[0]?.radius ?? 500 }]; redraw(); };
          return c;
        }), ...(state.kinds ? [] : [Object.assign(document.createElement("span"), { className: "note", textContent: tx("The kinds appear when the layers of this country are here.") })]));
      };
      input.oninput = fill;
      fill();
      box.append(input, out);
      row.append(box);
    }
    const nearNames = p.near.flatMap((x) => [`gp_near_${x.word}`]);
    lines.push(optLine(p.near.length > 0, tx("The nearest place of a kind"),
      tx("Columns with its name and the distance in metres. The kinds come from map data and are not always right: check the name."),
      p.near.length ? counted(nearNames) : null, () => { p.near = p.near.length ? [] : [{ kind: "pharmacy_and_drug_store", word: "pharmacy", radius: 500 }]; redraw(); }, row));
    for (const [k, title, small, names] of areasOf(code)) {
      const on = p.areas.includes(k);
      lines.push(optLine(on, title, small, on ? counted(names) : null, () => { p.areas = on ? p.areas.filter((x) => x !== k) : [...p.areas, k]; redraw(); }));
    }
    let useRight = null;
    if (p.use && tr && state.cur === "new") {
      const i = tr.columns.indexOf("gp_use");
      const v = tr.cells.map((c) => c[i] || "");
      const sure = v.filter((x) => x && !x.endsWith("?") && x !== "unknown").length;
      const guess = v.filter((x) => x.endsWith("?")).length;
      useRight = Object.assign(document.createElement("span"), { textContent: tx("{sure} of {n} sure · {guess} guesses", { sure: n(sure), n: n(v.length), guess: n(guess) }) });
    } else if (p.use) useRight = counted(["gp_use"]);
    if (hasBuildings(code)) lines.push(optLine(p.use, tx("Home or business"), tx("Column gp_use: residential, commercial, or the same with “?” when it is a guess."),
      useRight, () => { p.use = !p.use; redraw(); }));
    if (hasBuildings(code)) lines.push(optLine(p.building, tx("Building: type, floors, height"), tx("Columns gp_building, gp_floors, gp_height_m, where the layer knows the building."),
      p.building ? counted(["gp_building", "gp_floors", "gp_height_m"], 0.5) : null, () => { p.building = !p.building; redraw(); }));
  }
  lines.push(optLine(p.id, tx("Address id"), tx("Column gp_address_id: the same id next month while the address keeps its name. To match this table with the next one."),
    p.id ? counted(["gp_address_id"]) : null, () => { p.id = !p.id; redraw(); }));
  const head = Object.assign(document.createElement("h4"), { className: "grp", textContent: `${tx("Add columns to your table")} ` });
  if (lay) head.append(Object.assign(document.createElement("span"), { textContent: `${tx("from the data layers of {name}", { name: country(code)?.name ?? code })}${lay.here ? "" : ` · ${mb(lay.size)}`}` }));
  parts.push(head);
  if (sub && lay && !lay.here && state.layersLoading === code) {
    parts.push(wrapList([progressRow(label(tx("Data layers"), `· ${country(code)?.name ?? code}`), 0, lay.size, () => invoke("stop_paid_download"), tx("Stop"))]));
  } else if (sub && lay && !lay.here && lay.size > ASK_LAYERS && state.cur === "new" && !state.sub.pro.eula) {
    parts.push(wrapList([listRow(label(tx("These columns need the data layers"), `· ${tx("{size}, once. Without them the table is done without these columns.", { size: mb(lay.size) })}`),
      [button(tx("Download"), () => layersDownload(country(code), lay), true)])]));
  }
  parts.push(wrapList(lines));
  if (sub && !lay && code) parts.push(Object.assign(document.createElement("p"), { className: "note", textContent: tx("{name} has no data layers in your subscription yet: the checks of the whole table and the address id do not need them.", { name: country(code)?.name ?? tx("This country") }) }));
  if (sub && state.cur === "new") {
    const note = Object.assign(document.createElement("p"), { className: "note", style: "margin-top:8px" });
    note.textContent = state.extrasWhy || (tr ? tx("The counts are from the first {n} rows of your table. A column stays empty where the layer has nothing, and where the answer is not sure enough to stand on.", { n: n(tr.cells.length) }) : "");
    parts.push(note);
    if (tr && tr.cells.length && extraGroups(p).length) parts.push(...extrasPreview(tr));
  }
  $("extras-list").replaceChildren(...parts);
}

const wrapList = (items) => { const l = Object.assign(document.createElement("div"), { className: "list" }); l.append(...items); return l; };

/** The first rows with the columns they get (the rows to check are marked: their columns stand on a doubtful point). */
function extrasPreview(tr) {
  const show = [["gp_district", tx("District")], ["gp_admin_region", tx("Region")], ...picks().near.map((x) => [`gp_near_${x.word}`, tx("Nearest {kind}", { kind: lower(kindWords(x.kind)) })]),
    ["gp_tract", tx("Tract")], ["gp_vtd", tx("Voting district")], ["gp_school_district", tx("School district")], ["gp_congress_district", tx("Congress")], ["gp_muni_inside_incorporated", tx("In a town")],
    ["gp_sa2_name", "SA2"], ["gp_da", tx("Dissemination area")], ["gp_entities_active", tx("Businesses")], ["gp_use", tx("Use")], ["gp_floors", tx("Floors")], ["gp_address_id", tx("Address id")]].filter(([c]) => tr.columns.includes(c));
  const t = Object.assign(document.createElement("table"), { className: "t" });
  const h = document.createElement("tr");
  h.append(Object.assign(document.createElement("th"), { textContent: tx("Your address") }));
  for (const [, w] of show) h.append(Object.assign(document.createElement("th"), { textContent: w }));
  t.append(h);
  tr.queries.slice(0, 5).forEach((q, r) => {
    const row = document.createElement("tr");
    const a = Object.assign(document.createElement("td"), { textContent: q });
    if (tr.verdicts[r] === "check") a.append(" ", Object.assign(document.createElement("span"), { className: "tag", textContent: lower(VERDICT_WORDS.check) }));
    row.append(a);
    for (const [c] of show) {
      const v = tr.cells[r][tr.columns.indexOf(c)] || "";
      const m = c.startsWith("gp_near_") ? tr.cells[r][tr.columns.indexOf(`${c}_m`)] : "";
      const td = Object.assign(document.createElement("td"), { textContent: v ? `${v}${m ? ` · ${m} m` : ""}` : "—" });
      if (!v || tr.verdicts[r] === "check") td.className = "m";
      row.append(td);
    }
    t.append(row);
  });
  const wide = Object.assign(document.createElement("div"), { className: "wide" });
  wide.append(t);
  return [Object.assign(document.createElement("h4"), { className: "grp", textContent: tx("Your first rows with the new columns") }), wide];
}

/** Count what the ticked columns give on the first rows; the first time, get the Pro tools and the layers. */
async function extrasCount() {
  if (!subscribed() || state.cur !== "new") return;
  const p = picks();
  const token = ++state.extrasToken;
  state.extrasWhy = "";
  if (!extraGroups(p).length) { state.extrasTrial = null; drawExtras(); return; }
  const pro = state.sub?.pro ?? {};
  if (pro.eula && !pro.installed) {
    state.extrasWhy = tx("The counts appear after you accept the licence agreement of the Pro tools, on the first run.");
    drawExtras();
    return;
  }
  const lay = layersOf(state.code);
  state.extrasCounting = true;
  drawExtras();
  await new Promise((r) => setTimeout(r, 400));
  if (token !== state.extrasToken) return;
  try {
    if (!pro.installed) {
      state.extrasWhy = tx("Getting the Pro tools…");
      drawExtras();
      state.about = await invoke("pro_install");
      state.sub = await invoke("subscription");
    }
    if (lay && !lay.here && needsLayers(p) && lay.size <= ASK_LAYERS && state.layersLoading !== state.code) {
      state.extrasWhy = tx("Getting the data layers of {name} ({size})…", { name: country(state.code)?.name ?? "", size: mb(lay.size) });
      drawExtras();
      await invoke("pro_layers", { name: lay.name, on: layersProgress() });
      state.sub = await invoke("subscription");
    }
    if (layersOf(state.code)?.here && state.kindsCode !== state.code) {
      state.kinds = await invoke("extras_kinds", { code: state.code }).catch(() => []);
      state.kindsCode = state.code;
    }
    if (token !== state.extrasToken) return;
    state.extrasWhy = "";
    if (!extraGroups(runPicks()).length) { state.extrasTrial = null; state.extrasCounting = false; drawExtras(); return; }
    const tr = await invoke("extras_trial", { code: state.code, columns: state.columns, picks: runPicks() });
    if (token !== state.extrasToken) return;
    state.extrasTrial = tr;
  } catch (e) {
    if (token !== state.extrasToken) return;
    state.extrasTrial = null;
    state.extrasWhy = `${tx("The columns could not be counted:")} ${tErr(String(e).replace(/^[a-z]+:/, ""))}`;
  }
  state.extrasCounting = false;
  if (state.screen === "s-extras") drawExtras();
}

/** After the run: write the ticked columns into the answer file (a stage of its own, with Stop). */
/** Layers up to this size come by themselves with the Extras step; larger ones (the United States) are asked for first. */
const ASK_LAYERS = 200e6;

/** The picks a run can do now: without the layers on this computer, the columns that need them stay out of it. */
function runPicks() {
  const p = picks(), code = state.cur === "new" ? state.code : state.job?.country;
  const lay = layersOf(code);
  return lay && !lay.here ? { ...p, region: false, near: [], use: false, building: false, areas: [] } : p;
}

async function addExtras(job) {
  show("s-review");
  fail("rv", "");
  const started = Date.now();
  const tick = () => {
    const s = Math.round((Date.now() - started) / 1000);
    rvDraw(tx("Adding the columns…"), `${extraGroups(runPicks()).join(", ").replace(/^./, (c) => c.toUpperCase())}: ${tx("the Pro tools read the data layers for each of the {rows}.", { rows: rows(job.rows) })}`,
      [[`${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`, tx("gridpin-pro is reading the layers")]], [button(tx("Stop"), () => invoke("review_stop"))]);
  };
  tick();
  const timer = setInterval(tick, 1000);
  try {
    // the agreement accepted a moment ago, or the counts not waited for: the tools and small layers come now
    if (!state.sub?.pro?.installed) state.about = await invoke("pro_install");
    const lay = layersOf(job.country);
    if (lay && !lay.here && needsLayers(picks()) && lay.size <= ASK_LAYERS) await invoke("pro_layers", { name: lay.name, on: layersProgress() });
    state.sub = await invoke("subscription");
    if (!extraGroups(runPicks()).length) { clearInterval(timer); return true; }
    const j = await invoke("extras_add", { key: job.key, picks: runPicks() });
    clearInterval(timer);
    state.job = j;
    await refresh();
    return true;
  } catch (e) {
    clearInterval(timer);
    const text = String(e).replace(/^other:/, "");
    rvDraw("", "", [], [button(tx("Skip to the result"), () => goOnAfterExtras(job), true)]);
    fail("rv", text.startsWith("stopped") ? tx("Stopped") : tx("The columns could not be added"),
      text.startsWith("stopped") ? tx("Your answer file has the addresses, without the new columns.") : text, [[tx("Try again"), () => addExtras(job).then((ok) => ok && goOnAfterExtras(state.job))]]);
    return false;
  }
}

function goOnAfterExtras(job) {
  if (subscribed() && state.wantReview && job.check > 0) { openReview(); return; }
  openResult(job);
}

// ---------------- the licence agreement, in the window ----------------

/** The agreement's Markdown as plain blocks: headings and paragraphs, links as their words. Nothing is read as HTML. */
function eulaBlocks(md) {
  const words = (t) => t.replace(/\[([^\]]+)\]\([^)]*\)/g, "$1").replace(/\*\*([^*]+)\*\*/g, "$1").replace(/`([^`]+)`/g, "$1");
  return md.split(/\n\s*\n/).map((b) => b.trim()).filter(Boolean).map((b) => {
    const h = b.match(/^(#{1,3})\s+(.*)$/s);
    if (h) return Object.assign(document.createElement(h[1].length === 1 ? "h4" : "h5"), { textContent: words(h[2]) });
    return Object.assign(document.createElement("p"), { textContent: words(b.replace(/\n/g, " ")) });
  });
}

/** Show the agreement the subscription asks for; Accept records it for the organisation, then `after` goes on. */
async function openEula(after, back) {
  show("s-eula");
  fail("eula", "");
  const version = state.sub?.pro?.eula;
  $("eula-sub").textContent = `${tx("Version {v}. Your subscription includes the Pro tools; you accept this agreement once, for your organisation.", { v: version })}${LANG === "en" ? "" : ` ${tx("The agreement is in English: that text is the one that binds.")}`}`;
  $("eula-text").replaceChildren(Object.assign(document.createElement("p"), { className: "note", textContent: tx("Reading the agreement…") }));
  $("eula-left").replaceChildren(btn(`← ${tx("Not now")}`, back));
  $("eula-buttons").replaceChildren();
  $("eula-note").textContent = "";
  try {
    const md = await invoke("eula_text");
    $("eula-text").replaceChildren(...eulaBlocks(md));
    $("eula-text").scrollTop = 0;
  } catch (e) {
    $("eula-text").replaceChildren();
    fail("eula", tx("The agreement could not be read"), String(e).replace(/^\w+:/, ""), [[tx("Try again"), () => openEula(after, back), true]]);
    return;
  }
  const accept = button(tx("Accept and go on"), async () => {
    accept.disabled = true;
    fail("eula", "");
    try {
      state.sub = await invoke("eula_accept", { version });
      after();
    } catch (e) {
      accept.disabled = false;
      const [kind, ...rest] = String(e).split(":");
      fail("eula", kind === "offline" ? tx("No internet connection") : tx("The acceptance was not recorded"), rest.join(":"));
    }
  }, true);
  accept.className = "btn main";
  $("eula-buttons").replaceChildren(accept);
  $("eula-note").textContent = tx("Accept sends your choice to api.gridpin.dev once, with your key. The same text is on gridpin.dev/eula and in the Pro tools archive.");
}

// ---------------- review by hand ----------------

const rv = { timer: null, started: 0, rows: [], picks: {} };

function stopReviewTimers() {
  clearInterval(rv.timer);
  rv.timer = null;
}

/** The review screen: a title, a few lines of progress, and the buttons of its foot (the last one is the main one). */
function rvDraw(title, text, steps, buttons, note = "") {
  $("rv-title").textContent = title;
  $("rv-text").textContent = text;
  $("rv-steps").replaceChildren(...steps.map(([done, words]) => {
    const li = Object.assign(document.createElement("div"), { className: "li" });
    li.append(Object.assign(document.createElement("span"), { textContent: words }),
      Object.assign(document.createElement("span"), { className: done === true ? "have" : "note", textContent: done === true ? `✓ ${tx("Done")}` : done || "" }));
    return li;
  }));
  $("rv-steps").hidden = steps.length === 0;
  $("rv-rows").replaceChildren();
  const main = buttons.filter((b) => b.classList.contains("main"));
  const rest = buttons.filter((b) => !b.classList.contains("main"));
  for (const b of buttons) b.classList.remove("sm");
  $("rv-left").replaceChildren(...rest);
  $("rv-buttons").replaceChildren(...main);
  $("rv-note").textContent = note;
}

const toResult = () => openResult(state.job);

async function openReview() {
  fail("rv", "");
  if (state.sub?.pro?.eula && !state.sub.pro.installed) return openEula(openReview, toResult);
  show("s-review");
  if (!state.sub?.pro?.installed) {
    // one press: the window gets the program itself, checks its signature, and goes on
    const size = state.sub?.pro?.offered_size ? ` · ${mb(state.sub.pro.offered_size)}` : "";
    rvDraw(tx("Getting the Pro tools…"), tx("Once, for this and every later check. The window checks their signature before keeping them."),
      [["…", `gridpin-pro${size}`]], []);
    try {
      state.about = await invoke("pro_install");
    } catch (e) {
      const [kind, ...rest] = String(e).split(":");
      rvDraw("", "", [], [button(tx("Skip to the result"), toResult)]);
      fail("rv", kind === "limit" ? tx("Today's limit for the Pro tools is used") : tx("The Pro tools could not be got"), rest.join(":") || String(e),
        [[tx("Try again"), openReview, true]]);
      return;
    }
    state.sub = await invoke("subscription");
  }
  const st = await invoke("review_status", { key: state.job.key });
  if (st.review && !st.review.applied && st.rows.length > 0) {
    if (rv.pending?.key === state.job.key) rv.pending = null; // found while the columns were added
    return showRows(st.rows);
  }
  makeReview();
}

/** How far gridpin-pro is, as it says (`--progress`): its stage, done, total and when the stage began. */
function reviewChannel() {
  rv.prog = null;
  const on = new T.core.Channel();
  on.onmessage = (p) => {
    if (rv.prog?.stage !== p.stage) rv.prog = { stage: p.stage, began: Date.now(), from: p.done };
    Object.assign(rv.prog, p);
  };
  return on;
}

const clock = (s) => `${Math.floor(s / 60)}:${String(Math.round(s) % 60).padStart(2, "0")}`;

/** The lines of the checking stage: each stage with its count, the one running with the time left. Without word from gridpin-pro (an older one) only the clock. */
function reviewSteps(seconds) {
  const p = rv.prog;
  if (!p) return [[clock(seconds), tx("gridpin-pro is reading the table")]];
  const count = (d, t) => tx("{have} of {size}", { have: n(d), size: n(t) });
  const running = (d, t) => {
    const gone = (Date.now() - p.began) / 1000, did = d - p.from;
    if (did < 1 || gone < 2) return count(d, t);
    return `${count(d, t)} · ${tx("about {time} left", { time: clock(Math.max(1, (t - d) * gone / did)) })}`;
  };
  const judge = tx("Judging each row");
  const places = tx("Finding up to five places for each row to check");
  if (p.stage === "judge") return [[running(p.done, p.total), judge], ["", places]];
  return [[true, judge], [p.total ? running(p.done, p.total) : true, `${places} (${n(p.total)})`]];
}

async function makeReview() {
  stopReviewTimers();
  fail("rv", "");
  rv.started = Date.now();
  const tick = () => {
    const s = Math.round((Date.now() - rv.started) / 1000);
    rvDraw(tx("Checking every row…"), tx("The Pro tools judge each of the {rows} and pick the ones that need a person. Your table stays on this computer.", { rows: rows(state.job.rows) }),
      reviewSteps(s), [button(tx("Stop"), () => invoke("review_stop"))]);
  };
  tick();
  rv.timer = setInterval(tick, 1000);
  try {
    const early = rv.pending?.key === state.job.key ? rv.pending : null;
    rv.pending = null;
    const v = early ? await early.answer.then(({ v, e }) => { if (e !== undefined) throw e; return v; }) : await invoke("review_make", { key: state.job.key, on: reviewChannel() });
    stopReviewTimers();
    if (v.rows.length === 0) {
      rvDraw(tx("No row needs a person"), tx("The Pro tools accept every row of this table as it is. Your answer file is unchanged."), [],
        [button(`${tx("See the result")} →`, toResult, true)]);
      return;
    }
    showRows(v.rows);
  } catch (e) {
    stopReviewTimers();
    const text = String(e).replace(/^other:/, "");
    rvDraw("", "", [], [button(tx("Skip to the result"), toResult)]);
    if (text.startsWith("stopped")) fail("rv", tx("Stopped"), tx("Nothing was checked. Your answer file is unchanged."), [[tx("Try again"), makeReview, true]]);
    else fail("rv", tx("The rows could not be checked"), text, [[tx("Try again"), makeReview, true]]);
  }
}

// What a candidate is, in the words of the result screen.
const PRECISION = { house: tx("the house"), interp: tx("between two numbered houses"), near: tx("the nearest house of the street"),
  street: tx("the street, no house"), city: tx("the town only"), place: tx("the place") };

function candidateText(c) {
  const where = [c.street + (c.housenumber ? " " + c.housenumber : ""), [c.postcode, c.commune].filter(Boolean).join(" ")].filter(Boolean).join(", ");
  return { where, what: PRECISION[c.precision] || c.precision };
}

function apart(m) {
  return tx("{d} from the first", { d: m < 1000 ? `${Math.round(m)} m` : `${(m / 1000).toLocaleString(LOCALE, { maximumFractionDigits: m < 10000 ? 1 : 0 })} km` });
}

// The rows that need a person, on this screen: for each, the candidates gridpin-pro gives and "not found", GridPin's answer chosen.
// The window only records which one was picked; the point comes from gridpin-pro when the choices are applied.
function showRows(list) {
  stopReviewTimers();
  fail("rv", "");
  rv.key = state.job.key;
  rv.rows = list;
  rv.picks = {};
  const count = () => {
    const n = Object.values(rv.picks).filter((k) => k !== null).length;
    $("rv-note").textContent = n ? tx("{k} of {rows} decided. A row you leave alone keeps GridPin's answer and stays Check.", { k: n, rows: rows(list.length) })
      : tx("Each row stands on GridPin's answer. A row you leave alone keeps it and stays Check.");
  };
  rvDraw(tn(list.length, "One row needs a person", "{n} rows need a person"),
    tx("For each row, pick the right place, or say it is not there. Nothing is decided for you."), [],
    [button(tx("Skip for now"), toResult), button(`${tx("Apply my choices")} →`, applyChoices, true)]);
  const card = (r) => {
    const card = Object.assign(document.createElement("div"), { className: "rcard" });
    const head = Object.assign(document.createElement("div"), { className: "rhead" });
    head.append(Object.assign(document.createElement("b"), { textContent: tx("Row {n}", { n: r.row + 1 }) }),
      Object.assign(document.createElement("span"), { textContent: r.query }),
      ...(r.reasons ?? []).map((k) => Object.assign(document.createElement("span"), { className: "rtag", textContent: REASONS[k]?.[0] ?? k })));
    card.append(head);
    const opts = [];
    const opt = (rank, main, small) => {
      const o = Object.assign(document.createElement("button"), { type: "button", className: "ropt" });
      o.append(Object.assign(document.createElement("span"), { className: "dot" }),
        Object.assign(document.createElement("span"), { className: "rmain", textContent: main }));
      if (small) o.append(Object.assign(document.createElement("span"), { className: "rsmall", textContent: small }));
      o.onclick = () => {
        rv.picks[r.row] = rank;
        opts.forEach((x) => x.classList.toggle("on", x === o));
        count();
      };
      opts.push(o);
      card.append(o);
    };
    // GridPin's own answer is the choice made already, the other places stand under it, "Not here" last; no "keep"
    // line: leaving the choice where it is keeps the answer
    const ours = tx("GridPin's answer");
    const values = [];
    const add = (value, main, small, mark) => {
      opt(value, main, small);
      values.push(value);
      if (mark) opts.at(-1).append(Object.assign(document.createElement("span"), { className: "rtag ours", textContent: ours }));
    };
    if (r.answer && r.current == null) {
      // the answer of the file is none of the candidates: it is shown on its own, first
      const t = candidateText({ ...r.answer, postcode: "" });
      add(null, t.where, t.what, true);
    }
    const first = r.candidates[0];
    r.candidates.forEach((c) => {
      const t = candidateText(c);
      add(c.rank, t.where, c === first ? t.what : `${t.what} · ${apart(c.apart_m)}`, c.rank === r.current);
    });
    add(0, tx("Not here"), tx("the cells of this row are left empty"), !r.answer);
    // the choice made on another visit of this page stays; untouched, the row stands on GridPin's choice
    const def = r.answer ? (r.current ?? null) : 0;
    const chosen = r.row in rv.picks ? rv.picks[r.row] : def;
    opts[Math.max(0, values.indexOf(chosen))].classList.add("on");
    return card;
  };
  // twenty rows a page, the pages under the list; above it the kinds of doubt to pick one
  rv.reason = null;
  const draw = (page) => {
    rv.page = page;
    const these = rv.reason ? list.filter((r) => (r.reasons ?? []).includes(rv.reason)) : list;
    const pages = Math.max(1, Math.ceil(these.length / PER_PAGE));
    const cards = these.slice((page - 1) * PER_PAGE, page * PER_PAGE).map(card);
    $("rv-rows").replaceChildren(reasonChips(list, () => draw(1)), ...cards, pager(page, pages, these.length, (p) => {
      draw(p);
      $("s-review").querySelector(".work")?.scrollTo({ top: 0 });
    }));
  };
  draw(1);
  count();
}

/** What each kind of doubt means, in the order they are shown when their counts tie. */
const REASONS = {
  other_house: [tx("Other house number"), tx("the number written is not in the file: the answer is another house of the street")],
  street_spelled: [tx("Street written differently"), tx("the street of the answer is spelled otherwise than in the row")],
  town: [tx("Town read differently"), tx("the answer lies in another town or part of town than the row says")],
  no_street: [tx("Street not found"), tx("no street of the row was found; the answer, if any, is the town")],
  no_house: [tx("House not found"), tx("the street is there, the house is not")],
  postcode: [tx("Postcode differs"), tx("the postcode of the answer is not the one written")],
  several_places: [tx("Same address in several places"), tx("the address fits places far apart")],
  other: [tx("Other"), tx("the answer is weak for another reason")],
};

function reasonChips(list, redraw) {
  const counts = new Map();
  for (const r of list) for (const k of r.reasons ?? []) counts.set(k, (counts.get(k) ?? 0) + 1);
  const box = Object.assign(document.createElement("div"), { className: "rv-reasons" });
  if (!counts.size) return box;
  const chip = (key, label, n, tip) => {
    const b = Object.assign(document.createElement("button"), { type: "button", className: `tab${rv.reason === key ? " on" : ""}`, textContent: `${label} ${n.toLocaleString(LOCALE)}` });
    if (tip) b.title = tip;
    b.onclick = () => { rv.reason = key; redraw(); };
    return b;
  };
  const order = Object.keys(REASONS);
  const kinds = [...counts].sort((a, b) => b[1] - a[1] || order.indexOf(a[0]) - order.indexOf(b[0]));
  box.append(chip(null, tx("All"), list.length), ...kinds.map(([k, n]) => chip(k, REASONS[k]?.[0] ?? k, n, REASONS[k]?.[1])));
  if (rv.reason) box.append(Object.assign(document.createElement("p"), { className: "note", textContent: `${(REASONS[rv.reason]?.[1] ?? "").replace(/^./, (c) => c.toUpperCase())}. ${tx("A row may have more than one reason.")}` }));
  return box;
}

async function applyChoices() {
  const choices = rv.rows.map((r) => ({ row: r.row, rank: rv.picks[r.row] ?? null }));
  fail("rv", "");
  rvDraw(tx("Putting your choices into the answer…"), "", [], []);
  try {
    const a = await invoke("review_apply", { key: state.job.key, choices });
    state.applied[state.job.key] = a;
    // the run's counts changed with the choices: read them again, for the result and the list
    await refresh();
    state.job = state.ov.jobs.find((x) => x.key === state.job.key) ?? state.job;
    const name = a.output.split(/[\\/]/).pop();
    rvDraw(tx("Your choices are in the answer"), tx("{name} is updated. The column gp_review says what happened to each row.", { name }),
      [[true, tn(a.chosen, "{n} row with the place you picked", "{n} rows with the place you picked")], [true, tn(a.not_found, "{n} row marked not here — its cells are left empty", "{n} rows marked not here — their cells are left empty")],
        ...(a.unreviewed ? [[true, tn(a.unreviewed, "{n} row kept as it was", "{n} rows kept as they were")]] : [])],
      [button(tx("Open the result"), () => openOutput(state.job.key)), button(`${tx("See the result")} →`, toResult, true)]);
  } catch (e) {
    showRows(rv.rows);
    fail("rv", tx("The choices could not be applied"), String(e).replace(/^other:/, ""));
  }
}
$("key-check").onclick = () => checkKey($("key-input").value);
$("key-input").onkeydown = (e) => { if (e.key === "Enter") checkKey($("key-input").value); };
$("key-recheck").onclick = () => checkKey(null);
$("key-forget").onclick = async () => {
  state.sub = await invoke("forget_subscription");
  await refresh();
  drawKey();
};
$("see-plans").onclick = seePlans;

// ---------------- wiring ----------------

$("choose").onclick = (e) => { e.stopPropagation(); chooseTable(); };
$("drop").onclick = chooseTable;
$("layout-header").onchange = (e) => readAs({ header: e.target.checked });
$("layout-split").onchange = (e) => readAs({ list: e.target.value === "list" });

// ---------------- a list pasted instead of a file ----------------

function drawPaste() {
  const k = $("paste-text").value.split("\n").filter((l) => l.trim()).length;
  $("paste-note").textContent = k ? tn(k, "{n} line", "{n} lines") : "";
  $("paste-next").disabled = !k;
  $("paste-try").hidden = !!k;
}

/** The addresses Tab fills in: of a country on this computer, so that the rest of the way is ready; else of Serbia, the
 *  smallest file to take. */
const pasteExample = { code: "rs", text: "" };
async function offerExample() {
  const here = state.ov.countries.filter(isHere), c = here.find((x) => x.code === localStorage.getItem("look-country")) ?? here[0] ?? country("rs");
  const list = await examplesOf(c.code);
  Object.assign(pasteExample, { code: c.code, text: list.join("\n") });
  $("paste-what").textContent = tx("{n} addresses of {name}, one of them invented, to see every kind of answer", { n: list.length, name: c.name });
  $("paste-text").placeholder = list.slice(0, 3).join("\n");
}
const fillExample = () => { $("paste-text").value = pasteExample.text; drawPaste(); $("paste-text").focus(); };
function openPaste(text) {
  if (text !== undefined) $("paste-text").value = text;
  $("paste-err").hidden = true;
  drawPaste();
  show("s-paste");
  offerExample();
  $("paste-text").focus();
}
$("paste-open").onclick = () => openPaste();
$("paste-text").oninput = drawPaste;
onTab($("paste-text"), fillExample);
$("paste-tab").onclick = fillExample;
$("paste-tab").textContent = KEY;
if (TOUCH) $("paste-press").textContent = tx("Tap");
$("paste-back").onclick = () => startNew();
$("paste-next").onclick = async () => {
  $("paste-err").hidden = true;
  const path = await T.dialog.save({ title: tx("Where to keep the list"), defaultPath: "addresses.csv", filters: [{ name: "CSV", extensions: ["csv"] }] });
  if (!path) return;
  try {
    const layout = await invoke("save_pasted", { path, text: $("paste-text").value });
    state.code = $("paste-text").value === pasteExample.text ? pasteExample.code : null;
    await openTable(path, null, layout);
    $("paste-text").value = "";
  } catch (e) {
    $("paste-err-text").textContent = tErr(String(e));
    $("paste-err").hidden = false;
  }
};
// ⌘V on the first screen is a paste of a list, with no press before it
document.addEventListener("paste", (e) => {
  const text = e.clipboardData?.getData("text/plain");
  if (state.screen !== "s-start" || state.running || !text?.trim()) return;
  e.preventDefault();
  openPaste(text);
});
const startNew = async () => {
  if (state.running) { state.cur = "new"; show("s-run"); return; }
  state.cur = null; state.changing = null; state.cancelled = false; fail("start", ""); await refresh(); show("s-start");
};
$("nav-new").onclick = startNew;
$("nav-look").onclick = openLook;
// on a phone the panel is a drawer; the two ways to start stay in sight above the work, as on the live demo
$("q-new").onclick = startNew;
$("q-look").onclick = () => openLook();
$("look-get").onclick = () => openCountries(false);
$("look-country").addEventListener("change", () => fail("take", ""));
wireLook();
$("an-map").onclick = () => openMap(state.job);
$("nav-countries").onclick = () => openCountries(false);
$("nav-account").onclick = () => openAccount(false);
/** What the program does that a page cannot. */
function openDesktop() {
  state.backTo = null;
  show("s-desktop");
}
$("nav-desktop").onclick = openDesktop;
$("cl-disk").onclick = fromDisk;
$("cl-free-link").onclick = () => openAccount(false);
$("stopped-continue").onclick = () => resume(state.job);
$("stopped-discard").onclick = async () => { await invoke("discard_job", { key: state.job.key }); startNew(); };
$("sheet").onchange = (e) => openTable(state.opened.table.path, e.target.value);
$("other-country").onclick = () => { $("country-list").hidden = !$("country-list").hidden; };
$("from-disk").onclick = fromDisk;
$("country-back").onclick = startNew;
$("country-next").onclick = () => { drawColumns(); show("s-columns"); trial(); };
$("columns-back").onclick = () => { drawCountry(); show("s-country"); };
$("columns-next").onclick = () => (state.points || PAGE ? run() : openExtras("s-columns"));
$("extras-back").onclick = () => {
  const back = state.extrasBack;
  if (back === "s-columns" && state.opened) { drawColumns(); show("s-columns"); trial(); }
  else if (back === "s-result" && state.job) openResult(state.job);
  else if (back === "s-country" && state.opened) { drawCountry(); show("s-country"); }
  else if (back) show(back);
  else startNew();
};
$("pause").onclick = () => { $("pause").disabled = true; $("run-status").textContent = tx("Pausing after this part…"); invoke("stop_run", { cancel: false }); };
$("cancel").onclick = () => { $("cancel").disabled = true; state.cancelRequested = true; $("run-status").textContent = tx("Cancelling…"); invoke("stop_run", { cancel: true }); };
/** The program opens the answer file itself; a refusal is said, not swallowed. */
async function openOutput(key) {
  $("open-err").hidden = true;
  try { await invoke("open_output", { key }); } catch (e) { $("open-err").textContent = tErr(String(e).replace(/^other:/, "")); $("open-err").hidden = false; }
}
$("open-result").onclick = () => openOutput(state.job.key);
$("map-result").onclick = () => openMap(state.job);
$("analyse-result").onclick = () => openAnalysis(state.job);
$("compare-result").onclick = () => withPro("compare-result", openChanges);
wireCompare();
// the page about the health of the table: duplicates, rows without an answer and why, verdicts (gridpin-pro audit)
$("report-result").onclick = () => withPro("report-result", async (job) => {
  const b = $("report-result");
  b.disabled = true;
  b.textContent = tx("Writing the report…");
  try {
    await invoke("table_report", { key: job.key, picture: await mapPicture(invoke, job) });
  } catch (e) {
    $("open-err").textContent = tErr(String(e).replace(/^other:/, ""));
    $("open-err").hidden = false;
  }
  drawProButtons();
});
wireAnalysis();
wireMap();
$("reveal-result").onclick = () => T.opener.revealItemInDir(state.job.output).catch((e) => { $("open-err").textContent = String(e); $("open-err").hidden = false; });
$("another").onclick = startNew;
$("again").onclick = () => state.job && again(state.job);
$("tab-check").onclick = () => result("check");
$("tab-none").onclick = () => result("none");
function tellUpdate(title, text, buttons = [], calm = false) {
  $("update").hidden = false;
  $("update").classList.toggle("calm", calm);
  $("update-title").textContent = title;
  $("update-text").textContent = text;
  $("update-buttons").replaceChildren(...buttons, button(tx("Close"), () => { $("update").hidden = true; }));
}

const day = (iso) => new Date(`${iso}T00:00:00Z`).toLocaleDateString(LANG === "en" ? "en-GB" : LOCALE, { day: "numeric", month: "long", year: "numeric", timeZone: "UTC" });

async function checkUpdates() {
  tellUpdate(tx("Checking for updates…"), tx("Asking GitHub and gridpin.dev: you pressed Check for updates."), [], true);
  let u;
  try {
    u = await invoke("check_updates");
    // with a subscription the same press asks for its files too: new editions and the data layers of each country
    if (state.sub?.key) {
      try { state.sub = await invoke("check_key", { key: null }); } catch (_) { /* the subscription screen says why */ }
      if (state.screen === "s-countries") drawCountries();
    }
    $("updates-small").textContent = tx("Checked at {time}", { time: new Date().toLocaleTimeString(LOCALE, { hour: "2-digit", minute: "2-digit" }) });
  } catch (e) {
    tellUpdate(tx("Could not check for updates"), tErr(String(e)));
    return;
  }
  if (!u.newer) {
    localStorage.setItem("free-checked", `${state.ov.release} ${new Date().toISOString().slice(0, 7).replace("-", ".")}`);
    await refresh();
  }
  if (u.newer) {
    tellUpdate(tx("GridPin Desktop {v} is out", { v: u.newest.replace(/^v/, "") }), tx("This program is {v}.", { v: u.this }),
      [button(tx("Get the new version"), () => T.opener.openUrl("https://gridpin.dev/from/desktop/try"), true)]);
  } else if (u.paid.length) {
    const edition = (l) => (/^\d{4}\.\d{2}/.test(l) ? monthOf(`${l.slice(0, 4)}-${l.slice(5, 7)}-01`) : l);
    const lines = u.paid.map((p) => `${p.name}: ${tx("the paid {month} edition (addresses of {paid}); your free file has addresses of {yours}", { month: edition(p.label), paid: day(p.paid), yours: day(p.yours) })}`).join(" · ");
    tellUpdate(tx("Your free files are the newest free ones. Fresher addresses are in the paid plans"), lines,
      [button(tx("See paid plans"), () => T.opener.openUrl("https://gridpin.dev/from/desktop/buy"), true)]);
  } else {
    tellUpdate(tx("You have the newest data"), u.editions ? tx("GridPin Desktop {v} is the newest version, and there is no fresher paid data for your countries.", { v: u.this })
      : tx("GridPin Desktop {v} is the newest version.", { v: u.this }), [], true);
  }
}

$("nav-updates").onclick = checkUpdates;
// ---------------- help: part of the program, opens without the internet ----------------

function openHelp(topic) {
  const at = TOPICS.find((t) => t.id === topic) ?? TOPICS[0];
  $("help-nav").replaceChildren(...TOPICS.map((t) => {
    const b = Object.assign(document.createElement("button"), { textContent: t.title, className: t === at ? "on" : "" });
    b.onclick = () => openHelp(t.id);
    return b;
  }));
  // the texts are the program's own constants (help.js), never a file name or a cell of a table
  $("help-body").innerHTML = `<h4>${at.title}</h4>${at.body}`;
  state.helpTopic = at.id;
  show("s-help");
  $("s-help").querySelector(".work").scrollTop = 0;
}
/** Help opens on the topic of the step on screen. */
const helpHere = () => openHelp(state.screen === "s-help" ? state.helpTopic : STEP_TOPIC[state.stage] ?? ({ "s-key": "plans", "s-look": "look" }[state.screen] ?? "what"));
$("nav-help").onclick = helpHere;
$("extras-help").onclick = () => openHelp(subscribed() ? "layers" : "plans");
document.addEventListener("keydown", (e) => {
  if ((e.metaKey || e.ctrlKey) && e.key === "?" ) { e.preventDefault(); helpHere(); }
});

// ---------------- the theme: as the system, light or dark ----------------

const darkQuery = matchMedia("(prefers-color-scheme: dark)");
const THEMES = [["system", "◐", tx("System")], ["light", "☀", tx("Light")], ["dark", "☾", tx("Dark")]];
function applyTheme() {
  const choice = localStorage.getItem("theme") || "system";
  const dark = choice === "dark" || (choice === "system" && darkQuery.matches);
  document.documentElement.dataset.theme = dark ? "dark" : "light";
  const [, icon, word] = THEMES.find(([k]) => k === choice);
  $("nav-theme").textContent = `${icon} ${word}`;
  $("nav-theme").title = `${tx("Theme: {word}", { word })}${choice === "system" ? ` (${PAGE ? tx("as your computer is set") : tx("as macOS is set")})` : ""}. ${tx("Click for the next one.")}`;
  // the title bar of the window follows too; "system" gives it back to macOS
  window.__TAURI__?.window?.getCurrentWindow?.().setTheme?.(choice === "system" ? null : choice).catch?.(() => {});
}
$("nav-theme").onclick = () => {
  const i = THEMES.findIndex(([k]) => k === (localStorage.getItem("theme") || "system"));
  localStorage.setItem("theme", THEMES[(i + 1) % THEMES.length][0]);
  applyTheme();
};
darkQuery.addEventListener("change", applyTheme);
applyTheme();
// ---------------- the language of the screens ----------------

/** The language beside the theme: a choice is kept, and the screens are drawn again in it. */
function drawLang() {
  const sel = $("nav-lang");
  sel.replaceChildren(...Object.entries(LANGS).map(([k, w]) => new Option(w, k, false, k === LANG)));
  sel.onchange = () => {
    // the page keeps its tables in memory only: a new language loads it again, and they would be gone
    if (PAGE && state.ov?.jobs.length && !confirm(tx("The page loads again in the new language, and the tables on it are forgotten. Download what you need first. Change the language?"))) {
      sel.value = LANG;
      return;
    }
    localStorage.setItem("lang", sel.value);
    location.reload();
  };
}
drawLang();
$("nav-back").onclick = () => step(-1);
$("nav-fwd").onclick = () => step(1);
document.addEventListener("keydown", (e) => {
  if (!(e.metaKey || e.ctrlKey) || e.target.closest("input, textarea, select")) return;
  if (e.key === "[") { e.preventDefault(); step(-1); }
  if (e.key === "]") { e.preventDefault(); step(1); }
});
$("old-check").onclick = checkUpdates;

T.webview.getCurrentWebview().onDragDropEvent((e) => {
  const drop = $("drop");
  if (e.payload.type === "over" || e.payload.type === "enter") drop.classList.add("over");
  else drop.classList.remove("over");
  // a file dropped anywhere opens as a new table; while a table is geocoded, nothing new starts
  if (e.payload.type === "drop" && e.payload.paths?.length && !state.running) openTable(e.payload.paths[0]);
});

if (PAGE) {
  // on a phone the panel is a drawer: ☰ opens it, a press on a step or beside it closes it
  $("menu").onclick = (e) => { e.stopPropagation(); document.body.classList.toggle("open"); };
  document.addEventListener("click", (e) => { if (!e.target.closest(".side") || e.target.closest(".side button:not(.table)")) document.body.classList.remove("open"); });
}

// the window and the page open on the map, as the live demo does; New table is the first button of the panel
Promise.all([refresh(), readLayers()]).then(openLook);
