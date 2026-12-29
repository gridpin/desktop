// The words of a change: every kind the program counts has its button, and a row says what differs.
import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { changeWords, KINDS_OF_CHANGE } from "../ui/compare.js";

test("every kind of change the program counts has its words", () => {
  const rust = readFileSync(new URL("../src-tauri/src/compare.rs", import.meta.url), "utf8");
  const s = rust.slice(rust.indexOf("pub struct Summary"), rust.indexOf("pub struct Made"));
  const counted = [...s.matchAll(/pub (\w+): usize/g)].map((m) => m[1]).filter((k) => !["both", "same"].includes(k));
  assert.deepEqual(new Set(Object.keys(KINDS_OF_CHANGE)), new Set(counted));
});

test("a change is said in the cell of its row", () => {
  assert.equal(changeWords({ kind: "moved", metres: 412.4, fields: [] }), "Moved 412 m");
  assert.equal(changeWords({ kind: "moved", metres: 15230, fields: [] }), "Moved 15.2 km");
  assert.equal(changeWords({ kind: "new", metres: null, fields: [] }), "New row");
  assert.equal(changeWords({ kind: "gone", metres: null, fields: [] }), "Row gone");
  assert.equal(changeWords({ kind: "field", metres: 12, fields: ["gp_precision", "gp_housenumber", "gp_match_level"] }), "How exact it is, house number");
});
