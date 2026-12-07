<p align="center">
  <img src="assets/icon.png" alt="Halo Icon" width="96" />
</p>

<h1 align="center">Halo</h1>

A silent, textless, borderless GPU-rendered radial utility ring built in pure Rust with [Rune](https://github.com/anomalyco/rune).

Zero Electron. Zero OS titlebar. Zero UI labels or borders. 0 frames drawn at rest.

<p align="center">
  <img src="assets/halo-demo.gif" alt="Halo Live Demo" width="100%" />
</p>

> MP4 version: [`assets/halo-demo.mp4`](assets/halo-demo.mp4)

<p align="center">
  <img src="assets/preview-sheet.jpg" alt="Halo All Scenes Preview" width="100%" />
</p>

## Portable Download (Windows)

Download **`halo-portable-win64.exe`** from [Releases](https://github.com/Ray-d3v/halo/releases/latest) — single standalone executable with statically linked CRT (`+crt-static`). No installer, no VC++ Redistributable required.

## 6 Radial Slots (Clockwise from Top)

1. **History** — Clipboard history (text, URLs, colors, images), pin/delete on right-click, click to copy.
2. **Transform** — Instant clipboard text transforms (plain, join lines, JSON pretty, URL decode, dedup lines, compact whitespace).
3. **Capture** — Region snip (`ms-screenclip:`), fullscreen capture, and quick capture gallery.
4. **OCR** — Offline Windows WinRT OCR from region snip or clipboard image.
5. **Memo** — Multi-page scratchpad with dot pager, instant copy, and auto-save.
6. **Pin & Tools** — Toggle previous window Always-on-Top and cursor eyedropper color palette.

## Summon & Controls

- **Mouse-only summon (at cursor)** — Hold **Middle Click** (wheel) or **Side Button** (`XButton1`/`XButton2`) for ~0.22s, or **Right + Left Click** together. The radial ring centers directly under your cursor (auto-clamped inside screen edges).
- **Auto-Update (GitHub Releases)** — Checks `Ray-d3v/halo` releases automatically on launch. When an update is available, a minimal download icon appears in the top bar (or trigger **Check for Updates** from the system tray) to download, replace, and relaunch automatically.

| Shortcut | Action |
| --- | --- |
| **Middle / Side Hold (0.22s)** or **Right+Left** | Summon / hide ring at cursor |
| `Alt+Shift+H` | Global show / hide |
| `Tab` | Cycle radial slot |
| `Ctrl+T` | Cycle theme (System / Dark / Light) |
| `Esc` / `Ctrl+W` | Hide to system tray |
| `Ctrl+Q` | Quit |

## Build

```sh
cargo test
cargo build --release
```
