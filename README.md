# zsMixer

zsMixer is a Windows-only desktop app built with Rust and Tauri. It adjusts Spotify's desktop audio-session volume based on game audio, player input, and voice activity detection.

## Install

Download from [GitHub Releases](https://github.com/zhmdff/zsMixer/releases).

Run `zsMixer-Setup-<version>.exe`. It installs for the current user and does not need administrator rights. **Start zsMixer when Windows starts** is ticked by default; untick it if you do not want that.

## Using zsMixer

zsMixer runs in the background with an icon in the system tray. When started by Windows, no window opens.

- Open the dashboard by clicking the tray icon or by launching zsMixer again.
- Closing the dashboard hides it. The audio engine keeps running.
- Right-click the tray icon for the menu:
  - **Open dashboard**
  - **Engine enabled**: untick to restore Spotify's original volume and leave it alone. The choice is remembered.
  - **Start with Windows**
  - **Quit**: stops zsMixer and restores Spotify's volume when `restore_on_exit` is on.

## Requirements

- Windows 10 version 2004 or later, or Windows 11
- Spotify desktop app
- Stable Rust 1.85 or newer

## Build and run

```powershell
cargo test
cargo run
```

`cargo run` opens the zsMixer window. The live monitor shows the detected game, mix state, game audio level, Spotify sessions, and runtime errors. The settings editor saves to `%APPDATA%\zsMixer\config.toml` and applies valid changes immediately.

The app requires the Microsoft Edge WebView2 Runtime, which is normally preinstalled on supported Windows systems. A release executable can be built with `cargo build --release`.

To build a release executable and per-user Windows installer, install Inno Setup 6 and run:

```powershell
.\scripts\build-installer.ps1
```

The script runs the tests, builds the optimized executable, and writes `dist\zsMixer.exe` and `dist\zsMixer-Setup-<version>.exe`. Pass `-SkipTests` to omit the test run. The installer installs under the current user's LocalAppData, adds Start Menu shortcuts, and does not require administrator rights. Uninstalling removes the startup entry and leaves the user's `%APPDATA%\zsMixer` configuration in place.

The first launch writes `%APPDATA%\zsMixer\config.toml` with defaults. Settings can be changed in the window or by editing this file before the next launch.

Volumes in the config are percentages of Spotify's original session volume (`100` preserves it, `50` halves it). While someone talks, `mid` and `low` are upper limits: music goes lower when needed to stay under the voice. `app.enabled` mirrors the tray's **Engine enabled** item. `games.include` and `games.exclude` contain executable names such as `eldenring.exe`.

## Releasing

Run the **Release** workflow on `main` (GitHub > Actions) and pick patch, minor or major.

## Linux

Scaffold only: CI compiles it, but audio, speech, input and autostart are not implemented, and no Linux download is published. Plan: `docs/superpowers/specs/2026-12-29-linux-release-design.md`.

## MVP scope and limitations

Included: Tauri desktop dashboard and settings editor, Windows audio-session monitoring and Spotify session control, automatic game selection and overrides, keyboard/mouse plus XInput activity, state delays and fades, original-volume restoration, and process-loopback speech detection (Silero VAD by default, WebRTC VAD selectable, automatic gain for quiet dialogue), system-tray controls, and start with Windows.

Deferred: generic HID controllers, and the detector comparison/benchmark tool. The app does not interact with game memory or inject into game processes. Audio capture depends on Windows process loopback support and the shared Windows audio stack.
