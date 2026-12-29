# Tray, Background and Startup Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** zsMixer starts with Windows (opt-out), runs in the background and is controlled from the tray.

**Architecture:** A persisted `app.enabled` flag gates the engine loop. A new `src/tray.rs` owns the tray menu and window showing; `src/autostart.rs` owns the registry Run value. The installer writes the same value.

**Tech Stack:** Rust 2024, Tauri 2 (`tray-icon` feature), `tauri-plugin-single-instance` 2, `windows` 0.62, Inno Setup 6.

**Spec:** `docs/superpowers/specs/2026-12-29-tray-autostart-design.md`

## Global Constraints

- Run value: `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`, name `zsMixer`, data `"<exe>" --background`.
- No administrator rights. Only new crate: `tauri-plugin-single-instance`.
- Tray items, in order: `Open dashboard`, `Engine enabled` (check), `Start with Windows` (check), `Quit`.

## Review Focus

- Quit from tray while music is lowered: Spotify returns to original volume (Tauri's exit may skip `Drop`).
- Dashboard "Save" after disabling from tray: engine stays disabled.
- User changes Spotify volume while engine is disabled, then enables: the new volume is the baseline.
- Upgrade after "Start with Windows" was turned off in the tray: installer leaves the box unticked.
- Upgrade or uninstall while zsMixer sits in the tray: installer asks to close it.

---

### Task 1: Engine enable/disable and reliable shutdown

**Files:** Modify `src/config.rs`, `src/audio.rs`, `src/runtime.rs`, `src/main.rs`, `config.example.toml`

**Interfaces — produces:**
- `AppConfig.enabled: bool` (default `true`)
- `AudioBackend::release(&mut self) -> anyhow::Result<()>`: restore originals, then clear `original_volumes` and `last_applied_volumes`
- `Runtime::shutdown(&self)`: send `Shutdown`, join worker; safe to call twice (`worker: Mutex<Option<JoinHandle<()>>>`; `Drop` calls it)
- `main::keep_enabled(incoming: Config, saved: &Config) -> Config`

- [ ] **Step 1: Failing tests** — `config.rs`: `enabled_defaults_to_true` asserts `toml::from_str::<Config>("[app]\nrestore_on_exit = false").unwrap().app.enabled`. `main.rs`:

```rust
#[test]
fn save_keeps_tray_enabled_state() {
    let mut saved = Config::default();
    saved.app.enabled = false;
    assert!(!keep_enabled(Config::default(), &saved).app.enabled);
}
```

- [ ] **Step 2:** `cargo test` — FAIL (no field `enabled`).
- [ ] **Step 3:** Implement the interfaces. `save_settings` loads the saved config and applies `keep_enabled` before saving. In `run_engine`, after draining commands: if `!config.app.enabled`, call `detector.stop()`, `backend.release()`, publish `RuntimeStatus::default()` (`running: false`), sleep 200 ms, `continue`. On re-enable, `Controller::new(&config)` replaces the old controller. In `main`, call `shutdown()` on `tauri::RunEvent::Exit`. Add `enabled = true` under `[app]` in `config.example.toml`.
- [ ] **Step 4:** `cargo test` — PASS.
- [ ] **Step 5:** Commit `feat: allow disabling the audio engine`.

### Task 2: Autostart, tray, background, single instance

**Files:** Create `src/autostart.rs`, `src/tray.rs`; modify `src/main.rs`, `Cargo.toml`, `tauri.conf.json`

**Interfaces:**
- Consumes: `AppConfig.enabled`, `Runtime::apply_config`
- Produces: `autostart::command_line(exe: &Path) -> String`, `autostart::is_enabled() -> bool`, `autostart::set(enabled: bool) -> anyhow::Result<()>`, `tray::create(app: &tauri::AppHandle) -> tauri::Result<()>`, `tray::show_dashboard(app: &tauri::AppHandle)`

- [ ] **Step 1: Failing test** in `autostart.rs`:

```rust
#[test]
fn run_value_quotes_path_and_starts_hidden() {
    assert_eq!(
        command_line(Path::new(r"C:\A B\zsMixer.exe")),
        r#""C:\A B\zsMixer.exe" --background"#
    );
}
```

- [ ] **Step 2:** `cargo test autostart` — FAIL (unresolved).
- [ ] **Step 3:** `autostart.rs` uses `windows::Win32::System::Registry` (add feature `Win32_System_Registry`); deleting a missing value is success.
- [ ] **Step 4:** `tray.rs`: `TrayIconBuilder` with the default window icon and tooltip `zsMixer`; left-button release calls `show_dashboard` (show, unminimize, focus window `main`); the menu does not open on left click. Engine toggle: load config, flip `app.enabled`, save, `apply_config`. A failed toggle logs the error and resets the check to the real state.
- [ ] **Step 5:** `main.rs`: register single-instance first, its callback calling `show_dashboard`. `CloseRequested` hides the window and calls `prevent_close()`. `tauri.conf.json` window gets `"visible": false`; `setup` shows it unless args contain `--background`. Cargo: `tauri = { version = "2", features = ["tray-icon"] }`, `tauri-plugin-single-instance = "2"`.
- [ ] **Step 6:** `cargo test; cargo clippy -- -D warnings` — PASS.
- [ ] **Step 7:** `cargo run -- --background`: no window, tray icon present. Check each menu item, close-to-tray, second launch opens the dashboard, Quit restores Spotify volume.
- [ ] **Step 8:** Commit `feat: add tray, background mode and autostart`.

### Task 3: Installer and README

**Files:** Modify `installer/zsMixer.iss`, `README.md`

- [ ] **Step 1:** Add to the installer:
  - task `startup`, "Start zsMixer when Windows starts", checked
  - `[Registry]` Run value for task `startup` with `uninsdeletevalue`; a second entry with `deletevalue` for `not startup`; a third with `uninsdeletevalue dontcreatekey` and `ValueType: none` so uninstall also removes a tray-created value
  - `[Code]`: on the tasks page, if `{app}\zsMixer.exe` exists and the Run value does not, `WizardSelectTasks('!startup')`
  - `AppMutex=com.zsmixer.desktop-sim` (confirm the name in the single-instance plugin's Windows source; use what is there)
- [ ] **Step 2:** README: install steps, startup checkbox, tray menu, close-to-tray, `app.enabled`; "Closing the window stops the engine" goes, as do tray and launch-at-login under "Deferred".
- [ ] **Step 3:** `.\scripts\build-installer.ps1` — ends with `Build complete:`.
- [ ] **Step 4:** Install, check the ticked box and Run value, sign out and in, reinstall over a running app, uninstall and check the value is gone.
- [ ] **Step 5:** Commit `feat: installer startup option and README`.
