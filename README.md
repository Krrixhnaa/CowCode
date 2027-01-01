# CowCode

I wanted a fast, clean desktop code editor that doesn't eat hundreds of megabytes of RAM or take seconds just to open a window — so I built **CowCode** from scratch in **Rust** (`egui`/`eframe` + `ropey` + `syntect` + `portable-pty`).

No Electron, no Chromium, no bloated background processes. Just double-click `cowcode.exe` and start coding.

---

## Why CowCode?

- **Stupidly fast & light**
  - Opens in **~76 ms**
  - **10.26 MB** standalone `.exe`
  - Trims down to **~7.3–7.6 MB** working set when idle or minimized (`0 ms` CPU while minimized)
- **Zero-setup C/C++ compiler (in `CowCode-CPP`)**
  - Comes with a portable **GCC 16.2.0 + MinGW-w64 UCRT** toolchain right inside the folder.
  - Press **F5** (or click **Run**) to compile and run **C / C++17 / C++20 / C++23** immediately — no manual MSYS2, MinGW, or `PATH` setup needed.
- **Actually pleasant to look at and type in**
  - Windows 11 native rounded corners and translucent Liquid Glass Acrylic backdrop
  - Soft typography (**Inter** + **JetBrains Mono NL** + **Codicons** & **Seti** file icons bundled cleanly)
  - Smooth spring transitions, physical tactile buttons, and **6 built-in themes** (`CowCode Liquid Glass`, `CowCode Frosted Light`, `2026 Dark`, `Dark Modern`, `Dark+`, `Light Modern`)
- **Everything you need built in**
  - Multi-cursor editing, smart indent, auto-closing brackets/quotes, interactive Minimap, and inline Git diff gutters
  - Right-docked ConPTY terminal (**PowerShell** & **CMD**), Problems, Output, and Debug tabs
  - File Explorer, multi-threaded Workspace Search & Replace, Git integration, Quick Open (`Ctrl+P`), Command Palette (`Ctrl+Shift+P`), and live JSON / TOML / C / C++ syntax checking
  - Press **F5** on `.py`, `.js`, `.ts`, `.rs`, `.ps1`, `.bat`, `.go`, `.rb`, `.lua`, `.sh`, or **C/C++** files to run directly in the integrated terminal

---

## Downloads (Windows 64-bit)

Grab either package from the [**Releases**](https://github.com/Krrixhnaa/CowCode/releases) page:

- **`CowCode-v0.2.0-windows-x64.zip`** — Standalone portable editor + terminal (`~10.3 MB` unpacked). Ideal if you only want the editor or already have your own compilers/runtimes (`python`, `node`, `rustc`, `g++`, etc.) installed on `PATH`.
- **`CowCode-CPP-v0.2.0-windows-x64.zip`** — Same editor plus the bundled portable GCC 16.2.0 C/C++ compiler (`~413 MB` unpacked). Unzip and run immediately with zero setup *(keep `cowcode.exe` and `toolchain/` in the same folder)*.

> **Note on Windows SmartScreen:** Since releases aren't commercially code-signed yet, Windows may show *"Windows protected your PC"* on first launch. Click **More info → Run anyway** to run it.

---

## Building from Source

```powershell
cargo test
cargo build --release
.\target\release\cowcode.exe
```

## Shortcuts

- `F5` — Compile & run active file / project
- `Ctrl+Shift+P` / `F1` — Command Palette
- `Ctrl+P` — Quick Open file
- `Ctrl+G` — Go to Line / Column
- `Ctrl+F` / `Ctrl+H` — Find / Replace
- `Ctrl+B` — Toggle Left Sidebar
- `Ctrl+J` / ``Ctrl+` `` — Toggle Right Panel / Terminal
- `Ctrl+\` — Split Editor Right
- `Ctrl+D` — Multi-cursor next occurrence
- `Ctrl+,` — Settings

## Tech Stack

Written completely in Rust (`2024` edition) using:
- **UI & Rendering:** `eframe` / `egui` (`glow`) + native Windows `dwmapi`
- **Text Buffer & Highlighting:** `ropey`, `syntect`, `regex`
- **Terminal & Workspace:** `portable-pty`, `vt100`, `ignore`, `similar`, `rfd`
