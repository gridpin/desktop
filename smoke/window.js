// Runs inside the window of a trial build and goes through it the way a person does: a pasted list, a country file to
// download, the columns, the run, the result, the map, the analysis, one address, the country removed. smoke/run.mjs
// puts this file into a copy of the screens, so the released program never carries it.

const HOME = "http://127.0.0.1:4599";
const $ = (id) => document.getElementById(id);
const tell = async (what, body = {}) => (await fetch(`${HOME}/${what}`, { method: "POST", body: JSON.stringify(body) })).json();
const pause = (ms) => new Promise((r) => setTimeout(r, ms));

const trouble = [];
addEventListener("error", (e) => trouble.push(`${e.message} (${e.filename}:${e.lineno})`));
addEventListener("unhandledrejection", (e) => trouble.push(`unhandled: ${e.reason}`));

const seen = (el) => !!el && !!el.offsetParent;
const errors = () => [...document.querySelectorAll(".err")].filter(seen).map((e) => e.innerText.trim()).filter(Boolean);

/** Wait until `ready` is true; a message of an error on the screen ends the wait at once. */
async function until(what, ready, seconds = 30) {
  for (const end = Date.now() + seconds * 1000; Date.now() < end; await pause(100)) {
    const r = ready();
    if (r) return r;
    if (errors().length) throw new Error(`${what}: the window says “${errors().join(" | ")}”`);
  }
  throw new Error(`${what}: not seen in ${seconds} s`);
}

const screen = (id) => until(`the screen ${id}`, () => seen($(id)));
const word = (box, text) => [...box.querySelectorAll("button, a")].find((b) => seen(b) && b.textContent.trim() === text);
async function press(el, what) {
  if (!seen(el) || el.disabled) throw new Error(`${what}: the button cannot be pressed`);
  el.click();
}
/** A picture of the screen when it has settled. */
async function picture(name) {
  await pause(700);
  await tell("picture", { name });
}

async function walk({ list, version }) {
  await screen("s-look");
  await picture("first");
  await press($("nav-new"), "New table");
  await screen("s-start");
  await picture("start");

  // a pasted list; the only thing not done by the window itself is the system's own “save” dialog
  window.__TAURI__.dialog.save = async () => list;
  await press($("paste-open"), "Or paste a list");
  await screen("s-paste");
  await until("the example", () => $("paste-what").textContent);
  await press($("paste-tab"), "Tab");
  const rows = $("paste-text").value.split("\n").length;
  await picture("paste");
  await press($("paste-next"), "Next");

  await screen("s-country");
  await press(await until("Download", () => word($("pick-buttons"), "Download")), "Download");
  await until("the progress of the download", () => seen($("pick-progress")));
  await picture("download");
  await until("the country file", () => $("pick-note").textContent.includes("✓"), 300);
  if (seen($("old-banner"))) throw new Error(`a file just downloaded is called old: “${$("old-text").textContent}”`);
  await picture("country");
  await press($("country-next"), "Continue");

  await screen("s-columns");
  await until("the first answers", () => /\bFound\b/.test($("trial").innerText), 60);
  await picture("columns");
  await press($("columns-next"), "Continue");
  await screen("s-extras");
  await picture("extras");
  await press(await until("the button that starts the run", () => $("extras-foot").querySelector("button.main")), "Geocode");

  await screen("s-result");
  const counts = Object.fromEntries(["found", "check", "none"].map((k) => [k, Number($(`t-${k}`).textContent.replace(/\D/g, ""))]));
  await picture("result");
  if (counts.found + counts.check + counts.none !== rows || counts.found < rows / 2 || !counts.none)
    throw new Error(`the result does not add up: ${JSON.stringify(counts)} of ${rows}`);

  await press($("map-result"), "Map");
  await screen("s-map");
  await until("the map", () => seen($("map-scale")));
  await pause(2500);
  await picture("map");
  await press($("nav-back"), "Back");
  await screen("s-result");
  await press($("analyse-result"), "Analysis");
  await screen("s-analysis");
  await until("the rows of the answer file", () => $("an-table").querySelectorAll("tr").length > rows);
  await picture("analysis");

  await press($("nav-look"), "Look up an address");
  await screen("s-look");
  $("look-country").value = "rs";
  $("look-country").dispatchEvent(new Event("change", { bubbles: true }));
  $("look-text").value = "Knez Mihailova 5, Beograd";
  $("look-text").dispatchEvent(new Event("input", { bubbles: true }));
  await press($("look-go"), "Find");
  await until("the point of the address", () => $("look-host").innerText.includes("44.8154"));
  await pause(2500);
  await picture("look-up");

  await press($("nav-countries"), "Countries");
  await screen("s-countries");
  await press(await until("Remove", () => word($("s-countries"), "Remove")), "Remove");
  await press(await until("the question", () => word($("s-countries").querySelector(".confirm"), "Remove")), "Remove, yes");
  await until("the country gone", () => !word($("s-countries"), "Remove"));
  await picture("countries");
  return { rows, counts, version };
}

const job = await tell("begin", { agent: navigator.userAgent });
try {
  const done = await walk(job);
  if (trouble.length) throw new Error(trouble.join("\n"));
  await tell("end", { ok: true, ...done });
} catch (e) {
  await picture("stopped").catch(() => {});
  await tell("end", { ok: false, error: String(e?.message ?? e), trouble, screen: document.querySelector(".screen:not([hidden])")?.id, text: document.body.innerText.slice(0, 3000) });
}
