// The same screens are the window of GridPin Desktop and the page gridpin.dev/geocode-spreadsheet. Where the two differ, the code asks PAGE; in index.html an
// element that belongs to one of them says so in `data-only`. tools/site_tool_pages.py builds the page and sets the class.

import { tx } from "./i18n.js";

export const PAGE = !!globalThis.document?.documentElement.classList.contains("page");
export const HERE = PAGE ? tx("in this browser") : tx("on this computer");
export const OnHere = PAGE ? tx("In this browser") : tx("On this computer");
// a phone or a tablet has no Tab key: the button beside the hint is pressed instead, and the words say so
export const TOUCH = !!globalThis.matchMedia?.("(pointer: coarse)").matches;
export const KEY = TOUCH ? tx("Example") : "Tab";
