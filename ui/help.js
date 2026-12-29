// The help of the window.
// It is part of the program and opens without the internet. The facts in it — the words of the verdicts, the reasons to
// check, the answer columns, what each plan opens — are the window's own, and test/help.test.mjs checks them against
// table.js, the Rust side and the plans page of gridpin.dev, so the help cannot drift from what the window does.

import { PAGE } from "./page.js";
import { tx } from "./i18n.js";
import { ADDED } from "./table.js";

/** What each answer column holds, in the order the answer file has them. */
export const COLUMN_WORDS = {
  gp_lat: "latitude of the point",
  gp_lon: "longitude of the point",
  gp_precision: "what the point is: house, interp (between two numbered houses), near (the nearest house of the street), street, city, intersection",
  gp_confidence: "from 0 to 1, how sure the engine is",
  gp_weak: "true when the engine does not stand behind the answer",
  gp_street: "the street found",
  gp_housenumber: "the house number found",
  gp_postcode: "the postcode found",
  gp_commune: "the town or district found",
  gp_region: "the region found",
  gp_match_level: "the same as gp_precision, in the words other geocoders use (PointAddress, StreetName…)",
  gp_match_status: "M matched, U not matched",
  gp_verdict: "found, check or none: the verdict you see in the window",
  gp_reason: "why a row is marked check",
};

/** The columns a subscription can add from the data layers of a country (Extras step). */
export const LAYER_COLUMNS = {
  gp_district: "the district of the point",
  gp_admin_region: "the region, by its name",
  gp_admin_region_code: "the code of the region, where the data has one",
  "gp_near_<kind>": "the name of the nearest place of the kind you chose, inside the radius",
  "gp_near_<kind>_m": "the distance to it in metres",
  gp_use: "residential or commercial; with “?” when it is a guess",
  gp_building: "the type of the building",
  gp_floors: "its number of floors",
  gp_height_m: "its height in metres",
  gp_tract: "United States: the census tract",
  gp_vtd: "United States: the voting district; two codes when the point lies on a border",
  gp_school_district: "United States: the school district; two codes where the elementary and the secondary district differ",
  gp_congress_district: "United States: the congressional district of the Congress sitting today, state and number",
  gp_muni_place_name: "United States: the town the point lies in",
  gp_muni_inside_incorporated: "United States: whether the point is inside an incorporated town: yes, probably_yes, probably_no, no or undetermined; “probably” means close to the boundary or a point that is not exact",
  gp_sa2: "Australia: the code of the Statistical Area Level 2",
  gp_sa2_name: "Australia: its name",
  gp_da: "Canada: the census dissemination area",
  gp_entities_active: "France: businesses registered at the house and active now",
  gp_entities_registered_12m: "France: businesses registered there in the last twelve months",
  gp_address_id: "an id that stays the same next month while the address keeps its name",
  gp_group: "duplicates: rows with one number name one house, however they are written",
  gp_group_size: "how many rows of the table name that house",
  gp_risk: "the chance the point is wrong, from 0 to 1",
  gp_risk_reason: "why, in words",
  gp_ask: "what to ask the customer to make the address sure: the house number, the town…",
};

/** What each plan opens in this window. */
export const PLANS = [
  ["Free", "Every country, geocoding with no row limit, the country files of each free release. Found, Check and Not found for every row."],
  ["Starter", "One country of your choice: a fresh edition of it every month, the commercial licence, and in this window the review of rows by hand and the columns from data layers."],
  ["Pro", "Every country: fresh editions every month, the commercial licence, the review by hand and the columns from data layers."],
  ["Snapshot", "This month's files of every country, yours to keep, with no updates afterwards. The review by hand and the layer columns are not in it."],
];

const p = (t) => `<p>${tx(t)}</p>`;
const li = (xs) => `<ul>${xs.map((x) => `<li>${tx(x)}</li>`).join("")}</ul>`;
/** A list of phrases already in the language of the screens. */
const said = (xs) => `<ul>${xs.map((x) => `<li>${x}</li>`).join("")}</ul>`;
const esc = (t) => t.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;");
const cols = (o) => `<table class="t help-cols">${Object.entries(o).map(([k, v]) => `<tr><td><code>${esc(k)}</code></td><td>${tx(v)}</td></tr>`).join("")}</table>`;

