//! Blitzeur: templat teks cepat untuk Windows.
//!
//! Hotkey panel (bawaan Ctrl+U) membuka Quick Panel di tengah
//! monitor jendela tujuan, Enter menempel templat atau riwayat
//! clipboard ke aplikasi yang tadi aktif, hotkey terakhir (bawaan
//! Ctrl+O) menempel ulang item terakhir. Jendela utama mengelola
//! folder, templat, riwayat, dan pengaturan. Semua data lokal di
//! SQLite.

mod clipboard;
mod db;
mod i18n;
mod macros;
mod paste;
mod update;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::{
    menu::{MenuBuilder, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, LogicalPosition, LogicalSize, Manager, PhysicalPosition, WebviewWindow, WindowEvent,
};
use tauri_plugin_autostart::ManagerExt as _;
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, Shortcut, ShortcutState};

/// Argumen yang ditulis pendaftaran mulai otomatis. Kehadirannya
/// menandai peluncuran dari Windows saat login, bukan dibuka manual.
const AUTOSTART_ARG: &str = "--autostart";

/// Apakah daftar argumen ini berasal dari mulai otomatis.
fn launched_via_autostart<I, S>(args: I) -> bool
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    args.into_iter().any(|arg| arg.as_ref() == AUTOSTART_ARG)
}

/// Jendela utama hanya ditampilkan saat pertama kali jalan dan
/// dibuka manual. Mulai otomatis selalu langsung ke tray, termasuk
/// pada jalan pertama sesudah sakelar dinyalakan.
fn should_show_main_on_start(first_run: bool, via_autostart: bool) -> bool {
    first_run && !via_autostart
}

/// Tindakan pendaftaran yang perlu dilakukan untuk mencapai keadaan
/// yang diminta: Some(true) daftarkan, Some(false) hapus, None
/// keadaan sebenarnya sudah sesuai.
fn autostart_action(current: bool, desired: bool) -> Option<bool> {
    if current == desired {
        None
    } else {
        Some(desired)
    }
}

pub(crate) struct AppState {
    db: Mutex<db::Db>,
    /// HWND jendela tujuan, dicatat sebelum panel dibuka.
    target: Mutex<Option<isize>>,
    /// Pesan yang menunggu ditampilkan panel (mis. tempel diblokir).
    pending_message: Mutex<Option<String>>,
    /// Kapan panel terakhir ditampilkan, untuk menahan sembunyi
    /// otomatis sesaat sesudah dibuka.
    panel_shown_at: Mutex<Option<Instant>>,
    /// Hotkey aktif (panel, item terakhir). Handler shortcut
    /// membandingkan dengan ini, bukan angka tetap.
    hotkeys: Mutex<(Shortcut, Shortcut)>,
    /// Item menu tray (buka, panel, keluar), untuk memperbarui
    /// label hotkey dan bahasa.
    tray_items: Mutex<Option<(
        MenuItem<tauri::Wry>,
        MenuItem<tauri::Wry>,
        MenuItem<tauri::Wry>,
        MenuItem<tauri::Wry>,
    )>>,
    /// Alur makro yang sedang menunggu pilihan List atau konfirmasi
    /// Open di panel. Konteksnya dibekukan di sini.
    pending_macro: Mutex<Option<PendingMacro>>,
    /// Satu langkah alur makro diproses pada satu waktu.
    macro_flow_lock: Mutex<()>,
    /// Satu aksi tempel/salin berjalan pada satu waktu.
    action_busy: Arc<AtomicBool>,
    /// Item yang harus dibuka panel sebagai alur makro, diisi
    /// hotkey item terakhir bila templatnya berisi List/Open.
    pending_macro_item: Mutex<Option<i64>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FlowMode {
    Paste,
    Copy,
}

/// Alur makro tertunda. Isi templat, konteks, pilihan, dan hasil
/// olahan Open dibekukan di backend. Konfirmasi frontend hanya
/// memakai hasil ini sekali, tidak mengolah ulang.
#[derive(Clone)]
struct PendingMacro {
    item_id: i64,
    mode: FlowMode,
    body: String,
    ctx: macros::MacroContext,
    choices: Vec<usize>,
    options: Vec<String>,
    expansion: Option<macros::Expansion>,
    targets: Vec<String>,
    target: Option<isize>,
    created_at: Instant,
}

const PENDING_MACRO_TTL: Duration = Duration::from_secs(60);

fn pending_expired(pending: &PendingMacro, now: Instant) -> bool {
    now.duration_since(pending.created_at) > PENDING_MACRO_TTL
}

/// Penjaga single-flight aksi. Drop membuka lagi, termasuk saat
/// thread tempel selesai atau gagal.
struct ActionGuard {
    busy: Arc<AtomicBool>,
}

impl Drop for ActionGuard {
    fn drop(&mut self) {
        self.busy.store(false, Ordering::SeqCst);
    }
}

fn try_acquire_action(state: &AppState) -> Option<ActionGuard> {
    state
        .action_busy
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .ok()
        .map(|_| ActionGuard { busy: Arc::clone(&state.action_busy) })
}

fn action_busy_error() -> String {
    i18n::tr(
        "Aksi sebelumnya masih berjalan. Tunggu sebentar.",
        "The previous action is still running. Wait a moment.",
    )
    .to_string()
}

pub(crate) fn lock_db<'a>(state: &'a AppState) -> std::sync::MutexGuard<'a, db::Db> {
    state.db.lock().unwrap_or_else(|e| e.into_inner())
}

fn default_panel_shortcut() -> Shortcut {
    Shortcut::new(Some(Modifiers::CONTROL), Code::KeyU)
}

fn default_last_shortcut() -> Shortcut {
    Shortcut::new(Some(Modifiers::CONTROL), Code::KeyO)
}

// ---------- pengaturan ----------

#[derive(Debug, Clone, Serialize)]
pub struct Settings {
    pub panel_width: f64,
    pub panel_height: f64,
    pub main_width: f64,
    pub main_height: f64,
    pub panel_list_width: f64,
    pub hotkey_panel: String,
    pub hotkey_last: String,
    pub history_enabled: bool,
    pub history_paused: bool,
    pub history_privacy_notice_pending: bool,
    /// Bahasa antarmuka: "id" atau "en".
    pub language: String,
    /// Tema antarmuka: "dark", "light", atau "system".
    pub theme: String,
    /// Urutan templat: "name", "last_used", atau "last_updated".
    pub template_order: String,
    /// Cek update otomatis sekali sehari saat aplikasi dibuka.
    /// Bawaan nyala; mati berarti nol permintaan jaringan kecuali
    /// tombol cek manual di Pengaturan.
    pub update_check_enabled: bool,
    /// Kapan update terakhir berhasil dicek (epoch detik).
    pub update_last_checked_at: Option<i64>,
    /// Versi rilis terbaru dari cek terakhir yang berhasil.
    pub update_latest_version: Option<String>,
    /// Ada versi lebih baru dari yang sedang jalan.
    pub update_available: bool,
    /// Key cabang tree yang tertutup ("folder:3", "none",
    /// "pinned", "history"). Berbagi antara panel dan jendela
    /// utama supaya keadaan buka-tutupnya sama di dua tempat.
    pub tree_closed: Vec<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            panel_width: 860.0,
            panel_height: 560.0,
            main_width: 1020.0,
            main_height: 680.0,
            panel_list_width: 340.0,
            hotkey_panel: "ctrl+u".to_string(),
            hotkey_last: "ctrl+o".to_string(),
            history_enabled: false,
            history_paused: false,
            history_privacy_notice_pending: false,
            language: "id".to_string(),
            theme: "dark".to_string(),
            template_order: "name".to_string(),
            update_check_enabled: true,
            update_last_checked_at: None,
            update_latest_version: None,
            update_available: false,
            tree_closed: Vec::new(),
        }
    }
}

/// Jepit ukuran jendela ke batas wajar. None untuk label tak dikenal.
fn clamp_window_size(label: &str, width: f64, height: f64) -> Option<(f64, f64)> {
    let (min_width, min_height) = match label {
        "panel" => (420.0, 440.0),
        "main" => (760.0, 520.0),
        _ => return None,
    };
    let width = if width.is_finite() { width } else { min_width };
    let height = if height.is_finite() { height } else { min_height };
    Some((
        width.clamp(min_width, 4000.0),
        height.clamp(min_height, 4000.0),
    ))
}

fn clamp_panel_list_width(width: f64) -> f64 {
    if width.is_finite() {
        width.clamp(220.0, 900.0)
    } else {
        340.0
    }
}

/// Tema yang sah; nilai lain atau kosong jadi gelap, bawaan lama.
fn normalize_theme(value: Option<&str>) -> String {
    match value {
        Some("light") => "light".to_string(),
        Some("system") => "system".to_string(),
        _ => "dark".to_string(),
    }
}

fn load_settings(database: &db::Db) -> Settings {
    let defaults = Settings::default();
    let get_f64 = |key: &str, fallback: f64| {
        db::get_setting(database, key)
            .and_then(|value| value.parse::<f64>().ok())
            .filter(|value| value.is_finite())
            .unwrap_or(fallback)
    };
    let get_hotkey = |key: &str, fallback: &str| {
        db::get_setting(database, key)
            .and_then(|value| parse_hotkey(&value).ok())
            .map(|shortcut| canonical_hotkey(&shortcut))
            .unwrap_or_else(|| fallback.to_string())
    };
    let (panel_width, panel_height) = clamp_window_size(
        "panel",
        get_f64("panel_width", defaults.panel_width),
        get_f64("panel_height", defaults.panel_height),
    )
    .unwrap_or((defaults.panel_width, defaults.panel_height));
    let (main_width, main_height) = clamp_window_size(
        "main",
        get_f64("main_width", defaults.main_width),
        get_f64("main_height", defaults.main_height),
    )
    .unwrap_or((defaults.main_width, defaults.main_height));
    let privacy = db::history_privacy_state(database);
    let language = i18n::Language::from_setting(
        db::get_setting(database, "language").as_deref(),
    );
    Settings {
        panel_width,
        panel_height,
        main_width,
        main_height,
        panel_list_width: clamp_panel_list_width(get_f64(
            "panel_list_width",
            defaults.panel_list_width,
        )),
        hotkey_panel: get_hotkey("hotkey_panel", &defaults.hotkey_panel),
        hotkey_last: get_hotkey("hotkey_last", &defaults.hotkey_last),
        history_enabled: privacy.enabled,
        history_paused: privacy.paused,
        history_privacy_notice_pending: privacy.notice_pending,
        language: language.as_setting().to_string(),
        theme: normalize_theme(db::get_setting(database, "theme").as_deref()),
        template_order: db::TemplateOrder::from_setting(
            db::get_setting(database, "template_order").as_deref(),
        )
        .as_setting()
        .to_string(),
        // Bawaan nyala: hanya "0" yang mematikannya.
        update_check_enabled: db::get_setting(database, "update_check_enabled").as_deref()
            != Some("0"),
        update_last_checked_at: db::get_setting(database, "update_last_checked_at")
            .and_then(|value| value.parse::<i64>().ok())
            .filter(|value| *value > 0),
        update_latest_version: db::get_setting(database, "update_latest_version")
            .filter(|value| update::release_url_for(value).is_some()),
        update_available: db::get_setting(database, "update_latest_version")
            .map(|latest| update::is_newer(&latest, env!("CARGO_PKG_VERSION")))
            .unwrap_or(false),
        tree_closed: parse_tree_closed(
            db::get_setting(database, "tree_closed").as_deref().unwrap_or(""),
        ),
    }
}

