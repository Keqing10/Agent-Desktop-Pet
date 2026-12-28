# agent-desktop-pet

[简体中文](./README.md) | **English**

A lightweight native AI desktop pet built with **Rust + Win32 Layered Windows**. It renders 12 chibi poses from [CrossPet](https://github.com/lokicorvus/crosspet), reacts to [Orca](https://github.com/stablyai/orca) and native AI coding clients in real time, breathes gently when idle, and jumps straight to the active window on double-click.

> Inspired by [**Rocky-Coding/orca-desktop-pet**](https://github.com/Rocky-Coding/orca-desktop-pet) (macOS). Character artwork from [**lokicorvus/crosspet**](https://github.com/lokicorvus/crosspet).

## Features

- **Native layered windows**: Borderless, transparent, always-on-top, multi-monitor drag with automatic midpoint mirroring, and a live top-right status indicator dot on the tray icon.
- **Simple interactions**: Hover lifts into `listening` with a status tooltip, single-click bounces with character-specific dialogue lines (3x combo easter egg), and double-click jumps to the active window and clears the unread badge.
- **Idle animation & live resizing**: Gentle in-place breathing bob and occasional micro-emotes; automatic per-monitor DPI scaling, and hold **`Ctrl + Mouse Wheel`** while hovering to resize live (64–300 logical px).
- **Decoupled architecture**: Shared core (`pet-core`) and OS abstraction (`pet-platform`) are separated from Windows code (`pet-platform-win`).
- **Low-overhead sync**: No disk crawling — combines loopback hook push, `mtime`/`size`-gated read-only SQLite, and incremental JSONL tailing.

## Supported Clients

| Client | Default Role | Plugin / Hook Required? | Sync & Double-Click Jump |
| --- | --- | --- | --- |
| **Orca** | Matched by bot name | **No** | Read-only SQLite (WAL-gated); `orca bot chats open --focus` |
| **Codex** | GPT | **No** (hook optional) | Read-only `state_5.sqlite` + incremental JSONL tail; `codex://threads/<id>` |
| **DeepSeek Harness** | DeepSeek | **No for basic state** | Session dir `mtime` fallback; optional `dsh-hooks` for fine-grained poses |
| **Antigravity** | Gemini (`Claude` when model matches) | **Yes (bundled hook plugin)** | `hooks.json` pushes live events (focus jump still works without it) |
| **Claude Code** | Claude | Optional hook snippet | See `integrations/claude-code-hooks/` |

When multiple sources run concurrently: `Failed > Waiting > Working > Unread Done > Idle`. Hook-pushed `Working` states expire back to `Idle` after 90s without updates.

## Structure

- `crates/pet-platform`: OS-agnostic traits and paths
- `crates/pet-core`: Domain model, state machine, config, asset loader, loopback hook server (`127.0.0.1:17420`), and adapters
- `crates/pet-platform-win`: Win32 windows, tray, tooltip, process discovery, window focus, and autostart
- `crates/pet-app`: Entry point and message loop
- `assets/`: 48 CrossPet sprites, transparent tray icon, and upstream license notices
- `integrations/`: Antigravity plugin and Codex / DSH / Claude Code hook snippets
- `scripts/`: Plugin installer and release packager

## Quick Start (Windows)

### Prebuilt Release

Download `agent-desktop-pet-*-windows-x64.zip` from GitHub Releases, extract it, and double-click `agent-desktop-pet.exe` (includes `assets/`, `config.default.toml`, and optional hook scripts; no runtime installer required).

### Build from Source

Prerequisites: Windows 10/11 (x64), Rust (`x86_64-pc-windows-msvc`), and Visual Studio Build Tools (C++ workload).

```powershell
# Test & build
cargo test --workspace
cargo build --release

# Verify assets, hook server, and client detection
.\target\release\agent-desktop-pet.exe --smoke-test

# Launch (tray app, no console window)
Start-Process .\target\release\agent-desktop-pet.exe
```

- **Packaging & Release**: Run `.\scripts\package-release.ps1` locally to generate `dist\agent-desktop-pet-<version>-windows-x64.zip` and `SHA256SUMS.txt`. Push a `v*` tag (e.g. `git tag v0.1.0 && git push origin v0.1.0`) to trigger `.github/workflows/release.yml` and publish a GitHub Release automatically.
- **Antigravity live sync (only needed for native Antigravity)**: Run `.\scripts\install-antigravity-plugin.ps1` (`hook-push.mjs` uses a 150ms timeout and fails open).
- **Config (pure portable)**: On first launch, `config.default.toml` is automatically copied to `config.user.toml` next to `agent-desktop-pet.exe` (never touches `%APPDATA%`). Upgrading won't overwrite your settings, and deleting the folder uninstalls cleanly. Positions, size, visibility, and Orca bot names are saved automatically to `config.user.toml`.

## License, References & Artwork Sources

This repository uses a **dual-license scope** (see [`LICENSE`](./LICENSE)):

- **Source Code** (`crates/`, `integrations/`, `scripts/`): **MIT License**.
  - Reference project: [Rocky-Coding/orca-desktop-pet](https://github.com/Rocky-Coding/orca-desktop-pet) (Orca integration conventions, interaction design, and read-only SQLite session-activity query approach).
- **Character Artwork & Tray Icon** (`assets/characters/`, `assets/tray-icon.webp`): **[CC BY-NC-SA 4.0](https://creativecommons.org/licenses/by-nc-sa/4.0/)** (**non-commercial use only, ShareAlike, NOT covered by MIT**).
  - Source: [lokicorvus/crosspet](https://github.com/lokicorvus/crosspet) (unmodified; Claude's `happy-2.webp` / `reading-2.webp` renamed uniformly to `happy.webp` / `reading.webp`).
  - Credits: GPT 阿巴龙 (ZipZipPipe), DeepSeek 大肥鱼 ("溟月" by 上善无形, maid design by ZipZipPipe), Gemini 极其猫 & Claude 大小姐 (community fan designs). Retain [`assets/LICENSE.md`](./assets/LICENSE.md) and [`assets/ARTWORK.md`](./assets/ARTWORK.md) when sharing or adapting.

`GPT`, `ChatGPT`, `Codex`, `Gemini`, `Antigravity`, `DeepSeek`, `Claude`, and `Orca` are trademarks of their respective owners. This is an unofficial community project.
