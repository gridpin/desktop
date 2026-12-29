import test from "node:test";
import assert from "node:assert/strict";
import { pageList, PER_PAGE } from "../ui/pager.js";

test("the first two, the last two and the current with its neighbours, gaps as null", () => {
  assert.deepEqual(pageList(1, 71), [1, 2, null, 70, 71]);
  assert.deepEqual(pageList(35, 71), [1, 2, null, 34, 35, 36, null, 70, 71]);
  assert.deepEqual(pageList(71, 71), [1, 2, null, 70, 71]);
  assert.deepEqual(pageList(4, 71), [1, 2, 3, 4, 5, null, 70, 71], "a gap of one page shows the page");
  assert.deepEqual(pageList(1, 1), [1]);
  assert.deepEqual(pageList(2, 5), [1, 2, 3, 4, 5]);
  assert.equal(PER_PAGE, 20);
});

test("the window asks for pages of the same size it draws", async () => {
  const { readFileSync } = await import("node:fs");
  const rs = readFileSync(new URL("../src-tauri/src/lib.rs", import.meta.url), "utf8");
  assert.equal(Number(rs.match(/const PAGE: usize = (\d+);/)[1]), PER_PAGE);
});