/// Key cabang tree yang sah. Bentuk lain dibuang saat dibaca dan
/// saat disimpan, supaya setting rusak tidak merusak daftar.
fn valid_tree_key(key: &str) -> bool {
    if matches!(key, "pinned" | "none" | "history") {
        return true;
    }
    match key.strip_prefix("folder:") {
        Some(id) => !id.is_empty() && id.chars().all(|c| c.is_ascii_digit()),
        None => false,
    }
}

/// Setting tree_closed disimpan sebagai key dipisah koma.
fn parse_tree_closed(raw: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for key in raw.split(',') {
        let key = key.trim();
        if valid_tree_key(key) && !out.iter().any(|k| k == key) {
            out.push(key.to_string());
        }
        if out.len() >= 200 {
            break;
        }
    }
    out
}

// ---------- hotkey: parse, label, bentuk kanonis ----------

fn parse_key(name: &str) -> Result<Code, String> {
    let mut chars = name.chars();
    if let (Some(single), None) = (chars.next(), chars.next()) {
        return match single {
            'a' => Ok(Code::KeyA),
            'b' => Ok(Code::KeyB),
            'c' => Ok(Code::KeyC),
            'd' => Ok(Code::KeyD),
            'e' => Ok(Code::KeyE),
            'f' => Ok(Code::KeyF),
            'g' => Ok(Code::KeyG),
            'h' => Ok(Code::KeyH),
            'i' => Ok(Code::KeyI),
            'j' => Ok(Code::KeyJ),
            'k' => Ok(Code::KeyK),
            'l' => Ok(Code::KeyL),
            'm' => Ok(Code::KeyM),
            'n' => Ok(Code::KeyN),
            'o' => Ok(Code::KeyO),
            'p' => Ok(Code::KeyP),
            'q' => Ok(Code::KeyQ),
            'r' => Ok(Code::KeyR),
            's' => Ok(Code::KeyS),
            't' => Ok(Code::KeyT),
            'u' => Ok(Code::KeyU),
            'v' => Ok(Code::KeyV),
            'w' => Ok(Code::KeyW),
            'x' => Ok(Code::KeyX),
            'y' => Ok(Code::KeyY),
            'z' => Ok(Code::KeyZ),
            '0' => Ok(Code::Digit0),
            '1' => Ok(Code::Digit1),
            '2' => Ok(Code::Digit2),
            '3' => Ok(Code::Digit3),
            '4' => Ok(Code::Digit4),
            '5' => Ok(Code::Digit5),
            '6' => Ok(Code::Digit6),
            '7' => Ok(Code::Digit7),
            '8' => Ok(Code::Digit8),
            '9' => Ok(Code::Digit9),
            _ => Err(if i18n::language().is_english() {
                format!("Unknown key \"{name}\".")
            } else {
                format!("Tombol \"{name}\" tidak dikenal.")
            }),
        };
    }
    match name {
        "space" => Ok(Code::Space),
        "enter" => Ok(Code::Enter),
        "tab" => Ok(Code::Tab),
        "escape" => Ok(Code::Escape),
        "f1" => Ok(Code::F1),
        "f2" => Ok(Code::F2),
        "f3" => Ok(Code::F3),
        "f4" => Ok(Code::F4),
        "f5" => Ok(Code::F5),
        "f6" => Ok(Code::F6),
        "f7" => Ok(Code::F7),
        "f8" => Ok(Code::F8),
        "f9" => Ok(Code::F9),
        "f10" => Ok(Code::F10),
        "f11" => Ok(Code::F11),
        "f12" => Ok(Code::F12),
        "arrowup" => Ok(Code::ArrowUp),
        "arrowdown" => Ok(Code::ArrowDown),
        "arrowleft" => Ok(Code::ArrowLeft),
        "arrowright" => Ok(Code::ArrowRight),
        "home" => Ok(Code::Home),
        "end" => Ok(Code::End),
        "pageup" => Ok(Code::PageUp),
        "pagedown" => Ok(Code::PageDown),
        "insert" => Ok(Code::Insert),
        "delete" => Ok(Code::Delete),
        "backspace" => Ok(Code::Backspace),
        "minus" => Ok(Code::Minus),
        "equal" => Ok(Code::Equal),
        "comma" => Ok(Code::Comma),
        "period" => Ok(Code::Period),
        "slash" => Ok(Code::Slash),
        "backslash" => Ok(Code::Backslash),
        "semicolon" => Ok(Code::Semicolon),
        "quote" => Ok(Code::Quote),
        "bracketleft" => Ok(Code::BracketLeft),
        "bracketright" => Ok(Code::BracketRight),
        "backquote" => Ok(Code::Backquote),
        _ => Err(if i18n::language().is_english() {
                format!("Unknown key \"{name}\".")
            } else {
                format!("Tombol \"{name}\" tidak dikenal.")
            }),
    }
}

fn code_name(code: Code) -> Option<&'static str> {
    Some(match code {
        Code::KeyA => "a",
        Code::KeyB => "b",
        Code::KeyC => "c",
        Code::KeyD => "d",
        Code::KeyE => "e",
        Code::KeyF => "f",
        Code::KeyG => "g",
        Code::KeyH => "h",
        Code::KeyI => "i",
        Code::KeyJ => "j",
        Code::KeyK => "k",
        Code::KeyL => "l",
        Code::KeyM => "m",
        Code::KeyN => "n",
        Code::KeyO => "o",
        Code::KeyP => "p",
        Code::KeyQ => "q",
        Code::KeyR => "r",
        Code::KeyS => "s",
        Code::KeyT => "t",
        Code::KeyU => "u",
        Code::KeyV => "v",
        Code::KeyW => "w",
        Code::KeyX => "x",
        Code::KeyY => "y",
        Code::KeyZ => "z",
        Code::Digit0 => "0",
        Code::Digit1 => "1",
        Code::Digit2 => "2",
        Code::Digit3 => "3",
        Code::Digit4 => "4",
        Code::Digit5 => "5",
        Code::Digit6 => "6",
        Code::Digit7 => "7",
        Code::Digit8 => "8",
        Code::Digit9 => "9",
        Code::Space => "space",
        Code::Enter => "enter",
        Code::Tab => "tab",
        Code::Escape => "escape",
        Code::F1 => "f1",
        Code::F2 => "f2",
        Code::F3 => "f3",
        Code::F4 => "f4",
        Code::F5 => "f5",
        Code::F6 => "f6",
        Code::F7 => "f7",
        Code::F8 => "f8",
        Code::F9 => "f9",
        Code::F10 => "f10",
        Code::F11 => "f11",
        Code::F12 => "f12",
        Code::ArrowUp => "arrowup",
        Code::ArrowDown => "arrowdown",
        Code::ArrowLeft => "arrowleft",
        Code::ArrowRight => "arrowright",
        Code::Home => "home",
        Code::End => "end",
        Code::PageUp => "pageup",
        Code::PageDown => "pagedown",
        Code::Insert => "insert",
        Code::Delete => "delete",
        Code::Backspace => "backspace",
        Code::Minus => "minus",
        Code::Equal => "equal",
        Code::Comma => "comma",
        Code::Period => "period",
        Code::Slash => "slash",
        Code::Backslash => "backslash",
        Code::Semicolon => "semicolon",
        Code::Quote => "quote",
        Code::BracketLeft => "bracketleft",
        Code::BracketRight => "bracketright",
        Code::Backquote => "backquote",
        _ => return None,
    })
}

/// Uraikan hotkey dari UI, mis. "ctrl+alt+u". Wajib ada modifier dan
/// tepat satu tombol utama. Fungsi murni.
fn parse_hotkey(value: &str) -> Result<Shortcut, String> {
    let mut mods = Modifiers::empty();
    let mut key: Option<Code> = None;
    for part in value.split('+') {
        let part = part.trim().to_ascii_lowercase();
        if part.is_empty() {
            return Err(i18n::tr("Format hotkey tidak valid.", "Invalid hotkey format.").to_string());
        }
        let modifier = match part.as_str() {
            "ctrl" | "control" => Some(Modifiers::CONTROL),
            "alt" => Some(Modifiers::ALT),
            "shift" => Some(Modifiers::SHIFT),
            "super" | "win" | "meta" => Some(Modifiers::SUPER),
            _ => None,
        };
        match modifier {
            Some(modifier) => {
                if mods.contains(modifier) {
                    return Err(i18n::tr("Modifier yang sama ditulis dua kali.", "The same modifier was entered twice.").to_string());
                }
                mods |= modifier;
            }
            None => {
                if key.is_some() {
                    return Err(i18n::tr("Hotkey hanya boleh punya satu tombol utama.", "A hotkey can only have one main key.").to_string());
                }
                key = Some(parse_key(&part)?);
            }
        }
    }
    let key = key.ok_or(i18n::tr("Hotkey wajib punya tombol utama selain modifier.", "A hotkey needs a main key besides modifiers.").to_string())?;
    if mods.is_empty() {
        return Err(
            "Hotkey wajib memakai modifier (Ctrl, Alt, Shift, atau Win) supaya tidak merebut ketikan biasa."
                .to_string(),
        );
    }
    Ok(Shortcut::new(Some(mods), key))
}

/// Bentuk simpan yang rapi: modifier urut ctrl, alt, shift, super,
/// lalu tombol utama, semua huruf kecil.
fn canonical_hotkey(shortcut: &Shortcut) -> String {
    let mut parts: Vec<&str> = Vec::new();
    if shortcut.mods.contains(Modifiers::CONTROL) {
        parts.push("ctrl");
    }
    if shortcut.mods.contains(Modifiers::ALT) {
        parts.push("alt");
    }
    if shortcut.mods.contains(Modifiers::SHIFT) {
        parts.push("shift");
    }
    if shortcut.mods.contains(Modifiers::SUPER) {
        parts.push("super");
    }
    parts.push(code_name(shortcut.key).unwrap_or("?"));
    parts.join("+")
}

/// Label tampil, mis. "Ctrl+Alt+U".
fn hotkey_label(shortcut: &Shortcut) -> String {
    let mut parts: Vec<String> = Vec::new();
    if shortcut.mods.contains(Modifiers::CONTROL) {
        parts.push("Ctrl".to_string());
    }
    if shortcut.mods.contains(Modifiers::ALT) {
        parts.push("Alt".to_string());
    }
    if shortcut.mods.contains(Modifiers::SHIFT) {
        parts.push("Shift".to_string());
    }
    if shortcut.mods.contains(Modifiers::SUPER) {
        parts.push("Win".to_string());
    }
    let key_label = match code_name(shortcut.key) {
        Some(name) if name.len() == 1 => name.to_ascii_uppercase(),
        Some("space") => i18n::tr("Spasi", "Space").to_string(),
        Some("enter") => "Enter".to_string(),
        Some("tab") => "Tab".to_string(),
        Some("escape") => "Esc".to_string(),
        Some("arrowup") => i18n::tr("Panah Atas", "Arrow Up").to_string(),
        Some("arrowdown") => i18n::tr("Panah Bawah", "Arrow Down").to_string(),
        Some("arrowleft") => i18n::tr("Panah Kiri", "Arrow Left").to_string(),
        Some("arrowright") => i18n::tr("Panah Kanan", "Arrow Right").to_string(),
        Some("home") => "Home".to_string(),
        Some("end") => "End".to_string(),
        Some("pageup") => "PageUp".to_string(),
        Some("pagedown") => "PageDown".to_string(),
        Some("insert") => "Insert".to_string(),
        Some("delete") => "Delete".to_string(),
        Some("backspace") => "Backspace".to_string(),
        Some("minus") => "-".to_string(),
        Some("equal") => "=".to_string(),
        Some("comma") => ",".to_string(),
        Some("period") => ".".to_string(),
        Some("slash") => "/".to_string(),
        Some("backslash") => "\\".to_string(),
        Some("semicolon") => ";".to_string(),
        Some("quote") => "'".to_string(),
        Some("bracketleft") => "[".to_string(),
        Some("bracketright") => "]".to_string(),
        Some("backquote") => "`".to_string(),
        Some(name) => name.to_ascii_uppercase(),
        None => format!("{:?}", shortcut.key),
    };
    parts.push(key_label);
    parts.join("+")
}

