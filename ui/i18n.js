// The language of the screens. Every phrase is written in English where it is used and looked up here; a phrase
// without a translation stays English. The translations are in words/de.js, words/es.js and words/fr.js, keyed by the
// English phrase; test/words.test.mjs checks that every phrase the screens can show has all three.
//
// A phrase may carry {name} places: tx("{n} rows in {file}", { n, file }). Messages that come from the program
// (src-tauri) or the page (backend.js) are English sentences with the same {1}, {2} places; tErr finds them.

import DE from "./words/de.js";
import ES from "./words/es.js";
import FR from "./words/fr.js";

/** The languages a person can choose, each in its own words. */
export const LANGS = { en: "English", de: "Deutsch", es: "Español", fr: "Français" };
const DICTS = { en: {}, de: DE, es: ES, fr: FR };
const LOCALES = { en: "en-US", de: "de-DE", es: "es-ES", fr: "fr-FR" };

/** The chosen language; without a choice, the first language of the system the screens know; English otherwise. */
export function pickLang(saved, wanted) {
  if (saved && DICTS[saved]) return saved;
  for (const l of wanted ?? []) {
    const c = String(l).slice(0, 2).toLowerCase();
    if (DICTS[c]) return c;
  }
  return "en";
}

const saved = (() => { try { return globalThis.localStorage?.getItem("lang"); } catch { return null; } })();
const nav = globalThis.navigator;
export const LANG = pickLang(saved, nav?.languages?.length ? nav.languages : nav?.language ? [nav.language] : []);
/** The locale for numbers and dates. */
export const LOCALE = LOCALES[LANG];
let D = DICTS[LANG];

/** The name of a country in the language of the screens, as the system knows it; the English name otherwise. */
export function countryName(code, english) {
  if (D === DICTS.en) return english;
  try { return new Intl.DisplayNames([LOCALE], { type: "region" }).of(String(code).toUpperCase()) || english; } catch { return english; }
}

/** For tests: the screens in another language. */
export function useLang(lang) { D = DICTS[lang] ?? {}; }

const fill = (s, v) => (v ? s.replace(/\{(\w+)\}/g, (m, k) => (k in v ? String(v[k]) : m)) : s);

/** The phrase in the language of the screens, with its places filled. */
export function tx(s, v) {
  globalThis.__gridpinPhrases?.add(s); // test/words.mjs: the phrases help.js builds as it loads
  return fill(D[s] ?? s, v);
}

/** A phrase about a number: `one` for one thing, `many` otherwise, as the language counts. The number is {n}. */
export function tn(count, one, many, v) {
  const kind = new Intl.PluralRules(LOCALES[LANG]).select(count);
  return tx(kind === "one" ? one : many, { n: Number(count).toLocaleString(LOCALE), ...v });
}

let patterns = null;
const escape = (s) => s.replace(/[.*+?^$()|[\]\\]/g, "\\$&");

/** A message of the program or the page in the language of the screens. Known sentences are translated whole,
 *  with their {1}, {2} places carried over; a chain "first: second" part by part; anything else stays as it came. */
export function tErr(message) {
  const s = String(message ?? "");
  if (D === DICTS.en || !s) return s;
  if (D[s]) return D[s];
  patterns ??= Object.keys(D).filter((k) => /\{\d+\}/.test(k)).map((k) => {
    const names = [];
    const re = escape(k).replace(/\\?\{(\d+)\\?\}/g, (_, i) => { names.push(i); return "(.+?)"; });
    return [new RegExp(`^${re}$`, "s"), names, k];
  });
  for (const [re, names, k] of patterns) {
    const m = s.match(re);
    if (m) return D[k].replace(/\{(\d+)\}/g, (all, i) => { const at = names.indexOf(i); return at >= 0 ? m[at + 1] : all; });
  }
  const parts = s.split(": ");
  if (parts.length > 1) return parts.map((p) => tErr(p)).join(": ");
  return s;
}

/** The written page in the language of the screens: an element marked data-t is looked up whole by its inner markup,
 *  any other text and the words a button says to a screen reader one by one. */
export function translatePage(root = globalThis.document) {
  if (!root || D === DICTS.en) return;
  for (const el of root.querySelectorAll("[data-t]")) {
    const key = el.innerHTML.replace(/\s+/g, " ").trim();
    if (D[key]) el.innerHTML = D[key];
  }
  for (const el of root.querySelectorAll("[title],[aria-label],[placeholder]")) {
    for (const a of ["title", "aria-label", "placeholder"]) {
      const v = el.getAttribute(a);
      if (v && D[v]) el.setAttribute(a, D[v]);
    }
  }
  const walk = root.createTreeWalker(root.body, 4 /* text */);
  const nodes = [];
  while (walk.nextNode()) nodes.push(walk.currentNode);
  for (const node of nodes) {
    if (node.parentElement?.closest("[data-t],script,style")) continue;
    const key = node.nodeValue.replace(/\s+/g, " ").trim();
    if (key && D[key]) node.nodeValue = node.nodeValue.replace(/\S[\s\S]*\S|\S/, D[key]);
  }
  root.documentElement.lang = LANG;
}
