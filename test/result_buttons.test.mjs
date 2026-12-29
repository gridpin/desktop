// The report and the comparison are on the Result step for everyone: a press without a
// subscription says what it adds, the first press of a subscriber gets the tools.
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { tErr, tx } from "../ui/i18n.js";

const read = (p) => readFileSync(new URL(p, import.meta.url), "utf8");

test("the two buttons of the Pro tools are hidden for a table of coordinates only, and each goes through withPro", () => {
  const app = read("../ui/app.js"), page = read("../ui/index.html");
  for (const id of ["report-result", "compare-result"]) {
    assert.match(page, new RegExp(`<button class="btn" id="${id}" data-only="window">`));
    assert.ok(!app.includes(`$("${id}").hidden`), id);
    assert.ok(app.includes("$(id).hidden = !!state.job?.points;"), id);
    assert.ok(app.includes(`$("${id}").onclick = () => withPro("${id}", `), id);
  }
});

async function press({ sub, fails = false, leaves = false }) {
  const app = read("../ui/app.js");
  const body = app.slice(app.indexOf("async function withPro"), app.indexOf("async function result("));
  const said = [], els = {};
  const $ = (id) => (els[id] ??= { hidden: true });
  const state = { job: { key: "a" }, screen: "s-result", sub };
  const invoke = async (c) => {
    said.push(c);
    if (c === "pro_install" && fails) throw "limit:Try again tomorrow.";
    if (c === "pro_install" && leaves) state.screen = "s-start";
    return c === "subscription" ? { tools: true, pro: { installed: "0.1.4" } } : {};
  };
  const make = new Function("$", "state", "invoke", "subscribed", "openExtras", "openEula", "openResult", "drawProButtons", "PRO_BUTTONS", "tx", "tErr", `${body}; return withPro;`);
  const withPro = make($, state, invoke, () => !!state.sub?.tools, (b) => said.push(`extras ${b}`),
    (after) => { said.push("eula"); state.sub.pro.eula = null; return after(); }, () => said.push("result"), () => {}, [["report-result"], ["compare-result"]], tx, tErr);
  await withPro("report-result", (job) => said.push(`go ${job.key}`));
  await new Promise((r) => setTimeout(r, 5));
  return [said, els["open-err"]];
}

test("each state of the subscription leads to the report or to why not", async () => {
  assert.deepEqual((await press({ sub: null }))[0], ["extras s-result"]);
  assert.deepEqual((await press({ sub: { tools: true, pro: { installed: "0.1.4" } } }))[0], ["go a"]);
  assert.deepEqual((await press({ sub: { tools: true, pro: {} } }))[0], ["pro_install", "subscription", "go a"]);
  assert.deepEqual((await press({ sub: { tools: true, pro: { eula: "1.0" } } }))[0], ["eula", "result", "pro_install", "subscription", "go a"]);
  const [said, err] = await press({ sub: { tools: true, pro: {} }, fails: true });
  assert.deepEqual(said, ["pro_install"]);
  assert.ok(!err.hidden && err.textContent.includes("Try again tomorrow."));
  assert.deepEqual((await press({ sub: { tools: true, pro: {} }, leaves: true }))[0], ["pro_install", "subscription"]);
});
