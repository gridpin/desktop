// The words of the verdict and the answer columns. The answers themselves are made in src-tauri/src/table.rs; here are the
// verdict and the reason of one answer shown before a run, by the same rules: test/verdict.test.mjs and the Rust tests
// judge the same cases (verdict_cases.json), and the live demo's `verdict` and `check_reason` judge them too.
//
// The columns are those of `gridpin batch` in its order (GP_COLUMNS in gridpin/src/tabular.rs), then the verdict and why
// to check.

import { tx } from "./i18n.js";

export const GP_COLUMNS = ["gp_lat", "gp_lon", "gp_precision", "gp_confidence", "gp_weak", "gp_street", "gp_housenumber",
  "gp_postcode", "gp_commune", "gp_region", "gp_match_level", "gp_match_status"];
export const ADDED = [...GP_COLUMNS, "gp_verdict", "gp_reason"];

export const VERDICT_WORDS = { found: tx("Found"), check: tx("Check"), none: tx("Not found") };
const EXACT = ["house", "approximate", "interp"];

const flagsOf = (hit) => hit.flags || [];

export function verdict(hit) {
  if (!hit) return "none";
  if (hit.weak || flagsOf(hit).includes("ambiguous_far")) return "check";
  return EXACT.includes(hit.precision) ? "found" : "check";
}

/** How long is left, from seconds: "less than a minute left", "about 3 minutes left"; nothing when it is not known. */
export function timeLeft(seconds) {
  if (!Number.isFinite(seconds) || seconds < 0) return "";
  if (seconds <= 60) return ` · ${tx("less than a minute left")}`;
  return ` · ${tx("about {n} minutes left", { n: Math.ceil(seconds / 60) })}`;
}

export function checkReason(hit) {
  if (verdict(hit) !== "check") return "";
  if (hit.weak) return "a weak answer: the engine does not stand behind it";
  if (flagsOf(hit).includes("ambiguous_far")) return "streets of this name lie far apart: add the town";
  return {
    near: "the number asked is not in the file: this is the nearest house of the street",
    intersection: "a crossing of two streets, not a house",
    street: "only the street was found, not the house",
    city: "only the town was found",
  }[hit.precision] || "not an exact house";
}
