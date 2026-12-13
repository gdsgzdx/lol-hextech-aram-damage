<div align="center">

<img src="assets/icon.png" width="88" height="88" alt="lol-hextech-aram-damage icon" />

# lol-hextech-aram-damage

**Built for League of Legends ARAM & Hextech ARAM Damage Challenges — auto lobby sync, 2+2+1 random teams (2× solo), >2/3 multiplier voting, and instant post-game damage scoring.**

Rust + Slint native Windows app · Zero-elevation CN LCU sync · Live profile splash art · Zero external network

[![CI](https://github.com/gdsgzdx/lol-hextech-aram-damage/actions/workflows/ci.yml/badge.svg)](https://github.com/gdsgzdx/lol-hextech-aram-damage/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/gdsgzdx/lol-hextech-aram-damage?color=D97757)](https://github.com/gdsgzdx/lol-hextech-aram-damage/releases/latest)
[![Platform](https://img.shields.io/badge/platform-Windows%2010%2F11-252523)](https://github.com/gdsgzdx/lol-hextech-aram-damage/releases/latest)
[![License: MIT](https://img.shields.io/badge/license-MIT-464540)](LICENSE)

**English** | [简体中文](README.zh-CN.md)

</div>

---

## Promo Video (1080p · CN Voiceover)

<div align="center">
<a href="https://github.com/gdsgzdx/lol-hextech-aram-damage/releases/download/v0.4.0/lol-hextech-aram-damage-promo.mp4">
  <img src="assets/promo-cover.png" alt="Watch 1080p Promo Video (00:53)" width="820" />
</a>
<p><em>Click the cover above to watch or download the 53s 1080p promo video (with Chinese narration &amp; subtitles).</em></p>
</div>

## Screenshots

![Dark Theme with Live Profile Splash Art](assets/preview-dark.png)

| Warm Parchment Light Theme + Splash Art | Post-Match Dual-Layer Damage Comparison |
| :---: | :---: |
| ![Light Theme Preview](assets/preview-light.png) | ![Post-Match Settlement Preview](assets/preview-settlement.png) |

## Features

- **Zero-Touch LCU Lobby Sync**: Automatically tracks League of Legends lobby joins, leaves, and host transfers in real time (`127.0.0.1` read-only LCU polling), preserving approved personal multipliers and nightly cumulative stats by player identity (`puuid` / `summonerId`).
- **Flexible ARAM & Hextech ARAM Formats**:
  - **5-Player `2+2+1` Draw**: Randomly splits a 5-stack into two duos and one solo (`×2` solo damage multiplier) with a crisp 450 ms shuffle animation; auto-locks once the match starts.
  - **Solo Mode (1 Player)**: Seamlessly activates when queueing solo (`1/1` instant multiplier approval) and automatically upgrades to `2+2+1` when friends join the lobby.
  - **10-Player Custom (`5v5`)**: Automatically detects Blue/Red sides and runs side-aware grouping.
- **Strict `> 2/3` Multiplier Voting**: Click any player or the inline factor button to expand a non-blocking bottom panel (`1.00×` – `5.00×` slider + presets), preview combined solo `×2` multipliers, and collect strict `> 2/3` votes from eligible non-target players.
- **Post-Match Auto-Settlement & Dual-Layer Bars**: Automatically reads `totalDamageDealtToChampions` when a match ends (handling remakes and deduplicating game IDs), renders dual-layer raw vs. final boosted damage bars, tracks nightly session leaderboards, and copies formatted summaries to clipboard in one click.
- **Refined Warm Dark / Light Themes + Live Profile Splash Art**:
  - Warm charcoal dark theme (`#262624` + `#D97757` terracotta accent) and warm parchment light theme (`#FAF9F5`) with synchronized Win32 DWM titlebar colors (`DwmSetWindowAttribute`).
  - Automatically loads your equipped League profile background skin splash art and circular summoner/champion avatars purely from local `127.0.0.1` LCU endpoints, with 3 backdrop visibility modes (*Ambient*, *Vivid*, *Minimal*).

## Technical Highlights

- **Non-Elevated CN Server LCU Discovery**: When the Tencent/WeGame `LeagueClient\lockfile` is 0 bytes, automatically falls back to Windows `ProcessCommandLineInformation` (`PROCESS_QUERY_LIMITED_INFORMATION` only — no process memory reads) to extract the local loopback port and ephemeral Basic Auth token directly from `LeagueClientUx.exe`.
- **Strict Local-Only Security**:
  - Loopback `127.0.0.1` HTTPS `GET` requests only — proxies and redirects are explicitly disabled.
  - TLS verified against the embedded [Riot Games root certificate](certs/riotgames.pem) without modifying the OS certificate store.
  - Ephemeral LCU tokens are held exclusively in memory, redacted in `Debug` output, and zeroized on `Drop`.
- **Zero-Dependency Native Windows Packaging**: Single self-contained Rust + Slint software-rendered binary with multi-resolution Icon 09 (`16px`–`256px`) compiled into Win32 `.res` resources directly in [`build.rs`](build.rs).

## Measured Footprint & Latency

Benchmarked on Windows 11 with a live League of Legends client, decoded `1215×717` profile splash art, and real summoner avatars loaded in memory:

| Metric | Measured Result |
| :--- | :--- |
| Release Binary Size (`aram-desktop.exe`) | `~14.1 MB` (self-contained, no runtime install) |
| Working Set Memory (with splash art & avatars) | `~35.95 MB` |
| Private Working Set | `~13.64 MB` |
| Idle CPU Usage | `0%` (event-driven timers stopped when idle) |
| Local Profile Splash Art Fetch (`1215×717`) | `22 ms` |
| Local Summoner Avatar Fetch (`300×300`) | `1 ms` |

## Quick Start

### Option 1: Download Prebuilt Windows Binaries (Recommended)

1. Download **`aram-desktop.exe`** (and optional CLI diagnostics tool **`aram-probe.exe`**) from the [v0.4.0 Release page](https://github.com/gdsgzdx/lol-hextech-aram-damage/releases/tag/v0.4.0).
2. Double-click `aram-desktop.exe` — no installation, WebView2, or Node/Electron runtime required. *(If Windows SmartScreen prompts on first launch for an unsigned binary, click **More info → Run anyway**.)*
3. Launch League of Legends and enter an ARAM / Hextech ARAM / Custom lobby; the roster, avatars, and profile splash art sync automatically.

### Option 2: Build from Source

Requires stable Rust (edition 2024) and the Windows MSVC toolchain:

```powershell
git clone https://github.com/gdsgzdx/lol-hextech-aram-damage.git
cd lol-hextech-aram-damage

cargo fmt --check
cargo clippy --release --all-targets -- -D warnings
cargo test --release
cargo build --release
```

Compiled binaries are emitted to `target\release\aram-desktop.exe` and `target\release\aram-probe.exe`.

### CLI Flags

```powershell
# Launch with 5-player demo showcase (no real summoner names shown)
.\aram-desktop.exe --demo

# Launch demo in warm parchment light theme
.\aram-desktop.exe --demo --light

# Jump directly to Settlement (1) or Leaderboard (2) tab
.\aram-desktop.exe --demo --tab 1

# Demo modes for Solo or 10-player custom rooms
.\aram-desktop.exe --demo-solo
.\aram-desktop.exe --demo-10

# Backdrop visibility mode: 0 = Ambient, 1 = Vivid, 2 = Minimal
.\aram-desktop.exe --backdrop-mode 1

# Manually specify LeagueClient installation directory
.\aram-desktop.exe --dir "E:\WeGameApps\英雄联盟\LeagueClient"

# CLI diagnostics (read-only local LCU check)
.\aram-probe.exe --once
.\aram-probe.exe --probe-backdrop
.\aram-probe.exe --probe-avatar
```

## Read-Only Safety & Compliance

- This tool performs **strictly read-only** `GET` requests against the local League Client (`127.0.0.1`). It does **not** inject into game memory, modify client files, automate gameplay, send network traffic to external servers, or persist account credentials.
- `lol-hextech-aram-damage` is an unofficial community utility and is not endorsed by Riot Games or Tencent. League of Legends and all associated assets are trademarks or registered trademarks of Riot Games, Inc.

## License

Licensed under the [MIT License](LICENSE).