/** The reasons to check, word for word as the window writes them in gp_reason. */
export const REASONS = [
  "a weak answer: the engine does not stand behind it",
  "streets of this name lie far apart: add the town",
  "the number asked is not in the file: this is the nearest house of the street",
  "a crossing of two streets, not a house",
  "only the street was found, not the house",
  "only the town was found",
  "not an exact house",
];

// where the files lie, in English: a paragraph is looked up whole by its English words (i18n.js)
const HERE = PAGE ? "in this browser" : "on this computer";

// what only the window or only the page is told (page.js)
const win = (s) => (PAGE ? "" : s);
const web = (s) => (PAGE ? s : "");

const ALL = [
  {
    id: "what", title: PAGE ? tx("What this page does") : tx("What this program does"),
    body: p(`${PAGE ? "This page" : "GridPin Desktop"} turns a table of addresses — an Excel or CSV file — into coordinates. It reads the addresses with the file of their country that lies ${HERE}, so ${PAGE ? "your table never leaves your computer" : "it works without the internet and nothing is uploaded"}.`)
      + p(`Your file is never changed. The answers go into a new file${PAGE ? ", which you download" : " next to it"}, named like <code>clients_geocoded.xlsx</code>: your columns, then the answer columns.`)
      + win(p("A table goes through seven steps, shown in the panel on the left: Table, Country, Columns, Extras, Geocode, Review, Result. Extras and Review come with a Starter or Pro subscription; without one, the Extras step shows what a subscription would add, and you geocode without it."))
      + web(p("The steps stand in the panel on the left. The two marked Desktop, Review and Analysis, will be in GridPin Desktop: the same screens as a program on your computer, now in preparation."))
      + web(p("The answers live in this tab until you download them: closing it or loading the page again forgets the tables, not the country files."))
      + p("<b>A plain list works too</b>: a file where each line is one address, or addresses pasted into the first screen. The Country step says how the file was read, and you can change it there: whether the first line is the names of the columns (the first two lines are shown both ways), and whether a line is one address or is cut into columns at its commas."),
  },
  {
    id: "verdicts", title: tx("Found, Check, Not found"),
    body: p("Every row gets one of three verdicts, also written in the column <code>gp_verdict</code>.")
      + li([
        "<b>Found</b> — the point of the house itself, or a point between two numbered houses of the street. You can trust it.",
        "<b>Check</b> — there is a point, but not of the house you asked for. Look before you trust it. The column <code>gp_reason</code> says why:",
      ])
      + said(REASONS.map((r) => `“${tx(r)}”`))
      + li(["<b>Not found</b> — the address is not in the country file. The answer cells are left empty."]),
  },
  {
    id: "columns", title: tx("The columns of your answer file"),
    body: p("After your own columns the answer file has these, in this order:") + cols(COLUMN_WORDS)
      + win(p("After a review by hand there is one more, <code>gp_review</code>: <code>kept</code> (the answer was not in doubt), the number of the place you picked, <code>not_found</code>, or <code>unreviewed</code> (you skipped the row).")),
  },
  {
    id: "plans", title: tx("Free and paid"),
    body: p("Geocoding is free, with no row limit. A subscription adds fresher data and two steps of this window:")
      + `<table class="t help-cols">${PLANS.map(([n, w]) => `<tr><td><b>${tx(n)}</b></td><td>${tx(w)}</td></tr>`).join("")}</table>`
      + p("Prices and the terms are on gridpin.dev/buy: the button <b>See plans</b> opens it in your browser. After paying you get a key; <b>I have a key</b> in the subscription screen puts it into this program."),
  },
  {
    id: "review", title: tx("Review rows by hand (Starter and Pro)"),
    body: p("After geocoding, the rows marked Check are shown one under the other, each with up to five places it could be and how far they lie from the first. Each row already stands on GridPin's answer, marked so; pick another place if it is the right one, or “Not here”. A row you leave alone keeps GridPin's answer and stays Check; clicking GridPin's answer confirms it.")
      + p("<b>Apply my choices</b> rewrites the answer file: a picked place becomes Found, “Not here” becomes Not found and its cells are emptied. <b>Skip for now</b> changes nothing; you can review later from the result. A row you decided in an earlier review keeps that decision when you skip it.")
      + p("Above the rows stand the kinds of doubt with their counts — another house number, a street written differently, a town read differently, a street or house not found. Click one to see only its rows; a row may have more than one. The rows come twenty to a page.")
      + p("The review is done by the Pro tools, a separate program that this window downloads once, the first time it is needed."),
  },
  {
    id: "map", title: tx("Your rows on the map"),
    body: p("The Map step shows every row with a point over a plain map of the country: green is found, orange is to check. Rows that were not found have no point. Click a point to see its row: your address and what we found. Several rows at one spot open one after another. When thousands of rows are on the screen, a spot is orange if at least a third of its rows are to check; come closer to see each row.")
      + win(p("The filters and searches of the Analysis step hold on the map too: it shows only the rows they leave, and the filters stand above it. Take one away there, or press <b>Clear filters</b>, to see the rest again."))
      + p("Move the map with the mouse or the arrow keys, zoom with the wheel, a pinch or + and −. The switch in the corner has three views: the whole country, all your rows, and the scale of a city around the middle of the map. Press Found or Check to hide that kind. Close up you see the streets and houses of the country file, with their names and numbers; a faint dot without a number is a place on a street whose houses the file does not know one by one.")
      + p("The map is drawn on this computer and asks nothing from the internet. Outlines, main roads, rivers and large cities are Natural Earth (public domain), drawn for a look from afar, so they disappear when you come close."),
  },
  {
    id: "look", title: tx("One address or one point"),
    body: p("<b>Look up an address</b> under New table answers without a table. Type an address and press Enter: the map shows its point, and the card gives the address as the country file writes it. If the same address stands in other places, the card lists them; press one to see it.")
      + p("Press any place on the map, or type its coordinates (latitude first), to get the nearest known address. The circle reaches from your point to that address, and the card says how far it is. The same works on the map of a table: press an empty place.")
      + p("In an empty field, Tab fills in an example; Esc clears it and offers the next one. On the screen for pasting a list, Tab fills in ten addresses, so you can walk through the whole program before you bring your own."),
  },
  {
    id: "points", title: tx("A table of coordinates"),
    body: p("A table with latitude and longitude gets addresses: each row receives the nearest known address, its town and postcode, and the distance to it in metres. The window finds the columns by itself; the switch on the Columns step changes the direction, and <b>Swap</b> exchanges latitude and longitude.")
      + li([
        "<b>Found</b> — an address is known within 50 metres of your point.",
        "<b>Check</b> — the nearest known address is farther; the distance says how far.",
        "<b>Not found</b> — no address is known near the point, or the row has no point.",
      ])
      + p("Your columns stay as they are. The answer columns are those of every table, and one more: <code>gp_distance_m</code>, the metres from your point to the address. <code>gp_lat</code> and <code>gp_lon</code> are the place of the address, not of your point. A point may be in two columns or in one, with a dot or a comma in the numbers.")
      + win(p("It is free, like geocoding. The review by hand and the extra columns need an address a person wrote, so such a table goes without them.")),
  },
  {
    id: "analysis", title: tx("Analysis of the result"),
    body: p("The last step shows the answer file as a table, twenty rows to a page. Under each column name stand its kind (a number, a few values, or text), how many values it has, and a small picture: bars for a number, the shares of the most frequent values for the others. Click a bar to keep only those rows.")
      + p("The arrow next to a name sorts by that column: up, down, then back to the order of the file. Clicking a name opens its panel: how many cells are filled, the smallest, median, mean and largest of a number, and every value with its rows, its share and the share of the top 1, top 2… values together. Tick values and press <b>Show only the ticked</b> to filter, as in a sheet; filters on several columns add up.")
      + p("The statistics count the rows the filters leave: filter the businesses, then open the district column to see how they split. The search box keeps the rows that contain every word you type; press Enter to keep the search as a filter and type the next one. Hover over the name of a column GridPin added to read what it holds. Nothing here changes your file."),
  },
  {
    id: "layers", title: tx("Columns from data layers and checks (Starter and Pro)"),
    body: p("On the Extras step you can tick columns that describe each point: its district and region, the nearest place of a kind (a pharmacy, a school…), the areas of its census, the congressional and school district (United States), the businesses registered at the house (France), home or business and the building (Serbia), an address id. The step shows what the country of your table has. They come from the data layers of the country, downloaded once with the Pro tools.")
      + p("Under <b>Check the whole table</b>: <b>Duplicates</b> gives one group number to the rows that name one house, however they are written (Latin or Cyrillic, “ul.” or not); <b>Chance the point is wrong</b> says how likely each point is wrong, why, and what to ask the customer to make it sure. These two need no data layers.")
      + p("On the Result step, <b>Table report</b> writes one page about the whole table and opens it in your browser: the rows that repeat an address, the rows without an answer and why, the verdict of each field, where the answers lie on the map. The page opens without the internet and stays beside the run.")
      + p("<b>Compare with an earlier result</b>, on the same step, shows what changed since last month: the points that moved and how far, the rows found now or no longer, the rows that are new or gone. The window finds the earlier answer files beside your table, or you choose one. Rows are matched by their address, in any order; when a column holds an id that is there once for every row, match by it, and a corrected address stays the same row. <b>Save the changes</b> writes them as a CSV beside your table.")
      + cols(LAYER_COLUMNS)
      + li([
        "Each line of the Extras step says how many of your first rows it fills: the data does not know everything.",
        "A cell is written only where the point of the Pro tools is the point of your row; otherwise it is left empty rather than describing another place.",
        "Names are written in the letters of your addresses: next to a Latin address, a Cyrillic name is written in Latin.",
        "The kinds of places come from map data and are not always right: check the name.",
        "A row whose place you change in the review loses these columns: they described the old point.",
      ]),
  },
  {
    id: "countries", title: PAGE ? tx("Country files") : tx("Country files and updates"),
    body: p(`Each country has a file with its addresses, downloaded once in <b>Countries</b>. The free file comes with each release of GridPin${PAGE ? "" : "; a subscription brings a fresher edition every month"}.`)
      + web(p("The file is kept by this browser, not in your folders, and is taken from gridpin.dev again only for a new release or after you press <b>Remove</b>. A private window forgets it when you close it. The United States are not here: their file of 1.45 GB is more than a page can hold. GridPin on your computer <a href='/try' target='_top'>reads it</a>."))
      + win(p("A download you stopped keeps its part, so <b>Continue</b> goes on from there. <b>Discard</b> deletes the part; the line under the list deletes all of them.")
      + p("The triangle beside a country opens what there is for it. <b>Place names</b> is a second free file: stations, museums, shops and schools by their name. With it, a row such as <i>Hram Svetog Save, Beograd</i> finds the church itself, not a street with the same words. Rows with a real address do not need it; they are answered from the address file first.")
      + p("<b>Data layers</b>, with a subscription, add columns such as the district or the nearest pharmacy on the Extras step: Starter for its country, Pro for every country.")
      + p("<b>Check for updates</b> asks GitHub and gridpin.dev only when you press it: whether a newer version of the program is out and, with a subscription, whether a newer edition of your countries is ready. The program never checks by itself.")),
  },
  {
    id: "faster", title: tx("Faster and better answers"),
    body: li([
      "Tick only the columns that make the address: street, number, town, postcode. A column with the name of a shop or a company makes every search try many readings of the row: several times slower, and fewer rows found.",
      "Keep the town: without it, streets of the same name in other towns compete.",
      "On the Columns step the first 20 rows are searched as you tick: you see at once whether the answers look right, and you can go on without waiting.",
    ]),
  },
  {
    id: "privacy", title: tx("Your data"),
    body: PAGE ? p("Your tables are read and answered by this page on your own computer. The only thing it asks from the internet is the file of a country, from dl.gridpin.dev. No address and no row of your table is sent anywhere.")
      + p("The page is built with open-source software: <a class=\"link\" href=\"licences.txt\" target=\"_blank\">the licences</a>.")
      : p("Your tables are read and written on this computer only. The program goes online for three things, and only when you ask: to download a country file or the Pro tools, to check for updates, and to check a subscription key. None of them sends an address from your tables."),
  },
];

/** The page has no step of these: GridPin Desktop does them. */
const WINDOW_ONLY = ["plans", "review", "analysis", "layers"];
export const TOPICS = ALL.filter((t) => !PAGE || !WINDOW_ONLY.includes(t.id));

/** The topic of each step: the "?" next to a step opens it. */
export const STEP_TOPIC = { country: "countries", columns: "faster", extras: "layers", review: "review", result: "verdicts", run: "verdicts", map: "map", analysis: "analysis" };
