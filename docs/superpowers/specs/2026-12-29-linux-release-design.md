# Linux port and release workflow: design

**Scope now:** release workflow (Windows) and a Linux scaffold that only compiles. The Linux behaviour below is future work, with no Linux downloads until it exists.

## Intent

Users download zsMixer from GitHub Releases on Windows or Linux. One manual action bumps the version, builds every package and publishes it.

## Goals

- One `workflow_dispatch` release with a `patch` / `minor` / `major` choice.
- Downloads: Windows `Setup.exe` and portable `.exe`; Linux `.AppImage` and `.deb` (x86_64).
- Linux does what Windows does: duck Spotify by game audio, input activity and speech.

## Non-goals

- macOS.
- Native PipeWire backend.
- Focus or fullscreen detection for native Wayland windows.
- ARM builds, code signing, auto-update, Flatpak, Snap or rpm packages.

## Anti-goals

- Windows behaviour changes because of the port.
- A failed build leaves a version commit, tag or half-filled release behind.
- Spotify stays ducked after zsMixer quits normally.

## Approaches

| | Linux backend | Trade-off |
|---|---|---|
| **A (chosen)** | PulseAudio API (also served by PipeWire), X11 for focus | One audio path for most distros; native Wayland windows are not seen |
| B | Native PipeWire and per-desktop Wayland integration | Better Wayland support; much more work, no pure PulseAudio |
| C | Audio only | Smallest; no focus or idle detection |

A was picked for long-run maintenance, with focus and idle detection kept swappable so Wayland support can be added per desktop.

## Order of work

1. Release workflow and CI, Windows only. Users get downloads right away.
2. Split platform code. No behaviour change.
3. Linux audio spike on a real desktop: list streams, set Spotify volume, read one stream's samples. Stop and revisit the design if this fails on PipeWire.
4. Rest of the Linux backend.
5. Add the Linux packages to the release workflow.

## Release workflow

`.github/workflows/release.yml`, run by hand on `main`:

1. Compute the next version. A script writes it to `Cargo.toml`, `Cargo.lock` and `tauri.conf.json`.
2. Build jobs (`windows-latest`, `ubuntu-22.04` for an older glibc) apply that script, test and build. Windows reuses `scripts/build-installer.ps1` and installs Inno Setup.
3. Only if every build passes, a publish job commits the bump, tags `vX.Y.Z`, pushes both and creates the GitHub Release with the files and generated notes.

If `main` moved during the run, the push fails and nothing is published; run it again.

`.github/workflows/ci.yml` builds and tests both platforms on push and pull request (Linux from step 2).

## Platform split

`src/platform/windows/` and `src/platform/linux/` export the same types for audio sessions, speech capture, input and autostart, chosen with `cfg`. `controller`, `game_detect`, `runtime`, `config`, `tray` and the UI stay shared. Windows dependencies move under `[target.'cfg(windows)'.dependencies]`.

Only focus and idle detection get traits, because Linux picks an implementation at run time.

## Linux behaviour

**Audio** (`libpulse-binding`): each sink input is a session. Levels and speech samples come from a monitor stream on that sink input; speech uses the same WebRTC VAD. Volume is the original stream volume times the controller's fraction. Restore on quit and on SIGTERM/SIGINT. Reconnect if the audio server restarts.

**Process names:** for Wine/Proton, take the `.exe` name from `/proc/<pid>/cmdline`; otherwise the binary name. Spotify is matched by binary or application name, because sandboxed builds report other process IDs.

**Focus and fullscreen:** X11 (`x11rb`), including XWayland. If the window's process ID differs from the audio stream's, match on process name. Without an X display, both are false and audio-only selection still works. The include list covers games it misses.

**Idle:** first that works of GNOME's Mutter IdleMonitor (D-Bus), Wayland `ext-idle-notify` input-idle, X11 screensaver extension. If none works, treat the user as active (never fade for a false cutscene) and show the reason in the dashboard.

**Gamepads:** `gilrs`, same deadzone rule.

**Autostart:** `~/.config/autostart/zsMixer.desktop` with `--background`; use `$APPIMAGE` as the path when set. Menu label reads "Start at login".

**Config:** `$XDG_CONFIG_HOME/zsMixer/config.toml`, else `~/.config/zsMixer/config.toml`. Default exclude list uses Linux process names. UI text stops saying ".exe" on Linux.

**Tray:** Linux sends no tray click events, so the menu is the way in. On desktops without a tray (stock GNOME), launching zsMixer again opens the dashboard.

**Packaging:** `tauri.linux.conf.json` enables bundling for `appimage` and `deb`; add PNG icons; the `.deb` declares the PulseAudio and appindicator libraries.

## Testing

Unit tests for version bumping, process-name parsing and the autostart file. CI proves Linux compiles and passes them. It cannot prove ducking works: that needs a real Linux desktop with Spotify and a game, checked on PipeWire.

**Open:** which Linux machine does that. Steps 1 and 2 do not need one; step 3 does.

## Left to the builder

File layout inside `platform/`, version script language, release note format, README wording.
