//! Blitzeur v0.1: templat teks cepat untuk Windows.
//!
//! Ctrl+U membuka Quick Panel, Enter menempel templat ke aplikasi
//! yang tadi aktif, Ctrl+O menempel ulang item terakhir. Jendela
//! utama mengelola folder dan templat. Semua data lokal di SQLite.

mod db;
mod paste;

use std::sync::Mutex;
use std::time::{Duration, Instant};

use tauri::{
    menu::{MenuBuilder, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Manager, PhysicalPosition, WebviewWindow, WindowEvent,
};

struct AppState {
    db: Mutex<db::Db>,
    /// HWND jendela tujuan, dicatat sebelum panel dibuka.
    target: Mutex<Option<isize>>,
    /// Pesan yang menunggu ditampilkan panel (mis. tempel diblokir).
    pending_message: Mutex<Option<String>>,
    /// Kapan panel terakhir ditampilkan, untuk menahan sembunyi
    /// otomatis sesaat sesudah dibuka.
    panel_shown_at: Mutex<Option<Instant>>,
}

fn lock_db<'a>(state: &'a AppState) -> std::sync::MutexGuard<'a, db::Db> {
    state.db.lock().unwrap_or_else(|e| e.into_inner())
}

// ---------- perintah IPC ----------

#[tauri::command]
fn list_items(state: tauri::State<'_, AppState>, query: Option<String>) -> Result<Vec<db::Item>, String> {
    let db = lock_db(&state);
    db::list_items(&db, query.as_deref())
}

#[tauri::command]
fn list_folders(state: tauri::State<'_, AppState>) -> Result<Vec<db::Folder>, String> {
    let db = lock_db(&state);
    db::list_folders(&db)
}

#[tauri::command]
fn save_item(
    state: tauri::State<'_, AppState>,
    id: Option<i64>,
    folder_id: Option<i64>,
    name: String,
    body: String,
    pinned: bool,
) -> Result<i64, String> {
    let db = lock_db(&state);
    db::save_item(&db, id, folder_id, &name, &body, pinned)
}

#[tauri::command]
fn delete_item(state: tauri::State<'_, AppState>, id: i64) -> Result<(), String> {
    let db = lock_db(&state);
    db::delete_item(&db, id)
}

#[tauri::command]
fn save_folder(state: tauri::State<'_, AppState>, id: Option<i64>, name: String) -> Result<i64, String> {
    let db = lock_db(&state);
    db::save_folder(&db, id, &name)
}

#[tauri::command]
fn delete_folder(state: tauri::State<'_, AppState>, id: i64) -> Result<(), String> {
    let db = lock_db(&state);
    db::delete_folder(&db, id)
}

#[tauri::command]
fn take_pending_message(state: tauri::State<'_, AppState>) -> Option<String> {
    state
        .pending_message
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .take()
}

#[tauri::command]
fn hide_panel(app: AppHandle) {
    if let Some(panel) = app.get_webview_window("panel") {
        let _ = panel.hide();
    }
}

#[tauri::command]
fn open_main(app: AppHandle) {
    show_main(&app);
}

/// Salin templat ke clipboard saja, tanpa menempel.
#[tauri::command]
fn copy_item(app: AppHandle, state: tauri::State<'_, AppState>, id: i64) -> Result<(), String> {
    let body = {
        let db = lock_db(&state);
        let item = db::get_item(&db, id)?.ok_or_else(|| "Templat tidak ditemukan.".to_string())?;
        item.body
    };
    paste::write_clipboard_text(&body)?;
    {
        let db = lock_db(&state);
        let _ = db::mark_used(&db, id);
    }
    if let Some(panel) = app.get_webview_window("panel") {
        let _ = panel.hide();
    }
    Ok(())
}

/// Tempel templat ke jendela tujuan yang dicatat saat panel dibuka.
/// Jalan di thread terpisah supaya UI dan hotkey tidak ikut menunggu.
#[tauri::command]
fn paste_item(app: AppHandle, state: tauri::State<'_, AppState>, id: i64) -> Result<(), String> {
    let target = *state.target.lock().unwrap_or_else(|e| e.into_inner());
    start_paste(app, id, target);
    Ok(())
}

