// The theme before the first paint, so a window set to light does not flash dark; app.js keeps it
// in step afterwards. A file of its own: the window's rules allow no script inside the page.
{
  const t = localStorage.getItem("theme") || "system";
  document.documentElement.dataset.theme = t === "system" ? (matchMedia("(prefers-color-scheme: dark)").matches ? "dark" : "light") : t;
}
