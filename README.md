# GridPin Desktop

Geocode a spreadsheet of addresses on your own computer. Open an Excel or CSV file, choose the country, and get the
same table back with coordinates and a verdict for every row. It works the other way too: a table of coordinates gets
the nearest address of each point.

- **Your table stays on your computer.** The addresses are read with one data file per country, downloaded once.
  After that the program works without the internet.
- **No account, no row limit.** The program and the country files are free.
- **Your file is never changed.** The answers go into a new file next to it.

Countries: Australia, Austria, Belgium, Brazil, Canada, Czechia, Denmark, Finland, France, Germany, Italy, Mexico, the Netherlands, New
Zealand, Norway, Poland, Portugal, Serbia, Spain, Switzerland and the United States.

It knows streets and house numbers; the names of shops and offices are an optional extra file of each country. To try
it without installing anything, open [the same screens in a
browser](https://gridpin.dev/from/desktop-repo/geocode-spreadsheet).

## Install

Take the file for your computer from the [latest release](https://github.com/gridpin/desktop/releases/latest):

| Computer | File |
|---|---|
| Mac with Apple silicon | `GridPin-Desktop-<version>-mac-arm64.dmg` |
| Mac with an Intel processor | `GridPin-Desktop-<version>-mac-x64.dmg` |
| Windows 10 or 11 | `GridPin-Desktop-<version>-windows-x64.exe` |

The files are not signed with a certificate of Apple or Microsoft yet, so the system asks once:

- **Mac:** open the program, close the warning, then press *Open Anyway* in System Settings → Privacy & Security.
- **Windows:** press *More info*, then *Run anyway*.

`SHA256SUMS` in the release holds the checksum of each file.

## What goes over the network

Only what you press: downloading a country file, *Check for updates*, and, with a subscription, checking the key and
downloading its files. The table you open is never sent. The program calls the `curl` of your system for this.

## Build

Rust 1.93 or newer, Node.js, and the [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/) of your system:

```bash
cd src-tauri
npx @tauri-apps/cli@2.13.0 build
```

The tests are `node --test` and, in `src-tauri`, `cargo test`.

## Free and paid

The program is open source and free, and so are the country files of each release. A subscription adds fresher country
files every month and tools that run beside the window: see https://gridpin.dev/from/desktop-repo/free-vs-pro.

## Licence and support

The program: Apache-2.0, see `LICENSE`. The libraries inside it: `LIBRARIES.txt` in the installed program. The address
data: [attributions](https://github.com/gridpin/gridpin/blob/main/ATTRIBUTIONS.md).
Help: https://gridpin.dev/from/desktop-repo/support.

This repository is assembled from the sources GridPin keeps; the engine lives in https://github.com/gridpin/gridpin.
GridPin maintains the program, and its text and code were prepared with an AI assistant.