fn start_paste(app: AppHandle, item_id: i64, target: Option<isize>) {
    if let Some(panel) = app.get_webview_window("panel") {
        let _ = panel.hide();
    }
    std::thread::spawn(move || {
        let body = {
            let state = app.state::<AppState>();
            let db = lock_db(&state);
            match db::get_item(&db, item_id) {
                Ok(Some(item)) => item.body,
                Ok(None) => {
                    set_pending(&app, "Templat tidak ditemukan.".to_string());
                    show_panel_again(&app);
                    return;
                }
                Err(e) => {
                    set_pending(&app, e);
                    show_panel_again(&app);
                    return;
                }
            }
        };
        match paste::paste_text(target, &body) {
            Ok(()) => {
                let state = app.state::<AppState>();
                let db = lock_db(&state);
                let _ = db::mark_used(&db, item_id);
            }
            Err(message) => {
                set_pending(&app, message);
                show_panel_again(&app);
            }
        }
    });
}

fn set_pending(app: &AppHandle, message: String) {
    let state = app.state::<AppState>();
    *state
        .pending_message
        .lock()
        .unwrap_or_else(|e| e.into_inner()) = Some(message);
}

/// Tampilkan panel lagi sesudah tempel gagal, di thread utama.
fn show_panel_again(app: &AppHandle) {
    let app2 = app.clone();
    let _ = app.run_on_main_thread(move || {
        show_panel(&app2, false);
    });
}

// ---------- jendela ----------

fn show_main(app: &AppHandle) {
    if let Some(panel) = app.get_webview_window("panel") {
        let _ = panel.hide();
    }
    if let Some(main) = app.get_webview_window("main") {
        let _ = main.unminimize();
        let _ = main.show();
        let _ = main.set_focus();
    }
}

/// Tampilkan panel. `capture_target` mencatat jendela yang sedang
/// aktif sebagai tujuan tempel; dimatikan saat panel ditampilkan lagi
/// sesudah tempel gagal, supaya tujuan lama tidak tertimpa panel.
fn show_panel(app: &AppHandle, capture_target: bool) {
    let Some(panel) = app.get_webview_window("panel") else {
        return;
    };
    if capture_target {
        if let Some(state) = app.try_state::<AppState>() {
            *state.target.lock().unwrap_or_else(|e| e.into_inner()) =
                paste::foreground_hwnd();
        }
    }
    position_panel(&panel);
    if let Some(state) = app.try_state::<AppState>() {
        *state
            .panel_shown_at
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some(Instant::now());
    }
    let _ = panel.show();
    let _ = panel.set_focus();
}

fn toggle_panel(app: &AppHandle) {
    if let Some(panel) = app.get_webview_window("panel") {
        if panel.is_visible().unwrap_or(false) {
            let _ = panel.hide();
            return;
        }
    }
    show_panel(app, true);
}

/// Panel muncul dekat kursor, digeser supaya tidak keluar layar
/// utama. Perkiraan sederhana untuk v0.1.
fn position_panel(panel: &WebviewWindow) {
    let Some((cx, cy)) = paste::cursor_pos() else {
        let _ = panel.center();
        return;
    };
    let size = panel.outer_size().unwrap_or(tauri::PhysicalSize {
        width: 470,
        height: 520,
    });
    let mut x = cx - (size.width as i32) / 2;
    let mut y = cy + 16;
    if let Ok(Some(monitor)) = panel.primary_monitor() {
        let mpos = monitor.position();
        let msize = monitor.size();
        let max_x = mpos.x + msize.width as i32 - size.width as i32;
        let max_y = mpos.y + msize.height as i32 - size.height as i32;
        x = x.clamp(mpos.x, max_x.max(mpos.x));
        y = y.clamp(mpos.y, max_y.max(mpos.y));
    }
    let _ = panel.set_position(PhysicalPosition::new(x, y));
}

fn build_tray(app: &AppHandle) -> tauri::Result<()> {
    let open_item = MenuItem::with_id(app, "tray-open", "Buka Blitzeur", true, None::<&str>)?;
    let panel_item =
        MenuItem::with_id(app, "tray-panel", "Panel cepat (Ctrl+U)", true, None::<&str>)?;
    let quit_item = MenuItem::with_id(app, "tray-quit", "Keluar", true, None::<&str>)?;
    let menu = MenuBuilder::new(app)
        .item(&open_item)
        .item(&panel_item)
        .separator()
        .item(&quit_item)
        .build()?;
    let mut builder = TrayIconBuilder::with_id("main-tray")
        .tooltip("Blitzeur")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "tray-open" => show_main(app),
            "tray-panel" => show_panel(app, true),
            "tray-quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_main(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    builder.build(app)?;
    Ok(())
}