fn same_shortcut(a: &Shortcut, b: &Shortcut) -> bool {
    a.mods == b.mods && a.key == b.key
}

fn active_hotkeys(state: &AppState) -> (Shortcut, Shortcut) {
    let hotkeys = state.hotkeys.lock().unwrap_or_else(|e| e.into_inner());
    (hotkeys.0.clone(), hotkeys.1.clone())
}

// ---------- perintah IPC: templat dan folder ----------

#[tauri::command]
fn list_items(state: tauri::State<'_, AppState>, query: Option<String>) -> Result<Vec<db::Item>, String> {
    let db = lock_db(&state);
    // Urutan dibaca dari setting tiap daftar dimuat, jadi ganti
    // pengaturan langsung berlaku di panel dan jendela utama.
    let order = db::TemplateOrder::from_setting(
        db::get_setting(&db, "template_order").as_deref(),
    );
    db::list_items(&db, query.as_deref(), order)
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

/// Hitung ukuran dan posisi target seretan panel dari acuan awal.
///
/// UI mencatat ukuran panel saat pegangan pertama ditekan
/// (base_width/base_height) dan mengirim jarak total mouse dari
/// titik awal itu (dx/dy), bukan selisih bertahap. Target selalu
/// dihitung dari acuan, jadi perintah yang terlambat, dobel, atau
/// tidak berurutan tidak menumpuk jadi lonjakan. Tepi berlawanan
/// diam: menarik west menjaga sisi kanan (cur_x + cur_w) tetap,
/// menarik north menjaga sisi bawah (cur_y + cur_h) tetap.
/// Minimum panel 420x440, maksimum wajar 4000.
fn resize_target(
    direction: &str,
    base_width: f64,
    base_height: f64,
    dx: f64,
    dy: f64,
    cur_x: f64,
    cur_y: f64,
    cur_width: f64,
    cur_height: f64,
) -> (f64, f64, f64, f64) {
    let finite = |value: f64, fallback: f64| {
        if value.is_finite() { value } else { fallback }
    };
    let base_width = finite(base_width, cur_width).clamp(420.0, 4000.0);
    let base_height = finite(base_height, cur_height).clamp(440.0, 4000.0);
    let dx = finite(dx, 0.0);
    let dy = finite(dy, 0.0);

    let mut width = base_width;
    let mut height = base_height;
    if direction.contains("east") {
        width = base_width + dx;
    }
    if direction.contains("west") {
        width = base_width - dx;
    }
    if direction.contains("south") {
        height = base_height + dy;
    }
    if direction.contains("north") {
        height = base_height - dy;
    }
    width = width.clamp(420.0, 4000.0);
    height = height.clamp(440.0, 4000.0);

    let mut x = cur_x;
    let mut y = cur_y;
    if direction.contains("west") {
        x = cur_x + cur_width - width;
    }
    if direction.contains("north") {
        y = cur_y + cur_height - height;
    }
    (x, y, width, height)
}

/// Seret tepi/sudut panel untuk mengubah ukurannya. UI mengirim
/// jarak total mouse dari titik tekan awal plus ukuran panel saat
/// itu; Rust menghitung target dari acuan tersebut.
#[tauri::command]
fn start_resize(
    app: AppHandle,
    direction: String,
    dx: f64,
    dy: f64,
    base_width: f64,
    base_height: f64,
) {
    let Some(panel) = app.get_webview_window("panel") else {
        return;
    };
    let scale = panel.scale_factor().unwrap_or(1.0);
    let (Ok(size), Ok(pos)) = (panel.outer_size(), panel.outer_position()) else {
        return;
    };
    let (x, y, width, height) = resize_target(
        &direction,
        base_width,
        base_height,
        dx,
        dy,
        pos.x as f64 / scale,
        pos.y as f64 / scale,
        size.width as f64 / scale,
        size.height as f64 / scale,
    );
    let _ = panel.set_size(LogicalSize::new(width, height));
    let _ = panel.set_position(LogicalPosition::new(x, y));
}

/// Langkah alur makro untuk panel: pilih List, konfirmasi Open,
/// atau selesai.
#[derive(Debug, Serialize)]
pub struct MacroStep {
    /// "list" | "open" | "done"
    pub kind: String,
    pub options: Vec<String>,
    pub targets: Vec<String>,
}

impl MacroStep {
    fn done() -> Self {
        MacroStep {
            kind: "done".to_string(),
            options: Vec::new(),
            targets: Vec::new(),
        }
    }
}

/// Bekukan konteks makro: waktu sekarang, clipboard teks pengguna
/// sebelum apa pun ditulis, riwayat teks, dan benih acak.
/// Clipboard sensitif tidak dibaca; konteks hanya membawa tandanya.
fn fresh_macro_context(state: &AppState) -> macros::MacroContext {
    let (now, tz_offset_minutes) = paste::local_now();
    let clip_history = {
        let db = lock_db(state);
        db::history_text_bodies(&db, 20)
    };
    let seed = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0x9E37_79B9_7F4A_7C15)
        ^ (std::process::id() as u64).rotate_left(32);
    let (clip_current, clip_sensitive) = match paste::read_clipboard_text_checked() {
        paste::ClipRead::Text(text) => (text, false),
        paste::ClipRead::Sensitive => (String::new(), true),
        paste::ClipRead::Empty => (String::new(), false),
    };
    macros::MacroContext {
        now,
        tz_offset_minutes,
        clip_current,
        clip_sensitive,
        clip_history,
        seed,
        language: i18n::language(),
    }
}

