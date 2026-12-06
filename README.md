# Scoop Pilot

A fast, **Windows-native Scoop package manager client** written in Rust, designed with Windows 11 **Mica + Fluent Design** principles and accelerated by [**Mister Download Manager (MDM)**](https://github.com/anefzaoui/misterdownloadmanager).

## Highlights

- **Three-Layer Native Architecture** (inspired by the Argus Windows Native Client architecture):
  - `crates/scoop-view-logic`: Pure Rust UI logic (theme tokens, virtual table filtering/sorting, 8px monotonic numeric column snap & IQR text column width budgeting, preferences, zh-CN/en-US i18n) with **zero Win32/GUI dependencies**.
  - `crates/scoop-engine`: Direct filesystem Scoop manifest & installed-app scanner (reads thousands of bucket manifests in milliseconds without PowerShell overhead), exact Scoop `cache_path` generator, and **Mister Download Manager** CLI + IPC integration.
  - `crates/scoop-desktop`: Windows native host (Win11 22H2 Build 22621+ Mica backdrop with Win10 solid fallback, `--opaque-window`, 48 px custom titlebar with 46 × 32 px native-sized buttons, single-instance guard, dedicated `NOTIFYICON_VERSION_4` system tray thread, native `Segoe UI Variable` + `Microsoft YaHei UI` + `Cascadia Mono` typography, and non-blocking background worker runtime).
- **Mister Download Manager (MDM) Accelerated Downloads**:
  - **Headless CLI mode (default)**: Automatically discovers `misterdownloadmanager-cli.exe` and runs `misterdownloadmanager-cli --json get <URL> -o <scoop_cache_path> -c <1-128> --checksum <algo:hash>`, streaming real-time NDJSON progress (`downloaded`, `size`, `speed`, `connections`, `segments`) directly into the Downloads view.
  - **Running App IPC mode**: Connects to a running MDM GUI instance via `%APPDATA%\misterdownloadmanager\ipc.json` over local `127.0.0.1` TCP with token authentication and idempotent command IDs.
  - **100% Scoop Cache Compatible**: Pre-fetches verified archives straight into Scoop's `cache\` folder using Scoop's exact `$app#$version#$sanitized_url` naming convention, then delegates extraction, shims, `persist` linking, and `pre_install`/`post_install` hooks to `scoop install` / `scoop update`.
  - **Graceful Fallback**: If MDM is not installed, offers one-click `winget install AhmedNefzaoui.MisterDownloadManager` and seamlessly falls back to Scoop's native downloader.

## Workspace Layout

```text
scoop-pilot/
├── resources/theme.json          # Light & Dark Fluent Design Tokens
├── crates/
│   ├── scoop-view-logic/         # Pure UI logic (compiles & tests on any OS)
│   ├── scoop-engine/             # Scoop scanner, cache_path, MDM CLI & IPC driver
│   └── scoop-desktop/            # Windows native Fluent/Mica GUI app
├── scoop/scoop-pilot.json        # Scoop manifest (checkver + autoupdate)
└── .github/workflows/            # CI & x64/arm64 portable release workflows
```

## Building & Running (Windows 10/11)

```powershell
# Run core unit tests (pure logic + Scoop cache/manifest + MDM NDJSON/IPC)
cargo test -p scoop-view-logic -p scoop-engine

# Build and run the Windows native client
cargo run --release -p scoop-desktop --bin scoop-pilot

# Optional: force opaque solid window (disable Mica backdrop)
cargo run --release -p scoop-desktop --bin scoop-pilot -- --opaque-window
```

## Installing Mister Download Manager (Optional, Recommended)

```powershell
winget install AhmedNefzaoui.MisterDownloadManager
```

Once installed, Scoop Pilot automatically detects `misterdownloadmanager-cli.exe` (and any running MDM IPC endpoint) and accelerates package installations and batch updates with up to 128 parallel connections, resume support, proxy/DNS/adapter routing, and hash verification.

## License

MIT — MDM is invoked strictly as an external process / local IPC service (`misterdownloadmanager-cli` / `ipc.json`), keeping licenses cleanly separated.
