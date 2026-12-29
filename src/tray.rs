use crate::autostart;
use crate::config::Config;
use crate::runtime::Runtime;
use tauri::menu::{CheckMenuItem, Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager};
use tracing::error;

pub fn show_dashboard(app: &AppHandle) {
    let Some(window) = app.get_webview_window("main") else {
        error!("dashboard window is missing");
        return;
    };
    if let Err(error) = window
        .show()
        .and_then(|()| window.unminimize())
        .and_then(|()| window.set_focus())
    {
        error!("could not show the dashboard: {error}");
    }
}

fn engine_enabled() -> bool {
    Config::load().map_or_else(
        |error| {
            error!("could not read settings: {error:#}");
            true
        },
        |config| config.app.enabled,
    )
}

fn set_engine_enabled(app: &AppHandle, enabled: bool) -> anyhow::Result<()> {
    let mut config = Config::load()?;
    config.app.enabled = enabled;
    config.save()?;
    app.state::<Runtime>().apply_config(config)
}

pub fn create(app: &AppHandle) -> tauri::Result<()> {
    let open = MenuItem::with_id(app, "open", "Open dashboard", true, None::<&str>)?;
    let engine = CheckMenuItem::with_id(
        app,
        "engine",
        "Engine enabled",
        true,
        engine_enabled(),
        None::<&str>,
    )?;
    let startup = CheckMenuItem::with_id(
        app,
        "startup",
        if cfg!(windows) {
            "Start with Windows"
        } else {
            "Start at login"
        },
        true,
        autostart::is_enabled(),
        None::<&str>,
    )?;
    let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&open, &engine, &startup, &quit])?;

    let mut tray = TrayIconBuilder::new()
        .tooltip("zsMixer")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_dashboard(tray.app_handle());
            }
        })
        .on_menu_event(move |app, event| {
            // The menu has already flipped a clicked check item.
            match event.id().as_ref() {
                "open" => show_dashboard(app),
                "engine" => {
                    let result = engine
                        .is_checked()
                        .map_err(anyhow::Error::from)
                        .and_then(|checked| set_engine_enabled(app, checked));
                    if let Err(error) = result {
                        error!("could not toggle the engine: {error:#}");
                        if let Err(error) = engine.set_checked(engine_enabled()) {
                            error!("could not update the tray menu: {error}");
                        }
                    }
                }
                "startup" => {
                    let result = startup
                        .is_checked()
                        .map_err(anyhow::Error::from)
                        .and_then(autostart::set);
                    if let Err(error) = result {
                        error!("could not change startup: {error:#}");
                        if let Err(error) = startup.set_checked(autostart::is_enabled()) {
                            error!("could not update the tray menu: {error}");
                        }
                    }
                }
                "quit" => app.exit(0),
                _ => {}
            }
        });
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.build(app)?;
    Ok(())
}
