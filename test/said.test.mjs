// The tip over a column GridPin added says in words what it holds: the nearest place gives two
// columns, its name and its distance in metres, for any kind the layers hold; the person's own columns get no tip.
import { test } from "node:test";
import assert from "node:assert/strict";
import { said } from "../ui/analysis.js";

test("a column GridPin added is said in words, the person's own column is not", () => {
  assert.equal(said("gp_near_school_m"), "Distance to the nearest school, metres");
  assert.equal(said("gp_near_school"), "Name of the nearest school");
  assert.equal(said("gp_near_pharmacy_and_drug_store_m"), "Distance to the nearest pharmacy and drug store, metres");
  assert.equal(said("gp_use"), "Home or business");
  assert.equal(said("Name"), "");
  assert.equal(said(""), "");
});