fn clear_pending_macro(state: &AppState) {
    *state.pending_macro.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

fn has_pending_macro(state: &AppState) -> bool {
    let mut pending = state.pending_macro.lock().unwrap_or_else(|e| e.into_inner());
    if pending.as_ref().is_some_and(|p| pending_expired(p, Instant::now())) {
        *pending = None;
    }
    pending.is_some()
}

enum FlowOutcome {
    List(Vec<String>),
    Open(Vec<String>),
    Execute {
        pending: PendingMacro,
        expansion: macros::Expansion,
        guard: ActionGuard,
    },
}

fn flow_error(id: &str, en: &str) -> String {
    i18n::tr(id, en).to_string()
}

/// Majukan alur makro satu langkah. Pemanggil memegang
/// macro_flow_lock. open_confirmed dari frontend tidak pernah
/// cukup: backend wajib punya ekspansi tertunda yang cocok,
/// belum kedaluwarsa, dan ekspansi itu diambil sekali saja.
fn advance_macro_flow(
    state: &AppState,
    id: i64,
    mode: FlowMode,
    choices: &[usize],
    open_confirmed: bool,
) -> Result<FlowOutcome, String> {
    if open_confirmed {
        if mode != FlowMode::Paste {
            return Err(flow_error(
                "Konfirmasi Open tidak cocok dengan alur yang menunggu.",
                "The Open confirmation does not match the waiting flow.",
            ));
        }
        let guard = try_acquire_action(state).ok_or_else(action_busy_error)?;
        let mut slot = state.pending_macro.lock().unwrap_or_else(|e| e.into_inner());
        let valid = slot.as_ref().is_some_and(|pending| {
            pending.item_id == id
                && pending.mode == mode
                && pending.choices == choices
                && pending.expansion.is_some()
                && !pending_expired(pending, Instant::now())
        });
        if !valid {
            if slot.as_ref().is_some_and(|p| pending_expired(p, Instant::now())) {
                *slot = None;
            }
            return Err(flow_error(
                "Konfirmasi Open sudah kedaluwarsa atau tidak cocok. Pilih templatnya lagi.",
                "The Open confirmation expired or does not match. Choose the template again.",
            ));
        }
        let pending = slot.take().expect("pending valid");
        let expansion = pending.expansion.clone().expect("ekspansi valid");
        return Ok(FlowOutcome::Execute { pending, expansion, guard });
    }

    let guard = try_acquire_action(state).ok_or_else(action_busy_error)?;
    let pending = {
        let mut slot = state.pending_macro.lock().unwrap_or_else(|e| e.into_inner());
        if slot.as_ref().is_some_and(|p| pending_expired(p, Instant::now())) {
            *slot = None;
            if !choices.is_empty() {
                return Err(flow_error(
                    "Pilihan makro sudah kedaluwarsa. Pilih templatnya lagi.",
                    "The macro choice expired. Choose the template again.",
                ));
            }
        }
        match slot.as_mut() {
            Some(pending) => {
                if pending.item_id != id || pending.mode != mode {
                    return Err(flow_error(
                        "Alur makro lain masih menunggu. Batalkan dulu dengan Esc.",
                        "Another macro flow is still waiting. Cancel it with Esc first.",
                    ));
                }
                if choices == pending.choices.as_slice() {
                    // Langkah yang sama diulang: kembalikan keadaan
                    // tertunda yang sama, jangan olah ulang.
                    if pending.expansion.is_some() {
                        return Ok(FlowOutcome::Open(pending.targets.clone()));
                    }
                    if !pending.options.is_empty() {
                        return Ok(FlowOutcome::List(pending.options.clone()));
                    }
                } else if pending.expansion.is_none()
                    && choices.len() == pending.choices.len() + 1
                    && choices[..pending.choices.len()] == pending.choices[..]
                    && choices.last().is_some_and(|choice| *choice < pending.options.len())
                {
                    pending.choices = choices.to_vec();
                    pending.options.clear();
                } else {
                    return Err(flow_error(
                        "Pilihan makro tidak cocok dengan alur yang menunggu.",
                        "The macro choice does not match the waiting flow.",
                    ));
                }
                pending.clone()
            }
            None => {
                if !choices.is_empty() {
                    return Err(flow_error(
                        "Alur makro tidak ditemukan. Pilih templatnya lagi.",
                        "The macro flow was not found. Choose the template again.",
                    ));
                }
                let body = {
                    let db = lock_db(state);
                    db::get_item(&db, id)?
                        .ok_or_else(|| flow_error("Templat tidak ditemukan.", "Template not found."))?
                        .body
                };
                let pending = PendingMacro {
                    item_id: id,
                    mode,
                    body,
                    ctx: fresh_macro_context(state),
                    choices: Vec::new(),
                    options: Vec::new(),
                    expansion: None,
                    targets: Vec::new(),
                    target: *state.target.lock().unwrap_or_else(|e| e.into_inner()),
                    created_at: Instant::now(),
                };
                *slot = Some(pending.clone());
                pending
            }
        }
    };

    match macros::expand(&pending.body, &pending.ctx, &pending.choices) {
        Err(macros::ExpandError::NeedChoice(options)) => {
            let mut slot = state.pending_macro.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(current) = slot.as_mut() {
                if current.item_id == id && current.mode == mode {
                    current.options = options.clone();
                }
            }
            Ok(FlowOutcome::List(options))
        }
        Err(macros::ExpandError::Blocked(message)) => {
            clear_pending_macro(state);
            Err(message)
        }
        Ok(expansion) => {
            for segment in &expansion.segments {
                if let macros::Segment::Open { target, derived } = segment {
                    if let Err(message) =
                        macros::validate_open_target(target, *derived, i18n::language())
                    {
                        clear_pending_macro(state);
                        return Err(message);
                    }
                }
            }
            let targets: Vec<String> = expansion
                .segments
                .iter()
                .filter_map(|segment| match segment {
                    macros::Segment::Open { target, .. } => Some(target.clone()),
                    _ => None,
                })
                .collect();
            if mode == FlowMode::Paste && !targets.is_empty() {
                let mut slot = state.pending_macro.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(current) = slot.as_mut() {
                    current.expansion = Some(expansion);
                    current.targets = targets.clone();
                    current.options.clear();
                }
                // Prompt menunggu: penjaga aksi dilepas di sini.
                drop(guard);
                return Ok(FlowOutcome::Open(targets));
            }
            clear_pending_macro(state);
            Ok(FlowOutcome::Execute { pending, expansion, guard })
        }
    }
}

/// Pratinjau hasil olahan makro untuk panel dan editor. Tidak
/// menjalankan aksi apa pun.
#[tauri::command]
fn preview_macro(state: tauri::State<'_, AppState>, body: String) -> macros::MacroPreview {
    let ctx = fresh_macro_context(&state);
    macros::preview(&body, &ctx)
}

/// Panel mengambil item yang diminta hotkey item terakhir untuk
/// dibuka sebagai alur makro (berisi List/Open). Sekali ambil.
#[tauri::command]
fn take_pending_macro_item(state: tauri::State<'_, AppState>) -> Option<i64> {
    state
        .pending_macro_item
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .take()
}

/// Batalkan alur makro yang menunggu pilihan/konfirmasi.
#[tauri::command]
fn cancel_macro(state: tauri::State<'_, AppState>) {
    let _flow = state.macro_flow_lock.lock().unwrap_or_else(|e| e.into_inner());
    clear_pending_macro(&state);
}

/// Salin hasil olahan templat ke clipboard saja, tanpa menempel dan
/// tanpa menjalankan aksi: segmen teks dan Print disalin sebagai
/// teks, Control dan Open dilewati. List tetap ditanyakan dulu
/// lewat panel (kind "list").
#[tauri::command]
fn copy_item(
    app: AppHandle,
    state: tauri::State<'_, AppState>,
    id: i64,
    choices: Option<Vec<usize>>,
) -> Result<MacroStep, String> {
    let choices = choices.unwrap_or_default();
    let _flow = state.macro_flow_lock.lock().unwrap_or_else(|e| e.into_inner());
    match advance_macro_flow(&state, id, FlowMode::Copy, &choices, false)? {
        FlowOutcome::List(options) => Ok(MacroStep {
            kind: "list".to_string(),
            options,
            targets: Vec::new(),
        }),
        FlowOutcome::Open(targets) => Ok(MacroStep {
            kind: "open".to_string(),
            options: Vec::new(),
            targets,
        }),
        FlowOutcome::Execute { expansion, guard: _guard, .. } => {
            let mut text = String::new();
            for segment in &expansion.segments {
                match segment {
                    macros::Segment::Text(t) | macros::Segment::Print(t) => {
                        text.push_str(t);
                    }
                    macros::Segment::Control(_) | macros::Segment::Open { .. } => {}
                }
            }
            paste::write_clipboard_text(&text)?;
            {
                let db = lock_db(&state);
                let _ = db::mark_used(&db, id);
            }
            if let Some(panel) = app.get_webview_window("panel") {
                let _ = panel.hide();
            }
            Ok(MacroStep::done())
        }
    }
}

/// Tempel templat ke jendela tujuan yang dicatat saat alur dimulai,
/// mengolah makronya. Bila ada List yang belum dipilih, hasilnya
/// kind "list". Bila ada Open, hasilnya kind "open" dan ekspansi
/// persisnya disimpan backend sampai konfirmasi sekali pakai.
#[tauri::command]
fn paste_item(
    app: AppHandle,
    state: tauri::State<'_, AppState>,
    id: i64,
    choices: Option<Vec<usize>>,
    open_confirmed: Option<bool>,
) -> Result<MacroStep, String> {
    let choices = choices.unwrap_or_default();
    let _flow = state.macro_flow_lock.lock().unwrap_or_else(|e| e.into_inner());
    match advance_macro_flow(
        &state,
        id,
        FlowMode::Paste,
        &choices,
        open_confirmed.unwrap_or(false),
    )? {
        FlowOutcome::List(options) => Ok(MacroStep {
            kind: "list".to_string(),
            options,
            targets: Vec::new(),
        }),
        FlowOutcome::Open(targets) => Ok(MacroStep {
            kind: "open".to_string(),
            options: Vec::new(),
            targets,
        }),
        FlowOutcome::Execute { pending, expansion, guard } => {
            start_paste_segments(app, id, pending.target, expansion.segments, guard);
            Ok(MacroStep::done())
        }
    }
}

// ---------- perintah IPC: pengaturan ----------

#[tauri::command]
fn get_settings(state: tauri::State<'_, AppState>) -> Settings {
    let db = lock_db(&state);
    let settings = load_settings(&db);
    i18n::set_language(i18n::Language::from_setting(Some(&settings.language)));
    settings
}

#[tauri::command]
fn save_window_size(state: tauri::State<'_, AppState>, label: String, width: f64, height: f64) {
    let Some((width, height)) = clamp_window_size(&label, width, height) else {
        return;
    };
    let db = lock_db(&state);
    let _ = db::set_setting(&db, &format!("{label}_width"), &width.to_string());
    let _ = db::set_setting(&db, &format!("{label}_height"), &height.to_string());
}

#[tauri::command]
fn save_panel_list_width(state: tauri::State<'_, AppState>, width: f64) {
    let db = lock_db(&state);
    let _ = db::set_setting(
        &db,
        "panel_list_width",
        &clamp_panel_list_width(width).to_string(),
    );
}

/// Simpan cabang tree yang tertutup. Dipakai panel dan jendela
/// utama, settingnya berbagi.
#[tauri::command]
fn save_tree_closed(state: tauri::State<'_, AppState>, keys: Vec<String>) {
    let joined = parse_tree_closed(&keys.join(",")).join(",");
    let db = lock_db(&state);
    let _ = db::set_setting(&db, "tree_closed", &joined);
}

#[tauri::command]
fn set_history_enabled(app: AppHandle, state: tauri::State<'_, AppState>, enabled: bool) -> Result<(), String> {
    {
        let db = lock_db(&state);
        db::set_setting(&db, "history_enabled", if enabled { "1" } else { "0" })?;
        db::set_setting(&db, "history_privacy_notice_seen", "1")?;
    }
    update_tray_labels(&app);
    Ok(())
}

/// Pilihan pengguna lama sesudah pemberitahuan privasi:
/// "keep", "pause", atau "off". Keadaan tidak diubah sebelum ini.
#[tauri::command]
fn ack_history_privacy(
    app: AppHandle,
    state: tauri::State<'_, AppState>,
    action: String,
) -> Result<Settings, String> {
    {
        let db = lock_db(&state);
        // Galat simpan diteruskan: banner tetap tampil di UI,
        // pilihan tidak dianggap tercatat.
        match action.as_str() {
            "keep" => {
                db::set_setting(&db, "history_enabled", "1")?;
                db::set_setting(&db, "history_paused", "0")?;
            }
            "pause" => {
                db::set_setting(&db, "history_enabled", "1")?;
                db::set_setting(&db, "history_paused", "1")?;
            }
            "off" => {
                db::set_setting(&db, "history_enabled", "0")?;
                db::set_setting(&db, "history_paused", "0")?;
            }
            _ => {
                return Err(i18n::tr(
                    "Pilihan privasi tidak dikenal. Tidak ada yang diubah.",
                    "Unknown privacy choice. Nothing was changed.",
                )
                .to_string());
            }
        }
        db::set_setting(&db, "history_privacy_notice_seen", "1")?;
    }
    update_tray_labels(&app);
    let db = lock_db(&state);
    Ok(load_settings(&db))
}

#[tauri::command]
fn set_history_paused(app: AppHandle, state: tauri::State<'_, AppState>, paused: bool) -> Result<(), String> {
    {
        let db = lock_db(&state);
        db::set_setting(&db, "history_paused", if paused { "1" } else { "0" })?;
    }
    update_tray_labels(&app);
    Ok(())
}

/// Ganti bahasa antarmuka. Tersimpan, berlaku langsung: menu tray
/// diperbarui di sini, panel dan jendela utama membaca setting saat
/// tampil dan jendela utama menerapkan hasil perintah ini.
#[tauri::command]
fn set_language(app: AppHandle, state: tauri::State<'_, AppState>, language: String) -> Settings {
    let privacy = db::history_privacy_state(database);
    let language = i18n::Language::from_setting(Some(&language));
    {
        let db = lock_db(&state);
        let _ = db::set_setting(&db, "language", language.as_setting());
    }
    i18n::set_language(language);
    update_tray_labels(&app);
    let db = lock_db(&state);
    load_settings(&db)
}

/// Ganti tema antarmuka. Tersimpan; jendela utama menerapkan hasil
/// perintah ini langsung, panel membaca setting saat tampil.
#[tauri::command]
fn set_theme(state: tauri::State<'_, AppState>, theme: String) -> Settings {
    let theme = normalize_theme(Some(&theme));
    let db = lock_db(&state);
    let _ = db::set_setting(&db, "theme", &theme);
    load_settings(&db)
}

/// Ganti urutan templat. Tersimpan; jendela utama memuat ulang
/// daftarnya sesudah perintah ini, panel membaca setting saat
/// tampil, jadi berlaku langsung tanpa restart.
#[tauri::command]
fn set_template_order(state: tauri::State<'_, AppState>, order: String) -> Settings {
    let order = db::TemplateOrder::from_setting(Some(&order));
    let db = lock_db(&state);
    let _ = db::set_setting(&db, "template_order", order.as_setting());
    load_settings(&db)
}

/// Nama dan versi aplikasi yang sedang jalan, dari paket aplikasi
/// sendiri supaya tidak pernah basi.
#[derive(Debug, Clone, Serialize)]
pub struct AppInfo {
    pub name: String,
    pub version: String,
}

#[tauri::command]
fn get_app_info(app: AppHandle) -> AppInfo {
    let info = app.package_info();
    AppInfo {
        name: info.name.clone(),
        version: info.version.to_string(),
    }
}

/// Sakelar cek update otomatis. Tersimpan; mati berarti nol
/// permintaan jaringan kecuali tombol cek manual.
#[tauri::command]
fn set_update_check_enabled(state: tauri::State<'_, AppState>, enabled: bool) -> Settings {
    let db = lock_db(&state);
    let _ = db::set_setting(
        &db,
        "update_check_enabled",
        if enabled { "1" } else { "0" },
    );
    load_settings(&db)
}

/// Keadaan mulai otomatis dibaca dari pendaftaran sebenarnya di
/// Windows, bukan setting tersimpan, supaya perubahan dari
/// Pengaturan Windows ikut terbaca di sakelar Blitzeur.
#[tauri::command]
fn get_autostart_enabled(app: AppHandle) -> Result<bool, String> {
    app.autolaunch().is_enabled().map_err(|_| {
        i18n::tr(
            "Keadaan mulai otomatis tidak bisa dibaca sekarang.",
            "The automatic start state could not be read right now.",
        )
        .to_string()
    })
}

/// Nyalakan atau matikan mulai otomatis. Mengembalikan keadaan
/// sebenarnya sesudah perubahan; gagal memberi pesan manusiawi dan
/// antarmuka mengembalikan sakelar ke keadaan sebenarnya.
#[tauri::command]
fn set_autostart_enabled(app: AppHandle, enabled: bool) -> Result<bool, String> {
    let failed = || {
        i18n::tr(
            "Pengaturan mulai otomatis tidak bisa diubah. Sakelar dikembalikan ke keadaan sebenarnya.",
            "The automatic start setting could not be changed. The switch was restored to its actual state.",
        )
        .to_string()
    };
    let manager = app.autolaunch();
    let current = manager.is_enabled().map_err(|_| failed())?;
    match autostart_action(current, enabled) {
        Some(true) => manager.enable().map_err(|_| failed())?,
        Some(false) => manager.disable().map_err(|_| failed())?,
        None => {}
    }
    let actual = manager.is_enabled().map_err(|_| failed())?;
    if actual != enabled {
        return Err(failed());
    }
    Ok(actual)
}

/// Simpan hasil cek update yang berhasil supaya Pengaturan langsung
/// menampilkan keadaan terakhir tanpa memeriksa lagi.
fn store_update_status(database: &db::Db, status: &update::UpdateStatus) {
    let _ = db::set_setting(
        database,
        "update_last_checked_at",
        &status.checked_at.to_string(),
    );
    let _ = db::set_setting(database, "update_latest_version", &status.latest_version);
}

/// Cek rilis terbaru sekarang (tombol manual). Jaringan jalan di
/// thread blocking supaya antarmuka tidak membeku; gagal memberi
/// pesan manusiawi, bukan teks teknis.
#[tauri::command]
async fn check_update(app: AppHandle) -> Result<update::UpdateStatus, String> {
    let current = app.package_info().version.to_string();
    let status = tauri::async_runtime::spawn_blocking(move || update::fetch_latest(&current))
        .await
        .map_err(|_| {
            i18n::tr(
                "Update tidak bisa dicek sekarang. Coba lagi nanti.",
                "Updates could not be checked right now. Try again later.",
            )
            .to_string()
        })?
        .map_err(|_| {
            i18n::tr(
                "Update tidak bisa dicek. Periksa koneksi internet lalu coba lagi.",
                "Updates could not be checked. Check your internet connection and try again.",
            )
            .to_string()
        })?;
    if let Some(state) = app.try_state::<AppState>() {
        let db = lock_db(&state);
        store_update_status(&db, &status);
    }
    Ok(status)
}

/// Buka halaman rilis versi terbaru yang tersimpan. URL selalu
/// bentuk tetap repo ini dari versi terverifikasi, tidak pernah
/// URL sembarang dari jaringan atau antarmuka.
#[tauri::command]
fn open_release_page(state: tauri::State<'_, AppState>) -> Result<(), String> {
    let latest = {
        let db = lock_db(&state);
        db::get_setting(&db, "update_latest_version")
    };
    let url = latest
        .as_deref()
        .and_then(update::release_url_for)
        .ok_or_else(|| {
            i18n::tr(
                "Belum ada hasil cek update. Tekan Cek update dulu.",
                "No update check result yet. Press Check for updates first.",
            )
            .to_string()
        })?;
    paste::open_url(&url)
}

fn try_register(app: &AppHandle, shortcut: Shortcut) -> Result<(), String> {
    app.global_shortcut()
        .register(shortcut)
        .map_err(|e| e.to_string())
}

fn try_unregister(app: &AppHandle, shortcut: Shortcut) {
    let _ = app.global_shortcut().unregister(shortcut);
}

/// Ganti satu hotkey. Pendaftaran lama dilepas, yang baru
/// didaftarkan; kalau gagal, yang lama dipasang kembali supaya tidak
/// ada keadaan tanpa hotkey gara-gara gagal simpan.
#[tauri::command]
fn set_hotkey(
    app: AppHandle,
    state: tauri::State<'_, AppState>,
    which: String,
    value: String,
) -> Result<String, String> {
    let new_shortcut = parse_hotkey(&value)?;
    let (panel_hotkey, last_hotkey) = active_hotkeys(&state);
    let (old_shortcut, other_shortcut, other_name, setting_key) = match which.as_str() {
        "panel" => (
            panel_hotkey,
            last_hotkey,
            i18n::tr("item terakhir", "last item"),
            "hotkey_panel",
        ),
        "last" => (
            last_hotkey,
            panel_hotkey,
            i18n::tr("panel cepat", "quick panel"),
            "hotkey_last",
        ),
        _ => return Err(i18n::tr("Pilihan hotkey tidak dikenal.", "Unknown hotkey choice.").to_string()),
    };
    if same_shortcut(&new_shortcut, &other_shortcut) {
        return Err(if i18n::language().is_english() {
            format!(
                "Hotkey {} is already used for {other_name}. Choose another combination.",
                hotkey_label(&new_shortcut)
            )
        } else {
            format!(
                "Hotkey {} sudah dipakai untuk {other_name}. Pilih kombinasi lain.",
                hotkey_label(&new_shortcut)
            )
        });
    }
    if same_shortcut(&new_shortcut, &old_shortcut) {
        let db = lock_db(&state);
        let _ = db::set_setting(&db, setting_key, &canonical_hotkey(&new_shortcut));
        return Ok(hotkey_label(&new_shortcut));
    }
    try_unregister(&app, old_shortcut.clone());
    match try_register(&app, new_shortcut.clone()) {
        Ok(()) => {
            {
                let mut hotkeys = state.hotkeys.lock().unwrap_or_else(|e| e.into_inner());
                if which == "panel" {
                    hotkeys.0 = new_shortcut.clone();
                } else {
                    hotkeys.1 = new_shortcut.clone();
                }
            }
            {
                let db = lock_db(&state);
                let _ = db::set_setting(&db, setting_key, &canonical_hotkey(&new_shortcut));
            }
            if which == "panel" {
                update_tray_labels(&app);
            }
            Ok(hotkey_label(&new_shortcut))
        }
        Err(error) => {
            // Pasang kembali hotkey lama.
            let _ = try_register(&app, old_shortcut);
            Err(if i18n::language().is_english() {
                format!(
                    "Hotkey {} cannot be used, it may already be taken by another app. The old hotkey stays active. ({error})",
                    hotkey_label(&new_shortcut)
                )
            } else {
                format!(
                    "Hotkey {} tidak bisa dipakai, mungkin sudah digunakan aplikasi lain. Hotkey lama tetap aktif. ({error})",
                    hotkey_label(&new_shortcut)
                )
            })
        }
    }
}

/// Kembalikan kedua hotkey ke bawaan Ctrl+U dan Ctrl+O.
#[tauri::command]
fn reset_hotkeys(app: AppHandle, state: tauri::State<'_, AppState>) -> Result<Settings, String> {
    let (old_panel, old_last) = active_hotkeys(&state);
    let new_panel = default_panel_shortcut();
    let new_last = default_last_shortcut();
    try_unregister(&app, old_panel.clone());
    try_unregister(&app, old_last.clone());
    let restore_old = |app: &AppHandle| {
        let _ = try_register(app, old_panel.clone());
        let _ = try_register(app, old_last.clone());
    };
    if let Err(error) = try_register(&app, new_panel.clone()) {
        restore_old(&app);
        return Err(if i18n::language().is_english() {
            format!(
                "Default hotkey {} cannot be used, it may already be taken by another app. The old hotkey stays active. ({error})",
                hotkey_label(&new_panel)
            )
        } else {
            format!(
                "Hotkey bawaan {} tidak bisa dipakai, mungkin sudah digunakan aplikasi lain. Hotkey lama tetap aktif. ({error})",
                hotkey_label(&new_panel)
            )
        });
    }
    if let Err(error) = try_register(&app, new_last.clone()) {
        try_unregister(&app, new_panel);
        restore_old(&app);
        return Err(if i18n::language().is_english() {
            format!(
                "Default hotkey {} cannot be used, it may already be taken by another app. The old hotkey stays active. ({error})",
                hotkey_label(&new_last)
            )
        } else {
            format!(
                "Hotkey bawaan {} tidak bisa dipakai, mungkin sudah digunakan aplikasi lain. Hotkey lama tetap aktif. ({error})",
                hotkey_label(&new_last)
            )
        });
    }
    {
        let mut hotkeys = state.hotkeys.lock().unwrap_or_else(|e| e.into_inner());
        *hotkeys = (new_panel.clone(), new_last.clone());
    }
    let settings = {
        let db = lock_db(&state);
        let _ = db::set_setting(&db, "hotkey_panel", &canonical_hotkey(&new_panel));
        let _ = db::set_setting(&db, "hotkey_last", &canonical_hotkey(&new_last));
        load_settings(&db)
    };
    update_tray_labels(&app);
    Ok(settings)
}

// ---------- perintah IPC: riwayat clipboard ----------

#[derive(Debug, Serialize)]
pub struct HistoryPreview {
    pub kind: String,
    pub text: Option<String>,
    pub image_data_url: Option<String>,
    pub source_app: Option<String>,
    pub created_at: i64,
    pub width: Option<i64>,
    pub height: Option<i64>,
}

#[tauri::command]
fn list_history(
    state: tauri::State<'_, AppState>,
    query: Option<String>,
    limit: Option<i64>,
    offset: Option<i64>,
) -> db::HistoryPage {
    let db = lock_db(&state);
    db::list_history(
        &db,
        query.as_deref(),
        limit.unwrap_or(20),
        offset.unwrap_or(0),
    )
    .unwrap_or(db::HistoryPage {
        entries: Vec::new(),
        has_more: false,
        next_offset: 0,
    })
}

#[tauri::command]
fn get_history_preview(
    state: tauri::State<'_, AppState>,
    id: i64,
) -> Result<HistoryPreview, String> {
    let row = {
        let db = lock_db(&state);
        db::get_history(&db, id)?.ok_or_else(|| i18n::tr("Entri riwayat tidak ditemukan.", "History entry not found.").to_string())?
    };
    if row.kind == "image" {
        let dib = row
            .image
            .ok_or_else(|| i18n::tr("Data gambar riwayat kosong.", "The history image data is empty.").to_string())?;
        Ok(HistoryPreview {
            kind: row.kind,
            text: None,
            image_data_url: Some(clipboard::dib_to_png_data_url(&dib)?),
            source_app: row.source_app,
            created_at: row.created_at,
            width: row.width,
            height: row.height,
        })
    } else {
        Ok(HistoryPreview {
            kind: row.kind,
            text: Some(row.body.unwrap_or_default()),
            image_data_url: None,
            source_app: row.source_app,
            created_at: row.created_at,
            width: row.width,
            height: row.height,
        })
    }
}

fn history_payload(state: &AppState, id: i64) -> Result<paste::ClipboardData, String> {
    let row = {
        let db = lock_db(state);
        db::get_history(&db, id)?.ok_or_else(|| i18n::tr("Entri riwayat tidak ditemukan.", "History entry not found.").to_string())?
    };
    if row.kind == "image" {
        row.image
            .map(paste::ClipboardData::Image)
            .ok_or_else(|| i18n::tr("Data gambar riwayat kosong.", "The history image data is empty.").to_string())
    } else {
        Ok(paste::ClipboardData::Text(row.body.unwrap_or_default()))
    }
}

/// Tempel ulang entri riwayat (teks atau gambar) ke jendela tujuan.
#[tauri::command]
fn paste_history(app: AppHandle, state: tauri::State<'_, AppState>, id: i64) -> Result<(), String> {
    if has_pending_macro(&state) {
        return Err(flow_error(
            "Alur makro masih menunggu. Selesaikan atau batalkan dulu dengan Esc.",
            "A macro flow is still waiting. Finish it or cancel it with Esc first.",
        ));
    }
    let guard = try_acquire_action(&state).ok_or_else(action_busy_error)?;
    let payload = history_payload(&state, id)?;
    let target = *state.target.lock().unwrap_or_else(|e| e.into_inner());
    start_paste_payload(app, target, payload, None, guard);
    Ok(())
}

/// Salin entri riwayat ke clipboard saja, lalu sembunyikan panel.
#[tauri::command]
fn copy_history(app: AppHandle, state: tauri::State<'_, AppState>, id: i64) -> Result<(), String> {
    if has_pending_macro(&state) {
        return Err(flow_error(
            "Alur makro masih menunggu. Selesaikan atau batalkan dulu dengan Esc.",
            "A macro flow is still waiting. Finish it or cancel it with Esc first.",
        ));
    }
    let _guard = try_acquire_action(&state).ok_or_else(action_busy_error)?;
    let payload = history_payload(&state, id)?;
    match &payload {
        paste::ClipboardData::Text(text) => paste::write_clipboard_text(text)?,
        paste::ClipboardData::Image(dib) => paste::write_clipboard_image(dib)?,
    }
    if let Some(panel) = app.get_webview_window("panel") {
        let _ = panel.hide();
    }
    Ok(())
}

#[tauri::command]
fn toggle_history_pin(state: tauri::State<'_, AppState>, id: i64, pinned: bool) {
    let db = lock_db(&state);
    let _ = db::toggle_history_pin(&db, id, pinned);
}

#[tauri::command]
fn delete_history(state: tauri::State<'_, AppState>, id: i64) -> Result<(), String> {
    let db = lock_db(&state);
    db::delete_history(&db, id)
}

#[tauri::command]
fn clear_history(state: tauri::State<'_, AppState>) -> Result<(), String> {
    let db = lock_db(&state);
    db::clear_history(&db)
}

// ---------- tempel ----------

/// Jalankan segmen makro hasil olahan di thread terpisah.
fn start_paste_segments(
    app: AppHandle,
    item_id: i64,
    target: Option<isize>,
    segments: Vec<macros::Segment>,
    guard: ActionGuard,
) {
    if let Some(panel) = app.get_webview_window("panel") {
        let _ = panel.hide();
    }
    std::thread::spawn(move || {
        let _guard = guard;
        match paste::execute_segments(target, &segments) {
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

/// Tempel isi clipboard (teks/gambar riwayat) di thread terpisah.
fn start_paste_payload(
    app: AppHandle,
    target: Option<isize>,
    payload: paste::ClipboardData,
    mark_item: Option<i64>,
    guard: ActionGuard,
) {
    if let Some(panel) = app.get_webview_window("panel") {
        let _ = panel.hide();
    }
    std::thread::spawn(move || {
        let _guard = guard;
        let result = match &payload {
            paste::ClipboardData::Text(text) => paste::paste_text(target, text),
            paste::ClipboardData::Image(dib) => paste::paste_image(target, dib),
        };
        match result {
            Ok(()) => {
                if let Some(item_id) = mark_item {
                    let state = app.state::<AppState>();
                    let db = lock_db(&state);
                    let _ = db::mark_used(&db, item_id);
                }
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
    position_panel(app, &panel);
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

/// Panel selalu muncul di tengah monitor tempat jendela tujuan
/// berada; kalau titik tujuan tidak diketahui, pakai posisi kursor,
/// lalu monitor utama. Panel dijepit ke area monitor itu.
fn position_panel(app: &AppHandle, panel: &WebviewWindow) {
    let target = app
        .try_state::<AppState>()
        .and_then(|state| *state.target.lock().unwrap_or_else(|e| e.into_inner()));
    let point = target
        .and_then(paste::window_center)
        .or_else(paste::cursor_pos);
    let size = panel.outer_size().unwrap_or(tauri::PhysicalSize {
        width: 860,
        height: 560,
    });
    let monitors = panel.available_monitors().unwrap_or_default();
    let monitor = point
        .and_then(|(x, y)| {
            monitors.into_iter().find(|monitor| {
                let pos = monitor.position();
                let msize = monitor.size();
                x >= pos.x
                    && x < pos.x + msize.width as i32
                    && y >= pos.y
                    && y < pos.y + msize.height as i32
            })
        })
        .or_else(|| panel.primary_monitor().ok().flatten());
    let Some(monitor) = monitor else {
        let _ = panel.center();
        return;
    };
    let pos = monitor.position();
    let msize = monitor.size();
    let max_x = pos.x + msize.width as i32 - size.width as i32;
    let max_y = pos.y + msize.height as i32 - size.height as i32;
    let x = (pos.x + (msize.width as i32 - size.width as i32) / 2).clamp(pos.x, max_x.max(pos.x));
    let y =
        (pos.y + (msize.height as i32 - size.height as i32) / 2).clamp(pos.y, max_y.max(pos.y));
    let _ = panel.set_position(PhysicalPosition::new(x, y));
}

fn panel_tray_label(app: &AppHandle) -> String {
    let label = app
        .try_state::<AppState>()
        .map(|state| hotkey_label(&active_hotkeys(&state).0))
        .unwrap_or_else(|| "Ctrl+U".to_string());
    format!("{} ({label})", i18n::tr("Panel cepat", "Quick panel"))
}

fn history_tray_label(app: &AppHandle) -> String {
    let (enabled, paused, notice_pending) = app
        .try_state::<AppState>()
        .map(|state| {
            let db = lock_db(&state);
            let settings = load_settings(&db);
            (
                settings.history_enabled,
                settings.history_paused,
                settings.history_privacy_notice_pending,
            )
        })
        .unwrap_or((false, false, false));
    if notice_pending {
        // Banner belum dijawab: pencatat ditahan, tray tidak boleh
        // bilang mencatat.
        i18n::tr(
            "Riwayat clipboard: menunggu pilihan privasi, belum mencatat",
            "Clipboard history: waiting for privacy choice, not recording",
        )
        .to_string()
    } else if !enabled {
        i18n::tr("Riwayat clipboard: mati", "Clipboard history: off").to_string()
    } else if paused {
        i18n::tr("Riwayat clipboard: dijeda", "Clipboard history: paused").to_string()
    } else {
        i18n::tr("Riwayat clipboard: mencatat", "Clipboard history: recording").to_string()
    }
}

fn update_tray_labels(app: &AppHandle) {
    if let Some(state) = app.try_state::<AppState>() {
        let items = state
            .tray_items
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if let Some((open_item, panel_item, history_item, quit_item)) = items.as_ref() {
            let _ = open_item.set_text(i18n::tr("Buka Blitzeur", "Open Blitzeur"));
            let _ = panel_item.set_text(panel_tray_label(app));
            let _ = history_item.set_text(history_tray_label(app));
            let _ = quit_item.set_text(i18n::tr("Keluar", "Quit"));
        }
    }
    if let Some(tray) = app.tray_by_id("main-tray") {
        let _ = tray.set_tooltip(Some(&format!(
            "Blitzeur · {}",
            history_tray_label(app)
        )));
    }
}

fn build_tray(app: &AppHandle) -> tauri::Result<()> {
    let open_item = MenuItem::with_id(app, "tray-open", i18n::tr("Buka Blitzeur", "Open Blitzeur"), true, None::<&str>)?;
    let panel_item = MenuItem::with_id(app, "tray-panel", panel_tray_label(app), true, None::<&str>)?;
    let history_item = MenuItem::with_id(app, "tray-history", history_tray_label(app), false, None::<&str>)?;
    let quit_item = MenuItem::with_id(app, "tray-quit", i18n::tr("Keluar", "Quit"), true, None::<&str>)?;
    let menu = MenuBuilder::new(app)
        .item(&open_item)
        .item(&panel_item)
        .item(&history_item)
        .separator()
        .item(&quit_item)
        .build()?;
    let mut builder = TrayIconBuilder::with_id("main-tray")
        .tooltip(format!("Blitzeur · {}", history_tray_label(app)))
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
    // Simpan item panel supaya labelnya bisa mengikuti hotkey aktif.
    if let Some(state) = app.try_state::<AppState>() {
        *state
            .tray_items
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some((open_item, panel_item, history_item, quit_item));
    }
    Ok(())
}

fn handle_last_hotkey(app: &AppHandle) {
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
            if macros::needs_interaction(&item.body) {
                // Berisi List/Open: panel dibuka untuk memilih atau
                // mengonfirmasi, panel mengambil item ini saat tampil.
                if let Some(state) = app.try_state::<AppState>() {
                    *state
                        .pending_macro_item
                        .lock()
                        .unwrap_or_else(|e| e.into_inner()) = Some(item.id);
                }
                show_panel(app, false);
            } else {
                let ctx = {
                    let state = app.state::<AppState>();
                    fresh_macro_context(&state)
                };
                match macros::expand(&item.body, &ctx, &[]) {
                    Ok(expansion) => {
                        let state = app.state::<AppState>();
                        if has_pending_macro(&state) {
                            set_pending(app, flow_error(
                                "Alur makro masih menunggu. Selesaikan atau batalkan dulu dengan Esc.",
                                "A macro flow is still waiting. Finish it or cancel it with Esc first.",
                            ));
                            show_panel(app, false);
                        } else if let Some(guard) = try_acquire_action(&state) {
                            start_paste_segments(app.clone(), item.id, target, expansion.segments, guard);
                        } else {
                            set_pending(app, action_busy_error());
                            show_panel(app, false);
                        }
                    }
                    Err(macros::ExpandError::Blocked(message)) => {
                        set_pending(app, message);
                        show_panel(app, false);
                    }
                    Err(_) => {
                        // Seharusnya tidak terjadi tanpa List, tetapi
                        // jangan diam: buka panel untuk memilih.
                        if let Some(state) = app.try_state::<AppState>() {
                            *state
                                .pending_macro_item
                                .lock()
                                .unwrap_or_else(|e| e.into_inner()) = Some(item.id);
                        }
                        show_panel(app, false);
                    }
                }
            }
        }
        Ok(None) => {
            let panel_label = app
                .try_state::<AppState>()
                .map(|state| hotkey_label(&active_hotkeys(&state).0))
                .unwrap_or_else(|| "Ctrl+U".to_string());
            set_pending(
                app,
                if i18n::language().is_english() {
                    format!("No template has been pasted yet. Press {panel_label} to choose one.")
                } else {
                    format!("Belum ada templat yang pernah ditempel. Tekan {panel_label} untuk memilih.")
                },
            );
            show_panel(app, true);
        }
        Err(e) => {
            set_pending(app, e);
            show_panel(app, true);
        }
    }
}

/// Daftarkan hotkey dari pengaturan saat aplikasi jalan. Bila gagal
/// (dipakai aplikasi lain), coba bawaan dan catat pesan untuk panel.
/// Mengembalikan hotkey yang dianggap aktif.
fn register_with_fallback(
    app: &AppHandle,
    configured: Shortcut,
    fallback: Shortcut,
    setting_key: &str,
    name: &str,
    avoid: Option<Shortcut>,
    messages: &mut Vec<String>,
) -> Shortcut {
    let conflicts = |candidate: &Shortcut| {
        avoid
            .as_ref()
            .is_some_and(|other| same_shortcut(candidate, other))
    };
    if !conflicts(&configured) && try_register(app, configured.clone()).is_ok() {
        return configured;
    }
    if !same_shortcut(&configured, &fallback)
        && !conflicts(&fallback)
        && try_register(app, fallback.clone()).is_ok()
    {
        messages.push(if i18n::language().is_english() {
            format!(
                "The {name} hotkey {} could not be registered, it may be taken by another app. Using the default {}.",
                hotkey_label(&configured),
                hotkey_label(&fallback)
            )
        } else {
            format!(
                "Hotkey {name} {} tidak bisa didaftarkan, mungkin dipakai aplikasi lain. Dipakai bawaan {}.",
                hotkey_label(&configured),
                hotkey_label(&fallback)
            )
        });
        if let Some(state) = app.try_state::<AppState>() {
            let db = lock_db(&state);
            let _ = db::set_setting(&db, setting_key, &canonical_hotkey(&fallback));
        }
        return fallback;
    }
    messages.push(if i18n::language().is_english() {
        format!(
            "The {name} hotkey {} could not be registered, it may be taken by another app. Change it in Settings, or open the panel from the tray menu.",
            hotkey_label(&configured)
        )
    } else {
        format!(
            "Hotkey {name} {} tidak bisa didaftarkan, mungkin dipakai aplikasi lain. Ganti lewat Pengaturan, atau buka panel dari menu tray.",
            hotkey_label(&configured)
        )
    });
    configured
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        // Satu instance saja: menjalankan Blitzeur kedua kali cukup
        // menampilkan jendela yang sudah ada.
        .plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            // Peluncuran kedua dari mulai otomatis tidak boleh
            // memunculkan jendela utama; yang dibuka manual tetap
            // menampilkan jendela yang sudah ada.
            if !launched_via_autostart(args.iter()) {
                show_main(app);
            }
        }))
        // Mulai otomatis saat Windows nyala, bawaan mati: plugin
        // hanya mendaftarkan bila pengguna menyalakan sakelarnya.
        // Argumen penanda membuat peluncuran otomatis langsung ke
        // tray. Perintahnya hanya dipakai dari Rust, jadi tidak ada
        // izin plugin yang dibuka untuk antarmuka.
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            Some(vec![AUTOSTART_ARG]),
        ))
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, shortcut, event| {
                    if event.state() != ShortcutState::Pressed {
                        return;
                    }
                    let Some(state) = app.try_state::<AppState>() else {
                        return;
                    };
                    let (panel_hotkey, last_hotkey) = active_hotkeys(&state);
                    if same_shortcut(shortcut, &panel_hotkey) {
                        toggle_panel(app);
                    } else if same_shortcut(shortcut, &last_hotkey) {
                        handle_last_hotkey(app);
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
            paste_item,
            preview_macro,
            take_pending_macro_item,
            cancel_macro,
            get_settings,
            save_window_size,
            save_panel_list_width,
            save_tree_closed,
            set_hotkey,
            reset_hotkeys,
            set_history_enabled,
            set_history_paused,
            ack_history_privacy,
            set_language,
            set_theme,
            set_template_order,
            get_app_info,
            set_update_check_enabled,
            get_autostart_enabled,
            set_autostart_enabled,
            check_update,
            open_release_page,
            list_history,
            get_history_preview,
            paste_history,
            copy_history,
            toggle_history_pin,
            delete_history,
            clear_history,
            start_resize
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
                hotkeys: Mutex::new((default_panel_shortcut(), default_last_shortcut())),
                tray_items: Mutex::new(None),
                pending_macro: Mutex::new(None),
                macro_flow_lock: Mutex::new(()),
                action_busy: Arc::new(AtomicBool::new(false)),
                pending_macro_item: Mutex::new(None),
            });

            // Terapkan ukuran tersimpan dan daftarkan hotkey dari
            // pengaturan, dengan bawaan sebagai cadangan.
            let settings = {
                let state = app.state::<AppState>();
                let db = lock_db(&state);
                load_settings(&db)
            };
            i18n::set_language(i18n::Language::from_setting(Some(&settings.language)));
            if let Some(panel) = app.get_webview_window("panel") {
                let _ = panel.set_size(LogicalSize::new(settings.panel_width, settings.panel_height));
            }
            if let Some(main) = app.get_webview_window("main") {
                let _ = main.set_size(LogicalSize::new(settings.main_width, settings.main_height));
            }
            let configured_panel =
                parse_hotkey(&settings.hotkey_panel).unwrap_or_else(|_| default_panel_shortcut());
            let configured_last =
                parse_hotkey(&settings.hotkey_last).unwrap_or_else(|_| default_last_shortcut());
            let mut messages: Vec<String> = Vec::new();
            let panel_active = register_with_fallback(
                app.handle(),
                configured_panel,
                default_panel_shortcut(),
                "hotkey_panel",
                i18n::tr("panel cepat", "quick panel"),
                None,
                &mut messages,
            );
            let last_active = register_with_fallback(
                app.handle(),
                configured_last,
                default_last_shortcut(),
                "hotkey_last",
                i18n::tr("item terakhir", "last item"),
                Some(panel_active.clone()),
                &mut messages,
            );
            {
                let state = app.state::<AppState>();
                *state.hotkeys.lock().unwrap_or_else(|e| e.into_inner()) =
                    (panel_active, last_active);
            }
            if !messages.is_empty() {
                set_pending(app.handle(), messages.join(" "));
            }

            build_tray(app.handle())?;
            clipboard::start_clipboard_watcher(app.handle().clone());

            // Cek update otomatis: hanya bila sakelar nyala dan cek
            // terakhir sudah lewat sehari. Jalan di thread sendiri,
            // gagal diam, hasil hanya tampil di Pengaturan dan tidak
            // mengganggu panel.
            if update::should_auto_check(
                settings.update_check_enabled,
                settings.update_last_checked_at,
                update::now_epoch(),
            ) {
                let handle = app.handle().clone();
                let current = app.package_info().version.to_string();
                std::thread::spawn(move || {
                    if let Ok(status) = update::fetch_latest(&current) {
                        if let Some(state) = handle.try_state::<AppState>() {
                            let db = lock_db(&state);
                            store_update_status(&db, &status);
                        }
                    }
                });
            }

            // Mulai otomatis langsung ke tray: jendela utama dan
            // panel memang tersembunyi dari konfigurasi, dan jalan
            // pertama pun tidak memunculkannya. Tray dan hotkey di
            // atas sudah siap sebelum titik ini.
            let via_autostart = launched_via_autostart(std::env::args().skip(1));
            if should_show_main_on_start(first_run, via_autostart) {
                show_main(app.handle());
            }
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("failed to run Blitzeur");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_hotkey_valid_combinations() {
        let shortcut = parse_hotkey("ctrl+u").expect("ctrl+u");
        assert_eq!(shortcut.mods, Modifiers::CONTROL);
        assert_eq!(shortcut.key, Code::KeyU);

        let shortcut = parse_hotkey("ctrl+alt+shift+super+f5").expect("empat modifier");
        assert!(shortcut.mods.contains(Modifiers::CONTROL));
        assert!(shortcut.mods.contains(Modifiers::ALT));
        assert!(shortcut.mods.contains(Modifiers::SHIFT));
        assert!(shortcut.mods.contains(Modifiers::SUPER));
        assert_eq!(shortcut.key, Code::F5);

        let shortcut = parse_hotkey("alt+arrowleft").expect("panah");
        assert_eq!(shortcut.key, Code::ArrowLeft);
        let shortcut = parse_hotkey("ctrl+9").expect("angka");
        assert_eq!(shortcut.key, Code::Digit9);
    }

    #[test]
    fn parse_hotkey_requires_modifier() {
        assert!(parse_hotkey("u").is_err());
        assert!(parse_hotkey("f5").is_err());
        assert!(parse_hotkey("space").is_err());
    }

    #[test]
    fn parse_hotkey_rejects_unknown_and_malformed() {
        assert!(parse_hotkey("ctrl+banana").is_err());
        assert!(parse_hotkey("").is_err());
        assert!(parse_hotkey("ctrl+").is_err());
        assert!(parse_hotkey("ctrl").is_err());
        assert!(parse_hotkey("ctrl+ctrl+u").is_err());
        assert!(parse_hotkey("ctrl+u+o").is_err());
        assert!(parse_hotkey("hyper+u").is_err());
    }

    #[test]
    fn hotkey_label_and_canonical_form() {
        let shortcut = parse_hotkey("ctrl+alt+u").expect("parse");
        assert_eq!(hotkey_label(&shortcut), "Ctrl+Alt+U");
        assert_eq!(canonical_hotkey(&shortcut), "ctrl+alt+u");

        // Urutan modifier dari UI dirapikan ke bentuk kanonis.
        let shortcut = parse_hotkey("shift+super+ctrl+space").expect("parse");
        assert_eq!(canonical_hotkey(&shortcut), "ctrl+shift+super+space");
        assert_eq!(hotkey_label(&shortcut), "Ctrl+Shift+Win+Spasi");

        let shortcut = parse_hotkey("ctrl+arrowup").expect("parse");
        assert_eq!(hotkey_label(&shortcut), "Ctrl+Panah Atas");
    }

    #[test]
    fn settings_defaults_and_roundtrip() {
        let conn = rusqlite::Connection::open_in_memory().expect("in-memory");
        let (fts, _) = db::init(&conn).expect("init");
        let database = db::Db { conn, fts };

        let settings = load_settings(&database);
        assert_eq!(settings.panel_width, 860.0);
        assert_eq!(settings.panel_height, 560.0);
        assert_eq!(settings.main_width, 1020.0);
        assert_eq!(settings.main_height, 680.0);
        assert_eq!(settings.panel_list_width, 340.0);
        assert_eq!(settings.hotkey_panel, "ctrl+u");
        assert_eq!(settings.hotkey_last, "ctrl+o");
        // Instalasi baru: riwayat mati sampai pengguna menyalakan.
        assert!(!settings.history_enabled);
        assert!(!settings.history_paused);
        assert!(!settings.history_privacy_notice_pending);
        assert_eq!(settings.language, "id");
        assert_eq!(settings.theme, "dark");
        assert_eq!(settings.template_order, "name");
        // Cek update otomatis bawaan nyala, belum pernah dicek.
        assert!(settings.update_check_enabled);
        assert_eq!(settings.update_last_checked_at, None);
        assert_eq!(settings.update_latest_version, None);
        assert!(!settings.update_available);

        db::set_setting(&database, "panel_width", "900").expect("lebar panel");
        db::set_setting(&database, "panel_height", "100").expect("tinggi panel");
        db::set_setting(&database, "main_width", "99999").expect("lebar utama");
        db::set_setting(&database, "panel_list_width", "50").expect("lebar daftar");
        db::set_setting(&database, "hotkey_panel", "alt+ctrl+u").expect("hotkey panel");
        db::set_setting(&database, "hotkey_last", "bukan-hotkey").expect("hotkey rusak");
        db::set_setting(&database, "history_enabled", "0").expect("riwayat mati");
        db::set_setting(&database, "history_paused", "1").expect("riwayat jeda");
        db::set_setting(&database, "language", "en").expect("bahasa");
        db::set_setting(&database, "theme", "system").expect("tema");
        db::set_setting(&database, "template_order", "last_used").expect("urutan");
        db::set_setting(&database, "update_check_enabled", "0").expect("update mati");
        db::set_setting(&database, "update_last_checked_at", "1800000000").expect("cek terakhir");
        db::set_setting(&database, "update_latest_version", "99.0.0").expect("versi terbaru");

        let settings = load_settings(&database);
        assert_eq!(settings.panel_width, 900.0);
        // Di bawah minimum panel 420x440 dijepit ke minimum baru.
        assert_eq!(settings.panel_height, 440.0);
        // Di atas maksimum wajar dijepit.
        assert_eq!(settings.main_width, 4000.0);
        assert_eq!(settings.panel_list_width, 220.0);
        // Hotkey dirapikan ke bentuk kanonis; yang rusak kembali bawaan.
        assert_eq!(settings.hotkey_panel, "ctrl+alt+u");
        assert_eq!(settings.hotkey_last, "ctrl+o");
        assert!(!settings.history_enabled);
        assert!(settings.history_paused);
        assert_eq!(settings.language, "en");
        assert_eq!(settings.theme, "system");
        assert_eq!(settings.template_order, "last_used");
        assert!(!settings.update_check_enabled);
        assert_eq!(settings.update_last_checked_at, Some(1800000000));
        assert_eq!(settings.update_latest_version.as_deref(), Some("99.0.0"));
        assert!(settings.update_available);
        // Nilai tema rusak kembali ke gelap.
        assert_eq!(normalize_theme(Some("ungu")), "dark");
        assert_eq!(normalize_theme(None), "dark");
        assert_eq!(normalize_theme(Some("light")), "light");
        // Nilai urutan rusak kembali ke nama A-Z.
        db::set_setting(&database, "template_order", "acak").expect("urutan rusak");
        assert_eq!(load_settings(&database).template_order, "name");
    }

    #[test]
    fn resize_target_from_anchor() {
        // East: lebar dari acuan + jarak total, posisi tidak berubah.
        // Perintah dobel dengan jarak yang sama menghasilkan target
        // yang sama, tidak menumpuk.
        let target = resize_target("east", 860.0, 560.0, 120.0, 0.0, 100.0, 50.0, 860.0, 560.0);
        assert_eq!(target, (100.0, 50.0, 980.0, 560.0));
        let again = resize_target("east", 860.0, 560.0, 120.0, 0.0, 100.0, 50.0, 980.0, 560.0);
        assert_eq!(again, target);

        // West: sisi kanan tetap di 960, sisi kiri yang bergerak.
        let target = resize_target("west", 860.0, 560.0, -60.0, 0.0, 100.0, 50.0, 860.0, 560.0);
        assert_eq!(target, (40.0, 50.0, 920.0, 560.0));
        assert_eq!(target.0 + target.2, 960.0);

        // North: sisi bawah tetap di 610.
        let target = resize_target("north", 860.0, 560.0, 0.0, 80.0, 100.0, 50.0, 860.0, 560.0);
        assert_eq!(target, (100.0, 130.0, 860.0, 480.0));
        assert_eq!(target.1 + target.3, 610.0);

        // Sudut northwest: kanan dan bawah sama-sama diam.
        let target = resize_target(
            "northwest", 860.0, 560.0, 100.0, 60.0, 100.0, 50.0, 860.0, 560.0,
        );
        assert_eq!(target, (200.0, 110.0, 760.0, 500.0));
        assert_eq!(target.0 + target.2, 960.0);
        assert_eq!(target.1 + target.3, 610.0);

        // South: tinggi dari acuan + jarak.
        let target = resize_target("south", 860.0, 560.0, 0.0, -100.0, 100.0, 50.0, 860.0, 560.0);
        assert_eq!(target, (100.0, 50.0, 860.0, 460.0));
    }

    #[test]
    fn resize_target_clamps_minimum() {
        // Tarik east jauh ke kiri: berhenti di lebar minimum 420.
        let target = resize_target("east", 860.0, 560.0, -900.0, 0.0, 100.0, 50.0, 860.0, 560.0);
        assert_eq!(target, (100.0, 50.0, 420.0, 560.0));

        // Tarik west melewati minimum: lebar 420 dan sisi kanan
        // tetap, jadi x berhenti di 960 - 420.
        let target = resize_target("west", 860.0, 560.0, 900.0, 0.0, 100.0, 50.0, 860.0, 560.0);
        assert_eq!(target, (540.0, 50.0, 420.0, 560.0));

        // Tarik north melewati minimum: tinggi 440, bawah tetap.
        let target = resize_target("north", 860.0, 560.0, 0.0, 900.0, 100.0, 50.0, 860.0, 560.0);
        assert_eq!(target, (100.0, 170.0, 860.0, 440.0));

        // Nilai rusak tidak membuat target NaN.
        let target = resize_target(
            "southeast", f64::NAN, f64::INFINITY, f64::NAN, 10.0, 0.0, 0.0, 860.0, 560.0,
        );
        assert_eq!(target, (0.0, 0.0, 860.0, 570.0));
    }

    #[test]
    fn tree_closed_roundtrip_and_validation() {
        assert_eq!(parse_tree_closed(""), Vec::<String>::new());
        assert_eq!(
            parse_tree_closed("folder:3,none,history,pinned"),
            vec![
                "folder:3".to_string(),
                "none".to_string(),
                "history".to_string(),
                "pinned".to_string()
            ]
        );
        // Key rusak dan dobel dibuang.
        assert_eq!(
            parse_tree_closed("folder:x,folder:,aneh,folder:3,folder:3, none "),
            vec!["folder:3".to_string(), "none".to_string()]
        );

        let conn = rusqlite::Connection::open_in_memory().expect("in-memory");
        let (fts, _) = db::init(&conn).expect("init");
        let database = db::Db { conn, fts };
        assert!(load_settings(&database).tree_closed.is_empty());
        db::set_setting(&database, "tree_closed", "folder:7,history").expect("simpan tree");
        assert_eq!(
            load_settings(&database).tree_closed,
            vec!["folder:7".to_string(), "history".to_string()]
        );
    }

    #[test]
    fn autostart_launch_detection() {
        assert!(launched_via_autostart(["--autostart"]));
        assert!(launched_via_autostart(["--lain", "--autostart"]));
        assert!(!launched_via_autostart([] as [&str; 0]));
        assert!(!launched_via_autostart(["--autostart=1"]));
        assert!(!launched_via_autostart(["autostart"]));
    }

    #[test]
    fn autostart_start_shows_no_main_window() {
        // Jalan pertama manual: jendela utama tampil.
        assert!(should_show_main_on_start(true, false));
        // Jalan pertama dari mulai otomatis: langsung tray.
        assert!(!should_show_main_on_start(true, true));
        // Bukan jalan pertama: tetap tray seperti sekarang, manual
        // maupun otomatis.
        assert!(!should_show_main_on_start(false, false));
        assert!(!should_show_main_on_start(false, true));
    }

    #[test]
    fn autostart_action_only_when_state_differs() {
        assert_eq!(autostart_action(false, true), Some(true));
        assert_eq!(autostart_action(true, false), Some(false));
        assert_eq!(autostart_action(true, true), None);
        assert_eq!(autostart_action(false, false), None);
    }

    #[test]
    fn clamp_window_size_bounds() {
        assert_eq!(clamp_window_size("panel", 100.0, 100.0), Some((420.0, 440.0)));
        assert_eq!(clamp_window_size("main", 100.0, 100.0), Some((760.0, 520.0)));
        assert_eq!(
            clamp_window_size("panel", 9000.0, 9000.0),
            Some((4000.0, 4000.0))
        );
        assert_eq!(clamp_window_size("lain", 800.0, 600.0), None);
        assert_eq!(clamp_panel_list_width(100.0), 220.0);
        assert_eq!(clamp_panel_list_width(2000.0), 900.0);
        assert_eq!(clamp_panel_list_width(340.0), 340.0);
    }
    fn test_state() -> AppState {
        let conn = rusqlite::Connection::open_in_memory().expect("in-memory");
        let (fts, _) = db::init(&conn).expect("init");
        AppState {
            db: Mutex::new(db::Db { conn, fts }),
            target: Mutex::new(None),
            pending_message: Mutex::new(None),
            panel_shown_at: Mutex::new(None),
            hotkeys: Mutex::new((default_panel_shortcut(), default_last_shortcut())),
            tray_items: Mutex::new(None),
            pending_macro: Mutex::new(None),
            macro_flow_lock: Mutex::new(()),
            action_busy: Arc::new(AtomicBool::new(false)),
            pending_macro_item: Mutex::new(None),
        }
    }

    #[test]
    fn open_confirmation_uses_pending_expansion_once() {
        let state = test_state();
        let id = {
            let db = lock_db(&state);
            db::save_item(&db, None, None, "Buka uji", "%Open(https://example.com)%", false)
                .expect("simpan")
        };
        // Konfirmasi tanpa prompt tidak dipercaya.
        assert!(advance_macro_flow(&state, id, FlowMode::Paste, &[], true).is_err());
        match advance_macro_flow(&state, id, FlowMode::Paste, &[], false).expect("prompt") {
            FlowOutcome::Open(targets) => assert_eq!(targets, vec!["https://example.com"]),
            _ => panic!("harus Open"),
        }
        // Ulang langkah sama mengembalikan prompt yang sama.
        match advance_macro_flow(&state, id, FlowMode::Paste, &[], false).expect("prompt lagi") {
            FlowOutcome::Open(targets) => assert_eq!(targets, vec!["https://example.com"]),
            _ => panic!("harus Open lagi"),
        }
        match advance_macro_flow(&state, id, FlowMode::Paste, &[], true).expect("konfirmasi") {
            FlowOutcome::Execute { expansion, guard, .. } => {
                assert!(matches!(expansion.segments.as_slice(), [macros::Segment::Open { target, derived: false }] if target == "https://example.com"));
                // Selama guard hidup aksi lain ditolak.
                assert!(try_acquire_action(&state).is_none());
                drop(guard);
            }
            _ => panic!("harus Execute"),
        }
        // Sekali pakai: konfirmasi kedua gagal.
        assert!(advance_macro_flow(&state, id, FlowMode::Paste, &[], true).is_err());
        assert!(try_acquire_action(&state).is_some());
    }

    #[test]
    fn list_choice_must_match_pending_options() {
        let state = test_state();
        let id = {
            let db = lock_db(&state);
            db::save_item(&db, None, None, "Pilih uji", "%List(\nsatu\ndua\n)%", false)
                .expect("simpan")
        };
        match advance_macro_flow(&state, id, FlowMode::Paste, &[], false).expect("list") {
            FlowOutcome::List(options) => assert_eq!(options, vec!["satu", "dua"]),
            _ => panic!("harus List"),
        }
        assert!(advance_macro_flow(&state, id, FlowMode::Paste, &[9], false).is_err());
        assert!(advance_macro_flow(&state, id, FlowMode::Paste, &[0, 1], false).is_err());
        match advance_macro_flow(&state, id, FlowMode::Paste, &[1], false).expect("pilih") {
            FlowOutcome::Execute { expansion, .. } => {
                assert_eq!(expansion.segments, vec![macros::Segment::Text("dua".to_string())]);
            }
            _ => panic!("harus Execute"),
        }
    }

    #[test]
    fn load_settings_privacy_invalid_fails_closed() {
        let conn = rusqlite::Connection::open_in_memory().expect("in-memory");
        let (fts, _) = db::init(&conn).expect("init");
        let database = db::Db { conn, fts };
        db::set_setting(&database, "history_enabled", "2").expect("rusak");
        db::set_setting(&database, "history_paused", "rusak").expect("jeda rusak");
        db::set_setting(&database, "history_privacy_notice_seen", "1").expect("banner");
        let settings = load_settings(&database);
        assert!(!settings.history_enabled);
        assert!(settings.history_paused);
        assert!(!db::history_recording_enabled(&database));
    }
}
