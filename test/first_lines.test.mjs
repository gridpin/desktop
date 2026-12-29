// The Country step prints the first two lines of the file as `head` would.
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

const app = readFileSync(new URL("../ui/app.js", import.meta.url), "utf8");
const firstLines = new Function(`${app.slice(app.indexOf("const WIDE = "), app.indexOf("/** The person says how the file is written"))}; return firstLines;`)();

// the same file as table.rs gives it when its first line is names and when it is a row
const file = (lines) => [true, false].map((header) => ({
  layout: { header },
  header: header ? lines[0] : lines[0].map((_, i) => `Column ${i + 1}`),
  first: header ? lines.slice(1) : lines,
}));

test("the same two lines of the file with the tick and without it, our own names never among them", () => {
  for (const t of file([["Knez Mihailova 5, Beograd"], ["Terazije 20, Beograd"], ["Nemanjina 4"]])) {
    assert.deepEqual(firstLines(t), ["Knez Mihailova 5, Beograd", "Terazije 20, Beograd"]);
  }
  for (const t of file([["id", "name", "city"], ["1042", "Ana", " Novi  Sad "], ["3", "Jo", "Niš"]])) {
    assert.deepEqual(firstLines(t), ["id   │ name │ city", "1042 │ Ana  │ Novi Sad"]);
  }
});

test("one line, a line shorter than the other, a long cell", () => {
  const [, one] = file([["Main 5, Boston"]]);
  assert.deepEqual(firstLines(one), ["Main 5, Boston"]);
  assert.deepEqual(firstLines({ layout: { header: false }, header: [], first: [["a"], ["b", "c"]] }), ["a │", "b │ c"]);
  const [cell] = firstLines({ layout: { header: false }, header: [], first: [["x".repeat(50), "y"]] });
  assert.equal(cell, `${"x".repeat(31)}… │ y`);
  // a list is one column: the address is read to its end
  assert.deepEqual(firstLines({ layout: { header: false }, header: [], first: [["x".repeat(50)]] }), ["x".repeat(50)]);
});
