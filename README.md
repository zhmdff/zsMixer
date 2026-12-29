# zsMixer

zsMixer is a Windows-only desktop app built with Rust and Tauri. It adjusts Spotify's desktop audio-session volume based on game audio, player input, and WebRTC voice activity detection.

## Requirements

- Windows 10 version 2004 or later, or Windows 11
- Spotify desktop app
- Stable Rust 1.85 or newer

## Build and run

```powershell
cargo test
cargo run
```

`cargo run` opens the zsMixer window. The live monitor shows the detected game, mix state, game audio level, Spotify sessions, and runtime errors. The settings editor saves to `%APPDATA%\zsMixer\config.toml` and applies valid changes immediately. Closing the window stops the audio engine and restores Spotify's original volume when configured to do so.

The app requires the Microsoft Edge WebView2 Runtime, which is normally preinstalled on supported Windows systems. A release executable can be built with `cargo build --release`.

To build a release executable and per-user Windows installer, install Inno Setup 6 and run:

```powershell
.\scripts\build-installer.ps1
```

The script runs the tests, builds the optimized executable, and writes `dist\zsMixer.exe` and `dist\zsMixer-Setup-<version>.exe`. Pass `-SkipTests` to omit the test run. The installer installs under the current user's LocalAppData, adds Start Menu shortcuts, and does not require administrator rights. It leaves the user's `%APPDATA%\zsMixer` configuration in place when uninstalled.

The first launch writes `%APPDATA%\zsMixer\config.toml` with defaults. Settings can be changed in the window or by editing this file before the next launch.

Volumes in the config are percentages of Spotify's original session volume (`100` preserves it, `50` halves it). `games.include` and `games.exclude` contain executable names such as `eldenring.exe`.

## MVP scope and limitations

Included: Tauri desktop dashboard and settings editor, Windows audio-session monitoring and Spotify session control, automatic game selection and overrides, keyboard/mouse plus XInput activity, state delays and fades, original-volume restoration, and process-loopback speech detection through WebRTC VAD.

Deferred: system-tray controls, launch-at-login, generic HID controllers, and the detector comparison/benchmark tool. The app does not interact with game memory or inject into game processes. Audio capture depends on Windows process loopback support and the shared Windows audio stack.
