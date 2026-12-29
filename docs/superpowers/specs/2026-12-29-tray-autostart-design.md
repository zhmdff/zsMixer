# Tray, background and startup

**Intent:** make zsMixer ready to publish. It starts with Windows if the user wants, runs in the background, and is controlled from the tray.

## Behaviour

- The installer has a "Start zsMixer when Windows starts" checkbox, ticked by default. It writes `HKCU\Software\Microsoft\Windows\CurrentVersion\Run\zsMixer` as `"<exe>" --background`. Uninstall removes it.
- `--background` starts with no window.
- Closing the window hides it. The engine keeps running.
- Launching a second time shows the running app's dashboard (`tauri-plugin-single-instance`).
- Tray: left-click opens the dashboard. Menu: Open dashboard, Engine enabled (check), Start with Windows (check), Quit.
- Disabling the engine restores Spotify's original volume and leaves it alone. The choice persists across restarts.
- README covers install, tray and startup, and drops those from "Deferred".

## Non-goals

Windows service, autostart plugin, generic HID controllers, benchmark tool, license file.

## Approaches

- **Tauri tray plus registry Run value (chosen):** small, per-user, no administrator rights.
- **Autostart plugin:** extra dependency for one registry value.
- **Windows service:** cannot control the user's audio session.
