#!/usr/bin/env python3
"""Write the licence texts of every Rust library compiled into the program for one target.

    cd src-tauri && python3 ../libraries.py aarch64-apple-darwin LIBRARIES.txt

The texts come from the sources cargo has downloaded. A library that ships no text gets the standard text of its
licence; one whose licence is not known here stops the build.
"""
import json
import re
import subprocess
import sys
from pathlib import Path

MIT = """Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated
documentation files (the "Software"), to deal in the Software without restriction, including without limitation the
rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit
persons to whom the Software is furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all copies or substantial portions of the
Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE
WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR
COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR
OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE."""
# a licence whose text is the same for everyone and stands in full under other libraries of the list
SHARED = {"Apache-2.0": "https://www.apache.org/licenses/LICENSE-2.0", "MPL-2.0": "https://www.mozilla.org/MPL/2.0/"}
# a library without a text whose twin of the same source has it
TWIN = {"alloc-stdlib": "alloc-no-stdlib"}
NAMES = re.compile(r"^(licen[cs]e|copying|copyright|notice|unlicense)", re.I)


def texts(package: dict) -> list[str]:
    folder = Path(package["manifest_path"]).parent
    files = sorted(f for f in folder.iterdir() if f.is_file() and NAMES.match(f.name))
    return [f.read_text(encoding="utf-8", errors="replace").strip() for f in files]


def standard(package: dict) -> str | None:
    """The text for a library that ships none; with a choice of licences, the first one known here."""
    for name in re.findall(r"[\w.+-]+", (package["license"] or "").replace("/", " ")):
        if name == "MIT":
            who = ", ".join(re.sub(r"\s*<.*?>", "", a) for a in package["authors"]) or f"the authors of {package['name']}"
            return f"Copyright (c) {who}\n\n{MIT}"
        if name in SHARED:
            return f"{name}: {SHARED[name]}"
    return None


def compiled(meta: dict) -> list[dict]:
    """The libraries of the program: what its build reaches without the edges that only build scripts use."""
    nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}
    root = meta["resolve"]["root"]
    seen, queue = set(), [root]
    while queue:
        at = queue.pop()
        if at not in seen:
            seen.add(at)
            queue += [d["pkg"] for d in nodes[at]["deps"] if any(k["kind"] is None for k in d["dep_kinds"])]
    return sorted((p for p in meta["packages"] if p["id"] in seen - {root}), key=lambda p: (p["name"], p["version"]))


def write(meta: dict) -> tuple[str, list[str]]:
    by_name = {p["name"]: p for p in compiled(meta)}
    out, missing = ["The libraries inside GridPin Desktop and their licences."], []
    for p in compiled(meta):
        body = texts(p) or texts(by_name.get(TWIN.get(p["name"]), p)) or [standard(p)]
        if body == [None]:
            missing.append(f"{p['name']} {p['version']}: {p['license']}")
            continue
        source = p["repository"] or f"https://crates.io/crates/{p['name']}"
        out.append("\n\n".join([f"{'=' * 80}\n{p['name']} {p['version']} ({p['license']})\nSource: {source}", *body]))
    return "\n\n".join(out) + "\n", missing


def main(target: str, path: str) -> int:
    meta = json.loads(subprocess.run(
        ["cargo", "metadata", "--format-version", "1", "--locked", "--filter-platform", target],
        capture_output=True, check=True).stdout)
    text, missing = write(meta)
    if missing:
        print("no licence text:", *missing, sep="\n  ", file=sys.stderr)
        return 1
    Path(path).write_text(text, encoding="utf-8")
    print(f"{path}: {len(compiled(meta))} libraries, {len(text) // 1024} KB")
    return 0


if __name__ == "__main__":
    sys.exit(main(*sys.argv[1:]))
