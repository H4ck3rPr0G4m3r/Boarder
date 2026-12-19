//! Boarder: a free, light soundboard. Your mic and your sounds go into a virtual audio cable
//! that Discord or the game uses as its microphone.
//!
//! The audio engine, hotkeys and tray live in Rust. The window is only a control panel: it is
//! destroyed (not hidden) when closed, so WebView2 doesn't sit in memory while you play.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod commands;
mod core;
mod games;
mod market;
mod store;
mod tray;

use tauri::{AppHandle, Manager, RunEvent, WindowEvent};

/// The app state lives for the whole process; a plain `&'static` keeps the hotkey and
/// audio callbacks simple.
pub struct CoreRef(pub &'static core::Core);

/// Development builds (run from cargo's `target` folder) never register to start with
/// Windows; only an installed copy does.
fn is_dev_build() -> bool {
    std::env::current_exe()
        .map(|p| p.components().any(|c| c.as_os_str().eq_ignore_ascii_case("target")))
        .unwrap_or(true)
}

pub fn apply_autostart(app: &AppHandle, enabled: bool) {
    use tauri_plugin_autostart::ManagerExt;
    if is_dev_build() {
        return;
    }
    let launcher = app.autolaunch();
    let res = if enabled { launcher.enable() } else { launcher.disable() };
    if let Err(e) = res {
        tracing::warn!("autostart: {e}");
    }
}

/// Shows the window, creating it if it was closed.
pub fn show_main(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
        return;
    }
    let Some(cfg) = app.config().app.windows.iter().find(|w| w.label == "main").cloned() else { return };
    match tauri::WebviewWindowBuilder::from_config(app, &cfg).and_then(|b| b.build()) {
        Ok(w) => {
            app.state::<CoreRef>().0.set_window_open(true);
            let _ = w.set_focus();
        }
        Err(e) => tracing::error!("open window: {e}"),
    }
}

/// Debug builds log to stderr. Release builds have no console, so they log to a daily file
/// under `<data dir>/logs` (the last 5 are kept). The guard must live until the process ends.
fn init_logging(dir: &std::path::Path) {
    let filter = tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into());
    if cfg!(debug_assertions) {
        tracing_subscriber::fmt().with_env_filter(filter).init();
        return;
    }
    let appender = tracing_appender::rolling::Builder::new()
        .rotation(tracing_appender::rolling::Rotation::DAILY)
        .filename_prefix("boarder")
        .filename_suffix("log")
        .max_log_files(5)
        .build(dir.join("logs"));
    match appender {
        Ok(a) => {
            let (writer, guard) = tracing_appender::non_blocking(a);
            std::mem::forget(guard);
            tracing_subscriber::fmt().with_env_filter(filter).with_ansi(false).with_writer(writer).init();
        }
        Err(_) => tracing_subscriber::fmt().with_env_filter(filter).init(),
    }
}

/// Native error box, since the release app has no console.
fn fatal_box(text: &str) {
    use windows::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW};
    use windows::core::HSTRING;
    unsafe {
        MessageBoxW(None, &HSTRING::from(text), &HSTRING::from("Boarder"), MB_OK | MB_ICONERROR);
    }
}

fn main() {

    // A test run (separate data folder) must not hand off to an installed copy that is
    // already running, so it skips the single-instance check.
    let isolated = std::env::var_os("BOARDER_DATA_DIR").is_some();
    let mut builder = tauri::Builder::default();
    if !isolated {
        builder = builder.plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| show_main(app)));
    }
    builder
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            Some(vec!["--minimized"]),
        ))
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            // BOARDER_DATA_DIR keeps test runs away from your real boards and sounds.
            let dir = match std::env::var_os("BOARDER_DATA_DIR") {
                Some(d) => std::path::PathBuf::from(d),
                None => app.path().app_config_dir()?,
            };
            init_logging(&dir);
            tracing::info!("Boarder {} starting, data dir {}", env!("CARGO_PKG_VERSION"), dir.display());
            let core = match core::Core::new(app.handle().clone(), dir.clone()) {
                Ok(c) => c,
                Err(e) => {
                    tracing::error!("startup failed: {e:#}");
                    fatal_box(&format!(
                        "Boarder couldn't start:\n\n{e:#}\n\nLog files: {}",
                        dir.join("logs").display()
                    ));
                    return Err(e.into());
                }
            };
            let core: &'static core::Core = Box::leak(Box::new(core));
            app.manage(CoreRef(core));
            core.start_background();
            games::watch(move |exe| core.on_foreground(&exe));
            tray::build(app)?;
            apply_autostart(app.handle(), core.settings.lock().start_with_windows);
            // Started with Windows: stay in the tray.
            if !std::env::args().any(|a| a == "--minimized") {
                show_main(app.handle());
            }
            Ok(())
        })
        .on_window_event(|window, ev| {
            if let WindowEvent::Destroyed = ev {
                if window.label() == "main" {
                    let core = window.app_handle().state::<CoreRef>().0;
                    core.set_window_open(false);
                    core.engine.stop_preview();
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_state,
            commands::list_devices,
            commands::save_settings,
            commands::set_mic_muted,
            commands::play,
            commands::stop,
            commands::stop_all,
            commands::stop_preview,
            commands::test_cue,
            commands::preview_sound,
            commands::board_create,
            commands::board_rename,
            commands::board_delete,
            commands::board_activate,
            commands::board_set_games,
            commands::board_set_pads,
            commands::board_add_pads,
            commands::board_remove_pad,
            commands::board_bind,
            commands::sound_update,
            commands::sound_delete,
            commands::sound_peaks,
            commands::import_probe,
            commands::import_load,
            commands::import_preview,
            commands::import_commit,
            commands::market_search,
            commands::market_preview,
            commands::market_add,
            commands::list_running_apps,
            commands::capture_side_button,
            commands::cancel_capture,
            commands::open_url,
            commands::open_sounds_folder,
        ])
        .build(tauri::generate_context!())
        .expect("build tauri app")
        .run(|app, ev| match ev {
            // Closing the window keeps Boarder running in the tray; only "Quit" exits.
            RunEvent::ExitRequested { code: None, api, .. } => api.prevent_exit(),
            RunEvent::Exit => {
                if let Some(c) = app.try_state::<CoreRef>() {
                    c.0.release_ptt();
                }
            }
            _ => {}
        });
}
