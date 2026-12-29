#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg_attr(target_os = "linux", path = "linux/audio.rs")]
mod audio;
#[cfg_attr(target_os = "linux", path = "linux/autostart.rs")]
mod autostart;
mod config;
mod controller;
mod game_detect;
#[cfg_attr(target_os = "linux", path = "linux/input.rs")]
mod input;
mod runtime;
#[cfg_attr(target_os = "linux", path = "linux/speech.rs")]
mod speech;
mod tray;

use config::Config;
use runtime::{Runtime, RuntimeStatus};
use tauri::{Manager, State};
use tracing::error;

#[tauri::command]
fn get_settings() -> Result<Config, String> {
    Config::load().map_err(|error| format!("{error:#}"))
}

#[tauri::command]
fn save_settings(config: Config, runtime: State<'_, Runtime>) -> Result<(), String> {
    let saved = Config::load().map_err(|error| format!("{error:#}"))?;
    let config = keep_enabled(config, &saved);
    config.save().map_err(|error| format!("{error:#}"))?;
    runtime
        .apply_config(config)
        .map_err(|error| format!("settings were saved, but live application failed: {error:#}"))
}

/// The dashboard holds a stale copy of `enabled`; only the tray may change it.
fn keep_enabled(mut incoming: Config, saved: &Config) -> Config {
    incoming.app.enabled = saved.app.enabled;
    incoming
}

#[tauri::command]
fn get_runtime_status(runtime: State<'_, Runtime>) -> Result<RuntimeStatus, String> {
    runtime.status().map_err(|error| format!("{error:#}"))
}

fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();

    let app = tauri::Builder::default()
        // Must be the first plugin, so a second launch exits before starting an engine.
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            tray::show_dashboard(app)
        }))
        .setup(|app| {
            let runtime = Runtime::spawn(app.handle().clone());
            app.manage(runtime);
            tray::create(app.handle())?;
            if !std::env::args().any(|arg| arg == "--background") {
                tray::show_dashboard(app.handle());
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                if let Err(error) = window.hide() {
                    error!("could not hide the window: {error}");
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            get_settings,
            save_settings,
            get_runtime_status
        ])
        .build(tauri::generate_context!())
        .unwrap_or_else(|error| {
            error!("failed to start zsMixer desktop app: {error}");
            std::process::exit(1);
        });
    app.run(|app, event| {
        // Tauri exits the process without dropping managed state.
        if let tauri::RunEvent::Exit = event {
            app.state::<Runtime>().shutdown();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn save_keeps_tray_enabled_state() {
        let mut saved = Config::default();
        saved.app.enabled = false;
        assert!(!keep_enabled(Config::default(), &saved).app.enabled);
    }
}
