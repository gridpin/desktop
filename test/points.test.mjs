// A table of coordinates: the columns of the points, their order, and what the window leaves out.
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { tn, tx } from "../ui/i18n.js";

const app = readFileSync(new URL("../ui/app.js", import.meta.url), "utf8");
const cut = (from, to) => app.slice(app.indexOf(from), app.indexOf(to, app.indexOf(from)));

function element(tag) {
  const e = { tag, className: "", kids: [], textContent: "", hidden: false, disabled: false,
    append: (...x) => e.kids.push(...x), replaceChildren: (...x) => { e.kids = x; },
    classList: { add: (c) => { e.className += ` ${c}`; } },
    querySelectorAll: () => e.kids.filter((k) => k.className?.split(" ").includes("chip")) };
  return e;
}

function columns(opened, state) {
  const els = {}, $ = (id) => (els[id] ??= element(id));
  Object.assign(state, { opened });
  const document = { createElement: element };
  const button = (textContent, onclick) => Object.assign(element("button"), { textContent, onclick, className: "btn" });
  const make = new Function("$", "state", "document", "button", "n", "NAME_HEADERS", "trial", "drawSide", "PAGE", "tx", "tn", "rows",
    `${cut("function drawWay()", "async function trial()")}; return drawColumns;`);
  make($, state, document, button, String, /^name$/i, () => {}, () => {}, false, tx, tn, (k) => tn(k, "{n} row", "{n} rows"))();
  return { els, chip: (i) => $("chips").querySelectorAll()[i], swap: () => $("chips").kids.find((k) => k.className.includes("btn")) };
}
const table = { header: ["name", "lat", "lon"], first: [], rows: 3, layout: { header: true } };
const said = (c) => c.kids.filter((k) => k.tag === "small").map((k) => k.textContent).join();

test("the first ticked column is the latitude, a swap exchanges them, a third starts over", () => {
  const state = { points: true, columns: [1, 2] };
  const w = columns({ table, points: true, point_columns: [1, 2], columns: [] }, state);
  assert.deepEqual([said(w.chip(0)), said(w.chip(1)), said(w.chip(2))], ["", "latitude", "longitude"]);
  assert.equal(w.els["columns-next"].textContent, "Find 3 addresses →");
  w.swap().onclick();
  assert.deepEqual(state.columns, [2, 1]);
  assert.deepEqual([said(w.chip(1)), said(w.chip(2))], ["longitude", "latitude"]);
  w.chip(0).onclick();
  assert.deepEqual(state.columns, [0]);
  assert.equal(w.swap(), undefined);
  w.chip(0).onclick();
  assert.equal(w.els["columns-next"].disabled, true);
});

test("the switch takes the columns of its direction", () => {
  const state = { points: false, columns: [0] };
  const w = columns({ table, points: false, point_columns: [1, 2], columns: [0] }, state);
  assert.equal(w.els["columns-next"].textContent, "Continue →");
  assert.equal(w.els["name-note"].hidden, false);
  w.els.way.kids[1].onclick();
  assert.deepEqual([state.points, state.columns], [true, [1, 2]]);
  assert.equal(w.els["name-note"].hidden, true);
  w.els.way.kids[0].onclick();
  assert.deepEqual([state.points, state.columns], [false, [0]]);
});

test("a table of coordinates has no Extras and no Review step, with a subscription too", () => {
  const steps = new Function("state", "subscribed", "PAGE", "tx", `${cut("function steps()", "function stepValue")}; return steps;`);
  const keys = (state, page = false) => steps(state, () => !page, page, tx)().map(([k]) => k);
  assert.deepEqual(keys({ cur: "new", points: true, wantReview: true }), ["table", "country", "columns", "run", "result", "map", "analysis"]);
  assert.deepEqual(keys({ cur: "a", job: { points: true, check: 4 }, points: false }), ["table", "country", "columns", "run", "result", "map", "analysis"]);
  assert.ok(keys({ cur: "a", job: { check: 4 }, points: true }).includes("review"));
  // the page in a browser names Review and Analysis, which the program does, and has no Extras
  assert.deepEqual(keys({ cur: "new", points: false }, true), ["table", "country", "columns", "run", "result", "map", "review", "analysis"]);
  assert.deepEqual(keys({ cur: "new", points: true }, true), ["table", "country", "columns", "run", "result", "map", "analysis"]);
});
