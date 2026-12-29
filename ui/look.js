// One address or one point, asked without a table, and the examples that Tab fills in: a person tries
// the program without inventing addresses.

import { askAt, openLook, pointOf, showPlaces } from "./map.js";
import { HERE, KEY, TOUCH } from "./page.js";
import { tErr, tx } from "./i18n.js";

const $ = (id) => document.getElementById(id);
const L = { code: null, at: 0, last: {}, invoke: null, examples: null, here: new Set(), names: {}, asked: null, offerOf: null, offer: null };

/** The examples of a country, the Serbian ones for a country without its own. */
export async function examplesOf(code) {
  L.examples ??= await fetch("examples.json").then((r) => r.json());
  return L.examples[code] ?? L.examples.rs;
}

/** What Tab offers in the one line: the first examples, then the one that needs a check. */
export const offers = (all) => [...all.slice(0, 3), all[8]].filter(Boolean);

/** Tab on an empty field fills the example in; a field with a text keeps the usual Tab. */
export function onTab(field, fill) {
  field.addEventListener("keydown", (e) => {
    if (e.key !== "Tab" || e.shiftKey || e.metaKey || e.ctrlKey || e.altKey || field.value.trim()) return;
    e.preventDefault();
    fill();
  });
}

let list = [];
function hint(text) {
  const q = $("look-text"), empty = !q.value;
  q.placeholder = list[L.at] ?? "";
  $("look-tab").hidden = !empty;
  $("look-hint").textContent = text ?? (empty ? (TOUCH ? tx("Tap Example to fill in an address, then Find. Or tap any place on the map.") : tx("Press Tab to fill in the example, then Enter. Or press any place on the map.")) : (TOUCH ? tx("Clear the line to see another example.") : tx("Esc clears the line and offers another example.")));
}
const fill = () => { $("look-text").value = list[L.at] ?? ""; hint(); $("look-text").focus(); };

async function find() {
  const text = $("look-text").value.trim(), code = L.code;
  if (!text) return;
  const pt = pointOf(text);
  L.last[code] = text;
  if (!L.here.has(code)) { // the line is kept: it is answered as soon as the file is here
    L.asked = code;
    hint(L.offerOf(code).big ? undefined : tx("{name} is not {here} yet, and the answers come from its file.", { name: L.names[code], here: HERE }));
    return L.offer(code, true);
  }
  if (pt) return askAt(...pt, true);
  hint(tx("Looking…"));
  try {
    const hits = await L.invoke("look_address", { code, text });
    if (code !== L.code || $("look-text").value.trim() !== text) return;
    // a point of this country is an example too, once one is known
    if (hits[0] && !list.some(pointOf)) list.push(`${hits[0].lat.toFixed(5)}, ${hits[0].lon.toFixed(5)}`);
    showPlaces(hits);
    hint();
  } catch (e) { hint(tErr(String(e))); }
}

async function choose(code) {
  L.code = code;
  L.at = 0;
  localStorage.setItem("look-country", code);
  const all = await examplesOf(code);
  if (code !== L.code) return;
  list = offers(all);
  $("look-text").value = L.last[code] ?? "";
  hint();
  const here = L.here.has(code);
  $("look-err").hidden = true;
  const o = here ? null : L.offerOf(code);
  const missing = o && { word: o.word, get: o.get, text: `${tx("Roads and cities are drawn without it, the answers come from it.")} ${o.note}` };
  L.offer(here ? null : code, L.asked === code || o?.big);
  const ready = openLook(L.invoke, code, $("look-host"), (lat, lon) => {
    $("look-text").value = L.last[code] = `${lat.toFixed(6)}, ${lon.toFixed(6)}`;
    hint();
  }, missing);
  if (L.last[code] && here) find();
  const ok = await ready;
  if (code !== L.code) return;
  if (!here) $("look-err").hidden = ok || !!o.big; // without even the lines, the old word: take a file first
  else if (!ok) hint(tx("The file of this country cannot be read any more."));
}

// The country a person most likely lives in, by the time zone of the computer; the first in the list when none fits.
const ZONES = [["America/Sao_Paulo", "br"], ["America/Mexico_City", "mx"], ["America/Toronto", "ca"], ["America/Vancouver", "ca"],
  ["America/Edmonton", "ca"], ["America/Winnipeg", "ca"], ["America/Halifax", "ca"], ["America/", "us"], ["Pacific/Honolulu", "us"],
  ["Australia/", "au"], ["Pacific/Auckland", "nz"], ["Europe/Belgrade", "rs"], ["Europe/Berlin", "de"], ["Europe/Madrid", "es"],
  ["Europe/Paris", "fr"], ["Europe/Rome", "it"], ["Europe/Amsterdam", "nl"], ["Europe/Warsaw", "pl"], ["Europe/Prague", "cz"],
  ["Europe/Brussels", "be"], ["Europe/Lisbon", "pt"], ["Europe/Copenhagen", "dk"], ["Europe/Helsinki", "fi"], ["Europe/Mariehamn", "fi"], ["Europe/Zurich", "ch"], ["Europe/Oslo", "no"], ["Europe/Vienna", "at"]];
export function likely(zone, codes) {
  const hit = ZONES.find(([z]) => zone?.startsWith(z) && (z.endsWith("/") || zone === z));
  return hit && codes.includes(hit[1]) ? hit[1] : codes[0];
}

/** Open the screen: the country asked last, or the first one on this computer. With no country here yet, every country
 *  is offered, the likely one first shown: its roads and cities are drawn, and the answers wait for its file. `offerOf`
 *  says what a press on the button takes, `offer` draws that button, or the download, under the line. */
export function openLookUp(invoke, countries, all, offerOf, offer) {
  Object.assign(L, { invoke, offerOf, offer, names: Object.fromEntries(all.map((c) => [c.code, c.name])) });
  L.here = new Set(countries.map((c) => c.code));
  if (!countries.length) countries = all;
  const have = countries.length > 0;
  $("look-err").hidden = have;
  for (const id of ["look-ask", "look-hint", "look-host"]) $(id).hidden = !have;
  if (!have) return;
  const zone = Intl.DateTimeFormat().resolvedOptions().timeZone;
  const want = L.code ?? localStorage.getItem("look-country") ?? (L.here.size ? null : likely(zone, countries.map((c) => c.code)));
  const code = countries.some((c) => c.code === want) ? want : countries[0].code;
  $("look-country").replaceChildren(...countries.map((c) => Object.assign(document.createElement("option"), { value: c.code, textContent: c.name })));
  $("look-country").value = code;
  choose(code);
  $("look-text").focus();
}

/** What stands in the line now is what is asked when the screen is drawn again. */
export function keepLine() {
  const text = $("look-text").value.trim();
  if (text) L.last[L.code] = text; else delete L.last[L.code];
}

export function wireLook() {
  const q = $("look-text");
  onTab(q, fill);
  $("look-tab").onclick = fill;
  $("look-tab").textContent = KEY;
  q.oninput = () => hint();
  q.onkeydown = (e) => {
    if (e.key !== "Escape") return;
    e.preventDefault();
    if (q.value) { q.value = ""; delete L.last[L.code]; L.at = (L.at + 1) % Math.max(1, list.length); }
    hint();
  };
  $("look-ask").onsubmit = (e) => { e.preventDefault(); find(); };
  $("look-country").onchange = (e) => { choose(e.target.value); q.focus(); };
}
