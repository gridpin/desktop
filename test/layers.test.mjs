// What the window says of the data layers of a country is what the inventory of the archives holds.
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { AREAS, areasOf, fitPicks, hasBuildings, layerWords, setLayers } from "../ui/layers.js";
import { said } from "../ui/analysis.js";

const read = (p) => readFileSync(new URL(p, import.meta.url), "utf8");
setLayers(JSON.parse(read("../ui/layers.json")));

test("the areas of the step are those the program knows, with the same columns, each said in words", () => {
  const rust = read("../src-tauri/src/extras.rs"), at = rust.slice(rust.indexOf("const AREAS"), rust.indexOf("impl Picks"));
  const theirs = [...at.matchAll(/\(\s*"(\w+)",\s*&\[([^\]]*)\]/g)].map((m) => [m[1], [...m[2].matchAll(/"(\w+)"/g)].map((x) => x[1])]);
  assert.deepEqual(AREAS.map(([k, , , c]) => [k, c]), theirs);
  for (const [, , , columns] of AREAS) for (const c of columns) assert.ok(said(c), c);
});

test("a country is offered what it has and nothing else", () => {
  assert.deepEqual(areasOf("us").map(([k]) => k), ["census", "cd", "town"]);
  assert.deepEqual(areasOf("au").map(([k]) => k), ["sa2"]);
  assert.deepEqual(areasOf("ca").map(([k]) => k), ["da"]);
  assert.deepEqual(areasOf("fr").map(([k]) => k), ["entities"]);
  assert.deepEqual(areasOf("es"), []);
  // buildings are Serbia's only: elsewhere gridpin-pro stops on "no buildings", so the tick must not go out
  const picks = () => ({ region: true, use: true, building: true, areas: ["census", "sa2"] });
  assert.ok(hasBuildings("rs") && !hasBuildings("us"));
  assert.deepEqual(fitPicks(picks(), "us"), { region: true, use: false, building: false, areas: ["census"] });
  assert.deepEqual(fitPicks(picks(), "rs"), { region: true, use: true, building: true, areas: [] });
});

test("the words of a country name its areas", () => {
  assert.match(layerWords("us"), /district and region, nearest of \d+ kinds of places, census tract, voting and school district, congressional district, inside a town or not/);
  assert.match(layerWords("au"), /SA2 statistical area/);
  assert.match(layerWords("rs"), /home or business, building/);
  assert.equal(layerWords("xx"), "");
});
