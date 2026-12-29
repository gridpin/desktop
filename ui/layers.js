// What the data layers of each country hold, and how the window says it. layers.json is the inventory of the archives: the window never offers a column its country has no data for.
import { LANG, tx } from "./i18n.js";

let contents = {};
export const readLayers = async () => { contents = await fetch("layers.json").then((r) => r.json()); };
export const setLayers = (c) => { contents = c; };

/** The areas and facts only some countries have: the word of the pick, its title, what it adds, its columns. */
export const AREAS = [
  ["census", tx("Census tract, voting and school district"), tx("Columns gp_tract, gp_vtd and gp_school_district, as the Census Bureau draws them. The voting district is empty for about 7 % of addresses; two school codes are the elementary and the secondary district; a point between two houses may fall into the neighbouring area."),
    ["gp_tract", "gp_vtd", "gp_school_district"], (c) => c.census],
  ["cd", tx("Congressional district"), tx("Column gp_congress_district, for the Congress sitting today: two digits of the state and two of the district."), ["gp_congress_district"], (c) => c.congress.length > 0],
  ["town", tx("Inside a town or not"), tx("Columns gp_muni_place_name and gp_muni_inside_incorporated: yes, no, or probably_yes and probably_no close to a boundary. The Census Bureau draws these boundaries for statistics, not as a legal answer."),
    ["gp_muni_place_name", "gp_muni_inside_incorporated"], (c) => c.municipal],
  ["sa2", tx("SA2 statistical area"), tx("Columns gp_sa2 and gp_sa2_name: the code and the name of the Statistical Area Level 2 of the Australian Bureau of Statistics."), ["gp_sa2", "gp_sa2_name"], (c) => c.areas.includes("sa2")],
  ["da", tx("Census dissemination area"), tx("Column gp_da: the code of the 2021 Census dissemination area of Statistics Canada."), ["gp_da"], (c) => c.areas.includes("da")],
  ["entities", tx("Businesses registered at the house"), tx("Columns gp_entities_active and gp_entities_registered_12m: how many are active now and how many were registered in the last twelve months, from the Sirene register of INSEE."),
    ["gp_entities_active", "gp_entities_registered_12m"], (c) => c.entities],
];

export const areasOf = (code) => (contents[code] ? AREAS.filter(([, , , , has]) => has(contents[code])) : []);
export const hasBuildings = (code) => !!contents[code]?.buildings;
export const hasLayers = (code) => !!contents[code];

/** "district and region, 274 kinds of places, businesses registered at the house" */
export function layerWords(code) {
  const c = contents[code];
  if (!c) return "";
  return [tx("district and region"), c.place_kinds && tx("nearest of {n} kinds of places", { n: c.place_kinds }), c.buildings && tx("home or business, building"),
    ...areasOf(code).map(([, title]) => (LANG === "de" ? title : title.replace(/^[A-Z](?![A-Z])/, (x) => x.toLowerCase())))].filter(Boolean).join(", ");
}

/** The ticks of the Extras step without what this country has no data for. */
export function fitPicks(p, code) {
  if (!contents[code]) return p;
  if (!hasBuildings(code)) p.use = p.building = false;
  const have = areasOf(code).map(([k]) => k);
  p.areas = (p.areas ?? []).filter((a) => have.includes(a));
  return p;
}
