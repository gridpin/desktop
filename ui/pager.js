// Pages of a long list.

import { LOCALE, tx } from "./i18n.js";

export const PER_PAGE = 20;

/** The page numbers to show (from 1) and `null` for a gap: the first two, the last two, and the current with its
 * neighbours. */
export function pageList(current, total) {
  const keep = new Set([1, 2, total - 1, total, current - 1, current, current + 1].filter((p) => p >= 1 && p <= total));
  const out = [];
  let last = 0;
  for (const p of [...keep].sort((a, b) => a - b)) {
    if (p - last === 2) out.push(last + 1); // a gap of one page shows the page, not "…"
    else if (p - last > 2) out.push(null);
    out.push(p);
    last = p;
  }
  return out;
}

/** A pager under a list: ‹ 1 2 … 6 7 8 … 70 71 › and "Page 7 of 71 · rows 121–140 of 1,412". */
export function pager(current, total, count, go) {
  const box = Object.assign(document.createElement("div"), { className: "pager" });
  if (total <= 1) return box;
  const btn = (text, page, on = false, label = "") => {
    const b = Object.assign(document.createElement("button"), { type: "button", className: "pg" + (on ? " on" : ""), textContent: text });
    if (label) b.setAttribute("aria-label", label);
    if (page === null || on) b.disabled = true;
    else b.onclick = () => go(page);
    return b;
  };
  box.append(btn("‹", current > 1 ? current - 1 : null, false, tx("Previous page")));
  for (const p of pageList(current, total)) {
    box.append(p === null ? Object.assign(document.createElement("span"), { className: "gap", textContent: "…" }) : btn(String(p), p, p === current));
  }
  box.append(btn("›", current < total ? current + 1 : null, false, tx("Next page")));
  const from = (current - 1) * PER_PAGE + 1;
  const to = Math.min(count, current * PER_PAGE);
  box.append(Object.assign(document.createElement("span"), { className: "pginfo",
    textContent: tx("Page {page} of {pages} · rows {from}–{to} of {count}", { page: current, pages: total, from: from.toLocaleString(LOCALE), to: to.toLocaleString(LOCALE), count: count.toLocaleString(LOCALE) }) }));
  return box;
}