fn handle_ctrl_o(app: &AppHandle) {
    // Kalau panel sedang terbuka, jendela foreground adalah panel itu
    // sendiri; pakai tujuan yang dicatat saat panel dibuka.
    let panel_visible = app
        .get_webview_window("panel")
        .and_then(|p| p.is_visible().ok())
        .unwrap_or(false);
    let target = if panel_visible {
        app.try_state::<AppState>().and_then(|state| {
            *state.target.lock().unwrap_or_else(|e| e.into_inner())
        })
    } else {
        paste::foreground_hwnd()
    };
    let last = {
        let state = app.state::<AppState>();
        let db = lock_db(&state);
        db::last_used_item(&db)
    };
    match last {
        Ok(Some(item)) => {
            if let Some(state) = app.try_state::<AppState>() {
                *state.target.lock().unwrap_or_else(|e| e.into_inner()) = target;
            }
            start_paste(app.clone(), item.id, target);
        }
        Ok(None) => {
            set_pending(
                app,
                "Belum ada templat yang pernah ditempel. Tekan Ctrl+U untuk memilih.".to_string(),
            );
            show_panel(app, true);
        }
        Err(e) => {
            set_pending(app, e);
            show_panel(app, true);
        }
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        // Satu instance saja: menjalankan Blitzeur kedua kali cukup
        // menampilkan jendela yang sudah ada.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            show_main(app);
        }))
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, shortcut, event| {
                    use tauri_plugin_global_shortcut::{Code, Modifiers, ShortcutState};
                    if event.state() != ShortcutState::Pressed {
                        return;
                    }
                    if shortcut.mods != Modifiers::CONTROL {
                        return;
                    }
                    match shortcut.key {
                        Code::KeyU => toggle_panel(app),
                        Code::KeyO => handle_ctrl_o(app),
                        _ => {}
                    }
                })
                .build(),
        )
        .invoke_handler(tauri::generate_handler![
            list_items,
            list_folders,
            save_item,
            delete_item,
            save_folder,
            delete_folder,
            take_pending_message,
            hide_panel,
            open_main,
            copy_item,
            paste_item
        ])
        .on_window_event(|window, event| match event {
            WindowEvent::CloseRequested { api, .. } => {
                // Tutup jendela = sembunyi. Keluar hanya dari tray.
                api.prevent_close();
                let _ = window.hide();
            }
            WindowEvent::Focused(false) => {
                if window.label() == "panel" {
                    let app = window.app_handle();
                    let recently_shown = app
                        .try_state::<AppState>()
                        .and_then(|state| {
                            *state
                                .panel_shown_at
                                .lock()
                                .unwrap_or_else(|e| e.into_inner())
                        })
                        .map(|t| t.elapsed() < Duration::from_millis(400))
                        .unwrap_or(false);
                    if !recently_shown {
                        let _ = window.hide();
                    }
                }
            }
            _ => {}
        })
        .setup(|app| {
            let data_dir = app.path().app_data_dir()?;
            std::fs::create_dir_all(&data_dir)?;
            let (db, first_run) = db::open(&data_dir.join("blitzeur.db"))
                .map_err(|e| -> Box<dyn std::error::Error> { e.into() })?;
            app.manage(AppState {
                db: Mutex::new(db),
                target: Mutex::new(None),
                pending_message: Mutex::new(None),
                panel_shown_at: Mutex::new(None),
            });

            build_tray(app.handle())?;

            {
                use tauri_plugin_global_shortcut::{
                    Code, GlobalShortcutExt, Modifiers, Shortcut,
                };
                let shortcuts = [
                    Shortcut::new(Some(Modifiers::CONTROL), Code::KeyU),
                    Shortcut::new(Some(Modifiers::CONTROL), Code::KeyO),
                ];
                if let Err(e) = app.handle().global_shortcut().register_multiple(shortcuts) {
                    // Kemungkinan Ctrl+U/Ctrl+O sudah dipakai aplikasi
                    // lain. Aplikasi tetap jalan lewat tray.
                    set_pending(
                        app.handle(),
                        format!(
                            "Hotkey Ctrl+U atau Ctrl+O tidak bisa didaftarkan, mungkin dipakai aplikasi lain. ({e})"
                        ),
                    );
                }
            }

            if first_run {
                show_main(app.handle());
            }
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("gagal menjalankan Blitzeur");
}
