#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod audio;
mod config;
mod controller;
mod game_detect;
mod input;
mod runtime;
mod speech;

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
    config.save().map_err(|error| format!("{error:#}"))?;
    runtime
        .apply_config(config)
        .map_err(|error| format!("settings were saved, but live application failed: {error:#}"))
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
        .setup(|app| {
            let runtime = Runtime::spawn(app.handle().clone());
            app.manage(runtime);
            Ok(())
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
    app.run(|_, _| {});
}
