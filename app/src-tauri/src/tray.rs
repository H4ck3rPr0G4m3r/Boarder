//! Tray icon: open, switch the live board, stop all, mute mic, quit. Shows a warning icon
//! while an audio device is missing.

use crate::CoreRef;
use tauri::image::Image;
use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager};

fn icon(warn: bool) -> Image<'static> {
    let bytes: &'static [u8] =
        if warn { include_bytes!("../icons/tray-warn.png") } else { include_bytes!("../icons/tray.png") };
    Image::from_bytes(bytes).expect("tray icon")
}

fn menu(app: &AppHandle) -> tauri::Result<Menu<tauri::Wry>> {
    let core = app.state::<CoreRef>().0;
    let boards = core.boards.lock().clone();
    let open = MenuItem::with_id(app, "open", "Open Boarder", true, None::<&str>)?;
    let items: Vec<CheckMenuItem<tauri::Wry>> = boards
        .boards
        .iter()
        .map(|b| CheckMenuItem::with_id(app, format!("board:{}", b.id), &b.name, true, b.id == boards.live, None::<&str>))
        .collect::<tauri::Result<_>>()?;
    let refs: Vec<&dyn tauri::menu::IsMenuItem<tauri::Wry>> = items.iter().map(|i| i as _).collect();
    let board_menu = Submenu::with_items(app, "Live board", true, &refs)?;
    let stop = MenuItem::with_id(app, "stop", "Stop all sounds", true, None::<&str>)?;
    let mute = CheckMenuItem::with_id(app, "mute", "Mute mic", true, core.engine.mic_muted(), None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit Boarder", true, None::<&str>)?;
    let sep1 = PredefinedMenuItem::separator(app)?;
    let sep2 = PredefinedMenuItem::separator(app)?;
    Menu::with_items(app, &[&open, &sep1, &board_menu, &stop, &mute, &sep2, &quit])
}

pub fn build(app: &tauri::App) -> tauri::Result<()> {
    TrayIconBuilder::with_id("tray")
        .icon(icon(false))
        .tooltip("Boarder")
        .menu(&menu(app.handle())?)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, ev| {
            let core = app.state::<CoreRef>().0;
            let id = ev.id.as_ref();
            match id {
                "open" => crate::show_main(app),
                "stop" => core.engine.stop_all(),
                "mute" => {
                    core.engine.set_mic_muted(!core.engine.mic_muted());
                    core.changed();
                }
                "quit" => {
                    core.release_ptt();
                    app.exit(0);
                }
                _ => {
                    if let Some(board) = id.strip_prefix("board:") {
                        core.activate(board, true);
                    }
                }
            }
        })
        .on_tray_icon_event(|tray, ev| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = ev {
                crate::show_main(tray.app_handle());
            }
        })
        .build(app)?;
    refresh(app.handle());
    Ok(())
}

/// Rebuilds the menu, tooltip and icon from the current state.
pub fn refresh(app: &AppHandle) {
    let Some(core) = app.try_state::<CoreRef>().map(|c| c.0) else { return };
    let Some(tray) = app.tray_by_id("tray") else { return };
    let status = core.engine.status();
    let live = core.boards.lock().live().name.clone();
    let warn = status.any_error() || core.settings.lock().routing.call.is_none();
    let mut tip = format!("Boarder: {live}");
    if core.engine.mic_muted() {
        tip.push_str(" (mic muted)");
    }
    if status.call.state == boarder_engine::devices::DevState::Error {
        tip.push_str("\nVirtual cable unavailable");
    } else if status.mic.state == boarder_engine::devices::DevState::Error {
        tip.push_str("\nMicrophone unavailable");
    } else if core.settings.lock().routing.call.is_none() {
        tip.push_str("\nNot set up yet");
    }
    let _ = tray.set_tooltip(Some(tip));
    let _ = tray.set_icon(Some(icon(warn)));
    if let Ok(m) = menu(app) {
        let _ = tray.set_menu(Some(m));
    }
}
