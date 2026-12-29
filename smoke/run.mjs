// A trial of the whole window: build it with smoke/window.js inside, let it go through every screen, keep a picture of
// each, and read the answer file it wrote. The trial build has its own name, so it never meets the files of an
// installed program.
//
//     node smoke/run.mjs [target]          the pictures and report.json are written to out/smoke (pictures: on Windows)

import { execFileSync, spawn } from "node:child_process";
import { cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const HERE = dirname(fileURLToPath(import.meta.url));
const ROOT = [join(HERE, ".."), join(HERE, "../..")].find((d) => existsSync(join(d, "src-tauri/tauri.conf.json")));
const TAURI = join(ROOT, "src-tauri"), OUT = join(ROOT, "out/smoke"), WIN = process.platform === "win32";
const PORT = 4599, LIMIT = 10 * 60_000;

/** The screens with the trial beside them, and the settings that point the build at this copy. */
export function prepare() {
  const target = join(TAURI, "target/smoke-ui");
  cpSync(join(ROOT, "ui"), target, { recursive: true });
  cpSync(join(HERE, "window.js"), join(target, "smoke.js"));
  const page = join(target, "index.html"), html = readFileSync(join(ROOT, "ui/index.html"), "utf8");
  if (!html.includes("</body>")) throw new Error("index.html has no </body>");
  writeFileSync(page, html.replace("</body>", '<script type="module" src="smoke.js"></script></body>'));
  const csp = JSON.parse(readFileSync(join(TAURI, "tauri.conf.json"), "utf8")).app.security.csp;
  // the folder is relative to src-tauri: Tauri reads a full Windows path, “D:/…”, as a web address
  return { identifier: "dev.gridpin.desktop.smoke", build: { frontendDist: "target/smoke-ui" },
    app: { security: { csp: csp.replace("connect-src 'self'", `connect-src 'self' http://127.0.0.1:${PORT}`) } } };
}

/** What the answer file must hold: a point for the found rows, none for the rest, and the letters of the country. */
export function readAnswer(bytes) {
  const text = new TextDecoder("utf-8", { fatal: true }).decode(bytes);
  const lines = text.replace(/^\uFEFF/, "").split(/\r?\n/).filter(Boolean);
  const head = lines[0].split(",");
  if (!["gp_lat", "gp_lon"].every((c) => head.includes(c))) throw new Error(`the answer file has no point columns: ${lines[0]}`);
  return { rows: lines.length - 1, columns: head };
}

const shot = (file) => execFileSync("powershell", ["-NoProfile", "-ExecutionPolicy", "Bypass", "-File", join(HERE, "picture.ps1"), file], { stdio: "inherit" });

async function main(target) {
  mkdirSync(OUT, { recursive: true });
  const env = { ...process.env, TAURI_CONFIG: JSON.stringify(prepare()) };
  execFileSync("cargo", ["build", "--locked", "--release", "--features", "tauri/custom-protocol", ...(target ? ["--target", target] : [])], { cwd: TAURI, env, stdio: "inherit" });
  const exe = join(TAURI, "target", target ?? "", "release", `gridpin-desktop${WIN ? ".exe" : ""}`);
  // a folder and a file with letters outside English: the usual case on a Windows computer of our users
  const list = join(mkdtempSync(join(tmpdir(), "Таблице č ")), "Адресе.csv");
  let number = 0, finish;
  const ended = new Promise((r) => { finish = r; });
  const answers = {
    begin: ({ agent }) => (console.log(agent), { list }),
    picture: ({ name }) => { const file = `${String(++number).padStart(2, "0")}-${name}.png`; console.log(file); if (WIN) shot(join(OUT, file)); return {}; },
    end: (r) => (finish(r), {}),
  };
  const server = createServer((req, res) => {
    let body = "";
    req.on("data", (d) => { body += d; }).on("end", () => {
      const act = req.method === "POST" && answers[req.url.slice(1)];
      res.writeHead(act ? 200 : 404, { "Access-Control-Allow-Origin": "*", "Content-Type": "application/json" });
      let answer = {};
      try { if (act) answer = act(JSON.parse(body)); } catch (e) { console.error(String(e)); answer = { error: String(e) }; }
      res.end(JSON.stringify(answer));
    });
  });
  await new Promise((r) => server.listen(PORT, "127.0.0.1", r));
  const keep = WIN ? {} : { GRIDPIN_KEY_FILE: join(dirname(list), "no-key") };
  const app = spawn(exe, { env: { ...process.env, ...keep }, stdio: "inherit" });
  app.on("exit", (code) => finish({ ok: false, error: `the program ended by itself with code ${code}` }));
  app.on("error", (e) => finish({ ok: false, error: String(e) }));
  const late = setTimeout(() => finish({ ok: false, error: "the window has not gone through in ten minutes" }), LIMIT);
  const report = await ended;
  clearTimeout(late);
  if (!report.ok && WIN) try { shot(join(OUT, "99-at-the-end.png")); } catch { /* the report already says what went wrong */ }
  app.removeAllListeners("exit");
  app.kill();
  server.close();
  if (report.ok) {
    try {
      const file = list.replace(/\.csv$/, "_geocoded.csv");
      report.answer = readAnswer(readFileSync(file));
      cpSync(file, join(OUT, "answer.csv"));
      if (report.answer.rows !== report.rows) throw new Error(`the answer file has ${report.answer.rows} rows of ${report.rows}`);
    } catch (e) { Object.assign(report, { ok: false, error: String(e) }); }
  }
  writeFileSync(join(OUT, "report.json"), JSON.stringify(report, null, 2));
  console.log(JSON.stringify(report, null, 2));
  process.exit(report.ok ? 0 : 1);
}

if (process.argv[1] === fileURLToPath(import.meta.url)) await main(process.argv[2]);
